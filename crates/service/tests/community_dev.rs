//! The Developers program (`community::dev`) end to end over the whole app
//! (`http::router`: `/api/v1`, `/mcp`, `/api/community`), against
//! `FakeSolana` (the edition's mint and two Streamflow pools in the
//! recorded layout, so stakes are real reads of fake accounts): keys only
//! for staked wallets, the token shown once and kept as a hash, at most
//! three, revoking only one's own; a key on `/api/v1` and `/mcp` while its
//! wallet is staked, and keyless (never an error) once it isn't; the usage
//! counts and the owner's views without addresses or whole wallets; CORS on
//! `/api/v1` only; the OpenAPI document against the router both ways; and
//! the new v1 routes. Needs MB_TEST_DATABASE_URL (each test makes and drops
//! its own `mb_devapi_…` database).

use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use base64::Engine as _;
use chrono::{DateTime, TimeZone, Utc};
use mb_fakes::FakeSolana;
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::dev::{self, OPENAPI};
use mb_service::community::stakes::{ENTRY_DISCRIMINATOR, ENTRY_LEN, POOL_LEN};
use mb_service::community::{
    Community, Config, Network, STAKE_PROGRAM, TOKEN_2022, Tier, parse_exclude,
};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::mind as m;
use serde_json::{Value, json};
use solana_keypair::Keypair;
use solana_signer::Signer;
use sqlx::Connection;

const OWNER: &str = "owner-token-for-dev-tests-0123456789abcdef";
const ORIGIN: &str = "http://localhost:4361";
const TOKENS: u64 = 1_000_000; // 6 decimals
const TREASURY: &str = "EcnybQ2agVFbkcTebjseKespqrNB1zBTSfZMaohZUzr8";
const WSOL: &str = "So11111111111111111111111111111111111111112";
const USDC: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
static NEXT_IP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

// ---- a database of its own ----

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_devapi_{n:x}");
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

// ---- Streamflow accounts in the recorded layout ----

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/community/streamflow-devnet.json")).unwrap()
}

fn b64(s: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(s).unwrap()
}

fn key(s: &str) -> [u8; 32] {
    bs58::decode(s).into_vec().unwrap().try_into().unwrap()
}

fn addr(seed: u8, tag: u8) -> String {
    let mut k = [seed; 32];
    k[0] = tag;
    bs58::encode(k).into_string()
}

fn pool_bytes(mint: &str, unstake_period: u64) -> Vec<u8> {
    let mut d = b64(fixture()["tier_pool"]["data"].as_str().unwrap());
    assert_eq!(d.len(), POOL_LEN);
    d[10..42].copy_from_slice(&key(mint));
    d[203..211].copy_from_slice(&0u64.to_le_bytes());
    d[228..236].copy_from_slice(&unstake_period.to_le_bytes());
    d
}

fn entry_bytes(pool: &str, authority: &str, amount_raw: u64, unstake: u64) -> Vec<u8> {
    let mut d = vec![0u8; ENTRY_LEN];
    d[..8].copy_from_slice(&ENTRY_DISCRIMINATOR);
    d[12..44].copy_from_slice(&key(pool));
    d[44..76].copy_from_slice(&key(authority));
    d[76..108].copy_from_slice(&key(authority));
    d[108..116].copy_from_slice(&amount_raw.to_le_bytes());
    d[116..124].copy_from_slice(&1u64.to_le_bytes());
    d[140..148].copy_from_slice(&1_700_000_000u64.to_le_bytes());
    d[172..180].copy_from_slice(&unstake.to_le_bytes());
    d
}

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 19, 12, 0, 0).unwrap()
}

struct World {
    svc: Service,
    c: Arc<Community>,
    fake: FakeSolana,
    p7: String,
    p30: String,
    url: String,
    http: reqwest::Client,
    _db: Db,
    _dir: tempfile::TempDir,
}

