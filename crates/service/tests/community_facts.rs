//! Trader facts against a real
//! database, a scripted chain and the scripted model: base rates over
//! recorded graduates (with the sample size, too few without percentages),
//! creators recorded at graduation from the real graduation transaction and
//! filled in from stored answers and traced origins, creator and wallet
//! records, exit math from a pool's live reserves (reused, capped), the
//! signed-in staked wallet's own trades against the base rate at the time of
//! the buy (private: never in the public evidence), the routes, the Ask
//! lookups with their charts, and one opt-in real-model run.
//! Needs MB_TEST_DATABASE_URL (each test makes and drops its own database).

use std::collections::HashSet;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use base64::Engine;
use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_fakes::anthropic::{Block, Reply};
use mb_fakes::{FakeAnthropic, FakeSolana};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::chat::ChatConfig;
use mb_service::community::ask::{AskSettings, tools};
use mb_service::community::facts::{self, creators, exit};
use mb_service::community::http::router_with;
use mb_service::community::live::{self, Reader, Script, Source};
use mb_service::community::{
    Community, Config, Network, STAKE_PROGRAM, TOKEN_2022, Tier, check, graduations, parse_exclude,
};
use mb_service::{Service, Status};
use mb_store::Store;
use serde_json::{Value, json};
use solana_keypair::Keypair;
use solana_signer::Signer;
use sqlx::Connection;

const OWNER: &str = "owner-token-for-facts-tests-0123456789abcdef";
const KEY: &str = "test-anthropic-key";
const ORIGIN: &str = "http://localhost:4361";
const TOKENS: u64 = 1_000_000;
const WSOL: &str = "So11111111111111111111111111111111111111112";
const PUMPSWAP: &str = "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA";
/// The real graduation of 18 Dec 2026 (fixture graduation-tx.json).
const G_POOL: &str = "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu";
const G_MINT: &str = "8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD";
const G_SIG: &str = "4aYXvS6MHRsSwWCUqDWZ1111111111111111111111111111111111111111111111111111111";

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pfacts_{n:x}");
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

fn sig(seed: u8, tag: u8) -> String {
    let mut k = [seed; 64];
    k[0] = tag;
    bs58::encode(k).into_string()
}

