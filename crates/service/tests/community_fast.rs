//! The verdict seconds after graduation (`community::fast`) against scripted
//! chain answers built from
//! a real graduation (mainnet, 18 Dec 2026) and real holder answers (the
//! split supply of 19 Dec 2026): a migration heard on the WebSocket is read
//! at once, its first checks made in parallel and stored with the time each
//! stage took, published to the feed's events and shown on the Brain Cam
//! with today's speed; a split supply fails them (and raises an alert); a
//! slow first-minute read is added later; the poll takes over while the
//! socket is down and leaves what the socket read alone; the daily cap and
//! the switch hold; creators are read back from stored migrations and
//! their records told in facts; moves and alerts follow into the feed.
//! Needs `MB_TEST_DATABASE_URL` (skipped without it).

use std::sync::{Arc, RwLock};
use std::time::Duration;

use base64::Engine;
use chrono::{DateTime, Duration as Span, Utc};
use futures_util::{SinkExt, StreamExt};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::fast::{self, creators, events, socket};
use mb_service::community::live::{self, Reader, Script, Source};
use mb_service::community::{Community, Config, Network, graduations, mind, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community_fast as store;
use mb_types::Pubkey;
use serde_json::{Value, json};
use sqlx::Connection;
use tokio_tungstenite::tungstenite::Message;

const OWNER: &str = "owner-token-for-fast-tests-0123456789abcdef";
const POOL: &str = "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu";
const MINT: &str = "8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD";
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
        let name = format!("mb_fast_{n:x}");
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

impl World {
    fn pg(&self) -> &sqlx::PgPool {
        &self.svc.store.pg
    }

    async fn set(&self, key: &str, v: Value) {
        mb_store::mind::set_setting(self.pg(), key, &v, "test")
            .await
            .unwrap();
    }

    async fn settled(&self) {
        assert!(
            self.c.fast.settled(Duration::from_secs(10)).await,
            "verdicts still running"
        );
    }

    async fn verdict(&self) -> store::VerdictRow {
        store::verdict(self.pg(), POOL)
            .await
            .unwrap()
            .expect("a verdict")
    }

    async fn events(&self) -> Vec<store::Event> {
        let kinds: Vec<String> = events::KINDS.iter().map(|k| k.to_string()).collect();
        store::events_after(self.pg(), 0, &kinds, 100)
            .await
            .unwrap()
    }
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
    svc.dev.attach(&c);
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
    json!({"data": b64(&d), "owner": T22, "lamports": 2039280, "executable": false})
}

fn mint_account(supply: u64) -> Value {
    let mut d = vec![0u8; 82];
    d[36..44].copy_from_slice(&supply.to_le_bytes());
    json!({"data": b64(&d), "owner": T22, "lamports": 1461600, "executable": false})
}

/// The real migration transaction (its block at `at`), its signature.
fn real_tx(at: DateTime<Utc>) -> (Value, String) {
    let mut tx = fixture("graduation-tx.json")["result"].clone();
    tx["blockTime"] = json!(at.timestamp());
    let sig = tx["transaction"]["signatures"][0]
        .as_str()
        .unwrap()
        .to_string();
    (tx, sig)
}

/// The graduation and its mint, scripted (the migration account's newest
/// signature too, for the poll).
fn script_graduation(s: &Script, at: DateTime<Utc>) -> (Value, String) {
    let (tx, sig) = real_tx(at);
    s.answer(
        "getSignaturesForAddress",
        live::MIGRATION_ACCOUNT,
        json!([{"signature": sig, "err": null, "blockTime": at.timestamp(), "slot": 483052001}]),
    );
    s.answer("getTransaction", &sig, tx.clone());
    s.answer(
        "getAccountInfo",
        MINT,
        fixture("graduation-mint.json")["result"].clone(),
    );
    (tx, sig)
}

/// The verdict's reads: holders (`holders`: getTokenLargestAccounts'
/// value), the pool's vaults and LP mint, its trades so far, and the
/// bonding curve's first minute (a creator's buy and two others in its
/// first slots, one later).
fn script_checks(s: &Script, holders: Value, trades: usize) {
    let vault = live::ata(POOL, T22, MINT).unwrap();
    let holders = if holders.is_null() {
        json!([
            {"address": vault, "amount": "206000000000000"},
            {"address": "Holder1", "amount": "60000000000000"},
            {"address": "Holder2", "amount": "20000000000000"},
        ])
    } else {
        holders
    };
    s.answer(
        "getTokenLargestAccounts",
        MINT,
        json!({"context": {"slot": 1}, "value": holders}),
    );
    s.answer(
        "getMultipleAccounts",
        "",
        json!({"context": {"slot": 483052010}, "value": [
            token_account(206_000_000_000_000), token_account(85_300_000_000), mint_account(0)]}),
    );
    let now = Utc::now().timestamp();
    let sigs: Vec<Value> = (0..trades)
        .map(|i| json!({"signature": format!("t{i}"), "err": null, "blockTime": now}))
        .collect();
    s.answer("getSignaturesForAddress", POOL, Value::Array(sigs));
    let curve = mb_service::community::ask::origins::curve_of(MINT).unwrap();
    let t0 = 1_797_600_000i64;
    s.answer(
        "getSignaturesForAddress",
        &curve,
        json!([
            {"signature": sig(4), "slot": 190, "blockTime": t0 + 300, "err": null},
            {"signature": sig(3), "slot": 101, "blockTime": t0 + 1, "err": null},
            {"signature": sig(2), "slot": 100, "blockTime": t0, "err": null},
            {"signature": sig(1), "slot": 100, "blockTime": t0, "err": null},
        ]),
    );
    for (i, who, slot, n) in [
        (1u8, addr(30), 100u64, 30_000_000_000_000u64),
        (2, addr(31), 100, 200_000_000_000_000),
        (3, addr(32), 101, 180_000_000_000_000),
    ] {
        s.answer("getTransaction", &sig(i), buy(&curve, &who, slot, n));
    }
}

fn addr(seed: u8) -> String {
    Pubkey::new([seed; 32]).to_string()
}

fn sig(n: u8) -> String {
    bs58::encode([n; 64]).into_string()
}

/// A buy of `n` raw tokens by `wallet` from the curve (getTransaction json).
fn buy(curve: &str, wallet: &str, slot: u64, n: u64) -> Value {
    json!({"slot": slot, "blockTime": 1_797_600_000 + slot as i64 - 100, "meta": {"err": null,
        "preBalances": [10_000_000_000u64, 0], "postBalances": [9_000_000_000u64, 1_000_000_000u64],
        "preTokenBalances": [{"accountIndex": 1, "mint": MINT, "owner": curve, "uiTokenAmount": {"amount": "1000000000000000"}}],
        "postTokenBalances": [{"accountIndex": 1, "mint": MINT, "owner": curve, "uiTokenAmount": {"amount": (1_000_000_000_000_000u64 - n).to_string()}},
                              {"accountIndex": 0, "mint": MINT, "owner": wallet, "uiTokenAmount": {"amount": n.to_string()}}]},
        "transaction": {"message": {"accountKeys": [wallet, curve]}}})
}

/// A WebSocket server that answers the subscription and sends `notes`.
async fn socket_server(notes: Vec<String>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (sock, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(sock).await.unwrap();
        let _subscribe = ws.next().await;
        ws.send(Message::Text(
            r#"{"jsonrpc":"2.0","result":24040,"id":1}"#.into(),
        ))
        .await
        .unwrap();
        for n in notes {
            ws.send(Message::Text(n.into())).await.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        let _ = ws.close(None).await;
    });
    format!("ws://{addr}")
}

fn notification(tx: &Value) -> String {
    json!({"jsonrpc": "2.0", "method": "logsNotification", "params": {
        "result": {"context": {"slot": tx["slot"]}, "value": {
            "signature": tx["transaction"]["signatures"][0], "err": null,
            "logs": tx["meta"]["logMessages"]}},
        "subscription": 24040}})
    .to_string()
}

/// A migration heard on the socket: its notifications handled as the
/// brain's socket task hands them on.
async fn hear(w: &World, notes: Vec<String>) {
    let url = socket_server(notes).await;
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let usage = socket::Usage::default();
    let (_stop, stop_rx) = tokio::sync::watch::channel(false);
    let status = socket::Status::default();
    let _ = socket::session(&url, &status, &tx, &usage, None, stop_rx).await;
    drop(tx);
    while let Some(h) = rx.recv().await {
        socket::handle(&w.svc, &w.c, &w.reader, h).await;
    }
}

/// The first minute read from a version-1 transaction (SIMD-0385): the
/// recorded mainnet buy of a pump.fun coin on its bonding curve, which the
/// scripted reader refuses, as a node does, to a request asking for less.
/// Read and counted, not "its bonding curve couldn't be read".
#[tokio::test]
async fn the_first_minute_reads_a_version_1_buy() {
    use mb_fakes::fixtures::{
        V1_BLOCK_TIME, V1_CURVE, V1_MINT, V1_SIGNATURE, V1_SLOT, v1_transaction,
    };
    let Some(w) = world(10_000).await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let curve = mb_service::community::ask::origins::curve_of(V1_MINT).unwrap();
    assert_eq!(curve, V1_CURVE, "the coin's bonding curve sold it");
    w.script.answer(
        "getSignaturesForAddress",
        &curve,
        json!([{"signature": V1_SIGNATURE, "slot": V1_SLOT, "blockTime": V1_BLOCK_TIME, "err": null}]),
    );
    w.script
        .answer("getTransaction", V1_SIGNATURE, v1_transaction());
    let (v, _, n) = fast::verdict::first_minute(&w.svc, &w.reader, V1_MINT, 2, 10, Utc::now())
        .await
        .unwrap();
    assert_eq!(n, 2);
    assert_eq!(v["read"], true, "{v}");
    assert_eq!(v["transactions_read"], 1);
    assert_eq!(v["buyers"], 1);
    assert_eq!(v["bought_pct"], 0.6, "{v}");
    let asked = w.script.calls("getTransaction");
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0][1]["maxSupportedTransactionVersion"],
        mb_types::MAX_TX_VERSION
    );
}

