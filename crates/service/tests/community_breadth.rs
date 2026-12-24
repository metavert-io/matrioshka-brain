//! Narrative breadth (the ownership plan's items 9-15) against a
//! real database, from stored ownership maps (synthetic ones and a recorded
//! mainnet map, 20 Dec 2026) and first-hour buyers (no chain reads, no
//! network, no keys):
//!
//! - coins' early facts from their maps; entities across a narrative's coins
//!   (a map's entity, the same wallet, the same first funder); the measures
//!   and their words; every route, the site's and `/api/v1`'s, with no full
//!   wallet anywhere;
//! - coordinated buying recorded once a week, to the developers' feed, not
//!   posted while posting is off; the owner takes one down;
//! - the breadth-gated signals: emerging alerts counting entities (said in
//!   their words), held back when too few entities made half the early
//!   buying, by wallet (and said so) where no map covers the coins; the
//!   culture match's people; the Brain Brief's top three;
//! - rotation between narratives week to week, flows under the minimum
//!   left out;
//! - Ask's lookups (no wallet in what the model reads), the MCP tool, the
//!   research item on the agenda with its evidence.
//!
//! Needs `MB_TEST_DATABASE_URL` (skipped without it). `BREADTH_DUMP=<dir>`
//! keeps the answers as JSON (the web's fixtures are made from them).

use std::collections::{BTreeMap, HashSet};
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::ask::{AskSettings, answer, tools};
use mb_service::community::breadth::{self, gates, job, memo};
use mb_service::community::narratives_viz::brief as nbrief;
use mb_service::community::{Community, Config, Network, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community_breadth as store;
use mb_store::community_narratives::{self as narr, BuyersRead, CoinNarrative, NewTag, StageRow};
use mb_store::community_ownership::{self as own, NewDoc};
use mb_types::Pubkey;
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-breadth-tests-0123456789abc";
const ORIGIN: &str = "http://localhost:4361";

fn addr(n: u8) -> String {
    Pubkey::new([n; 32]).to_string()
}

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pbr_{n:x}");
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

/// Sunday 20 Dec 2026, noon UTC.
fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap()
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
        st,
        cg,
        OWNER,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    let c = Arc::new(Community::new(Config {
        mint: Pubkey::new([200; 32]).to_string(),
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
    svc.dev.attach(&c);
    let app = mb_service::http::router(svc.clone(), None);
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(l, app.into_make_service_with_connect_info::<SocketAddr>())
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

/// `BREADTH_DUMP=<dir>`: keeps an answer as JSON.
fn dump(name: &str, v: &Value) {
    if let Ok(dir) = std::env::var("BREADTH_DUMP") {
        std::fs::write(
            format!("{dir}/{name}.json"),
            serde_json::to_string_pretty(v).unwrap(),
        )
        .unwrap();
    }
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

    async fn set(&self, key: &str, v: Value) {
        mb_store::mind::set_setting(self.pg(), key, &v, "test")
            .await
            .unwrap();
    }

    async fn tag(&self, slug: &str, label: &str, parent: &str) {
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
                    proposed_by: "owner",
                    status: "active",
                },
                "test",
            )
            .await
            .unwrap()
        );
    }

    /// A graduate read at `at` with its tags, creator and first-hour
    /// organic buyers (wallets as `addr` numbers or names).
    #[allow(clippy::too_many_arguments)]
    async fn coin(
        &self,
        mint: &str,
        at: DateTime<Utc>,
        big: &str,
        culture: Option<&str>,
        creator: &str,
        organic: &[String],
        slot: i64,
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
                organic: organic.len() as i32,
                organic_est: organic.len() as i32,
                exact: true,
                organic_wallets: organic.to_vec(),
                evidence: json!([]),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, symbol, name, decimals,
                base_raw, quote_raw, base_vault, quote_vault, lp_mint)
             VALUES ($1, $2, $3, $4, $5, $6, 'Test', 6, 206900000000000, 84990359056, $7, $8, $9)",
        )
        .bind(&pool)
        .bind(mint)
        .bind(format!("sig-{mint}"))
        .bind(slot)
        .bind(at)
        .bind(mint.to_uppercase())
        .bind(format!("bv-{mint}"))
        .bind(format!("qv-{mint}"))
        .bind(format!("lp-{mint}"))
        .execute(self.pg())
        .await
        .unwrap();
    }

    /// A stored map of `mint` at `stage`.
    async fn map(&self, mint: &str, stage: &str, slot: i64, at: DateTime<Utc>, doc: &Value) {
        own::insert(
            self.pg(),
            &NewDoc {
                mint,
                pool: Some(&format!("pool-{mint}")),
                stage,
                slot,
                depth: 20,
                traced: 3,
                complete: true,
                built_at: at,
                doc,
                reads: 0,
                credits: 0,
                members: &[],
            },
        )
        .await
        .unwrap()
        .expect("stored");
    }

    async fn funder(&self, wallet: &str, funder: &str, at: DateTime<Utc>) {
        own::put_funder(
            self.pg(),
            &own::Funder {
                wallet: wallet.into(),
                state: "known".into(),
                funder: Some(funder.into()),
                signature: Some(format!("fund-{wallet}")),
                slot: Some(1),
                funded_at: Some(at),
                evidence: None,
                read_at: at,
            },
        )
        .await
        .unwrap();
    }

    async fn stage(&self, slug: &str, stage: &str) {
        let day = t0().date_naive();
        narr::put_stage(
            self.pg(),
            &StageRow {
                slug: slug.into(),
                day,
                stage: Some(stage.into()),
                last3: 0.0,
                prev3: 0.0,
                peak3: 0.0,
                peak_day: None,
                first_day: Some(day - Span::days(2)),
                coins_28d: 5,
                words: String::new(),
            },
        )
        .await
        .unwrap();
    }
}

fn holder(rank: u64, w: &str, amount: u64, buy: Option<(i64, i64)>) -> Value {
    let mut h = json!({"rank": rank, "wallet": w, "amount": amount.to_string(), "kind": "person"});
    if let Some((slot, at)) = buy {
        h["traced"] = json!(true);
        h["acquired"] = json!({"state": "known", "how": "buy", "slot": slot, "at": at});
    }
    h
}

