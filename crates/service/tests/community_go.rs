//! "Ask, share, reach" (`community::go`) end to end: a holder shares an
//! answer through the real share route, people open its page (the page's
//! beacon, as distinct addresses through Fly's client-IP header), the job
//! confirms the sharer's wallet to a local fake of pump.fun's bounties API
//! (never the real one), and every rule against abuse: crawlers, the
//! sharer's own visits, one address across many shares, taken-down shares,
//! idempotent retries, 429 backoff, no key. Needs MB_TEST_DATABASE_URL
//! (each test makes and drops its own database).

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::fetch::Fetcher;
use mb_service::community::go::{self, job, reach};
use mb_service::community::http::router_with;
use mb_service::community::relay::TrustProxy;
use mb_service::community::{Community, Config, Network, TOKEN_2022, check, parse_exclude, web};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::mind as m;
use serde_json::{Value, json};
use solana_keypair::Keypair;
use solana_signer::Signer;
use sqlx::Connection;

const OWNER: &str = "owner-token-for-go-tests-0123456789abcdef01";
const ORIGIN: &str = "http://localhost:4361";
const GO_KEY: &str = "test-go-key-not-a-real-one-1234";
const AI_KEY: &str = "test-anthropic-key";
const GO_ORIGIN: &str = "https://pump-matrioshka.metavert.io";
const TASK: &str = "3f2504e0-4f89-11d3-9a0c-0305e82c3301";
const TASK2: &str = "9b2f8a10-1c2d-4e5f-8a9b-0c1d2e3f4a5b";
const TOKENS: u64 = 1_000_000;
const BROWSER: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.2 Mobile/15E148 Safari/604.1";

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pgo_{n:x}");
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
    Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap()
}

// ---- the fake of pump.fun's bounties API ----

#[derive(Clone, Debug)]
struct Call {
    method: &'static str,
    path: String,
    auth: String,
    origin: String,
    body: Value,
}

#[derive(Default)]
struct Fake {
    /// Bounties it knows: task → details.
    bounties: Mutex<HashMap<String, Value>>,
    /// A status every lookup answers instead (403, 500…).
    lookup_status: Mutex<Option<u16>>,
    /// Statuses the next verifications answer (then 200).
    script: Mutex<VecDeque<u16>>,
    /// (task, wallet) verified so far.
    verified: Mutex<HashSet<(String, String)>>,
    /// A wallet every verification's answer names instead (a broken answer).
    subject: Mutex<Option<String>>,
    /// 2xx answers the next verifications give instead (status, raw JSON body).
    odd: Mutex<VecDeque<(u16, String)>>,
    calls: Mutex<Vec<Call>>,
}

type FakeState = Arc<Fake>;

fn head(h: &HeaderMap, k: &str) -> String {
    h.get(k)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string()
}

fn allowed(h: &HeaderMap) -> Option<axum::response::Response> {
    if head(h, "authorization") != format!("Bearer {GO_KEY}") {
        return Some((StatusCode::UNAUTHORIZED, Json(json!({"error": "bad key"}))).into_response());
    }
    if head(h, "origin") != GO_ORIGIN {
        return Some((StatusCode::FORBIDDEN, Json(json!({"error": "bad origin"}))).into_response());
    }
    None
}

async fn fake_bounty(
    State(f): State<FakeState>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> axum::response::Response {
    f.calls.lock().unwrap().push(Call {
        method: "GET",
        path: format!("/bounties/{id}"),
        auth: head(&h, "authorization"),
        origin: head(&h, "origin"),
        body: Value::Null,
    });
    if let Some(r) = allowed(&h) {
        return r;
    }
    if let Some(s) = *f.lookup_status.lock().unwrap() {
        return (
            StatusCode::from_u16(s).unwrap(),
            Json(json!({"error": "no"})),
        )
            .into_response();
    }
    match f.bounties.lock().unwrap().get(&id) {
        Some(b) => Json(b.clone()).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({"error": "not found"}))).into_response(),
    }
}

async fn fake_verify(
    State(f): State<FakeState>,
    h: HeaderMap,
    body: String,
) -> axum::response::Response {
    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    f.calls.lock().unwrap().push(Call {
        method: "POST",
        path: "/verifications".into(),
        auth: head(&h, "authorization"),
        origin: head(&h, "origin"),
        body: v.clone(),
    });
    if let Some(r) = allowed(&h) {
        return r;
    }
    if head(&h, "content-type") != "application/json" {
        return (StatusCode::UNSUPPORTED_MEDIA_TYPE, Json(json!({}))).into_response();
    }
    if let Some(s) = f.script.lock().unwrap().pop_front()
        && s != 200
    {
        return (
            StatusCode::from_u16(s).unwrap(),
            Json(json!({"error": "scripted"})),
        )
            .into_response();
    }
    if let Some((s, body)) = f.odd.lock().unwrap().pop_front() {
        return (
            StatusCode::from_u16(s).unwrap(),
            [(axum::http::header::CONTENT_TYPE, "application/json")],
            body,
        )
            .into_response();
    }
    let task = v["taskId"].as_str().unwrap_or("").to_string();
    let wallet = v["subject"]["address"].as_str().unwrap_or("").to_string();
    let already = !f
        .verified
        .lock()
        .unwrap()
        .insert((task.clone(), wallet.clone()));
    let wallet = f.subject.lock().unwrap().clone().unwrap_or(wallet);
    Json(json!({"taskId": task, "subjectAddress": wallet,
                "verifiedAt": "2026-12-20T12:30:00.000Z", "alreadyVerified": already}))
    .into_response()
}

async fn fake_go() -> (FakeState, SocketAddr) {
    let f: FakeState = Arc::default();
    f.bounties.lock().unwrap().insert(
        TASK.into(),
        json!({"id": TASK, "title": "Get 10 people to read an answer", "endsAt": "2027-01-31T00:00:00Z",
               "url": "https://go.pump.fun/bounty/3f2504e0"}),
    );
    f.bounties
        .lock()
        .unwrap()
        .insert(TASK2.into(), json!({"data": {"name": "Second bounty"}}));
    let app = Router::new()
        .route("/bounties/integrations/v1/bounties/{id}", get(fake_bounty))
        .route("/bounties/integrations/v1/verifications", post(fake_verify))
        .with_state(f.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (f, a)
}

impl Fake {
    fn posts(&self) -> Vec<Call> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.method == "POST")
            .cloned()
            .collect()
    }
    fn count(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
}

// ---- the world ----

struct World {
    svc: Service,
    c: Arc<Community>,
    ai: mb_fakes::FakeAnthropic,
    fake_sol: mb_fakes::FakeSolana,
    go: FakeState,
    url: String,
    http: reqwest::Client,
    _db: Db,
    _dir: tempfile::TempDir,
}

