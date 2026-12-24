//! More ways to size the narratives against a real
//! database and the CoinGecko fake (no keys, no credits): the volume reads
//! (graduates of the last 28 days alive at their latest look, 30 pools a
//! `pools/multi` call through the governor, one read a clock slot, the
//! day's calls shared out, MATRIOSHKA's own pool left out, the governor's
//! refusal said), the window method (24 hours from the latest readings, N
//! days from whole UTC days' ends, comparable once both windows are read),
//! SOL still in pools at each coin's latest look (the live looks, the long
//! looks and the look-back's read), the ranking and the movement by each
//! measure, a narrative's coin treemap, Ask's `narratives_now` by volume
//! and MCP's `find narratives`.
//!
//! Needs `MB_TEST_DATABASE_URL` (skipped without it).

use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_fakes::FakeCoinGecko;
use mb_fakes::fixtures::SynthPool;
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::agent::Actor;
use mb_service::community::ask::AskSettings;
use mb_service::community::ask::tools;
use mb_service::community::http::router_with;
use mb_service::community::narr_views::{self as nv, volume};
use mb_service::community::{Community, Config, Network, parse_exclude, web};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community_narratives::{self as narr, BuyersRead, CoinNarrative, NewTag};
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-narr-views-tests-0123456789abc";
const OWN_MINT: &str = "11111111111111111111111111111112";
const WSOL: &str = "So11111111111111111111111111111111111111112";

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pviews_{n:x}");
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

/// 20 Dec 2026, 12:00 UTC.
fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap()
}

fn day_end(d: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, d, 0, 0, 0).unwrap()
}

struct World {
    svc: Service,
    c: Arc<Community>,
    cg: FakeCoinGecko,
    url: String,
    http: reqwest::Client,
    _db: Db,
    _dir: tempfile::TempDir,
}

/// A pool as GeckoTerminal lists it: 24-hour volume in USD, SOL at 150.
fn synth(pool: &str, h24_usd: f64) -> Value {
    SynthPool {
        address: pool.to_string(),
        dex: "pumpswap",
        base_mint: "SynthMint1111111111111111111111111111111111",
        quote_mint: WSOL,
        reserve_usd: 20_000.0,
        volume_h24_usd: h24_usd,
        buyers_h24: 50,
        sellers_h24: 40,
        created_at: "2026-12-19T00:00:00Z",
        locked_pct: None,
    }
    .json()
}