/// A small map: `entities` as (wallets, amount, creator, links), every
/// holder listed.
fn doc(
    creator: &str,
    entities: &[(&[String], u64, bool, &[&str])],
    buys: &[(String, i64, i64)],
) -> Value {
    let supply = 1_000_000u64;
    let mut list = vec![];
    let mut rank = 0;
    let mut es = vec![];
    for (ws, amount, cr, links) in entities {
        let each = amount / ws.len() as u64;
        for w in ws.iter() {
            rank += 1;
            let b = buys.iter().find(|b| &b.0 == w).map(|b| (b.1, b.2));
            list.push(holder(rank, w, each, b));
        }
        es.push(
            json!({"id": format!("E{}", es.len() + 1), "rank": es.len() + 1, "size": ws.len(),
                       "wallets": ws, "amount": amount.to_string(),
                       "pct": (*amount as f64 / supply as f64 * 10000.0).round() / 100.0,
                       "creator": cr, "links": links}),
        );
    }
    json!({
        "format": "ownership/1",
        "supply": supply.to_string(),
        "creator": {"wallet": creator, "launch_service": false},
        "holders": {"complete": true, "list": list, "rest": {"wallets": 0}},
        "entities": {"likely": es, "strict": []},
        "links": match entities.iter().find(|e| e.2) {
            Some(e) => json!([{"a": creator, "b": e.0[0], "type": "creator", "strength": "certain", "how": "funded"}]),
            None => json!([]),
        },
        "services": [],
        "measures": {},
    })
}

fn ws(ns: &[u8]) -> Vec<String> {
    ns.iter().map(|n| addr(*n)).collect()
}

/// Every wallet the tests seed (none may show in any answer).
fn seeded() -> Vec<String> {
    (1..=90).map(addr).collect()
}

fn no_wallets(v: &Value, what: &str) {
    let s = v.to_string();
    for w in seeded() {
        assert!(!s.contains(&w), "{what}: a full wallet {w}");
    }
}

/// Hat Cat this week: four coins, a map joining wallets 1 and 4 (then 4
/// buys another coin), 8 and 9 first funded by one wallet, wallet 30 an
/// early holder; Pope Leo with no maps; Few Cats where two wallets buy
/// every coin; six AI coins in 20 minutes with one wallet in each; Moo Deng
/// last week, whose buyers 50..55 are early in Pope Leo this week.
async fn seed(w: &World) {
    let t = t0();
    w.tag("hat-cat", "Hat Cat", "animals").await;
    w.tag("pope-leo", "Pope Leo", "people").await;
    w.tag("few-cats", "Few Cats", "animals").await;
    w.tag("moo-deng", "Moo Deng", "animals").await;
    let s = |n: i64| 400_000_000 + n * 10_000;
    w.coin(
        "h1",
        t - Span::hours(2),
        "animals",
        Some("hat-cat"),
        "CR1",
        &ws(&[1, 2, 3]),
        s(1),
    )
    .await;
    w.coin(
        "h2",
        t - Span::hours(5),
        "animals",
        Some("hat-cat"),
        "CR2",
        &ws(&[4, 6, 7]),
        s(2),
    )
    .await;
    w.coin(
        "h3",
        t - Span::hours(20),
        "animals",
        Some("hat-cat"),
        "CR3",
        &ws(&[8, 9, 10]),
        s(3),
    )
    .await;
    w.coin(
        "h4",
        t - Span::hours(40),
        "animals",
        Some("hat-cat"),
        "CR4",
        &ws(&[11, 12]),
        s(4),
    )
    .await;
    // h1's 15-minute map: wallets 1 and 4 one entity (a bundle) holding 5%,
    // wallet 30 (a sniper) 30%, the creator's cluster 2%.
    let g1 = t - Span::hours(2);
    let m1 = doc(
        "CR1",
        &[
            (&ws(&[30]), 300_000, false, &[]),
            (&ws(&[1, 4]), 50_000, false, &["bundle"]),
            (&ws(&[31]), 20_000, true, &["creator"]),
        ],
        &[
            (addr(30), s(1) + 1, g1.timestamp() + 1),
            (addr(1), s(1) - 50, g1.timestamp() - 30),
        ],
    );
    w.map("h1", "15m", s(1) + 2250, g1 + Span::minutes(15), &m1)
        .await;
    // An hour on: wallet 30 is gone (a flipper).
    let m1h = doc(
        "CR1",
        &[
            (&ws(&[1, 4]), 50_000, false, &["bundle"]),
            (&ws(&[31]), 20_000, true, &[]),
        ],
        &[],
    );
    w.map("h1", "1h", s(1) + 9000, g1 + Span::hours(1), &m1h)
        .await;
    // h2's map: its largest early buyer isn't linked to its creator.
    let m2 = doc("CR2", &[(&ws(&[6]), 100_000, false, &[])], &[]);
    w.map(
        "h2",
        "15m",
        s(2) + 2250,
        t - Span::hours(5) + Span::minutes(15),
        &m2,
    )
    .await;
    // h3: a recorded mainnet map (20 Dec 2026) stands for its 15-minute map.
    let p = format!(
        "{}/tests/fixtures/community/ownership/A66vETrj8G16jvYfRgvuHz8b9iZnAEEC7nDLsES2pump.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let f: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    w.map(
        "h3",
        "15m",
        s(3) + 2250,
        t - Span::hours(20) + Span::minutes(15),
        &f["expected"],
    )
    .await;
    // 8 and 9 first funded by one wallet an hour apart.
    w.funder(&addr(8), &addr(80), t - Span::days(3)).await;
    w.funder(&addr(9), &addr(80), t - Span::days(3) + Span::hours(1))
        .await;
    // Pope Leo: no maps; its buyers were Moo Deng's last week.
    w.coin(
        "p1",
        t - Span::hours(3),
        "people",
        Some("pope-leo"),
        "CR5",
        &ws(&[50, 51, 52, 60]),
        s(5),
    )
    .await;
    w.coin(
        "p2",
        t - Span::hours(6),
        "people",
        Some("pope-leo"),
        "CR6",
        &ws(&[53, 54, 55, 61]),
        s(6),
    )
    .await;
    for i in 0..3u8 {
        w.coin(
            &format!("m{i}"),
            t - Span::days(9) + Span::hours(i as i64),
            "animals",
            Some("moo-deng"),
            &format!("CR7{i}"),
            &ws(&[50 + 2 * i, 51 + 2 * i, 70 + i]),
            s(10 + i as i64),
        )
        .await;
    }
    // Few Cats: wallets 40 and 41 buy every coin; one coin mapped.
    for i in 0..4u8 {
        let mint = format!("f{i}");
        w.coin(
            &mint,
            t - Span::hours(7 + i as i64 * 3),
            "animals",
            Some("few-cats"),
            &format!("CR8{i}"),
            &ws(&[40, 41]),
            s(20 + i as i64),
        )
        .await;
    }
    let mf = doc("CR80", &[(&ws(&[42]), 10_000, false, &[])], &[]);
    w.map(
        "f0",
        "15m",
        s(20) + 2250,
        t - Span::hours(7) + Span::minutes(15),
        &mf,
    )
    .await;
    // AI: six coins within 20 minutes, wallet 20 early in each, its buy
    // traced by each coin's early map a minute after it started (only
    // traced buys make coordinated buying).
    for i in 0..6u8 {
        let ga = t - Span::hours(3) + Span::minutes(4 * i as i64);
        w.coin(
            &format!("a{i}"),
            ga,
            "ai",
            None,
            &format!("CR9{i}"),
            &ws(&[20, 21 + i]),
            s(30 + i as i64),
        )
        .await;
        let ma = doc(
            &format!("CR9{i}"),
            &[(&ws(&[20]), 40_000, false, &[])],
            &[(addr(20), s(30 + i as i64) + 150, ga.timestamp() + 60)],
        );
        w.map(
            &format!("a{i}"),
            "15m",
            s(30 + i as i64) + 2250,
            ga + Span::minutes(15),
            &ma,
        )
        .await;
    }
}

