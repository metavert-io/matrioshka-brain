//! Wallet Forensics' non-atomic co-movement (items 4–9, migration 9045;
//! docs/ownership-2.md §11) against a real database, recorded mainnet
//! answers and a seeded tape (no network, no keys):
//!
//! - the targeted reads: a longer window and a wallet's history read from
//!   recorded scan answers, their swaps stored with the answer as evidence,
//!   coverage explicit, the credits charged to the sub-allowance, the
//!   tape's allowance and the chain watch's day (settled to what Helius
//!   said), and the sub-allowance's cap stopping the reads;
//! - a run with the patterns on: the report's `patterns` section, the
//!   non-atomic links between a planted pair (coordination only), the pair
//!   rows (`forensics-patterns/1`, never funding-derived), the reads the run
//!   calls for planned (the pair's coins and wallets), and visitors seeing
//!   none of it (behaviour is being validated).
//!
//! Needs `MB_TEST_DATABASE_URL` (skipped without it).

use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::forensics::job;
use mb_service::community::forensics::patterns::reads;
use mb_service::community::live::{Reader, Script, Source};
use mb_service::community::wallets::scan::{ScanScript, ScanSource};
use mb_service::community::{Community, Config, Network, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community_forensics as fstore;
use mb_store::community_forensics_patterns as store;
use mb_types::Pubkey;
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-patterns-tests-0123456789";

fn addr(n: u8) -> String {
    Pubkey::new([n; 32]).to_string()
}

fn tx(name: &str) -> String {
    use sha2::{Digest, Sha256};
    let a = Sha256::digest(name.as_bytes());
    let b = Sha256::digest(a);
    let mut v = a.to_vec();
    v.extend_from_slice(&b);
    bs58::encode(v).into_string()
}

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pat_{n:x}");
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

struct World {
    svc: Service,
    c: Arc<Community>,
    url: String,
    http: reqwest::Client,
    _db: Db,
    _dir: tempfile::TempDir,
}

async fn world(now: DateTime<Utc>) -> Option<World> {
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
    let (txs, _) = tokio::sync::broadcast::channel(16);
    let svc = Service::new(
        st,
        cg,
        OWNER,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        txs,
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
    c.set_now(Some(now));
    c.check.set_reader(Reader::new(
        Source::Script(Arc::new(Script::default())),
        svc.store.pg.clone(),
        1_000_000,
    ));
    svc.dev.attach(&c);
    let app = mb_service::http::router(svc.clone(), None);
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(l, app.into_make_service_with_connect_info::<SocketAddr>())
            .await
            .unwrap()
    });
    Some(World {
        svc,
        c,
        url,
        http: reqwest::Client::new(),
        _db: db,
        _dir: dir,
    })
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

    async fn get(&self, path: &str, token: Option<&str>) -> (u16, Value) {
        let mut r = self.http.get(format!("{}{path}", self.url));
        if let Some(t) = token {
            r = r.bearer_auth(t);
        }
        let res = r.send().await.unwrap();
        let s = res.status().as_u16();
        (s, res.json().await.unwrap_or(Value::Null))
    }
}

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/tests/fixtures/community/forensics/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn at(v: &Value, k: &str) -> DateTime<Utc> {
    Utc.timestamp_opt(v["request"]["time"][k].as_i64().unwrap(), 0)
        .single()
        .unwrap()
}

