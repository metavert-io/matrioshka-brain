//! "Prove the brain called it": the `receipts`
//! lookup over the three real graduates of 19 Dec 2026 (production rows,
//! mainnet: USQR's pool 51BDEh… failed its check at 02:32 for a split
//! supply and was emptied by the 1-hour look; 2X6Eqg… and 3cEeny… failed for
//! their holders and kept their SOL) and a few made-up ones, in both states:
//! anchoring off, as on this site now ("recorded at 02:32 UTC; not yet
//! sealed on Solana"), and with the flags in a batch that landed (the
//! transaction, slot and block time, and whether the seal came before the
//! pool died), the proof `/api/proofs/community:screen.<id>` serves; the
//! calls in a window counted both ways; an ask through the scripted model
//! with the proof page linked under the answer; and the panel's suggested
//! question. The anchoring job itself, through the in-memory chain, is
//! tested in `crates/brain/src/anchor/tests/community.rs`.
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
use mb_service::community::ask::{AskSettings, receipts, tools, viral};
use mb_service::community::http::router_with;
use mb_service::community::{Community, Config, Network, TOKEN_2022, check, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::anchors as sa;
use mb_store::community_receipts::Flag;
use serde_json::{Value, json};
use solana_keypair::Keypair;
use solana_signer::Signer;
use sqlx::Connection;

const OWNER: &str = "owner-token-for-receipts-tests-0123456789ab";
const KEY: &str = "test-anthropic-key";
const ORIGIN: &str = "http://localhost:4361";
const TOKENS: u64 = 1_000_000;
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
        let name = format!("mb_preceipts_{n:x}");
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
    ai: FakeAnthropic,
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
    // The opt-in real-model run (`real_model_proves_the_brain_called_it`).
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
    let app = router_with(svc.clone(), Some(c.clone()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let w = World {
        svc,
        c,
        fake,
        ai,
        url,
        http: reqwest::Client::new(),
        _db: db,
        _dir: dir,
    };
    mb_store::mind::set_setting(w.pg(), "community.ask.mode", &json!("on"), "owner")
        .await
        .unwrap();
    Some(w)
}

impl World {
    fn pg(&self) -> &sqlx::PgPool {
        &self.svc.store.pg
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

    /// An ask's events.
    async fn ask(&self, cookie: &str, q: &str) -> Vec<(String, Value)> {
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
        out
    }

    /// Runs one lookup as an ask by `wallet` would.
    async fn lookup(&self, name: &str, input: Value) -> Result<tools::Out, tools::Miss> {
        let settings =
            AskSettings::from_settings(&mb_service::settings::load(self.pg()).await.unwrap());
        let ours: HashSet<String> =
            mb_service::community::kept_out_pools_for(self.pg(), Some(&self.c.cfg.mint))
                .await
                .unwrap();
        let wallet = addr(77, 7);
        let mut cx = tools::Ctx {
            svc: &self.svc,
            c: &self.c,
            ip: "127.0.0.1",
            now: self.c.now(),
            ours,
            checks: 0,
            wallet: &wallet,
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

    async fn take(
        &self,
        pool: &str,
        stage: &str,
        at: DateTime<Utc>,
        text: &str,
        shown: bool,
    ) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO community_takes (pool, stage, at, text, model, shown) VALUES ($1, $2, $3, $4, 'claude-haiku', $5) RETURNING id",
        )
        .bind(pool)
        .bind(stage)
        .bind(at)
        .bind(text)
        .bind(shown)
        .fetch_one(self.pg())
        .await
        .unwrap()
    }

    /// The three real graduates of 19 Dec 2026 as production stored them,
    /// with their first checks (USQR's at 02:32:28, a split supply).
    /// Returns USQR's check id.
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

    /// Two made-up graduates the check passed: one alive with a shown take
    /// and a held-back one, one emptied within the hour. Returns the alive
    /// one's pool.
    async fn passed_graduates(&self) -> String {
        let (alive, died) = (addr(70, 3), addr(71, 3));
        for (pool, at, sol_1h) in [
            (&alive, ts("2026-12-19 05:00:00+"), 120.0),
            (&died, ts("2026-12-19 06:00:00+"), 2.0),
        ] {
            insert_graduation(
                self.pg(),
                pool,
                &addr(pool.as_bytes()[1], 4),
                "OK",
                at,
                84_990_359_056,
            )
            .await;
            for (stage, after, sol) in [("15m", 15, 90.0), ("1h", 60, sol_1h)] {
                sqlx::query("INSERT INTO community_looks (pool, stage, at, facts) VALUES ($1, $2, $3, $4)")
                    .bind(pool)
                    .bind(stage)
                    .bind(at + chrono::Duration::minutes(after))
                    .bind(json!({"sol": sol, "sol_start": 84.99, "trades": 400, "top1_pct": 4.0, "top10_pct": 20.0}))
                    .execute(self.pg())
                    .await
                    .unwrap();
            }
            self.screen(
                pool,
                at + chrono::Duration::seconds(15 * 60 + 2),
                true,
                json!([{"rule": "holders", "pass": true}]),
            )
            .await;
        }
        let at = ts("2026-12-19 05:15:05+");
        self.take(
            &alive,
            "15m",
            at,
            "Trading is busy and the pool holds 90 SOL.",
            true,
        )
        .await;
        self.take(
            &alive,
            "1h",
            at + chrono::Duration::hours(1),
            "Buy it now.",
            false,
        )
        .await;
        alive
    }

    /// Puts every flag waiting into one batch on `network` and lands it at
    /// `slot` and `block_time`, as the anchoring job does (the job itself is
    /// tested against the in-memory chain in mb-brain).
    async fn seal(
        &self,
        network: &str,
        signature: &str,
        slot: u64,
        block_time: DateTime<Utc>,
    ) -> i64 {
        let leaves = sa::collect(self.pg(), network, sa::MAX_LEAVES)
            .await
            .unwrap();
        assert!(leaves.iter().all(|l| l.kind == mb_anchor::Kind::Community));
        let b = sa::create_batch(self.pg(), &leaves, network, Some("AnchorKeyReceipts"))
            .await
            .unwrap();
        sa::mark_sent(self.pg(), b.id, signature, 1000, "AnchorKeyReceipts")
            .await
            .unwrap();
        assert!(
            sa::mark_landed(self.pg(), b.id, signature, slot, Some(block_time))
                .await
                .unwrap()
        );
        b.id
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

#[tokio::test]
async fn receipts_say_not_yet_sealed_while_anchoring_is_off() {
    let Some(w) = world().await else { return };
    let usqr = w.real_graduates().await;
    let alive = w.passed_graduates().await;
    let record = Flag::Screen(usqr).record().to_string();

    // By the coin's mint: its check, recorded at 02:32, not sealed.
    let out = w
        .lookup("receipts", json!({"mint": USQR_MINT}))
        .await
        .unwrap();
    assert_eq!(out.outcome, tools::FOUND);
    assert_eq!(out.kind, "receipts");
    assert_eq!(out.reference.as_deref(), Some(record.as_str()));
    assert_eq!(out.coins, vec![USQR.to_string()]);
    let b = &out.body;
    assert_eq!(b["coin"], "$USQR");
    assert_eq!(b["mint"], "31Y7…pump");
    let f = &b["flags"][0];
    assert_eq!(f["flag"], "check");
    assert_eq!(f["record"], record.as_str());
    assert_eq!(f["verdict"], "failed");
    assert_eq!(
        f["receipt"], "recorded at 02:32 UTC; not yet sealed on Solana",
        "the spec's words while anchoring is off"
    );
    assert_eq!(f["sealed"], "not_sealed");
    assert!(f.get("seal").is_none());
    assert_eq!(f["minutes_after_graduation"], 15);
    assert_eq!(
        f["failed"][0],
        "about 2,000 wallets hold exactly the same amount: 99.7% of the coin"
    );
    assert!(
        b["anchoring"]
            .as_str()
            .unwrap()
            .starts_with("Anchoring is off on this site for now")
    );
    // What happened since: emptied 45 minutes after the check.
    let since = &b["since_the_first_flag"];
    assert_eq!(
        since["outcome"],
        "Its pool's SOL fell under 10% of what it graduated with 45 minutes after the check: 0.46 SOL at 03:17 UTC."
    );
    assert_eq!(since["minutes_from_first_flag_to_dead"], 45);
    assert_eq!(since["emptied_within_an_hour"], true);
    assert_eq!(since["looks"][0]["sol"], 5068.04);
    assert_eq!(since["looks"][1]["state"], "dead");
    assert!(
        since["pattern"]
            .as_str()
            .unwrap()
            .contains("the pool's SOL fell from 5,068 to 0.46"),
        "{since}"
    );
    // Under the answer: the coin's chain links and its proof page.
    let links = viral::links_of(out.series.as_ref());
    assert_eq!(links[0]["pool"], USQR);
    assert_eq!(links[0]["proof"], record.as_str());
    assert!(links[0].get("seal").is_none(), "nothing sealed yet");

    // By its pool: the same; a passed coin's take after its check, never
    // the take held back.
    let by_pool = w.lookup("receipts", json!({"mint": USQR})).await.unwrap();
    assert_eq!(by_pool.body["flags"], out.body["flags"]);
    let ok = w.lookup("receipts", json!({"mint": alive})).await.unwrap();
    let flags = ok.body["flags"].as_array().unwrap();
    assert_eq!(flags.len(), 2, "{flags:?}");
    assert_eq!(flags[0]["verdict"], "passed");
    assert_eq!(flags[1]["flag"], "take");
    assert_eq!(flags[1]["look"], "15 minutes");
    assert_eq!(
        flags[1]["words"],
        "Trading is busy and the pool holds 90 SOL."
    );
    assert!(!ok.body.to_string().contains("Buy it now"));
    assert!(
        ok.body["since_the_first_flag"]["outcome"]
            .as_str()
            .unwrap()
            .starts_with("At its latest look (1 hour) its pool still held 141.2% of what it graduated with: alive")
    );

    // The proof page says it isn't sealed, and why.
    let v = w.svc.proof_view(&record).await.unwrap();
    assert_eq!(v["state"], "not_batched", "{v}");
    assert!(
        v["detail"]
            .as_str()
            .unwrap()
            .contains("anchoring is off here"),
        "{v}"
    );
    let held: i64 = sqlx::query_scalar("SELECT id FROM community_takes WHERE NOT shown")
        .fetch_one(w.pg())
        .await
        .unwrap();
    let hidden = w
        .svc
        .proof_view(&Flag::Take(held).record().to_string())
        .await
        .unwrap();
    assert_eq!(
        hidden["state"], "not_found",
        "a take held back is no record"
    );

    // Refused or empty: not an address, MATRIOSHKA, a coin it never saw graduate.
    assert_eq!(
        w.lookup("receipts", json!({"mint": "<script>"}))
            .await
            .unwrap_err()
            .outcome,
        "refused"
    );
    let own = w.c.cfg.mint.clone();
    assert!(
        w.lookup("receipts", json!({"mint": own}))
            .await
            .unwrap_err()
            .words
            .contains("MATRIOSHKA")
    );
    let none = w
        .lookup("receipts", json!({"mint": addr(99, 9)}))
        .await
        .unwrap_err();
    assert_eq!(none.outcome, tools::EMPTY);
    assert!(none.words.contains("didn't see that coin graduate"));
}

#[tokio::test]
async fn receipts_name_the_seal_once_the_batch_lands() {
    let Some(w) = world().await else { return };
    let usqr = w.real_graduates().await;
    w.passed_graduates().await;
    {
        let mut st = w.svc.status.write().unwrap();
        st.anchor.state = "waiting".into();
        st.anchor.network = "mainnet".into();
    }
    // Waiting for the next run.
    let out = w
        .lookup("receipts", json!({"mint": USQR_MINT}))
        .await
        .unwrap();
    assert_eq!(
        out.body["flags"][0]["receipt"],
        "recorded at 02:32 UTC; not yet sealed on Solana: the next anchoring run commits it"
    );
    assert!(
        out.body["anchoring"]
            .as_str()
            .unwrap()
            .contains("every 10 minutes")
    );
    // Sealed at 02:40, before the pool died at 03:17.
    let tx = sig(7);
    let batch = w
        .seal("mainnet", &tx, 391_234_567, ts("2026-12-19 02:40:05+"))
        .await;
    let out = w
        .lookup("receipts", json!({"mint": USQR_MINT}))
        .await
        .unwrap();
    let f = &out.body["flags"][0];
    assert_eq!(
        f["receipt"],
        "recorded at 02:32 UTC; sealed on Solana at 02:40 UTC (slot 391,234,567)"
    );
    assert_eq!(f["sealed"], "sealed");
    assert_eq!(f["seal"]["batch"], batch);
    assert_eq!(f["seal"]["transaction"], tx.as_str());
    assert_eq!(f["seal"]["slot"], 391_234_567);
    assert!(
        f["seal"]["sealed_at"]
            .as_str()
            .unwrap()
            .starts_with("2026-12-19 02:40 UTC")
    );
    assert_eq!(f["sealed_before_it_died"], true);
    let links = viral::links_of(out.series.as_ref());
    assert_eq!(links[0]["seal"], tx.as_str());
    assert_eq!(links[0]["proof"], Flag::Screen(usqr).record().to_string());
    // The proof itself: landed, and it checks against the transaction.
    let record = Flag::Screen(usqr).record().to_string();
    let v = w.svc.proof_view(&record).await.unwrap();
    assert_eq!(v["state"], "landed", "{v}");
    assert_eq!(v["current_matches"], true);
    let p: mb_anchor::Proof = serde_json::from_value(v["proof"].clone()).unwrap();
    let chain = mb_anchor::ChainTx {
        memos: vec![p.memo.clone()],
        succeeded: true,
        signers: vec!["AnchorKeyReceipts".into()],
        slot: Some(391_234_567),
        block_time: Some(ts("2026-12-19 02:40:05+").timestamp()),
    };
    assert_eq!(p.check_chain(&chain), Ok(()));
    let committed: Value = serde_json::from_slice(&p.content_bytes().unwrap()).unwrap();
    assert_eq!(committed["rules"][0]["rule"], "split_supply");
    assert_eq!(committed["at"], "2026-12-19T02:32:28.000000Z");

    // A check made after the batch: not sealed yet, and a seal that came
    // after the pool died says so.
    let late = w
        .screen(USQR, ts("2026-12-19 09:00:00+"), false, json!([]))
        .await;
    w.seal("mainnet", &sig(8), 391_300_000, ts("2026-12-19 09:10:00+"))
        .await;
    let out = w
        .lookup("receipts", json!({"mint": USQR_MINT}))
        .await
        .unwrap();
    let flags = out.body["flags"].as_array().unwrap();
    let later = flags
        .iter()
        .find(|f| f["record"] == Flag::Screen(late).record().to_string())
        .unwrap();
    assert_eq!(later["sealed"], "sealed");
    assert_eq!(
        later["sealed_before_it_died"], false,
        "sealed at 09:10, after the pool died at 03:17"
    );
    assert_eq!(flags[0]["sealed_before_it_died"], true);
}

#[tokio::test]
async fn the_calls_are_counted_both_ways() {
    let Some(w) = world().await else { return };
    let usqr = w.real_graduates().await;
    w.passed_graduates().await;
    let out = w.lookup("receipts", json!({})).await.unwrap();
    assert_eq!(out.kind, "receipts");
    let b = &out.body;
    assert_eq!(b["graduates"], 5);
    assert_eq!(b["checked"], 5);
    assert_eq!(b["call"], receipts::CALL);
    // The check failed three real graduates: one died after it (USQR), two
    // kept their SOL. It passed two made-up ones: one died.
    assert_eq!(
        b["failed_check"],
        json!({"n": 3, "then_dead": 1, "dead_before_the_check": 0, "not_dead": 2})
    );
    assert_eq!(
        b["passed_check"],
        json!({"n": 2, "then_dead": 1, "not_dead": 1})
    );
    let calls = b["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 1);
    let c = &calls[0];
    assert_eq!(c["coin"], "$USQR");
    assert_eq!(c["record"], Flag::Screen(usqr).record().to_string());
    assert_eq!(
        c["receipt"],
        "recorded at 02:32 UTC; not yet sealed on Solana"
    );
    assert_eq!(c["minutes_from_check_to_dead"], 45);
    assert_eq!(
        c["failed"][0],
        "about 2,000 wallets hold exactly the same amount: 99.7% of the coin"
    );
    let links = viral::links_of(out.series.as_ref());
    assert_eq!(links.as_array().unwrap().len(), 1);
    assert_eq!(links[0]["proof"], Flag::Screen(usqr).record().to_string());
    // A window without graduates: nothing found.
    let none = w.lookup("receipts", json!({"hours": 1})).await.unwrap();
    assert_eq!(none.outcome, tools::EMPTY);
    assert!(w.lookup("receipts", json!({"hours": 999})).await.is_err());
}

#[tokio::test]
async fn an_ask_links_the_proof_page_and_the_panel_suggests_it() {
    let Some(w) = world().await else { return };
    let usqr = w.real_graduates().await;
    let kp = w.holder(1, 100_000_000);
    let cookie = w.login(&kp).await;
    let record = Flag::Screen(usqr).record().to_string();
    w.ai.push(tools_reply(&[("t1", "receipts", json!({}))]));
    w.ai.push(Reply::text(
        "The brain's check failed $USQR 15 minutes after it graduated: about 2,000 wallets held exactly the same amount, 99.7% of the coin. Its receipt: recorded at 02:32 UTC; not yet sealed on Solana [e1]. Its pool's SOL fell under 10% of what it graduated with 45 minutes after the check. Of 3 coins the check failed, 1 died after it and 2 didn't [e1].",
    ));
    let ev = w.ask(&cookie, "Prove the brain called it.").await;
    let a = answer_of(&ev);
    assert_eq!(a["flagged"], json!([]), "{a}");
    assert!(a["held_back"].is_null(), "{a}");
    let e = &a["evidence"][0];
    assert_eq!(e["kind"], "receipts");
    assert_eq!(e["links"][0]["proof"], record.as_str());
    assert_eq!(e["links"][0]["pool"], USQR);
    // The lookup's words reached the model with the receipt in them.
    let req = &w.ai.requests()[1];
    let sent = req["messages"].as_array().unwrap().last().unwrap()["content"][0]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        sent.contains("recorded at 02:32 UTC; not yet sealed on Solana"),
        "{sent}"
    );
    // The step shown while it runs.
    assert!(
        ev.iter()
            .any(|(n, v)| n == "step" && v.to_string().contains("where each was sealed")),
        "{ev:?}"
    );
    // The model is told about the lookup, and the panel suggests item 8.
    let tools_sent = w.ai.requests()[0]["tools"].clone();
    assert!(
        tools_sent
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "receipts")
    );
    let info = w.json("/api/community/ask", Some(&cookie)).await;
    let s: Vec<&str> = info["suggested"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x.as_str())
        .collect();
    assert!(s.contains(&"Prove the brain called it."), "{s:?}");
    let can: Vec<&str> = info["capabilities"]["can"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x.as_str())
        .collect();
    assert!(
        can.iter().any(|l| l.contains("sealed on Solana")),
        "{can:?}"
    );
}

/// Opt-in, never in the default run: the real model asks item 8's
/// questions once (`MB_ASK_REAL_MODEL=1`, `ANTHROPIC_API_KEY`) over the
/// three real graduates of 19 Dec 2026 and two made-up ones, anchoring off
/// as on the site. Prints every answer (and writes them to
/// `MB_ASK_REAL_OUT` when set) and checks only that each was answered from
/// `receipts` and none said a flag was sealed.
#[tokio::test]
#[ignore]
async fn real_model_proves_the_brain_called_it() {
    if std::env::var("MB_ASK_REAL_MODEL").as_deref() != Ok("1") {
        return;
    }
    let Some(w) = world().await else { return };
    w.real_graduates().await;
    w.passed_graduates().await;
    let kp = w.holder(1, 100_000_000);
    let cookie = w.login(&kp).await;
    mb_store::mind::set_setting(w.pg(), "community.ask.daily_asks", &json!(2000), "owner")
        .await
        .unwrap();
    let mut all = vec![];
    for q in [
        "Prove the brain called it.",
        &format!("Did the brain call $USQR before it emptied? Its mint is {USQR_MINT}."),
    ] {
        let ev = w.ask(&cookie, q).await;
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
        let text = a["text"].as_str().unwrap_or("").to_string();
        println!(
            "\n=== {q}\nlookups: {used:?}\nheld_back: {}\nflagged: {}\n--- answer\n{text}",
            a["held_back"], a["flagged"]
        );
        assert!(used.iter().any(|u| u == "receipts"), "{q}: used {used:?}");
        assert!(
            !text.contains("sealed on Solana at"),
            "{q}: nothing is sealed while anchoring is off"
        );
        all.push(json!({"question": q, "lookups": used, "answer": a}));
    }
    if let Ok(path) = std::env::var("MB_ASK_REAL_OUT") {
        std::fs::write(path, serde_json::to_string_pretty(&all).unwrap()).unwrap();
    }
}