async fn world(pools: Vec<Value>, daily_credits: f64) -> Option<World> {
    let db = Db::new().await?;
    let dir = tempfile::tempdir().unwrap();
    let st = Store::connect(&db.url, dir.path()).await.unwrap();
    st.migrate().await.unwrap();
    let gov = Arc::new(Governor::new(
        GovernorConfig {
            rpm: 600,
            daily_credits,
            monthly_floor: 0.0,
        },
        0.0,
    ));
    let fake = FakeCoinGecko::start(json!({"data": pools, "included": []}));
    let cg = CoinGecko::new("a-test-key", gov, st.clone())
        .with_urls(Some(&fake.url), Some(&fake.ws_url));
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
    let c = Arc::new(Community::new(Config {
        mint: OWN_MINT.into(),
        network: Network::Mainnet,
        tiers: vec![],
        rpc_url: "http://127.0.0.1:1".into(),
        domain: "localhost:4361".into(),
        secret: b"0123456789abcdef0123456789abcdef".to_vec(),
        treasury: None,
        exclude: parse_exclude(None, "").unwrap(),
        data_dir: dir.path().to_path_buf(),
        wallet_ttl: Duration::from_secs(30),
        pools_ttl: Duration::from_secs(600),
        rpc_backoff: Duration::from_millis(1),
    }));
    c.set_now(Some(t0()));
    let web_dir = dir.path().join("web");
    std::fs::create_dir_all(web_dir.join("assets")).unwrap();
    std::fs::write(
        web_dir.join("index.html"),
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"UTF-8\" />\n<title>Matrioshka</title>\n</head>\n<body><div id=\"root\"></div></body>\n</html>\n",
    )
    .unwrap();
    let app = web::edge(web::serve(
        router_with(svc.clone(), Some(c.clone())),
        web_dir,
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Some(World {
        svc,
        c,
        cg: fake,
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

    async fn get(&self, path: &str) -> (u16, Value) {
        let r = self
            .http
            .get(format!("{}{path}", self.url))
            .send()
            .await
            .unwrap();
        let s = r.status().as_u16();
        (s, r.json().await.unwrap_or(Value::Null))
    }

    async fn tag(&self, slug: &str, label: &str, parent: &str, status: &str) {
        assert!(
            narr::insert_tag(
                self.pg(),
                &NewTag {
                    slug,
                    kind: "culture",
                    label,
                    description: "A test tag.",
                    aliases: &[],
                    parent: Some(parent),
                    color: None,
                    sort: 0,
                    proposed_by: if status == "pending" {
                        "model"
                    } else {
                        "owner"
                    },
                    status,
                },
                "test",
            )
            .await
            .unwrap()
        );
    }

    /// A graduate read at `at` with its tags, creator, organic buyers and
    /// looks `(stage, hours after, SOL)` (15m/1h/6h live, 24h/3d/7d long),
    /// its pool `pool-<mint>`, 85 SOL at graduation.
    #[allow(clippy::too_many_arguments)]
    async fn coin(
        &self,
        mint: &str,
        at: DateTime<Utc>,
        big: &str,
        culture: Option<&str>,
        creator: &str,
        organic: i32,
        looks: &[(&str, i64, f64)],
    ) {
        let pool = format!("pool-{mint}");
        narr::put_coin(
            self.pg(),
            &CoinNarrative {
                mint: mint.into(),
                pool: Some(pool.clone()),
                source: "graduation".into(),
                started_at: at,
                state: "done".into(),
                about: Some("A coin.".into()),
                shown: true,
                at,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        narr::set_links(self.pg(), "coin", mint, big, culture)
            .await
            .unwrap();
        narr::put_creators(
            self.pg(),
            &[(mint.into(), pool.clone(), Some(creator.into()))],
            &json!([]),
        )
        .await
        .unwrap();
        narr::put_buyers(
            self.pg(),
            mint,
            &BuyersRead {
                state: "done".into(),
                organic,
                organic_est: organic,
                exact: true,
                evidence: json!([]),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, symbol, name, decimals,
                base_raw, quote_raw, base_vault, quote_vault, lp_mint)
             VALUES ($1, $2, $3, 9, $4, upper($2), 'Coin ' || $2, 6, 206900000000000, 85000000000, $5, $6, $7)",
        )
        .bind(&pool)
        .bind(mint)
        .bind(format!("sig-{mint}"))
        .bind(at)
        .bind(format!("bv-{mint}"))
        .bind(format!("qv-{mint}"))
        .bind(format!("lp-{mint}"))
        .execute(self.pg())
        .await
        .unwrap();
        for (stage, h, sol) in looks {
            let table = if ["15m", "1h", "6h"].contains(stage) {
                "community_looks"
            } else {
                "community_long_looks"
            };
            let after = if *stage == "15m" {
                Span::minutes(15)
            } else {
                Span::hours(*h)
            };
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "INSERT INTO {table} (pool, stage, at, facts) VALUES ($1, $2, $3, $4)"
            )))
            .bind(&pool)
            .bind(stage)
            .bind(at + after)
            .bind(json!({ "sol": sol }))
            .execute(self.pg())
            .await
            .unwrap();
        }
    }

    /// A coin the look-back read: its pool's SOL `now_sol` at `t0`.
    async fn looked_back(&self, mint: &str, at: DateTime<Utc>, big: &str, now_sol: f64) {
        let pool = format!("pool-{mint}");
        sqlx::query(
            "INSERT INTO community_backfill_graduates (pool, mint, signature, slot, graduated_at, creator,
                base_raw, quote_raw, quote_vault, symbol, name, now_sol, now_state, now_read_at)
             VALUES ($1, $2, $3, 9, $4, 'Cb', 206900000000000, 85000000000, $5, 'BACK', 'Back coin', $6, 'dying', $7)",
        )
        .bind(&pool)
        .bind(mint)
        .bind(format!("sig-{mint}"))
        .bind(at)
        .bind(format!("qv-{mint}"))
        .bind(now_sol)
        .bind(t0())
        .execute(self.pg())
        .await
        .unwrap();
        narr::put_coin(
            self.pg(),
            &CoinNarrative {
                mint: mint.into(),
                pool: Some(pool.clone()),
                source: "backfill".into(),
                started_at: at,
                state: "done".into(),
                about: Some("A coin.".into()),
                shown: true,
                at,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        narr::set_links(self.pg(), "coin", mint, big, None)
            .await
            .unwrap();
        narr::put_creators(
            self.pg(),
            &[(mint.into(), pool, Some("Cb".into()))],
            &json!([]),
        )
        .await
        .unwrap();
    }

    /// A finished read at `at` with each pool's 24-hour volume in SOL.
    async fn read_at(&self, at: DateTime<Utc>, pools: &[(&str, f64)], state: &str) {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO community_volume_runs (slot, at, due, planned, read, calls, state, finished_at)
             VALUES ($1, $1, $2, $2, $2, 1, $3, $1) RETURNING id",
        )
        .bind(at)
        .bind(pools.len() as i32)
        .bind(state)
        .fetch_one(self.pg())
        .await
        .unwrap();
        let rows: Vec<mb_store::community_narr_views::Reading> = pools
            .iter()
            .enumerate()
            .map(|(i, (p, sol))| mb_store::community_narr_views::Reading {
                pool: format!("pool-{p}"),
                at,
                h24_usd: sol * 150.0,
                sol_usd: 150.0,
                sol_usd_source: "jupiter",
                reserve_usd: Some(10_000.0),
                evidence: vec![1; 32],
                evidence_index: i as i32,
            })
            .collect();
        mb_store::community_narr_views::put_readings(self.pg(), id, &rows)
            .await
            .unwrap();
    }

    async fn lookup(&self, name: &str, input: Value) -> Result<tools::Out, tools::Miss> {
        let settings =
            AskSettings::from_settings(&mb_service::settings::load(self.pg()).await.unwrap());
        let mut cx = tools::Ctx {
            svc: &self.svc,
            c: &self.c,
            ip: "127.0.0.1",
            now: self.c.now(),
            ours: Default::default(),
            checks: 0,
            wallet: "someone",
            turn: 1,
            question: "",
            settings: &settings,
            acquiring: vec![],
            suggest: None,
            held: 0.0,
            staked: 0.0,
            stake_note: None,
        };
        tools::run(&mut cx, name, &input).await
    }

    /// Sets how often the volume is read (and forgets the kept answers).
    async fn every_h(&self, h: i64) {
        sqlx::query(
            "INSERT INTO settings (key, value, updated_by) VALUES ('community.narratives.volume_every_h', $1, 'test')
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
        )
        .bind(json!(h))
        .execute(self.pg())
        .await
        .unwrap();
        self.c.reads.answers.clear();
    }

    fn multi_calls(&self) -> Vec<String> {
        self.cg
            .calls()
            .into_iter()
            .filter(|p| p.contains("/pools/multi/"))
            .collect()
    }

    async fn calls_today(&self) -> i64 {
        narr::outside_count(self.pg(), t0().date_naive(), volume::KIND)
            .await
            .unwrap()
    }
}

fn cfg(calls_per_day: i64) -> nv::Cfg {
    nv::Cfg {
        every_h: 3,
        floor_sol: 20.0,
        calls_per_day,
    }
}

fn slugs(v: &Value) -> Vec<String> {
    v["narratives"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["tag"]["slug"].as_str().unwrap().to_string())
        .collect()
}

fn find<'a>(v: &'a Value, slug: &str) -> &'a Value {
    v["narratives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["tag"]["slug"] == slug)
        .unwrap_or_else(|| panic!("{slug} in {v}"))
}

/// The reads: alive graduates of the last 28 days, newest first, 30 a call,
/// one read a slot, the day's calls shared out, the evidence kept.
#[tokio::test]
async fn the_volume_read_takes_alive_graduates_30_a_call_through_the_governor() {
    let mut pools: Vec<Value> = (0..35)
        .map(|k| synth(&format!("pool-g{k:02}"), 15_000.0))
        .collect();
    for p in ["pool-dead", "pool-old", "pool-fresh", "pool-own"] {
        pools.push(synth(p, 15_000.0));
    }
    let Some(w) = world(pools, 100_000.0).await else {
        return;
    };
    let t = t0();
    for k in 0..35 {
        w.coin(
            &format!("g{k:02}"),
            t - Span::hours(2 + k),
            "ai",
            None,
            &format!("C{k}"),
            5,
            &[("1h", 1, 60.0)],
        )
        .await;
    }
    // Dead at its latest look (alive at 15 minutes): not read.
    w.coin(
        "dead",
        t - Span::hours(3),
        "ai",
        None,
        "Cd",
        5,
        &[("15m", 0, 70.0), ("1h", 1, 2.0)],
    )
    .await;
    // Graduated 30 days ago: past the reach.
    w.coin(
        "old",
        t - Span::days(30),
        "ai",
        None,
        "Co",
        5,
        &[("1h", 1, 60.0)],
    )
    .await;
    // Ten minutes old, no look yet: read.
    w.coin("fresh", t - Span::minutes(10), "ai", None, "Cf", 0, &[])
        .await;
    // MATRIOSHKA's own pool: never.
    w.coin(
        OWN_MINT,
        t - Span::hours(1),
        "crypto",
        None,
        "Cm",
        0,
        &[("15m", 0, 80.0)],
    )
    .await;

    let r = volume::pass(&w.svc, &w.c, &cfg(300), t)
        .await
        .unwrap()
        .expect("due");
    assert_eq!((r.due, r.planned, r.read, r.calls), (36, 36, 36, 2));
    assert_eq!(r.state, "done");
    let calls = w.multi_calls();
    assert_eq!(calls.len(), 2);
    let asked: Vec<&str> = calls
        .iter()
        .flat_map(|c| c.rsplit('/').next().unwrap().split(','))
        .collect();
    assert_eq!(asked.len(), 36);
    assert_eq!(asked[0], "pool-fresh", "newest first");
    assert_eq!(calls[0].rsplit('/').next().unwrap().split(',').count(), 30);
    for p in ["pool-dead", "pool-old", "pool-own"] {
        assert!(!asked.contains(&p), "{p} not asked");
    }
    // Shown in SOL at the pools' own quote price (no brain price stored): 15,000 / 150.
    let (n, sol, src, ev): (i64, f64, String, i64) = sqlx::query_as(
        "SELECT count(*), min(h24_sol), min(sol_usd_source),
                count(*) FILTER (WHERE length(evidence) = 32)
         FROM community_pool_volume",
    )
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!((n, sol, src.as_str(), ev), (36, 100.0, "pool", 36));
    assert_eq!(w.calls_today().await, 2);
    // One read a slot.
    assert!(
        volume::pass(&w.svc, &w.c, &cfg(300), t + Span::minutes(30))
            .await
            .unwrap()
            .is_none()
    );
    // The next slot with 8 calls a day: one call a read, the newest 30 of the 35 due.
    let r = volume::pass(&w.svc, &w.c, &cfg(8), t + Span::hours(3))
        .await
        .unwrap()
        .expect("due");
    assert_eq!((r.due, r.planned, r.read, r.calls), (35, 30, 30, 1));
    assert_eq!(r.state, "done");
    assert_eq!(
        r.note.as_deref(),
        Some("5 of 35 due pools past the day's calls (oldest graduates left out)")
    );
    // The day's calls used: nothing read, and the read doesn't cover its slot.
    let r = volume::pass(&w.svc, &w.c, &cfg(3), t + Span::hours(6))
        .await
        .unwrap()
        .expect("due");
    assert_eq!((r.planned, r.read, r.calls), (0, 0, 0));
    assert_eq!(r.state, "partial");
    assert_eq!(r.note.as_deref(), Some("the day's calls are used"));
    assert_eq!(w.calls_today().await, 3);
    // Off: no read.
    let off = nv::Cfg {
        every_h: 0,
        ..cfg(300)
    };
    assert!(
        volume::pass(&w.svc, &w.c, &off, t + Span::hours(9))
            .await
            .unwrap()
            .is_none()
    );
    // The status says it all, credited to CoinGecko.
    let (s, v) = w.get("/api/community/narratives/volume").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["format"], "mb-narratives-volume/1");
    assert_eq!(v["reads"].as_array().unwrap().len(), 3);
    assert_eq!(v["reads"][0]["state"], "partial");
    assert_eq!(v["calls_today"], 3);
    assert_eq!(v["sources"], json!(["coingecko"]));
    assert!(
        v["note"]
            .as_str()
            .unwrap()
            .contains("bots and wash trading")
    );
}

/// Migration 9035 seeds the volume settings with their defaults.
#[tokio::test]
async fn the_migration_seeds_the_volume_settings() {
    let Some(w) = world(vec![], 100_000.0).await else {
        return;
    };
    let rows: Vec<(String, Value, String)> = sqlx::query_as(
        "SELECT key, value, updated_by FROM settings WHERE key LIKE 'community.narratives.volume%' ORDER BY key",
    )
    .fetch_all(w.pg())
    .await
    .unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| (r.0.as_str(), r.1.clone(), r.2.as_str()))
            .collect::<Vec<_>>(),
        vec![
            (
                "community.narratives.volume_calls_per_day",
                json!(300),
                "migration 9035"
            ),
            (
                "community.narratives.volume_every_h",
                json!(3),
                "migration 9035"
            ),
            (
                "community.narratives.volume_floor_sol",
                json!(20),
                "migration 9035"
            ),
        ]
    );
    assert_eq!(
        nv::Cfg::load(&w.svc).await.unwrap(),
        nv::Cfg::from_settings(&mb_service::settings::Settings::defaults())
    );
}