/// The edition's mint on a fake Solana, the app on a local port behind the
/// edge, pump.fun's API faked locally, the key set (unless `key` is false).
async fn world(key: bool) -> Option<World> {
    assert!(TrustProxy::use_for_tests(TrustProxy::Fly));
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
    // The share screen's model (TM-5), off unless a test turns it on.
    let ai = mb_fakes::FakeAnthropic::start(AI_KEY);
    svc.chat = mb_service::chat::ChatConfig::new(Some(AI_KEY), &ai.url);
    let fake_sol = mb_fakes::FakeSolana::start();
    let mint = addr(200, 9);
    let mut d = vec![0u8; 82];
    d[44] = 6;
    d[45] = 1;
    fake_sol.set_account(&mint, TOKEN_2022, d);
    fake_sol.set_token_supply(&mint, 1_000_000_000 * TOKENS);
    let pool = check::canonical_pool(&mint).unwrap();
    fake_sol.set_token_account(&addr(1, 90), &mint, &pool, 200_000_000 * TOKENS);
    let treasury = addr(201, 9);
    fake_sol.set_token_account(&addr(2, 90), &mint, &treasury, 100_000_000 * TOKENS);
    let c = Arc::new(Community::new(Config {
        mint,
        network: Network::Mainnet,
        tiers: vec![],
        rpc_url: fake_sol.url.clone(),
        domain: "localhost:4361".into(),
        secret: b"0123456789abcdef0123456789abcdef".to_vec(),
        treasury: Some(treasury.clone()),
        exclude: parse_exclude(Some(&treasury), "").unwrap(),
        data_dir: dir.path().to_path_buf(),
        wallet_ttl: Duration::from_millis(1),
        pools_ttl: Duration::from_secs(600),
        rpc_backoff: Duration::from_millis(1),
    }));
    c.set_now(Some(t0()));
    let (go, go_addr) = fake_go().await;
    c.go.set_fetcher(Fetcher::for_tests(&[(go::api::HOST, go_addr)]));
    c.go.set_key(key.then_some(GO_KEY));
    let app = web::edge(router_with(svc.clone(), Some(c.clone())));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let w = World {
        svc,
        c,
        ai,
        fake_sol,
        go,
        url,
        http: reqwest::Client::new(),
        _db: db,
        _dir: dir,
    };
    m::set_setting(w.pg(), "community.ask.share_screen", &json!(false), "owner")
        .await
        .unwrap();
    Some(w)
}

impl World {
    fn pg(&self) -> &sqlx::PgPool {
        &self.svc.store.pg
    }

    async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
            .fetch_one(self.pg())
            .await
            .unwrap()
    }

    fn holder(&self, tag: u8, tokens: u64) -> Keypair {
        let kp = Keypair::new();
        self.fake_sol.set_token_account(
            &addr(tag, 91),
            &self.c.cfg.mint,
            &kp.pubkey().to_string(),
            tokens * TOKENS,
        );
        self.c.forget_cache();
        kp
    }

    fn set_tokens(&self, kp: &Keypair, tag: u8, tokens: u64) {
        self.fake_sol.set_token_account(
            &addr(tag, 91),
            &self.c.cfg.mint,
            &kp.pubkey().to_string(),
            tokens * TOKENS,
        );
        self.c.forget_cache();
    }

    async fn req(
        &self,
        method: &str,
        path: &str,
        ip: &str,
        cookie: Option<&str>,
        bearer: Option<&str>,
        body: Option<Value>,
    ) -> (u16, Value) {
        let mut r = match method {
            "POST" => self
                .http
                .post(format!("{}{path}", self.url))
                .header("origin", ORIGIN)
                .header("content-type", "application/json")
                .body(body.unwrap_or(json!({})).to_string()),
            _ => self.http.get(format!("{}{path}", self.url)),
        }
        .header("fly-client-ip", ip)
        .header("user-agent", BROWSER);
        if let Some(c) = cookie {
            r = r.header("cookie", c);
        }
        if let Some(b) = bearer {
            r = r.bearer_auth(b);
        }
        let r = r.send().await.unwrap();
        let s = r.status().as_u16();
        (s, r.json().await.unwrap_or(Value::Null))
    }

    async fn login(&self, kp: &Keypair) -> String {
        let wallet = kp.pubkey().to_string();
        let (s, v) = self
            .req(
                "GET",
                &format!("/api/community/nonce?wallet={wallet}"),
                "192.0.2.250",
                None,
                None,
                None,
            )
            .await;
        assert_eq!(s, 200);
        let sig = kp.sign_message(v["message"].as_str().unwrap().as_bytes());
        let r = self
            .http
            .post(format!("{}/api/community/login", self.url))
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .header("fly-client-ip", "192.0.2.250")
            .body(
                json!({"wallet": wallet, "signature": sig.to_string(), "nonce": v["nonce"]})
                    .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        let set = r.headers()["set-cookie"].to_str().unwrap().to_string();
        set.split(';').next().unwrap().to_string()
    }

    /// A finished answer of `wallet`'s, written directly.
    async fn turn(&self, wallet: &str, question: &str) -> i64 {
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
             VALUES ($1, $2, $3, $4, 'Of 212 coins that graduated today, 131 (62%) are dead.', 'm', 'done', '[]', '[]') RETURNING id",
        )
        .bind(conv)
        .bind(wallet)
        .bind(self.c.now())
        .bind(question)
        .fetch_one(self.pg())
        .await
        .unwrap()
    }

    /// A holder signs in and shares an answer from `ip`: (cookie, share id).
    async fn shared(&self, kp: &Keypair, ip: &str) -> (String, String) {
        let cookie = self.login(kp).await;
        let turn = self
            .turn(&kp.pubkey().to_string(), "How many graduates died today?")
            .await;
        let (s, v) = self
            .req(
                "POST",
                "/api/community/ask/shares",
                ip,
                Some(&cookie),
                None,
                Some(json!({"turn": turn})),
            )
            .await;
        assert_eq!(s, 200, "{v}");
        (cookie, v["share"]["id"].as_str().unwrap().to_string())
    }

    /// The share page's beacon from `ip` as a browser.
    async fn open(&self, id: &str, ip: &str) -> u16 {
        self.open_with(id, ip, Some(BROWSER), None, &[]).await
    }

    async fn open_with(
        &self,
        id: &str,
        ip: &str,
        ua: Option<&str>,
        cookie: Option<&str>,
        extra: &[(&str, &str)],
    ) -> u16 {
        let mut r = self
            .http
            .post(format!("{}/api/community/shares/{id}/seen", self.url))
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .header("fly-client-ip", ip)
            .body("{}");
        if let Some(u) = ua {
            r = r.header("user-agent", u);
        }
        if let Some(c) = cookie {
            r = r.header("cookie", c);
        }
        for (k, v) in extra {
            r = r.header(*k, *v);
        }
        let r = r.send().await.unwrap();
        let s = r.status().as_u16();
        assert!(
            r.bytes().await.unwrap().is_empty(),
            "the beacon says nothing"
        );
        s
    }

    async fn add(&self, task: &str, visitors: i64, extra: Value) -> (u16, Value) {
        let mut body = json!({"task_id": task, "visitors": visitors});
        if let (Some(b), Some(e)) = (body.as_object_mut(), extra.as_object()) {
            b.extend(e.clone());
        }
        self.req(
            "POST",
            "/api/community/owner/go/bounties",
            "192.0.2.251",
            None,
            Some(OWNER),
            Some(body),
        )
        .await
    }

    async fn opened(&self, id: &str) -> i64 {
        mb_store::community_go::visitors(self.pg(), id)
            .await
            .unwrap()
    }

    async fn mine(&self, cookie: &str) -> Value {
        let (s, v) = self
            .req(
                "GET",
                "/api/community/go/mine",
                "192.0.2.252",
                Some(cookie),
                None,
                None,
            )
            .await;
        assert_eq!(s, 200, "{v}");
        v
    }

    async fn run(&self) -> job::Pass {
        job::run(&self.svc, &self.c).await.unwrap()
    }

    async fn atts(&self) -> Vec<mb_store::community_go::Attestation> {
        mb_store::community_go::attestations(self.pg(), None, 100)
            .await
            .unwrap()
    }

    fn later(&self, d: Span) {
        self.c.set_now(Some(self.c.now() + d));
        self.c.go.reset_limits();
    }
}

fn ip(i: usize) -> String {
    format!("198.51.100.{}", i + 1)
}

