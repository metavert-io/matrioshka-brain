//! Wallet Forensics' early-window tape (migration 9037) against a
//! real database and scripted scan answers built from answers recorded on
//! mainnet (21 Dec 2026, `fixtures/community/wallets/`; no network, no
//! keys):
//!
//! - off by default: nothing planned, nothing read;
//! - a graduate's two windows read page by page in the order the scan gives
//!   them, the rows, fingerprints and destinations stored, every answer kept
//!   as evidence, credits counted in the tape's allowance and the chain
//!   watch's day with the estimate given back, status and coverage;
//! - a failed read resumes from the stored cursor, rows read twice kept
//!   once;
//! - the tape's own cap and the chain watch's cap stop reading; the rest
//!   waits for the next day;
//! - windows too old to read are given up, said on the agenda, and coverage
//!   says so;
//! - priority: the screen's passes, then checked coins, then the fewest
//!   trades;
//! - evidence pruned with the tape;
//! - coins asked for (migration 9048, `forensics::request`): who may ask
//!   for how many, what costs nothing, the refusals; their windows read
//!   before all others, up to 7 days after graduation, from credits the
//!   automatic reading never uses; from asked to read to in a run.
//!
//! Needs `MB_TEST_DATABASE_URL` (skipped without it).

use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::forensics::request::{self, Asker, Refused};
use mb_service::community::live::{Reader, Script, Source};
use mb_service::community::wallets::job;
use mb_service::community::wallets::scan::{ScanScript, ScanSource};
use mb_service::community::wallets::{self, CREDITS_KIND, REQUESTED_KIND};
use mb_service::community::{Community, Config, Network, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community_wallets as store;
use mb_types::Pubkey;
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-wallets-tests-0123456789";
const MINT: &str = "CUBD9WPRQNaE9jisdnWSBcMutxk3Mu69fCSktZJY2dg5";
const POOL: &str = "4WcPhjb71PhbqTJBS5y2Gzbo2RDY9rhCG41BMt8X56Hn";
const CURVE: &str = "7PeKyxNsZFgF3bStZ8rmcStiv6b4C2mkvuYt6hNTB5ZP";
const GRADUATED: i64 = 1_797_782_191;

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_wal_{n:x}");
        let (head, _) = base.rsplit_once('/').expect("a database URL");
        let admin = format!("{head}/postgres");
        let mut conn = sqlx::PgConnection::connect(&admin).await.unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&mut conn)
            .await
            .unwrap();
        Some(Db {
            url: format!("{head}/{name}"),
            admin,
            name,
        })
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        let (admin, name) = (self.admin.clone(), self.name.clone());
        let _ = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                if let Ok(mut conn) = sqlx::PgConnection::connect(&admin).await {
                    let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
                        "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
                    )))
                    .execute(&mut conn)
                    .await;
                }
            })
        })
        .join();
    }
}

fn graduated() -> DateTime<Utc> {
    Utc.timestamp_opt(GRADUATED, 0).unwrap()
}

struct World {
    svc: Service,
    c: Arc<Community>,
    scans: Arc<ScanScript>,
    src: ScanSource,
    reader: Reader,
    _db: Db,
    _dir: tempfile::TempDir,
}

async fn world(chain_cap: i64) -> Option<World> {
    let db = Db::new().await?;
    let dir = tempfile::tempdir().unwrap();
    let st = Store::connect(&db.url, dir.path()).await.unwrap();
    st.migrate().await.unwrap();
    let gov = Arc::new(Governor::new(
        GovernorConfig {
            rpm: 600,
            daily_credits: 1000.0,
            monthly_floor: 0.0,
        },
        0.0,
    ));
    let cg = CoinGecko::new("", gov, st.clone())
        .with_urls(Some("http://127.0.0.1:1"), Some("ws://127.0.0.1:1"));
    let (tx, _) = tokio::sync::broadcast::channel(16);
    let svc = Service::new(
        st,
        cg,
        OWNER,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    let treasury = Pubkey::new([201; 32]).to_string();
    let c = Arc::new(Community::new(Config {
        mint: Pubkey::new([200; 32]).to_string(),
        network: Network::Mainnet,
        tiers: vec![],
        rpc_url: "http://127.0.0.1:1".into(),
        domain: "localhost:4361".into(),
        secret: b"0123456789abcdef0123456789abcdef".to_vec(),
        treasury: Some(treasury.clone()),
        exclude: parse_exclude(Some(&treasury), "").unwrap(),
        data_dir: dir.path().to_path_buf(),
        wallet_ttl: Duration::from_secs(30),
        pools_ttl: Duration::from_secs(600),
        rpc_backoff: Duration::from_millis(1),
    }));
    c.set_now(Some(graduated() + Span::minutes(20)));
    let reader = Reader::new(
        Source::Script(Arc::new(Script::default())),
        svc.store.pg.clone(),
        chain_cap,
    )
    .for_extras();
    let scans = Arc::new(ScanScript::default());
    let w = World {
        svc,
        c,
        src: ScanSource::Script(scans.clone()),
        scans,
        reader,
        _db: db,
        _dir: dir,
    };
    // The whole day's credits at once, but where the pace is tested.
    w.set("pace_head_h", json!(24)).await;
    Some(w)
}

impl World {
    fn pg(&self) -> &sqlx::PgPool {
        &self.svc.store.pg
    }

    async fn set(&self, key: &str, v: Value) {
        mb_store::mind::set_setting(self.pg(), &format!("community.wallets.{key}"), &v, "test")
            .await
            .unwrap();
    }

    async fn graduate(&self, mint: &str, pool: &str, at: DateTime<Utc>) {
        sqlx::query(
            "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, base_raw, quote_raw,
                 base_vault, quote_vault, lp_mint)
             VALUES ($1, $2, $3, 1, $4, 0, 0, 'bv', 'qv', 'lp')",
        )
        .bind(pool)
        .bind(mint)
        .bind(format!("sig-{pool}"))
        .bind(at)
        .execute(self.pg())
        .await
        .unwrap();
    }

    async fn pass(&self) -> job::Pass {
        job::pass(&self.svc, &self.c, &self.src, &self.reader, None)
            .await
            .unwrap()
    }

    async fn count(&self, table: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
            .fetch_one(self.pg())
            .await
            .unwrap()
    }

    async fn credits(&self) -> (i64, i64) {
        let day = self.c.now().date_naive();
        (
            mb_store::community_narratives::outside_count(self.pg(), day, CREDITS_KIND)
                .await
                .unwrap(),
            mb_store::community::chain_spent(self.pg(), day)
                .await
                .unwrap(),
        )
    }
}

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/tests/fixtures/community/wallets/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// A scan answer made of the recorded items `items` of a recorded answer,
/// stopping as said, at the cost said (the recorded items are real; how
/// they are split into answers is the test's).
fn page(
    name: &str,
    items: std::ops::Range<usize>,
    stopped: &str,
    cursor: Option<&str>,
    credits: i64,
) -> Value {
    let a = fixture(name)["answer"].clone();
    let data: Vec<Value> = a["data"].as_array().unwrap()[items].to_vec();
    json!({"data": data, "scan": {"stoppedOn": stopped, "creditsCharged": credits,
            "matchedTransactions": data.len()}, "paginationToken": cursor})
}