/// 20 Dec 2026, 12:00 UTC.
/// A Streamflow stake pool for the coin, from the devnet fixture.
fn stake_pool_bytes(mint: &str) -> Vec<u8> {
    use mb_service::community::stakes::POOL_LEN;
    let f: Value =
        serde_json::from_str(include_str!("fixtures/community/streamflow-devnet.json")).unwrap();
    let mut d = base64::engine::general_purpose::STANDARD
        .decode(f["tier_pool"]["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(d.len(), POOL_LEN);
    d[10..42].copy_from_slice(&bs58::decode(mint).into_vec().unwrap());
    d[203..211].copy_from_slice(&0u64.to_le_bytes());
    d[228..236].copy_from_slice(&(7u64 * 86_400).to_le_bytes());
    d
}

/// A stake entry: `authority` staked `amount_raw` in `pool`.
fn stake_entry_bytes(pool: &str, authority: &str, amount_raw: u64) -> Vec<u8> {
    use mb_service::community::stakes::{ENTRY_DISCRIMINATOR, ENTRY_LEN};
    let key = |s: &str| bs58::decode(s).into_vec().unwrap();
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

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap()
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
    ai: FakeAnthropic,
    script: Arc<Script>,
    reader: Reader,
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
    // One stake pool, so stakes are real reads of fake accounts.
    let p7 = addr(7, 1);
    fake.set_account(&p7, STAKE_PROGRAM, stake_pool_bytes(&mint));
    let c = Arc::new(Community::new(Config {
        mint,
        network: Network::Mainnet,
        tiers: vec![Tier {
            days: 7,
            address: p7,
            unstake_period_s: 7 * 86_400,
        }],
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
    let script = Arc::new(Script::default());
    let reader = Reader::new(Source::Script(script.clone()), st.pg.clone(), 30_000);
    c.check.set_reader(reader.clone());
    let app = router_with(svc.clone(), Some(c.clone()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let w = World {
        svc,
        c,
        fake,
        ai,
        script,
        reader,
        url,
        http: reqwest::Client::new(),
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

    /// A holder whose tokens are staked: staked in the pool, and today's
    /// allowance says so.
    async fn staker(&self, tag: u8, tokens: u64) -> Keypair {
        let kp = self.holder(tag, tokens);
        self.fake.set_account(
            &addr(tag, 77),
            STAKE_PROGRAM,
            stake_entry_bytes(&addr(7, 1), &kp.pubkey().to_string(), tokens * TOKENS),
        );
        self.c.forget_cache();
        sqlx::query(
            "INSERT INTO community_ask_allowances (day, wallet, held, staked, circulating, share, allowance, tester, why, at)
             VALUES ($1, $2, 0, $3, 650000000, 0.1, 40, false, NULL, $4)",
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

    async fn get(&self, path: &str, cookie: Option<&str>) -> (u16, Value) {
        let mut r = self.http.get(format!("{}{path}", self.url));
        if let Some(c) = cookie {
            r = r.header("cookie", c);
        }
        let r = r.send().await.unwrap();
        let s = r.status().as_u16();
        (s, r.json().await.unwrap_or(Value::Null))
    }

    async fn login(&self, kp: &Keypair) -> String {
        let wallet = kp.pubkey().to_string();
        let (_, v) = self
            .get(&format!("/api/community/nonce?wallet={wallet}"), None)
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

    async fn ask(&self, cookie: &str, q: &str) -> (Vec<(String, Value)>, String) {
        let r = self
            .post("/api/community/ask/ask", Some(cookie), json!({"text": q}))
            .await;
        assert_eq!(r.status(), 200);
        let text = r.text().await.unwrap();
        let mut out = vec![];
        for block in text.split("\n\n") {
            let mut name = None;
            let mut data = String::new();
            for line in block.lines() {
                if let Some(n) = line.strip_prefix("event:") {
                    name = Some(n.trim().to_string());
                } else if let Some(d) = line.strip_prefix("data:") {
                    data.push_str(d.trim_start());
                }
            }
            if let Some(n) = name {
                out.push((n, serde_json::from_str(&data).unwrap_or(Value::Null)));
            }
        }
        (out, text)
    }

    /// Runs one lookup as an ask by `wallet` (staking `staked`) would.
    async fn lookup(
        &self,
        wallet: &str,
        staked: f64,
        name: &str,
        input: Value,
    ) -> Result<tools::Out, tools::Miss> {
        let settings =
            AskSettings::from_settings(&mb_service::settings::load(self.pg()).await.unwrap());
        let ours: HashSet<String> =
            mb_service::community::kept_out_pools_for(self.pg(), Some(&self.c.cfg.mint))
                .await
                .unwrap();
        let mut cx = tools::Ctx {
            svc: &self.svc,
            c: &self.c,
            ip: "127.0.0.1",
            now: self.c.now(),
            ours,
            checks: 0,
            wallet,
            turn: 1,
            question: "",
            settings: &settings,
            acquiring: vec![],
            suggest: None,
            held: 0.0,
            staked,
            stake_note: None,
        };
        tools::run(&mut cx, name, &input).await
    }

    /// A graduate (85 SOL to start) with its vaults, and its looks: (stage,
    /// minutes after, SOL, top holder %, trades).
    async fn graduate(
        &self,
        pool: &str,
        mint: &str,
        symbol: &str,
        at: DateTime<Utc>,
        looks: &[(&str, i64, f64, f64, i64)],
    ) {
        sqlx::query(
            "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, symbol, name, decimals,
                base_raw, quote_raw, base_vault, quote_vault, lp_mint, mint_facts)
             VALUES ($1, $2, $3, 1, $4, $5, $5, 6, 206900000000000, 85000000000, $6, $7, $8,
                     '{\"token_program\": \"TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb\", \"mint_authority\": false, \"freeze_authority\": false, \"sell_blockers\": []}')",
        )
        .bind(pool)
        .bind(mint)
        .bind(format!("sig-{pool}"))
        .bind(at)
        .bind(symbol)
        .bind(live::ata(pool, TOKEN_2022, mint).unwrap())
        .bind(live::ata(pool, live::TOKEN_PROGRAM, WSOL).unwrap())
        .bind(format!("lp-{pool}"))
        .execute(self.pg())
        .await
        .unwrap();
        for (stage, after, sol, top1, trades) in looks {
            let table = if ["24h", "3d", "7d"].contains(stage) {
                "community_long_looks"
            } else {
                "community_looks"
            };
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "INSERT INTO {table} (pool, stage, at, facts) VALUES ($1, $2, $3, $4)"
            )))
            .bind(pool)
            .bind(stage)
            .bind(at + Span::minutes(*after))
            .bind(json!({"sol": sol, "sol_start": 85.0, "base_raw": "206900000000000", "trades": trades,
                         "trades_more": false, "top1_pct": top1, "top10_pct": 30.0, "minutes": after,
                         "split_checked": true, "split_accounts": null, "split_pct": null}))
            .execute(self.pg())
            .await
            .unwrap();
        }
    }

    async fn screen(&self, pool: &str, at: DateTime<Utc>, pass: bool) {
        sqlx::query(
            "INSERT INTO screens (pool, mint, at, config_hash, pass, rules, facts) VALUES ($1, 'm', $2, 'h', $3, '[]', '{}')",
        )
        .bind(pool)
        .bind(at)
        .bind(pass)
        .execute(self.pg())
        .await
        .unwrap();
    }

    async fn creator(&self, mint: &str, creator: &str) {
        sqlx::query("INSERT INTO community_coin_creators (mint, creator, source) VALUES ($1, $2, 'graduation')")
            .bind(mint)
            .bind(creator)
            .execute(self.pg())
            .await
            .unwrap();
    }

    /// Every evidence row the public routes list, and every body they serve.
    async fn public_evidence(&self) -> String {
        let mut all = self.svc.recent_evidence(200).await.unwrap().to_string();
        let hashes: Vec<String> = sqlx::query_scalar("SELECT encode(hash, 'hex') FROM evidence")
            .fetch_all(self.pg())
            .await
            .unwrap();
        for h in hashes {
            all.push_str(&self.svc.evidence(&h, true).await.unwrap().to_string());
        }
        all
    }
}

/// 25 graduates two to five days before t0, failed at 15 minutes with
/// their pools about doubled (top holder near 10%, about 200 trades): every
/// fifth one alive at each look after, the rest dead from the 1-hour look.
/// Creator `addr(77, 3)` made six of them (the 2nd to the 7th: five dead,
/// one alive).
async fn past(w: &World) -> Vec<(String, String)> {
    let mut out = vec![];
    for i in 0..25u8 {
        let pool = addr(i + 1, 10);
        let mint = addr(i + 1, 11);
        let at = t0() - Span::days(5) + Span::hours(3 * i as i64);
        let alive = i % 5 == 0;
        let later = if alive { 170.0 } else { 3.0 };
        let mut looks = vec![
            (
                "15m",
                15,
                160.0 + i as f64,
                9.0 + (i % 3) as f64,
                190 + i as i64,
            ),
            ("1h", 60, later, 10.0, 400),
            ("6h", 360, later, 10.0, 500),
        ];
        if alive {
            looks.push(("24h", 1440, 150.0, 0.0, 0));
        }
        w.graduate(&pool, &mint, &format!("P{i}"), at, &looks).await;
        w.screen(&pool, at + Span::minutes(15), false).await;
        if (1..=6).contains(&i) {
            w.creator(&mint, &addr(77, 3)).await;
        }
        out.push((pool, mint));
    }
    out
}

/// The coin asked about: graduated 40 minutes before t0, failed at 15
/// minutes, its pool doubled; created by `addr(77, 3)`.
async fn target(w: &World) -> (String, String) {
    let (pool, mint) = (addr(90, 10), addr(90, 11));
    let at = t0() - Span::minutes(40);
    w.graduate(&pool, &mint, "LIKE", at, &[("15m", 15, 170.0, 10.0, 210)])
        .await;
    w.screen(&pool, at + Span::minutes(15), false).await;
    w.creator(&mint, &addr(77, 3)).await;
    (pool, mint)
}

fn tools_reply(calls: &[(&str, &str, Value)]) -> Reply {
    Reply {
        blocks: std::iter::once(Block::Text("Let me look.".into()))
            .chain(calls.iter().map(|(id, name, input)| Block::ToolUse {
                id: id.to_string(),
                name: name.to_string(),
                input: input.clone(),
            }))
            .collect(),
        stop_reason: "tool_use".into(),
        input_tokens: 1000,
        output_tokens: 40,
    }
}

fn answer_of(ev: &[(String, Value)]) -> Value {
    ev.iter()
        .find(|(n, _)| n == "answer")
        .map(|(_, v)| v.clone())
        .unwrap_or_else(|| panic!("no answer in {ev:?}"))
}

// ---- item 2: base rates ----

#[tokio::test]
async fn base_rates_match_past_graduates_with_the_sample_size() {
    let Some(w) = world().await else { return };
    past(&w).await;
    let (pool, mint) = target(&w).await;

    // The route: by pool or mint, the same answer.
    let (s, v) = w
        .get(&format!("/api/community/facts/base-rates/{mint}"), None)
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["format"], "mb-facts/1");
    assert_eq!(v["found"], true);
    assert_eq!(v["coin"], "$LIKE");
    assert_eq!(v["lookalikes"], 25);
    assert_eq!(v["same_kind"], 25);
    assert_eq!(v["too_few"], false);
    assert_eq!(
        v["words"],
        "Of 25 past graduates like it, 80% were dead (under 10% of their starting SOL) at 24 hours."
    );
    let rule = v["rule"].as_str().unwrap();
    assert!(rule.starts_with("Matched at its 15-minute look"), "{rule}");
    assert!(rule.contains("the brain's check failed"), "{rule}");
    let o = v["outcomes"].as_array().unwrap();
    assert_eq!(
        o.iter()
            .map(|x| x["stage"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["1h", "6h", "24h", "7d"]
    );
    assert_eq!(
        (
            o[0]["coins"].as_i64(),
            o[0]["alive"].as_i64(),
            o[0]["dead"].as_i64()
        ),
        (Some(25), Some(5), Some(20))
    );
    assert_eq!(o[0]["dead_pct"], 80.0);
    // Not a week old yet: no 7-day outcome, and no percentages for it.
    assert_eq!(o[3]["coins"], 0);
    assert!(o[3]["dead_pct"].is_null());
    assert_eq!(v["series"]["rows"].as_array().unwrap().len(), 3);
    let (_, by_pool) = w
        .get(&format!("/api/community/facts/base-rates/{pool}"), None)
        .await;
    assert_eq!(by_pool["words"], v["words"]);

    // Fewer than the minimum: counts only, said so.
    w.set("community.facts.min_sample", json!(30)).await;
    let (_, few) = w
        .get(&format!("/api/community/facts/base-rates/{pool}?x=1"), None)
        .await;
    assert_eq!(few["too_few"], true);
    assert!(few["outcomes"][0]["dead_pct"].is_null());
    assert_eq!(few["outcomes"][0]["too_few"], true);
    assert_eq!(
        few["words"],
        "Only 25 past graduates like it so far, too few for percentages: 20 of the 25 looked at 24 hours were dead then."
    );
    assert!(few["series"].is_null());
    w.set("community.facts.min_sample", json!(20)).await;

    // Not a graduate: nothing to say, said so; a bad address and the
    // community's own coin are refused.
    let (s, v) = w
        .get(
            &format!("/api/community/facts/base-rates/{}", addr(55, 55)),
            None,
        )
        .await;
    assert_eq!((s, v["found"].clone()), (200, json!(false)));
    assert!(
        v["words"]
            .as_str()
            .unwrap()
            .starts_with("Base rates are for coins the brain saw graduate")
    );
    let (s, v) = w.get("/api/community/facts/base-rates/nope", None).await;
    assert_eq!((s, v["code"].clone()), (400, json!("bad_address")));
    let (s, v) = w
        .get(
            &format!("/api/community/facts/base-rates/{}", w.c.cfg.mint),
            None,
        )
        .await;
    assert_eq!((s, v["code"].clone()), (422, json!("own_coin")));

    // Ask: the model reads the lookup and draws the chart from it.
    let kp = w.holder(1, 100_000_000);
    let cookie = w.login(&kp).await;
    w.ai.push(tools_reply(&[("t1", "base_rates", json!({"coin": mint}))]));
    w.ai.push(Reply::text(
        "Of 25 past graduates like it, 80% were dead (under 10% of their starting SOL) at 24 hours [e2].\n\n```chart\n{\"type\": \"bar\", \"from\": \"e2\", \"title\": \"Past graduates like it\"}\n```",
    ));
    let (ev, _) = w
        .ask(&cookie, "What usually happens to coins like $LIKE?")
        .await;
    let a = answer_of(&ev);
    assert_eq!(a["flagged"], json!([]), "{a}");
    assert!(a["held_back"].is_null(), "{a}");
    // e1 is the coin the question names, found before the first call.
    assert_eq!(a["evidence"][0]["label"], "Coins matching LIKE");
    assert_eq!(a["evidence"][1]["kind"], "coin");
    assert_eq!(a["evidence"][1]["ref"], pool);
    assert_eq!(a["evidence"][1]["label"], "Past graduates like $LIKE");
    let ch = &a["charts"][0];
    assert_eq!(ch["type"], "bar");
    assert_eq!(ch["stacked"], true);
    assert_eq!(ch["unit"], "pct");
    assert_eq!(ch["data"][0]["dead"], 80.0);
    let steps: Vec<&str> = ev
        .iter()
        .filter(|(n, _)| n == "step")
        .filter_map(|(_, v)| v["text"].as_str())
        .collect();
    assert!(
        steps.contains(&"Finding past graduates like this coin"),
        "{steps:?}"
    );
    // What it can answer lists the lookups, and the suggestions ask them.
    let (_, info) = w.get("/api/community/ask", Some(&cookie)).await;
    let can = info["capabilities"]["can"].to_string();
    assert!(can.contains("What happened to past graduates like a coin"));
    let sug = info["suggested"].to_string();
    assert!(sug.contains("What usually happens to coins like"), "{sug}");
    assert!(
        sug.contains("How did my trades do against the base rate?"),
        "{sug}"
    );
}

// ---- item 3: creators ----

#[tokio::test]
async fn creators_come_from_the_graduation_and_fill_in_from_stored_answers() {
    let Some(w) = world().await else { return };
    // The real graduation of 18 Dec 2026, read as the chain watch reads it.
    w.c.set_now(Some(Utc.timestamp_opt(1_797_607_320 + 30, 0).unwrap()));
    w.script.answer(
        "getTransaction",
        G_SIG,
        fixture("graduation-tx.json")["result"].clone(),
    );
    w.script.answer(
        "getAccountInfo",
        G_MINT,
        fixture("graduation-mint.json")["result"].clone(),
    );
    let stored = graduations::graduate(&w.svc, &w.c, &w.reader, G_SIG, w.c.now())
        .await
        .unwrap();
    assert_eq!(stored, Some(true));
    let cp = live::graduation_in(&fixture("graduation-tx.json")["result"]).unwrap();
    let row = mb_store::community_facts::creator_of(w.pg(), G_MINT)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.creator, cp.coin_creator);
    assert_eq!(row.source, "graduation");
    assert_eq!(row.pool.as_deref(), Some(G_POOL));

    // Forgotten, it comes back from the stored transaction (no Solana read).
    sqlx::query("DELETE FROM community_coin_creators")
        .execute(w.pg())
        .await
        .unwrap();
    let before = w.script.calls("getTransaction").len();
    // A coin whose first buyers were traced: its first payer.
    let traced = addr(60, 11);
    sqlx::query(
        "INSERT INTO community_origins (mint, state, wallet, requested_at, done_at, result)
         VALUES ($1, 'done', 'someone', $2, $2, $3)",
    )
    .bind(&traced)
    .bind(w.c.now())
    .bind(json!({"found": true, "creator": addr(61, 3), "top_buyers": []}))
    .execute(w.pg())
    .await
    .unwrap();
    let (g, t) = creators::backfill(&w.svc, w.c.now()).await.unwrap();
    assert_eq!((g, t), (1, 1));
    assert_eq!(w.script.calls("getTransaction").len(), before);
    assert_eq!(
        mb_store::community_facts::creator_of(w.pg(), G_MINT)
            .await
            .unwrap()
            .unwrap()
            .creator,
        cp.coin_creator
    );
    let o = mb_store::community_facts::creator_of(w.pg(), &traced)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (o.creator.as_str(), o.source.as_str()),
        (addr(61, 3).as_str(), "origins")
    );
    // A better source replaces a weaker one, never the other way.
    assert!(
        mb_store::community_facts::put_creator(
            w.pg(),
            &traced,
            &addr(62, 3),
            None,
            "curve",
            w.c.now(),
            None,
            w.c.now()
        )
        .await
        .unwrap()
    );
    assert!(
        !mb_store::community_facts::put_creator(
            w.pg(),
            &traced,
            &addr(63, 3),
            None,
            "origins",
            w.c.now(),
            None,
            w.c.now()
        )
        .await
        .unwrap()
    );

    // "Check a coin" of a coin still on its curve records the curve's creator
    // (the real curve of 19 Dec 2026), at no extra read.
    let curve_mint = "8MeA29diN798jN8iL6V34kV4wCkB7hacAm2cLfxFpump";
    let curve = check::bonding_curve(curve_mint).unwrap();
    w.script.answer(
        "getAccountInfo",
        curve_mint,
        fixture("check-curve-mint.json")["result"].clone(),
    );
    w.script.answer(
        "getMultipleAccounts",
        "",
        json!({"context": {"slot": 1}, "value": [null, null, null, null,
               fixture("check-curve-curve.json")["result"]["value"].clone()]}),
    );
    w.script.answer(
        "getTokenLargestAccounts",
        curve_mint,
        json!({"context": {"slot": 1}, "value": [{"address": "Dev", "amount": "30000000000000"}]}),
    );
    w.script
        .answer("getSignaturesForAddress", &curve, json!([]));
    w.ai.push(Reply::text(
        r#"{"take": "It is still on pump.fun's bonding curve."}"#,
    ));
    let r = check::check(&w.svc, &w.c, "1.2.3.4", curve_mint, None)
        .await
        .unwrap();
    assert_eq!(r["kind"], "curve");
    let row = mb_store::community_facts::creator_of(w.pg(), curve_mint)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (row.creator.as_str(), row.source.as_str()),
        ("72xrwt9zRyvmo2Kwf4snMRSQjDgW5gHqgFFKsrhcbkvd", "curve")
    );
}

#[tokio::test]
async fn a_creator_record_counts_the_creators_other_coins() {
    let Some(w) = world().await else { return };
    past(&w).await;
    let (pool, mint) = target(&w).await;
    let creator = addr(77, 3);
    let (s, v) = w
        .get(&format!("/api/community/facts/creator/{mint}"), None)
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        v["creator"],
        format!("{}…{}", &creator[..4], &creator[creator.len() - 4..])
    );
    assert_eq!(
        v["words"],
        "Besides this coin, the brain saw this creator make 6 other coins; 6 graduated, and 5 of those emptied within an hour (under 10% of the SOL it graduated with by the 1-hour look). At their latest look: 1 alive, 0 dying, 5 dead."
    );
    assert_eq!(v["coins_seen"], 7);
    assert_eq!(v["other_coins"]["emptied_within_an_hour"], 5);
    let mine: Vec<&Value> = v["coins"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["this_coin"] == true)
        .collect();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0]["coin"], "$LIKE");
    // The full creator address only as a chain link.
    assert!(v["links"].to_string().contains(&creator));
    assert!(!v["words"].as_str().unwrap().contains(&creator));
    let text = v["words"].as_str().unwrap().to_lowercase();
    assert!(!text.contains("scam") && !text.contains("rug"), "{text}");

    // In brief, for a verdict at graduation: the same counts, no reads.
    let (t, words) = creators::brief(&w.svc, &w.c, &creator, Some(&mint))
        .await
        .unwrap();
    assert_eq!(
        (t.coins, t.graduated, t.emptied_hour, t.alive),
        (6, 6, 5, 1)
    );
    assert_eq!(words, v["words"].as_str().unwrap());

    // By the creator's wallet: all seven, no coin singled out.
    let (_, cw) = w
        .get(&format!("/api/community/facts/creator/{creator}"), None)
        .await;
    assert_eq!(cw["asked_about"], "a creator's wallet");
    assert!(
        cw["words"]
            .as_str()
            .unwrap()
            .starts_with("The brain saw this wallet create 7 coins; 7 graduated")
    );

    // An unknown pump.fun coin: its curve read once, within the day's reads.
    let fresh = addr(88, 11);
    let curve = check::bonding_curve(&fresh).unwrap();
    let mut data = base64::engine::general_purpose::STANDARD
        .decode(
            fixture("check-curve-curve.json")["result"]["value"]["data"][0]
                .as_str()
                .unwrap(),
        )
        .unwrap();
    let maker = addr(66, 3);
    data[49..81].copy_from_slice(&bs58::decode(&maker).into_vec().unwrap());
    w.script.answer(
        "getAccountInfo",
        &curve,
        json!({"context": {"slot": 1}, "value": {"data": [base64::engine::general_purpose::STANDARD.encode(&data), "base64"],
               "owner": check::PUMP_PROGRAM, "lamports": 1, "executable": false}}),
    );
    w.set("community.facts.creator_reads_per_day", json!(1))
        .await;
    let (s, v) = w
        .get(&format!("/api/community/facts/creator/{fresh}"), None)
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["creator_from"], "named in its pump.fun bonding curve");
    assert_eq!(
        v["words"],
        "The brain hasn't seen this creator make any other coin."
    );
    let row = mb_store::community_facts::creator_of(w.pg(), &fresh)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (row.creator.as_str(), row.source.as_str()),
        (maker.as_str(), "curve")
    );
    // Known now: no second read. Another unknown coin: past the day's reads.
    let (s, _) = w
        .get(&format!("/api/community/facts/creator/{fresh}"), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(w.script.calls("getAccountInfo").len(), 1);
    let (s, v) = w
        .get(
            &format!("/api/community/facts/creator/{}", addr(89, 11)),
            None,
        )
        .await;
    assert_eq!((s, v["code"].clone()), (429, json!("limit")));
    assert!(v["resets_at"].is_i64());

    // Ask: creator_record by the coin's pool, the creator linked under it.
    let kp = w.holder(1, 100_000_000);
    let cookie = w.login(&kp).await;
    w.ai.push(tools_reply(&[(
        "t1",
        "creator_record",
        json!({"coin": pool}),
    )]));
    w.ai.push(Reply::text(
        "Besides $LIKE, the brain saw its creator make 6 other coins; 5 of those emptied within an hour [e2].",
    ));
    let (ev, _) = w
        .ask(
            &cookie,
            "Who created $LIKE, and how did their other coins do?",
        )
        .await;
    let a = answer_of(&ev);
    assert_eq!(a["flagged"], json!([]), "{a}");
    assert_eq!(a["evidence"][1]["label"], "Who created $LIKE");
    let links = a["evidence"][1]["links"].to_string();
    assert!(links.contains(&creator), "{links}");
}

#[tokio::test]
async fn a_wallet_record_shows_its_first_minute_buys_and_who_buys_alongside() {
    let Some(w) = world().await else { return };
    past(&w).await;
    let (me, pal, funder) = (addr(40, 4), addr(41, 4), addr(42, 4));
    let traced = |mint: &str, buyers: Value| {
        sqlx::query(
            "INSERT INTO community_origins (mint, state, wallet, requested_at, done_at, result)
             VALUES ($1, 'done', 'someone', $2, $2, $3)",
        )
        .bind(mint.to_string())
        .bind(t0() - Span::days(1))
        .bind(json!({"found": true, "creator": addr(43, 4), "top_buyers": buyers}))
    };
    let coins: Vec<String> = (1..=3u8).map(|i| addr(i, 11)).collect();
    for (i, m) in coins.iter().enumerate() {
        traced(
            m,
            json!([
                {"wallet": me, "bought_pct": 4.0, "slots_after_creation": if i == 0 { 1 } else { 9 }, "funded_by": funder, "funding_known": true},
                {"wallet": pal, "bought_pct": 3.0, "slots_after_creation": 2, "funded_by": funder, "funding_known": true},
            ]),
        )
        .execute(w.pg())
        .await
        .unwrap();
    }
    let (s, v) = w
        .get(&format!("/api/community/facts/wallet/{me}"), None)
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["found"], true);
    assert_eq!(v["first_minute_buys_total"], 3);
    assert_eq!(v["snipes"], 1);
    assert_eq!(v["bought_alongside"][0]["coins"], 3);
    assert!(
        v["first_minute_buys"][0]["coin"]
            .as_str()
            .unwrap()
            .starts_with('$')
    );
    let words = v["words"].as_str().unwrap();
    assert!(words.contains("It bought in the first minute of 3 coins whose first buyers the brain traced, 1 of them in the first 3 slots (a sniper's buy)."), "{words}");
    assert!(
        words.contains("1 other wallet bought in the first minute of 2 or more of the same coins."),
        "{words}"
    );
    // The funder sent the first SOL to them: Ask's lookup says so; the open
    // route, which anyone can point at any wallet, doesn't (TM-58).
    let (_, f) = w
        .get(&format!("/api/community/facts/wallet/{funder}"), None)
        .await;
    assert!(f.get("funded_first_buyers").is_none(), "{f}");
    assert!(
        !f["words"].as_str().unwrap().contains("sent the first SOL"),
        "{f}"
    );
    assert!(v.get("funded_first_buyers").is_none());
    let a = mb_service::community::facts::creators::wallet_record(&w.svc, &w.c, &funder, false)
        .await
        .unwrap();
    assert!(
        a.body["words"].as_str().unwrap().contains(
            "It sent the first SOL to 2 wallets among the first buyers of 3 traced coins."
        ),
        "{}",
        a.body
    );
    assert_eq!(a.body["funded_first_buyers"].as_array().unwrap().len(), 3);
    // Nothing known about a wallet: said so.
    let (_, n) = w
        .get(
            &format!("/api/community/facts/wallet/{}", addr(44, 4)),
            None,
        )
        .await;
    assert_eq!(n["found"], false);
    assert!(
        n["words"]
            .as_str()
            .unwrap()
            .contains("hasn't seen this wallet create any coin")
    );
    // Wallets only shortened in the words.
    assert!(!v["bought_alongside"].to_string().contains(&pal));
}

