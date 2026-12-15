//! mb-engine: System 1. Decides and paper-trades on a dedicated decision
//! thread that outlives brain connections.
//!
//! Threads:
//! - **decision**: owns the [`Core`], the journal handle and the metrics.
//!   Drains two SPSC rings: the engine's own feed first (the hot path), then
//!   the brain's messages. Never waits on I/O: the journal append copies
//!   into a ring, and fsync happens on the journal's writer thread.
//! - **feed**: the engine's own Solana WebSocket at `processed` commitment.
//! - **journal**: group commit (in `mb-journal`).
//! - **live** (`MB_LIVE=1`): the live executor (`mb-live`, its own tokio
//!   runtime). The decision thread hands it each live intent after the
//!   input that made it, and a snapshot of the live positions; it builds,
//!   signs, sends, confirms and reconciles, and its results come back on
//!   their own ring as inputs (`on_live_fill`, `on_live_balance`,
//!   journaled by the core). A not-landed exit is retried by the core as a
//!   new intent once its pool has a newer reading.
//! - per brain connection: a **reader** (this thread) that decodes frames
//!   and compiles policies before handing them over, and a **writer** that
//!   sends telemetry, policy states and forwarded feed events.
//!
//! The brain never blocks on the engine: when the ring is full the reader
//! waits, the socket fills and the brain drops and reports.

use std::io::{BufReader, BufWriter, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use hdrhistogram::Histogram;
use mb_contracts::exec::{
    DROPPED_KEY, InputRef, InputStream, LiveBalance, LiveFill, Record, Stages, feed_key,
};
use mb_contracts::{
    Body, CONTRACT_VERSION, EngineStats, Event, FromEngine, Gap, Percentiles, Source, ToEngine,
    read_frame, write_frame,
};
use mb_engine::Engine;
use mb_engine::core::{self, Core, CoreConfig, Loaded, Sink};
use mb_engine::feed::{FeedMsg, FeedShared, Source as _, WsSource};
use mb_journal::{Journal, JournalHandle, JournalOptions};
use mb_types::now_us;

const BRAIN_RING: usize = 65_536;
const FEED_RING: usize = 16_384;
const OUT_RING: usize = 65_536;
const LIVE_RING: usize = 4_096;
const TICK: Duration = Duration::from_millis(100);

/// What the reader hands the decision thread.
// Events dominate the ring; boxing them would allocate per event.
#[allow(clippy::large_enum_variant)]
enum Input {
    Msg(ToEngine),
    /// A policy compiled off the decision thread.
    Policy(Box<Loaded>),
    PolicyError {
        name: String,
        error: String,
    },
    /// A live transaction's result, from the executor (its own ring).
    LiveFill(Box<LiveFill>),
    /// A reconciliation finding, from the executor (its own ring).
    LiveBalance(LiveBalance),
}

static DECISION: OnceLock<Thread> = OnceLock::new();

fn wake() {
    if let Some(t) = DECISION.get() {
        t.unpark();
    }
}

/// Whether this engine may run live policies: `MB_LIVE=1` and the live
/// executor started. Off by default; Phase 6 turns it on only for the
/// owner's calibration trades.
static LIVE: AtomicBool = AtomicBool::new(false);

fn live_enabled() -> bool {
    LIVE.load(Ordering::Relaxed)
}

/// The live executor (`mb-live`), when `MB_LIVE=1`: its configuration from
/// the environment (RPC URLs and keys are never printed), its state file
/// beside the journal unless `MB_LIVE_STATE` says otherwise. Its results
/// come back on their own ring as decision-thread inputs.
fn start_live(
    journal_dir: &std::path::Path,
    mut ring: rtrb::Producer<Input>,
) -> Option<mb_live::Executor> {
    if std::env::var("MB_LIVE").ok().as_deref() != Some("1") {
        return None;
    }
    let mut cfg = match mb_live::Config::from_env(|k| std::env::var(k).ok()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("mb-engine: live trading stays off: {e}");
            return None;
        }
    };
    if std::env::var_os("MB_LIVE_STATE").is_none() {
        cfg.state_file = journal_dir.with_file_name("live-signatures.jsonl");
    }
    eprintln!("mb-engine: live executor: {cfg:?}");
    let out = move |o: mb_live::Out| {
        let mut inp = match o {
            mb_live::Out::Fill(f) => Input::LiveFill(Box::new(f)),
            mb_live::Out::Balance(b) => Input::LiveBalance(b),
        };
        // Results are rare and must not be lost: wait for room.
        loop {
            match ring.push(inp) {
                Ok(()) => break,
                Err(rtrb::PushError::Full(i)) => {
                    inp = i;
                    wake();
                    thread::sleep(Duration::from_millis(1));
                }
            }
        }
        wake();
    };
    match mb_live::Executor::start(cfg, out) {
        Ok(x) => {
            LIVE.store(true, Ordering::Relaxed);
            Some(x)
        }
        Err(e) => {
            eprintln!("mb-engine: live trading stays off: {e:#}");
            None
        }
    }
}