#[tokio::test]
async fn breadth_is_read_across_coins_and_served_without_a_wallet() {
    let Some(w) = world().await else { return };
    seed(&w).await;
    let r = job::pass(&w.svc, &w.c, t0()).await.unwrap();
    assert_eq!(r.coins, 10, "h1, h2, h3, f0 and the six AI coins have maps");
    // The graduations are looked up by mint (migration 9034's index).
    let ix: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_indexes WHERE tablename = 'community_graduations'
           AND indexname = 'community_graduations_mint'",
    )
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!(ix, 1, "an index on community_graduations (mint)");
    // h1's facts: the sniper flipped, the bundle, the creator's cluster.
    let f = store::coins(w.pg(), &["h1".to_string()]).await.unwrap();
    let e = f[0].early.as_array().unwrap();
    assert_eq!(e[0]["w"], json!([addr(30)]));
    assert_eq!(e[0]["sniper"], true);
    assert_eq!(e[0]["flipper"], true);
    assert_eq!(e[1]["bundler"], true);
    assert_eq!(e[1]["flipper"], false);
    assert_eq!(e[2]["creator"], true);
    assert_eq!(f[0].largest.as_ref().unwrap()["creator_linked"], false);
    assert_eq!(f[0].early_stage.as_deref(), Some("15m"));

    // The list: Hat Cat's early buying across its coins.
    let (s, v) = w.get("/api/community/narratives/breadth?days=7").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["format"], "mb-narratives-breadth/1");
    dump("breadth-list", &v);
    no_wallets(&v, "the list");
    let row = |v: &Value, slug: &str| {
        v["narratives"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["tag"]["slug"] == slug)
            .cloned()
            .unwrap()
    };
    let hc = row(&v, "hat-cat");
    // Buys: h1 {1, 2, 3}, h2 {4 → 1's entity, 6, 7}, h3 {8+9 one entity, 10},
    // h4 {11, 12} = 10 buys by 9 entities, 11 wallets.
    assert_eq!(
        (
            hc["buys"].as_i64(),
            hc["entities"].as_i64(),
            hc["wallets"].as_i64()
        ),
        (Some(10), Some(9), Some(11))
    );
    assert_eq!(hc["nakamoto"], 4);
    assert_eq!(hc["class"], "some");
    assert_eq!(
        hc["words"],
        "4 entities made half of Hat Cat's early buying (10 first-hour buys in 4 coins)."
    );
    assert_eq!(hc["coverage"]["coins_mapped"], 3);
    assert_eq!(hc["people"]["wallets"], 4 + 11);
    // 11 buyers × 9 entities / 11 wallet-coin pairs read + 4 creators.
    assert_eq!(hc["people"]["entities"], 4 + 9);
    assert_eq!(hc["people"]["counted"], "entities");
    assert_eq!(hc["self_dealing"]["coins"], 3);
    let few = row(&v, "few-cats");
    assert_eq!(
        (few["nakamoto"].as_i64(), few["class"].as_str()),
        (Some(1), Some("too_few"))
    );
    let pl = row(&v, "pope-leo");
    assert_eq!(pl["people"]["counted"], "wallets", "no maps");
    // The AI run is counted on the list.
    assert_eq!(row(&v, "ai")["campaigns"], 1);

    // One narrative: cohorts, coordinated buying, rotation (the largest
    // entities aren't listed: `SHOW_LARGEST` false).
    let (s, one) = w
        .get("/api/community/narratives/tags/hat-cat/breadth?days=7")
        .await;
    assert_eq!(s, 200, "{one}");
    dump("breadth-one", &one);
    no_wallets(&one, "one narrative");
    assert_eq!(one["format"], "mb-narrative-breadth/1");
    assert_eq!(one["largest"], json!([]), "no list of entities");
    assert_eq!(one["cohorts"]["coins"], 3);
    assert!(
        one["cohorts"]["by"]["sniper"]["share_pct"]
            .as_f64()
            .unwrap()
            > 0.0
    );
    assert!(
        one["cohorts"]["by"]["flipper"]["share_pct"]
            .as_f64()
            .unwrap()
            > 0.0
    );
    assert!(
        one["cohorts"]["by"]["bundler"]["share_pct"]
            .as_f64()
            .unwrap()
            > 0.0
    );
    assert_eq!(
        one["cohorts"]["by"]["holder"]["known_pct"], 0.0,
        "no 6-hour maps"
    );
    assert!(
        one["self_dealing"]["words"]
            .as_str()
            .unwrap()
            .starts_with("In 0 of 3 Hat Cat coins")
    );
    // The same through /api/v1, and the CLI's path.
    let (s, v1) = w.get("/api/v1/narratives/hat-cat/breadth?days=7").await;
    assert_eq!((s, &v1["nakamoto"]), (200, &json!(4)));
    let (s, l1) = w.get("/api/v1/narratives/breadth?days=1").await;
    assert_eq!((s, l1["days"].as_i64()), (200, Some(1)));
    assert_eq!(
        v1["largest"],
        json!([]),
        "no list of entities through /api/v1 either"
    );
    let (s, _) = w.get("/api/v1/narratives/no-such-tag/breadth").await;
    assert_eq!(s, 404);
    let (s, bad) = w.get("/api/v1/narratives/rotation?level=coins").await;
    assert_eq!((s, bad["code"].as_str()), (400, Some("bad_request")));

    // The days' rows for research.
    let days = store::days(
        w.pg(),
        "hat-cat",
        t0().date_naive() - Span::days(2),
        t0().date_naive(),
    )
    .await
    .unwrap();
    assert!(!days.is_empty());
    assert_eq!(days.iter().map(|d| d.buys).sum::<i32>(), 10, "{days:?}");

    // Off: the routes say so.
    w.set("community.breadth.on", json!(false)).await;
    w.c.reads.answers.clear();
    let (s, off) = w.get("/api/community/narratives/breadth").await;
    assert_eq!((s, off["code"].as_str()), (404, Some("off")));
}