#[tokio::test]
async fn targeted_reads_store_real_answers_with_coverage_and_credits() {
    let now = Utc.with_ymd_and_hms(2026, 12, 22, 0, 0, 0).unwrap();
    let Some(w) = world(now).await else { return };
    w.set("on", json!(true)).await;
    let win = fixture("window-4Wc-ext.json");
    let hist = fixture("history-3Mp.json");
    let pool = win["request"]["address"].as_str().unwrap().to_string();
    let wallet = hist["request"]["address"].as_str().unwrap().to_string();
    let mint = addr(77);
    store::plan(
        w.pg(),
        &[
            store::NewRead {
                kind: store::WINDOW,
                subject: mint.clone(),
                address: pool.clone(),
                programs: vec![mb_service::community::live::PUMPSWAP_PROGRAM.to_string()],
                mint: Some(mint.clone()),
                from_at: at(&win, "gte"),
                to_at: at(&win, "lt"),
                rank: 3.0,
                reason: json!({"test": true}),
                run_id: None,
            },
            store::NewRead {
                kind: store::HISTORY,
                subject: wallet.clone(),
                address: wallet.clone(),
                programs: hist["request"]["match"]["programs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|p| p["programId"].as_str().unwrap().to_string())
                    .collect(),
                mint: None,
                from_at: at(&hist, "gte"),
                to_at: at(&hist, "lt"),
                rank: 2.0,
                reason: json!({"test": true}),
                run_id: None,
            },
        ],
        now,
    )
    .await
    .unwrap();
    let scan = Arc::new(ScanScript::default());
    scan.answer(&pool, None, win["answer"].clone());
    scan.answer(&wallet, None, hist["answer"].clone());
    let src = ScanSource::Script(scan.clone());
    let chain = Reader::new(
        Source::Script(Arc::new(Script::default())),
        w.pg().clone(),
        1_000_000,
    );
    let out = reads::pass(&w.svc, &w.c, &src, &chain).await.unwrap();
    assert_eq!(out["pages"], 2, "{out}");
    assert_eq!(out["stopped"], Value::Null, "{out}");
    // The window first (ranked higher), both bodies as the reads ask.
    let calls = scan.calls();
    assert_eq!(calls[0]["address"], pool.as_str());
    assert_eq!(calls[1]["match"]["programs"].as_array().unwrap().len(), 2);
    let counts = store::counts(w.pg()).await.unwrap();
    assert!(counts.iter().all(|c| c.state == "done"), "{counts:?}");
    for kind in [store::WINDOW, store::HISTORY] {
        let (id, ev): (i64, Vec<Vec<u8>>) =
            sqlx::query_as("SELECT id, evidence FROM community_forensics_reads WHERE kind = $1")
                .bind(kind)
                .fetch_one(w.pg())
                .await
                .unwrap();
        let r = store::read(w.pg(), id).await.unwrap().unwrap();
        let (from, to, cf, ct, swaps, credits, complete) = (
            r.from_at,
            r.to_at,
            r.covered_from,
            r.covered_to,
            r.swaps,
            r.credits,
            r.complete,
        );
        assert!(complete, "{kind}");
        assert_eq!(
            (cf, ct),
            (Some(from), Some(to)),
            "{kind}: coverage is the read span"
        );
        assert_eq!(credits, 12, "{kind}: what Helius said it charged");
        assert!(swaps > 0, "{kind}");
        assert_eq!(ev.len(), 1);
        // Every swap cites the answer, which is kept.
        let (n, cited): (i64, i64) = sqlx::query_as(
            "SELECT count(*), count(*) FILTER (WHERE evidence = $2) FROM community_forensics_trades WHERE read_id = $1",
        )
        .bind(id)
        .bind(&ev[0])
        .fetch_one(w.pg())
        .await
        .unwrap();
        assert_eq!((n, cited), (i64::from(swaps), i64::from(swaps)));
        let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM evidence WHERE hash = $1")
            .bind(&ev[0])
            .fetch_one(w.pg())
            .await
            .unwrap();
        assert_eq!(kept, 1);
    }
    // The window's swaps are its pool's, with its coin; the history's the
    // wallet's own.
    let bad: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM community_forensics_trades
         WHERE (source = 'window' AND (pool <> $1 OR mint <> $2)) OR (source = 'history' AND wallet <> $3)",
    )
    .bind(&pool)
    .bind(&mint)
    .bind(&wallet)
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!(bad, 0);
    // Credits: the sub-allowance, the tape's and the chain watch's day.
    let day = now.date_naive();
    let count = |k: &'static str| {
        let pg = w.pg().clone();
        async move {
            mb_store::community_narratives::outside_count(&pg, day, k)
                .await
                .unwrap()
        }
    };
    assert_eq!(count(reads::CREDITS_KIND).await, 24);
    assert_eq!(
        count(mb_service::community::wallets::CREDITS_KIND).await,
        24
    );
    assert_eq!(
        mb_store::community::chain_spent(w.pg(), day).await.unwrap(),
        24
    );
    // Nothing left: a pass reads nothing.
    let out = reads::pass(&w.svc, &w.c, &src, &chain).await.unwrap();
    assert_eq!(out["pages"], 0);
    // The sub-allowance's cap stops the reads, and nothing stays spent.
    w.set("pace_head_h", json!(24)).await;
    w.set("targeted_credits", json!(30)).await;
    store::plan(
        w.pg(),
        &[store::NewRead {
            kind: store::HISTORY,
            subject: addr(90),
            address: addr(90),
            programs: vec![mb_service::community::live::PUMPSWAP_PROGRAM.to_string()],
            mint: None,
            from_at: now - Span::days(30),
            to_at: now - Span::seconds(reads::READY_S),
            rank: 1.0,
            reason: json!({}),
            run_id: None,
        }],
        now,
    )
    .await
    .unwrap();
    let out = reads::pass(&w.svc, &w.c, &src, &chain).await.unwrap();
    assert_eq!(out["pages"], 0);
    assert!(
        out["stopped"].as_str().unwrap().contains("targeted reads"),
        "{out}"
    );
    assert_eq!(count(reads::CREDITS_KIND).await, 24);
    assert_eq!(
        count(mb_service::community::wallets::CREDITS_KIND).await,
        24
    );
    // Off with the tape off.
    w.set("on", json!(false)).await;
    let out = reads::pass(&w.svc, &w.c, &src, &chain).await.unwrap();
    assert_eq!(out["state"], "off");
    // The status says what was read.
    let st = reads::status(&w.svc, &w.c).await.unwrap();
    assert_eq!(st["today"]["credits"], 24);
}

// ---- a run with the patterns on ----

const COINS: u8 = 60;

