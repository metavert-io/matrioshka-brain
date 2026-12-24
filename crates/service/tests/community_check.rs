//! "Check a coin" (`community::check`) against a scripted Solana reader with
//! real mainnet accounts (tests/fixtures/community/check-*.json): a graduate
//! with a deep pool passes, a thin concentrated one is ruled out, a coin on
//! its bonding curve says so, wrong addresses and the edition's own coin are
//! refused in plain words, the limits hold, a repeat is free, and the route
//! answers in JSON or streams its steps. Needs MB_TEST_DATABASE_URL (each
//! test makes and drops its own database).

use std::sync::{Arc, RwLock};
use std::time::Duration;

use base64::Engine;
use chrono::{Duration as Span, TimeZone, Utc};
use mb_fakes::FakeAnthropic;
use mb_fakes::anthropic::Reply;
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::chat::ChatConfig;
use mb_service::community::check::{self, CheckError};
use mb_service::community::http::router_with;
use mb_service::community::live::{self, Reader, Script, Source};
use mb_service::community::{Community, Config, Network, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community as store;
use mb_store::mind as m;
use mb_types::Pubkey;
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-check-tests-0123456789wxyz";
const KEY: &str = "test-anthropic-key";
const GRAD_MINT: &str = "9HXPoE3Mdi7NDSoHdC5X7jRLfE3ebzJStbVcunjhqfXk";
const GRAD_POOL: &str = "HRFzZQBdpQEyLSZKKFRTUPeFRWuyU21GvzbUAZMBTPkW";
const CURVE_MINT: &str = "8MeA29diN798jN8iL6V34kV4wCkB7hacAm2cLfxFpump";
const CURVE: &str = "C9nthsqKZiyN6tgRtkRBKrBth4iT8RmbneUvivv9v7JS";
const T22: &str = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb";

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pck_{n:x}");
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
    script: Arc<Script>,
    ai: FakeAnthropic,
    url: String,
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
    m::set_setting(&st.pg, "chat.daily_usd", &json!(1000.0), "owner")
        .await
        .unwrap();
    let mint = Pubkey::new([200; 32]).to_string();
    let treasury = Pubkey::new([201; 32]).to_string();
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
    c.set_now(Some(Utc.with_ymd_and_hms(2026, 12, 19, 1, 0, 0).unwrap()));
    let script = Arc::new(Script::default());
    c.check.set_reader(Reader::new(
        Source::Script(script.clone()),
        svc.store.pg.clone(),
        10_000,
    ));
    let app = router_with(svc.clone(), Some(c.clone()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Some(World {
        svc,
        c,
        script,
        ai,
        url,
        _db: db,
        _dir: dir,
    })
}

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/tests/fixtures/community/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str::<Value>(&std::fs::read_to_string(path).unwrap()).unwrap()["result"]
        .clone()
}

fn b64(d: &[u8]) -> Value {
    json!([
        base64::engine::general_purpose::STANDARD.encode(d),
        "base64"
    ])
}

fn token_account(amount: u64) -> Value {
    let mut d = vec![0u8; 165];
    d[64..72].copy_from_slice(&amount.to_le_bytes());
    json!({"data": b64(&d), "owner": T22, "lamports": 2039280, "executable": false})
}

/// The graduate's mint and pool (real), with its vaults holding `sol`
/// lamports of SOL (real ones when `None`) and its holders.
fn script_graduate(w: &World, sol: Option<u64>, holders: &[u64]) {
    let s = &w.script;
    s.answer(
        "getAccountInfo",
        GRAD_MINT,
        fixture("check-graduate-mint.json"),
    );
    let pool = fixture("check-graduate-pool.json")["value"].clone();
    let [lp, base, quote] = fixture("check-graduate-accounts.json")["value"]
        .as_array()
        .unwrap()
        .clone()
        .try_into()
        .unwrap();
    let quote = sol.map_or(quote, token_account);
    s.answer(
        "getMultipleAccounts",
        "",
        json!({"context": {"slot": 1}, "value": [pool, lp, base, quote, null]}),
    );
    let vault = live::ata(GRAD_POOL, T22, GRAD_MINT).unwrap();
    let mut list = vec![json!({"address": vault, "amount": "664354905504330"})];
    for (i, a) in holders.iter().enumerate() {
        list.push(json!({"address": format!("Holder{i}"), "amount": a.to_string()}));
    }
    s.answer(
        "getTokenLargestAccounts",
        GRAD_MINT,
        json!({"context": {"slot": 1}, "value": list}),
    );
    let t = w.c.now().timestamp();
    let sigs: Vec<Value> = (0..1000)
        .map(|i| json!({"signature": format!("s{i}"), "err": null, "blockTime": t - 5 * i}))
        .collect();
    s.answer("getSignaturesForAddress", GRAD_POOL, Value::Array(sigs));
}

async fn sol_price(w: &World, usd: f64) {
    let at = w.c.now() - Span::minutes(1);
    sqlx::query(
        "INSERT INTO external_quotes (venue, mint_in, mint_out, amount_in, amount_out, min_out, slippage_bps,
            route_label, valid_for_us, event_time, available_at)
         VALUES ('jupiter', 'So11111111111111111111111111111111111111112', 'EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v',
                 1000000000, $1, $1, 50, 'test', 60000000, $2, $2)",
    )
    .bind((usd * 1e6) as i64)
    .bind(at)
    .execute(&w.svc.store.pg)
    .await
    .unwrap();
}

