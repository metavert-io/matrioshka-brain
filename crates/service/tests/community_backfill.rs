//! The narratives' look-back (owner-run backfill, migration 9022) against a
//! real database, recorded mainnet answers (pump.fun's migration account
//! paged back on 20 Dec 2026: 8 signatures before the stored TikTok
//! graduate, 5 transactions read, 3 of them graduations; the 3 mints and
//! their pools' SOL vaults as read that day), recorded outside answers and
//! the scripted fake model (no network, no keys):
//!
//! - the page-back from just before the oldest stored graduation, decoded
//!   as the graduation watch decodes, into its own table; names in one
//!   batch; the pools' later read (alive, dying, dead as read that day);
//! - every chain read within the look-back's allowance and under half of
//!   the day's credits, resumed the next UTC day, and after a restart from
//!   where it was; an unreadable transaction tried again, then passed;
//! - the readings in the look-back's lane (its own budget, fetch count, call
//!   kind; the reader first; the chat's day under half), participation from
//!   stored data only;
//! - the coins found on chain never reaching community_graduations, the
//!   viral numbers, base rates, Ask's query views, screens or the record;
//! - the narrative views and stats including them, marked "read later";
//! - Wikipedia's past lists and the followed tags' series; the substance
//!   check's share; the plan's estimate (nothing written); the owner routes.
//!
//! Needs `MB_TEST_DATABASE_URL` (skipped without it).

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use axum::Router;
use axum::extract::Path;
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::IntoResponse;
use axum::routing::get;
use base64::Engine;
use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_fakes::FakeAnthropic;
use mb_fakes::anthropic::Reply;
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::chat::ChatConfig;
use mb_service::community::ask::{AskSettings, tools};
use mb_service::community::fetch::Fetcher;
use mb_service::community::live::{Reader, Script, Source};
use mb_service::community::narratives::backfill::{self, Lane, chain, read};
use mb_service::community::{Community, Config, Network, parse_exclude};
use mb_service::{Service, Status};
use mb_store::community_backfill as bstore;
use mb_store::community_narratives::{self as nstore, CoinNarrative};
use mb_store::{NewEvidence, Store};
use mb_types::Pubkey;
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-backfill-tests-0123456789ab";
const KEY: &str = "sk-test-backfill";
const ORIGIN: &str = "http://localhost:4361";

// The stored graduate the page-back starts before (18 Dec 2026 15:22 UTC).
const ANCHOR_SIG: &str =
    "4aYXvS6MHRsSwWCUqDWZaFDeRUkhXmAW4NjhubSrmEFYKMRM6fk5Vxyo2DWQzAcd2TRNJbUHuoJvmVDwKstFfLF8";
const ANCHOR_AT: i64 = 1_797_607_320;
const TIKTOK_POOL: &str = "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu";
const TIKTOK_MINT: &str = "8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD";
const TIKTOK_META: &str = "QmbsrNgz6UGY7w2WbFv2JiAqNMhEnzc6TBhtUs8kzXdzzn";
const TIKTOK_IMAGE: &str = "QmRxDoTBuriwaMU3yUToxeUyM4L6FsyBnTi5wkUkCwh3Cc";

// The recorded page, newest first.
const SIG_3QA7: &str =
    "3qa7v5xi9tqJqerjZKxiXEkPAQQZB3xAhzrPgUj5E49xQ4gMRtYp4LuBenW9njTRe9DBLGMABtVhTwqEngMEwiKn";
const SIG_5V3T: &str =
    "5V3tJG1nYdBQqCbC5i87u1ccvBQTsiPkwSiabc8kGgbwibzRytzWRhpuY4UEvjnaebW5dVQjrSS1g1yFSKPRVj7X";
const SIG_66TC: &str =
    "66tcBczn6k47XNe5KQdG9M2RiK7D8BEzCm1NsqHYgwynZUB5Uuccmiki9yimSG6HzA3dvENYticxAtX5yRv6u6ts";
const SIG_3SHJ: &str =
    "3sHjAypaT4DCiGDpnUcSE8zej8Ree8M8XpjDQywvGF4k9xKg25kEdG7tmThzXWTX21W6yCHPbDci3S9qU8PLcL8Y";
const SIG_SZNC: &str =
    "sZNCU5JuRGr559WgPjxFSWN9T7pe5oRe6Vhu5eDv1PLW9bK7SuPsHLEpUeWTtyexgst6ZRcNhCYBgdr59A6mb34";
/// The page's next signature, older than the tests' windows (its
/// transaction wasn't recorded).
const SIG_2L7F_AT: i64 = 1_797_607_086;

// The three graduations in it.
const NULLA_MINT: &str = "2qg94fN8dLVsvp5n1cQxHycL6oPx7iYrG7qL23bD2rpe";
const NULLA_POOL: &str = "9q5g1BxQddon8sQcAWPaRnyJGpnVMruNB2aG7zm5HcP3";
const RICK_MINT: &str = "EhXBzy2KZLqqM3AshWo5hi7DGcrQcvxnnjQR2q8Jpump";
const RICK_POOL: &str = "DJRBXvBy4NaWapujTgfzVNJJEUsMnDaCFN8BmWCSy2h4";
const REST_MINT: &str = "5gkh4aMjtLXd7Zpyk41Ccs8cTr2JVQxmAKuL4ssEgC4J";
const REST_POOL: &str = "8hi4YQndrUJcCXycNdR5ooGc4HkdcpN3JhiN6Zg4G8ne";
const NULLA_VAULT: &str = "FXKCoijfJtU9t5cixQAz7mZ13NhARbqgXX2QJFZZhAbq";
const RICK_VAULT: &str = "Aj3pxvWAwAtSdfe9vbsGjfqicckRYb7CiwMgG3HRupeD";
const REST_VAULT: &str = "5bxzMVpZvQaMa4vyVef7hHiGMgBGxYy54rZHdwCGJbRH";

/// A 1×1 PNG.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pbf_{n:x}");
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

/// 22 Dec 2026, 12:00 UTC: the stored graduate (18 Dec) is older than the
/// reader's 3-day window.
fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 22, 12, 0, 0).unwrap()
}

fn at(secs: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(secs, 0).unwrap()
}

fn fixture_path(name: &str) -> String {
    format!(
        "{}/tests/fixtures/community/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

fn fixture(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(fixture_path(name)).unwrap()).unwrap()
}

fn recorded(name: &str) -> Value {
    fixture(&format!("backfill/{name}"))["result"].clone()
}

type Hits = Arc<Mutex<Vec<(String, String)>>>;
/// Wikipedia's days whose top list answers 404 (YYYY/MM/DD).
type Missing = Arc<Mutex<HashSet<String>>>;

/// The outside hosts' stand-in: the IPFS gateways (TikTok's real metadata
/// and a small picture; nothing else), Wikimedia (the recorded top list,
/// dated by the path's day, or 404 for a day in `missing`; a tag's views),
/// Wikipedia's search and GDELT.
async fn outside(hits: Hits, missing: Missing) -> SocketAddr {
    let app = Router::new()
        .route(
            "/ipfs/{*rest}",
            get({
                let hits = hits.clone();
                move |h: HeaderMap, Path(rest): Path<String>| {
                    let hits = hits.clone();
                    async move {
                        hits.lock().unwrap().push((host_of(&h), rest.clone()));
                        match rest.as_str() {
                            TIKTOK_META => (
                                [(header::CONTENT_TYPE, "application/json")],
                                std::fs::read(fixture_path("narratives-meta-tiktok.json")).unwrap(),
                            )
                                .into_response(),
                            TIKTOK_IMAGE => (
                                [(header::CONTENT_TYPE, "image/png")],
                                base64::engine::general_purpose::STANDARD
                                    .decode(PNG)
                                    .unwrap(),
                            )
                                .into_response(),
                            _ => StatusCode::NOT_FOUND.into_response(),
                        }
                    }
                }
            }),
        )
        .fallback(move |h: HeaderMap, uri: Uri| {
            let hits = hits.clone();
            let missing = missing.clone();
            async move {
                let host = host_of(&h);
                let path = uri.path().to_string();
                hits.lock().unwrap().push((host.clone(), path.clone()));
                let json = |v: Value| {
                    (
                        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
                        serde_json::to_vec(&v).unwrap(),
                    )
                        .into_response()
                };
                let gone = missing.lock().unwrap().iter().any(|d| path.ends_with(d));
                match host.as_str() {
                    "wikimedia.org" if path.contains("/top/") && gone => {
                        StatusCode::NOT_FOUND.into_response()
                    }
                    "wikimedia.org" if path.contains("/top/") => {
                        // .../all-access/YYYY/MM/DD: the recorded list, dated so.
                        let p: Vec<&str> = path.rsplitn(4, '/').collect();
                        let mut v = fixture("culture/wikipedia-top.json");
                        v["items"][0]["year"] = json!(p[2]);
                        v["items"][0]["month"] = json!(p[1]);
                        v["items"][0]["day"] = json!(p[0]);
                        json(v)
                    }
                    "wikimedia.org" => json(fixture("culture/wikipedia-article-avengers.json")),
                    "en.wikipedia.org" => json(fixture("culture/wikipedia-search.json")),
                    "api.gdeltproject.org" => json(fixture("culture/gdelt-timeline.json")),
                    _ => (StatusCode::FORBIDDEN, "no").into_response(),
                }
            }
        });
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    a
}

fn host_of(h: &HeaderMap) -> String {
    h.get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .to_string()
}

struct World {
    svc: Service,
    c: Arc<Community>,
    ai: FakeAnthropic,
    script: Arc<Script>,
    hits: Hits,
    missing: Missing,
    url: String,
    http: reqwest::Client,
    _db: Db,
    _dir: tempfile::TempDir,
}

fn community(dir: &std::path::Path) -> Arc<Community> {
    let mint = Pubkey::new([220; 32]).to_string();
    let treasury = Pubkey::new([221; 32]).to_string();
    Arc::new(Community::new(Config {
        mint,
        network: Network::Mainnet,
        tiers: vec![],
        rpc_url: "http://127.0.0.1:1".into(),
        domain: "localhost:4361".into(),
        secret: b"0123456789abcdef0123456789abcdef".to_vec(),
        treasury: Some(treasury.clone()),
        exclude: parse_exclude(Some(&treasury), "").unwrap(),
        data_dir: dir.to_path_buf(),
        wallet_ttl: Duration::from_secs(30),
        pools_ttl: Duration::from_secs(600),
        rpc_backoff: Duration::from_millis(1),
    }))
}

/// The community as it would be after a restart: the same database and
/// outside stand-ins, nothing kept in memory.
fn restarted(w: &World, a: SocketAddr) -> Arc<Community> {
    let c = community(w._dir.path());
    c.set_now(w.c.now().into());
    wire(&c, &w.svc, &w.script, a);
    c
}

fn wire(c: &Arc<Community>, svc: &Service, script: &Arc<Script>, a: SocketAddr) {
    c.narratives.set_fetcher(Fetcher::for_tests(&[
        ("gateway.pinata.cloud", a),
        ("ipfs.filebase.io", a),
    ]));
    let hosts: Vec<(&str, SocketAddr)> = mb_service::community::culture::sources::SOURCES
        .iter()
        .flat_map(|s| s.hosts.iter().map(move |h| (*h, a)))
        .collect();
    c.culture.set_fetcher(Fetcher::for_tests(&hosts));
    c.check.set_reader(Reader::new(
        Source::Script(script.clone()),
        svc.store.pg.clone(),
        100_000,
    ));
}

async fn world() -> Option<(World, SocketAddr)> {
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
        st,
        cg,
        OWNER,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    let ai = FakeAnthropic::start(KEY);
    svc.chat = ChatConfig::new(Some(KEY), &ai.url);
    let c = community(dir.path());
    c.set_now(Some(t0()));
    let hits: Hits = Arc::default();
    let missing: Missing = Arc::default();
    let a = outside(hits.clone(), missing.clone()).await;
    let script = Arc::new(Script::default());
    wire(&c, &svc, &script, a);
    svc.dev.attach(&c);
    let app = mb_service::http::router(svc.clone(), None);
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(l, app.into_make_service_with_connect_info::<SocketAddr>())
            .await
            .unwrap()
    });
    Some((
        World {
            svc,
            c,
            ai,
            script,
            hits,
            missing,
            url,
            http: reqwest::Client::new(),
            _db: db,
            _dir: dir,
        },
        a,
    ))
}

