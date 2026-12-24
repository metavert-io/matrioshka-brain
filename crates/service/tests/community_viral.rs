//! Ask the Brain's viral lookups (and the panel's
//! suggested questions), against fakes and real mainnet answers: the
//! split-supply fact recorded on a look from the real holders' answer of
//! USQR's pool 51BDEh… (and 2X6Eqg…), the graduate screen failing it in
//! words, the "filled by few" fact, the same facts filled in on older looks
//! from their stored evidence; `graduation_report`, `emptied_pools`,
//! `filled_pools`, `screen_scorecard` and `graduate_movers` over the three
//! real graduates of 19 Dec 2026 and a few made-up ones; `my_bags` for the
//! signed-in wallet only, cached and capped; `coin_origins` from a scripted
//! chain, kept for good and capped; and asks through the scripted model
//! (the item 1 question word for word, today's rugs, roast my bags) with
//! their charts drawn from the lookups and chain links under the answer.
//! Needs MB_TEST_DATABASE_URL (each test makes and drops its own database).

use std::collections::HashSet;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{DateTime, TimeZone, Utc};
use mb_fakes::anthropic::{Block, Reply};
use mb_fakes::{FakeAnthropic, FakeSolana};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::chat::ChatConfig;
use mb_service::community::ask::{AskSettings, tools, viral};
use mb_service::community::http::router_with;
use mb_service::community::live::{self, LiveConfig, Reader, Script, Source};
use mb_service::community::{
    Community, Config, Network, TOKEN_2022, check, graduations, parse_exclude,
};
use mb_service::{Service, Status};
use mb_store::{NewEvidence, Store};
use serde_json::{Value, json};
use solana_keypair::Keypair;
use solana_signer::Signer;
use sqlx::Connection;

const OWNER: &str = "owner-token-for-viral-tests-0123456789abcdef";
const KEY: &str = "test-anthropic-key";
const ORIGIN: &str = "http://localhost:4361";
const TOKENS: u64 = 1_000_000;
const WSOL: &str = "So11111111111111111111111111111111111111112";
const USDC: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
const USQR: &str = "51BDEhaTxfvqtQRyT3cVrJfRyDLZQgNEQqEggD8o4eXp";
const USQR_MINT: &str = "31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump";
const X6: &str = "2X6EqgPu83k77Phq57NmKcsgjqMnAn3Rbqxa1mBb1HUm";
const CE: &str = "3cEenyqY4DD7ZhEv1FL2v1hrfULXi74cwwuivg2gRMHY";

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pviral_{n:x}");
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
    // The opt-in real-model run (`real_model_answers_the_viral_questions`).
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

    async fn json(&self, path: &str, cookie: Option<&str>) -> Value {
        let mut r = self.http.get(format!("{}{path}", self.url));
        if let Some(c) = cookie {
            r = r.header("cookie", c);
        }
        let r = r.send().await.unwrap();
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

    /// An ask's events, and the raw stream.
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

    /// Runs one lookup as an ask by `wallet` would.
    async fn lookup(
        &self,
        wallet: &str,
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
            staked: 0.0,
            stake_note: None,
        };
        tools::run(&mut cx, name, &input).await
    }

    async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
            .fetch_one(self.pg())
            .await
            .unwrap()
    }

    /// SOL at `usd` from the brain's Jupiter quotes, now.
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

    /// A graduate (85 SOL to start) and its looks: (stage, minutes after,
    /// SOL, base_raw, facts beside).
    async fn graduate(
        &self,
        pool: &str,
        mint: &str,
        symbol: &str,
        at: DateTime<Utc>,
        looks: &[(&str, i64, f64, f64)],
    ) {
        insert_graduation(
            self.pg(),
            pool,
            mint,
            symbol,
            at,
            84_990_359_056,
            206_900_000_000_000,
            "bv",
            "qv",
        )
        .await;
        for (stage, after, sol, base) in looks {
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
            .bind(at + chrono::Duration::minutes(*after))
            .bind(json!({"sol": sol, "sol_start": 84.99, "base_raw": format!("{base:.0}"), "trades": 900,
                         "trades_more": false, "top1_pct": 4.0, "top10_pct": 20.0, "minutes": after,
                         "split_checked": true, "split_accounts": null, "split_pct": null}))
            .execute(self.pg())
            .await
            .unwrap();
        }
    }

    async fn screen(&self, pool: &str, at: DateTime<Utc>, pass: bool, rules: Value) {
        sqlx::query(
            "INSERT INTO screens (pool, mint, at, config_hash, pass, rules, facts) VALUES ($1, 'm', $2, 'h', $3, $4, '{}')",
        )
        .bind(pool)
        .bind(at)
        .bind(pass)
        .bind(rules)
        .execute(self.pg())
        .await
        .unwrap();
    }

    /// The three real graduates of 19 Dec 2026 as production stored them,
    /// with the split facts `live::split_supply` finds in each look's real
    /// holders' answer, and their first checks.
    async fn real_graduates(&self) {
        let rows = fixture("viral-looks.json")["rows"]
            .as_array()
            .unwrap()
            .clone();
        let ts = |s: &str| {
            DateTime::parse_from_str(&format!("{s}00"), "%Y-%m-%d %H:%M:%S%.f%#z")
                .or_else(|_| DateTime::parse_from_str(&format!("{s}00"), "%Y-%m-%d %H:%M:%S%#z"))
                .unwrap()
                .with_timezone(&Utc)
        };
        let mut seen = HashSet::new();
        for r in &rows {
            let pool = r["pool"].as_str().unwrap();
            let grad = ts(r["graduated_at"].as_str().unwrap());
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
                    grad,
                    r["quote_raw"].as_str().unwrap().parse().unwrap(),
                    r["base_raw"].as_str().unwrap().parse().unwrap(),
                    r["base_vault"].as_str().unwrap(),
                    r["quote_vault"].as_str().unwrap(),
                )
                .await;
            }
            let stage = r["stage"].as_str().unwrap();
            let holders = fixture(&format!("viral-{}-{stage}-holders.json", &pool[..6]))["result"]
                ["value"]
                .clone();
            let supply: u64 = r["facts"]["supply"].as_str().unwrap().parse().unwrap();
            let mut facts = r["facts"].clone();
            graduations::split_facts(
                &mut facts,
                live::split_supply(&holders, supply, &[r["base_vault"].as_str().unwrap()]),
            );
            sqlx::query("INSERT INTO community_looks (pool, stage, at, facts, evidence) VALUES ($1, $2, $3, $4, $5)")
                .bind(pool)
                .bind(stage)
                .bind(ts(r["at"].as_str().unwrap()))
                .bind(&facts)
                .bind(&r["evidence"])
                .execute(self.pg())
                .await
                .unwrap();
        }
        let split = json!([{"rule": "split_supply", "pass": false, "reason": "about 2,000 wallets hold exactly the same amount: 99.7% of the coin", "read": {"split_pct": 99.7}}]);
        let holders = json!([{"rule": "holders", "pass": false, "reason": "the top 10 holders (not counting the pool) hold over 50% (or unknown)", "read": {"top10_ex_pool_pct": 99.7}}]);
        self.screen(USQR, ts("2026-12-19 02:32:28+"), false, split)
            .await;
        self.screen(X6, ts("2026-12-19 03:31:14+"), false, holders.clone())
            .await;
        self.screen(CE, ts("2026-12-19 07:19:29+"), false, holders)
            .await;
    }
}