/// The core's live positions, for the executor's reconciliation.
fn live_snapshot(core: &Core, applied: u64) -> mb_live::Snapshot {
    mb_live::Snapshot {
        positions: core
            .live_positions()
            .into_iter()
            .map(|p| mb_live::Held {
                position: p.position,
                asset: p.asset,
                base: p.base,
                pending: p.pending,
            })
            .collect(),
        applied,
    }
}

/// Hands the executor every live intent the core has taken out, then
/// publishes the core's live positions. Always in that order: a snapshot
/// must never show a pending intent the executor hasn't been handed (its
/// reconciliation would report it never sent while it is on its way). The
/// executor reads its queue after the snapshot, so it sees them all.
fn hand_over(core: &mut Core, live: Option<&mb_live::Executor>, applied: u64) {
    let intents = core.take_live();
    match live {
        Some(x) => {
            for it in intents {
                x.submit(live_order(core, it));
            }
            x.publish(live_snapshot(core, applied));
        }
        None if !intents.is_empty() => eprintln!(
            "mb-engine: {} live intents and no executor: they stay pending (unknown) until one reconciles them",
            intents.len()
        ),
        None => {}
    }
}

/// A live intent with what the executor needs to build it.
fn live_order(core: &Core, intent: mb_contracts::exec::Intent) -> mb_live::Order {
    let c = core.live_order(&intent);
    mb_live::Order {
        pools: c
            .pools
            .into_iter()
            .map(|(id, pool, fees)| mb_live::PoolRef { id, pool, fees })
            .collect(),
        max_slippage_bps: c.max_slippage_bps,
        priority_micro_lamports: c.priority_micro_lamports,
        intent,
    }
}

fn env(k: &str, d: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| d.to_string())
}

