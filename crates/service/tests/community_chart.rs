//! A coin's chart with the brain's markers (`community::chart`), over HTTP
//! against a fresh database: the three real graduates of 19 Dec 2026
//! (production rows, mainnet: USQR's pool 51BDEh… failed its check at 02:32
//! for a split supply and was emptied by the 1-hour look) with a take shown
//! and one held back, a move and a live alert; the candles' sources in
//! Ask's order (CoinGecko's candles, else the brain's reserve readings,
//! else its looks as points) and the candle size per range; a coin the
//! brain has never followed; the limits, the cache and the refusals; and
//! "Collect its history" through Ask's acquire-on-demand (staked wallets
//! only). The markers' words are tested against the same rows in
//! `community::chart`'s unit tests.
//! Needs MB_TEST_DATABASE_URL (each test makes and drops its own database).

use std::collections::HashSet;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{DateTime, TimeZone, Utc};
use mb_fakes::FakeSolana;
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::chart::{self, PER_VISITOR};
use mb_service::community::http::router_with;
use mb_service::community::{Community, Config, Network, TOKEN_2022, check, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use serde_json::{Value, json};
use solana_keypair::Keypair;
use solana_signer::Signer;
use sqlx::Connection;

const OWNER: &str = "owner-token-for-chart-tests-0123456789wxyz";
const ORIGIN: &str = "http://localhost:4361";
const TOKENS: u64 = 1_000_000;
const USQR: &str = "51BDEhaTxfvqtQRyT3cVrJfRyDLZQgNEQqEggD8o4eXp";
const USQR_MINT: &str = "31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump";
const X6: &str = "2X6EqgPu83k77Phq57NmKcsgjqMnAn3Rbqxa1mBb1HUm";
const CE: &str = "3cEenyqY4DD7ZhEv1FL2v1hrfULXi74cwwuivg2gRMHY";
const WSOL: &str = "So11111111111111111111111111111111111111112";
const USDC: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pchart_{n:x}");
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

fn addr(seed: u8, tag: u8) -> String {
    let mut k = [seed; 32];
    k[0] = tag;
    bs58::encode(k).into_string()
}

fn sig(seed: u8) -> String {
    bs58::encode([seed; 64]).into_string()
}

/// 19 Dec 2026, 14:00 UTC: after the three real graduates' 6-hour looks.
fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 19, 14, 0, 0).unwrap()
}

fn ts(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_str(&format!("{s}00"), "%Y-%m-%d %H:%M:%S%.f%#z")
        .or_else(|_| DateTime::parse_from_str(&format!("{s}00"), "%Y-%m-%d %H:%M:%S%#z"))
        .unwrap()
        .with_timezone(&Utc)
}

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/tests/fixtures/community/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

struct World {
    svc: Service,
    c: Arc<Community>,
    fake: FakeSolana,
    url: String,
    http: reqwest::Client,
    _db: Db,
    _dir: tempfile::TempDir,
}

