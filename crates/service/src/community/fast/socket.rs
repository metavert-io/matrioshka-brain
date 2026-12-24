//! pump.fun's migrations over Solana's WebSocket: one `logsSubscribe` for
//! transactions that mention the migration account (`live::MIGRATION_ACCOUNT`),
//! on the brain's Helius key (decision C: the standard WebSocket API, no
//! paid streaming). Each notification names a transaction seconds after it
//! landed; one that went through and whose logs show PumpSwap is read as a
//! graduation at once (`graduations::graduate_via`), its transaction asked
//! for again a few times while the RPC catches up. Anything else is only
//! remembered, so the poll doesn't read it either.
//!
//! - Reconnects with a backoff (1 s, doubling to 30 s); pings every 30 s and
//!   gives up on a connection quiet for 90 s. While it isn't subscribed the
//!   poll runs every `MB_COMMUNITY_GRAD_EVERY_S` (the fallback); while it is,
//!   only every `community.fast.safety_poll_s`.
//! - Its bytes and connections are counted in the brain's Helius meter and,
//!   at Helius's published rates (`meter::ws_credits`), against the chain
//!   watch's daily credits once a minute; at the cap it closes until
//!   00:00 UTC. `community.fast.socket` false closes it.
//! - The URL carries the key: it is never logged or put in an error.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use futures_util::{SinkExt, StreamExt};
use mb_perceive::solana::meter::{UsageMeter, ws_credits};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;

use super::{Arrival, Config};
use crate::Service;
use crate::community::live::{self, MIGRATION_ACCOUNT, PUMPSWAP_PROGRAM, ReadError, Reader};
use crate::community::{Community, graduations};

/// How long a connection may stay silent (no message, no pong).
pub const QUIET_S: i64 = 90;
/// How often it pings.
pub const PING_S: u64 = 30;
/// Waits before asking again for a transaction the RPC doesn't have yet
/// (the first read is at once).
pub const TX_WAITS_MS: [u64; 5] = [0, 250, 500, 1000, 2000];
/// Notifications read at the same time, at most (threat model TM-56).
pub const HANDLERS_AT_ONCE: usize = 8;

/// The socket's health, for the poll's fallback and the Brain Cam.
#[derive(Default, Debug)]
pub struct Status {
    started: AtomicBool,
    connected: AtomicBool,
    subscribed: AtomicBool,
    /// Last traffic (UNIX ms, wall clock).
    last_rx: AtomicI64,
    /// Subscribed since (UNIX ms).
    since: AtomicI64,
    reconnects: AtomicU64,
    heard: AtomicU64,
    off: AtomicBool,
    paused_until: Mutex<Option<DateTime<Utc>>>,
}

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

impl Status {
    /// Subscribed, with traffic in the last [`QUIET_S`] seconds.
    pub fn live(&self) -> bool {
        self.subscribed.load(Ordering::Relaxed)
            && now_ms() - self.last_rx.load(Ordering::Relaxed) <= QUIET_S * 1000
    }