impl World {
    fn pg(&self) -> &sqlx::PgPool {
        &self.svc.store.pg
    }

    async fn set(&self, key: &str, v: Value) {
        mb_store::mind::set_setting(self.pg(), key, &v, "test")
            .await
            .unwrap();
    }

    async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
            .fetch_one(self.pg())
            .await
            .unwrap()
    }

    async fn get(&self, path: &str, token: Option<&str>) -> (StatusCode, Value) {
        let mut r = self.http.get(format!("{}{path}", self.url));
        if let Some(t) = token {
            r = r.bearer_auth(t);
        }
        let r = r.send().await.unwrap();
        let s = StatusCode::from_u16(r.status().as_u16()).unwrap();
        (s, r.json().await.unwrap_or(Value::Null))
    }

    async fn post(&self, path: &str, body: Value, origin: Option<&str>) -> (StatusCode, Value) {
        let mut r = self
            .http
            .post(format!("{}{path}", self.url))
            .bearer_auth(OWNER)
            .json(&body);
        if let Some(o) = origin {
            r = r.header("origin", o);
        }
        let r = r.send().await.unwrap();
        let s = StatusCode::from_u16(r.status().as_u16()).unwrap();
        (s, r.json().await.unwrap_or(Value::Null))
    }

    /// The stored TikTok graduate (with its mint's stored answer), the
    /// page-back's anchor.
    async fn anchor(&self) {
        self.graduate(
            TIKTOK_POOL,
            TIKTOK_MINT,
            ANCHOR_SIG,
            at(ANCHOR_AT),
            Some("graduation-mint.json"),
        )
        .await;
        sqlx::query(
            "INSERT INTO community_coin_creators (mint, creator, pool, source, at)
             VALUES ($1, 'HqRxdbCreatorOfTheTikTokCoin1111111111111', $2, 'graduation', $3)",
        )
        .bind(TIKTOK_MINT)
        .bind(TIKTOK_POOL)
        .bind(at(ANCHOR_AT))
        .execute(self.pg())
        .await
        .unwrap();
    }

    async fn graduate(
        &self,
        pool: &str,
        mint: &str,
        sig: &str,
        when: DateTime<Utc>,
        mint_answer: Option<&str>,
    ) {
        let ev = match mint_answer {
            Some(f) => Some(
                self.svc
                    .store
                    .evidence
                    .put(NewEvidence {
                        source: "solana_rpc",
                        endpoint: "getAccountInfo",
                        params: json!({"params": [mint]}),
                        status: 200,
                        fetched_at: when,
                        latency_ms: None,
                        items: 1,
                        bytes: &std::fs::read(fixture_path(f)).unwrap(),
                    })
                    .await
                    .unwrap()
                    .to_vec(),
            ),
            None => None,
        };
        sqlx::query(
            "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, symbol, name, decimals,
                base_raw, quote_raw, base_vault, quote_vault, lp_mint, mint_facts, mint_evidence)
             VALUES ($1, $2, $3, 1, $4, 'TikTok US', 'TikTok | Official Team', 6, 206900000000000, 85108295252,
                     $5, $6, $7, '{\"token_program\": \"TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb\"}', $8)",
        )
        .bind(pool)
        .bind(mint)
        .bind(sig)
        .bind(when)
        .bind(format!("bv-{pool}"))
        .bind(format!("qv-{pool}"))
        .bind(format!("lp-{pool}"))
        .bind(ev)
        .execute(self.pg())
        .await
        .unwrap();
    }

    /// The migration account's signatures as the RPC lists them: the
    /// anchor, then the recorded page; and the recorded transactions, mints
    /// and vaults.
    fn script_chain(&self) {
        let mut sigs = vec![json!({"signature": ANCHOR_SIG, "blockTime": ANCHOR_AT,
                                   "slot": 483052001, "err": null})];
        sigs.extend(
            recorded("migration-sigs.json")
                .as_array()
                .unwrap()
                .iter()
                .cloned(),
        );
        self.script.answer(
            "getSignaturesForAddress",
            mb_service::community::live::MIGRATION_ACCOUNT,
            Value::Array(sigs),
        );
        for (sig, f) in [
            (SIG_3QA7, "migration-tx-3qa7v5xi.json"),
            (SIG_5V3T, "migration-tx-5V3tJG1n.json"),
            (SIG_66TC, "migration-tx-66tcBczn.json"),
            (SIG_3SHJ, "migration-tx-3sHjAypa.json"),
            (SIG_SZNC, "migration-tx-sZNCU5Ju.json"),
        ] {
            self.script.answer("getTransaction", sig, recorded(f));
        }
        self.script.answer(
            "getMultipleAccounts",
            &json!([NULLA_MINT, RICK_MINT, REST_MINT]).to_string(),
            recorded("mints.json"),
        );
        self.script.answer(
            "getMultipleAccounts",
            &json!([NULLA_VAULT, RICK_VAULT, REST_VAULT]).to_string(),
            recorded("vaults-now.json"),
        );
    }

    /// Starts a look-back over a day, its window narrowed to the recorded
    /// transactions (the page's older signatures' weren't recorded).
    async fn start(&self) -> bstore::Run {
        let r = backfill::start_run(&self.svc, &self.c, 1, "owner")
            .await
            .unwrap()
            .unwrap();
        sqlx::query("UPDATE community_backfill_runs SET window_from = $1 WHERE id = $2")
            .bind(at(SIG_2L7F_AT + 10))
            .bind(r.id)
            .execute(self.pg())
            .await
            .unwrap();
        bstore::latest_run(self.pg()).await.unwrap().unwrap()
    }

    async fn culture_off(&self) {
        self.set(
            "community.culture.caps",
            json!({"wikipedia": 0, "gdelt": 0}),
        )
        .await;
    }

    async fn credits(&self) -> i64 {
        mb_store::community::chain_spent(self.pg(), self.c.now().date_naive())
            .await
            .unwrap()
    }

    async fn allowance_used(&self) -> i64 {
        nstore::outside_count(self.pg(), self.c.now().date_naive(), chain::CHAIN_KIND)
            .await
            .unwrap()
    }
}

fn answer(v: Value) -> Reply {
    Reply::text(&v.to_string())
}

fn reading(about: &str, big: &str, culture: &str, software: bool) -> Value {
    json!({"about": about, "big": big, "culture": culture, "culture_is_new": true,
           "culture_parent": big, "culture_description": "A thing people make coins about.",
           "claims_software": software, "confidence": "medium"})
}

/// The four readings, newest coin first: the stored TikTok graduate, then
/// NULLA, RICKHOLE and REST as found on chain.
fn push_readings(w: &World) {
    w.ai.push(answer(reading(
        "TikTok's US team, as a coin about the short-video app.",
        "internet",
        "TikTok",
        false,
    )));
    w.ai.push(answer(reading(
        "A cat called Nulla dressed as an ape.",
        "animals",
        "Nulla Cat",
        false,
    )));
    w.ai.push(answer(reading(
        "Rick's black hole, a joke about a cartoon.",
        "internet",
        "Rick Hole",
        true,
    )));
    w.ai.push(answer(reading(
        "Rest, a coin about taking a break.",
        "internet",
        "Nulla Cat",
        false,
    )));
}

#[tokio::test]
async fn the_migration_keeps_the_views_and_adds_the_lookback() {
    let Some((w, _)) = world().await else { return };
    // The 9017 view is kept under a new name; narrative_coins and the views
    // built on it now include the look-back's coins.
    for v in [
        "narrative_coins_watched",
        "narrative_coins",
        "narrative_stats",
        "substance_coins",
    ] {
        assert_eq!(
            w.count(&format!(
                "SELECT count(*) FROM pg_views WHERE viewname = '{v}'"
            ))
            .await,
            1,
            "{v}"
        );
    }
    for v in ["narrative_stats", "substance_coins"] {
        let def: String = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT pg_get_viewdef('{v}'::regclass, true)"
        )))
        .fetch_one(w.pg())
        .await
        .unwrap();
        assert!(
            def.contains("narrative_coins ") || def.contains("narrative_coins\n"),
            "{def}"
        );
        assert!(!def.contains("narrative_coins_watched"), "{v}: {def}");
    }
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT key, updated_by FROM settings WHERE key LIKE 'community.narratives.backfill_%' ORDER BY key",
    )
    .fetch_all(w.pg())
    .await
    .unwrap();
    assert_eq!(rows.len(), 5);
    assert!(rows.iter().all(|r| r.1 == "migration 9022"));
    assert_eq!(
        backfill::BCfg::load(&w.svc).await.unwrap(),
        backfill::BCfg::from_settings(&mb_service::settings::Settings::defaults())
    );
    // Nothing runs until the owner starts it.
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert!(!s.ran);
    assert!(w.script.calls("getSignaturesForAddress").is_empty());
}

