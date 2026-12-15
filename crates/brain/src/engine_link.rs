//! Brain side of the engine link: a Unix socket client that reconnects,
//! registers instruments, forwards events and control messages, records the
//! engine's own feed events, and reads engine telemetry.
//!
//! While the engine's feed is up, the brain's own vault stream stands by
//! (`feed_live`), and the brain reseeds balances whenever the engine's feed
//! (re)connects, so the engine can compose full readings.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use mb_contracts::exec::{FeedPlan, FeedPool, PolicyCmd, PolicyState, PolicyStatus, PoolParams};
use mb_contracts::policy::Policy;
use mb_contracts::{CONTRACT_VERSION, Event, FromEngine, ToEngine, decode_prefix, encode_into};
use mb_perceive::solana::meter::UsageMeter;
use mb_service::Status;
use mb_store::Store;
use mb_types::{InstrumentId, now_us};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::{Notify, mpsc};

use crate::registry::Shared;

/// Calibrated fee rates per pool, resent to every new engine connection.
pub type ParamsCache = Arc<RwLock<HashMap<InstrumentId, PoolParams>>>;

pub struct Link {
    pub socket: PathBuf,
    pub rx: mpsc::Receiver<ToEngine>,
    /// Pool parameters from calibration (bounded: stale ones are dropped
    /// while the engine is away, and the cache is resent on connect).
    pub ctl_rx: mpsc::Receiver<ToEngine>,
    /// Policy loads, policy commands and the kill switch from the service.
    /// Unbounded, so a sender never waits (policy writes hold a lock) and
    /// nothing is dropped: these come only from owner and agent actions, and
    /// in order they always end at the stored intent, which the sync on
    /// connect also applies.
    pub cmd_rx: mpsc::UnboundedReceiver<ToEngine>,
    pub capacity: usize,
    pub connected: Arc<AtomicBool>,
    pub dropped: Arc<AtomicU64>,
    pub reg: Shared,
    pub status: Arc<RwLock<Status>>,
    pub started_at: i64,
    /// Where the engine's feed events go to be recorded.
    pub emit: mpsc::Sender<Event>,
    /// Pool and token descriptions to record again for a (re)started engine.
    pub describe: crate::recorder::Describe,
    pub feed_live: Arc<AtomicBool>,
    pub reseed: Arc<Notify>,
    pub meter: Arc<UsageMeter>,
    pub store: Store,
    pub params: ParamsCache,
}

