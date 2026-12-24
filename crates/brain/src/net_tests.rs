//! The brain's Solana paths against a fake node (crates/fakes): resolving
//! vaults, seeding and streaming balances, the standby reseed, and fee
//! calibration from swap events. No database is needed except for the one
//! calibration test that stores evidence (`MB_TEST_DATABASE_URL`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use mb_contracts::{Body, Event, PoolReserves, Source, ToEngine};
use mb_fakes::{FakeSolana, fixtures as fx};
use mb_perceive::solana::meter::UsageMeter;
use mb_perceive::solana::rpc::Rpc;
use mb_service::Status;
use mb_store::{EvidenceStore, Store};
use mb_types::InstrumentId;
use tokio::sync::{mpsc, watch};

use crate::registry::{PoolInfo, Shared};

const ID: InstrumentId = InstrumentId(7);
const BASE: u64 = 100_000_000_000_000;
const QUOTE: u64 = 80_000_000_000;

/// A store whose database is never there: writes fail fast, as when the
/// database is down, and the code under test carries on without evidence.
fn offline_store(dir: &std::path::Path) -> Store {
    let pg = sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(300))
        .connect_lazy("postgres://127.0.0.1:1/none")
        .unwrap();
    Store {
        pg: pg.clone(),
        evidence: EvidenceStore::new(pg, dir.join("evidence")),
    }
}

/// The fixture pool, hot, with its vaults unknown.
fn registry() -> Shared {
    let reg = Shared::new();
    {
        let mut r = reg.inner.write().unwrap();
        r.by_id.insert(
            ID,
            PoolInfo {
                id: ID,
                address: fx::POOL.into(),
                dex: "pumpswap".into(),
                symbol: "JELLY".into(),
                base_mint: fx::BASE_MINT.into(),
                quote_mint: fx::QUOTE_MINT.into(),
                base_decimals: Some(6),
                quote_decimals: Some(9),
                tier: "hot".into(),
                base_vault: None,
                quote_vault: None,
                tx_h1: 100,
                created_at: None,
                reserve_usd: None,
                volume_h24_usd: None,
            },
        );
        r.by_addr.insert(fx::POOL.into(), ID);
    }
    reg
}

/// A node holding the pool and its two vaults.
fn node() -> FakeSolana {
    let n = FakeSolana::start();
    n.set_account(fx::POOL, fx::PUMPSWAP_PROGRAM, fx::pool_account());
    n.set_token_amount(fx::BASE_VAULT, BASE);
    n.set_token_amount(fx::QUOTE_VAULT, QUOTE);
    n
}

struct Brain {
    reg: Shared,
    rx: mpsc::Receiver<Event>,
    _stop: watch::Sender<bool>,
    _dir: tempfile::TempDir,
}

fn start_solana(n: &FakeSolana, standby: bool) -> Brain {
    let dir = tempfile::tempdir().unwrap();
    let reg = registry();
    let (tx, rx) = mpsc::channel(1024);
    let (stop, stop_rx) = watch::channel(false);
    let meter = Arc::new(UsageMeter::default());
    let ctx = crate::solana::SolCtx {
        rpc: Rpc::new(n.url.clone()).with_meter(meter.clone()),
        ws_url: n.ws_url.clone(),
        reg: reg.clone(),
        store: offline_store(dir.path()),
        emit: tx,
        status: Arc::new(RwLock::new(Status::default())),
        meter,
        feed_live: Arc::new(AtomicBool::new(standby)),
        reseed: Arc::new(tokio::sync::Notify::new()),
    };
    tokio::spawn(crate::solana::run(ctx, stop_rx));
    Brain {
        reg,
        rx,
        _stop: stop,
        _dir: dir,
    }
}

