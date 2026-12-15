//! The real `mb-engine` process, driven by a fake brain over the Unix
//! socket. Crash safety (Phase 3 acceptance 2): the engine is killed with
//! SIGKILL mid-trade, restarted on the same journal, and must rebuild its
//! positions with no duplicate fills. Also the kill switch's file.

use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use mb_contracts::exec::{FeeBps, PoolParams, Record, Side};
use mb_contracts::policy::*;
use mb_contracts::{
    Body, CONTRACT_VERSION, Event, InstrumentDef, InstrumentInfo, PoolReserves, PriceRef, Source,
    ToEngine, encode_into,
};
use mb_journal::{TailFrom, Tailer};
use mb_types::{InstrumentId, known, now_us};

const LAMPORTS: u64 = 1_000_000_000;

struct Engine {
    child: Child,
    socket: PathBuf,
    journal: PathBuf,
}

impl Engine {
    fn start(dir: &Path, fill_latency_ms: u64) -> Engine {
        let socket = dir.join("e.sock");
        let journal = dir.join("journal");
        let child = Command::new(env!("CARGO_BIN_EXE_mb-engine"))
            .env("MB_ENGINE_SOCKET", &socket)
            .env("MB_JOURNAL_DIR", &journal)
            .env("MB_MODELS_DIR", dir.join("models"))
            .env("MB_KILL_FILE", dir.join("KILL"))
            .env("MB_FILL_LATENCY_MS", fill_latency_ms.to_string())
            .env("MB_ENGINE_FEED", "0")
            .env_remove("HELIUS_API_KEY")
            .env_remove("MB_ENGINE_WS_URL")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("mb-engine starts");
        Engine {
            child,
            socket,
            journal,
        }
    }

