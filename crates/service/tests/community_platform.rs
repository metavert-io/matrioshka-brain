//! The platform fixes from the threat model's gate round, end to end over
//! HTTP against a fresh database: the owner token's failed-try limit
//! (TM-3), wallet lists kept out of the public settings (TM-39), MCP
//! batches without a key (TM-10), the facts defaults lowered by migration
//! 9025 (TM-48). Runs only when `MB_TEST_DATABASE_URL` points at a
//! disposable database server.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{TimeZone, Utc};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::owner::OWNER_TRIES;
use mb_service::community::relay::TrustProxy;
use mb_service::community::{Community, Config, Network, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::mind as m;
use mb_types::Pubkey;
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-platform-tests-0123456789abcdef";

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pplat_{n:x}");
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

struct World {
    svc: Service,
    c: Arc<Community>,
    url: String,
    http: reqwest::Client,
    _db: Db,
    _dir: tempfile::TempDir,
}

async fn world() -> Option<World> {
    let db = Db::new().await?;
    assert!(TrustProxy::use_for_tests(TrustProxy::Fly));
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
    let (tx, _) = tokio::sync::broadcast::channel(64);
    let svc = Service::new(
        st,
        cg,
        OWNER,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    let mint = Pubkey::new([210; 32]).to_string();
    let treasury = Pubkey::new([211; 32]).to_string();
    let c = Arc::new(Community::new(Config {
        mint,
        network: Network::Mainnet,
        tiers: vec![],
        rpc_url: "http://127.0.0.1:1".into(),
        domain: "localhost:4361".into(),
        secret: b"0123456789abcdef0123456789abcdef".to_vec(),
        treasury: Some(treasury.clone()),
        exclude: parse_exclude(Some(&treasury), "").unwrap(),
        data_dir: dir.path().to_path_buf(),
        wallet_ttl: Duration::from_secs(30),
        pools_ttl: Duration::from_secs(600),
        rpc_backoff: Duration::from_millis(1),
    }));
    c.set_now(Some(Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap()));
    svc.dev.attach(&c);
    let app = mb_service::http::router(svc.clone(), None);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap()
    });
    Some(World {
        svc,
        c,
        url,
        http: reqwest::Client::new(),
        _db: db,
        _dir: dir,
    })
}

impl World {
    /// GET `path` as the visitor `ip`, with `bearer` if given.
    async fn get(&self, ip: &str, path: &str, bearer: Option<&str>) -> (u16, Value) {
        let mut r = self
            .http
            .get(format!("{}{path}", self.url))
            .header("fly-client-ip", ip);
        if let Some(b) = bearer {
            r = r.bearer_auth(b);
        }
        let r = r.send().await.unwrap();
        let s = r.status().as_u16();
        (s, r.json().await.unwrap_or(Value::Null))
    }

    async fn post(&self, ip: &str, path: &str, bearer: Option<&str>, body: Value) -> (u16, Value) {
        let mut r = self
            .http
            .post(format!("{}{path}", self.url))
            .header("fly-client-ip", ip)
            .json(&body);
        if let Some(b) = bearer {
            r = r.bearer_auth(b);
        }
        let r = r.send().await.unwrap();
        let s = r.status().as_u16();
        (s, r.json().await.unwrap_or(Value::Null))
    }
}

/// Wrong owner tokens lock their visitor out for a while, the right one
/// included; another visitor and other keys are untouched (TM-3).
#[tokio::test]
async fn wrong_owner_tokens_lock_their_visitor_out() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let (s, _) = w.get("198.51.100.10", "/api/approvals", Some(OWNER)).await;
    assert_eq!(s, 200, "the owner's token opens the owner's routes");
    for i in 0..OWNER_TRIES {
        let wrong = format!("not-the-owner-token-{i:02}-0123456789abcdef");
        let (s, _) = w.get("198.51.100.10", "/api/approvals", Some(&wrong)).await;
        assert_eq!(s, 403, "try {i}");
    }
    let (s, _) = w.get("198.51.100.10", "/api/approvals", Some(OWNER)).await;
    assert_eq!(s, 403, "locked out: even the right token is refused");
    let (s, _) = w.get("198.51.100.11", "/api/approvals", Some(OWNER)).await;
    assert_eq!(s, 200, "another visitor isn't");
    // An unknown agent key isn't an owner try.
    let (s, _) = w
        .get("198.51.100.12", "/api/approvals", Some("mba_unknown"))
        .await;
    assert_eq!(s, 403);
    let _ = &w.c;
}