fn status_of<'a>(r: &'a Value, rule: &str) -> &'a str {
    r["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["rule"] == rule)
        .and_then(|x| x["status"].as_str())
        .unwrap_or("absent")
}

fn calls(w: &World) -> usize {
    [
        "getAccountInfo",
        "getMultipleAccounts",
        "getTokenLargestAccounts",
        "getSignaturesForAddress",
    ]
    .iter()
    .map(|m| w.script.calls(m).len())
    .sum()
}

#[tokio::test]
async fn a_graduate_with_a_deep_pool_passes_and_a_repeat_is_free() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    sol_price(&w, 130.0).await;
    // 200 SOL in the pool; the 10 largest other wallets hold 20% of 2B.
    script_graduate(&w, Some(200_000_000_000), &[40_000_000_000_000; 10]);
    w.ai.push(Reply::text(
        r#"{"take": "None of the brain's checks failed. Its pool holds 200 SOL, and the 10 largest wallets hold 20%."}"#,
    ));
    let r = check::check(&w.svc, &w.c, "1.2.3.4", GRAD_MINT, None)
        .await
        .unwrap();
    assert_eq!(r["format"], check::FORMAT);
    assert_eq!(r["kind"], "pool");
    assert_eq!(r["verdict"]["state"], "passes", "{:#}", r["rules"]);
    // Never "passes" (TM-53): what ran, and that it isn't a rating.
    assert_eq!(
        r["verdict"]["words"],
        "No failed check among 7 automated checks (not a safety rating)"
    );
    assert_eq!(
        check::take_figures(&r)["brain's checks"],
        "no failed check among 7 automated checks (not a safety rating)"
    );
    assert_eq!(r["coin"]["symbol"], "DUCKCLUB");
    assert_eq!(r["coin"]["token_program"], "token-2022");
    assert_eq!(r["pool"]["address"], GRAD_POOL);
    assert_eq!(r["pool"]["sol"], 200.0);
    assert_eq!(r["pool"]["reserve_usd"], 52000.0);
    assert_eq!(r["pool"]["lp_outstanding"], "0");
    assert_eq!(r["holders"]["top10_pct"], 20.0, "the pool's vault left out");
    assert_eq!(r["trades"]["count"], 1000);
    assert_eq!(r["trades"]["more"], true);
    assert_eq!(r["trades"]["last_hour"], 720);
    assert_eq!(r["age"]["at_least"], true);
    for rule in [
        "authorities",
        "holders",
        "liquidity",
        "age",
        "lp_burned",
        "canonical",
        "sellable",
    ] {
        assert_eq!(status_of(&r, rule), "pass", "{rule}");
    }
    for rule in ["honeypot", "gt_score", "lp_locked"] {
        assert_eq!(status_of(&r, rule), "unchecked", "{rule}: a CoinGecko fact");
    }
    assert_eq!(
        r["take"]["text"],
        "None of the brain's checks failed. Its pool holds 200 SOL, and the 10 largest wallets hold 20%."
    );
    assert_eq!(r["sol_usd"]["source"], "jupiter");
    assert_eq!(r["credits"], 4, "mint, holders, accounts, trades");
    assert_eq!(
        r["links"]["pumpfun"],
        format!("https://pump.fun/coin/{GRAD_MINT}")
    );
    let (n, took) = store::checks_since(&w.svc.store.pg, w.c.now() - Span::hours(1))
        .await
        .unwrap();
    assert_eq!((n, took), (1, 1));
    let ev: Value = sqlx::query_scalar("SELECT evidence FROM community_checks")
        .fetch_one(&w.svc.store.pg)
        .await
        .unwrap();
    assert_eq!(
        ev.as_array().unwrap().len(),
        4,
        "every answer kept as evidence"
    );

    // A repeat within minutes: the same answer, no reads, not counted again.
    let before = calls(&w);
    let again = check::check(&w.svc, &w.c, "5.6.7.8", GRAD_MINT, None)
        .await
        .unwrap();
    assert_eq!(again["cached"], true);
    assert_eq!(again["verdict"], r["verdict"]);
    assert_eq!(calls(&w), before);
    let (n, _) = store::checks_since(&w.svc.store.pg, w.c.now() - Span::hours(1))
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn a_thin_concentrated_graduate_is_ruled_out() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    sol_price(&w, 130.0).await;
    // The real pool: 0.0106 SOL. One wallet holds 60% of the supply.
    script_graduate(&w, None, &[1_200_000_000_000_000, 5_000_000_000_000]);
    w.ai.push(Reply::text(
        r#"{"take": "Not much is left: the pool holds 12 SOL."}"#,
    ));
    let r = check::check(&w.svc, &w.c, "1.2.3.4", GRAD_MINT, None)
        .await
        .unwrap();
    assert_eq!(r["verdict"]["state"], "ruled_out");
    assert_eq!(r["pool"]["sol"].as_f64().unwrap(), 0.010649393);
    assert_eq!(status_of(&r, "holders"), "fail");
    assert_eq!(status_of(&r, "liquidity"), "fail");
    assert_eq!(status_of(&r, "authorities"), "pass");
    let words = r["verdict"]["words"].as_str().unwrap();
    assert!(words.starts_with("Ruled out: "), "{words}");
    assert_eq!(r["verdict"]["failed"], 2);
    assert!(
        r["take"]["text"].is_null(),
        "a take with a number not in its figures is held back"
    );
    assert!(
        r["take"]["note"]
            .as_str()
            .unwrap()
            .contains("held its take back")
    );
}