fn now0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap()
}
fn key(tag: u8, i: u8) -> String {
    let mut b = [7u8; 32];
    b[0] = tag;
    b[1] = i;
    Pubkey::new(b).to_string()
}
fn mint(i: u8) -> String {
    key(1, i)
}
fn pool(i: u8) -> String {
    key(2, i)
}
/// Graduations 3 hours apart (over seven and a half days).
fn grad_at(i: u8) -> DateTime<Utc> {
    now0() - Span::hours(3 * i64::from(COINS - i) + 1)
}
fn grad_slot(i: u8) -> i64 {
    300_000_000 + 60_000 * i64::from(i)
}

async fn graduate(w: &World, i: u8) {
    mb_store::community::insert_graduation(
        w.pg(),
        &mb_store::community::NewGraduation {
            pool: pool(i),
            mint: mint(i),
            signature: format!("grad-{i}"),
            slot: grad_slot(i),
            graduated_at: grad_at(i),
            seen_at: grad_at(i),
            symbol: Some(format!("C{i}")),
            name: None,
            decimals: Some(6),
            base_raw: 1,
            quote_raw: 85_000_000_000,
            base_vault: addr(150),
            quote_vault: addr(151),
            lp_mint: addr(152),
            evidence: None,
            mint_facts: json!({}),
            mint_evidence: None,
        },
    )
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO community_wallet_windows
             (mint, kind, address, pool, graduated_at, from_at, to_at, state, planned_at, done_at)
         VALUES ($1, 'pool_first', $2, $2, $3, $3, $3 + interval '15 minutes', 'done', $3, $3 + interval '20 minutes')",
    )
    .bind(mint(i))
    .bind(pool(i))
    .bind(grad_at(i))
    .execute(w.pg())
    .await
    .unwrap();
}

/// A swap `off` slots after coin `i`'s graduation, `sol` lamports at the
/// pool's price `px` (lamports per raw coin unit).
#[allow(clippy::too_many_arguments)]
async fn swap(w: &World, i: u8, off: i64, sig: &str, wallet: &str, buy: bool, sol: i64, px: i64) {
    let at = grad_at(i) + Span::milliseconds(off * 400);
    sqlx::query(
        "INSERT INTO community_wallet_swaps
             (at, slot, signature, ix, venue, mint, pool, wallet, buy, token_raw, sol_raw, wallet_sol_raw,
              fee_raw, pool_sol_raw, pool_token_raw, ix_name, fee_payer, window_kind, evidence)
         VALUES ($1, $2, $3, 0, 'pumpswap', $4, $5, $6, $7, $8, $9, $9, 1000, $10, 1000000,
                 'buy_exact_quote_in', $6, 'pool_first', decode(repeat('cd', 32), 'hex'))",
    )
    .bind(at)
    .bind(grad_slot(i) + off)
    .bind(tx(sig))
    .bind(mint(i))
    .bind(pool(i))
    .bind(wallet)
    .bind(buy)
    .bind(sol / px.max(1))
    .bind(sol)
    .bind(px * 1_000_000)
    .execute(w.pg())
    .await
    .unwrap();
}

