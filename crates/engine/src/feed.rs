//! The engine's own Solana feed (S2, S3): vault balances at `processed`
//! commitment over a blocking WebSocket on a dedicated thread, no async
//! runtime. A `processed` slot subscription timestamps each slot as it is
//! first seen, so every update carries its chain-to-receipt lag (S1).
//!
//! The feed only reads and timestamps. It hands raw vault updates to the
//! decision thread through an SPSC ring; the decision thread composes them
//! into `PoolReserves` events (so the simulator replays exactly what was
//! recorded) and forwards them to the brain.
//!
//! Sources implement [`Source`]; the WebSocket is the first. LaserStream,
//! Yellowstone gRPC or ShredStream can replace it without engine changes.
//!
//! Metering follows Helius's published rates (as `mb-perceive`'s meter):
//! 2 credits per 0.1 MB received, 1 per connection. Past the daily budget
//! the feed disconnects until 00:00 UTC.

use std::collections::HashMap;
use std::net::TcpStream;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine as _;
use mb_contracts::FeedStats;
use mb_contracts::exec::FeedPlan;
use mb_types::{InstrumentId, Pubkey, Ts, now_us};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

/// One vault balance change.
#[derive(Clone, Copy, Debug)]
pub struct VaultUpdate {
    pub id: InstrumentId,
    pub base: bool,
    pub amount: u64,
    pub slot: u64,
    pub received_at: Ts,
    /// When the slot was first seen produced (0 = not seen).
    pub slot_seen_at: Ts,
    pub enqueued_at: Ts,
}

/// What the decision thread hears from a feed.
#[derive(Clone, Copy, Debug)]
pub enum FeedMsg {
    Update(VaultUpdate),
    /// The source (re)connected: balances must be re-read.
    Connected,
    /// The source lost its connection: on-chain state is unknown.
    Disconnected {
        at: Ts,
    },
}

/// Shared between the feed thread, the decision thread and telemetry.
#[derive(Default)]
pub struct FeedShared {
    pub plan: Mutex<Option<FeedPlan>>,
    pub plan_gen: AtomicU64,
    pub stop: AtomicBool,
    pub stats: Mutex<FeedStats>,
    // Usage counters, drained into stats by telemetry.
    pub msgs: AtomicU64,
    pub bytes: AtomicU64,
    pub connects: AtomicU64,
    pub events: AtomicU64,
    /// Updates for an earlier slot than the account's last (fork switches).
    pub rollbacks: AtomicU64,
}

impl FeedShared {
    pub fn set_plan(&self, plan: FeedPlan) {
        *self.plan.lock().unwrap() = Some(plan);
        self.plan_gen.fetch_add(1, Ordering::Release);
    }

    fn set_state(&self, state: &str, detail: impl Into<String>, accounts: u32) {
        let mut s = self.stats.lock().unwrap();
        s.state = state.into();
        s.detail = detail.into();
        s.accounts = accounts;
    }
}

/// Helius billing (Dec 2026).
pub const UNIT_BYTES: f64 = 100_000.0;
pub fn credits(bytes: u64, connects: u64) -> f64 {
    bytes as f64 / UNIT_BYTES * 2.0 + connects as f64
}

/// A source of vault updates. `run` blocks until `shared.stop` is set.
pub trait Source: Send {
    fn name(&self) -> &'static str;
    fn run(&mut self, shared: &FeedShared, out: &mut dyn FnMut(FeedMsg) -> bool);
}

pub struct WsSource {
    pub url: String,
    pub daily_credits: f64,
    /// Where the day's spend is kept, so a restart doesn't spend the
    /// budget again (`None`: memory only).
    pub usage_file: Option<std::path::PathBuf>,
}

const DAY_US: i64 = 86_400_000_000;

/// Helius credits spent today (UTC), persisted as "<day> <credits>".
struct Usage {
    day: i64,
    credits: f64,
    file: Option<std::path::PathBuf>,
    saved_at: Ts,
}

