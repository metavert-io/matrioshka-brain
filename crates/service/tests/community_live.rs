//! The Brain Cam's live chain watch (`community::live`, `graduations`,
//! `moves`) against scripted chain answers built from a real graduation
//! (mainnet, 18 Dec 2026): a graduation read and stored once, as a pool on
//! the outer shell and a candidate found by `graduation`; its first look 15
//! minutes later, its checks on chain facts (passed: moved in to the middle
//! shell); money moving in a watched pool; the feed and the coin's card in
//! plain words; the daily credit cap pausing it without losing its place.
//! Needs `MB_TEST_DATABASE_URL` (skipped without it).

use std::sync::{Arc, RwLock};
use std::time::Duration;

use base64::Engine;
use chrono::{DateTime, Duration as Span, Utc};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::live::{self, LiveConfig, ReadError, Reader, Script, Source};
use mb_service::community::{Community, Config, Network, graduations, mind, moves, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community as store;
use mb_types::Pubkey;
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-live-tests-0123456789abcdef";
const POOL: &str = "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu";
const MINT: &str = "8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD";
const SIG: &str = "4aYXvS6MHRsSwWCUqDWZ1111111111111111111111111111111111111111111111111111111";

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pcl_{n:x}");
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
    reader: Reader,
    _db: Db,
    _dir: tempfile::TempDir,
}

async fn world(cap: i64) -> Option<World> {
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
    let script = Arc::new(Script::default());
    let reader = Reader::new(Source::Script(script.clone()), svc.store.pg.clone(), cap);
    Some(World {
        svc,
        c,
        script,
        reader,
        _db: db,
        _dir: dir,
    })
}

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/tests/fixtures/community/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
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
    json!({"data": b64(&d), "owner": "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb", "lamports": 2039280, "executable": false})
}

fn mint_account(supply: u64) -> Value {
    let mut d = vec![0u8; 82];
    d[36..44].copy_from_slice(&supply.to_le_bytes());
    json!({"data": b64(&d), "owner": "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb", "lamports": 1461600, "executable": false})
}

/// The graduation (its block time `at`) and the coin's mint, scripted.
fn script_graduation(s: &Script, at: DateTime<Utc>) {
    s.answer(
        "getSignaturesForAddress",
        live::MIGRATION_ACCOUNT,
        json!([
            {"signature": SIG, "err": null, "blockTime": at.timestamp(), "slot": 483052001},
            {"signature": "failedSig1111111111111111111111111111111111111111111111111111111111111", "err": {"x": 1},
             "blockTime": at.timestamp() - 5, "slot": 483052000},
        ]),
    );
    let mut tx = fixture("graduation-tx.json")["result"].clone();
    tx["blockTime"] = json!(at.timestamp());
    s.answer("getTransaction", SIG, tx);
    s.answer(
        "getAccountInfo",
        MINT,
        fixture("graduation-mint.json")["result"].clone(),
    );
}

/// The first look's reads: SOL in the pool, holders, trades.
fn script_look(s: &Script, w: &World, sol_lamports: u64, top_other: u64) {
    let g_vault = live::ata(POOL, "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb", MINT).unwrap();
    let supply = 970_385_779_389_486u64;
    s.answer(
        "getMultipleAccounts",
        "",
        json!({"context": {"slot": 483060000}, "value": [
            token_account(206_000_000_000_000), token_account(sol_lamports), mint_account(supply), mint_account(0)]}),
    );
    s.answer(
        "getTokenLargestAccounts",
        MINT,
        json!({"context": {"slot": 1}, "value": [
            {"address": g_vault, "amount": "206000000000000"},
            {"address": "Holder1", "amount": top_other.to_string()},
            {"address": "Holder2", "amount": "20000000000000"},
        ]}),
    );
    let t = w.c.now().timestamp();
    let sigs: Vec<Value> = (0..412)
        .map(|i| json!({"signature": format!("s{i}"), "err": null, "blockTime": t - 60 - i}))
        .collect();
    s.answer("getSignaturesForAddress", POOL, Value::Array(sigs));
}

