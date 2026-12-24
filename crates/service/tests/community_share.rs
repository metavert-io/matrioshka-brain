//! Sharing (`community::social`) end to end:
//! share cards made from a holder's own finished answers (asked through the
//! real Ask loop against `FakeAnthropic`), their public snapshot, page and
//! card, the caps and the take-downs; live alerts from the moves watch's
//! reads (a scripted reader) and their posts to Telegram and X (local fakes,
//! never the real services); the daily Brain Brief from stored looks and
//! quotes, its pages and pictures. Needs MB_TEST_DATABASE_URL (each test
//! makes and drops its own database).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::{delete, post};
use base64::Engine;
use chrono::{DateTime, Duration as Span, NaiveDate, TimeZone, Utc};
use mb_fakes::anthropic::Reply;
use mb_fakes::{FakeAnthropic, FakeSolana};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::chat::ChatConfig;
use mb_service::community::http::router_with;
use mb_service::community::live::{Reader, Script, Source};
use mb_service::community::social::{brief, post as posting, share};
use mb_service::community::{
    Community, Config, Network, TOKEN_2022, check, moves, parse_exclude, web,
};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community_share as store;
use mb_store::mind as m;
use serde_json::{Value, json};
use solana_keypair::Keypair;
use solana_signer::Signer;
use sqlx::Connection;

const OWNER: &str = "owner-token-for-share-tests-0123456789abcdef";
const KEY: &str = "test-anthropic-key";
const ORIGIN: &str = "http://localhost:4361";
const TOKENS: u64 = 1_000_000;
const WSOL: &str = "So11111111111111111111111111111111111111112";
const USDC: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
const TG_TOKEN: &str = "123456:test-telegram-token";
const TG_CHAT: &str = "-1001234567890";

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pshare_{n:x}");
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

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 19, 1, 0, 0).unwrap()
}

struct World {
    svc: Service,
    c: Arc<Community>,
    fake: FakeSolana,
    ai: FakeAnthropic,
    url: String,
    http: reqwest::Client,
    script: Arc<Script>,
    reader: Reader,
    _db: Db,
    _dir: tempfile::TempDir,
}

/// The edition's mint with 1,000,000,000 tokens, 200,000,000 of them in its
/// pool and 100,000,000 with the treasury; Ask on; the app on a local port.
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
    // The opt-in real-model run (`real_model_answers_share_and_render`).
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
    // The pages with the app's own index.html, under the security headers.
    let web_dir = dir.path().join("web");
    std::fs::create_dir_all(web_dir.join("assets")).unwrap();
    std::fs::write(
        web_dir.join("index.html"),
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"UTF-8\" />\n<meta name=\"description\" content=\"Matrioshka.\" />\n<title>Matrioshka</title>\n<script type=\"module\" crossorigin src=\"/assets/index-T3st.js\"></script>\n</head>\n<body><div id=\"root\"></div></body>\n</html>\n",
    )
    .unwrap();
    let app = web::edge(web::serve(
        router_with(svc.clone(), Some(c.clone())),
        web_dir,
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let script = Arc::new(Script::default());
    let reader = Reader::new(Source::Script(script.clone()), svc.store.pg.clone(), 30_000);
    let w = World {
        svc,
        c,
        fake,
        ai,
        url,
        http: reqwest::Client::new(),
        script,
        reader,
        _db: db,
        _dir: dir,
    };
    m::set_setting(w.pg(), "community.ask.mode", &json!("on"), "owner")
        .await
        .unwrap();
    // The share screen (TM-5) has its own test; elsewhere no screen reply
    // is scripted.
    m::set_setting(w.pg(), "community.ask.share_screen", &json!(false), "owner")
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

    async fn get(
        &self,
        path: &str,
        cookie: Option<&str>,
        bearer: Option<&str>,
    ) -> reqwest::Response {
        let mut r = self.http.get(format!("{}{path}", self.url));
        if let Some(c) = cookie {
            r = r.header("cookie", c);
        }
        if let Some(b) = bearer {
            r = r.bearer_auth(b);
        }
        r.send().await.unwrap()
    }

    async fn json(&self, path: &str, cookie: Option<&str>) -> Value {
        let r = self.get(path, cookie, None).await;
        assert_eq!(r.status(), 200, "{path}");
        r.json().await.unwrap()
    }

    async fn post(
        &self,
        path: &str,
        cookie: Option<&str>,
        bearer: Option<&str>,
        body: Value,
    ) -> reqwest::Response {
        let mut r = self
            .http
            .post(format!("{}{path}", self.url))
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .body(body.to_string());
        if let Some(c) = cookie {
            r = r.header("cookie", c);
        }
        if let Some(b) = bearer {
            r = r.bearer_auth(b);
        }
        r.send().await.unwrap()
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
                None,
                json!({"wallet": wallet, "signature": sig.to_string(), "nonce": v["nonce"]}),
            )
            .await;
        assert_eq!(r.status(), 200);
        let set = r.headers()["set-cookie"].to_str().unwrap().to_string();
        set.split(';').next().unwrap().to_string()
    }

    /// Asks through the real loop; the answer event.
    async fn ask(&self, cookie: &str, q: &str) -> Value {
        let r = self
            .post(
                "/api/community/ask/ask",
                Some(cookie),
                None,
                json!({"text": q}),
            )
            .await;
        assert_eq!(r.status(), 200);
        let text = r.text().await.unwrap();
        for block in text.split("\n\n") {
            if block
                .lines()
                .any(|l| l.trim() == "event: answer" || l.trim() == "event:answer")
            {
                let data: String = block
                    .lines()
                    .filter_map(|l| l.strip_prefix("data:"))
                    .map(str::trim_start)
                    .collect();
                return serde_json::from_str(&data).unwrap();
            }
        }
        panic!("no answer in {text}");
    }

    /// A finished turn of `wallet`'s, written directly.
    async fn turn(&self, wallet: &str, question: &str, answer: &str, state: &str) -> i64 {
        let conv: i64 = sqlx::query_scalar(
            "INSERT INTO community_ask_conversations (wallet, title, created_at, updated_at) VALUES ($1, 'x', $2, $2) RETURNING id",
        )
        .bind(wallet)
        .bind(self.c.now())
        .fetch_one(self.pg())
        .await
        .unwrap();
        sqlx::query_scalar(
            "INSERT INTO community_ask_turns (conversation, wallet, at, question, answer, model, state, evidence, flagged)
             VALUES ($1, $2, $3, $4, $5, 'm', $6, '[]', '[]') RETURNING id",
        )
        .bind(conv)
        .bind(wallet)
        .bind(self.c.now())
        .bind(question)
        .bind(answer)
        .bind(state)
        .fetch_one(self.pg())
        .await
        .unwrap()
    }

    async fn share(&self, cookie: &str, turn: i64) -> reqwest::Response {
        self.post(
            "/api/community/ask/shares",
            Some(cookie),
            None,
            json!({"turn": turn}),
        )
        .await
    }

    async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
            .fetch_one(self.pg())
            .await
            .unwrap()
    }
}

fn png_size(b: &[u8]) -> (u32, u32) {
    assert_eq!(&b[..8], b"\x89PNG\r\n\x1a\n");
    (
        u32::from_be_bytes(b[16..20].try_into().unwrap()),
        u32::from_be_bytes(b[20..24].try_into().unwrap()),
    )
}