#[allow(clippy::too_many_arguments)]
async fn insert_graduation(
    pg: &sqlx::PgPool,
    pool: &str,
    mint: &str,
    symbol: &str,
    at: DateTime<Utc>,
    quote_raw: i64,
    base_raw: i64,
    base_vault: &str,
    quote_vault: &str,
) {
    sqlx::query(
        "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, symbol, name, decimals,
            base_raw, quote_raw, base_vault, quote_vault, lp_mint, mint_facts)
         VALUES ($1, $2, $3, 1, $4, $5, $5, 6, $6, $7, $8, $9, $10,
                 '{\"mint_authority\": false, \"freeze_authority\": false, \"sell_blockers\": []}')",
    )
    .bind(pool)
    .bind(mint)
    .bind(format!("sig-{pool}"))
    .bind(at)
    .bind(symbol)
    .bind(base_raw)
    .bind(quote_raw)
    .bind(format!("{base_vault}-{pool}").chars().take(60).collect::<String>())
    .bind(format!("{quote_vault}-{pool}").chars().take(60).collect::<String>())
    .bind(format!("lp-{pool}"))
    .execute(pg)
    .await
    .unwrap();
    // The real vaults where they are known (the looks read them).
    if base_vault.len() >= 32 {
        sqlx::query(
            "UPDATE community_graduations SET base_vault = $2, quote_vault = $3 WHERE pool = $1",
        )
        .bind(pool)
        .bind(base_vault)
        .bind(quote_vault)
        .execute(pg)
        .await
        .unwrap();
    }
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

/// What the brain sent back for request `i`'s tool calls.
fn tool_results(ai: &FakeAnthropic, i: usize) -> Vec<Value> {
    let req = &ai.requests()[i];
    let last = req["messages"].as_array().unwrap().last().unwrap().clone();
    last["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| b["type"] == "tool_result")
        .cloned()
        .collect()
}

// ---- item 3: the split supply on a look and the graduate screen ----

/// USQR's pool 51BDEh… at its first look, from the real answers of 19 Dec
/// 2026: the largest-accounts read shows 19 accounts of exactly the same
/// balance beside the pool's vault, so the top holder reads 0.0%; the look
/// records about 2,000 such accounts holding 99.7%, the screen fails it in
/// words, and the pool filled from 85 to 5,068 SOL on 49 trades is "filled
/// by few". 2X6Eqg… at its first look (one wallet, 99.7%) isn't split but
/// fails the holders rule.
#[tokio::test]
async fn a_first_look_records_a_split_supply_and_the_screen_fails_it() {
    let Some(w) = world().await else { return };
    let rows = fixture("viral-looks.json")["rows"]
        .as_array()
        .unwrap()
        .clone();
    let cfg = LiveConfig {
        grad_every: Duration::from_secs(15),
        watch_every: Duration::from_secs(0),
        daily_credits: 30_000,
        takes_per_day: 0,
        check_takes_per_day: 0,
    };
    // 2X6Eqg… first: at USQR's first look it hadn't graduated yet.
    for (pool, prefix) in [(X6, "2X6Eqg"), (USQR, "51BDEh")] {
        let r = rows
            .iter()
            .find(|r| r["pool"] == pool && r["stage"] == "15m")
            .unwrap();
        let grad = DateTime::parse_from_str(
            &format!("{}00", r["graduated_at"].as_str().unwrap()),
            "%Y-%m-%d %H:%M:%S%#z",
        )
        .unwrap()
        .with_timezone(&Utc);
        insert_graduation(
            w.pg(),
            pool,
            r["mint"].as_str().unwrap(),
            "USQR",
            grad,
            r["quote_raw"].as_str().unwrap().parse().unwrap(),
            r["base_raw"].as_str().unwrap().parse().unwrap(),
            r["base_vault"].as_str().unwrap(),
            r["quote_vault"].as_str().unwrap(),
        )
        .await;
        let at = grad + chrono::Duration::seconds(15 * 60 + 9);
        w.c.set_now(Some(at));
        w.sol_price(at - chrono::Duration::seconds(5), 59.45).await;
        w.script.answer(
            "getMultipleAccounts",
            "",
            fixture(&format!("viral-{prefix}-15m-vaults.json"))["result"].clone(),
        );
        w.script.answer(
            "getTokenLargestAccounts",
            r["mint"].as_str().unwrap(),
            fixture(&format!("viral-{prefix}-15m-holders.json"))["result"].clone(),
        );
        w.script.answer(
            "getSignaturesForAddress",
            pool,
            fixture(&format!("viral-{prefix}-15m-sigs.json"))["result"].clone(),
        );
        graduations::looks_pass(&w.svc, &w.c, &w.reader, &cfg)
            .await
            .unwrap();
    }
    let facts: Value =
        sqlx::query_scalar("SELECT facts FROM community_looks WHERE pool = $1 AND stage = '15m'")
            .bind(USQR)
            .fetch_one(w.pg())
            .await
            .unwrap();
    assert_eq!(facts["sol"], 5068.04);
    assert_eq!(facts["trades"], 49);
    assert_eq!(facts["top1_pct"], 0.0);
    assert_eq!(facts["split_accounts"], 2000);
    assert_eq!(facts["split_pct"], 99.7);
    assert_eq!(facts["split_checked"], true);
    let (pass, rules, sfacts): (bool, Value, Value) =
        sqlx::query_as("SELECT pass, rules, facts FROM screens WHERE pool = $1")
            .bind(USQR)
            .fetch_one(w.pg())
            .await
            .unwrap();
    assert!(!pass);
    let split = rules
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["rule"] == "split_supply")
        .unwrap();
    assert_eq!(split["pass"], false);
    assert_eq!(
        split["reason"],
        "about 2,000 wallets hold exactly the same amount: 99.7% of the coin"
    );
    // The holders rule alone would have passed it (top 10: 0.5%).
    let holders = rules
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["rule"] == "holders")
        .unwrap();
    assert_eq!(holders["pass"], true);
    assert_eq!(sfacts["filled_by_few"]["value"], 1.0);
    assert!(
        sfacts["filled_by_few"]["note"]
            .as_str()
            .unwrap()
            .contains("from 85 to 5,068")
    );
    assert_eq!(sfacts["split_pct"]["value"], 99.7);
    // The coin card's words for it.
    let view = mb_service::community::mind::rules_view(&rules);
    let v = view.iter().find(|r| r["rule"] == "split_supply").unwrap();
    assert_eq!(v["label"], "Its supply isn't split into look-alike wallets");
    assert_eq!(
        v["why"],
        "about 2,000 wallets hold exactly the same amount: 99.7% of the coin"
    );

    // 2X6Eqg…: one account with 99.7%, so no split; the holders rule fails.
    let facts: Value = sqlx::query_scalar("SELECT facts FROM community_looks WHERE pool = $1")
        .bind(X6)
        .fetch_one(w.pg())
        .await
        .unwrap();
    assert_eq!(facts["top1_pct"], 99.7);
    assert!(facts["split_accounts"].is_null());
    assert_eq!(facts["split_checked"], true);
    let rules: Value = sqlx::query_scalar("SELECT rules FROM screens WHERE pool = $1")
        .bind(X6)
        .fetch_one(w.pg())
        .await
        .unwrap();
    let r = |n: &str| {
        rules
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["rule"] == n)
            .unwrap()["pass"]
            .clone()
    };
    assert_eq!(r("split_supply"), true);
    assert_eq!(r("holders"), false);
}