async fn sol_price(w: &World, usd: f64, at: DateTime<Utc>) {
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

fn texts(feed: &Value, kind: &str) -> Vec<String> {
    feed["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == kind)
        .map(|e| e["text"].as_str().unwrap().to_string())
        .collect()
}

fn event_of(feed: &Value, kind: &str) -> Value {
    feed["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == kind)
        .cloned()
        .unwrap_or_else(|| panic!("no {kind} event"))
}

#[tokio::test]
async fn a_graduation_is_read_looked_at_checked_and_shown() {
    let Some(w) = world(10_000).await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let pg = &w.svc.store.pg;
    let start = Utc::now();
    let grad_at = start - Span::seconds(20);
    w.c.set_now(Some(start));
    script_graduation(&w.script, grad_at);
    sol_price(&w, 130.0, start - Span::minutes(1)).await;
    let retries = graduations::Retries::default();

    // Read and stored once.
    assert_eq!(
        graduations::poll(&w.svc, &w.c, &w.reader, &retries)
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        graduations::poll(&w.svc, &w.c, &w.reader, &retries)
            .await
            .unwrap(),
        0
    );
    let polls = w.script.calls("getSignaturesForAddress");
    assert_eq!(
        polls[1][1]["until"], SIG,
        "the second poll starts from the first's newest"
    );
    assert_eq!(
        w.script.calls("getTransaction").len(),
        1,
        "the failed signature isn't read"
    );
    let g = store::graduation(pg, POOL).await.unwrap().expect("stored");
    assert_eq!(g.mint, MINT);
    assert_eq!(g.symbol.as_deref(), Some("TikTok US"));
    assert_eq!(g.quote_raw as u64, 85_108_295_252);
    assert_eq!(g.graduated_at.timestamp(), grad_at.timestamp());
    let (name, tier, base_vault, quote_vault, reserve): (
        Option<String>,
        String,
        Option<String>,
        Option<String>,
        Option<f64>,
    ) = sqlx::query_as(
        "SELECT name, tier, base_vault, quote_vault, reserve_usd FROM pools WHERE address = $1",
    )
    .bind(POOL)
    .fetch_one(pg)
    .await
    .unwrap();
    assert_eq!(name.as_deref(), Some("TikTok US / SOL"));
    assert_eq!(tier, "cold");
    assert_eq!(base_vault, Some(g.base_vault.clone()));
    assert_eq!(quote_vault, Some(g.quote_vault.clone()));
    assert!((reserve.unwrap() - 2.0 * 85.108295252 * 130.0).abs() < 1.0);
    let found_by: Vec<String> =
        sqlx::query_scalar("SELECT found_by FROM candidates WHERE pool = $1")
            .bind(POOL)
            .fetch_one(pg)
            .await
            .unwrap();
    assert_eq!(found_by, vec!["graduation"]);

    let feed = mind::build(&w.svc, &w.c, start).await.unwrap();
    assert_eq!(
        texts(&feed, "graduated"),
        vec![
            "$TikTok US graduated from pump.fun to PumpSwap with 85 SOL in its pool (the 1st it has seen today)."
        ]
    );
    assert!(
        texts(&feed, "found").is_empty(),
        "a graduation isn't also a found coin"
    );
    // The broadcast's graduation moment and countdown: its starting SOL, and
    // it waits for its first look, due 15 minutes after it graduated.
    let grad = event_of(&feed, "graduated");
    assert_eq!(grad["sol"], 85.11);
    let waiting = feed["chain"]["waiting"].as_array().unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0]["pool"], POOL);
    assert_eq!(waiting[0]["symbol"], "TikTok US");
    assert_eq!(
        waiting[0]["look_at"].as_i64().unwrap(),
        (g.graduated_at + Span::minutes(15)).timestamp_millis()
    );
    assert_eq!(
        feed["race"].as_array().unwrap().len(),
        0,
        "nothing looked at yet"
    );
    assert_eq!(feed["today"]["graduated"], 1);
    assert_eq!(feed["today"]["found"], 1);
    let hours = feed["hours"].as_array().unwrap();
    assert_eq!(
        hours
            .iter()
            .map(|h| h["graduated"].as_i64().unwrap())
            .sum::<i64>(),
        1
    );
    assert_eq!(
        feed["chain"]["budget"],
        LiveConfig::from_env().daily_credits
    );
    assert!(feed["chain"]["spent"].as_i64().unwrap() >= 3);

    // Not looked at before 15 minutes.
    let cfg = LiveConfig::from_env();
    graduations::looks_pass(&w.svc, &w.c, &w.reader, &cfg)
        .await
        .unwrap();
    assert!(store::looks_for(pg, POOL).await.unwrap().is_empty());

    // The first look, 16 minutes in: checks pass, the coin moves in.
    let later = grad_at + Span::minutes(16);
    w.c.set_now(Some(later));
    sol_price(&w, 130.0, later - Span::minutes(1)).await;
    script_look(&w.script, &w, 92_400_000_000, 60_000_000_000_000);
    graduations::looks_pass(&w.svc, &w.c, &w.reader, &cfg)
        .await
        .unwrap();
    let looks = store::looks_for(pg, POOL).await.unwrap();
    assert_eq!(looks.len(), 1);
    let f = &looks[0].2;
    assert_eq!(looks[0].0, "15m");
    assert_eq!(f["sol"], 92.4);
    assert_eq!(f["sol_start"], 85.11);
    assert_eq!(f["trades"], 412);
    assert_eq!(f["trades_h1"], 412);
    assert_eq!(f["top10_pct"], 8.2, "the pool's vault is left out");
    assert_eq!(f["lp_outstanding"], "0");
    let (pass, rules): (bool, Value) =
        sqlx::query_as("SELECT pass, rules FROM screens WHERE pool = $1")
            .bind(POOL)
            .fetch_one(pg)
            .await
            .unwrap();
    assert!(pass, "{rules}");
    let tier: String = sqlx::query_scalar("SELECT tier FROM pools WHERE address = $1")
        .bind(POOL)
        .fetch_one(pg)
        .await
        .unwrap();
    assert_eq!(tier, "warm");
    assert_eq!(
        store::passed_graduates(pg, grad_at - Span::hours(1))
            .await
            .unwrap(),
        vec![POOL.to_string()]
    );
    // On the brain's agenda: a round without quorum researches it, and
    // holders can vote on it.
    let top = store::agenda_candidates(pg, &w.c.cfg.mint, &[], 5)
        .await
        .unwrap();
    assert_eq!(top.len(), 1, "{top:?}");
    assert_eq!(
        top[0].subject.as_deref(),
        Some(format!("pool:{POOL}").as_str())
    );
    assert_eq!(top[0].title, "TikTok US / SOL");
    let why = top[0].detail.as_deref().unwrap();
    assert!(
        why.contains("15 minutes after graduating from pump.fun"),
        "{why}"
    );
    assert!(why.contains("412 trades so far."), "{why}");
    assert!(
        why.contains(" pool, ") && !why.contains("screening ("),
        "{why}"
    );
    let left: f64 = sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM expires_at - now())::float8 FROM agenda WHERE subject = $1",
    )
    .bind(format!("pool:{POOL}"))
    .fetch_one(pg)
    .await
    .unwrap();
    assert!(
        left > 5.9 * 3600.0 && left <= 6.0 * 3600.0,
        "kept for a round: {left}"
    );
    let feed = mind::build(&w.svc, &w.c, later).await.unwrap();
    assert_eq!(
        texts(&feed, "look"),
        vec![
            "First look at $TikTok US, 15 minutes after graduating: its pool grew from 85 to 92 SOL, 412 trades, the 10 largest wallets hold 8%."
        ]
    );
    assert_eq!(texts(&feed, "passed").len(), 1);
    assert!(texts(&feed, "tier")[0].contains("middle shell"));
    // The look carries its pool's path for the caption's chart; the coin no
    // longer waits; the leaderboard ranks it by the share of its SOL it kept.
    assert_eq!(
        event_of(&feed, "look")["path"],
        json!([{"stage": "start", "sol": 85.11}, {"stage": "15m", "sol": 92.4}])
    );
    assert_eq!(feed["chain"]["waiting"].as_array().unwrap().len(), 0);
    let race = feed["race"].as_array().unwrap();
    assert_eq!(race.len(), 1);
    assert_eq!(race[0]["pool"], POOL);
    assert_eq!(race[0]["symbol"], "TikTok US");
    assert_eq!(race[0]["stage"], "15m");
    assert_eq!(race[0]["sol_start"], 85.11);
    assert_eq!(race[0]["sol"], 92.4);
    assert_eq!(race[0]["kept"], 1.086);

    // Money moving in the pool once System 1 watches it.
    sqlx::query("UPDATE pools SET tier = 'hot' WHERE address = $1")
        .bind(POOL)
        .execute(pg)
        .await
        .unwrap();
    let mut tracks = std::collections::HashMap::new();
    let vault_read = |sol: u64| json!({"context": {"slot": 7}, "value": [token_account(sol)]});
    w.script
        .answer("getMultipleAccounts", "", vault_read(100_000_000_000));
    assert_eq!(
        moves::pass(&w.svc, &w.c, &w.reader, &mut tracks, later)
            .await
            .unwrap(),
        0
    );
    w.script
        .answer("getMultipleAccounts", "", vault_read(116_000_000_000));
    let t2 = later + Span::seconds(15);
    w.c.set_now(Some(t2));
    assert_eq!(
        moves::pass(&w.svc, &w.c, &w.reader, &mut tracks, t2)
            .await
            .unwrap(),
        1
    );
    let feed = mind::build(&w.svc, &w.c, t2).await.unwrap();
    assert_eq!(
        texts(&feed, "move"),
        vec!["16 SOL went into $TikTok US's pool in 15 seconds: buying."]
    );

    // The coin's card has its graduation, look and move.
    let card = mind::coin_card(&w.svc, &w.c, POOL, t2)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(card["live"]["looks"][0]["stage"], "15m");
    assert!((card["live"]["sol_start"].as_f64().unwrap() - 85.108295252).abs() < 1e-6);
    assert_eq!(card["moves"].as_array().unwrap().len(), 1);
    let today = mind::build_today(&w.svc, &w.c, t2).await.unwrap();
    assert_eq!(today["graduated"][0]["pool"], POOL);
}

