//! The recorder: the one place events enter the brain's history. It assigns
//! sequence numbers, keeps `available_at` monotonic, appends to the event log,
//! and fans out to the engine, API subscribers and the database writer.
//!
//! Runs on its own thread so file I/O never blocks the async runtime.

use std::collections::{BTreeMap, HashMap};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use mb_contracts::log::{LogWriter, segments};
use mb_contracts::{Body, Event, ToEngine};
use mb_features::replay::{for_each_in, hour_of_segment};
use mb_service::Status;
use mb_types::{Ts, now_us};
use tokio::sync::{broadcast, mpsc};

pub struct Outputs {
    pub engine: mpsc::Sender<ToEngine>,
    pub engine_connected: Arc<AtomicBool>,
    pub engine_dropped: Arc<AtomicU64>,
    pub api: broadcast::Sender<Arc<Event>>,
    pub db: mpsc::Sender<Event>,
    /// The feature engine, which must see every logged event in order.
    pub features: Option<std::sync::mpsc::Sender<Arc<Event>>>,
    pub describe: Describe,
}

/// The latest event describing each pool, token, asset and the network:
/// state that changes slowly and is sent only when it changes or every few
/// hours. A feature engine that starts later (the brain's after a restart,
/// the engine's after its own) would go without it for hours, so these are
/// recorded again at startup and whenever the engine connects. Recorded
/// again, not sent around the log, so replay and `mb sim verify` see them.
#[derive(Clone, Default)]
pub struct Describe(Arc<Mutex<HashMap<String, Event>>>);

/// How far back the log is read at startup: token info is refreshed every
/// 6 hours.
const DESCRIBE_LOOKBACK_H: i64 = 7;
/// Prices, network stats and market readings older than this are not
/// recorded again.
const DESCRIBE_PRICE_MAX_AGE_US: Ts = 600_000_000;

impl Describe {
    fn key(ev: &Event) -> Option<String> {
        match &ev.body {
            Body::Instrument(i) => Some(format!("i{}", i.def.id.0)),
            Body::TokenInfo(t) => t.mint.map(|m| format!("t{m}")),
            Body::Holders(h) => h.mint.map(|m| format!("h{m}")),
            Body::PriceRef(p) => Some(format!("p{}", p.asset)),
            // Network-wide, and each pool's own priority fees, separately.
            Body::Network(_) => Some(match ev.instrument {
                None => "n".into(),
                Some(id) => format!("n{}", id.0),
            }),
            Body::Regime(_) => Some("r".into()),
            // The latest hop quote per pair and size, for a (re)started engine.
            Body::Quote(q) => Some(format!("q{}>{}:{}", q.mint_in, q.mint_out, q.amount_in)),
            _ => None,
        }
    }

    /// Keeps `ev` if it is the newest for its key (by sequence number, so
    /// the startup read of the log never replaces what was recorded since).
    pub fn note(&self, ev: &Event) {
        if let Some(k) = Self::key(ev) {
            let mut m = self.0.lock().unwrap();
            if m.get(&k).is_none_or(|e| e.seq <= ev.seq) {
                m.insert(k, ev.clone());
            }
        }
    }

    /// Reads the end of the event log.
    pub fn load(&self, log_dir: &Path) -> anyhow::Result<()> {
        let segs = segments(log_dir)?;
        let Some(last) = segs.iter().filter_map(|p| hour_of_segment(p)).max() else {
            return Ok(());
        };
        for seg in segs {
            if hour_of_segment(&seg).is_some_and(|h| h > last - DESCRIBE_LOOKBACK_H) {
                for_each_in(&seg, |ev| {
                    self.note(&ev);
                    ControlFlow::Continue(())
                })?;
            }
        }
        Ok(())
    }