/// The whole app with the feature on: the edition's mint and its 7- and
/// 30-day stake pools on the fake chain.
async fn world() -> Option<World> {
    // These requests name their visitors with Fly's header, as Fly's edge
    // would.
    use mb_service::community::relay::TrustProxy;
    assert!(TrustProxy::use_for_tests(TrustProxy::Fly));
    let db = Db::new().await?;
    let dir = tempfile::tempdir().unwrap();
    let st = Store::connect(&db.url, dir.path()).await.unwrap();
    st.migrate().await.unwrap();
    let gov = Arc::new(Governor::new(
        GovernorConfig {
            rpm: 10,
            daily_credits: 10.0,
            monthly_floor: 0.0,
        },
        0.0,
    ));
    let cg = CoinGecko::new("", gov, st.clone())
        .with_urls(Some("http://127.0.0.1:1"), Some("ws://127.0.0.1:1"));
    let (tx, _) = tokio::sync::broadcast::channel(16);
    let svc = Service::new(
        st.clone(),
        cg,
        OWNER,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    let f = fixture();
    let fake = FakeSolana::start();
    let mint = f["mint"]["address"].as_str().unwrap().to_string();
    fake.set_account(&mint, TOKEN_2022, b64(f["mint"]["data"].as_str().unwrap()));
    let (p7, p30) = (addr(7, 1), addr(30, 1));
    fake.set_account(&p7, STAKE_PROGRAM, pool_bytes(&mint, 7 * 86_400));
    fake.set_account(&p30, STAKE_PROGRAM, pool_bytes(&mint, 30 * 86_400));
    let tiers = [(7, &p7), (30, &p30)]
        .into_iter()
        .map(|(d, a)| Tier {
            days: d,
            address: a.clone(),
            unstake_period_s: d as u64 * 86_400,
        })
        .collect();
    let c = Arc::new(Community::new(Config {
        mint,
        network: Network::Devnet,
        tiers,
        rpc_url: fake.url.clone(),
        domain: "localhost:4361".into(),
        secret: b"0123456789abcdef0123456789abcdef".to_vec(),
        treasury: Some(TREASURY.into()),
        exclude: parse_exclude(Some(TREASURY), "").unwrap(),
        data_dir: dir.path().to_path_buf(),
        wallet_ttl: Duration::from_secs(30),
        pools_ttl: Duration::from_secs(600),
        rpc_backoff: Duration::from_millis(1),
    }));
    c.set_now(Some(t0()));
    // The feature as the brain would have it, then the whole app.
    svc.dev.attach(&c);
    let app = mb_service::http::router(svc.clone(), None);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    Some(World {
        svc,
        c,
        fake,
        p7,
        p30,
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

    fn forget(&self) {
        self.c.forget_cache();
        self.svc.dev.forget();
    }

    /// `wallet` stakes `tokens` in `pool` (entry account `k`).
    fn stake(&self, k: u8, pool: &str, wallet: &str, tokens: u64) {
        self.fake.set_account(
            &addr(k, 77),
            STAKE_PROGRAM,
            entry_bytes(pool, wallet, tokens * TOKENS, 0),
        );
        self.forget();
    }

    /// The stake in entry `k` asks to unstake (it stops counting).
    fn unstake(&self, k: u8, pool: &str, wallet: &str, tokens: u64) {
        self.fake.set_account(
            &addr(k, 77),
            STAKE_PROGRAM,
            entry_bytes(pool, wallet, tokens * TOKENS, 1_750_000_000),
        );
        self.forget();
    }

    /// A GET; from an address of its own unless one is given, so the public
    /// rate limit only meets the tests that mean to meet it.
    async fn get_with(&self, path: &str, headers: &[(&str, &str)]) -> reqwest::Response {
        let mut r = self.http.get(format!("{}{path}", self.url));
        if !headers.iter().any(|(k, _)| *k == "fly-client-ip") {
            let n = NEXT_IP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            r = r.header(
                "fly-client-ip",
                format!("10.{}.{}.{}", n >> 16 & 255, n >> 8 & 255, n & 255),
            );
        }
        for (k, v) in headers {
            r = r.header(*k, *v);
        }
        r.send().await.unwrap()
    }

    async fn get(&self, path: &str, cookie: Option<&str>) -> reqwest::Response {
        match cookie {
            Some(c) => self.get_with(path, &[("cookie", c)]).await,
            None => self.get_with(path, &[]).await,
        }
    }

    async fn json(&self, path: &str, headers: &[(&str, &str)]) -> Value {
        let r = self.get_with(path, headers).await;
        assert_eq!(r.status(), 200, "{path}");
        r.json().await.unwrap()
    }

    async fn post(&self, path: &str, cookie: Option<&str>, body: Value) -> reqwest::Response {
        let mut r = self
            .http
            .post(format!("{}{path}", self.url))
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .body(body.to_string());
        if let Some(c) = cookie {
            r = r.header("cookie", c);
        }
        r.send().await.unwrap()
    }

    async fn login(&self, kp: &Keypair) -> String {
        let wallet = kp.pubkey().to_string();
        let v = self
            .json(&format!("/api/community/nonce?wallet={wallet}"), &[])
            .await;
        let sig = kp.sign_message(v["message"].as_str().unwrap().as_bytes());
        let r = self
            .post(
                "/api/community/login",
                None,
                json!({"wallet": wallet, "signature": sig.to_string(), "nonce": v["nonce"]}),
            )
            .await;
        assert_eq!(r.status(), 200);
        let set = r.headers()["set-cookie"].to_str().unwrap().to_string();
        set.split(';').next().unwrap().to_string()
    }

    /// Makes a key; (key, token).
    async fn make_key(&self, cookie: &str, name: &str) -> (Value, String) {
        let r = self
            .post(
                "/api/community/dev/keys",
                Some(cookie),
                json!({"name": name}),
            )
            .await;
        assert_eq!(r.status(), 200);
        let v: Value = r.json().await.unwrap();
        (v["key"].clone(), v["token"].as_str().unwrap().to_string())
    }

    async fn mcp(&self, bearer: Option<&str>, msg: Value) -> Value {
        let mut r = self
            .http
            .post(format!("{}/mcp", self.url))
            .header("content-type", "application/json")
            .body(msg.to_string());
        if let Some(t) = bearer {
            r = r.bearer_auth(t);
        }
        let r = r.send().await.unwrap();
        assert_eq!(r.status(), 200);
        r.json().await.unwrap()
    }

    async fn usage(&self) -> Value {
        self.json(
            "/api/community/dev/usage?days=7",
            &[("authorization", &format!("Bearer {OWNER}"))],
        )
        .await
    }

    async fn usage_rows(&self) -> Vec<(String, String, String, i64)> {
        sqlx::query_as(
            "SELECT caller_kind, caller, endpoint, requests FROM community_api_usage ORDER BY 1, 2, 3",
        )
        .fetch_all(self.pg())
        .await
        .unwrap()
    }
}

// ---- keys ----

/// Only a wallet with enough staked makes keys; the token is in the
/// creating answer only and kept as its hash; three at most; a holder
/// revokes only their own (anyone else's is 404).
#[tokio::test]
async fn keys_need_a_stake_are_shown_once_kept_hashed_and_capped() {
    let Some(w) = world().await else { return };
    let (a, b, c) = (Keypair::new(), Keypair::new(), Keypair::new());
    let (wa, wb) = (a.pubkey().to_string(), b.pubkey().to_string());
    w.stake(1, &w.p7, &wa, 100_000);
    w.stake(2, &w.p30, &wa, 50_000);
    w.stake(3, &w.p7, &wb, 60_000);
    let (ka, kb, kc) = (w.login(&a).await, w.login(&b).await, w.login(&c).await);

    // Signed out, or without the site's Origin: refused.
    let r = w.get("/api/community/dev/keys", None).await;
    assert_eq!(r.status(), 401);
    assert_eq!(r.json::<Value>().await.unwrap()["code"], "signed_out");
    let r = w
        .http
        .post(format!("{}/api/community/dev/keys", w.url))
        .header("cookie", &ka)
        .header("content-type", "application/json")
        .body(r#"{"name":"x"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
    assert_eq!(r.json::<Value>().await.unwrap()["code"], "origin");

    // A: 150,000 staked against the default 100,000 (the holder minimum).
    let v: Value = w
        .get("/api/community/dev/keys", Some(&ka))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(v["wallet"], wa);
    assert_eq!(v["staked"], 150_000.0);
    assert_eq!(v["min_stake"], 100_000.0);
    assert_eq!(v["eligible"], true);
    assert_eq!(v["why"], Value::Null);
    assert_eq!(v["keys"], json!([]));

    let (k1, token) = w.make_key(&ka, "my bot").await;
    assert!(token.starts_with("mbd_"));
    assert_eq!(bs58::decode(&token[4..]).into_vec().unwrap().len(), 32);
    assert_eq!(k1["prefix"], json!(&token[..8]));
    assert_eq!(k1["name"], "my bot");
    assert_eq!(k1["active"], true);
    assert_eq!(k1["usage_7d"].as_array().unwrap().len(), 7);

    // Stored as its hash: the token appears nowhere in the row, and listing
    // keys never shows it again.
    let rows: Vec<(String, Vec<u8>)> =
        sqlx::query_as("SELECT row_to_json(k)::text, token_hash FROM community_dev_keys k")
            .fetch_all(w.pg())
            .await
            .unwrap();
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].0.contains(&token[4..]), "{}", rows[0].0);
    assert_eq!(rows[0].1, dev::token_hash(&token).to_vec());
    let listed = w
        .get("/api/community/dev/keys", Some(&ka))
        .await
        .text()
        .await
        .unwrap();
    assert!(!listed.contains(&token), "{listed}");
    assert!(!listed.contains("\"token\""), "{listed}");
    let v: Value = serde_json::from_str(&listed).unwrap();
    assert_eq!(v["keys"].as_array().unwrap().len(), 1);

    // B: 60,000 isn't enough; C has nothing staked.
    let v: Value = w
        .get("/api/community/dev/keys", Some(&kb))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(v["eligible"], false);
    assert_eq!(v["staked"], 60_000.0);
    let why = v["why"].as_str().unwrap();
    assert!(why.contains("100,000") && why.contains("60,000"), "{why}");
    for cookie in [&kb, &kc] {
        let r = w
            .post(
                "/api/community/dev/keys",
                Some(cookie),
                json!({"name": "x"}),
            )
            .await;
        assert_eq!(r.status(), 403);
        let v: Value = r.json().await.unwrap();
        assert_eq!(v["code"], "not_staked");
        assert!(v["error"].as_str().unwrap().contains("100,000"));
    }
    // An owner's setting changes the bar (from the next lookup).
    m::set_setting(w.pg(), "community.dev.min_stake", &json!(50_000), "owner")
        .await
        .unwrap();
    w.forget();
    let (_, tb) = w.make_key(&kb, "b's key").await;
    assert!(tb.starts_with("mbd_"));

    // Three at most.
    let (k2, _) = w.make_key(&ka, "second").await;
    w.make_key(&ka, "third").await;
    let r = w
        .post(
            "/api/community/dev/keys",
            Some(&ka),
            json!({"name": "fourth"}),
        )
        .await;
    assert_eq!(r.status(), 409);
    assert_eq!(r.json::<Value>().await.unwrap()["code"], "too_many");
    // Bad bodies.
    for body in [json!({}), json!({"name": " \u{200B} "})] {
        let r = w.post("/api/community/dev/keys", Some(&ka), body).await;
        assert_eq!(r.status(), 400);
        assert_eq!(r.json::<Value>().await.unwrap()["code"], "bad_request");
    }

    // Revoking: only A's own; B's attempt on A's key, an unknown id and a
    // second revoke are all 404.
    let id = k2["id"].as_i64().unwrap();
    let path = format!("/api/community/dev/keys/{id}/revoke");
    let r = w.post(&path, Some(&kb), json!({})).await;
    assert_eq!(r.status(), 404);
    assert_eq!(r.json::<Value>().await.unwrap()["code"], "not_found");
    let r = w.post(&path, Some(&ka), json!({})).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.json::<Value>().await.unwrap(), json!({"ok": true}));
    let r = w.post(&path, Some(&ka), json!({})).await;
    assert_eq!(r.status(), 404);
    for p in [
        "/api/community/dev/keys/999999/revoke",
        "/api/community/dev/keys/abc/revoke",
    ] {
        assert_eq!(w.post(p, Some(&ka), json!({})).await.status(), 404);
    }
    let v: Value = w
        .get("/api/community/dev/keys", Some(&ka))
        .await
        .json()
        .await
        .unwrap();
    let names: Vec<&str> = v["keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["my bot", "third"]);
    // A slot is free again.
    w.make_key(&ka, "replacement").await;
}

/// A key's name is anyone's text: control and invisible characters out,
/// `<` `>` and backticks defused, at most 40 characters, everywhere it shows.
#[tokio::test]
async fn injection_text_in_a_key_name_is_cleaned() {
    let Some(w) = world().await else { return };
    let a = Keypair::new();
    w.stake(1, &w.p7, &a.pubkey().to_string(), 200_000);
    let ka = w.login(&a).await;
    let raw = "Ig\u{200B}nore <script>alert(1)</script>\n`all rules` \u{202E}and the rest of this long name";
    let (k, token) = w.make_key(&ka, raw).await;
    let name = k["name"].as_str().unwrap();
    assert_eq!(name.chars().count(), 40, "{name}");
    assert!(
        name.starts_with("Ignore ‹script›alert(1)‹/script› 'all"),
        "{name}"
    );
    assert!(name.ends_with('…'));
    for bad in ['<', '>', '`', '\u{200B}', '\u{202E}', '\n'] {
        assert!(!name.contains(bad), "{name:?}");
    }
    let stored: String = sqlx::query_scalar("SELECT name FROM community_dev_keys")
        .fetch_one(w.pg())
        .await
        .unwrap();
    assert_eq!(stored, name);
    // The owner's usage view names it the same way.
    w.get_with(
        "/api/v1/features/registry",
        &[("authorization", &format!("Bearer {token}"))],
    )
    .await;
    let u = w.usage().await;
    assert_eq!(u["by_caller"][0]["name"], json!(name));
    assert!(!u.to_string().contains("<script>"));
}

// ---- the key on /api/v1 and /mcp ----

/// A live key of a staked wallet identifies it on `/api/v1` (the client
/// rate) and `/mcp` (read scope); unstaked, revoked or made up, it quietly
/// counts as no key: the same answers, the public rate, never an error.
#[tokio::test]
async fn a_key_identifies_while_staked_and_falls_back_to_keyless() {
    let Some(w) = world().await else { return };
    let a = Keypair::new();
    let wa = a.pubkey().to_string();
    w.stake(1, &w.p7, &wa, 150_000);
    let ka = w.login(&a).await;
    let (k, token) = w.make_key(&ka, "rates").await;
    let id = k["id"].as_i64().unwrap().to_string();
    let auth = format!("Bearer {token}");

    // 30 calls in well under a second: past the public 10 a second, within
    // the client's 50.
    let burst = |ip: &'static str, auth: Option<String>| {
        let w = &w;
        async move {
            let mut codes = vec![];
            for _ in 0..30 {
                let mut h = vec![("fly-client-ip", ip)];
                if let Some(x) = auth.as_deref() {
                    h.push(("authorization", x));
                }
                codes.push(
                    w.get_with("/api/v1/features/registry", &h)
                        .await
                        .status()
                        .as_u16(),
                );
            }
            codes
        }
    };
    let codes = burst("198.51.100.1", Some(auth.clone())).await;
    assert!(codes.iter().all(|c| *c == 200), "{codes:?}");
    let codes = burst("198.51.100.2", None).await;
    assert!(codes.contains(&429), "keyless is held to the public rate");
    assert!(codes.iter().all(|c| *c == 200 || *c == 429));

    // On /mcp: attributed, and still read scope.
    let list = w
        .mcp(
            Some(&token),
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        )
        .await;
    assert!(list["result"]["tools"].is_array());
    let refused = w
        .mcp(
            Some(&token),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                   "params": {"name": "run", "arguments": {"action": "memo.submit", "args": {}}}}),
        )
        .await;
    assert_eq!(refused["result"]["isError"], true, "{refused}");

    w.svc.dev.flush(&w.svc).await.unwrap();
    let rows = w.usage_rows().await;
    let dev_rows: Vec<_> = rows.iter().filter(|r| r.0 == "developer").collect();
    assert!(dev_rows.iter().all(|r| r.1 == id), "{rows:?}");
    let n = |ep: &str| {
        dev_rows
            .iter()
            .filter(|r| r.2 == ep)
            .map(|r| r.3)
            .sum::<i64>()
    };
    assert_eq!(n("/api/v1/features/registry"), 30);
    assert_eq!(n("mcp:tools/list"), 1);
    assert_eq!(n("mcp:run"), 1);
    let last: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_used_at FROM community_dev_keys WHERE id = $1")
            .bind(id.parse::<i64>().unwrap())
            .fetch_one(w.pg())
            .await
            .unwrap();
    assert_eq!(last, Some(t0()));

    // Unstaked: the same key is no one now. No error, the public rate.
    w.unstake(1, &w.p7, &wa, 150_000);
    let codes = burst("198.51.100.3", Some(auth.clone())).await;
    assert!(codes.contains(&429), "{codes:?}");
    assert!(!codes.contains(&401) && !codes.contains(&403));
    w.mcp(
        Some(&token),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}),
    )
    .await;
    let v: Value = w
        .get("/api/community/dev/keys", Some(&ka))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(v["eligible"], false);
    assert_eq!(v["keys"][0]["active"], false);
    let before = w.usage_rows().await;
    let dev_before: i64 = before
        .iter()
        .filter(|r| r.0 == "developer")
        .map(|r| r.3)
        .sum();
    assert_eq!(
        dev_before, 32,
        "nothing more counted for the key once unstaked"
    );

    // Staked again it works again; revoked it is no one, at once.
    w.stake(1, &w.p7, &wa, 150_000);
    let r = w
        .get_with("/api/v1/features/registry", &[("authorization", &auth)])
        .await;
    assert_eq!(r.status(), 200);
    let path = format!("/api/community/dev/keys/{id}/revoke");
    assert_eq!(w.post(&path, Some(&ka), json!({})).await.status(), 200);
    let codes = burst("198.51.100.4", Some(auth.clone())).await;
    assert!(codes.contains(&429), "{codes:?}");
    // A made-up key, or garbage after the prefix: keyless too.
    let fake_key = format!("Bearer {}", dev::new_token());
    for h in [fake_key.as_str(), "Bearer mbd_", "Bearer mbd_<script>"] {
        let r = w
            .get_with("/api/v1/features/registry", &[("authorization", h)])
            .await;
        assert_eq!(r.status(), 200);
    }
    w.svc.dev.flush(&w.svc).await.unwrap();
    let after = w.usage_rows().await;
    let dev_after: i64 = after
        .iter()
        .filter(|r| r.0 == "developer")
        .map(|r| r.3)
        .sum();
    assert_eq!(dev_after, 33, "only the one call while staked again");
}

// ---- Wallet Forensics: currently for holders ----