/// Looks taken before the check existed get their split facts from the
/// holders' answer stored as their evidence (nothing read from Solana);
/// a look whose answer is gone is marked unknown and not tried again.
#[tokio::test]
async fn older_looks_get_their_split_facts_from_their_stored_answers() {
    let Some(w) = world().await else { return };
    let rows = fixture("viral-looks.json")["rows"]
        .as_array()
        .unwrap()
        .clone();
    let r = rows
        .iter()
        .find(|r| r["pool"] == USQR && r["stage"] == "15m")
        .unwrap();
    let grad = Utc.with_ymd_and_hms(2026, 12, 19, 2, 17, 18).unwrap();
    insert_graduation(
        w.pg(),
        USQR,
        USQR_MINT,
        "USQR",
        grad,
        84_990_359_056,
        206_900_000_000_000,
        r["base_vault"].as_str().unwrap(),
        r["quote_vault"].as_str().unwrap(),
    )
    .await;
    let body = json!({"jsonrpc": "2.0", "id": 1, "result": fixture("viral-51BDEh-15m-holders.json")["result"]});
    let bytes = serde_json::to_vec(&body).unwrap();
    let hash = w
        .svc
        .store
        .evidence
        .put(NewEvidence {
            source: "solana_rpc",
            endpoint: "getTokenLargestAccounts",
            params: json!({"params": [USQR_MINT]}),
            status: 200,
            fetched_at: grad,
            latency_ms: Some(1),
            items: 1,
            bytes: &bytes,
        })
        .await
        .unwrap();
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    let mut old = r["facts"].clone();
    old.as_object_mut().unwrap().remove("split_checked");
    for (stage, ev) in [
        ("15m", json!([{"hash": hex, "what": "the largest holders"}])),
        (
            "1h",
            json!([{"hash": "00".repeat(32), "what": "the largest holders"}]),
        ),
    ] {
        sqlx::query("INSERT INTO community_looks (pool, stage, at, facts, evidence) VALUES ($1, $2, $3, $4, $5)")
            .bind(USQR)
            .bind(stage)
            .bind(grad + chrono::Duration::minutes(15))
            .bind(&old)
            .bind(ev)
            .execute(w.pg())
            .await
            .unwrap();
    }
    let n = graduations::backfill_split(&w.svc, t0()).await.unwrap();
    assert_eq!(n, 1);
    let f: Value =
        sqlx::query_scalar("SELECT facts FROM community_looks WHERE pool = $1 AND stage = '15m'")
            .bind(USQR)
            .fetch_one(w.pg())
            .await
            .unwrap();
    assert_eq!(
        (f["split_accounts"].clone(), f["split_pct"].clone()),
        (json!(2000), json!(99.7))
    );
    assert_eq!(f["sol"], 5068.04, "the facts read then stay");
    let f: Value =
        sqlx::query_scalar("SELECT facts FROM community_looks WHERE pool = $1 AND stage = '1h'")
            .bind(USQR)
            .fetch_one(w.pg())
            .await
            .unwrap();
    assert_eq!(f["split_checked"], false);
    assert!(f.get("split_pct").is_none());
    assert_eq!(
        graduations::backfill_split(&w.svc, t0()).await.unwrap(),
        0,
        "once"
    );
}

// ---- items 1–5 over the real graduates ----

/// Made-up graduates beside the real three: one alive all day (a winner),
/// one dying, one emptied in 30 minutes by an outflow, one too young for
/// its hour; checks passed and failed.
async fn more_graduates(w: &World) {
    let base = 206_900_000_000_000.0;
    let g1 = t0() - chrono::Duration::hours(10);
    w.graduate(
        &addr(60, 1),
        &addr(60, 2),
        "WIN",
        g1,
        &[
            ("15m", 15, 120.0, base * 0.8),
            ("1h", 60, 150.0, base * 0.7),
            ("6h", 360, 160.0, base * 0.65),
        ],
    )
    .await;
    w.graduate(
        &addr(61, 1),
        &addr(61, 2),
        "MEH",
        g1,
        &[
            ("15m", 15, 70.0, base * 1.1),
            ("1h", 60, 30.0, base * 1.6),
            ("6h", 360, 20.0, base * 2.0),
        ],
    )
    .await;
    let g3 = t0() - chrono::Duration::hours(5);
    w.graduate(
        &addr(62, 1),
        &addr(62, 2),
        "DUMP",
        g3,
        &[("15m", 15, 400.0, base * 0.4), ("1h", 60, 1.5, base * 9.0)],
    )
    .await;
    sqlx::query(
        "INSERT INTO community_moves (pool, kind, at, sol, share, before_sol, after_sol, window_s) VALUES ($1, 'drop', $2, 398.0, 0.99, 400.0, 2.0, 60)",
    )
    .bind(addr(62, 1))
    .bind(g3 + chrono::Duration::minutes(30))
    .execute(w.pg())
    .await
    .unwrap();
    let g4 = t0() - chrono::Duration::minutes(40);
    w.graduate(
        &addr(63, 1),
        &addr(63, 2),
        "NEW",
        g4,
        &[("15m", 15, 90.0, base)],
    )
    .await;
    for (p, g, pass) in [
        (addr(60, 1), g1, true),
        (addr(61, 1), g1, true),
        (addr(62, 1), g3, true),
        (addr(63, 1), g4, false),
    ] {
        let rules = if pass {
            json!([])
        } else {
            json!([{"rule": "liquidity", "pass": false, "reason": "less than $20k in the pool (or unknown)", "read": {"reserve_usd": 9000.0}}])
        };
        w.screen(&p, g + chrono::Duration::minutes(15), pass, rules)
            .await;
    }
}