#[tokio::test]
async fn the_chain_is_paged_back_from_real_migrations_and_read_apart() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    push_readings(&w);
    let run = w.start().await;
    assert_eq!(run.anchor_sig.as_deref(), Some(ANCHOR_SIG));
    assert_eq!(run.anchor_at, at(ANCHOR_AT));

    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert!(s.ran);
    assert_eq!(
        (s.graduates, s.mints, s.later, s.read),
        (3, 3, 3, 4),
        "{s:?}"
    );

    // The page-back started just before the anchor and stopped at the
    // window's start; the successful signatures' transactions were read,
    // the two `migrate` calls that made no pool passed over.
    let pages = w.script.calls("getSignaturesForAddress");
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0][1]["before"], ANCHOR_SIG);
    assert_eq!(pages[0][1]["limit"], 1000);
    assert_eq!(w.script.calls("getTransaction").len(), 5);
    let run = bstore::latest_run(w.pg()).await.unwrap().unwrap();
    assert!(run.chain_done);
    assert_eq!(run.chain_cursor.as_deref(), Some(SIG_SZNC));
    assert_eq!(
        (run.signatures, run.transactions, run.unreadable),
        (5, 5, 0)
    );

    // The three graduates, as PumpSwap's event says, apart from the
    // stored graduations.
    let g = bstore::graduate(w.pg(), NULLA_MINT).await.unwrap().unwrap();
    assert_eq!(g.pool, NULLA_POOL);
    assert_eq!(g.signature, SIG_5V3T);
    assert_eq!(g.graduated_at, at(1_797_607_215));
    assert_eq!(
        g.creator.as_deref(),
        Some("EndoVd5G4c4Xdbwdo9YNCbBURYcFnrjyLim6xBpVK3wV")
    );
    assert!((g.start_sol - 0.795203539).abs() < 1e-9);
    assert_eq!(
        g.quote_vault, NULLA_VAULT,
        "the vault derived is the one the transaction made"
    );
    // Names from one batch read of the mints (Token-2022's metadata).
    assert_eq!(g.symbol.as_deref(), Some("NULLA"));
    assert_eq!(g.name.as_deref(), Some("Nobumith Nulla Cat Wrappedape"));
    // The pools as read on the day: all three dying.
    assert_eq!(g.now_state.as_deref(), Some("dying"));
    assert!((g.now_sol.unwrap() - 0.110282772).abs() < 1e-9);
    for (mint, pool, sym) in [
        (RICK_MINT, RICK_POOL, "RICKHOLE"),
        (REST_MINT, REST_POOL, "REST"),
    ] {
        let g = bstore::graduate(w.pg(), mint).await.unwrap().unwrap();
        assert_eq!(g.pool, pool);
        assert_eq!(g.symbol.as_deref(), Some(sym));
        assert_eq!(g.now_state.as_deref(), Some("dying"));
    }
    assert_eq!(
        w.count("SELECT count(*) FROM community_graduations").await,
        1,
        "never a stored graduation"
    );
    // Evidence: each graduation's transaction, each mint's slice.
    type Hashes = (Option<Vec<u8>>, Option<Vec<u8>>, Option<Vec<u8>>);
    let ev: Vec<Hashes> = sqlx::query_as(
        "SELECT evidence, mint_evidence, now_evidence FROM community_backfill_graduates",
    )
    .fetch_all(w.pg())
    .await
    .unwrap();
    assert!(
        ev.iter()
            .all(|e| e.0.is_some() && e.1.is_some() && e.2.is_some())
    );
    let slice = w
        .svc
        .store
        .evidence
        .read(&<[u8; 32]>::try_from(ev[0].1.clone().unwrap()).unwrap())
        .await
        .unwrap();
    let slice: Value = serde_json::from_slice(&slice).unwrap();
    assert_eq!(slice["from"]["method"], "getMultipleAccounts");
    assert!(slice["result"]["value"]["data"]["parsed"]["info"]["extensions"].is_array());

    // Every chain read counted twice: the look-back's allowance and the
    // day's credits (1 page, 5 transactions, 1 batch of mints, 1 of vaults).
    assert_eq!(w.allowance_used().await, 8);
    assert_eq!(w.credits().await, 8);

    // The readings: the stored graduate first, then the found ones, newest
    // first, all in the look-back's lane.
    let calls: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT kind, ref FROM community_narrative_calls ORDER BY id")
            .fetch_all(w.pg())
            .await
            .unwrap();
    assert_eq!(
        calls,
        vec![
            ("backfill".to_string(), Some(TIKTOK_MINT.to_string())),
            ("backfill".to_string(), Some(NULLA_MINT.to_string())),
            ("backfill".to_string(), Some(RICK_MINT.to_string())),
            ("backfill".to_string(), Some(REST_MINT.to_string())),
        ]
    );
    // The reader's own day is untouched: its budget, its count, its fetches.
    assert_eq!(Lane::Live.spent(w.pg(), t0()).await.unwrap(), 0.0);
    assert_eq!(
        nstore::read_since(w.pg(), t0() - Span::days(1))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        nstore::outside_count(w.pg(), t0().date_naive(), "narratives.fetch")
            .await
            .unwrap(),
        0
    );
    assert!(
        nstore::outside_count(w.pg(), t0().date_naive(), backfill::FETCH_KIND)
            .await
            .unwrap()
            >= 2
    );
    // Its fetches are kept as evidence under its own kind too (metadata as
    // it came, pictures only as their size and hash).
    assert_eq!(
        w.count("SELECT count(*) FROM evidence WHERE source = 'fetch' AND params->>'kind' = 'narratives.fetch'")
            .await,
        0
    );
    assert!(
        w.count("SELECT count(*) FROM evidence WHERE source = 'fetch' AND params->>'kind' = 'narratives.backfill_fetch'")
            .await
            >= 2
    );
    assert!(
        bstore::spent_since(w.pg(), run.started_at).await.unwrap() > 0.0,
        "the look-back's own spend"
    );
    // The found coins' metadata link came from the mint's slice: no read.
    assert!(w.script.calls("getAccountInfo").is_empty());
    // What the model read: the same fence and schema as the reader's.
    let reqs = w.ai.requests();
    let text = reqs[1]["messages"][0]["content"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["text"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(text.contains("<coin-") && text.contains("NULLA"), "{text}");
    assert!(reqs[1].get("tools").is_none());

    // Readings stored with their sources and the look-back's marks.
    let n = nstore::coin(w.pg(), NULLA_MINT).await.unwrap().unwrap();
    assert_eq!((n.source.as_str(), n.state.as_str()), ("backfill", "done"));
    let n = nstore::coin(w.pg(), TIKTOK_MINT).await.unwrap().unwrap();
    assert_eq!(n.source, "graduation");
    let marks: Vec<(String, String)> =
        sqlx::query_as("SELECT mint, kind FROM community_backfill_reads ORDER BY kind, mint")
            .fetch_all(w.pg())
            .await
            .unwrap();
    assert_eq!(marks.len(), 4);
    assert_eq!(marks[3], (TIKTOK_MINT.to_string(), "stored".to_string()));

    // Participation from stored data only: creators as recorded, buyers
    // not counted, no funder read; the participation pass reads nothing.
    let p = nstore::participation(w.pg(), NULLA_MINT)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        p.creator.as_deref(),
        Some("EndoVd5G4c4Xdbwdo9YNCbBURYcFnrjyLim6xBpVK3wV")
    );
    assert_eq!(p.buyers_state, "skipped");
    assert!(p.funder_read);
    assert_eq!(
        p.note.as_deref(),
        Some(
            "buyers not counted: the brain wasn't watching when this coin graduated; it looked back on Dec 22"
        )
    );
    let p = nstore::participation(w.pg(), TIKTOK_MINT)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        p.creator.as_deref(),
        Some("HqRxdbCreatorOfTheTikTokCoin1111111111111")
    );
    assert!(p.note.unwrap().contains("looked back on Dec 22"));
    let before = w.credits().await;
    let cfg = mb_service::community::narratives::Cfg::load(&w.svc)
        .await
        .unwrap();
    let r = w.c.check.reader().unwrap().clone();
    mb_service::community::narratives::participation::pass(&w.svc, &w.c, &r, &cfg, t0())
        .await
        .unwrap();
    assert_eq!(w.credits().await, before, "no chain read for these coins");

    // Nothing is left: the next step finishes it.
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert!(s.finished, "{s:?}");
    let run = bstore::latest_run(w.pg()).await.unwrap().unwrap();
    assert_eq!(run.state, "done");
    assert!(!backfill::step(&w.svc, &w.c).await.unwrap().ran);
}

#[tokio::test]
async fn found_coins_never_reach_the_viral_numbers_base_rates_screens_or_the_record() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    push_readings(&w);
    w.start().await;
    backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(
        w.count("SELECT count(*) FROM community_backfill_graduates")
            .await,
        3
    );
    // Only the stored graduate in what the viral numbers, base rates and
    // Ask's query read; no screen, candidate, verdict or creator record.
    let grads = mb_store::community_viral::graduates_between(
        w.pg(),
        t0() - Span::days(30),
        t0(),
        &[],
        1000,
    )
    .await
    .unwrap();
    assert_eq!(grads.len(), 1);
    assert_eq!(grads[0].mint, TIKTOK_MINT);
    for m in [NULLA_MINT, RICK_MINT, REST_MINT] {
        assert!(
            mb_store::community_viral::graduate_of_mint(w.pg(), m)
                .await
                .unwrap()
                .is_none()
        );
    }
    assert_eq!(w.count("SELECT count(*) FROM ask_graduations").await, 1);
    for t in [
        "screens",
        "community_looks",
        "community_fast_verdicts",
        "candidates",
    ] {
        assert_eq!(
            w.count(&format!("SELECT count(*) FROM {t}")).await,
            0,
            "{t}"
        );
    }
    assert_eq!(
        w.count(
            "SELECT count(*) FROM community_coin_creators WHERE mint IN
               ('2qg94fN8dLVsvp5n1cQxHycL6oPx7iYrG7qL23bD2rpe', 'EhXBzy2KZLqqM3AshWo5hi7DGcrQcvxnnjQR2q8Jpump',
                '5gkh4aMjtLXd7Zpyk41Ccs8cTr2JVQxmAKuL4ssEgC4J')"
        )
        .await,
        0
    );
    // The public record and the base rates don't know them.
    let (s, rec) = w.get("/api/community/record", None).await;
    assert_eq!(s, StatusCode::OK);
    let text = rec.to_string();
    for m in [NULLA_MINT, RICK_MINT, REST_MINT, NULLA_POOL] {
        assert!(!text.contains(m), "{m} in the record");
    }
    let (s, b) = w
        .get(
            &format!("/api/community/facts/base-rates/{NULLA_POOL}"),
            None,
        )
        .await;
    // Base rates are for graduates the brain recorded: none for this one.
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b["found"], false, "{b}");
}

