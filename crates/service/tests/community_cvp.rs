//! Culture vs Pump against a real database: the page
//! (`/api/community/narratives/culture`), the ranking's `culture_match`
//! and Ask's `culture_vs_pump`, on fixture narratives, trends and coins:
//!
//! - every trend the radar saw beside the narrative it links to, which came
//!   first and by how many hours as the radar saw it ("isn't known" for a
//!   narrative older than the radar), each side's strength, each source's
//!   record by TM-80's rules;
//! - the held-back corner: a narrative hot in culture whose coins have no
//!   real buyers never appears on the page, in the ranking's scores or in
//!   Ask's answers (nor a hidden trend, TM-81, nor a tag waiting for
//!   review, TM-68);
//! - the score as the formula says, the quadrants, the 30 s kept answer;
//! - Ask reads code-made fields only (no trend title reaches it).
//!
//! Needs `MB_TEST_DATABASE_URL` (each test makes and drops its own
//! database).

use std::collections::HashSet;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::ask::{AskSettings, tools};
use mb_service::community::culture::{Cfg, leads};
use mb_service::community::cvp;
use mb_service::community::{Community, Config, Network, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community_culture::{self as cstore, NewItem, NewRead};
use mb_store::community_narratives::{self as nstore, BuyersRead, CoinNarrative, NewTag};
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-cvp-tests-0123456789abcdefgh";

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pcvp_{n:x}");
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

fn h(hours: i64) -> DateTime<Utc> {
    t0() - Span::hours(hours)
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
        c,
        url,
        http: reqwest::Client::new(),
        _db: db,
        _dir: dir,
    })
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
        if let Ok(dir) = std::env::var("MB_CVP_DUMP") {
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

    async fn culture_tag(&self, slug: &str, label: &str, parent: &str, status: &str) {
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
                    status,
                },
                "model",
            )
            .await
            .unwrap()
        );
    }

    /// A graduate read by the brain, with its tags, creator and organic
    /// first-hour buyers (0: counted, none organic).
    async fn coin(&self, seed: u8, at: DateTime<Utc>, big: &str, culture: &str, buyers: i32) {
        let (pool, mint) = (addr(seed, 1), addr(seed, 2));
        sqlx::query(
            "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, symbol, name, decimals,
                base_raw, quote_raw, base_vault, quote_vault, lp_mint, mint_facts)
             VALUES ($1, $2, $3, 1, $4, $5, $5, 6, 206900000000000, 85000000000, $6, $7, $8, '{}')",
        )
        .bind(&pool)
        .bind(&mint)
        .bind(format!("sig-{pool}"))
        .bind(at)
        .bind(format!("C{seed}"))
        .bind(format!("bv-{pool}"))
        .bind(format!("qv-{pool}"))
        .bind(format!("lp-{pool}"))
        .execute(self.pg())
        .await
        .unwrap();
        nstore::put_coin(
            self.pg(),
            &CoinNarrative {
                mint: mint.clone(),
                pool: Some(pool.clone()),
                source: "graduation".into(),
                started_at: at,
                state: "done".into(),
                about: Some(format!("A coin about {culture}.")),
                shown: true,
                claims_software: Some(false),
                confidence: Some("high".into()),
                at,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        nstore::set_links(self.pg(), "coin", &mint, big, Some(culture))
            .await
            .unwrap();
        nstore::put_creators(
            self.pg(),
            &[(mint.clone(), pool.clone(), Some(format!("creator-{seed}")))],
            &json!([]),
        )
        .await
        .unwrap();
        nstore::put_buyers(
            self.pg(),
            &mint,
            &BuyersRead {
                state: "done".into(),
                trades_1h: buyers * 3 + 9,
                tx_read: buyers * 3 + 9,
                buyers: buyers + 5,
                snipers: 3,
                clustered: 2,
                split: 0,
                organic: buyers,
                organic_est: buyers,
                exact: true,
                organic_wallets: (0..buyers).map(|k| format!("{mint}-w{k}")).collect(),
                note: None,
                reads: 3,
                evidence: json!([]),
            },
        )
        .await
        .unwrap();
    }

    /// A trend from `source`'s list, first seen at `at`, linked to `culture`
    /// under `big`. Its id.
    #[allow(clippy::too_many_arguments)]
    async fn trend(
        &self,
        source: &str,
        title: &str,
        at: DateTime<Utc>,
        value: f64,
        unit: &str,
        big: &str,
        culture: &str,
    ) -> i64 {
        let ids = cstore::upsert_trends(
            self.pg(),
            source,
            at,
            &[NewItem {
                key: title.to_lowercase(),
                title: title.into(),
                context: vec![],
                url: Some(format!("https://example.org/{}", title.replace(' ', "_"))),
                value: Some(value),
                unit: unit.into(),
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
            big,
            Some(culture),
        )
        .await
        .unwrap();
        ids[0].0
    }

    /// The fixture:
    /// - Pope Leo: trends from Wikipedia (Dec 18 00:00) and Google (10:00)
    ///   before its first coin (Dec 18 20:00): culture first by 20 hours;
    ///   three coins with real buyers.
    /// - Agent swarm: two coins (first Dec 19 06:00), a Bluesky trend
    ///   after (16:00): Pump first by 10 hours.
    /// - Old meme: its first coin (Dec 12) came before the radar read
    ///   anything (Dec 14): isn't known; a coin with buyers this week.
    /// - Hat cat: one coin with many buyers, a trend 22 hours before it.
    /// - Ghost: hot in culture (four sources), one coin with no real
    ///   buyers: the held-back corner.
    /// - Queued tag: a model-made tag waiting for review (TM-68), with
    ///   buyers and a trend.
    /// - A trend the owner hid (TM-81), linked to Pope Leo.
    /// - The day's run: each source's record.
    async fn fixture(&self) {
        self.culture_tag("pope-leo", "Pope Leo", "people", "active")
            .await;
        self.culture_tag("agent-swarm", "Agent swarm", "ai", "active")
            .await;
        self.culture_tag("old-meme", "Old meme", "internet", "active")
            .await;
        self.culture_tag("hat-cat", "Hat Cat", "animals", "active")
            .await;
        self.culture_tag("ghost", "Ghost", "events", "active").await;
        self.culture_tag("queued-tag", "Queued Tag", "events", "pending")
            .await;
        // The radar's first read: Dec 14.
        cstore::add_read(
            self.pg(),
            &NewRead {
                source: "google_trends".into(),
                what: "list".into(),
                r#ref: None,
                at: Utc.with_ymd_and_hms(2026, 12, 14, 0, 0, 0).unwrap(),
                ok: true,
                status: Some(200),
                items: 10,
                url: "https://trends.google.com/trending/rss?geo=US".into(),
                error: None,
                ms: Some(120),
                raw_bytes: Some(1000),
                raw_hash: None,
                evidence: None,
                data_day: None,
            },
        )
        .await
        .unwrap();
        // Coins.
        for (i, (at, n)) in [(h(40), 40), (h(30), 41), (h(20), 42)].iter().enumerate() {
            self.coin(10 + i as u8, *at, "people", "pope-leo", *n).await;
        }
        self.coin(20, h(30), "ai", "agent-swarm", 30).await;
        self.coin(21, h(20), "ai", "agent-swarm", 31).await;
        self.coin(30, h(8 * 24), "internet", "old-meme", 15).await;
        self.coin(31, h(10), "internet", "old-meme", 20).await;
        self.coin(40, h(8), "animals", "hat-cat", 300).await;
        self.coin(50, h(15), "events", "ghost", 0).await;
        self.coin(60, h(12), "events", "queued-tag", 50).await;
        // Trends.
        self.trend(
            "wikipedia",
            "Pope Leo XIV",
            h(60),
            1_240_000.0,
            "views",
            "people",
            "pope-leo",
        )
        .await;
        self.trend(
            "google_trends",
            "pope leo",
            h(50),
            500_000.0,
            "searches",
            "people",
            "pope-leo",
        )
        .await;
        self.trend(
            "bluesky",
            "Agent swarms",
            h(20),
            900.0,
            "posts",
            "ai",
            "agent-swarm",
        )
        .await;
        self.trend(
            "bluesky",
            "Old meme returns",
            h(5),
            300.0,
            "posts",
            "internet",
            "old-meme",
        )
        .await;
        self.trend(
            "kalshi",
            "Hat cat contest",
            h(30),
            12_000.0,
            "contracts",
            "animals",
            "hat-cat",
        )
        .await;
        for (src, unit) in [
            ("google_trends", "searches"),
            ("wikipedia", "views"),
            ("bluesky", "posts"),
            ("polymarket", "usd_24h"),
        ] {
            self.trend(
                src,
                &format!("Ghost signal {src}"),
                h(30),
                2_000_000.0,
                unit,
                "events",
                "ghost",
            )
            .await;
        }
        self.trend(
            "google_trends",
            "Queued thing",
            h(10),
            100_000.0,
            "searches",
            "events",
            "queued-tag",
        )
        .await;
        let hidden = self
            .trend(
                "google_trends",
                "Secret hidden thing",
                h(45),
                900_000.0,
                "searches",
                "people",
                "pope-leo",
            )
            .await;
        assert!(
            cstore::hide_trend(self.pg(), hidden, Some("owner"))
                .await
                .unwrap()
        );
        // The order of events, as the radar's hourly pass stores it.
        let cfg = Cfg::load(&self.svc).await.unwrap();
        assert!(
            leads::orders_pass(&self.svc, &cfg, t0(), true)
                .await
                .unwrap()
                >= 4
        );
        // Each source's record in the day's run (TM-80's rules).
        cstore::put_run(
            self.pg(),
            t0() - Span::hours(2),
            30,
            &json!({
                "min_tries": 5, "lead_window_h": 72, "rise_participation": 20,
                "sources": [
                    {"source": "wikipedia", "label": "Wikipedia", "hits": 4, "tries": 7, "lead_hours": 22.5},
                    {"source": "google_trends", "label": "Google Trends", "hits": 10, "tries": 25, "lead_hours": 9.0},
                    {"source": "bluesky", "label": "Bluesky", "hits": 1, "tries": 3},
                ],
                "tries": [{"slug": "ghost", "source": "google_trends", "title": "Ghost signal google_trends"}],
            }),
            "Which outside signals came before Pump's narratives",
            "Memo.",
            None,
            None,
        )
        .await
        .unwrap();
    }

    async fn lookup(&self, input: Value) -> Result<tools::Out, tools::Miss> {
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
        tools::run(&mut cx, "culture_vs_pump", &input).await
    }
}

fn find<'a>(list: &'a Value, slug: &str) -> Option<&'a Value> {
    list.as_array()
        .unwrap()
        .iter()
        .find(|n| n["tag"]["slug"] == slug)
}