async fn world() -> Option<World> {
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
    // Anchoring as on this site now: off (the default status).
    let svc = Service::new(
        st.clone(),
        cg,
        OWNER,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    let fake = FakeSolana::start();
    let mint = addr(200, 9);
    let mut d = vec![0u8; 82];
    d[44] = 6;
    d[45] = 1;
    fake.set_account(&mint, TOKEN_2022, d);
    fake.set_token_supply(&mint, 1_000_000_000 * TOKENS);
    let pool = check::canonical_pool(&mint).unwrap();
    fake.set_token_account(&addr(1, 90), &mint, &pool, 200_000_000 * TOKENS);
    let treasury = addr(201, 9);
    fake.set_token_account(&addr(2, 90), &mint, &treasury, 100_000_000 * TOKENS);
    let c = Arc::new(Community::new(Config {
        mint,
        network: Network::Mainnet,
        tiers: vec![],
        rpc_url: fake.url.clone(),
        domain: "localhost:4361".into(),
        secret: b"0123456789abcdef0123456789abcdef".to_vec(),
        treasury: Some(treasury.clone()),
        exclude: parse_exclude(Some(&treasury), "").unwrap(),
        data_dir: dir.path().to_path_buf(),
        wallet_ttl: Duration::from_secs(30),
        pools_ttl: Duration::from_secs(600),
        rpc_backoff: Duration::from_millis(1),
    }));
    c.set_now(Some(t0()));
    let app = router_with(svc.clone(), Some(c.clone()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Some(World {
        svc,
        c,
        fake,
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

    async fn get(&self, path: &str) -> reqwest::Response {
        self.http
            .get(format!("{}{path}", self.url))
            .send()
            .await
            .unwrap()
    }

    async fn json(&self, path: &str) -> Value {
        let r = self.get(path).await;
        assert_eq!(r.status(), 200, "{path}");
        assert_eq!(
            r.headers()["cache-control"].to_str().unwrap(),
            "public, max-age=30",
            "{path}"
        );
        r.json().await.unwrap()
    }

    async fn post(&self, path: &str, cookie: Option<&str>, origin: bool) -> reqwest::Response {
        let mut r = self
            .http
            .post(format!("{}{path}", self.url))
            .header("content-type", "application/json")
            .body("{}");
        if origin {
            r = r.header("origin", ORIGIN);
        }
        if let Some(c) = cookie {
            r = r.header("cookie", c);
        }
        r.send().await.unwrap()
    }

    async fn set(&self, k: &str, v: Value) {
        mb_store::mind::set_setting(self.pg(), k, &v, "owner")
            .await
            .unwrap();
    }

    fn holder(&self, tag: u8, tokens: u64) -> Keypair {
        let kp = Keypair::new();
        self.fake.set_token_account(
            &addr(tag, 91),
            &self.c.cfg.mint,
            &kp.pubkey().to_string(),
            tokens * TOKENS,
        );
        self.c.forget_cache();
        kp
    }

    /// A holder whose tokens are staked: today's allowance says so (as the
    /// stake read would; this world has no stake pools).
    async fn staker(&self, tag: u8, tokens: u64) -> Keypair {
        let kp = self.holder(tag, tokens);
        sqlx::query(
            "INSERT INTO community_ask_allowances (day, wallet, held, staked, circulating, share, allowance, tester, why, at)
             VALUES ($1, $2, 0, $3, 650000000, 0.1, 5, false, NULL, $4)",
        )
        .bind(self.c.now().date_naive())
        .bind(kp.pubkey().to_string())
        .bind(tokens as f64)
        .bind(self.c.now())
        .execute(self.pg())
        .await
        .unwrap();
        kp
    }

    async fn login(&self, kp: &Keypair) -> String {
        let wallet = kp.pubkey().to_string();
        let v: Value = self
            .get(&format!("/api/community/nonce?wallet={wallet}"))
            .await
            .json()
            .await
            .unwrap();
        let s = kp.sign_message(v["message"].as_str().unwrap().as_bytes());
        let r = self
            .http
            .post(format!("{}/api/community/login", self.url))
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .body(
                json!({"wallet": wallet, "signature": s.to_string(), "nonce": v["nonce"]})
                    .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        let set = r.headers()["set-cookie"].to_str().unwrap().to_string();
        set.split(';').next().unwrap().to_string()
    }

    async fn screen(&self, pool: &str, at: DateTime<Utc>, pass: bool, rules: Value) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO screens (pool, mint, at, config_hash, pass, rules, facts) VALUES ($1, 'm', $2, 'h', $3, $4, '{}') RETURNING id",
        )
        .bind(pool)
        .bind(at)
        .bind(pass)
        .bind(rules)
        .fetch_one(self.pg())
        .await
        .unwrap()
    }

    async fn take(&self, pool: &str, stage: &str, at: DateTime<Utc>, text: &str, shown: bool) {
        sqlx::query(
            "INSERT INTO community_takes (pool, stage, at, text, model, shown) VALUES ($1, $2, $3, $4, 'claude-haiku', $5)",
        )
        .bind(pool)
        .bind(stage)
        .bind(at)
        .bind(text)
        .bind(shown)
        .execute(self.pg())
        .await
        .unwrap();
    }

    async fn sol_price(&self, at: DateTime<Utc>, usd: f64) {
        sqlx::query(
            "INSERT INTO external_quotes (venue, mint_in, mint_out, amount_in, amount_out, min_out, slippage_bps,
                route_label, valid_for_us, event_time, available_at)
             VALUES ('jupiter', $1, $2, 1000000000, $3::numeric, 0, 50, 'r', 0, $4, $4)",
        )
        .bind(WSOL)
        .bind(USDC)
        .bind((usd * 1e6).round() as i64)
        .bind(at)
        .execute(self.pg())
        .await
        .unwrap();
    }

    /// The three real graduates of 19 Dec 2026 as production stored them,
    /// with their first checks (USQR's at 02:32:28, a split supply).
    async fn real_graduates(&self) -> i64 {
        let rows = fixture("viral-looks.json")["rows"]
            .as_array()
            .unwrap()
            .clone();
        let mut seen = HashSet::new();
        for r in &rows {
            let pool = r["pool"].as_str().unwrap();
            if seen.insert(pool.to_string()) {
                let symbol = match &pool[..6] {
                    "51BDEh" => "USQR",
                    "2X6Eqg" => "USQR2",
                    _ => "BXX",
                };
                insert_graduation(
                    self.pg(),
                    pool,
                    r["mint"].as_str().unwrap(),
                    symbol,
                    ts(r["graduated_at"].as_str().unwrap()),
                    r["quote_raw"].as_str().unwrap().parse().unwrap(),
                )
                .await;
            }
            sqlx::query("INSERT INTO community_looks (pool, stage, at, facts, evidence) VALUES ($1, $2, $3, $4, $5)")
                .bind(pool)
                .bind(r["stage"].as_str().unwrap())
                .bind(ts(r["at"].as_str().unwrap()))
                .bind(&r["facts"])
                .bind(&r["evidence"])
                .execute(self.pg())
                .await
                .unwrap();
        }
        let split = json!([{"rule": "split_supply", "pass": false, "reason": "about 2,000 wallets hold exactly the same amount: 99.7% of the coin", "read": {"split_pct": 99.7}}]);
        let holders = json!([{"rule": "holders", "pass": false, "reason": "the top 10 holders (not counting the pool) hold over 50% (or unknown)", "read": {"top10_ex_pool_pct": 99.7}}]);
        let id = self
            .screen(USQR, ts("2026-12-19 02:32:28+"), false, split)
            .await;
        self.screen(X6, ts("2026-12-19 03:31:14+"), false, holders.clone())
            .await;
        self.screen(CE, ts("2026-12-19 07:19:29+"), false, holders)
            .await;
        id
    }

    /// USQR's later records: a take shown and one held back, the outflow
    /// that emptied its pool and the live alert it raised.
    async fn usqr_since(&self) {
        self.take(
            USQR,
            "15m",
            ts("2026-12-19 02:32:40+"),
            "The pool holds 5,068 SOL after 49 trades.",
            true,
        )
        .await;
        self.take(
            USQR,
            "1h",
            ts("2026-12-19 03:17:40+"),
            "Sell it now.",
            false,
        )
        .await;
        sqlx::query(
            "INSERT INTO community_moves (pool, kind, at, sol, share, before_sol, after_sol, window_s, evidence)
             VALUES ($1, 'drop', $2, 5000, 0.987, 5068, 68, 180, decode(repeat('ab', 32), 'hex'))",
        )
        .bind(USQR)
        .bind(ts("2026-12-19 02:47:10+"))
        .execute(self.pg())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO community_alerts (pool, mint, symbol, day, at, from_sol, to_sol, lost_pct, window_s, graduated, words)
             VALUES ($1, $2, 'USQR', '2026-12-19', $3, 5068, 68, 98.7, 180, true, 'w')",
        )
        .bind(USQR)
        .bind(USQR_MINT)
        .bind(ts("2026-12-19 02:47:10+"))
        .execute(self.pg())
        .await
        .unwrap();
    }

    async fn pool(&self, pool: &str, mint: &str, name: &str) {
        sqlx::query(
            "INSERT INTO pools (address, dex, name, base_mint, quote_mint, reserve_usd) VALUES ($1, 'pumpswap', $2, $3, $4, 50000)",
        )
        .bind(pool)
        .bind(name)
        .bind(mint)
        .bind(WSOL)
        .execute(self.pg())
        .await
        .unwrap();
        sqlx::query("INSERT INTO tokens (mint, decimals) VALUES ($1, 6) ON CONFLICT DO NOTHING")
            .bind(mint)
            .execute(self.pg())
            .await
            .unwrap();
    }

    /// CoinGecko's minute candles for `pool`, every minute for `minutes`
    /// up to now.
    async fn minute_candles(&self, pool: &str, minutes: i64) {
        for i in 0..minutes {
            let t = t0() - chrono::Duration::minutes(minutes - i);
            let p = 0.0001 + i as f64 * 1e-7;
            sqlx::query(
                "INSERT INTO ohlcv_1m (pool, bucket, available_at, open, high, low, close, volume_usd, source)
                 VALUES ($1, $2, $2, $3, $4, $5, $6, 100, 'coingecko')",
            )
            .bind(pool)
            .bind(t)
            .bind(p)
            .bind(p * 1.01)
            .bind(p * 0.99)
            .bind(p * 1.005)
            .execute(self.pg())
            .await
            .unwrap();
        }
    }

    /// The brain's reserve readings of `pool` every 15 minutes for `hours`.
    async fn readings(&self, pool: &str, hours: i64) {
        for i in 0..hours * 4 {
            let t = t0() - chrono::Duration::minutes(hours * 60 - i * 15)
                + chrono::Duration::seconds(5);
            sqlx::query(
                "INSERT INTO pool_reserves (pool, event_time, available_at, slot, base_raw, quote_raw)
                 VALUES ($1, $2, $2, 1, 200000000000000, $3)",
            )
            .bind(pool)
            .bind(t)
            .bind(80_000_000_000_i64 + i * 1_000_000_000)
            .execute(self.pg())
            .await
            .unwrap();
        }
    }
}

async fn insert_graduation(
    pg: &sqlx::PgPool,
    pool: &str,
    mint: &str,
    symbol: &str,
    at: DateTime<Utc>,
    quote_raw: i64,
) {
    sqlx::query(
        "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, symbol, name, decimals,
            base_raw, quote_raw, base_vault, quote_vault, lp_mint, mint_facts)
         VALUES ($1, $2, $3, 1, $4, $5, $5, 6, 206900000000000, $6, $7, $8, $9, '{}')",
    )
    .bind(pool)
    .bind(mint)
    .bind(sig(pool.as_bytes()[2]))
    .bind(at)
    .bind(symbol)
    .bind(quote_raw)
    .bind(format!("bv-{pool}"))
    .bind(format!("qv-{pool}"))
    .bind(format!("lp-{pool}"))
    .execute(pg)
    .await
    .unwrap();
}

fn ids(v: &Value) -> Vec<String> {
    v["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn usqrs_markers_come_from_its_stored_rows() {
    let Some(w) = world().await else { return };
    let check = w.real_graduates().await;
    w.usqr_since().await;

    // By its mint: the coin is its graduated pool.
    let v = w
        .json(&format!("/api/community/chart/{USQR_MINT}/events"))
        .await;
    assert_eq!(v["format"], "mb-coin-events/1");
    assert_eq!(v["followed"], true);
    assert_eq!(v["coin"]["pool"], USQR);
    assert_eq!(v["coin"]["symbol"], "USQR");
    assert_eq!(v["anchoring"], "off");
    let take: i64 = sqlx::query_scalar("SELECT id FROM community_takes WHERE shown")
        .fetch_one(w.pg())
        .await
        .unwrap();
    let move_id: i64 = sqlx::query_scalar("SELECT id FROM community_moves")
        .fetch_one(w.pg())
        .await
        .unwrap();
    let alert: i64 = sqlx::query_scalar("SELECT id FROM community_alerts")
        .fetch_one(w.pg())
        .await
        .unwrap();
    assert_eq!(
        ids(&v),
        [
            "graduation".to_string(),
            "look.15m".into(),
            format!("check.{check}"),
            format!("receipt.screen.{check}"),
            format!("take.{take}"),
            format!("receipt.take.{take}"),
            format!("move.{move_id}"),
            format!("alert.{alert}"),
            "look.1h".into(),
            "look.6h".into(),
        ]
    );
    let e = |id: &str| {
        v["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == id)
            .unwrap()
            .clone()
    };
    let g = e("graduation");
    assert_eq!(g["kind"], "graduation");
    assert_eq!(g["at"], ts("2026-12-19 02:17:18+").timestamp_millis());
    assert_eq!(
        g["words"],
        "Graduated from pump.fun to PumpSwap with 85 SOL in its pool."
    );
    assert_eq!(g["links"]["tx"], sig(USQR.as_bytes()[2]));
    let c = e(&format!("check.{check}"));
    assert_eq!(c["tone"], "failed");
    assert_eq!(
        c["words"],
        "Ruled out: about 2,000 wallets hold exactly the same amount: 99.7% of the coin."
    );
    assert_eq!(c["links"]["proof"], format!("community:screen.{check}"));
    let r = e(&format!("receipt.screen.{check}"));
    assert_eq!(r["title"], "Receipt: not yet sealed");
    assert!(
        r["words"]
            .as_str()
            .unwrap()
            .ends_with("recorded at 02:32 UTC; not yet sealed on Solana."),
        "{r}"
    );
    assert_eq!(
        e(&format!("move.{move_id}"))["words"],
        "The pool lost 98.7% of its SOL in 3 minutes: 5,068 to 68 SOL."
    );
    assert_eq!(
        e(&format!("move.{move_id}"))["links"]["evidence"],
        "ab".repeat(32)
    );
    assert_eq!(
        e(&format!("alert.{alert}"))["words"],
        "Live alert: the pool lost 98.7% of its SOL within 3 minutes, from 5,068 to 68 SOL."
    );
    // The take held back is nowhere.
    let all = v.to_string();
    assert!(!all.contains("Sell it now"), "a held-back take");
    assert!(
        e("look.1h")["words"]
            .as_str()
            .unwrap()
            .starts_with("0.46 SOL left in its pool, 0.5% of the 85 it graduated with"),
        "{}",
        e("look.1h")
    );
    let kinds: Vec<&str> = v["kinds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "graduation",
            "check",
            "look",
            "money",
            "alert",
            "take",
            "origins",
            "receipt"
        ]
    );

    // Its prices: no CoinGecko candles and no reserve readings, so its
    // pool at graduation and the brain's looks, as points (in SOL: no SOL
    // price at graduation), its market value from its supply.
    let p = w
        .json(&format!("/api/community/chart/{USQR_MINT}?range=1d"))
        .await;
    assert_eq!(p["format"], "mb-coin-chart/1");
    assert_eq!(p["followed"], true);
    assert_eq!(p["range"], "1d");
    assert_eq!(p["points"], true);
    assert_eq!(p["interval"], "looks");
    assert_eq!(p["unit"], "sol");
    assert_eq!(p["what"], "market value");
    assert_eq!(p["sources"], json!(["solana"]));
    let t: Vec<i64> = p["candles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["t"].as_i64().unwrap())
        .collect();
    assert_eq!(t.len(), 4, "graduation and three looks");
    assert_eq!(t[0], ts("2026-12-19 02:17:18+").timestamp_millis());
    // The last hour has none of them; a longer range does.
    let h = w
        .json(&format!("/api/community/chart/{USQR}?range=1h"))
        .await;
    assert_eq!(h["candles"], json!([]));
    assert_eq!(
        h["note"],
        "The brain has too few prices for it in the last hour. The last day, the last week and the last month have some."
    );
    assert_eq!(h["drawable"], json!(["1d", "1w", "1m"]));
    assert!(h.get("collect").is_none());
}

#[tokio::test]
async fn candles_come_from_the_same_sources_in_the_same_order_as_ask() {
    let Some(w) = world().await else { return };
    // A pool CoinGecko has candles for, with reserve readings too: its
    // candles win.
    let (a, am) = (addr(40, 1), addr(40, 2));
    w.pool(&a, &am, "AAA / SOL").await;
    w.minute_candles(&a, 130).await;
    w.readings(&a, 2).await;
    let v = w.json(&format!("/api/community/chart/{a}?range=1h")).await;
    assert_eq!(v["sources"], json!(["coingecko"]));
    assert_eq!(v["interval"], "1m");
    assert_eq!(v["unit"], "usd");
    assert_eq!(v["what"], "price per token", "no supply known");
    let n = v["candles"].as_array().unwrap().len();
    assert!((59..=61).contains(&n), "{n}");
    assert_eq!(v["candles"][0]["volume"], 100.0);
    assert_eq!(v["coin"]["symbol"], "AAA");
    assert_eq!(v["coin"]["graduated"], false);
    // By its mint too.
    let v = w.json(&format!("/api/community/chart/{am}?range=6h")).await;
    assert_eq!(v["coin"]["pool"], a);
    assert_eq!(v["interval"], "5m");
    assert!(v["candles"].as_array().unwrap().len() <= 27);

    // A graduate the brain reads the reserves of, with SOL's price: its
    // readings, never finer than 15 minutes, in dollars.
    let (b, bm) = (addr(41, 1), addr(41, 2));
    insert_graduation(
        w.pg(),
        &b,
        &bm,
        "BBB",
        t0() - chrono::Duration::hours(8),
        85_000_000_000,
    )
    .await;
    w.readings(&b, 6).await;
    for h in 0..8 {
        w.sol_price(t0() - chrono::Duration::hours(8 - h), 120.0)
            .await;
    }
    for (range, interval, n) in [("1h", "15m", 4..=5), ("1d", "15m", 24..=25)] {
        let v = w
            .json(&format!("/api/community/chart/{b}?range={range}"))
            .await;
        assert_eq!(v["sources"], json!(["solana", "jupiter"]), "{range}");
        assert_eq!(v["interval"], interval, "{range}");
        assert_eq!(v["unit"], "usd");
        assert_eq!(v["points"], false);
        assert!(
            n.contains(&v["candles"].as_array().unwrap().len()),
            "{range}: {v}"
        );
        assert!(
            v["candles"][0].get("volume").is_none(),
            "no volume in readings"
        );
    }
    // A week: hourly; a month: 4-hourly.
    let v = w.json(&format!("/api/community/chart/{b}?range=1w")).await;
    assert_eq!(v["interval"], "1h");
    let v = w.json(&format!("/api/community/chart/{b}?range=1m")).await;
    assert_eq!(v["interval"], "4h");

    // A coin the brain has never followed: said in plain words, with the
    // offer to collect it.
    let never = addr(42, 1);
    let v = w.json(&format!("/api/community/chart/{never}")).await;
    assert_eq!(v["followed"], false);
    assert_eq!(v["range"], "1d", "the default range");
    assert_eq!(v["words"], chart::NOT_FOLLOWED);
    assert!(v["collect"]["state"].is_null());
    assert_eq!(
        v["collect"]["words"],
        "The brain can start collecting it now: its recent prices and trades, then every reading from here on. Fetching a new coin is for holders who stake. Stake at least 100,000 MATRIOSHKA to turn it on."
    );
    assert_eq!(v["collect"]["stake_href"], "#/holders/stake");
    let e = w
        .json(&format!("/api/community/chart/{never}/events"))
        .await;
    assert_eq!(e["followed"], false);
    assert_eq!(e["events"], json!([]));

    // A pool the brain knows with no prices at all: it offers to collect.
    let (z, zm) = (addr(43, 1), addr(43, 2));
    w.pool(&z, &zm, "ZZZ / SOL").await;
    let v = w.json(&format!("/api/community/chart/{z}?range=1d")).await;
    assert_eq!(v["followed"], true);
    assert_eq!(
        v["note"],
        "The brain follows this coin but has no prices for it yet."
    );
    assert!(v["collect"]["words"].is_string());
}

#[tokio::test]
async fn the_reads_are_open_limited_cached_and_refuse_our_own_coin() {
    let Some(w) = world().await else { return };
    w.real_graduates().await;
    for (path, status, code) in [
        (
            "/api/community/chart/not-an-address".to_string(),
            400,
            "bad_address",
        ),
        (
            format!("/api/community/chart/{USQR}?range=2h"),
            400,
            "bad_range",
        ),
        (
            format!("/api/community/chart/{}", w.c.cfg.mint),
            422,
            "own_coin",
        ),
        (
            format!("/api/community/chart/{}/events", w.c.cfg.mint),
            422,
            "own_coin",
        ),
    ] {
        let r = w.get(&path).await;
        assert_eq!(r.status(), status, "{path}");
        let v: Value = r.json().await.unwrap();
        assert_eq!(v["code"], code, "{path}");
    }
    // An answer is reused for 30 seconds: a take shown since isn't in it
    // until the cache lets go.
    let before = w.json(&format!("/api/community/chart/{USQR}/events")).await;
    w.take(
        USQR,
        "6h",
        ts("2026-12-19 08:17:40+"),
        "Its pool holds 0.46 SOL.",
        true,
    )
    .await;
    let again = w.json(&format!("/api/community/chart/{USQR}/events")).await;
    assert_eq!(before, again);
    w.c.chart.forget();
    let after = w.json(&format!("/api/community/chart/{USQR}/events")).await;
    assert!(after.to_string().contains("Its pool holds 0.46 SOL."));
    // At most PER_VISITOR reads a minute from one visitor: 5 so far (a bad
    // address or range is refused before it counts, threat model TM-51).
    let mut n = 5;
    let r = loop {
        let r = w
            .get(&format!("/api/community/chart/{USQR}?range=1d"))
            .await;
        if r.status() != 200 {
            break r;
        }
        n += 1;
        assert!(n <= PER_VISITOR, "no limit after {n}");
    };
    assert_eq!(n, PER_VISITOR);
    assert_eq!(r.status(), 429);
    assert!(r.headers().get("retry-after").is_some());
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["code"], "visitor_limit");
    assert!(v["resets_at"].is_number());
}

#[tokio::test]
async fn collecting_a_coin_goes_through_asks_acquire_for_stakers_only() {
    let Some(w) = world().await else { return };
    w.set("community.ask.mode", json!("on")).await;
    let never = addr(50, 1);
    let path = format!("/api/community/chart/{never}/collect");
    // A post from another site, or without a session: refused.
    assert_eq!(w.post(&path, None, false).await.status(), 403);
    let r = w.post(&path, None, true).await;
    assert_eq!(r.status(), 401);
    assert_eq!(r.json::<Value>().await.unwrap()["code"], "signed_out");
    // A holder who only holds: told how to stake.
    let h = w.holder(5, 500_000);
    let ck = w.login(&h).await;
    let r = w.post(&path, Some(&ck), true).await;
    assert_eq!(r.status(), 403);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["code"], "needs_stake");
    assert_eq!(v["href"], "#/holders/stake");
    // A staker: queued, as an ask would (no turn), and the chart says so.
    let s = w.staker(6, 500_000).await;
    let ck = w.login(&s).await;
    let r = w.post(&path, Some(&ck), true).await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["state"], "pending");
    let row: (String, Option<i64>, i32) = sqlx::query_as(
        "SELECT wallet, first_turn, asks FROM community_ask_acquisitions WHERE coin = $1",
    )
    .bind(&never)
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!(row, (s.pubkey().to_string(), None, 1));
    let v = w.json(&format!("/api/community/chart/{never}")).await;
    assert_eq!(v["collect"]["state"], "pending");
    assert_eq!(
        v["collect"]["words"],
        "The brain started collecting it just now. Its prices show here once they arrive, usually within a few minutes."
    );
    // Asked again: the same acquisition, counted again.
    assert_eq!(w.post(&path, Some(&ck), true).await.status(), 200);
    let asks: i32 =
        sqlx::query_scalar("SELECT asks FROM community_ask_acquisitions WHERE coin = $1")
            .bind(&never)
            .fetch_one(w.pg())
            .await
            .unwrap();
    assert_eq!(asks, 2);
    // Never MATRIOSHKA's own coin.
    let r = w
        .post(
            &format!("/api/community/chart/{}/collect", w.c.cfg.mint),
            Some(&ck),
            true,
        )
        .await;
    assert_eq!(r.status(), 422);
}