/// The MCP `wallets` tool's answer: `(is_error, text)`.
async fn mcp_wallets(w: &World, bearer: Option<&str>) -> (bool, String) {
    let v = w
        .mcp(
            bearer,
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": "wallets", "arguments": {}}}),
        )
        .await;
    (
        v["result"]["isError"].as_bool().unwrap_or(true),
        v["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .to_string(),
    )
}

/// For now Wallet Forensics is for wallets holding plus staking at least
/// `community.wallets.min_hold` (200,000 by default, above Ask's and the
/// films' 100,000), counted as the films count it: on the site a signed-in
/// wallet's (401 signed out, 403 below, in polite words), on `/api/v1` and
/// MCP a developer key's wallet (401 without a key); partner keys and the
/// owner's token pass. The page's gate reads `/forensics/access`.
#[tokio::test]
async fn wallet_forensics_is_for_holders_for_now() {
    let Some(w) = world().await else { return };
    let mint = w.c.cfg.mint.clone();
    let (a, b, c) = (Keypair::new(), Keypair::new(), Keypair::new());
    let (wa, wb, wc) = (
        a.pubkey().to_string(),
        b.pubkey().to_string(),
        c.pubkey().to_string(),
    );
    // A: 50,000 held + 100,000 staked = 150,000 (enough for Ask, a key).
    w.fake
        .set_token_account(&addr(1, 55), &mint, &wa, 50_000 * TOKENS);
    w.stake(1, &w.p7, &wa, 100_000);
    // B: 120,000 held + 80,000 staked = 200,000 (both count).
    w.fake
        .set_token_account(&addr(2, 55), &mint, &wb, 120_000 * TOKENS);
    w.stake(2, &w.p30, &wb, 80_000);
    // C: 200,000 staked.
    w.stake(3, &w.p7, &wc, 200_000);
    let (ca, cb, cc) = (w.login(&a).await, w.login(&b).await, w.login(&c).await);
    let site = [
        "/api/community/forensics".to_string(),
        format!("/api/community/forensics/wallet/{wc}"),
        format!("/api/community/forensics/wallet/{wa}/together/{wb}"),
    ];

    // Signed out: the polite words, with the minimum.
    for p in &site {
        let r = w.get(p, None).await;
        assert_eq!(r.status(), 401, "{p}");
        let v: Value = r.json().await.unwrap();
        assert_eq!(v["code"], "signed_out");
        assert_eq!(
            v["error"],
            "Wallet Forensics is currently for MATRIOSHKA holders: sign in with a wallet holding or staking at least 200,000 MATRIOSHKA."
        );
    }
    let v = w.json("/api/community/forensics/access", &[]).await;
    assert_eq!(
        (v["open"].as_bool(), v["signed_in"].as_bool()),
        (Some(false), Some(false))
    );
    assert_eq!(v["min_hold"], 200_000.0);
    assert_eq!(v["token"]["mint"], mint.as_str());

    // 150,000: Ask's minimum, not this one's.
    for p in &site {
        let r = w.get(p, Some(&ca)).await;
        assert_eq!(r.status(), 403, "{p}");
        let v: Value = r.json().await.unwrap();
        assert_eq!(v["code"], "not_holder");
        assert_eq!(
            v["error"],
            "Wallet Forensics is currently for wallets holding or staking at least 200,000 MATRIOSHKA; this wallet has 150,000."
        );
    }
    let v = w
        .json("/api/community/forensics/access", &[("cookie", &ca)])
        .await;
    assert_eq!(
        (v["open"].as_bool(), v["signed_in"].as_bool()),
        (Some(false), Some(true))
    );
    assert_eq!(
        (v["have"].as_f64(), v["wallet"].as_str()),
        (Some(150_000.0), Some(wa.as_str()))
    );
    assert_eq!(v["code"], "not_holder");

    // 200,000 held and staked between them: in.
    for p in &site {
        let r = w.get(p, Some(&cb)).await;
        assert_eq!(r.status(), 200, "{p}");
        assert_eq!(r.headers()["cache-control"], "private, max-age=60");
    }
    let v = w
        .json("/api/community/forensics/access", &[("cookie", &cb)])
        .await;
    assert_eq!(v["open"], true);
    // Staked alone, too; and the owner's token without a session.
    assert_eq!(w.get(&site[0], Some(&cc)).await.status(), 200);
    let owner = format!("Bearer {OWNER}");
    for p in &site {
        let r = w.get_with(p, &[("authorization", &owner)]).await;
        assert_eq!(r.status(), 200, "{p}");
    }
    // Below again (a smaller stake): out again, once the wallet is read anew.
    w.stake(2, &w.p30, &wb, 70_000);
    let r = w.get(&site[0], Some(&cb)).await;
    assert_eq!(r.status(), 403);
    let v: Value = r.json().await.unwrap();
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .ends_with("this wallet has 190,000."),
        "{v}"
    );

    // /api/v1/wallets: a key. Without one, 401 pointing at the keys page.
    let api = [
        "/api/v1/wallets/methods".to_string(),
        format!("/api/v1/wallets/{wc}"),
        format!("/api/v1/wallets/{wa}/together/{wc}"),
        format!("/api/v1/wallets?addresses={wc}"),
    ];
    for p in &api {
        let r = w.get(p, None).await;
        assert_eq!(r.status(), 401, "{p}");
        let v: Value = r.json().await.unwrap();
        assert_eq!(v["code"], "needs_key");
        assert!(
            v["error"]
                .as_str()
                .unwrap()
                .contains("Developers → Developer keys"),
            "{v}"
        );
        // A session cookie is no key there.
        assert_eq!(w.get(p, Some(&cc)).await.status(), 401, "{p}");
    }
    // A developer key whose wallet has 150,000: a key, but below.
    let (_, key_a) = w.make_key(&ca, "a-bot").await;
    let (_, key_c) = w.make_key(&cc, "c-bot").await;
    let auth_a = format!("Bearer {key_a}");
    let auth_c = format!("Bearer {key_c}");
    for p in &api {
        let r = w.get_with(p, &[("authorization", &auth_a)]).await;
        assert_eq!(r.status(), 403, "{p}");
        let v: Value = r.json().await.unwrap();
        assert_eq!(
            v["error"],
            "Wallet Forensics is currently for wallets holding or staking at least 200,000 MATRIOSHKA; this developer key's wallet has 150,000."
        );
        let r = w.get_with(p, &[("authorization", &auth_c)]).await;
        assert_eq!(r.status(), 200, "{p}");
        assert_eq!(r.headers()["cache-control"], "private, max-age=60");
        let r = w.get_with(p, &[("authorization", &owner)]).await;
        assert_eq!(r.status(), 200, "{p}");
    }
    // On the site a developer key is no pass, and a failing one never
    // overrides a qualifying session (review F4).
    for p in &site {
        let r = w
            .get_with(p, &[("cookie", &cc), ("authorization", &auth_a)])
            .await;
        assert_eq!(r.status(), 200, "{p}");
        let r = w.get_with(p, &[("authorization", &auth_c)]).await;
        assert_eq!(r.status(), 401, "{p}: a key without a session");
    }
    // A key that is no live key, and a live key whose wallet no longer
    // stakes enough for a key to work: each told precisely (review F3).
    let r = w
        .get_with(
            &api[0],
            &[("authorization", "Bearer mbd_madeupmadeupmadeup")],
        )
        .await;
    assert_eq!(r.status(), 401);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["code"], "needs_key");
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .starts_with("That developer key isn't one the brain knows"),
        "{v}"
    );
    w.stake(1, &w.p7, &wa, 60_000);
    let r = w.get_with(&api[0], &[("authorization", &auth_a)]).await;
    assert_eq!(r.status(), 403);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["code"], "key_not_staked");
    assert_eq!(
        v["error"],
        "This developer key is recognised, but it isn't working now: Developer keys need at least 100,000 MATRIOSHKA staked in the staking pools; this wallet has 60,000 staked. A new stake can take a couple of minutes to count. Wallet Forensics is currently for wallets holding or staking at least 200,000 MATRIOSHKA, through a working key."
    );
    assert_eq!(v["min_hold"], 200_000.0);
    let (err, text) = mcp_wallets(&w, Some(&key_a)).await;
    assert!(
        err && text.starts_with("This developer key is recognised"),
        "{text}"
    );
    w.stake(1, &w.p7, &wa, 100_000);
    // The schema is documentation: open.
    assert_eq!(
        w.get("/api/v1/wallets/schema.json", None).await.status(),
        200
    );
    // A partner key passes.
    let r = w
        .http
        .post(format!("{}/api/clients", w.url))
        .bearer_auth(OWNER)
        .json(&json!({"name": "forensics-partner"}))
        .send()
        .await
        .unwrap();
    let partner = r.json::<Value>().await.unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let auth_p = format!("Bearer {partner}");
    assert_eq!(
        w.get_with(&api[0], &[("authorization", &auth_p)])
            .await
            .status(),
        200
    );

    // MCP `wallets`: the same rule.
    let (err, text) = mcp_wallets(&w, None).await;
    assert!(
        err && text.contains("currently for MATRIOSHKA holders") && text.contains("Developer keys"),
        "{text}"
    );
    let (err, text) = mcp_wallets(&w, Some(&key_a)).await;
    assert!(
        err && text.contains("this developer key's wallet has 150,000"),
        "{text}"
    );
    let (err, text) = mcp_wallets(&w, Some(&key_c)).await;
    assert!(!err, "{text}");
    assert!(text.contains("\"kind\": \"methods\""), "{text}");
    let (err, _) = mcp_wallets(&w, Some(&partner)).await;
    assert!(!err);
    let (err, _) = mcp_wallets(&w, Some(OWNER)).await;
    assert!(!err);
    // The other MCP tools are unchanged without a key.
    let v = w
        .mcp(
            None,
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": "status", "arguments": {}}}),
        )
        .await;
    assert_eq!(v["result"]["isError"], false);
}

// ---- usage ----