#[tokio::test]
async fn a_graduation_heard_on_the_socket_gets_its_verdict_in_seconds() {
    let Some(w) = world(10_000).await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    fast::enable(&w.c);
    let grad_at = Utc::now() - Span::seconds(1);
    let (tx, sig) = script_graduation(&w.script, grad_at);
    script_checks(&w.script, Value::Null, 4);

    // A migration without PumpSwap and a failed one are only remembered.
    let mut other = tx.clone();
    other["transaction"]["signatures"][0] = json!(sig_n(9));
    other["meta"]["logMessages"] = json!(["Program 11111111111111111111111111111111 invoke [1]"]);
    hear(&w, vec![notification(&other), notification(&tx)]).await;
    w.settled().await;
    assert!(w.c.fast.handled(&sig) && w.c.fast.handled(&sig_n(9)));
    let reads: Vec<String> = w
        .script
        .calls("getTransaction")
        .iter()
        .map(|p| p[0].as_str().unwrap().to_string())
        .collect();
    assert_eq!(reads.iter().filter(|s| **s == sig).count(), 1);
    assert!(
        !reads.contains(&sig_n(9)),
        "the one without PumpSwap isn't read"
    );

    // Stored once, with its creator from PumpSwap's event.
    let g = mb_store::community::graduation(w.pg(), POOL)
        .await
        .unwrap()
        .expect("stored");
    assert_eq!(g.graduated_at.timestamp(), grad_at.timestamp());
    let creator = live::graduation_in(&tx).unwrap().coin_creator;
    assert_eq!(
        store::creator_of(w.pg(), POOL).await.unwrap().as_deref(),
        Some(creator.as_str())
    );

    // The verdict: the checks a new pool can have, passed, in seconds.
    let v = w.verdict().await;
    assert_eq!(v.via, "socket");
    assert!(v.pass && v.facts["complete"] == true, "{}", v.words);
    let rules: Vec<&str> = v
        .checks
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["rule"].as_str().unwrap())
        .collect();
    assert_eq!(
        rules,
        vec![
            "authorities",
            "holders",
            "lp_burned",
            "canonical",
            "sellable",
            "split_supply"
        ],
        "age, size and CoinGecko's facts wait for the 15-minute look"
    );
    // Never "passed" (TM-53): the checks that ran, and not a safety rating.
    assert!(
        v.words.starts_with("$TikTok US, ")
            && v.words.ends_with(
                " after graduating: no failed check among 6 automated chain checks (not a safety rating): no mint or freeze authority and the top 10 wallets hold 8.2%."
            ),
        "{}",
        v.words
    );
    assert!(!mb_service::community::claims::says_passed(&v.words));
    // Every body that carries it (feed, API, cards) says what a pass is.
    let body = mb_service::community::fast::verdict::view(&v);
    assert_eq!(body["note"], mb_service::community::claims::VERDICT_NOTE);
    assert_eq!(body["words"], v.words);
    assert_eq!(v.facts["look"]["trades"], 4);
    assert_eq!(v.facts["look"]["sol"], 85.3);
    assert_eq!(v.facts["filled_by_few"], false);
    // The stamps run in order and stay within the targets.
    assert!(v.chain_at <= v.received_at && v.received_at <= v.stored_at);
    assert!(v.stored_at <= v.checked_at && v.checked_at <= v.published_at);
    let total = (v.published_at - v.chain_at).num_milliseconds();
    assert!((0..5000).contains(&total), "{total} ms");
    // The creator's first graduate the brain saw; the first minute came in time.
    assert_eq!(v.facts["creator"]["earlier"], 0);
    assert_eq!(
        v.facts["creator"]["wallet"]
            .as_str()
            .unwrap()
            .chars()
            .count(),
        9
    );
    let fm = v.first_minute.clone().expect("the first minute");
    assert_eq!(
        (fm["buyers"].clone(), fm["bought_pct"].clone()),
        (json!(3), json!(41.0))
    );
    assert_eq!(fm["snipers"]["wallets"], 2, "{fm}");
    assert_eq!(fm["same_slot"]["wallets"], 1);
    assert!(v.reads >= 3 + 1 + 3, "{}", v.reads);

    // The feed: the graduation, then its verdict, with their stamps; a pass
    // raises no alert.
    let evs = w.events().await;
    let kinds: Vec<&str> = evs.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, vec!["graduation", "verdict"]);
    assert_eq!(evs[0].body["latency"]["via"], "socket");
    assert_eq!(evs[0].body["symbol"], "TikTok US");
    assert!(evs[0].body["creator"].as_str().unwrap().contains('…'));
    assert_eq!(evs[1].body["latency"]["ms"]["total"], total);
    assert_eq!(evs[1].body["pass"], true);

    // The Brain Cam: the verdict in its events and today's speed by stage.
    let feed = mind::build(&w.svc, &w.c, Utc::now()).await.unwrap();
    let e = feed["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "verdict")
        .expect("a verdict event")
        .clone();
    assert_eq!(e["text"], v.words.as_str());
    assert_eq!(e["pass"], true);
    let speed = &feed["chain"]["speed"];
    assert_eq!(speed["today"]["verdicts"], 1);
    assert_eq!(speed["today"]["socket"], 1);
    let p50 = speed["today"]["total"]["p50_ms"].as_i64().unwrap();
    assert!((p50 - total).abs() <= 1, "{p50} vs {total}");
    assert_eq!(speed["today"]["stages"].as_array().unwrap().len(), 3);
    assert_eq!(speed["today"]["target"]["p95_ms"], 5000);
    // The coin's card: its mint (for the Jupiter link) and its verdict.
    let card = mind::coin_card(&w.svc, &w.c, POOL, Utc::now())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(card["mint"], MINT);
    assert_eq!(card["verdict"]["words"], v.words.as_str());
    assert_eq!(card["verdict"]["latency"]["ms"]["total"], total);

    // The poll that follows leaves what the socket read alone.
    let before = w.script.calls("getTransaction").len();
    let retries = graduations::Retries::default();
    assert_eq!(
        graduations::poll(&w.svc, &w.c, &w.reader, &retries)
            .await
            .unwrap(),
        0
    );
    assert_eq!(w.script.calls("getTransaction").len(), before);
}