impl Usage {
    fn load(file: Option<std::path::PathBuf>) -> Usage {
        let day = now_us().div_euclid(DAY_US);
        let credits = file
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| {
                let (d, c) = t.trim().split_once(' ')?;
                (d.parse::<i64>().ok()? == day).then(|| c.parse::<f64>().ok())?
            })
            .unwrap_or(0.0);
        Usage {
            day,
            credits,
            file,
            saved_at: 0,
        }
    }

    /// Starts a new day at 00:00 UTC.
    fn roll(&mut self) {
        let today = now_us().div_euclid(DAY_US);
        if today != self.day {
            self.day = today;
            self.credits = 0.0;
            self.save(true);
        }
    }

    /// Writes the file at most every 10 s unless forced.
    fn save(&mut self, force: bool) {
        let now = now_us();
        if !force && now - self.saved_at < 10_000_000 {
            return;
        }
        self.saved_at = now;
        if let Some(f) = &self.file {
            let tmp = f.with_extension("tmp");
            if std::fs::write(&tmp, format!("{} {}\n", self.day, self.credits)).is_ok() {
                let _ = std::fs::rename(&tmp, f);
            }
        }
    }
}

impl Source for WsSource {
    fn name(&self) -> &'static str {
        "helius_ws_processed"
    }

    fn run(&mut self, shared: &FeedShared, out: &mut dyn FnMut(FeedMsg) -> bool) {
        let mut usage = Usage::load(self.usage_file.clone());
        {
            let mut s = shared.stats.lock().unwrap();
            s.credits_today = usage.credits;
            s.daily_credits = self.daily_credits;
        }
        let mut backoff = Duration::from_millis(500);
        while !shared.stop.load(Ordering::Relaxed) {
            let plan = shared.plan.lock().unwrap().clone();
            let pools = plan.map(|p| p.pools).unwrap_or_default();
            if pools.is_empty() {
                shared.set_state("off", "no pools to watch", 0);
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
            usage.roll();
            if usage.credits >= self.daily_credits {
                usage.save(true);
                let until = (usage.day + 1) * DAY_US;
                {
                    let mut s = shared.stats.lock().unwrap();
                    s.paused_until = Some(until);
                }
                shared.set_state("budget", "daily Helius budget reached", 0);
                out(FeedMsg::Disconnected { at: now_us() });
                while now_us() < until && !shared.stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_secs(1));
                }
                shared.stats.lock().unwrap().paused_until = None;
                continue;
            }
            let generation = shared.plan_gen.load(Ordering::Acquire);
            match self.session(shared, &pools, generation, &mut usage, out) {
                Ok(()) => {
                    backoff = Duration::from_millis(500);
                    // A planned reconnect (new plan, budget) still loses
                    // whatever changed meanwhile: composed readings wait for
                    // the brain's reseed, as after a failure.
                    if !shared.stop.load(Ordering::Relaxed) {
                        out(FeedMsg::Disconnected { at: now_us() });
                    }
                }
                Err(e) => {
                    shared.set_state("down", e.clone(), 0);
                    out(FeedMsg::Disconnected { at: now_us() });
                    std::thread::sleep(backoff);
                    backoff = (backoff * 2).min(Duration::from_secs(30));
                }
            }
            usage.save(true);
            shared.stats.lock().unwrap().credits_today = usage.credits;
        }
    }
}

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

fn set_timeout(ws: &mut Ws, d: Duration) {
    match ws.get_mut() {
        MaybeTlsStream::Plain(s) => {
            let _ = s.set_read_timeout(Some(d));
        }
        MaybeTlsStream::Rustls(s) => {
            let _ = s.sock.set_read_timeout(Some(d));
        }
        _ => {}
    }
}