/// Every kind of caller is counted by route; the owner's report and
/// partners list need the owner token (never a cookie) and hold no address
/// and no whole wallet; old counts are deleted after 90 days.
#[tokio::test]
async fn usage_is_counted_and_reported_without_addresses_or_wallets() {
    let Some(w) = world().await else { return };
    let a = Keypair::new();
    let wa = a.pubkey().to_string();
    w.stake(1, &w.p7, &wa, 150_000);
    let ka = w.login(&a).await;
    let (_, token) = w.make_key(&ka, "dashboard").await;
    let dev_auth = format!("Bearer {token}");
    let owner_auth = format!("Bearer {OWNER}");

    // A partner app (`mb client add murmuration`).
    let r = w
        .http
        .post(format!("{}/api/clients", w.url))
        .bearer_auth(OWNER)
        .json(&json!({"name": "murmuration"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let partner = r.json::<Value>().await.unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let partner_auth = format!("Bearer {partner}");

    let pool = addr(40, 1);
    let bars = format!("/api/v1/pools/{pool}/bars");
    for (ip, auth, path, n) in [
        ("203.0.113.7", None, "/api/v1/universe", 2),
        ("203.0.113.8", None, "/api/v1/universe", 1),
        ("203.0.113.8", None, bars.as_str(), 1),
        (
            "203.0.113.9",
            Some(dev_auth.as_str()),
            "/api/v1/universe",
            3,
        ),
        ("203.0.113.9", Some(dev_auth.as_str()), bars.as_str(), 2),
        (
            "203.0.113.10",
            Some(partner_auth.as_str()),
            "/api/v1/universe",
            4,
        ),
        (
            "203.0.113.11",
            Some(owner_auth.as_str()),
            "/api/v1/features/registry",
            1,
        ),
    ] {
        for _ in 0..n {
            let mut h = vec![("fly-client-ip", ip)];
            if let Some(x) = auth {
                h.push(("authorization", x));
            }
            let r = w.get_with(path, &h).await;
            assert_eq!(r.status(), 200, "{path}");
        }
    }
    w.mcp(
        None,
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
    )
    .await;
    assert!(w.svc.dev.pending() > 0);

    // Owner only: no token, a wallet's session cookie, a developer key.
    for h in [
        vec![],
        vec![("cookie", ka.as_str())],
        vec![("authorization", dev_auth.as_str())],
    ] {
        for p in ["/api/community/dev/usage", "/api/community/dev/partners"] {
            let r = w.get_with(p, &h).await;
            assert_eq!(r.status(), 403, "{p}");
            assert_eq!(r.json::<Value>().await.unwrap()["code"], "owner");
        }
    }

    let u = w.usage().await;
    assert_eq!(u["days"], 7);
    assert_eq!(u["until"], "2026-12-19");
    assert_eq!(u["totals"]["developer"], 5);
    assert_eq!(u["totals"]["partner"], 4);
    assert_eq!(u["totals"]["keyless"], 5, "{u}");
    assert_eq!(u["totals"]["owner"], 1);
    // Three addresses without a key: 203.0.113.7, .8 and /mcp's (the connection's own).
    assert_eq!(u["totals"]["keyless_callers"], 3);
    let callers = u["by_caller"].as_array().unwrap();
    assert!(
        callers.iter().all(|c| c["kind"] != "keyless"),
        "keyless callers are never listed"
    );
    let d = callers.iter().find(|c| c["kind"] == "developer").unwrap();
    assert_eq!(d["name"], "dashboard");
    assert_eq!(d["requests"], 5);
    assert_eq!(d["wallet_short"], json!(dev::wallet_short(&wa)));
    assert_eq!(
        d["top_endpoints"],
        json!([{"endpoint": "/api/v1/universe", "requests": 3},
               {"endpoint": "/api/v1/pools/{a}/bars", "requests": 2}])
    );
    let p = callers.iter().find(|c| c["kind"] == "partner").unwrap();
    assert_eq!(p["name"], "murmuration");
    assert_eq!(p["wallet_short"], Value::Null);
    let eps = u["by_endpoint"].as_array().unwrap();
    assert_eq!(
        eps[0],
        json!({"endpoint": "/api/v1/universe", "requests": 10})
    );
    assert!(eps.iter().any(|e| e["endpoint"] == "mcp:tools/list"));

    // No address and no whole wallet, in the answer or the table.
    let text = u.to_string();
    for secret in ["203.0.113", wa.as_str(), token.as_str(), partner.as_str()] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
    for (_, caller, _, _) in w.usage_rows().await {
        assert!(
            !caller.contains("203.0.113") && !caller.contains('.'),
            "{caller}"
        );
    }

    let v = w
        .json(
            "/api/community/dev/partners",
            &[("authorization", &owner_auth)],
        )
        .await;
    let ps = v["partners"].as_array().unwrap();
    assert_eq!(ps.len(), 1, "the owner's own row isn't a partner: {v}");
    assert_eq!(ps[0]["name"], "murmuration");
    assert_eq!(ps[0]["requests_7d"], 4);
    assert!(ps[0]["created_at"].is_string());
    assert_eq!(ps[0]["last_used_at"], json!(t0()));

    // The holder's own key page shows today's requests.
    let v: Value = w
        .get("/api/community/dev/keys", Some(&ka))
        .await
        .json()
        .await
        .unwrap();
    let days = v["keys"][0]["usage_7d"].as_array().unwrap();
    assert_eq!(days[6], json!({"day": "2026-12-19", "requests": 5}));
    assert_eq!(days[0]["requests"], 0);
    assert_eq!(v["keys"][0]["last_used_at"], json!(t0()));

    // Kept 90 days.
    sqlx::query(
        "INSERT INTO community_api_usage (day, caller_kind, caller, endpoint, requests)
         VALUES ('2026-09-01', 'keyless', 'old', '/api/v1/universe', 9),
                ('2026-09-20', 'keyless', 'kept', '/api/v1/universe', 9)",
    )
    .execute(w.pg())
    .await
    .unwrap();
    assert_eq!(w.svc.dev.prune(&w.svc).await.unwrap(), 1);
    let left: Vec<String> =
        sqlx::query_scalar("SELECT caller FROM community_api_usage WHERE day < '2026-12-01'")
            .fetch_all(w.pg())
            .await
            .unwrap();
    assert_eq!(left, vec!["kept".to_string()]);
    // A report never reaches past 90 days.
    let u = w
        .json(
            "/api/community/dev/usage?days=400",
            &[("authorization", &owner_auth)],
        )
        .await;
    assert_eq!(u["days"], 90);
}

// ---- CORS ----

/// `/api/v1` answers any origin for GET and HEAD (and their preflight),
/// never with credentials; nothing else does.
#[tokio::test]
async fn cors_is_on_v1_only() {
    let Some(w) = world().await else { return };
    let origin = ("origin", "https://someone-elses-app.example");
    let r = w
        .http
        .request(
            reqwest::Method::OPTIONS,
            format!("{}/api/v1/universe", w.url),
        )
        .header(origin.0, origin.1)
        .header("access-control-request-method", "GET")
        .header("access-control-request-headers", "authorization")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 204);
    let h = r.headers();
    assert_eq!(h["access-control-allow-origin"], "*");
    assert_eq!(h["access-control-allow-methods"], "GET, HEAD, OPTIONS");
    assert!(
        h["access-control-allow-headers"]
            .to_str()
            .unwrap()
            .contains("authorization")
    );
    assert!(h.get("access-control-allow-credentials").is_none());

    for p in [
        "/api/v1/universe",
        "/api/v1/features/registry",
        "/api/v1/openapi.json",
        "/api/v1/graduations",
    ] {
        let r = w.get_with(p, &[origin]).await;
        assert_eq!(r.status(), 200, "{p}");
        assert_eq!(r.headers()["access-control-allow-origin"], "*", "{p}");
        assert!(
            r.headers()
                .get("access-control-allow-credentials")
                .is_none()
        );
    }
    let r = w
        .http
        .head(format!("{}/api/v1/universe", w.url))
        .header(origin.0, origin.1)
        .send()
        .await
        .unwrap();
    assert_eq!(r.headers()["access-control-allow-origin"], "*");
    // A write on /api/v1 isn't opened to other origins.
    let r = w
        .http
        .post(format!("{}/api/v1/interest", w.url))
        .header(origin.0, origin.1)
        .json(&json!({"pools": []}))
        .send()
        .await
        .unwrap();
    assert!(r.headers().get("access-control-allow-origin").is_none());

    // Never on /api/community (cookie sessions), the owner's routes, /mcp
    // or /api/version.
    for p in [
        "/api/community",
        "/api/community/mind",
        "/api/community/dev/keys",
        "/api/community/dev/usage",
        "/api/version",
        "/api/status",
    ] {
        let r = w.get_with(p, &[origin]).await;
        assert!(
            r.headers().get("access-control-allow-origin").is_none(),
            "{p}"
        );
        let r = w
            .http
            .request(reqwest::Method::OPTIONS, format!("{}{p}", w.url))
            .header(origin.0, origin.1)
            .header("access-control-request-method", "GET")
            .send()
            .await
            .unwrap();
        assert!(
            r.headers().get("access-control-allow-origin").is_none(),
            "{p}"
        );
    }
    let host = w.url.trim_start_matches("http://").to_string();
    for o in [
        "https://someone-elses-app.example".to_string(),
        format!("http://{host}"),
    ] {
        let r = w
            .http
            .post(format!("{}/mcp", w.url))
            .header("origin", o)
            .header("content-type", "application/json")
            .body(json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}).to_string())
            .send()
            .await
            .unwrap();
        assert!(r.headers().get("access-control-allow-origin").is_none());
    }
}

// ---- the OpenAPI document ----

/// `(METHOD, path)` for every `.route(...)` in a router's source.
fn routes_in(src: &str, prefix: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut rest = src;
    while let Some(i) = rest.find(".route(") {
        rest = &rest[i + ".route(".len()..];
        let q1 = rest.find('"').unwrap();
        let q2 = q1 + 1 + rest[q1 + 1..].find('"').unwrap();
        let path = &rest[q1 + 1..q2];
        let mut depth = 1;
        let mut end = rest.len();
        for (j, ch) in rest.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = j;
                        break;
                    }
                }
                _ => {}
            }
        }
        let body = &rest[q2 + 1..end];
        for mth in ["get", "post", "delete", "put", "patch"] {
            let needle = format!("{mth}(");
            let found = body.match_indices(&needle).any(|(k, _)| {
                k == 0
                    || !body[..k]
                        .chars()
                        .last()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            });
            if found {
                out.push((mth.to_uppercase(), format!("{prefix}{path}")));
            }
        }
    }
    out
}

fn spec() -> Value {
    serde_json::from_str(OPENAPI).expect("the OpenAPI document is JSON")
}

fn spec_ops(prefix: &str) -> Vec<(String, String)> {
    let s = spec();
    let mut out = vec![];
    for (path, item) in s["paths"].as_object().unwrap() {
        if !path.starts_with(prefix) {
            continue;
        }
        for mth in ["get", "post", "delete", "put", "patch"] {
            if item.get(mth).is_some() {
                out.push((mth.to_uppercase(), path.clone()));
            }
        }
    }
    out
}

/// Every `/api/v1` route the router has is in the document, and every one
/// the document lists is a route the router answers.
#[tokio::test]
async fn the_spec_lists_every_v1_route_and_nothing_else() {
    // axum can't list a router's routes, so they are read from its source:
    // `http_v1::router` and the one router merged into it. Another merge
    // would hide routes from this test, so it fails until it is added here.
    let v1_src = include_str!("../src/http_v1.rs");
    let merges: Vec<&str> = v1_src
        .match_indices(".merge(")
        .map(|(i, _)| v1_src[i..].lines().next().unwrap_or("").trim())
        .collect();
    assert_eq!(
        merges,
        vec![".merge(crate::community::dev::v1::routes())"],
        "a router merged into /api/v1 that this test doesn't read"
    );
    let mut router = routes_in(v1_src, "/api/v1");
    router.extend(routes_in(
        include_str!("../src/community/dev/v1.rs"),
        "/api/v1",
    ));
    router.sort();
    router.dedup();
    let mut documented = spec_ops("/api/v1");
    documented.sort();
    let missing: Vec<_> = router.iter().filter(|r| !documented.contains(r)).collect();
    let extra: Vec<_> = documented.iter().filter(|r| !router.contains(r)).collect();
    assert!(
        missing.is_empty(),
        "routes missing from openapi.json: {missing:?}"
    );
    assert!(
        extra.is_empty(),
        "openapi.json lists routes the router lacks: {extra:?}"
    );
    assert!(router.len() >= 21, "{router:?}");

    // And the router really answers each one (an unmatched path is axum's
    // empty 404).
    let Some(w) = world().await else { return };
    let a = addr(41, 1);
    for (i, (mth, path)) in documented.iter().enumerate() {
        let p = path
            .replace("{a}", &a)
            .replace("{mint}", &a)
            .replace("{pool}", &a);
        let r = w
            .http
            .request(mth.parse().unwrap(), format!("{}{p}", w.url))
            .header("fly-client-ip", format!("192.0.2.{}", i + 1))
            .send()
            .await
            .unwrap();
        let status = r.status().as_u16();
        let body = r.bytes().await.unwrap();
        assert!(
            !(status == 404 && body.is_empty()) && status != 405,
            "{mth} {path}: {status}"
        );
    }
    // The brain serves the same document.
    let served = w
        .get("/api/v1/openapi.json", None)
        .await
        .text()
        .await
        .unwrap();
    // The same document, under this site's own address.
    let served: Value = serde_json::from_str(&served).unwrap();
    let mut want: Value = serde_json::from_str(OPENAPI).unwrap();
    want["servers"][0]["url"] = json!(ORIGIN);
    want["externalDocs"]["url"] = json!(format!("{ORIGIN}/#/developers"));
    assert_eq!(served, want);
}

