//! One brain, three ways to run it, and one site under several names
//! (`community::access`, `community::site`), over the whole app
//! (`http::router` with a built web folder):
//!
//! - an own copy (no token): everything open to this computer with no login,
//!   closed to a rebound name, another site's page and a proxy; visitors
//!   read; the owner's token opens it elsewhere; `MB_OPEN`; what trading,
//!   approvals and settings need stays needed;
//! - a community, and a community with a badge: nothing opens for being on
//!   this computer; sign-in and writes work under every one of its names;
//! - pages opened under another name move to the main one, and only pages.
//!
//! Needs MB_TEST_DATABASE_URL (each test makes and drops its own
//! `mb_site_…` database).

use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use mb_fakes::FakeSolana;
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::access::{self, Setup};
use mb_service::community::badge::{BadgeConfig, BadgeMeta};
use mb_service::community::site::{Open, Redirect, Site};
use mb_service::community::{Community, Config, Network, TOKEN_2022, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use reqwest::Method;
use serde_json::{Value, json};
use solana_keypair::Keypair;
use solana_signer::Signer;
use sqlx::Connection;

const OWNER: &str = "owner-token-for-site-tests-0123456789abcdef";
const TREASURY: &str = "EcnybQ2agVFbkcTebjseKespqrNB1zBTSfZMaohZUzr8";
const MAIN: &str = "brain.example";
const ALIAS: &str = "old.example";
const HERE: &str = "localhost:4361";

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
        let name = format!("mb_site_{n:x}");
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

// ---- the app ----

struct World {
    svc: Service,
    c: Arc<Community>,
    url: String,
    http: reqwest::Client,
    _fake: FakeSolana,
    _db: Db,
    _dir: tempfile::TempDir,
}

/// A community's site under two names.
fn two_names(redirect: Redirect) -> Site {
    let mut s = Site::new(MAIN).with_aliases(ALIAS).unwrap();
    s.redirect = redirect;
    s.symbol = "ACORN".into();
    s.name = "Acorn".into();
    s
}

/// Someone's own copy, at `main`.
fn own(main: &str, open: Open) -> Site {
    let mut s = Site::new(main);
    s.token = false;
    s.open = open;
    s
}

async fn world(setup: Setup, site: Site) -> Option<World> {
    // The process's words: the community's token is ACORN in every answer.
    mb_service::community::site::set(two_names(Redirect::Off));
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
        st,
        cg,
        OWNER,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    let fake = FakeSolana::start();
    let f: Value =
        serde_json::from_str(include_str!("fixtures/community/streamflow-devnet.json")).unwrap();
    let mint = f["mint"]["address"].as_str().unwrap().to_string();
    {
        use base64::Engine as _;
        let data = base64::engine::general_purpose::STANDARD
            .decode(f["mint"]["data"].as_str().unwrap())
            .unwrap();
        fake.set_account(&mint, TOKEN_2022, data);
    }
    let token = setup != Setup::Own;
    let mut c = Community::new(Config {
        mint: if token { mint } else { String::new() },
        network: Network::Devnet,
        tiers: vec![],
        rpc_url: fake.url.clone(),
        domain: site.main.clone(),
        secret: b"0123456789abcdef0123456789abcdef".to_vec(),
        treasury: token.then(|| TREASURY.into()),
        exclude: parse_exclude(token.then_some(TREASURY), "").unwrap(),
        data_dir: dir.path().to_path_buf(),
        wallet_ttl: Duration::from_secs(30),
        pools_ttl: Duration::from_secs(600),
        rpc_backoff: Duration::from_millis(1),
    })
    .with_site(site);
    if setup == Setup::CommunityBadge {
        let meta = BadgeMeta {
            name: "Acorn Badge".into(),
            symbol: "ACBADGE".into(),
            uri: "https://brain.example/badges/acorn.json".into(),
            image: "/badges/acorn.png".into(),
        };
        let mint = Keypair::new().pubkey().to_string();
        c = c.with_badge(BadgeConfig::new(&mint, Keypair::new(), meta, 5_000, 40).unwrap());
    }
    let c = Arc::new(c);
    assert_eq!(access::setup(&c), setup);
    svc.dev.attach(&c);
    let web = dir.path().join("web");
    for d in ["assets", "badges", ".well-known", "developers"] {
        std::fs::create_dir_all(web.join(d)).unwrap();
    }
    std::fs::write(
        web.join("index.html"),
        "<!doctype html><title>Brain</title><div id=root></div>",
    )
    .unwrap();
    std::fs::write(web.join("site.js"), "").unwrap();
    std::fs::write(web.join("assets/app.js"), "1").unwrap();
    std::fs::write(web.join("badges/acorn.json"), "{}").unwrap();
    std::fs::write(web.join("film.mp4"), "x").unwrap();
    let app = mb_service::http::router(svc.clone(), Some(web));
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
        url,
        http: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap(),
        _fake: fake,
        _db: db,
        _dir: dir,
    })
}