#[tokio::test]
async fn a_coin_on_its_curve_says_so() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let s = &w.script;
    s.answer(
        "getAccountInfo",
        CURVE_MINT,
        fixture("check-curve-mint.json"),
    );
    let curve = fixture("check-curve-curve.json")["value"].clone();
    s.answer(
        "getMultipleAccounts",
        "",
        json!({"context": {"slot": 1}, "value": [null, null, null, null, curve]}),
    );
    let curve_tokens = live::ata(CURVE, T22, CURVE_MINT).unwrap();
    s.answer(
        "getTokenLargestAccounts",
        CURVE_MINT,
        json!({"context": {"slot": 1}, "value": [
            {"address": curve_tokens, "amount": "610933197377842"},
            {"address": "Dev", "amount": "30000000000000"},
            {"address": "Other", "amount": "10000000000000"},
        ]}),
    );
    let t = w.c.now().timestamp();
    let sigs: Vec<Value> = (0..40)
        .map(|i| json!({"signature": format!("c{i}"), "err": null, "blockTime": t - 60 * i}))
        .collect();
    s.answer("getSignaturesForAddress", CURVE, Value::Array(sigs));
    w.ai.push(Reply::text(
        r#"{"take": "It is still on pump.fun's bonding curve, 23% of the way to graduating, with 6.1 SOL in the bonding curve."}"#,
    ));
    let r = check::check(&w.svc, &w.c, "1.2.3.4", CURVE_MINT, None)
        .await
        .unwrap();
    assert_eq!(r["kind"], "curve");
    assert_eq!(r["verdict"]["state"], "curve");
    assert_eq!(
        r["verdict"]["words"],
        "Still on pump.fun's bonding curve, 23% of the way to graduating"
    );
    assert_eq!(r["curve"]["address"], CURVE);
    assert_eq!(r["curve"]["progress_pct"], 23.0);
    assert!((r["curve"]["sol"].as_f64().unwrap() - 6.134711931).abs() < 1e-9);
    assert_eq!(r["coin"]["symbol"], "MEOW");
    assert!(r["pool"].is_null());
    assert_eq!(
        r["holders"]["top10_pct"], 4.0,
        "the curve's own tokens left out"
    );
    for rule in ["liquidity", "lp_burned", "canonical"] {
        assert_eq!(status_of(&r, rule), "unchecked", "{rule}: no pool yet");
    }
    assert_eq!(status_of(&r, "holders"), "pass");
    assert_eq!(status_of(&r, "age"), "pass", "40 minutes of trades");
    assert_eq!(r["trades"]["more"], false);
    assert_eq!(r["age"]["at_least"], false);
    assert!(r["take"]["text"].as_str().unwrap().contains("23%"));
}