// ---- item 5: exit math ----

fn b64(d: &[u8]) -> Value {
    json!([
        base64::engine::general_purpose::STANDARD.encode(d),
        "base64"
    ])
}

fn put(d: &mut [u8], o: usize, k: &str) {
    d[o..o + 32].copy_from_slice(&bs58::decode(k).into_vec().unwrap());
}

/// PumpSwap's accounts for `mint`'s canonical pool: the pool, its vaults
/// (`base`, `quote` raw), the mint (1B supply), the fee config (mainnet's)
/// and no global config.
fn pool_accounts(pool: &str, mint: &str, base: u64, quote: u64) -> Value {
    let authority = mb_chain::pumpswap::ix::pump_pool_authority(&mint.parse().unwrap()).to_string();
    let mut p = vec![0u8; 300];
    p[..8].copy_from_slice(&[0xf1, 0x9a, 0x6d, 0x04, 0x11, 0xb1, 0x6d, 0xbc]);
    put(&mut p, 11, &authority);
    put(&mut p, 43, mint);
    put(&mut p, 75, WSOL);
    put(&mut p, 107, &addr(5, 5));
    put(&mut p, 139, &live::ata(pool, TOKEN_2022, mint).unwrap());
    put(
        &mut p,
        171,
        &live::ata(pool, live::TOKEN_PROGRAM, WSOL).unwrap(),
    );
    put(&mut p, 211, &addr(77, 3));
    let tok = |amount: u64| {
        let mut d = vec![0u8; 165];
        d[64..72].copy_from_slice(&amount.to_le_bytes());
        json!({"data": b64(&d), "owner": TOKEN_2022, "lamports": 2039280, "executable": false})
    };
    let mut m = vec![0u8; 82];
    m[36..44].copy_from_slice(&1_000_000_000_000_000u64.to_le_bytes());
    m[44] = 6;
    let fee = base64::engine::general_purpose::STANDARD
        .decode(
            std::fs::read_to_string(format!(
                "{}/../perceive/tests/fixtures/pumpswap_fee_config.b64",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap()
            .trim(),
        )
        .unwrap();
    json!({"context": {"slot": 4242}, "value": [
        {"data": b64(&p), "owner": PUMPSWAP, "lamports": 1, "executable": false},
        tok(base), tok(quote),
        {"data": b64(&m), "owner": TOKEN_2022, "lamports": 1, "executable": false},
        {"data": b64(&fee), "owner": "pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ", "lamports": 1, "executable": false},
        null,
    ]})
}

#[tokio::test]
async fn exit_math_reads_live_reserves_once_and_says_what_a_sale_would_do() {
    let Some(w) = world().await else { return };
    let (pool, mint) = target(&w).await;
    // 200M tokens and 100 SOL in the pool; 120 SOL an hour ago.
    w.script.answer(
        "getMultipleAccounts",
        "",
        pool_accounts(&pool, &mint, 200_000_000 * TOKENS, 100_000_000_000),
    );
    sqlx::query(
        "INSERT INTO pool_reserves (pool, event_time, available_at, slot, base_raw, quote_raw) VALUES ($1, $2, $2, 1, 190000000000000, 120000000000)",
    )
    .bind(&pool)
    .bind(t0() - Span::minutes(61))
    .execute(w.pg())
    .await
    .unwrap();
    let (s, v) = w
        .get(
            &format!("/api/community/facts/exit/{mint}?tokens=10000000"),
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["coin"], "$LIKE");
    assert_eq!(v["pool_sol"], 100.0);
    assert_eq!(v["reused"], false);
    let sale = &v["sales"][0];
    assert_eq!(sale["tokens_words"], "10M");
    // The same sale through the program's math with the fee config's tier.
    let fee = mb_perceive::solana::pumpswap::decode_fee_config(
        &base64::engine::general_purpose::STANDARD
            .decode(
                pool_accounts(&pool, &mint, 1, 1)["value"][4]["data"][0]
                    .as_str()
                    .unwrap(),
            )
            .unwrap(),
    )
    .unwrap();
    let tier = fee
        .tier(mb_perceive::solana::pumpswap::market_cap(
            200_000_000 * TOKENS,
            100_000_000_000,
            1_000_000_000 * TOKENS,
        ))
        .unwrap();
    assert_eq!(v["fees_pct"], tier.total_bps() as f64 / 100.0);
    assert_eq!(v["fees_from"], "PumpSwap's fee for a pool this size");
    let words = sale["words"].as_str().unwrap();
    assert!(
        words.starts_with("selling 10M tokens now would return about "),
        "{words}"
    );
    assert!(words.contains(" SOL and move the price down "), "{words}");
    assert!(sale["price_move_pct"].as_f64().unwrap() < -9.0);
    assert!(
        v["before_price_halves"]["words"]
            .as_str()
            .unwrap()
            .ends_with("before the price halves")
    );
    assert_eq!(
        v["last_hour"]["words"],
        "The pool's SOL went from 120 to 100 over the last hour (-16.7%)."
    );
    // Stored as evidence (the pool's public accounts).
    assert!(w.public_evidence().await.contains("getMultipleAccounts"));

    // Reused for 10 seconds: one read for many asks; a few sizes without an amount.
    let (_, again) = w
        .get(&format!("/api/community/facts/exit/{pool}"), None)
        .await;
    assert_eq!(again["reused"], true);
    assert_eq!(again["sales"].as_array().unwrap().len(), 3);
    assert_eq!(w.script.calls("getMultipleAccounts").len(), 1);

    // More than the supply, or nothing: said plainly.
    let (_, big) = w
        .get(
            &format!("/api/community/facts/exit/{pool}?tokens=5000000000"),
            None,
        )
        .await;
    assert_eq!(big["found"], false);
    assert!(
        big["words"]
            .as_str()
            .unwrap()
            .starts_with("That's more than all")
    );

    // The day's live reads are capped.
    w.set("community.facts.exit_reads_per_day", json!(1)).await;
    w.c.facts.forget();
    let (s, capped) = w
        .get(&format!("/api/community/facts/exit/{pool}"), None)
        .await;
    assert_eq!((s, capped["code"].clone()), (429, json!("limit")));
    w.set("community.facts.exit_reads_per_day", json!(100))
        .await;

    // A share of a holding needs the signed-in wallet; read, never stored
    // where the public evidence routes serve it.
    let (s, v) = w
        .get(&format!("/api/community/facts/exit/{pool}?pct=50"), None)
        .await;
    assert_eq!((s, v["code"].clone()), (401, json!("signed_out")));
    let kp = w.holder(3, 100_000_000);
    let me = kp.pubkey().to_string();
    let cookie = w.login(&kp).await;
    w.script.answer(
        "getTokenAccountsByOwner",
        &me,
        json!({"context": {"slot": 1}, "value": [{"pubkey": addr(9, 9), "account": {"data": {"parsed": {"info": {
            "mint": mint, "owner": me, "tokenAmount": {"amount": "20000000000000", "decimals": 6}}}}}}]}),
    );
    let (s, v) = w
        .get(
            &format!("/api/community/facts/exit/{pool}?pct=50"),
            Some(&cookie),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["sales"][0]["what"], "50% of your holding");
    assert_eq!(v["sales"][0]["tokens_words"], "10M");
    assert!(
        !w.public_evidence().await.contains(&me),
        "the wallet is never in public evidence"
    );

    // Ask: the words quoted, the evidence the coin's.
    w.ai.push(tools_reply(&[(
        "t1",
        "exit_math",
        json!({"coin": pool, "tokens": 10000000}),
    )]));
    w.ai.push(Reply::text(&format!("For $LIKE, {words} [e1].")));
    let (ev, _) = w
        .ask(&cookie, "What would selling 10M $LIKE return right now?")
        .await;
    let a = answer_of(&ev);
    assert_eq!(a["flagged"], json!([]), "{a}");
    assert!(a["held_back"].is_null(), "{a}");
    assert_eq!(a["evidence"][0]["ref"], pool);
}

/// Wallets' own trades are pruned after 2 days by the hourly job, even
/// when nobody reads trades (threat model TM-59).
#[tokio::test]
async fn old_wallet_trades_are_pruned_without_a_read() {
    let Some(w) = world().await else { return };
    for (wallet, ago) in [("old-wallet", 3), ("new-wallet", 0)] {
        let at = t0() - Span::days(ago);
        sqlx::query(
            "INSERT INTO community_wallet_trades (wallet, day, reads, at) VALUES ($1, $2, 1, $3)",
        )
        .bind(wallet)
        .bind(at.date_naive())
        .bind(at)
        .execute(w.pg())
        .await
        .unwrap();
    }
    assert_eq!(facts::prune(&w.svc, t0()).await.unwrap(), 1);
    let left: Vec<String> = sqlx::query_scalar("SELECT wallet FROM community_wallet_trades")
        .fetch_all(w.pg())
        .await
        .unwrap();
    assert_eq!(left, vec!["new-wallet".to_string()]);
}

/// Your own trades go by the stake as it stands now, not by the day's
/// allowance: a wallet that unstaked since is refused (SEC-G6).
#[tokio::test]
async fn your_trades_need_a_stake_that_stands_now() {
    let Some(w) = world().await else { return };
    let kp = w.staker(6, 100_000_000).await;
    let cookie = w.login(&kp).await;
    // Unstaked since today's allowance was fixed.
    w.fake.set_account(
        &addr(6, 77),
        STAKE_PROGRAM,
        stake_entry_bytes(&addr(7, 1), &kp.pubkey().to_string(), 0),
    );
    w.c.forget_cache();
    let r = w
        .post("/api/community/facts/me/trades", Some(&cookie), json!({}))
        .await;
    assert_eq!(r.status(), 403);
    assert_eq!(r.json::<Value>().await.unwrap()["code"], "needs_stake");
    assert!(w.script.calls("getSignaturesForAddress").is_empty());
}

/// An address whose bonding curve names no creator isn't read again for a
/// while (SEC-G4).
#[tokio::test]
async fn a_creator_miss_isnt_read_again_soon() {
    let Some(w) = world().await else { return };
    let none = addr(87, 11);
    let curve = check::bonding_curve(&none).unwrap();
    w.script.answer(
        "getAccountInfo",
        &curve,
        json!({"context": {"slot": 1}, "value": null}),
    );
    let now = w.c.now();
    for _ in 0..3 {
        let r = mb_service::community::facts::creators::creator_for(&w.svc, &w.c, &none, now)
            .await
            .unwrap();
        assert!(r.is_none());
    }
    assert_eq!(w.script.calls("getAccountInfo").len(), 1, "read once");
}

/// A holder's own holding is read at most once a minute for that wallet,
/// within a per-wallet and a site cap of its own (threat model TM-48).
#[tokio::test]
async fn a_holding_is_reused_for_its_wallet_and_capped_per_wallet() {
    let Some(w) = world().await else { return };
    let (pool, mint) = target(&w).await;
    w.script.answer(
        "getMultipleAccounts",
        "",
        pool_accounts(&pool, &mint, 200_000_000 * TOKENS, 100_000_000_000),
    );
    let holding = |me: &str| {
        json!({"context": {"slot": 1}, "value": [{"pubkey": addr(9, 9), "account": {"data": {"parsed": {"info": {
            "mint": mint, "owner": me, "tokenAmount": {"amount": "20000000000000", "decimals": 6}}}}}}]})
    };
    let kp = w.holder(3, 100_000_000);
    let me = kp.pubkey().to_string();
    let cookie = w.login(&kp).await;
    w.script
        .answer("getTokenAccountsByOwner", &me, holding(&me));
    let url = format!("/api/community/facts/exit/{pool}?pct=50");
    for _ in 0..2 {
        let (s, v) = w.get(&url, Some(&cookie)).await;
        assert_eq!(s, 200, "{v}");
        assert_eq!(v["sales"][0]["tokens_words"], "10M");
    }
    assert_eq!(
        w.script.calls("getTokenAccountsByOwner").len(),
        1,
        "read once, reused for the same wallet"
    );
    // One read a day for this wallet: the next fresh read is refused.
    w.set("community.facts.holding_reads_per_wallet", json!(1))
        .await;
    w.c.facts.forget();
    let (s, v) = w.get(&url, Some(&cookie)).await;
    assert_eq!((s, v["code"].clone()), (429, json!("limit")), "{v}");
    assert_eq!(w.script.calls("getTokenAccountsByOwner").len(), 1);
    // Another wallet has its own count, and the site's cap is its own too.
    let kp2 = w.holder(4, 100_000_000);
    let other = kp2.pubkey().to_string();
    let cookie2 = w.login(&kp2).await;
    w.script
        .answer("getTokenAccountsByOwner", &other, holding(&other));
    let (s, v) = w.get(&url, Some(&cookie2)).await;
    assert_eq!(s, 200, "{v}");
    w.set("community.facts.holding_reads_per_wallet", json!(20))
        .await;
    w.set("community.facts.holding_reads_per_day", json!(2))
        .await;
    w.c.facts.forget();
    let (s, v) = w.get(&url, Some(&cookie2)).await;
    assert_eq!((s, v["code"].clone()), (429, json!("limit")), "{v}");
}

// ---- item 8: your trades ----

/// A PumpSwap trade of `wallet`'s in `pool` (its coin `mint`): `sol` SOL
/// out of the wallet (a buy, tokens in) or into it (a sell, tokens out).
fn trade_tx(
    wallet: &str,
    pool: &str,
    mint: &str,
    at: DateTime<Utc>,
    buy: bool,
    tokens: u64,
    sol: f64,
) -> Value {
    let lamports = (sol * 1e9) as i64;
    let start: i64 = 5_000_000_000;
    let (pre_sol, post_sol) = if buy {
        (start, start - lamports)
    } else {
        (start, start + lamports)
    };
    let (pre_t, post_t) = if buy { (0, tokens) } else { (tokens, 0) };
    json!({"blockTime": at.timestamp(), "slot": 9, "meta": {"err": null,
        "preBalances": [pre_sol, 1, 1], "postBalances": [post_sol, 1, 1],
        "preTokenBalances": [{"accountIndex": 3, "mint": mint, "owner": wallet, "uiTokenAmount": {"amount": pre_t.to_string()}}],
        "postTokenBalances": [{"accountIndex": 3, "mint": mint, "owner": wallet, "uiTokenAmount": {"amount": post_t.to_string()}}]},
        "transaction": {"message": {"accountKeys": [wallet, pool, PUMPSWAP]}}})
}

/// Your trades read from version-1 transactions (SIMD-0385), which the
/// scripted reader refuses, as a node does, to a request asking for less:
/// the buy and the sell both sent as version 1, read and counted (before,
/// one such transaction failed the whole read).
#[tokio::test]
async fn your_trades_are_read_from_version_1_transactions() {
    let Some(w) = world().await else { return };
    past(&w).await;
    let (pool, mint) = (addr(92, 10), addr(92, 11));
    let at = t0() - Span::hours(8);
    w.graduate(
        &pool,
        &mint,
        "VONE",
        at,
        &[
            ("15m", 15, 170.0, 10.0, 205),
            ("1h", 60, 2.0, 10.0, 400),
            ("6h", 360, 1.0, 10.0, 450),
        ],
    )
    .await;
    w.screen(&pool, at + Span::minutes(15), false).await;
    let kp = w.staker(6, 100_000_000).await;
    let me = kp.pubkey().to_string();
    let cookie = w.login(&kp).await;
    let (b, s) = (sig(11, 1), sig(12, 1));
    w.script.answer(
        "getSignaturesForAddress",
        &me,
        json!([
            {"signature": s, "err": null, "blockTime": (at + Span::minutes(50)).timestamp(), "slot": 3},
            {"signature": b, "err": null, "blockTime": (at + Span::minutes(20)).timestamp(), "slot": 1},
        ]),
    );
    for (sg, buy, sol, mins) in [(&b, true, 0.5, 20), (&s, false, 0.2, 50)] {
        let tx = trade_tx(
            &me,
            &pool,
            &mint,
            at + Span::minutes(mins),
            buy,
            10_000_000 * TOKENS,
            sol,
        );
        w.script
            .answer("getTransaction", sg, mb_fakes::fixtures::as_version_1(&tx));
    }
    let r = w
        .post("/api/community/facts/me/trades", Some(&cookie), json!({}))
        .await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["found"], true, "{v}");
    assert_eq!(v["transactions_read"], 2);
    let c = &v["coins"][0];
    assert_eq!(c["coin"], "$VONE");
    assert_eq!(
        (c["buys"].as_i64(), c["sells"].as_i64()),
        (Some(1), Some(1))
    );
    assert_eq!(
        (c["sol_in"].clone(), c["sol_out"].clone()),
        (json!(0.5), json!(0.2))
    );
    for p in w.script.calls("getTransaction") {
        assert_eq!(
            p[1]["maxSupportedTransactionVersion"],
            mb_types::MAX_TX_VERSION
        );
    }
}

#[tokio::test]
async fn your_trades_are_read_for_stakers_only_set_against_the_base_rate_and_kept_private() {
    let Some(w) = world().await else { return };
    let grads = past(&w).await;
    // A coin graduated 8 hours ago, bought 20 minutes in and sold at 50;
    // dead at its 1-hour and 6-hour looks.
    let (pool, mint) = (addr(91, 10), addr(91, 11));
    let at = t0() - Span::hours(8);
    w.graduate(
        &pool,
        &mint,
        "TRAD",
        at,
        &[
            ("15m", 15, 170.0, 10.0, 205),
            ("1h", 60, 2.0, 10.0, 400),
            ("6h", 360, 1.0, 10.0, 450),
        ],
    )
    .await;
    w.screen(&pool, at + Span::minutes(15), false).await;

    let kp = w.staker(4, 100_000_000).await;
    let me = kp.pubkey().to_string();
    let cookie = w.login(&kp).await;
    let (b, s, other) = (sig(1, 1), sig(2, 1), sig(3, 1));
    w.script.answer(
        "getSignaturesForAddress",
        &me,
        json!([
            {"signature": s, "err": null, "blockTime": (at + Span::minutes(50)).timestamp(), "slot": 3},
            {"signature": other, "err": null, "blockTime": (at + Span::minutes(30)).timestamp(), "slot": 2},
            {"signature": b, "err": null, "blockTime": (at + Span::minutes(20)).timestamp(), "slot": 1},
            {"signature": sig(4, 1), "err": {"x": 1}, "blockTime": (at + Span::minutes(10)).timestamp(), "slot": 1},
        ]),
    );
    w.script.answer(
        "getTransaction",
        &b,
        trade_tx(
            &me,
            &pool,
            &mint,
            at + Span::minutes(20),
            true,
            10_000_000 * TOKENS,
            0.5,
        ),
    );
    w.script.answer(
        "getTransaction",
        &s,
        trade_tx(
            &me,
            &pool,
            &mint,
            at + Span::minutes(50),
            false,
            10_000_000 * TOKENS,
            0.2,
        ),
    );
    // A trade in a coin the brain didn't see graduate: not counted.
    w.script.answer(
        "getTransaction",
        &other,
        trade_tx(
            &me,
            &addr(99, 10),
            &addr(99, 11),
            at + Span::minutes(30),
            true,
            5,
            0.1,
        ),
    );

    // Signed out, or not staking: refused; nothing read.
    let (s0, v) = w.get("/api/community/facts/me/trades", None).await;
    assert_eq!((s0, v["code"].clone()), (401, json!("signed_out")));
    let holder = w.holder(5, 100_000_000);
    let hc = w.login(&holder).await;
    let r = w
        .post("/api/community/facts/me/trades", Some(&hc), json!({}))
        .await;
    assert_eq!(r.status(), 403);
    assert_eq!(r.json::<Value>().await.unwrap()["code"], "needs_stake");
    assert!(w.script.calls("getSignaturesForAddress").is_empty());

    // Before a read: nothing read today, reads left.
    let (_, v) = w.get("/api/community/facts/me/trades", Some(&cookie)).await;
    assert_eq!(
        (v["read"].clone(), v["reads_left"].clone()),
        (json!(false), json!(3))
    );

    // Read now.
    let r = w
        .post("/api/community/facts/me/trades", Some(&cookie), json!({}))
        .await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["found"], true, "{v}");
    assert_eq!(v["transactions_read"], 3, "the failed one isn't read");
    let c = &v["coins"][0];
    assert_eq!(c["coin"], "$TRAD");
    assert_eq!(
        (c["buys"].as_i64(), c["sells"].as_i64()),
        (Some(1), Some(1))
    );
    assert_eq!(c["sol_in"], 0.5);
    assert_eq!(c["sol_out"], 0.2);
    assert_eq!(c["first_buy_minutes_after_graduation"], 20);
    // The base rate as it stood at the buy: the 25 past graduates.
    let br = &c["base_rate_when_bought"];
    assert_eq!(br["lookalikes"], 25);
    assert_eq!(br["matched_at"], "15-minute");
    assert_eq!(
        br["words"],
        "Of 25 past graduates like it, 80% were dead (under 10% of their starting SOL) at 24 hours."
    );
    // What happened after the buy.
    assert_eq!(
        c["after_the_buy"][0],
        json!({"at": "1 hour", "state": "dead", "kept_pct": 2.4})
    );
    assert_eq!(v["reads_left"], 2);
    assert_eq!(
        v["words"],
        "The brain found 2 PumpSwap trades in 1 coin it saw graduate, in your wallet's latest 3 transactions: 0.5 SOL in and 0.2 SOL out across them; in 0 of them more SOL came back than went in."
    );
    let text = v.to_string().to_lowercase();
    for bad in [
        "good trade",
        "bad trade",
        "mistake",
        "should have",
        "you should",
    ] {
        assert!(!text.contains(bad), "{bad}");
    }

    // Reused within 10 minutes; GET never reads; a coin filter.
    let r = w
        .post("/api/community/facts/me/trades", Some(&cookie), json!({}))
        .await;
    assert_eq!(r.json::<Value>().await.unwrap()["fresh"], true);
    assert_eq!(w.script.calls("getSignaturesForAddress").len(), 1);
    let (_, one) = w
        .get(
            &format!("/api/community/facts/me/trades?coin={}", grads[0].1),
            Some(&cookie),
        )
        .await;
    assert_eq!(one["coins"], json!([]));
    let (_, mine) = w
        .get(
            &format!("/api/community/facts/me/trades?coin={mint}"),
            Some(&cookie),
        )
        .await;
    assert_eq!(mine["coins"].as_array().unwrap().len(), 1);

    // Past the wallet's reads: the last read, said so.
    w.set("community.facts.trades_reads_per_day", json!(1))
        .await;
    w.c.set_now(Some(t0() + Span::minutes(30)));
    let r = w
        .post("/api/community/facts/me/trades", Some(&cookie), json!({}))
        .await;
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["capped"], true, "{v}");
    assert_eq!(w.script.calls("getSignaturesForAddress").len(), 1);
    w.set("community.facts.trades_reads_per_day", json!(3))
        .await;

    // Ask: the holder's own trades, the evidence about the wallet with no
    // reference; the wallet in no stream, and nowhere the public evidence
    // routes serve.
    w.c.set_now(Some(t0() + Span::hours(1)));
    w.ai.push(tools_reply(&[("t1", "my_trades", json!({}))]));
    w.ai.push(Reply::text(
        "You first bought $TRAD 20 minutes after it graduated [e1].",
    ));
    let (ev, raw) = w
        .ask(&cookie, "How did my trades do against the base rate?")
        .await;
    let a = answer_of(&ev);
    assert_eq!(a["evidence"][0]["kind"], "wallet");
    assert!(a["evidence"][0]["ref"].is_null());
    assert!(!raw.contains(&me), "the wallet isn't in the stream");
    assert_eq!(
        w.script.calls("getSignaturesForAddress").len(),
        2,
        "a fresh read after 10 minutes"
    );
    let public = w.public_evidence().await;
    assert!(
        !public.contains(&me),
        "the wallet is never in public evidence"
    );
    assert!(!public.contains(&b), "nor its transactions");
    // Kept only for the wallet, and forgotten after two days.
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM community_wallet_trades")
        .fetch_one(w.pg())
        .await
        .unwrap();
    assert_eq!(kept, 1);
    let gone = mb_store::community_facts::prune_trades(w.pg(), t0() + Span::days(3))
        .await
        .unwrap();
    assert_eq!(gone, 1);
    // A lookup for a wallet that doesn't stake enough is refused.
    let miss = w
        .lookup(&holder.pubkey().to_string(), 0.0, "my_trades", json!({}))
        .await
        .unwrap_err();
    assert!(
        miss.words.contains("for holders who stake"),
        "{}",
        miss.words
    );
}