#[tokio::test]
async fn a_run_with_patterns_stores_pairs_plans_reads_and_shows_visitors_nothing() {
    let Some(w) = world(now0()).await else { return };
    let (x, y) = (addr(100), addr(101));
    for i in 0..COINS {
        graduate(&w, i).await;
    }
    // A crowd: each coin a few early buyers of its own.
    let mut n = 0;
    for i in 0..COINS {
        for k in 0..6u8 {
            n += 1;
            let c = key(3, ((u32::from(i) * 7 + u32::from(k) * 11) % 60) as u8);
            swap(
                &w,
                i,
                5 + i64::from(k) * 37,
                &format!("c{n}"),
                &c,
                true,
                50_000_000 + i64::from(k) * 7_000_000,
                80,
            )
            .await;
        }
    }
    // The planted pair: X and Y buy 15 of the coins (every fourth: not
    // every launch) at quiet moments, Y 40-200 slots after X (seconds to a
    // minute), the same odd amount split in two equal parts, and sell at
    // the same price at different moments.
    for i in (0..COINS).step_by(4) {
        let off = 600 + 9 * i64::from(i);
        let lag = 40 + 2 * i64::from(i);
        let part = 123_456_789 + i64::from(i) * 1_000;
        swap(&w, i, off, &format!("x{i}"), &x, true, part, 80).await;
        swap(&w, i, off + lag, &format!("y{i}"), &y, true, part, 81).await;
        swap(&w, i, off + 500, &format!("xs{i}"), &x, false, part, 120).await;
        swap(
            &w,
            i,
            off + 500 + lag + 60,
            &format!("ys{i}"),
            &y,
            false,
            part,
            120,
        )
        .await;
    }
    let id = job::pass(&w.svc, &w.c, now0())
        .await
        .unwrap()
        .expect("a run");
    let run = fstore::latest_run(w.pg()).await.unwrap().unwrap();
    assert_eq!(run.id, id);
    let p = &run.report["patterns"];
    assert!(p.is_object(), "{}", run.report);
    assert_eq!(p["feature_set"], "forensics-patterns/1");
    assert!(p["plays"].as_u64().unwrap() > 100, "{p}");
    for m in [
        "excitation",
        "overlap",
        "playbooks",
        "exit_levels",
        "splits",
        "lifecycle",
        "rhythm",
    ] {
        assert!(p[m].is_object(), "{m}: {p}");
    }
    // Between X and Y: non-atomic links, coordination only.
    let xy = fstore::links_between(w.pg(), id, &x, &y).await.unwrap();
    let kinds: Vec<&str> = xy.iter().map(|l| l.kind.as_str()).collect();
    eprintln!("x-y links: {kinds:?}; report {p}");
    assert!(
        kinds
            .iter()
            .any(|k| ["co_excite", "rare_overlap", "split_buy", "exit_level"].contains(k)),
        "{kinds:?}"
    );
    assert!(xy.iter().all(|l| l.channel == "coordination"));
    let pat = xy
        .iter()
        .find(|l| l.kind != "co_entry" && l.kind != "co_exit")
        .unwrap();
    assert!(pat.facts["pattern"]["method"].is_string(), "{}", pat.facts);
    assert!(!pat.coins.is_empty());
    // The pair row: features by name, a score, never funding-derived.
    let rows = store::pairs_of(w.pg(), id, Some(&x), 10).await.unwrap();
    let r = rows
        .iter()
        .find(|r| (r.a == x && r.b == y) || (r.a == y && r.b == x))
        .expect("the pair's row");
    assert!(r.score >= 1);
    let f = r.features.as_object().unwrap();
    assert_eq!(f.len(), 31);
    assert!(
        f.keys()
            .all(|k| !k.contains("fund") && !k.contains("creat"))
    );
    // The reads it calls for: the pair's coins (longer windows) and the
    // two wallets' histories.
    let planned: Vec<(String, String)> = sqlx::query_as(
        "SELECT kind, subject FROM community_forensics_reads ORDER BY rank DESC, subject",
    )
    .fetch_all(w.pg())
    .await
    .unwrap();
    assert!(
        planned.iter().any(|(k, s)| k == "history" && s == &x),
        "{planned:?}"
    );
    assert!(
        planned.iter().any(|(k, s)| k == "history" && s == &y),
        "{planned:?}"
    );
    assert!(
        planned.iter().any(|(k, s)| k == "window" && s == &mint(0)),
        "{planned:?}"
    );
    // For now the section is for holders: a caller with no session or key
    // gets the gate's answer, never data (#47).
    let (s, v) = w
        .get(
            &format!("/api/community/forensics/wallet/{x}/together/{y}"),
            None,
        )
        .await;
    assert_eq!((s, v["code"].as_str()), (401, Some("signed_out")), "{v}");
    assert!(!v.to_string().contains("co_excite"), "{v}");
    // Readers who aren't the owner (an agent's token reads as a holder
    // does) see none of it (behaviour is being validated); the owner sees
    // it marked internal.
    let made = w
        .svc
        .run(
            &mb_service::agent::Actor::Owner,
            "keys.create",
            &json!({"name": "patterns-reader", "scope": "read"}),
        )
        .await
        .unwrap();
    let reader = made["token"].as_str().unwrap().to_string();
    let (s, v) = w
        .get(&format!("/api/v1/wallets/{x}/together/{y}"), Some(&reader))
        .await;
    assert_eq!(s, 200, "{v}");
    let shown = v.to_string();
    for k in [
        "co_excite",
        "rare_overlap",
        "split_buy",
        "exit_level",
        "same_playbook",
    ] {
        assert!(!shown.contains(k), "{k} shown to a visitor: {v}");
    }
    let (_, v) = w
        .get(
            &format!("/api/community/forensics/wallet/{x}/together/{y}"),
            Some(OWNER),
        )
        .await;
    assert!(
        v.to_string().contains("rare_overlap")
            || v.to_string().contains("co_excite")
            || v.to_string().contains("split_buy"),
        "{v}"
    );
    // With the patterns off, the next run has none of it.
    w.set("patterns", json!(false)).await;
    let id2 = job::pass(&w.svc, &w.c, now0() + Span::hours(1))
        .await
        .unwrap()
        .unwrap();
    let run2 = fstore::latest_run(w.pg()).await.unwrap().unwrap();
    assert_eq!(run2.id, id2);
    assert!(run2.report["patterns"].is_null());
    assert!(
        store::pairs_of(w.pg(), id2, None, 10)
            .await
            .unwrap()
            .is_empty()
    );
}

// ---- coverage, retention and the reads' queue (review F1, F4–F8, F12, F14) ----