    /// Copies to record again, available now (observation times kept), in
    /// a stable order.
    pub fn again(&self, now: Ts) -> Vec<Event> {
        let mut v: Vec<(String, Event)> = self
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, e)| match &e.body {
                // A quote is repeated only while it may still be used.
                Body::Quote(q) => !q.is_stale(e.event_time, now),
                Body::PriceRef(_) | Body::Network(_) | Body::Regime(_) => {
                    now - e.available_at <= DESCRIBE_PRICE_MAX_AGE_US
                }
                _ => true,
            })
            .map(|(k, e)| (k.clone(), e.clone()))
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v.into_iter()
            .map(|(_, mut e)| {
                e.seq = 0;
                e.available_at = now;
                e
            })
            .collect()
    }
}

pub fn spawn(
    log_dir: PathBuf,
    mut rx: mpsc::Receiver<Event>,
    out: Outputs,
    status: Arc<RwLock<Status>>,
) -> anyhow::Result<std::thread::JoinHandle<()>> {
    let mut log = LogWriter::open(&log_dir)?;
    let last = log.resume()?;
    let resumed_at = log.last_available_at();
    for (seg, bytes) in log.repaired() {
        tracing::warn!(segment = %seg.display(), bytes, "event log had a torn tail; moved it aside and cut the segment back");
    }
    tracing::info!(last_seq = last, dir = %log_dir.display(), "event log opened");
    let h = std::thread::Builder::new()
        .name("recorder".into())
        .spawn(move || {
            let mut seq = last;
            let mut last_at = resumed_at.unwrap_or(i64::MIN);
            // A restart is a gap in every feed: record it before anything new.
            if let Some(prev) = resumed_at {
                let now = now_us();
                seq += 1;
                let gap = Event {
                    seq,
                    event_time: prev,
                    available_at: now.max(prev),
                    source: mb_contracts::Source::Derived,
                    instrument: None,
                    evidence: None,
                    body: mb_contracts::Body::Gap(mb_contracts::Gap {
                        feed: "brain".into(),
                        missing: None,
                        reason: format!(
                            "brain was not running for {:.1} s",
                            (now - prev).max(0) as f64 / 1e6
                        ),
                    }),
                };
                last_at = gap.available_at;
                if let Err(e) = log.append(&gap) {
                    tracing::error!(error = %e, "event log append failed");
                }
                let _ = out.db.try_send(gap.clone());
                let gap = Arc::new(gap);
                if let Some(f) = &out.features {
                    let _ = f.send(gap.clone());
                }
                let _ = out.api.send(gap);
            }
            let mut last_sync = Instant::now();
            // fsync runs on its own thread: a sync takes milliseconds and would
            // otherwise hold up every event behind it on the way to the engine.
            let (sync_tx, sync_rx) = std::sync::mpsc::sync_channel::<std::fs::File>(1);
            let syncer = std::thread::Builder::new()
                .name("log-sync".into())
                .spawn(move || {
                    for f in sync_rx {
                        if let Err(e) = f.sync_data() {
                            tracing::error!(error = %e, "event log sync failed");
                        }
                    }
                })
                .expect("log-sync thread");
            let mut pending_drop = 0u64;
            let mut by_kind: BTreeMap<String, u64> = BTreeMap::new();
            let mut events = 0u64;
            let mut clamped = 0u64;
            let mut db_dropped = 0u64;
            while let Some(first) = rx.blocking_recv() {
                let mut batch = vec![first];
                while batch.len() < 4096 {
                    match rx.try_recv() {
                        Ok(e) => batch.push(e),
                        Err(_) => break,
                    }
                }
                for mut ev in batch {
                    seq += 1;
                    ev.seq = seq;
                    if ev.available_at < last_at {
                        ev.available_at = last_at;
                        clamped += 1;
                    }
                    last_at = ev.available_at;
                    out.describe.note(&ev);
                    if let Err(e) = log.append(&ev) {
                        tracing::error!(error = %e, "event log append failed");
                    }
                    events += 1;
                    *by_kind.entry(ev.body.kind().to_string()).or_default() += 1;

                    if out.engine_connected.load(Ordering::Relaxed) {
                        if pending_drop > 0 {
                            match out.engine.try_send(ToEngine::Dropped {
                                count: pending_drop,
                                at: now_us(),
                            }) {
                                Ok(()) => pending_drop = 0,
                                Err(_) => pending_drop += 1,
                            }
                        }
                        if pending_drop == 0 {
                            if out.engine.try_send(ToEngine::Event(ev.clone())).is_err() {
                                pending_drop += 1;
                                out.engine_dropped.fetch_add(1, Ordering::Relaxed);
                            }
                        } else {
                            out.engine_dropped.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    if out.db.try_send(ev.clone()).is_err() {
                        db_dropped += 1;
                        if db_dropped.is_power_of_two() {
                            tracing::warn!(
                                db_dropped,
                                "database writer behind; events kept in the log only"
                            );
                        }
                    }
                    let ev = Arc::new(ev);
                    if let Some(f) = &out.features {
                        let _ = f.send(ev.clone());
                    }
                    let _ = out.api.send(ev);
                }
                if last_sync.elapsed() > Duration::from_secs(2) {
                    if let Ok(Some(f)) = log.flush_for_sync() {
                        let _ = sync_tx.try_send(f); // a sync still running covers this one
                    }
                    last_sync = Instant::now();
                } else {
                    let _ = log.flush();
                }
                if let Ok(mut s) = status.write() {
                    s.recorder.last_seq = seq;
                    s.recorder.events = events;
                    s.recorder.clamped = clamped;
                    s.recorder.by_kind = by_kind.clone();
                }
            }
            drop(sync_tx);
            let _ = syncer.join();
            let _ = log.sync();
            tracing::info!("recorder stopped");
        })?;
    Ok(h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_contracts::{Body, Gap, Source};

    fn ev(at: i64) -> Event {
        Event {
            seq: 0,
            event_time: at,
            available_at: at,
            source: Source::Derived,
            instrument: None,
            evidence: None,
            body: Body::Gap(Gap {
                feed: "t".into(),
                missing: None,
                reason: "t".into(),
            }),
        }
    }

    /// Review F5: a pool's own priority-fee reading doesn't replace the
    /// network-wide one (or another pool's) among what is re-recorded.
    #[test]
    fn pool_fee_readings_keep_their_own_place_beside_the_network_reading() {
        use mb_contracts::NetworkStat;
        let d = Describe::default();
        let net = |seq: u64, inst: Option<u32>, p90: u64| Event {
            seq,
            instrument: inst.map(mb_types::InstrumentId),
            body: Body::Network(NetworkStat {
                slot: 1,
                tps: Some(3000.0),
                prio_fee_p50: Some(1),
                prio_fee_p90: Some(p90),
            }),
            ..ev(1)
        };
        d.note(&net(1, None, 100));
        d.note(&net(2, Some(7), 900));
        d.note(&net(3, Some(8), 800));
        let m = d.0.lock().unwrap();
        assert_eq!(m.len(), 3);
        assert_eq!(m["n"].seq, 1, "the network-wide reading survives");
    }

    /// A full engine queue drops and counts instead of blocking, and the next
    /// message the engine receives tells it how many it missed.
    #[tokio::test(flavor = "multi_thread")]
    async fn full_engine_queue_drops_and_reports() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = mpsc::channel(1024);
        let (eng_tx, mut eng_rx) = mpsc::channel(4);
        let (db_tx, _db_rx) = mpsc::channel(1024);
        let (api_tx, _) = broadcast::channel(16);
        let connected = Arc::new(AtomicBool::new(true));
        let dropped = Arc::new(AtomicU64::new(0));
        let status = Arc::new(RwLock::new(Status::default()));
        let h = spawn(
            dir.path().into(),
            rx,
            Outputs {
                engine: eng_tx,
                engine_connected: connected,
                engine_dropped: dropped.clone(),
                api: api_tx,
                db: db_tx,
                features: None,
                describe: Describe::default(),
            },
            status.clone(),
        )
        .unwrap();

        for i in 0..100 {
            tx.send(ev(1_000 + i)).await.unwrap();
        }
        // Wait for the recorder to take everything (it must not block on the engine).
        for _ in 0..200 {
            if status.read().unwrap().recorder.events == 100 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert_eq!(
            status.read().unwrap().recorder.events,
            100,
            "recorder blocked on a full engine queue"
        );
        assert_eq!(dropped.load(Ordering::Relaxed), 96);

        // Drain what fitted, then send one more: the engine first hears about the drop.
        for _ in 0..4 {
            assert!(matches!(eng_rx.recv().await, Some(ToEngine::Event(_))));
        }
        tx.send(ev(2_000)).await.unwrap();
        match eng_rx.recv().await {
            Some(ToEngine::Dropped { count, .. }) => assert_eq!(count, 96),
            other => panic!("expected a Dropped notice, got {other:?}"),
        }
        assert!(matches!(eng_rx.recv().await, Some(ToEngine::Event(_))));
        drop(tx);
        h.join().unwrap();

        // The log kept all 101 events, numbered 1..=101.
        let mut seqs = vec![];
        for seg in mb_contracts::log::segments(dir.path()).unwrap() {
            let mut r = mb_contracts::log::SegmentReader::open(&seg).unwrap();
            while let Some(e) = r.next_event().unwrap() {
                seqs.push(e.seq);
            }
        }
        assert_eq!(seqs, (1..=101).collect::<Vec<_>>());
    }

    /// Restarting on an existing log records the downtime as a gap.
    #[tokio::test(flavor = "multi_thread")]
    async fn restart_records_a_gap() {
        let dir = tempfile::tempdir().unwrap();
        let run = |events: Vec<Event>| {
            let dir = dir.path().to_path_buf();
            async move {
                let (tx, rx) = mpsc::channel(16);
                let (eng_tx, _e) = mpsc::channel(16);
                let (db_tx, mut db_rx) = mpsc::channel(16);
                let (api_tx, _) = broadcast::channel(16);
                let status = Arc::new(RwLock::new(Status::default()));
                let h = spawn(
                    dir,
                    rx,
                    Outputs {
                        engine: eng_tx,
                        engine_connected: Arc::new(AtomicBool::new(false)),
                        engine_dropped: Arc::new(AtomicU64::new(0)),
                        api: api_tx,
                        db: db_tx,
                        features: None,
                        describe: Describe::default(),
                    },
                    status,
                )
                .unwrap();
                for e in events {
                    tx.send(e).await.unwrap();
                }
                drop(tx);
                h.join().unwrap();
                let mut out = vec![];
                while let Ok(e) = db_rx.try_recv() {
                    out.push(e);
                }
                out
            }
        };
        let first = run(vec![ev(1_000), ev(2_000)]).await;
        assert_eq!(first.len(), 2);
        let second = run(vec![ev(now_us())]).await;
        assert_eq!(second.len(), 2);
        match &second[0].body {
            Body::Gap(g) => assert_eq!(g.feed, "brain"),
            b => panic!("expected the restart gap first, got {b:?}"),
        }
        assert_eq!(second[0].seq, 3);
        assert_eq!(second[1].seq, 4);
    }
}

#[cfg(test)]
mod describe_tests {
    use super::*;
    use mb_contracts::{PoolReserves, PriceRef, Source, TokenInfo};
    use mb_types::known;

    fn ev(at: Ts, body: Body) -> Event {
        Event {
            seq: 1,
            event_time: at,
            available_at: at,
            source: Source::CoinGeckoRest,
            instrument: None,
            evidence: None,
            body,
        }
    }

    fn token(at: Ts, mint_authority: bool) -> Event {
        ev(
            at,
            Body::TokenInfo(TokenInfo {
                mint: Some(*known::USDC),
                mint_authority: Some(mint_authority),
                ..Default::default()
            }),
        )
    }

    fn sol(at: Ts, usd: f64) -> Event {
        ev(
            at,
            Body::PriceRef(PriceRef {
                asset: *known::WSOL,
                usd,
            }),
        )
    }

    /// The latest description per key, recorded again as new events; old
    /// prices and market readings are not.
    #[test]
    fn keeps_the_latest_description_and_skips_old_prices() {
        let t = 1_796_000_000_000_000;
        let d = Describe::default();
        d.note(&token(t, true));
        d.note(&token(t + 1, false));
        d.note(&sol(t, 200.0));
        d.note(&ev(t, Body::Regime(Default::default())));
        d.note(&ev(
            t,
            Body::PoolReserves(PoolReserves {
                slot: 1,
                base_raw: 1,
                quote_raw: 1,
                price_quote: None,
                virtual_quote: 0,
            }),
        ));
        let now = t + 60_000_000;
        let again = d.again(now);
        assert_eq!(again.len(), 3);
        assert!(again.iter().any(|e| matches!(e.body, Body::Regime(_))));
        assert!(again.iter().all(|e| e.seq == 0 && e.available_at == now));
        let (tok, tok_t) = again
            .iter()
            .find_map(|e| match &e.body {
                Body::TokenInfo(i) => Some((i.clone(), e.event_time)),
                _ => None,
            })
            .unwrap();
        assert_eq!(tok.mint_authority, Some(false));
        assert_eq!(tok_t, t + 1, "observation time kept");
        // An hour later the price and the market reading are too old to
        // repeat; the token is not.
        let later = d.again(t + 3_600_000_000);
        assert_eq!(later.len(), 1);
        assert!(matches!(later[0].body, Body::TokenInfo(_)));
    }

    /// A (re)started engine gets each hop quote again while it is valid.
    #[test]
    fn hop_quotes_are_repeated_only_while_valid() {
        let t = 1_796_000_000_000_000;
        let q = |amount_in: u64, at: Ts| {
            ev(
                at,
                Body::Quote(mb_contracts::ExternalQuote {
                    venue: mb_contracts::exec::Venue::Jupiter,
                    mint_in: *known::WSOL,
                    mint_out: *known::USDC,
                    amount_in,
                    amount_out: amount_in / 7,
                    min_out: amount_in / 8,
                    slippage_bps: 50,
                    context_slot: Some(1),
                    price_impact_pct: None,
                    route_label: "x".into(),
                    valid_for_us: 60_000_000,
                }),
            )
        };
        let d = Describe::default();
        d.note(&q(1_000_000_000, t));
        d.note(&q(1_000_000_000, t + 30_000_000));
        d.note(&q(5_000_000_000, t));
        let quotes = |now: Ts| {
            d.again(now)
                .into_iter()
                .filter(|e| matches!(e.body, Body::Quote(_)))
                .map(|e| e.event_time)
                .collect::<Vec<_>>()
        };
        // One per size, the latest; the 5 SOL quote goes stale first.
        assert_eq!(quotes(t + 50_000_000).len(), 2);
        assert_eq!(quotes(t + 70_000_000), vec![t + 30_000_000]);
        assert!(quotes(t + 100_000_000).is_empty());
    }

    #[test]
    fn rebuilds_from_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let t = 1_796_000_000_000_000;
        let mut w = LogWriter::open(dir.path()).unwrap();
        let mut e = token(t, true);
        w.append(&e).unwrap();
        e.seq = 2;
        e.available_at = t + 5;
        w.append(&e).unwrap();
        w.sync().unwrap();
        let d = Describe::default();
        d.load(dir.path()).unwrap();
        assert_eq!(d.again(t + 10).len(), 1);
    }
}