fn empty() -> Value {
    json!({"data": [], "scan": {"stoppedOn": "windowEnd", "creditsCharged": 11}})
}

#[tokio::test]
async fn the_tape_is_off_until_the_owner_turns_it_on() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.graduate(MINT, POOL, graduated()).await;
    let p = w.pass().await;
    assert_eq!(p, job::Pass::default());
    assert!(w.scans.calls().is_empty());
    assert_eq!(w.count("community_wallet_windows").await, 0);
    let s = wallets::status(&w.svc, &w.c).await.unwrap();
    assert_eq!(
        (s["on"].clone(), s["state"].clone()),
        (json!(false), json!("off"))
    );
}

#[tokio::test]
async fn a_graduates_windows_are_read_page_by_page_with_evidence_and_credits() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.graduate(MINT, POOL, graduated()).await;
    w.scans.answer(
        POOL,
        None,
        page("scan-pool-4Wc.json", 0..3, "limit", Some("P1"), 11),
    );
    w.scans.answer(
        POOL,
        Some("P1"),
        page("scan-pool-4Wc.json", 3..6, "windowEnd", None, 12),
    );
    w.scans.answer(
        CURVE,
        None,
        page("scan-curve-7Pe.json", 0..4, "windowEnd", None, 11),
    );
    let p = w.pass().await;
    assert_eq!((p.planned, p.pages, p.swaps, p.finished), (2, 3, 10, 2));
    assert_eq!(p.stopped, None);

    // The scans asked: the curve's last 5 minutes (the graduation's second
    // in), then the pool's first 15, the second page from the cursor.
    let calls = w.scans.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0]["address"], CURVE);
    assert_eq!(
        calls[0]["time"],
        json!({"gte": GRADUATED - 300, "lt": GRADUATED + 1})
    );
    assert_eq!(
        calls[0]["match"]["programs"][0]["programId"],
        "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"
    );
    assert_eq!(calls[1]["address"], POOL);
    assert_eq!(
        calls[1]["time"],
        json!({"gte": GRADUATED, "lt": GRADUATED + 900})
    );
    assert!(calls[1].get("paginationToken").is_none());
    assert_eq!(calls[2]["paginationToken"], "P1");

    // Rows: 6 PumpSwap swaps and 4 curve trades, one fingerprint each.
    assert_eq!(w.count("community_wallet_swaps").await, 10);
    assert_eq!(w.count("community_wallet_fingerprints").await, 10);
    let venues: Vec<(String, i64)> =
        sqlx::query_as("SELECT venue, count(*) FROM community_wallet_swaps GROUP BY 1 ORDER BY 1")
            .fetch_all(w.pg())
            .await
            .unwrap();
    assert_eq!(
        venues,
        vec![("curve".to_string(), 4), ("pumpswap".to_string(), 6)]
    );
    let tip: (String, Option<i64>) = sqlx::query_as(
        "SELECT dest, lamports FROM community_wallet_destinations WHERE kind = 'tip'",
    )
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!(
        tip,
        (
            "DfXygSm4jCyNCybVYYK6DwvWqjKee8pbDmJGcLWNDXjh".to_string(),
            Some(100_000)
        )
    );

    // Each window done, every answer kept and readable, every row citing one.
    for (kind, n) in [(store::POOL_FIRST, 2), (store::CURVE_LAST, 1)] {
        let win = store::window(w.pg(), MINT, kind).await.unwrap().unwrap();
        assert_eq!(
            (win.state.as_str(), win.requests, win.cursor.as_deref()),
            ("done", n, None)
        );
        let ev = job::window_evidence(&w.svc, MINT, kind).await.unwrap();
        assert_eq!(ev.len(), n as usize);
        for h in ev {
            let bytes: Vec<u8> = (0..32)
                .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap())
                .collect();
            let raw = w
                .svc
                .store
                .evidence
                .read(&bytes.try_into().unwrap())
                .await
                .unwrap();
            let v: Value = serde_json::from_slice(&raw).unwrap();
            assert!(v["request"]["address"].is_string());
            assert!(v["transactions"][0]["transaction"]["signatures"][0].is_string());
            // Logs and balances are left out; the inner instructions stay.
            assert!(v["transactions"][0]["meta"].get("logMessages").is_none());
            assert!(v["transactions"][0]["meta"]["innerInstructions"].is_array());
        }
    }
    let uncited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM community_wallet_swaps s WHERE NOT EXISTS
             (SELECT 1 FROM evidence e WHERE e.hash = s.evidence)",
    )
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!(uncited, 0);

    // 11 + 12 + 11 credits, in the tape's allowance and the chain watch's
    // day (each request charged 20 first, the rest given back).
    assert_eq!(w.credits().await, (34, 34));
    let s = wallets::status(&w.svc, &w.c).await.unwrap();
    assert_eq!(s["state"], "reading");
    assert_eq!(s["today"]["windows_read"], 2);
    assert_eq!(s["today"]["swaps"], 10);
    assert_eq!(s["today"]["credits"], 34);
    assert_eq!(s["backlog"], json!({"ready": 0, "waiting": 0}));
    let cov = store::coverage(w.pg(), &[MINT.to_string(), "other".to_string()])
        .await
        .unwrap();
    assert_eq!(cov.len(), 2);
    assert!(cov.iter().all(|c| c.state == "done"));
    // A second pass reads nothing more.
    assert_eq!(w.pass().await.pages, 0);
    assert_eq!(w.scans.calls().len(), 3);
}