#[tokio::test]
async fn a_busy_coin_isnt_failed_on_an_age_it_only_has_a_floor_for() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let s = &w.script;
    s.answer(
        "getAccountInfo",
        CURVE_MINT,
        fixture("check-curve-mint.json"),
    );
    let curve = fixture("check-curve-curve.json")["value"].clone();
    s.answer(
        "getMultipleAccounts",
        "",
        json!({"context": {"slot": 1}, "value": [null, null, null, null, curve]}),
    );
    s.answer(
        "getTokenLargestAccounts",
        CURVE_MINT,
        json!({"context": {"slot": 1}, "value": [{"address": "Dev", "amount": "30000000000000"}]}),
    );
    // A full page of transactions, all from the last five minutes.
    let t = w.c.now().timestamp();
    let sigs: Vec<Value> = (0..1000)
        .map(
            |i| json!({"signature": format!("b{i}"), "err": null, "blockTime": t - i * 300 / 1000}),
        )
        .collect();
    s.answer("getSignaturesForAddress", CURVE, Value::Array(sigs));
    w.ai.push(Reply::text(
        r#"{"take": "It is busy: at least 1,000 trades in the last hour."}"#,
    ));
    let r = check::check(&w.svc, &w.c, "1.2.3.4", CURVE_MINT, None)
        .await
        .unwrap();
    assert_eq!(r["age"]["at_least"], true);
    assert_eq!(status_of(&r, "age"), "unchecked");
    let age = r["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["rule"] == "age")
        .unwrap();
    assert!(
        age["why"]
            .as_str()
            .unwrap()
            .contains("latest 1,000 transactions all came in the last"),
        "{age}"
    );
    assert_eq!(
        check::take_figures(&r)["trades in the last hour"],
        "at least 1,000"
    );
    assert_eq!(
        r["take"]["text"],
        "It is busy: at least 1,000 trades in the last hour."
    );
}

#[tokio::test]
async fn wrong_addresses_and_its_own_coin_are_refused_plainly() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let nowhere = Pubkey::new([7; 32]).to_string();
    let wallet = Pubkey::new([8; 32]).to_string();
    w.script.answer(
        "getAccountInfo",
        &nowhere,
        json!({"context": {"slot": 1}, "value": null}),
    );
    w.script.answer(
        "getAccountInfo",
        &wallet,
        json!({"context": {"slot": 1}, "value": {"data": ["", "base64"], "owner": "11111111111111111111111111111111",
               "lamports": 1000000, "executable": false}}),
    );
    let err = |r: Result<Value, CheckError>| r.unwrap_err().code();
    assert_eq!(
        err(check::check(&w.svc, &w.c, "ip", "not an address", None).await),
        "bad_mint"
    );
    assert_eq!(
        err(check::check(&w.svc, &w.c, "ip", &nowhere, None).await),
        "not_found"
    );
    assert_eq!(
        err(check::check(&w.svc, &w.c, "ip", &wallet, None).await),
        "not_token"
    );
    let own = w.c.cfg.mint.clone();
    let before = calls(&w);
    let e = check::check(&w.svc, &w.c, "ip", &own, None)
        .await
        .unwrap_err();
    assert_eq!(e.code(), "own_coin");
    assert!(e.words().contains("doesn't judge its own coin"));
    assert_eq!(calls(&w), before, "its own coin isn't read");
}