impl WsSource {
    /// One connection. Ok(()) when the plan changed (reconnect with the new
    /// one) or the budget ran out; Err on a failure.
    fn session(
        &self,
        shared: &FeedShared,
        pools: &[mb_contracts::exec::FeedPool],
        generation: u64,
        usage: &mut Usage,
        out: &mut dyn FnMut(FeedMsg) -> bool,
    ) -> Result<(), String> {
        let (mut ws, _) = tungstenite::connect(&self.url).map_err(|e| redact(&e.to_string()))?;
        set_timeout(&mut ws, Duration::from_millis(200));
        shared.connects.fetch_add(1, Ordering::Relaxed);
        usage.credits += 1.0;
        let _ = ws.get_mut().set_nodelay_compat();
        // Request ids: 1 = slots, then 2.. per vault.
        let mut req: HashMap<u64, (InstrumentId, bool)> = HashMap::new();
        let send = |ws: &mut Ws, s: String| ws.send(Message::text(s)).map_err(|e| e.to_string());
        send(
            &mut ws,
            r#"{"jsonrpc":"2.0","id":1,"method":"slotSubscribe"}"#.to_string(),
        )?;
        let mut next = 2u64;
        for p in pools {
            for (k, base) in [(p.base_vault, true), (p.quote_vault, false)] {
                req.insert(next, (p.id, base));
                send(
                    &mut ws,
                    format!(
                        r#"{{"jsonrpc":"2.0","id":{next},"method":"accountSubscribe","params":["{k}",{{"encoding":"base64","commitment":"processed"}}]}}"#
                    ),
                )?;
                next += 1;
            }
        }
        let accounts = (pools.len() * 2) as u32;
        shared.set_state(
            "up",
            format!("{accounts} vault accounts, processed"),
            accounts,
        );
        out(FeedMsg::Connected);
        let mut subs: HashMap<u64, (InstrumentId, bool)> = HashMap::new();
        // Each subscription's latest slot, to count rollbacks.
        let mut latest: HashMap<u64, u64> = HashMap::new();
        let mut slot_sub: Option<u64> = None;
        // slot → first seen, a small ring.
        let mut seen: Vec<(u64, Ts)> = vec![(0, 0); 1024];
        let mut last_msg = now_us();
        loop {
            if shared.stop.load(Ordering::Relaxed)
                || shared.plan_gen.load(Ordering::Acquire) != generation
            {
                let _ = ws.close(None);
                return Ok(());
            }
            usage.roll();
            if usage.credits >= self.daily_credits {
                let _ = ws.close(None);
                return Ok(());
            }
            let msg = match ws.read() {
                Ok(m) => m,
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    if now_us() - last_msg > 30_000_000 {
                        return Err("no data for 30 s".into());
                    }
                    continue;
                }
                Err(e) => return Err(e.to_string()),
            };
            let received_at = now_us();
            last_msg = received_at;
            let text = match &msg {
                Message::Text(t) => t.as_str(),
                Message::Binary(_) | Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {
                    continue;
                }
                Message::Close(_) => return Err("closed by the server".into()),
            };
            shared.msgs.fetch_add(1, Ordering::Relaxed);
            shared.bytes.fetch_add(text.len() as u64, Ordering::Relaxed);
            usage.credits += text.len() as f64 / UNIT_BYTES * 2.0;
            if received_at - usage.saved_at >= 10_000_000 {
                shared.stats.lock().unwrap().credits_today = usage.credits;
                usage.save(false);
            }
            let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
                continue;
            };
            if let Some(id) = v.get("id").and_then(|x| x.as_u64()) {
                let Some(sub) = v.get("result").and_then(|x| x.as_u64()) else {
                    if v.get("error").is_some() {
                        return Err(format!("subscription {id} refused"));
                    }
                    continue;
                };
                if id == 1 {
                    slot_sub = Some(sub);
                } else if let Some(x) = req.get(&id) {
                    subs.insert(sub, *x);
                }
                continue;
            }
            let Some(params) = v.get("params") else {
                continue;
            };
            let Some(sub) = params.get("subscription").and_then(|x| x.as_u64()) else {
                continue;
            };
            let result = &params["result"];
            if Some(sub) == slot_sub {
                if let Some(s) = result.get("slot").and_then(|x| x.as_u64()) {
                    let e = &mut seen[(s % 1024) as usize];
                    if e.0 != s {
                        *e = (s, received_at);
                    }
                }
                continue;
            }
            let Some(&(id, base)) = subs.get(&sub) else {
                continue;
            };
            let Some(slot) = result["context"]["slot"].as_u64() else {
                continue;
            };
            let Some(data) = result["value"]["data"][0].as_str() else {
                continue;
            };
            let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data) else {
                continue;
            };
            if bytes.len() < 72 {
                continue;
            }
            let amount = u64::from_le_bytes(bytes[64..72].try_into().unwrap());
            // Once per switch: the new fork's slots are the latest from here.
            let last = latest.entry(sub).or_insert(slot);
            if slot < *last {
                shared.rollbacks.fetch_add(1, Ordering::Relaxed);
            }
            *last = slot;
            let e = seen[(slot % 1024) as usize];
            let slot_seen_at = if e.0 == slot { e.1 } else { 0 };
            shared.events.fetch_add(1, Ordering::Relaxed);
            let u = VaultUpdate {
                id,
                base,
                amount,
                slot,
                received_at,
                slot_seen_at,
                enqueued_at: now_us(),
            };
            if !out(FeedMsg::Update(u)) {
                return Err("decision queue full".into());
            }
        }
    }
}