/// A graduation's logs are cut, and nothing is missing for it: its window
/// is complete, and so are the windows counted with a gap for it before
/// (looked at again from the kept answers, no read). A real gap stays.
#[tokio::test]
async fn a_graduations_cut_logs_leave_its_window_complete() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    let path = format!(
        "{}/tests/fixtures/community/wallets/graduation-cut.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let tx: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let with = |tx: &Value| {
        let mut p = page("scan-pool-4Wc.json", 0..3, "windowEnd", None, 11);
        p["data"]
            .as_array_mut()
            .unwrap()
            .push(json!({"signature": tx["transaction"]["signatures"][0], "rawTransaction": tx}));
        p
    };
    w.graduate(MINT, POOL, graduated()).await;
    w.scans.answer(POOL, None, with(&tx));
    assert_eq!(w.pass().await.finished, 1);
    let win = || async {
        let (complete, unread, transactions): (bool, i32, i32) = sqlx::query_as(
            "SELECT complete, unread, transactions FROM community_wallet_windows WHERE mint = $1",
        )
        .bind(MINT)
        .fetch_one(w.pg())
        .await
        .unwrap();
        (complete, unread, transactions)
    };
    assert_eq!(win().await, (true, 0, 4));

    // As it was counted before.
    sqlx::query("UPDATE community_wallet_windows SET unread = 1, transactions = 3")
        .execute(w.pg())
        .await
        .unwrap();
    assert_eq!(win().await, (false, 1, 3));
    let calls = w.scans.calls().len();
    assert_eq!(job::recheck(&w.svc).await.unwrap(), 1);
    assert_eq!(win().await, (true, 0, 4));
    assert_eq!(job::recheck(&w.svc).await.unwrap(), 0);
    assert_eq!(w.scans.calls().len(), calls, "nothing is read for it");

    // Without its events' copies the same transaction is a gap, and stays.
    let mut bare = tx.clone();
    bare["meta"]["innerInstructions"] = json!([]);
    let mint = Pubkey::new([7; 32]).to_string();
    let pool = Pubkey::new([8; 32]).to_string();
    w.graduate(&mint, &pool, graduated()).await;
    w.scans.answer(&pool, None, with(&bare));
    assert_eq!(w.pass().await.finished, 1);
    assert_eq!(job::recheck(&w.svc).await.unwrap(), 0);
    let gaps = store::gaps(w.pg()).await.unwrap();
    assert_eq!(gaps.len(), 1);
    assert_eq!((gaps[0].mint.as_str(), gaps[0].unread), (mint.as_str(), 1));
}

#[tokio::test]
async fn a_failed_read_resumes_from_its_cursor_and_rows_read_twice_are_kept_once() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    w.graduate(MINT, POOL, graduated()).await;
    w.scans.answer(
        POOL,
        None,
        page("scan-pool-4Wc.json", 0..3, "limit", Some("P1"), 11),
    );
    w.scans.fail(POOL, Some("P1"), "connection reset");
    // The resumed page overlaps the first (item 2 again).
    w.scans.answer(
        POOL,
        Some("P1"),
        page("scan-pool-4Wc.json", 2..6, "windowEnd", None, 12),
    );
    let p = w.pass().await;
    assert_eq!(p.pages, 1);
    assert!(p.stopped.as_deref().unwrap().contains("connection reset"));
    let win = store::window(w.pg(), MINT, store::POOL_FIRST)
        .await
        .unwrap()
        .unwrap();
    // An outage: noted, not counted against the window, backing off.
    assert_eq!(
        (
            win.state.as_str(),
            win.cursor.as_deref(),
            win.errors,
            win.outages
        ),
        ("reading", Some("P1"), 0, 1)
    );
    assert!(win.retry_at.is_some());
    assert_eq!(
        wallets::status(&w.svc, &w.c).await.unwrap()["state"],
        "failing"
    );
    // The failed request cost nothing.
    assert_eq!(w.credits().await, (11, 11));
    // Not again before its back-off is over.
    assert_eq!(w.pass().await.pages, 0);
    w.c.set_now(Some(graduated() + Span::minutes(22)));

    let p = w.pass().await;
    assert_eq!((p.pages, p.finished), (1, 1));
    let win = store::window(w.pg(), MINT, store::POOL_FIRST)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((win.state.as_str(), win.swaps, win.errors), ("done", 7, 0));
    // Item 2 was read twice; it is stored once.
    assert_eq!(w.count("community_wallet_swaps").await, 6);
    assert_eq!(w.count("community_wallet_fingerprints").await, 6);
    assert_eq!(w.credits().await, (23, 23));
}

/// Review F2: an outage never gives a window up (it backs off); refusals
/// about the window do, after five; a given-up window is tried again after
/// its cool-down while its graduate is young enough.
#[tokio::test]
async fn outages_back_off_refusals_give_up_and_given_up_windows_come_back() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    w.graduate(MINT, POOL, graduated()).await;
    let mut t = graduated() + Span::minutes(20);
    for _ in 0..(job::GIVE_UP + 2) {
        w.scans.fail(POOL, None, "connection reset");
    }
    for _ in 0..job::GIVE_UP {
        w.scans.refuse(POOL, None, "invalid paginationToken");
    }
    w.scans.answer(POOL, None, empty());
    for _ in 0..(job::GIVE_UP + 2) {
        w.c.set_now(Some(t));
        assert_eq!(w.pass().await.pages, 0);
        t += Span::minutes(31);
    }
    let win = store::window(w.pg(), MINT, store::POOL_FIRST)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (win.state.as_str(), win.errors, win.outages),
        ("pending", 0, 7)
    );
    for _ in 0..job::GIVE_UP {
        w.c.set_now(Some(t));
        w.pass().await;
        t += Span::minutes(31);
    }
    let win = store::window(w.pg(), MINT, store::POOL_FIRST)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((win.state.as_str(), win.errors), ("failed", job::GIVE_UP));
    assert!(!win.complete);
    // Refusals and outages cost nothing.
    assert_eq!(w.credits().await.0, 0);
    // Given up, it waits out its cool-down, then is read.
    w.c.set_now(Some(t));
    assert_eq!(w.pass().await.pages, 0);
    w.c.set_now(Some(t + Span::seconds(job::FAILED_COOLDOWN_S)));
    let p = w.pass().await;
    assert_eq!((p.pages, p.finished), (1, 1));
    let win = store::window(w.pg(), MINT, store::POOL_FIRST)
        .await
        .unwrap()
        .unwrap();
    assert!(win.complete);
}