#[tokio::test]
async fn a_pool_address_stands_for_its_coin() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    sol_price(&w, 130.0).await;
    script_graduate(&w, Some(200_000_000_000), &[40_000_000_000_000; 10]);
    // Read from the chain: the pool's account names its coin.
    w.script.answer(
        "getAccountInfo",
        GRAD_POOL,
        fixture("check-graduate-pool.json"),
    );
    w.ai.push(Reply::text(
        r#"{"take": "None of the brain's checks failed."}"#,
    ));
    let r = check::check(&w.svc, &w.c, "1.2.3.4", GRAD_POOL, None)
        .await
        .unwrap();
    assert_eq!(r["mint"], GRAD_MINT);
    assert_eq!(r["asked"], GRAD_POOL);
    assert_eq!(r["verdict"]["state"], "passes");
    // A pool the brain knows needs no read, and a repeat comes from the cache.
    let pg = &w.svc.store.pg;
    sqlx::query("INSERT INTO tokens (mint, symbol, decimals) VALUES ($1, 'DUCKCLUB', 6) ON CONFLICT DO NOTHING")
        .bind(GRAD_MINT)
        .execute(pg)
        .await
        .unwrap();
    sqlx::query("INSERT INTO tokens (mint, symbol, decimals) VALUES ('So11111111111111111111111111111111111111112', 'SOL', 9) ON CONFLICT DO NOTHING")
        .execute(pg)
        .await
        .unwrap();
    sqlx::query("INSERT INTO pools (address, dex, name, base_mint, quote_mint) VALUES ($1, 'pumpswap', 'DUCKCLUB / SOL', $2, 'So11111111111111111111111111111111111111112')")
        .bind(GRAD_POOL)
        .bind(GRAD_MINT)
        .execute(pg)
        .await
        .unwrap();
    let before = w.script.calls("getAccountInfo").len();
    let again = check::check(&w.svc, &w.c, "1.2.3.4", GRAD_POOL, None)
        .await
        .unwrap();
    assert_eq!(again["cached"], true);
    assert_eq!(again["asked"], GRAD_POOL);
    assert_eq!(w.script.calls("getAccountInfo").len(), before);
}

#[tokio::test]
async fn a_visitor_and_the_day_are_limited() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    // Five fresh checks a visitor (unknown addresses count, are not kept).
    let mint = |i: u8| Pubkey::new([10 + i; 32]).to_string();
    for i in 0..6 {
        w.script.answer(
            "getAccountInfo",
            &mint(i),
            json!({"context": {"slot": 1}, "value": null}),
        );
    }
    for i in 0..5 {
        let e = check::check(&w.svc, &w.c, "9.9.9.9", &mint(i), None)
            .await
            .unwrap_err();
        assert_eq!(e.code(), "not_found");
    }
    let e = check::check(&w.svc, &w.c, "9.9.9.9", &mint(5), None)
        .await
        .unwrap_err();
    assert_eq!(e.code(), "visitor_limit");
    let resets = e.body()["resets_at"].as_i64().unwrap();
    let wait = resets - w.c.now().timestamp_millis();
    assert!(wait > 9 * 60_000 && wait <= 10 * 60_000, "{wait}");
    let e = check::check(&w.svc, &w.c, "8.8.8.8", &mint(5), None)
        .await
        .unwrap_err();
    assert_eq!(e.code(), "not_found", "another visitor isn't limited");

    // The day's cap counts every fresh check started, found or not: six so
    // far (the one the visitor limit refused never started).
    w.c.check.set_per_day(8);
    sol_price(&w, 130.0).await;
    script_graduate(&w, Some(200_000_000_000), &[40_000_000_000_000; 10]);
    w.ai.push(Reply::text(
        r#"{"take": "None of the brain's checks failed."}"#,
    ));
    check::check(&w.svc, &w.c, "7.7.7.7", GRAD_MINT, None)
        .await
        .unwrap();
    let e = check::check(&w.svc, &w.c, "7.7.7.7", &mint(4), None)
        .await
        .unwrap_err();
    assert_eq!(e.code(), "not_found", "the eighth");
    let before = calls(&w);
    let e = check::check(&w.svc, &w.c, "7.7.7.7", &mint(5), None)
        .await
        .unwrap_err();
    assert_eq!(e.code(), "daily_cap");
    assert_eq!(calls(&w), before, "nothing read past the cap");
    // A repeat of a fresh check is still served.
    assert_eq!(
        check::check(&w.svc, &w.c, "7.7.7.7", GRAD_MINT, None)
            .await
            .unwrap()["cached"],
        true
    );
    w.c.check.set_per_day(0);
    assert_eq!(
        check::check(&w.svc, &w.c, "7.7.7.7", &mint(4), None)
            .await
            .unwrap_err()
            .code(),
        "off"
    );
}