/// Keys never reach logs: the URL carries one.
fn redact(s: &str) -> String {
    match s.find("api-key=") {
        Some(i) => format!("{}api-key=…", &s[..i]),
        None => s.to_string(),
    }
}

trait NoDelay {
    fn set_nodelay_compat(&mut self) -> std::io::Result<()>;
}

impl NoDelay for MaybeTlsStream<TcpStream> {
    fn set_nodelay_compat(&mut self) -> std::io::Result<()> {
        match self {
            MaybeTlsStream::Plain(s) => s.set_nodelay(true),
            MaybeTlsStream::Rustls(s) => s.sock.set_nodelay(true),
            _ => Ok(()),
        }
    }
}

/// Parses a vault address list check (used by tests and the brain's plan).
pub fn parse_pubkey(s: &str) -> Option<Pubkey> {
    s.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_follow_helius_rates() {
        assert!((credits(1_000_000, 1) - 21.0).abs() < 1e-9);
    }

    #[test]
    fn redacts_keys() {
        assert_eq!(
            redact("error at wss://x/?api-key=abc123 now"),
            "error at wss://x/?api-key=…"
        );
    }
}

#[cfg(test)]
mod usage_tests {
    use super::*;

    #[test]
    fn the_days_spend_survives_a_restart_but_not_midnight() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("feed-usage.txt");
        let mut u = Usage::load(Some(f.clone()));
        assert_eq!(u.credits, 0.0);
        u.credits = 1234.5;
        u.save(true);
        assert_eq!(Usage::load(Some(f.clone())).credits, 1234.5);
        // Yesterday's spend does not count today.
        std::fs::write(&f, format!("{} 999\n", u.day - 1)).unwrap();
        assert_eq!(Usage::load(Some(f)).credits, 0.0);
    }
}

#[cfg(test)]
mod budget_tests {
    use super::*;
    use std::sync::Arc;