/// Nothing of the held-back corner, the hidden trend or the tag waiting
/// for review anywhere in `v`.
fn none_held_back(v: &Value) {
    let s = v.to_string().to_lowercase();
    for w in ["ghost", "queued", "secret hidden"] {
        assert!(!s.contains(w), "{w} in {v}");
    }
}

#[tokio::test]
async fn the_page_sets_each_trend_beside_its_narrative_and_never_the_held_back_corner() {
    let Some(w) = world().await else { return };
    w.fixture().await;
    let (s, v) = w.get("/api/community/narratives/culture?days=7").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["format"], "mb-culture-vs-pump/1");
    assert_eq!(v["days"], 7);
    assert_eq!(
        v["radar_since"],
        Utc.with_ymd_and_hms(2026, 12, 14, 0, 0, 0)
            .unwrap()
            .timestamp_millis()
    );
    none_held_back(&v);
    assert!(
        v["formula"]
            .as_str()
            .unwrap()
            .contains("100 × √(culture × Pump) × timing")
    );
    assert!(
        v["not_shown"]
            .as_str()
            .unwrap()
            .contains("read close to a tip")
    );

    // The linked narratives with real buyers, best match first.
    let ns = &v["narratives"];
    let slugs: Vec<&str> = ns
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["tag"]["slug"].as_str().unwrap())
        .collect();
    assert_eq!(slugs.len(), 4, "{slugs:?}");
    assert_eq!(slugs[0], "pope-leo");
    let pope = find(ns, "pope-leo").unwrap();
    assert_eq!(pope["big"]["slug"], "people");
    assert_eq!(pope["people"], 3 + 123);
    assert_eq!(pope["graduations"], 3);
    assert_eq!(pope["heat"], 2, "Wikipedia and Google, one day each");
    assert_eq!(pope["first"], "culture");
    assert_eq!(pope["lead_hours"], 20.0);
    assert_eq!(pope["culture_source"], "wikipedia");
    assert_eq!(
        pope["first_words"],
        "Culture first by 20 hours, as the radar saw it (Wikipedia)."
    );
    // The score as the formula says it.
    let want = cvp::score(&cvp::parts(
        2,
        7,
        126,
        Some(cvp::First::Culture),
        Some(20.0),
    ));
    assert_eq!(pope["culture_match"]["score"], want);
    assert_eq!(want, 32);
    assert_eq!(pope["culture_match"]["parts"]["timing"], 0.71);
    let swarm = find(ns, "agent-swarm").unwrap();
    assert_eq!(swarm["first"], "pump");
    assert_eq!(swarm["lead_hours"], -10.0);
    assert_eq!(
        swarm["first_words"],
        "Pump first by 10 hours, as the radar saw it."
    );
    let old = find(ns, "old-meme").unwrap();
    assert_eq!(old["first"], "not_known", "TM-80: never Pump first");
    assert!(
        old["first_words"]
            .as_str()
            .unwrap()
            .contains("before the radar started reading on Dec 14")
    );
    assert_eq!(old["people"], 1 + 20, "this week's coin only");
    // Four dots: the quadrants split at the medians.
    assert_eq!(v["split"], json!({"heat": 1.0, "people": 94.5}));
    assert_eq!(pope["quadrant"], "both_hot");
    assert_eq!(find(ns, "hat-cat").unwrap()["quadrant"], "pump_alone");
    assert_eq!(swarm["quadrant"], "fading");

    // Every trend beside its narrative.
    let trends = v["trends"].as_array().unwrap();
    let titles: Vec<&str> = trends
        .iter()
        .map(|t| t["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles.iter().copied().collect::<HashSet<_>>(),
        [
            "Pope Leo XIV",
            "pope leo",
            "Agent swarms",
            "Old meme returns",
            "Hat cat contest"
        ]
        .into_iter()
        .collect::<HashSet<_>>()
    );
    let wiki = trends
        .iter()
        .find(|t| t["title"] == "Pope Leo XIV")
        .unwrap();
    assert_eq!(wiki["tag"]["slug"], "pope-leo");
    assert_eq!(wiki["first"], "culture");
    assert_eq!(wiki["lead_hours"], 20.0);
    assert_eq!(wiki["strength"], "1,240,000 views");
    assert_eq!(wiki["people"], 126);
    assert_eq!(wiki["record"]["words"], "came first 4 of 7 times");
    assert_eq!(
        wiki["record"]["pct"],
        Value::Null,
        "counts only under 20 tries"
    );
    let g = trends.iter().find(|t| t["title"] == "pope leo").unwrap();
    assert_eq!(g["lead_hours"], 10.0);
    assert_eq!(g["strength"], "500,000+ searches");
    assert_eq!(g["record"]["words"], "came first 10 of 25 times (40%)");
    assert_eq!(g["record"]["pct"], 40);
    let b = trends
        .iter()
        .find(|t| t["title"] == "Agent swarms")
        .unwrap();
    assert_eq!(
        (b["first"].as_str(), b["lead_hours"].as_f64()),
        (Some("pump"), Some(-10.0))
    );
    assert_eq!(b["record"]["words"], "too few to say yet (3 judged)");
    let o = trends
        .iter()
        .find(|t| t["title"] == "Old meme returns")
        .unwrap();
    assert_eq!(o["first"], "not_known");
    assert_eq!(o["lead_hours"], Value::Null);
    let k = trends
        .iter()
        .find(|t| t["title"] == "Hat cat contest")
        .unwrap();
    assert_eq!(k["strength"], "12,000 contracts traded");
    assert_eq!(k["record"], Value::Null, "no record for Kalshi in the run");
    // Each source's record.
    let srcs = v["sources"].as_array().unwrap();
    assert_eq!(srcs.len(), 3);
    assert_eq!(v["min_rate_tries"], 20);
    assert_eq!(v["credit"], json!(["solana"]));

    // Kept 30 s: a new trend shows only once the kept answer is gone.
    w.trend(
        "bluesky",
        "Pope Leo speaks",
        h(1),
        700.0,
        "posts",
        "people",
        "pope-leo",
    )
    .await;
    let (_, again) = w.get("/api/community/narratives/culture?days=7").await;
    assert_eq!(again["trends"].as_array().unwrap().len(), trends.len());
    w.c.reads.answers.clear();
    let (_, fresh) = w.get("/api/community/narratives/culture?days=7").await;
    assert_eq!(fresh["trends"].as_array().unwrap().len(), trends.len() + 1);
    assert_eq!(find(&fresh["narratives"], "pope-leo").unwrap()["heat"], 3);

    // A window clamps; the radar off (no community) is a 404 elsewhere.
    let (s, v) = w.get("/api/community/narratives/culture?days=400").await;
    assert_eq!((s, v["days"].as_i64()), (200, Some(28)));
    none_held_back(&v);
}