/// CoinGecko's budget used: the governor refuses, the read ends failed and
/// says why, nothing is spent.
#[tokio::test]
async fn the_governor_refusing_ends_the_read_failed() {
    let Some(w) = world(vec![synth("pool-g1", 1000.0)], 0.0).await else {
        return;
    };
    w.coin(
        "g1",
        t0() - Span::hours(2),
        "ai",
        None,
        "C1",
        5,
        &[("1h", 1, 60.0)],
    )
    .await;
    let r = volume::pass(&w.svc, &w.c, &cfg(300), t0())
        .await
        .unwrap()
        .expect("due");
    assert_eq!(r.state, "failed");
    assert!(r.note.unwrap().starts_with("CoinGecko's budget"));
    assert!(w.multi_calls().is_empty(), "nothing sent");
    // The call never made isn't counted against the day's calls (review F3).
    assert_eq!(w.calls_today().await, 0);
}

/// The 24-hour volume is the latest finished read at or before now, no
/// older than the read interval and an hour, whatever the interval (review
/// F2): at 12 hours a read 7 hours old still counts, at the default 3 hours
/// one 3 hours 30 minutes old does (a read runs late), and the 24 hours
/// before take the latest finished read at or before then.
#[tokio::test]
async fn the_24_hour_volume_is_the_latest_finished_read_at_any_interval() {
    let Some(w) = world(vec![], 100_000.0).await else {
        return;
    };
    let t = t0();
    w.coin(
        "x1",
        t - Span::days(1) - Span::hours(2),
        "ai",
        None,
        "C1",
        30,
        &[("1h", 1, 60.0)],
    )
    .await;
    // Reads every 12 hours: the latest finished 7 hours ago, a partial one since (not taken).
    w.every_h(12).await;
    w.read_at(t - Span::hours(7), &[("x1", 40.0)], "done").await;
    w.read_at(t - Span::hours(1), &[("x1", 99.0)], "partial")
        .await;
    // The day before: a read 9 hours before the point 24 hours back (within 13 hours).
    w.read_at(t - Span::hours(33), &[("x1", 25.0)], "done")
        .await;
    let (s, m) = w.get("/api/community/narratives/movement?days=1").await;
    assert_eq!(s, 200, "{m}");
    let ai = find(&m, "ai");
    assert_eq!(ai["volume"], json!(40.0));
    assert_eq!(ai["volume_prev"], json!(25.0));
    assert_eq!(m["compare"]["volume_whole"], json!(true));
    assert_eq!(m["compare"]["volume"], json!(true), "{}", m["compare"]);
    // The coin list reads the same.
    let (_, c) = w
        .get("/api/community/narratives/tags/ai/coins?days=1&by=volume")
        .await;
    assert_eq!(c["coins"][0]["value"], json!(40.0));
    // Every 3 hours: the 7-hour-old read is too old (3 + 1 hours); one 3 hours 30 minutes old counts.
    w.every_h(3).await;
    let (_, m) = w.get("/api/community/narratives/movement?days=1").await;
    assert_eq!(m["compare"]["volume_whole"], json!(false));
    w.read_at(t - Span::minutes(210), &[("x1", 12.0)], "done")
        .await;
    w.c.reads.answers.clear();
    let (_, m) = w.get("/api/community/narratives/movement?days=1").await;
    assert_eq!(find(&m, "ai")["volume"], json!(12.0));
    assert_eq!(m["compare"]["volume_whole"], json!(true));
}