#[tokio::test]
async fn coordinated_buying_is_alerted_once_a_week_to_the_feed() {
    let Some(w) = world().await else { return };
    seed(&w).await;
    let r = job::pass(&w.svc, &w.c, t0()).await.unwrap();
    assert_eq!(r.campaigns, 1);
    let cs = store::campaigns(w.pg(), None, t0() - Span::days(1), true, 10)
        .await
        .unwrap();
    assert_eq!(cs.len(), 1);
    let a = &cs[0];
    assert_eq!((a.slug.as_str(), a.coins, a.span_s), ("ai", 6, 20 * 60));
    assert_eq!(
        a.words,
        "Coordinated buying in AI & agents: one entity bought early into 6 of its coins within 20 minutes."
    );
    // The entity is kept only as this week's salted hash.
    let h: String = sqlx::query_scalar("SELECT entity FROM community_narrative_campaigns")
        .fetch_one(w.pg())
        .await
        .unwrap();
    assert_eq!(h.len(), 64);
    assert!(!seeded().iter().any(|x| h.contains(x.as_str())));
    let ev: Vec<(String, Value)> =
        sqlx::query_as("SELECT ref, body FROM community_fast_events WHERE kind = 'alert'")
            .fetch_all(w.pg())
            .await
            .unwrap();
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].1["alert"], "campaign");
    no_wallets(&ev[0].1, "the feed event");
    // Posting is off: nothing posted.
    let posts: i64 = sqlx::query_scalar("SELECT count(*) FROM community_posts")
        .fetch_one(w.pg())
        .await
        .unwrap();
    assert_eq!(posts, 0);
    // Again: the same run this week isn't alerted twice.
    let r = job::pass(&w.svc, &w.c, t0()).await.unwrap();
    assert_eq!(r.campaigns, 0);
    // A new map (a0's at 1 hour) joins another wallet to the entity
    // mid-week, one that sorts first, so the entity's key and label change:
    // still the same alert (its wallets were kept as this week's salted
    // hashes).
    let first = addr(0);
    let m = doc(
        "CR90",
        &[(&[first.clone(), addr(20)], 40_000, false, &[])],
        &[],
    );
    w.map(
        "a0",
        "1h",
        400_000_000 + 30 * 10_000 + 9000,
        t0() - Span::hours(2),
        &m,
    )
    .await;
    let r = job::pass(&w.svc, &w.c, t0()).await.unwrap();
    assert_eq!(r.coins, 1);
    assert_eq!(r.campaigns, 0, "the same entity with more wallets");
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM community_narrative_campaigns")
        .fetch_one(w.pg())
        .await
        .unwrap();
    assert_eq!(rows, 1);
    let (_, ai) = w.get("/api/v1/narratives/ai/breadth?days=7").await;
    assert_eq!(ai["coordinated"][0]["coins"], 6);
    assert_ne!(
        ai["coordinated"][0]["label"],
        json!(a.label),
        "its key changed, so a dedupe on the entity's hash alone would alert again"
    );
    // One pseudonym per entity and week: the alert takes the page's.
    let (_, l) = w.get("/api/v1/narratives/breadth?days=7").await;
    assert_eq!(l["campaigns"][0]["label"], ai["coordinated"][0]["label"]);
    let (label, facts_label): (String, String) =
        sqlx::query_as("SELECT label, facts->>'label' FROM community_narrative_campaigns")
            .fetch_one(w.pg())
            .await
            .unwrap();
    assert_eq!(json!(label), ai["coordinated"][0]["label"]);
    assert_eq!(label, facts_label);
    let members: Vec<String> =
        sqlx::query_scalar("SELECT unnest(members) FROM community_narrative_campaigns")
            .fetch_all(w.pg())
            .await
            .unwrap();
    assert_eq!(members.len(), 2, "both wallets, as salted hashes");
    assert!(
        members
            .iter()
            .all(|m| m.len() == 64 && !m.contains(&first) && !m.contains(&addr(20)))
    );
    // Shown in the list's recent alerts, then taken down by the owner.
    let (_, v) = w.get("/api/v1/narratives/breadth").await;
    assert_eq!(v["campaigns"][0]["coins"], 6);
    let res = w
        .http
        .post(format!(
            "{}/api/community/owner/narrative-campaigns/{}/remove",
            w.url, a.id
        ))
        .header("content-type", "application/json")
        .header("origin", ORIGIN)
        .bearer_auth(OWNER)
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), 200);
    let res = w
        .http
        .post(format!(
            "{}/api/community/owner/narrative-campaigns/{}/remove",
            w.url, a.id
        ))
        .header("content-type", "application/json")
        .header("origin", ORIGIN)
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), 403, "owner only");
    let (_, v) = w.get("/api/v1/narratives/breadth").await;
    assert!(v["campaigns"].as_array().unwrap().is_empty());
    // A launch service's coins never make one (its own wallet counts once).
    let few = mb_service::community::breadth::Cfg::load(w.pg())
        .await
        .unwrap();
    assert_eq!(few.campaign_min_coins, 5);
}