fn main() {
    let socket = PathBuf::from(env("MB_ENGINE_SOCKET", "data/engine.sock"));
    let journal_dir = PathBuf::from(env("MB_JOURNAL_DIR", "data/journal"));
    let models_dir = PathBuf::from(env("MB_MODELS_DIR", "data/models"));
    let kill_file = PathBuf::from(env("MB_KILL_FILE", "data/KILL"));
    // MB_COSTS_JSON / MB_LANDING_JSON (a calibration fit), else the
    // pessimistic defaults; a model that doesn't parse stops the engine.
    let (costs, landing) = match mb_engine::execmodel::from_env(|k| std::env::var(k).ok()) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("mb-engine: {e}");
            std::process::exit(2);
        }
    };
    let cfg = CoreConfig {
        fill_latency_us: env("MB_FILL_LATENCY_MS", "400")
            .parse::<i64>()
            .unwrap_or(400)
            * 1000,
        max_open_positions: env("MB_MAX_OPEN_POSITIONS", "10").parse().unwrap_or(10),
        max_exposure_quote: env("MB_MAX_EXPOSURE_SOL", "5").parse().unwrap_or(5.0),
        daily_loss_quote: env("MB_DAILY_LOSS_SOL", "3").parse().unwrap_or(3.0),
        models_dir: Some(models_dir.clone()),
        costs,
        venue_math: mb_contracts::exec::VENUE_MATH,
        landing,
    };
    let ws_url = std::env::var("MB_ENGINE_WS_URL").ok().or_else(|| {
        std::env::var("HELIUS_API_KEY")
            .ok()
            .filter(|k| !k.is_empty())
            .map(|k| format!("wss://mainnet.helius-rpc.com/?api-key={k}"))
    });
    let feed_on = env("MB_ENGINE_FEED", "1") != "0" && ws_url.is_some();
    let daily_credits: f64 = env("MB_HELIUS_DAILY_CREDITS", "80000")
        .parse()
        .unwrap_or(80_000.0);

    // The journal first: nothing decides before state is rebuilt from it.
    let (journal, recovery, _journal_thread) =
        Journal::spawn(&journal_dir, JournalOptions::default()).unwrap_or_else(|e| {
            eprintln!("mb-engine: journal at {}: {e}", journal_dir.display());
            std::process::exit(1);
        });
    for r in recovery.repairs() {
        eprintln!("mb-engine: journal repaired: {r:?}");
    }
    let mut records = vec![];
    let mut restored_through = 0u64;
    for r in recovery.records() {
        match r {
            Ok(rec) => match Record::decode(&rec.payload) {
                Ok(x) => {
                    restored_through = rec.seq;
                    records.push(x)
                }
                Err(e) => {
                    eprintln!("mb-engine: journal record {} undecodable: {e}", rec.seq);
                    std::process::exit(1);
                }
            },
            Err(e) => {
                eprintln!("mb-engine: reading the journal: {e}");
                std::process::exit(1);
            }
        }
    }
    let mut sink = JSink::new(journal);
    let mut core = Core::new(cfg.clone());
    // The live executor before the restore: live policies come back
    // suspended on an engine that can't trade them.
    let (live_prod, live_cons) = rtrb::RingBuffer::<Input>::new(LIVE_RING);
    let live = start_live(&journal_dir, live_prod);
    core.set_live_allowed(live.is_some());
    let restored = core.restore(&records, &mut sink);
    drop(records);
    eprintln!(
        "mb-engine: journal restored: {} records, {} policies, {} open positions, {} entries cancelled, {} exits to retry, {} live transactions to reconcile",
        restored.records,
        restored.policies,
        restored.open_positions,
        restored.cancelled_entries,
        restored.retried_exits,
        restored.unknown_live
    );
    for e in &restored.errors {
        eprintln!("mb-engine: restore: {e}");
    }
    sink.put(&Record::Start {
        at: now_us(),
        engine_version: env!("CARGO_PKG_VERSION").into(),
        contract: CONTRACT_VERSION,
        registry_hash: mb_features::registry::hash_hex(),
        restored_through,
        risk: cfg.risk(),
    });

    let (brain_prod, brain_cons) = rtrb::RingBuffer::<Input>::new(BRAIN_RING);
    let (feed_prod, feed_cons) = rtrb::RingBuffer::<FeedMsg>::new(FEED_RING);
    let (out_prod, out_cons) = rtrb::RingBuffer::<FromEngine>::new(OUT_RING);
    let brain_prod = Arc::new(Mutex::new(brain_prod));
    let out_cons = Arc::new(Mutex::new(out_cons));
    let feed = Arc::new(FeedShared::default());
    let snapshot: Arc<Mutex<EngineStats>> = Arc::new(Mutex::new(EngineStats::default()));
    let kill_flag = Arc::new(AtomicBool::new(kill_file.exists()));
    if let Some(x) = &live {
        // What restore left in flight is resolved first thing.
        x.publish(live_snapshot(&core, 0));
    }

    // Decision thread.
    {
        let feed = feed.clone();
        let snapshot = snapshot.clone();
        let kill_flag = kill_flag.clone();
        let t = thread::Builder::new()
            .name("decision".into())
            .spawn(move || {
                decision_loop(
                    core, sink, brain_cons, feed_cons, out_prod, feed, snapshot, kill_flag,
                    live_cons, live,
                )
            })
            .expect("decision thread");
        let _ = DECISION.set(t.thread().clone());
    }

    // Feed thread.
    if feed_on {
        let usage_file = journal_dir.with_file_name("feed-usage.txt");
        let feed = feed.clone();
        let url = ws_url.unwrap();
        thread::Builder::new()
            .name("feed".into())
            .spawn(move || {
                let mut prod = feed_prod;
                let mut src = WsSource {
                    url,
                    daily_credits,
                    usage_file: Some(usage_file),
                };
                eprintln!("mb-engine: feed {} on", src.name());
                src.run(&feed, &mut |m| {
                    let ok = prod.push(m).is_ok();
                    wake();
                    ok
                });
            })
            .expect("feed thread");
    } else {
        feed.stats.lock().unwrap().state = "off".into();
        feed.stats.lock().unwrap().detail = "no Helius key, or MB_ENGINE_FEED=0".into();
    }

    // The kill-switch flag file is checked here, off the decision thread.
    {
        let kill_flag = kill_flag.clone();
        thread::Builder::new()
            .name("killfile".into())
            .spawn(move || {
                loop {
                    kill_flag.store(kill_file.exists(), Ordering::Relaxed);
                    thread::sleep(Duration::from_millis(250));
                }
            })
            .expect("killfile thread");
    }

    if let Some(dir) = socket.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap_or_else(|e| {
        eprintln!("mb-engine: cannot bind {}: {e}", socket.display());
        std::process::exit(1);
    });
    let _ = std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600));
    eprintln!("mb-engine: listening on {}", socket.display());
    for conn in listener.incoming() {
        match conn {
            Ok(c) => {
                eprintln!("mb-engine: brain connected");
                if let Err(e) = serve(c, &brain_prod, &out_cons, &snapshot, &feed, &models_dir) {
                    eprintln!("mb-engine: connection ended: {e}");
                }
            }
            Err(e) => eprintln!("mb-engine: accept failed: {e}"),
        }
    }
}