    /// Acceptance 7: with the day's budget already spent (say, before a
    /// restart), the feed never connects, reports "budget" until 00:00 UTC
    /// and tells the decision thread its readings are gone.
    #[test]
    fn a_spent_budget_pauses_the_feed_until_midnight() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("feed-usage.txt");
        let day = now_us().div_euclid(DAY_US);
        std::fs::write(&f, format!("{day} 500\n")).unwrap();
        let shared = Arc::new(FeedShared::default());
        shared.set_plan(FeedPlan {
            pools: vec![mb_contracts::exec::FeedPool {
                id: InstrumentId(1),
                base_vault: *mb_types::known::USDC,
                quote_vault: *mb_types::known::WSOL,
            }],
        });
        let mut src = WsSource {
            // Nothing listens here: a connection attempt would fail as "down".
            url: "ws://127.0.0.1:9".into(),
            daily_credits: 500.0,
            usage_file: Some(f),
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let sh = shared.clone();
        let t = std::thread::spawn(move || {
            src.run(&sh, &mut |m| {
                let _ = tx.send(matches!(m, FeedMsg::Disconnected { .. }));
                true
            })
        });
        let gone = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert!(gone, "the first message says the readings are gone");
        {
            let s = shared.stats.lock().unwrap();
            assert_eq!(s.state, "budget");
            assert_eq!(s.paused_until, Some((day + 1) * DAY_US));
            assert_eq!(s.credits_today, 500.0);
        }
        assert_eq!(shared.connects.load(Ordering::Relaxed), 0);
        shared.stop.store(true, Ordering::Relaxed);
        t.join().unwrap();
        assert_eq!(shared.connects.load(Ordering::Relaxed), 0);
    }
}