struct Got {
    status: u16,
    headers: reqwest::header::HeaderMap,
    body: String,
}

impl Got {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }

    fn header(&self, k: &str) -> &str {
        self.headers.get(k).map_or("", |v| v.to_str().unwrap())
    }
}

impl World {
    /// A request naming its host, with these headers and a JSON body.
    async fn ask(
        &self,
        method: Method,
        host: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<Value>,
    ) -> Got {
        let mut r = self
            .http
            .request(method, format!("{}{path}", self.url))
            .header("host", host);
        for (k, v) in headers {
            r = r.header(*k, *v);
        }
        if let Some(b) = body {
            r = r
                .header("content-type", "application/json")
                .body(b.to_string());
        }
        let r = r.send().await.unwrap();
        Got {
            status: r.status().as_u16(),
            headers: r.headers().clone(),
            body: r.text().await.unwrap(),
        }
    }

    async fn get(&self, host: &str, path: &str) -> Got {
        self.ask(Method::GET, host, path, &[], None).await
    }

    async fn post(&self, host: &str, path: &str, headers: &[(&str, &str)], body: Value) -> Got {
        self.ask(Method::POST, host, path, headers, Some(body))
            .await
    }

    /// What `/site.js` says to a visitor of `host`.
    async fn site(&self, host: &str) -> Value {
        let r = self.get(host, "/site.js").await;
        assert_eq!(r.status, 200);
        assert_eq!(r.header("cache-control"), "no-store");
        assert!(r.header("content-type").starts_with("text/javascript"));
        let js = r
            .body
            .strip_prefix("window.__MB_SITE__ = ")
            .and_then(|s| s.trim_end().strip_suffix(';'))
            .unwrap();
        serde_json::from_str(js).unwrap()
    }

    /// Making a developer key: a write a visitor may never do.
    async fn make_key(&self, host: &str, headers: &[(&str, &str)]) -> Got {
        self.post(
            host,
            "/api/community/dev/keys",
            headers,
            json!({"name": "app"}),
        )
        .await
    }

    /// Signs in under `host`; the cookie.
    async fn login(&self, kp: &Keypair, host: &str) -> String {
        let wallet = kp.pubkey().to_string();
        let n = self
            .get(host, &format!("/api/community/nonce?wallet={wallet}"))
            .await;
        assert_eq!(n.status, 200, "{}", n.body);
        let asked = n
            .headers
            .get_all("set-cookie")
            .iter()
            .map(|v| v.to_str().unwrap().split(';').next().unwrap().to_string())
            .collect::<Vec<_>>()
            .join("; ");
        let n = n.json();
        let msg = n["message"].as_str().unwrap();
        assert!(
            msg.starts_with(&format!("{host} wants you to sign in")),
            "{msg}"
        );
        assert!(msg.contains(&format!("URI: https://{host}")), "{msg}");
        let r = self
            .post(
                host,
                "/api/community/login",
                &[
                    ("origin", &format!("https://{host}")),
                    ("cookie", asked.as_str()),
                ],
                json!({"wallet": wallet, "signature": kp.sign_message(msg.as_bytes()).to_string(),
                       "nonce": n["nonce"]}),
            )
            .await;
        assert_eq!(r.status, 200, "{}", r.body);
        r.headers
            .get_all("set-cookie")
            .iter()
            .map(|v| v.to_str().unwrap())
            .find(|v| v.starts_with("mbc_session="))
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string()
    }
}