/// Checks started at the same time can't pass the day's cap together, and
/// lookups that find nothing count (each one read Solana): of ten at once
/// with three left, three read the chain and seven are refused (review S7).
#[tokio::test]
async fn checks_at_once_and_failed_ones_count_against_the_day() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let mint = |i: u8| Pubkey::new([40 + i; 32]).to_string();
    for i in 0..10 {
        w.script.answer(
            "getAccountInfo",
            &mint(i),
            json!({"context": {"slot": 1}, "value": null}),
        );
    }
    w.c.check.set_per_day(3);
    let w = std::sync::Arc::new(w);
    let runs: Vec<_> = (0..10u8)
        .map(|i| {
            let w = w.clone();
            tokio::spawn(async move {
                check::check(&w.svc, &w.c, &format!("10.0.0.{i}"), &mint(i), None)
                    .await
                    .unwrap_err()
                    .code()
            })
        })
        .collect();
    let mut codes = vec![];
    for r in runs {
        codes.push(r.await.unwrap());
    }
    codes.sort();
    assert_eq!(
        codes,
        [vec!["daily_cap"; 7], vec!["not_found"; 3]].concat(),
        "{codes:?}"
    );
    assert_eq!(w.script.calls("getAccountInfo").len(), 3);
    assert_eq!(
        mb_store::community::check_attempts(&w.svc.store.pg, w.c.now().date_naive())
            .await
            .unwrap(),
        3
    );
}

/// A pool's address the brain doesn't know costs one of the day's checks,
/// not two: reading it to find its coin and checking the coin are one
/// check, even when it takes the day's last place (review F14 of the
/// re-review).
#[tokio::test]
async fn an_unknown_pool_costs_one_check() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    sol_price(&w, 130.0).await;
    script_graduate(&w, Some(200_000_000_000), &[40_000_000_000_000; 10]);
    w.script.answer(
        "getAccountInfo",
        GRAD_POOL,
        fixture("check-graduate-pool.json"),
    );
    w.ai.push(Reply::text(
        r#"{"take": "None of the brain's checks failed."}"#,
    ));
    w.c.check.set_per_day(1);
    let r = check::check(&w.svc, &w.c, "1.2.3.4", GRAD_POOL, None)
        .await
        .unwrap();
    assert_eq!(r["mint"], GRAD_MINT);
    assert_eq!(r["asked"], GRAD_POOL);
    assert_eq!(
        mb_store::community::check_attempts(&w.svc.store.pg, w.c.now().date_naive())
            .await
            .unwrap(),
        1
    );
}

