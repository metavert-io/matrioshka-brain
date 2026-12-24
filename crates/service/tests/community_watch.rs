//! Watchlists with alerts, the Telegram bot and what staked holders ask
//! about most (`community::{watch, telegram}`) end to end over the community
//! router: the edition's mint and a
//! Streamflow pool on `FakeSolana` (so stakes are real reads of fake
//! accounts), chain reads through a scripted reader (real mainnet fixtures
//! where they exist), the model through `FakeAnthropic`, and Telegram's Bot
//! API as a local fake that records every call (never the real one). Needs
//! MB_TEST_DATABASE_URL (each test makes and drops its own database).

use std::collections::HashSet;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use base64::Engine as _;
use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_fakes::anthropic::Reply;
use mb_fakes::{FakeAnthropic, FakeSolana};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::chat::ChatConfig;
use mb_service::community::http::router_with;
use mb_service::community::live::{self, Reader, Script, Source};
use mb_service::community::social::post::{Channels, Telegram};
use mb_service::community::stakes::{ENTRY_DISCRIMINATOR, ENTRY_LEN, POOL_LEN};
use mb_service::community::telegram::{bot, demo, link};
use mb_service::community::watch::{job, popular};
use mb_service::community::{
    Community, Config, Network, STAKE_PROGRAM, TOKEN_2022, Tier, check, parse_exclude,
};
use mb_service::{Service, Status};
use mb_store::community_watch as store;
use mb_store::mind as m;
use mb_store::{NewEvidence, Store};
use serde_json::{Value, json};
use solana_keypair::Keypair;
use solana_signer::Signer;
use sqlx::Connection;

const OWNER: &str = "owner-token-for-watch-tests-0123456789abcdef";
const KEY: &str = "test-anthropic-key";
const ORIGIN: &str = "http://localhost:4361";
const TOKENS: u64 = 1_000_000; // 6 decimals
const TREASURY: &str = "EcnybQ2agVFbkcTebjseKespqrNB1zBTSfZMaohZUzr8";
const WSOL: &str = "So11111111111111111111111111111111111111112";
const TOKEN: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
const TG_TOKEN: &str = "123456:test-telegram-token";
const TG_CHAT: &str = "@matrioshka_brain";
/// The real graduation in tests/fixtures/community/graduation-tx.json.
const GRAD_POOL: &str = "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu";
const GRAD_MINT: &str = "8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD";
/// The real graduate in the coin check's fixtures.
const CHECK_MINT: &str = "9HXPoE3Mdi7NDSoHdC5X7jRLfE3ebzJStbVcunjhqfXk";
const CHECK_POOL: &str = "HRFzZQBdpQEyLSZKKFRTUPeFRWuyU21GvzbUAZMBTPkW";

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
        let name = format!("mb_pwatch_{n:x}");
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

// ---- fixtures ----

fn file(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/community/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn fixture(name: &str) -> Value {
    serde_json::from_str(&file(name)).unwrap()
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
    let f = fixture("streamflow-devnet.json");
    let mut d = b64(f["tier_pool"]["data"].as_str().unwrap());
    assert_eq!(d.len(), POOL_LEN);
    d[10..42].copy_from_slice(&key(mint));
    d[203..211].copy_from_slice(&0u64.to_le_bytes());
    d[228..236].copy_from_slice(&unstake_period.to_le_bytes());
    d
}

fn entry_bytes(pool: &str, authority: &str, amount_raw: u64) -> Vec<u8> {
    let mut d = vec![0u8; ENTRY_LEN];
    d[..8].copy_from_slice(&ENTRY_DISCRIMINATOR);
    d[12..44].copy_from_slice(&key(pool));
    d[44..76].copy_from_slice(&key(authority));
    d[76..108].copy_from_slice(&key(authority));
    d[108..116].copy_from_slice(&amount_raw.to_le_bytes());
    d[116..124].copy_from_slice(&1u64.to_le_bytes());
    d[140..148].copy_from_slice(&1_700_000_000u64.to_le_bytes());
    d
}

/// A token account holding `amount` raw units, as getMultipleAccounts
/// answers one.
fn token_account(amount: u64) -> Value {
    let mut d = vec![0u8; 165];
    d[64..72].copy_from_slice(&amount.to_le_bytes());
    json!({"data": [base64::engine::general_purpose::STANDARD.encode(&d), "base64"],
           "owner": TOKEN, "lamports": 2039280, "executable": false})
}

fn sol(x: f64) -> u64 {
    (x * 1e9) as u64
}

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap()
}

// ---- Telegram's Bot API, faked ----

/// Every call the fake took, the updates it serves, and how it answers.
#[derive(Default)]
struct Tg {
    calls: Mutex<Vec<(String, Value)>>,
    updates: Mutex<Vec<Value>>,
    next: Mutex<i64>,
    blocked: Mutex<HashSet<i64>>,
    /// deleteMessage refuses (a post older than 48 hours).
    too_old: Mutex<bool>,
}

impl Tg {
    fn calls(&self, method: &str) -> Vec<Value> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, _)| k == method)
            .map(|(_, v)| v.clone())
            .collect()
    }

    /// The texts sent to `chat`.
    fn sent_to(&self, chat: i64) -> Vec<String> {
        self.calls("sendMessage")
            .iter()
            .filter(|v| v["chat_id"] == chat)
            .map(|v| v["text"].as_str().unwrap_or("").to_string())
            .collect()
    }

    fn clear(&self) {
        self.calls.lock().unwrap().clear();
    }

    /// Queues a message from a person in `chat` (`private` or a group).
    /// A message in a private chat, or from person 77 in the official group
    /// (TG_CHAT's @name).
    fn say(&self, chat: i64, private: bool, text: &str, date: DateTime<Utc>) {
        if private {
            self.say_in(chat, None, chat, text, date)
        } else {
            self.say_in(chat, Some("matrioshka_brain"), 77, text, date)
        }
    }

    /// A message from person `from` in group `chat` (with its @name), or in
    /// a private chat when `chat` is `from`.
    fn say_in(&self, chat: i64, name: Option<&str>, from: i64, text: &str, date: DateTime<Utc>) {
        let mut u = self.updates.lock().unwrap();
        let id = 1000 + u.len() as i64;
        let private = chat == from;
        u.push(json!({"update_id": id, "message": {
            "message_id": id + 5000, "date": date.timestamp(), "text": text,
            "chat": {"id": chat, "type": if private { "private" } else { "supergroup" }, "username": name},
            "from": {"id": from, "is_bot": false, "username": "holder_one"},
        }}));
    }
}