// ---- an own copy ----

/// On this computer: no login, and everything a holder would have.
#[tokio::test]
async fn an_own_copy_is_open_on_this_computer() {
    let Some(w) = world(Setup::Own, own(HERE, Open::Local)).await else {
        return;
    };
    for host in [HERE, "127.0.0.1:4361", "[::1]:4361", "localhost"] {
        let origin = format!("http://{host}");
        let s = w.site(host).await;
        assert_eq!(s["setup"], "own", "{host}");
        assert_eq!(s["open"], true, "{host}");
        assert_eq!(s["token"], Value::Null);
        assert_eq!(s["badge"], Value::Null);
        assert_eq!(s["origin"], "http://localhost:4361");
        let r = w.make_key(host, &[("origin", &origin)]).await;
        assert_eq!(r.status, 200, "{host}: {}", r.body);
    }
    // A program, with no Origin.
    assert_eq!(w.make_key(HERE, &[]).await.status, 200);
    let keys = w.get(HERE, "/api/community/dev/keys").await.json();
    assert_eq!(keys["wallet"], access::OWNER);
    assert_eq!(keys["eligible"], true);
    assert_eq!(keys["keys"].as_array().unwrap().len(), 5);

    // The keys work, here and for an app elsewhere.
    let made = w.make_key(HERE, &[]).await.json();
    let bearer = format!("Bearer {}", made["token"].as_str().unwrap());
    let r = w
        .ask(
            Method::GET,
            "my.example",
            "/api/v1/wallets/reports",
            &[("authorization", &bearer)],
            None,
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);

    // Wallet Forensics, watchlists, strategies, Ask: no holding asked for.
    let a = w.get(HERE, "/api/community/forensics/access").await.json();
    assert_eq!(a["open"], true, "{a}");
    assert_eq!(a["min_hold"], Value::Null, "{a}");
    for path in [
        "/api/community/forensics/reports",
        "/api/community/forensics/scan",
        "/api/community/watch",
        "/api/community/lab/strategies",
        "/api/community/ask",
        "/api/community/me",
    ] {
        let r = w.get(HERE, path).await;
        assert_eq!(r.status, 200, "{path}: {}", r.body);
    }
    let ask = w.get(HERE, "/api/community/ask").await.json();
    let words = ask.to_string();
    assert!(!words.contains("held or staked"), "{words}");
    // Nothing read Solana for a wallet that doesn't exist.
    let me = w.get(HERE, "/api/community/me").await.json();
    assert_eq!(me["wallet"], access::OWNER, "{me}");
}

/// What a token is for isn't there: votes, stakers, sign-in, the badge.
#[tokio::test]
async fn an_own_copy_has_nothing_to_hold_or_vote_on() {
    let Some(w) = world(Setup::Own, own(HERE, Open::Local)).await else {
        return;
    };
    let o = w.get(HERE, "/api/community").await.json();
    assert_eq!(o["setup"], "own", "{o}");
    for path in [
        "/api/community/stakers",
        "/api/community/rounds",
        "/api/community/vision/link",
        &format!("/api/community/nonce?wallet={}", Keypair::new().pubkey()),
    ] {
        let r = w.get(HERE, path).await;
        assert_eq!(r.status, 404, "{path}: {}", r.body);
    }
    for path in ["/api/community/vote", "/api/community/badge/claim"] {
        let r = w
            .post(
                HERE,
                path,
                &[("origin", "http://localhost:4361")],
                json!({}),
            )
            .await;
        assert_eq!(r.status, 404, "{path}: {}", r.body);
    }
    assert_eq!(
        w.get(HERE, "/api/community/badge").await.json()["enabled"],
        false
    );
}