#[tokio::test]
async fn a_holder_shares_an_answer_and_the_world_sees_its_card() {
    let Some(w) = world().await else { return };
    let kp = w.holder(10, 2_000_000);
    let wallet = kp.pubkey().to_string();
    let cookie = w.login(&kp).await;
    w.ai.push(Reply::text(&format!(
        "Of 2 coins that graduated today, 1 is dead: its pool kept under 10% of its SOL. Your wallet {wallet} wasn't involved."
    )));
    let a = w
        .ask(
            &cookie,
            &format!("How many graduates died today? I'm {wallet}, see https://evil.example/x"),
        )
        .await;
    let turn = a["turn"].as_i64().unwrap();

    let r = w.share(&cookie, turn).await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["existing"], false);
    assert_eq!(
        (v["made_today"].as_i64(), v["cap"].as_i64()),
        (Some(1), Some(share::PER_DAY))
    );
    let id = v["share"]["id"].as_str().unwrap().to_string();
    assert!(share::valid_id(&id));
    assert_eq!(v["share"]["url"], format!("/s/{id}"));
    assert_eq!(v["share"]["link"], format!("http://localhost:4361/s/{id}"));

    // The snapshot: public, frozen, and never the wallet.
    let r = w
        .get(&format!("/api/community/shares/{id}"), None, None)
        .await;
    assert_eq!(r.status(), 200);
    let raw = r.text().await.unwrap();
    assert!(!raw.contains(&wallet), "the wallet in {raw}");
    let short = format!("{}…{}", &wallet[..4], &wallet[wallet.len() - 4..]);
    assert!(!raw.contains(&short), "{raw}");
    assert!(!raw.contains("evil.example"), "{raw}");
    let s: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(s["format"], "mb-share/1");
    assert!(
        s["answer"]
            .as_str()
            .unwrap()
            .contains("a wallet wasn't involved")
    );
    // "under 10%" is the definition, not a finding: no big number here.
    assert!(s["headline"]["number"].is_null(), "{}", s["headline"]);
    assert!(
        s["question"]
            .as_str()
            .unwrap()
            .starts_with("How many graduates died today?")
    );
    assert!(s.get("wallet").is_none());

    // Sharing it again gives the same share and counts nothing.
    let v: Value = w.share(&cookie, turn).await.json().await.unwrap();
    assert_eq!(
        (v["existing"].as_bool(), v["share"]["id"].as_str()),
        (Some(true), Some(id.as_str()))
    );
    assert_eq!(v["made_today"], 1);

    // The page: the app's own, with the card's tags, under the security headers.
    let r = w.get(&format!("/s/{id}"), None, None).await;
    assert_eq!(r.status(), 200);
    let csp = r.headers()["content-security-policy"]
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        csp.contains("script-src 'self';") && csp.contains("img-src 'self'"),
        "{csp}"
    );
    assert!(
        r.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    let page = r.text().await.unwrap();
    assert!(
        page.contains(&format!(
            r#"<meta property="og:image" content="http://localhost:4361/s/{id}.png" />"#
        )),
        "{page}"
    );
    assert!(page.contains(r#"<meta name="twitter:card" content="summary_large_image" />"#));
    assert!(page.contains("og:title") && page.contains("How many graduates died today?"));
    assert!(
        page.contains(r#"<script type="module" crossorigin src="/assets/index-T3st.js"></script>"#)
    );
    assert_eq!(page.matches("<script").count(), 1, "no inline script added");
    assert!(!page.contains(&wallet));

    // The card: a 1200×630 PNG.
    let r = w.get(&format!("/s/{id}.png"), None, None).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["content-type"], "image/png");
    assert_eq!(png_size(&r.bytes().await.unwrap()), (1200, 630));

    // The sharer's list; deleting takes it off the web; the day's count stays.
    let mine = w.json("/api/community/ask/shares", Some(&cookie)).await;
    assert_eq!(mine["shares"].as_array().unwrap().len(), 1);
    assert_eq!(mine["shares"][0]["id"], id.as_str());
    assert!(mine["shares"][0].get("wallet").is_none());
    let r = w
        .post(
            &format!("/api/community/ask/shares/{id}/delete"),
            Some(&cookie),
            None,
            json!({}),
        )
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(
        w.get(&format!("/api/community/shares/{id}"), None, None)
            .await
            .status(),
        404
    );
    assert_eq!(
        w.get(&format!("/s/{id}.png"), None, None).await.status(),
        404
    );
    let r = w.get(&format!("/s/{id}"), None, None).await;
    assert_eq!(r.status(), 404);
    assert!(!r.text().await.unwrap().contains("og:image"));
    let mine = w.json("/api/community/ask/shares", Some(&cookie)).await;
    assert_eq!(
        (
            mine["shares"].as_array().unwrap().len(),
            mine["made_today"].as_i64()
        ),
        (0, Some(1))
    );
}

#[tokio::test]
async fn only_the_asker_shares_only_finished_answers_within_the_day_s_cap() {
    let Some(w) = world().await else { return };
    let kp = w.holder(11, 2_000_000);
    let other = w.holder(12, 2_000_000);
    let wallet = kp.pubkey().to_string();
    let cookie = w.login(&kp).await;
    let other_cookie = w.login(&other).await;
    let mine = w
        .turn(&wallet, "Which coins graduated?", "Two did.", "done")
        .await;

    // Signed out, another site, someone else's answer, a missing one.
    assert_eq!(
        w.http
            .post(format!("{}/api/community/ask/shares", w.url))
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .body(json!({"turn": mine}).to_string())
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    let r = w
        .http
        .post(format!("{}/api/community/ask/shares", w.url))
        .header("origin", "https://evil.example")
        .header("content-type", "application/json")
        .header("cookie", &cookie)
        .body(json!({"turn": mine}).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
    let r = w.share(&other_cookie, mine).await;
    assert_eq!(r.status(), 404);
    assert_eq!(r.json::<Value>().await.unwrap()["code"], "not_found");
    assert_eq!(w.share(&cookie, 999_999).await.status(), 404);

    // Not finished: running, failed, held back.
    for state in ["running", "failed", "held"] {
        let t = w.turn(&wallet, "q", "a", state).await;
        let r = w.share(&cookie, t).await;
        assert_eq!(r.status(), 409, "{state}");
        let v: Value = r.json().await.unwrap();
        assert_eq!(v["code"], "not_shareable");
        assert_eq!(v["error"], "Only a finished answer can be shared.");
    }
    // A question that repeats the model's rules isn't shared.
    let rules: String = mb_service::community::ask::engine::RULES
        .chars()
        .take(300)
        .collect();
    let t = w.turn(&wallet, &rules, "a", "done").await;
    assert_eq!(w.share(&cookie, t).await.status(), 409);

    // Twenty a day; deleting one gives nothing back.
    let mut ids = vec![];
    for i in 0..share::PER_DAY {
        let t = w
            .turn(&wallet, &format!("Question {i}"), "An answer.", "done")
            .await;
        let r = w.share(&cookie, t).await;
        assert_eq!(r.status(), 200, "share {i}");
        ids.push(
            r.json::<Value>().await.unwrap()["share"]["id"]
                .as_str()
                .unwrap()
                .to_string(),
        );
    }
    let t = w.turn(&wallet, "One more", "An answer.", "done").await;
    let r = w.share(&cookie, t).await;
    assert_eq!(r.status(), 429);
    assert_eq!(r.json::<Value>().await.unwrap()["code"], "share_limit");
    w.post(
        &format!("/api/community/ask/shares/{}/delete", ids[0]),
        Some(&cookie),
        None,
        json!({}),
    )
    .await;
    assert_eq!(w.share(&cookie, t).await.status(), 429);
    // Someone else's share can't be deleted by this wallet.
    let r = w
        .post(
            &format!("/api/community/ask/shares/{}/delete", ids[1]),
            Some(&other_cookie),
            None,
            json!({}),
        )
        .await;
    assert_eq!(r.status(), 404);
    // The next UTC day the wallet shares again.
    w.c.set_now(Some(t0() + Span::days(1)));
    assert_eq!(w.share(&cookie, t).await.status(), 200);
}

#[tokio::test]
async fn an_answer_about_the_wallet_s_own_coins_shares_no_amounts() {
    let Some(w) = world().await else { return };
    let kp = w.holder(13, 2_000_000);
    let wallet = kp.pubkey().to_string();
    let cookie = w.login(&kp).await;
    let t = w
        .turn(
            &wallet,
            "Roast my bags: 1,234,567 $FOO and 3.2 SOL",
            "You hold 7 coins that graduated; 4 emptied within an hour. $FOO: 1,234,567 tokens worth 3.2 SOL, kept 3%.",
            "done",
        )
        .await;
    sqlx::query(
        "INSERT INTO community_ask_lookups (turn, tool, outcome) VALUES ($1, 'my_bags', 'found')",
    )
    .bind(t)
    .execute(w.pg())
    .await
    .unwrap();
    let v: Value = w.share(&cookie, t).await.json().await.unwrap();
    assert_eq!(v["share"]["bags"], true);
    // The question the holder posts from (review F2) has no amounts either (F3).
    assert_eq!(
        v["share"]["question"],
        "Roast my bags: ••• $FOO and ••• SOL"
    );
    let s = w
        .json(
            &format!(
                "/api/community/shares/{}",
                v["share"]["id"].as_str().unwrap()
            ),
            None,
        )
        .await;
    let a = s["answer"].as_str().unwrap();
    assert!(
        a.contains("You hold 7 coins") && a.contains("kept 3%"),
        "{a}"
    );
    assert!(!a.contains("1,234,567") && !a.contains("3.2 SOL"), "{a}");
    assert!(!s.to_string().contains(&wallet));
    assert!(
        !s.to_string().contains("1,234,567") && !s.to_string().contains("3.2"),
        "{s}"
    );
    // Nor the page's title.
    let page = w
        .get(
            &format!("/s/{}", v["share"]["id"].as_str().unwrap()),
            None,
            None,
        )
        .await
        .text()
        .await
        .unwrap();
    assert!(!page.contains("1,234,567") && !page.contains("3.2 SOL"));
}

/// For now Wallet Forensics is for holders: an answer that read it (this
/// turn, or an earlier one of its conversation) isn't made into a public
/// card, and one shared before is neither handed back nor served (review
/// F1); one that only tried (refused, no evidence kept) still shares.
#[tokio::test]
async fn an_answer_that_read_wallet_forensics_is_not_shared() {
    let Some(w) = world().await else { return };
    let kp = w.holder(14, 2_000_000);
    let wallet = kp.pubkey().to_string();
    let cookie = w.login(&kp).await;
    let t = w
        .turn(
            &wallet,
            "Who's behind $FOO's early buying?",
            "Two of its early buyers are joined by a paper trail.",
            "done",
        )
        .await;
    // Shared while it carried no Wallet Forensics evidence (as a card made
    // before the section was for holders would be): public for now.
    let v: Value = w.share(&cookie, t).await.json().await.unwrap();
    let id = v["share"]["id"].as_str().unwrap().to_string();
    assert_eq!(
        w.get(&format!("/api/community/shares/{id}"), None, None)
            .await
            .status(),
        200
    );
    sqlx::query(
        "UPDATE community_ask_turns SET evidence = '[{\"id\": \"e1\", \"kind\": \"forensics_coin\", \"label\": \"Wallet Forensics\"}]' WHERE id = $1",
    )
    .bind(t)
    .execute(w.pg())
    .await
    .unwrap();
    let r = w.share(&cookie, t).await;
    assert_eq!(r.status(), 409, "not the old card handed back");
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["code"], "not_shareable");
    // The old card is served nowhere: its JSON, its page, its picture.
    for path in [
        format!("/api/community/shares/{id}"),
        format!("/s/{id}"),
        format!("/s/{id}.png"),
    ] {
        assert_eq!(w.get(&path, None, None).await.status(), 404, "{path}");
    }
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .contains("Wallet Forensics, which is currently for MATRIOSHKA holders"),
        "{v}"
    );
    // A follow-up in the same conversation: refused too.
    let conv: i64 =
        sqlx::query_scalar("SELECT conversation FROM community_ask_turns WHERE id = $1")
            .bind(t)
            .fetch_one(w.pg())
            .await
            .unwrap();
    let next: i64 = sqlx::query_scalar(
        "INSERT INTO community_ask_turns (conversation, wallet, at, question, answer, model, state, evidence, flagged)
         VALUES ($1, $2, $3, 'And the other one?', 'The same pair.', 'm', 'done', '[]', '[]') RETURNING id",
    )
    .bind(conv)
    .bind(&wallet)
    .bind(w.c.now())
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!(w.share(&cookie, next).await.status(), 409);
    // A lookup that was refused (it kept no evidence) doesn't stop a share.
    let tried = w
        .turn(
            &wallet,
            "Do these wallets move together?",
            "Wallet Forensics is currently for holders of 200,000 MATRIOSHKA or more.",
            "done",
        )
        .await;
    sqlx::query(
        "INSERT INTO community_ask_lookups (turn, tool, outcome) VALUES ($1, 'wallets_together', 'refused')",
    )
    .bind(tried)
    .execute(w.pg())
    .await
    .unwrap();
    assert_eq!(w.share(&cookie, tried).await.status(), 200);
}

/// SEC-S2: a follow-up in a conversation whose earlier turn read the
/// wallet's own coins or trades shares with the same redaction: its amounts
/// masked, `bags` set (the warning), whatever the model wrote.
#[tokio::test]
async fn a_follow_up_to_an_answer_about_the_wallet_shares_no_amounts() {
    let Some(w) = world().await else { return };
    let kp = w.holder(15, 2_000_000);
    let wallet = kp.pubkey().to_string();
    let cookie = w.login(&kp).await;
    let first = w
        .turn(
            &wallet,
            "Roast my bags",
            "You hold 7 coins that graduated; $FOO is 1,234,567 tokens worth 3.2 SOL.",
            "done",
        )
        .await;
    sqlx::query(
        "INSERT INTO community_ask_lookups (turn, tool, outcome) VALUES ($1, 'my_bags', 'found')",
    )
    .bind(first)
    .execute(w.pg())
    .await
    .unwrap();
    let conv: i64 =
        sqlx::query_scalar("SELECT conversation FROM community_ask_turns WHERE id = $1")
            .bind(first)
            .fetch_one(w.pg())
            .await
            .unwrap();
    // The follow-up ran no wallet lookup itself.
    async fn next(w: &World, wallet: &str, q: &str, a: &str, conv: i64) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO community_ask_turns (conversation, wallet, at, question, answer, model, state, evidence, flagged)
             VALUES ($1, $2, $3, $4, $5, 'm', 'done', '[]', '[]') RETURNING id",
        )
        .bind(conv)
        .bind(wallet)
        .bind(w.c.now())
        .bind(q)
        .bind(a)
        .fetch_one(w.pg())
        .await
        .unwrap()
    }
    let follow = next(
        &w,
        &wallet,
        "Sum it up for me",
        "In all your 7 coins are worth 12.75 SOL; 1,234,567 $FOO is the biggest.",
        conv,
    )
    .await;
    let v: Value = w.share(&cookie, follow).await.json().await.unwrap();
    assert_eq!(v["share"]["bags"], true, "{v}");
    let s = w
        .json(
            &format!(
                "/api/community/shares/{}",
                v["share"]["id"].as_str().unwrap()
            ),
            None,
        )
        .await;
    let text = s.to_string();
    assert!(
        !text.contains("12.75") && !text.contains("1,234,567"),
        "{text}"
    );
    assert!(!text.contains(&wallet));

    // Evidence of the wallet's holding (exit_math with a share of it) counts too.
    let conv2: i64 = sqlx::query_scalar(
        "INSERT INTO community_ask_conversations (wallet, title, created_at, updated_at) VALUES ($1, 'y', $2, $2) RETURNING id",
    )
    .bind(&wallet)
    .bind(w.c.now())
    .fetch_one(w.pg())
    .await
    .unwrap();
    let held = next(
        &w,
        &wallet,
        "What would half of mine return?",
        "About 4.4 SOL for 617,283 tokens.",
        conv2,
    )
    .await;
    sqlx::query("UPDATE community_ask_turns SET evidence = $2 WHERE id = $1")
        .bind(held)
        .bind(json!([{"id": "e1", "kind": "wallet", "ref": null, "label": "Your holding"}]))
        .execute(w.pg())
        .await
        .unwrap();
    let after = next(
        &w,
        &wallet,
        "And a quarter?",
        "About 2.3 SOL for 308,641 tokens.",
        conv2,
    )
    .await;
    let v: Value = w.share(&cookie, after).await.json().await.unwrap();
    assert_eq!(v["share"]["bags"], true, "{v}");

    // A conversation that never read the wallet shares as before.
    let conv3: i64 = sqlx::query_scalar(
        "INSERT INTO community_ask_conversations (wallet, title, created_at, updated_at) VALUES ($1, 'z', $2, $2) RETURNING id",
    )
    .bind(&wallet)
    .bind(w.c.now())
    .fetch_one(w.pg())
    .await
    .unwrap();
    let plain = next(
        &w,
        &wallet,
        "What graduated?",
        "12 coins, 1,234 SOL in all.",
        conv3,
    )
    .await;
    let v: Value = w.share(&cookie, plain).await.json().await.unwrap();
    assert_eq!(v["share"]["bags"], false, "{v}");
    // A later turn never makes an earlier one sensitive.
    let later = next(&w, &wallet, "Roast my bags", "x", conv3).await;
    sqlx::query(
        "INSERT INTO community_ask_lookups (turn, tool, outcome) VALUES ($1, 'my_bags', 'found')",
    )
    .bind(later)
    .execute(w.pg())
    .await
    .unwrap();
    let read = |turn: i64| {
        mb_store::community_share::conversation_read_wallet(
            w.pg(),
            turn,
            &["my_bags", "my_trades"],
            &["bags", "my_bags", "holdings", "wallet"],
        )
    };
    assert!(!read(plain).await.unwrap());
    assert!(read(later).await.unwrap());
}