#[tokio::test]
async fn the_tapes_cap_stops_reading_and_the_rest_waits_for_the_next_day() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    w.set("daily_credits", json!(25)).await;
    w.set("request_credits", json!(0)).await;
    w.graduate(MINT, POOL, graduated()).await;
    w.scans.answer(
        POOL,
        None,
        page("scan-pool-4Wc.json", 0..3, "limit", Some("P1"), 11),
    );
    w.scans.answer(
        POOL,
        Some("P1"),
        page("scan-pool-4Wc.json", 3..6, "windowEnd", None, 12),
    );
    let p = w.pass().await;
    assert_eq!(p.pages, 1);
    assert_eq!(
        p.stopped.as_deref(),
        Some("today's credits for the tape are used")
    );
    assert_eq!(w.credits().await, (11, 11));
    let s = wallets::status(&w.svc, &w.c).await.unwrap();
    assert_eq!(s["state"], "paused");
    assert_eq!(s["backlog"]["ready"], 1);
    // The next UTC day it finishes.
    w.c.set_now(Some(graduated() + Span::hours(14)));
    let p = w.pass().await;
    assert_eq!((p.pages, p.finished), (1, 1));
    assert_eq!(w.credits().await, (12, 12));
    assert_eq!(w.count("community_wallet_swaps").await, 6);
}

#[tokio::test]
async fn the_days_credits_are_spread_over_it_and_asked_for_coins_never_wait() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    // 48 automatic credits: 2 an hour, two hours ahead.
    w.set("daily_credits", json!(68)).await;
    w.set("request_credits", json!(20)).await;
    w.set("pace_head_h", json!(2)).await;
    let midnight = (graduated() + Span::days(1))
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc();
    for n in 1..=3 {
        let (mint, pool) = (key(n), key(100 + n));
        w.graduate(&mint, &pool, midnight - Span::hours(2)).await;
        w.scans.answer(&pool, None, empty());
    }
    // 00:00: 4 of them, too few for a read. Waiting, not used up.
    w.c.set_now(Some(midnight));
    let p = w.pass().await;
    assert_eq!((p.pages, p.paced, p.stopped), (0, true, None));
    let s = wallets::status(&w.svc, &w.c).await.unwrap();
    assert_eq!(s["state"], "waiting");
    // A coin asked for is read at once.
    let (asked, _) = w.coin(4, Span::hours(1)).await;
    w.ask(&asked, &holder("wallet-1")).await.unwrap();
    assert_eq!(w.pass().await.finished, 1);
    // By the evening every one was; each only once the hours had paid it.
    let mut done = vec![];
    for h in 1..24 {
        w.c.set_now(Some(midnight + Span::hours(h)));
        done.push(w.pass().await.finished);
    }
    assert_eq!(done.iter().sum::<usize>(), 3, "{done:?}");
    assert!(done.iter().all(|n| *n <= 1), "{done:?}");
}

#[tokio::test]
async fn the_chain_watchs_cap_stops_the_tape_too() {
    // The chain watch's day is 30 credits; the tape, a background extra,
    // may bring it to 70% of that (21).
    let Some(w) = world(30).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    w.graduate(MINT, POOL, graduated()).await;
    w.scans.answer(
        POOL,
        None,
        page("scan-pool-4Wc.json", 0..3, "limit", Some("P1"), 11),
    );
    w.scans.answer(
        POOL,
        Some("P1"),
        page("scan-pool-4Wc.json", 3..6, "windowEnd", None, 12),
    );
    let p = w.pass().await;
    assert_eq!(p.pages, 1);
    assert_eq!(
        p.stopped.as_deref(),
        Some("today's Solana reading allowance is used")
    );
    // The refused request's share of the tape's allowance was given back.
    assert_eq!(w.credits().await, (11, 11));
    let win = store::window(w.pg(), MINT, store::POOL_FIRST)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (win.state.as_str(), win.cursor.as_deref()),
        ("reading", Some("P1"))
    );
}

#[tokio::test]
async fn windows_too_old_to_read_are_given_up_and_the_agenda_says_so() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("daily_credits", json!(0)).await;
    w.graduate(MINT, POOL, graduated()).await;
    let p = w.pass().await;
    assert_eq!((p.planned, p.pages), (2, 0));
    assert_eq!(
        p.stopped.as_deref(),
        Some("today's credits for the tape are used")
    );
    w.c.set_now(Some(graduated() + Span::hours(49)));
    let p = w.pass().await;
    assert_eq!(p.skipped, 2);
    let cov = store::coverage(w.pg(), &[MINT.to_string()]).await.unwrap();
    assert!(cov.iter().all(|c| c.state == "skipped" && c.swaps == 0));
    let (kind, reason): (String, String) =
        sqlx::query_as("SELECT kind, reason FROM agenda WHERE subject = 'wallets:tape'")
            .fetch_one(w.pg())
            .await
            .unwrap();
    assert_eq!(kind, "wallets_tape_missed");
    assert!(reason.contains("2 graduate windows") && reason.contains("missing, not quiet"));
    let s = wallets::status(&w.svc, &w.c).await.unwrap();
    assert_eq!(s["today"]["skipped"], 2);
}