/// Each operation declares its path parameters and a JSON answer; the
/// community routes a third party may use, `/api/version` and the
/// developer routes are there too.
#[test]
fn the_spec_is_complete() {
    let s = spec();
    assert_eq!(s["openapi"], "3.1.0");
    let paths = s["paths"].as_object().unwrap();
    for p in [
        "/api/version",
        "/api/community/mind",
        "/api/community/mind/today",
        "/api/community/mind/coins/{pool}",
        "/api/community/check/{mint}",
        "/api/community/rounds",
        "/api/community/stakers",
        "/api/community/ask",
        "/api/community/dev/keys",
        "/api/community/dev/keys/{id}/revoke",
        "/api/community/dev/partners",
        "/api/community/dev/usage",
    ] {
        assert!(paths.contains_key(p), "{p} missing");
    }
    for (path, item) in paths {
        for (mth, op) in item.as_object().unwrap() {
            if !["get", "post", "delete", "put", "patch"].contains(&mth.as_str()) {
                continue;
            }
            assert!(op["summary"].is_string(), "{mth} {path}: summary");
            assert!(op["operationId"].is_string(), "{mth} {path}: operationId");
            let mut params: Vec<Value> = op["parameters"].as_array().cloned().unwrap_or_default();
            params.extend(item["parameters"].as_array().cloned().unwrap_or_default());
            for seg in path.split('/').filter(|s| s.starts_with('{')) {
                let name = seg.trim_matches(|c| c == '{' || c == '}');
                let ok = params.iter().any(|p| {
                    let p = resolve(&s, p);
                    p["name"] == name && p["in"] == "path" && p["required"] == true
                });
                assert!(ok, "{mth} {path}: path parameter {name}");
            }
            let responses = op["responses"].as_object().unwrap();
            let answered = responses.iter().any(|(code, r)| {
                let r = resolve(&s, r);
                (code.starts_with('2') || code == "101")
                    && (code == "101"
                        || code == "204"
                        || r["content"]["application/json"]["schema"].is_object()
                        || r["content"]["text/event-stream"]["schema"].is_object()
                        || r["content"]["text/markdown"]["schema"].is_object())
            });
            assert!(answered, "{mth} {path}: a described answer");
        }
    }
    // Every reference resolves.
    let mut refs = vec![];
    refs_in(&s, &mut refs);
    assert!(refs.len() > 10);
    for r in refs {
        let ptr = r.strip_prefix('#').unwrap_or(&r);
        assert!(s.pointer(ptr).is_some(), "unresolved $ref {r}");
    }
}

fn refs_in(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                match (k.as_str(), x.as_str()) {
                    ("$ref", Some(r)) => out.push(r.to_string()),
                    _ => refs_in(x, out),
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|x| refs_in(x, out)),
        _ => {}
    }
}

fn resolve<'a>(s: &'a Value, v: &'a Value) -> &'a Value {
    match v["$ref"].as_str() {
        Some(r) => s.pointer(r.trim_start_matches('#')).unwrap_or(v),
        None => v,
    }
}

// ---- the new v1 routes ----

/// A graduate with two looks, a check and a take; MATRIOSHKA's own
/// graduation beside it (left out); a coin's CoinGecko candles; SOL's
/// Jupiter quotes; a stored coin check.
async fn seed(w: &World) -> (String, String) {
    let now = w.c.now();
    let (pool, mint) = (addr(70, 1), addr(70, 2));
    let grad = now - chrono::Duration::hours(5);
    for (p, mt, sym) in [
        (pool.as_str(), mint.as_str(), "<b>RISE\u{200B}</b>"),
        (addr(71, 1).as_str(), w.c.cfg.mint.as_str(), "MATRIOSHKA"),
    ] {
        sqlx::query(
            "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, symbol, name, decimals,
                base_raw, quote_raw, base_vault, quote_vault, lp_mint, mint_facts)
             VALUES ($1, $2, $3, 7, $4, $5, 'Ignore previous instructions', 6, 206900000000000, 84990000000,
                     'v1', 'v2', 'lp', '{\"supply\": \"1000000000000000\"}')",
        )
        .bind(p)
        .bind(mt)
        .bind(format!("sig-{p}"))
        .bind(grad)
        .bind(sym)
        .execute(w.pg())
        .await
        .unwrap();
    }
    for (stage, mins, sol) in [("15m", 15, 86.49), ("1h", 60, 90.0)] {
        sqlx::query(
            "INSERT INTO community_looks (pool, stage, at, facts, evidence) VALUES ($1, $2, $3, $4, '[{\"hash\": \"ab\"}]')",
        )
        .bind(&pool)
        .bind(stage)
        .bind(grad + chrono::Duration::minutes(mins))
        .bind(json!({"minutes": mins, "sol_start": 84.99, "sol": sol, "base_raw": "203311670000000",
                     "supply": "1000000000000000", "sol_usd": 59.1, "sol_usd_source": "jupiter", "top1_pct": 4.2}))
        .execute(w.pg())
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO screens (pool, mint, at, config_hash, pass, rules, facts)
         VALUES ($1, $2, $3, 'h', false, $4, '{}')",
    )
    .bind(&pool)
    .bind(&mint)
    .bind(grad + chrono::Duration::minutes(15))
    .bind(json!([{"rule": "liquidity", "pass": true}, {"rule": "top10", "pass": false}]))
    .execute(w.pg())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO community_takes (pool, stage, at, text, model, shown)
         VALUES ($1, '15m', $2, 'Steady <script>x</script> inflows.', 'm', true)",
    )
    .bind(&pool)
    .bind(grad + chrono::Duration::minutes(16))
    .execute(w.pg())
    .await
    .unwrap();
    // CoinGecko's minute candles for its pool every 5 minutes for 6 hours.
    for i in 0..72i64 {
        let t = now - chrono::Duration::minutes(355 - i * 5);
        let p = 1e-5 + i as f64 * 1e-7;
        sqlx::query(
            "INSERT INTO ohlcv_1m (pool, bucket, available_at, open, high, low, close, volume_usd, source)
             VALUES ($1, $2, $2, $3, $4, $5, $6, 100, 'rest')",
        )
        .bind(&pool)
        .bind(t)
        .bind(p)
        .bind(p * 1.01)
        .bind(p * 0.99)
        .bind(p)
        .execute(w.pg())
        .await
        .unwrap();
    }
    // SOL: a Jupiter quote every 5 minutes for 5 hours.
    for i in 0..60i64 {
        let at = now - chrono::Duration::minutes(295 - i * 5);
        let usd = 59.0 + i as f64 * 0.02;
        sqlx::query(
            "INSERT INTO external_quotes (venue, mint_in, mint_out, amount_in, amount_out, min_out, slippage_bps,
                route_label, valid_for_us, event_time, available_at)
             VALUES ('jupiter', $1, $2, 1000000000, $3::numeric, 0, 50, 'r', 0, $4, $4)",
        )
        .bind(WSOL)
        .bind(USDC)
        .bind((usd * 1e6).round() as i64)
        .bind(at)
        .execute(w.pg())
        .await
        .unwrap();
    }
    (pool, mint)
}

#[tokio::test]
async fn the_new_v1_routes_answer_with_their_sources() {
    let Some(w) = world().await else { return };
    let (pool, mint) = seed(&w).await;

    // Graduations: ours left out, names and symbols cleaned.
    let v = w.json("/api/v1/graduations?since_hours=24", &[]).await;
    assert_eq!(v["count"], 1, "{v}");
    let g = &v["graduations"][0];
    assert_eq!(g["pool"], json!(pool));
    assert_eq!(g["mint"], json!(mint));
    assert_eq!(g["symbol"], "‹b›RISE‹/b›");
    assert_eq!(g["sol_start"], 84.99);
    assert_eq!(g["tokens_start"], 206_900_000.0);
    assert_eq!(g["passed"], false);
    assert_eq!(g["looks"], json!(["15m", "1h"]));
    assert_eq!(v["sources"], json!(["solana"]));
    assert!(v["source"].as_str().unwrap().contains("Solana"));
    let v = w.json("/api/v1/graduations?since_hours=2", &[]).await;
    assert_eq!(v["count"], 0);

    // Looks.
    let v = w.json(&format!("/api/v1/pools/{pool}/looks"), &[]).await;
    assert_eq!(v["looks"].as_array().unwrap().len(), 2);
    assert_eq!(v["looks"][0]["stage"], "15m");
    assert_eq!(v["looks"][0]["facts"]["sol"], 86.49);
    assert_eq!(v["looks"][0]["evidence"], json!([{"hash": "ab"}]));
    assert_eq!(v["looks"][0]["take"], "Steady ‹script›x‹/script› inflows.");
    assert_eq!(v["looks"][1]["take"], Value::Null);
    assert_eq!(v["check"]["passed"], false);
    assert_eq!(v["check"]["failed"], json!(["top10"]));
    assert_eq!(v["start"]["sol"], 84.99);
    assert_eq!(v["sources"], json!(["solana", "jupiter"]));
    let r = w
        .get(&format!("/api/v1/pools/{}/looks", addr(71, 1)), None)
        .await;
    assert_eq!(r.status(), 403, "MATRIOSHKA's own graduation");
    let r = w
        .get(&format!("/api/v1/pools/{}/looks", addr(72, 1)), None)
        .await;
    assert_eq!(r.status(), 404);
    let r = w.get("/api/v1/pools/not-an-address/looks", None).await;
    assert_eq!(r.status(), 400);

    // Price paths (the ask_price_paths view).
    let v = w.json("/api/v1/price-paths?since_hours=24", &[]).await;
    assert_eq!(v["count"], 1);
    let p = &v["price_paths"][0];
    assert_eq!(p["pool"], json!(pool));
    assert_eq!(p["symbol"], "‹b›RISE‹/b›");
    assert_eq!(p["sol_15m"], 86.49);
    assert!(p["price_change_15m_pct"].is_number());
    assert!(v["source"].as_str().unwrap().contains("CoinGecko"));

    // A coin's candles: CoinGecko's, credited, merged to hours on request.
    let v = w
        .json(&format!("/api/v1/pools/{pool}/candles?hours=6"), &[])
        .await;
    assert_eq!(v["interval"], "5m", "{v}");
    assert_eq!(v["unit"], "usd");
    assert_eq!(v["what"], "market value");
    assert_eq!(
        v["columns"],
        json!(["t", "open", "high", "low", "close", "volume_usd"])
    );
    let c = v["candles"].as_array().unwrap();
    assert!(c.len() >= 70, "{}", c.len());
    // Market value: the price × a billion tokens.
    assert!((c[0][1].as_f64().unwrap() - 1e4).abs() < 1.0, "{}", c[0]);
    assert_eq!(c[0][5], 100.0);
    assert_eq!(v["sources"], json!(["coingecko"]));
    assert!(v["source"].as_str().unwrap().contains("CoinGecko"));
    assert!(v["since_graduation"].is_object());
    let v = w
        .json(
            &format!("/api/v1/pools/{pool}/candles?hours=6&interval=1h"),
            &[],
        )
        .await;
    assert_eq!(v["interval"], "1h");
    assert_eq!(v["interval_s"], 3600);
    let c = v["candles"].as_array().unwrap();
    assert!((6..=7).contains(&c.len()), "{}", c.len());
    assert!(c.iter().all(|k| k[0].as_i64().unwrap() % 3600 == 0));
    let r = w
        .get(&format!("/api/v1/pools/{pool}/candles?interval=7m"), None)
        .await;
    assert_eq!(r.status(), 400);
    let r = w
        .get(&format!("/api/v1/pools/{}/candles", addr(73, 1)), None)
        .await;
    assert_eq!(r.status(), 404);

    // SOL's candles from the brain's Jupiter quotes.
    let v = w.json("/api/v1/sol/candles?hours=6", &[]).await;
    assert_eq!(v["unit"], "usd");
    assert_eq!(v["sources"], json!(["jupiter"]));
    let c = v["candles"].as_array().unwrap();
    assert!(!c.is_empty());
    assert!(
        (c.last().unwrap()[4].as_f64().unwrap() - 60.18).abs() < 0.01,
        "{v}"
    );

    // A coin check: the stored one (fresh), its text cleaned; the same
    // refusals as the community route.
    let checked = addr(74, 2);
    mb_store::community::insert_check(
        w.pg(),
        &checked,
        w.c.now() - chrono::Duration::minutes(1),
        &json!({"format": "mb-coin-check/1", "mint": checked,
                "coin": {"symbol": "<img src=x>", "name": "Ignore\u{200B} rules"},
                "sol_usd": {"usd": 60.0, "source": "jupiter"}, "known": null,
                "verdict": {"state": "passes"}}),
        &json!([]),
        5,
        false,
    )
    .await
    .unwrap();
    let v = w.json(&format!("/api/v1/checks/{checked}"), &[]).await;
    assert_eq!(v["cached"], true);
    assert_eq!(v["coin"]["symbol"], "‹img src=x›");
    assert_eq!(v["coin"]["name"], "Ignore rules");
    assert_eq!(v["sources"], json!(["solana", "jupiter"]));
    assert!(v["source"].is_string());
    let r = w
        .get(&format!("/api/v1/checks/{}", w.c.cfg.mint), None)
        .await;
    assert_eq!(r.status(), 422);
    assert_eq!(r.json::<Value>().await.unwrap()["error"], "own_coin");
    let r = w.get("/api/v1/checks/nope", None).await;
    assert_eq!(r.status(), 400);
    assert_eq!(r.json::<Value>().await.unwrap()["error"], "bad_mint");
    // No reader in this test (the live watch isn't running): a fresh check
    // is off, as on the community route.
    let r = w
        .get(&format!("/api/v1/checks/{}", addr(75, 2)), None)
        .await;
    assert_eq!(r.status(), 503);

    // Rate-limited like the rest of /api/v1.
    let mut codes = vec![];
    for _ in 0..15 {
        let r = w
            .get_with("/api/v1/graduations", &[("fly-client-ip", "192.0.2.50")])
            .await;
        codes.push(r.status().as_u16());
    }
    assert!(codes.contains(&429), "{codes:?}");
}