/// Opt-in, never in the default run: the real model asks each trader-facts
/// question once (`MB_ASK_REAL_MODEL=1`, `ANTHROPIC_API_KEY`) over the
/// made-up graduates, the chain scripted; prints every answer and checks
/// only that each was answered from the lookup it needs.
#[tokio::test]
#[ignore]
async fn real_model_answers_the_trader_facts_questions() {
    if std::env::var("MB_ASK_REAL_MODEL").as_deref() != Ok("1") {
        return;
    }
    let Some(w) = world().await else { return };
    past(&w).await;
    let (pool, mint) = target(&w).await;
    w.script.answer(
        "getMultipleAccounts",
        "",
        pool_accounts(&pool, &mint, 200_000_000 * TOKENS, 100_000_000_000),
    );
    let kp = w.staker(4, 100_000_000).await;
    let cookie = w.login(&kp).await;
    w.set("community.ask.daily_asks", json!(2000)).await;
    w.script.answer(
        "getSignaturesForAddress",
        &kp.pubkey().to_string(),
        json!([]),
    );
    let questions = [
        (
            format!("What usually happens to coins like {mint}?"),
            "base_rates",
        ),
        (
            format!("Who created {mint}, and how did their other coins do?"),
            "creator_record",
        ),
        (
            format!("What would selling 10M tokens of {pool} return right now?"),
            "exit_math",
        ),
        (
            "How did my trades do against the base rate?".to_string(),
            "my_trades",
        ),
    ];
    let mut all = vec![];
    for (q, want) in &questions {
        let (ev, _) = w.ask(&cookie, q).await;
        let a = ev
            .iter()
            .find(|(n, _)| n == "answer")
            .map(|(_, v)| v.clone())
            .unwrap_or(Value::Null);
        let used: Vec<String> = sqlx::query_scalar(
            "SELECT tool FROM community_ask_lookups WHERE turn = (SELECT max(id) FROM community_ask_turns) ORDER BY id",
        )
        .fetch_all(w.pg())
        .await
        .unwrap();
        println!(
            "\n=== {q}\nlookups: {used:?}\nheld_back: {}\nflagged: {}\n--- answer\n{}\ncharts: {}",
            a["held_back"],
            a["flagged"],
            a["text"].as_str().unwrap_or(""),
            a["charts"]
        );
        assert!(
            used.iter().any(|u| u == want),
            "{q}: wanted {want}, used {used:?}"
        );
        all.push(json!({"question": q, "lookups": used, "answer": a}));
    }
    let cost: f64 =
        sqlx::query_scalar("SELECT coalesce(sum(cost_usd), 0)::float8 FROM community_ask_turns")
            .fetch_one(w.pg())
            .await
            .unwrap();
    println!("\n=== cost: ${cost:.4} for {} asks", all.len());
    if let Ok(out) = std::env::var("MB_ASK_REAL_OUT") {
        std::fs::write(out, serde_json::to_vec_pretty(&all).unwrap()).unwrap();
    }
    let _ = facts::FORMAT;
    let _ = exit::FRESH;
}