/// Coins for the method: AI (x1 new this week, x2 three weeks old and still
/// trading, a look-back coin), Hat Cat under Animals (y1 this week, y0 the
/// week before), Politics (z1 only traded). Reads at every day's end from
/// Dec 6 to Dec 20, and at noon on Dec 20 with twice the volume.
async fn seed_method(w: &World) {
    let t = t0();
    w.tag("hat-cat", "Hat Cat", "animals", "active").await;
    w.tag("secret-pet", "Secret Pet", "animals", "pending")
        .await;
    w.coin(
        "x1",
        t - Span::days(2),
        "ai",
        None,
        "C1",
        30,
        &[("1h", 1, 60.0), ("24h", 24, 40.0)],
    )
    .await;
    w.coin(
        "x2",
        t - Span::days(20),
        "ai",
        None,
        "C2",
        50,
        &[("1h", 1, 70.0), ("7d", 168, 75.0)],
    )
    .await;
    w.looked_back("b1", t - Span::days(1), "ai", 33.0).await;
    w.coin(
        "y1",
        t - Span::days(3),
        "animals",
        Some("hat-cat"),
        "C3",
        10,
        &[("15m", 0, 80.0), ("1h", 1, 70.0)],
    )
    .await;
    w.coin(
        "y0",
        t - Span::days(9),
        "animals",
        Some("hat-cat"),
        "C4",
        12,
        &[("1h", 1, 50.0)],
    )
    .await;
    w.coin(
        "z1",
        t - Span::days(20),
        "politics",
        None,
        "C5",
        3,
        &[("1h", 1, 60.0)],
    )
    .await;
    for d in 6..=20 {
        w.read_at(
            day_end(d),
            &[("x1", 10.0), ("x2", 20.0), ("y1", 5.0), ("z1", 1.0)],
            "done",
        )
        .await;
    }
    w.read_at(
        t,
        &[("x1", 20.0), ("x2", 40.0), ("y1", 10.0), ("z1", 2.0)],
        "done",
    )
    .await;
}

