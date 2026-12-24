//! The narratives drawn against a real database: the
//! two windows counted like the ranking, the movement (ranks, rank change,
//! shares, momentum, sparks, survival), the narrative weather, the
//! narrative cards through the share system (one a narrative a day,
//! screened, its page and picture, never counted toward a bounty, the
//! refusals), and the Brain Brief's narratives (the day's top three, an
//! emerging one, pending tags never shown, nothing with too few coins).
//! Tags the model made that wait for review never show anywhere.
//!
//! Needs `MB_TEST_DATABASE_URL` (skipped without it). `VIZ_SHOTS=<dir>`
//! keeps the narrative card's and the brief's pictures.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{DateTime, Duration as Span, NaiveDate, TimeZone, Utc};
use mb_fakes::FakeAnthropic;
use mb_fakes::anthropic::Reply;
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::chat::ChatConfig;
use mb_service::community::http::router_with;
use mb_service::community::narratives_viz::{brief as nbrief, card, movement};
use mb_service::community::social::{brief, cards, post as posting};
use mb_service::community::{Community, Config, Network, parse_exclude, web};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community_narratives::{self as narr, BuyersRead, CoinNarrative, NewTag};
use mb_store::community_narratives_ui::{self as nui, NewNarrativeAlert};
use mb_store::community_narratives_viz as store;
use mb_store::mind as m;
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-narratives-viz-tests-0123456789";
const KEY: &str = "test-anthropic-key";
const ORIGIN: &str = "http://localhost:4361";

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pviz_{n:x}");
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

/// 20 Dec 2026, 12:00 UTC.
fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap()
}

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
}

struct World {
    svc: Service,
    c: Arc<Community>,
    ai: FakeAnthropic,
    url: String,
    http: reqwest::Client,
    _db: Db,
    _dir: tempfile::TempDir,
}