/// Wallet lists among the settings are the owner's to see (TM-39).
#[tokio::test]
async fn the_public_settings_leave_wallet_lists_out() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let wallet = Pubkey::new([77; 32]).to_string();
    m::set_setting(
        &w.svc.store.pg,
        "community.ask.testers",
        &json!([wallet]),
        "owner",
    )
    .await
    .unwrap();
    let (s, v) = w.get("198.51.100.20", "/api/settings", None).await;
    assert_eq!(s, 200);
    assert!(
        v["values"].get("community.ask.testers").is_none(),
        "{}",
        v["values"]
    );
    assert!(!v.to_string().contains(&wallet));
    assert!(
        v["values"].get("community.ask.mode").is_some(),
        "the rest stay"
    );
    let (_, v) = w.get("198.51.100.20", "/api/settings", Some(OWNER)).await;
    assert_eq!(v["values"]["community.ask.testers"], json!([wallet]));
}

/// A batch to /mcp without a key is answered for its first 10 messages
/// only; the owner's for up to 50 (TM-10).
#[tokio::test]
async fn mcp_batches_without_a_key_stop_at_ten() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let batch: Vec<Value> = (0..20)
        .map(|i| json!({"jsonrpc": "2.0", "id": i, "method": "ping"}))
        .collect();
    let (s, v) = w.post("198.51.100.30", "/mcp", None, json!(batch)).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v.as_array().unwrap().len(), 10);
    let (s, v) = w
        .post("198.51.100.30", "/mcp", Some(OWNER), json!(batch))
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v.as_array().unwrap().len(), 20);
}

/// Migration 9025 lowers the trader facts' seeded caps and seeds the
/// holding reads' own (TM-48).
#[tokio::test]
async fn the_migration_lowers_the_facts_caps() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let st = mb_service::settings::load(&w.svc.store.pg).await.unwrap();
    assert_eq!(st.i64("community.facts.exit_reads_per_day"), 1000);
    assert_eq!(st.i64("community.facts.trades_reads_site_per_day"), 100);
    assert_eq!(st.i64("community.facts.holding_reads_per_day"), 500);
    assert_eq!(st.i64("community.facts.holding_reads_per_wallet"), 20);
    for k in [
        "community.facts.exit_reads_per_day",
        "community.facts.holding_reads_per_day",
    ] {
        let key = mb_service::settings::KEYS
            .iter()
            .find(|x| x.key == k)
            .unwrap();
        assert_eq!(st.get(k), &(key.default)(), "{k}: seed and default agree");
    }
}

/// The public aggregates run on a small pool of their own whose statements
/// time out, and their answers are kept and shared (TM-51, SEC-G5).
#[tokio::test]
async fn public_aggregates_are_kept_and_read_on_their_own_pool() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let rs = w.c.reads.svc(&w.svc);
    let t: String = sqlx::query_scalar("SHOW statement_timeout")
        .fetch_one(&rs.store.pg)
        .await
        .unwrap();
    assert_eq!(t, "8s");
    let main: String = sqlx::query_scalar("SHOW statement_timeout")
        .fetch_one(&w.svc.store.pg)
        .await
        .unwrap();
    assert_eq!(main, "0", "the brain's own pool is untouched");
    let paths = [
        "/api/community/narratives?days=7",
        "/api/community/narratives?days=999",
        "/api/community/substance",
        "/api/community/culture/memos",
        "/api/community/record?days=7",
    ];
    let all = paths.iter().map(|p| w.get("198.51.100.40", p, None));
    for (s, v) in futures_util::future::join_all(all).await {
        assert_eq!(s, 200, "{v}");
    }
    for k in [
        "narratives:7",
        "narratives:28",
        "substance:30",
        "culture:memos:10",
        "record:7",
    ] {
        assert!(
            w.c.reads.answers.fresh(&k.to_string()).is_some(),
            "{k} kept"
        );
    }
}
