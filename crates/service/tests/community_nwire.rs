//! Narratives wired to culture and substance: the real routes the narratives'
//! pages read, called with
//! fixture data in a real database, and the fields the web reads checked
//! (each with the web code that reads it):
//!
//! - the ranking (`/api/community/narratives`) carries each narrative's
//!   coins by substance class, so the index's code-backed filter is one
//!   read (`narratives.ts` `rankingOf`, `backedOf`);
//! - a narrative's page carries each checked coin's class (`coinOf`);
//! - a tag's culture (`/narratives/tags/{slug}/culture`): signals, Pump by
//!   day, the order of events, each source's record and the run's
//!   `min_tries` (`cultureOf`, `unitWords`);
//! - the trends (`/culture/trends`) with their tags (`trendsOf`,
//!   `linkedSlugs`);
//! - a tag's classes (`/narratives/tags/{slug}/substance`, `tagSubstanceOf`)
//!   and a coin's check (`/narratives/coins/{mint}/substance`,
//!   `coinSubstanceOf`);
//! - every public narratives, culture and substance GET is in the OpenAPI
//!   document, and every one it lists is a route.
//!
//! Needs `MB_TEST_DATABASE_URL` (each test makes and drops its own
//! database); the OpenAPI check needs nothing. `MB_NWIRE_DUMP=<dir>` keeps
//! each answer as JSON there (to shape the web's fixtures after the real
//! answers).

use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::substance::check::{Facts, RepoFacts};
use mb_service::community::{Community, Config, Network, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community_culture::{self as cstore, NewItem};
use mb_store::community_narratives::{self as nstore, BuyersRead, CoinNarrative, NewTag};
use mb_store::community_substance::{self as sstore, Substance};
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-nwire-tests-0123456789abcdef";
const OPENAPI: &str = include_str!("../../../web/public/developers/openapi.json");

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pnw_{n:x}");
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

/// 20 Dec 2026, 12:00 UTC.
fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap()
}