/// A busy radar (review F4): newer trends of a narrative with no real
/// buyers, more than the page lists, never push out the trends of the
/// narratives it compares.
#[tokio::test]
async fn a_busy_radar_never_pushes_out_the_compared_narratives_trends() {
    let Some(w) = world().await else { return };
    w.fixture().await;
    let items: Vec<NewItem> = (0..cvp::TRENDS_MAX + 5)
        .map(|i| NewItem {
            key: format!("ghost signal {i}"),
            title: format!("Ghost signal {i}"),
            context: vec![],
            url: None,
            value: Some(10.0),
            unit: "posts".into(),
            rank: 1,
            started_at: None,
        })
        .collect();
    let ids = cstore::upsert_trends(w.pg(), "bluesky", h(1), &items, None)
        .await
        .unwrap();
    for (id, _) in &ids {
        nstore::set_links(w.pg(), "trend", &id.to_string(), "events", Some("ghost"))
            .await
            .unwrap();
    }
    let (s, v) = w.get("/api/community/narratives/culture?days=7").await;
    assert_eq!(s, 200, "{v}");
    none_held_back(&v);
    let titles: HashSet<&str> = v["trends"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        [
            "Pope Leo XIV",
            "pope leo",
            "Agent swarms",
            "Old meme returns",
            "Hat cat contest"
        ]
        .into_iter()
        .collect::<HashSet<_>>()
    );
}