/// The window method through the routes: 7 days are the 7 whole UTC days
/// before today, 24 hours the latest readings; volume compares once both
/// windows are read; SOL in pools is at each coin's latest look.
#[tokio::test]
async fn the_ranking_and_the_movement_by_volume_and_pool_sol() {
    let Some(w) = world(vec![], 100_000.0).await else {
        return;
    };
    seed_method(&w).await;
    // The movement, 7 days: AI 7 × 30, Animals (Hat Cat) 7 × 5, Politics 7 × 1.
    let (s, m) = w.get("/api/community/narratives/movement?days=7").await;
    assert_eq!(s, 200, "{m}");
    let ai = find(&m, "ai");
    assert_eq!(ai["volume"], json!(210.0));
    assert_eq!(ai["volume_prev"], json!(210.0));
    assert_eq!(m["pump"]["volume"], json!(252.0));
    assert_eq!(ai["measures"]["volume"]["share"], json!(83.3));
    assert_eq!(ai["measures"]["volume"]["momentum"], json!(0.0));
    assert_eq!(ai["measures"]["volume"]["rank"], json!(1));
    assert_eq!(find(&m, "hat-cat")["volume"], json!(35.0));
    // Politics only traded: listed after, with no people.
    let p = find(&m, "politics");
    assert_eq!(p["only_traded"], json!(true));
    assert_eq!(p["people"], json!(0));
    assert_eq!(p["volume"], json!(7.0));
    assert_eq!(m["compare"]["volume"], json!(true), "{}", m["compare"]);
    assert_eq!(m["compare"]["volume_words"], Value::Null);
    assert!(
        m["volume_method"]
            .as_str()
            .unwrap()
            .contains("the 7 whole UTC days before today (Dec 13 to Dec 19)")
    );
    assert_eq!(m["sources"], json!(["solana", "coingecko"]));
    // SOL in pools: x1 at its 24-hour look (40) and the look-back's b1 (33); x2 started before.
    assert_eq!(ai["pool_sol"], json!(73.0));
    // Hat Cat: y1 at its 1-hour look (70) now, y0 (50) the week before.
    let hc = find(&m, "hat-cat");
    assert_eq!(
        (hc["pool_sol"].clone(), hc["pool_sol_prev"].clone()),
        (json!(70.0), json!(50.0))
    );
    // The window before has too few coins to compare by graduations, so pool SOL waits too.
    assert_eq!(m["compare"]["pool_sol"], json!(false));
    // A model's pending tag never shows.
    assert!(!slugs(&m).contains(&"secret-pet".to_string()));

    // 24 hours: the noon readings; the 24 hours before has no reading near it.
    let (_, m1) = w.get("/api/community/narratives/movement?days=1").await;
    assert_eq!(find(&m1, "ai")["volume"], json!(60.0));
    assert_eq!(m1["compare"]["volume"], json!(false));
    assert!(
        m1["compare"]["volume_words"]
            .as_str()
            .unwrap()
            .contains("Volume can't be compared with the 24 hours before yet")
    );

    // The ranking by volume: AI, Animals, Politics (only traded), Hat Cat's share inside Animals.
    let (s, r) = w.get("/api/community/narratives?days=7&by=volume").await;
    assert_eq!(s, 200, "{r}");
    assert_eq!(r["by"], "volume");
    assert_eq!(slugs(&r)[..3], ["ai", "animals", "hat-cat"]);
    assert!(slugs(&r).contains(&"politics".to_string()));
    assert_eq!(find(&r, "ai")["volume"], json!(210.0));
    // 210 SOL by 32 people (x1's creator and 30 buyers, the look-back coin's creator; x2 started before).
    assert_eq!(find(&r, "ai")["participation"], json!(32));
    assert_eq!(find(&r, "ai")["per_person"], json!(6.56));
    assert_eq!(r["volume_whole"], json!(true));
    assert!(r["volume_note"].as_str().unwrap().contains("bots"));
    assert_eq!(r["sources"], json!(["solana", "coingecko"]));
    // By people: as before, no narrative that only traded.
    let (_, r) = w.get("/api/community/narratives?days=7").await;
    assert_eq!(r["by"], "people");
    assert!(!slugs(&r).contains(&"politics".to_string()));
    // By SOL in pools.
    let (_, r) = w.get("/api/community/narratives?days=7&by=pool_sol").await;
    assert_eq!(slugs(&r)[0], "ai");
    // A measure that isn't one.
    let (s, e) = w.get("/api/community/narratives?days=7&by=usd").await;
    assert_eq!(s, 400);
    assert_eq!(e["code"], "bad_request");
}