/// A migration sent as a version-1 transaction (SIMD-0385) is read and
/// stored like any other: the scripted reader refuses it, as a node does,
/// to a request asking for less than version 1.
#[tokio::test]
async fn a_version_1_migration_is_read_as_a_graduation() {
    let Some(w) = world(10_000).await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let grad_at = Utc::now() - Span::seconds(20);
    w.c.set_now(Some(grad_at + Span::seconds(20)));
    script_graduation(&w.script, grad_at);
    let mut tx = fixture("graduation-tx.json")["result"].clone();
    tx["blockTime"] = json!(grad_at.timestamp());
    let v1 = mb_fakes::fixtures::as_version_1(&tx);
    assert!(live::version_refusal(&v1, &json!({"maxSupportedTransactionVersion": 0})).is_some());
    w.script.answer("getTransaction", SIG, v1);
    let retries = graduations::Retries::default();
    assert_eq!(
        graduations::poll(&w.svc, &w.c, &w.reader, &retries)
            .await
            .unwrap(),
        1
    );
    let g = store::graduation(&w.svc.store.pg, POOL)
        .await
        .unwrap()
        .expect("stored");
    assert_eq!(g.mint, MINT);
    assert_eq!(g.quote_raw as u64, 85_108_295_252);
    let asked = w.script.calls("getTransaction");
    assert_eq!(
        asked[0][1]["maxSupportedTransactionVersion"],
        mb_types::MAX_TX_VERSION
    );
}