/// A history read of `wallet` over `from..to`, done (complete), with one
/// answer stored: its id.
async fn history_read(
    w: &World,
    wallet: &str,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    tag: &str,
) -> i64 {
    store::plan(
        w.pg(),
        &[store::NewRead {
            kind: store::HISTORY,
            subject: wallet.to_string(),
            address: wallet.to_string(),
            programs: vec![mb_service::community::live::PUMPSWAP_PROGRAM.to_string()],
            mint: None,
            from_at: from,
            to_at: to,
            rank: 1.0,
            reason: json!({"test": tag}),
            run_id: None,
        }],
        from,
    )
    .await
    .unwrap();
    sqlx::query_scalar(
        "UPDATE community_forensics_reads SET state = 'done', covered_from = from_at, covered_to = to_at,
             evidence = ARRAY[sha256(convert_to($3, 'UTF8'))], requests = 1, done_at = to_at
         WHERE kind = 'history' AND subject = $1 AND from_at = $2 RETURNING id",
    )
    .bind(wallet)
    .bind(from)
    .bind(tag)
    .fetch_one(w.pg())
    .await
    .unwrap()
}

/// A swap of `wallet` at `at` as a targeted read stored it.
fn trade_row(wallet: &str, at: DateTime<Utc>, sig: &str, mint: &str) -> store::TradeRow {
    store::TradeRow {
        at,
        slot: 300_000_000 + at.timestamp(),
        signature: tx(sig),
        ix: 0,
        venue: "pumpswap",
        mint: Some(mint.to_string()),
        pool: Some(pool(0)),
        wallet: wallet.to_string(),
        buy: true,
        token_raw: 1_000,
        sol_raw: 50_000_000,
        wallet_sol_raw: 50_100_000,
        pool_sol_raw: 85_000_000_000,
        pool_token_raw: 1_000_000_000,
        ix_name: Some("buy_exact_quote_in".into()),
        fee_payer: wallet.to_string(),
    }
}

async fn insert_trade(w: &World, read: i64, source: &str, r: &store::TradeRow) {
    sqlx::query(
        "INSERT INTO community_forensics_trades (at, slot, signature, ix, venue, mint, pool, wallet, buy,
             token_raw, sol_raw, wallet_sol_raw, pool_sol_raw, pool_token_raw, ix_name, fee_payer, source,
             read_id, evidence)
         VALUES ($1, $2, $3, 0, 'pumpswap', $4, $5, $6, true, 1000, 50000000, 50100000, 85000000000,
                 1000000000, 'buy_exact_quote_in', $6, $7, $8, sha256(convert_to($3, 'UTF8')))",
    )
    .bind(r.at)
    .bind(r.slot)
    .bind(&r.signature)
    .bind(&r.mint)
    .bind(&r.pool)
    .bind(&r.wallet)
    .bind(source)
    .bind(read)
    .execute(w.pg())
    .await
    .unwrap();
}

/// History coverage ends where the trades' retention does: a read whose
/// oldest part is older than the retention (its swaps gone with it) covers
/// only what is kept, so no pause is found in what was deleted, and its
/// first activity there is unknown (censored), not the oldest swap left
/// (review F1). What links cite comes with the history: some of its swaps
/// and its reads' answers (review F12).
#[tokio::test]
async fn history_coverage_ends_where_the_trades_retention_does() {
    use mb_service::community::forensics::confound::Confounds;
    use mb_service::community::forensics::patterns::{Index, lifecycle, load, rhythm};
    use mb_service::community::forensics::tape;
    let now = now0();
    let Some(w) = world(now).await else { return };
    // The retention reads are clipped to is migration 9045's policy.
    let keep = store::trades_retention(w.pg()).await.unwrap();
    assert_eq!(keep, Span::days(store::TRADES_RETENTION_DAYS));
    let horizon = (now - keep).timestamp();
    let x = addr(120);
    graduate(&w, 0).await;
    swap(&w, 0, 30, "x-play", &x, true, 100_000_000, 80).await;
    // Two complete reads of X's history: 75 to 45 days ago (straddling
    // the horizon) and 20 days to 1 day ago.
    let a = history_read(&w, &x, now - Span::days(75), now - Span::days(45), "a").await;
    let b = history_read(&w, &x, now - Span::days(20), now - Span::days(1), "b").await;
    // What is kept: X trading four times a day, 55 to 46 and 19 to 3 days
    // ago (anything older went with the retention).
    let mut n = 0;
    for (read, d0, d1) in [(a, 55i64, 46i64), (b, 19, 3)] {
        for d in d1..=d0 {
            for k in 0..4 {
                let at = now - Span::days(d) + Span::hours(2 * k);
                n += 1;
                insert_trade(
                    &w,
                    read,
                    "history",
                    &trade_row(&x, at, &format!("h{n}"), &mint(0)),
                )
                .await;
            }
        }
    }
    let mut t = tape::load(
        w.pg(),
        now - Span::days(14),
        now + Span::seconds(1),
        4000,
        8_000_000,
    )
    .await
    .unwrap();
    load::attach(w.pg(), &mut t, now).await.unwrap();
    let d = t.patterns.as_deref().unwrap();
    let id = t.names.get(&x).unwrap();
    let h = &d.histories[&id];
    assert_eq!(h.times.len(), n);
    assert!(h.clipped);
    assert!(h.spans.iter().all(|s| s.0 >= horizon), "{:?}", h.spans);
    let r = rhythm::rhythm(h).unwrap();
    assert!(!r.paused.is_empty());
    assert!(
        r.paused.iter().all(|hr| hr * 3_600 >= horizon),
        "pauses before the horizon: {:?}",
        r.paused.iter().filter(|hr| **hr * 3_600 < horizon).count()
    );
    let c = Confounds::default();
    let ix = Index::new(&t, d, &c, 1);
    let life = lifecycle::lives(&ix)[&id];
    assert!(life.from_history);
    assert_eq!(
        life.first, None,
        "the first activity is unknown at the horizon"
    );
    assert!(life.last.is_some());
    // What links cite: its first and last swaps among the samples, every
    // one a stored swap with the answer it came from, and both reads'
    // answers.
    let (first, last) = h.ends();
    assert_eq!(first.unwrap().at, h.times[0]);
    assert_eq!(last.unwrap().at, *h.times.last().unwrap());
    assert!(
        h.samples.len() >= 4 && h.samples.len() <= 12,
        "{}",
        h.samples.len()
    );
    for s in &h.samples {
        let (sig, ev): (String, Vec<u8>) = sqlx::query_as(
            "SELECT signature, evidence FROM community_forensics_trades WHERE signature = $1",
        )
        .bind(&s.signature)
        .fetch_one(w.pg())
        .await
        .unwrap();
        assert_eq!(sig, s.signature);
        assert_eq!(
            s.evidence,
            ev.iter().map(|b| format!("{b:02x}")).collect::<String>()
        );
    }
    assert_eq!(h.evidence.len(), 2);
}