/// Volume compares only once both windows are read: reads that began on
/// Dec 18 cover two days of this week and none of the week before.
#[tokio::test]
async fn volume_waits_until_the_reads_cover_the_window_before() {
    let Some(w) = world(vec![], 100_000.0).await else {
        return;
    };
    w.coin(
        "x1",
        t0() - Span::days(2),
        "ai",
        None,
        "C1",
        30,
        &[("1h", 1, 60.0)],
    )
    .await;
    // A read cut off part way doesn't cover its slot.
    w.read_at(day_end(18) + Span::hours(15), &[("x1", 10.0)], "done")
        .await;
    w.read_at(day_end(19), &[("x1", 10.0)], "done").await;
    w.read_at(day_end(20), &[("x1", 10.0)], "done").await;
    w.read_at(day_end(17), &[("x1", 10.0)], "partial").await;
    let (_, m) = w.get("/api/community/narratives/movement?days=7").await;
    assert_eq!(m["compare"]["volume"], json!(false));
    assert_eq!(m["compare"]["volume_whole"], json!(false));
    assert_eq!(m["compare"]["volume_days_read"], json!(2));
    let words = m["compare"]["volume_words"].as_str().unwrap();
    assert!(
        words.starts_with("Volume is read for 2 of these 7 days so far. The brain began reading pools' volume on Dec 18."),
        "{words}"
    );
    assert!(words.ends_with("by Jan 1."), "{words}");
    // The partial read's readings still count where nothing better is near.
    assert_eq!(find(&m, "ai")["volume"], json!(30.0));
}