fn sig_n(n: u8) -> String {
    bs58::encode([n + 100; 64]).into_string()
}

#[tokio::test]
async fn a_split_supply_fails_the_first_checks_and_raises_an_alert() {
    let Some(w) = world(10_000).await else { return };
    fast::enable(&w.c);
    w.set("community.fast.origin_pages", json!(0)).await;
    let grad_at = Utc::now() - Span::seconds(2);
    let (tx, _) = script_graduation(&w.script, grad_at);
    // USQR's real largest holders at 15 minutes: 19 accounts holding the
    // same amount.
    let holders = fixture("viral-51BDEh-15m-holders.json")["result"]["value"].clone();
    script_checks(&w.script, holders, 49);
    hear(&w, vec![notification(&tx)]).await;
    w.settled().await;
    let v = w.verdict().await;
    assert!(!v.pass);
    assert_eq!(v.failed, json!(["split_supply"]));
    assert!(
        v.words.contains("failed the brain's first checks")
            && v.words.contains("wallets hold exactly the same amount"),
        "{}",
        v.words
    );
    assert_eq!(v.first_minute, None, "not read when switched off");
    assert_eq!(v.facts["first_minute"], "off");
    let evs = w.events().await;
    let alert = evs.iter().find(|e| e.kind == "alert").expect("an alert");
    assert_eq!(alert.body["alert"], "verdict");
    assert_eq!(alert.body["failed"], json!(["split_supply"]));
    assert_eq!(alert.body["words"], v.words.as_str());
}