/// The journal as the core's sink, with inputs batched.
struct JSink {
    h: JournalHandle,
    buf: Vec<u8>,
    batch: Vec<InputRef>,
    full: u64,
}

impl JSink {
    fn new(h: JournalHandle) -> Self {
        JSink {
            h,
            buf: Vec::with_capacity(4096),
            batch: Vec::with_capacity(512),
            full: 0,
        }
    }

    fn input(&mut self, r: InputRef) {
        self.batch.push(r);
        if self.batch.len() >= 512 && self.batch.len().is_power_of_two() {
            self.flush_inputs();
        }
    }

    /// Writes the batched inputs. A batch the journal refuses (its queue is
    /// full) is kept and tried again with the next record, so no record is
    /// ever journaled ahead of the inputs that led to it.
    fn flush_inputs(&mut self) -> bool {
        if self.batch.is_empty() {
            return true;
        }
        let rec = Record::Inputs(std::mem::take(&mut self.batch));
        rec.encode_into(&mut self.buf);
        let ok = self.h.append(&self.buf).is_ok();
        let Record::Inputs(mut v) = rec else {
            unreachable!()
        };
        if ok {
            v.clear();
        } else {
            self.full += 1;
        }
        self.batch = v;
        ok
    }
}

impl Sink for JSink {
    fn put(&mut self, r: &Record) -> bool {
        if !self.flush_inputs() {
            self.full += 1;
            return false;
        }
        r.encode_into(&mut self.buf);
        match self.h.append(&self.buf) {
            Ok(_) => true,
            Err(_) => {
                self.full += 1;
                false
            }
        }
    }
}