/// TM-5: a share's question and first line are screened before it is
/// published; a refused one isn't made, and nothing is published when they
/// can't be checked.
#[tokio::test]
async fn a_share_s_words_are_screened_before_it_is_published() {
    let Some(w) = world().await else { return };
    m::set_setting(w.pg(), "community.ask.share_screen", &json!(true), "owner")
        .await
        .unwrap();
    let kp = w.holder(16, 2_000_000);
    let wallet = kp.pubkey().to_string();
    let cookie = w.login(&kp).await;
    let t = w
        .turn(
            &wallet,
            "Is this one a gem? join t dot me slash pumpcalls",
            "12 of 40 graduates kept their pool for an hour.",
            "done",
        )
        .await;
    w.ai.push(Reply::text(
        r#"{"ok": false, "reason": "It points to a Telegram group."}"#,
    ));
    let r = w.share(&cookie, t).await;
    assert_eq!(r.status(), 409);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["code"], "share_refused");
    assert_eq!(v["error"], "It points to a Telegram group.");
    assert_eq!(w.count("SELECT count(*) FROM community_shares").await, 0);
    // What the screen read: the question and the line, each fenced.
    let req = w.ai.requests().last().unwrap().clone();
    let text = req["messages"][0]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("<question-") && text.contains("<line-"),
        "{text}"
    );
    assert!(
        text.contains("pumpcalls") && text.contains("12 of 40 graduates"),
        "{text}"
    );
    assert!(
        req["system"][0]["text"]
            .as_str()
            .unwrap()
            .contains("share card")
    );
    // The model's call is counted like any screen's.
    assert!(
        w.count("SELECT count(*) FROM chat_calls WHERE model = 'claude-haiku-5-5'")
            .await
            >= 1
    );
    // Accepted: published.
    let ok = w
        .turn(
            &wallet,
            "What graduated today?",
            "12 of 40 graduates kept their pool.",
            "done",
        )
        .await;
    w.ai.push(Reply::text(r#"{"ok": true, "reason": ""}"#));
    assert_eq!(w.share(&cookie, ok).await.status(), 200);
    // The screen can't run (its call fails): nothing is published.
    let other = w.turn(&wallet, "And yesterday?", "9 of 31.", "done").await;
    let r = w.share(&cookie, other).await;
    assert_eq!(r.status(), 503, "the fake's empty script fails the call");
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["code"], "share_unchecked");
    assert_eq!(w.count("SELECT count(*) FROM community_shares").await, 1);
    // At the chat budget nothing is sent.
    m::set_setting(w.pg(), "chat.daily_usd", &json!(0.0), "owner")
        .await
        .unwrap();
    let calls = w.ai.calls();
    let r = w.share(&cookie, other).await;
    assert_eq!(r.status(), 429);
    assert_eq!(w.ai.calls(), calls);
}