    /// In words for the Brain Cam: `subscribed`, `connecting`, `paused`
    /// (today's credits are used), `off` (switched off, or no socket).
    pub fn state(&self) -> &'static str {
        if !self.started.load(Ordering::Relaxed) || self.off.load(Ordering::Relaxed) {
            "off"
        } else if self.paused_until().is_some() {
            "paused"
        } else if self.live() {
            "subscribed"
        } else {
            "connecting"
        }
    }

    pub fn paused_until(&self) -> Option<DateTime<Utc>> {
        let mut g = self.paused_until.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_some_and(|t| t <= Utc::now()) {
            *g = None;
        }
        *g
    }

    fn pause(&self, until: DateTime<Utc>) {
        *self.paused_until.lock().unwrap_or_else(|e| e.into_inner()) = Some(until);
    }

    /// Notifications heard since the brain started.
    pub fn heard(&self) -> u64 {
        self.heard.load(Ordering::Relaxed)
    }

    /// Connections made after the first.
    pub fn reconnects(&self) -> u64 {
        self.reconnects.load(Ordering::Relaxed)
    }

    /// When the current subscription began (UNIX ms), while subscribed.
    pub fn since(&self) -> Option<i64> {
        self.subscribed
            .load(Ordering::Relaxed)
            .then(|| self.since.load(Ordering::Relaxed))
    }

    fn down(&self) {
        self.connected.store(false, Ordering::Relaxed);
        self.subscribed.store(false, Ordering::Relaxed);
    }

    /// Tests: marks the socket started (so its state is read, not `off`).
    #[doc(hidden)]
    pub fn mark_started(&self) {
        self.started.store(true, Ordering::Relaxed);
    }

    /// Tests: a socket that is (or isn't) subscribed and just heard from.
    #[doc(hidden)]
    pub fn set_live_for_tests(&self, live: bool) {
        self.started.store(true, Ordering::Relaxed);
        self.connected.store(live, Ordering::Relaxed);
        self.subscribed.store(live, Ordering::Relaxed);
        self.since.store(now_ms(), Ordering::Relaxed);
        self.last_rx.store(now_ms(), Ordering::Relaxed);
    }
}

/// Bytes and connections not yet counted against the daily credits.
#[derive(Default, Debug)]
pub struct Usage {
    bytes: AtomicU64,
    connects: AtomicU64,
    /// Credits short of a whole one, carried to the next charge (millionths).
    carry: AtomicU64,
}

impl Usage {
    /// Whole credits to charge now (the fraction is carried).
    pub fn take_credits(&self) -> i64 {
        let b = self.bytes.swap(0, Ordering::Relaxed);
        let c = self.connects.swap(0, Ordering::Relaxed);
        let micro = (ws_credits(b, c) * 1e6).round() as u64 + self.carry.swap(0, Ordering::Relaxed);
        self.carry.store(micro % 1_000_000, Ordering::Relaxed);
        (micro / 1_000_000) as i64
    }
}

/// A migration the socket heard of.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub signature: String,
    pub slot: u64,
    /// The transaction went through.
    pub ok: bool,
    /// Its logs show PumpSwap (`None`: no logs, or cut short).
    pub pumpswap: Option<bool>,
    pub received_at: DateTime<Utc>,
}

/// One message from the socket.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    /// The subscription is on (its id).
    Subscribed(u64),
    /// The subscription was refused, in the server's words.
    Refused(String),
    /// A notification: signature, slot, went through, PumpSwap in its logs.
    Notice {
        signature: String,
        slot: u64,
        ok: bool,
        pumpswap: Option<bool>,
    },
    Other,
}

/// The subscription request.
pub fn subscribe(id: u64) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": "logsSubscribe",
           "params": [{"mentions": [MIGRATION_ACCOUNT]}, {"commitment": "confirmed"}]})
    .to_string()
}

/// Whether logs show PumpSwap at work (`None`: no logs, or cut short).
pub fn pumpswap_in(logs: &Value) -> Option<bool> {
    let logs = logs.as_array()?;
    let lines: Vec<&str> = logs.iter().filter_map(Value::as_str).collect();
    if lines.iter().any(|l| l.contains("Log truncated")) {
        return None;
    }
    let invoke = format!("Program {PUMPSWAP_PROGRAM} invoke");
    Some(lines.iter().any(|l| l.starts_with(&invoke)))
}