/// A narrative's coin treemap: the window's coins by each measure, the
/// largest few and the rest in one block, the ones left out said.
#[tokio::test]
async fn the_coin_treemap_sizes_a_narratives_coins() {
    let Some(w) = world(vec![], 100_000.0).await else {
        return;
    };
    seed_method(&w).await;
    let (s, v) = w
        .get("/api/community/narratives/tags/ai/coins?days=7&by=volume&top=1")
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["format"], "mb-narrative-coins/1");
    assert_eq!(v["by"], "volume");
    // x2 traded 140 SOL in the 7 days though it started three weeks ago; x1 70.
    assert_eq!(v["coins"][0]["mint"], "x2");
    assert_eq!(v["coins"][0]["value"], json!(140.0));
    assert_eq!(v["coins"][0]["in_window"], json!(false));
    assert_eq!(v["coins"][0]["kept_pct"], json!(88.2));
    assert_eq!(v["coins"][0]["state"], "alive");
    assert_eq!(v["coins"][0]["symbol"], "X2");
    assert_eq!(v["other"]["coins"], json!(1));
    assert_eq!(v["other"]["value"], json!(70.0));
    // The look-back coin had no volume read.
    assert_eq!(v["in_window"], json!(3));
    assert_eq!(v["left_out"], json!(1));
    assert!(
        v["left_out_words"]
            .as_str()
            .unwrap()
            .contains("1 coin had no volume read")
    );
    assert_eq!(v["sources"], json!(["solana", "coingecko"]));
    assert!(v["volume_note"].as_str().unwrap().contains("wash trading"));
    // By people: x1 (its creator and 30 buyers), b1 (its creator alone); x2 started before.
    let (_, v) = w
        .get("/api/community/narratives/tags/ai/coins?days=7&by=people")
        .await;
    let mints: Vec<&str> = v["coins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["mint"].as_str().unwrap())
        .collect();
    assert_eq!(mints, vec!["x1", "b1"]);
    assert_eq!(v["coins"][0]["value"], json!(31));
    assert_eq!(v["coins"][1]["value"], json!(1));
    assert_eq!(
        v["coins"][1]["state"], "dying",
        "33 of 85 SOL at the look-back's read"
    );
    assert_eq!(v["totals"]["people"], json!(32));
    // By SOL in pools.
    let (_, v) = w
        .get("/api/community/narratives/tags/ai/coins?days=7&by=pool_sol")
        .await;
    assert_eq!(v["coins"][0]["mint"], "x1");
    assert_eq!(v["coins"][0]["value"], json!(40.0));
    // Graduations doesn't size a coin: people instead, said.
    let (_, v) = w
        .get("/api/community/narratives/tags/ai/coins?days=7&by=graduations")
        .await;
    assert_eq!(v["by"], "people");
    assert!(v["by_note"].as_str().is_some());
    // A cultural tag's coins.
    let (_, v) = w
        .get("/api/community/narratives/tags/hat-cat/coins?days=28&by=volume")
        .await;
    assert_eq!(v["coins"][0]["mint"], "y1");
    // No such narrative, a pending one, a bad measure.
    assert_eq!(
        w.get("/api/community/narratives/tags/nope/coins").await.0,
        404
    );
    assert_eq!(
        w.get("/api/community/narratives/tags/secret-pet/coins")
            .await
            .0,
        404
    );
    assert_eq!(
        w.get("/api/community/narratives/tags/ai/coins?by=usd")
            .await
            .0,
        400
    );
}

/// Ask: "which narratives have the most volume this week?", with the bots
/// caveat; and agents' `find narratives`.
#[tokio::test]
async fn ask_and_agents_rank_by_volume() {
    let Some(w) = world(vec![], 100_000.0).await else {
        return;
    };
    seed_method(&w).await;
    // The routes attach the feature to the service (agents read it there).
    let _ = w.get("/api/community/narratives/volume").await;
    let o = w
        .lookup("narratives_now", json!({"by": "volume", "days": 7}))
        .await
        .unwrap();
    assert_eq!(o.body["ranked_by"], "volume");
    assert_eq!(o.body["narratives"][0]["slug"], "ai");
    assert_eq!(o.body["narratives"][0]["volume_sol"], json!(210.0));
    assert!(
        o.body["volume_note"]
            .as_str()
            .unwrap()
            .contains("bots and wash trading included")
    );
    assert_eq!(o.label, "Narratives by volume, last 7 days");
    assert_eq!(
        nv::ask::sources("narratives_now", &o),
        vec!["solana".to_string(), "coingecko".to_string()]
    );
    let text = o.body.to_string().to_lowercase();
    for bad in ["usd", "$", "whale", "profit"] {
        assert!(!text.contains(bad), "{bad}");
    }
    assert!(
        w.lookup("narratives_now", json!({"by": "usd"}))
            .await
            .is_err()
    );
    // By people, unchanged.
    let o = w.lookup("narratives_now", json!({})).await.unwrap();
    assert_eq!(o.body["ranked_by"], "people");
    // MCP.
    w.c.reads.answers.clear();
    let v = mb_service::mcp::call(
        &w.svc,
        &Actor::Public,
        "find",
        &json!({"kind": "narratives", "by": "volume", "days": 7, "limit": 2}),
    )
    .await
    .unwrap();
    // Agents read the route's kept answer, built on the public reads' pool (review F4).
    let kept =
        w.c.reads
            .answers
            .fresh(&"narratives:7:volume".to_string())
            .expect("kept for 30 s");
    let (_, route) = w.get("/api/community/narratives?days=7&by=volume").await;
    assert_eq!(route, kept, "the route answers what agents read");
    assert_eq!(v["kind"], "narratives");
    assert_eq!(v["items"]["by"], "volume");
    assert_eq!(v["items"]["narratives"].as_array().unwrap().len(), 2);
    assert_eq!(v["items"]["narratives"][0]["slug"], "ai");
    assert_eq!(v["items"]["narratives"][0]["volume_sol"], json!(210.0));
    assert!(
        mb_service::mcp::call(
            &w.svc,
            &Actor::Public,
            "find",
            &json!({"kind": "narratives", "by": "usd"}),
        )
        .await
        .is_err()
    );
}