#[tokio::test]
async fn a_concentrated_coin_is_ruled_out_and_stays_out() {
    let Some(w) = world(10_000).await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let pg = &w.svc.store.pg;
    let grad_at = Utc::now() - Span::minutes(16);
    w.c.set_now(Some(grad_at + Span::seconds(5)));
    script_graduation(&w.script, grad_at);
    let retries = graduations::Retries::default();
    graduations::poll(&w.svc, &w.c, &w.reader, &retries)
        .await
        .unwrap();
    let now = grad_at + Span::minutes(16);
    w.c.set_now(Some(now));
    sol_price(&w, 130.0, now - Span::minutes(1)).await;
    // One wallet holds 60%.
    script_look(&w.script, &w, 92_400_000_000, 582_000_000_000_000);
    graduations::looks_pass(&w.svc, &w.c, &w.reader, &LiveConfig::from_env())
        .await
        .unwrap();
    let pass: bool = sqlx::query_scalar("SELECT pass FROM screens WHERE pool = $1")
        .bind(POOL)
        .fetch_one(pg)
        .await
        .unwrap();
    assert!(!pass);
    let tier: String = sqlx::query_scalar("SELECT tier FROM pools WHERE address = $1")
        .bind(POOL)
        .fetch_one(pg)
        .await
        .unwrap();
    assert_eq!(tier, "cold");
    assert!(
        store::passed_graduates(pg, grad_at - Span::hours(1))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        store::agenda_candidates(pg, &w.c.cfg.mint, &[], 5)
            .await
            .unwrap()
            .is_empty(),
        "a coin that failed isn't on the agenda"
    );
    // (Screens are stamped by the database's clock, a moment after this test's.)
    let feed = mind::build(&w.svc, &w.c, now + Span::minutes(1))
        .await
        .unwrap();
    assert!(
        texts(&feed, "failed")[0].contains("top 10"),
        "{:?}",
        texts(&feed, "failed")
    );
}