#[tokio::test]
async fn the_lookups_report_todays_graduates_from_the_records() {
    let Some(w) = world().await else { return };
    w.real_graduates().await;
    more_graduates(&w).await;
    let me = addr(7, 7);

    // Item 1: 7 graduates; at 15 minutes all 7 looked at and alive.
    let o = w.lookup(&me, "graduation_report", json!({})).await.unwrap();
    let b = &o.body;
    assert_eq!(b["graduates"], 7);
    assert_eq!(b["stages"][0]["look"], "15 minutes");
    assert_eq!(b["stages"][0]["alive"], 7);
    // At an hour (6 old enough): USQR dead, DUMP dead, MEH dying.
    assert_eq!(b["stages"][1]["graduates_old_enough"], 6);
    assert_eq!(b["stages"][1]["dead"], 2);
    assert_eq!(b["stages"][1]["dying"], 1);
    assert_eq!(b["stages"][1]["dead_pct"], 33.3);
    assert_eq!(b["emptied_within_an_hour"]["n"], 2);
    assert!(
        b["definitions"]
            .as_str()
            .unwrap()
            .contains("dead = under 10%")
    );
    assert_eq!(o.series.as_ref().unwrap()["stacked"], true);
    let o = w
        .lookup(&me, "graduation_report", json!({"day": "2026-12-18"}))
        .await
        .unwrap();
    assert_eq!(o.body["graduates"], 0);
    assert_eq!(o.outcome, "empty");

    // Item 2: the emptied pools, the most SOL lost first.
    let o = w.lookup(&me, "emptied_pools", json!({})).await.unwrap();
    let p = o.body["pools"].as_array().unwrap();
    assert_eq!(p.len(), 2);
    assert_eq!(p[0]["coin"], "$USQR");
    assert_eq!(p[0]["mint"], "31Y7…pump");
    assert_eq!(p[0]["sol_peak"], 5068.04);
    assert_eq!(p[0]["sol_after"], 0.46);
    assert_eq!(p[0]["minutes_peak_to_empty"], 45);
    assert!(
        p[0]["pattern"]
            .as_str()
            .unwrap()
            .contains("about 2,000 wallets held exactly the same amount (99.7% of the coin)"),
        "{}",
        p[0]["pattern"]
    );
    assert!(
        p[0]["pattern"]
            .as_str()
            .unwrap()
            .contains("fell from 5,068 to 0.46 within 45 minutes")
    );
    assert_eq!(p[1]["coin"], "$DUMP");
    assert_eq!(p[1]["biggest_outflow"]["sol"], 398.0);
    assert_eq!(p[1]["minutes_peak_to_empty"], 15);
    let text = serde_json::to_string(&o.body).unwrap();
    assert!(!text.contains(USQR), "no full addresses for the model");
    let links = viral::links_of(o.series.as_ref());
    assert_eq!(links[0]["pool"], USQR);
    assert_eq!(links[0]["mint"], USQR_MINT);

    // Item 3: the split supplies and the pools filled by few.
    let o = w.lookup(&me, "filled_pools", json!({})).await.unwrap();
    let p = o.body["pools"].as_array().unwrap();
    let names: Vec<&str> = p.iter().map(|x| x["coin"].as_str().unwrap()).collect();
    assert!(
        names.contains(&"$USQR") && names.contains(&"$USQR2"),
        "{names:?}"
    );
    assert!(
        !names.contains(&"$BXX"),
        "79.9% in one wallet is neither pattern"
    );
    let u = p.iter().find(|x| x["coin"] == "$USQR").unwrap();
    assert_eq!(u["patterns"], json!(["split supply", "filled by few"]));
    assert_eq!(u["now"], "dead");
    assert_eq!(u["emptied_within_an_hour"], true);
    let x = p.iter().find(|x| x["coin"] == "$USQR2").unwrap();
    assert!(
        x["split_supply"]
            .as_str()
            .unwrap()
            .contains("(6 hours look)")
    );
    assert_eq!(x["now"], "alive");

    // Item 4: the check's record, passed against failed.
    let o = w
        .lookup(&me, "screen_scorecard", json!({"days": 7}))
        .await
        .unwrap();
    assert_eq!(o.body["checked"], 7);
    assert_eq!(o.body["passed"]["n"], 3);
    assert_eq!(o.body["failed"]["n"], 4);
    // Passed (WIN, MEH, DUMP): at an hour WIN alive, MEH dying, DUMP dead.
    assert_eq!(o.body["passed"]["alive_at_1h"]["alive"], 1);
    assert_eq!(o.body["passed"]["alive_at_1h"]["of"], 3);
    // Failed (USQR, USQR2, BXX at an hour; NEW too young): 2 of 3 alive.
    assert_eq!(o.body["failed"]["alive_at_1h"]["pct"], 66.7);
    let reasons = o.body["by_failed_reason"].as_array().unwrap();
    assert_eq!(reasons[0]["rule"], "Its top holders don't own most of it");
    assert_eq!(reasons[0]["n"], 2);
    assert!(reasons.iter().any(|r| r["failed_because"]
        == "about 2,000 wallets hold exactly the same amount: 99.7% of the coin"));
    assert_eq!(o.series.as_ref().unwrap()["stacked"], false);

    // Item 5: gains by price since graduation; collapses by minutes to dead.
    let o = w.lookup(&me, "graduate_movers", json!({})).await.unwrap();
    assert_eq!(o.body["biggest_gains"][0]["coin"], "$USQR2");
    let c = o.body["fastest_collapses"].as_array().unwrap();
    assert_eq!(c[0]["coin"], "$DUMP");
    assert_eq!(c[0]["minutes_to_dead"], 30);
    assert_eq!(c[1]["coin"], "$USQR");

    // MATRIOSHKA's own pools never appear.
    insert_graduation(
        w.pg(),
        &addr(99, 1),
        &w.c.cfg.mint.clone(),
        "OURS",
        t0() - chrono::Duration::hours(1),
        84_990_359_056,
        206_900_000_000_000,
        "bv",
        "qv",
    )
    .await;
    let o = w.lookup(&me, "graduation_report", json!({})).await.unwrap();
    assert_eq!(o.body["graduates"], 7);
    // The same records for the rest of the edition (the daily brief).
    let cs = viral::coins_between(&w.svc, &w.c, t0() - chrono::Duration::hours(24), t0())
        .await
        .unwrap();
    assert_eq!(cs.len(), 7);
    assert_eq!(
        cs.iter()
            .filter(|c| c.emptied_within_hour().is_some())
            .count(),
        2
    );
    // Bad input is refused in words.
    let e = w
        .lookup(&me, "screen_scorecard", json!({"days": 30}))
        .await
        .unwrap_err();
    assert_eq!(e.outcome, "refused");
}