fn pct(h: &Histogram<u64>) -> Percentiles {
    Percentiles {
        count: h.len(),
        p50: h.value_at_quantile(0.5),
        p95: h.value_at_quantile(0.95),
        p99: h.value_at_quantile(0.99),
        p999: h.value_at_quantile(0.999),
        max: h.max(),
    }
}

#[allow(clippy::too_many_arguments)]
fn decision_loop(
    mut core: Core,
    mut sink: JSink,
    mut brain: rtrb::Consumer<Input>,
    mut feed_rx: rtrb::Consumer<FeedMsg>,
    mut out: rtrb::Producer<FromEngine>,
    feed: Arc<FeedShared>,
    snapshot: Arc<Mutex<EngineStats>>,
    kill_flag: Arc<AtomicBool>,
    mut live_rx: rtrb::Consumer<Input>,
    live: Option<mb_live::Executor>,
) {
    let mut engine = Engine::new();
    // Executor results applied, for its reconciliation.
    let mut live_applied = 0u64;
    let mut decide_ns = Histogram::<u64>::new_with_bounds(1, 1_000_000_000, 3).unwrap();
    let mut chain_us = Histogram::<u64>::new_with_bounds(1, 60_000_000, 3).unwrap();
    let mut receipt_us = Histogram::<u64>::new_with_bounds(1, 60_000_000, 3).unwrap();
    let mut wake_us = Histogram::<u64>::new_with_bounds(1, 60_000_000, 3).unwrap();
    let mut idle = mb_engine::idle::Idle::from_env();
    eprintln!(
        "mb-engine: warm-keeping {}",
        if idle.warm_enabled() { "on" } else { "off" }
    );
    let mut forwarded = 0u64;
    let mut forward_dropped = 0u64;
    let mut feed_unseeded = 0u64;
    let mut last_tick = Instant::now();
    let mut last_snap = Instant::now();
    let mut window = Instant::now();
    let mut kill_file_on = false;
    // Entries are allowed only when both the file and the owner allow them.
    // Restored engaged by anyone but the file, the switch is the owner's.
    let mut owner_kill = core.kill_engaged() && core.kill_by() != "kill file";
    let mut last_statuses = core.statuses();

    // The decision clock to apply an input at. Every input is journaled, in
    // the order consumed, so the simulator can reproduce decisions exactly.
    let clock_at = |core: &Core, at: i64| at.max(core.clock());

    loop {
        let mut worked = false;
        let mut last_update = None;

        // 1. The engine's own feed: the hot path.
        while let Ok(m) = feed_rx.pop() {
            worked = true;
            match m {
                FeedMsg::Update(u) => {
                    if u.enqueued_at > 0 {
                        let _ =
                            wake_us.record((now_us() - u.enqueued_at).clamp(1, 60_000_000) as u64);
                    }
                    last_update = Some(u);
                    let Some(mut ev) = core.compose_feed(&u) else {
                        feed_unseeded += 1;
                        continue;
                    };
                    // Applied, journaled and recorded at the decision clock,
                    // so the simulator sees exactly what the core saw.
                    let at = clock_at(&core, u.received_at);
                    ev.available_at = at;
                    sink.input(InputRef {
                        stream: InputStream::Feed,
                        key: feed_key(&ev),
                        at,
                    });
                    let stages = Stages {
                        slot_seen_at: u.slot_seen_at,
                        received_at: u.received_at,
                        enqueued_at: u.enqueued_at,
                        ..Default::default()
                    };
                    let t = Instant::now();
                    engine.apply(&ToEngine::Event(ev.clone()), now_us());
                    core.on_event(&ev, at, stages, &mut sink);
                    engine.record_apply_ns(t.elapsed().as_nanos() as u64);
                    let done = now_us();
                    if u.slot_seen_at > 0 {
                        let _ = chain_us
                            .record((u.received_at - u.slot_seen_at).clamp(1, 60_000_000) as u64);
                    }
                    let _ = receipt_us.record((done - u.received_at).clamp(1, 60_000_000) as u64);
                    match out.push(FromEngine::Forward(ev)) {
                        Ok(()) => forwarded += 1,
                        Err(rtrb::PushError::Full(FromEngine::Forward(ev))) => {
                            // The brain won't log it: keep it for replay.
                            forward_dropped += 1;
                            sink.put(&Record::FeedEvent(Box::new(ev)));
                        }
                        Err(_) => forward_dropped += 1,
                    }
                }
                FeedMsg::Connected => {}
                FeedMsg::Disconnected { at } => {
                    let at = clock_at(&core, at);
                    let ev = Event {
                        seq: 0,
                        event_time: at,
                        available_at: at,
                        source: Source::SolanaProcessed,
                        instrument: None,
                        evidence: None,
                        body: Body::Gap(Gap {
                            feed: mb_engine::core::ENGINE_FEED.into(),
                            missing: None,
                            reason: "the engine's Solana feed disconnected".into(),
                        }),
                    };
                    sink.input(InputRef {
                        stream: InputStream::Feed,
                        key: feed_key(&ev),
                        at,
                    });
                    core.on_event(&ev, at, Stages::default(), &mut sink);
                    if let Err(rtrb::PushError::Full(FromEngine::Forward(ev))) =
                        out.push(FromEngine::Forward(ev))
                    {
                        sink.put(&Record::FeedEvent(Box::new(ev)));
                    }
                }
            }
        }

        // 2. One message from the brain, then back to the feed.
        if let Ok(inp) = brain.pop() {
            worked = true;
            let used = (brain.slots() + 1) as u32;
            if used > engine.queue_high_water {
                engine.queue_high_water = used;
            }
            match inp {
                Input::Msg(msg) => {
                    let t = Instant::now();
                    match &msg {
                        // The brain echoes the feed events it recorded; they
                        // were applied when they arrived from the feed.
                        ToEngine::Event(ev) if ev.source == Source::SolanaProcessed => {}
                        ToEngine::Event(ev) => {
                            engine.apply(&msg, now_us());
                            let at = clock_at(&core, ev.available_at);
                            sink.input(InputRef {
                                stream: InputStream::Brain,
                                key: ev.seq,
                                at,
                            });
                            core.on_event(ev, at, Stages::default(), &mut sink);
                        }
                        ToEngine::Instrument(def) => {
                            engine.apply(&msg, now_us());
                            core.on_instrument(def);
                            sink.put(&Record::Instrument(def.clone()));
                        }
                        ToEngine::Dropped { at, .. } => {
                            engine.apply(&msg, now_us());
                            sink.input(InputRef {
                                stream: InputStream::Brain,
                                key: DROPPED_KEY,
                                at: clock_at(&core, *at),
                            });
                            core.on_dropped();
                        }
                        ToEngine::PolicyCmd { name, cmd } => {
                            sink.put(&Record::PolicyCmd {
                                name: name.clone(),
                                cmd: cmd.clone(),
                                at: core.clock(),
                            });
                            core.on_policy_cmd(name, cmd, &mut sink);
                        }
                        ToEngine::Kill {
                            engaged,
                            flatten,
                            by,
                        } => {
                            owner_kill = *engaged;
                            if !*engaged && kill_file_on {
                                eprintln!(
                                    "mb-engine: kill switch stays on: the kill file is present"
                                );
                            } else {
                                core.on_kill(*engaged, *flatten, by, &mut sink);
                            }
                        }
                        ToEngine::PoolParams(p) => core.on_pool_params(p, &mut sink),
                        ToEngine::Currency(c) => core.on_currency(*c, &mut sink),
                        ToEngine::Feed(plan) => feed.set_plan(plan.clone()),
                        // Compiled by the reader; never arrives raw.
                        ToEngine::Policy { .. } => {}
                        ToEngine::Hello { .. } | ToEngine::Heartbeat { .. } => {}
                    }
                    engine.record_apply_ns(t.elapsed().as_nanos() as u64);
                }
                Input::Policy(l) => core.load_policy(*l, &mut sink),
                Input::PolicyError { name, error } => {
                    eprintln!("mb-engine: policy {name} refused: {error}");
                }
                // Only on the live ring.
                Input::LiveFill(_) | Input::LiveBalance(_) => {}
            }
        }

        // 2b. The live executor's results (journaled by the core).
        while let Ok(inp) = live_rx.pop() {
            worked = true;
            match inp {
                Input::LiveFill(lf) => core.on_live_fill(&lf, &mut sink),
                Input::LiveBalance(b) => core.on_live_balance(&b, &mut sink),
                _ => continue,
            }
            live_applied += 1;
            hand_over(&mut core, live.as_ref(), live_applied);
        }

        // 3. The kill-switch file (read by its own thread).
        let k = kill_flag.load(Ordering::Relaxed);
        if k != kill_file_on {
            kill_file_on = k;
            if k {
                core.on_kill(true, false, "kill file", &mut sink);
            } else if core.kill_engaged() && !owner_kill {
                core.on_kill(false, false, "kill file removed", &mut sink);
            }
        }

        // 4. Time.
        if last_tick.elapsed() >= TICK {
            last_tick = Instant::now();
            let now = now_us();
            sink.input(InputRef {
                stream: InputStream::Tick,
                key: 0,
                at: clock_at(&core, now),
            });
            core.on_tick(now, &mut sink);
            sink.flush_inputs();
            for ns in core.timings.drain(..) {
                let _ = decide_ns.record(ns.clamp(1, 1_000_000_000));
            }
            let st = core.statuses();
            if st != last_statuses {
                let _ = out.push(FromEngine::Policies(st.clone()));
                last_statuses = st;
            }
        }
        if last_snap.elapsed() >= Duration::from_secs(1) {
            last_snap = Instant::now();
            let now = now_us();
            let mut s = engine.stats(now);
            s.decide_ns = pct(&decide_ns);
            s.chain_to_receipt_us = pct(&chain_us);
            s.receipt_to_decision_us = pct(&receipt_us);
            s.wake_us = pct(&wake_us);
            s.warm_on = idle.warm_enabled();
            s.warm_runs = idle.warm_runs;
            s.warm_us = idle.warm_ns / 1_000;
            s.policies_active = core.active_policies();
            s.open_positions = core.open_positions();
            s.live_open_positions = core.live_open_positions();
            s.kill_engaged = core.kill_engaged();
            s.journal_seq = sink.h.next_seq().saturating_sub(1);
            s.journal_durable_seq = sink.h.durable_seq();
            hand_over(&mut core, live.as_ref(), live_applied);
            s.live = match &live {
                Some(x) => x.status(),
                None => mb_contracts::LiveExecStats {
                    state: "off".into(),
                    ..Default::default()
                },
            };
            {
                let mut f = feed.stats.lock().unwrap();
                f.events = feed.events.load(Ordering::Relaxed);
                f.rollbacks = feed.rollbacks.load(Ordering::Relaxed);
                f.forwarded = forwarded;
                f.forward_dropped = forward_dropped;
                f.usage = (
                    0,
                    feed.msgs.swap(0, Ordering::Relaxed),
                    feed.bytes.swap(0, Ordering::Relaxed),
                    feed.connects.swap(0, Ordering::Relaxed),
                );
                if feed_unseeded > 0 && f.detail.is_empty() {
                    f.detail = format!("{feed_unseeded} updates waiting for a seed");
                }
                s.feed = f.clone();
                // Usage is reported once; the brain stores it.
                f.usage = (0, 0, 0, 0);
            }
            *snapshot.lock().unwrap() = s;
            let _ = out.push(FromEngine::Policies(last_statuses.clone()));
            if window.elapsed() >= Duration::from_secs(60) {
                engine.reset_histograms();
                decide_ns.reset();
                chain_us.reset();
                receipt_us.reset();
                wake_us.reset();
                idle.warm_runs = 0;
                idle.warm_ns = 0;
                window = Instant::now();
            }
        }

        // 5. Live intents go to the executor, off this thread.
        if core.has_live_out() {
            hand_over(&mut core, live.as_ref(), live_applied);
        }

        if worked {
            idle.worked(last_update.as_ref());
        } else {
            // Spins, rehearses the decision path when due, or parks until a
            // producer unparks this thread; the park timeout bounds ticks.
            idle.wait(&core);
        }
    }
}