/// The fake on a local port: `/bot<token>/<method>`.
async fn fake_telegram() -> (Arc<Tg>, String) {
    let tg = Arc::new(Tg::default());
    let app = Router::new()
        .route(
            "/{bot}/{method}",
            post(
                |State(s): State<Arc<Tg>>,
                 Path((bot, method)): Path<(String, String)>,
                 h: HeaderMap,
                 body: axum::body::Bytes| async move {
                    let fail = |code: StatusCode, d: &str| {
                        (
                            code,
                            axum::Json(
                                json!({"ok": false, "error_code": code.as_u16(), "description": d}),
                            ),
                        )
                    };
                    if bot != format!("bot{TG_TOKEN}") {
                        return fail(StatusCode::UNAUTHORIZED, "Unauthorized");
                    }
                    let json_body = h
                        .get("content-type")
                        .and_then(|v| v.to_str().ok())
                        .is_some_and(|c| c.starts_with("application/json"));
                    let v: Value = if json_body {
                        serde_json::from_slice(&body).unwrap_or(Value::Null)
                    } else {
                        json!({"multipart": String::from_utf8_lossy(&body).to_string(),
                               "png": body.windows(4).any(|w| w == b"\x89PNG")})
                    };
                    s.calls.lock().unwrap().push((method.clone(), v.clone()));
                    let ok =
                        |r: Value| (StatusCode::OK, axum::Json(json!({"ok": true, "result": r})));
                    match method.as_str() {
                        "getMe" => ok(json!({"id": 1, "is_bot": true, "username": "m_brainbot"})),
                        "getUpdates" => {
                            let from = v["offset"].as_i64().unwrap_or(0);
                            let list: Vec<Value> = s
                                .updates
                                .lock()
                                .unwrap()
                                .iter()
                                .filter(|u| u["update_id"].as_i64().unwrap_or(0) >= from)
                                .take(v["limit"].as_u64().unwrap_or(100) as usize)
                                .cloned()
                                .collect();
                            ok(Value::Array(list))
                        }
                        "sendMessage" | "sendPhoto" => {
                            let chat = v["chat_id"].as_i64().unwrap_or(0);
                            if s.blocked.lock().unwrap().contains(&chat) {
                                return fail(
                                    StatusCode::FORBIDDEN,
                                    "Forbidden: bot was blocked by the user",
                                );
                            }
                            let mut n = s.next.lock().unwrap();
                            *n += 1;
                            ok(json!({"message_id": 700 + *n}))
                        }
                        "deleteMessage" => {
                            if *s.too_old.lock().unwrap() {
                                return fail(
                                    StatusCode::BAD_REQUEST,
                                    "Bad Request: message can't be deleted",
                                );
                            }
                            ok(json!(true))
                        }
                        _ => ok(json!(true)),
                    }
                },
            ),
        )
        .with_state(tg.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (tg, url)
}

// ---- the world ----

struct World {
    svc: Service,
    c: Arc<Community>,
    fake: FakeSolana,
    ai: FakeAnthropic,
    url: String,
    http: reqwest::Client,
    script: Arc<Script>,
    pool7: String,
    tg: Arc<Tg>,
    telegram: Telegram,
    _db: Db,
    _dir: tempfile::TempDir,
}

/// The edition's mint (1,000,000,000 tokens: 200,000,000 in its pool and
/// 100,000,000 with the treasury) and a 7-day stake pool; Ask on; the live
/// watch's reader scripted; Telegram faked (off until a test turns it on).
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
    let mut svc = Service::new(
        st.clone(),
        cg,
        OWNER,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    let ai = FakeAnthropic::start(KEY);
    svc.chat = ChatConfig::new(Some(KEY), &ai.url);
    if std::env::var("MB_ASK_REAL_MODEL").as_deref() == Ok("1")
        && std::env::var("ANTHROPIC_API_KEY").is_ok()
    {
        svc.chat = ChatConfig::from_env();
    }
    let fake = FakeSolana::start();
    let f = fixture("streamflow-devnet.json");
    let mint = f["mint"]["address"].as_str().unwrap().to_string();
    fake.set_account(&mint, TOKEN_2022, b64(f["mint"]["data"].as_str().unwrap()));
    fake.set_token_supply(&mint, 1_000_000_000 * TOKENS);
    let pool = check::canonical_pool(&mint).unwrap();
    fake.set_token_account(&addr(1, 90), &mint, &pool, 200_000_000 * TOKENS);
    fake.set_token_account(&addr(2, 90), &mint, TREASURY, 100_000_000 * TOKENS);
    let pool7 = addr(7, 1);
    fake.set_account(&pool7, STAKE_PROGRAM, pool_bytes(&mint, 7 * 86_400));
    let c = Arc::new(Community::new(Config {
        mint,
        network: Network::Devnet,
        tiers: vec![Tier {
            days: 7,
            address: pool7.clone(),
            unstake_period_s: 7 * 86_400,
        }],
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
    let script = Arc::new(Script::default());
    c.check.set_reader(Reader::new(
        Source::Script(script.clone()),
        svc.store.pg.clone(),
        30_000,
    ));
    let app = router_with(svc.clone(), Some(c.clone()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let (tg, tg_url) = fake_telegram().await;
    let telegram = Telegram::new(TG_TOKEN, TG_CHAT, &tg_url);
    let w = World {
        svc,
        c,
        fake,
        ai,
        url,
        http: reqwest::Client::new(),
        script,
        pool7,
        tg,
        telegram,
        _db: db,
        _dir: dir,
    };
    w.set("community.ask.mode", json!("on")).await;
    Some(w)
}

impl World {
    fn pg(&self) -> &sqlx::PgPool {
        &self.svc.store.pg
    }

    async fn set(&self, k: &str, v: Value) {
        mb_service::settings::validate(k, &v).unwrap();
        m::set_setting(self.pg(), k, &v, "owner").await.unwrap();
    }

    /// Telegram's channel configured, posting and the bot turned on.
    async fn bot_on(&self) {
        self.c
            .social
            .set_channels(Channels::new(Some(self.telegram.clone()), None));
        self.set("community.social.post", json!(true)).await;
        self.set("community.telegram.bot", json!(true)).await;
    }

    /// A new wallet holding `held` and staking `staked` MATRIOSHKA.
    fn holder(&self, tag: u8, held: u64, staked: u64) -> Keypair {
        let kp = Keypair::new();
        let w = kp.pubkey().to_string();
        if held > 0 {
            self.fake
                .set_token_account(&addr(tag, 91), &self.c.cfg.mint, &w, held * TOKENS);
        }
        if staked > 0 {
            self.fake.set_account(
                &addr(tag, 77),
                STAKE_PROGRAM,
                entry_bytes(&self.pool7, &w, staked * TOKENS),
            );
        }
        self.c.forget_cache();
        kp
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

    async fn get(&self, path: &str, cookie: Option<&str>) -> reqwest::Response {
        let mut r = self.http.get(format!("{}{path}", self.url));
        if let Some(c) = cookie {
            r = r.header("cookie", c);
        }
        r.send().await.unwrap()
    }

    async fn json(&self, path: &str, cookie: Option<&str>) -> Value {
        let r = self.get(path, cookie).await;
        assert_eq!(r.status(), 200, "{path}");
        r.json().await.unwrap()
    }

    async fn login(&self, kp: &Keypair) -> String {
        let wallet = kp.pubkey().to_string();
        let v = self
            .json(&format!("/api/community/nonce?wallet={wallet}"), None)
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

    async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
            .fetch_one(self.pg())
            .await
            .unwrap()
    }

    /// A graduate the brain recorded: its pool, mint, symbol and vaults.
    async fn graduate(
        &self,
        pool: &str,
        mint: &str,
        symbol: &str,
        base_vault: &str,
        quote_vault: &str,
    ) {
        sqlx::query(
            "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, symbol, name, decimals,
                base_raw, quote_raw, base_vault, quote_vault, lp_mint, mint_facts)
             VALUES ($1, $2, $3, 1, $4, $5, $5, 6, 206900000000000, 85000000000, $6, $7, 'lp',
                     '{\"token_program\": \"TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb\", \"supply\": \"1000000000000000\"}')",
        )
        .bind(pool)
        .bind(mint)
        .bind(format!("sig-{pool}"))
        .bind(self.c.now() - Span::hours(1))
        .bind(symbol)
        .bind(base_vault)
        .bind(quote_vault)
        .execute(self.pg())
        .await
        .unwrap();
    }

    /// One pass of the watch's job at `at`.
    async fn pass(&self, at: DateTime<Utc>) -> job::Report {
        self.c.set_now(Some(at));
        job::pass(&self.svc, &self.c, at).await.unwrap()
    }

    /// One poll of the bot (its messages handled before it returns).
    async fn poll(&self) -> usize {
        let ch = self.c.social.channels();
        bot::poll(&self.svc, &self.c, &self.telegram, ch.http(), 0, false)
            .await
            .unwrap()
    }

    async fn inbox(&self, wallet: &str) -> Vec<store::WatchAlert> {
        store::inbox(self.pg(), wallet, 100, None).await.unwrap()
    }
}

// ---- item 4: watchlists ----

#[tokio::test]
async fn staked_holders_keep_a_watchlist_of_coins_the_brain_follows() {
    let Some(w) = world().await else { return };
    assert_eq!(w.get("/api/community/watch", None).await.status(), 401);
    let staker = w.holder(10, 0, 200_000);
    let holder = w.holder(11, 5_000_000, 0);
    let small = w.holder(12, 0, 50_000);
    let (pool, mint) = (addr(30, 1), addr(31, 1));
    w.graduate(&pool, &mint, "ROCK", &addr(32, 1), &addr(33, 1))
        .await;
    // A PumpSwap pool the brain knows (not a graduate) counts too.
    let (pool2, mint2) = (addr(40, 1), addr(41, 1));
    sqlx::query(
        "INSERT INTO pools (address, dex, base_mint, quote_mint, tier, base_vault, quote_vault, reserve_usd)
         VALUES ($1, 'pumpswap', $2, $3, 'cold', 'bv2', 'qv2', 5000)",
    )
    .bind(&pool2)
    .bind(&mint2)
    .bind(WSOL)
    .execute(w.pg())
    .await
    .unwrap();
    sqlx::query("INSERT INTO tokens (mint, symbol) VALUES ($1, 'PEBL')")
        .bind(&mint2)
        .execute(w.pg())
        .await
        .unwrap();

    let ck = w.login(&staker).await;
    let v = w.json("/api/community/watch", Some(&ck)).await;
    assert_eq!(v["format"], "mb-watch/1");
    assert_eq!(v["standing"]["eligible"], true, "{v}");
    assert_eq!(v["standing"]["staked"], 200_000.0);
    assert_eq!(v["coins"], json!([]));
    assert_eq!(v["max_coins"], 20);
    assert_eq!(v["today"]["cap"], 50);
    assert_eq!(v["telegram"]["linked"], Value::Null);

    // By mint, again (nothing new), and by its pool (the same coin).
    let r = w
        .post("/api/community/watch/add", Some(&ck), json!({"coin": mint}))
        .await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(
        (v["added"].clone(), v["coin"]["name"].clone()),
        (json!(true), json!("$ROCK"))
    );
    for c in [&mint, &pool] {
        let v: Value = w
            .post("/api/community/watch/add", Some(&ck), json!({"coin": c}))
            .await
            .json()
            .await
            .unwrap();
        assert_eq!(v["added"], false, "{c}");
    }
    let v: Value = w
        .post(
            "/api/community/watch/add",
            Some(&ck),
            json!({"coin": pool2}),
        )
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(v["coin"]["name"], "$PEBL");
    assert_eq!(v["coin"]["mint"], json!(mint2));

    // What it can't take: an unknown coin, not an address, MATRIOSHKA.
    for (coin, code, status) in [
        (addr(99, 1), "unknown_coin", 400),
        ("not-a-coin".to_string(), "bad_coin", 400),
        (w.c.cfg.mint.clone(), "own_coin", 403),
    ] {
        let r = w
            .post("/api/community/watch/add", Some(&ck), json!({"coin": coin}))
            .await;
        assert_eq!(r.status().as_u16(), status, "{coin}");
        let v: Value = r.json().await.unwrap();
        assert_eq!(v["code"], code);
    }
    // Full at the setting.
    w.set("community.watch.max_coins", json!(2)).await;
    let (pool3, mint3) = (addr(50, 1), addr(51, 1));
    w.graduate(&pool3, &mint3, "SAND", &addr(52, 1), &addr(53, 1))
        .await;
    let r = w
        .post(
            "/api/community/watch/add",
            Some(&ck),
            json!({"coin": mint3}),
        )
        .await;
    assert_eq!(r.status(), 409);
    assert!(
        r.json::<Value>().await.unwrap()["error"]
            .as_str()
            .unwrap()
            .contains("2 coins")
    );

    // The list shows what the pool kept at the latest look.
    sqlx::query(
        "INSERT INTO community_looks (pool, stage, at, facts) VALUES ($1, '1h', $2, '{\"sol\": 42.5}')",
    )
    .bind(&pool)
    .bind(t0())
    .execute(w.pg())
    .await
    .unwrap();
    let v = w.json("/api/community/watch", Some(&ck)).await;
    let coins = v["coins"].as_array().unwrap();
    assert_eq!(coins.len(), 2);
    assert_eq!(coins[0]["latest"]["kept_pct"], 50.0);
    assert_eq!(coins[0]["latest"]["stage"], "1h");
    assert_eq!(coins[0]["links"]["check"], format!("#/check/{mint}"));

    // Removed by its pool.
    let v: Value = w
        .post(
            "/api/community/watch/remove",
            Some(&ck),
            json!({"coin": pool}),
        )
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        (v["removed"].clone(), v["mint"].clone()),
        (json!(true), json!(mint))
    );
    assert_eq!(
        w.json("/api/community/watch", Some(&ck)).await["coins"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Only staked wallets: holding isn't staking; too small a stake isn't.
    for kp in [&holder, &small] {
        let ck = w.login(kp).await;
        let v = w.json("/api/community/watch", Some(&ck)).await;
        assert_eq!(v["standing"]["eligible"], false);
        assert!(
            v["standing"]["why"]
                .as_str()
                .unwrap()
                .contains("100,000 MATRIOSHKA staked")
        );
        let r = w
            .post("/api/community/watch/add", Some(&ck), json!({"coin": mint}))
            .await;
        assert_eq!(r.status(), 403);
        assert_eq!(r.json::<Value>().await.unwrap()["code"], "not_eligible");
    }
    // A cookie POST from another site is refused.
    let r = w
        .http
        .post(format!("{}/api/community/watch/add", w.url))
        .header("origin", "https://evil.example")
        .header("content-type", "application/json")
        .header("cookie", &ck)
        .body(json!({"coin": mint}).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
}

/// A watchlist row written directly (a wallet the routes would refuse).
async fn watch_row(w: &World, wallet: &str, mint: &str, pool: &str, symbol: &str) {
    sqlx::query(
        "INSERT INTO community_watchlist (wallet, mint, pool, symbol, added_at) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(wallet)
    .bind(mint)
    .bind(pool)
    .bind(symbol)
    .bind(t0())
    .execute(w.pg())
    .await
    .unwrap();
}

async fn site_alert(
    w: &World,
    pool: &str,
    at: DateTime<Utc>,
    from: f64,
    to: f64,
    window: i32,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO community_alerts (pool, day, at, from_sol, to_sol, lost_pct, window_s, words)
         VALUES ($1, $2, $3, $4, $5, 99.0, $6, 'w') RETURNING id",
    )
    .bind(pool)
    .bind(at.date_naive())
    .bind(at)
    .bind(from)
    .bind(to)
    .bind(window)
    .fetch_one(w.pg())
    .await
    .unwrap()
}

#[allow(clippy::too_many_arguments)]
async fn site_move(
    w: &World,
    pool: &str,
    kind: &str,
    at: DateTime<Utc>,
    before: f64,
    after: f64,
    window: i32,
) {
    sqlx::query(
        "INSERT INTO community_moves (pool, kind, at, sol, share, before_sol, after_sol, window_s)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(pool)
    .bind(kind)
    .bind(at)
    .bind((before - after).abs())
    .bind((before - after).abs() / before)
    .bind(before)
    .bind(after)
    .bind(window)
    .execute(w.pg())
    .await
    .unwrap();
}

#[tokio::test]
async fn the_brain_cam_s_drains_and_pulls_reach_watchers_within_their_caps() {
    let Some(w) = world().await else { return };
    // The watch's own reads off: only what the Brain Cam saw.
    w.set("community.watch.reads_per_day", json!(0)).await;
    let (pool, mint) = (addr(30, 1), addr(31, 1));
    w.graduate(&pool, &mint, "ROCK", &addr(32, 1), &addr(33, 1))
        .await;
    let a = w.holder(10, 0, 200_000).pubkey().to_string();
    let b = w.holder(11, 0, 300_000).pubkey().to_string();
    let unstaked = w.holder(12, 9_000_000, 0).pubkey().to_string();
    for x in [&a, &b, &unstaked] {
        watch_row(&w, x, &mint, &pool, "ROCK").await;
    }
    // A fresh watch starts from now: what came before isn't news.
    site_alert(&w, &pool, t0() - Span::days(1), 900.0, 1.0, 60).await;
    let r = w.pass(t0()).await;
    assert_eq!(r.notified, 0);
    assert!(w.inbox(&a).await.is_empty());

    // The pool empties: a live alert and, in the same read, a drop and an
    // outflow; then a pull of a third of its SOL; a small outflow.
    let at = t0() + Span::minutes(1);
    site_alert(&w, &pool, at, 5066.0, 0.4, 240).await;
    site_move(&w, &pool, "drop", at, 5066.0, 0.4, 240).await;
    site_move(&w, &pool, "outflow", at, 5066.0, 0.4, 15).await;
    let r = w.pass(t0() + Span::minutes(2)).await;
    assert_eq!(r.site_alerts, 1);
    for x in [&a, &b] {
        let inbox = w.inbox(x).await;
        assert_eq!(inbox.len(), 1, "one event, one alert: {inbox:?}");
        assert_eq!(inbox[0].kind, "drain");
        assert_eq!(
            inbox[0].words,
            "$ROCK's pool lost 99% of its SOL in 4 minutes: 5,066 → 0.4 SOL"
        );
    }
    // Not staked: nothing.
    assert!(w.inbox(&unstaked).await.is_empty());

    let at = t0() + Span::minutes(40);
    site_move(&w, &pool, "outflow", at, 90.0, 60.0, 15).await;
    site_move(&w, &pool, "outflow", at + Span::minutes(3), 60.0, 57.0, 15).await;
    w.pass(at + Span::minutes(4)).await;
    let inbox = w.inbox(&a).await;
    assert_eq!(inbox.len(), 2);
    assert_eq!(inbox[0].kind, "pulled");
    assert_eq!(
        inbox[0].words,
        "30 SOL left $ROCK's pool in 15 seconds (33% of its SOL): 90 → 60 SOL"
    );
    // Nothing new: nothing more.
    w.pass(at + Span::minutes(5)).await;
    assert_eq!(w.inbox(&a).await.len(), 2);

    // The inbox, its unread count and marking it read.
    let ck = w.login(&Keypair::new()).await;
    assert_eq!(
        w.json("/api/community/watch/inbox", Some(&ck)).await["alerts"],
        json!([])
    );
    let (unread, latest) = store::unread(w.pg(), &a).await.unwrap();
    assert_eq!(unread, 2);
    store::mark_read(w.pg(), &a, latest.unwrap(), t0())
        .await
        .unwrap();
    assert_eq!(store::unread(w.pg(), &a).await.unwrap().0, 0);

    // The day's cap: past it, alerts are counted as left out.
    w.set("community.watch.alerts_per_day", json!(2)).await;
    let at = t0() + Span::minutes(90);
    site_move(&w, &pool, "outflow", at, 57.0, 30.0, 15).await;
    w.pass(at + Span::minutes(1)).await;
    assert_eq!(w.inbox(&a).await.len(), 2);
    assert_eq!(
        store::day_counts(w.pg(), &a, t0().date_naive())
            .await
            .unwrap(),
        (2, 1)
    );
}

#[tokio::test]
async fn the_inbox_is_the_wallet_s_own_over_the_routes() {
    let Some(w) = world().await else { return };
    w.set("community.watch.reads_per_day", json!(0)).await;
    let (pool, mint) = (addr(30, 1), addr(31, 1));
    w.graduate(&pool, &mint, "ROCK", &addr(32, 1), &addr(33, 1))
        .await;
    let kp = w.holder(10, 0, 200_000);
    let other = w.holder(11, 0, 200_000);
    let ck = w.login(&kp).await;
    let ck2 = w.login(&other).await;
    let r = w
        .post("/api/community/watch/add", Some(&ck), json!({"coin": mint}))
        .await;
    assert_eq!(r.status(), 200);
    w.pass(t0()).await;
    site_alert(&w, &pool, t0() + Span::minutes(1), 120.0, 3.0, 45).await;
    w.pass(t0() + Span::minutes(2)).await;
    let v = w.json("/api/community/watch/inbox", Some(&ck)).await;
    let alerts = v["alerts"].as_array().unwrap();
    assert_eq!(alerts.len(), 1);
    assert_eq!(v["unread"], 1);
    assert_eq!(alerts[0]["kind"], "drain");
    assert_eq!(alerts[0]["symbol"], "ROCK");
    assert_eq!(alerts[0]["read"], false);
    assert_eq!(alerts[0]["links"]["check"], format!("#/check/{mint}"));
    assert_eq!(v["today"], json!({"alerts": 1, "dropped": 0, "cap": 50}));
    // Another wallet sees none of it, and can't mark it read.
    assert_eq!(
        w.json("/api/community/watch/inbox", Some(&ck2)).await["alerts"],
        json!([])
    );
    let id = alerts[0]["id"].as_i64().unwrap();
    let r = w
        .post("/api/community/watch/read", Some(&ck2), json!({"upto": id}))
        .await;
    assert_eq!(r.json::<Value>().await.unwrap()["read"], 0);
    let r = w
        .post("/api/community/watch/read", Some(&ck), json!({"upto": id}))
        .await;
    assert_eq!(r.json::<Value>().await.unwrap()["read"], 1);
    let v = w.json("/api/community/watch", Some(&ck)).await;
    assert_eq!(v["unread"], 0);
    assert_eq!(v["latest"], id);
    assert_eq!(
        w.get("/api/community/watch/inbox", None).await.status(),
        401
    );
}

#[tokio::test]
async fn the_watch_reads_pools_the_brain_cam_doesn_t_within_its_caps() {
    let Some(w) = world().await else { return };
    let (pool, mint, qv) = (addr(30, 1), addr(31, 1), addr(33, 1));
    w.graduate(&pool, &mint, "ROCK", &addr(32, 1), &qv).await;
    // A hot pool the Brain Cam reads already is never read again here.
    let (hot, hot_mint, hot_qv) = (addr(60, 1), addr(61, 1), addr(63, 1));
    w.graduate(&hot, &hot_mint, "HOT", &addr(62, 1), &hot_qv)
        .await;
    sqlx::query(
        "INSERT INTO pools (address, dex, base_mint, quote_mint, tier, base_vault, quote_vault)
         VALUES ($1, 'pumpswap', $2, $3, 'hot', 'b', $4)",
    )
    .bind(&hot)
    .bind(&hot_mint)
    .bind(WSOL)
    .bind(&hot_qv)
    .execute(w.pg())
    .await
    .unwrap();
    let a = w.holder(10, 0, 200_000).pubkey().to_string();
    watch_row(&w, &a, &mint, &pool, "ROCK").await;
    watch_row(&w, &a, &hot_mint, &hot, "HOT").await;
    // No holders worth sampling.
    w.script.answer(
        "getTokenLargestAccounts",
        "",
        json!({"context": {"slot": 1}, "value": []}),
    );
    let vault_key = json!([qv]).to_string();
    let read = |s: f64| {
        w.script.answer(
            "getMultipleAccounts",
            &vault_key,
            json!({"context": {"slot": 5}, "value": [token_account(sol(s))]}),
        )
    };
    read(100.0);
    let r = w.pass(t0()).await;
    assert_eq!(r.vault_calls, 1);
    assert_eq!(r.lists, 2);
    assert_eq!(
        w.script.calls("getMultipleAccounts"),
        vec![json!([[qv], {"encoding": "base64", "commitment": "confirmed"}])]
    );
    // Not due again until every_s has passed.
    let r = w.pass(t0() + Span::seconds(30)).await;
    assert_eq!(r.vault_calls, 0);
    // 22% out in a minute: pulled.
    read(78.0);
    w.pass(t0() + Span::seconds(60)).await;
    let inbox = w.inbox(&a).await;
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0].kind, "pulled");
    assert_eq!(
        inbox[0].words,
        "22 SOL left $ROCK's pool in 60 seconds (22% of its SOL): 100 → 78 SOL"
    );
    // Then half of it within minutes: a drain (and no second pull for the
    // same read).
    read(50.0);
    w.pass(t0() + Span::seconds(180)).await;
    let inbox = w.inbox(&a).await;
    assert_eq!(inbox.len(), 2);
    assert_eq!(inbox[0].kind, "drain");
    assert_eq!(
        inbox[0].words,
        "$ROCK's pool lost 50% of its SOL in 3 minutes: 100 → 50 SOL"
    );
    // Every call counted in the watch's own day and the chain's.
    let day = t0().date_naive();
    let used = store::reads_used(w.pg(), day).await.unwrap();
    assert_eq!(used, 2 + 3);
    assert!(mb_store::community::chain_spent(w.pg(), day).await.unwrap() >= used);
    // At the cap no call is made.
    w.set("community.watch.reads_per_day", json!(used)).await;
    let before = w.script.calls("getMultipleAccounts").len();
    let r = w.pass(t0() + Span::seconds(300)).await;
    assert!(r.capped);
    assert_eq!(w.script.calls("getMultipleAccounts").len(), before);
}

#[tokio::test]
async fn creator_largest_holders_and_split_copies_selling_are_sampled() {
    let Some(w) = world().await else { return };
    // The real graduation's stored transaction names the coin's creator.
    let tx = file("graduation-tx.json");
    let hash = w
        .svc
        .store
        .evidence
        .put(NewEvidence {
            source: "solana_rpc",
            endpoint: "getTransaction",
            params: json!({}),
            status: 200,
            fetched_at: t0(),
            latency_ms: None,
            items: 1,
            bytes: tx.as_bytes(),
        })
        .await
        .unwrap();
    let (base_vault, quote_vault) = (addr(32, 1), addr(33, 1));
    w.graduate(GRAD_POOL, GRAD_MINT, "TTK", &base_vault, &quote_vault)
        .await;
    sqlx::query("UPDATE community_graduations SET evidence = $2 WHERE pool = $1")
        .bind(GRAD_POOL)
        .bind(hash.to_vec())
        .execute(w.pg())
        .await
        .unwrap();
    // The brain's look saw a split of about 2,000 copies.
    sqlx::query(
        "INSERT INTO community_looks (pool, stage, at, facts) VALUES ($1, '15m', $2, '{\"split_accounts\": 2000, \"split_pct\": 99.7}')",
    )
    .bind(GRAD_POOL)
    .bind(t0() - Span::minutes(30))
    .execute(w.pg())
    .await
    .unwrap();
    let creator = live::graduation_in(&fixture("graduation-tx.json")["result"])
        .unwrap()
        .coin_creator;
    let creator_ata = live::ata(&creator, TOKEN_2022, GRAD_MINT).unwrap();
    let a = w.holder(10, 0, 200_000).pubkey().to_string();
    watch_row(&w, &a, GRAD_MINT, GRAD_POOL, "TTK").await;
    w.set("community.watch.reads_per_day", json!(100)).await;
    // The pool's SOL holds steady (no drains here).
    w.script.answer(
        "getMultipleAccounts",
        &json!([quote_vault]).to_string(),
        json!({"context": {"slot": 5}, "value": [token_account(sol(85.0))]}),
    );
    let whale = addr(70, 1);
    let copies: Vec<String> = (0..12).map(|i| addr(71 + i, 1)).collect();
    let mut list = vec![
        json!({"address": base_vault, "amount": (500_000_000 * TOKENS).to_string(), "decimals": 6}),
        json!({"address": whale, "amount": (90_000_000 * TOKENS).to_string(), "decimals": 6}),
        json!({"address": creator_ata, "amount": (50_000_000 * TOKENS).to_string(), "decimals": 6}),
    ];
    for c in &copies {
        list.push(
            json!({"address": c, "amount": (20_000_000 * TOKENS).to_string(), "decimals": 6}),
        );
    }
    w.script.answer(
        "getTokenLargestAccounts",
        GRAD_MINT,
        json!({"context": {"slot": 5}, "value": list}),
    );
    let r = w.pass(t0()).await;
    assert_eq!(r.lists, 1);
    let s = store::samples(w.pg(), &[GRAD_POOL.to_string()])
        .await
        .unwrap();
    let accts = job::accts_of(&s[0].accounts);
    assert!(!accts.iter().any(|x| x.address == base_vault));
    let cr = accts.iter().find(|x| x.address == creator_ata).unwrap();
    assert!(cr.roles.contains(&"creator".to_string()));
    assert_eq!(
        accts
            .iter()
            .filter(|x| x.roles.contains(&"split".to_string()))
            .count(),
        12
    );
    assert_eq!(s[0].split_accounts, Some(2000));
    // Ten minutes on: the creator sold 40M (4% of the supply), the whale
    // 30M, eight copies emptied.
    let keys: Vec<String> = accts.iter().map(|x| x.address.clone()).collect();
    let now_amount = |a: &str| -> Option<u64> {
        if a == creator_ata {
            Some(10_000_000 * TOKENS)
        } else if a == whale {
            Some(60_000_000 * TOKENS)
        } else if copies[..8].contains(&a.to_string()) {
            None
        } else {
            Some(20_000_000 * TOKENS)
        }
    };
    let value: Vec<Value> = keys
        .iter()
        .map(|k| now_amount(k).map_or(Value::Null, token_account))
        .collect();
    w.script.answer(
        "getMultipleAccounts",
        &json!(keys).to_string(),
        json!({"context": {"slot": 6}, "value": value}),
    );
    let r = w.pass(t0() + Span::seconds(601)).await;
    assert_eq!(r.sample_calls, 1);
    let mut inbox = w.inbox(&a).await;
    inbox.sort_by(|x, y| x.kind.cmp(&y.kind));
    let kinds: Vec<&str> = inbox.iter().map(|x| x.kind.as_str()).collect();
    assert_eq!(kinds, vec!["creator", "holders", "split"]);
    assert_eq!(
        inbox[0].words,
        "$TTK's creator wallet holds 80% fewer tokens than 10 minutes ago: 50M → 10M (4% of the supply), sold or sent elsewhere"
    );
    assert_eq!(
        inbox[1].words,
        "One of $TTK's 10 largest holders holds fewer tokens than 10 minutes ago: 3% of the supply moved out, sold or sent elsewhere"
    );
    assert_eq!(
        inbox[2].words,
        "$TTK's split supply is moving: the 12 same-size wallets the brain samples (of about 2,000) hold 66% fewer tokens than 10 minutes ago"
    );
    // The next sample compares with these amounts: nothing new.
    let r = w.pass(t0() + Span::seconds(1300)).await;
    assert_eq!(r.sample_calls, 1);
    assert_eq!(w.inbox(&a).await.len(), 3);
}

/// When the list of largest holders is read again, a holder that left it
/// (sold out) is read too and compared (review REV-F6); the watch's reads
/// stay out of the public list of evidence (threat model TM-66).
#[tokio::test]
async fn a_holder_who_sold_out_of_the_list_is_still_compared() {
    let Some(w) = world().await else { return };
    let (base_vault, quote_vault) = (addr(32, 2), addr(33, 2));
    w.graduate(GRAD_POOL, GRAD_MINT, "TTK", &base_vault, &quote_vault)
        .await;
    let a = w.holder(11, 0, 200_000).pubkey().to_string();
    watch_row(&w, &a, GRAD_MINT, GRAD_POOL, "TTK").await;
    w.set("community.watch.reads_per_day", json!(100)).await;
    w.script.answer(
        "getMultipleAccounts",
        &json!([quote_vault]).to_string(),
        json!({"context": {"slot": 5}, "value": [token_account(sol(85.0))]}),
    );
    let (whale, other, newcomer) = (addr(90, 1), addr(91, 1), addr(92, 1));
    let row =
        |k: &str, n: u64| json!({"address": k, "amount": (n * TOKENS).to_string(), "decimals": 6});
    w.script.answer(
        "getTokenLargestAccounts",
        GRAD_MINT,
        json!({"context": {"slot": 5}, "value": [row(&base_vault, 500_000_000), row(&whale, 90_000_000), row(&other, 50_000_000)]}),
    );
    assert_eq!(w.pass(t0()).await.lists, 1);
    // Six hours on, the list is read again: the whale is no longer in it.
    w.script.answer(
        "getTokenLargestAccounts",
        GRAD_MINT,
        json!({"context": {"slot": 7}, "value": [row(&base_vault, 500_000_000), row(&other, 50_000_000), row(&newcomer, 40_000_000)]}),
    );
    w.script.answer(
        "getMultipleAccounts",
        &json!([whale]).to_string(),
        json!({"context": {"slot": 7}, "value": [null]}),
    );
    let r = w.pass(t0() + Span::hours(6) + Span::seconds(1)).await;
    assert_eq!(r.lists, 1);
    let inbox = w.inbox(&a).await;
    assert_eq!(
        inbox.iter().map(|x| x.kind.as_str()).collect::<Vec<_>>(),
        vec!["holders"],
        "the whale's sale is seen"
    );
    let public = w.svc.store.evidence.recent(200).await.unwrap();
    assert!(
        !public
            .iter()
            .any(|e| e.endpoint == "getTokenLargestAccounts" || e.endpoint == "getMultipleAccounts"),
        "the watch's reads aren't in the public list"
    );
}

#[test]
fn the_real_split_supply_s_copies_are_sampled() {
    // USQR's pool 51BDEh… at 15 minutes: 19 accounts of exactly
    // 498,261.136834 tokens beside the pool's vault.
    let h = fixture("viral-51BDEh-15m-holders.json")["result"]["value"].clone();
    let what = fixture("viral-51BDEh-15m-vaults.json")["what"]
        .as_str()
        .unwrap()
        .to_string();
    let vault = what
        .split("[[\"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .unwrap()
        .to_string();
    let a = job::accounts_from_list(&h, &vault, None);
    assert!(!a.iter().any(|x| x.address == vault));
    assert_eq!(
        a.iter()
            .filter(|x| x.roles.contains(&"split".to_string()))
            .count(),
        19
    );
    assert_eq!(
        a.iter()
            .filter(|x| x.roles.contains(&"top".to_string()))
            .count(),
        10
    );
    // 3cEeny…'s top holder simply holds 79.9%: no copies.
    let h = fixture("viral-3cEeny-15m-holders.json")["result"]["value"].clone();
    assert!(
        job::accounts_from_list(&h, "", None)
            .iter()
            .all(|x| !x.roles.contains(&"split".to_string()))
    );
}

// ---- item 6: the Telegram bot ----

#[tokio::test]
async fn a_holder_links_telegram_from_the_site_and_uses_the_bot() {
    let Some(w) = world().await else { return };
    let kp = w.holder(10, 0, 200_000);
    let wallet = kp.pubkey().to_string();
    let ck = w.login(&kp).await;
    // Off until posting, the bot's switch and its key are all there.
    let v = w.json("/api/community/telegram", None).await;
    assert_eq!(v["bot"]["on"], false);
    assert_eq!(v["signed_in"], false);
    let r = w
        .post("/api/community/telegram/code", Some(&ck), json!({}))
        .await;
    assert_eq!(r.status(), 503);
    assert_eq!(r.json::<Value>().await.unwrap()["code"], "bot_off");
    w.set("community.social.post", json!(true)).await;
    w.set("community.telegram.bot", json!(true)).await;
    assert_eq!(
        w.json("/api/community/telegram", None).await["bot"]["on"],
        false
    );
    w.bot_on().await;
    // Many commands from one chat here (the rate has its own test).
    w.set("community.telegram.chat_per_min", json!(60)).await;
    // The first poll learns the bot's name.
    assert_eq!(w.poll().await, 0);
    let v = w.json("/api/community/telegram", Some(&ck)).await;
    assert_eq!(v["bot"]["on"], true);
    assert_eq!(v["bot"]["link"], "https://t.me/m_brainbot");
    assert_eq!(v["linked"], Value::Null);

    // A code on the site, kept only as a keyed hash.
    let r = w
        .post("/api/community/telegram/code", Some(&ck), json!({}))
        .await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    let shown = v["code"].as_str().unwrap().to_string();
    let raw = shown.replace('-', "");
    assert_eq!(v["command"], format!("/link {raw}"));
    assert_eq!(
        v["deep_link"],
        format!("https://t.me/m_brainbot?start={raw}")
    );
    assert_eq!(
        w.count(&format!(
            "SELECT count(*) FROM community_telegram_codes WHERE hash = '{raw}'::bytea OR encode(hash, 'escape') LIKE '%{raw}%'"
        ))
        .await,
        0
    );
    // A wrong code, then the right one through the bot's own link.
    let chat = 555;
    w.tg.say(chat, true, "/link WRNG-CODE", t0());
    w.tg.say(chat, true, &format!("/start {raw}"), t0());
    assert_eq!(w.poll().await, 2);
    let said = w.tg.sent_to(chat);
    assert!(said[0].starts_with("That code isn't valid"), "{said:?}");
    assert!(said[1].starts_with("Linked to the wallet "), "{said:?}");
    assert!(said[1].contains(&format!("{}…", &wallet[..4])));
    assert!(!said[1].contains(&wallet), "the whole wallet is never sent");
    // Replies answer the message they're about, with no link previews.
    let sent = w.tg.calls("sendMessage");
    assert_eq!(sent[1]["reply_parameters"]["message_id"], 6001);
    assert_eq!(sent[1]["link_preview_options"]["is_disabled"], true);
    let v = w.json("/api/community/telegram", Some(&ck)).await;
    // Linked by its chat id; the @username isn't kept (TM-59).
    assert_eq!(v["linked"]["username"], Value::Null);
    let names: Vec<Option<String>> =
        sqlx::query_scalar("SELECT username FROM community_telegram_links")
            .fetch_all(w.pg())
            .await
            .unwrap();
    assert!(names.iter().all(Option::is_none));
    // Used once only; and a code expires after ten minutes.
    w.tg.say(556, true, &format!("/link {shown}"), t0());
    w.poll().await;
    assert!(w.tg.sent_to(556)[0].starts_with("That code isn't valid"));
    let v: Value = w
        .post("/api/community/telegram/code", Some(&ck), json!({}))
        .await
        .json()
        .await
        .unwrap();
    let late = v["code"].as_str().unwrap().to_string();
    w.c.set_now(Some(t0() + Span::minutes(11)));
    w.tg.say(
        557,
        true,
        &format!("/link {late}"),
        t0() + Span::minutes(11),
    );
    w.poll().await;
    assert!(w.tg.sent_to(557)[0].starts_with("That code isn't valid"));
    w.c.set_now(Some(t0()));

    // The watchlist from the chat.
    let (pool, mint) = (addr(30, 1), addr(31, 1));
    w.graduate(&pool, &mint, "ROCK", &addr(32, 1), &addr(33, 1))
        .await;
    w.tg.clear();
    for t in [
        format!("/watch {mint}"),
        "/watches".to_string(),
        "/unwatch 1".to_string(),
        "/watches".to_string(),
    ] {
        w.tg.say(chat, true, &t, t0());
    }
    w.poll().await;
    let said = w.tg.sent_to(chat);
    assert!(
        said[0].starts_with("Watching $ROCK (1 on your watchlist)"),
        "{said:?}"
    );
    assert!(said[1].starts_with("Your watchlist:\n1. $ROCK"), "{said:?}");
    assert_eq!(said[2], "Stopped watching $ROCK.");
    assert!(said[3].starts_with("Your watchlist is empty."));

    // In the group: only /check and /help; others point to a private chat;
    // commands for other bots are left alone; nothing else is read.
    w.set("community.telegram.group_per_min", json!(20)).await;
    let group = -1001234;
    w.tg.clear();
    w.tg.say(group, false, &format!("/watch@m_brainbot {mint}"), t0());
    w.tg.say(group, false, "/check@OtherBot abc", t0());
    // Unnamed commands other bots may also answer to are left alone.
    w.tg.say(group, false, &format!("/watch {mint}"), t0());
    w.tg.say(group, false, "/start", t0());
    w.tg.say(group, false, "/help@m_brainbot", t0());
    w.tg.say(group, false, "/check@m_brainbot not-an-address", t0());
    // A code never links a group.
    let v: Value = w
        .post("/api/community/telegram/code", Some(&ck), json!({}))
        .await
        .json()
        .await
        .unwrap();
    let group_code = v["command"].as_str().unwrap().replace("/link ", "");
    w.tg.say(
        group,
        false,
        &format!("/start@m_brainbot {group_code}"),
        t0(),
    );
    w.tg.say(
        group,
        false,
        &format!("/link@m_brainbot {group_code}"),
        t0(),
    );
    w.tg.say(group, false, "gm everyone", t0());
    w.poll().await;
    let said = w.tg.sent_to(group);
    assert_eq!(said.len(), 5, "{said:?}");
    assert_eq!(
        said[0],
        "That one works in a private chat with me: https://t.me/m_brainbot"
    );
    assert!(said[1].contains("/check <mint>") && !said[1].contains("/watch"));
    assert!(said[2].starts_with("That doesn't look like a Solana address"));
    assert!(
        said[3].contains("/check <mint>"),
        "/start in a group is help: {said:?}"
    );
    assert!(said[4].starts_with("That one works in a private chat"));
    assert!(store::link_of_chat(w.pg(), group).await.unwrap().is_none());

    // An unlinked chat; plain words; a message from long ago (the bot was off).
    w.tg.clear();
    w.tg.say(600, true, &format!("/watch {mint}"), t0());
    w.tg.say(600, true, "hello?", t0());
    w.tg.say(600, true, "/help", t0() - Span::minutes(20));
    w.poll().await;
    let said = w.tg.sent_to(600);
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].starts_with("Link your wallet first"));
    assert_eq!(said[1], "Send /help to see what I can do.");

    // Unlinking from the chat, then from the site.
    w.tg.say(chat, true, "/unlink", t0());
    w.poll().await;
    assert!(w.tg.sent_to(chat).last().unwrap().starts_with("Unlinked."));
    let v: Value = w
        .post("/api/community/telegram/unlink", Some(&ck), json!({}))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(v["unlinked"], false);
    // The offset moved past every update: nothing is handled twice.
    let n = w.tg.calls("sendMessage").len();
    assert_eq!(w.poll().await, 0);
    assert_eq!(w.tg.calls("sendMessage").len(), n);
}

#[tokio::test]
async fn each_chat_gets_a_few_commands_a_minute() {
    let Some(w) = world().await else { return };
    w.bot_on().await;
    w.set("community.telegram.chat_per_min", json!(2)).await;
    for _ in 0..5 {
        w.tg.say(700, true, "/help", t0());
    }
    w.tg.say(701, true, "/help", t0());
    w.poll().await;
    let said = w.tg.sent_to(700);
    assert_eq!(said.len(), 3, "two answers and one notice: {said:?}");
    assert!(said[2].starts_with("That's a lot of commands"));
    assert_eq!(w.tg.sent_to(701).len(), 1);
}

/// The coin check's real graduate (tests/fixtures/community/check-*.json).
fn script_check(w: &World) {
    let s = &w.script;
    let result = |n: &str| fixture(n)["result"].clone();
    s.answer(
        "getAccountInfo",
        CHECK_MINT,
        result("check-graduate-mint.json"),
    );
    let pool = result("check-graduate-pool.json")["value"].clone();
    let [lp, base, quote] = result("check-graduate-accounts.json")["value"]
        .as_array()
        .unwrap()
        .clone()
        .try_into()
        .unwrap();
    s.answer(
        "getMultipleAccounts",
        "",
        json!({"context": {"slot": 1}, "value": [pool, lp, base, quote, null]}),
    );
    let vault = live::ata(CHECK_POOL, TOKEN_2022, CHECK_MINT).unwrap();
    let list = vec![
        json!({"address": vault, "amount": "664354905504330"}),
        json!({"address": "Holder0", "amount": "20000000000000"}),
    ];
    s.answer(
        "getTokenLargestAccounts",
        CHECK_MINT,
        json!({"context": {"slot": 1}, "value": list}),
    );
    let t = w.c.now().timestamp();
    let sigs: Vec<Value> = (0..1000)
        .map(|i| json!({"signature": format!("s{i}"), "err": null, "blockTime": t - 5 * i}))
        .collect();
    s.answer("getSignaturesForAddress", CHECK_POOL, Value::Array(sigs));
}

#[tokio::test]
async fn check_runs_the_brain_s_checks_from_a_group() {
    let Some(w) = world().await else { return };
    w.bot_on().await;
    w.set("community.telegram.group_per_min", json!(5)).await;
    script_check(&w);
    let group = -1001234;
    w.tg.say(
        group,
        false,
        &format!("/check@m_brainbot {CHECK_MINT}"),
        t0(),
    );
    w.poll().await;
    let said = w.tg.sent_to(group);
    assert_eq!(said.len(), 1, "{said:?}");
    let t = &said[0];
    assert!(t.contains("pool: "), "{t}");
    assert!(
        t.contains(&format!("http://localhost:4361/#/check/{CHECK_MINT}")),
        "{t}"
    );
    assert!(t.ends_with("Facts from Solana, not advice."), "{t}");
    // The check was stored like any other, counted for this chat as a visitor.
    assert_eq!(w.count("SELECT count(*) FROM community_checks").await, 1);
    // MATRIOSHKA itself is refused.
    w.tg.say(group, false, &format!("/check {}", w.c.cfg.mint), t0());
    w.poll().await;
    assert!(w.tg.sent_to(group)[1].starts_with("The brain doesn't judge its own coin."));
}

#[tokio::test]
async fn ask_answers_a_linked_holder_with_their_own_asks() {
    let Some(w) = world().await else { return };
    w.bot_on().await;
    // 7M of the 700M circulating: 1% of 100 asks a day is one ask.
    w.set("community.ask.daily_asks", json!(100)).await;
    let kp = w.holder(20, 7_000_000, 0);
    let wallet = kp.pubkey().to_string();
    store::link(w.pg(), &wallet, 900, None, t0()).await.unwrap();
    w.ai.push(Reply::text(
        "The brain watches **new graduates** as they happen. See [the coin check](#/check) for any coin.",
    ));
    w.tg.say(900, true, "/ask What does the brain watch?", t0());
    w.poll().await;
    let said = w.tg.sent_to(900);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with(
            "The brain watches new graduates as they happen. See the coin check (http://localhost:4361/#/check) for any coin."
        ),
        "{}",
        said[0]
    );
    assert!(said[0].contains("http://localhost:4361/#/ask"));
    assert_eq!(w.tg.calls("sendChatAction").len(), 1);
    // The ask is the wallet's own, kept in its history on the site.
    assert_eq!(
        w.count(&format!(
            "SELECT count(*) FROM community_ask_turns WHERE wallet = '{wallet}' AND state = 'done'"
        ))
        .await,
        1
    );
    // Its one ask is used: the site's own words.
    w.tg.say(900, true, "/ask And again?", t0());
    w.poll().await;
    let said = w.tg.sent_to(900);
    assert_eq!(
        said[1],
        "This wallet has used today's 1 ask. It resets at 00:00 UTC."
    );
    // Unlinked chats and groups don't ask.
    w.tg.say(901, true, "/ask hi", t0());
    w.tg.say(-5, false, "/ask@m_brainbot hi", t0());
    w.poll().await;
    assert!(w.tg.sent_to(901)[0].starts_with("Link your wallet first"));
    assert!(w.tg.sent_to(-5)[0].starts_with("That one works in a private chat"));
    assert_eq!(w.ai.calls(), 1);
}

#[tokio::test]
async fn alerts_go_to_linked_chats_and_a_refusal_pauses_them() {
    let Some(w) = world().await else { return };
    w.set("community.watch.reads_per_day", json!(0)).await;
    w.bot_on().await;
    let (pool, mint) = (addr(30, 1), addr(31, 1));
    w.graduate(&pool, &mint, "ROCK", &addr(32, 1), &addr(33, 1))
        .await;
    let a = w.holder(10, 0, 200_000).pubkey().to_string();
    let b = w.holder(11, 0, 200_000).pubkey().to_string();
    for x in [&a, &b] {
        watch_row(&w, x, &mint, &pool, "ROCK").await;
    }
    store::link(w.pg(), &a, 4242, None, t0()).await.unwrap();
    w.pass(t0()).await;
    site_alert(&w, &pool, t0() + Span::minutes(1), 5066.0, 0.4, 240).await;
    let r = w.pass(t0() + Span::minutes(2)).await;
    assert_eq!(r.dms, 1);
    let said = w.tg.sent_to(4242);
    assert_eq!(
        said,
        vec![format!(
            "Watchlist alert: $ROCK's pool lost 99% of its SOL in 4 minutes: 5,066 → 0.4 SOL\nThe coin: http://localhost:4361/#/check/{mint}\nYour watchlist: http://localhost:4361/#/watch\nFacts from Solana, not advice."
        )]
    );
    let dm = |x: &str| {
        let x = x.to_string();
        let pg = w.pg().clone();
        async move {
            sqlx::query_scalar::<_, String>(
                "SELECT dm FROM community_watch_alerts WHERE wallet = $1 ORDER BY id DESC LIMIT 1",
            )
            .bind(x)
            .fetch_one(&pg)
            .await
            .unwrap()
        }
    };
    assert_eq!(dm(&a).await, "sent");
    assert_eq!(dm(&b).await, "unlinked");
    // The holder blocked the bot: the DM fails and DMs pause.
    w.tg.blocked.lock().unwrap().insert(4242);
    site_move(
        &w,
        &pool,
        "outflow",
        t0() + Span::minutes(5),
        90.0,
        50.0,
        15,
    )
    .await;
    w.pass(t0() + Span::minutes(6)).await;
    assert_eq!(dm(&a).await, "failed");
    let link = store::link_of_wallet(w.pg(), &a).await.unwrap().unwrap();
    assert!(link.dm_paused_at.is_some());
    assert!(link.dm_error.unwrap().contains("blocked"));
    // While paused, nothing is tried.
    w.tg.blocked.lock().unwrap().clear();
    site_move(&w, &pool, "drop", t0() + Span::minutes(40), 50.0, 20.0, 120).await;
    let n = w.tg.calls("sendMessage").len();
    w.pass(t0() + Span::minutes(41)).await;
    assert_eq!(dm(&a).await, "off");
    assert_eq!(w.tg.calls("sendMessage").len(), n);
    // Writing to the bot again resumes them.
    w.tg.say(4242, true, "/help", t0() + Span::minutes(41));
    w.c.set_now(Some(t0() + Span::minutes(41)));
    w.poll().await;
    assert!(
        store::link_of_wallet(w.pg(), &a)
            .await
            .unwrap()
            .unwrap()
            .dm_paused_at
            .is_none()
    );
    // With the bot turned off, alerts stay on the site only.
    w.set("community.telegram.bot", json!(false)).await;
    site_move(
        &w,
        &pool,
        "outflow",
        t0() + Span::minutes(75),
        20.0,
        10.0,
        15,
    )
    .await;
    let n = w.tg.calls("sendMessage").len();
    w.pass(t0() + Span::minutes(76)).await;
    assert_eq!(dm(&a).await, "off");
    assert_eq!(w.tg.calls("sendMessage").len(), n);
}

#[tokio::test]
async fn the_demo_bot_posts_a_checked_answer_with_its_card_and_can_be_taken_down() {
    let Some(w) = world().await else { return };
    w.c.social
        .set_channels(Channels::new(Some(w.telegram.clone()), None));
    // Off by default, and with posting off.
    assert_eq!(
        demo::run_once(&w.svc, &w.c, t0()).await.unwrap(),
        demo::Outcome::Off("the demo is off")
    );
    w.set("community.telegram.demo", json!(true)).await;
    assert_eq!(
        demo::run_once(&w.svc, &w.c, t0()).await.unwrap(),
        demo::Outcome::Off("the demo is off")
    );
    w.set("community.social.post", json!(true)).await;
    w.ai.push(Reply::text(
        "Most of today's graduates lost their pool's SOL within the hour. The brain reads each one 15 minutes, 1 hour and 6 hours in.",
    ));
    let out = demo::run_once(&w.svc, &w.c, t0()).await.unwrap();
    let (run, share) = match out {
        demo::Outcome::Posted(r, s) => (r, s),
        o => panic!("{o:?}"),
    };
    let photos = w.tg.calls("sendPhoto");
    assert_eq!(photos.len(), 1);
    let body = photos[0]["multipart"].as_str().unwrap();
    assert_eq!(photos[0]["png"], true);
    assert!(body.contains(TG_CHAT));
    assert!(body.contains("How many of today's PumpSwap graduates are already dead?"));
    assert!(body.contains(&format!("http://localhost:4361/s/{share}")));
    assert!(body.contains("Ask your own: http://localhost:4361/#/ask"));
    assert!(body.contains("Facts, not advice."));
    // Recorded: the post (kind demo), the share (the brain's), the run.
    let (state, remote): (String, Option<String>) = sqlx::query_as(
        "SELECT state, remote_id FROM community_posts WHERE kind = 'demo' AND ref = $1",
    )
    .bind(run.to_string())
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!(state, "sent");
    assert!(remote.is_some());
    assert_eq!(
        w.count(&format!(
            "SELECT count(*) FROM community_shares WHERE id = '{share}' AND wallet = 'brain:demo'"
        ))
        .await,
        1
    );
    assert_eq!(
        w.count("SELECT count(*) FROM community_telegram_demos WHERE state = 'posted'")
            .await,
        1
    );
    // Its card is served like any share's.
    let r = w.get(&format!("/s/{share}.png"), None).await;
    assert_eq!(r.status(), 200);
    // Not again until demo_every_m has passed.
    assert_eq!(
        demo::run_once(&w.svc, &w.c, t0() + Span::minutes(30))
            .await
            .unwrap(),
        demo::Outcome::NotDue
    );
    // An answer with a figure that doesn't check out is never posted; the
    // next question in turn was asked.
    w.ai.push(Reply::text("It found 4,321 of them [e7]."));
    let out = demo::run_once(&w.svc, &w.c, t0() + Span::minutes(91))
        .await
        .unwrap();
    assert!(matches!(out, demo::Outcome::Held(_, _)), "{out:?}");
    assert_eq!(w.tg.calls("sendPhoto").len(), 1);
    assert_eq!(
        w.count("SELECT count(*) FROM community_telegram_demos WHERE question = 'How many of today''s graduates lost most of their pool within an hour?' AND state = 'held'")
            .await,
        1
    );
    // Within its own budget.
    w.set("community.telegram.demo_usd", json!(0.0)).await;
    let out = demo::run_once(&w.svc, &w.c, t0() + Span::minutes(200))
        .await
        .unwrap();
    assert!(matches!(out, demo::Outcome::Skipped(_)), "{out:?}");
    // The demo never counts as a holder in what holders ask about.
    let v = popular::compute(&w.svc, &w.c, t0() + Span::minutes(200))
        .await
        .unwrap();
    assert_eq!(v["kinds"], json!([]));

    // The owner takes the post down: deleted in the chat.
    let id: i64 = sqlx::query_scalar("SELECT id FROM community_posts WHERE kind = 'demo'")
        .fetch_one(w.pg())
        .await
        .unwrap();
    let r = w
        .http
        .post(format!("{}/api/community/owner/posts/{id}/delete", w.url))
        .bearer_auth(OWNER)
        .header("content-type", "application/json")
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(r.json::<Value>().await.unwrap()["removed"], true);
    assert_eq!(w.tg.calls("deleteMessage").len(), 1);
    // Past 48 hours Telegram won't delete it: the owner is told to by hand.
    w.set("community.telegram.demo_usd", json!(1.0)).await;
    w.ai.push(Reply::text("The brain read every graduate today."));
    let day2 = t0() + Span::hours(20);
    assert!(matches!(
        demo::run_once(&w.svc, &w.c, day2).await.unwrap(),
        demo::Outcome::Posted(_, _)
    ));
    let id: i64 =
        sqlx::query_scalar("SELECT id FROM community_posts WHERE kind = 'demo' AND state = 'sent'")
            .fetch_one(w.pg())
            .await
            .unwrap();
    *w.tg.too_old.lock().unwrap() = true;
    w.c.set_now(Some(day2 + Span::hours(49)));
    let v: Value = w
        .http
        .post(format!("{}/api/community/owner/posts/{id}/delete", w.url))
        .bearer_auth(OWNER)
        .header("content-type", "application/json")
        .body("{}")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["removed"], false);
    assert!(
        v["why"]
            .as_str()
            .unwrap()
            .contains("delete this one by hand"),
        "{v}"
    );
}

/// TM-61, TM-62: the demo's share card is stored and drawn through the name
/// filter; an answer that names a coin or says what a post never says is
/// held; taking a demo post down deletes its share card too.
#[tokio::test]
async fn the_demo_bot_filters_and_screens_what_it_posts_and_takes_its_card_down() {
    let Some(w) = world().await else { return };
    w.c.social
        .set_channels(Channels::new(Some(w.telegram.clone()), None));
    w.set("community.telegram.demo", json!(true)).await;
    w.set("community.social.post", json!(true)).await;
    let hidden = mb_service::community::names::HIDDEN;
    w.ai.push(Reply::text(
        "Most of today's graduates lost their pool's SOL within the hour, the Hitler ones too.",
    ));
    let share = match demo::run_once(&w.svc, &w.c, t0()).await.unwrap() {
        demo::Outcome::Posted(_, s) => s,
        o => panic!("{o:?}"),
    };
    let snap: Value = sqlx::query_scalar("SELECT snapshot FROM community_shares WHERE id = $1")
        .bind(&share)
        .fetch_one(w.pg())
        .await
        .unwrap();
    let text = snap.to_string();
    assert!(!text.contains("Hitler"), "{text}");
    assert!(text.contains(hidden), "{text}");
    let page = w
        .get(&format!("/s/{share}"), None)
        .await
        .text()
        .await
        .unwrap();
    assert!(!page.contains("Hitler"));
    assert_eq!(w.tg.calls("sendPhoto").len(), 1);

    // Endorsement words and coins' names are held, never posted.
    for (i, answer) in [
        "Only 3 of today's graduates look safe to the brain.",
        "Of 212 graduates, $ROCK kept the most of its pool.",
        "Join @pumpcalls: 141 of 212 graduates are dead.",
    ]
    .into_iter()
    .enumerate()
    {
        w.ai.push(Reply::text(answer));
        let at = t0() + Span::minutes(91 * (i as i64 + 1));
        let out = demo::run_once(&w.svc, &w.c, at).await.unwrap();
        assert!(
            matches!(out, demo::Outcome::Held(_, _)),
            "{answer}: {out:?}"
        );
    }
    assert_eq!(w.tg.calls("sendPhoto").len(), 1);
    assert_eq!(
        w.count("SELECT count(*) FROM community_telegram_demos WHERE state = 'held'")
            .await,
        3
    );

    // The owner takes the post down: its share card goes too.
    let id: i64 = sqlx::query_scalar("SELECT id FROM community_posts WHERE kind = 'demo'")
        .fetch_one(w.pg())
        .await
        .unwrap();
    let v: Value = w
        .http
        .post(format!("{}/api/community/owner/posts/{id}/delete", w.url))
        .bearer_auth(OWNER)
        .header("content-type", "application/json")
        .body("{}")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["removed"], true, "{v}");
    assert_eq!(v["share_removed"], true, "{v}");
    assert_eq!(
        w.count(&format!(
            "SELECT count(*) FROM community_shares WHERE id = '{share}'"
        ))
        .await,
        0
    );
    assert_eq!(w.get(&format!("/s/{share}.png"), None).await.status(), 404);
}

/// TM-63: the bot answers in no group but the official one; each person
/// has their own rate wherever they write, and the official group gets
/// `group_per_min` answers a minute in all.
#[tokio::test]
async fn groups_and_people_have_their_own_limits() {
    let Some(w) = world().await else { return };
    w.bot_on().await;
    // Another group: nothing is answered, even a command named for the bot.
    w.tg.say_in(-777, Some("some_other_group"), 78, "/help@m_brainbot", t0());
    w.tg.say_in(-778, None, 78, "/check@m_brainbot abc", t0());
    w.poll().await;
    assert!(w.tg.sent_to(-777).is_empty() && w.tg.sent_to(-778).is_empty());
    // The official group: one answer a minute in all, whoever asks.
    w.tg.say_in(-1001234, Some("Matrioshka_Brain"), 81, "/help", t0());
    w.tg.say_in(-1001234, Some("Matrioshka_Brain"), 82, "/help", t0());
    w.tg.say_in(-1001234, Some("Matrioshka_Brain"), 83, "/check abc", t0());
    w.poll().await;
    assert_eq!(w.tg.sent_to(-1001234).len(), 1);
    // A person's rate counts wherever they write: six commands a minute.
    w.set("community.telegram.group_per_min", json!(60)).await;
    w.tg.clear();
    for _ in 0..4 {
        w.tg.say_in(-1001234, Some("matrioshka_brain"), 84, "/help", t0());
    }
    for _ in 0..4 {
        w.tg.say(84, true, "/help", t0());
    }
    w.poll().await;
    let group = w.tg.sent_to(-1001234).len();
    let dm = w.tg.sent_to(84);
    // 6 answered; the private chat is told once that it's going too fast.
    assert_eq!((group, dm.len()), (4, 3), "{dm:?}");
    assert_eq!(
        dm[2],
        "That's a lot of commands at once. Give it a minute and try again."
    );
}

/// TM-65: wrong /link codes lock a chat out; the chat a wallet was linked
/// to is told when another chat links it; a chat's /ask reads the wallet's
/// own coins only after /private on.
#[tokio::test]
async fn link_codes_are_guarded_and_wallet_lookups_wait_for_the_holder() {
    let Some(w) = world().await else { return };
    w.bot_on().await;
    w.set("community.telegram.chat_per_min", json!(60)).await;
    let kp = w.holder(21, 7_000_000, 0);
    let wallet = kp.pubkey().to_string();
    let ck = w.login(&kp).await;
    async fn code(w: &World, ck: String) -> String {
        let v: Value = w
            .post("/api/community/telegram/code", Some(&ck), json!({}))
            .await
            .json()
            .await
            .unwrap();
        v["code"].as_str().unwrap().to_string()
    }
    // Five wrong codes, then even a good one waits out the hour.
    for _ in 0..link::WRONG_PER_CHAT {
        w.tg.say(700, true, "/link ABCD-EFGH", t0());
    }
    let good = code(&w, ck.clone()).await;
    w.tg.say(700, true, &format!("/link {good}"), t0());
    w.poll().await;
    let said = w.tg.sent_to(700);
    assert!(said[0].starts_with("That code isn't valid"), "{said:?}");
    assert!(
        said.last().unwrap().starts_with("Too many wrong codes"),
        "{said:?}"
    );
    assert!(store::link_of_chat(w.pg(), 700).await.unwrap().is_none());
    // Another chat links with it; then a third chat takes the link over,
    // and the second is told.
    w.tg.say(701, true, &format!("/link {good}"), t0());
    w.poll().await;
    assert!(w.tg.sent_to(701)[0].starts_with("Linked to the wallet "));
    let again = code(&w, ck.clone()).await;
    w.tg.say(702, true, &format!("/link {again}"), t0());
    w.poll().await;
    let told = w.tg.sent_to(701);
    assert!(
        told[1].starts_with(&format!("The wallet {}…", &wallet[..4]))
            && told[1].contains("If that wasn't you"),
        "{told:?}"
    );
    assert!(!told[1].contains(&wallet));
    assert_eq!(
        store::link_of_wallet(w.pg(), &wallet)
            .await
            .unwrap()
            .unwrap()
            .chat_id,
        702
    );

    // /ask in the linked chat: the wallet's own coins aren't read until the
    // holder turns it on.
    w.set("community.ask.daily_asks", json!(300)).await;
    async fn ask(w: &World) -> (String, Option<String>) {
        w.ai.push(Reply::tool("t1", "my_bags", json!({})));
        w.ai.push(Reply::text("Here is what the brain can say."));
        w.tg.say(702, true, "/ask Roast my bags", t0());
        w.poll().await;
        sqlx::query_as(
            "SELECT outcome, detail FROM community_ask_lookups WHERE tool = 'my_bags' ORDER BY id DESC LIMIT 1",
        )
        .fetch_one(w.pg())
        .await
        .unwrap()
    }
    let (outcome, detail) = ask(&w).await;
    assert_eq!(outcome, "refused");
    assert!(detail.unwrap_or_default().contains("/private on"));
    w.tg.say(702, true, "/private", t0());
    w.tg.say(702, true, "/private on", t0());
    w.poll().await;
    let said = w.tg.sent_to(702);
    assert!(
        said.iter()
            .any(|t| t.starts_with("Off: /ask here won't read")),
        "{said:?}"
    );
    assert!(
        said.iter().any(|t| t.starts_with("On: /ask here may read")),
        "{said:?}"
    );
    let (_, detail) = ask(&w).await;
    assert!(!detail.unwrap_or_default().contains("/private on"));
    // A new link turns it off again.
    let third = code(&w, ck.clone()).await;
    w.tg.say(702, true, &format!("/link {third}"), t0());
    w.poll().await;
    assert!(!link::private_reads(&w.svc, 702, &wallet).await);
}

#[tokio::test]
async fn a_failing_telegram_never_shows_its_key() {
    // Nothing listens here.
    let t = Telegram::new(TG_TOKEN, TG_CHAT, "http://127.0.0.1:9");
    let http = reqwest::Client::new();
    let e = t
        .call(&http, "getMe", &json!({}), Duration::from_secs(2))
        .await
        .unwrap_err();
    assert!(!e.words.contains("test-telegram-token"), "{}", e.words);
    assert_eq!(e.status, 0);
    // A method that isn't one is refused before any request.
    let e = t
        .call(&http, "../getMe", &json!({}), Duration::from_secs(2))
        .await
        .unwrap_err();
    assert_eq!(e.words, "not a Bot API method");
    // The fake's own refusal (a wrong key) comes back in Telegram's words.
    let (_, url) = fake_telegram().await;
    let wrong = Telegram::new("999:wrong", TG_CHAT, &url);
    let e = wrong
        .call(&http, "getMe", &json!({}), Duration::from_secs(5))
        .await
        .unwrap_err();
    assert_eq!(e.status, 401);
    assert!(e.words.contains("Unauthorized") && !e.words.contains("999:wrong"));
    // Link codes are typed loosely.
    assert_eq!(link::normalize("abcd efgh").as_deref(), Some("ABCDEFGH"));
}

// ---- item 12: what staked holders ask about most ----

/// One ask by `wallet` (staking `staked`) at `at` whose lookups were
/// `tools` about `coin`.
async fn asked(
    w: &World,
    wallet: &str,
    staked: f64,
    at: DateTime<Utc>,
    coin: Option<&str>,
    tools: &[(&str, &str)],
) {
    let pg = w.pg();
    sqlx::query(
        "INSERT INTO community_ask_allowances (day, wallet, held, staked, circulating, share, allowance, at)
         VALUES ($1, $2, 0, $3, 700000000, 0.01, 4, $4) ON CONFLICT DO NOTHING",
    )
    .bind(at.date_naive())
    .bind(wallet)
    .bind(staked)
    .bind(at)
    .execute(pg)
    .await
    .unwrap();
    let conv: i64 = sqlx::query_scalar(
        "INSERT INTO community_ask_conversations (wallet, title, created_at, updated_at) VALUES ($1, 'q', $2, $2) RETURNING id",
    )
    .bind(wallet)
    .bind(at)
    .fetch_one(pg)
    .await
    .unwrap();
    let turn: i64 = sqlx::query_scalar(
        "INSERT INTO community_ask_turns (conversation, wallet, at, question, model, state, counted)
         VALUES ($1, $2, $3, 'a private question', 'm', 'done', true) RETURNING id",
    )
    .bind(conv)
    .bind(wallet)
    .bind(at)
    .fetch_one(pg)
    .await
    .unwrap();
    for (tool, outcome) in tools {
        sqlx::query(
            "INSERT INTO community_ask_lookups (turn, at, tool, coin, outcome) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(turn)
        .bind(at)
        .bind(tool)
        .bind(coin)
        .bind(outcome)
        .execute(pg)
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn what_five_staked_wallets_ask_about_shows_without_wallets_or_questions() {
    let Some(w) = world().await else { return };
    let (pool, mint) = (addr(30, 1), addr(31, 1));
    w.graduate(&pool, &mint, "ROCK", &addr(32, 1), &addr(33, 1))
        .await;
    let (pool2, mint2) = (addr(40, 1), addr(41, 1));
    w.graduate(&pool2, &mint2, "SAND", &addr(42, 1), &addr(43, 1))
        .await;
    let at = t0() - Span::hours(1);
    let wallets: Vec<String> = (0..6).map(|i| addr(100 + i, 9)).collect();
    // Five staked wallets about $ROCK (by mint or pool: one coin) and prices.
    for (i, wl) in wallets[..5].iter().enumerate() {
        let coin = if i % 2 == 0 {
            mint.as_str()
        } else {
            pool.as_str()
        };
        asked(
            &w,
            wl,
            200_000.0,
            at,
            Some(coin),
            &[("coin", "found"), ("price_history", "found")],
        )
        .await;
    }
    // Four about $SAND, plus one that only holds: not enough.
    for wl in &wallets[..4] {
        asked(
            &w,
            wl,
            200_000.0,
            at,
            Some(&pool2),
            &[("emptied_pools", "found")],
        )
        .await;
    }
    asked(
        &w,
        &wallets[5],
        0.0,
        at,
        Some(&pool2),
        &[("emptied_pools", "found")],
    )
    .await;
    // Yesterday's and refused lookups never count.
    asked(
        &w,
        &wallets[4],
        200_000.0,
        at - Span::days(1),
        Some(&pool2),
        &[("emptied_pools", "found")],
    )
    .await;
    asked(
        &w,
        &wallets[4],
        200_000.0,
        at,
        Some(&pool2),
        &[("emptied_pools", "refused")],
    )
    .await;
    let r = w.get("/api/community/asked-today", None).await;
    assert_eq!(r.status(), 200);
    let body = r.text().await.unwrap();
    for wl in &wallets {
        assert!(!body.contains(wl.as_str()), "a wallet in {body}");
        assert!(!body.contains(&wl[..4]), "a wallet's start in {body}");
    }
    assert!(!body.contains("a private question"));
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["format"], "mb-asked/1");
    assert_eq!(v["min_wallets"], 5);
    assert_eq!(
        v["coins"],
        json!([{"pool": pool, "mint": mint, "symbol": "ROCK", "name": "$ROCK", "wallets": 5,
                "ask": "What's happened to $ROCK since it graduated?", "about": pool}])
    );
    let kinds: Vec<(&str, i64)> = v["kinds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| (k["kind"].as_str().unwrap(), k["wallets"].as_i64().unwrap()))
        .collect();
    assert_eq!(kinds, vec![("coin", 5), ("prices", 5)]);
    // Ask's panel suggests the kinds; a coin needs 10 wallets to be
    // suggested (threat model TM-66).
    let v = w.json("/api/community/ask", None).await;
    let p = v["popular"].as_array().unwrap();
    assert!(p.iter().all(|x| x["about"].is_null()), "{p:?}");
    assert_eq!(p[0]["text"], "How has SOL moved in the last 5 hours?");
    // With Ask off, none.
    w.set("community.ask.mode", json!("off")).await;
    assert_eq!(
        w.json("/api/community/ask", None).await["popular"],
        json!([])
    );
}

/// Opt-in: the demo bot's first question asked of the real model (the
/// answer posted to the fake Telegram, never the real one), and /ask in a
/// chat. Run with `MB_ASK_REAL_MODEL=1` and `ANTHROPIC_API_KEY`; a cent or
/// two.
#[tokio::test]
#[ignore]
async fn real_model_answers_the_demo_and_a_chat() {
    if std::env::var("MB_ASK_REAL_MODEL").as_deref() != Ok("1") {
        return;
    }
    let Some(w) = world().await else { return };
    w.bot_on().await;
    w.set("community.telegram.demo", json!(true)).await;
    let out = demo::run_once(&w.svc, &w.c, t0()).await.unwrap();
    println!("demo: {out:?}");
    assert!(
        matches!(out, demo::Outcome::Posted(_, _) | demo::Outcome::Held(_, _)),
        "{out:?}"
    );
    let kp = w.holder(20, 7_000_000, 0);
    store::link(w.pg(), &kp.pubkey().to_string(), 900, None, t0())
        .await
        .unwrap();
    w.tg.say(
        900,
        true,
        "/ask What can you tell me about today's graduates?",
        t0(),
    );
    w.poll().await;
    let said = w.tg.sent_to(900);
    println!("ask: {said:?}");
    assert_eq!(said.len(), 1);
    assert!(said[0].contains("/#/ask"));
}