#[tokio::test]
async fn an_empty_brain_answers_with_nothing_to_compare() {
    let Some(w) = world().await else { return };
    let (s, v) = w.get("/api/community/narratives/culture").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["narratives"], json!([]));
    assert_eq!(v["trends"], json!([]));
    assert_eq!(v["split"], Value::Null);
    assert_eq!(v["radar_since"], Value::Null);
    // Nothing at either level: the page shows the frame and what the radar saw.
    assert_eq!(v["level"], "big");
    assert_eq!(v["activity"], json!([]));
    let e = w.lookup(json!({})).await.unwrap();
    assert_eq!(e.outcome, "empty");
    assert!(e.series.is_none());
}

/// While every cultural tag waits for the owner's review, the page compares
/// the big narratives (the radar links every trend to one) with every rule
/// kept: real buyers or nothing (the held-back corner), no pending tag, no
/// hidden trend, "Other" out, TM-80's "isn't known"; what the radar saw per
/// source and day; and back to the cultural narratives once one can be.
#[tokio::test]
async fn while_no_cultural_narrative_can_be_compared_the_page_compares_big_narratives() {
    let Some(w) = world().await else { return };
    // Every cultural tag waits for review (TM-68).
    w.culture_tag("queued-pope", "Queued Pope", "people", "pending")
        .await;
    w.culture_tag("queued-cat", "Queued Cat", "animals", "pending")
        .await;
    w.culture_tag("queued-ghost", "Queued Ghost", "events", "pending")
        .await;
    w.culture_tag("queued-old", "Queued Old", "internet", "pending")
        .await;
    w.culture_tag("queued-misc", "Queued Misc", "other", "pending")
        .await;
    cstore::add_read(
        w.pg(),
        &NewRead {
            source: "google_trends".into(),
            what: "list".into(),
            r#ref: None,
            at: Utc.with_ymd_and_hms(2026, 12, 14, 0, 0, 0).unwrap(),
            ok: true,
            status: Some(200),
            items: 10,
            url: "https://trends.google.com/trending/rss?geo=US".into(),
            error: None,
            ms: Some(120),
            raw_bytes: Some(1000),
            raw_hash: None,
            evidence: None,
            data_day: None,
        },
    )
    .await
    .unwrap();
    // People: culture 20 hours before its first coin; Animals: 22 hours.
    w.coin(10, h(40), "people", "queued-pope", 40).await;
    w.coin(11, h(20), "people", "queued-pope", 41).await;
    w.coin(40, h(8), "animals", "queued-cat", 300).await;
    // Real-world events: hot in culture, no coins with real buyers.
    w.coin(50, h(15), "events", "queued-ghost", 0).await;
    // Memes: its first coin came before the radar read anything.
    w.coin(30, h(8 * 24), "internet", "queued-old", 15).await;
    w.coin(31, h(10), "internet", "queued-old", 20).await;
    // Other: never a narrative to match.
    w.coin(70, h(9), "other", "queued-misc", 90).await;
    w.trend(
        "wikipedia",
        "Pope Leo XIV",
        h(60),
        1_240_000.0,
        "views",
        "people",
        "queued-pope",
    )
    .await;
    w.trend(
        "google_trends",
        "pope leo",
        h(50),
        500_000.0,
        "searches",
        "people",
        "queued-pope",
    )
    .await;
    w.trend(
        "kalshi",
        "Hat cat contest",
        h(30),
        12_000.0,
        "contracts",
        "animals",
        "queued-cat",
    )
    .await;
    w.trend(
        "bluesky",
        "Old meme returns",
        h(5),
        300.0,
        "posts",
        "internet",
        "queued-old",
    )
    .await;
    w.trend(
        "youtube",
        "Misc video",
        h(6),
        3_000.0,
        "views",
        "other",
        "queued-misc",
    )
    .await;
    for (src, unit) in [
        ("google_trends", "searches"),
        ("wikipedia", "views"),
        ("bluesky", "posts"),
        ("polymarket", "usd_24h"),
    ] {
        w.trend(
            src,
            &format!("Ghost signal {src}"),
            h(30),
            2_000_000.0,
            unit,
            "events",
            "queued-ghost",
        )
        .await;
    }
    let hidden = w
        .trend(
            "google_trends",
            "Secret hidden thing",
            h(45),
            900_000.0,
            "searches",
            "people",
            "queued-pope",
        )
        .await;
    assert!(
        cstore::hide_trend(w.pg(), hidden, Some("owner"))
            .await
            .unwrap()
    );

    let (s, v) = w.get("/api/community/narratives/culture?days=7").await;
    assert_eq!(s, 200, "{v}");
    none_held_back(&v);
    assert!(
        !v.to_string().contains("Misc video"),
        "Other's trends stay out"
    );
    assert_eq!(v["level"], "big");
    // The real reason: every cultural tag waits for review.
    assert_eq!(v["level_reason"], "pending");
    assert_eq!(v["level_words"], cvp::big::PENDING_WORDS);
    assert!(
        v["level_words"]
            .as_str()
            .unwrap()
            .starts_with("By big narrative until cultural narratives are reviewed")
    );
    assert_eq!(v["formula"], cvp::big::FORMULA);
    assert_eq!(v["heat_means"], cvp::big::HEAT_MEANS);
    let ns = &v["narratives"];
    let mut slugs: Vec<&str> = ns
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["tag"]["slug"].as_str().unwrap())
        .collect();
    slugs.sort();
    assert_eq!(slugs, ["animals", "internet", "people"], "{ns}");
    assert!(find(ns, "events").is_none(), "the held-back corner");
    assert!(find(ns, "other").is_none());
    let people = find(ns, "people").unwrap();
    assert_eq!(
        people["big"]["slug"], "people",
        "a big narrative is its own"
    );
    assert_eq!(
        people["heat"], 2,
        "Wikipedia and Google, the hidden trend left out"
    );
    assert_eq!(people["first"], "culture");
    assert_eq!(people["lead_hours"], 20.0);
    assert_eq!(people["people"], 2 + 81);
    assert!(people["culture_match"]["score"].as_i64().unwrap() > 0);
    assert_eq!(find(ns, "animals").unwrap()["first"], "culture");
    let old = find(ns, "internet").unwrap();
    assert_eq!(old["first"], "not_known", "TM-80: never Pump first");
    assert_eq!(old["lead_hours"], Value::Null);
    // The trends: beside their big narrative alone, never a pending tag.
    let titles: HashSet<&str> = v["trends"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        [
            "Pope Leo XIV",
            "pope leo",
            "Hat cat contest",
            "Old meme returns"
        ]
        .into_iter()
        .collect::<HashSet<_>>()
    );
    for t in v["trends"].as_array().unwrap() {
        assert_eq!(t["tag"]["parent"], Value::Null, "{t}");
        assert_eq!(t["big"]["slug"], t["tag"]["slug"]);
    }
    // What the radar saw per source and day: shown trends only.
    let act = v["activity"].as_array().unwrap();
    let count = |src: &str| -> i64 {
        act.iter()
            .filter(|a| a["source"] == src)
            .map(|a| a["trends"].as_i64().unwrap())
            .sum()
    };
    assert_eq!(
        count("google_trends"),
        2,
        "pope leo and the ghost signal; the hidden one left out"
    );
    assert_eq!(count("wikipedia"), 2);
    assert_eq!(count("kalshi"), 1);
    assert!(
        act.iter()
            .all(|a| a["label"].is_string() && a["day"].is_string())
    );
    // The narratives' own ranking keeps culture match for cultural tags only.
    let (_, r) = w.get("/api/community/narratives?days=7").await;
    for n in r["narratives"].as_array().unwrap() {
        assert_eq!(n["culture_match"], Value::Null, "{n}");
    }
    // Ask compares what the page compares, says why, and answers about a
    // big narrative (review F8).
    let o = w.lookup(json!({})).await.unwrap();
    assert_eq!(o.outcome, "found");
    assert_eq!(o.body["level"], "big");
    assert_eq!(o.body["level_words"], cvp::big::PENDING_WORDS);
    assert_eq!(o.body["culture_match_means"], cvp::big::FORMULA_SHORT);
    let mut asked: Vec<&str> = o.body["narratives"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["slug"].as_str().unwrap())
        .collect();
    asked.sort();
    assert_eq!(asked, ["animals", "internet", "people"]);
    assert_eq!(
        find(ns, "people").unwrap()["culture_match"]["score"],
        o.body["narratives"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["slug"] == "people")
            .unwrap()["culture_match"],
        "the page's score"
    );
    let o = w.lookup(json!({"tag": "people"})).await.unwrap();
    assert_eq!(o.body["level"], "big");
    assert_eq!(o.body["which_came_first"], "culture first");
    assert_eq!(o.body["hours_apart"], 20.0);
    let s = o.body.to_string();
    assert!(
        !s.contains("Pope Leo XIV") && !s.contains("example.org"),
        "{s}"
    );
    let e = w.lookup(json!({"tag": "other"})).await.unwrap_err();
    assert_eq!(e.outcome, "empty");
    assert!(e.words.contains("fit no other"), "{}", e.words);
    // A cultural tag reviewed but not comparable in these days (its coin had
    // no real buyers): still by big narrative, saying so, never "until
    // cultural narratives are reviewed" (review F6).
    sqlx::query("UPDATE community_tags SET status = 'active' WHERE slug = 'queued-ghost'")
        .execute(w.pg())
        .await
        .unwrap();
    w.c.reads.answers.clear();
    let (_, v) = w.get("/api/community/narratives/culture?days=7").await;
    assert_eq!(v["level"], "big");
    assert_eq!(v["level_reason"], "none_comparable");
    assert_eq!(v["level_words"], cvp::big::NONE_COMPARABLE_WORDS);
    assert!(
        !v["level_words"].as_str().unwrap().contains("reviewed"),
        "{}",
        v["level_words"]
    );
    let o = w.lookup(json!({})).await.unwrap();
    assert_eq!(o.body["level_words"], cvp::big::NONE_COMPARABLE_WORDS);
    // The reviewed cultural tag isn't compared on its own at this level:
    // said with the reason, and its big narrative named.
    let e = w.lookup(json!({"tag": "queued-ghost"})).await.unwrap_err();
    assert_eq!(e.outcome, "empty");
    assert!(
        e.words.starts_with(cvp::big::NONE_COMPARABLE_WORDS)
            && e.words.contains("ask about its big narrative"),
        "{}",
        e.words
    );
    // Once a cultural narrative can be compared, the page is by cultural
    // narrative again.
    sqlx::query("UPDATE community_tags SET status = 'active' WHERE slug = 'queued-pope'")
        .execute(w.pg())
        .await
        .unwrap();
    let cfg = Cfg::load(&w.svc).await.unwrap();
    leads::orders_pass(&w.svc, &cfg, t0(), true).await.unwrap();
    w.c.reads.answers.clear();
    let (_, v) = w.get("/api/community/narratives/culture?days=7").await;
    assert_eq!(v["level"], "culture");
    assert_eq!(v["level_words"], Value::Null);
    assert_eq!(v["level_reason"], Value::Null);
    assert_eq!(
        v["narratives"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["tag"]["slug"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["queued-pope"]
    );
    assert_eq!(v["narratives"][0]["big"]["slug"], "people");
}

/// Which came first by big narrative sees each one's earliest signals,
/// however many trends the radar linked to big narratives since (review F1:
/// the newest 2,000 overall left out the ones before a first coin, and the
/// page said Pump first).
#[tokio::test]
async fn which_came_first_by_big_narrative_sees_its_earliest_signals() {
    let Some(w) = world().await else { return };
    w.culture_tag("queued-pope", "Queued Pope", "people", "pending")
        .await;
    cstore::add_read(
        w.pg(),
        &NewRead {
            source: "google_trends".into(),
            what: "list".into(),
            r#ref: None,
            at: Utc.with_ymd_and_hms(2026, 12, 14, 0, 0, 0).unwrap(),
            ok: true,
            status: Some(200),
            items: 10,
            url: "https://trends.google.com/trending/rss?geo=US".into(),
            error: None,
            ms: Some(120),
            raw_bytes: Some(1000),
            raw_hash: None,
            evidence: None,
            data_day: None,
        },
    )
    .await
    .unwrap();
    // Culture 20 hours before the first coin...
    w.coin(10, h(40), "people", "queued-pope", 40).await;
    w.trend(
        "wikipedia",
        "Pope Leo XIV",
        h(60),
        1_240_000.0,
        "views",
        "people",
        "queued-pope",
    )
    .await;
    // ... then 2,100 more trends the radar linked to it after the coin.
    let items: Vec<NewItem> = (0..2100)
        .map(|i| NewItem {
            key: format!("later {i}"),
            title: format!("Later {i}"),
            context: vec![],
            url: None,
            value: Some(10.0),
            unit: "posts".into(),
            rank: 1,
            started_at: None,
        })
        .collect();
    let ids = cstore::upsert_trends(w.pg(), "bluesky", h(10), &items, None)
        .await
        .unwrap();
    assert_eq!(ids.len(), 2100);
    sqlx::query(
        "INSERT INTO community_tag_links (kind, ref, layer, slug)
         SELECT 'trend', id::text, 'big', 'people' FROM community_culture_trends WHERE source = 'bluesky'",
    )
    .execute(w.pg())
    .await
    .unwrap();
    let (s, v) = w.get("/api/community/narratives/culture?days=7").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["level"], "big");
    let people = find(&v["narratives"], "people").unwrap();
    assert_eq!(people["first"], "culture", "{people}");
    assert_eq!(people["lead_hours"], 20.0);
    assert_eq!(people["culture_source"], "wikipedia");
}