#[tokio::test]
async fn a_slow_first_minute_comes_in_after_the_verdict() {
    let Some(w) = world(10_000).await else { return };
    fast::enable(&w.c);
    w.set("community.fast.wait_ms", json!(200)).await;
    let grad_at = Utc::now() - Span::seconds(1);
    let (tx, _) = script_graduation(&w.script, grad_at);
    script_checks(&w.script, Value::Null, 4);
    let curve = mb_service::community::ask::origins::curve_of(MINT).unwrap();
    w.script.slow(
        "getSignaturesForAddress",
        &curve,
        Duration::from_millis(900),
    );
    hear(&w, vec![notification(&tx)]).await;
    // Published without it, well before the curve answered.
    let mut v = None;
    for _ in 0..50 {
        if let Some(x) = store::verdict(w.pg(), POOL).await.unwrap() {
            v = Some(x);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let v = v.expect("a verdict");
    assert_eq!(v.first_minute, None);
    assert_eq!(v.facts["first_minute"], "pending");
    // Timed from when it was stored: `hear` hands notifications over only
    // after the test socket closes, so `received_at` also counts that wait,
    // which grows with the machine's load.
    let took = (v.published_at - v.stored_at).num_milliseconds();
    assert!(
        took < 900,
        "published {took} ms after it was stored (checked {} ms after)",
        (v.checked_at - v.stored_at).num_milliseconds()
    );
    // Then added, and sent again as an update.
    let mut done = None;
    for _ in 0..100 {
        let x = w.verdict().await;
        if x.first_minute.is_some() {
            done = Some(x);
            break;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    let done = done.expect("the first minute added");
    assert_eq!(done.first_minute.unwrap()["buyers"], 3);
    assert!(done.reads > v.reads);
    for _ in 0..50 {
        if w.events().await.len() >= 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let evs = w.events().await;
    let update = evs
        .iter()
        .find(|e| e.body["update"] == "first_minute")
        .expect("the update");
    assert_eq!(update.kind, "verdict");
    assert_eq!(update.body["first_minute"]["buyers"], 3);
    assert!(update.body["more"].as_array().unwrap().iter().any(|m| {
        m.as_str()
            .unwrap()
            .starts_with("In its first minute on pump.fun, 3 wallets bought 41%")
    }));
}

/// A notification whose transaction can't be read (the RPC fails) is read
/// once and left to the poll; only one the RPC doesn't have yet is asked
/// for again (threat model TM-56).
#[tokio::test]
async fn a_failed_read_of_a_notification_isnt_retried() {
    let Some(w) = world(30_000).await else { return };
    let h = mb_service::community::fast::socket::Heard {
        signature:
            "5failedread1111111111111111111111111111111111111111111111111111111111111111111111"
                .into(),
        slot: 1,
        ok: true,
        pumpswap: Some(true),
        received_at: Utc::now(),
    };
    // No scripted answer: every getTransaction fails.
    mb_service::community::fast::socket::handle(&w.svc, &w.c, &w.reader, h).await;
    assert_eq!(w.script.calls("getTransaction").len(), 1);
}

#[tokio::test]
async fn the_poll_takes_over_while_the_socket_is_down() {
    let Some(w) = world(10_000).await else { return };
    fast::enable(&w.c);
    // Down: the poll runs every tick. Up: only as its safety net.
    assert!(w.c.fast.poll_due(Some(std::time::Instant::now())));
    w.c.fast.socket.set_live_for_tests(true);
    assert!(!w.c.fast.poll_due(Some(std::time::Instant::now())));
    assert!(w.c.fast.poll_due(None), "the first poll still runs");
    w.c.fast.set_safety_poll(30);
    assert!(
        w.c.fast
            .poll_due(Some(std::time::Instant::now() - Duration::from_secs(31)))
    );
    w.c.fast.socket.set_live_for_tests(false);

    let grad_at = Utc::now() - Span::seconds(12);
    script_graduation(&w.script, grad_at);
    script_checks(&w.script, Value::Null, 4);
    let retries = graduations::Retries::default();
    assert_eq!(
        graduations::poll(&w.svc, &w.c, &w.reader, &retries)
            .await
            .unwrap(),
        1
    );
    w.settled().await;
    let v = w.verdict().await;
    assert_eq!(v.via, "poll");
    assert!(v.pass);
    let speed = &mind::build(&w.svc, &w.c, Utc::now()).await.unwrap()["chain"]["speed"];
    assert_eq!(speed["today"]["poll"], 1);
}

#[tokio::test]
async fn the_switch_the_daily_cap_and_the_credits_hold() {
    let Some(w) = world(10_000).await else { return };
    fast::enable(&w.c);
    w.set("community.fast.verdicts_per_day", json!(0)).await;
    let grad_at = Utc::now() - Span::seconds(1);
    let (tx, _) = script_graduation(&w.script, grad_at);
    script_checks(&w.script, Value::Null, 4);
    hear(&w, vec![notification(&tx)]).await;
    w.settled().await;
    assert!(store::verdict(w.pg(), POOL).await.unwrap().is_none());
    assert!(
        w.script.calls("getTokenLargestAccounts").is_empty(),
        "nothing read past the cap"
    );
    // The graduation itself is still stored and sent.
    assert_eq!(w.events().await.len(), 1);

    // Switched off: the same.
    let Some(w) = world(10_000).await else { return };
    fast::enable(&w.c);
    w.set("community.fast.verdict", json!(false)).await;
    let (tx, _) = script_graduation(&w.script, grad_at);
    script_checks(&w.script, Value::Null, 4);
    hear(&w, vec![notification(&tx)]).await;
    w.settled().await;
    assert!(store::verdict(w.pg(), POOL).await.unwrap().is_none());

    // Today's Solana credits used: the graduation is stored, no verdict.
    let Some(w) = world(3).await else { return };
    fast::enable(&w.c);
    let (tx, _) = script_graduation(&w.script, grad_at);
    script_checks(&w.script, Value::Null, 4);
    hear(&w, vec![notification(&tx)]).await;
    w.settled().await;
    assert!(
        mb_store::community::graduation(w.pg(), POOL)
            .await
            .unwrap()
            .is_some()
    );
    assert!(store::verdict(w.pg(), POOL).await.unwrap().is_none());
}

#[tokio::test]
async fn creators_are_recorded_at_graduation_and_their_records_are_facts() {
    let Some(w) = world(10_000).await else { return };
    // Recorded as it graduates (the trader facts' hook), verdicts on or off.
    let grad_at = Utc::now() - Span::hours(3);
    let (tx, _) = script_graduation(&w.script, grad_at);
    let retries = graduations::Retries::default();
    graduations::poll(&w.svc, &w.c, &w.reader, &retries)
        .await
        .unwrap();
    let creator = live::graduation_in(&tx).unwrap().coin_creator;
    assert_eq!(
        store::creator_of(w.pg(), POOL).await.unwrap().as_deref(),
        Some(creator.as_str())
    );

    // Five earlier graduates of the same creator, four looked at an hour in.
    for (i, kept) in [
        (1u8, Some(0.02)),
        (2, Some(0.05)),
        (3, Some(0.3)),
        (4, Some(0.9)),
        (5, None),
    ] {
        let pool = addr(60 + i);
        let at = grad_at - Span::hours(i as i64 * 2);
        sqlx::query(
            "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, symbol, decimals,
                base_raw, quote_raw, base_vault, quote_vault, lp_mint)
             VALUES ($1, $2, $3, 1, $4, 'OLD', 6, 1, 85000000000, 'v1', 'v2', 'lp')",
        )
        .bind(&pool)
        .bind(addr(80 + i))
        .bind(format!("s{i}"))
        .bind(at)
        .execute(w.pg())
        .await
        .unwrap();
        mb_store::community_facts::put_creator(
            w.pg(),
            &addr(80 + i),
            &creator,
            Some(&pool),
            "graduation",
            at,
            None,
            at,
        )
        .await
        .unwrap();
        if let Some(k) = kept {
            sqlx::query(
                "INSERT INTO community_looks (pool, stage, at, facts) VALUES ($1, '1h', $2, $3)",
            )
            .bind(&pool)
            .bind(at + Span::hours(1))
            .bind(json!({"sol": 85.0 * k, "sol_start": 85.0}))
            .execute(w.pg())
            .await
            .unwrap();
        }
    }
    let r = creators::record(w.pg(), Some(&creator), grad_at, POOL)
        .await
        .unwrap();
    assert_eq!(
        (
            r["earlier"].clone(),
            r["looked_1h"].clone(),
            r["dead_1h"].clone(),
            r["dying_1h"].clone(),
            r["alive_1h"].clone()
        ),
        (json!(5), json!(4), json!(2), json!(1), json!(1))
    );
    assert_eq!(
        r["words"],
        "The brain has seen 5 earlier graduates from its creator; of the 4 it looked at an hour in, 2 were dead (under 10% of their pool's SOL left), 1 dying and 1 alive."
    );
    assert!(r["wallet"].as_str().unwrap().contains('…'), "shortened");
    assert!(!r.to_string().contains(&creator), "never the whole wallet");
}

#[tokio::test]
async fn moves_and_alerts_follow_into_the_feed_and_old_events_go() {
    let Some(w) = world(10_000).await else { return };
    let pg = w.pg();
    sqlx::query("INSERT INTO pools (address, name, base_mint, quote_mint) VALUES ($1, 'USQR / SOL', $2, $3)")
        .bind(POOL)
        .bind(MINT)
        .bind(live::WSOL)
        .execute(pg)
        .await
        .unwrap();
    let mv = |kind: &str| {
        sqlx::query(
            "INSERT INTO community_moves (pool, kind, sol, share, before_sol, after_sol, window_s, slot)
             VALUES ($1, $2, 4000, 0.8, 5000, 1000, 240, 7)",
        )
        .bind(POOL)
        .bind(kind.to_string())
    };
    // Before the feed follows them: history isn't sent.
    mv("drop").execute(pg).await.unwrap();
    assert_eq!(events::tail(&w.svc, &w.c).await.unwrap(), 0);
    let mut rx = w.c.fast.hub.subscribe();
    mv("drop").execute(pg).await.unwrap();
    mv("inflow").execute(pg).await.unwrap();
    mv("outflow").execute(pg).await.unwrap();
    sqlx::query(
        "INSERT INTO community_alerts (pool, mint, symbol, day, at, from_sol, to_sol, lost_pct, window_s, words)
         VALUES ($1, $2, 'USQR', current_date, now(), 5066, 0.4, 99.99, 360, '$USQR''s pool lost 99% of its SOL in 6 minutes: 5,066 → 0.4 SOL')",
    )
    .bind(POOL)
    .bind(MINT)
    .execute(pg)
    .await
    .unwrap();
    assert_eq!(events::tail(&w.svc, &w.c).await.unwrap(), 3);
    assert_eq!(events::tail(&w.svc, &w.c).await.unwrap(), 0, "each once");
    let got: Vec<Arc<events::FeedEvent>> = vec![
        rx.recv().await.unwrap(),
        rx.recv().await.unwrap(),
        rx.recv().await.unwrap(),
    ];
    assert_eq!(
        got.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(),
        vec!["drain", "drain", "alert"]
    );
    assert_eq!(got[0].body["move"], "drop");
    assert_eq!(
        got[0].body["words"],
        "$USQR's pool lost 80% of its SOL in 4 minutes, from 5,000 to 1,000 SOL."
    );
    assert_eq!(got[1].body["move"], "outflow");
    assert_eq!(got[2].body["alert"], "drain");
    assert!(got[2].body["latency"]["read_at"].is_i64());
    let data = got[2].data();
    assert_eq!(data["id"], got[2].id);
    assert_eq!(data["pool"], POOL);
    // Kept a week.
    sqlx::query(
        "UPDATE community_fast_events SET at = now() - interval '8 days' WHERE kind = 'drain'",
    )
    .execute(pg)
    .await
    .unwrap();
    assert_eq!(
        store::prune_events(pg, Utc::now() - Span::days(events::KEEP_DAYS))
            .await
            .unwrap(),
        2
    );
}

/// Opt-in, against mainnet (never in the default run): subscribes with the
/// brain's Helius key the way the brain does and waits up to ten minutes for
/// one migration, then says how it came (one connection and a few kilobytes:
/// about two credits). The key stays in the environment, never printed:
/// `secret exec HELIUS_API_KEY=matrioshka/HELIUS_API_KEY -- cargo test -p mb-service
///  --test community_fast real_socket -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn real_socket_hears_a_migration() {
    let Ok(key) = std::env::var("HELIUS_API_KEY") else {
        eprintln!("skipped: HELIUS_API_KEY not set");
        return;
    };
    let url = format!("wss://mainnet.helius-rpc.com/?api-key={key}");
    let status = socket::Status::default();
    let usage = socket::Usage::default();
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let (stop, stop_rx) = tokio::sync::watch::channel(false);
    let session = socket::session(&url, &status, &tx, &usage, None, stop_rx);
    tokio::pin!(session);
    let started = std::time::Instant::now();
    let heard = tokio::select! {
        r = &mut session => panic!("the socket ended: {r:?}"),
        h = rx.recv() => h,
        _ = tokio::time::sleep(Duration::from_secs(600)) => None,
    };
    assert!(status.live(), "subscribed");
    let _ = stop.send(true);
    let _ = tokio::time::timeout(Duration::from_secs(5), &mut session).await;
    match heard {
        Some(h) => eprintln!(
            "heard {} at slot {} after {:.0} s: went through {}, PumpSwap in its logs {:?}",
            h.signature,
            h.slot,
            started.elapsed().as_secs_f64(),
            h.ok,
            h.pumpswap
        ),
        None => eprintln!("no migration in ten minutes (subscribed the whole time)"),
    }
    eprintln!("credits for the stream: {}", usage.take_credits());
}