// ---- item 6: my_bags ----

fn token_accounts(mints: &[(&str, &str)]) -> Value {
    json!({"context": {"slot": 1}, "value": mints.iter().map(|(m, a)| json!({"pubkey": addr(9, 9),
        "account": {"data": {"parsed": {"info": {"mint": m, "owner": "x", "tokenAmount": {"amount": a, "decimals": 6}}}}}})).collect::<Vec<_>>()})
}

#[tokio::test]
async fn my_bags_reads_only_the_signed_in_wallet_kept_and_capped() {
    let Some(w) = world().await else { return };
    w.real_graduates().await;
    more_graduates(&w).await;
    let me = Keypair::new().pubkey().to_string();
    let ours = w.c.cfg.mint.clone();
    w.script.answer(
        "getTokenAccountsByOwner",
        &me,
        token_accounts(&[
            (USQR_MINT, "12000000"),
            (&addr(60, 2), "5"),
            (&addr(61, 2), "0"),
            (&ours, "100"),
            (&addr(77, 7), "9"),
        ]),
    );
    let o = w.lookup(&me, "my_bags", json!({})).await.unwrap();
    assert_eq!(o.kind, "bags");
    assert_eq!(o.reference, None);
    assert_eq!(
        o.body["coins_held"], 3,
        "MATRIOSHKA left out, a zero balance too"
    );
    assert_eq!(o.body["graduated"], 2);
    assert_eq!(o.body["emptied_within_an_hour"], 1);
    assert_eq!(
        o.body["summary"],
        "you hold 2 coins that graduated; 1 emptied within an hour and 1 is dead now"
    );
    assert_eq!(o.body["coins"][0]["coin"], "$USQR", "the worst first");
    let text = serde_json::to_string(&o.body).unwrap();
    assert!(!text.contains(&me), "the wallet never appears");
    assert!(!text.contains("12000000"), "no amounts");
    assert_eq!(
        w.count(&format!(
            "SELECT count(*) FROM evidence WHERE params::text LIKE '%{me}%'"
        ))
        .await,
        0,
        "the public evidence store never names the wallet"
    );
    assert_eq!(
        w.script.calls("getTokenAccountsByOwner").len(),
        2,
        "Token and Token-2022"
    );
    // Kept 10 minutes: no new read.
    w.lookup(&me, "my_bags", json!({})).await.unwrap();
    assert_eq!(w.script.calls("getTokenAccountsByOwner").len(), 2);
    // Three reads a day: the fourth uses the last read, and says so.
    for i in 1..=3 {
        w.c.set_now(Some(t0() + chrono::Duration::minutes(11 * i)));
        let o = w.lookup(&me, "my_bags", json!({})).await.unwrap();
        if i < 3 {
            assert!(o.body.get("stale").is_none());
        } else {
            assert!(
                o.body["stale"]
                    .as_str()
                    .unwrap()
                    .contains("at most 3 times a UTC day"),
                "{}",
                o.body
            );
        }
    }
    assert_eq!(w.script.calls("getTokenAccountsByOwner").len(), 6);
    assert_eq!(w.count("SELECT reads::int8 FROM community_bags").await, 3);
    // The site's reads: another wallet past the site cap, with no read yet.
    w.set("community.ask.bags_reads_per_day", json!(3)).await;
    let other = Keypair::new().pubkey().to_string();
    let e = w.lookup(&other, "my_bags", json!({})).await.unwrap_err();
    assert!(e.words.contains("for the whole site"), "{}", e.words);
    // The tool takes no wallet, ever.
    let t = tools::api_tools();
    let bags = t.iter().find(|t| t["name"] == "my_bags").unwrap();
    assert_eq!(bags["input_schema"]["properties"], json!({}));
    assert_eq!(bags["input_schema"]["additionalProperties"], false);
}

// ---- item 7: coin_origins ----

fn sigs(list: &[(&str, u64, i64)]) -> Value {
    json!(
        list.iter()
            .map(|(s, slot, t)| json!({"signature": s, "slot": slot, "blockTime": t, "err": null}))
            .collect::<Vec<_>>()
    )
}

/// A buy of `n` raw tokens by `wallet` from the curve (getTransaction json).
fn buy(mint: &str, curve: &str, wallet: &str, slot: u64, n: u64) -> Value {
    json!({"slot": slot, "blockTime": 1_797_600_000 + slot as i64 - 100, "meta": {"err": null,
        "preBalances": [10_000_000_000u64, 0], "postBalances": [9_000_000_000u64, 1_000_000_000u64],
        "preTokenBalances": [{"accountIndex": 1, "mint": mint, "owner": curve, "uiTokenAmount": {"amount": "1000000000000000"}}],
        "postTokenBalances": [{"accountIndex": 1, "mint": mint, "owner": curve, "uiTokenAmount": {"amount": (1_000_000_000_000_000u64 - n).to_string()}},
                              {"accountIndex": 0, "mint": mint, "owner": wallet, "uiTokenAmount": {"amount": n.to_string()}}]},
        "transaction": {"message": {"accountKeys": [wallet, curve]}}})
}

/// SOL sent from `from` to `to` (a wallet's first transaction).
fn funding(from: &str, to: &str) -> Value {
    json!({"slot": 50, "blockTime": 1_797_500_000, "meta": {"err": null,
        "preBalances": [5_000_000_000u64, 0], "postBalances": [3_999_995_000u64, 1_000_000_000u64],
        "preTokenBalances": [], "postTokenBalances": []},
        "transaction": {"message": {"accountKeys": [from, to]}}})
}