/// The feed against a fake Solana node (crates/fakes): connections,
/// planned and failed reconnects, and the budget running out mid-session.
#[cfg(test)]
mod net_tests {
    use super::*;
    use mb_fakes::{FakeSolana, fixtures as fx};
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, channel};

    fn plan() -> FeedPlan {
        FeedPlan {
            pools: vec![mb_contracts::exec::FeedPool {
                id: InstrumentId(1),
                base_vault: fx::BASE_VAULT.parse().unwrap(),
                quote_vault: fx::QUOTE_VAULT.parse().unwrap(),
            }],
        }
    }

    struct Running {
        shared: Arc<FeedShared>,
        rx: Receiver<FeedMsg>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Running {
        fn start(url: &str, daily_credits: f64) -> Running {
            let shared = Arc::new(FeedShared::default());
            shared.set_plan(plan());
            let mut src = WsSource {
                url: url.into(),
                daily_credits,
                usage_file: None,
            };
            let (tx, rx) = channel();
            let sh = shared.clone();
            let thread = std::thread::spawn(move || {
                src.run(&sh, &mut |m| {
                    let _ = tx.send(m);
                    true
                })
            });
            Running {
                shared,
                rx,
                thread: Some(thread),
            }
        }

        fn next(&self) -> FeedMsg {
            self.rx
                .recv_timeout(Duration::from_secs(10))
                .expect("a message from the feed")
        }

        fn state(&self) -> String {
            self.shared.stats.lock().unwrap().state.clone()
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            self.shared.stop.store(true, Ordering::Relaxed);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    fn connected(m: FeedMsg) -> bool {
        matches!(m, FeedMsg::Connected)
    }

    fn disconnected(m: FeedMsg) -> bool {
        matches!(m, FeedMsg::Disconnected { .. })
    }

    /// Subscribes to the slot and both vaults at `processed`, and turns a
    /// vault change into an update with its slot's first-seen time.
    #[test]
    fn subscribes_and_timestamps_vault_updates() {
        let node = FakeSolana::start();
        let f = Running::start(&node.ws_url, 1e9);
        assert!(connected(f.next()));
        mb_fakes::wait_until(5, "both vaults subscribed", || {
            (node.subscribed().len() == 2).then_some(())
        });
        assert_eq!(
            node.subscribed(),
            vec![fx::BASE_VAULT.to_string(), fx::QUOTE_VAULT.to_string()]
        );
        assert_eq!(f.state(), "up");
        node.set_token_amount(fx::QUOTE_VAULT, 7_000_000_000);
        let FeedMsg::Update(u) = f.next() else {
            panic!("expected an update")
        };
        assert_eq!(
            (u.id, u.base, u.amount),
            (InstrumentId(1), false, 7_000_000_000)
        );
        assert_eq!(u.slot, node.slot());
        assert!(
            u.slot_seen_at > 0 && u.slot_seen_at <= u.received_at,
            "the slot notification came first"
        );
        assert!(f.shared.bytes.load(Ordering::Relaxed) > 0);
        assert_eq!(f.shared.connects.load(Ordering::Relaxed), 1);
    }

    /// An update for an earlier slot than the account's last is counted as
    /// a rollback (a fork switch at `processed`), and still delivered.
    #[test]
    fn a_fork_switch_is_counted_as_a_rollback() {
        let node = FakeSolana::start();
        let f = Running::start(&node.ws_url, 1e9);
        assert!(connected(f.next()));
        mb_fakes::wait_until(5, "both vaults subscribed", || {
            (node.subscribed().len() == 2).then_some(())
        });
        node.set_token_amount(fx::QUOTE_VAULT, 7_000_000_000);
        let FeedMsg::Update(a) = f.next() else {
            panic!("expected an update")
        };
        node.rewind(2);
        node.set_token_amount(fx::QUOTE_VAULT, 6_000_000_000);
        let FeedMsg::Update(b) = f.next() else {
            panic!("expected an update")
        };
        assert!(b.slot < a.slot);
        assert_eq!(f.shared.rollbacks.load(Ordering::Relaxed), 1);
        // Moving forward again isn't one.
        node.set_token_amount(fx::QUOTE_VAULT, 6_500_000_000);
        node.set_token_amount(fx::QUOTE_VAULT, 6_600_000_000);
        let _ = f.next();
        let _ = f.next();
        assert_eq!(f.shared.rollbacks.load(Ordering::Relaxed), 1);
    }

    /// Phase 3 review #14: a new plan reconnects, and the decision thread is
    /// told the readings are gone before the new connection, as after a
    /// failure (the brain reseeds on the new connection).
    #[test]
    fn a_planned_reconnect_says_the_readings_are_gone() {
        let node = FakeSolana::start();
        let f = Running::start(&node.ws_url, 1e9);
        assert!(connected(f.next()));
        f.shared.set_plan(plan());
        assert!(disconnected(f.next()), "Disconnected before reconnecting");
        assert!(connected(f.next()));
        assert_eq!(node.ws_connects(), 2);
        assert_eq!(f.state(), "up");
    }

    /// A dropped stream: Disconnected, then a new connection that
    /// subscribes again.
    #[test]
    fn a_dropped_stream_reconnects() {
        let node = FakeSolana::start();
        let f = Running::start(&node.ws_url, 1e9);
        assert!(connected(f.next()));
        mb_fakes::wait_until(5, "subscriptions", || {
            (node.subscribed().len() == 2).then_some(())
        });
        node.drop_connections();
        assert!(disconnected(f.next()));
        assert!(connected(f.next()));
        assert_eq!(node.ws_connects(), 2);
        mb_fakes::wait_until(5, "subscribed again", || {
            (node.subscribed().len() == 4).then_some(())
        });
    }

    /// Acceptance 7, mid-session: the connection's own traffic spends the
    /// day's budget, so the feed closes, says the readings are gone, and
    /// pauses until 00:00 UTC without connecting again.
    #[test]
    fn the_budget_running_out_mid_session_pauses_the_feed() {
        let node = FakeSolana::start();
        // A connection costs 1 credit; the first reply (~40 bytes) tips it over.
        let f = Running::start(&node.ws_url, 1.0001);
        assert!(connected(f.next()));
        assert!(disconnected(f.next()), "the session ends");
        assert!(disconnected(f.next()), "the pause starts");
        let day = now_us().div_euclid(DAY_US);
        {
            let s = f.shared.stats.lock().unwrap();
            assert_eq!(s.state, "budget");
            assert_eq!(s.paused_until, Some((day + 1) * DAY_US));
            assert!(s.credits_today >= 1.0001, "{}", s.credits_today);
        }
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(node.ws_connects(), 1, "no connection during the pause");
    }
}