/// The day the attempts began to be counted, checks already stored that
/// UTC day count toward its cap (review F10 of the re-review).
#[tokio::test]
async fn checks_made_earlier_in_the_day_count_toward_its_cap() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let pg = &w.svc.store.pg;
    let now = w.c.now();
    let today = now.date_naive();
    // Three checks stored earlier today, one yesterday; no count yet.
    for (mint, at) in [
        ("A", now - Span::minutes(30)),
        ("B", now - Span::minutes(20)),
        ("C", now - Span::minutes(10)),
        ("D", now - Span::days(1)),
    ] {
        sqlx::query("INSERT INTO community_checks (mint, at, result) VALUES ($1, $2, '{}')")
            .bind(mint)
            .bind(at)
            .execute(pg)
            .await
            .unwrap();
    }
    assert_eq!(
        mb_store::community::check_attempts(pg, today)
            .await
            .unwrap(),
        3
    );
    let mint = Pubkey::new([90; 32]).to_string();
    w.script.answer(
        "getAccountInfo",
        &mint,
        json!({"context": {"slot": 1}, "value": null}),
    );
    w.c.check.set_per_day(4);
    let e = check::check(&w.svc, &w.c, "5.5.5.5", &mint, None)
        .await
        .unwrap_err();
    assert_eq!(e.code(), "not_found", "the fourth");
    assert_eq!(
        mb_store::community::check_attempts(pg, today)
            .await
            .unwrap(),
        4
    );
    let other = Pubkey::new([91; 32]).to_string();
    let e = check::check(&w.svc, &w.c, "5.5.5.5", &other, None)
        .await
        .unwrap_err();
    assert_eq!(e.code(), "daily_cap", "the cap counts the earlier three");
    // At the cap without a count yet: refused, nothing taken.
    sqlx::query("DELETE FROM community_check_days")
        .execute(pg)
        .await
        .unwrap();
    w.c.check.set_per_day(3);
    assert!(
        !mb_store::community::take_check_attempt(pg, today, 3)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn the_route_answers_in_json_or_streams_its_steps() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    sol_price(&w, 130.0).await;
    script_graduate(&w, Some(200_000_000_000), &[40_000_000_000_000; 10]);
    w.ai.push(Reply::text(
        r#"{"take": "None of the brain's checks failed."}"#,
    ));
    let http = reqwest::Client::new();
    let r = http
        .get(format!("{}/api/community/check/{GRAD_MINT}", w.url))
        .header("accept", "text/event-stream")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert!(
        r.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let body = r.text().await.unwrap();
    let events: Vec<&str> = body
        .lines()
        .filter_map(|l| l.strip_prefix("event: "))
        .collect();
    assert_eq!(
        events,
        ["step", "step", "step", "step", "step", "result"],
        "{body}"
    );
    let steps: Vec<String> = body
        .lines()
        .filter_map(|l| l.strip_prefix("data: "))
        .filter_map(|d| serde_json::from_str::<Value>(d).ok())
        .filter_map(|v| v["step"].as_str().map(String::from))
        .collect();
    assert_eq!(steps, ["coin", "holders", "pool", "rules", "take"]);

    // JSON: the same check from the cache; a wrong address in plain words.
    let r = http
        .get(format!("{}/api/community/check/{GRAD_MINT}", w.url))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["cache-control"], "no-store");
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["cached"], true);
    assert_eq!(v["verdict"]["state"], "passes");
    let r = http
        .get(format!("{}/api/community/check/nope", w.url))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"], "bad_mint");
    // A refusal streamed: one error event, with its status.
    let own = w.c.cfg.mint.clone();
    let body = http
        .get(format!("{}/api/community/check/{own}", w.url))
        .header("accept", "text/event-stream")
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(body.contains("event: error"), "{body}");
    assert!(body.contains("own_coin"), "{body}");
}

/// Two real checks against mainnet (a graduate and a coin on its curve,
/// about ten Helius credits), by hand:
/// `HELIUS_API_KEY=… MB_TEST_DATABASE_URL=… cargo test -p mb-service --test
/// community_check -- --ignored --nocapture`. Prints what each found and the
/// credits it used, never the key.
#[tokio::test]
#[ignore]
async fn real_checks_against_mainnet() {
    let Ok(key) = std::env::var("HELIUS_API_KEY") else {
        eprintln!("skipped: HELIUS_API_KEY not set");
        return;
    };
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    w.c.set_now(None);
    let rpc = mb_perceive::solana::rpc::Rpc::new(format!(
        "https://mainnet.helius-rpc.com/?api-key={key}"
    ));
    let reader = Reader::new(Source::Rpc(rpc), w.svc.store.pg.clone(), 1000);
    for mint in [GRAD_MINT, CURVE_MINT] {
        let r = check::fresh(&w.svc, &w.c, &reader, mint, Utc::now(), None)
            .await
            .unwrap();
        println!(
            "REAL {mint}: kind {} | {} | credits {} | pool SOL {} | curve {}% | top 10 {}% | trades last hour {} | rules {}",
            r["kind"],
            r["verdict"]["words"],
            r["credits"],
            r["pool"]["sol"],
            r["curve"]["progress_pct"],
            r["holders"]["top10_pct"],
            r["trades"]["last_hour"],
            r["rules"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| format!(
                    "{}={}",
                    x["rule"].as_str().unwrap(),
                    x["status"].as_str().unwrap()
                ))
                .collect::<Vec<_>>()
                .join(",")
        );
    }
}