#[tokio::test]
async fn the_narrative_views_and_stats_include_found_coins_marked_read_later() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    push_readings(&w);
    w.start().await;
    backfill::step(&w.svc, &w.c).await.unwrap();
    let (slug, status): (String, String) =
        sqlx::query_as("SELECT slug, status FROM community_tags WHERE label = 'Nulla Cat'")
            .fetch_one(w.pg())
            .await
            .unwrap();
    // The look-back's new tag went through the reader's checks and waits
    // for review like any the model makes (TM-68): hidden from the public.
    assert_eq!(status, "pending");
    let (s, _) = w
        .get(&format!("/api/community/narratives/tags/{slug}"), None)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Coins read later have no counted buyers, so they never show it by
    // themselves; the owner accepts it (which also clears the public
    // pages' kept answers).
    assert!(
        nstore::show_carried(w.pg(), 1)
            .await
            .unwrap()
            .iter()
            .all(|(s, _)| *s != slug)
    );
    let (s, _) = w
        .post(
            &format!("/api/community/owner/tags/{slug}/accept"),
            json!({}),
            Some(ORIGIN),
        )
        .await;
    assert_eq!(s, StatusCode::OK);

    // The stats: the found coins counted as graduations by their people
    // (creators), with no survival at 1 hour, 24 hours or 7 days.
    let st = nstore::stats_days(
        w.pg(),
        &slug,
        t0().date_naive() - Span::days(10),
        t0().date_naive(),
    )
    .await
    .unwrap();
    assert_eq!(st.len(), 1);
    let d = &st[0];
    assert_eq!((d.coins, d.graduations, d.creators), (2, 2, 2));
    assert_eq!(d.coins_read, 0, "buyers not counted");
    assert_eq!(d.alive_1h + d.dying_1h + d.dead_1h, 0);
    assert_eq!(d.alive_24h + d.dying_24h + d.dead_24h, 0);

    // A found coin's narrative says it was read later and how its
    // survival was read.
    let (s, v) = w
        .get(
            &format!("/api/community/narratives/coins/{NULLA_MINT}"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["source"], "backfill");
    let lb = &v["looked_back"];
    assert_eq!(lb["kind"], "chain");
    assert_eq!(lb["on"], "2026-12-22");
    assert_eq!(lb["graduated_on"], "2026-12-18");
    assert_eq!(lb["later"]["state"], "dying");
    assert_eq!(
        lb["words"],
        "Read later: the brain wasn't watching when this coin graduated (Dec 18); it looked back on Dec 22 and found it on chain. Its survival is its pool as read on Dec 22: dying (0.11 of 0.80 SOL), not at 1 hour, 24 hours or 7 days."
    );
    assert_eq!(v["buyers"]["state"], "skipped");
    // The stored one: read later, its numbers from the time.
    let (_, v) = w
        .get(
            &format!("/api/community/narratives/coins/{TIKTOK_MINT}"),
            None,
        )
        .await;
    assert_eq!(v["looked_back"]["kind"], "stored");
    assert!(
        v["looked_back"]["words"]
            .as_str()
            .unwrap()
            .contains("recorded at the time")
    );

    // The tag's page: its coins (names only the look-back has, through the
    // name filter), each marked; the windows say how many were read later.
    let (s, v) = w
        .get(&format!("/api/community/narratives/tags/{slug}"), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    let coins = v["coins"].as_array().unwrap();
    assert_eq!(coins.len(), 2);
    let nulla = coins.iter().find(|c| c["mint"] == NULLA_MINT).unwrap();
    assert_eq!(nulla["symbol"], "NULLA");
    assert_eq!(nulla["graduated"], true);
    assert!(nulla["at_1h"].is_null() && nulla["at_24h"].is_null());
    assert_eq!(nulla["looked_back"]["later"]["state"], "dying");
    let wk = &v["week"];
    assert_eq!(wk["coins"], 2);
    assert_eq!(wk["survival"]["1h"]["known"], 0);
    assert_eq!(wk["looked_back"]["coins"], 2);
    assert_eq!(wk["looked_back"]["found_on_chain"], 2);
    assert_eq!(wk["looked_back"]["later"]["dying"], 2);
    assert!(
        wk["looked_back"]["words"]
            .as_str()
            .unwrap()
            .starts_with("2 of these coins were read later (looked back on Dec 22).")
    );
    assert_eq!(v["pump_week"]["looked_back"]["coins"], 4);
    assert_eq!(v["pump_week"]["looked_back"]["found_on_chain"], 3);

    // The ranking: the narrative and Pump overall carry the same marks.
    let (_, r) = w.get("/api/community/narratives?days=7", None).await;
    assert_eq!(r["pump"]["graduations"], 4);
    assert_eq!(r["pump"]["looked_back"]["coins"], 4);
    let n = r["narratives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["tag"]["slug"] == slug.as_str())
        .unwrap();
    assert_eq!(n["looked_back"]["found_on_chain"], 2);

    // Ask says it too: the coin, the narrative's newest coins and its week.
    let o = lookup(&w, "coin_narrative", json!({"coin": NULLA_POOL}))
        .await
        .unwrap();
    assert!(
        o.body["read_later"]
            .as_str()
            .unwrap()
            .contains("its pool as read on Dec 22: dying"),
        "{}",
        o.body
    );
    let o = lookup(&w, "narrative", json!({"tag": slug})).await.unwrap();
    let newest = o.body["newest_coins"].as_array().unwrap();
    assert!(
        newest
            .iter()
            .all(|c| c["read_later"].as_str().unwrap().starts_with("Read later")),
        "{}",
        o.body
    );
    assert!(
        o.body["this_week"]["read_later"]
            .as_str()
            .unwrap()
            .contains("not counted at 1 hour, 24 hours or 7 days")
    );
    let o = lookup(&w, "narratives_now", json!({})).await.unwrap();
    assert!(
        o.body["pump_overall"]["read_later"]
            .as_str()
            .unwrap()
            .starts_with("4 of these coins were read later")
    );

    // A coin read live carries no mark.
    let live = Pubkey::new([7; 32]).to_string();
    store_live_coin(&w, &live).await;
    let (s, v) = w
        .get(&format!("/api/community/narratives/coins/{live}"), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert!(v.get("looked_back").is_none(), "{v}");
}

/// Runs one Ask lookup as an ask would.
async fn lookup(w: &World, name: &str, input: Value) -> Result<tools::Out, tools::Miss> {
    let settings = AskSettings::from_settings(&mb_service::settings::load(w.pg()).await.unwrap());
    let ours: HashSet<String> =
        mb_service::community::kept_out_pools_for(w.pg(), Some(&w.c.cfg.mint))
            .await
            .unwrap();
    let mut cx = tools::Ctx {
        svc: &w.svc,
        c: &w.c,
        ip: "127.0.0.1",
        now: w.c.now(),
        ours,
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

async fn store_live_coin(w: &World, mint: &str) {
    nstore::put_coin(
        w.pg(),
        &CoinNarrative {
            mint: mint.into(),
            pool: Some("LivePool".into()),
            source: "graduation".into(),
            started_at: t0() - Span::hours(1),
            state: "done".into(),
            about: Some("A coin.".into()),
            shown: true,
            at: t0(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn chain_reads_stop_at_the_allowance_and_the_ceiling_and_resume_next_day_and_after_a_restart()
{
    let Some((w, a)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    w.set("community.narratives.backfill_per_day", json!(0))
        .await;
    // Three credits a day: a page and two transactions.
    w.set("community.narratives.backfill_chain_per_day", json!(3))
        .await;
    w.start().await;
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.graduates, 1, "{s:?}");
    assert_eq!(w.allowance_used().await, 3);
    assert_eq!(w.credits().await, 3);
    assert_eq!(w.script.calls("getTransaction").len(), 2);
    let run = bstore::latest_run(w.pg()).await.unwrap().unwrap();
    assert_eq!(run.chain_cursor.as_deref(), Some(SIG_5V3T));
    assert!(!run.chain_done);
    assert!(
        run.note
            .as_deref()
            .unwrap()
            .contains("today's chain allowance is used"),
        "{:?}",
        run.note
    );
    // Nothing more today.
    backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(w.script.calls("getSignaturesForAddress").len(), 1);

    // The next UTC day, after a restart (nothing kept in memory): on from
    // where it was, nothing read twice.
    w.c.set_now(Some(t0() + Span::days(1)));
    let c2 = restarted(&w, a);
    backfill::step(&w.svc, &c2).await.unwrap();
    let pages = w.script.calls("getSignaturesForAddress");
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[1][1]["before"], SIG_5V3T);
    // (Read a few at once, so in any order.)
    let mut txs: Vec<String> = w
        .script
        .calls("getTransaction")
        .iter()
        .map(|p| p[0].as_str().unwrap().to_string())
        .collect();
    txs.sort();
    let mut want = vec![SIG_3QA7, SIG_5V3T, SIG_66TC, SIG_3SHJ];
    want.sort();
    assert_eq!(txs, want);

    // Half of the day's credits used by the chain watch: the look-back
    // reads nothing, whatever its allowance.
    c2.set_now(Some(t0() + Span::days(2)));
    w.set("community.narratives.backfill_chain_per_day", json!(5000))
        .await;
    sqlx::query("INSERT INTO community_chain_days (day, credits) VALUES ($1, 50000)")
        .bind((t0() + Span::days(2)).date_naive())
        .execute(w.pg())
        .await
        .unwrap();
    backfill::step(&w.svc, &c2).await.unwrap();
    assert_eq!(w.script.calls("getSignaturesForAddress").len(), 2);
    let run = bstore::latest_run(w.pg()).await.unwrap().unwrap();
    assert!(
        run.note
            .as_deref()
            .unwrap()
            .contains("half of today's Solana credits"),
        "{:?}",
        run.note
    );
    // The day after: it goes on to the window's start.
    c2.set_now(Some(t0() + Span::days(3)));
    backfill::step(&w.svc, &c2).await.unwrap();
    let run = bstore::latest_run(w.pg()).await.unwrap().unwrap();
    assert!(run.chain_done);
    assert_eq!(w.script.calls("getTransaction").len(), 5);
    assert_eq!(
        w.count("SELECT count(*) FROM community_backfill_graduates")
            .await,
        3
    );
}

/// Migrations sent as version-1 transactions (SIMD-0385) are read like
/// the rest: two of the recorded ones relabelled as version 1, which the
/// scripted reader refuses, as a node does, to a request asking for less.
#[tokio::test]
async fn version_1_migrations_are_read_like_the_rest() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    for (sig, f) in [
        (SIG_5V3T, "migration-tx-5V3tJG1n.json"),
        (SIG_66TC, "migration-tx-66tcBczn.json"),
    ] {
        let v1 = mb_fakes::fixtures::as_version_1(&recorded(f));
        w.script.answer("getTransaction", sig, v1);
    }
    w.culture_off().await;
    push_readings(&w);
    w.start().await;
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(
        (s.graduates, s.mints, s.later, s.read),
        (3, 3, 3, 4),
        "{s:?}"
    );
    let run = bstore::latest_run(w.pg()).await.unwrap().unwrap();
    assert_eq!(
        (run.signatures, run.transactions, run.unreadable),
        (5, 5, 0)
    );
    let g = bstore::graduate(w.pg(), NULLA_MINT).await.unwrap().unwrap();
    assert_eq!(
        (g.pool.as_str(), g.signature.as_str()),
        (NULLA_POOL, SIG_5V3T)
    );
    for p in w.script.calls("getTransaction") {
        assert_eq!(
            p[1]["maxSupportedTransactionVersion"],
            mb_types::MAX_TX_VERSION
        );
    }
}

#[tokio::test]
async fn an_unreadable_transaction_is_tried_again_then_passed() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    w.set("community.narratives.backfill_per_day", json!(0))
        .await;
    // 66tc's transaction isn't there (yet).
    w.script.answer("getTransaction", SIG_66TC, Value::Null);
    w.start().await;
    for i in 0..2 {
        backfill::step(&w.svc, &w.c).await.unwrap();
        let run = bstore::latest_run(w.pg()).await.unwrap().unwrap();
        assert_eq!(run.chain_cursor.as_deref(), Some(SIG_5V3T), "try {i}");
        assert!(!run.chain_done);
    }
    backfill::step(&w.svc, &w.c).await.unwrap();
    let run = bstore::latest_run(w.pg()).await.unwrap().unwrap();
    assert!(run.chain_done);
    assert_eq!(run.unreadable, 1);
    assert_eq!(
        w.count("SELECT count(*) FROM community_backfill_graduates")
            .await,
        2
    );
}

#[tokio::test]
async fn readings_wait_for_the_reader_the_budget_the_day_and_the_chat() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    // The reader has a coin of its own (in its window): it comes first.
    w.graduate(
        &Pubkey::new([8; 32]).to_string(),
        &Pubkey::new([9; 32]).to_string(),
        "sig-live",
        t0() - Span::hours(1),
        None,
    )
    .await;
    let run = w.start().await;
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 0);
    assert!(
        s.waiting
            .iter()
            .any(|x| x.contains("the reader has new coins")),
        "{s:?}"
    );
    assert_eq!(w.ai.calls(), 0);
    // The reader off for the day: the look-back reads, 2 a day.
    w.set("community.narratives.per_day", json!(0)).await;
    w.set("community.narratives.backfill_per_day", json!(2))
        .await;
    push_readings(&w);
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 2, "{s:?}");
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 0);
    assert!(
        s.waiting
            .iter()
            .any(|x| x.contains("today's look-back readings are done"))
    );
    // The chat's day half spent: it waits, whatever its own room.
    w.set("community.narratives.backfill_per_day", json!(600))
        .await;
    w.set("chat.daily_usd", json!(1.0)).await;
    let conv = mb_store::chat::create(w.pg(), "x", "read", "m")
        .await
        .unwrap();
    let call = mb_store::chat::call_start(w.pg(), conv, "m").await.unwrap();
    sqlx::query("UPDATE chat_calls SET cost_usd = 0.6 WHERE id = $1")
        .bind(call)
        .execute(w.pg())
        .await
        .unwrap();
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 0);
    assert!(
        s.waiting.iter().any(|x| x.contains("chat's model budget")),
        "{s:?}"
    );
    sqlx::query("UPDATE chat_calls SET cost_usd = 0 WHERE id = $1")
        .bind(call)
        .execute(w.pg())
        .await
        .unwrap();
    // The budget: what's left can't pay for a coin.
    let spent = bstore::spent_since(w.pg(), run.started_at).await.unwrap();
    let per_coin = backfill::per_coin(&w.svc, t0()).await.unwrap();
    w.set(
        "community.narratives.backfill_usd",
        json!(spent + per_coin / 2.0),
    )
    .await;
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 0);
    assert!(
        s.waiting.iter().any(|x| x.contains("model budget is used")),
        "{s:?}"
    );
    // With the budget used, the run finishes once nothing else is left.
    assert!(s.finished, "{s:?}");
    assert_eq!(w.ai.calls(), 2);
}

#[tokio::test]
async fn a_coin_the_model_has_no_room_for_waits_before_it_is_fetched_again() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    // The chat's day is too small for one call (the look-back's own share
    // check passes: nothing spent yet).
    w.set("chat.daily_usd", json!(0.0005)).await;
    push_readings(&w);
    w.start().await;
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 0);
    assert!(
        s.waiting
            .iter()
            .any(|x| x.contains("tries again at 12:30 UTC")),
        "{s:?}"
    );
    assert_eq!(w.ai.calls(), 0);
    let fetched = |w: &World| {
        w.hits
            .lock()
            .unwrap()
            .iter()
            .filter(|h| h.0 == "gateway.pinata.cloud")
            .count()
    };
    // Room for the reading is held before anything is fetched (TM-50).
    let before = fetched(&w);
    assert_eq!(before, 0, "nothing fetched without room for the reading");
    // Within the wait: nothing fetched again.
    w.c.set_now(Some(t0() + Span::minutes(10)));
    backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(fetched(&w), before);
    // After it, with room: read.
    w.set("chat.daily_usd", json!(5.0)).await;
    w.c.set_now(Some(t0() + Span::minutes(31)));
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 4, "{s:?}");
}