struct World {
    svc: Service,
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
    let svc = Service::new(
        st.clone(),
        cg,
        OWNER,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    let treasury = addr(201, 9);
    let c = Arc::new(Community::new(Config {
        mint: addr(200, 9),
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
    c.set_now(Some(t0()));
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
        url,
        http: reqwest::Client::new(),
        _db: db,
        _dir: dir,
    })
}

/// A coin in the fixture: its pool and mint, symbol, start, big narrative
/// and cultural tag, what it claims, and its first-hour buyers.
struct Coin {
    pool: String,
    mint: String,
    symbol: &'static str,
    at: DateTime<Utc>,
    big: &'static str,
    culture: &'static str,
    software: bool,
    buyers: i32,
}

impl World {
    fn pg(&self) -> &sqlx::PgPool {
        &self.svc.store.pg
    }

    async fn get(&self, path: &str) -> (u16, Value) {
        let r = self
            .http
            .get(format!("{}{path}", self.url))
            .send()
            .await
            .unwrap();
        let s = r.status().as_u16();
        let v = r.json().await.unwrap_or(Value::Null);
        if let Ok(dir) = std::env::var("MB_NWIRE_DUMP") {
            let name: String = path
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            let _ = std::fs::write(
                format!("{dir}/{s}{name}.json"),
                serde_json::to_string_pretty(&v).unwrap(),
            );
        }
        (s, v)
    }

    async fn culture_tag(&self, slug: &str, label: &str, parent: &str) {
        assert!(
            nstore::insert_tag(
                self.pg(),
                &NewTag {
                    slug,
                    kind: "culture",
                    label,
                    description: "A narrative for the tests.",
                    aliases: &[],
                    parent: Some(parent),
                    color: None,
                    sort: 100,
                    proposed_by: "model",
                    // A tag already shown (TM-68: the model's new ones wait).
                    status: "active",
                },
                "model",
            )
            .await
            .unwrap()
        );
    }

    /// A graduate read by the brain: its pool, its 1-hour look (SOL of 85
    /// at the start), what it is about, its tags, creator and buyers.
    async fn coin(&self, c: &Coin, i: usize, sol_1h: f64) {
        sqlx::query(
            "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, symbol, name, decimals,
                base_raw, quote_raw, base_vault, quote_vault, lp_mint, mint_facts)
             VALUES ($1, $2, $3, 1, $4, $5, $5, 6, 206900000000000, 85000000000, $6, $7, $8, '{}')",
        )
        .bind(&c.pool)
        .bind(&c.mint)
        .bind(format!("sig-{}", c.pool))
        .bind(c.at)
        .bind(c.symbol)
        .bind(format!("bv-{}", c.pool))
        .bind(format!("qv-{}", c.pool))
        .bind(format!("lp-{}", c.pool))
        .execute(self.pg())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO community_looks (pool, stage, at, facts) VALUES ($1, '1h', $2, $3)",
        )
        .bind(&c.pool)
        .bind(c.at + Span::hours(1))
        .bind(json!({"sol": sol_1h, "sol_start": 85.0, "trades": 300}))
        .execute(self.pg())
        .await
        .unwrap();
        nstore::put_coin(
            self.pg(),
            &CoinNarrative {
                mint: c.mint.clone(),
                pool: Some(c.pool.clone()),
                source: "graduation".into(),
                started_at: c.at,
                state: "done".into(),
                about: Some(format!("A coin about {}.", c.culture)),
                shown: true,
                claims_software: Some(c.software),
                confidence: Some("high".into()),
                at: c.at,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        nstore::set_links(self.pg(), "coin", &c.mint, c.big, Some(c.culture))
            .await
            .unwrap();
        nstore::put_creators(
            self.pg(),
            &[(c.mint.clone(), c.pool.clone(), Some(format!("creator-{i}")))],
            &json!([]),
        )
        .await
        .unwrap();
        let n = c.buyers;
        nstore::put_buyers(
            self.pg(),
            &c.mint,
            &BuyersRead {
                state: "done".into(),
                trades_1h: n * 3,
                tx_read: n * 3,
                buyers: n + 5,
                snipers: 3,
                clustered: 2,
                split: 0,
                organic: n,
                organic_est: n,
                exact: true,
                organic_wallets: (0..n).map(|k| format!("{}-w{k}", c.mint)).collect(),
                note: None,
                reads: 3,
                evidence: json!([]),
            },
        )
        .await
        .unwrap();
    }

    /// The coin's substance check, done with `class` (a repo for code and
    /// developer), or not finished (`class` None).
    async fn checked(&self, c: &Coin, class: Option<&str>) {
        let repo = matches!(class, Some("code" | "developer")).then(|| RepoFacts {
            full_name: "acme/swarm".into(),
            url: "https://github.com/acme/swarm".into(),
            owner: "acme".into(),
            created_at: (c.at - Span::days(120)).timestamp(),
            has_code: true,
            source_files: Some(42),
            ..Default::default()
        });
        let label = match class {
            Some("pure") => "Pure narrative",
            Some("code") => "Links a repo with code",
            Some("developer") => "Its project names this coin",
            _ => "",
        };
        let facts = Facts {
            claims_software: Some(c.software),
            text_read: true,
            graduated: true,
            links: repo
                .as_ref()
                .map(|r| vec![r.url.clone()])
                .unwrap_or_default(),
            repo,
            ..Default::default()
        };
        sstore::put(
            self.pg(),
            &Substance {
                mint: c.mint.clone(),
                pool: Some(c.pool.clone()),
                started_at: c.at,
                state: if class.is_some() { "done" } else { "failed" }.into(),
                class: class.map(String::from),
                claims: Some(c.software),
                repo_url: facts.repo.as_ref().map(|r| r.url.clone()),
                facts: serde_json::to_value(&facts).unwrap(),
                words: if class.is_some() {
                    format!("{label}: the words the check wrote. And a second sentence.")
                } else {
                    String::new()
                },
                evidence: json!([{"kind": "github_repo", "url": "https://github.com/acme/swarm"}]),
                error: class.is_none().then(|| "GitHub didn't answer".to_string()),
                checked_at: t0() - Span::hours(1),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    }

    /// Pope Leo (three coins: one pure, one not checked, one whose check
    /// didn't finish) and Agent swarm (one backed by code, one with its
    /// developer involved); a Wikipedia trend and series and a Google
    /// Trends trend for Pope Leo, a Bluesky trend for Agent swarm; the
    /// day's run of which sources came first.
    async fn fixture(&self) -> (Vec<Coin>, Vec<Coin>) {
        self.culture_tag("pope-leo", "Pope Leo", "people").await;
        self.culture_tag("agent-swarm", "Agent swarm", "ai").await;
        let pope: Vec<Coin> = (0..3u8)
            .map(|i| Coin {
                pool: addr(10 + i, 1),
                mint: addr(10 + i, 2),
                symbol: ["LEO", "POPE", "HABEMUS"][i as usize],
                at: t0() - Span::hours(40 - i as i64 * 10),
                big: "people",
                culture: "pope-leo",
                software: false,
                buyers: 40 + i as i32,
            })
            .collect();
        let swarm: Vec<Coin> = (0..2u8)
            .map(|i| Coin {
                pool: addr(20 + i, 1),
                mint: addr(20 + i, 2),
                symbol: ["SWARM", "HIVE"][i as usize],
                at: t0() - Span::hours(30 - i as i64 * 10),
                big: "ai",
                culture: "agent-swarm",
                software: true,
                buyers: 30 + i as i32,
            })
            .collect();
        for (i, c) in pope.iter().chain(swarm.iter()).enumerate() {
            self.coin(c, i, if i % 2 == 0 { 70.0 } else { 5.0 }).await;
        }
        self.checked(&pope[0], Some("pure")).await;
        self.checked(&pope[2], None).await;
        self.checked(&swarm[0], Some("code")).await;
        self.checked(&swarm[1], Some("developer")).await;

        // Culture: trends linked to the tags, Wikipedia's daily views.
        let wiki = "https://en.wikipedia.org/wiki/Pope_Leo_XIV";
        let ids = cstore::upsert_trends(
            self.pg(),
            "wikipedia",
            t0() - Span::hours(60),
            &[NewItem {
                key: "Pope_Leo_XIV".into(),
                title: "Pope Leo XIV".into(),
                context: vec![],
                url: Some(wiki.into()),
                value: Some(1_240_000.0),
                unit: "views".into(),
                rank: 1,
                started_at: None,
            }],
            None,
        )
        .await
        .unwrap();
        nstore::set_links(
            self.pg(),
            "trend",
            &ids[0].0.to_string(),
            "people",
            Some("pope-leo"),
        )
        .await
        .unwrap();
        let ids = cstore::upsert_trends(
            self.pg(),
            "google_trends",
            t0() - Span::hours(50),
            &[NewItem {
                key: "pope leo".into(),
                title: "pope leo".into(),
                context: vec![],
                url: Some("javascript:alert(1)".into()),
                value: Some(500_000.0),
                unit: "searches".into(),
                rank: 2,
                started_at: None,
            }],
            None,
        )
        .await
        .unwrap();
        nstore::set_links(
            self.pg(),
            "trend",
            &ids[0].0.to_string(),
            "people",
            Some("pope-leo"),
        )
        .await
        .unwrap();
        let ids = cstore::upsert_trends(
            self.pg(),
            "bluesky",
            t0() - Span::hours(20),
            &[NewItem {
                key: "agent swarms".into(),
                title: "Agent swarms".into(),
                context: vec![],
                url: None,
                value: Some(900.0),
                unit: "posts".into(),
                rank: 3,
                started_at: None,
            }],
            None,
        )
        .await
        .unwrap();
        nstore::set_links(
            self.pg(),
            "trend",
            &ids[0].0.to_string(),
            "ai",
            Some("agent-swarm"),
        )
        .await
        .unwrap();
        let day = |k: i64| {
            (t0() - Span::days(k))
                .date_naive()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
        };
        cstore::put_series(
            self.pg(),
            "pope-leo",
            "wikipedia",
            &[(day(3), 1_000.0), (day(2), 9_000.0), (day(1), 30_000.0)],
            "views",
            86_400,
            "Pope Leo XIV",
            Some(wiki),
            None,
            t0(),
        )
        .await
        .unwrap();
        cstore::put_run(
            self.pg(),
            t0() - Span::hours(2),
            30,
            &json!({
                "min_tries": 5, "lead_window_h": 72, "rise_participation": 20,
                "sources": [
                    {"source": "wikipedia", "label": "Wikipedia page views", "hits": 4, "tries": 7, "lead_hours": 22.5},
                    {"source": "google_trends", "label": "Google Trends", "hits": 1, "tries": 2, "lead_hours": 9.0},
                ],
                "tries": [],
            }),
            "What came first this month",
            "Wikipedia's page views came before Pump's narratives 4 times in 7.",
            None,
            None,
        )
        .await
        .unwrap();
        (pope, swarm)
    }
}

fn find<'a>(list: &'a Value, slug: &str) -> &'a Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|n| n["tag"]["slug"] == slug)
        .unwrap_or_else(|| panic!("{slug} in {list}"))
}

fn is_tag(t: &Value) {
    assert!(t["slug"].is_string(), "{t}");
    assert!(t["label"].is_string(), "{t}");
    assert!(t["parent"].is_string() || t["parent"].is_null(), "{t}");
    assert!(t["color"].is_string() || t["color"].is_null(), "{t}");
}

#[tokio::test]
async fn the_ranking_carries_substance_so_the_code_backed_filter_is_one_read() {
    let Some(w) = world().await else { return };
    w.fixture().await;
    let (s, v) = w.get("/api/community/narratives?days=7").await;
    assert_eq!(s, 200, "{v}");
    // rankingOf: format, days, pump and each narrative's tag, kind,
    // participation, survival, stage.
    assert_eq!(v["format"], "mb-narratives/1");
    assert_eq!(v["days"], 7);
    assert!(v["pump"]["participation"].is_number());
    let list = &v["narratives"];
    for n in list.as_array().unwrap() {
        is_tag(&n["tag"]);
        assert!(n["kind"] == "big" || n["kind"] == "culture", "{n}");
        assert!(n["participation"].is_number(), "{n}");
        assert!(n["survival"]["1h"]["known"].is_number(), "{n}");
        // backedOf: every narrative carries its coins by class.
        let sub = &n["substance"];
        for k in [
            "checked",
            "pure",
            "claims_no_code",
            "code",
            "developer",
            "unchecked",
        ] {
            assert!(sub[k].is_number(), "{k} in {n}");
        }
    }
    let swarm = &find(list, "agent-swarm")["substance"];
    assert_eq!(
        (
            swarm["checked"].as_i64(),
            swarm["code"].as_i64(),
            swarm["developer"].as_i64()
        ),
        (Some(2), Some(1), Some(1))
    );
    // A big narrative counts its cultural tags' coins (each coin is linked
    // to both layers).
    assert_eq!(find(list, "ai")["substance"]["code"], 1);
    let pope = &find(list, "pope-leo")["substance"];
    assert_eq!(pope["checked"], 1, "{pope}");
    assert_eq!(pope["pure"], 1);
    // Not checked, and a check that didn't finish, are waiting.
    assert_eq!(pope["unchecked"], 2);
    assert_eq!(find(list, "people")["substance"]["code"], 0);
    // The window is the ranking's: a day back leaves the older coins out.
    let (_, day) = w.get("/api/community/narratives?days=1").await;
    let total: i64 = day["narratives"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["kind"] == "culture")
        .map(|n| {
            n["substance"]["checked"].as_i64().unwrap()
                + n["substance"]["unchecked"].as_i64().unwrap()
        })
        .sum();
    // Pope Leo's newest coin (its check didn't finish) and Agent swarm's
    // newest (developer involved).
    assert_eq!(total, 2, "{day}");
}

#[tokio::test]
async fn a_narratives_page_carries_each_checked_coins_class() {
    let Some(w) = world().await else { return };
    let (pope, _) = w.fixture().await;
    let (s, v) = w.get("/api/community/narratives/tags/pope-leo").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["status"], "active");
    let coins = v["coins"].as_array().unwrap();
    assert_eq!(coins.len(), 3);
    // coinOf: the fields a coin's row reads.
    for c in coins {
        assert!(c["mint"].is_string(), "{c}");
        assert!(c["symbol"].is_string(), "{c}");
        assert!(c["started_at"].is_number(), "{c}");
        assert!(c["graduated"].is_boolean(), "{c}");
        assert!(c["buyers_state"].is_string(), "{c}");
        for t in c["tags"].as_array().unwrap() {
            is_tag(t);
        }
    }
    let of = |m: &str| coins.iter().find(|c| c["mint"] == m).unwrap();
    assert_eq!(
        of(&pope[0].mint)["substance"],
        json!({"class": "pure", "label": "Pure narrative"})
    );
    // Not checked, or a check that didn't finish: no class (the key left out).
    assert!(of(&pope[1].mint).get("substance").is_none());
    assert!(of(&pope[2].mint).get("substance").is_none());
    // A merged tag's answer stays as it was (no coins key added).
    sqlx::query("UPDATE community_tags SET status = 'merged', merged_into = 'pope-leo' WHERE slug = 'agent-swarm'")
        .execute(w.pg())
        .await
        .unwrap();
    let (_, m) = w.get("/api/community/narratives/tags/agent-swarm").await;
    assert_eq!(m["status"], "merged", "{m}");
    assert!(m.get("coins").is_none(), "{m}");
}

#[tokio::test]
async fn a_tags_culture_and_the_trends_read_as_the_page_reads_them() {
    let Some(w) = world().await else { return };
    w.fixture().await;
    let (s, v) = w
        .get("/api/community/narratives/tags/pope-leo/culture?days=30")
        .await;
    assert_eq!(s, 200, "{v}");
    // cultureOf: slug, days, signals, pump, order, sources, min_tries.
    assert_eq!(v["slug"], "pope-leo");
    assert_eq!(v["days"], 30);
    let signals = v["signals"].as_array().unwrap();
    // Two trends and three days of Wikipedia's views.
    assert_eq!(signals.len(), 5, "{v}");
    for x in signals {
        assert!(x["source"].is_string(), "{x}");
        assert!(x["label"].is_string(), "{x}");
        assert!(x["title"].is_string(), "{x}");
        assert!(x["at"].is_i64(), "epoch milliseconds: {x}");
        assert!(x["value"].is_number() || x["value"].is_null(), "{x}");
        assert!(x["unit"].is_string(), "{x}");
        assert!(x["url"].is_string() || x["url"].is_null(), "{x}");
    }
    // Oldest first.
    let ats: Vec<i64> = signals.iter().map(|x| x["at"].as_i64().unwrap()).collect();
    assert!(ats.windows(2).all(|p| p[0] <= p[1]), "{ats:?}");
    // The units the page words: a trend's, and a series' by the day.
    let units: Vec<&str> = signals.iter().filter_map(|x| x["unit"].as_str()).collect();
    assert!(units.contains(&"views"), "{units:?}");
    assert!(units.contains(&"searches"), "{units:?}");
    assert!(units.contains(&"views_per_day"), "{units:?}");
    // A URL is passed as stored; the page links only https ones (httpsOf).
    assert!(signals.iter().any(|x| x["url"] == "javascript:alert(1)"));
    // Pump's side by day.
    let pump = v["pump"].as_array().unwrap();
    assert!(!pump.is_empty());
    for d in pump {
        assert!(d["day"].as_str().is_some_and(|s| s.len() == 10), "{d}");
        for k in ["organic_buyers", "graduations", "coins"] {
            assert!(d[k].is_number(), "{k} in {d}");
        }
    }
    // The order of events: null, or the four fields.
    let o = &v["order"];
    assert!(
        o.is_null()
            || (o["lead_hours"].is_number() || o["lead_hours"].is_null())
                && (o["words"].is_string() || o["words"].is_null()),
        "{o}"
    );
    // Each source's record in the latest run, and the run's floor.
    let srcs = v["sources"].as_array().unwrap();
    let wiki = srcs.iter().find(|x| x["source"] == "wikipedia").unwrap();
    assert_eq!(
        (wiki["hits"].as_u64(), wiki["tries"].as_u64()),
        (Some(4), Some(7))
    );
    assert_eq!(wiki["lead_hours"], 22.5);
    let gt = srcs
        .iter()
        .find(|x| x["source"] == "google_trends")
        .unwrap();
    assert_eq!(gt["tries"], 2);
    assert_eq!(v["min_tries"], 5);

    // A big narrative has signals through its cultural tags' trends.
    let (s, people) = w
        .get("/api/community/narratives/tags/people/culture?days=30")
        .await;
    assert_eq!(s, 200);
    assert!(people["signals"].as_array().unwrap().len() >= 2, "{people}");
    // No such tag: 404 (the section stays hidden).
    let (s, _) = w
        .get("/api/community/narratives/tags/no-such-tag/culture?days=30")
        .await;
    assert_eq!(s, 404);

    // trendsOf: id, title, source, at and each one's tags (big first).
    let (s, t) = w.get("/api/community/culture/trends?hours=168").await;
    assert_eq!(s, 200, "{t}");
    let trends = t["trends"].as_array().unwrap();
    assert_eq!(trends.len(), 3);
    for x in trends {
        assert!(x["id"].is_i64(), "{x}");
        assert!(x["title"].is_string() && x["source"].is_string(), "{x}");
        assert!(x["at"].is_i64(), "{x}");
        let tags = x["tags"].as_array().unwrap();
        assert_eq!(tags.len(), 2, "{x}");
        tags.iter().for_each(is_tag);
        assert!(tags[0]["parent"].is_null(), "big narrative first: {x}");
    }
    let linked: Vec<&str> = trends
        .iter()
        .flat_map(|x| x["tags"].as_array().unwrap())
        .filter_map(|g| g["slug"].as_str())
        .collect();
    for s in ["people", "pope-leo", "ai", "agent-swarm"] {
        assert!(linked.contains(&s), "{s} in {linked:?}");
    }
}

#[tokio::test]
async fn a_tags_classes_and_a_coins_check_read_as_the_page_reads_them() {
    let Some(w) = world().await else { return };
    let (pope, swarm) = w.fixture().await;
    // tagSubstanceOf: slug and each class's coins, graduated, alive and
    // known at 1 hour and 24 hours; the words and the coins waiting.
    let (s, v) = w
        .get("/api/community/narratives/tags/agent-swarm/substance?days=30")
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["slug"], "agent-swarm");
    let classes = v["classes"].as_array().unwrap();
    let names: Vec<&str> = classes.iter().filter_map(|c| c["class"].as_str()).collect();
    assert_eq!(names, ["pure", "claims_no_code", "code", "developer"]);
    for c in classes {
        for k in [
            "coins",
            "graduated",
            "alive_1h",
            "alive_24h",
            "known_1h",
            "known_24h",
        ] {
            assert!(c[k].is_number(), "{k} in {c}");
        }
    }
    let code = classes.iter().find(|c| c["class"] == "code").unwrap();
    assert_eq!(
        (code["coins"].as_i64(), code["graduated"].as_i64()),
        (Some(1), Some(1))
    );
    // Its pool lost most of its SOL in the first hour; the developer's coin
    // kept it.
    assert_eq!(
        (code["alive_1h"].as_i64(), code["known_1h"].as_i64()),
        (Some(0), Some(1))
    );
    let dev = classes.iter().find(|c| c["class"] == "developer").unwrap();
    assert_eq!(
        (dev["alive_1h"].as_i64(), dev["known_1h"].as_i64()),
        (Some(1), Some(1))
    );
    assert!(
        v["words"].as_str().unwrap().starts_with("Of 2 coins"),
        "{v}"
    );
    assert_eq!(v["unchecked"], 0);
    let (_, p) = w
        .get("/api/community/narratives/tags/pope-leo/substance?days=30")
        .await;
    assert_eq!(p["unchecked"], 2, "{p}");
    let (s, _) = w
        .get("/api/community/narratives/tags/no-such-tag/substance")
        .await;
    assert_eq!(s, 404);