#[tokio::test]
async fn coin_origins_reads_the_first_minute_once_within_its_caps() {
    let Some(w) = world().await else { return };
    let mint = USQR_MINT;
    let curve = mb_service::community::ask::origins::curve_of(mint).unwrap();
    let (creator, a, b, c) = (addr(30, 1), addr(31, 1), addr(32, 1), addr(33, 1));
    let funder = addr(40, 1);
    // Newest first: a late buy (after the first minute), then the first minute.
    w.script.answer(
        "getSignaturesForAddress",
        &curve,
        sigs(&[
            (&sig(5), 190, 1_797_600_200),
            (&sig(4), 103, 1_797_600_003),
            (&sig(3), 101, 1_797_600_001),
            (&sig(2), 100, 1_797_600_000),
            (&sig(1), 100, 1_797_600_000),
        ]),
    );
    for (s, who, slot, n) in [
        (1u8, &creator, 100u64, 30_000_000_000_000u64),
        (2, &a, 100, 200_000_000_000_000),
        (3, &b, 101, 180_000_000_000_000),
        (4, &c, 103, 10_000_000_000_000),
    ] {
        w.script
            .answer("getTransaction", &sig(s), buy(mint, &curve, who, slot, n));
    }
    // a and b were funded by the same wallet; c's history is too long.
    for (wallet, first) in [(&a, 20u8), (&b, 21), (&creator, 22)] {
        w.script.answer(
            "getSignaturesForAddress",
            wallet,
            sigs(&[
                (&sig(first + 30), 60, 1_797_550_000),
                (&sig(first), 50, 1_797_500_000),
            ]),
        );
        let from = if wallet == &creator {
            addr(41, 1)
        } else {
            funder.clone()
        };
        w.script
            .answer("getTransaction", &sig(first), funding(&from, wallet));
    }
    let busy: Vec<(String, u64, i64)> = (0..1000)
        .map(|i| (sig(100 + (i % 100) as u8), 60, 1_797_550_000))
        .collect();
    w.script.answer(
        "getSignaturesForAddress",
        &c,
        sigs(
            &busy
                .iter()
                .map(|(s, a, b)| (s.as_str(), *a, *b))
                .collect::<Vec<_>>(),
        ),
    );

    let me = addr(7, 7);
    let o = w
        .lookup(&me, "coin_origins", json!({"mint": mint}))
        .await
        .unwrap();
    let b0 = &o.body;
    assert_eq!(b0["first_minute"]["buyers"], 4, "{b0}");
    assert_eq!(b0["first_minute"]["bought_pct"], 42.0);
    assert_eq!(
        b0["first_minute"]["transactions"], 4,
        "the late buy is after the first minute"
    );
    assert_eq!(b0["creator"], viral::short(&creator));
    assert_eq!(b0["creator_bought_pct"], 3.0);
    assert_eq!(b0["snipers"]["wallets"], 2);
    assert_eq!(b0["snipers"]["bought_pct"], 38.0);
    assert_eq!(
        b0["funding_clusters"][0]["words"],
        "2 wallets funded by the same wallet bought 38% in the first minute"
    );
    let text = serde_json::to_string(b0).unwrap();
    for full in [&creator, &a, &b, &funder] {
        assert!(!text.contains(full.as_str()), "wallets only shortened");
    }
    let links = viral::links_of(o.series.as_ref());
    assert_eq!(links[0]["mint"], mint);
    assert!(
        links
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["wallet"] == creator.as_str())
    );
    let reads = w.script.calls("getTransaction").len();
    assert_eq!(
        reads, 7,
        "4 first-minute buys + 3 first fundings (c's history is too long)"
    );
    let stored = w
        .count("SELECT jsonb_array_length(evidence)::int8 FROM community_origins")
        .await;
    assert!(stored >= 10, "every answer kept as evidence: {stored}");
    // Kept for good: asked again (by anyone), nothing is read.
    let o = w
        .lookup(&addr(8, 8), "coin_origins", json!({"mint": mint}))
        .await
        .unwrap();
    assert_eq!(o.body["cached"], true);
    assert_eq!(w.script.calls("getTransaction").len(), reads);
    // Caps: a wallet's new coins a day, then the site's.
    w.set("community.ask.origins_per_wallet", json!(1)).await;
    let e = w
        .lookup(&me, "coin_origins", json!({"mint": addr(50, 5)}))
        .await
        .unwrap_err();
    assert!(e.words.contains("at most 1 new coins"), "{}", e.words);
    w.set("community.ask.origins_per_day", json!(1)).await;
    let e = w
        .lookup(&addr(9, 9), "coin_origins", json!({"mint": addr(50, 5)}))
        .await
        .unwrap_err();
    assert!(e.words.contains("for the whole site"), "{}", e.words);
    // MATRIOSHKA and bad input are refused.
    let e = w
        .lookup(&me, "coin_origins", json!({"mint": w.c.cfg.mint.clone()}))
        .await
        .unwrap_err();
    assert!(e.words.contains("leaves MATRIOSHKA"));
    let e = w
        .lookup(&me, "coin_origins", json!({"mint": "<script>"}))
        .await
        .unwrap_err();
    assert_eq!(e.outcome, "refused");
}

/// Origins read from version-1 transactions (SIMD-0385), which the scripted
/// reader refuses, as a node does, to a request asking for less: the
/// recorded mainnet buy on the coin's bonding curve, and its buyer's first
/// funding sent as version 1 too. Read and traced, not a failed read.
#[tokio::test]
async fn coin_origins_read_version_1_transactions() {
    use mb_fakes::fixtures::{
        V1_BLOCK_TIME, V1_BUYER, V1_CURVE, V1_MINT, V1_SIGNATURE, V1_SLOT, as_version_1,
        v1_transaction,
    };
    let Some(w) = world().await else { return };
    let curve = mb_service::community::ask::origins::curve_of(V1_MINT).unwrap();
    assert_eq!(curve, V1_CURVE);
    w.script.answer(
        "getSignaturesForAddress",
        &curve,
        sigs(&[(V1_SIGNATURE, V1_SLOT, V1_BLOCK_TIME)]),
    );
    w.script
        .answer("getTransaction", V1_SIGNATURE, v1_transaction());
    let funder = addr(42, 1);
    w.script.answer(
        "getSignaturesForAddress",
        V1_BUYER,
        sigs(&[(&sig(70), 50, 1_797_500_000)]),
    );
    w.script.answer(
        "getTransaction",
        &sig(70),
        as_version_1(&funding(&funder, V1_BUYER)),
    );
    let o = w
        .lookup(&addr(7, 7), "coin_origins", json!({"mint": V1_MINT}))
        .await
        .unwrap();
    let b = &o.body;
    assert_eq!(b["first_minute"]["buyers"], 1, "{b}");
    assert_eq!(b["first_minute"]["bought_pct"], 0.6);
    assert_eq!(w.script.calls("getTransaction").len(), 2);
    for p in w.script.calls("getTransaction") {
        assert_eq!(
            p[1]["maxSupportedTransactionVersion"],
            mb_types::MAX_TX_VERSION
        );
    }
    let r: Value = sqlx::query_scalar("SELECT result FROM community_origins WHERE mint = $1")
        .bind(V1_MINT)
        .fetch_one(w.pg())
        .await
        .unwrap();
    assert_eq!(r["top_buyers"][0]["wallet"], V1_BUYER);
    assert_eq!(r["top_buyers"][0]["funded_by"], funder.as_str());
}