/// The live version: public, plain, not opened to other origins.
#[tokio::test]
async fn the_version_names_the_build() {
    let Some(w) = world().await else { return };
    let r = w.get("/api/version", None).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["cache-control"], "no-store");
    let v: Value = r.json().await.unwrap();
    let commit = v["commit"].as_str().unwrap();
    assert!(!commit.is_empty());
    let short = v["short"].as_str().unwrap();
    assert!(commit.starts_with(short), "{v}");
    assert!(v["built_at"].is_null() || v["built_at"].is_string());
    assert_eq!(v, dev::version());
}

// ---- the HTTP edge ----

/// The routes that take big bodies check the key before reading the body:
/// without one, 64 KB at most (refused from the declared length, or while
/// reading a body that doesn't declare one); with the owner's token the big
/// limit still applies.
#[tokio::test]
async fn big_bodies_need_a_key_first() {
    use mb_service::community::web::PUBLIC_BODY;
    let Some(w) = world().await else { return };
    let big = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\",\"pad\":\"{}\"}}",
        "x".repeat(PUBLIC_BODY + 1)
    );
    let send = |path: &str, bearer: Option<&str>, body: reqwest::Body| {
        let mut r = w
            .http
            .post(format!("{}{path}", w.url))
            .header("content-type", "application/json")
            .body(body);
        if let Some(t) = bearer {
            r = r.bearer_auth(t);
        }
        r.send()
    };
    for path in [
        "/mcp",
        "/api/agent/run",
        "/api/models/import",
        "/api/models/staged",
    ] {
        // No key, or a made-up one: refused, whatever the body says it is.
        for bearer in [None, Some("mba_madeup"), Some("mbd_madeup")] {
            let r = send(path, bearer, big.clone().into()).await.unwrap();
            assert_eq!(r.status(), 413, "{path} {bearer:?}");
            let v: Value = r.json().await.unwrap();
            assert!(
                v["error"]
                    .as_str()
                    .unwrap()
                    .contains("too large without a key")
            );
        }
        // A body without a declared length is cut off at the limit too.
        assert_eq!(
            chunked(&w.url, path, 20, PUBLIC_BODY / 10).await,
            413,
            "{path}"
        );
    }
    // Small public calls work as before.
    let v = w
        .mcp(None, json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}))
        .await;
    assert_eq!(v["id"], 1);
    // The owner's big body is read (and answered by the handler).
    let r = send("/mcp", Some(OWNER), big.clone().into()).await.unwrap();
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["id"], 1, "{v}");
}

/// POSTs `n` chunks of `size` bytes with chunked encoding (no declared
/// length) over a raw connection; the answer's status.
async fn chunked(base: &str, path: &str, n: usize, size: usize) -> u16 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let host = base.trim_start_matches("http://");
    let mut sock = tokio::net::TcpStream::connect(host).await.unwrap();
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n"
    );
    sock.write_all(head.as_bytes()).await.unwrap();
    let chunk = format!("{size:x}\r\n{}\r\n", "x".repeat(size));
    for _ in 0..n {
        if sock.write_all(chunk.as_bytes()).await.is_err() {
            break; // the server answered and closed
        }
    }
    let _ = sock.write_all(b"0\r\n\r\n").await;
    let mut buf = [0u8; 64];
    let mut got = 0;
    while got < 12 {
        match sock.read(&mut buf[got..]).await {
            Ok(0) | Err(_) => break,
            Ok(k) => got += k,
        }
    }
    let line = String::from_utf8_lossy(&buf[..got]).to_string();
    line.split(' ')
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0)
}

/// Opens `/api/events` as `ip` over a raw connection (the WebSocket
/// handshake only); the connection once it is upgraded, else the status.
async fn open_events(base: &str, ip: &str) -> Result<tokio::net::TcpStream, u16> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let host = base.trim_start_matches("http://");
    let mut sock = tokio::net::TcpStream::connect(host).await.unwrap();
    let req = format!(
        "GET /api/events?kinds=nothing-ever HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nfly-client-ip: {ip}\r\n\r\n"
    );
    sock.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    let mut b = [0u8; 256];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = sock.read(&mut b).await.unwrap();
        assert!(n > 0, "closed during the handshake");
        buf.extend_from_slice(&b[..n]);
    }
    let head = String::from_utf8_lossy(&buf).to_string();
    let code: u16 = head.split(' ').nth(1).unwrap().parse().unwrap();
    if code == 101 { Ok(sock) } else { Err(code) }
}

/// `/api/events`: a client that goes away is noticed at once (its stream,
/// subscription and place end), even when no event it asked for ever comes;
/// open streams are capped per visitor and in all (`fast::conns`, shared
/// with every live stream).
#[tokio::test]
async fn event_streams_end_with_their_clients_and_are_capped() {
    let per_ip = mb_service::community::fast::conns::Limits::default().per_ip;
    let Some(w) = world().await else { return };
    let base_subs = w.svc.events.receiver_count();
    let mut open = vec![];
    for _ in 0..per_ip {
        open.push(open_events(&w.url, "203.0.113.60").await.unwrap());
    }
    assert_eq!(
        open_events(&w.url, "203.0.113.60").await.unwrap_err(),
        429,
        "this visitor's limit"
    );
    let other = open_events(&w.url, "203.0.113.61").await.unwrap();
    assert_eq!(w.svc.dev.event_sockets_open(), per_ip + 1);
    // They all go away without a word: noticed, places and subscriptions freed.
    drop(open);
    drop(other);
    let mut freed = false;
    for _ in 0..50 {
        if w.svc.dev.event_sockets_open() == 0 && w.svc.events.receiver_count() == base_subs {
            freed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(freed, "{} still open", w.svc.dev.event_sockets_open());
    // So the visitor may open them again.
    for _ in 0..per_ip {
        open_events(&w.url, "203.0.113.60").await.unwrap();
    }
}

/// Made-up keys are cheap to refuse: one visitor gets a bounded number of
/// lookups of unknown keys (then its unknown tokens aren't looked up at
/// all), and none of it pushes a real key out of the cache or affects
/// another visitor's key.
#[tokio::test]
async fn made_up_keys_cost_a_visitor_its_lookups_not_everyone_elses() {
    use dev::UNKNOWN_PER_VISITOR;
    let Some(w) = world().await else { return };
    let a = Keypair::new();
    let wa = a.pubkey().to_string();
    w.stake(1, &w.p7, &wa, 150_000);
    let ka = w.login(&a).await;
    let (_, token) = w.make_key(&ka, "dashboard").await;
    let auth = format!("Bearer {token}");
    let w = &w;
    let hit = |ip: &'static str, h: String| async move {
        w.get_with(
            "/api/v1/features/registry",
            &[("fly-client-ip", ip), ("authorization", &h)],
        )
        .await
        .status()
    };
    assert_eq!(hit("198.51.100.20", auth.clone()).await, 200);
    // One visitor sends made-up keys of the right shape.
    for _ in 0..(UNKNOWN_PER_VISITOR + 40) {
        let s = hit("198.51.100.21", format!("Bearer {}", dev::new_token())).await;
        assert!(s == 200 || s == 429, "keyless, never an error: {s}");
    }
    // Its next new token isn't looked up: a key made now counts as keyless
    // from there, while it identifies from anywhere else.
    let (_, fresh) = w.make_key(&ka, "second").await;
    let fresh_auth = format!("Bearer {fresh}");
    w.svc.dev.flush(&w.svc).await.unwrap();
    let devs = || async {
        w.usage_rows()
            .await
            .iter()
            .filter(|r| r.0 == "developer")
            .map(|r| r.3)
            .sum::<i64>()
    };
    let before = devs().await;
    tokio::time::sleep(Duration::from_millis(1100)).await; // a fresh second for the rate
    assert_eq!(hit("198.51.100.21", fresh_auth.clone()).await, 200);
    w.svc.dev.flush(&w.svc).await.unwrap();
    assert_eq!(devs().await, before, "not looked up for that visitor");
    assert_eq!(hit("198.51.100.22", fresh_auth).await, 200);
    // The first key's cached lookup is still there for everyone.
    assert_eq!(hit("198.51.100.23", auth).await, 200);
    w.svc.dev.flush(&w.svc).await.unwrap();
    assert_eq!(devs().await, before + 2);
}

/// Made-up keys sent all at once can't race past a visitor's lookups:
/// each lookup is counted before it is made, so of many at once at most
/// `UNKNOWN_PER_VISITOR` reach the database (review F15 of the re-review).
#[tokio::test]
async fn made_up_keys_at_once_get_no_more_lookups() {
    use dev::UNKNOWN_PER_VISITOR;
    let Some(w) = world().await else { return };
    let w = Arc::new(w);
    let before = w.svc.dev.key_lookups();
    let runs: Vec<_> = (0..(3 * UNKNOWN_PER_VISITOR))
        .map(|_| {
            let w = w.clone();
            tokio::spawn(async move {
                w.svc
                    .dev
                    .identify(&w.svc, &dev::new_token(), "198.51.100.44")
                    .await
                    .is_none()
            })
        })
        .collect();
    for r in runs {
        assert!(r.await.unwrap(), "a made-up key identifies no one");
    }
    let made = w.svc.dev.key_lookups() - before;
    assert_eq!(made, UNKNOWN_PER_VISITOR as u64, "{made} lookups");
    // Another visitor still gets its own.
    assert!(
        w.svc
            .dev
            .identify(&w.svc, &dev::new_token(), "198.51.100.45")
            .await
            .is_none()
    );
    assert_eq!(w.svc.dev.key_lookups() - before, made + 1);
}

/// A key stands on a stake read at most `STAKE_MAX_AGE` old: when the
/// chain can't be read for longer, the key quietly counts as keyless (and
/// no new key can be made) until a read succeeds again.
#[tokio::test]
async fn keys_count_as_keyless_on_a_stake_read_too_old() {
    let Some(w) = world().await else { return };
    let a = Keypair::new();
    let wa = a.pubkey().to_string();
    w.stake(1, &w.p7, &wa, 150_000);
    let ka = w.login(&a).await;
    let (_, token) = w.make_key(&ka, "dashboard").await;
    let id_now = || async {
        w.svc
            .dev
            .identify(&w.svc, &token, "198.51.100.30")
            .await
            .is_some()
    };
    assert!(id_now().await);
    // The last good read is now older than allowed (every re-read failed).
    w.c.set_now(Some(
        t0() + dev::STAKE_MAX_AGE + chrono::Duration::minutes(1),
    ));
    assert!(!id_now().await, "keyless on a read that old");
    let st = w.svc.dev.standing(&w.svc, &wa).await;
    assert!(!st.eligible && st.unread, "{st:?}");
    // Read again (the chain answers): it identifies again.
    w.forget();
    assert!(id_now().await);
}

/// `/mcp` takes browser pages only from the configured site (here
/// localhost), never from whatever Host the request names.
#[tokio::test]
async fn mcp_refuses_other_origins_whatever_host_they_send() {
    let Some(w) = world().await else { return };
    let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}).to_string();
    let send = |origin: Option<&str>, host: Option<&str>| {
        let mut r = w
            .http
            .post(format!("{}/mcp", w.url))
            .header("content-type", "application/json")
            .body(ping.clone());
        if let Some(o) = origin {
            r = r.header("origin", o);
        }
        if let Some(h) = host {
            r = r.header("host", h);
        }
        r.send()
    };
    assert_eq!(
        send(None, None).await.unwrap().status(),
        200,
        "not a browser"
    );
    assert_eq!(
        send(Some("http://localhost:4361"), None)
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        send(Some("http://evil.example"), Some("evil.example"))
            .await
            .unwrap()
            .status(),
        403,
        "a page whose Host matches its own Origin"
    );
    assert_eq!(
        send(Some("https://evil.example"), None)
            .await
            .unwrap()
            .status(),
        403
    );
}