/// The whole flow: a bounty added (looked up on the fake), a share, the
/// sharer's own visits and crawlers left out, N people counted once each,
/// the job confirms the wallet once with the right body, key and Origin; the
/// sharer sees the progress and the confirmation; running again sends
/// nothing; a lost answer sent again is idempotent.
#[tokio::test]
async fn a_shared_answer_opened_by_enough_people_is_confirmed_once() {
    let Some(w) = world(true).await else { return };
    let (s, b) = w.add(TASK, 3, json!({})).await;
    assert_eq!(s, 200, "{b}");
    assert_eq!(b["live"], true);
    assert_eq!(b["title"], "Get 10 people to read an answer");
    assert_eq!(b["link"], "https://go.pump.fun/bounty/3f2504e0");
    assert_eq!(b["check"]["state"], "found");
    let gets = w.go.calls.lock().unwrap().clone();
    assert_eq!(gets.len(), 1);
    assert_eq!(gets[0].path, format!("/bounties/{TASK}"));
    assert_eq!(
        (gets[0].auth.as_str(), gets[0].origin.as_str()),
        (format!("Bearer {GO_KEY}").as_str(), GO_ORIGIN)
    );
    // Holders see the bounty (never a wallet).
    let (s, p) = w
        .req("GET", "/api/community/go", "192.0.2.9", None, None, None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(p["on"], true);
    assert_eq!(p["bounties"][0]["visitors"], 3);
    assert_eq!(p["bounties"][0]["needs"]["kind"], "hold_or_stake");

    let kp = w.holder(10, 2_000_000);
    let wallet = kp.pubkey().to_string();
    let (cookie, id) = w.shared(&kp, "203.0.113.5").await;
    let m = w.mine(&cookie).await;
    assert_eq!(m["shares"][0]["reach"][0]["state"], "counting");
    assert_eq!(m["shares"][0]["reach"][0]["opened"], 0);

    // The sharer's own visits: from where they shared, and signed in elsewhere.
    assert_eq!(w.open(&id, "203.0.113.5").await, 204);
    assert_eq!(
        w.open_with(&id, "203.0.113.77", Some(BROWSER), Some(&cookie), &[])
            .await,
        204
    );
    // Crawlers and scripts, another site's page, no User-Agent.
    for ua in [
        "Twitterbot/1.0",
        "TelegramBot (like TwitterBot)",
        "facebookexternalhit/1.1",
        "Mozilla/5.0 (compatible; Discordbot/2.0; +https://discordapp.com)",
        "curl/8.4.0",
    ] {
        assert_eq!(
            w.open_with(&id, "198.51.100.200", Some(ua), None, &[])
                .await,
            204
        );
    }
    assert_eq!(
        w.open_with(&id, "198.51.100.201", None, None, &[]).await,
        204
    );
    assert_eq!(
        w.open_with(
            &id,
            "198.51.100.202",
            Some(BROWSER),
            None,
            &[("sec-fetch-site", "cross-site")]
        )
        .await,
        204
    );
    assert_eq!(w.opened(&id).await, 0, "none of those counted");
    // The beacon needs JSON from this site (CSRF): refused and counts
    // nothing, yet it answers as always (204, nothing in it), so a caller
    // can't tell a refusal from a visit.
    for (origin, kind, from) in [
        ("https://evil.example", "application/json", "198.51.100.203"),
        (ORIGIN, "text/plain", "198.51.100.204"),
    ] {
        let r = w
            .http
            .post(format!("{}/api/community/shares/{id}/seen", w.url))
            .header("origin", origin)
            .header("content-type", kind)
            .header("fly-client-ip", from)
            .header("user-agent", BROWSER)
            .body("{}")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 204, "{origin} {kind}");
        assert_eq!(r.headers()["cache-control"], "no-store");
        assert!(r.bytes().await.unwrap().is_empty(), "{origin} {kind}");
    }
    // The page fetch itself never counts.
    let _ = w
        .http
        .get(format!("{}/s/{id}", w.url))
        .header("fly-client-ip", "198.51.100.205")
        .header("user-agent", BROWSER)
        .send()
        .await
        .unwrap();
    assert_eq!(w.opened(&id).await, 0);

    // Two people, one of them twice, and an IPv6 phone twice from its /64.
    assert_eq!(w.open(&id, &ip(0)).await, 204);
    assert_eq!(w.open(&id, &ip(0)).await, 204);
    assert_eq!(w.open(&id, "2001:db8:1:2::10").await, 204);
    assert_eq!(w.open(&id, "2001:db8:1:2:ffff::99").await, 204);
    assert_eq!(w.opened(&id).await, 2);
    let m = w.mine(&cookie).await;
    assert_eq!(
        (
            m["shares"][0]["reach"][0]["opened"].as_i64(),
            m["shares"][0]["reach"][0]["needed"].as_i64()
        ),
        (Some(2), Some(3))
    );
    // Not reached: the job sends nothing.
    let p = w.run().await;
    assert_eq!((p.made, p.sent), (0, 0));
    assert!(w.go.posts().is_empty());

    assert_eq!(w.open(&id, &ip(1)).await, 204);
    assert_eq!(w.opened(&id).await, 3);
    assert_eq!(
        w.mine(&cookie).await["shares"][0]["reach"][0]["state"],
        "reached"
    );
    let p = w.run().await;
    assert_eq!((p.made, p.sent, p.verified), (1, 1, 1), "{p:?}");
    let posts = w.go.posts();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].path, "/verifications");
    assert_eq!(
        posts[0].body,
        json!({"taskId": TASK, "subject": {"address": wallet}, "idempotencyKey": format!("share:{id}:{TASK}")})
    );
    assert_eq!(posts[0].auth, format!("Bearer {GO_KEY}"));
    assert_eq!(posts[0].origin, GO_ORIGIN);
    let a = &w.atts().await[0];
    assert_eq!(
        (a.state.as_str(), a.already, a.visitors),
        ("verified", Some(false), 3)
    );
    assert_eq!(
        a.verified_at,
        Some(Utc.with_ymd_and_hms(2026, 12, 20, 12, 30, 0).unwrap())
    );
    let m = w.mine(&cookie).await;
    assert_eq!(m["shares"][0]["reach"][0]["state"], "confirmed");
    assert!(
        !m.to_string().contains("198.51.100"),
        "no visitor data: {m}"
    );

    // Again: nothing more is sent, more visitors change nothing.
    assert_eq!(w.open(&id, &ip(2)).await, 204);
    let p = w.run().await;
    assert_eq!((p.made, p.sent), (0, 0));
    assert_eq!(w.go.posts().len(), 1);
    // A second share by the same wallet reaching the count: one per wallet and bounty.
    let turn = w.turn(&wallet, "And yesterday?").await;
    let (_, v) = w
        .req(
            "POST",
            "/api/community/ask/shares",
            "203.0.113.5",
            Some(&cookie),
            None,
            Some(json!({"turn": turn})),
        )
        .await;
    let id2 = v["share"]["id"].as_str().unwrap().to_string();
    for i in 10..13 {
        w.open(&id2, &ip(i)).await;
    }
    assert_eq!(w.opened(&id2).await, 3);
    let p = w.run().await;
    assert_eq!((p.made, p.sent), (0, 0));
    let m = w.mine(&cookie).await;
    let r2 = m["shares"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id2.as_str())
        .unwrap();
    assert_eq!(r2["reach"][0]["state"], "other_confirmed");

    // The brain stopped mid-call: sent again with the same key, pump.fun says it had it.
    sqlx::query("UPDATE community_go_attestations SET state = 'sending', updated_at = $1")
        .bind(w.c.now() - Span::minutes(11))
        .execute(w.pg())
        .await
        .unwrap();
    let p = w.run().await;
    assert_eq!(p.verified, 1);
    let posts = w.go.posts();
    assert_eq!(posts.len(), 2);
    assert_eq!(
        posts[1].body["idempotencyKey"],
        posts[0].body["idempotencyKey"]
    );
    let a = &w.atts().await[0];
    assert_eq!((a.state.as_str(), a.already), ("verified", Some(true)));

    // The owner's view: counts and the confirmation, the wallet shortened; the key nowhere.
    let (s, o) = w
        .req(
            "GET",
            "/api/community/owner/go",
            "192.0.2.251",
            None,
            Some(OWNER),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(o["key"], true);
    assert_eq!(o["bounties"][0]["counts"]["verified"], 1);
    assert_eq!(o["bounties"][0]["counts"]["reached"], 2);
    assert_eq!(o["attestations"][0]["state"], "verified");
    assert!(!o.to_string().contains(&wallet));
    assert!(!o.to_string().contains(GO_KEY));
    let (s, sh) = w
        .req(
            "GET",
            &format!("/api/community/owner/go/bounties/{TASK}"),
            "192.0.2.251",
            None,
            Some(OWNER),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(
        sh["attestations"][0]["tries_made"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(sh["details"]["title"], "Get 10 people to read an answer");
    let leaked: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM community_go_attempts WHERE coalesce(detail, '') LIKE '%' || $1 || '%')
              + (SELECT count(*) FROM community_go_attestations WHERE coalesce(last_error, '') LIKE '%' || $1 || '%')
              + (SELECT count(*) FROM evidence WHERE params::text LIKE '%' || $1 || '%')",
    )
    .bind(GO_KEY)
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!(leaked, 0, "the key is stored nowhere");
    // Not an address anywhere: only 16-byte hashes.
    let raw: i64 =
        sqlx::query_scalar("SELECT count(*) FROM community_go_visits WHERE length(visitor) <> 16")
            .fetch_one(w.pg())
            .await
            .unwrap();
    assert_eq!(raw, 0);
    // The owner only: without the token, refused.
    let (s, _) = w
        .req(
            "GET",
            "/api/community/owner/go",
            "192.0.2.253",
            None,
            None,
            None,
        )
        .await;
    assert_eq!(s, 403);
    // The progress is the sharer's only.
    let (s, _) = w
        .req(
            "GET",
            "/api/community/go/mine",
            "192.0.2.254",
            None,
            None,
            None,
        )
        .await;
    assert_eq!(s, 401);
}

/// 429 and 5xx are tried again later with backoff and the same idempotency
/// key; a 429 stops the run; a refusal (4xx) is given up until the owner
/// tries again.
#[tokio::test]
async fn retries_back_off_and_keep_their_key() {
    let Some(w) = world(true).await else { return };
    assert_eq!(w.add(TASK, 2, json!({})).await.0, 200);
    let a = w.holder(10, 2_000_000);
    let (_, ida) = w.shared(&a, "203.0.113.5").await;
    w.open(&ida, &ip(0)).await;
    w.open(&ida, &ip(1)).await;
    w.go.script.lock().unwrap().extend([429, 503]);
    let p = w.run().await;
    assert_eq!((p.made, p.sent, p.retry), (1, 1, 1), "{p:?}");
    assert_eq!(p.stopped, Some("rate_limited"));
    let first = w.atts().await.remove(0);
    assert_eq!(
        (first.state.as_str(), first.tries, first.last_status),
        ("pending", 1, Some(429))
    );
    assert_eq!(first.next_at, Some(w.c.now() + Span::minutes(1)));
    // Within the wait: nothing is sent.
    assert_eq!(w.run().await.sent, 0);
    w.later(Span::minutes(2));
    let p = w.run().await;
    assert_eq!((p.sent, p.retry), (1, 1), "{p:?}");
    let again = mb_store::community_go::attestation(w.pg(), first.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (again.state.as_str(), again.tries, again.last_status),
        ("pending", 2, Some(503))
    );
    assert_eq!(
        again.next_at,
        Some(w.c.now() + Span::minutes(2)),
        "backoff doubles"
    );
    w.later(Span::minutes(1));
    assert_eq!(w.run().await.sent, 0, "not due yet");
    w.later(Span::minutes(1));
    let p = w.run().await;
    assert_eq!(p.verified, 1, "{p:?}");
    let posts = w.go.posts();
    assert_eq!(posts.len(), 3);
    let key = json!(format!("share:{ida}:{TASK}"));
    assert!(
        posts.iter().all(|c| c.body["idempotencyKey"] == key),
        "every try sends the same key"
    );
    let tries: Vec<(Option<i32>, String)> = sqlx::query_as(
        "SELECT status, outcome FROM community_go_attempts WHERE attestation = $1 ORDER BY id",
    )
    .bind(first.id)
    .fetch_all(w.pg())
    .await
    .unwrap();
    assert_eq!(
        tries,
        vec![
            (Some(429), "rate_limited".into()),
            (Some(503), "server_error".into()),
            (Some(200), "verified".into())
        ]
    );

    // A 429 stops the run: the other confirmation waits for the next one.
    let b = w.holder(11, 2_000_000);
    let c2 = w.holder(12, 2_000_000);
    let (_, idb) = w.shared(&b, "203.0.113.6").await;
    let (_, idc) = w.shared(&c2, "203.0.113.7").await;
    for i in 0..2 {
        w.open(&idb, &ip(20 + i)).await;
        w.open(&idc, &ip(30 + i)).await;
    }
    w.go.script.lock().unwrap().push_back(429);
    let p = w.run().await;
    assert_eq!(
        (p.made, p.sent, p.stopped),
        (2, 1, Some("rate_limited")),
        "{p:?}"
    );
    let untried = w
        .atts()
        .await
        .into_iter()
        .filter(|x| x.state == "pending" && x.tries == 0)
        .count();
    assert_eq!(untried, 1);
    w.later(Span::minutes(2));
    assert_eq!(w.run().await.verified, 2);

    // A refusal is given up; the owner tries it again.
    let d = w.holder(13, 2_000_000);
    let (_, idd) = w.shared(&d, "203.0.113.8").await;
    w.open(&idd, &ip(40)).await;
    w.open(&idd, &ip(41)).await;
    w.go.script.lock().unwrap().push_back(403);
    let p = w.run().await;
    assert_eq!(p.failed, 1);
    let failed = w
        .atts()
        .await
        .into_iter()
        .find(|x| x.state == "failed")
        .unwrap();
    assert_eq!(failed.last_status, Some(403));
    let (s, _) = w
        .req(
            "POST",
            &format!("/api/community/owner/go/attestations/{}/retry", failed.id),
            "192.0.2.251",
            None,
            Some(OWNER),
            None,
        )
        .await;
    assert_eq!(s, 200);
    let p = w.run().await;
    assert_eq!(p.verified, 1);
    let (s, _) = w
        .req(
            "POST",
            &format!("/api/community/owner/go/attestations/{}/retry", failed.id),
            "192.0.2.251",
            None,
            Some(OWNER),
            None,
        )
        .await;
    assert_eq!(s, 409, "only a failed one");
}

/// One address counts toward at most `address_shares_per_day` shares a UTC
/// day; the next day it counts again.
#[tokio::test]
async fn one_address_counts_toward_only_so_many_shares_a_day() {
    let Some(w) = world(true).await else { return };
    m::set_setting(
        w.pg(),
        "community.go.address_shares_per_day",
        &json!(2),
        "owner",
    )
    .await
    .unwrap();
    assert_eq!(w.add(TASK, 5, json!({})).await.0, 200);
    let mut ids = vec![];
    for t in 0..4u8 {
        let kp = w.holder(20 + t, 2_000_000);
        ids.push(w.shared(&kp, &format!("203.0.113.{}", 10 + t)).await.1);
    }
    for id in &ids {
        w.open(id, "198.51.100.99").await;
        w.open(id, "2001:db8:9:9::1").await;
    }
    let mut counts = vec![];
    for id in &ids {
        counts.push(w.opened(id).await);
    }
    assert_eq!(
        counts,
        vec![2, 2, 0, 0],
        "each address counted toward two shares"
    );
    w.later(Span::days(1));
    w.open(&ids[2], "198.51.100.99").await;
    assert_eq!(w.opened(&ids[2]).await, 1, "a new day");
    // Too many beacons from one address in ten minutes: not counted.
    w.c.go.reset_limits();
    for _ in 0..go::BEACONS_PER_ADDRESS {
        w.open(&ids[3], "198.51.100.77").await;
    }
    assert_eq!(w.opened(&ids[3]).await, 1);
    assert_eq!(
        reach::seen(&w.svc, &w.c, &ids[3], &{
            let mut h = HeaderMap::new();
            h.insert("fly-client-ip", "198.51.100.77".parse().unwrap());
            h.insert("user-agent", BROWSER.parse().unwrap());
            h
        })
        .await,
        reach::Seen::Ignored("rate")
    );
}

/// A share taken down before its confirmation is sent never confirms: one
/// that reached the count before the job ran, and one whose confirmation
/// was waiting for a retry. Shares made before the bounty don't count.
#[tokio::test]
async fn a_taken_down_share_never_confirms() {
    let Some(w) = world(true).await else { return };
    let early = w.holder(30, 2_000_000);
    let (_, old) = w.shared(&early, "203.0.113.30").await;
    w.later(Span::minutes(1));
    assert_eq!(w.add(TASK, 2, json!({})).await.0, 200);
    w.open(&old, &ip(0)).await;
    w.open(&old, &ip(1)).await;
    assert_eq!(
        w.opened(&old).await,
        0,
        "made before the bounty: not counted"
    );

    let a = w.holder(31, 2_000_000);
    let (ca, ida) = w.shared(&a, "203.0.113.31").await;
    w.open(&ida, &ip(2)).await;
    w.open(&ida, &ip(3)).await;
    let (s, _) = w
        .req(
            "POST",
            &format!("/api/community/ask/shares/{ida}/delete"),
            "203.0.113.31",
            Some(&ca),
            None,
            None,
        )
        .await;
    assert_eq!(s, 200);
    let p = w.run().await;
    assert_eq!((p.made, p.sent), (0, 0));

    let b = w.holder(32, 2_000_000);
    let (_, idb) = w.shared(&b, "203.0.113.32").await;
    w.open(&idb, &ip(4)).await;
    w.open(&idb, &ip(5)).await;
    w.go.script.lock().unwrap().push_back(502);
    let p = w.run().await;
    assert_eq!((p.sent, p.retry), (1, 1));
    // The owner takes it down while it waits for its retry.
    let (s, _) = w
        .req(
            "POST",
            &format!("/api/community/owner/shares/{idb}/delete"),
            "192.0.2.251",
            None,
            Some(OWNER),
            None,
        )
        .await;
    assert_eq!(s, 200);
    w.later(Span::hours(1));
    let p = w.run().await;
    assert_eq!(p.sent, 0);
    assert_eq!(w.go.posts().len(), 1, "only the failed try went out");
    let att = &w.atts().await[0];
    assert_eq!(
        (att.state.as_str(), att.why.as_deref()),
        ("cancelled", Some("taken_down"))
    );
    // Kept for the record.
    assert_eq!(att.share, idb);
}

/// A wallet that holds too little waits (and is read again hourly); with
/// enough it is confirmed. A bounty with a minimum stake needs a stake. The
/// site's own wallets never are.
#[tokio::test]
async fn wallets_need_enough_to_be_confirmed() {
    let Some(w) = world(true).await else { return };
    assert_eq!(w.add(TASK, 1, json!({})).await.0, 200);
    let small = w.holder(40, 10);
    let (cookie, id) = w.shared(&small, "203.0.113.40").await;
    w.open(&id, &ip(0)).await;
    let p = w.run().await;
    assert_eq!((p.made, p.waiting, p.sent), (1, 1, 0));
    let m = w.mine(&cookie).await;
    assert_eq!(m["shares"][0]["reach"][0]["state"], "waiting");
    assert_eq!(m["shares"][0]["reach"][0]["why"], "hold");
    w.set_tokens(&small, 40, 2_000_000);
    let p = w.run().await;
    assert_eq!(p.sent, 0, "read again only after an hour");
    w.later(Span::minutes(61));
    let p = w.run().await;
    assert_eq!(p.verified, 1, "{p:?}");

    // A bounty that needs a stake: holding alone isn't enough.
    assert_eq!(w.add(TASK2, 1, json!({"min_stake": 1000})).await.0, 200);
    let holder = w.holder(41, 2_000_000);
    let (c2, id2) = w.shared(&holder, "203.0.113.41").await;
    w.open(&id2, &ip(5)).await;
    let p = w.run().await;
    assert!(p.waiting >= 1, "{p:?}");
    let m = w.mine(&c2).await;
    let r = m["shares"][0]["reach"].as_array().unwrap();
    let staked = r.iter().find(|x| x["task_id"] == TASK2).unwrap();
    assert_eq!(
        (staked["state"].as_str(), staked["why"].as_str()),
        (Some("waiting"), Some("stake"))
    );
    let (_, pubv) = w
        .req("GET", "/api/community/go", "192.0.2.9", None, None, None)
        .await;
    let b2 = pubv["bounties"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["task_id"] == TASK2)
        .unwrap();
    assert_eq!(b2["needs"], json!({"kind": "stake", "tokens": 1000.0}));
}

/// Without the key nothing is counted, shown or sent; pump.fun is never
/// called. The owner can still add a bounty (looked up once the key exists).
#[tokio::test]
async fn without_the_key_nothing_happens_outside() {
    let Some(w) = world(false).await else { return };
    let (s, b) = w.add(TASK, 1, json!({})).await;
    assert_eq!(s, 200, "{b}");
    assert!(b["note"].as_str().unwrap().contains("PUMP_GO_API_KEY"));
    assert_eq!(b["live"], false);
    let (_, p) = w
        .req("GET", "/api/community/go", "192.0.2.9", None, None, None)
        .await;
    assert_eq!(p, json!({"on": false, "bounties": []}));
    let kp = w.holder(50, 2_000_000);
    let (cookie, id) = w.shared(&kp, "203.0.113.50").await;
    w.open(&id, &ip(0)).await;
    assert_eq!(w.opened(&id).await, 0);
    let p = w.run().await;
    assert_eq!(p.idle, Some("no_key"));
    assert_eq!(w.go.count(), 0, "pump.fun never called");
    assert_eq!(w.mine(&cookie).await["on"], false);
    // The key arrives: the bounty is looked up, then counts.
    w.c.go.set_key(Some(GO_KEY));
    let p = w.run().await;
    assert_eq!(p.checked, 1);
    w.open(&id, &ip(1)).await;
    assert_eq!(w.opened(&id).await, 1);
    // The key taken away again: nothing more is counted.
    w.c.go.set_key(None);
    w.open(&id, &ip(3)).await;
    assert_eq!(w.opened(&id).await, 1);
    w.c.go.set_key(Some(GO_KEY));
    // Off: nothing counted or sent.
    m::set_setting(w.pg(), "community.go.on", &json!(false), "owner")
        .await
        .unwrap();
    w.open(&id, &ip(2)).await;
    assert_eq!(w.opened(&id).await, 1);
    assert_eq!(w.run().await.idle, Some("off"));
    assert!(w.go.posts().is_empty());
}

/// The owner's routes: the token, a bounty pump.fun doesn't have (or won't
/// show) isn't added, pause stops counting and sending, rm cancels what
/// wasn't sent, bad input is refused.
#[tokio::test]
async fn the_owner_adds_pauses_and_removes_bounties() {
    let Some(w) = world(true).await else { return };
    let (s, v) = w
        .add("00000000-0000-0000-0000-000000000000", 3, json!({}))
        .await;
    assert_eq!((s, v["code"].as_str()), (404, Some("no_bounty")));
    *w.go.lookup_status.lock().unwrap() = Some(403);
    let (s, v) = w.add(TASK, 3, json!({})).await;
    assert_eq!((s, v["code"].as_str()), (409, Some("refused")));
    *w.go.lookup_status.lock().unwrap() = None;
    assert!(
        mb_store::community_go::bounties(w.pg(), true)
            .await
            .unwrap()
            .is_empty(),
        "neither was added"
    );
    for (body, code) in [
        (json!({"task_id": "nope", "visitors": 3}), "bad_task"),
        (json!({"task_id": TASK, "visitors": 0}), "bad_visitors"),
        (
            json!({"task_id": TASK, "visitors": 3, "link": "https://evil.example/x"}),
            "bad_link",
        ),
        // Under 300 characters as typed, over 300 once percent-encoded.
        (
            json!({"task_id": TASK, "visitors": 3,
                   "link": format!("https://go.pump.fun/b/{}", "é".repeat(130))}),
            "bad_link",
        ),
        (
            json!({"task_id": TASK, "visitors": 3, "since": "soon"}),
            "bad_since",
        ),
        (
            json!({"task_id": TASK, "visitors": 3, "min_stake": -1}),
            "bad_min_stake",
        ),
    ] {
        let (s, v) = w
            .req(
                "POST",
                "/api/community/owner/go/bounties",
                "192.0.2.251",
                None,
                Some(OWNER),
                Some(body),
            )
            .await;
        assert_eq!((s, v["code"].as_str()), (400, Some(code)));
    }
    let (s, _) = w
        .req(
            "POST",
            "/api/community/owner/go/bounties",
            "192.0.2.251",
            None,
            None,
            Some(json!({"task_id": TASK, "visitors": 3})),
        )
        .await;
    assert_eq!(s, 403, "the token only");
    let (s, b) = w
        .add(
            TASK,
            2,
            json!({"link": "https://go.pump.fun/b/own", "since": "2026-12-20T00:00:00Z"}),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(
        b["link"], "https://go.pump.fun/b/own",
        "the owner's link wins"
    );
    assert_eq!(
        b["since"],
        Utc.with_ymd_and_hms(2026, 12, 20, 0, 0, 0)
            .unwrap()
            .timestamp_millis()
    );

    let kp = w.holder(60, 2_000_000);
    let (_, id) = w.shared(&kp, "203.0.113.60").await;
    let (s, b) = w
        .req(
            "POST",
            &format!("/api/community/owner/go/bounties/{TASK}/pause"),
            "192.0.2.251",
            None,
            Some(OWNER),
            None,
        )
        .await;
    assert_eq!(
        (s, b["state"].as_str(), b["live"].as_bool()),
        (200, Some("paused"), Some(false))
    );
    w.open(&id, &ip(0)).await;
    assert_eq!(w.opened(&id).await, 0, "paused: not counted");
    let (_, p) = w
        .req("GET", "/api/community/go", "192.0.2.9", None, None, None)
        .await;
    assert_eq!(p["on"], false);
    let (s, _) = w
        .req(
            "POST",
            &format!("/api/community/owner/go/bounties/{TASK}/resume"),
            "192.0.2.251",
            None,
            Some(OWNER),
            None,
        )
        .await;
    assert_eq!(s, 200);
    w.open(&id, &ip(1)).await;
    w.open(&id, &ip(2)).await;
    w.go.script.lock().unwrap().push_back(500);
    assert_eq!(w.run().await.retry, 1);
    let (s, b) = w
        .req(
            "POST",
            &format!("/api/community/owner/go/bounties/{TASK}/delete"),
            "192.0.2.251",
            None,
            Some(OWNER),
            None,
        )
        .await;
    assert_eq!((s, b["state"].as_str()), (200, Some("removed")));
    w.later(Span::hours(1));
    assert_eq!(w.run().await.sent, 0);
    assert_eq!(w.atts().await[0].state, "cancelled");
    let (s, _) = w
        .req(
            "POST",
            &format!("/api/community/owner/go/bounties/{TASK}/explode"),
            "192.0.2.251",
            None,
            Some(OWNER),
            None,
        )
        .await;
    assert_eq!(s, 404);
}

/// An answer that names another wallet isn't taken as the confirmation: it
/// is given up for the owner to look at, and the sharer never reads
/// "Confirmed".
#[tokio::test]
async fn an_answer_about_another_wallet_is_not_a_confirmation() {
    let Some(w) = world(true).await else { return };
    assert_eq!(w.add(TASK, 1, json!({})).await.0, 200);
    let kp = w.holder(70, 2_000_000);
    let (cookie, id) = w.shared(&kp, "203.0.113.70").await;
    w.open(&id, &ip(0)).await;
    *w.go.subject.lock().unwrap() = Some(addr(9, 9));
    let p = w.run().await;
    assert_eq!((p.sent, p.verified, p.failed), (1, 0, 1), "{p:?}");
    let a = &w.atts().await[0];
    assert_eq!((a.state.as_str(), a.verified_at), ("failed", None));
    assert_eq!(
        a.last_error.as_deref(),
        Some("pump.fun's answer named another wallet or bounty")
    );
    assert_eq!(
        w.mine(&cookie).await["shares"][0]["reach"][0]["state"],
        "failed"
    );
}

/// The share screen (TM-5) comes first: a share it refuses (409) or can't
/// check (503) is never made, so nothing of it is kept or counted; the hook
/// keeps the sharer's hash only for a published share. A share whose
/// conversation read the wallet is published with those reads left out
/// (SEC-S2) and counts like any other.
#[tokio::test]
async fn only_a_published_share_reaches_a_bounty() {
    use mb_fakes::anthropic::Reply;
    let Some(w) = world(true).await else { return };
    assert_eq!(w.add(TASK, 1, json!({})).await.0, 200);
    m::set_setting(w.pg(), "community.ask.share_screen", &json!(true), "owner")
        .await
        .unwrap();
    let kp = w.holder(60, 2_000_000);
    let wallet = kp.pubkey().to_string();
    let cookie = w.login(&kp).await;
    let share = |turn: i64| {
        w.req(
            "POST",
            "/api/community/ask/shares",
            "203.0.113.60",
            Some(&cookie),
            None,
            Some(json!({"turn": turn})),
        )
    };
    let kept = || async {
        (
            w.count("SELECT count(*) FROM community_shares").await,
            w.count("SELECT count(*) FROM community_go_sharers").await,
        )
    };
    // Refused by the screen.
    let t = w
        .turn(&wallet, "Is this a gem? join t dot me slash calls")
        .await;
    w.ai.push(Reply::text(
        r#"{"ok": false, "reason": "It points to a Telegram group."}"#,
    ));
    let (s, v) = share(t).await;
    assert_eq!((s, v["code"].as_str()), (409, Some("share_refused")), "{v}");
    assert_eq!(kept().await, (0, 0));
    // Not checked (the screen's call fails): nothing published either.
    let (s, v) = share(t).await;
    assert_eq!(
        (s, v["code"].as_str()),
        (503, Some("share_unchecked")),
        "{v}"
    );
    assert_eq!(kept().await, (0, 0));
    assert!(w.go.posts().is_empty());

    // Published, from a conversation that read the wallet: redacted, and
    // the hook kept the sharer's hash.
    let t = w.turn(&wallet, "Roast my bags").await;
    sqlx::query(
        "INSERT INTO community_ask_lookups (turn, tool, outcome) VALUES ($1, 'my_bags', 'found')",
    )
    .bind(t)
    .execute(w.pg())
    .await
    .unwrap();
    w.ai.push(Reply::text(r#"{"ok": true, "reason": ""}"#));
    let (s, v) = share(t).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["share"]["bags"], true, "{v}");
    let id = v["share"]["id"].as_str().unwrap().to_string();
    assert_eq!(kept().await, (1, 1));
    // The sharer's own visit doesn't count; a person's does, and the
    // wallet is confirmed.
    assert_eq!(w.open(&id, "203.0.113.60").await, 204);
    assert_eq!(w.opened(&id).await, 0);
    assert_eq!(w.open(&id, &ip(60)).await, 204);
    assert_eq!(w.opened(&id).await, 1);
    let p = w.run().await;
    assert_eq!((p.made, p.sent), (1, 1));
    assert_eq!(w.go.posts().len(), 1);
}

/// A 2xx answer is a confirmation only when it says so: pump.fun's
/// verification for this bounty and this wallet, with when (`taskId`,
/// `subjectAddress`, `verifiedAt`). Anything else (no JSON, `{}`, a 202
/// "pending", no `verifiedAt`) is tried again with backoff, the sharer never
/// reads "Confirmed", and once given up the owner's retry works on it.
#[tokio::test]
async fn a_2xx_that_isnt_a_verification_is_not_a_confirmation() {
    let Some(w) = world(true).await else { return };
    assert_eq!(w.add(TASK, 1, json!({})).await.0, 200);
    let kp = w.holder(80, 2_000_000);
    let wallet = kp.pubkey().to_string();
    let (cookie, id) = w.shared(&kp, "203.0.113.80").await;
    w.open(&id, &ip(0)).await;
    w.go.odd.lock().unwrap().extend([
        (200, "{}".to_string()),
        (202, r#"{"status":"pending"}"#.to_string()),
        (200, "not json".to_string()),
        (
            200,
            json!({"taskId": TASK, "subjectAddress": wallet}).to_string(),
        ),
    ]);
    for i in 0..4 {
        let p = w.run().await;
        assert_eq!((p.sent, p.verified, p.retry), (1, 0, 1), "try {i}: {p:?}");
        let a = &w.atts().await[0];
        assert_eq!(
            (a.state.as_str(), a.verified_at, a.tries),
            ("pending", None, i + 1),
            "try {i}"
        );
        assert!(a.last_status.is_some_and(|s| (200..300).contains(&s)));
        assert!(a.last_error.is_some(), "try {i}");
        assert_eq!(
            w.mine(&cookie).await["shares"][0]["reach"][0]["state"],
            "confirming",
            "try {i}"
        );
        w.later(Span::hours(2));
    }
    // The last try: given up, for the owner.
    sqlx::query("UPDATE community_go_attestations SET tries = $1")
        .bind(job::MAX_TRIES - 1)
        .execute(w.pg())
        .await
        .unwrap();
    w.go.odd.lock().unwrap().push_back((200, "{}".into()));
    let p = w.run().await;
    assert_eq!((p.verified, p.failed), (0, 1), "{p:?}");
    let a = w.atts().await.remove(0);
    assert_eq!((a.state.as_str(), a.verified_at), ("failed", None));
    let outcomes: Vec<String> = sqlx::query_scalar(
        "SELECT outcome FROM community_go_attempts WHERE attestation = $1 ORDER BY id",
    )
    .bind(a.id)
    .fetch_all(w.pg())
    .await
    .unwrap();
    assert_eq!(outcomes.len(), 5);
    assert!(outcomes.iter().all(|o| o == "bad_answer"), "{outcomes:?}");
    let (s, _) = w
        .req(
            "POST",
            &format!("/api/community/owner/go/attestations/{}/retry", a.id),
            "192.0.2.251",
            None,
            Some(OWNER),
            None,
        )
        .await;
    assert_eq!(s, 200);
    let p = w.run().await;
    assert_eq!(p.verified, 1, "{p:?}");
    let a = w.atts().await.remove(0);
    assert_eq!(
        (a.state.as_str(), a.verified_at),
        (
            "verified",
            Some(Utc.with_ymd_and_hms(2026, 12, 20, 12, 30, 0).unwrap())
        )
    );
    assert_eq!(
        w.mine(&cookie).await["shares"][0]["reach"][0]["state"],
        "confirmed"
    );
}

/// Pruning after `keep_days` leaves a share that still counts toward a
/// bounty alone: its sharer's hash (their own visits still never count) and
/// its visits (nobody is counted twice). A share no bounty covers is pruned.
#[tokio::test]
async fn a_share_still_in_play_keeps_its_visits_and_its_sharers_hash() {
    let Some(w) = world(true).await else { return };
    m::set_setting(w.pg(), "community.go.keep_days", &json!(7), "owner")
        .await
        .unwrap();
    // Made before the bounty: no bounty covers it.
    let early = w.holder(90, 2_000_000);
    let (_, old) = w.shared(&early, "203.0.113.90").await;
    w.later(Span::minutes(1));
    assert_eq!(w.add(TASK, 3, json!({})).await.0, 200);
    let kp = w.holder(91, 2_000_000);
    let (_, id) = w.shared(&kp, "203.0.113.91").await;
    assert_eq!(w.open(&id, &ip(0)).await, 204);
    assert_eq!(w.opened(&id).await, 1);
    let sharers = |share: &str| {
        let sql = format!("SELECT count(*) FROM community_go_sharers WHERE share = '{share}'");
        let w = &w;
        async move { w.count(&sql).await }
    };
    assert_eq!((sharers(&id).await, sharers(&old).await), (1, 1));
    // Ten days on (the bounty runs to the end of January): the job prunes.
    w.later(Span::days(10));
    w.run().await;
    assert_eq!(sharers(&old).await, 0, "no bounty covers it: pruned");
    assert_eq!(sharers(&id).await, 1, "still in play: kept");
    assert_eq!(w.opened(&id).await, 1, "its visit kept");
    // The sharer from where they shared: still their own. The first visitor
    // again: counted once.
    w.open(&id, "203.0.113.91").await;
    w.open(&id, &ip(0)).await;
    assert_eq!(w.opened(&id).await, 1);
    w.open(&id, &ip(1)).await;
    assert_eq!(w.opened(&id).await, 2);
    // A bounty pump.fun said it doesn't have keeps nothing in play.
    sqlx::query("UPDATE community_go_bounties SET check_state = 'not_found'")
        .execute(w.pg())
        .await
        .unwrap();
    w.later(Span::days(8));
    w.run().await;
    assert_eq!((sharers(&id).await, w.opened(&id).await), (0, 0));
    // Nor does one that has ended.
    let kp2 = w.holder(92, 2_000_000);
    sqlx::query("UPDATE community_go_bounties SET check_state = 'found', since = $1")
        .bind(w.c.now())
        .execute(w.pg())
        .await
        .unwrap();
    let (_, id2) = w.shared(&kp2, "203.0.113.92").await;
    assert_eq!(w.open(&id2, &ip(2)).await, 204);
    assert_eq!(w.opened(&id2).await, 1);
    sqlx::query("UPDATE community_go_bounties SET ends_at = $1")
        .bind(w.c.now() + Span::minutes(1))
        .execute(w.pg())
        .await
        .unwrap();
    w.later(Span::days(8));
    w.run().await;
    assert_eq!((sharers(&id2).await, w.opened(&id2).await), (0, 0));
}

/// Re-adding a bounty pump.fun confirmed (to change its count) while
/// pump.fun can't be asked again just now (a 5xx, a 429, the minute's calls
/// used up): it stays live, as pump.fun confirmed it before.
#[tokio::test]
async fn re_adding_a_confirmed_bounty_keeps_it_on() {
    let Some(w) = world(true).await else { return };
    assert_eq!(w.add(TASK, 2, json!({})).await.0, 200);
    for status in [503, 429] {
        w.c.go.reset_limits();
        *w.go.lookup_status.lock().unwrap() = Some(status);
        let (s, b) = w.add(TASK, 1, json!({})).await;
        assert_eq!(s, 200, "{b}");
        assert_eq!(
            (
                b["live"].as_bool(),
                b["check"]["state"].as_str(),
                b["visitors"].as_i64()
            ),
            (Some(true), Some("found"), Some(1)),
            "{status}: {b}"
        );
        assert!(
            !b["note"]
                .as_str()
                .unwrap_or("")
                .contains("isn't live until"),
            "{b}"
        );
    }
    *w.go.lookup_status.lock().unwrap() = None;
    w.c.go.reset_limits();
    let kp = w.holder(95, 2_000_000);
    let (_, id) = w.shared(&kp, "203.0.113.95").await;
    w.open(&id, &ip(0)).await;
    assert_eq!(w.opened(&id).await, 1, "still counting");
    assert_eq!(w.run().await.verified, 1);
}

/// A bounty removed and added again: the confirmations removing it
/// cancelled are made again (the same idempotency key) and sent, if the
/// wallet still qualifies.
#[tokio::test]
async fn re_adding_a_removed_bounty_brings_back_what_removing_it_cancelled() {
    let Some(w) = world(true).await else { return };
    let since = json!({"since": "2026-12-20T00:00:00Z"});
    assert_eq!(w.add(TASK, 1, since.clone()).await.0, 200);
    let kp = w.holder(96, 2_000_000);
    let (cookie, id) = w.shared(&kp, "203.0.113.96").await;
    w.open(&id, &ip(0)).await;
    // A second sharer who no longer holds enough when it comes back.
    let gone = w.holder(97, 2_000_000);
    let (_, id2) = w.shared(&gone, "203.0.113.97").await;
    w.open(&id2, &ip(1)).await;
    w.go.script.lock().unwrap().extend([503, 503]);
    let p = w.run().await;
    assert_eq!((p.made, p.sent, p.retry), (2, 2, 2), "{p:?}");
    let (s, _) = w
        .req(
            "POST",
            &format!("/api/community/owner/go/bounties/{TASK}/delete"),
            "192.0.2.251",
            None,
            Some(OWNER),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert!(w.atts().await.iter().all(|a| a.state == "cancelled"));
    w.later(Span::hours(1));
    assert_eq!(w.run().await.sent, 0);
    w.set_tokens(&gone, 97, 1);
    let (s, b) = w.add(TASK, 1, since).await;
    assert_eq!((s, b["live"].as_bool()), (200, Some(true)), "{b}");
    let p = w.run().await;
    assert_eq!((p.made, p.waiting, p.verified), (2, 1, 1), "{p:?}");
    let atts = w.atts().await;
    assert_eq!(atts.len(), 2, "the same ones, brought back");
    let mine = atts.iter().find(|a| a.share == id).unwrap();
    assert_eq!(
        (mine.state.as_str(), mine.tries),
        ("verified", 1),
        "a fresh start"
    );
    let other = atts.iter().find(|a| a.share == id2).unwrap();
    assert_eq!(other.state, "waiting");
    assert!(other.why.as_deref().unwrap_or("").starts_with("hold:"));
    let key = json!(format!("share:{id}:{TASK}"));
    assert_eq!(
        w.go.posts()
            .iter()
            .filter(|c| c.body["idempotencyKey"] == key)
            .count(),
        2
    );
    assert_eq!(
        w.mine(&cookie).await["shares"][0]["reach"][0]["state"],
        "confirmed"
    );
}

/// Waiting confirmations come due only for bounties that count now (live,
/// confirmed by pump.fun, not ended): a hundred older ones of a paused
/// bounty never hold up a live one's.
#[tokio::test]
async fn waiting_confirmations_of_paused_bounties_never_hold_up_live_ones() {
    let Some(w) = world(true).await else { return };
    assert_eq!(w.add(TASK, 1, json!({})).await.0, 200);
    assert_eq!(w.add(TASK2, 1, json!({})).await.0, 200);
    let (s, _) = w
        .req(
            "POST",
            &format!("/api/community/owner/go/bounties/{TASK2}/pause"),
            "192.0.2.251",
            None,
            Some(OWNER),
            None,
        )
        .await;
    assert_eq!(s, 200);
    // A hundred shares that reached it, whose wallets held too little.
    sqlx::query(
        "INSERT INTO community_shares (id, wallet, created_at, snapshot, bytes)
         SELECT 'paused' || lpad(i::text, 16, '0'), 'wallet' || i, $1, '{}', 2
         FROM generate_series(1, 100) i",
    )
    .bind(w.c.now() - Span::days(1))
    .execute(w.pg())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO community_go_attestations
             (task_id, wallet, share, idem, visitors, state, why, next_at, created_at, updated_at)
         SELECT $1, 'wallet' || i, 'paused' || lpad(i::text, 16, '0'), 'idem' || i, 1, 'waiting',
                'hold:1', $2, $2, $2
         FROM generate_series(1, 100) i",
    )
    .bind(TASK2)
    .bind(w.c.now() - Span::days(1))
    .execute(w.pg())
    .await
    .unwrap();
    let small = w.holder(85, 10);
    let (_, id) = w.shared(&small, "203.0.113.85").await;
    w.open(&id, &ip(0)).await;
    let p = w.run().await;
    assert_eq!((p.made, p.waiting), (1, 1), "{p:?}");
    w.set_tokens(&small, 85, 2_000_000);
    w.later(Span::minutes(61));
    let p = w.run().await;
    assert_eq!(p.verified, 1, "{p:?}");
    // The paused bounty's are left as they were.
    assert_eq!(
        w.count("SELECT count(*) FROM community_go_attestations WHERE state = 'waiting'")
            .await,
        100
    );
}

/// A pending confirmation whose bounty ends while it waits for its retry is
/// never sent.
#[tokio::test]
async fn a_pending_confirmation_of_an_ended_bounty_is_never_sent() {
    let Some(w) = world(true).await else { return };
    assert_eq!(w.add(TASK, 1, json!({})).await.0, 200);
    let kp = w.holder(86, 2_000_000);
    let (_, id) = w.shared(&kp, "203.0.113.86").await;
    w.open(&id, &ip(0)).await;
    w.go.script.lock().unwrap().push_back(503);
    let p = w.run().await;
    assert_eq!((p.made, p.sent, p.retry), (1, 1, 1), "{p:?}");
    sqlx::query("UPDATE community_go_bounties SET ends_at = $1 WHERE task_id = $2")
        .bind(w.c.now() + Span::minutes(30))
        .bind(TASK)
        .execute(w.pg())
        .await
        .unwrap();
    w.later(Span::hours(1));
    let p = w.run().await;
    assert_eq!(p.sent, 0, "{p:?}");
    assert_eq!(w.go.posts().len(), 1, "only the first try went out");
    assert_eq!(w.atts().await[0].state, "pending");
}