/// Coordinated buying goes to the channels only with both switches on, its
/// words and the narrative's page, never a wallet.
#[tokio::test]
async fn coordinated_buying_posts_only_when_posting_is_on() {
    use axum::Router;
    use axum::extract::{Path, State};
    use axum::routing::post;
    use mb_service::community::social::post::{Channels, Telegram};
    use std::sync::Mutex;
    let Some(w) = world().await else { return };
    seed(&w).await;
    let seen: Arc<Mutex<Vec<Value>>> = Arc::default();
    let tg = Router::new()
        .route(
            "/{bot}/{method}",
            post(
                |State(s): State<Arc<Mutex<Vec<Value>>>>,
                 Path((_bot, _method)): Path<(String, String)>,
                 body: axum::body::Bytes| async move {
                    let mut s = s.lock().unwrap();
                    s.push(serde_json::from_slice(&body).unwrap_or(Value::Null));
                    axum::Json(json!({"ok": true, "result": {"message_id": 1000 + s.len()}}))
                },
            ),
        )
        .with_state(seen.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let tg_url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, tg).await.unwrap() });
    w.c.social.set_channels(Channels::new(
        Some(Telegram::new(
            "123456:test-telegram-token",
            "@matrioshka_brain",
            &tg_url,
        )),
        None,
    ));
    // Posting on, the narratives' switch off: not posted.
    w.set("community.social.post", json!(true)).await;
    assert_eq!(job::pass(&w.svc, &w.c, t0()).await.unwrap().campaigns, 1);
    assert!(seen.lock().unwrap().is_empty());
    // Both on: the next run is posted.
    w.set("community.narratives.ui.post", json!(true)).await;
    let t = t0() + Span::hours(1);
    w.c.set_now(Some(t));
    for i in 0..5u8 {
        let gb = t - Span::minutes(50) + Span::minutes(3 * i as i64);
        w.coin(
            &format!("b{i}"),
            gb,
            "ai",
            None,
            &format!("CRB{i}"),
            &ws(&[85, 86 + i]),
            500_000_000 + i as i64,
        )
        .await;
        // Its early map traced wallet 85's buy a minute in.
        let mb = doc(
            &format!("CRB{i}"),
            &[(&ws(&[85]), 30_000, false, &[])],
            &[(addr(85), 500_000_000 + i as i64 + 150, gb.timestamp() + 60)],
        );
        w.map(
            &format!("b{i}"),
            "15m",
            500_000_000 + i as i64 + 2250,
            gb + Span::minutes(15),
            &mb,
        )
        .await;
    }
    assert_eq!(job::pass(&w.svc, &w.c, t).await.unwrap().campaigns, 1);
    let (kind, text): (String, String) =
        sqlx::query_as("SELECT kind, text FROM community_posts WHERE channel = 'telegram'")
            .fetch_one(w.pg())
            .await
            .unwrap();
    assert_eq!(kind, "campaign");
    assert!(
        text.starts_with("Coordinated buying in AI & agents: one entity bought early into 5 of its coins within 12 minutes.")
            && text.ends_with("Facts from Solana, not advice. http://localhost:4361/#/narratives/ai"),
        "{text}"
    );
    assert!(!seeded().iter().any(|x| text.contains(x.as_str())));
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn signals_count_entities_and_say_how() {
    let Some(w) = world().await else { return };
    seed(&w).await;
    w.set("community.narratives.ui.alert_min_people", json!(5))
        .await;
    w.set("community.narratives.ui.alert_min_creators", json!(2))
        .await;
    for s in ["hat-cat", "pope-leo", "few-cats"] {
        w.stage(s, "emerging").await;
    }
    job::pass(&w.svc, &w.c, t0()).await.unwrap();
    let made = mb_service::community::narratives_ui::alerts::pass(&w.svc, &w.c, t0())
        .await
        .unwrap();
    assert_eq!(made, 2, "Few Cats is held back");
    let alerts =
        mb_store::community_narratives_ui::alerts_since(w.pg(), t0() - Span::days(1), true, 10)
            .await
            .unwrap();
    let hc = alerts.iter().find(|a| a.slug == "hat-cat").unwrap();
    assert!(hc.words.ends_with(gates::BY_ENTITY), "{}", hc.words);
    // 11 buyers by wallet become 9 as entities.
    assert!(hc.words.contains("13 people took part"), "{}", hc.words);
    assert_eq!(hc.facts["breadth"]["counted"], "entities");
    assert_eq!(hc.facts["breadth"]["nakamoto"], 4);
    let pl = alerts.iter().find(|a| a.slug == "pope-leo").unwrap();
    assert!(pl.words.ends_with(gates::BY_WALLET), "{}", pl.words);
    assert!(!alerts.iter().any(|a| a.slug == "few-cats"));
    // The gate itself: one entity made half of Few Cats' early buying.
    let g = gates::window(&w.svc, t0() - Span::days(3), t0()).await;
    assert_eq!(
        g.holds_back("few-cats").as_deref(),
        Some("1 entity made half of its early buying (the gate is 3)")
    );
    // The culture match reads Hat Cat's people as entities.
    let d = mb_service::community::cvp::build(&w.svc, 7, t0(), None)
        .await
        .unwrap();
    assert_eq!(d.get("hat-cat").unwrap().w.participation, 13);
    assert_eq!(d.get("pope-leo").unwrap().w.participation, 2 + 8);
    // The Brain Brief: animals counted as entities, the rest by wallet.
    let f = nbrief::gather(&w.svc, t0().date_naive()).await.unwrap();
    assert_eq!(f["counted"], "mixed", "{f}");
    let words = nbrief::words(&f, "▲", "▼", false, 3).unwrap();
    assert!(
        words.ends_with("(people partly counted by wallet)"),
        "{words}"
    );
    // Without a world covering the window: by wallet.
    let none = gates::of(
        &mb_service::community::breadth::model::World::default(),
        10,
        20,
        3,
    );
    assert!(!none.ready);
    assert_eq!(none.counted("hat-cat"), "wallets");
}