#[tokio::test]
async fn the_ranking_carries_each_narratives_culture_match() {
    let Some(w) = world().await else { return };
    w.fixture().await;
    let (s, v) = w.get("/api/community/narratives?days=7").await;
    assert_eq!(s, 200, "{v}");
    assert!(
        v["culture_match_formula"]
            .as_str()
            .unwrap()
            .starts_with("Culture match, 0 to 100")
    );
    let ns = &v["narratives"];
    let pope = &find(ns, "pope-leo").unwrap()["culture_match"];
    assert_eq!(pope["score"], 32);
    assert_eq!(pope["first"], "culture");
    assert_eq!(pope["heat"], 2);
    assert_eq!(pope["people"], 126);
    for k in ["culture", "pump", "timing"] {
        let p = pope["parts"][k].as_f64().unwrap();
        assert!((0.0..=1.0).contains(&p), "{k}: {p}");
    }
    // The fields the web's one reader takes (cvp.ts `cultureMatchOf`, used
    // by this page and the leaderboard's "Culture match" sort), and no more.
    let mut keys: Vec<&str> = pope
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["first", "heat", "lead_hours", "parts", "people", "score"]
    );
    assert!(pope["lead_hours"].is_number());
    // The same score on the page.
    let (_, page) = w.get("/api/community/narratives/culture?days=7").await;
    assert_eq!(
        find(&page["narratives"], "pope-leo").unwrap()["culture_match"],
        *pope
    );
    // Big narratives get none; the held-back corner none either (its
    // coins had no real buyers), though it is in the ranking by people.
    let ghost = find(ns, "ghost").expect("ghost is ranked by its people");
    assert_eq!(ghost["culture_match"], Value::Null);
    assert_eq!(find(ns, "people").unwrap()["culture_match"], Value::Null);
    assert!(find(ns, "queued-tag").is_none(), "TM-68");
    // A narrative with real buyers and no culture: a score of 0.
    w.culture_tag("plain", "Plain", "other", "active").await;
    w.coin(70, h(3), "other", "plain", 12).await;
    w.c.reads.answers.clear();
    let (_, v) = w.get("/api/community/narratives?days=7").await;
    let plain = &find(&v["narratives"], "plain").unwrap()["culture_match"];
    assert_eq!(
        (plain["score"].as_i64(), plain["heat"].as_i64()),
        (Some(0), Some(0))
    );
}