/// The browser's owner is on this computer, but the page asking isn't
/// theirs: a rebound name, another site, another local app, a proxy.
#[tokio::test]
async fn an_own_copy_refuses_rebinding_and_other_sites() {
    let Some(w) = world(Setup::Own, own(HERE, Open::Local)).await else {
        return;
    };
    let cases: &[(&str, &[(&str, &str)])] = &[
        ("evil.example:4361", &[]),
        (
            "evil.example:4361",
            &[
                ("origin", "http://evil.example:4361"),
                ("sec-fetch-site", "same-origin"),
            ],
        ),
        ("localhost.evil.example", &[]),
        ("192.168.1.20:4361", &[]),
        (HERE, &[("origin", "https://evil.example")]),
        (HERE, &[("origin", "null")]),
        (HERE, &[("origin", "http://localhost:3000")]),
        (HERE, &[("sec-fetch-site", "cross-site")]),
        (HERE, &[("x-forwarded-for", "203.0.113.9")]),
        (HERE, &[("cf-connecting-ip", "203.0.113.9")]),
        (HERE, &[("tailscale-user-login", "guest@example.com")]),
    ];
    for (host, headers) in cases {
        let r = w.make_key(host, headers).await;
        assert_eq!(r.status, 403, "{host} {headers:?}: {}", r.body);
        let r = w
            .post(
                host,
                "/api/community/ask",
                headers,
                json!({"text": "What moved today?"}),
            )
            .await;
        assert_eq!(r.status, 403, "ask from {host} {headers:?}: {}", r.body);
        // Reads that spend the owner's keys.
        let r = w
            .ask(
                Method::GET,
                host,
                "/api/community/check/So11111111111111111111111111111111111111112",
                headers,
                None,
            )
            .await;
        assert_eq!(r.status, 403, "check from {host} {headers:?}: {}", r.body);
        // And what is the owner's own.
        let r = w
            .ask(Method::GET, host, "/api/community/dev/keys", headers, None)
            .await;
        assert!(r.status >= 400, "keys from {host} {headers:?}: {}", r.body);
    }
    assert_eq!(w.site("evil.example:4361").await["open"], false);
    assert_eq!(w.site("evil.example:4361").await["missing"], json!([]));
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM community_dev_keys")
        .fetch_one(&w.svc.store.pg)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

/// Served under a name: visitors read, the owner's token does the rest,
/// `MB_OPEN=1` opens it, `MB_OPEN=0` closes it here too.
#[tokio::test]
async fn an_own_copy_on_the_internet_is_read_only_without_the_owners_token() {
    let bearer = format!("Bearer {OWNER}");
    let Some(w) = world(Setup::Own, own("my.example", Open::Local)).await else {
        return;
    };
    for path in ["/", "/api/community", "/api/v1/universe", "/api/status"] {
        assert_eq!(w.get("my.example", path).await.status, 200, "{path}");
    }
    let r = w
        .make_key("my.example", &[("origin", "https://my.example")])
        .await;
    assert_eq!(r.status, 403);
    assert_eq!(r.json()["code"], "owner_only");
    // The stored reports are there to read; asking for a new one isn't.
    let a = w
        .get("my.example", "/api/community/forensics/reports")
        .await;
    assert_eq!(a.status, 200, "{}", a.body);
    let r = w
        .post(
            "my.example",
            "/api/community/forensics/report",
            &[],
            json!({"mint": TREASURY}),
        )
        .await;
    assert_eq!(r.status, 403, "{}", r.body);
    for headers in [
        &[("authorization", bearer.as_str())][..],
        &[
            ("authorization", bearer.as_str()),
            ("origin", "https://my.example"),
        ],
    ] {
        let r = w.make_key("my.example", headers).await;
        assert_eq!(r.status, 200, "{}", r.body);
    }
    let r = w
        .make_key("my.example", &[("authorization", "Bearer not-the-owner")])
        .await;
    assert!(matches!(r.status, 401 | 403), "{}", r.status);
    // Another site's page doesn't get by with a token either.
    let r = w
        .make_key(
            "my.example",
            &[
                ("authorization", bearer.as_str()),
                ("origin", "https://evil.example"),
            ],
        )
        .await;
    assert_eq!(r.status, 403);
    drop(w);

    let Some(w) = world(Setup::Own, own("my.example", Open::Everyone)).await else {
        return;
    };
    assert_eq!(w.site("my.example").await["open"], true);
    let r = w
        .make_key("my.example", &[("origin", "https://my.example")])
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = w
        .make_key("my.example", &[("origin", "https://evil.example")])
        .await;
    assert_eq!(r.status, 403);
    drop(w);

    let Some(w) = world(Setup::Own, own(HERE, Open::Never)).await else {
        return;
    };
    assert_eq!(w.make_key(HERE, &[]).await.status, 403);
    let r = w.make_key(HERE, &[("authorization", &bearer)]).await;
    assert_eq!(r.status, 200, "{}", r.body);
}

/// Ownership maps on an own copy: a visitor reads the stored ones and starts
/// none, a browser's preflight is answered, and the owner has no visitor's
/// depth, on the site, in the API and over MCP.
#[tokio::test]
async fn an_own_copys_ownership_maps() {
    let Some(w) = world(Setup::Own, own(HERE, Open::Local)).await else {
        return;
    };
    let coin = Keypair::new().pubkey().to_string();
    for base in ["/api/community/ownership", "/api/v1/ownership"] {
        let one = format!("{base}/{coin}");
        // Nothing stored yet: said by the map's own route, not refused.
        let r = w.get("my.example", &format!("{one}?stored=1")).await;
        assert_ne!(r.json()["code"], "owner_only", "{}", r.body);
        let r = w.get("my.example", &one).await;
        assert_eq!((r.status, &r.json()["code"]), (403, &json!("owner_only")));
        let deep = format!("{one}?stored=1&depth=40");
        let r = w.get("my.example", &deep).await;
        assert_eq!(r.json()["code"], "key_needed", "{}", r.body);
        let r = w.get(HERE, &deep).await;
        assert_ne!(r.json()["code"], "key_needed", "{}", r.body);
        assert_ne!(r.json()["code"], "owner_only", "{}", r.body);
    }
    // Over MCP: the depth is refused to a visitor only.
    let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params":
        {"name": "ownership", "arguments": {"mint": coin, "depth": 40}}});
    let accept = [("accept", "application/json, text/event-stream")];
    let r = w.post("my.example", "/mcp", &accept, msg.clone()).await;
    assert!(r.body.contains("developer key"), "{}", r.body);
    let r = w.post(HERE, "/mcp", &accept, msg).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(!r.body.contains("developer key"), "{}", r.body);
    let r = w
        .ask(
            Method::OPTIONS,
            "my.example",
            &format!("/api/v1/ownership/{coin}"),
            &[
                ("origin", "https://app.example"),
                ("access-control-request-method", "GET"),
                ("access-control-request-headers", "authorization"),
            ],
            None,
        )
        .await;
    assert!(r.status < 300, "{} {}", r.status, r.body);
    assert!(!r.header("access-control-allow-origin").is_empty());
}

