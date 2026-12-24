//! The Brain Cam's feed (`community::mind`, `GET /api/community/mind`): its
//! shape, MATRIOSHKA's own pools never in it, System 1's decisions shown only
//! once they are 30 minutes old and in paper words, the research under way
//! with its write-up and memos, today's counts and reasons, the 24 hours,
//! the vote, and the route (404 with the feature off, not stored by caches);
//! a coin's card and today's lists, and their routes. Needs
//! `MB_TEST_DATABASE_URL` (skipped without it).

use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{DateTime, Duration as Span, Utc};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::http::router_with;
use mb_service::community::{Community, Config, Network, mind, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::universe::{self as uni, PoolUpsert, TokenUpsert};
use mb_types::Pubkey;
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-mind-tests-0123456789abcdef";
const WSOL: &str = "So11111111111111111111111111111111111111112";

/// A disposable database, dropped with the test.
struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pcm_{n:x}");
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

fn key(b: u8) -> String {
    Pubkey::new([b; 32]).to_string()
}

fn now() -> DateTime<Utc> {
    "2026-12-17T14:00:00Z".parse().unwrap()
}

fn min(m: i64) -> DateTime<Utc> {
    now() - Span::minutes(m)
}

struct World {
    svc: Service,
    c: Arc<Community>,
    mint: String,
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
    let mint = key(200);
    let treasury = key(201);
    let c = Arc::new(Community::new(Config {
        mint: mint.clone(),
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
    c.set_now(Some(now()));
    Some(World {
        svc,
        c,
        mint,
        _db: db,
        _dir: dir,
    })
}

fn pool(address: &str, name: &str, base: &str, created: Option<DateTime<Utc>>) -> PoolUpsert {
    PoolUpsert {
        address: address.into(),
        dex: Some("pumpswap".into()),
        name: Some(name.into()),
        base_mint: base.into(),
        quote_mint: WSOL.into(),
        created_at: created,
        reserve_usd: None,
        volume_h24_usd: Some(1000.0),
        tx_h1: None,
    }
}

fn token(mint: &str) -> TokenUpsert {
    TokenUpsert {
        mint: mint.into(),
        symbol: None,
        name: None,
        decimals: Some(6),
        coingecko_id: None,
        image_url: None,
    }
}

/// Pools USQR (hot), NEW (warm, 22 minutes old), BAD (cold) and MATRIOSHKA's
/// own (hot), and an hour of the brain's work on them; returns
/// (usqr, new, ours) pool addresses.
async fn seed(w: &World) -> (String, String, String) {
    let pg = &w.svc.store.pg;
    let (usqr_m, new_m, bad_m) = (key(1), key(2), key(3));
    let (usqr, new, bad, ours) = (key(11), key(12), key(13), key(15));
    uni::upsert_tokens(
        pg,
        &[
            token(&usqr_m),
            token(&new_m),
            token(&bad_m),
            token(&w.mint),
            token(WSOL),
        ],
    )
    .await
    .unwrap();
    uni::upsert_pools(
        pg,
        &[
            pool(&usqr, "USQR / SOL", &usqr_m, None),
            pool(&new, "NEW / SOL", &new_m, Some(min(22))),
            pool(&bad, "BAD / SOL", &bad_m, None),
            pool(&ours, "MATRIOSHKA / SOL", &w.mint, None),
        ],
    )
    .await
    .unwrap();
    for (p, tier, reason) in [
        (&usqr, "hot", "busy"),
        (&new, "warm", "new pool"),
        (&bad, "cold", "quiet"),
        (&ours, "hot", "busy"),
    ] {
        sqlx::query("UPDATE pools SET tier = $2, tier_reason = $3 WHERE address = $1")
            .bind(p)
            .bind(tier)
            .bind(reason)
            .execute(pg)
            .await
            .unwrap();
    }
    // Found: NEW 10 minutes ago, ours 5 minutes ago.
    for (p, m, at) in [(&new, &new_m, min(10)), (&ours, &w.mint, min(5))] {
        sqlx::query("INSERT INTO candidates (pool, mint, found_at) VALUES ($1, $2, $3)")
            .bind(p)
            .bind(m)
            .bind(at)
            .execute(pg)
            .await
            .unwrap();
    }
    // Screens: USQR failed the holders rule, ours passed.
    let failed = json!([
        {"rule": "age", "pass": true, "read": "3 days", "expr": "", "reason": ""},
        {"rule": "holders", "pass": false, "read": "62%", "expr": "", "reason": "the top 10 holders hold over 50%"}
    ]);
    for (p, m, pass, rules, at) in [
        (&usqr, &usqr_m, false, failed, min(8)),
        (&ours, &w.mint, true, json!([]), min(7)),
    ] {
        sqlx::query("INSERT INTO screens (pool, mint, at, config_hash, pass, rules, facts) VALUES ($1, $2, $3, 'h', $4, $5, '{}')")
            .bind(p)
            .bind(m)
            .bind(at)
            .bind(pass)
            .bind(rules)
            .execute(pg)
            .await
            .unwrap();
    }
    // Tier moves: USQR in to hot, ours too.
    for p in [&usqr, &ours] {
        sqlx::query("INSERT INTO attention_log (at, pool, tier_from, tier_to, score, reason) VALUES ($1, $2, 'warm', 'hot', 1, 'busy')")
            .bind(min(6))
            .bind(p)
            .execute(pg)
            .await
            .unwrap();
    }
    // Liquidity reads of 25 pools 4:00 ago, and in the minute before two
    // batches of 25 others each (4:30 and 4:45 ago: one read of 50), both
    // shown; 70 minutes ago (not shown: only the last hour's), and one of 3
    // pools (not a read of every coin).
    let reads = [
        (now() - Span::seconds(240), 25u8, 100u8),
        (now() - Span::seconds(270), 25, 100),
        (now() - Span::seconds(285), 25, 130),
        (min(70), 25, 100),
        (min(2), 3, 100),
    ];
    for (at, n, first) in reads {
        for i in 0..n {
            sqlx::query("INSERT INTO pool_reserves (pool, event_time, available_at, slot, base_raw, quote_raw) VALUES ($1, $2, $2, 1, 1, 1)")
                .bind(key(first + i))
                .bind(at)
                .execute(pg)
                .await
                .unwrap();
        }
    }
    // USQR's holder history, with evidence; ours too.
    for m in [&usqr_m, &w.mint] {
        sqlx::query("INSERT INTO token_extras (mint, kind, fetched_at, data, evidence) VALUES ($1, 'holders_chart', $2, '{}', '\\x01')")
            .bind(m)
            .bind(min(3))
            .execute(pg)
            .await
            .unwrap();
    }
    // System 1: an entry on USQR 40 minutes ago (shown), a refusal on USQR
    // 10 minutes ago (too recent), a closed position on ours 45 minutes ago
    // (never shown) and an entry 25 hours ago (too old).
    let (iu, io) = (instrument(pg, &usqr).await, instrument(pg, &ours).await);
    for (seq, kind, at, i, rec) in [
        (1i64, "intent", min(25 * 60), iu, json!({"side": "buy"})),
        (
            2,
            "outcome",
            min(45),
            io,
            json!({"exit_reason": "take_profit"}),
        ),
        (3, "intent", min(40), iu, json!({"side": "buy"})),
        (
            4,
            "refusal",
            min(10),
            iu,
            json!({"side": "buy", "check": "slippage"}),
        ),
    ] {
        sqlx::query("INSERT INTO journal (seq, kind, at, policy, instrument, record) VALUES ($1, $2, $3, 'momentum', $4, $5)")
            .bind(seq)
            .bind(kind)
            .bind(at)
            .bind(i)
            .bind(rec)
            .execute(pg)
            .await
            .unwrap();
    }
    // Round 1 researching USQR since 20 minutes ago, its chat's memo; round 2
    // open with three questions.
    let agenda: i64 = sqlx::query_scalar(
        "INSERT INTO agenda (subject, kind, reason, score, expires_at) VALUES ($1, 'pool', 'Why is USQR so busy?', 1, $2) RETURNING id",
    )
    .bind(format!("pool:{usqr}"))
    .bind(now() + Span::days(1))
    .fetch_one(pg)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO community_rounds (id, opens_at, closes_at, opened_at, settings, state, research_kind,
           research_agenda_id, research_state, research_started_at, research_conversation_id, research_detail)
         VALUES (1, $1, $2, $1, '{}', 'researching', 'brain_top', $3, 'running', $4, 77, 'reading the pool')",
    )
    .bind(min(300))
    .bind(min(30))
    .bind(agenda)
    .bind(min(20))
    .execute(pg)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO memos (subject, title, body, grounded, author, session)
         VALUES ('pool', 'USQR', $1, true, 'agent:chat.77', 'chat:77')",
    )
    .bind(json!({"sections": [
        {"heading": "What we found", "statements": [{"text": "Volume doubled in an hour."}, {"text": "Most of it is two wallets."}]},
        {"heading": "Not this", "statements": [{"text": "Hidden."}]}
    ]}))
    .execute(pg)
    .await
    .unwrap();
    sqlx::query("INSERT INTO community_rounds (id, opens_at, closes_at, opened_at, settings, state) VALUES (2, $1, $2, $1, '{}', 'open')")
        .bind(min(30))
        .bind(now() + Span::minutes(42))
        .execute(pg)
        .await
        .unwrap();
    for t in ["First question", "Second question", "Third question"] {
        sqlx::query(
            "INSERT INTO community_candidates (round_id, kind, title) VALUES (2, 'question', $1)",
        )
        .bind(t)
        .execute(pg)
        .await
        .unwrap();
    }
    (usqr, new, ours)
}

async fn instrument(pg: &sqlx::PgPool, pool: &str) -> i32 {
    sqlx::query_scalar("SELECT instrument_id FROM pools WHERE address = $1")
        .bind(pool)
        .fetch_one(pg)
        .await
        .unwrap()
}

fn texts(v: &Value) -> Vec<String> {
    v["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["text"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn the_feed_in_plain_words_with_system_1_late_and_ours_left_out() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let (usqr, new, ours) = seed(&w).await;
    let v = mind::build(&w.svc, &w.c, now()).await.unwrap();
    assert_eq!(v["format"], "mb-mind/1");
    // The pump.fun live check is off unless the startup hook turns it on
    // (pumplive::from_env): unknown, so the page shows no link.
    assert_eq!(v["stream"], Value::Null);
    assert_eq!(v["at"], now().timestamp_millis());

    // The shells: every coin but ours, with its symbol.
    let coins = v["coins"].as_array().unwrap();
    let pools: Vec<&str> = coins.iter().map(|c| c["pool"].as_str().unwrap()).collect();
    assert_eq!(coins.len(), 3, "{coins:?}");
    assert!(!pools.contains(&ours.as_str()));
    let u = coins.iter().find(|c| c["pool"] == usqr.as_str()).unwrap();
    assert_eq!(
        (u["symbol"].as_str(), u["tier"].as_str()),
        (Some("USQR"), Some("hot"))
    );

    // The hour, newest first, in plain words; nothing about ours.
    let t = texts(&v);
    assert_eq!(
        t,
        vec![
            "Filled in the holder history of $USQR.",
            "Read the liquidity of 25 PumpSwap coins, for the holders-vs-liquidity study.",
            "Read the liquidity of 50 PumpSwap coins, for the holders-vs-liquidity study.",
            "$USQR moved to the inner shell: busy. System 1 is watching it.",
            "Ruled out $USQR: the top 10 holders hold over 50%.",
            "New coin spotted: $NEW, 12 minutes old on PumpSwap.",
            "Researching round 1: Why is USQR so busy?",
            "would have stepped in on $USQR (paper).",
        ],
        "{t:#?}"
    );
    let evs = v["events"].as_array().unwrap();
    assert!(evs.iter().all(|e| e["pool"] != ours.as_str()));
    let replay = evs.iter().find(|e| e["kind"] == "replay").unwrap();
    assert_eq!(replay["verdict"], "would step in");
    assert_eq!(replay["at"], min(40).timestamp_millis());
    assert!(
        evs.iter()
            .any(|e| e["kind"] == "found" && e["pool"] == new.as_str())
    );
    let ids: std::collections::HashSet<&str> =
        evs.iter().map(|e| e["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), evs.len(), "ids are unique");
    // The merged read is at its minute's last batch.
    let reads: Vec<&Value> = evs.iter().filter(|e| e["kind"] == "liquidity").collect();
    assert_eq!(
        reads[1]["at"],
        (now() - Span::seconds(270)).timestamp_millis()
    );

    // The research under way, with its write-up's first section, its memos,
    // and who chose it (the brain: no winner).
    let memo: i64 = sqlx::query_scalar("SELECT id FROM memos WHERE session = 'chat:77'")
        .fetch_one(&w.svc.store.pg)
        .await
        .unwrap();
    assert_eq!(
        v["research"],
        json!({
            "round": 1, "title": "Why is USQR so busy?", "pool": usqr, "symbol": "USQR", "state": "running",
            "started_at": min(20).timestamp_millis(),
            "text": "Volume doubled in an hour. Most of it is two wallets.",
            "picked_by": "brain", "steps": 0,
            "memos": [{"id": memo, "title": "USQR", "grounded": true}],
        })
    );

    // Today: ours not counted; why USQR was ruled out.
    assert_eq!(
        v["today"],
        json!({"graduated": 0, "found": 1, "checked": 1, "passed": 0, "failed": 1,
               "reasons": [{"rule": "holders", "words": "the top 10 holders hold over 50%", "n": 1}]})
    );
    assert_eq!(v["fuel"]["budget"], 1000.0);
    assert_eq!(
        v["fuel"]["resets_at"],
        "2026-12-18T00:00:00Z"
            .parse::<DateTime<Utc>>()
            .unwrap()
            .timestamp_millis()
    );
    // The 24 hours, oldest first: the 13:00 hour has what happened (System
    // 1's entry 40 minutes ago is old enough to count, the refusal 10
    // minutes ago not yet; ours never), the 14:00 hour has just begun.
    let hours = v["hours"].as_array().unwrap();
    assert_eq!(hours.len(), 24);
    assert_eq!(hours[0]["at"], (now() - Span::hours(23)).timestamp_millis());
    assert_eq!(
        hours[22],
        json!({"at": min(60).timestamp_millis(), "graduated": 0, "found": 1, "checked": 1, "passed": 0, "research": 1, "system1": 1})
    );
    assert_eq!(
        hours[23],
        json!({"at": now().timestamp_millis(), "graduated": 0, "found": 0, "checked": 0, "passed": 0, "research": 0, "system1": 0})
    );
    let s1: i64 = hours.iter().map(|h| h["system1"].as_i64().unwrap()).sum();
    assert_eq!(
        s1, 1,
        "the entry 25 hours ago is before the first hour: {hours:?}"
    );
    // No engine here: System 1 is off and says why; it would watch USQR (not
    // ours); its last paper decision is the one shown.
    let s = &v["system1"];
    assert_eq!(
        (
            s["on"].clone(),
            s["why"].clone(),
            s["delay_min"].clone(),
            s["events_5m"].clone(),
            s["decisions_5m"].clone()
        ),
        (
            json!(false),
            json!("it isn't connected right now"),
            json!(30),
            json!(0),
            json!(0)
        )
    );
    assert_eq!(s["kinds"], json!([]));
    assert_eq!(s["line"].as_array().unwrap().len(), mind::LINE_MIN);
    assert_eq!(
        s["watching"],
        json!([{"pool": usqr, "symbol": "USQR", "tx_h1": null, "reserve_usd": null}])
    );
    assert_eq!(s["last"]["text"], "would have stepped in on $USQR (paper).");
    // The open round's two leading questions.
    assert_eq!(v["vote"]["round"], 2);
    assert_eq!(
        v["vote"]["ends_at"],
        (now() + Span::minutes(42)).timestamp_millis()
    );
    assert_eq!(v["vote"]["top"].as_array().unwrap().len(), 2);
    // Holders' questions say so (the broadcast leaves their words out, TM-43).
    assert!(
        v["vote"]["top"]
            .as_array()
            .unwrap()
            .iter()
            .all(|q| q["holders"] == true),
        "{}",
        v["vote"]
    );

    // System 1's refusal shows once it is 30 minutes old.
    let later = mind::build(&w.svc, &w.c, now() + Span::minutes(25))
        .await
        .unwrap();
    let t = texts(&later);
    assert!(
        t.iter()
            .any(|x| x == "stood aside on $USQR: the price would have moved too much."),
        "{t:#?}"
    );
    assert!(t.iter().all(|x| !x.contains("MATRIOSHKA")));
}

#[tokio::test]
async fn nothing_yet_and_the_route() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    // An empty brain: no coins, no events, no research, no vote.
    let v = mind::build(&w.svc, &w.c, now()).await.unwrap();
    assert_eq!(v["coins"], json!([]));
    assert_eq!(v["events"], json!([]));
    assert_eq!(v["research"], Value::Null);
    assert_eq!(v["vote"], Value::Null);
    assert_eq!(
        v["today"],
        json!({"graduated": 0, "found": 0, "checked": 0, "passed": 0, "failed": 0, "reasons": []})
    );
    assert_eq!(v["system1"]["last"], Value::Null);
    assert_eq!(v["system1"]["watching"], json!([]));

    // The route: on, served and not stored; the same answer for 5 s.
    let app = router_with(w.svc.clone(), Some(w.c.clone()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let r = reqwest::get(format!("{url}/api/community/mind"))
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["cache-control"], "no-store");
    let first: Value = r.json().await.unwrap();
    assert_eq!(first["format"], "mb-mind/1");
    seed(&w).await;
    let again: Value = reqwest::get(format!("{url}/api/community/mind"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(again, first, "cached");

    // Off: 404.
    let off = router_with(w.svc.clone(), None);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, off).await.unwrap() });
    let r = reqwest::get(format!("{url}/api/community/mind"))
        .await
        .unwrap();
    assert_eq!(r.status(), 404);
}

#[tokio::test]
async fn a_coins_card_todays_lists_and_their_routes() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let (usqr, new, ours) = seed(&w).await;
    sqlx::query(
        "UPDATE pools SET reserve_usd = 18374.4168, tx_h1 = 812, tx_h24 = 9001 WHERE address = $1",
    )
    .bind(&usqr)
    .execute(&w.svc.store.pg)
    .await
    .unwrap();

    // USQR: its shell and why, its last check rule by rule, the research
    // about it, System 1's paper decisions shown so far (not the refusal 10
    // minutes ago: too recent).
    let card = mind::coin_card(&w.svc, &w.c, &usqr, now())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(card["format"], "mb-mind-coin/1");
    assert_eq!(
        (
            card["symbol"].as_str(),
            card["tier"].as_str(),
            card["reason"].as_str()
        ),
        (Some("USQR"), Some("hot"), Some("busy"))
    );
    assert_eq!(
        (card["reserve_usd"].clone(), card["tx_h1"].clone()),
        (json!(18374.4168), json!(812))
    );
    assert_eq!(card["check"]["pass"], false);
    assert_eq!(card["check"]["at"], min(8).timestamp_millis());
    let rules = card["check"]["rules"].as_array().unwrap();
    assert_eq!(rules.len(), 2);
    assert_eq!(rules[1]["pass"], false);
    assert_eq!(rules[1]["why"], "the top 10 holders hold over 50%");
    assert_eq!(rules[0]["why"], Value::Null);
    assert_eq!(
        card["research"],
        json!([{"round": 1, "title": "Why is USQR so busy?", "state": "running"}])
    );
    let s1: Vec<&str> = card["system1"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        s1,
        vec![
            "would have stepped in on $USQR (paper).",
            "would have stepped in on $USQR (paper)."
        ]
    );
    // NEW: never checked; no research.
    let card = mind::coin_card(&w.svc, &w.c, &new, now())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(card["check"], Value::Null);
    assert_eq!(card["found_at"], min(10).timestamp_millis());
    // Ours and an unknown pool: none.
    assert!(
        mind::coin_card(&w.svc, &w.c, &ours, now())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        mind::coin_card(&w.svc, &w.c, &key(99), now())
            .await
            .unwrap()
            .is_none()
    );

    // Today's lists: ours left out.
    let t = mind::build_today(&w.svc, &w.c, now()).await.unwrap();
    assert_eq!(t["format"], "mb-mind-today/1");
    assert_eq!(
        t["found"],
        json!([{"pool": new, "symbol": "NEW", "at": min(10).timestamp_millis()}])
    );
    assert_eq!(
        t["checks"],
        json!([{"pool": usqr, "symbol": "USQR", "at": min(8).timestamp_millis(), "pass": false,
                "why": "the top 10 holders hold over 50%"}])
    );
    assert_eq!(t["reasons"][0]["n"], 1);

    // The routes: a card and the lists, not stored; 404 for ours, an
    // unknown pool and anything that isn't an address.
    let app = router_with(w.svc.clone(), Some(w.c.clone()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let r = reqwest::get(format!("{url}/api/community/mind/coins/{usqr}"))
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["cache-control"], "no-store");
    let card: Value = r.json().await.unwrap();
    assert_eq!(card["pool"], usqr.as_str());
    for bad in [
        ours.clone(),
        key(99),
        "not-an-address".into(),
        "x".repeat(60),
    ] {
        let r = reqwest::get(format!("{url}/api/community/mind/coins/{bad}"))
            .await
            .unwrap();
        assert_eq!(r.status(), 404, "{bad}");
    }
    let r = reqwest::get(format!("{url}/api/community/mind/today"))
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["cache-control"], "no-store");
    let lists: Value = r.json().await.unwrap();
    assert_eq!(lists["checks"].as_array().unwrap().len(), 1);
}