#[tokio::test]
async fn ask_compares_culture_and_pump_with_code_made_fields_only() {
    let Some(w) = world().await else { return };
    w.fixture().await;
    // "Which narratives match culture right now?"
    let o = w.lookup(json!({})).await.unwrap();
    assert_eq!(o.outcome, "found");
    assert_eq!(
        (o.kind, o.reference.as_deref()),
        ("narrative", Some("culture"))
    );
    none_held_back(&o.body);
    let list = o.body["narratives"].as_array().unwrap();
    assert_eq!(list.len(), 4);
    assert_eq!(list[0]["narrative"], "Pope Leo");
    assert_eq!(list[0]["culture_match"], 32);
    assert_eq!(list[0]["which_came_first"], "culture first");
    assert_eq!(list[0]["hours_apart"], 20.0);
    assert_eq!(
        list[0]["culture_sources"],
        json!(["Google Trends", "Wikipedia"])
    );
    assert_eq!(list[0]["quadrant"], "both hot");
    assert_eq!(o.body["page"], "#/narratives/culture");
    assert_eq!(o.body["level"], "culture");
    assert_eq!(o.body["level_words"], Value::Null);
    // No outside title reaches the model: labels, numbers and fixed words.
    let s = o.body.to_string();
    for t in [
        "Pope Leo XIV",
        "Agent swarms",
        "Old meme returns",
        "Hat cat contest",
        "example.org",
    ] {
        assert!(!s.contains(t), "{t} in {s}");
    }
    // A bar chart may be drawn from the scores.
    let series = o.series.unwrap();
    assert_eq!(series["kind"], "bars");
    assert_eq!(
        series["rows"][0],
        json!({"narrative": "Pope Leo", "score": 32})
    );
    let o = w.lookup(json!({"limit": 1})).await.unwrap();
    assert_eq!(o.body["narratives"].as_array().unwrap().len(), 1);
    assert_eq!(o.body["more"], 3);

    // "Did culture or Pump move first on #pope-leo?"
    let o = w.lookup(json!({"tag": "#pope-leo"})).await.unwrap();
    assert_eq!(
        (o.kind, o.reference.as_deref()),
        ("narrative", Some("pope-leo"))
    );
    let b = &o.body;
    assert_eq!(b["which_came_first"], "culture first");
    assert_eq!(b["hours_apart"], 20.0);
    assert_eq!(b["first_outside_source"], "Wikipedia");
    assert_eq!(b["culture"]["source_days"], 2);
    let by: Vec<&Value> = b["culture"]["by_source"]
        .as_array()
        .unwrap()
        .iter()
        .collect();
    assert_eq!(by[1]["source"], "Wikipedia");
    assert_eq!(by[1]["came_first_before"], "came first 4 of 7 times");
    assert_eq!(
        by[0]["came_first_before"],
        "came first 10 of 25 times (40%)"
    );
    assert_eq!(b["pump"]["people"], 126);
    assert_eq!(b["pump"]["graduated"], 3);
    assert_eq!(b["culture_match"], 32);
    assert!(b["first_outside_signal_at"].is_string(), "said in words");
    none_held_back(b);
    let s = b.to_string();
    for t in [
        "Pope Leo XIV",
        "pope leo\"",
        "example.org",
        "A coin about",
        "it first saw",
    ] {
        assert!(!s.contains(t), "{t} in {s}");
    }
    assert_eq!(o.series.unwrap()["rows"].as_array().unwrap().len(), 2);
    // By label; Pump first; isn't known.
    let o = w.lookup(json!({"tag": "Agent swarm"})).await.unwrap();
    assert_eq!(o.body["which_came_first"], "Pump first");
    assert_eq!(o.body["hours_apart"], 10.0);
    let o = w.lookup(json!({"tag": "old-meme"})).await.unwrap();
    assert!(
        o.body["which_came_first"]
            .as_str()
            .unwrap()
            .starts_with("not known")
    );
    assert!(o.body.get("hours_apart").is_none());
    assert!(o.body.get("first_outside_source").is_none());

    // The held-back corner: nothing about its culture, only that no coins
    // with real buyers carry it.
    let e = w.lookup(json!({"tag": "#ghost"})).await.unwrap_err();
    assert_eq!(e.outcome, "empty");
    assert!(
        e.words.contains("No coins with real buyers carry Ghost"),
        "{}",
        e.words
    );
    for t in ["Google", "Wikipedia", "search", "signal", "trend"] {
        assert!(!e.words.contains(t), "{t}: {}", e.words);
    }
    // A tag waiting for review is no tag; a big narrative isn't compared.
    let e = w.lookup(json!({"tag": "queued-tag"})).await.unwrap_err();
    assert!(e.words.contains("No narrative tag"), "{}", e.words);
    let e = w.lookup(json!({"tag": "people"})).await.unwrap_err();
    assert_eq!(e.outcome, "refused");
    assert!(e.words.contains("big narrative"));
    assert!(w.lookup(json!({"days": 40})).await.is_err());
    // Its sources and step words.
    assert_eq!(
        mb_service::community::narratives_ui::ask::sources("culture_vs_pump"),
        vec!["solana".to_string(), "coingecko".to_string()]
    );
    assert!(mb_service::community::narratives_ui::ask::step_words("culture_vs_pump").is_some());
    let t = tools::api_tools();
    let me = t.iter().find(|t| t["name"] == "culture_vs_pump").unwrap();
    assert_eq!(me["input_schema"]["additionalProperties"], false);
    let about = me["description"].as_str().unwrap().to_lowercase();
    for w in ["you should", "will moon", "buy ", "sell ", "scam"] {
        assert!(!about.contains(w), "{w}");
    }
}

/// The page lives at `#/narratives/culture`: no tag ever takes that slug.
#[tokio::test]
async fn a_tag_named_culture_never_takes_the_pages_address() {
    let Some(w) = world().await else { return };
    let t = mb_service::community::narratives::tags::create(
        &w.svc,
        &mb_service::community::narratives::tags::CreateRequest {
            label: "Culture".into(),
            description: "Coins about culture itself.".into(),
            parent: Some("internet".into()),
            color: None,
        },
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(t.slug, "culture-2");
    assert!(nstore::tag(w.pg(), "culture").await.unwrap().is_none());
    let (_, v) = w.get("/api/community/narratives/culture?days=7").await;
    assert_eq!(v["culture_tag"], false);
    // A tag stored under the slug before it was reserved (review F9): the
    // page says so, and the web gives the address to the tag's own page.
    w.culture_tag("culture", "Culture as a meme", "internet", "active")
        .await;
    w.c.reads.answers.clear();
    let (_, v) = w.get("/api/community/narratives/culture?days=7").await;
    assert_eq!(v["culture_tag"], true);
}