/// Being open never reaches what the owner's token guards.
#[tokio::test]
async fn trading_approvals_and_settings_ask_for_the_token_in_every_set_up() {
    for (setup, site) in [
        (Setup::Own, own(HERE, Open::Local)),
        (Setup::Own, own(HERE, Open::Everyone)),
        (Setup::Community, two_names(Redirect::Off)),
    ] {
        let host = site.main.clone();
        let Some(w) = world(setup, site).await else {
            return;
        };
        for (path, body) in [
            ("/api/kill", json!({"engaged": false})),
            ("/api/approvals/1/approve", json!({})),
            (
                "/api/mandate/tx",
                json!({"action": "revoke", "owner": TREASURY}),
            ),
            ("/api/chat/conversations", json!({"scope": "read"})),
        ] {
            let r = w.post(&host, path, &[], body).await;
            assert!(
                matches!(r.status, 401 | 403),
                "{setup:?} {path}: {} {}",
                r.status,
                r.body
            );
        }
    }
}

// ---- a community ----

/// A holder signs in, writes and signs out under either name; the message
/// names the address the page is on; another site's page can't write.
#[tokio::test]
async fn a_community_works_under_both_names() {
    for redirect in [Redirect::Off, Redirect::Permanent] {
        let Some(w) = world(Setup::Community, two_names(redirect)).await else {
            return;
        };
        for host in [MAIN, ALIAS] {
            let kp = Keypair::new();
            let cookie = w.login(&kp, host).await;
            let me = w
                .ask(
                    Method::GET,
                    host,
                    "/api/community/me",
                    &[("cookie", &cookie)],
                    None,
                )
                .await;
            assert_eq!(me.status, 200, "{}", me.body);
            assert_eq!(me.json()["wallet"], kp.pubkey().to_string());
            // A write from an open tab gets as far as the holder's stake.
            let origin = format!("https://{host}");
            let r = w
                .make_key(host, &[("cookie", &cookie), ("origin", &origin)])
                .await;
            assert_eq!(r.json()["code"], "not_staked", "{host}: {}", r.body);
            for bad in ["https://evil.example", "http://old.example", "null"] {
                let r = w
                    .make_key(host, &[("cookie", &cookie), ("origin", bad)])
                    .await;
                assert_eq!(r.json()["code"], "origin", "{host} {bad}: {}", r.body);
            }
            // MCP takes the site's own pages under both names, no other's.
            let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
            let r = w
                .post(host, "/mcp", &[("origin", &origin)], msg.clone())
                .await;
            assert_eq!(r.status, 200, "{host}: {}", r.body);
            let r = w
                .post(host, "/mcp", &[("origin", "https://evil.example")], msg)
                .await;
            assert_eq!(r.status, 403, "{host}: {}", r.body);
        }
    }
}