fn serve(
    conn: UnixStream,
    brain_prod: &Arc<Mutex<rtrb::Producer<Input>>>,
    out_cons: &Arc<Mutex<rtrb::Consumer<FromEngine>>>,
    snapshot: &Arc<Mutex<EngineStats>>,
    feed: &Arc<FeedShared>,
    models_dir: &std::path::Path,
) -> std::io::Result<()> {
    let started = now_us();
    let mut writer = BufWriter::new(conn.try_clone()?);
    write_frame(
        &mut writer,
        &FromEngine::Hello {
            contract: CONTRACT_VERSION,
            engine_started_at: started,
        },
    )
    .map_err(io)?;
    writer.flush()?;
    let stop = Arc::new(AtomicBool::new(false));

    // Writer: forwarded events and policy states as they come, stats once a
    // second. What queued while no brain was connected goes to this one:
    // its log needs the feed events the core consumed meanwhile (what did
    // not fit was journaled instead).
    let tele = {
        let stop = stop.clone();
        let snapshot = snapshot.clone();
        let out_cons = out_cons.clone();
        thread::Builder::new()
            .name("writer".into())
            .spawn(move || {
                let mut out = out_cons.lock().unwrap();
                let mut last = Instant::now();
                while !stop.load(Ordering::Relaxed) {
                    let mut wrote = false;
                    while let Ok(m) = out.pop() {
                        if write_frame(&mut writer, &m).is_err() {
                            return;
                        }
                        wrote = true;
                    }
                    if last.elapsed() >= Duration::from_secs(1) {
                        last = Instant::now();
                        let s = snapshot.lock().unwrap().clone();
                        if write_frame(&mut writer, &FromEngine::Stats(Box::new(s))).is_err() {
                            return;
                        }
                        wrote = true;
                    }
                    if wrote {
                        if writer.flush().is_err() {
                            return;
                        }
                    } else {
                        thread::sleep(Duration::from_millis(2));
                    }
                }
            })?
    };

    let mut prod = brain_prod.lock().unwrap();
    let mut rd = BufReader::with_capacity(256 * 1024, conn);
    let mut scratch = Vec::new();
    let result = loop {
        match read_frame::<ToEngine, _>(&mut rd, &mut scratch) {
            Ok(Some(msg)) => {
                let mut inp = match msg {
                    ToEngine::Policy { hash, policy } => {
                        let name = policy.name.clone();
                        if policy.mode == mb_contracts::policy::Mode::Live && !live_enabled() {
                            Input::PolicyError {
                                name,
                                error: "live trading is not enabled on this engine (MB_LIVE=1, with a signer)".into(),
                            }
                        } else {
                            match core::compile(*policy, hash, Some(models_dir)) {
                                Ok(l) => Input::Policy(Box::new(l)),
                                Err(error) => Input::PolicyError { name, error },
                            }
                        }
                    }
                    // The feed plan goes straight to the feed thread.
                    ToEngine::Feed(plan) => {
                        feed.set_plan(plan);
                        continue;
                    }
                    m => Input::Msg(m),
                };
                loop {
                    match prod.push(inp) {
                        Ok(()) => {
                            wake();
                            break;
                        }
                        Err(rtrb::PushError::Full(m)) => {
                            inp = m;
                            thread::sleep(Duration::from_micros(20));
                        }
                    }
                }
            }
            Ok(None) => break Ok(()),
            Err(e) => break Err(io(e)),
        }
    };
    stop.store(true, Ordering::Relaxed);
    let _ = tele.join();
    result
}

fn io(e: mb_contracts::FrameError) -> std::io::Error {
    std::io::Error::other(e.to_string())
}