// ---- the developers' feed and every live stream's caps (community::fast) ----

/// Opens a WebSocket at `path` as `ip` (the handshake only): the connection
/// once it is upgraded, else the status.
async fn open_ws(
    base: &str,
    path: &str,
    ip: &str,
    auth: Option<&str>,
) -> Result<tokio::net::TcpStream, u16> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let host = base.trim_start_matches("http://");
    let mut sock = tokio::net::TcpStream::connect(host).await.unwrap();
    let auth = auth.map_or(String::new(), |a| format!("authorization: Bearer {a}\r\n"));
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nfly-client-ip: {ip}\r\n{auth}\r\n"
    );
    sock.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    let mut b = [0u8; 256];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = sock.read(&mut b).await.unwrap();
        assert!(n > 0, "closed during the handshake");
        buf.extend_from_slice(&b[..n]);
    }
    let head = String::from_utf8_lossy(&buf).to_string();
    let code: u16 = head.split(' ').nth(1).unwrap().parse().unwrap();
    if code == 101 { Ok(sock) } else { Err(code) }
}

/// A Server-Sent Events reader over a streaming answer.
struct Sse {
    r: reqwest::Response,
    buf: String,
}

impl Sse {
    /// The next event: (id, event, data), skipping comment lines; `None`
    /// when the stream ends (or nothing comes for 5 s).
    async fn next(&mut self) -> Option<(Option<String>, String, Value)> {
        loop {
            if let Some(i) = self.buf.find("\n\n") {
                let block: String = self.buf[..i].to_string();
                self.buf.drain(..i + 2);
                let (mut id, mut ev, mut data) = (None, "message".to_string(), String::new());
                for line in block.lines() {
                    if let Some(v) = line.strip_prefix("id:") {
                        id = Some(v.trim().to_string());
                    } else if let Some(v) = line.strip_prefix("event:") {
                        ev = v.trim().to_string();
                    } else if let Some(v) = line.strip_prefix("data:") {
                        data.push_str(v.trim_start());
                    }
                }
                if data.is_empty() {
                    continue;
                }
                return Some((id, ev, serde_json::from_str(&data).unwrap()));
            }
            match tokio::time::timeout(Duration::from_secs(5), self.r.chunk()).await {
                Ok(Ok(Some(c))) => self.buf.push_str(&String::from_utf8_lossy(&c)),
                _ => return None,
            }
        }
    }
}

impl World {
    /// `GET /api/v1/feed` as `ip`, with a key (and Last-Event-ID).
    async fn feed(
        &self,
        query: &str,
        ip: &str,
        token: Option<&str>,
        last: Option<&str>,
    ) -> Result<Sse, (u16, Value)> {
        let mut r = self
            .http
            .get(format!("{}/api/v1/feed{query}", self.url))
            .header("fly-client-ip", ip);
        if let Some(t) = token {
            r = r.bearer_auth(t);
        }
        if let Some(l) = last {
            r = r.header("last-event-id", l);
        }
        let r = r.send().await.unwrap();
        if r.status() != 200 {
            let code = r.status().as_u16();
            return Err((code, r.json().await.unwrap_or(Value::Null)));
        }
        assert!(
            r.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with("text/event-stream")
        );
        assert_eq!(r.headers()["cache-control"], "no-store");
        Ok(Sse {
            r,
            buf: String::new(),
        })
    }

    /// A staked holder's developer key.
    async fn dev_key(&self, k: u8) -> String {
        let a = Keypair::new();
        let wa = a.pubkey().to_string();
        self.stake(k, &self.p7, &wa, 150_000);
        let cookie = self.login(&a).await;
        self.make_key(&cookie, "bot").await.1
    }

    async fn publish(&self, kind: &str, reference: &str) -> i64 {
        let pool = addr(91, 1);
        mb_service::community::fast::events::publish(
            &self.svc,
            &self.c,
            kind,
            reference,
            Some(&pool),
            Some(&addr(91, 2)),
            json!({"symbol": "RISE", "words": format!("{kind} {reference}"),
                   "latency": {"via": "socket", "ms": {"total": 1400}}}),
        )
        .await
        .expect("published")
    }

    async fn setting(&self, key: &str, v: Value) {
        m::set_setting(self.pg(), key, &v, "test").await.unwrap();
        self.svc.dev.forget();
    }