#[tokio::test]
async fn a_step_reads_as_many_coins_as_the_per_step_setting_allows() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    // One a step: the owner's setting, inside the day's readings.
    w.set("community.narratives.backfill_per_step", json!(1))
        .await;
    push_readings(&w);
    w.start().await;
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 1, "{s:?}");
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 1, "{s:?}");
    assert_eq!(w.ai.calls(), 2);
    let st = backfill::status(&w.svc, &w.c).await.unwrap();
    assert_eq!(st["reading"]["per_step"], json!(1));
    assert_eq!(st["reading"]["per_hour_at_most"], json!(120));
    // A ceiling from the settings: never past the day's readings.
    w.set("community.narratives.backfill_per_step", json!(30))
        .await;
    let st = backfill::status(&w.svc, &w.c).await.unwrap();
    assert_eq!(st["reading"]["per_hour_at_most"], json!(1500));
    // Raised: the rest in one step, still inside the day's readings (3 a day).
    w.set("community.narratives.backfill_per_step", json!(100))
        .await;
    w.set("community.narratives.backfill_per_day", json!(3))
        .await;
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 1, "the day's cap holds: {s:?}");
    w.set("community.narratives.backfill_per_day", json!(1500))
        .await;
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 1, "{s:?}");
    assert_eq!(w.ai.calls(), 4);
    // Out of range is refused before it is stored.
    assert!(
        mb_service::settings::validate("community.narratives.backfill_per_step", &json!(101))
            .is_err()
    );
}

/// The reader and the chat's day are asked before every coin of a step, not
/// once a step (review F5): a step of many coins stops as soon as the
/// chat's day reaches half, here after its own first reading.
#[tokio::test]
async fn a_step_stops_when_the_chats_day_reaches_half_between_coins() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    w.set("community.narratives.backfill_per_step", json!(100))
        .await;
    // The chat's day a hair under half (and room under its hard cap for
    // every reading): the step starts, and its first reading tips it over.
    w.set("chat.daily_usd", json!(10.0)).await;
    w.set("community.chat_reserve_usd", json!(0.0)).await;
    let conv = mb_store::chat::create(w.pg(), "x", "read", "m")
        .await
        .unwrap();
    let call = mb_store::chat::call_start(w.pg(), conv, "m").await.unwrap();
    sqlx::query("UPDATE chat_calls SET cost_usd = 4.999999 WHERE id = $1")
        .bind(call)
        .execute(w.pg())
        .await
        .unwrap();
    push_readings(&w);
    w.start().await;
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 1, "{s:?}");
    assert_eq!(w.ai.calls(), 1);
    assert!(s.waiting.iter().any(|x| x == read::CHAT_HALF), "{s:?}");
    assert!(!s.finished, "{s:?}");
    // The next step asks again before its first coin: nothing read.
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 0, "{s:?}");
    assert_eq!(w.ai.calls(), 1);
    // The day back under half: the rest in one step.
    sqlx::query("UPDATE chat_calls SET cost_usd = 0 WHERE id = $1")
        .bind(call)
        .execute(w.pg())
        .await
        .unwrap();
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 3, "{s:?}");
}

#[tokio::test]
async fn the_page_back_goes_only_as_far_back_as_the_budget_reads() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    w.set("community.narratives.backfill_per_day", json!(0))
        .await;
    // A budget that reads none: the stored graduate alone is past it.
    w.set("community.narratives.backfill_usd", json!(0.0)).await;
    w.start().await;
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert!(w.script.calls("getSignaturesForAddress").is_empty());
    assert!(
        s.waiting
            .iter()
            .any(|x| x.contains("as many graduates as the model budget can read")),
        "{s:?}"
    );
    assert!(s.finished);
}

#[tokio::test]
async fn the_plan_estimates_without_reading_or_writing() {
    let Some((w, _)) = world().await else { return };
    // 151 graduations evenly over one day, 5 to 4 days ago: 151 a day, all
    // older than the reader's window.
    for k in 0..=150 {
        let when = t0() - Span::days(5) + Span::seconds(86_400 * k / 150);
        sqlx::query(
            "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, base_raw, quote_raw,
                base_vault, quote_vault, lp_mint)
             VALUES ($1, $2, $3, $4, $5, 1, 85000000000, 'bv', 'qv', 'lp')",
        )
        .bind(format!("pool{k}"))
        .bind(format!("mint{k}"))
        .bind(format!("sig{k}"))
        .bind(k)
        .bind(when)
        .execute(w.pg())
        .await
        .unwrap();
    }
    let counts = |w: &World| {
        let pg = w.pg().clone();
        async move {
            let q = |s: &'static str| {
                let pg = pg.clone();
                async move {
                    sqlx::query_scalar::<_, i64>(s)
                        .fetch_one(&pg)
                        .await
                        .unwrap()
                }
            };
            (
                q("SELECT count(*) FROM community_backfill_runs").await,
                q("SELECT count(*) FROM community_backfill_graduates").await,
                q("SELECT count(*) FROM community_outside_reads").await,
                q("SELECT count(*) FROM community_chain_days").await,
                q("SELECT count(*) FROM community_narrative_calls").await,
            )
        }
    };
    let before = counts(&w).await;
    let (s, p) = w
        .get(
            "/api/community/owner/narratives/backfill/plan?days=14",
            Some(OWNER),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(counts(&w).await, before, "nothing written");
    assert!(w.script.calls("getSignaturesForAddress").is_empty());
    assert_eq!(w.ai.calls(), 0);
    assert_eq!(p["format"], "mb-backfill-plan/1");
    assert_eq!(p["writes"], false);
    assert_eq!(p["stored"]["to_read"], 151);
    let ch = &p["chain"];
    assert_eq!(ch["graduations_a_day"], 151.0);
    assert_eq!(ch["graduates_estimated"], 2114);
    assert_eq!(ch["transactions_a_graduation"], 2.25);
    // A coin at the reading model's price (5,000 tokens in, 200 out:
    // $0.0006): $8 reads them all, the chain paged back the whole 14 days.
    let m = &p["model"];
    assert_eq!(m["per_coin_usd"], 0.0006);
    assert_eq!(m["coins"], 151 + 2114);
    // ($8 less a reading's most, $0.00455, held before each.)
    assert_eq!(m["affordable_coins"], 13_326);
    assert_eq!(m["will_read"], 2265);
    assert_eq!(m["left_unread"], 0);
    assert_eq!(m["cost_usd"], 1.36);
    assert_eq!(m["days"], 2, "1,500 a day");
    assert_eq!(ch["graduates_to_find"], 2114);
    assert_eq!(ch["days_covered"], 14.0);
    // 2,114 × 2.25 = 4,757 transactions, a page each 200, 2 × 22 batches
    // of names and 22 of later reads.
    assert_eq!(ch["reads"]["transactions"], 4757);
    assert_eq!(ch["reads"]["signature_pages"], 24);
    assert_eq!(ch["reads"]["names"], 44);
    assert_eq!(ch["reads"]["later_reads"], 22);
    assert_eq!(ch["credits"], 4757 + 24 + 44 + 22);
    assert_eq!(ch["credits_a_day"], 5000);
    assert_eq!(ch["others_projected_today"], 0);
    assert_eq!(ch["days"], 1);
    assert_eq!(ch["stops_at_day_total"], 50_000);
    assert!(
        p["words"]
            .as_str()
            .unwrap()
            .starts_with("Looking back 14 days: about 2265 coins"),
        "{}",
        p["words"]
    );
    // A smaller budget: the newest first, the chain paged back only as far
    // as it reads (993 coins: the 151 stored, 842 found, 5.6 days).
    w.set("community.narratives.backfill_usd", json!(0.6)).await;
    let (_, p) = w
        .get(
            "/api/community/owner/narratives/backfill/plan?days=14",
            Some(OWNER),
        )
        .await;
    assert_eq!(p["model"]["will_read"], 993);
    assert_eq!(p["model"]["left_unread"], 1272);
    assert_eq!(p["chain"]["graduates_to_find"], 842);
    assert_eq!(p["chain"]["days_covered"], 5.6);
    assert_eq!(p["chain"]["credits"], 1895 + 10 + 18 + 9);
    assert_eq!(p["chain"]["whole_window"]["credits"], 4757 + 24 + 44 + 22);
    assert!(
        p["words"].as_str().unwrap().contains("1272 left unread"),
        "{}",
        p["words"]
    );
    // The other reads' pace counts: 45,000 credits by noon (90,000 projected
    // over the day, of the tests' 100,000) leave nothing spare.
    sqlx::query("INSERT INTO community_chain_days (day, credits) VALUES ($1, 45000)")
        .bind(t0().date_naive())
        .execute(w.pg())
        .await
        .unwrap();
    let (_, p) = w
        .get(
            "/api/community/owner/narratives/backfill/plan?days=14",
            Some(OWNER),
        )
        .await;
    assert_eq!(p["chain"]["others_projected_today"], 90_000);
    assert_eq!(p["chain"]["credits_a_day"], 0);
    // Wikipedia's lists: the window's days before the radar's own.
    assert!(p["culture"]["wikipedia_lists"].as_u64().unwrap() >= 14);
}