#[tokio::test]
async fn rotation_follows_buyers_from_week_to_week() {
    let Some(w) = world().await else { return };
    seed(&w).await;
    job::pass(&w.svc, &w.c, t0()).await.unwrap();
    let (s, v) = w.get("/api/v1/narratives/rotation?level=culture").await;
    assert_eq!(s, 200, "{v}");
    dump("breadth-rotation", &v);
    no_wallets(&v, "rotation");
    let f = &v["flows"][0];
    assert_eq!(
        (
            f["from"]["slug"].as_str(),
            f["to"]["slug"].as_str(),
            f["entities"].as_i64()
        ),
        (Some("moo-deng"), Some("pope-leo"), Some(6))
    );
    let m = v["narratives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["tag"]["slug"] == "moo-deng")
        .unwrap();
    assert_eq!(m["last_week"], 9);
    assert_eq!(m["elsewhere"], 6);
    assert!(m["not_seen"].is_null(), "3 is under the minimum");
    // A larger minimum leaves the flow out (counted only).
    w.set("community.breadth.flow_min", json!(7)).await;
    w.c.reads.answers.clear();
    let (_, v) = w
        .get("/api/community/narratives/rotation?level=culture")
        .await;
    assert!(v["flows"].as_array().unwrap().is_empty());
    assert_eq!(v["small"]["flows"], 1);
    // A narrative's page: where Moo Deng's early buyers went.
    w.set("community.breadth.flow_min", json!(5)).await;
    w.c.reads.answers.clear();
    let (_, one) = w
        .get("/api/community/narratives/tags/moo-deng/breadth?days=28")
        .await;
    assert_eq!(one["rotation"]["went"][0]["tag"]["slug"], "pope-leo");
    assert_eq!(one["rotation"]["went"][0]["entities"], 6);
}

#[tokio::test]
async fn ask_mcp_and_the_research_item() {
    let Some(w) = world().await else { return };
    seed(&w).await;
    job::pass(&w.svc, &w.c, t0()).await.unwrap();
    let settings = AskSettings::from_settings(&mb_service::settings::load(w.pg()).await.unwrap());
    let mut cx = tools::Ctx {
        svc: &w.svc,
        c: &w.c,
        ip: "127.0.0.1",
        now: w.c.now(),
        ours: HashSet::new(),
        checks: 0,
        wallet: "W1",
        turn: 1,
        question: "Is #hat-cat broad or a few big players?",
        settings: &settings,
        acquiring: vec![],
        suggest: None,
        held: 0.0,
        staked: 0.0,
        stake_note: None,
    };
    // Under the minimum of early buys: too little to say.
    w.set("community.breadth.min_buys", json!(11)).await;
    let out = tools::run(&mut cx, "narrative_breadth", &json!({"tag": "Hat Cat"}))
        .await
        .unwrap();
    assert_eq!(out.outcome, "too_little");
    assert_eq!(out.body["breadth"], "too_few");
    dump("breadth-ask", &out.body);
    no_wallets(&out.body, "Ask's body");
    assert_eq!(out.body["early_buying"]["entities_making_half"], 4);
    assert_eq!(out.body["people"]["by_entity"], 13);
    assert!(
        !out.body.to_string().contains("label\""),
        "no entity labels for the model"
    );
    assert_eq!(out.series.as_ref().unwrap()["kind"], "bars");
    w.set("community.breadth.min_buys", json!(10)).await;
    let out = tools::run(
        &mut cx,
        "narrative_breadth",
        &json!({"tag": "#hat-cat", "days": 7}),
    )
    .await
    .unwrap();
    assert_eq!(out.outcome, "found");
    assert_eq!(out.body["breadth"], "some");
    // A chart drawn from the lookup's own series (its cohorts' shares).
    let ids = vec!["e1".to_string()];
    let lookups: BTreeMap<String, Value> = [("e1".to_string(), out.series.clone().unwrap())]
        .into_iter()
        .collect();
    let raw = "Its early holders:\n```chart\n{\"type\": \"bar\", \"from\": \"e1\", \"title\": \"Early holders by cohort\"}\n```";
    let checked = answer::check_with(raw, &ids, &lookups, &answer::Grounding::default(), "");
    assert_eq!(checked.charts.len(), 1, "{:?}", checked.flagged);
    assert_eq!(checked.charts[0]["unit"], "pct");
    let out = tools::run(&mut cx, "narrative_rotation", &json!({"tag": "moo-deng"}))
        .await
        .unwrap();
    assert_eq!(out.body["went_to"][0]["narrative"], "Pope Leo");
    assert_eq!(out.body["early_in_none_this_week"], "fewer than 5");
    no_wallets(&out.body, "rotation's body");
    let miss = tools::run(&mut cx, "narrative_breadth", &json!({"tag": "no such"}))
        .await
        .unwrap_err();
    assert_eq!(miss.outcome, "empty");

    // MCP: listed, and answers anyone.
    let listed = mb_service::mcp::handle(
        &w.svc,
        &mb_service::agent::Actor::Public,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
    )
    .await
    .unwrap();
    assert!(
        listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == breadth::mcp::NAME)
    );
    let v = breadth::mcp::call(
        &w.svc,
        &mb_service::agent::Actor::Public,
        &json!({"tag": "hat-cat"}),
    )
    .await
    .unwrap();
    assert_eq!(v["format"], "mb-narrative-breadth/1");
    let v = breadth::mcp::call(
        &w.svc,
        &mb_service::agent::Actor::Public,
        &json!({"rotation": true, "level": "culture"}),
    )
    .await
    .unwrap();
    assert_eq!(v["format"], "mb-narratives-rotation/1");

    // The research item: on the agenda with its data as evidence.
    let wd = breadth::world(&w.c).unwrap();
    let cfg = breadth::Cfg::load(w.pg()).await.unwrap();
    let id = memo::pass(&w.svc, &wd, &cfg, t0(), true)
        .await
        .unwrap()
        .unwrap();
    let item = mb_store::mind::agenda_get(w.pg(), id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (item.subject.as_str(), item.kind.as_str()),
        ("market", memo::KIND)
    );
    assert!(item.reason.contains(memo::QUESTION));
    assert!(item.reason.contains("TODO (Proof of Foresight)"));
    let h = item.evidence[0]["evidence"].as_str().unwrap();
    let mut b = [0u8; 32];
    for (i, x) in b.iter_mut().enumerate() {
        *x = u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).unwrap();
    }
    let data: Value =
        serde_json::from_slice(&w.svc.store.evidence.read(&b).await.unwrap()).unwrap();
    assert_eq!(data["format"], "mb-breadth-research/1");
    no_wallets(&data, "the research data");
    // Once a week unless forced.
    assert!(
        memo::pass(&w.svc, &wd, &cfg, t0(), false)
            .await
            .unwrap()
            .is_none()
    );

    // Off: Ask's lookups say so and suggest nothing, as the routes do (F6).
    w.set("community.breadth.on", json!(false)).await;
    for (name, input) in [
        ("narrative_breadth", json!({"tag": "hat-cat"})),
        ("narrative_rotation", json!({"tag": "moo-deng"})),
        ("narrative_rotation", json!({})),
    ] {
        let miss = tools::run(&mut cx, name, &input).await.unwrap_err();
        assert_eq!(
            (miss.outcome, miss.words.as_str()),
            ("empty", breadth::ask::OFF),
            "{name}"
        );
    }
    assert!(breadth::ask::suggested(&w.svc, &w.c).await.is_empty());
    w.set("community.breadth.on", json!(true)).await;
    assert_eq!(breadth::ask::suggested(&w.svc, &w.c).await.len(), 1);
}