    /// Connects as the brain: hello, the pool, its fees.
    fn connect(&self) -> UnixStream {
        let t = Instant::now();
        loop {
            if let Ok(s) = UnixStream::connect(&self.socket) {
                let mut s = s;
                send(
                    &mut s,
                    &[
                        ToEngine::Hello {
                            contract: CONTRACT_VERSION,
                            brain_started_at: now_us(),
                        },
                        ToEngine::Instrument(def()),
                        ToEngine::PoolParams(PoolParams {
                            id: InstrumentId(1),
                            fees: FeeBps {
                                lp: 25,
                                protocol: 5,
                                creator: 0,
                            },
                            fees_source: "swap_event".into(),
                            base_supply: 0,
                            at: now_us(),
                            sandwich_rate_bps: 0,
                        }),
                    ],
                );
                return s;
            }
            assert!(
                t.elapsed() < Duration::from_secs(10),
                "engine never listened"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn kill9(&mut self) {
        // SIGKILL: no shutdown code runs.
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn def() -> InstrumentDef {
    InstrumentDef {
        id: InstrumentId(1),
        pool: *known::USDC,
        base_mint: *known::USDC,
        quote_mint: *known::WSOL,
        base_decimals: 6,
        quote_decimals: 9,
        dex: "pumpswap".into(),
        symbol: "T1".into(),
    }
}

fn send(s: &mut UnixStream, msgs: &[ToEngine]) {
    let mut buf = vec![];
    for m in msgs {
        encode_into(m, &mut buf).unwrap();
    }
    s.write_all(&buf).unwrap();
}

fn event(seq: u64, instrument: Option<u32>, body: Body) -> ToEngine {
    let at = now_us();
    ToEngine::Event(Event {
        seq,
        event_time: at,
        available_at: at,
        source: Source::SolanaWs,
        instrument: instrument.map(InstrumentId),
        evidence: None,
        body,
    })
}

fn info(seq: u64) -> ToEngine {
    event(
        seq,
        Some(1),
        Body::Instrument(InstrumentInfo {
            def: def(),
            created_at: Some(now_us() - 86_400_000_000),
            tier: "hot".into(),
        }),
    )
}

fn sol(seq: u64) -> ToEngine {
    event(
        seq,
        None,
        Body::PriceRef(PriceRef {
            asset: *known::WSOL,
            usd: 200.0,
        }),
    )
}

fn reserves(seq: u64, slot: u64, quote_sol: u64) -> ToEngine {
    // Constant product around 100 SOL against 1e9 tokens.
    let k = 1_000_000_000_000_000u128 * (100 * LAMPORTS) as u128;
    let q = quote_sol * LAMPORTS;
    let b = (k / q as u128) as u64;
    event(
        seq,
        Some(1),
        Body::PoolReserves(PoolReserves {
            slot,
            base_raw: b,
            quote_raw: q,
            price_quote: Some((q as f64 / 1e9) / (b as f64 / 1e6)),
            virtual_quote: 0,
        }),
    )
}

fn policy() -> ToEngine {
    let p = Policy {
        contract: POLICY_CONTRACT,
        name: "crash".into(),
        version: 1,
        description: String::new(),
        mode: Mode::Paper,
        instruments: Selector::Tier("hot".into()),
        model: None,
        entry: "price_usd > 0".into(),
        exit: Exit {
            take_profit_pct: 10.0,
            stop_loss_pct: 50.0,
            max_hold_s: 3600,
            rule: String::new(),
        },
        size: Sizing {
            quote_per_trade: 0.5,
        },
        limits: Limits {
            max_positions: 1,
            max_notional_quote: 0.5,
            max_entries_per_hour: 1,
            max_slippage_bps: 500,
            min_liquidity_quote: 20.0,
            daily_loss_quote: 1.0,
        },
        invalidations: Invalidations {
            max_ref_gap_pct: 0.0,
            reserve_drop_pct: 0.0,
            reserve_drop_window_s: 60,
            rules: vec![],
        },
        latency_budget_ms: 60_000,
        valid_from: 0,
        expires_at: i64::MAX,
    };
    let hash = *blake3::hash(&p.canonical_bytes()).as_bytes();
    ToEngine::Policy {
        hash,
        policy: Box::new(p),
    }
}

fn records(journal: &Path) -> Vec<Record> {
    let mut t = Tailer::new(journal, TailFrom::Start).durable_only(false);
    let mut v = vec![];
    loop {
        let b = t.next_batch(10_000).unwrap();
        if b.is_empty() {
            return v;
        }
        v.extend(b.iter().map(|r| Record::decode(&r.payload).unwrap()));
    }
}

fn wait_for(journal: &Path, what: &str, f: impl Fn(&[Record]) -> bool) -> Vec<Record> {
    let t = Instant::now();
    loop {
        let r = records(journal);
        if f(&r) {
            return r;
        }
        assert!(
            t.elapsed() < Duration::from_secs(15),
            "timed out waiting for {what}; journal: {:?}",
            r.iter()
                .filter(|x| !matches!(x, Record::Inputs(_)))
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn fills(r: &[Record]) -> Vec<(u64, bool, String)> {
    r.iter()
        .filter_map(|x| match x {
            Record::Fill(f) => Some((f.intent, f.ok, f.failure.clone())),
            _ => None,
        })
        .collect()
}

fn buy_intents(r: &[Record]) -> Vec<u64> {
    r.iter()
        .filter_map(|x| match x {
            Record::Intent(i) if i.side == Side::Buy => Some(i.id),
            _ => None,
        })
        .collect()
}

fn starts(r: &[Record]) -> usize {
    r.iter()
        .filter(|x| matches!(x, Record::Start { .. }))
        .count()
}

/// Killed with a position open: the restart rebuilds it and the exit
/// still happens, once.
#[test]
fn sigkill_with_an_open_position() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = Engine::start(dir.path(), 200);
    let mut s = e.connect();
    send(&mut s, &[policy(), info(1), sol(2), reserves(3, 10, 100)]);
    // Ticks run the fill once it is due.
    let r = wait_for(&e.journal, "the entry's fill", |r| {
        fills(r).iter().any(|f| f.1)
    });
    let entry = buy_intents(&r);
    assert_eq!(entry.len(), 1);
    e.kill9();

    let e2 = Engine::start(dir.path(), 200);
    let mut s2 = e2.connect();
    // The price rises 20%: take profit.
    send(&mut s2, &[info(4), sol(5), reserves(6, 11, 110)]);
    let r = wait_for(&e2.journal, "the exit's outcome", |r| {
        r.iter().any(|x| matches!(x, Record::Outcome(_)))
    });
    assert_eq!(starts(&r), 2);
    assert_eq!(buy_intents(&r), entry, "no second entry");
    let ok: Vec<u64> = fills(&r).into_iter().filter(|f| f.1).map(|f| f.0).collect();
    let mut dedup = ok.clone();
    dedup.dedup();
    assert_eq!(ok, dedup, "no intent filled twice");
    assert_eq!(ok.len(), 2, "one entry fill, one exit fill");
    let outcomes = r
        .iter()
        .filter(|x| matches!(x, Record::Outcome(o) if o.exit_reason == "take_profit"))
        .count();
    assert_eq!(outcomes, 1);
}

/// Killed between the decision and its fill: the restart closes the entry
/// as failed, on record, and never fills it.
#[test]
fn sigkill_between_intent_and_fill() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = Engine::start(dir.path(), 5_000);
    let mut s = e.connect();
    send(&mut s, &[policy(), info(1), sol(2), reserves(3, 10, 100)]);
    let r = wait_for(&e.journal, "the entry's intent", |r| {
        !buy_intents(r).is_empty()
    });
    assert!(fills(&r).is_empty());
    let entry = buy_intents(&r)[0];
    e.kill9();

    let e2 = Engine::start(dir.path(), 5_000);
    let _s2 = e2.connect();
    let r = wait_for(&e2.journal, "the restart's record", |r| starts(r) == 2);
    let f = fills(&r);
    assert_eq!(f, vec![(entry, false, "engine_restart".to_string())]);
}

fn kills(r: &[Record]) -> Vec<(bool, String)> {
    r.iter()
        .filter_map(|x| match x {
            Record::Kill { engaged, by, .. } => Some((*engaged, by.clone())),
            _ => None,
        })
        .collect()
}

fn owner_kill(engaged: bool) -> ToEngine {
    ToEngine::Kill {
        engaged,
        flatten: false,
        by: "owner".into(),
    }
}

/// The kill file and the owner each hold the switch on: turning it off
/// takes both.
#[test]
fn the_kill_file_and_the_owner_both_hold_the_switch() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("KILL");
    std::fs::write(&file, "").unwrap();
    let e = Engine::start(dir.path(), 200);
    let mut s = e.connect();
    wait_for(&e.journal, "the file's kill", |r| {
        kills(r) == vec![(true, "kill file".to_string())]
    });
    // The owner's "off" does not release a switch the file holds.
    send(&mut s, &[owner_kill(false)]);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(kills(&records(&e.journal)).len(), 1);
    std::fs::remove_file(&file).unwrap();
    wait_for(&e.journal, "the release", |r| {
        kills(r).last() == Some(&(false, "kill file removed".to_string()))
    });
    // The owner turns it on; the file coming and going leaves it on.
    send(&mut s, &[owner_kill(true)]);
    wait_for(&e.journal, "the owner's kill", |r| {
        kills(r).last() == Some(&(true, "owner".to_string()))
    });
    std::fs::write(&file, "").unwrap();
    std::thread::sleep(Duration::from_millis(600));
    std::fs::remove_file(&file).unwrap();
    std::thread::sleep(Duration::from_millis(600));
    let k = kills(&records(&e.journal));
    assert!(k.last().unwrap().0, "{k:?}");
    assert_eq!(
        k.iter().filter(|x| x.1 == "kill file removed").count(),
        1,
        "{k:?}"
    );
}