#[tokio::test]
async fn culture_history_reads_past_days_and_the_followed_tags_series() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script.answer(
        "getSignaturesForAddress",
        mb_service::community::live::MIGRATION_ACCOUNT,
        json!([]),
    );
    w.set("community.narratives.backfill_per_day", json!(0))
        .await;
    // Wikipedia's cap 4 a day: the look-back uses at most 2.
    w.set(
        "community.culture.caps",
        json!({"wikipedia": 4, "gdelt": 10}),
    )
    .await;
    // A trend the radar saw live (first seen yesterday): the look-back's
    // older list moves its signal back, never when it was first seen.
    let top = mb_service::community::culture::sources::wikipedia_top(&fixture(
        "culture/wikipedia-top.json",
    ))
    .1;
    let key = top[0].key.clone();
    sqlx::query(
        "INSERT INTO community_culture_trends (source, key, title, unit, first_seen, last_seen, signal_at)
         VALUES ('wikipedia', $1, 'x', 'views', $2, $2, $2)",
    )
    .bind(&key)
    .bind(t0() - Span::days(1))
    .execute(w.pg())
    .await
    .unwrap();
    w.start().await;
    // The window: 18 Dec 15:18 to the day before the radar's (20 Dec).
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.lists, 1, "{s:?}");
    let days = |w: &World| {
        let pg = w.pg().clone();
        async move {
            sqlx::query_scalar::<_, chrono::NaiveDate>(
                "SELECT data_day FROM community_culture_reads
                 WHERE source = 'wikipedia' AND what = 'list' AND ok ORDER BY data_day",
            )
            .fetch_all(&pg)
            .await
            .unwrap()
            .iter()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
        }
    };
    assert_eq!(days(&w).await, vec!["2026-12-18"]);
    let (first_seen, signal): (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
        "SELECT first_seen, signal_at FROM community_culture_trends WHERE source = 'wikipedia' AND key = $1",
    )
    .bind(&key)
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!(first_seen, t0() - Span::days(1));
    assert_eq!(signal, Utc.with_ymd_and_hms(2026, 12, 18, 0, 0, 0).unwrap());
    // A new trend: first seen now, its signal its day, a point at its day,
    // waiting for the radar's model to link it.
    let (fs, sig, state): (DateTime<Utc>, DateTime<Utc>, String) = sqlx::query_as(
        "SELECT first_seen, signal_at, link_state FROM community_culture_trends
         WHERE source = 'wikipedia' AND key = $1",
    )
    .bind(&top[1].key)
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!(
        (fs, sig),
        (t0(), Utc.with_ymd_and_hms(2026, 12, 18, 0, 0, 0).unwrap())
    );
    assert_eq!(state, "pending");
    assert_eq!(
        w.count("SELECT count(*) FROM community_culture_points WHERE at = '2026-12-18T00:00:00Z'")
            .await,
        top.len() as i64
    );
    // Half the day's cap: one more today, then it waits.
    for _ in 0..3 {
        backfill::step(&w.svc, &w.c).await.unwrap();
    }
    assert_eq!(days(&w).await, vec!["2026-12-18", "2026-12-19"]);
    let st = backfill::status(&w.svc, &w.c).await.unwrap();
    assert_eq!(st["culture"]["wikipedia_lists"]["left"], 1);
    assert!(
        st["run"]["waiting"]
            .as_str()
            .unwrap()
            .contains("Wikipedia's reads for today are half used"),
        "{st}"
    );
    // The next day: the rest (the radar's own day moved on one too).
    w.c.set_now(Some(t0() + Span::days(1)));
    for _ in 0..3 {
        backfill::step(&w.svc, &w.c).await.unwrap();
    }
    assert_eq!(
        days(&w).await,
        vec!["2026-12-18", "2026-12-19", "2026-12-20", "2026-12-21"]
    );
    assert_eq!(
        w.hits
            .lock()
            .unwrap()
            .iter()
            .filter(|h| h.0 == "wikimedia.org")
            .count(),
        4,
        "one read a day"
    );

    // The followed tags' series: a coin the look-back read with its tag.
    nstore::put_coin(
        w.pg(),
        &CoinNarrative {
            mint: TIKTOK_MINT.into(),
            pool: Some(TIKTOK_POOL.into()),
            source: "graduation".into(),
            started_at: at(ANCHOR_AT),
            state: "done".into(),
            about: Some("A coin.".into()),
            shown: true,
            at: t0(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    nstore::insert_tag(
        w.pg(),
        &nstore::NewTag {
            slug: "pope-leo-xiv",
            kind: "culture",
            label: "Pope Leo XIV",
            description: "The pope.",
            aliases: &[],
            parent: Some("people"),
            color: None,
            sort: 100,
            proposed_by: "model",
            // Shown already (the owner accepted it): the radar follows
            // only shown tags.
            status: "active",
        },
        "model",
    )
    .await
    .unwrap();
    nstore::set_links(w.pg(), "coin", TIKTOK_MINT, "people", Some("pope-leo-xiv"))
        .await
        .unwrap();
    w.set(
        "community.culture.caps",
        json!({"wikipedia": 100, "gdelt": 10}),
    )
    .await;
    for _ in 0..3 {
        backfill::step(&w.svc, &w.c).await.unwrap();
    }
    let series: Vec<(String, bool)> = sqlx::query_as(
        "SELECT source, ok FROM community_culture_reads WHERE what = 'series' AND ref = 'pope-leo-xiv' ORDER BY source",
    )
    .fetch_all(w.pg())
    .await
    .unwrap();
    assert_eq!(
        series,
        vec![("gdelt".to_string(), true), ("wikipedia".to_string(), true)],
        "one read each, once in the run"
    );
}

#[tokio::test]
async fn the_substance_check_covers_coins_read_later() {
    let Some((w, a)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    push_readings(&w);
    w.start().await;
    backfill::step(&w.svc, &w.c).await.unwrap();
    // Inside the check's own window (7 days; these are 4 days old) the check
    // covers them itself: nothing here, so no coin is checked twice.
    assert!(
        backfill::substance_due(&w.svc, &[], 3, 10, t0())
            .await
            .unwrap()
            .is_empty()
    );
    w.set("community.substance.window_days", json!(3)).await;
    let due = backfill::substance_due(&w.svc, &[], 3, 10, t0())
        .await
        .unwrap();
    assert_eq!(due.len(), 4);
    // The one that claims software first; a found coin counts as graduated
    // and carries its name.
    assert_eq!(due[0].mint, RICK_MINT);
    assert_eq!(due[0].claims_software, Some(true));
    assert!(due[0].graduated);
    assert_eq!(due[0].symbol.as_deref(), Some("RICKHOLE"));
    assert_eq!(due[0].pool.as_deref(), Some(RICK_POOL));
    // The substance pass picks them up (its window leaves them out): the
    // pure ones need no outside read (GitHub answers nothing here).
    w.c.substance.set_fetcher(Fetcher::for_tests(&[
        ("api.github.com", a),
        ("raw.githubusercontent.com", a),
    ]));
    mb_service::community::substance::check::pass(&w.svc, &w.c)
        .await
        .unwrap();
    let pure: Vec<String> = sqlx::query_scalar(
        "SELECT mint FROM community_coin_substance WHERE class = 'pure' ORDER BY mint",
    )
    .fetch_all(w.pg())
    .await
    .unwrap();
    assert!(pure.contains(&NULLA_MINT.to_string()), "{pure:?}");
    // Off: none.
    w.set("community.narratives.backfill_substance", json!(false))
        .await;
    assert!(
        backfill::substance_due(&w.svc, &[], 3, 10, t0())
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn the_owner_routes_are_the_owners_alone() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    const B: &str = "/api/community/owner/narratives/backfill";
    for path in [B.to_string(), format!("{B}/plan?days=14")] {
        let (s, _) = w.get(&path, None).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{path}");
        let (s, _) = w.get(&path, Some("wrong-token-0123456789")).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{path}");
    }
    for path in ["start", "stop"] {
        let r = w
            .http
            .post(format!("{}{B}/{path}", w.url))
            .json(&json!({"days": 14}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 403, "{path}");
    }
    // The owner, from another site: refused.
    let (s, _) = w
        .post(
            &format!("{B}/start"),
            json!({"days": 14}),
            Some("https://evil.example"),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // Not JSON: refused.
    let r = w
        .http
        .post(format!("{}{B}/start", w.url))
        .bearer_auth(OWNER)
        .body("days=14")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 415);
    let (s, _) = w.get(&format!("{B}/plan?days=0"), Some(OWNER)).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = w
        .post(&format!("{B}/start"), json!({"days": 61}), Some(ORIGIN))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let (s, v) = w.get(B, Some(OWNER)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(v["run"].is_null());
    assert_eq!(v["words"], "No look-back has been started.");
    let (s, v) = w
        .post(&format!("{B}/start"), json!({"days": 14}), Some(ORIGIN))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["run"]["state"], "running");
    assert_eq!(v["run"]["days"], 14);
    assert_eq!(
        v["run"]["window_from"],
        (at(ANCHOR_AT) - Span::days(14)).timestamp_millis()
    );
    let (s, _) = w
        .post(&format!("{B}/start"), json!({"days": 14}), None)
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "one at a time");
    let (s, v) = w.post(&format!("{B}/stop"), json!({}), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["run"]["state"], "stopped");
    assert!(!backfill::step(&w.svc, &w.c).await.unwrap().ran);
    let (s, _) = w.post(&format!("{B}/stop"), json!({}), None).await;
    assert_eq!(s, StatusCode::CONFLICT);
    // Start again: the same run resumes, extended to more days.
    let (s, v) = w
        .post(&format!("{B}/start"), json!({"days": 21}), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        w.count("SELECT count(*) FROM community_backfill_runs")
            .await,
        1
    );
    assert_eq!(v["run"]["days"], 21);
    assert_eq!(v["run"]["state"], "running");
}

#[tokio::test]
async fn the_lane_cfg_is_the_readers_with_its_own_counts() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    let run = w.start().await;
    let live = mb_service::community::narratives::Cfg::load(&w.svc)
        .await
        .unwrap();
    let b = backfill::BCfg::load(&w.svc).await.unwrap();
    let cfg = read::lane_cfg(&live, &b, &run);
    assert_eq!(
        cfg.lane,
        Lane::Backfill {
            since: run.started_at
        }
    );
    assert_eq!(cfg.lane.fetch_kind(), backfill::FETCH_KIND);
    assert_eq!(cfg.lane.call_kind(), "backfill");
}

/// A classic coin's reading makes one chain read (its Metaplex account).
/// The reader's counts against its buyer reads within the background
/// reader's share; the look-back's against its own chain allowance and
/// stops at its own ceiling (half the day's credits), which is stricter:
/// both limits hold, and the look-back never touches the reader's count.
#[tokio::test]
async fn a_lookback_readings_chain_read_stays_in_its_own_lane() {
    use mb_service::community::narratives::{Cfg, distill, participation};
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    let run = w.start().await;
    let live = Cfg::load(&w.svc).await.unwrap();
    let b = backfill::BCfg::load(&w.svc).await.unwrap();
    let lane = read::lane_cfg(&live, &b, &run);
    // A classic mint's stored answer holds no metadata link.
    let ev = w
        .svc
        .store
        .evidence
        .put(NewEvidence {
            source: "solana_rpc",
            endpoint: "getAccountInfo",
            params: json!({"params": ["classic"]}),
            status: 200,
            fetched_at: t0(),
            latency_ms: None,
            items: 1,
            bytes: br#"{"result":{"value":null}}"#,
        })
        .await
        .unwrap()
        .to_vec();
    let coin = |n: u8| {
        let mint = Pubkey::new([n; 32]).to_string();
        let md = mb_service::community::live::metadata_account(&mint).unwrap();
        w.script.answer("getAccountInfo", &md, Value::Null);
        nstore::ToRead {
            mint,
            pool: Pubkey::new([n + 1; 32]).to_string(),
            source: "graduation".into(),
            started_at: t0() - Span::days(5),
            symbol: Some("CLSC".into()),
            name: Some("Classic".into()),
            mint_evidence: Some(ev.clone()),
            token_program: Some(mb_service::community::live::TOKEN_PROGRAM.into()),
            image_url: None,
            attempts: 0,
        }
    };
    let (a, bc) = (coin(41), coin(51));
    let pg = w.pg().clone();
    let reads = |kind: &'static str| {
        let pg = pg.clone();
        async move {
            nstore::outside_count(&pg, t0().date_naive(), kind)
                .await
                .unwrap()
        }
    };
    // 55% of the day's credits used.
    sqlx::query("INSERT INTO community_chain_days (day, credits) VALUES ($1, 55000)")
        .bind(t0().date_naive())
        .execute(w.pg())
        .await
        .unwrap();
    // The reader reads (under the extras' 70%), on its buyer reads.
    w.ai.push(answer(reading(
        "A classic coin.",
        "internet",
        "Classic",
        false,
    )));
    let s = distill::read_coin(&w.svc, &w.c, &live, &a, t0())
        .await
        .unwrap();
    assert_eq!(s, distill::Step::Read);
    assert_eq!(w.script.calls("getAccountInfo").len(), 1);
    assert_eq!(reads(participation::READ_KIND).await, 1);
    // The look-back waits: past its ceiling. Nothing read or counted.
    let s = distill::read_coin(&w.svc, &w.c, &lane, &bc, t0())
        .await
        .unwrap();
    assert_eq!(s, distill::Step::Later);
    assert_eq!(w.script.calls("getAccountInfo").len(), 1);
    assert_eq!(reads(chain::CHAIN_KIND).await, 0);
    assert_eq!(w.hits.lock().unwrap().len(), 0, "nothing fetched");
    // Under it: one read, on the look-back's own allowance.
    sqlx::query("UPDATE community_chain_days SET credits = 1000 WHERE day = $1")
        .bind(t0().date_naive())
        .execute(w.pg())
        .await
        .unwrap();
    w.ai.push(answer(reading(
        "A classic coin.",
        "internet",
        "Classic",
        false,
    )));
    let s = distill::read_coin(&w.svc, &w.c, &lane, &bc, t0())
        .await
        .unwrap();
    assert_eq!(s, distill::Step::Read);
    assert_eq!(w.script.calls("getAccountInfo").len(), 2);
    assert_eq!(reads(chain::CHAIN_KIND).await, 1);
    assert_eq!(reads(participation::READ_KIND).await, 1, "the reader's own");
    // Its own allowance used up: none.
    w.set("community.narratives.backfill_chain_per_day", json!(1))
        .await;
    let b = backfill::BCfg::load(&w.svc).await.unwrap();
    let lane = read::lane_cfg(&live, &b, &run);
    let s = distill::read_coin(&w.svc, &w.c, &lane, &coin(61), t0())
        .await
        .unwrap();
    assert_eq!(s, distill::Step::Later);
    assert_eq!(w.script.calls("getAccountInfo").len(), 2);
}

/// Room for a look-back reading is held before anything is fetched (TM-50)
/// against the look-back's own spend and budget, as its call is: the
/// reader's day spend never stops it, and its own budget, too small for a
/// reading's most, stops it before any fetch.
#[tokio::test]
async fn the_lookbacks_room_is_held_on_its_own_budget() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    push_readings(&w);
    w.start().await;
    // The reader spent nearly the look-back's whole budget today (its own
    // budget is larger): the look-back still reads, on its own.
    w.set("community.narratives.daily_usd", json!(100.0)).await;
    nstore::add_call(w.pg(), "distill", None, None, 7.9999, t0())
        .await
        .unwrap();
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 4, "{s:?}");
}