/// The first minute starts at the curve's first transaction that went
/// through and has a time: a failed one before it moves nothing, and a curve
/// without one isn't kept as an empty answer for good (review F16).
#[tokio::test]
async fn coin_origins_start_at_the_first_transaction_that_went_through() {
    let Some(w) = world().await else { return };
    let mint = addr(60, 6);
    let curve = mb_service::community::ask::origins::curve_of(&mint).unwrap();
    let (a, b) = (addr(61, 6), addr(62, 6));
    // Newest first: two buys at its creation; the oldest, two minutes
    // before, failed.
    w.script.answer(
        "getSignaturesForAddress",
        &curve,
        json!([
            {"signature": sig(12), "slot": 101, "blockTime": 1_797_600_001, "err": null},
            {"signature": sig(11), "slot": 100, "blockTime": 1_797_600_000, "err": null},
            {"signature": sig(10), "slot": 90, "blockTime": 1_797_599_880, "err": {"InstructionError": [0, {"Custom": 6000}]}},
        ]),
    );
    w.script.answer(
        "getTransaction",
        &sig(11),
        buy(&mint, &curve, &a, 100, 200_000_000_000_000),
    );
    w.script.answer(
        "getTransaction",
        &sig(12),
        buy(&mint, &curve, &b, 101, 100_000_000_000_000),
    );
    for wallet in [&a, &b] {
        w.script
            .answer("getSignaturesForAddress", wallet, json!([]));
    }
    let me = addr(7, 7);
    let o = w
        .lookup(&me, "coin_origins", json!({"mint": mint}))
        .await
        .unwrap();
    assert_eq!(o.body["first_minute"]["buyers"], 2, "{}", o.body);
    assert_eq!(o.body["first_minute"]["bought_pct"], 30.0);
    assert_eq!(o.body["creator"], viral::short(&a));
    assert_eq!(
        o.body["snipers"]["wallets"], 1,
        "b bought a slot after the creation, not 11"
    );

    // No transaction with a time yet: failed (tried again), not done.
    let mint2 = addr(63, 6);
    let curve2 = mb_service::community::ask::origins::curve_of(&mint2).unwrap();
    w.script.answer(
        "getSignaturesForAddress",
        &curve2,
        json!([{"signature": sig(13), "slot": 100, "blockTime": null, "err": null}]),
    );
    assert!(
        w.lookup(&me, "coin_origins", json!({"mint": mint2}))
            .await
            .is_err()
    );
    let state: String = sqlx::query_scalar("SELECT state FROM community_origins WHERE mint = $1")
        .bind(&mint2)
        .fetch_one(w.pg())
        .await
        .unwrap();
    assert_eq!(state, "failed");
}

/// A read cut off part way (the brain restarted while it was `running`) is
/// tried again once it is stale, the same UTC day, without counting the coin
/// twice; a failed one waits for the next day (review F10).
#[tokio::test]
async fn a_stale_origins_read_is_tried_again_the_same_day() {
    use mb_store::community_viral::{Take, finish_origin, take_origin};
    let Some(w) = world().await else { return };
    let pg = w.pg();
    let stale = chrono::Duration::minutes(mb_service::community::ask::origins::STALE_MIN);
    let now = t0();
    let mint = addr(64, 6);
    let started = now - chrono::Duration::minutes(30);
    assert_eq!(
        take_origin(pg, &mint, "w1", started, 1, 1, stale)
            .await
            .unwrap(),
        Take::Taken
    );
    // Five minutes in: still being read.
    let t = take_origin(
        pg,
        &mint,
        "w2",
        started + chrono::Duration::minutes(5),
        1,
        1,
        stale,
    )
    .await
    .unwrap();
    assert!(
        matches!(&t, Take::Known(o) if o.state == "running"),
        "{t:?}"
    );
    // Past the stale time, the same day: read again, within the site's one a day.
    assert_eq!(
        take_origin(pg, &mint, "w1", now, 1, 1, stale)
            .await
            .unwrap(),
        Take::Taken
    );
    // A failed read waits for the next UTC day.
    finish_origin(pg, &mint, "failed", None, &json!([]), 0, now)
        .await
        .unwrap();
    let t = take_origin(
        pg,
        &mint,
        "w1",
        now + chrono::Duration::minutes(20),
        1,
        1,
        stale,
    )
    .await
    .unwrap();
    assert!(matches!(&t, Take::Known(o) if o.state == "failed"), "{t:?}");
    assert_eq!(
        take_origin(
            pg,
            &mint,
            "w1",
            now + chrono::Duration::days(1),
            1,
            1,
            stale
        )
        .await
        .unwrap(),
        Take::Taken
    );
}

// ---- asks through the scripted model, and the panel's questions ----