#[tokio::test]
async fn screen_passes_come_first_then_checked_coins_then_the_fewest_trades() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    let t = graduated();
    let coins = ["many", "few", "checked", "passed"];
    for (i, n) in coins.iter().enumerate() {
        w.graduate(
            &format!("mint-{n}"),
            &format!("pool-{n}"),
            t + Span::seconds(i as i64),
        )
        .await;
        w.scans.answer(&format!("pool-{n}"), None, empty());
    }
    for (n, trades) in [
        ("many", 500),
        ("few", 20),
        ("checked", 900),
        ("passed", 900),
    ] {
        sqlx::query(
            "INSERT INTO community_looks (pool, stage, at, facts) VALUES ($1, '15m', $2, $3)",
        )
        .bind(format!("pool-{n}"))
        .bind(t + Span::minutes(15))
        .bind(json!({"trades": trades}))
        .execute(w.pg())
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO screens (pool, mint, at, config_hash, pass, rules, facts)
         VALUES ('pool-passed', 'mint-passed', $1, 'h', true, '[]', '{}')",
    )
    .bind(t + Span::minutes(15))
    .execute(w.pg())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO community_checks (mint, at, result) VALUES ('mint-checked', $1, '{}')",
    )
    .bind(t + Span::minutes(16))
    .execute(w.pg())
    .await
    .unwrap();
    let p = w.pass().await;
    assert_eq!(p.pages, 4);
    let order: Vec<String> = w
        .scans
        .calls()
        .iter()
        .map(|c| c["address"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        order,
        vec!["pool-passed", "pool-checked", "pool-few", "pool-many"]
    );
}

#[tokio::test]
async fn evidence_goes_with_the_tape_after_sixty_days() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    w.graduate(MINT, POOL, graduated()).await;
    w.scans.answer(
        POOL,
        None,
        page("scan-pool-4Wc.json", 0..6, "windowEnd", None, 11),
    );
    assert_eq!(w.pass().await.pages, 1);
    let ev = job::window_evidence(&w.svc, MINT, store::POOL_FIRST)
        .await
        .unwrap();
    assert_eq!(ev.len(), 1);
    assert_eq!(
        job::prune(&w.svc, graduated() + Span::days(30))
            .await
            .unwrap(),
        0
    );
    // Review F10: not while a row could still cite it (the tape keeps 60
    // days by daily chunks), only after.
    assert_eq!(
        job::prune(&w.svc, graduated() + Span::days(61))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        job::prune(&w.svc, graduated() + Span::days(63))
            .await
            .unwrap(),
        1
    );
    let left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM evidence WHERE endpoint = 'parsed-events/scan'")
            .fetch_one(w.pg())
            .await
            .unwrap();
    assert_eq!(left, 0);
    assert!(
        job::window_evidence(&w.svc, MINT, store::POOL_FIRST)
            .await
            .unwrap()
            .is_empty()
    );
    // The coverage record stays.
    let cov = store::coverage(w.pg(), &[MINT.to_string()]).await.unwrap();
    assert_eq!(cov[0].state, "done");
}

/// Review F1: one transaction read by two windows (two coins' pools) keeps
/// both swaps and both coins' fingerprints.
#[tokio::test]
async fn a_transaction_two_windows_read_keeps_both_swaps() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    const POOL2: &str = "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu";
    const MINT2: &str = "8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD";
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    w.graduate(MINT, POOL, graduated()).await;
    w.graduate(MINT2, POOL2, graduated()).await;
    let tx = two_pool_tx(POOL2);
    let answer = json!({"data": [{"rawTransaction": tx}], "scan": {"stoppedOn": "windowEnd", "creditsCharged": 11}});
    w.scans.answer(POOL, None, answer.clone());
    w.scans.answer(POOL2, None, answer);
    assert_eq!(w.pass().await.pages, 2);
    let swaps: Vec<(String, i16)> =
        sqlx::query_as("SELECT mint, ix FROM community_wallet_swaps ORDER BY ix")
            .fetch_all(w.pg())
            .await
            .unwrap();
    assert_eq!(swaps, vec![(MINT.to_string(), 0), (MINT2.to_string(), 1)]);
    assert_eq!(w.count("community_wallet_fingerprints").await, 2);
}

/// The first recorded pool transaction with a copy of its swap event on
/// another pool (a transaction swapping on two pools).
fn two_pool_tx(pool: &str) -> Value {
    let mut tx = fixture("scan-pool-4Wc.json")["answer"]["data"][0]["rawTransaction"].clone();
    for g in tx["meta"]["innerInstructions"].as_array_mut().unwrap() {
        let ixs = g["instructions"].as_array_mut().unwrap();
        let tag = [0xe4u8, 0x45, 0xa5, 0x2e, 0x51, 0xcb, 0x9a, 0x1d];
        let Some(at) = ixs.iter().position(|ix| {
            ix["data"]
                .as_str()
                .and_then(|d| bs58::decode(d).into_vec().ok())
                .is_some_and(|d| d.get(..8) == Some(&tag[..]))
        }) else {
            continue;
        };
        let mut data = bs58::decode(ixs[at]["data"].as_str().unwrap())
            .into_vec()
            .unwrap();
        let key = bs58::decode(pool).into_vec().unwrap();
        data[16 + 112..16 + 144].copy_from_slice(&key);
        let mut copy = ixs[at].clone();
        copy["data"] = json!(bs58::encode(data).into_string());
        ixs.insert(at + 1, copy);
        return tx;
    }
    panic!("no self-CPI event");
}

/// Review F6: storing a paid answer that fails counts against the window
/// (it isn't bought again pass after pass), and its credits stay spent.
#[tokio::test]
async fn a_paid_answer_that_cant_be_stored_counts_against_the_window() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    w.graduate(MINT, POOL, graduated()).await;
    w.scans.answer(
        POOL,
        None,
        page("scan-pool-4Wc.json", 0..6, "windowEnd", None, 11),
    );
    let dir = w.svc.store.evidence.dir().to_path_buf();
    std::fs::create_dir_all(&dir).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let p = w.pass().await;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(p.pages, 0);
    assert!(p.stopped.unwrap().contains("storing a paid answer failed"));
    let win = store::window(w.pg(), MINT, store::POOL_FIRST)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (win.state.as_str(), win.errors, win.outages),
        ("pending", 1, 0)
    );
    assert_eq!(w.credits().await, (11, 11));
    assert_eq!(w.count("community_wallet_swaps").await, 0);
}