#[tokio::test]
async fn a_lookback_without_room_for_a_readings_most_fetches_nothing() {
    use mb_service::community::narratives::model;
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    push_readings(&w);
    w.start().await;
    // Enough for a coin at its usual cost, not for the most one can cost.
    let worst = mb_service::community::spend::worst_usd_with(
        &model::price(),
        &Value::Null,
        model::TEXT_BYTES,
        model::MAX_TOKENS,
    );
    let per_coin = backfill::per_coin(&w.svc, t0()).await.unwrap();
    assert!(worst > per_coin);
    w.set(
        "community.narratives.backfill_usd",
        json!((per_coin + worst) / 2.0),
    )
    .await;
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 0, "{s:?}");
    // Reading can't go on: the budget is used (it never waits to try again
    // for room that can't come), and with nothing else left the run ends,
    // saying why.
    assert!(
        s.waiting.iter().any(|x| x.contains("model budget is used")),
        "{s:?}"
    );
    assert!(
        !s.waiting.iter().any(|x| x.contains("tries again at")),
        "{s:?}"
    );
    assert!(s.finished, "{s:?}");
    let run = bstore::latest_run(w.pg()).await.unwrap().unwrap();
    assert_eq!(run.state, "done");
    assert!(
        run.note.as_deref().unwrap_or("").contains("model budget"),
        "{:?}",
        run.note
    );
    assert_eq!(w.ai.calls(), 0);
    assert!(
        w.hits
            .lock()
            .unwrap()
            .iter()
            .all(|h| h.0 != "gateway.pinata.cloud"),
        "nothing fetched"
    );
    assert_eq!(
        w.count("SELECT count(*) FROM community_coin_narratives")
            .await,
        0
    );
}

/// The look-back at its model budget, with coins it can no longer read: it
/// says the budget is used, the culture part (the followed tags' series,
/// which wait for every coin the look-back will read) starts, and once that
/// is done the run ends, saying it stopped at its budget; status says so.
#[tokio::test]
async fn a_lookback_at_its_budget_reads_culture_then_ends_saying_why() {
    use mb_service::community::narratives::model;
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.set(
        "community.culture.caps",
        json!({"wikipedia": 100, "gdelt": 10}),
    )
    .await;
    // A followed tag: a coin read before (not one the look-back reads).
    let culture_coin = Pubkey::new([77; 32]).to_string();
    nstore::put_coin(
        w.pg(),
        &CoinNarrative {
            mint: culture_coin.clone(),
            pool: Some(Pubkey::new([78; 32]).to_string()),
            source: "graduation".into(),
            started_at: at(ANCHOR_AT) + Span::hours(5),
            state: "done".into(),
            about: Some("A coin.".into()),
            shown: true,
            at: t0(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    nstore::insert_tag(
        w.pg(),
        &nstore::NewTag {
            slug: "pope-leo-xiv",
            kind: "culture",
            label: "Pope Leo XIV",
            description: "The pope.",
            aliases: &[],
            parent: Some("people"),
            color: None,
            sort: 100,
            proposed_by: "model",
            status: "active",
        },
        "model",
    )
    .await
    .unwrap();
    nstore::set_links(
        w.pg(),
        "coin",
        &culture_coin,
        "people",
        Some("pope-leo-xiv"),
    )
    .await
    .unwrap();
    // Enough for a coin at its usual cost, not for the most one can cost.
    let worst = mb_service::community::spend::worst_usd_with(
        &model::price(),
        &Value::Null,
        model::TEXT_BYTES,
        model::MAX_TOKENS,
    );
    let per_coin = backfill::per_coin(&w.svc, t0()).await.unwrap();
    w.set(
        "community.narratives.backfill_usd",
        json!((per_coin + worst) / 2.0),
    )
    .await;
    w.start().await;
    let mut steps = vec![];
    for _ in 0..8 {
        let s = backfill::step(&w.svc, &w.c).await.unwrap();
        let done = s.finished;
        steps.push(s);
        if done {
            break;
        }
    }
    let s = &steps[0];
    assert_eq!(s.read, 0, "{s:?}");
    assert!(
        s.waiting.iter().any(|x| x.contains("model budget is used")),
        "{s:?}"
    );
    assert!(steps.last().unwrap().finished, "{steps:?}");
    let series: Vec<String> = sqlx::query_scalar(
        "SELECT source FROM community_culture_reads WHERE what = 'series' AND ref = 'pope-leo-xiv' ORDER BY source",
    )
    .fetch_all(w.pg())
    .await
    .unwrap();
    assert_eq!(series, vec!["gdelt", "wikipedia"], "{steps:?}");
    assert_eq!(w.ai.calls(), 0);
    let st = backfill::status(&w.svc, &w.c).await.unwrap();
    assert_eq!(st["run"]["state"], "done");
    assert!(
        st["run"]["waiting"]
            .as_str()
            .unwrap_or("")
            .contains("model budget"),
        "{st}"
    );
    assert!(
        st["words"].as_str().unwrap().contains("model budget"),
        "{st}"
    );
    // Raising the budget and starting again reads on.
    w.set("community.narratives.backfill_usd", json!(8.0)).await;
    let r = backfill::start_run(&w.svc, &w.c, 1, "owner")
        .await
        .unwrap()
        .unwrap();
    assert_eq!((r.state.as_str(), r.note), ("running", None));
}

/// A run whose budget runs out in the step that ends it (review F16): its
/// end says what it spent by then, not what it had spent before the step.
#[tokio::test]
async fn a_run_ending_at_its_budget_says_what_it_spent() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    w.set("community.narratives.backfill_usd", json!(1.0)).await;
    // The chain paged back first, reading off.
    w.set("community.narratives.backfill_per_day", json!(0))
        .await;
    let run = w.start().await;
    for _ in 0..10 {
        backfill::step(&w.svc, &w.c).await.unwrap();
        if bstore::latest_run(w.pg())
            .await
            .unwrap()
            .unwrap()
            .chain_done
        {
            break;
        }
    }
    assert!(
        bstore::latest_run(w.pg())
            .await
            .unwrap()
            .unwrap()
            .chain_done
    );
    assert_eq!(
        bstore::spent_since(w.pg(), run.started_at).await.unwrap(),
        0.0
    );
    // Reading on: the first reading costs more than the whole budget.
    w.set("community.narratives.backfill_per_day", json!(100))
        .await;
    let mut dear = answer(reading(
        "A cat called Nulla dressed as an ape.",
        "animals",
        "Nulla Cat",
        false,
    ));
    dear.input_tokens = 20_000_000;
    w.ai.push(dear);
    for _ in 0..3 {
        w.ai.push(answer(reading(
            "Rest, a coin about taking a break.",
            "internet",
            "Nulla Cat",
            false,
        )));
    }
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 1, "{s:?}");
    assert!(s.finished, "{s:?}");
    let spent = bstore::spent_since(w.pg(), run.started_at).await.unwrap();
    assert!(spent > 1.0, "{spent}");
    let note = bstore::latest_run(w.pg()).await.unwrap().unwrap().note;
    assert_eq!(
        note.as_deref(),
        Some(backfill::ended_at_budget(spent, 1.0).as_str())
    );
    assert!(
        note.unwrap()
            .contains(&format!("${spent:.2} of $1.00 used"))
    );
}

/// A coin whose reading failed waits out its retry delay (an hour), and the
/// run doesn't end meanwhile: it reads it again after the hour, then ends.
#[tokio::test]
async fn failed_readings_wait_out_their_retry_before_the_run_ends() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    // The stored coin's reading comes back without an about line: failed.
    w.ai.push(answer(json!({"nothing": "here"})));
    w.ai.push(answer(reading(
        "A cat called Nulla dressed as an ape.",
        "animals",
        "Nulla Cat",
        false,
    )));
    w.ai.push(answer(reading(
        "Rick's black hole, a joke about a cartoon.",
        "internet",
        "Rick Hole",
        true,
    )));
    w.ai.push(answer(reading(
        "Rest, a coin about taking a break.",
        "internet",
        "Nulla Cat",
        false,
    )));
    w.start().await;
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert!(!s.finished, "{s:?}");
    let tiktok = nstore::coin(w.pg(), TIKTOK_MINT).await.unwrap().unwrap();
    assert_eq!(tiktok.state, "failed");
    // A step later, and half an hour later: nothing due, one waiting.
    for later in [Span::seconds(30), Span::minutes(30)] {
        w.c.set_now(Some(t0() + later));
        let s = backfill::step(&w.svc, &w.c).await.unwrap();
        assert_eq!(s.read, 0, "{s:?}");
        assert!(!s.finished, "{later}: {s:?}");
        assert!(s.waiting.iter().any(|x| x.contains("tried again")), "{s:?}");
        let run = bstore::latest_run(w.pg()).await.unwrap().unwrap();
        assert_eq!(run.state, "running");
    }
    // After the hour: read again, then nothing is left.
    w.ai.push(answer(reading(
        "TikTok's US team, as a coin about the short-video app.",
        "internet",
        "TikTok",
        false,
    )));
    w.c.set_now(Some(t0() + Span::minutes(61)));
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 1, "{s:?}");
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert!(s.finished, "{s:?}");
}

/// Only real readings count as read: a coin whose reading failed isn't
/// marked as looked back on, and the status counts it as left, not read.
#[tokio::test]
async fn a_reading_that_failed_isnt_counted_as_read() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    w.ai.push(answer(json!({"nothing": "here"})));
    w.ai.push(answer(reading(
        "A cat called Nulla dressed as an ape.",
        "animals",
        "Nulla Cat",
        false,
    )));
    w.ai.push(answer(reading(
        "Rick's black hole, a joke about a cartoon.",
        "internet",
        "Rick Hole",
        true,
    )));
    w.ai.push(answer(reading(
        "Rest, a coin about taking a break.",
        "internet",
        "Nulla Cat",
        false,
    )));
    w.start().await;
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.read, 3, "{s:?}");
    let marked: Vec<String> =
        sqlx::query_scalar("SELECT mint FROM community_backfill_reads ORDER BY mint")
            .fetch_all(w.pg())
            .await
            .unwrap();
    assert_eq!(marked.len(), 3, "{marked:?}");
    assert!(!marked.contains(&TIKTOK_MINT.to_string()));
    let st = backfill::status(&w.svc, &w.c).await.unwrap();
    assert_eq!(
        (
            st["reading"]["stored"]["read"].as_i64(),
            st["reading"]["stored"]["left"].as_i64(),
            st["reading"]["chain"]["read"].as_i64(),
        ),
        (Some(0), Some(1), Some(3)),
        "{st}"
    );
}