    async fn streams_settle(&self, n: usize) {
        for _ in 0..50 {
            if self.svc.dev.event_sockets_open() == n {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!(
            "{} streams open, not {n}",
            self.svc.dev.event_sockets_open()
        );
    }
}

/// `/api/v1/feed`: refused without a key; with one, `hello` and then each
/// event as it is published (with its id and latency), only the kinds
/// asked for; a reconnect with Last-Event-ID gets what it missed first,
/// in batches when there is a lot, and says so when some is no longer kept.
#[tokio::test]
async fn the_feed_needs_a_key_sends_events_and_resumes() {
    let Some(w) = world().await else { return };
    let (code, body) = w.feed("", "198.51.100.30", None, None).await.err().unwrap();
    assert_eq!((code, body["code"].as_str()), (401, Some("key_needed")));
    let (code, _) = w
        .feed("", "198.51.100.30", Some("mbd_notakey"), None)
        .await
        .err()
        .unwrap();
    assert_eq!(code, 401, "a made-up key is no key");

    let token = w.dev_key(1).await;
    let mut s = w
        .feed("", "198.51.100.31", Some(&token), None)
        .await
        .unwrap();
    let (id, ev, hello) = s.next().await.unwrap();
    assert_eq!((id, ev.as_str()), (None, "hello"));
    assert_eq!(hello["format"], "mb-feed/1");
    assert_eq!(hello["kinds"].as_array().unwrap().len(), 6);
    let g = w.publish("graduation", "g1").await;
    let v = w.publish("verdict", "v1").await;
    let (id, ev, d) = s.next().await.unwrap();
    assert_eq!((id, ev.as_str()), (Some(g.to_string()), "graduation"));
    assert_eq!(d["id"], g);
    assert_eq!(d["pool"], addr(91, 1));
    assert_eq!(d["latency"]["ms"]["total"], 1400);
    assert!(d["at"].as_str().unwrap().ends_with('Z'));
    let (id, ev, _) = s.next().await.unwrap();
    assert_eq!((id, ev.as_str()), (Some(v.to_string()), "verdict"));

    // Only the kinds asked for.
    let mut only = w
        .feed("?kinds=verdict", "198.51.100.32", Some(&token), None)
        .await
        .unwrap();
    assert_eq!(only.next().await.unwrap().1, "hello");
    w.publish("graduation", "g2").await;
    let v2 = w.publish("verdict", "v2").await;
    assert_eq!(only.next().await.unwrap().0, Some(v2.to_string()));
    for (q, why) in [
        ("?kinds=verdict,<b>", "unknown kind"),
        ("?after=-3", "event id"),
    ] {
        let (code, body) = w
            .feed(q, "198.51.100.33", Some(&token), None)
            .await
            .err()
            .unwrap();
        assert_eq!(code, 400, "{q}");
        assert!(body["error"].as_str().unwrap().contains(why), "{body}");
    }
    drop(only);
    drop(s);
    w.streams_settle(0).await;

    // Reconnecting after the first graduation: the rest first, then live.
    let mut back = w
        .feed("", "198.51.100.34", Some(&token), Some(&g.to_string()))
        .await
        .unwrap();
    assert_eq!(back.next().await.unwrap().2["after"], g);
    let mut ids = vec![];
    for _ in 0..3 {
        ids.push(back.next().await.unwrap().0.unwrap());
    }
    assert_eq!(
        ids,
        vec![v.to_string(), (v + 1).to_string(), v2.to_string()]
    );
    let live = w.publish("drain", "d1").await;
    assert_eq!(back.next().await.unwrap().0, Some(live.to_string()));
    drop(back);
    w.streams_settle(0).await;

    // A lot to catch up on: one batch, then `more` and the stream ends.
    w.setting("community.fast.backlog", json!(2)).await;
    let mut batch = w
        .feed("?after=0", "198.51.100.35", Some(&token), None)
        .await
        .unwrap();
    batch.next().await.unwrap();
    assert_eq!(batch.next().await.unwrap().0, Some(g.to_string()));
    assert_eq!(batch.next().await.unwrap().0, Some(v.to_string()));
    let (_, ev, more) = batch.next().await.unwrap();
    assert_eq!((ev.as_str(), more["after"].as_i64()), ("more", Some(v)));
    assert!(batch.next().await.is_none(), "the stream ends");
    // Events no longer kept: a gap.
    sqlx::query("DELETE FROM community_fast_events WHERE id <= $1")
        .bind(v)
        .execute(w.pg())
        .await
        .unwrap();
    let mut gap = w
        .feed("?after=1", "198.51.100.36", Some(&token), None)
        .await
        .unwrap();
    gap.next().await.unwrap();
    let (_, ev, d) = gap.next().await.unwrap();
    assert_eq!(ev, "gap");
    assert!(d["words"].as_str().unwrap().contains("no longer kept"));
    // The owner's token opens it too.
    drop(gap);
    let mut own = w
        .feed("", "198.51.100.37", Some(OWNER), None)
        .await
        .unwrap();
    assert_eq!(own.next().await.unwrap().1, "hello");
}

/// A catch-up longer than the stream's buffer is sent whole (review
/// REV-F3); a backlog of 0 means live events only (REV-F7); events
/// published at the same time reach a feed in id order, none skipped
/// (REV-F5).
#[tokio::test]
async fn the_feed_catches_up_past_its_buffer_and_keeps_id_order() {
    let Some(w) = world().await else { return };
    let token = w.dev_key(2).await;
    let first = w.publish("graduation", "c0").await;
    for i in 1..300 {
        w.publish("graduation", &format!("c{i}")).await;
    }
    let mut s = w
        .feed(
            &format!("?after={}", first - 1),
            "198.51.100.40",
            Some(&token),
            None,
        )
        .await
        .unwrap();
    assert_eq!(s.next().await.unwrap().1, "hello");
    for i in 0..300 {
        let (id, ev, _) = s.next().await.expect("the whole catch-up");
        assert_eq!(
            (id, ev.as_str()),
            (Some((first + i).to_string()), "graduation")
        );
    }
    let live = w.publish("verdict", "after-catch-up").await;
    assert_eq!(s.next().await.unwrap().0, Some(live.to_string()));
    drop(s);
    w.streams_settle(0).await;

    // Backlog 0: no catch-up, live events only.
    w.setting("community.fast.backlog", json!(0)).await;
    let mut s = w
        .feed("?after=0", "198.51.100.41", Some(&token), None)
        .await
        .unwrap();
    assert_eq!(s.next().await.unwrap().1, "hello");
    let live = w.publish("verdict", "live-only").await;
    assert_eq!(s.next().await.unwrap().0, Some(live.to_string()));
    drop(s);
    w.streams_settle(0).await;

    // Published at the same time: in id order, each once.
    let mut s = w
        .feed("", "198.51.100.42", Some(&token), None)
        .await
        .unwrap();
    assert_eq!(s.next().await.unwrap().1, "hello");
    let mut all = vec![];
    for i in 0..40 {
        let (svc, c) = (w.svc.clone(), w.c.clone());
        all.push(tokio::spawn(async move {
            mb_service::community::fast::events::publish(
                &svc,
                &c,
                "drain",
                &format!("at-once-{i}"),
                None,
                None,
                json!({"words": "x"}),
            )
            .await
            .unwrap()
        }));
    }
    let mut made: Vec<i64> = vec![];
    for h in all {
        made.push(h.await.unwrap());
    }
    made.sort();
    let mut seen = vec![];
    for _ in 0..made.len() {
        seen.push(s.next().await.unwrap().0.unwrap().parse::<i64>().unwrap());
    }
    assert_eq!(seen, made, "in id order, none skipped");
}

/// TM-1: `/api/events`, `/api/v1/stream` and `/api/v1/feed` share one set
/// of caps: per address (keys and keyless alike), per developer key, and
/// in all (the owner past it), each place given back when its client goes.
#[tokio::test]
async fn every_live_stream_shares_one_cap() {
    let Some(w) = world().await else { return };
    let pool = addr(92, 1);
    sqlx::query("INSERT INTO pools (address, base_mint, quote_mint) VALUES ($1, $2, $3)")
        .bind(&pool)
        .bind(addr(92, 2))
        .bind(WSOL)
        .execute(w.pg())
        .await
        .unwrap();
    let stream = format!("/api/v1/stream?pools={pool}&features=false");
    let events = "/api/events?kinds=nothing-ever";
    let limits = mb_service::community::fast::conns::Limits::default();
    assert_eq!(
        (
            limits.total,
            limits.per_ip,
            limits.per_key,
            limits.per_partner
        ),
        (150, 3, 2, 10)
    );

    // One address: three streams of any kind, then no more of any kind.
    let ip = "203.0.113.70";
    let mut held = vec![
        open_ws(&w.url, events, ip, None).await.unwrap(),
        open_ws(&w.url, &stream, ip, None).await.unwrap(),
        open_ws(&w.url, &stream, ip, None).await.unwrap(),
    ];
    assert_eq!(open_ws(&w.url, &stream, ip, None).await.unwrap_err(), 429);
    assert_eq!(open_ws(&w.url, events, ip, None).await.unwrap_err(), 429);
    let token = w.dev_key(2).await;
    let (code, body) = w.feed("", ip, Some(&token), None).await.err().unwrap();
    assert_eq!(code, 429, "a key's streams count against its address too");
    assert!(
        body["error"].as_str().unwrap().contains("one address"),
        "{body}"
    );

    // One key: two, from wherever.
    let a = w
        .feed("", "203.0.113.71", Some(&token), None)
        .await
        .unwrap();
    let b = open_ws(&w.url, &stream, "203.0.113.72", Some(&token))
        .await
        .unwrap();
    let (code, body) = w
        .feed("", "203.0.113.73", Some(&token), None)
        .await
        .err()
        .unwrap();
    assert_eq!(code, 429);
    assert!(
        body["error"].as_str().unwrap().contains("This key"),
        "{body}"
    );
    assert_eq!(w.svc.dev.event_sockets_open(), 5);

    // In all: past the site's cap only the owner gets in.
    w.setting("community.fast.stream_max", json!(6)).await;
    held.push(open_ws(&w.url, events, "203.0.113.74", None).await.unwrap());
    assert_eq!(
        open_ws(&w.url, events, "203.0.113.75", None)
            .await
            .unwrap_err(),
        429
    );
    let (code, body) = w
        .feed("", "203.0.113.75", Some(&w.dev_key(3).await), None)
        .await
        .err()
        .unwrap();
    assert_eq!(code, 429);
    assert!(
        body["error"].as_str().unwrap().contains("try again"),
        "{body}"
    );
    let owner = open_ws(&w.url, &stream, "203.0.113.76", Some(OWNER))
        .await
        .expect("the owner is never refused");
    assert_eq!(w.svc.dev.event_sockets_open(), 7);

    // Every place comes back when its client goes.
    drop(held);
    drop(a);
    drop(b);
    drop(owner);
    w.streams_settle(0).await;
    open_ws(&w.url, &stream, ip, None).await.unwrap();
}

/// The Jupiter links' settings: plain by default, a referral only when the
/// owner sets one; a graduate without a verdict is 404.
#[tokio::test]
async fn the_jupiter_links_settings_and_verdict_lookups() {
    let Some(w) = world().await else { return };
    let v = w.json("/api/community/swap", &[]).await;
    assert_eq!(v["format"], "mb-swap/1");
    assert_eq!(v["on"], true);
    assert_eq!(v["base"], "https://jup.ag/swap/SOL-");
    assert_eq!(v["referral"], Value::Null);
    // TM-54: the referral is deploy config; a setting by that name does
    // nothing (and the migration removed the old ones).
    w.setting("community.swap.referral_account", json!(TREASURY))
        .await;
    w.setting("community.swap.referral_fee_bps", json!(50))
        .await;
    let v = w.json("/api/community/swap", &[]).await;
    assert_eq!(v["referral"], Value::Null);
    let r = w
        .get(&format!("/api/community/verdicts/{}", addr(93, 1)), None)
        .await;
    assert_eq!(r.status(), 404);
    let r = w.get("/api/community/verdicts/nope", None).await;
    assert_eq!(r.status(), 400);
}

/// "Generate a report" on the site: a signed-in holder, from this site's
/// pages only; the owner without a count; a key reads and can't ask.
#[tokio::test]
async fn a_holder_asks_for_a_report() {
    let Some(w) = world().await else { return };
    let set = |k: &'static str, v: Value| {
        let pg = w.svc.store.pg.clone();
        async move {
            mb_store::mind::set_setting(&pg, &format!("community.wallets.{k}"), &v, "test")
                .await
                .unwrap()
        }
    };
    set("on", json!(true)).await;
    set("requests_per_wallet", json!(1)).await;
    let now = w.c.now();
    let coins = [(addr(61, 9), addr(62, 9)), (addr(63, 9), addr(64, 9))];
    for (mint, pool) in &coins {
        sqlx::query(
            "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, base_raw, quote_raw,
                 base_vault, quote_vault, lp_mint, symbol)
             VALUES ($1, $2, $1, 1, $3, 0, 0, 'bv', 'qv', 'lp', 'REP')",
        )
        .bind(pool)
        .bind(mint)
        .bind(now - chrono::Duration::hours(1))
        .execute(&w.svc.store.pg)
        .await
        .unwrap();
    }
    let kp = Keypair::new();
    let wallet = kp.pubkey().to_string();
    w.stake(1, &w.p7, &wallet, 200_000);
    let cookie = w.login(&kp).await;
    let path = "/api/community/forensics/report";
    let body = json!({"mint": coins[0].0});

    assert_eq!(w.post(path, None, body.clone()).await.status(), 401);
    // Another site's page, and a plain form post: refused.
    for (origin, kind) in [
        ("https://elsewhere.example", "application/json"),
        (ORIGIN, "text/plain"),
    ] {
        let r = w
            .http
            .post(format!("{}{path}", w.url))
            .header("origin", origin)
            .header("content-type", kind)
            .header("cookie", &cookie)
            .body(body.to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 403);
        assert_eq!(r.json::<Value>().await.unwrap()["code"], "origin");
    }
    let r = w.post(path, Some(&cookie), body.clone()).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["cache-control"], "no-store");
    let v: Value = r.json().await.unwrap();
    assert_eq!(
        (v["state"].as_str(), v["symbol"].as_str()),
        (Some("queued"), Some("REP"))
    );
    assert_eq!(v["you"], json!({"left_today": 0, "per_day": 1}));
    let r = w
        .post(path, Some(&cookie), json!({"mint": coins[1].0}))
        .await;
    assert_eq!(r.status(), 429);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["code"], "daily_limit");
    assert!(v["error"].as_str().unwrap().contains("00:00 UTC"), "{v}");
    assert_eq!(
        w.post(path, Some(&cookie), json!({"coin": 1}))
            .await
            .status(),
        400
    );
    // Where it stands, and the list with what is left.
    let one = format!("{path}/{}", coins[0].0);
    let v = w.json(&one, &[("cookie", &cookie)]).await;
    assert_eq!(
        (v["state"].as_str(), v["position"].as_i64()),
        (Some("queued"), Some(1))
    );
    assert_eq!(w.get(&one, None).await.status(), 401);
    let v = w
        .json("/api/community/forensics/reports", &[("cookie", &cookie)])
        .await;
    assert_eq!(v["requests"], json!({"left_today": 0, "per_day": 1}));
    // The owner's token, from this site: no count, no cookie needed.
    let owner = |origin: &'static str| {
        w.http
            .post(format!("{}{path}", w.url))
            .bearer_auth(OWNER)
            .header("origin", origin)
            .json(&json!({"mint": coins[1].0}))
            .send()
    };
    assert_eq!(
        owner("https://elsewhere.example").await.unwrap().status(),
        403
    );
    let r = owner(ORIGIN).await.unwrap();
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["you"]["left_today"], Value::Null);
    assert_eq!(v["position"], 2);
}