/// Reads visitors start stop at half the day's chain credits, so the
/// graduation watch, its looks and moves keep the rest (threat model
/// TM-48); background extras stop at 70%.
#[tokio::test]
async fn visitors_reads_stop_at_their_share_of_the_chain_credits() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let pg = &w.svc.store.pg;
    let today = w.c.now().date_naive();
    let visitors = w.c.check.reader().unwrap();
    let extras = w.c.check.extras().unwrap();
    assert_eq!(visitors.cap, 10_000, "the day's credits are the same");
    assert_eq!(visitors.ceiling(), 5_000);
    assert_eq!(extras.ceiling(), 7_000);
    // Half the day spent (by anyone): a fresh check waits for tomorrow.
    store::chain_spend(pg, today, 5_000, 10_000).await.unwrap();
    let mint = Pubkey::new([92; 32]).to_string();
    w.script.answer(
        "getAccountInfo",
        &mint,
        json!({"context": {"slot": 1}, "value": null}),
    );
    let e = check::check(&w.svc, &w.c, "6.6.6.6", &mint, None)
        .await
        .unwrap_err();
    assert_eq!(e.code(), "chain_allowance");
    assert_eq!(w.script.calls("getAccountInfo").len(), 0, "nothing read");
    // Extras still read until 70%, the chain watch until the cap.
    let at = w.c.now();
    assert!(
        extras
            .call("getAccountInfo", json!([mint]), at)
            .await
            .is_ok()
    );
    store::chain_spend(pg, today, 1_999, 10_000).await.unwrap();
    assert!(matches!(
        extras.call("getAccountInfo", json!([mint]), at).await,
        Err(live::ReadError::Paused)
    ));
    let watch = Reader::new(Source::Script(w.script.clone()), pg.clone(), 10_000);
    assert!(
        watch
            .call("getAccountInfo", json!([mint]), at)
            .await
            .is_ok()
    );
}

/// Coin checks' takes are counted on their own (at most 100 a day by
/// default) and stop at half the chat's daily budget, so anonymous checks
/// never use up the Brain Cam's takes or the research run's money (threat
/// model TM-15).
#[tokio::test]
async fn checks_takes_have_their_own_count_and_half_the_budget() {
    let Some(w) = world().await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let pg = &w.svc.store.pg;
    let now = w.c.now();
    sol_price(&w, 130.0).await;
    // 100 checks' takes earlier today; none from the Brain Cam.
    for i in 0..100 {
        sqlx::query(
            "INSERT INTO community_checks (mint, at, result, took) VALUES ($1, $2, '{}', true)",
        )
        .bind(format!("old{i}"))
        .bind(now - Span::minutes(30))
        .execute(pg)
        .await
        .unwrap();
    }
    script_graduate(&w, Some(200_000_000_000), &[40_000_000_000_000; 10]);
    w.ai.push(Reply::text(r#"{"take": "The brain's checks passed."}"#));
    let r = check::check(&w.svc, &w.c, "7.7.7.7", GRAD_MINT, None)
        .await
        .unwrap();
    assert!(r["take"]["text"].is_null(), "{}", r["take"]);
    assert_eq!(
        r["take"]["note"],
        "The brain has written all of today's takes."
    );
    assert_eq!(w.ai.calls(), 0, "no model call");

    // Fewer takes, but half the chat's day spent: no take either.
    sqlx::query("DELETE FROM community_checks")
        .execute(pg)
        .await
        .unwrap();
    m::set_setting(pg, "chat.daily_usd", &json!(1.0), "owner")
        .await
        .unwrap();
    let conv: i64 = sqlx::query_scalar(
        "INSERT INTO chat_conversations (title, scope, model) VALUES ('t', 'read', 'm') RETURNING id",
    )
    .fetch_one(pg)
    .await
    .unwrap();
    sqlx::query("INSERT INTO chat_calls (conversation_id, model, cost_usd) VALUES ($1, 'm', 0.5)")
        .bind(conv)
        .execute(pg)
        .await
        .unwrap();
    let r = check::check(&w.svc, &w.c, "7.7.7.8", GRAD_MINT, None)
        .await
        .unwrap();
    assert!(r["take"]["text"].is_null(), "{}", r["take"]);
    assert_eq!(
        r["take"]["note"],
        "Today's budget for the brain's writing is used up."
    );
    assert_eq!(w.ai.calls(), 0, "no model call");
}