/// One of Wikipedia's past days that can't be read (a 404 every time)
/// doesn't hold up the later days, isn't asked again within the hour, and
/// after a few tries is given up, so the look-back can end.
#[tokio::test]
async fn a_wikipedia_day_that_cant_be_read_doesnt_hold_up_the_others() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script.answer(
        "getSignaturesForAddress",
        mb_service::community::live::MIGRATION_ACCOUNT,
        json!([]),
    );
    // No coin left to read: the stored one's reading done already.
    nstore::put_coin(
        w.pg(),
        &CoinNarrative {
            mint: TIKTOK_MINT.into(),
            pool: Some(TIKTOK_POOL.into()),
            source: "graduation".into(),
            started_at: at(ANCHOR_AT),
            state: "done".into(),
            about: Some("A coin.".into()),
            shown: true,
            at: t0(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    w.set(
        "community.culture.caps",
        json!({"wikipedia": 100, "gdelt": 0}),
    )
    .await;
    w.missing.lock().unwrap().insert("2026/12/18".into());
    w.start().await;
    let days = |w: &World| {
        let pg = w.pg().clone();
        async move {
            sqlx::query_scalar::<_, chrono::NaiveDate>(
                "SELECT data_day FROM community_culture_reads
                 WHERE source = 'wikipedia' AND what = 'list' AND ok ORDER BY data_day",
            )
            .fetch_all(&pg)
            .await
            .unwrap()
            .iter()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
        }
    };
    let asked = |w: &World, day: &str| {
        w.hits
            .lock()
            .unwrap()
            .iter()
            .filter(|h| h.0 == "wikimedia.org" && h.1.ends_with(day))
            .count()
    };
    for _ in 0..3 {
        let s = backfill::step(&w.svc, &w.c).await.unwrap();
        assert!(!s.finished, "{s:?}");
    }
    assert_eq!(days(&w).await, vec!["2026-12-19", "2026-12-20"]);
    assert_eq!(
        asked(&w, "2026/12/18"),
        1,
        "not asked again within the hour"
    );
    // Each hour it is tried once more; after its last try it is given up.
    let mut finished = false;
    for h in 1..=4 {
        w.c.set_now(Some(t0() + Span::minutes(61 * h)));
        finished = backfill::step(&w.svc, &w.c).await.unwrap().finished;
        if finished {
            break;
        }
    }
    assert!(finished);
    assert_eq!(
        asked(&w, "2026/12/18"),
        backfill::culture::LIST_TRIES as usize
    );
    let st = backfill::status(&w.svc, &w.c).await.unwrap();
    assert_eq!(st["culture"]["wikipedia_lists"]["left"], 0, "{st}");
    assert_eq!(
        st["culture"]["wikipedia_lists"]["given_up"],
        json!(["2026-12-18"]),
        "{st}"
    );
}

/// A past day refused before any request (review F5): the day's cap used
/// up is no failed try of that day, so it is never given up for it.
#[tokio::test]
async fn a_day_refused_at_the_daily_cap_isnt_a_failed_try() {
    let Some((w, _)) = world().await else { return };
    w.set(
        "community.culture.caps",
        json!({"wikipedia": 0, "gdelt": 0}),
    )
    .await;
    let ccfg = mb_service::community::culture::Cfg::load(&w.svc)
        .await
        .unwrap();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
    for _ in 0..=backfill::culture::LIST_TRIES {
        let r = backfill::culture::read_day(&w.svc, &w.c, &ccfg, day, t0())
            .await
            .unwrap();
        assert!(r.unwrap_err().contains("used up"));
    }
    assert!(
        !w.hits
            .lock()
            .unwrap()
            .iter()
            .any(|h| h.0 == "wikimedia.org"),
        "nothing was asked"
    );
    let failed = bstore::list_days_failed(w.pg(), "wikipedia", day, day, t0() - Span::days(1))
        .await
        .unwrap();
    assert!(failed.is_empty(), "{failed:?}");
    // Still recorded, without its day.
    assert_eq!(
        w.count(
            "SELECT count(*) FROM community_culture_reads
             WHERE source = 'wikipedia' AND NOT ok AND data_day IS NULL"
        )
        .await,
        backfill::culture::LIST_TRIES + 1
    );
}

/// A pool whose SOL account no longer exists was read: it reads as dead
/// (its pool gone), never as "not read yet".
#[tokio::test]
async fn a_pool_whose_sol_account_is_gone_reads_as_dead() {
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    w.set("community.narratives.backfill_per_day", json!(0))
        .await;
    let mut vaults = recorded("vaults-now.json");
    vaults["value"][2] = Value::Null;
    w.script.answer(
        "getMultipleAccounts",
        &json!([NULLA_VAULT, RICK_VAULT, REST_VAULT]).to_string(),
        vaults,
    );
    w.start().await;
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.later, 3, "{s:?}");
    let g = bstore::graduate(w.pg(), REST_MINT).await.unwrap().unwrap();
    assert_eq!(
        (g.now_state.as_deref(), g.now_sol, g.now_read_at.is_some()),
        (Some("dead"), None, true)
    );
    let st = backfill::status(&w.svc, &w.c).await.unwrap();
    assert_eq!(
        (st["later"]["read"].as_i64(), st["later"]["dead"].as_i64()),
        (Some(3), Some(1)),
        "{st}"
    );
    assert!(bstore::now_due(w.pg(), 10).await.unwrap().is_empty());
}

/// A classic mint keeps its names in Metaplex's account: when that batch
/// can't be read (it fails, or the day's reads run out), the mint stays due
/// rather than kept without names, and is named once it is read.
#[tokio::test]
async fn a_classic_mint_stays_due_until_its_metaplex_names_are_read() {
    use mb_service::community::live::{TOKEN_PROGRAM, metadata_account};
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    w.set("community.narratives.backfill_per_day", json!(0))
        .await;
    // NULLA as a classic mint: no Token-2022 metadata.
    let mut mints = recorded("mints.json");
    mints["value"][0]["owner"] = json!(TOKEN_PROGRAM);
    mints["value"][0]["data"]["parsed"]["info"]
        .as_object_mut()
        .unwrap()
        .remove("extensions");
    w.script.answer(
        "getMultipleAccounts",
        &json!([NULLA_MINT, RICK_MINT, REST_MINT]).to_string(),
        mints.clone(),
    );
    let mut one = mints.clone();
    one["value"] = json!([mints["value"][0].clone()]);
    w.script
        .answer("getMultipleAccounts", &json!([NULLA_MINT]).to_string(), one);
    w.start().await;
    // Its Metaplex batch isn't answered (a failed read): NULLA stays due.
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.mints, 2, "{s:?}");
    let due = bstore::mints_due(w.pg(), 10).await.unwrap();
    assert_eq!(due, vec![(NULLA_POOL.to_string(), NULLA_MINT.to_string())]);
    let g = bstore::graduate(w.pg(), NULLA_MINT).await.unwrap().unwrap();
    assert_eq!((g.symbol, g.name), (None, None));
    assert!(!s.finished);
    // Still failing: still due.
    backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(bstore::mints_due(w.pg(), 10).await.unwrap().len(), 1);
    // Its account read: named.
    let md = metadata_account(NULLA_MINT).unwrap();
    let mut data = vec![4u8];
    data.extend([0u8; 32]);
    data.extend(NULLA_MINT.parse::<Pubkey>().unwrap().0);
    for s in ["Nulla Classic", "NULLA"] {
        data.extend((s.len() as u32).to_le_bytes());
        data.extend(s.as_bytes());
    }
    w.script.answer(
        "getMultipleAccounts",
        &json!([md]).to_string(),
        json!({"context": {"slot": 1}, "value": [{
            "data": [base64::engine::general_purpose::STANDARD.encode(&data), "base64"],
            "owner": "metaqbxxUerdq28cj1RbAWkYQm3ybzjb6a8bt518x1s",
            "lamports": 5616720, "executable": false, "rentEpoch": 0}]}),
    );
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.mints, 1, "{s:?}");
    let g = bstore::graduate(w.pg(), NULLA_MINT).await.unwrap().unwrap();
    assert_eq!(
        (g.symbol.as_deref(), g.name.as_deref()),
        (Some("NULLA"), Some("Nulla Classic"))
    );
    assert!(bstore::mints_due(w.pg(), 10).await.unwrap().is_empty());
}

/// A classic mint whose Metaplex names can't be read (review F3): each
/// failed read is counted, the mint waits behind the others, and after
/// `NAME_TRIES` it is kept without names, so the batch can't hold the
/// look-back up for good.
#[tokio::test]
async fn a_classic_mint_whose_names_keep_failing_is_kept_without_them() {
    use mb_service::community::live::TOKEN_PROGRAM;
    use mb_service::community::narratives::backfill::chain::NAME_TRIES;
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    w.set("community.narratives.backfill_per_day", json!(0))
        .await;
    let mut mints = recorded("mints.json");
    mints["value"][0]["owner"] = json!(TOKEN_PROGRAM);
    mints["value"][0]["data"]["parsed"]["info"]
        .as_object_mut()
        .unwrap()
        .remove("extensions");
    w.script.answer(
        "getMultipleAccounts",
        &json!([NULLA_MINT, RICK_MINT, REST_MINT]).to_string(),
        mints.clone(),
    );
    let mut one = mints.clone();
    one["value"] = json!([mints["value"][0].clone()]);
    w.script
        .answer("getMultipleAccounts", &json!([NULLA_MINT]).to_string(), one);
    w.start().await;
    let tries = |w: &World| {
        let pg = w.pg().clone();
        async move {
            sqlx::query_scalar::<_, i32>(
                "SELECT names_tries FROM community_backfill_graduates WHERE mint = $1",
            )
            .bind(NULLA_MINT)
            .fetch_one(&pg)
            .await
            .unwrap()
        }
    };
    // Its Metaplex batch is never answered: each step counts a failed read.
    for n in 1..NAME_TRIES {
        backfill::step(&w.svc, &w.c).await.unwrap();
        assert_eq!(tries(&w).await, n);
        assert_eq!(bstore::mints_due(w.pg(), 10).await.unwrap().len(), 1);
    }
    let s = backfill::step(&w.svc, &w.c).await.unwrap();
    assert_eq!(s.mints, 1, "kept after its last try: {s:?}");
    assert!(bstore::mints_due(w.pg(), 10).await.unwrap().is_empty());
    let g = bstore::graduate(w.pg(), NULLA_MINT).await.unwrap().unwrap();
    assert_eq!((g.symbol, g.name), (None, None));
    assert_eq!(g.token_program.as_deref(), Some(TOKEN_PROGRAM));
}

/// Found coins inside the substance check's own window are checked by its
/// pass, with what only the look-back has: their names, pools and that
/// they graduated.
#[tokio::test]
async fn found_coins_inside_the_substance_window_carry_their_names() {
    use mb_store::community_substance as sstore;
    let Some((w, _)) = world().await else { return };
    w.anchor().await;
    w.script_chain();
    w.culture_off().await;
    push_readings(&w);
    w.start().await;
    backfill::step(&w.svc, &w.c).await.unwrap();
    // These are 4 days old: inside the check's 7.
    let due = sstore::to_check(w.pg(), t0() - Span::days(7), t0(), &[], 3, 10)
        .await
        .unwrap();
    let rick = due.iter().find(|d| d.mint == RICK_MINT).unwrap();
    assert_eq!(
        (
            rick.symbol.as_deref(),
            rick.name.is_some(),
            rick.graduated,
            rick.pool.as_deref()
        ),
        (Some("RICKHOLE"), true, true, Some(RICK_POOL)),
        "{rick:?}"
    );
    let one = sstore::to_check_one(w.pg(), NULLA_MINT)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (one.symbol.as_deref(), one.name.as_deref(), one.graduated),
        (Some("NULLA"), Some("Nobumith Nulla Cat Wrappedape"), true)
    );
    // The stored graduate as before.
    let tiktok = due.iter().find(|d| d.mint == TIKTOK_MINT).unwrap();
    assert_eq!(
        (tiktok.symbol.as_deref(), tiktok.graduated),
        (Some("TikTok US"), true)
    );
}