/// A swap first stored by a read that then failed (and was given up)
/// counts once a later complete read covers it: its row stays tied to the
/// first read, and coverage, not that tie, says whether it is observed;
/// for histories and longer windows alike (review F14).
#[tokio::test]
async fn a_swap_counts_under_any_complete_read_that_covers_it() {
    let now = now0();
    let Some(w) = world(now).await else { return };
    let x = addr(121);
    let m = mint(0);
    let new = |kind: &'static str, subject: &str, from: i64, to: i64| store::NewRead {
        kind,
        subject: subject.to_string(),
        address: subject.to_string(),
        programs: vec![mb_service::community::live::PUMPSWAP_PROGRAM.to_string()],
        mint: (kind == store::WINDOW).then(|| m.clone()),
        from_at: now - Span::days(from),
        to_at: now - Span::days(to),
        rank: 1.0,
        reason: json!({}),
        run_id: None,
    };
    let id_of = |kind: &'static str, subject: String, from: i64| {
        let pg = w.pg().clone();
        async move {
            let id: i64 = sqlx::query_scalar(
                "SELECT id FROM community_forensics_reads WHERE kind = $1 AND subject = $2 AND from_at = $3",
            )
            .bind(kind)
            .bind(subject)
            .bind(now - Span::days(from))
            .fetch_one(&pg)
            .await
            .unwrap();
            store::read(&pg, id).await.unwrap().unwrap()
        }
    };
    for (kind, subject, source) in [
        (store::HISTORY, x.clone(), "history"),
        (store::WINDOW, m.clone(), "window"),
    ] {
        // The first read stores a page of swaps, then fails for good and
        // is given up.
        store::plan(w.pg(), &[new(kind, &subject, 30, 10)], now)
            .await
            .unwrap();
        let r1 = id_of(kind, subject.clone(), 30).await;
        let rows: Vec<store::TradeRow> = (0..3)
            .map(|k| {
                trade_row(
                    &x,
                    now - Span::days(20) + Span::hours(k),
                    &format!("{source}-{k}"),
                    &m,
                )
            })
            .collect();
        let page = |state: &'static str, r: &store::Read| store::Page {
            trades: rows.clone(),
            transactions: 3,
            evidence: vec![7u8; 32],
            state,
            covered_from: Some(r.from_at),
            covered_to: Some(if state == "done" {
                r.to_at
            } else {
                now - Span::days(19)
            }),
            ..store::Page::default()
        };
        store::save_page(w.pg(), &r1, source, &page("reading", &r1), now)
            .await
            .unwrap();
        for _ in 0..reads::GIVE_UP {
            store::failed(w.pg(), r1.id, "refused", true, reads::GIVE_UP, 3_600, now)
                .await
                .unwrap();
        }
        // A later read over the same days is complete and finds them again.
        store::plan(w.pg(), &[new(kind, &subject, 35, 5)], now)
            .await
            .unwrap();
        let r2 = id_of(kind, subject.clone(), 35).await;
        store::save_page(w.pg(), &r2, source, &page("done", &r2), now)
            .await
            .unwrap();
        let tied: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM community_forensics_trades WHERE source = $1 AND read_id = $2",
        )
        .bind(source)
        .bind(r1.id)
        .fetch_one(w.pg())
        .await
        .unwrap();
        assert_eq!(tied, 3, "{source}: the rows stay with the first read");
    }
    store::skip_stale(w.pg(), now + Span::days(4), now + Span::days(4))
        .await
        .unwrap();
    let h = store::history_trades(w.pg(), std::slice::from_ref(&x), now - Span::days(40))
        .await
        .unwrap();
    assert_eq!(h.len(), 3, "{h:?}");
    let ws = store::swaps_full_of(w.pg(), std::slice::from_ref(&m), now - Span::days(40), now)
        .await
        .unwrap();
    assert_eq!(ws.iter().filter(|s| s.extended).count(), 3, "{ws:?}");
}