/// Being on this computer opens nothing on a community's brain, and each
/// set-up says what it is.
#[tokio::test]
async fn a_community_is_never_open_and_says_its_set_up() {
    let mut site = two_names(Redirect::Off);
    // Even set by mistake.
    site.open = Open::Everyone;
    let Some(w) = world(Setup::Community, site.clone()).await else {
        return;
    };
    assert!(w.c.has_token());
    let r = w
        .make_key(HERE, &[("origin", "https://brain.example")])
        .await;
    assert_eq!(r.status, 401, "{}", r.body);
    let r = w.get(HERE, "/api/community/forensics/reports").await;
    assert_eq!(r.status, 401, "{}", r.body);
    let s = w.site(ALIAS).await;
    assert_eq!(s["setup"], "community");
    assert_eq!(s["origin"], "https://brain.example");
    assert_eq!(s["names"], json!([MAIN, ALIAS]));
    assert_eq!(s["open"], false);
    assert_eq!(s["token"]["symbol"], "ACORN");
    assert_eq!(s["badge"], Value::Null);
    assert_eq!(s["missing"], json!([]));
    assert_eq!(
        w.get(MAIN, "/api/community/badge").await.json()["enabled"],
        false
    );
    drop(w);

    let Some(w) = world(Setup::CommunityBadge, site).await else {
        return;
    };
    let s = w.site(MAIN).await;
    assert_eq!(s["setup"], "community_badge");
    assert_eq!(
        s["badge"],
        json!({"name": "Acorn Badge", "symbol": "ACBADGE", "image": "/badges/acorn.png",
               "price": 5000, "supply": 40})
    );
}

// ---- the names ----