/// No request builds the world (F4): before the job's first pass the
/// routes answer 503 `not_ready`, Ask says so and the gates count by wallet
/// (their words say why); a world older than the gates read isn't rebuilt
/// by them either. Only the job builds one, on the main pool.
#[tokio::test]
async fn requests_never_build_the_world() {
    let Some(w) = world().await else { return };
    seed(&w).await;
    for path in [
        "/api/v1/narratives/breadth?days=7",
        "/api/community/narratives/tags/hat-cat/breadth",
        "/api/v1/narratives/rotation?level=culture",
    ] {
        let (s, v) = w.get(path).await;
        assert_eq!(
            (s, v["code"].as_str()),
            (503, Some("not_ready")),
            "{path}: {v}"
        );
        assert_eq!(v["error"], breadth::NOT_READY);
    }
    assert!(w.c.breadth.latest().is_none(), "a route built a world");
    // The gates: by wallet, said why; still no world.
    let g = gates::window(&w.svc, t0() - Span::days(3), t0()).await;
    assert!(!g.ready);
    assert_eq!(
        g.worded("hat-cat", "Emerging.".into()),
        format!("Emerging. {}", gates::NOT_WORKED_OUT)
    );
    let d = mb_service::community::cvp::build(&w.c.reads.svc(&w.svc), 7, t0(), None)
        .await
        .unwrap();
    assert_eq!(
        d.get("hat-cat").unwrap().w.participation,
        4 + 11,
        "by wallet"
    );
    assert!(w.c.breadth.latest().is_none(), "the gates built a world");
    // Ask: not worked out yet.
    let settings = AskSettings::from_settings(&mb_service::settings::load(w.pg()).await.unwrap());
    let mut cx = tools::Ctx {
        svc: &w.svc,
        c: &w.c,
        ip: "127.0.0.1",
        now: w.c.now(),
        ours: HashSet::new(),
        checks: 0,
        wallet: "W1",
        turn: 1,
        question: "Is #hat-cat broad?",
        settings: &settings,
        acquiring: vec![],
        suggest: None,
        held: 0.0,
        staked: 0.0,
        stake_note: None,
    };
    let miss = tools::run(&mut cx, "narrative_breadth", &json!({"tag": "hat-cat"}))
        .await
        .unwrap_err();
    assert_eq!(miss.words, breadth::NOT_READY);
    assert!(w.c.breadth.latest().is_none(), "Ask built a world");
    // The job builds it; the routes answer from it.
    job::pass(&w.svc, &w.c, t0()).await.unwrap();
    let built = w.c.breadth.latest().unwrap().at;
    assert_eq!(built, t0().timestamp());
    let (s, _) = w.get("/api/v1/narratives/breadth?days=7").await;
    assert_eq!(s, 200);
    // Two hours on, the world is too old for the gates: by wallet, and
    // they don't build a new one.
    w.c.set_now(Some(t0() + Span::hours(2)));
    let g = gates::window(&w.svc, t0() - Span::days(3), t0()).await;
    assert!(!g.ready);
    assert_eq!(
        w.c.breadth.latest().unwrap().at,
        built,
        "the gates rebuilt the world"
    );
}