/// Review F7: an answer Helius billed that can't be read stays spent; a
/// cost past the estimate is recorded even past the caps.
#[tokio::test]
async fn what_helius_billed_is_always_counted() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    w.set("daily_credits", json!(21)).await;
    w.set("request_credits", json!(0)).await;
    w.graduate(MINT, POOL, graduated()).await;
    w.scans
        .answer(POOL, None, json!({"scan": {"stoppedOn": "windowEnd"}}));
    w.scans.answer(
        POOL,
        None,
        page("scan-pool-4Wc.json", 0..6, "windowEnd", None, 25),
    );
    let p = w.pass().await;
    assert!(p.stopped.unwrap().contains("unreadable"));
    assert_eq!(w.credits().await, (20, 20));
    let win = store::window(w.pg(), MINT, store::POOL_FIRST)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(win.errors, 1);
    // The next day: charged 25 against an estimate of 20 and a cap of 21.
    w.c.set_now(Some(graduated() + Span::hours(14)));
    let p = w.pass().await;
    assert_eq!(p.pages, 1);
    assert_eq!(w.credits().await, (25, 25));
}

/// Review F9: the agenda says the day's total of windows given up, and the
/// numbers behind it, not one pass's.
#[tokio::test]
async fn the_agenda_reports_the_days_total_of_missed_windows() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("daily_credits", json!(0)).await;
    w.graduate(MINT, POOL, graduated()).await;
    w.graduate("mint-later", "pool-later", graduated() + Span::hours(1))
        .await;
    w.c.set_now(Some(graduated() + Span::hours(1) + Span::minutes(20)));
    assert_eq!(w.pass().await.planned, 3);
    w.c.set_now(Some(graduated() + Span::hours(49)));
    assert_eq!(w.pass().await.skipped, 2);
    w.c.set_now(Some(graduated() + Span::hours(50) + Span::minutes(5)));
    assert_eq!(w.pass().await.skipped, 1);
    let reason: String =
        sqlx::query_scalar("SELECT reason FROM agenda WHERE subject = 'wallets:tape'")
            .fetch_one(w.pg())
            .await
            .unwrap();
    assert!(
        reason.contains("today 3 graduate windows were given up"),
        "{reason}"
    );
    assert!(reason.contains("used 0 of its 0 credits"), "{reason}");
}

/// Review F10: each day is sealed (its per-wallet figures kept as evidence)
/// before its swaps and answers go, and the seal outlives them.
#[tokio::test]
async fn days_are_sealed_before_their_evidence_goes() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    w.graduate(MINT, POOL, graduated()).await;
    w.scans.answer(
        POOL,
        None,
        page("scan-pool-4Wc.json", 0..6, "windowEnd", None, 11),
    );
    assert_eq!(w.pass().await.pages, 1);
    assert_eq!(
        job::seal(&w.svc, graduated() + Span::days(5))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        job::seal(&w.svc, graduated() + Span::days(11))
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        job::seal(&w.svc, graduated() + Span::days(12))
            .await
            .unwrap(),
        0
    );
    let day = graduated().date_naive();
    let (rows, swaps, ev) = store::seal_of(w.pg(), day).await.unwrap().unwrap();
    assert_eq!((rows, swaps), (6, 6));
    assert_eq!(
        job::prune(&w.svc, graduated() + Span::days(63))
            .await
            .unwrap(),
        1
    );
    let raw = w
        .svc
        .store
        .evidence
        .read(&ev.try_into().unwrap())
        .await
        .unwrap();
    let v: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(v["figures"].as_array().unwrap().len(), 6);
    assert_eq!(v["answers"].as_array().unwrap().len(), 1);
    // The aggregate holds the same figures.
    sqlx::query("CALL refresh_continuous_aggregate('community_wallet_coin_days', NULL, NULL)")
        .execute(w.pg())
        .await
        .unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM community_wallet_coin_days")
        .fetch_one(w.pg())
        .await
        .unwrap();
    assert_eq!(n, 6);
}

/// Review F12: a graduate left with only its pool window (a stop part way)
/// gets its curve window on the next pass.
#[tokio::test]
async fn a_graduates_missing_window_is_planned_again() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("daily_credits", json!(0)).await;
    w.graduate(MINT, POOL, graduated()).await;
    let g = store::Graduate {
        mint: MINT.into(),
        pool: POOL.into(),
        graduated_at: graduated(),
    };
    let cfg = wallets::Cfg::load(w.pg()).await.unwrap();
    let only_pool: Vec<_> = job::windows_for(&g, &cfg)
        .into_iter()
        .filter(|x| x.kind == store::POOL_FIRST)
        .collect();
    store::plan(w.pg(), &only_pool, graduated()).await.unwrap();
    assert_eq!(w.pass().await.planned, 1);
    assert!(
        store::window(w.pg(), MINT, store::CURVE_LAST)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(w.pass().await.planned, 0);
}

/// Review F13: the aggregate is refreshed over at least the longest a
/// window may wait to be read (max_age_h at most 168) plus a day's bucket.
#[tokio::test]
async fn the_aggregates_refresh_covers_the_latest_reads() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    let covers: bool = sqlx::query_scalar(
        "SELECT (j.config->>'start_offset')::interval >= interval '168 hours' + interval '1 day'
         FROM timescaledb_information.jobs j
         WHERE j.proc_name = 'policy_refresh_continuous_aggregate'
           AND (j.config->>'mat_hypertable_id')::int = (SELECT mat_hypertable_id
                FROM _timescaledb_catalog.continuous_agg WHERE user_view_name = 'community_wallet_coin_days')",
    )
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert!(covers);
}

// ---- coins someone asked for (migration 9048) ----

fn key(n: u8) -> String {
    Pubkey::new([n; 32]).to_string()
}

fn holder(name: &str) -> Asker {
    Asker::Wallet(name.into())
}

impl World {
    /// A graduate made of two addresses, `ago` before now; its scan answers
    /// one empty page.
    async fn coin(&self, n: u8, ago: Span) -> (String, String) {
        let (mint, pool) = (key(n), key(n + 100));
        self.graduate(&mint, &pool, self.c.now() - ago).await;
        self.scans.answer(&pool, None, empty());
        (mint, pool)
    }