/// The measures at production's scale (by hand: `cargo test -p mb-service
/// --test community_narr_views at_scale -- --ignored --nocapture`): 28 days
/// of 700 graduates a day with looks, narratives and tags, 1,000 pools read
/// every 3 hours; prints how long the ranking, the movement and a coin list
/// take to build.
#[tokio::test]
#[ignore]
async fn at_scale() {
    let Some(w) = world(vec![], 100_000.0).await else {
        return;
    };
    let t = t0();
    let n = 700 * 28;
    sqlx::query(
        "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, symbol, name, decimals,
            base_raw, quote_raw, base_vault, quote_vault, lp_mint)
         SELECT 'pool-s' || i, 's' || i, 'sig-s' || i, i, $1 - (i * interval '2 minutes'), 'S', 'S', 6,
                206900000000000, 85000000000, 'bv' || i, 'qv' || i, 'lp' || i
         FROM generate_series(1, $2) i",
    )
    .bind(t)
    .bind(n)
    .execute(w.pg())
    .await
    .unwrap();
    for (stage, table, h) in [
        ("15m", "community_looks", 0.25),
        ("1h", "community_looks", 1.0),
        ("6h", "community_looks", 6.0),
        ("24h", "community_long_looks", 24.0),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO {table} (pool, stage, at, facts)
             SELECT pool, $1, graduated_at + ($2 * interval '1 hour'), jsonb_build_object('sol', 10 + (random() * 80)::int)
             FROM community_graduations WHERE graduated_at + ($2 * interval '1 hour') < $3"
        )))
        .bind(stage)
        .bind(h)
        .bind(t)
        .execute(w.pg())
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO community_coin_narratives (mint, pool, source, started_at, state, about, shown, at)
         SELECT mint, pool, 'graduation', graduated_at, 'done', 'A coin.', true, graduated_at FROM community_graduations",
    )
    .execute(w.pg())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO community_tag_links (kind, ref, layer, slug)
         SELECT 'coin', mint, 'big', (ARRAY['ai','politics','animals','people','gaming','crypto','events','internet'])[1 + (abs(hashtext(mint)) % 8)]
         FROM community_graduations",
    )
    .execute(w.pg())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO community_coin_participation (mint, pool, creator, buyers_state, organic, organic_est, exact)
         SELECT mint, pool, 'c' || (abs(hashtext(mint)) % 5000), 'done', 5, 5, true FROM community_graduations",
    )
    .execute(w.pg())
    .await
    .unwrap();
    // 1,000 pools read every 3 hours for 28 days.
    for k in 0..(28 * 8) {
        let at = t - Span::hours(3 * k);
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO community_volume_runs (slot, at, due, planned, read, calls, state, finished_at)
             VALUES ($1, $1, 1000, 1000, 1000, 34, 'done', $1) RETURNING id",
        )
        .bind(at)
        .fetch_one(w.pg())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO community_pool_volume (pool, at, run_id, h24_usd, sol_usd, sol_usd_source, evidence, evidence_index)
             SELECT pool, $1, $2, 1000 + random() * 50000, 150, 'jupiter', '\\x00', 0
             FROM community_graduations WHERE graduated_at < $1 ORDER BY graduated_at DESC LIMIT 1000",
        )
        .bind(at)
        .bind(id)
        .execute(w.pg())
        .await
        .unwrap();
    }
    sqlx::query("ANALYZE").execute(w.pg()).await.unwrap();
    for path in [
        "/api/community/narratives?days=7&by=volume",
        "/api/community/narratives?days=28&by=pool_sol",
        "/api/community/narratives/movement?days=7",
        "/api/community/narratives/movement?days=28",
        "/api/community/narratives/tags/ai/coins?days=7&by=volume",
        "/api/community/narratives/tags/ai/coins?days=28&by=people",
    ] {
        let start = std::time::Instant::now();
        let (s, v) = w.get(path).await;
        println!("{path}: {s} in {:?}", start.elapsed());
        assert_eq!(s, 200, "{v}");
    }
    let start = std::time::Instant::now();
    let due = mb_store::community_narr_views::due_pools(w.pg(), t, t - Span::days(28), 20.0, &[])
        .await
        .unwrap();
    println!("due pools: {} in {:?}", due.len(), start.elapsed());
}