/// The world reads the first funders of every wallet it joins (F7): a
/// wallet only a later map joins (a group) and a coin's creator in an early
/// entity are joined to other coins' buyers through a shared funder.
#[tokio::test]
async fn first_funders_are_read_for_groups_and_creators() {
    let Some(w) = world().await else { return };
    w.tag("z-cat", "Z Cat", "animals").await;
    let t = t0();
    let s = |n: i64| 600_000_000 + n * 10_000;
    // z1: wallet 61 early; its 6-hour map joins 61 with 62 (62 in no other
    // list); the creator CRZ (holding none) is tied to its early entity 63.
    w.coin(
        "z1",
        t - Span::hours(9),
        "animals",
        Some("z-cat"),
        "CRZ",
        &ws(&[61]),
        s(1),
    )
    .await;
    let early = doc(
        "CRZ",
        &[
            (&ws(&[61]), 100_000, false, &[]),
            (&ws(&[63]), 50_000, true, &["creator"]),
        ],
        &[],
    );
    w.map(
        "z1",
        "15m",
        s(1) + 2250,
        t - Span::hours(9) + Span::minutes(15),
        &early,
    )
    .await;
    let later = doc("CRZ", &[(&ws(&[61, 62]), 100_000, false, &[])], &[]);
    w.map("z1", "6h", s(1) + 54_000, t - Span::hours(3), &later)
        .await;
    // z2 and z3: one first-hour buyer each.
    w.coin(
        "z2",
        t - Span::hours(8),
        "animals",
        Some("z-cat"),
        "CRZ2",
        &ws(&[64]),
        s(2),
    )
    .await;
    w.coin(
        "z3",
        t - Span::hours(7),
        "animals",
        Some("z-cat"),
        "CRZ3",
        &ws(&[65]),
        s(3),
    )
    .await;
    // 62 and 64 first funded by wallet 70 an hour apart; the creator and 65
    // by wallet 71.
    w.funder(&addr(62), &addr(70), t - Span::days(2)).await;
    w.funder(&addr(64), &addr(70), t - Span::days(2) + Span::hours(1))
        .await;
    w.funder("CRZ", &addr(71), t - Span::days(2)).await;
    w.funder(&addr(65), &addr(71), t - Span::days(2) + Span::hours(1))
        .await;
    job::pass(&w.svc, &w.c, t).await.unwrap();
    let wd = breadth::world(&w.c).unwrap();
    let e = |x: &str| wd.ent(wd.wallets.iter().position(|y| y == x).unwrap() as u32);
    assert_eq!(e(&addr(61)), e(&addr(62)), "the 6-hour map's group");
    assert_eq!(
        e(&addr(62)),
        e(&addr(64)),
        "a group's wallet: its funder read"
    );
    assert_eq!(e("CRZ"), e(&addr(63)), "the creator in its early entity");
    assert_eq!(e("CRZ"), e(&addr(65)), "the creator: its funder read");
    let (_, v) = w.get("/api/v1/narratives/z-cat/breadth?days=7").await;
    assert_eq!(
        (v["buys"].as_i64(), v["entities"].as_i64()),
        (Some(3), Some(2)),
        "{v}"
    );
}

/// A row keeps the newest members (F8): once full, the wallets a run just
/// joined still go in, so a later run sharing only those is the same alert.
#[tokio::test]
async fn an_alert_keeps_its_newest_members() {
    let Some(w) = world().await else { return };
    let hex = |c: char| std::iter::repeat_n(c, 64).collect::<String>();
    let run = |entity: &str, members: Vec<String>| {
        store::NewCampaign {
        slug: "ai".into(),
        week: mb_service::community::breadth::model::week_of(t0()),
        entity: entity.into(),
        members,
        label: "Amber Heron 41".into(),
        coins: 5,
        span_s: 600,
        first_at: t0() - Span::minutes(30),
        last_at: t0() - Span::minutes(20),
        mints: vec!["m1".into()],
        at: t0(),
        words: "Coordinated buying in AI & agents: one entity bought early into 5 of its coins within 10 minutes.".into(),
        facts: json!({"label": "Amber Heron 41"}),
    }
    };
    let full: Vec<String> = (0..store::MEMBERS_KEPT)
        .map(|i| format!("old{i}"))
        .collect();
    let id = match store::record_campaign(w.pg(), &run(&hex('a'), full), 6)
        .await
        .unwrap()
    {
        store::Recorded::New(id) => id,
        r => panic!("{r:?}"),
    };
    // The same entity again, one more wallet joined to it (and a new label).
    let mut again = run(&hex('a'), vec!["new1".into(), "old0".into()]);
    again.label = "Quiet Lynx 73".into();
    assert_eq!(
        store::record_campaign(w.pg(), &again, 6).await.unwrap(),
        store::Recorded::Already(id)
    );
    let (n, has, label): (i64, bool, String) = sqlx::query_as(
        "SELECT cardinality(members)::bigint, 'new1' = ANY(members), label
         FROM community_narrative_campaigns WHERE id = $1",
    )
    .bind(id)
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!(
        (n, has),
        (store::MEMBERS_KEPT as i64, true),
        "the newest kept"
    );
    assert_eq!(label, "Quiet Lynx 73");
    // A run whose key changed again, sharing only the newly joined wallet.
    assert_eq!(
        store::record_campaign(w.pg(), &run(&hex('b'), vec!["new1".into()]), 6)
            .await
            .unwrap(),
        store::Recorded::Already(id)
    );
}

/// A run seen on both sides of Monday 00:00 UTC is alerted once (F1).
#[tokio::test]
async fn a_run_across_monday_is_alerted_once() {
    let Some(w) = world().await else { return };
    // Sunday 20 Dec, from 23:36: five AI coins four minutes apart, wallet
    // 88's buy traced in each a minute in.
    let sunday = Utc.with_ymd_and_hms(2026, 12, 20, 23, 36, 0).unwrap();
    for i in 0..5u8 {
        let g = sunday + Span::minutes(4 * i as i64);
        let slot = 700_000_000 + i as i64 * 10_000;
        w.coin(
            &format!("x{i}"),
            g,
            "ai",
            None,
            &format!("CRX{i}"),
            &ws(&[88]),
            slot,
        )
        .await;
        let m = doc(
            &format!("CRX{i}"),
            &[(&ws(&[88]), 30_000, false, &[])],
            &[(addr(88), slot + 150, g.timestamp() + 60)],
        );
        w.map(
            &format!("x{i}"),
            "15m",
            slot + 2250,
            g + Span::seconds(30),
            &m,
        )
        .await;
    }
    let late = Utc.with_ymd_and_hms(2026, 12, 20, 23, 59, 0).unwrap();
    w.c.set_now(Some(late));
    assert_eq!(job::pass(&w.svc, &w.c, late).await.unwrap().campaigns, 1);
    // Monday, ten minutes in: a new week and a new salt, the same run.
    let monday = Utc.with_ymd_and_hms(2026, 12, 21, 0, 10, 0).unwrap();
    w.c.set_now(Some(monday));
    assert_eq!(job::pass(&w.svc, &w.c, monday).await.unwrap().campaigns, 0);
    let rows: Vec<(chrono::NaiveDate, i32)> =
        sqlx::query_as("SELECT week, coins FROM community_narrative_campaigns")
            .fetch_all(w.pg())
            .await
            .unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(
        rows[0].0.to_string(),
        "2026-12-14",
        "the week of its first buy"
    );
    let events: i64 =
        sqlx::query_scalar("SELECT count(*) FROM community_fast_events WHERE kind = 'alert'")
            .fetch_one(w.pg())
            .await
            .unwrap();
    assert_eq!(events, 1, "delivered once");
}