#[tokio::test]
async fn the_daily_cap_pauses_without_losing_the_place() {
    let Some(w) = world(2).await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let pg = &w.svc.store.pg;
    let now = Utc::now();
    w.c.set_now(Some(now));
    script_graduation(&w.script, now - Span::seconds(10));
    let retries = graduations::Retries::default();
    // Two credits: the poll and the transaction, then the mint read is refused.
    let r = graduations::poll(&w.svc, &w.c, &w.reader, &retries).await;
    assert!(matches!(r, Err(ReadError::Paused)), "{r:?}");
    assert!(store::graduation(pg, POOL).await.unwrap().is_none());
    assert_eq!(store::chain_spent(pg, now.date_naive()).await.unwrap(), 2);
    // The older failed signature was passed over; the graduation wasn't.
    assert_eq!(
        store::cursor(pg, "graduations").await.unwrap().as_deref(),
        Some("failedSig1111111111111111111111111111111111111111111111111111111111111")
    );
    assert_eq!(
        store::chain_spend(pg, now.date_naive(), 1, 2)
            .await
            .unwrap(),
        None
    );
    // A new day's allowance: it carries on where it stopped.
    let tomorrow = now + Span::days(1);
    w.c.set_now(Some(tomorrow));
    let roomy = Reader::new(Source::Script(w.script.clone()), pg.clone(), 100);
    assert_eq!(
        graduations::poll(&w.svc, &w.c, &roomy, &retries)
            .await
            .unwrap(),
        1
    );
    assert!(store::graduation(pg, POOL).await.unwrap().is_some());
    assert_eq!(
        store::cursor(pg, "graduations").await.unwrap().as_deref(),
        Some(SIG)
    );
}