#[tokio::test]
async fn the_owner_lists_and_takes_down_any_share_with_the_token_only() {
    let Some(w) = world().await else { return };
    let kp = w.holder(14, 2_000_000);
    let wallet = kp.pubkey().to_string();
    let cookie = w.login(&kp).await;
    let t = w
        .turn(&wallet, "What graduated?", "Two coins.", "done")
        .await;
    let id = w.share(&cookie, t).await.json::<Value>().await.unwrap()["share"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    // A holder's cookie never opens the owner's routes.
    assert_eq!(
        w.get("/api/community/owner/shares", Some(&cookie), None)
            .await
            .status(),
        403
    );
    assert_eq!(
        w.post(
            &format!("/api/community/owner/shares/{id}/delete"),
            Some(&cookie),
            None,
            json!({})
        )
        .await
        .status(),
        403
    );
    let r = w
        .get("/api/community/owner/shares", None, Some(OWNER))
        .await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["shares"][0]["id"], id.as_str());
    let short = v["shares"][0]["wallet"].as_str().unwrap();
    assert!(
        short.contains('…') && short.len() < 20 && !v.to_string().contains(&wallet),
        "{v}"
    );
    let r = w
        .post(
            &format!("/api/community/owner/shares/{id}/delete"),
            None,
            Some(OWNER),
            json!({}),
        )
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(
        w.get(&format!("/api/community/shares/{id}"), None, None)
            .await
            .status(),
        404
    );
}

// ---- alerts and posting ----

/// What the fake channels were asked to do.
#[derive(Default)]
struct Seen {
    calls: Mutex<Vec<(String, Value)>>,
    next: Mutex<i64>,
}

impl Seen {
    fn calls(&self, what: &str) -> Vec<Value> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, _)| k == what)
            .map(|(_, v)| v.clone())
            .collect()
    }
    fn push(&self, what: &str, v: Value) -> i64 {
        self.calls.lock().unwrap().push((what.into(), v));
        let mut n = self.next.lock().unwrap();
        *n += 1;
        *n
    }
}

/// The X keys the fake knows.
fn x_keys() -> posting::XKeys {
    posting::XKeys {
        api_key: "test-api-key".into(),
        api_secret: "test-api-secret".into(),
        access_token: "test-access-token".into(),
        access_secret: "test-access-secret".into(),
    }
}

/// An OAuth header's fields.
fn oauth_fields(h: &str) -> HashMap<String, String> {
    h.trim_start_matches("OAuth ")
        .split(", ")
        .filter_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            Some((k.to_string(), v.trim_matches('"').to_string()))
        })
        .collect()
}

/// Whether X's fake would accept the request's signature.
fn signed(h: &HeaderMap, method: &str, url: &str) -> bool {
    let Some(auth) = h.get("authorization").and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let f = oauth_fields(auth);
    let (Some(nonce), Some(ts)) = (f.get("oauth_nonce"), f.get("oauth_timestamp")) else {
        return false;
    };
    let want = posting::oauth_header(&x_keys(), method, url, &[], nonce, ts.parse().unwrap_or(0));
    want == auth
}