/// Reads one message.
pub fn parse(text: &str) -> Msg {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Msg::Other;
    };
    if v.get("id").is_some() {
        if let Some(sub) = v["result"].as_u64() {
            return Msg::Subscribed(sub);
        }
        if !v["error"].is_null() {
            let e = v["error"]["message"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| v["error"].to_string());
            return Msg::Refused(live::clean(&e, 200).unwrap_or_default());
        }
        return Msg::Other;
    }
    if v["method"] != "logsNotification" {
        return Msg::Other;
    }
    let res = &v["params"]["result"];
    let Some(signature) = res["value"]["signature"].as_str() else {
        return Msg::Other;
    };
    if !super::is_signature(signature) {
        return Msg::Other;
    }
    Msg::Notice {
        signature: signature.to_string(),
        slot: res["context"]["slot"].as_u64().unwrap_or(0),
        ok: res["value"]["err"].is_null(),
        pumpswap: pumpswap_in(&res["value"]["logs"]),
    }
}

/// One connection: subscribes, then hands each notification over until
/// it drops (an error), goes quiet, or `stop` turns true (`Ok`).
pub async fn session(
    url: &str,
    status: &Status,
    out: &mpsc::Sender<Heard>,
    usage: &Usage,
    meter: Option<&UsageMeter>,
    mut stop: watch::Receiver<bool>,
) -> anyhow::Result<()> {
    let (ws, _) = tokio::time::timeout(
        Duration::from_secs(15),
        tokio_tungstenite::connect_async(url),
    )
    .await
    .map_err(|_| anyhow::anyhow!("connecting timed out"))?
    .map_err(|e| anyhow::anyhow!("{}", mb_perceive::solana::rpc::strip_url(&e.to_string())))?;
    usage.connects.fetch_add(1, Ordering::Relaxed);
    if let Some(m) = meter {
        m.ws_connected();
    }
    status.connected.store(true, Ordering::Relaxed);
    status.last_rx.store(now_ms(), Ordering::Relaxed);
    let (mut sink, mut stream) = ws.split();
    sink.send(Message::Text(subscribe(1).into())).await?;
    let mut ping = tokio::time::interval(Duration::from_secs(PING_S));
    ping.tick().await;
    loop {
        tokio::select! {
            msg = stream.next() => {
                let Some(msg) = msg else { anyhow::bail!("the stream ended") };
                let msg = msg?;
                status.last_rx.store(now_ms(), Ordering::Relaxed);
                if matches!(msg, Message::Text(_) | Message::Binary(_)) {
                    usage.bytes.fetch_add(msg.len() as u64, Ordering::Relaxed);
                    if let Some(m) = meter {
                        m.ws_received(msg.len());
                    }
                }
                match msg {
                    Message::Text(t) => match parse(&t) {
                        Msg::Subscribed(_) => {
                            status.subscribed.store(true, Ordering::Relaxed);
                            status.since.store(now_ms(), Ordering::Relaxed);
                        }
                        Msg::Refused(e) => anyhow::bail!("the subscription was refused: {e}"),
                        Msg::Notice { signature, slot, ok, pumpswap } => {
                            status.heard.fetch_add(1, Ordering::Relaxed);
                            let h = Heard { signature, slot, ok, pumpswap, received_at: Utc::now() };
                            // A full queue drops the notification (the poll
                            // still finds a graduation); never waits (TM-56).
                            match out.try_send(h) {
                                Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => {}
                                Err(mpsc::error::TrySendError::Closed(_)) => return Ok(()),
                            }
                        }
                        Msg::Other => {}
                    },
                    Message::Ping(p) => sink.send(Message::Pong(p)).await?,
                    Message::Close(_) => anyhow::bail!("the server closed the connection"),
                    _ => {}
                }
            }
            _ = ping.tick() => {
                if now_ms() - status.last_rx.load(Ordering::Relaxed) > QUIET_S * 1000 {
                    anyhow::bail!("no traffic for {QUIET_S} s");
                }
                sink.send(Message::Ping(Vec::new().into())).await?;
            }
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() {
                    let _ = sink.send(Message::Close(None)).await;
                    return Ok(());
                }
            }
        }
    }
}