async fn world() -> Option<World> {
    // Visitors by `Fly-Client-IP` (each test's requests name their own).
    assert!(mb_service::community::relay::TrustProxy::use_for_tests(
        mb_service::community::relay::TrustProxy::Fly
    ));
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
    let c = Arc::new(Community::new(Config {
        mint: "11111111111111111111111111111112".into(),
        network: Network::Mainnet,
        tiers: vec![],
        rpc_url: "http://127.0.0.1:1".into(),
        domain: "localhost:4361".into(),
        secret: b"0123456789abcdef0123456789abcdef".to_vec(),
        treasury: None,
        exclude: parse_exclude(None, "").unwrap(),
        data_dir: dir.path().to_path_buf(),
        wallet_ttl: Duration::from_secs(30),
        pools_ttl: Duration::from_secs(600),
        rpc_backoff: Duration::from_millis(1),
    }));
    c.set_now(Some(t0()));
    let web_dir = dir.path().join("web");
    std::fs::create_dir_all(web_dir.join("assets")).unwrap();
    std::fs::write(
        web_dir.join("index.html"),
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"UTF-8\" />\n<title>Matrioshka</title>\n</head>\n<body><div id=\"root\"></div></body>\n</html>\n",
    )
    .unwrap();
    let app = web::edge(web::serve(
        router_with(svc.clone(), Some(c.clone())),
        web_dir,
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Some(World {
        svc,
        c,
        ai,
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
        (s, r.json().await.unwrap_or(Value::Null))
    }

    async fn post(&self, path: &str, origin: bool) -> (u16, Value) {
        let mut r = self
            .http
            .post(format!("{}{path}", self.url))
            .header("content-type", "application/json")
            .body("{}");
        if origin {
            r = r.header("origin", ORIGIN);
        }
        let r = r.send().await.unwrap();
        let s = r.status().as_u16();
        (s, r.json().await.unwrap_or(Value::Null))
    }

    /// A POST from the visitor at `ip` (this site's Origin), with the
    /// owner's token when `owner`.
    async fn post_from(&self, path: &str, ip: &str, owner: bool) -> (u16, Value) {
        let mut r = self
            .http
            .post(format!("{}{path}", self.url))
            .header("content-type", "application/json")
            .header("origin", ORIGIN)
            .header("fly-client-ip", ip)
            .body("{}");
        if owner {
            r = r.bearer_auth(OWNER);
        }
        let r = r.send().await.unwrap();
        let s = r.status().as_u16();
        (s, r.json().await.unwrap_or(Value::Null))
    }

    async fn tag(&self, slug: &str, label: &str, parent: &str, status: &str) {
        assert!(
            narr::insert_tag(
                self.pg(),
                &NewTag {
                    slug,
                    kind: "culture",
                    label,
                    description: "A test tag.",
                    aliases: &[],
                    parent: Some(parent),
                    color: None,
                    sort: 0,
                    proposed_by: if status == "pending" {
                        "model"
                    } else {
                        "owner"
                    },
                    status,
                },
                "test",
            )
            .await
            .unwrap()
        );
    }

    /// A coin read at `at` with its tags, creator, organic buyers and, when
    /// `alive_1h` is given, a graduation and a 1-hour look (alive or dead).
    #[allow(clippy::too_many_arguments)]
    async fn coin(
        &self,
        mint: &str,
        at: DateTime<Utc>,
        big: &str,
        culture: Option<&str>,
        creator: &str,
        organic: i32,
        alive_1h: Option<bool>,
    ) {
        let pool = format!("pool-{mint}");
        narr::put_coin(
            self.pg(),
            &CoinNarrative {
                mint: mint.into(),
                pool: Some(pool.clone()),
                source: "graduation".into(),
                started_at: at,
                state: "done".into(),
                about: Some("A coin.".into()),
                shown: true,
                at,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        narr::set_links(self.pg(), "coin", mint, big, culture)
            .await
            .unwrap();
        narr::put_creators(
            self.pg(),
            &[(mint.into(), pool.clone(), Some(creator.into()))],
            &json!([]),
        )
        .await
        .unwrap();
        narr::put_buyers(
            self.pg(),
            mint,
            &BuyersRead {
                state: "done".into(),
                organic,
                organic_est: organic,
                exact: true,
                evidence: json!([]),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        if let Some(alive) = alive_1h {
            sqlx::query(
                "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, symbol, name, decimals,
                    base_raw, quote_raw, base_vault, quote_vault, lp_mint)
                 VALUES ($1, $2, $3, 9, $4, 'TST', 'Test', 6, 206900000000000, 84990359056, $5, $6, $7)",
            )
            .bind(&pool)
            .bind(mint)
            .bind(format!("sig-{mint}"))
            .bind(at)
            .bind(format!("bv-{mint}"))
            .bind(format!("qv-{mint}"))
            .bind(format!("lp-{mint}"))
            .execute(self.pg())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO community_looks (pool, stage, at, facts) VALUES ($1, '1h', $2, $3)",
            )
            .bind(&pool)
            .bind(at + Span::hours(1))
            .bind(json!({"sol": if alive { 60.0 } else { 2.0 }}))
            .execute(self.pg())
            .await
            .unwrap();
        }
    }

    /// Two weeks of coins (see the numbers in `the_movement_…`).
    async fn seed(&self) {
        self.tag("hat-cat", "Hat Cat", "animals", "active").await;
        self.tag("secret-pet", "Secret Pet", "animals", "pending")
            .await;
        let t = t0();
        // The last 7 days.
        self.coin("a1", t - Span::hours(1), "ai", None, "C1", 30, Some(true))
            .await;
        self.coin("a2", t - Span::days(2), "ai", None, "C2", 20, Some(false))
            .await;
        self.coin("a3", t - Span::days(3), "ai", None, "C1", 10, None)
            .await;
        self.coin(
            "n1",
            t - Span::hours(5),
            "animals",
            Some("hat-cat"),
            "C3",
            15,
            None,
        )
        .await;
        self.coin(
            "n2",
            t - Span::days(1),
            "animals",
            Some("secret-pet"),
            "C4",
            5,
            None,
        )
        .await;
        self.coin("p1", t - Span::days(6), "politics", None, "C5", 40, None)
            .await;
        // The 7 days before.
        self.coin("a0", t - Span::days(8), "ai", None, "C6", 9, None)
            .await;
        self.coin("n0", t - Span::days(10), "animals", None, "C7", 29, None)
            .await;
        self.coin("n9", t - Span::days(9), "animals", None, "C8", 9, None)
            .await;
        self.coin("p0", t - Span::days(12), "politics", None, "C9", 19, None)
            .await;
    }
}

fn find<'a>(v: &'a Value, slug: &str) -> Option<&'a Value> {
    v["narratives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["tag"]["slug"] == slug)
}

/// Both windows in one pass count what `stats_window` counts for each.
#[tokio::test]
async fn the_two_windows_count_people_like_the_ranking() {
    let Some(w) = world().await else { return };
    w.seed().await;
    let t = t0();
    let pair = store::windows(w.pg(), t - Span::days(14), t - Span::days(7), t)
        .await
        .unwrap();
    let now = narr::stats_window(w.pg(), t - Span::days(7), t)
        .await
        .unwrap();
    let before = narr::stats_window(w.pg(), t - Span::days(14), t - Span::days(7))
        .await
        .unwrap();
    for p in &pair {
        let n = now.iter().find(|x| x.slug == p.slug);
        let b = before.iter().find(|x| x.slug == p.slug);
        assert_eq!(p.people_now, n.map_or(0, |x| x.participation), "{}", p.slug);
        assert_eq!(
            p.people_prev,
            b.map_or(0, |x| x.participation),
            "{}",
            p.slug
        );
        assert_eq!(p.coins_now, n.map_or(0, |x| x.coins), "{}", p.slug);
        assert_eq!(p.grads_now, n.map_or(0, |x| x.graduations), "{}", p.slug);
    }
    let ai = pair.iter().find(|p| p.slug == "ai").unwrap();
    assert_eq!(
        (ai.people_now, ai.people_prev),
        (62, 10),
        "C1's two coins count C1 once"
    );
    assert_eq!((ai.alive_1h, ai.known_1h), (1, 2));
    // Days: every tag's people per day; the big narratives' alone.
    let days = store::days(w.pg(), day(14), day(20)).await.unwrap();
    assert!(days.iter().any(|d| d.slug == "hat-cat"));
    let bigs = store::big_days(w.pg(), day(14), day(20)).await.unwrap();
    assert!(
        bigs.iter()
            .all(|d| ["ai", "animals", "politics"].contains(&d.slug.as_str()))
    );
    let ai20 = bigs
        .iter()
        .find(|d| d.slug == "ai" && d.day == day(20))
        .unwrap();
    assert_eq!((ai20.people, ai20.coins), (31, 1));
}

/// The movement: Pump overall over the big narratives, ranks and rank
/// change, a narrative new this week, shares and momentum, sparks,
/// survival; a tag waiting for review never shows; cached and clamped.
#[tokio::test]
async fn the_movement_ranks_shares_momentum_and_sparks() {
    let Some(w) = world().await else { return };
    w.seed().await;
    let (s, v) = w.get("/api/community/narratives/movement?days=7").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["format"], "mb-narratives-movement/1");
    assert_eq!(v["pump"]["people"], 125, "62 + 22 + 41");
    assert_eq!(v["pump"]["people_prev"], 70, "10 + 40 + 20");
    let order: Vec<&str> = v["narratives"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["tag"]["slug"].as_str().unwrap())
        .collect();
    assert_eq!(order, ["ai", "politics", "animals", "hat-cat"]);
    assert!(
        !v.to_string().contains("secret-pet") && !v.to_string().contains("Secret Pet"),
        "a tag waiting for review never shows"
    );
    let ai = find(&v, "ai").unwrap();
    assert_eq!(
        (ai["rank"].as_i64(), ai["rank_prev"].as_i64()),
        (Some(1), Some(3))
    );
    assert_eq!(ai["rank_change"], 2);
    assert_eq!(ai["new"], false);
    assert_eq!(ai["share"]["people"], 49.6);
    assert_eq!(ai["share_prev"]["people"], 14.3);
    let want = ((62.0 / 125.0) / (10.0 / 70.0) - 1.0) * 100.0;
    assert!((ai["momentum"]["people"].as_f64().unwrap() - want).abs() < 0.1);
    assert_eq!(ai["spark"], json!([0, 0, 0, 11, 21, 0, 31]));
    assert_eq!(ai["survival"]["1h"]["alive"], 1);
    assert_eq!(ai["survival"]["1h"]["known"], 2);
    assert_eq!(ai["graduations"], 2);
    let animals = find(&v, "animals").unwrap();
    assert_eq!(animals["rank_change"], -2);
    let hat = find(&v, "hat-cat").unwrap();
    assert_eq!(hat["new"], true);
    assert_eq!(hat["rank_change"], Value::Null);
    assert_eq!(hat["momentum"]["people"], Value::Null);
    assert_eq!(hat["tag"]["parent"], "animals");
    // Kept a while: the same answer while new coins come in.
    w.coin("a4", t0() - Span::minutes(5), "ai", None, "C10", 100, None)
        .await;
    let (_, again) = w.get("/api/community/narratives/movement?days=7").await;
    assert_eq!(again, v);
    w.c.reads.answers.clear();
    let (_, fresh) = w.get("/api/community/narratives/movement?days=7").await;
    assert_eq!(find(&fresh, "ai").unwrap()["people"], 163);
    // The window is clamped; 24 hours compares with the day before.
    let (_, far) = w.get("/api/community/narratives/movement?days=99").await;
    assert_eq!(far["days"], 28);
    let (_, day1) = w.get("/api/community/narratives/movement?days=1").await;
    assert_eq!(day1["days"], 1);
    assert!(
        find(&day1, "politics").is_none(),
        "no coins in the last 24 hours"
    );
    // The pure pieces agree with the answer.
    assert_eq!(movement::share(62, 125), Some(49.6));
    // Big narratives' places among themselves (review F18): the window
    // before counts every big narrative with coins in it, even one with
    // none since (not listed). Gaming led the week before.
    let ai = find(&fresh, "ai").unwrap();
    assert_eq!(
        (ai["big_rank"].as_i64(), ai["big_rank_prev"].as_i64()),
        (Some(1), Some(3))
    );
    w.coin("g0", t0() - Span::days(11), "gaming", None, "C11", 50, None)
        .await;
    w.c.reads.answers.clear();
    let (_, v) = w.get("/api/community/narratives/movement?days=7").await;
    assert!(
        find(&v, "gaming").is_none(),
        "no coins this week: not listed"
    );
    let ai = find(&v, "ai").unwrap();
    assert_eq!(
        (ai["big_rank"].as_i64(), ai["big_rank_prev"].as_i64()),
        (Some(1), Some(4))
    );
    assert_eq!(find(&v, "animals").unwrap()["big_rank_prev"], 2);
    assert_eq!(find(&v, "hat-cat").unwrap()["big_rank"], Value::Null);
}

/// The window before compares only once it is read (at least
/// `COMPARE_MIN_COINS` coins and half the newer window's), and people only
/// once its coins' buyers were counted (the look-back reads coins after
/// their first hour); a narrative card says so instead of "nobody".
#[tokio::test]
async fn the_window_before_compares_only_once_read_and_counted() {
    let Some(w) = world().await else { return };
    let t = t0();
    for i in 0..60 {
        w.coin(
            &format!("now{i}"),
            t - Span::hours(1 + i),
            if i % 3 == 0 { "animals" } else { "ai" },
            None,
            &format!("N{i}"),
            5,
            None,
        )
        .await;
    }
    for i in 0..30 {
        w.coin(
            &format!("was{i}"),
            t - Span::days(7) - Span::hours(1 + i),
            "ai",
            None,
            &format!("W{i}"),
            5,
            None,
        )
        .await;
    }
    let (_, v) = w.get("/api/community/narratives/movement?days=7").await;
    let c = &v["compare"];
    assert_eq!(
        (c["people"].as_bool(), c["graduations"].as_bool()),
        (Some(false), Some(false)),
        "{c}"
    );
    assert_eq!(
        (c["coins"].as_i64(), c["coins_prev"].as_i64()),
        (Some(60), Some(30))
    );
    assert_eq!(
        (c["counted"].as_i64(), c["counted_prev"].as_i64()),
        (Some(60), Some(30))
    );
    assert_eq!(c["min_coins"], movement::COMPARE_MIN_COINS);
    // Read live from Dec 12: a whole week before by Dec 26.
    assert_eq!(
        c["people_by"],
        Utc.with_ymd_and_hms(2026, 12, 26, 0, 0, 0)
            .unwrap()
            .timestamp_millis(),
        "{c}"
    );
    assert!(
        c["words"].as_str().unwrap().starts_with(
            "The 7 days before aren't read enough to compare with yet: 30 of their coins are read, against 60 in these 7 days."
        ),
        "{c}"
    );
    assert_eq!(v["pump"]["counted_prev"], 30);
    // Read: both compare.
    for i in 30..60 {
        w.coin(
            &format!("was{i}"),
            t - Span::days(7) - Span::hours(1 + i),
            "ai",
            None,
            &format!("W{i}"),
            5,
            None,
        )
        .await;
    }
    w.c.reads.answers.clear();
    let (_, v) = w.get("/api/community/narratives/movement?days=7").await;
    assert_eq!(v["compare"]["people"], true, "{}", v["compare"]);
    assert_eq!(v["compare"]["graduations"], true);
    assert_eq!(v["compare"]["words"], Value::Null);
    assert_eq!(v["compare"]["people_by"], Value::Null);
    let f = card::facts(&w.svc, "ai", t).await.unwrap().unwrap();
    assert!(
        f.before_read && f.share_prev.is_some() && f.momentum.is_some(),
        "{f:?}"
    );
    // The look-back read the week before after its coins' first hour:
    // their buyers weren't counted, so people don't compare; graduations do.
    sqlx::query(
        "UPDATE community_coin_participation SET buyers_state = 'skipped' WHERE mint LIKE 'was%'",
    )
    .execute(w.pg())
    .await
    .unwrap();
    w.c.reads.answers.clear();
    let (_, v) = w.get("/api/community/narratives/movement?days=7").await;
    let c = &v["compare"];
    assert_eq!(
        (c["people"].as_bool(), c["graduations"].as_bool()),
        (Some(false), Some(true)),
        "{c}"
    );
    assert_eq!(c["counted_prev"], 0);
    // Their buyers are never counted: people compare once a whole week was
    // read live, two weeks after the first day read live (Dec 18): Jan 1.
    let jan1 = Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap();
    assert_eq!(c["people_by"], jan1.timestamp_millis(), "{c}");
    assert_eq!(
        c["words"],
        "People can't be compared with the 7 days before: the brain read 60 of those 60 coins later, after their first hour, and coins read later never have their first-hour buyers counted. People compare once a whole 7 days before were read live, by Jan 1. Graduations can be."
    );
    // The card: never "nobody the 7 days before" for a week not counted.
    let f = card::facts(&w.svc, "ai", t).await.unwrap().unwrap();
    assert!(
        !f.before_read && f.share_prev.is_none() && f.momentum.is_none(),
        "{f:?}"
    );
    let a = card::snapshot(&f)["answer"].as_str().unwrap().to_string();
    assert_eq!(f.before_by, Some(jan1));
    assert!(
        a.contains("(the 7 days before compare once a whole week was read live, by Jan 1)"),
        "{a}"
    );
    assert!(!a.contains("nobody"), "{a}");
}

/// The weather: the big narratives' shares by the day; Pump the sum; null
/// on a day with nobody; cultural and pending tags never in it.
#[tokio::test]
async fn the_weather_gives_each_big_narratives_share_by_day() {
    let Some(w) = world().await else { return };
    w.seed().await;
    let (s, v) = w.get("/api/community/narratives/weather").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["format"], "mb-narratives-weather/1");
    assert_eq!(v["days"], 28);
    let dates = v["dates"].as_array().unwrap();
    assert_eq!(dates.len(), 28);
    assert_eq!(dates.last().unwrap(), "2026-12-20");
    let slugs: Vec<&str> = v["narratives"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["tag"]["slug"].as_str().unwrap())
        .collect();
    assert_eq!(
        slugs,
        ["ai", "politics", "animals"],
        "the big narratives' own order"
    );
    let pump: Vec<i64> = v["pump"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_i64().unwrap())
        .collect();
    for i in 0..28 {
        let sum: i64 = v["narratives"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["people"][i].as_i64().unwrap())
            .sum();
        assert_eq!(sum, pump[i]);
        let shares: Vec<Option<f64>> = v["narratives"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["share"][i].as_f64())
            .collect();
        if pump[i] == 0 {
            assert!(shares.iter().all(|s| s.is_none()), "day {i}");
        } else {
            let total: f64 = shares.iter().map(|s| s.unwrap()).sum();
            assert!((total - 100.0).abs() < 0.2, "day {i}: {total}");
        }
    }
    // 20 Dec: AI & agents' coin (31 people) and Animals' (16).
    assert_eq!(v["narratives"][0]["share"][27], 66.0);
    assert_eq!(v["narratives"][2]["share"][27], 34.0);
    assert!(!v.to_string().contains("hat-cat") && !v.to_string().contains("secret-pet"));
    let (_, short) = w.get("/api/community/narratives/weather?days=3").await;
    assert_eq!(short["days"], 7, "at least a week");
}

/// A narrative's card: made once a day for everyone (screened once), its
/// page and picture through the share system, never a bounty's share; the
/// refusals.
#[tokio::test]
async fn a_narrative_card_is_one_a_day_screened_and_shared() {
    let Some(w) = world().await else { return };
    w.seed().await;
    m::set_setting(w.pg(), "community.ask.share_screen", &json!(true), "owner")
        .await
        .unwrap();
    w.ai.push(Reply::text(r#"{"ok": true, "reason": ""}"#));
    let (s, v) = w
        .post("/api/community/narratives/tags/hat-cat/share", true)
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["existing"], false);
    assert_eq!(w.ai.calls(), 1, "screened before it is published");
    let id = v["share"]["id"].as_str().unwrap().to_string();
    assert_eq!(id, card::card_id("hat-cat", t0().date_naive()));
    assert_eq!(v["share"]["link"], format!("{ORIGIN}/s/{id}"));
    assert_eq!(v["title"], "#hat-cat this week: 16 people");
    assert_eq!(v["line"], "people took part in Hat Cat this week.");
    // The screen saw the card's words, fenced.
    let req = w.ai.requests().last().unwrap().to_string();
    assert!(req.contains("#hat-cat this week: 16 people"), "{req}");
    // Again (anyone, the same day): the same card, no second screen.
    let (s, again) = w
        .post("/api/community/narratives/tags/hat-cat/share", true)
        .await;
    assert_eq!(s, 200);
    assert_eq!(again["existing"], true);
    assert_eq!(again["share"]["id"], id.as_str());
    assert_eq!(w.ai.calls(), 1);
    // The share system serves it: its snapshot, its page, its picture.
    let (s, snap) = w.get(&format!("/api/community/shares/{id}")).await;
    assert_eq!(s, 200);
    assert_eq!(snap["kind"], "narrative");
    assert_eq!(snap["headline"]["number"], "16");
    assert_eq!(snap["narrative"]["page"], "#/narratives/hat-cat");
    assert_eq!(snap["tags"][0]["slug"], "animals");
    assert_eq!(snap["tags"][1]["slug"], "hat-cat");
    assert_eq!(snap["charts"][0]["data"].as_array().unwrap().len(), 7);
    assert!(
        !snap.to_string().contains("site:narratives"),
        "no sharer shown"
    );
    let page = w
        .http
        .get(format!("{}/s/{id}", w.url))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(
        page.contains("#hat-cat this week: 16 people · Matrioshka"),
        "{page}"
    );
    let png = w
        .http
        .get(format!("{}/s/{id}.png", w.url))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(&png[1..4], b"PNG");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 1200);
    if let Ok(dir) = std::env::var("VIZ_SHOTS") {
        std::fs::write(format!("{dir}/narrative-card.png"), &png).unwrap();
    }
    // Never counted toward a bounty: not an answer's share.
    let info = mb_store::community_go::share_info(w.pg(), &id)
        .await
        .unwrap()
        .unwrap();
    assert!(!info.answer);
    assert_eq!(info.wallet, store::CARD_WALLET);
    // A big narrative's card.
    w.ai.push(Reply::text(r#"{"ok": true, "reason": ""}"#));
    let (s, ai) = w
        .post("/api/community/narratives/tags/ai/share", true)
        .await;
    assert_eq!(s, 200, "{ai}");
    assert_eq!(ai["title"], "#ai this week: 62 people");
    // Refusals: no such tag, one waiting for review, a quiet one, no
    // Origin, words the screen refuses.
    let (s, _) = w
        .post("/api/community/narratives/tags/nope/share", true)
        .await;
    assert_eq!(s, 404);
    let (s, _) = w
        .post("/api/community/narratives/tags/secret-pet/share", true)
        .await;
    assert_eq!(s, 404, "a tag waiting for review has no card");
    let (s, q) = w
        .post("/api/community/narratives/tags/sports/share", true)
        .await;
    assert_eq!((s, q["code"].as_str()), (409, Some("quiet")));
    let (s, _) = w
        .post("/api/community/narratives/tags/politics/share", false)
        .await;
    assert_eq!(s, 403);
    w.ai.push(Reply::text(r#"{"ok": false, "reason": "Not this one."}"#));
    let (s, r) = w
        .post("/api/community/narratives/tags/politics/share", true)
        .await;
    assert_eq!((s, r["code"].as_str()), (409, Some("share_refused")));
    assert_eq!(
        store::cards_made(w.pg(), t0().date_naive()).await.unwrap(),
        2
    );
    // The page's title hook and the card's kicker.
    let row = store::card(w.pg(), &id).await.unwrap().unwrap();
    let c = mb_service::community::social::share::card_of(&row, "localhost:4361");
    assert_eq!(c.kicker.as_deref(), Some(card::KICKER));
    assert!(c.question.is_empty());
}

/// A card the owner took down stays down that day (review F1): sharing the
/// narrative again answers that the owner took it down, without a screen or
/// a new row, and it still counts toward the day's cards; the next day's
/// card is a new one.
#[tokio::test]
async fn a_card_the_owner_took_down_stays_down_that_day() {
    let Some(w) = world().await else { return };
    w.seed().await;
    m::set_setting(w.pg(), "community.ask.share_screen", &json!(true), "owner")
        .await
        .unwrap();
    const PATH: &str = "/api/community/narratives/tags/hat-cat/share";
    w.ai.push(Reply::text(r#"{"ok": true, "reason": ""}"#));
    let (s, v) = w.post_from(PATH, "198.51.100.1", false).await;
    assert_eq!(s, 200, "{v}");
    let id = v["share"]["id"].as_str().unwrap().to_string();
    let (s, v) = w
        .post_from(
            &format!("/api/community/owner/shares/{id}/delete"),
            "198.51.100.2",
            true,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let (s, _) = w.get(&format!("/api/community/shares/{id}")).await;
    assert_eq!(s, 404);
    // Anyone sharing it again that day: told the owner took it down.
    for ip in ["198.51.100.1", "198.51.100.3"] {
        let (s, v) = w.post_from(PATH, ip, false).await;
        assert_eq!((s, v["code"].as_str()), (410, Some("taken_down")), "{v}");
        assert!(
            v["error"].as_str().unwrap().contains("owner took down"),
            "{v}"
        );
    }
    assert_eq!(w.ai.calls(), 1, "never screened again");
    assert!(store::card(w.pg(), &id).await.unwrap().is_none());
    assert_eq!(
        store::cards_made(w.pg(), t0().date_naive()).await.unwrap(),
        1,
        "a card taken down still counts toward the day's"
    );
    // Even a card being made as it was taken down isn't stored.
    assert!(
        store::put_card(w.pg(), &id, t0(), &json!({"kind": "narrative"}), 2)
            .await
            .unwrap()
            .is_none()
    );
    // The next day's card is a new one.
    w.c.set_now(Some(t0() + Span::days(1)));
    w.ai.push(Reply::text(r#"{"ok": true, "reason": ""}"#));
    let (s, v) = w.post_from(PATH, "198.51.100.1", false).await;
    assert_eq!(s, 200, "{v}");
    assert_ne!(v["share"]["id"], id.as_str());
}

/// Narrative cards anyone may ask for (review F2): a card to make counts
/// against the visitor before any read, screen or write; a card made
/// already is answered without counting or screening; a card the screen
/// refused is refused again that day without another screen.
#[tokio::test]
async fn narrative_cards_are_counted_per_visitor_before_any_screen() {
    use mb_service::community::narratives_viz::CARDS_PER_VISITOR;
    let Some(w) = world().await else { return };
    w.seed().await;
    m::set_setting(w.pg(), "community.ask.share_screen", &json!(true), "owner")
        .await
        .unwrap();
    let share = |slug: &str| format!("/api/community/narratives/tags/{slug}/share");
    // One visitor's requests for cards that don't exist use its allowance.
    for i in 0..CARDS_PER_VISITOR {
        let (s, _) = w
            .post_from(&share(&format!("nope-{i}")), "203.0.113.5", false)
            .await;
        assert_eq!(s, 404);
    }
    w.ai.push(Reply::text(r#"{"ok": true, "reason": ""}"#));
    let (s, v) = w.post_from(&share("politics"), "203.0.113.5", false).await;
    assert_eq!((s, v["code"].as_str()), (429, Some("visitor_limit")), "{v}");
    assert!(v["error"].as_str().unwrap().contains("Try again in"), "{v}");
    assert_eq!(w.ai.calls(), 0, "no screen past the limit");
    assert_eq!(
        store::cards_made(w.pg(), t0().date_naive()).await.unwrap(),
        0,
        "nothing written"
    );
    // A card made already is answered to it all the same, and not screened.
    let (s, v) = w.post_from(&share("ai"), "203.0.113.6", false).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(w.ai.calls(), 1);
    let (s, v) = w.post_from(&share("ai"), "203.0.113.5", false).await;
    assert_eq!((s, v["existing"].as_bool()), (200, Some(true)), "{v}");
    assert_eq!(w.ai.calls(), 1);
    // A card the screen refused: refused again today without a screen.
    w.ai.push(Reply::text(r#"{"ok": false, "reason": "Not this one."}"#));
    for _ in 0..2 {
        let (s, v) = w.post_from(&share("politics"), "203.0.113.7", false).await;
        assert_eq!((s, v["code"].as_str()), (409, Some("share_refused")), "{v}");
        assert_eq!(v["error"], "Not this one.");
    }
    assert_eq!(w.ai.calls(), 2, "screened once");
}

/// The Brain Brief's narratives: the day's top three big narratives (never
/// "Other"), how their shares moved, an emerging one on a public tag (a
/// pending tag's alert left out); none with too few coins; on the picture
/// at both sizes, the page and the post's caption.
#[tokio::test]
async fn the_brief_says_the_days_narratives_and_never_a_pending_tag() {
    let Some(w) = world().await else { return };
    w.tag("hat-cat", "Hat Cat", "animals", "active").await;
    w.tag("secret-pet", "Secret Pet", "animals", "pending")
        .await;
    let d = day(19);
    let at = |h: i64| Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).unwrap()) + Span::hours(h);
    let mut n = 0;
    let mut coin = async |big: &str, culture: Option<&str>, h: i64, organic: i32| {
        n += 1;
        w.coin(
            &format!("b{n}"),
            at(h),
            big,
            culture,
            &format!("K{n}"),
            organic,
            Some(n % 2 == 0),
        )
        .await;
    };
    // 19 Dec: 14 coins. AI & agents 5 (55 people), Animals 4 (46, two
    // Hat Cat), Politics 2 (22), Other 3 (303: never in the top).
    for i in 0..5 {
        coin("ai", None, 1 + i, 10).await;
    }
    coin("animals", Some("hat-cat"), 2, 20).await;
    coin("animals", Some("hat-cat"), 3, 10).await;
    coin("animals", Some("secret-pet"), 4, 6).await;
    coin("animals", None, 5, 6).await;
    coin("politics", None, 6, 10).await;
    coin("politics", None, 7, 10).await;
    for i in 0..3 {
        coin("other", None, 8 + i, 100).await;
    }
    // 18 Dec: AI & agents small, Animals big.
    coin("ai", None, -20, 2).await;
    coin("animals", None, -19, 60).await;
    // Stages, and two emerging alerts on the 19th: the pending tag's is
    // the newer one, and is left out.
    for (slug, stage) in [("ai", "growing"), ("animals", "fading")] {
        narr::put_stage(
            w.pg(),
            &narr::StageRow {
                slug: slug.into(),
                day: d,
                stage: Some(stage.into()),
                last3: 1.0,
                prev3: 1.0,
                peak3: 1.0,
                peak_day: None,
                first_day: None,
                coins_28d: 5,
                words: "test".into(),
            },
        )
        .await
        .unwrap();
    }
    for (slug, h) in [("hat-cat", 9), ("secret-pet", 11)] {
        nui::record_alert(
            w.pg(),
            &NewNarrativeAlert {
                slug: slug.into(),
                kind: "emerging".into(),
                at: at(h),
                words: format!("Emerging narrative: {slug}."),
                facts: json!({}),
            },
            10,
        )
        .await
        .unwrap();
    }
    let f = brief::gather(&w.svc, d).await.unwrap();
    let nf = &f["narratives"];
    assert_eq!(nf["coins"], 14);
    let top: Vec<&str> = nf["top"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["slug"].as_str().unwrap())
        .collect();
    assert_eq!(top, ["ai", "animals", "politics"], "{nf}");
    assert_eq!(nf["top"][0]["people"], 55);
    assert_eq!(nf["top"][0]["change"], "up");
    assert_eq!(nf["top"][1]["change"], "down");
    assert_eq!(nf["top"][2]["change"], "new");
    assert_eq!(nf["top"][0]["stage"], "growing");
    assert_eq!(nf["emerging"]["slug"], "hat-cat");
    assert!(!f.to_string().contains("Secret Pet") && !f.to_string().contains("secret-pet"));
    // The picture's and the page's row.
    let site = "localhost:4361";
    let b = brief::card(&f, site);
    let row = b.rows.iter().find(|r| r.0 == nbrief::ROW_LABEL).unwrap();
    // No ownership maps here: people counted by wallet, and said so.
    assert_eq!(nf["counted"], "wallets");
    assert_eq!(
        row.1,
        "AI & agents 55 people ↑ growing, Animals 46 ↓ fading, Politics 22 new; emerging: Hat Cat (people counted by wallet)"
    );
    for wide in [false, true] {
        let png = cards::brief_png(&b, wide).unwrap();
        let (pw, ph) = (
            u32::from_be_bytes(png[16..20].try_into().unwrap()),
            u32::from_be_bytes(png[20..24].try_into().unwrap()),
        );
        assert_eq!((pw, ph), if wide { (1200, 675) } else { (1200, 1200) });
        if let Ok(dir) = std::env::var("VIZ_SHOTS") {
            std::fs::write(
                format!("{dir}/brief-{}.png", if wide { "wide" } else { "square" }),
                &png,
            )
            .unwrap();
        }
    }
    let svg = cards::brief_wide_svg(&b);
    assert!(
        svg.contains("Hat Cat"),
        "the narratives row is drawn on the wide picture"
    );
    // The post's caption: the narratives with ▲▼, the link last, within the cap.
    let link = format!("http://{site}/brief/{d}");
    let text = nbrief::caption(
        &format!("{}: {}", brief::title(d), brief::summary(&f)),
        &f,
        &link,
        posting::MAX_POST,
    );
    assert!(text.chars().count() <= posting::MAX_POST, "{text}");
    assert!(text.ends_with(&link));
    assert!(
        text.contains("Narratives: AI & agents 55 people ▲"),
        "{text}"
    );
    // The stored brief's page carries the row.
    assert!(brief::make(&w.svc, &w.c, d, t0()).await.unwrap());
    let (s, page) = w.get(&format!("/api/community/brief/{d}")).await;
    assert_eq!(s, 200);
    assert!(
        page["words"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["label"] == nbrief::ROW_LABEL
                && r["text"].as_str().unwrap().contains("Hat Cat")),
        "{page}"
    );
    // A day with too few coins says nothing about narratives.
    let few = brief::gather(&w.svc, day(18)).await.unwrap();
    assert_eq!(few["narratives"]["skipped"], nbrief::TOO_FEW);
    let b = brief::card(&few, site);
    assert!(b.rows.iter().all(|r| r.0 != nbrief::ROW_LABEL));
    let text = nbrief::caption(&brief::summary(&few), &few, &link, posting::MAX_POST);
    assert!(!text.contains("Narratives"));
    // Gathered again after many later alerts (review F7): the day's own
    // emerging narrative is still found.
    for i in 0..60 {
        let slug = format!("later-{i}");
        w.tag(&slug, &format!("Later {i}"), "animals", "active")
            .await;
        nui::record_alert(
            w.pg(),
            &NewNarrativeAlert {
                slug: slug.clone(),
                kind: "emerging".into(),
                at: at(30),
                words: format!("Emerging narrative: {slug}."),
                facts: json!({}),
            },
            100,
        )
        .await
        .unwrap();
    }
    let again = brief::gather(&w.svc, d).await.unwrap();
    assert_eq!(again["narratives"]["emerging"]["slug"], "hat-cat");
}