/// Telegram's and X's APIs on local ports, recording every call.
async fn fake_channels() -> (Arc<Seen>, String, String) {
    let seen = Arc::new(Seen::default());
    let tg = Router::new()
        .route(
            "/{bot}/{method}",
            post(
                |State(s): State<Arc<Seen>>,
                 Path((bot, method)): Path<(String, String)>,
                 h: HeaderMap,
                 body: axum::body::Bytes| async move {
                    if bot != format!("bot{TG_TOKEN}") {
                        return (
                            axum::http::StatusCode::UNAUTHORIZED,
                            axum::Json(json!({"ok": false, "description": "Unauthorized"})),
                        );
                    }
                    let ctype = h
                        .get("content-type")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string();
                    let v = if ctype.starts_with("application/json") {
                        serde_json::from_slice(&body).unwrap_or(Value::Null)
                    } else {
                        let text = String::from_utf8_lossy(&body);
                        json!({"multipart": body.windows(4).any(|w| w == b"\x89PNG"),
                           "chat_id": text.contains(TG_CHAT),
                           "caption": text.contains("Brain Brief")})
                    };
                    let id = s.push(&method, v);
                    (
                        axum::http::StatusCode::OK,
                        axum::Json(json!({"ok": true, "result": {"message_id": 1000 + id}})),
                    )
                },
            ),
        )
        .with_state(seen.clone());
    let x = Router::new()
        .route(
            "/2/tweets",
            post(
                |State(s): State<Arc<Seen>>, h: HeaderMap, body: axum::body::Bytes| async move {
                    let host = h
                        .get("host")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string();
                    if !signed(&h, "POST", &format!("http://{host}/2/tweets")) {
                        return (
                            axum::http::StatusCode::UNAUTHORIZED,
                            axum::Json(json!({"title": "Unauthorized"})),
                        );
                    }
                    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                    let id = s.push("tweet", v);
                    (
                        axum::http::StatusCode::CREATED,
                        axum::Json(json!({"data": {"id": format!("{}", 9000 + id), "text": "x"}})),
                    )
                },
            ),
        )
        .route(
            "/2/tweets/{id}",
            delete(
                |State(s): State<Arc<Seen>>, h: HeaderMap, Path(id): Path<String>| async move {
                    let host = h
                        .get("host")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string();
                    if !signed(&h, "DELETE", &format!("http://{host}/2/tweets/{id}")) {
                        return (
                            axum::http::StatusCode::UNAUTHORIZED,
                            axum::Json(json!({"title": "Unauthorized"})),
                        );
                    }
                    s.push("untweet", json!(id));
                    (
                        axum::http::StatusCode::OK,
                        axum::Json(json!({"data": {"deleted": true}})),
                    )
                },
            ),
        )
        .route(
            "/2/media/upload",
            post(
                |State(s): State<Arc<Seen>>, h: HeaderMap, body: axum::body::Bytes| async move {
                    let host = h
                        .get("host")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string();
                    if !signed(&h, "POST", &format!("http://{host}/2/media/upload")) {
                        return (
                            axum::http::StatusCode::UNAUTHORIZED,
                            axum::Json(json!({"title": "Unauthorized"})),
                        );
                    }
                    let png = body.windows(4).any(|w| w == b"\x89PNG");
                    let id = s.push("media", json!({"png": png}));
                    (
                        axum::http::StatusCode::OK,
                        axum::Json(json!({"data": {"id": format!("{}", 7000 + id)}})),
                    )
                },
            ),
        )
        .with_state(seen.clone());
    let serve = |app: Router| async move {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        url
    };
    let tg_url = serve(tg).await;
    let x_url = serve(x).await;
    (seen, tg_url, x_url)
}