// ---- the review's findings (F2, F3, F6, F7) ----

/// F2: whether the brain has prices is judged from any stored price, not
/// from the month's series: a short burst today (one 4-hour candle on the
/// month's chart) points at the shorter ranges that draw it; prices only
/// older than a month are said as such; neither is offered collecting.
#[tokio::test]
async fn too_few_prices_point_at_where_the_prices_are() {
    let Some(w) = world().await else { return };
    // A burst of 20 minute candles from 12:20 to 12:40 (inside one 4-hour
    // bucket, 12:00 to 16:00).
    let (a, am) = (addr(60, 1), addr(60, 2));
    w.pool(&a, &am, "BRST / SOL").await;
    for i in 0..20 {
        let t = ts("2026-12-19 12:20:00+") + chrono::Duration::minutes(i);
        sqlx::query(
            "INSERT INTO ohlcv_1m (pool, bucket, available_at, open, high, low, close, volume_usd, source)
             VALUES ($1, $2, $2, 1, 1.1, 0.9, 1.05, 10, 'coingecko')",
        )
        .bind(&a)
        .bind(t)
        .execute(w.pg())
        .await
        .unwrap();
    }
    let m = w.json(&format!("/api/community/chart/{a}?range=1m")).await;
    assert_eq!(m["candles"], json!([]));
    assert_eq!(
        m["note"],
        "The brain has too few prices for it in the last month. The last 6 hours and the last day have some."
    );
    assert_eq!(m["drawable"], json!(["6h", "1d"]));
    assert!(
        m.get("collect").is_none(),
        "it has prices: nothing to collect"
    );
    let h = w.json(&format!("/api/community/chart/{a}?range=1h")).await;
    assert_eq!(h["drawable"], json!(["6h", "1d"]));
    assert!(h.get("collect").is_none());
    let d = w.json(&format!("/api/community/chart/{a}?range=1d")).await;
    assert!(d["candles"].as_array().unwrap().len() >= 2);

    // Prices only from 40 days ago.
    let (o, om) = (addr(61, 1), addr(61, 2));
    w.pool(&o, &om, "OLD / SOL").await;
    for i in 0..30 {
        sqlx::query(
            "INSERT INTO ohlcv_1m (pool, bucket, available_at, open, high, low, close, volume_usd, source)
             VALUES ($1, $2, $2, 1, 1.1, 0.9, 1.05, 10, 'coingecko')",
        )
        .bind(&o)
        .bind(t0() - chrono::Duration::days(40) + chrono::Duration::minutes(i))
        .execute(w.pg())
        .await
        .unwrap();
    }
    let v = w.json(&format!("/api/community/chart/{o}?range=1m")).await;
    assert_eq!(
        v["note"],
        "The brain has no prices for it in the last month: its latest is from Nov 9, 2026."
    );
    assert_eq!(v["drawable"], json!([]));
    assert!(v.get("collect").is_none());
}