pub async fn run(mut l: Link) {
    loop {
        match UnixStream::connect(&l.socket).await {
            Ok(stream) => {
                tracing::info!(socket = %l.socket.display(), "engine connected");
                if let Err(e) = session(&mut l, stream).await {
                    tracing::warn!(error = %e, "engine link closed");
                }
                l.connected.store(false, Ordering::Relaxed);
                if l.feed_live.swap(false, Ordering::Relaxed) {
                    // The brain's own stream takes over, from fresh balances.
                    l.reseed.notify_one();
                }
                // Anything still queued was meant for the old connection.
                let mut lost = 0u64;
                while l.rx.try_recv().is_ok() {
                    lost += 1;
                }
                l.dropped.fetch_add(lost, Ordering::Relaxed);
                let mut s = l.status.write().unwrap();
                s.engine.connected = false;
                s.engine.since = now_us();
            }
            Err(_) => {
                let mut s = l.status.write().unwrap();
                if s.engine.connected {
                    s.engine.connected = false;
                    s.engine.since = now_us();
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// The vaults of the feed set (the hot PumpSwap pools and each hot token's
/// next best PumpSwap pools, see `feedset`), for the engine's feed.
fn feed_plan(reg: &Shared) -> FeedPlan {
    let mut pools: Vec<FeedPool> = reg
        .feed_pools()
        .into_iter()
        .filter_map(|p| {
            Some(FeedPool {
                id: p.id,
                base_vault: p.base_vault?,
                quote_vault: p.quote_vault?,
            })
        })
        .collect();
    pools.sort_by_key(|p| p.id.0);
    FeedPlan { pools }
}

/// What to send so the engine runs the policies the owner wants: loads for
/// the ones it lacks (or runs another version of), then commands to match
/// suspensions and removals.
async fn policy_sync(store: &Store, engine: &[PolicyStatus]) -> anyhow::Result<Vec<ToEngine>> {
    let mut wanted = vec![];
    for (state, body) in mb_store::exec::wanted(&store.pg).await? {
        match serde_json::from_value::<Policy>(body) {
            Ok(p) => wanted.push((state, p)),
            Err(e) => tracing::warn!(error = %e, "stored policy does not parse"),
        }
    }
    let mut out = sync_cmds(&wanted, engine);
    // The accounting currency, on every connect.
    let st = mb_service::settings::load(&store.pg).await?;
    out.push(ToEngine::Currency(mb_service::settings::currency(&st)));
    Ok(out)
}

/// The messages that bring the engine's policies to the owner's `wanted`
/// (state, policy) list.
fn sync_cmds(wanted: &[(String, Policy)], engine: &[PolicyStatus]) -> Vec<ToEngine> {
    let mut out = vec![];
    let mut names = vec![];
    for (state, p) in wanted {
        let hash = *blake3::hash(&p.canonical_bytes()).as_bytes();
        names.push(p.name.clone());
        let e = engine.iter().find(|s| s.name == p.name);
        let same = e.is_some_and(|s| s.hash == hash && s.state != PolicyState::Removed);
        if !same {
            out.push(ToEngine::Policy {
                hash,
                policy: Box::new(p.clone()),
            });
        }
        let engine_suspended = same && e.is_some_and(|s| s.state == PolicyState::Suspended);
        if state == "suspended" && !engine_suspended {
            out.push(ToEngine::PolicyCmd {
                name: p.name.clone(),
                cmd: PolicyCmd::Suspend {
                    reason: "suspended by the owner".into(),
                },
            });
        }
        // The owner resumed it but the engine never heard (a crash or a
        // lost write). A suspension the engine made itself (an invalidation
        // rule) stays until the owner resumes after it.
        if state == "active"
            && engine_suspended
            && e.is_some_and(|s| !s.reason.starts_with("invalidation"))
        {
            out.push(ToEngine::PolicyCmd {
                name: p.name.clone(),
                cmd: PolicyCmd::Resume,
            });
        }
    }
    for s in engine {
        if s.state != PolicyState::Removed && !names.contains(&s.name) {
            out.push(ToEngine::PolicyCmd {
                name: s.name.clone(),
                cmd: PolicyCmd::Remove,
            });
        }
    }
    out
}

async fn session(l: &mut Link, stream: UnixStream) -> anyhow::Result<()> {
    let (mut rd, mut wr) = stream.into_split();
    let mut out = Vec::with_capacity(64 * 1024);
    encode_into(
        &ToEngine::Hello {
            contract: CONTRACT_VERSION,
            brain_started_at: l.started_at,
        },
        &mut out,
    )?;
    let mut gen_rx = l.reg.generation.subscribe();
    let mut sent_defs = HashMap::new();
    for d in l.reg.defs() {
        sent_defs.insert(d.id, d.clone());
        encode_into(&ToEngine::Instrument(d), &mut out)?;
    }
    let mut plan = feed_plan(&l.reg);
    encode_into(&ToEngine::Feed(plan.clone()), &mut out)?;
    let params: Vec<PoolParams> = l.params.read().unwrap().values().cloned().collect();
    for p in params {
        encode_into(&ToEngine::PoolParams(p), &mut out)?;
    }
    wr.write_all(&out).await?;
    out.clear();
    // Start forwarding only once registration is on the wire.
    l.connected.store(true, Ordering::Relaxed);
    // The engine's features and tiers start empty: describe every pool and
    // token again, through the recorder so the log and replay have them.
    for ev in l.describe.again(mb_types::now_us()) {
        let _ = l.emit.send(ev).await;
    }
    {
        let mut s = l.status.write().unwrap();
        s.engine.connected = true;
        s.engine.since = now_us();
        s.engine.queue_capacity = l.capacity;
    }
    let mut inbuf: Vec<u8> = Vec::with_capacity(64 * 1024);
    let mut chunk = vec![0u8; 64 * 1024];
    let mut heartbeat = tokio::time::interval(Duration::from_secs(1));
    let mut sent = 0u64;
    let mut synced = false;
    loop {
        tokio::select! {
            m = l.ctl_rx.recv() => {
                let Some(m) = m else { return Ok(()) };
                encode_into(&m, &mut out)?;
                wr.write_all(&out).await?;
                out.clear();
            }
            m = l.cmd_rx.recv() => {
                let Some(m) = m else { return Ok(()) };
                encode_into(&m, &mut out)?;
                wr.write_all(&out).await?;
                out.clear();
            }
            m = l.rx.recv() => {
                let Some(m) = m else { return Ok(()) };
                encode_into(&m, &mut out)?;
                sent += 1;
                while out.len() < 256 * 1024 {
                    match l.rx.try_recv() {
                        Ok(m) => { encode_into(&m, &mut out)?; sent += 1; }
                        Err(_) => break,
                    }
                }
                wr.write_all(&out).await?;
                out.clear();
            }
            _ = gen_rx.changed() => {
                for d in l.reg.defs() {
                    if sent_defs.get(&d.id) != Some(&d) {
                        sent_defs.insert(d.id, d.clone());
                        encode_into(&ToEngine::Instrument(d), &mut out)?;
                    }
                }
                let p = feed_plan(&l.reg);
                if p != plan {
                    plan = p;
                    encode_into(&ToEngine::Feed(plan.clone()), &mut out)?;
                }
                if !out.is_empty() { wr.write_all(&out).await?; out.clear(); }
            }
            n = rd.read(&mut chunk) => {
                let n = n?;
                if n == 0 { anyhow::bail!("engine closed the connection"); }
                inbuf.extend_from_slice(&chunk[..n]);
                let mut off = 0;
                while let Some((msg, used)) = decode_prefix::<FromEngine>(&inbuf[off..])? {
                    off += used;
                    match msg {
                        FromEngine::Forward(ev) => {
                            // Waits for the recorder rather than drop: the
                            // engine decided on this event, and the log is
                            // how replay finds it. A slow recorder backs up
                            // into the engine, which journals what doesn't
                            // fit.
                            if l.emit.send(ev).await.is_err() {
                                l.status.write().unwrap().engine.forwards_dropped += 1;
                            }
                        }
                        FromEngine::Policies(v) => {
                            if !synced {
                                synced = true;
                                match policy_sync(&l.store, &v).await {
                                    Ok(msgs) => {
                                        for m in msgs {
                                            encode_into(&m, &mut out)?;
                                        }
                                    }
                                    Err(e) => tracing::warn!(error = %e, "policy sync failed"),
                                }
                            }
                            l.status.write().unwrap().engine.policies = v;
                        }
                        FromEngine::Stats(st) => {
                            let f = &st.feed;
                            let (_, msgs, bytes, connects) = f.usage;
                            l.meter.add_ws(msgs, bytes, connects);
                            // The engine owns the vault stream while it is
                            // up, and while it is paused at the Helius daily
                            // budget: the brain's stream taking over then
                            // would spend past the budget. It takes over only
                            // when the engine's feed is down or off.
                            let live = engine_owns_stream(&f.state);
                            let was = l.feed_live.swap(live, Ordering::Relaxed);
                            let was_paused = l.status.read().unwrap().engine.stats.as_ref()
                                .is_some_and(|s| s.feed.state == "budget");
                            let paused = f.state == "budget";
                            // A (re)connected engine feed needs full balances
                            // to compose readings; so does the brain's stream
                            // when it takes over.
                            if live != was || (live && connects > 0) || paused != was_paused {
                                l.reseed.notify_one();
                            }
                            l.status.write().unwrap().engine.stats = Some(*st);
                        }
                        FromEngine::Hello { .. } => {}
                    }
                }
                inbuf.drain(..off);
                if !out.is_empty() { wr.write_all(&out).await?; out.clear(); }
            }
            _ = heartbeat.tick() => {
                encode_into(&ToEngine::Heartbeat { at: now_us() }, &mut out)?;
                wr.write_all(&out).await?;
                out.clear();
                let mut s = l.status.write().unwrap();
                s.engine.sent = sent;
                s.engine.dropped = l.dropped.load(Ordering::Relaxed);
                s.engine.queue_len = l.rx.len();
            }
        }
    }
}

/// Whether the engine's feed, in this state, owns the vault stream (the
/// brain's own stream then stands by).
pub fn engine_owns_stream(state: &str) -> bool {
    matches!(state, "up" | "budget")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Acceptance 7: the Helius budget pause is a pause for the whole vault
    /// stream, not a hand-over to the brain's.
    #[test]
    fn the_brain_stays_quiet_while_the_engine_is_paused_at_its_budget() {
        assert!(engine_owns_stream("up"));
        assert!(engine_owns_stream("budget"));
        assert!(!engine_owns_stream("down"));
        assert!(!engine_owns_stream("off"));
        assert!(!engine_owns_stream(""));
    }

    fn status(p: &Policy, state: PolicyState, reason: &str) -> PolicyStatus {
        PolicyStatus {
            name: p.name.clone(),
            version: p.version,
            hash: *blake3::hash(&p.canonical_bytes()).as_bytes(),
            state,
            reason: reason.into(),
            since: 0,
            open_positions: 0,
            entries_last_hour: 0,
            realized_pnl_today: 0.0,
        }
    }

    fn cmds(v: &[ToEngine]) -> Vec<String> {
        v.iter()
            .map(|m| match m {
                ToEngine::Policy { .. } => "load".to_string(),
                ToEngine::PolicyCmd { cmd, .. } => format!("{cmd:?}"),
                _ => "other".to_string(),
            })
            .collect()
    }

    /// On reconnect the engine is brought to the owner's wishes, both ways,
    /// but a suspension the engine made itself stays.
    #[test]
    fn sync_resumes_and_suspends_as_the_owner_last_asked() {
        let p = mb_engine::testkit::momentum();
        let active = vec![("active".to_string(), p.clone())];
        let suspended = vec![("suspended".to_string(), p.clone())];
        let by_owner = [status(&p, PolicyState::Suspended, "suspended by the owner")];
        let by_rule = [status(
            &p,
            PolicyState::Suspended,
            "invalidation rule 0 on 3: x > 1",
        )];
        let running = [status(&p, PolicyState::Active, "valid_from reached")];
        assert_eq!(cmds(&sync_cmds(&active, &by_owner)), vec!["Resume"]);
        assert!(sync_cmds(&active, &by_rule).is_empty());
        assert!(sync_cmds(&active, &running).is_empty());
        assert_eq!(cmds(&sync_cmds(&suspended, &running)).len(), 1);
        assert!(cmds(&sync_cmds(&suspended, &running))[0].starts_with("Suspend"));
        assert!(sync_cmds(&suspended, &by_owner).is_empty());
        assert_eq!(cmds(&sync_cmds(&active, &[])), vec!["load"]);
        assert_eq!(cmds(&sync_cmds(&[], &running)), vec!["Remove"]);
    }
}