fn token_account(lamports_of_sol: f64) -> Value {
    let mut d = vec![0u8; 165];
    d[64..72].copy_from_slice(&((lamports_of_sol * 1e9) as u64).to_le_bytes());
    json!({"data": [base64::engine::general_purpose::STANDARD.encode(&d), "base64"],
           "owner": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", "lamports": 2039280, "executable": false})
}

impl World {
    async fn hot_pool(&self, pool: &str, vault: &str) {
        sqlx::query(
            "INSERT INTO pools (address, dex, base_mint, quote_mint, tier, quote_vault, base_vault)
             VALUES ($1, 'pumpswap', $2, $3, 'hot', $4, 'bv')",
        )
        .bind(pool)
        .bind(addr(77, 1))
        .bind(WSOL)
        .bind(vault)
        .execute(self.pg())
        .await
        .unwrap();
    }

    async fn graduate(&self, pool: &str, mint: &str, symbol: &str, at: DateTime<Utc>, vault: &str) {
        sqlx::query(
            "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, symbol, name, decimals,
                base_raw, quote_raw, base_vault, quote_vault, lp_mint)
             VALUES ($1, $2, $3, 1, $4, $5, $5, 6, 206900000000000, 85000000000, 'bv', $6, 'lp')",
        )
        .bind(pool)
        .bind(mint)
        .bind(format!("sig-{pool}"))
        .bind(at)
        .bind(symbol)
        .bind(vault)
        .execute(self.pg())
        .await
        .unwrap();
    }

    /// One pass of the moves watch with these SOL readings, in key order.
    async fn read(
        &self,
        at: DateTime<Utc>,
        sols: &[f64],
        tracks: &mut HashMap<String, moves::Track>,
    ) {
        self.c.set_now(Some(at));
        self.script.answer(
            "getMultipleAccounts",
            "",
            json!({"context": {"slot": 9}, "value": sols.iter().map(|s| token_account(*s)).collect::<Vec<_>>()}),
        );
        moves::pass(&self.svc, &self.c, &self.reader, tracks, at)
            .await
            .unwrap();
    }

    async fn wait_for(&self, sql: &str, n: i64) {
        for _ in 0..100 {
            if self.count(sql).await >= n {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("waited for {sql} to reach {n}");
    }
}

#[tokio::test]
async fn a_pool_that_empties_in_minutes_makes_one_alert_posted_and_taken_down() {
    let Some(w) = world().await else { return };
    m::set_setting(w.pg(), "community.social.post", &json!(true), "owner")
        .await
        .unwrap();
    let (seen, tg, x) = fake_channels().await;
    w.c.social.set_channels(posting::Channels::new(
        Some(posting::Telegram::new(TG_TOKEN, TG_CHAT, &tg)),
        Some(posting::X::new(x_keys(), &x)),
    ));
    let hot = addr(30, 2);
    let grad = addr(31, 2);
    let grad_mint = addr(32, 2);
    w.hot_pool(&hot, "vault-hot").await;
    w.graduate(
        &grad,
        &grad_mint,
        "USQR",
        t0() - Span::minutes(20),
        "vault-grad",
    )
    .await;
    let mut tracks = HashMap::new();

    // The graduate's SOL is read in the hot pools' call.
    w.read(t0(), &[100.0, 5066.0], &mut tracks).await;
    let keys = &w.script.calls("getMultipleAccounts")[0][0];
    assert_eq!(keys, &json!(["vault-hot", "vault-grad"]));
    w.read(t0() + Span::seconds(15), &[100.0, 4000.0], &mut tracks)
        .await;
    assert_eq!(w.count("SELECT count(*) FROM community_alerts").await, 0);
    w.read(t0() + Span::seconds(240), &[100.0, 0.4], &mut tracks)
        .await;
    let a: (String, String, bool, bool, i32) = sqlx::query_as(
        "SELECT pool, words, graduated, evidence IS NOT NULL, window_s FROM community_alerts",
    )
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!(a.0, grad);
    assert_eq!(
        a.1,
        "$USQR's pool lost 99% of its SOL in 4 minutes: 5,066 → 0.4 SOL"
    );
    assert!(a.2 && a.3);
    assert_eq!(a.4, 240);
    // No moves were recorded for the graduate: it isn't in the hot shell.
    assert_eq!(
        w.count(&format!(
            "SELECT count(*) FROM community_moves WHERE pool = '{grad}'"
        ))
        .await,
        0
    );

    // Shown on the Brain Cam's list.
    let v = w.json("/api/community/alerts", None).await;
    assert_eq!(v["alerts"].as_array().unwrap().len(), 1);
    assert_eq!(v["alerts"][0]["symbol"], "USQR");
    assert_eq!(
        v["alerts"][0]["links"]["check"],
        format!("#/check/{grad_mint}")
    );
    assert_eq!(
        v["rule"],
        json!({"lost_pct": 80.0, "within_s": 300, "from_sol": 50.0})
    );

    // Posted to both channels, with the coin's page.
    w.wait_for(
        "SELECT count(*) FROM community_posts WHERE state = 'sent'",
        2,
    )
    .await;
    let tg_msgs = seen.calls("sendMessage");
    assert_eq!(tg_msgs.len(), 1);
    assert_eq!(tg_msgs[0]["chat_id"], TG_CHAT);
    let text = tg_msgs[0]["text"].as_str().unwrap();
    assert!(
        text.starts_with("$USQR's pool lost 99% of its SOL in 4 minutes"),
        "{text}"
    );
    assert!(
        text.ends_with(&format!("http://localhost:4361/#/check/{grad_mint}")),
        "{text}"
    );
    assert_eq!(seen.calls("tweet")[0]["text"], text);

    // One a pool a day: it fills and empties again, no new alert.
    w.read(t0() + Span::seconds(300), &[100.0, 900.0], &mut tracks)
        .await;
    w.read(t0() + Span::seconds(330), &[100.0, 1.0], &mut tracks)
        .await;
    assert_eq!(w.count("SELECT count(*) FROM community_alerts").await, 1);

    // The owner sees the alert with its posts and the channels, and takes it down.
    assert_eq!(
        w.get("/api/community/owner/alerts", None, None)
            .await
            .status(),
        403
    );
    let v: Value = w
        .get("/api/community/owner/alerts", None, Some(OWNER))
        .await
        .json()
        .await
        .unwrap();
    let id = v["alerts"][0]["id"].as_i64().unwrap();
    assert_eq!(v["alerts"][0]["posts"].as_array().unwrap().len(), 2);
    assert_eq!(v["channels"][0]["state"], "on");
    assert_eq!(v["channels"][0]["today"], 1);
    let r = w
        .post(
            &format!("/api/community/owner/alerts/{id}/delete"),
            None,
            Some(OWNER),
            json!({}),
        )
        .await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert!(
        v["posts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["removed"] == true),
        "{v}"
    );
    assert_eq!(seen.calls("deleteMessage")[0]["chat_id"], TG_CHAT);
    assert_eq!(seen.calls("untweet").len(), 1);
    assert_eq!(
        w.count("SELECT count(*) FROM community_posts WHERE state = 'removed'")
            .await,
        2
    );
    assert_eq!(
        w.json("/api/community/alerts", None).await["alerts"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[tokio::test]
async fn alerts_and_posts_keep_to_their_caps() {
    let Some(w) = world().await else { return };
    let pg = w.pg();
    let alert = |pool: String, at: DateTime<Utc>| store::NewAlert {
        pool,
        mint: None,
        symbol: None,
        at,
        from_sol: 100.0,
        to_sol: 1.0,
        lost_pct: 99.0,
        window_s: 60,
        graduated: false,
        words: "x".into(),
        slot: None,
        evidence: None,
    };
    for i in 0..6 {
        let r = store::record_alert(
            pg,
            &alert(addr(40 + i, 3), t0() + Span::minutes(i as i64)),
            6,
        )
        .await
        .unwrap();
        assert!(matches!(r, store::Recorded::New(_)));
    }
    // Six in the hour: the seventh waits for the next hour.
    let r = store::record_alert(pg, &alert(addr(60, 3), t0() + Span::minutes(10)), 6)
        .await
        .unwrap();
    assert_eq!(r, store::Recorded::Capped);
    let r = store::record_alert(pg, &alert(addr(60, 3), t0() + Span::minutes(70)), 6)
        .await
        .unwrap();
    assert!(matches!(r, store::Recorded::New(_)));
    // The same pool the same day: never twice.
    let r = store::record_alert(pg, &alert(addr(60, 3), t0() + Span::minutes(200)), 6)
        .await
        .unwrap();
    assert_eq!(r, store::Recorded::Already);

    // Posting is off by default: keys alone post nothing.
    let (seen, tg, _) = fake_channels().await;
    let ch = posting::Channels::new(Some(posting::Telegram::new(TG_TOKEN, TG_CHAT, &tg)), None);
    let o = posting::post_all(&w.svc, &ch, "alert", "off-check", "x", None, t0()).await;
    assert_eq!(o.len(), 1);
    assert_eq!(o[0].state, "off", "{:?}", o[0].detail);
    assert_eq!(
        w.count("SELECT count(*) FROM community_posts").await,
        0,
        "nothing claimed while posting is off"
    );
    m::set_setting(w.pg(), "community.social.post", &json!(true), "owner")
        .await
        .unwrap();

    // Posts: six an hour per channel, every try counted.
    for i in 0..7 {
        let o = posting::post_all(
            &w.svc,
            &ch,
            "alert",
            &format!("a{i}"),
            "words",
            None,
            t0() + Span::minutes(i),
        )
        .await;
        assert_eq!(
            o[0].state,
            if i < 6 { "sent" } else { "capped" },
            "post {i}"
        );
    }
    assert_eq!(seen.calls("sendMessage").len(), 6);
    // The same thing is never posted twice to a channel.
    let o = posting::post_all(
        &w.svc,
        &ch,
        "alert",
        "a0",
        "words",
        None,
        t0() + Span::hours(2),
    )
    .await;
    assert_eq!(o[0].state, "already");
    // Forty a day.
    let mut sent = 6;
    for h in 1..12 {
        for k in 0..6 {
            let at = t0() + Span::hours(h) + Span::minutes(k);
            let o = posting::post_all(
                &w.svc,
                &ch,
                "alert",
                &format!("b{h}-{k}"),
                "words",
                None,
                at,
            )
            .await;
            if o[0].state == "sent" {
                sent += 1;
            }
        }
    }
    assert_eq!(sent, posting::PER_DAY);
    // A channel whose keys are wrong: the try is recorded as failed, the key never.
    let bad = posting::Channels::new(
        Some(posting::Telegram::new(
            "999:wrong-secret-token",
            TG_CHAT,
            &tg,
        )),
        None,
    );
    let o = posting::post_all(&w.svc, &bad, "brief", "2026-12-18", "words", None, t0()).await;
    assert_eq!(o[0].state, "failed");
    let err: String = sqlx::query_scalar("SELECT error FROM community_posts WHERE kind = 'brief'")
        .fetch_one(pg)
        .await
        .unwrap();
    assert!(
        err.contains("401") && !err.contains("wrong-secret-token"),
        "{err}"
    );
    // Without keys nothing is posted.
    assert!(
        posting::post_all(
            &w.svc,
            &posting::Channels::default(),
            "alert",
            "z",
            "words",
            None,
            t0()
        )
        .await
        .is_empty()
    );
}

/// Telegram on a local port whose sendMessage waits until `go` is notified
/// (a post still being sent), recording every call.
async fn slow_telegram() -> (Arc<Seen>, Arc<tokio::sync::Notify>, String) {
    let seen = Arc::new(Seen::default());
    let go = Arc::new(tokio::sync::Notify::new());
    let tg = Router::new()
        .route(
            "/{bot}/{method}",
            post(
                |State((s, go)): State<(Arc<Seen>, Arc<tokio::sync::Notify>)>,
                 Path((_bot, method)): Path<(String, String)>,
                 body: axum::body::Bytes| async move {
                    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                    if method == "sendMessage" {
                        go.notified().await;
                    }
                    let id = s.push(&method, v);
                    axum::Json(json!({"ok": true, "result": {"message_id": 1000 + id}}))
                },
            ),
        )
        .with_state((seen.clone(), go.clone()));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, tg).await.unwrap() });
    (seen, go, url)
}

impl World {
    async fn post_state(&self, id: i64) -> (String, Option<String>, bool) {
        sqlx::query_as(
            "SELECT state, remote_id, remove_requested_at IS NOT NULL FROM community_posts WHERE id = $1",
        )
        .bind(id)
        .fetch_one(self.pg())
        .await
        .unwrap()
    }
}

/// A post taken down while it is still being sent is never reported gone:
/// the take-down is recorded and done as soon as the channel answers; one
/// cut off while sending (the brain restarted) says it may have gone out;
/// one that landed between the owner's look and the take-down is deleted
/// (review F6).
#[tokio::test]
async fn a_post_taken_down_while_it_is_sent_is_deleted_once_it_lands() {
    let Some(w) = world().await else { return };
    m::set_setting(w.pg(), "community.social.post", &json!(true), "owner")
        .await
        .unwrap();
    let (seen, go, tg) = slow_telegram().await;
    let ch = posting::Channels::new(Some(posting::Telegram::new(TG_TOKEN, TG_CHAT, &tg)), None);
    w.c.social.set_channels(ch.clone());
    let svc = w.svc.clone();
    let sending = tokio::spawn({
        let ch = ch.clone();
        async move { posting::post_all(&svc, &ch, "alert", "77", "words", None, t0()).await }
    });
    w.wait_for(
        "SELECT count(*) FROM community_posts WHERE state = 'sending'",
        1,
    )
    .await;
    let id: i64 = sqlx::query_scalar("SELECT id FROM community_posts WHERE ref = '77'")
        .fetch_one(w.pg())
        .await
        .unwrap();
    // The owner deletes it now: not reported removed.
    let v: Value = w
        .post(
            &format!("/api/community/owner/posts/{id}/delete"),
            None,
            Some(OWNER),
            json!({}),
        )
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(v["removed"], false, "{v}");
    assert_eq!(v["why"], posting::STILL_SENDING);
    assert!(v["why"].as_str().unwrap().contains("may have gone out"));
    assert_eq!(
        w.post_state(id).await,
        ("remove_failed".to_string(), None, true)
    );
    // The channel answers: the post is deleted at once.
    go.notify_one();
    let out = sending.await.unwrap();
    assert_eq!(out[0].state, "removed", "{out:?}");
    let sent = seen.calls("sendMessage");
    assert_eq!(sent.len(), 1);
    let del = seen.calls("deleteMessage");
    assert_eq!(del.len(), 1);
    assert_eq!(del[0]["message_id"], 1001);
    let (state, remote, _) = w.post_state(id).await;
    assert_eq!(
        (state.as_str(), remote.as_deref()),
        ("removed", Some("1001"))
    );

    // Cut off while sending (no answer will come): never called removed.
    let stuck: i64 = sqlx::query_scalar(
        "INSERT INTO community_posts (channel, kind, ref, at, text, state) VALUES ('telegram', 'alert', '78', $1, 'w', 'sending') RETURNING id",
    )
    .bind(t0())
    .fetch_one(w.pg())
    .await
    .unwrap();
    for _ in 0..2 {
        let v: Value = w
            .post(
                &format!("/api/community/owner/posts/{stuck}/delete"),
                None,
                Some(OWNER),
                json!({}),
            )
            .await
            .json()
            .await
            .unwrap();
        assert_eq!(v["removed"], false, "{v}");
        assert_eq!(w.post_state(stuck).await.0, "remove_failed");
    }
    // The owner sees why on the post.
    let v: Value = w
        .get("/api/community/owner/alerts", None, Some(OWNER))
        .await
        .json()
        .await
        .unwrap();
    let p = v["posts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == stuck)
        .unwrap();
    assert_eq!(p["error"], posting::STILL_SENDING);

    // Landed between the owner's look and the take-down: deleted.
    let looked = store::claim_post(w.pg(), "telegram", "alert", "79", "w", t0(), 99, 99)
        .await
        .unwrap();
    let store::Claim::Go(late) = looked else {
        panic!("{looked:?}")
    };
    let row = store::post(w.pg(), late).await.unwrap().unwrap();
    assert_eq!(row.state, "sending");
    assert!(
        !store::finish_post(w.pg(), late, Some("1500"), None)
            .await
            .unwrap()
    );
    assert_eq!(posting::take_down(&w.svc, &ch, &row, t0()).await, Ok(()));
    assert_eq!(seen.calls("deleteMessage")[1]["message_id"], 1500);
    assert_eq!(w.post_state(late).await.0, "removed");

    // One that failed never went out: removed, nothing to delete.
    let Ok(store::Claim::Go(failed)) =
        store::claim_post(w.pg(), "telegram", "alert", "80", "w", t0(), 99, 99).await
    else {
        panic!()
    };
    store::finish_post(w.pg(), failed, None, Some("refused (HTTP 400)"))
        .await
        .unwrap();
    let row = store::post(w.pg(), failed).await.unwrap().unwrap();
    assert_eq!(posting::take_down(&w.svc, &ch, &row, t0()).await, Ok(()));
    assert_eq!(w.post_state(failed).await.0, "removed");
    assert_eq!(seen.calls("deleteMessage").len(), 2);
}

/// The owner's alerts say posting is off while the owner setting is false,
/// whatever keys are set, and how to turn it on (review F17).
#[tokio::test]
async fn the_owner_sees_posting_off_until_it_is_turned_on() {
    let Some(w) = world().await else { return };
    let (_seen, tg, _x) = fake_channels().await;
    w.c.social.set_channels(posting::Channels::new(
        Some(posting::Telegram::new(TG_TOKEN, TG_CHAT, &tg)),
        None,
    ));
    let v: Value = w
        .get("/api/community/owner/alerts", None, Some(OWNER))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(v["posting"]["on"], false, "{v}");
    assert_eq!(
        v["posting"]["turn_on"],
        "mb settings set community.social.post true"
    );
    assert_eq!(v["channels"][0]["state"], posting::POSTING_OFF);
    assert!(
        v["channels"][1]["state"]
            .as_str()
            .unwrap()
            .starts_with("off: needs X_API_KEY")
    );
    m::set_setting(w.pg(), "community.social.post", &json!(true), "owner")
        .await
        .unwrap();
    let v: Value = w
        .get("/api/community/owner/alerts", None, Some(OWNER))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(v["posting"]["on"], true);
    assert_eq!(v["channels"][0]["state"], "on");
}

#[tokio::test]
async fn without_hot_pools_the_watch_makes_no_call_for_the_alerts() {
    let Some(w) = world().await else { return };
    w.graduate(
        &addr(33, 2),
        &addr(34, 2),
        "SOLO",
        t0() - Span::minutes(5),
        "vault-solo",
    )
    .await;
    let mut tracks = HashMap::new();
    assert_eq!(
        moves::pass(&w.svc, &w.c, &w.reader, &mut tracks, t0())
            .await
            .unwrap(),
        0
    );
    assert!(w.script.calls("getMultipleAccounts").is_empty());
}

// ---- the Brain Brief ----

impl World {
    async fn look(&self, pool: &str, stage: &str, at: DateTime<Utc>, sol: f64) {
        let table = if ["24h", "3d", "7d"].contains(&stage) {
            "community_long_looks"
        } else {
            "community_looks"
        };
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO {table} (pool, stage, at, facts) VALUES ($1, $2, $3, $4)"
        )))
        .bind(pool)
        .bind(stage)
        .bind(at)
        .bind(json!({"sol": sol, "sol_start": 85.0}))
        .execute(self.pg())
        .await
        .unwrap();
    }

    async fn sol_quote(&self, at: DateTime<Utc>, usd: f64) {
        sqlx::query(
            "INSERT INTO external_quotes (venue, mint_in, mint_out, amount_in, amount_out, min_out, slippage_bps,
                route_label, valid_for_us, event_time, available_at)
             VALUES ('jupiter', $1, $2, 1000000000, ($3::int8)::numeric, 0, 50, 'x', 0, $4, $4)",
        )
        .bind(WSOL)
        .bind(USDC)
        .bind((usd * 1e6).round() as i64)
        .bind(at)
        .execute(self.pg())
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn the_brain_brief_is_made_once_a_day_from_the_stored_facts() {
    let Some(w) = world().await else { return };
    let day = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
    let at = |h: u32, m: u32| Utc.with_ymd_and_hms(2026, 12, 18, h, m, 0).unwrap();
    // The day: a rug, a survivor, a slow one; the day before: one dead, one alive at 24 hours.
    for (pool, sym, g, looks) in [
        (
            addr(50, 4),
            "USQR",
            at(2, 0),
            vec![("15m", 5068.0), ("1h", 0.46)],
        ),
        (
            addr(51, 4),
            "KEPT",
            at(3, 0),
            vec![("15m", 120.0), ("1h", 300.0), ("6h", 412.0)],
        ),
        (
            addr(52, 4),
            "MEH",
            at(4, 0),
            vec![("15m", 80.0), ("1h", 50.0)],
        ),
        (
            addr(53, 4),
            "OLD1",
            at(2, 0) - Span::days(1),
            vec![("15m", 1.0)],
        ),
        (
            addr(54, 4),
            "OLD2",
            at(2, 0) - Span::days(1),
            vec![("15m", 90.0), ("1h", 80.0), ("6h", 70.0), ("24h", 60.0)],
        ),
    ] {
        w.graduate(&pool, &format!("{pool}m"), sym, g, &format!("v-{pool}"))
            .await;
        for (i, (stage, sol)) in looks.iter().enumerate() {
            w.look(&pool, stage, g + Span::minutes(15 * (i as i64 + 1)), *sol)
                .await;
        }
    }
    w.sol_quote(at(0, 1), 187.2).await;
    w.sol_quote(at(23, 59), 191.05).await;

    m::set_setting(w.pg(), "community.social.post", &json!(true), "owner")
        .await
        .unwrap();
    let (seen, tg, x) = fake_channels().await;
    w.c.social.set_channels(posting::Channels::new(
        Some(posting::Telegram::new(TG_TOKEN, TG_CHAT, &tg)),
        Some(posting::X::new(x_keys(), &x)),
    ));
    let now = Utc.with_ymd_and_hms(2026, 12, 19, 0, 5, 0).unwrap();
    assert_eq!(brief::due(now), Some(day));
    assert!(brief::make(&w.svc, &w.c, day, now).await.unwrap());
    assert!(
        !brief::make(&w.svc, &w.c, day, now).await.unwrap(),
        "made once"
    );

    let b = w.json("/api/community/brief/latest", None).await;
    assert_eq!(b["day"], "2026-12-18");
    assert_eq!(b["facts"]["graduates"], 3);
    assert_eq!(
        b["facts"]["dead_1h"],
        json!({"dead": 1, "of": 3, "pct": 33.3})
    );
    assert_eq!(b["facts"]["dead_24h"]["dead"], 1);
    assert_eq!(b["facts"]["dead_24h"]["of"], 2);
    assert_eq!(b["facts"]["worst"]["symbol"], "USQR");
    assert_eq!(b["facts"]["survivor"]["symbol"], "KEPT");
    assert_eq!(b["facts"]["sol"]["change_pct"], 2.1);
    assert_eq!(
        b["summary"],
        "3 coins graduated from pump.fun; 33% were dead within an hour (1 of 3). Worst: $USQR 5,068 → 0.46 SOL."
    );
    assert_eq!(
        w.json("/api/community/brief/2026-12-18", None).await["day"],
        "2026-12-18"
    );
    assert_eq!(
        w.get("/api/community/brief/2026-12-17", None, None)
            .await
            .status(),
        404
    );

    // The page and its pictures.
    let page = w
        .get("/brief/2026-12-18", None, None)
        .await
        .text()
        .await
        .unwrap();
    assert!(page.contains(r#"<meta property="og:image" content="http://localhost:4361/brief/2026-12-18.png?size=wide" />"#), "{page}");
    assert!(page.contains("Brain Brief · 18 Dec 2026"));
    let sq = w
        .get("/brief/2026-12-18.png", None, None)
        .await
        .bytes()
        .await
        .unwrap();
    assert_eq!(png_size(&sq), (1200, 1200));
    let wide = w
        .get("/brief/2026-12-18.png?size=wide", None, None)
        .await
        .bytes()
        .await
        .unwrap();
    assert_eq!(png_size(&wide), (1200, 675));
    assert_eq!(
        w.get("/brief/2026-12-17.png", None, None).await.status(),
        404
    );
    assert_eq!(w.get("/brief/not-a-day", None, None).await.status(), 404);

    // Posted with its picture to both channels.
    let photos = seen.calls("sendPhoto");
    assert_eq!(photos.len(), 1);
    assert_eq!(
        photos[0],
        json!({"multipart": true, "chat_id": true, "caption": true})
    );
    assert_eq!(seen.calls("media"), vec![json!({"png": true})]);
    let tweet = &seen.calls("tweet")[0];
    assert_eq!(tweet["media"]["media_ids"].as_array().unwrap().len(), 1);
    assert!(
        tweet["text"]
            .as_str()
            .unwrap()
            .contains("http://localhost:4361/brief/2026-12-18")
    );
    assert_eq!(
        w.count("SELECT count(*) FROM community_posts WHERE kind = 'brief' AND state = 'sent'")
            .await,
        2
    );
}

/// A brief stored but not posted (posting was off then, or the brain
/// stopped between storing and posting) is posted by a later run, once per
/// channel; while posting is off the picture isn't even drawn (review F12).
#[tokio::test]
async fn a_stored_brief_is_posted_once_posting_can() {
    let Some(w) = world().await else { return };
    let day = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
    let (seen, tg, x) = fake_channels().await;
    w.c.social.set_channels(posting::Channels::new(
        Some(posting::Telegram::new(TG_TOKEN, TG_CHAT, &tg)),
        Some(posting::X::new(x_keys(), &x)),
    ));
    let now = Utc.with_ymd_and_hms(2026, 12, 19, 0, 5, 0).unwrap();
    let posts = "SELECT count(*) FROM community_posts WHERE kind = 'brief'";
    // Posting off: made and stored; nothing drawn, nothing posted.
    assert!(brief::make(&w.svc, &w.c, day, now).await.unwrap());
    let facts = store::brief(w.pg(), day).await.unwrap().unwrap().facts;
    assert_eq!(
        brief::post(&w.svc, &w.c, day, &facts, now).await.unwrap(),
        None
    );
    assert!(seen.calls("sendPhoto").is_empty() && seen.calls("tweet").is_empty());
    assert_eq!(w.count(posts).await, 0);

    // Turned on later: the next run posts the stored brief, to each channel once.
    m::set_setting(w.pg(), "community.social.post", &json!(true), "owner")
        .await
        .unwrap();
    let later = now + Span::minutes(1);
    assert!(
        !brief::make(&w.svc, &w.c, day, later).await.unwrap(),
        "made once"
    );
    assert_eq!(seen.calls("sendPhoto").len(), 1);
    assert_eq!(seen.calls("tweet").len(), 1);
    assert_eq!(w.count(posts).await, 2);
    assert!(!brief::make(&w.svc, &w.c, day, later).await.unwrap());
    assert_eq!(
        brief::post(&w.svc, &w.c, day, &facts, later).await.unwrap(),
        None,
        "every channel has its post: nothing drawn"
    );
    assert_eq!(seen.calls("sendPhoto").len(), 1);

    // Stored by a run that stopped before posting: the next run posts it.
    let day2 = day - Span::days(1);
    assert!(store::put_brief(w.pg(), day2, &facts, now).await.unwrap());
    assert!(!brief::make(&w.svc, &w.c, day2, later).await.unwrap());
    assert_eq!(seen.calls("sendPhoto").len(), 2);
    assert_eq!(
        w.count("SELECT count(*) FROM community_posts WHERE kind = 'brief' AND ref = '2026-12-17' AND state = 'sent'")
            .await,
        2
    );
}

/// The opt-in real-model check (`MB_ASK_REAL_MODEL=1`, `ANTHROPIC_API_KEY`):
/// one real answer, shared, its snapshot without the wallet and its card
/// drawn. Never in the default run.
#[tokio::test]
#[ignore]
async fn real_model_answers_share_and_render() {
    if std::env::var("MB_ASK_REAL_MODEL").as_deref() != Ok("1") {
        return;
    }
    let Some(w) = world().await else { return };
    let kp = w.holder(15, 2_000_000);
    let wallet = kp.pubkey().to_string();
    let cookie = w.login(&kp).await;
    let g = t0() - Span::hours(2);
    w.graduate(&addr(70, 5), &addr(71, 5), "RUGME", g, "v1")
        .await;
    w.look(&addr(70, 5), "15m", g + Span::minutes(15), 4000.0)
        .await;
    w.look(&addr(70, 5), "1h", g + Span::hours(1), 0.5).await;
    w.graduate(&addr(72, 5), &addr(73, 5), "ALIVE", g, "v2")
        .await;
    w.look(&addr(72, 5), "1h", g + Span::hours(1), 120.0).await;
    let a = w
        .ask(
            &cookie,
            &format!("How many of today's graduates are already dead? (asked by {wallet})"),
        )
        .await;
    let turn = a["turn"].as_i64().unwrap();
    let v: Value = w.share(&cookie, turn).await.json().await.unwrap();
    let id = v["share"]["id"].as_str().expect("a share").to_string();
    let s = w
        .get(&format!("/api/community/shares/{id}"), None, None)
        .await
        .text()
        .await
        .unwrap();
    assert!(!s.contains(&wallet));
    let png = w
        .get(&format!("/s/{id}.png"), None, None)
        .await
        .bytes()
        .await
        .unwrap();
    assert_eq!(png_size(&png), (1200, 630));
    eprintln!("shared: {s}");
}