/// A longer window that isn't ready yet (its end not yet finalized and
/// indexed) never holds up ready reads below it: the pass reads them
/// (review F4).
#[tokio::test]
async fn an_unready_window_never_holds_up_the_reads_that_are_ready() {
    let now = Utc.with_ymd_and_hms(2026, 12, 22, 0, 0, 0).unwrap();
    let Some(w) = world(now).await else { return };
    w.set("on", json!(true)).await;
    let hist = fixture("history-3Mp.json");
    let wallet = hist["request"]["address"].as_str().unwrap().to_string();
    store::plan(
        w.pg(),
        &[
            store::NewRead {
                kind: store::WINDOW,
                subject: addr(78),
                address: addr(79),
                programs: vec![mb_service::community::live::PUMPSWAP_PROGRAM.to_string()],
                mint: Some(addr(78)),
                from_at: now - Span::minutes(100),
                to_at: now + Span::minutes(5),
                rank: 9.0,
                reason: json!({}),
                run_id: None,
            },
            store::NewRead {
                kind: store::HISTORY,
                subject: wallet.clone(),
                address: wallet.clone(),
                programs: vec![
                    mb_service::community::live::PUMPSWAP_PROGRAM.to_string(),
                    mb_service::community::check::PUMP_PROGRAM.to_string(),
                ],
                mint: None,
                from_at: at(&hist, "gte"),
                to_at: at(&hist, "lt"),
                rank: 1.0,
                reason: json!({}),
                run_id: None,
            },
        ],
        now,
    )
    .await
    .unwrap();
    let scan = Arc::new(ScanScript::default());
    scan.answer(&wallet, None, hist["answer"].clone());
    let src = ScanSource::Script(scan.clone());
    let chain = Reader::new(
        Source::Script(Arc::new(Script::default())),
        w.pg().clone(),
        1_000_000,
    );
    let out = reads::pass(&w.svc, &w.c, &src, &chain).await.unwrap();
    assert_eq!(out["pages"], 1, "{out}");
    let states: Vec<(String, String)> =
        sqlx::query_as("SELECT kind, state FROM community_forensics_reads ORDER BY kind")
            .fetch_all(w.pg())
            .await
            .unwrap();
    assert_eq!(
        states,
        vec![
            ("history".to_string(), "done".to_string()),
            ("window".to_string(), "pending".to_string())
        ]
    );
    assert_eq!(scan.calls().len(), 1);
}