    // coinSubstanceOf: mint, class, label, words, repo {url, owner}.
    let (s, c) = w
        .get(&format!(
            "/api/community/narratives/coins/{}/substance",
            swarm[0].mint
        ))
        .await;
    assert_eq!(s, 200, "{c}");
    assert_eq!(c["mint"], swarm[0].mint.as_str());
    assert_eq!(c["class"], "code");
    assert_eq!(c["label"], "Links a repo with code");
    // The words start with the label (the page shows it once).
    assert!(
        c["words"]
            .as_str()
            .unwrap()
            .starts_with("Links a repo with code: "),
        "{c}"
    );
    assert_eq!(c["repo"]["url"], "https://github.com/acme/swarm");
    assert_eq!(c["repo"]["owner"], "acme");
    assert!(c["checked_at"].is_i64());
    assert!(
        c["sources"].as_array().unwrap().contains(&json!("github")),
        "{c}"
    );
    // By its pool too.
    let (s, by_pool) = w
        .get(&format!(
            "/api/community/narratives/coins/{}/substance",
            swarm[0].pool
        ))
        .await;
    assert_eq!(s, 200);
    assert_eq!(by_pool["mint"], swarm[0].mint.as_str());
    // Read but not checked: class null (the label stays hidden).
    let (s, n) = w
        .get(&format!(
            "/api/community/narratives/coins/{}/substance",
            pope[1].mint
        ))
        .await;
    assert_eq!(s, 200);
    assert!(n["class"].is_null(), "{n}");
    // A check that didn't finish: class null too.
    let (_, f) = w
        .get(&format!(
            "/api/community/narratives/coins/{}/substance",
            pope[2].mint
        ))
        .await;
    assert!(f["class"].is_null(), "{f}");
    // Never read: 404.
    let (s, _) = w
        .get(&format!(
            "/api/community/narratives/coins/{}/substance",
            addr(99, 2)
        ))
        .await;
    assert_eq!(s, 404);
}