    async fn ask(&self, mint: &str, who: &Asker) -> Result<Value, (u16, &'static str)> {
        request::ask(&self.svc, &self.c, mint, who, self.c.now())
            .await
            .map_err(|e: Refused| {
                let (status, code, words) = e.say();
                assert!(words.ends_with('.'), "{words}");
                (status, code)
            })
    }

    async fn stands(&self, mint: &str) -> Value {
        request::status(self.pg(), &self.c, mint, &Asker::Owner, self.c.now())
            .await
            .unwrap()
    }

    async fn requested_credits(&self) -> i64 {
        let day = self.c.now().date_naive();
        mb_store::community_narratives::outside_count(self.pg(), day, REQUESTED_KIND)
            .await
            .unwrap()
    }

    /// The addresses scanned, in order.
    fn scanned(&self) -> Vec<String> {
        self.scans
            .calls()
            .iter()
            .map(|c| c["address"].as_str().unwrap().to_string())
            .collect()
    }
}

/// A holder asks for a few new coins a day; what is already asked for or
/// read costs nothing; every refusal has its code.
#[tokio::test]
async fn a_holder_asks_for_a_few_new_coins_a_day() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    let (a, _) = w.coin(1, Span::hours(1)).await;
    assert_eq!(
        w.ask(&a, &Asker::Owner).await,
        Err((404, "off")),
        "the tape is off"
    );
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    let (b, pool_b) = w.coin(2, Span::days(6)).await;
    let (c, _) = w.coin(3, Span::hours(3)).await;
    let (d, _) = w.coin(4, Span::hours(4)).await;
    let (old, _) = w.coin(5, Span::days(7) + Span::minutes(1)).await;
    let me = holder("wallet-1");

    let v = w.stands(&a).await;
    assert_eq!(
        (v["state"].as_str(), v["kind"].as_str()),
        (Some("none"), Some("report_request"))
    );
    let v = w.ask(&a, &me).await.unwrap();
    assert_eq!(v["format"], "ownership/2");
    assert_eq!(v["mint"], a.as_str());
    assert_eq!(
        (v["state"].as_str(), v["position"].as_i64()),
        (Some("queued"), Some(1))
    );
    assert_eq!(v["you"], json!({"left_today": 2, "per_day": 3}));
    // Again, and by another holder: free for both.
    for who in [&me, &holder("wallet-2")] {
        w.ask(&a, who).await.unwrap();
    }
    assert_eq!(w.count("community_wallet_requests").await, 1);
    // By its pool, six days old: past the automatic age, still askable.
    let v = w.ask(&pool_b, &me).await.unwrap();
    assert_eq!(
        (v["mint"].as_str(), v["position"].as_i64()),
        (Some(b.as_str()), Some(2))
    );
    assert_eq!(w.ask(&c, &me).await.unwrap()["you"]["left_today"], 0);
    assert_eq!(w.ask(&d, &me).await, Err((429, "daily_limit")));
    // What is asked for already stays free, for one with none left too.
    assert_eq!(w.ask(&a, &me).await.unwrap()["state"], "queued");
    // The owner has no count; a key can't ask.
    let v = w.ask(&d, &Asker::Owner).await.unwrap();
    assert_eq!(v["you"], json!({"left_today": null, "per_day": 3}));
    assert_eq!(w.ask(&d, &Asker::Reader).await, Err((403, "needs_wallet")));

    assert_eq!(
        w.ask("not an address", &me).await,
        Err((400, "bad_request"))
    );
    assert_eq!(w.ask(&key(99), &me).await, Err((404, "not_graduated")));
    assert_eq!(w.stands(&key(99)).await["state"], "none");
    assert_eq!(w.ask(&old, &Asker::Owner).await, Err((409, "too_old")));
    assert_eq!(w.ask(&w.c.cfg.mint, &me).await, Err((403, "own_coin")));

    // The next UTC day the wallet asks anew, and an open request from the
    // day before still costs nothing.
    w.c.set_now(Some(w.c.now() + Span::days(1)));
    let v = w.ask(&a, &me).await.unwrap();
    assert_eq!(
        (v["state"].as_str(), v["you"]["left_today"].as_i64()),
        (Some("queued"), Some(3))
    );

    // A coin whose first window is still open is no refusal.
    let (young, _) = w.coin(6, Span::minutes(5)).await;
    let v = w.ask(&young, &me).await.unwrap();
    assert_eq!(
        (v["state"].as_str(), v["position"].clone()),
        (Some("queued"), Value::Null)
    );
    assert!(v["words"].as_str().unwrap().contains(" UTC"), "{v}");

    // The day's credits used: nothing new is taken on.
    w.set("daily_credits", json!(19)).await;
    let (e, _) = w.coin(7, Span::hours(1)).await;
    assert_eq!(w.ask(&e, &me).await, Err((429, "reserve_spent")));
    assert!(w.ask(&young, &me).await.is_ok());
}

/// Two askings at once can't pass the day's count.
#[tokio::test]
async fn asking_at_once_never_passes_the_days_count() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("requests_per_wallet", json!(2)).await;
    let mut mints = vec![];
    for n in 1..=6 {
        mints.push(w.coin(n, Span::hours(1)).await.0);
    }
    let me = holder("wallet-1");
    let got = tokio::join!(
        w.ask(&mints[0], &me),
        w.ask(&mints[1], &me),
        w.ask(&mints[2], &me),
        w.ask(&mints[3], &me),
        w.ask(&mints[4], &me),
        w.ask(&mints[5], &me),
    );
    let ok = [&got.0, &got.1, &got.2, &got.3, &got.4, &got.5]
        .iter()
        .filter(|r| r.is_ok())
        .count();
    assert_eq!(ok, 2);
    assert_eq!(w.count("community_wallet_requests").await, 2);
}