/// Planning: the longer windows planned are the best-ranked coins' (the
/// cap keeps rank order, review F5); reads still wanted are planned again
/// in place (their plan time refreshed, so they don't go stale while runs
/// keep asking; a failed one keeps its back-off) and one given up is
/// waiting again, while one done is left alone (review F6); a history ends
/// a little before now, so its last minutes are read once indexed (review
/// F7).
#[tokio::test]
async fn planning_takes_the_best_ranked_and_keeps_wanted_reads_alive() {
    use mb_service::community::forensics::patterns::Cfg;
    use mb_service::community::forensics::tape::{Coin, Tape};
    let now = now0();
    let Some(w) = world(now).await else { return };
    let mut t = Tape::default();
    let n = 120u8;
    for i in 0..n {
        let m = key(5, i);
        let g = now - Span::hours(48) + Span::minutes(i64::from(i));
        sqlx::query(
            "INSERT INTO community_wallet_windows
                 (mint, kind, address, pool, graduated_at, from_at, to_at, state, planned_at, done_at)
             VALUES ($1, 'pool_first', $2, $2, $3, $3, $3 + interval '15 minutes', 'done', $3,
                     $3 + interval '20 minutes')",
        )
        .bind(&m)
        .bind(key(6, i))
        .bind(g)
        .execute(w.pg())
        .await
        .unwrap();
        t.coins.push(Coin {
            mint: m,
            symbol: None,
            graduated_at: g.timestamp(),
            anchor: 0,
            pool_done: true,
            curve_done: false,
            creator: None,
        });
    }
    // The coins later in the table rank higher.
    let coins: Vec<(u32, f64)> = (0..u32::from(n)).map(|i| (i, f64::from(i))).collect();
    let x = addr(122);
    let wallets = vec![(t.names.id(&x), 3.0)];
    let cfg = Cfg::load(w.pg()).await.unwrap();
    reads::plan(&w.svc, 1, &t, &cfg, &coins, &wallets, now)
        .await
        .unwrap();
    let planned: Vec<String> = sqlx::query_scalar(
        "SELECT subject FROM community_forensics_reads WHERE kind = 'window' ORDER BY subject",
    )
    .fetch_all(w.pg())
    .await
    .unwrap();
    let mut best: Vec<String> = (20..n).map(|i| key(5, i)).collect();
    best.sort();
    assert_eq!(planned, best, "the 100 best ranked");
    // The history ends READY_S before now.
    let (to,): (DateTime<Utc>,) = sqlx::query_as(
        "SELECT to_at FROM community_forensics_reads WHERE kind = 'history' AND subject = $1",
    )
    .bind(&x)
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!(to, now - Span::seconds(reads::READY_S));
    // Two days on, the same run's candidates: one window given up, one
    // done, one failed and backing off.
    let set = |state: &'static str, i: u8, retry: Option<DateTime<Utc>>| {
        let pg = w.pg().clone();
        async move {
            sqlx::query(
                "UPDATE community_forensics_reads SET state = $2, retry_at = $3,
                     done_at = CASE WHEN $2 = 'pending' THEN NULL ELSE $4 END
                 WHERE kind = 'window' AND subject = $1",
            )
            .bind(key(5, i))
            .bind(state)
            .bind(retry)
            .bind(now)
            .execute(&pg)
            .await
            .unwrap();
        }
    };
    let backoff = now + Span::days(2) + Span::hours(6);
    set("skipped", 30, None).await;
    set("done", 31, None).await;
    set("failed", 32, Some(backoff)).await;
    let later = now + Span::days(2);
    reads::plan(&w.svc, 2, &t, &cfg, &coins, &wallets, later)
        .await
        .unwrap();
    type Row = (String, String, DateTime<Utc>, Option<DateTime<Utc>>);
    type State = (String, DateTime<Utc>, Option<DateTime<Utc>>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT subject, state, planned_at, retry_at FROM community_forensics_reads
         WHERE kind = 'window' ORDER BY subject",
    )
    .fetch_all(w.pg())
    .await
    .unwrap();
    let by: std::collections::HashMap<String, State> = rows
        .into_iter()
        .map(|(s, st, p, r)| (s, (st, p, r)))
        .collect();
    // The one done no longer takes a place: the next best coin does.
    assert_eq!(by.len(), 101);
    assert_eq!(by[&key(5, 19)].0, "pending");
    assert!(!by.contains_key(&key(5, 18)));
    assert_eq!(by[&key(5, 30)].0, "pending", "given up, wanted again");
    assert_eq!(by[&key(5, 30)].1, later);
    assert_eq!(
        (by[&key(5, 31)].0.as_str(), by[&key(5, 31)].1),
        ("done", now)
    );
    assert_eq!(
        (
            by[&key(5, 32)].0.as_str(),
            by[&key(5, 32)].1,
            by[&key(5, 32)].2
        ),
        ("failed", later, Some(backoff)),
        "planned again, its back-off kept"
    );
    assert_eq!(by[&key(5, 99)].1, later, "still wanted: planned again");
    // The history still waiting is planned again in place, not twice.
    let (hn, hp): (i64, DateTime<Utc>) = sqlx::query_as(
        "SELECT count(*), max(planned_at) FROM community_forensics_reads WHERE kind = 'history'",
    )
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!((hn, hp), (1, later));
    // Two more days (four after the first plan): nothing the runs still
    // want has gone stale.
    let at = later + Span::days(2);
    let skipped = store::skip_stale(w.pg(), at - Span::days(reads::STALE_DAYS), at)
        .await
        .unwrap();
    assert_eq!(skipped, 0);
}

/// A history read whose request cap was lowered while it was read stops
/// there, partial, and its newest page is planned, as when a read reaches
/// the cap itself (review F8).
#[tokio::test]
async fn a_read_stopped_at_a_lowered_cap_plans_its_newest_page() {
    let now = now0();
    let Some(w) = world(now).await else { return };
    w.set("on", json!(true)).await;
    let x = addr(123);
    store::plan(
        w.pg(),
        &[store::NewRead {
            kind: store::HISTORY,
            subject: x.clone(),
            address: x.clone(),
            programs: vec![mb_service::community::live::PUMPSWAP_PROGRAM.to_string()],
            mint: None,
            from_at: now - Span::days(30),
            to_at: now - Span::days(1),
            rank: 2.0,
            reason: json!({}),
            run_id: None,
        }],
        now,
    )
    .await
    .unwrap();
    let covered = now - Span::days(20);
    sqlx::query(
        "UPDATE community_forensics_reads SET state = 'reading', requests = 5, cursor = 'c5',
             covered_from = from_at, covered_to = $1 WHERE kind = 'history'",
    )
    .bind(covered)
    .execute(w.pg())
    .await
    .unwrap();
    w.set("history_requests", json!(3)).await;
    let scan = Arc::new(ScanScript::default());
    let src = ScanSource::Script(scan.clone());
    let chain = Reader::new(
        Source::Script(Arc::new(Script::default())),
        w.pg().clone(),
        1_000_000,
    );
    reads::pass(&w.svc, &w.c, &src, &chain).await.unwrap();
    let rows: Vec<(String, String, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT kind, state, from_at, to_at FROM community_forensics_reads ORDER BY kind",
    )
    .fetch_all(w.pg())
    .await
    .unwrap();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(
        (rows[0].0.as_str(), rows[0].1.as_str()),
        ("history", "partial")
    );
    assert_eq!(rows[1].0, "history_newest");
    assert_eq!((rows[1].2, rows[1].3), (covered, now - Span::days(1)));
}