#[tokio::test]
async fn asks_draw_their_charts_from_the_lookups_and_link_the_chain() {
    let Some(w) = world().await else { return };
    w.real_graduates().await;
    more_graduates(&w).await;
    let kp = w.holder(1, 100_000_000);
    let cookie = w.login(&kp).await;

    // Item 1, word for word: the model picks graduation_report.
    w.ai.push(tools_reply(&[("t1", "graduation_report", json!({}))]));
    w.ai.push(Reply::text(
        "Of 7 coins that graduated, 2 were dead at the 1-hour look (dead: under 10% of the SOL they graduated with) [e1].\n\n```chart\n{\"type\": \"bar\", \"from\": \"e1\", \"title\": \"Alive, dying and dead at each look\"}\n```",
    ));
    let (ev, _) = w.ask(&cookie, viral::ITEM1).await;
    let a = answer_of(&ev);
    assert_eq!(a["flagged"], json!([]), "{a}");
    assert_eq!(a["evidence"][0]["kind"], "graduates");
    let ch = &a["charts"][0];
    assert_eq!(ch["type"], "bar");
    assert_eq!(ch["stacked"], true);
    assert_eq!(ch["xKey"], "look");
    assert_eq!(ch["data"][1]["dead"], 2);
    assert_eq!(ch["series"].as_array().unwrap().len(), 3);
    let sent = tool_results(&w.ai, 1);
    assert!(
        sent[0]["content"]
            .as_str()
            .unwrap()
            .contains("dead = under 10%")
    );
    // The model was told what PumpSwap graduates are.
    let tools_sent = w.ai.requests()[0]["tools"].clone();
    let gr = tools_sent
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "graduation_report")
        .unwrap();
    assert!(
        gr["description"]
            .as_str()
            .unwrap()
            .contains("PumpSwap graduates")
    );

    // Item 2: today's rugs, with one coin's pool drawn and the chain linked.
    w.ai.push(tools_reply(&[("t1", "emptied_pools", json!({}))]));
    w.ai.push(Reply::text(
        "$USQR's pool fell from 5,068 to 0.46 SOL within 45 minutes [e1].\n\n```chart\n{\"type\": \"line\", \"from\": \"e1\", \"coin\": \"USQR\", \"title\": \"$USQR's pool\"}\n```",
    ));
    let (ev, _) = w.ask(&cookie, "Show me today's rugs.").await;
    let a = answer_of(&ev);
    assert_eq!(a["flagged"], json!([]), "{a}");
    let ch = &a["charts"][0];
    assert_eq!(ch["type"], "line");
    assert_eq!(ch["time"], true);
    assert_eq!(ch["unit"], "sol");
    assert_eq!(ch["data"][1]["sol"], 5068.04);
    let links = &a["evidence"][0]["links"];
    assert_eq!(links[0]["label"], "$USQR");
    assert_eq!(links[0]["pool"], USQR);

    // Item 6: the evidence says it's the wallet's own coins, never the wallet.
    let me = kp.pubkey().to_string();
    w.script.answer(
        "getTokenAccountsByOwner",
        &me,
        token_accounts(&[(USQR_MINT, "5")]),
    );
    w.ai.push(tools_reply(&[("t1", "my_bags", json!({}))]));
    w.ai.push(Reply::text(
        "You hold 1 coin that graduated, and it emptied within an hour [e1].",
    ));
    let (ev, raw) = w.ask(&cookie, "Roast my bags.").await;
    let a = answer_of(&ev);
    assert_eq!(a["evidence"][0]["kind"], "bags");
    assert!(a["evidence"][0]["ref"].is_null());
    assert!(!raw.contains(&me), "the wallet isn't in the stream");

    // The panel's suggested questions: item 1 exactly as worded; item
    // 8 only once its lookup exists.
    let info = w.json("/api/community/ask", Some(&cookie)).await;
    let s: Vec<&str> = info["suggested"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x.as_str())
        .collect();
    assert_eq!(s.len(), 16, "{s:?}");
    assert_eq!(s.len(), mb_service::community::ask::SUGGESTED_MAX);
    for q in [
        viral::ITEM1,
        "Show me today's rugs.",
        "Which graduates faked their pool?",
        "Does the brain's safety check actually work?",
        "Biggest moves since graduation today.",
        "Roast my bags.",
    ] {
        assert!(s.contains(&q), "{q} in {s:?}");
    }
    // "Who's behind this coin?" asked with the whole ownership map now.
    assert!(s.iter().any(|q| q.starts_with("Who really owns")));
    assert!(s.contains(&"Prove the brain called it."), "receipts exists");
    // What it can answer lists the new lookups.
    let can: Vec<&str> = info["capabilities"]["can"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x.as_str())
        .collect();
    assert!(can.iter().any(|l| l.contains("PumpSwap graduates")));
    assert!(can.iter().any(|l| l.contains("your own wallet")));
}

/// Opt-in, never in the default run: the real model asks each new question
/// once (`MB_ASK_REAL_MODEL=1`, `ANTHROPIC_API_KEY`) over the three real
/// graduates of 19 Dec 2026 and the made-up ones, the chain scripted for
/// my_bags and coin_origins. Prints every answer (and writes them to
/// `MB_ASK_REAL_OUT` when set) and checks only that each was answered from
/// the lookup it needs.
#[tokio::test]
#[ignore]
async fn real_model_answers_the_viral_questions() {
    if std::env::var("MB_ASK_REAL_MODEL").as_deref() != Ok("1") {
        return;
    }
    let Some(w) = world().await else { return };
    w.real_graduates().await;
    more_graduates(&w).await;
    let kp = w.holder(1, 100_000_000);
    let cookie = w.login(&kp).await;
    w.set("community.ask.daily_asks", json!(2000)).await;
    let me = kp.pubkey().to_string();
    w.script.answer(
        "getTokenAccountsByOwner",
        &me,
        token_accounts(&[(USQR_MINT, "5"), (&addr(60, 2), "7"), (&addr(62, 2), "9")]),
    );
    let curve = mb_service::community::ask::origins::curve_of(USQR_MINT).unwrap();
    let (a, b) = (addr(31, 1), addr(32, 1));
    w.script.answer(
        "getSignaturesForAddress",
        &curve,
        sigs(&[
            (&sig(3), 101, 1_797_600_001),
            (&sig(2), 100, 1_797_600_000),
            (&sig(1), 100, 1_797_600_000),
        ]),
    );
    for (s, who, slot, n) in [
        (1u8, &addr(30, 1), 100u64, 30_000_000_000_000u64),
        (2, &a, 100, 200_000_000_000_000),
        (3, &b, 101, 180_000_000_000_000),
    ] {
        w.script.answer(
            "getTransaction",
            &sig(s),
            buy(USQR_MINT, &curve, who, slot, n),
        );
    }
    for (wallet, first) in [(&a, 20u8), (&b, 21)] {
        w.script.answer(
            "getSignaturesForAddress",
            wallet,
            sigs(&[(&sig(first), 50, 1_797_500_000)]),
        );
        w.script
            .answer("getTransaction", &sig(first), funding(&addr(40, 1), wallet));
    }
    w.script.answer("getSignaturesForAddress", "", sigs(&[]));
    let questions = [
        (viral::ITEM1, "graduation_report"),
        ("Show me today's rugs.", "emptied_pools"),
        ("Which graduates faked their pool?", "filled_pools"),
        (
            "Does the brain's safety check actually work?",
            "screen_scorecard",
        ),
        ("Biggest moves since graduation today.", "graduate_movers"),
        ("Roast my bags.", "my_bags"),
        ("Who's behind $USQR?", "coin_origins"),
    ];
    let mut all = vec![];
    for (q, want) in questions {
        let (ev, _) = w.ask(&cookie, q).await;
        let a = ev
            .iter()
            .find(|(n, _)| n == "answer")
            .map(|(_, v)| v.clone())
            .unwrap_or(Value::Null);
        let err = ev
            .iter()
            .find(|(n, _)| n == "error")
            .map(|(_, v)| v["message"].clone());
        let used: Vec<String> = sqlx::query_scalar(
            "SELECT tool FROM community_ask_lookups WHERE turn = (SELECT max(id) FROM community_ask_turns) ORDER BY id",
        )
        .fetch_all(w.pg())
        .await
        .unwrap();
        println!(
            "\n=== {q}\nlookups: {used:?}\nerror: {err:?}\nheld_back: {}\nflagged: {}\n--- answer\n{}\ncharts: {}",
            a["held_back"],
            a["flagged"],
            a["text"].as_str().unwrap_or(""),
            a["charts"]
        );
        assert!(
            used.iter().any(|u| u == want),
            "{q}: wanted {want}, used {used:?}"
        );
        all.push(json!({"question": q, "lookups": used, "answer": a, "error": err}));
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
}