/// Requested windows are read before all others, even one part read, in
/// the order asked, and from credits the automatic reading leaves alone.
#[tokio::test]
async fn requested_windows_come_first_and_have_credits_of_their_own() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    w.set("daily_credits", json!(62)).await;
    w.set("request_credits", json!(42)).await;
    // An automatic coin, part read when its share (20) runs out.
    let (auto, auto_pool) = (key(1), key(101));
    w.graduate(&auto, &auto_pool, w.c.now() - Span::hours(1))
        .await;
    w.scans.answer(
        &auto_pool,
        None,
        json!({"data": [], "scan": {"stoppedOn": "limit", "creditsCharged": 11}, "paginationToken": "P1"}),
    );
    w.scans.answer(&auto_pool, Some("P1"), empty());
    let p = w.pass().await;
    assert_eq!(p.pages, 1);
    assert!(p.stopped.unwrap().contains("automatic reading"));
    assert_eq!(w.stands(&auto).await["state"], "reading");
    // Two asked for, the older graduate second: read in the order asked.
    let (first, first_pool) = w.coin(2, Span::hours(2)).await;
    let (second, second_pool) = w.coin(3, Span::days(5)).await;
    w.ask(&first, &holder("wallet-1")).await.unwrap();
    w.c.set_now(Some(w.c.now() + Span::seconds(1)));
    let v = w.ask(&second, &holder("wallet-2")).await.unwrap();
    assert_eq!(v["position"], 2);
    let p = w.pass().await;
    assert_eq!((p.pages, p.finished, p.skipped), (2, 2, 0));
    assert_eq!(
        w.scanned(),
        vec![auto_pool.clone(), first_pool, second_pool]
    );
    // The automatic share is still used; the whole stays within the day.
    assert!(p.stopped.unwrap().contains("automatic reading"));
    assert_eq!(w.credits().await, (33, 33));
    assert_eq!(w.requested_credits().await, 22);
    // Another asked for with 29 left: read; then 18 are too few for a read.
    let (third, _) = w.coin(4, Span::hours(1)).await;
    w.ask(&third, &Asker::Owner).await.unwrap();
    let p = w.pass().await;
    assert_eq!((p.pages, w.credits().await.0), (1, 44));
    assert_eq!(
        p.stopped.as_deref(),
        Some("today's credits for the tape are used")
    );
    // The next day the automatic one goes on.
    w.c.set_now(Some(graduated() + Span::hours(14)));
    assert_eq!(w.pass().await.finished, 1);
    assert_eq!(w.requested_credits().await, 0);
}

/// A given-up window asked for is read again from its start; a requested
/// one is given up only once its graduate is 7 days old.
#[tokio::test]
async fn given_up_windows_come_back_when_asked_for() {
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    w.set("daily_credits", json!(0)).await;
    let (a, _) = w.coin(1, Span::hours(1)).await;
    let (b, _) = w.coin(2, Span::hours(1)).await;
    assert_eq!(w.pass().await.planned, 2);
    let start = w.c.now();
    w.c.set_now(Some(start + Span::hours(50)));
    assert_eq!(w.pass().await.skipped, 2);
    assert_eq!(w.stands(&a).await["state"], "none");
    w.set("daily_credits", json!(60_000)).await;
    assert_eq!(w.ask(&a, &Asker::Owner).await.unwrap()["state"], "queued");
    w.set("daily_credits", json!(0)).await;
    let p = w.pass().await;
    assert_eq!((p.skipped, p.pages), (0, 0));
    let v = w.stands(&a).await;
    assert_eq!(v["state"], "queued");
    assert!(v["words"].as_str().unwrap().contains("00:00 UTC"), "{v}");
    // Seven days on it is given up too, and says so.
    w.c.set_now(Some(start + Span::days(7)));
    assert_eq!(w.pass().await.skipped, 1);
    assert_eq!(w.stands(&a).await["state"], "failed");
    assert_eq!(w.stands(&b).await["state"], "none");
}

/// From asked for, to read, to in a run: the run is waited for only until
/// one has the coin; asking for a report that is ready costs nothing.
#[tokio::test]
async fn a_read_coin_waits_for_a_run_and_is_then_ready() {
    use mb_service::community::forensics::{reports, tape::Coin};
    use mb_store::community_forensics as runs;
    let Some(w) = world(1_000_000).await else {
        return;
    };
    w.set("on", json!(true)).await;
    w.set("curve_minutes", json!(0)).await;
    let now = w.c.now();
    let run = |at: DateTime<Utc>| {
        let pg = w.pg().clone();
        async move {
            runs::insert_run(
                &pg,
                &runs::NewRun {
                    method: "test",
                    built_at: at,
                    from_at: at - Span::days(14),
                    to_at: at,
                    coins: 0,
                    wallets: 0,
                    alarm: false,
                    report: &json!({}),
                    links: &[],
                    groups: &[],
                    roles: &[],
                },
            )
            .await
            .unwrap()
        }
    };
    run(now - Span::minutes(30)).await;
    let (a, _) = w.coin(1, Span::hours(1)).await;
    let since = now - Span::days(7);
    w.ask(&a, &holder("wallet-1")).await.unwrap();
    assert!(!store::requests_wait_for_run(w.pg(), since).await.unwrap());
    assert_eq!(w.pass().await.finished, 1);
    assert_eq!(w.stands(&a).await["state"], "linking");
    assert!(store::requests_wait_for_run(w.pg(), since).await.unwrap());

    let id = run(now + Span::minutes(1)).await;
    assert_eq!(
        w.stands(&a).await["state"],
        "linking",
        "its coins aren't stored yet"
    );
    let coin = Coin {
        mint: a.clone(),
        symbol: None,
        graduated_at: (now - Span::hours(1)).timestamp(),
        anchor: 1,
        pool_done: true,
        curve_done: false,
        creator: None,
    };
    reports::store_run(w.pg(), id, &[coin], &[]).await.unwrap();
    assert!(!store::requests_wait_for_run(w.pg(), since).await.unwrap());
    assert_eq!(w.stands(&a).await["state"], "ready");
    // The next day, by one who never asked: ready, nothing counted.
    w.c.set_now(Some(now + Span::days(1)));
    let v = w.ask(&a, &holder("wallet-2")).await.unwrap();
    assert_eq!(
        (v["state"].as_str(), v["you"]["left_today"].as_i64()),
        (Some("ready"), Some(3))
    );
    assert_eq!(w.count("community_wallet_requests").await, 1);
    // A read coin stays ready after its age is past.
    w.c.set_now(Some(now + Span::days(9)));
    assert_eq!(w.ask(&a, &Asker::Owner).await.unwrap()["state"], "ready");
}