impl Brain {
    /// The next event matching `f`, within 10 s.
    async fn next(&mut self, what: &str, f: impl Fn(&Event) -> bool) -> Event {
        let wait = async {
            loop {
                let ev = self.rx.recv().await.expect("the stream is running");
                if f(&ev) {
                    return ev;
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(10), wait)
            .await
            .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
    }

    async fn reserves(&mut self, source: Source) -> (Event, PoolReserves) {
        let ev = self
            .next("pool reserves", |e| {
                e.source == source && matches!(e.body, Body::PoolReserves(_))
            })
            .await;
        let Body::PoolReserves(r) = ev.body.clone() else {
            unreachable!()
        };
        (ev, r)
    }
}

async fn eventually(what: &str, f: impl Fn() -> bool) {
    let t = std::time::Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(10), "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The resolver reads the pool account for its vaults, seeds both
/// balances in one reading (with the pool's virtual reserves), subscribes
/// to the vaults, and streams changes; a dropped stream is a gap, and the
/// balances are read again.
#[tokio::test]
async fn resolves_seeds_and_streams_a_hot_pool() {
    let n = node();
    let mut b = start_solana(&n, false);
    let (ev, r) = b.reserves(Source::SolanaRpc).await;
    assert_eq!(ev.instrument, Some(ID));
    assert_eq!((r.base_raw, r.quote_raw), (BASE, QUOTE));
    assert_eq!(r.virtual_quote, fx::VIRTUAL_QUOTE as i64);
    assert!(r.price_quote.is_some_and(|p| p > 0.0));
    let info = b.reg.inner.read().unwrap().by_id[&ID].clone();
    assert_eq!(info.base_vault.unwrap().to_string(), fx::BASE_VAULT);
    assert_eq!(info.quote_vault.unwrap().to_string(), fx::QUOTE_VAULT);
    // Found by the smoke run: resolving vaults is a registry change, so
    // the engine link sends the engine's feed the pool at once.
    assert!(
        *b.reg.generation.borrow() >= 1,
        "the registry's generation moves when vaults are resolved"
    );
    eventually("both vaults subscribed", || n.subscribed().len() == 2).await;

    n.set_token_amount(fx::QUOTE_VAULT, QUOTE + 1_000_000_000);
    let (_, r) = b.reserves(Source::SolanaWs).await;
    assert_eq!((r.base_raw, r.quote_raw), (BASE, QUOTE + 1_000_000_000));
    assert_eq!(r.slot, n.slot());

    n.drop_connections();
    b.next(
        "a gap",
        |e| matches!(&e.body, Body::Gap(g) if g.feed == "solana_ws"),
    )
    .await;
    let (_, r) = b.reserves(Source::SolanaRpc).await;
    assert_eq!(
        r.quote_raw,
        QUOTE + 1_000_000_000,
        "read again after the gap"
    );
}

/// Phase 3 review #10: on standby (the engine's feed is up) the brain's
/// balances stop moving, so a pool whose virtual reserves change has its
/// vaults read again in the same pass: the reading it sends carries the
/// new virtual reserves with current balances and slot, not old ones the
/// engine would ignore.
#[tokio::test]
async fn on_standby_a_virtual_reserve_change_is_sent_with_current_balances() {
    let n = node();
    let mut b = start_solana(&n, true);
    let (_, r) = b.reserves(Source::SolanaRpc).await;
    assert_eq!((r.base_raw, r.quote_raw), (BASE, QUOTE));
    let first_slot = r.slot;

    // The chain moves on while the brain stands by.
    let v = fx::VIRTUAL_QUOTE + 2_500_000_000;
    n.set_account(
        fx::POOL,
        fx::PUMPSWAP_PROGRAM,
        fx::pool_account_with_virtual(v),
    );
    n.set_token_amount(fx::BASE_VAULT, BASE - 5_000_000_000);
    n.set_token_amount(fx::QUOTE_VAULT, QUOTE + 3_000_000_000);
    b.reg.bump();

    let (_, r) = b.reserves(Source::SolanaRpc).await;
    assert_eq!(r.virtual_quote, v as i64);
    assert_eq!(
        (r.base_raw, r.quote_raw),
        (BASE - 5_000_000_000, QUOTE + 3_000_000_000),
        "balances read in the same pass"
    );
    assert!(r.slot > first_slot);
    assert_eq!(r.slot, n.slot());
    assert!(n.subscribed().is_empty(), "standby subscribes to nothing");
}

struct Calib {
    ctl: mpsc::Receiver<ToEngine>,
    params: crate::engine_link::ParamsCache,
    status: Arc<RwLock<Status>>,
    _dir: tempfile::TempDir,
}

fn start_calibration(n: &FakeSolana, store: Option<Store>) -> Calib {
    let dir = tempfile::tempdir().unwrap();
    n.set_signatures(
        fx::POOL,
        vec![
            serde_json::json!({"signature": "failed", "err": {"InstructionError": [2, {"Custom": 6004}]}}),
            serde_json::json!({"signature": "other", "err": null}),
            serde_json::json!({"signature": "swap", "err": null}),
        ],
    );
    n.set_transaction("failed", fx::swap_transaction());
    n.set_transaction("other", fx::other_transaction());
    // The swap is a version-1 transaction: the fake refuses it, as a node
    // does, unless calibration asks for version 1.
    n.set_transaction("swap", fx::as_version_1(&fx::swap_transaction()));
    let (ctl_tx, ctl) = mpsc::channel(16);
    let params: crate::engine_link::ParamsCache = Default::default();
    let status = Arc::new(RwLock::new(Status::default()));
    tokio::spawn(crate::calibrate::run(crate::calibrate::Ctx {
        rpc: Rpc::new(n.url.clone()),
        reg: registry(),
        store: store.unwrap_or_else(|| offline_store(dir.path())),
        status: status.clone(),
        ctl: ctl_tx,
        params: params.clone(),
    }));
    Calib {
        ctl,
        params,
        status,
        _dir: dir,
    }
}

/// Fee rates come from the most recent successful transaction that carries
/// a swap event for the pool (a failed one is skipped, one without an
/// event is passed over), go to the engine and into the cache resent on
/// every connection. Needs a database for the evidence.
#[tokio::test]
async fn calibrates_fees_from_a_swap_event() {
    let Ok(url) = std::env::var("MB_TEST_DATABASE_URL") else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Store::connect(&url, dir.path()).await.unwrap();
    store.migrate().await.unwrap();
    let n = FakeSolana::start();
    let mut c = start_calibration(&n, Some(store));
    let msg = tokio::time::timeout(Duration::from_secs(10), c.ctl.recv())
        .await
        .expect("fees sent to the engine")
        .unwrap();
    let ToEngine::PoolParams(p) = msg else {
        panic!("expected PoolParams")
    };
    let (lp, protocol, creator) = fx::SELL_FEES_BPS;
    assert_eq!(p.id, ID);
    assert_eq!(
        (
            p.fees.lp as u64,
            p.fees.protocol as u64,
            p.fees.creator as u64
        ),
        (lp, protocol, creator)
    );
    assert_eq!(p.fees_source, "swap_event");
    assert_eq!(c.params.read().unwrap()[&ID].fees, p.fees);
    eventually("the feed up", || {
        c.status
            .read()
            .unwrap()
            .feeds
            .get("calibration")
            .is_some_and(|f| f.state == "up" && f.detail == "1 pools with known fees")
    })
    .await;
    let asked: Vec<String> = n
        .calls("getTransaction")
        .iter()
        .map(|p| p[0].as_str().unwrap().to_string())
        .collect();
    assert_eq!(asked, ["other", "swap"]);
    assert!(
        n.calls("getTransaction")
            .iter()
            .all(|p| p[1]["maxSupportedTransactionVersion"] == mb_types::MAX_TX_VERSION)
    );
}

/// A fee rate the engine prices with must trace to stored evidence: when
/// the evidence can't be stored, nothing is sent and the pool stays
/// uncalibrated (the engine refuses to trade it).
#[tokio::test]
async fn no_fees_are_sent_without_their_evidence() {
    let n = FakeSolana::start();
    let mut c = start_calibration(&n, None);
    eventually("the swap transaction read", || {
        n.calls("getTransaction").len() == 2
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(c.ctl.try_recv().is_err(), "nothing sent");
    assert!(c.params.read().unwrap().is_empty());
    eventually("the status line", || {
        c.status
            .read()
            .unwrap()
            .feeds
            .get("calibration")
            .is_some_and(|f| f.detail.starts_with("0 pools") && f.state == "down")
    })
    .await;
    let detail = c.status.read().unwrap().feeds["calibration"].detail.clone();
    assert!(
        detail.contains("failing: storing calibration evidence"),
        "{detail}"
    );
}

/// Each call reads one hot PumpSwap pool's own priority fees, pools in
/// turn, and sends them tagged with the pool.
#[tokio::test]
async fn priority_fees_are_read_per_pool_in_turn() {
    let n = node();
    let dir = tempfile::tempdir().unwrap();
    let reg = registry();
    {
        let mut r = reg.inner.write().unwrap();
        let p = r.by_id.get_mut(&ID).unwrap();
        p.base_vault = Some(fx::BASE_VAULT.parse().unwrap());
        p.quote_vault = Some(fx::QUOTE_VAULT.parse().unwrap());
        // A second hot pool without vaults isn't read.
        let mut other = p.clone();
        other.id = mb_types::InstrumentId(ID.0 + 1);
        other.address = "11111111111111111111111111111112".into();
        other.base_vault = None;
        r.by_id.insert(other.id, other);
    }
    let (tx, mut rx) = mpsc::channel(16);
    let meter = Arc::new(UsageMeter::default());
    let ctx = crate::solana::SolCtx {
        rpc: Rpc::new(n.url.clone()).with_meter(meter.clone()),
        ws_url: n.ws_url.clone(),
        reg,
        store: offline_store(dir.path()),
        emit: tx,
        status: Arc::new(RwLock::new(Status::default())),
        meter,
        feed_live: Arc::new(AtomicBool::new(true)),
        reseed: Arc::new(tokio::sync::Notify::new()),
    };
    let mut cursor = 0;
    for _ in 0..2 {
        crate::solana::pool_fees(&ctx, &mut cursor).await;
        let ev = rx.try_recv().expect("a reading");
        assert_eq!(ev.instrument, Some(ID), "the pool with vaults, every time");
        let Body::Network(s) = ev.body else {
            panic!("a network reading")
        };
        assert_eq!(
            (s.prio_fee_p50.is_some(), s.prio_fee_p90),
            (true, Some(50_000))
        );
        assert!(s.tps.is_none());
    }
    assert_eq!(ctx.status.read().unwrap().helius_calls_today, 2);
}