/// `(METHOD, path)` for every `.route(...)` in a router's source (as the
/// developers' OpenAPI test reads them).
fn routes_in(src: &str) -> Vec<(String, String)> {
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
                out.push((mth.to_uppercase(), path.to_string()));
            }
        }
    }
    out
}

/// Every public GET of the narratives', the culture radar's, the substance
/// check's and narrative breadth's routers is in the OpenAPI document, and every path it
/// lists under their prefixes is one of them (owner routes stay out).
#[test]
fn the_openapi_document_lists_every_public_narratives_culture_and_substance_get() {
    let mut router: Vec<(String, String)> = [
        include_str!("../src/community/narratives/http.rs"),
        include_str!("../src/community/narratives_ui/http.rs"),
        include_str!("../src/community/narratives_viz/http.rs"),
        include_str!("../src/community/culture/http.rs"),
        include_str!("../src/community/substance/http.rs"),
        include_str!("../src/community/cvp/http.rs"),
        include_str!("../src/community/breadth/http.rs"),
        include_str!("../src/community/narr_views/http.rs"),
    ]
    .iter()
    .flat_map(|s| routes_in(s))
    .filter(|(m, p)| m == "GET" && !p.starts_with("/api/community/owner/"))
    .collect();
    router.sort();
    router.dedup();
    assert!(router.len() >= 14, "{router:?}");
    let spec: Value = serde_json::from_str(OPENAPI).unwrap();
    let prefixes = [
        "/api/community/narratives",
        "/api/community/culture",
        "/api/community/substance",
    ];
    let mut documented: Vec<(String, String)> = vec![];
    for (path, item) in spec["paths"].as_object().unwrap() {
        if !prefixes.iter().any(|p| path.starts_with(p)) {
            continue;
        }
        for mth in ["get", "post", "delete", "put", "patch"] {
            if item.get(mth).is_some() {
                documented.push((mth.to_uppercase(), path.clone()));
            }
        }
    }
    documented.sort();
    let missing: Vec<_> = router.iter().filter(|r| !documented.contains(r)).collect();
    let extra: Vec<_> = documented.iter().filter(|r| !router.contains(r)).collect();
    assert!(missing.is_empty(), "missing from openapi.json: {missing:?}");
    assert!(
        extra.is_empty(),
        "openapi.json lists routes the routers lack: {extra:?}"
    );
}

/// Culture vs Pump's documented shape says what the page sends at the big
/// level: why (`level_reason`), and a culture match of the page's own (the
/// ranking's stays for cultural narratives, null for big ones: review F11);
/// the movement's `compare.people_by` (F7).
#[test]
fn the_openapi_document_says_whose_culture_match_and_why_by_big_narrative() {
    let spec: Value = serde_json::from_str(OPENAPI).unwrap();
    let d = spec["components"]["schemas"]["CultureVsPump"]["description"]
        .as_str()
        .unwrap();
    assert!(!d.contains("as in the ranking"), "{d}");
    assert!(d.contains("at `big` this page's own"), "{d}");
    assert!(
        d.contains("`level_reason`") && d.contains("`none_comparable`"),
        "{d}"
    );
    let ranking = spec["components"]["schemas"]["Narratives"]["description"]
        .as_str()
        .unwrap_or_default();
    assert!(ranking.contains("null for big narratives"), "{ranking}");
    let m = spec["components"]["schemas"]["NarrativesMovement"]["description"]
        .as_str()
        .unwrap();
    assert!(m.contains("`people_by`"), "{m}");
}