/// Only a page's GET or HEAD under the other name moves, to the same path
/// and query on the main one; everything else answers where it was asked.
#[tokio::test]
async fn pages_move_to_the_main_name_and_nothing_else_does() {
    for (redirect, status, cache) in [
        (Redirect::Temporary, 302, "no-store"),
        (Redirect::Permanent, 301, "public, max-age=3600"),
    ] {
        let Some(w) = world(Setup::Community, two_names(redirect)).await else {
            return;
        };
        for (path, to) in [
            ("/", "https://brain.example/"),
            ("/index.html", "https://brain.example/index.html"),
            ("/?utm=a%20b&x=1", "https://brain.example/?utm=a%20b&x=1"),
            ("/s/AbCdEfGh", "https://brain.example/s/AbCdEfGh"),
            (
                "/brief/2026-12-20",
                "https://brain.example/brief/2026-12-20",
            ),
        ] {
            for host in [ALIAS, "old.example:443", "OLD.example", "old.example."] {
                for m in [Method::GET, Method::HEAD] {
                    let r = w.ask(m.clone(), host, path, &[], None).await;
                    assert_eq!(r.status, status, "{m} {host}{path}");
                    assert_eq!(r.header("location"), to);
                    assert_eq!(r.header("cache-control"), cache);
                }
            }
            // The main name, or one nobody listed, never moves.
            for host in [
                MAIN,
                HERE,
                "127.0.0.1",
                "x.fly.dev",
                "unknown.example",
                "10.0.0.4:4361",
            ] {
                let r = w.get(host, path).await;
                assert_eq!(r.header("location"), "", "{host}{path}");
            }
        }
        for path in [
            "/api/community",
            "/api/status",
            "/api/v1/universe",
            "/site.js",
            "/assets/app.js",
            "/badges/acorn.json",
            "/film.mp4",
            "/developers/openapi.json",
            "/.well-known/anything",
            "/s/AbCdEfGh.png",
            "/mcp",
        ] {
            let r = w.get(ALIAS, path).await;
            assert_eq!(r.header("location"), "", "{path}");
            assert!(!(300..400).contains(&r.status), "{path}: {}", r.status);
        }
        assert_eq!(w.get(ALIAS, "/badges/acorn.json").await.status, 200);
        assert_eq!(w.get(ALIAS, "/assets/app.js").await.status, 200);
        let r = w.post(ALIAS, "/", &[], json!({})).await;
        assert_eq!(r.header("location"), "");
        // A socket.
        let r = w
            .ask(
                Method::GET,
                ALIAS,
                "/",
                &[("connection", "upgrade"), ("upgrade", "websocket")],
                None,
            )
            .await;
        assert_eq!(r.header("location"), "");

        // A link-preview reader is answered where it asked; people move.
        for ua in [
            "Twitterbot/1.0",
            "TelegramBot (like TwitterBot)",
            "facebookexternalhit/1.1",
            "Slackbot-LinkExpanding 1.0",
            "Mozilla/5.0 (compatible; Discordbot/2.0)",
            "LinkedInBot/1.0",
            "WhatsApp/2.23",
        ] {
            let r = w
                .ask(
                    Method::GET,
                    ALIAS,
                    "/s/AbCdEfGh",
                    &[("user-agent", ua)],
                    None,
                )
                .await;
            assert_eq!(r.header("location"), "", "{ua}");
            assert!(r.header("vary").to_lowercase().contains("user-agent"));
        }
        let r = w.get(ALIAS, "/s/AbCdEfGh").await;
        assert!(r.header("vary").to_lowercase().contains("user-agent"));
    }
}

/// Off (the default): both names serve everything, and nothing moves.
#[tokio::test]
async fn with_the_redirect_off_nothing_moves() {
    let Some(w) = world(Setup::Community, two_names(Redirect::Off)).await else {
        return;
    };
    for host in [MAIN, ALIAS, HERE] {
        let r = w.get(host, "/").await;
        assert_eq!(r.status, 200, "{host}");
        assert!(r.body.contains("id=root"));
    }
    // The API's description names the main address under both, and the
    // token as this community writes it.
    for host in [MAIN, ALIAS] {
        for path in ["/api/v1/openapi.json", "/developers/openapi.json"] {
            let v = w.get(host, path).await.json();
            assert_eq!(v["servers"][0]["url"], "https://brain.example", "{path}");
            assert!(!v.to_string().contains("MATRIOSHKA"), "{path}");
        }
    }
}