/// F3, F6, F7: collecting follows Ask's mode, refuses a coin the brain
/// already has prices for (no allowance used), and after a failed
/// collection says when it can be tried again.
#[tokio::test]
async fn collecting_follows_asks_mode_and_only_for_coins_without_prices() {
    let Some(w) = world().await else { return };
    let never = addr(70, 1);
    let path = format!("/api/community/chart/{never}/collect");
    let s = w.staker(7, 500_000).await;
    let wallet = s.pubkey().to_string();
    let ck = w.login(&s).await;
    let rows = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM community_ask_acquisitions")
            .fetch_one(w.pg())
            .await
            .unwrap()
    };
    // Ask off (its default): refused as an ask would be.
    let r = w.post(&path, Some(&ck), true).await;
    assert_eq!(r.status(), 403);
    assert_eq!(r.json::<Value>().await.unwrap()["code"], "off");
    // Testers only, and this wallet isn't one.
    w.set("community.ask.mode", json!("testers")).await;
    let r = w.post(&path, Some(&ck), true).await;
    assert_eq!(r.status(), 403);
    assert_eq!(r.json::<Value>().await.unwrap()["code"], "not_open");
    assert_eq!(rows().await, 0);
    // On the list: it may.
    w.set("community.ask.testers", json!([wallet])).await;
    assert_eq!(w.post(&path, Some(&ck), true).await.status(), 200);
    assert_eq!(rows().await, 1);

    // A coin the brain follows with prices: nothing to collect, nothing used.
    w.set("community.ask.mode", json!("on")).await;
    let (a, am) = (addr(71, 1), addr(71, 2));
    w.pool(&a, &am, "HAS / SOL").await;
    w.minute_candles(&a, 30).await;
    let r = w
        .post(
            &format!("/api/community/chart/{am}/collect"),
            Some(&ck),
            true,
        )
        .await;
    assert_eq!(r.status(), 409);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["code"], "has_prices");
    assert_eq!(rows().await, 1, "no allowance used");
    // A coin it follows without any price may be collected.
    let (z, zm) = (addr(72, 1), addr(72, 2));
    w.pool(&z, &zm, "NONE / SOL").await;
    assert_eq!(
        w.post(
            &format!("/api/community/chart/{zm}/collect"),
            Some(&ck),
            true
        )
        .await
        .status(),
        200
    );

    // The first collection failed: asked again within its day, the answer
    // and the chart say when it can be tried again, and nothing restarts.
    sqlx::query("UPDATE community_ask_acquisitions SET state = 'failed', reason = 'No prices arrived within 45 minutes.' WHERE coin = $1")
        .bind(&never)
        .execute(w.pg())
        .await
        .unwrap();
    w.c.chart.forget();
    let c = w.json(&format!("/api/community/chart/{never}")).await;
    assert_eq!(c["collect"]["state"], "failed");
    let retry = c["collect"]["retry_at"].as_i64().unwrap();
    assert_eq!(
        retry,
        (t0() + chrono::Duration::hours(24)).timestamp_millis()
    );
    assert_eq!(
        c["collect"]["words"],
        "The brain tried to collect it just now and couldn't: No prices arrived within 45 minutes. It can try again from 14:00 UTC on Dec 20."
    );
    let r = w.post(&path, Some(&ck), true).await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["state"], "failed");
    assert_eq!(v["retry_at"], retry);
}