/// Starts the socket, its handler and its credit count (the live watch's
/// hook, through `fast::start`).
pub fn start(
    svc: &Service,
    c: &Arc<Community>,
    r: &Reader,
    url: String,
    meter: Option<Arc<UsageMeter>>,
) {
    let (tx, mut rx) = mpsc::channel::<Heard>(256);
    {
        let (svc, c, r) = (svc.clone(), c.clone(), r.clone());
        // At most HANDLERS_AT_ONCE notifications read at a time (TM-56).
        let turns = Arc::new(tokio::sync::Semaphore::new(HANDLERS_AT_ONCE));
        tokio::spawn(async move {
            while let Some(h) = rx.recv().await {
                let Ok(turn) = turns.clone().acquire_owned().await else {
                    return;
                };
                let (svc, c, r) = (svc.clone(), c.clone(), r.clone());
                tokio::spawn(async move {
                    handle(&svc, &c, &r, h).await;
                    drop(turn);
                });
            }
        });
    }
    let (svc, c, r) = (svc.clone(), c.clone(), r.clone());
    c.fast.socket.started.store(true, Ordering::Relaxed);
    tokio::spawn(async move {
        let status = c.fast.socket.clone();
        let usage = Arc::new(Usage::default());
        let mut backoff = Duration::from_secs(1);
        let mut first = true;
        loop {
            let cfg = Config::load(&svc.store.pg).await;
            c.fast.set_safety_poll(cfg.safety_poll_s);
            charge(&svc, &c, &r, &usage).await;
            status.off.store(!cfg.socket, Ordering::Relaxed);
            if !cfg.socket || status.paused_until().is_some() {
                tokio::time::sleep(Duration::from_secs(30)).await;
                continue;
            }
            if !first {
                status.reconnects.fetch_add(1, Ordering::Relaxed);
            }
            first = false;
            let (stop_tx, stop_rx) = watch::channel(false);
            let started = tokio::time::Instant::now();
            let res = tokio::select! {
                res = session(&url, &status, &tx, &usage, meter.as_deref(), stop_rx) => res,
                _ = watch_settings(&svc, &c, &r, &usage) => {
                    let _ = stop_tx.send(true);
                    Ok(())
                }
            };
            status.down();
            match res {
                Ok(()) => tracing::info!("fast: the migrations socket closed"),
                Err(e) => {
                    tracing::warn!(error = %e, "fast: the migrations socket dropped; polling until it is back")
                }
            }
            if started.elapsed() > Duration::from_secs(60) {
                backoff = Duration::from_secs(1);
            }
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(Duration::from_secs(30));
        }
    });
}

/// Returns when the socket should close: switched off, or today's credits
/// used (charging what it has streamed once a minute meanwhile).
async fn watch_settings(svc: &Service, c: &Community, r: &Reader, usage: &Usage) {
    let mut tick = tokio::time::interval(Duration::from_secs(60));
    tick.tick().await;
    loop {
        tick.tick().await;
        let cfg = Config::load(&svc.store.pg).await;
        c.fast.set_safety_poll(cfg.safety_poll_s);
        charge(svc, c, r, usage).await;
        if !cfg.socket || c.fast.socket.paused_until().is_some() {
            return;
        }
    }
}

/// Counts what the socket streamed against today's credits; at the cap it
/// pauses until 00:00 UTC.
async fn charge(svc: &Service, c: &Community, r: &Reader, usage: &Usage) {
    let credits = usage.take_credits();
    if credits <= 0 {
        return;
    }
    let now = c.now();
    match mb_store::community::chain_spend(&svc.store.pg, now.date_naive(), credits, r.cap).await {
        Ok(Some(_)) => {}
        Ok(None) => {
            let until = crate::community::mind::next_utc_midnight(now);
            tracing::info!(until = %until, "fast: today's Solana credits are used; the socket waits");
            c.fast.socket.pause(until);
        }
        Err(e) => tracing::warn!(error = %e, "fast: counting the socket's credits failed"),
    }
}

/// Deals with one notification: a migration that went through with
/// PumpSwap in its logs is read as a graduation now, asked for again while
/// the RPC doesn't have it yet; the rest is only remembered. One it still
/// can't read is left to the next poll.
pub async fn handle(svc: &Service, c: &Arc<Community>, r: &Reader, h: Heard) {
    if !h.ok || h.pumpswap == Some(false) {
        c.fast.mark(&h.signature);
        return;
    }
    if c.fast.handled(&h.signature) {
        return;
    }
    let arrival = Arrival::socket(h.received_at);
    for wait in TX_WAITS_MS {
        if wait > 0 {
            tokio::time::sleep(Duration::from_millis(wait)).await;
        }
        match graduations::graduate_via(svc, c, r, &h.signature, c.now(), arrival).await {
            Ok(Some(_)) => {
                c.fast.mark(&h.signature);
                return;
            }
            // Asked again only while the RPC doesn't have it yet; a failed
            // read is left to the poll (TM-56).
            Ok(None) => continue,
            Err(ReadError::Failed(_)) | Err(ReadError::Paused) => return,
        }
    }
    tracing::info!(signature = %h.signature, "fast: a migration isn't readable yet; the poll will take it");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let path = format!(
            "{}/tests/fixtures/community/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// A notification as Solana's WebSocket sends one, for the real
    /// graduation of 18 Dec 2026 (its logs as the transaction recorded them).
    pub fn notification(tx: &Value, sub: u64) -> String {
        json!({"jsonrpc": "2.0", "method": "logsNotification", "params": {
            "result": {"context": {"slot": tx["slot"]}, "value": {
                "signature": tx["transaction"]["signatures"][0], "err": tx["meta"]["err"],
                "logs": tx["meta"]["logMessages"]}},
            "subscription": sub}})
        .to_string()
    }

    #[test]
    fn the_subscription_names_the_migration_account() {
        let v: Value = serde_json::from_str(&subscribe(7)).unwrap();
        assert_eq!(v["method"], "logsSubscribe");
        assert_eq!(v["id"], 7);
        assert_eq!(v["params"][0]["mentions"], json!([MIGRATION_ACCOUNT]));
        assert_eq!(v["params"][1]["commitment"], "confirmed");
    }

    #[test]
    fn a_real_migrations_notification_reads_as_a_graduation_to_read() {
        let tx = fixture("graduation-tx.json")["result"].clone();
        match parse(&notification(&tx, 24040)) {
            Msg::Notice {
                signature,
                slot,
                ok,
                pumpswap,
            } => {
                assert_eq!(signature, tx["transaction"]["signatures"][0]);
                assert_eq!(slot, 483_052_001);
                assert!(ok);
                assert_eq!(pumpswap, Some(true));
            }
            m => panic!("{m:?}"),
        }
        // A failed one, and one without PumpSwap, aren't read.
        let mut failed = tx.clone();
        failed["meta"]["err"] = json!({"InstructionError": [0, "Custom"]});
        assert!(matches!(
            parse(&notification(&failed, 1)),
            Msg::Notice { ok: false, .. }
        ));
        let mut other = tx.clone();
        other["meta"]["logMessages"] =
            json!(["Program 11111111111111111111111111111111 invoke [1]"]);
        assert!(matches!(
            parse(&notification(&other, 1)),
            Msg::Notice {
                pumpswap: Some(false),
                ..
            }
        ));
        // Logs cut short can't rule PumpSwap out.
        let mut cut = tx.clone();
        cut["meta"]["logMessages"] = json!(["Program 6EF8 invoke [1]", "Log truncated"]);
        assert!(matches!(
            parse(&notification(&cut, 1)),
            Msg::Notice { pumpswap: None, .. }
        ));
    }

    #[test]
    fn replies_and_noise_read_as_such() {
        assert_eq!(
            parse(r#"{"jsonrpc":"2.0","result":24040,"id":1}"#),
            Msg::Subscribed(24040)
        );
        assert_eq!(
            parse(
                r#"{"jsonrpc":"2.0","error":{"code":-32602,"message":"Invalid\u0000 params"},"id":1}"#
            ),
            Msg::Refused("Invalid params".into())
        );
        assert_eq!(parse("not json"), Msg::Other);
        assert_eq!(
            parse(r#"{"method":"slotNotification","params":{}}"#),
            Msg::Other
        );
        // A signature that isn't one is never handed on.
        assert_eq!(
            parse(
                r#"{"method":"logsNotification","params":{"result":{"context":{"slot":1},"value":{"signature":"<x>","err":null,"logs":[]}}}}"#
            ),
            Msg::Other
        );
    }

    #[test]
    fn streamed_bytes_become_whole_credits_with_the_rest_carried() {
        let u = Usage::default();
        // 1 connection (1 credit) and 0.05 MB (1 credit).
        u.connects.fetch_add(1, Ordering::Relaxed);
        u.bytes.fetch_add(50_000, Ordering::Relaxed);
        assert_eq!(u.take_credits(), 2);
        // 0.025 MB = half a credit: nothing yet, then the halves add up.
        u.bytes.fetch_add(25_000, Ordering::Relaxed);
        assert_eq!(u.take_credits(), 0);
        u.bytes.fetch_add(25_000, Ordering::Relaxed);
        assert_eq!(u.take_credits(), 1);
        assert_eq!(u.take_credits(), 0);
    }

    #[tokio::test]
    async fn a_session_subscribes_hands_notifications_over_and_says_when_it_drops() {
        use tokio_tungstenite::accept_async;
        let tx = fixture("graduation-tx.json")["result"].clone();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (got_tx, mut got_rx) = mpsc::channel::<String>(4);
        let note = notification(&tx, 24040);
        tokio::spawn(async move {
            let (sock, _) = listener.accept().await.unwrap();
            let mut ws = accept_async(sock).await.unwrap();
            let req = ws.next().await.unwrap().unwrap();
            got_tx
                .send(req.into_text().unwrap().to_string())
                .await
                .unwrap();
            ws.send(Message::Text(
                r#"{"jsonrpc":"2.0","result":24040,"id":1}"#.into(),
            ))
            .await
            .unwrap();
            ws.send(Message::Text(note.into())).await.unwrap();
            tokio::time::sleep(Duration::from_millis(200)).await;
            ws.close(None).await.unwrap();
        });
        let status = Status::default();
        status.mark_started();
        let usage = Usage::default();
        let meter = UsageMeter::default();
        let (out, mut heard) = mpsc::channel(8);
        let (_stop, stop_rx) = watch::channel(false);
        let url = format!("ws://{addr}");
        let run = session(&url, &status, &out, &usage, Some(&meter), stop_rx);
        let (res, h) = tokio::join!(run, async {
            let h = heard.recv().await.unwrap();
            assert!(status.live(), "subscribed and heard from");
            assert_eq!(status.state(), "subscribed");
            h
        });
        assert!(res.is_err(), "the server closed it");
        assert_eq!(h.signature, tx["transaction"]["signatures"][0]);
        assert_eq!((h.ok, h.pumpswap, h.slot), (true, Some(true), 483_052_001));
        let req: Value = serde_json::from_str(&got_rx.recv().await.unwrap()).unwrap();
        assert_eq!(req["method"], "logsSubscribe");
        assert_eq!(status.heard(), 1);
        status.down();
        assert!(!status.live());
        assert_eq!(status.state(), "connecting");
        // Counted for the meter and the daily credits.
        let d = meter.take();
        assert_eq!(d.ws_connects, 1);
        assert!(d.ws_bytes > 1000, "{d:?}");
        assert!(usage.take_credits() >= 1);
    }
}
