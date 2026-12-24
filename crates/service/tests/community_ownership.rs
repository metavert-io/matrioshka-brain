//! The ownership map (`ownership/1`, the ownership map) against a real database and
//! scripted Solana answers (no network, no keys):
//!
//! - three recorded mainnet maps (20 Dec 2026, `fixtures/community/ownership/`)
//!   rebuilt from the answers the engine read, byte for byte (but for when
//!   they were built and the reads' evidence hashes): the model is
//!   reproducible from Solana data alone;
//! - the USQR split case (19 Dec 2026, `viral-51BDEh-15m-holders.json`): only
//!   the 20 largest accounts listed, 19 copies of one balance, the copies one
//!   likely entity of about 99.7% and the coin check's entity rule failing;
//! - a synthetic chain with every link type, read through the engine
//!   (`read::build`): funders, a transfer, payers, one transaction, one slot,
//!   the creator; strict and likely entities;
//! - the read budget and the map's own daily credits; the cache per token
//!   and band; the visitors' cap; the public/keyed rule (deeper than the
//!   public depth, and bulk reads, need a key); the schema route;
//! - graduates' snapshots (15 minutes, then an hour as a refresh that reads
//!   no traced holder again), the changes between them and the developers'
//!   feed event;
//! - Ask's lookup (wallets shortened) and its bubble map under the evidence
//!   contract; the MCP tool; the hooks (narratives, watchlists, the coin
//!   check, base rates); privacy (no full wallet in any words).
//!
//! Needs `MB_TEST_DATABASE_URL` (skipped without it).

use std::collections::{BTreeMap, HashSet};
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use base64::Engine;
use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::ask::{AskSettings, answer, tools};
use mb_service::community::live::{Reader, Script, Source};
use mb_service::community::ownership::serve::{self, Answer, Ask, At, OwnError, Who};
use mb_service::community::ownership::{self, hooks, job, model, read, schema};
use mb_service::community::{Community, Config, Network, check, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community_ownership as store;
use mb_types::Pubkey;
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-ownership-tests-0123456789";
const TOKEN_2022: &str = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb";
const SYSTEM: &str = "11111111111111111111111111111111";
const PUMPSWAP: &str = "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA";

fn addr(n: u8) -> String {
    Pubkey::new([n; 32]).to_string()
}

/// A wallet: a real key's address (on the ed25519 curve, as a person's
/// is; an address off it reads as a program's).
fn wallet(n: u8) -> String {
    use solana_signer::Signer;
    solana_keypair::Keypair::new_from_array([n; 32])
        .pubkey()
        .to_string()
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
        let name = format!("mb_pown_{n:x}");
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

fn now0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap()
}

struct World {
    svc: Service,
    c: Arc<Community>,
    script: Arc<Script>,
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
    let treasury = Pubkey::new([201; 32]).to_string();
    let c = Arc::new(Community::new(Config {
        mint: Pubkey::new([200; 32]).to_string(),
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
    c.set_now(Some(now0()));
    let script = Arc::new(Script::default());
    c.check.set_reader(Reader::new(
        Source::Script(script.clone()),
        svc.store.pg.clone(),
        1_000_000,
    ));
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
        script,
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

    async fn set(&self, key: &str, v: Value) {
        mb_store::mind::set_setting(self.pg(), &format!("community.ownership.{key}"), &v, "test")
            .await
            .unwrap();
    }

    fn reader(&self) -> Reader {
        self.c.check.reader().unwrap().clone()
    }

    fn calls(&self, method: &str) -> usize {
        self.script.calls(method).len()
    }

    /// A request's status and caching headers (Cache-Control, Vary).
    async fn caching(&self, path: &str, token: Option<&str>) -> (u16, String, String) {
        let mut r = self.http.get(format!("{}{path}", self.url));
        if let Some(t) = token {
            r = r.bearer_auth(t);
        }
        let res = r.send().await.unwrap();
        let h = |k: &str| {
            res.headers()
                .get(k)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string()
        };
        (res.status().as_u16(), h("cache-control"), h("vary"))
    }

    async fn get(&self, path: &str, token: Option<&str>) -> (u16, Value) {
        let mut r = self.http.get(format!("{}{path}", self.url));
        if let Some(t) = token {
            r = r.bearer_auth(t);
        }
        let res = r.send().await.unwrap();
        let s = res.status().as_u16();
        (s, res.json().await.unwrap_or(Value::Null))
    }

    async fn creator(&self, mint: &str, wallet: &str) {
        mb_store::community_facts::put_creator(
            self.pg(),
            mint,
            wallet,
            None,
            "graduation",
            now0(),
            None,
            now0(),
        )
        .await
        .unwrap();
    }
}

/// `OWNERSHIP_DUMP=<dir>`: keeps an answer as JSON (the web's fixtures are
/// made from these).
fn dump(name: &str, v: &Value) {
    if let Ok(dir) = std::env::var("OWNERSHIP_DUMP") {
        std::fs::write(
            format!("{dir}/{name}.json"),
            serde_json::to_string_pretty(v).unwrap(),
        )
        .unwrap();
    }
}

fn plan(depth: usize) -> read::Plan {
    read::Plan {
        stage: "demand".into(),
        depth,
        max_reads: ownership::reads_for(depth),
        enumerate: true,
        daily_credits: 1_000_000,
        reuse: None,
        new_trace: 0,
    }
}

// ---- recorded mainnet maps ----

fn fixture(name: &str) -> Value {
    let p = format!(
        "{}/tests/fixtures/community/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// The key a scripted answer is found by (as `Script` looks it up).
fn key_of(params: &Value) -> String {
    match &params[0] {
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

/// A recorded fixture's answers into the script (a full signature list,
/// kept as its count, first and last entries, expanded back).
fn load(script: &Script, f: &Value) {
    for a in f["answers"].as_array().unwrap() {
        let method = a["method"].as_str().unwrap();
        let result = match &a["busy"] {
            Value::Object(b) => {
                let n = b["count"].as_u64().unwrap() as usize;
                let (t0, t1) = (
                    b["first"]["blockTime"].as_i64().unwrap_or(0),
                    b["last"]["blockTime"].as_i64().unwrap_or(0),
                );
                let mut v = vec![b["first"].clone()];
                for i in 1..n - 1 {
                    v.push(
                        json!({"signature": format!("filler{i}"), "slot": 0, "err": null,
                                  "blockTime": t0 - (t0 - t1) * i as i64 / (n as i64 - 1)}),
                    );
                }
                v.push(b["last"].clone());
                Value::Array(v)
            }
            _ => a["result"].clone(),
        };
        script.answer(method, &key_of(&a["params"]), result);
    }
}

fn without(mut d: Value, keys: &[&str]) -> Value {
    if let Some(o) = d.as_object_mut() {
        for k in keys {
            o.remove(*k);
        }
    }
    d
}

#[tokio::test]
async fn recorded_mainnet_maps_are_rebuilt_from_their_answers() {
    for m in [
        "D2iA8zAgMG3nvTRPqkQUX9TLttSUddHunUHAK9GNpump",
        "8mKqrzhE1MRDtLYgb8BL7ioeogEPqS5sV2oNt2qzMf28",
        "A66vETrj8G16jvYfRgvuHz8b9iZnAEEC7nDLsES2pump",
    ] {
        let Some(w) = world().await else { return };
        let f = fixture(&format!("ownership/{m}.json"));
        load(&w.script, &f);
        let expected = &f["expected"];
        if let Some(cr) = expected["creator"]["wallet"].as_str() {
            w.creator(m, cr).await;
        }
        let b = read::build(&w.svc, &w.reader(), m, &plan(20), now0())
            .await
            .unwrap();
        let got = without(b.doc.clone(), &["at", "reads"]);
        assert_eq!(&got, expected, "{m} rebuilt as recorded");
        // Every document keeps to the schema.
        assert_eq!(
            schema::missing(&schema::schema(), &b.doc),
            Vec::<String>::new(),
            "{m}"
        );
        // Every read is in what was recorded: nothing else was asked.
        assert!(b.reads > 0 && b.credits >= b.reads as i64);
        // Words never carry a full wallet.
        no_full_wallets(&b.doc, m);
    }
}

/// No base58 run of 32 or more characters in any of a document's words.
fn no_full_wallets(doc: &Value, what: &str) {
    let mut words = vec![doc["words"].to_string()];
    for l in doc["links"].as_array().into_iter().flatten() {
        words.push(l["words"].to_string());
    }
    for v in ["strict", "likely"] {
        for e in doc["entities"][v].as_array().into_iter().flatten() {
            words.push(e["words"].to_string());
        }
    }
    for s in words {
        let long = s
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|t| t.len() >= 32);
        assert!(!long, "{what}: a full address in words: {s}");
    }
}

// ---- the USQR split case ----

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// A token account's 40-byte slice (owner, amount).
fn slice(owner: &str, amount: u64) -> Value {
    let mut d = owner.parse::<Pubkey>().unwrap().0.to_vec();
    d.extend(amount.to_le_bytes());
    json!({"data": [b64(&d), "base64"], "owner": TOKEN_2022, "lamports": 2_039_280, "executable": false})
}

fn mint_account(supply: u64, decimals: u8) -> Value {
    let mut d = vec![0u8; 82];
    d[36..44].copy_from_slice(&supply.to_le_bytes());
    d[44] = decimals;
    d[45] = 1;
    json!({"data": [b64(&d), "base64"], "owner": TOKEN_2022, "lamports": 1, "executable": false})
}

fn owner_acct(program: &str) -> Value {
    json!({"data": ["", "base64"], "owner": program, "lamports": 1, "executable": false})
}

/// Answers the labels read: owners sorted as the engine sorts holders.
fn labels(script: &Script, holders: &[(String, u64)], programs: &BTreeMap<String, &str>) {
    let mut by: BTreeMap<String, u64> = BTreeMap::new();
    for (w, n) in holders {
        *by.entry(w.clone()).or_default() += n;
    }
    let mut v: Vec<(String, u64)> = by.into_iter().filter(|(_, n)| *n > 0).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let keys: Vec<String> = v.iter().take(100).map(|(w, _)| w.clone()).collect();
    let accts: Vec<Value> = keys
        .iter()
        .map(|w| owner_acct(programs.get(w).copied().unwrap_or(SYSTEM)))
        .collect();
    script.answer(
        "getMultipleAccounts",
        &json!(keys).to_string(),
        json!({"context": {"slot": 9}, "value": accts}),
    );
}

#[tokio::test]
async fn usqr_split_reads_as_one_likely_entity_of_about_the_whole_supply() {
    let Some(w) = world().await else { return };
    let mint = "31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump";
    let largest = fixture("viral-51BDEh-15m-holders.json")["result"].clone();
    let vaults = fixture("viral-51BDEh-15m-vaults.json")["result"].clone();
    let mint_acc = vaults["value"][2].clone();
    let curve = check::bonding_curve(mint).unwrap();
    let pool = check::canonical_pool(mint).unwrap();
    w.script.answer(
        "getMultipleAccounts",
        &json!([mint, curve, pool]).to_string(),
        json!({"context": {"slot": 483_237_199u64}, "value": [mint_acc, null, owner_acct(PUMPSWAP)]}),
    );
    // No enumeration (the scripted RPC refuses it): the 20 largest.
    w.script
        .answer("getTokenLargestAccounts", mint, largest.clone());
    let list: Vec<(String, u64)> = largest["value"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            (
                a["address"].as_str().unwrap().to_string(),
                a["amount"].as_str().unwrap().parse().unwrap(),
            )
        })
        .collect();
    // The pool's vault belongs to the pool; each copy to its own wallet.
    let owners: Vec<String> = (0..list.len())
        .map(|i| {
            if i == 0 {
                pool.clone()
            } else {
                wallet(100 + i as u8)
            }
        })
        .collect();
    let slices: Vec<Value> = list
        .iter()
        .zip(&owners)
        .map(|((_, n), o)| slice(o, *n))
        .collect();
    let keys: Vec<&str> = list.iter().map(|(a, _)| a.as_str()).collect();
    w.script.answer(
        "getMultipleAccounts",
        &json!(keys).to_string(),
        json!({"context": {"slot": 483_237_199u64}, "value": slices}),
    );
    let held: Vec<(String, u64)> = owners
        .iter()
        .cloned()
        .zip(list.iter().map(|(_, n)| *n))
        .collect();
    labels(
        &w.script,
        &held,
        &[(pool.clone(), PUMPSWAP)].into_iter().collect(),
    );
    w.script.answer("getSignaturesForAddress", "", json!([]));
    let b = read::build(&w.svc, &w.reader(), mint, &plan(20), now0())
        .await
        .unwrap();
    let d = &b.doc;
    assert_eq!(d["holders"]["source"], "getTokenLargestAccounts");
    assert_eq!(d["holders"]["complete"], false);
    assert_eq!(d["holders"]["list"][0]["kind"], "pool");
    // Copies traced: three of them (they are joined by their balances).
    assert_eq!(d["trace"]["traced"], 3);
    let e = &d["entities"]["likely"][0];
    assert_eq!(e["size"], 19);
    assert_eq!(e["estimated_pct"], 99.7);
    assert_eq!(e["links"], json!(["split"]));
    assert_eq!(
        d["entities"]["strict"][0]["size"], 1,
        "identical balances are only likely"
    );
    assert!(
        d["words"]["headline"]
            .as_str()
            .unwrap()
            .contains("about 99.7%")
    );
    assert!(
        d["words"]["notes"]
            .to_string()
            .contains("About 2000 accounts hold the same amount each")
    );
    assert_eq!(d["measures"]["gap"]["largest_entity_pct"], 99.7);
    // The coin check's entity rule fails, in the claims rules' words.
    let r = hooks::check_rule(d, 30.0).unwrap();
    assert_eq!(r["status"], "fail");
    assert_eq!(
        r["why"],
        "one entity (19 linked wallets) holds about 99.7% of the supply"
    );
    assert_eq!(schema::missing(&schema::schema(), d), Vec::<String>::new());
    dump("usqr-doc", d);
}

// ---- a synthetic chain with every link type ----

/// A transaction (json encoding): its payer first, then the SOL accounts.
fn tx(
    sig: &str,
    slot: u64,
    time: i64,
    payer: &str,
    tokens: &[(&str, i64, i64)],
    sol: &[(&str, i64, i64)],
    mint: &str,
) -> Value {
    let mut keys: Vec<String> = vec![payer.to_string()];
    for (k, _, _) in sol {
        if !keys.iter().any(|x| x == k) {
            keys.push(k.to_string());
        }
    }
    let pre: Vec<i64> = keys
        .iter()
        .map(|k| {
            sol.iter()
                .find(|(x, _, _)| x == k)
                .map_or(5_000_000, |s| s.1)
        })
        .collect();
    let post: Vec<i64> = keys
        .iter()
        .map(|k| {
            sol.iter()
                .find(|(x, _, _)| x == k)
                .map_or(5_000_000, |s| s.2)
        })
        .collect();
    let bal = |i: usize, o: &str, a: i64| json!({"accountIndex": i, "mint": mint, "owner": o, "uiTokenAmount": {"amount": a.to_string()}});
    json!({"slot": slot, "blockTime": time, "version": 0,
           "meta": {"err": null, "preBalances": pre, "postBalances": post,
                    "preTokenBalances": tokens.iter().enumerate().map(|(i, (o, a, _))| bal(i, o, *a)).collect::<Vec<_>>(),
                    "postTokenBalances": tokens.iter().enumerate().map(|(i, (o, _, b))| bal(i, o, *b)).collect::<Vec<_>>(),
                    "loadedAddresses": {"writable": [], "readonly": []}},
           "transaction": {"signatures": [sig], "message": {"accountKeys": keys}}})
}

fn sig_entry(sig: &str, slot: u64, time: i64) -> Value {
    json!({"signature": sig, "slot": slot, "err": null, "blockTime": time})
}

/// The synthetic coin: holders A–H and its creator, every link type.
struct Synth {
    mint: String,
    a: String,
    b: String,
    c: String,
    d: String,
    e: String,
    g: String,
    h: String,
    cr: String,
    f: String,
    p: String,
    /// The enumeration's accounts (as `getProgramAccountsV2` lists them).
    accounts: Vec<Value>,
}

const E12: u64 = 1_000_000_000_000;

fn synth(script: &Script, mint_n: u8, sold_a: bool) -> Synth {
    let n = |k: u8| wallet(mint_n.wrapping_add(k));
    let s = Synth {
        mint: Pubkey::new([mint_n; 32]).to_string(),
        a: n(1),
        b: n(2),
        c: n(3),
        d: n(4),
        e: n(5),
        g: n(6),
        h: n(7),
        cr: n(8),
        f: n(9),
        p: n(10),
        accounts: vec![],
    };
    let mint = s.mint.clone();
    let curve = check::bonding_curve(&mint).unwrap();
    let pool = check::canonical_pool(&mint).unwrap();
    script.answer(
        "getMultipleAccounts",
        &json!([mint, curve, pool]).to_string(),
        json!({"context": {"slot": 500}, "value": [mint_account(1_000 * E12, 6), null, owner_acct(PUMPSWAP)]}),
    );
    let ta = |w: &str| format!("ta-{w}");
    // Every account of the coin adds up to its supply (A's tokens back in
    // the pool once it sold).
    let mut holders: Vec<(String, u64)> = vec![
        (pool.clone(), if sold_a { 600 } else { 500 } * E12),
        (s.a.clone(), if sold_a { 0 } else { 100 * E12 }),
        (s.b.clone(), 90 * E12),
        (s.c.clone(), 80 * E12),
        (s.d.clone(), 70 * E12),
        (s.e.clone(), 60 * E12),
        (s.g.clone(), 50 * E12),
        (s.h.clone(), 40 * E12),
        (s.cr.clone(), 10 * E12),
    ];
    holders.retain(|(_, n)| *n > 0);
    let accounts: Vec<Value> = holders
        .iter()
        .map(|(o, n)| {
            let mut d = o.parse::<Pubkey>().unwrap().0.to_vec();
            d.extend(n.to_le_bytes());
            json!({"pubkey": addr_of(&ta(o)), "account": {"data": [b64(&d), "base64"], "owner": TOKEN_2022}})
        })
        .collect();
    script.answer(
        "getProgramAccountsV2",
        TOKEN_2022,
        json!({"context": {"slot": 501}, "value": {"accounts": accounts, "paginationKey": null}}),
    );
    let mut s = s;
    s.accounts = accounts;
    labels(
        script,
        &holders,
        &[(pool.clone(), PUMPSWAP)].into_iter().collect(),
    );
    let t0 = now0().timestamp() - 3600;
    // How each got the coin (its token account's first transaction).
    let acq: Vec<(&str, Value)> = vec![
        (
            &s.a,
            tx(
                "acqA",
                100,
                t0,
                &s.a,
                &[(&pool, 900, 800), (&s.a, 0, 100)],
                &[],
                &mint,
            ),
        ),
        (
            &s.b,
            tx(
                "acqB",
                101,
                t0 + 1,
                &s.b,
                &[(&pool, 800, 710), (&s.b, 0, 90)],
                &[],
                &mint,
            ),
        ),
        // C got it from A (A paid).
        (
            &s.c,
            tx(
                "acqC",
                102,
                t0 + 2,
                &s.a,
                &[(&s.a, 180, 100), (&s.c, 0, 80)],
                &[],
                &mint,
            ),
        ),
        // D and E bought in one slot, P paying for both.
        (
            &s.d,
            tx(
                "acqD",
                103,
                t0 + 3,
                &s.p,
                &[(&pool, 710, 640), (&s.d, 0, 70)],
                &[],
                &mint,
            ),
        ),
        (
            &s.e,
            tx(
                "acqE",
                103,
                t0 + 3,
                &s.p,
                &[(&pool, 640, 580), (&s.e, 0, 60)],
                &[],
                &mint,
            ),
        ),
        // G and H in one transaction (G paid).
        (
            &s.g,
            tx(
                "acqGH",
                104,
                t0 + 4,
                &s.g,
                &[(&pool, 580, 490), (&s.g, 0, 50), (&s.h, 0, 40)],
                &[],
                &mint,
            ),
        ),
        (
            &s.h,
            tx(
                "acqGH",
                104,
                t0 + 4,
                &s.g,
                &[(&pool, 580, 490), (&s.g, 0, 50), (&s.h, 0, 40)],
                &[],
                &mint,
            ),
        ),
        (
            &s.cr,
            tx(
                "acqCR",
                99,
                t0 - 1,
                &s.cr,
                &[(&pool, 1000, 900), (&s.cr, 0, 10)],
                &[],
                &mint,
            ),
        ),
    ];
    for (w, t) in &acq {
        let sig = t["transaction"]["signatures"][0]
            .as_str()
            .unwrap()
            .to_string();
        let slot = t["slot"].as_u64().unwrap();
        script.answer(
            "getSignaturesForAddress",
            &addr_of(&ta(w)),
            json!([sig_entry(&sig, slot, t0)]),
        );
        script.answer("getTransaction", &sig, t.clone());
    }
    // First SOL: A and B from F within an hour; D from the creator.
    let fund = |sig: &str, from: &str, to: &str, time: i64| {
        tx(
            sig,
            50,
            time,
            from,
            &[],
            &[
                (from, 50_000_000_000, 40_000_000_000),
                (to, 0, 9_999_995_000),
            ],
            &mint,
        )
    };
    for (w, f) in [
        (&s.a, fund("fundA", &s.f, &s.a, t0 - 7200)),
        (&s.b, fund("fundB", &s.f, &s.b, t0 - 5400)),
        (&s.d, fund("fundD", &s.cr, &s.d, t0 - 600)),
    ] {
        let sig = f["transaction"]["signatures"][0]
            .as_str()
            .unwrap()
            .to_string();
        script.answer(
            "getSignaturesForAddress",
            w,
            json!([sig_entry("later", 200, t0), sig_entry(&sig, 50, t0 - 7200)]),
        );
        script.answer("getTransaction", &sig, f);
    }
    // Everyone else: no history to read; F and P: a few transactions.
    script.answer("getSignaturesForAddress", "", json!([]));
    for x in [&s.f, &s.p] {
        script.answer(
            "getSignaturesForAddress",
            x,
            json!([sig_entry("x1", 1, t0), sig_entry("x2", 2, t0 - 99_999)]),
        );
    }
    s
}

/// A made-up token account's address for a name.
fn addr_of(name: &str) -> String {
    let h = blake3::hash(name.as_bytes());
    bs58::encode(h.as_bytes()).into_string()
}

fn link_set(d: &Value) -> HashSet<(String, String, String, String)> {
    d["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            let (a, b) = (l["a"].as_str().unwrap(), l["b"].as_str().unwrap());
            let (x, y) = if a <= b { (a, b) } else { (b, a) };
            (
                x.to_string(),
                y.to_string(),
                l["type"].as_str().unwrap().to_string(),
                l["strength"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn has(
    set: &HashSet<(String, String, String, String)>,
    a: &str,
    b: &str,
    t: &str,
    s: &str,
) -> bool {
    let (x, y) = if a <= b { (a, b) } else { (b, a) };
    set.contains(&(x.to_string(), y.to_string(), t.to_string(), s.to_string()))
}

fn sizes(d: &Value, view: &str) -> Vec<u64> {
    d["entities"][view]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["size"].as_u64().unwrap())
        .collect()
}

#[tokio::test]
async fn every_link_type_is_read_from_the_chain_and_joins_entities() {
    let Some(w) = world().await else { return };
    let s = synth(&w.script, 10, false);
    w.creator(&s.mint, &s.cr).await;
    let b = read::build(&w.svc, &w.reader(), &s.mint, &plan(20), now0())
        .await
        .unwrap();
    let d = &b.doc;
    let l = link_set(d);
    assert!(has(&l, &s.a, &s.b, "common_funder", "likely"), "{l:?}");
    assert!(has(&l, &s.a, &s.c, "token_transfer", "certain"));
    assert!(has(&l, &s.a, &s.c, "fee_payer", "certain"));
    assert!(has(&l, &s.d, &s.e, "fee_payer", "likely"));
    assert!(has(&l, &s.d, &s.e, "bundle", "likely"));
    assert!(has(&l, &s.g, &s.h, "bundle", "certain"));
    assert!(has(&l, &s.g, &s.h, "fee_payer", "certain"));
    assert!(has(&l, &s.cr, &s.d, "creator", "certain"));
    // The creator is a holder too, with no link of its own but D.
    assert!(
        d["holders"]["list"]
            .as_array()
            .unwrap()
            .iter()
            .any(|h| h["role"] == "creator")
    );
    // Strict: A+C, D with the creator, G+H; likely: A+B+C, D+E (+ creator), G+H.
    let strict = &d["entities"]["strict"];
    assert_eq!(strict[0]["wallets"], json!([s.a, s.c]));
    assert_eq!(sizes(d, "likely")[..3], [3, 3, 2]);
    let likely = &d["entities"]["likely"];
    assert_eq!(likely[0]["wallets"], json!([s.a, s.b, s.c]));
    assert_eq!(likely[0]["pct"], 27.0);
    assert_eq!(likely[1]["creator"], true);
    assert_eq!(d["measures"]["gap"]["largest_wallet_pct"], 10.0);
    assert_eq!(d["measures"]["gap"]["largest_entity_pct"], 27.0);
    assert_eq!(d["measures"]["strict"]["top1_pct"], 18.0);
    assert_eq!(d["set_aside"]["by_kind"]["pool"], 50.0);
    assert_eq!(d["measures"]["coverage"]["listed_pct"], 100.0);
    // The third wallets were checked (neither acts for many people).
    assert_eq!(d["services"], json!([]));
    let checked: Vec<String> = w
        .script
        .calls("getSignaturesForAddress")
        .iter()
        .filter_map(|p| p[0].as_str().map(String::from))
        .collect();
    assert!(checked.contains(&s.f) && checked.contains(&s.p));
    // Funders are kept: a second map reads no wallet's history again.
    let fund_reads = checked.iter().filter(|x| **x == s.a).count();
    let _ = read::build(&w.svc, &w.reader(), &s.mint, &plan(20), now0())
        .await
        .unwrap();
    let again = w
        .script
        .calls("getSignaturesForAddress")
        .iter()
        .filter(|p| p[0].as_str() == Some(s.a.as_str()))
        .count();
    assert_eq!(again, fund_reads, "A's funding came from the kept funders");
    let f = store::funders(w.pg(), std::slice::from_ref(&s.a))
        .await
        .unwrap();
    assert_eq!(f[&s.a].funder.as_deref(), Some(s.f.as_str()));
    no_full_wallets(d, "synthetic");
    assert_eq!(schema::missing(&schema::schema(), d), Vec::<String>::new());
}

#[tokio::test]
async fn reads_stop_at_the_budget_and_the_days_allowance() {
    let Some(w) = world().await else { return };
    let s = synth(&w.script, 30, false);
    // A budget for the base reads and two holders.
    let mut p = plan(20);
    p.max_reads = 3 + 8;
    let b = read::build(&w.svc, &w.reader(), &s.mint, &p, now0())
        .await
        .unwrap();
    assert_eq!(b.doc["trace"]["budget_stopped"], true);
    assert!(b.doc["trace"]["traced"].as_u64().unwrap() <= 2);
    assert!(b.reads as i64 <= p.max_reads);
    assert!(b.doc["words"]["notes"].to_string().contains("read budget"));
    // The map's own daily credits: none left, nothing read.
    let mut p = plan(20);
    p.daily_credits = 0;
    let before = w.calls("getMultipleAccounts");
    let e = read::build(&w.svc, &w.reader(), &s.mint, &p, now0()).await;
    assert!(matches!(e, Err(read::BuildError::Cap)));
    assert_eq!(w.calls("getMultipleAccounts"), before);
    // The chain watch's credits: a reader at its cap pauses.
    let tight = Reader::new(Source::Script(w.script.clone()), w.pg().clone(), 0);
    let e = read::build(&w.svc, &tight, &s.mint, &plan(20), now0()).await;
    assert!(matches!(e, Err(read::BuildError::Paused)));
}

#[tokio::test]
async fn reads_that_fail_or_dont_fit_never_become_facts() {
    let Some(w) = world().await else { return };
    // An enumeration answer without its context: the slot is read on its
    // own, never taken as 0 (review F2).
    let s = synth(&w.script, 170, false);
    w.script.answer(
        "getProgramAccountsV2",
        TOKEN_2022,
        json!({"accounts": s.accounts, "paginationKey": null}),
    );
    let e = read::build(&w.svc, &w.reader(), &s.mint, &plan(20), now0()).await;
    assert!(
        matches!(e, Err(read::BuildError::Failed(_))),
        "no slot, no map: {:?}",
        e.map(|b| b.slot)
    );
    w.script.answer("getSlot", "", json!(777_000u64));
    let b = read::build(&w.svc, &w.reader(), &s.mint, &plan(20), now0())
        .await
        .unwrap();
    assert_eq!((b.slot, b.doc["slot"].as_u64()), (777_000, Some(777_000)));
    assert!(
        b.doc["reads"]["evidence"]
            .to_string()
            .contains("the slot the holders were read at")
    );

    // A funding transaction the node answers `null` for: unread, and
    // nothing kept for the wallet (review F13).
    let s = synth(&w.script, 190, false);
    w.script.answer("getTransaction", "fundA", Value::Null);
    let b = read::build(&w.svc, &w.reader(), &s.mint, &plan(20), now0())
        .await
        .unwrap();
    let a = b.doc["holders"]["list"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["wallet"] == s.a.as_str())
        .unwrap()
        .clone();
    assert_eq!(a["funding"]["state"], "unread", "{a}");
    assert!(
        store::funders(w.pg(), std::slice::from_ref(&s.a))
            .await
            .unwrap()
            .is_empty(),
        "an unread funding is never kept as `none`"
    );
    // B's funding read fine and is kept.
    assert_eq!(
        store::funders(w.pg(), std::slice::from_ref(&s.b))
            .await
            .unwrap()[&s.b]
            .state,
        "known"
    );

    // The labels read fails: the build fails rather than count pools and
    // programs as people (review F17). A holder set whose labels read has
    // no scripted answer.
    let s = synth(&w.script, 210, false);
    let fewer: Vec<Value> = s.accounts[..s.accounts.len() - 1].to_vec();
    w.script.answer(
        "getProgramAccountsV2",
        TOKEN_2022,
        json!({"context": {"slot": 501}, "value": {"accounts": fewer, "paginationKey": null}}),
    );
    let e = read::build(&w.svc, &w.reader(), &s.mint, &plan(20), now0()).await;
    assert!(
        matches!(e, Err(read::BuildError::Failed(_))),
        "{:?}",
        e.map(|b| b.doc["holders"]["classified"].clone())
    );

    // A token account's address (owned by the token program, but not a
    // mint): not a token (review F14), though listing "its" holders would
    // answer (none) and its owner's bytes would read as a supply.
    w.script.answer(
        "getProgramAccountsV2",
        TOKEN_2022,
        json!({"context": {"slot": 501}, "value": {"accounts": [], "paginationKey": null}}),
    );
    let ta = addr(230);
    let curve = check::bonding_curve(&ta).unwrap();
    let pool = check::canonical_pool(&ta).unwrap();
    let mut d = wallet(231).parse::<Pubkey>().unwrap().0.to_vec();
    d.splice(0..0, Pubkey::new([232; 32]).0);
    d.extend(5u64.to_le_bytes());
    d.resize(170, 0);
    d[45] = 1;
    d[165] = 2;
    w.script.answer(
        "getMultipleAccounts",
        &json!([ta, curve, pool]).to_string(),
        json!({"context": {"slot": 9}, "value": [
            {"data": [b64(&d), "base64"], "owner": TOKEN_2022, "lamports": 1, "executable": false},
            null, null]}),
    );
    let e = read::build(&w.svc, &w.reader(), &ta, &plan(20), now0()).await;
    assert!(
        matches!(e, Err(read::BuildError::NotToken)),
        "{:?}",
        e.map(|b| b.doc["supply"].clone())
    );
}

/// Whether `hash` (hex) is a stored answer, and its bytes.
async fn kept(w: &World, hash: &str) -> Option<Vec<u8>> {
    let b: Vec<u8> = (0..hash.len() / 2)
        .map(|i| u8::from_str_radix(&hash[i * 2..i * 2 + 2], 16).unwrap())
        .collect();
    let h: [u8; 32] = b.try_into().ok()?;
    w.svc.store.evidence.read(&h).await.ok()
}

/// The evidence entries a document cites whose `what` starts with `what`.
fn cited<'a>(d: &'a Value, what: &str) -> Vec<&'a Value> {
    d["reads"]["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["what"].as_str().unwrap_or("").starts_with(what))
        .collect()
}

#[tokio::test]
async fn third_wallets_are_checked_before_shared_reads_and_a_refresh_keeps_the_earlier_ones() {
    let Some(w) = world().await else { return };
    let s = synth(&w.script, 240, false);
    let t0 = now0().timestamp() - 3600;
    // A's and B's accounts share eight more transactions (none read yet).
    let shared_sigs: Vec<String> = (1..=8).map(|i| format!("sh240-{i}")).collect();
    for (who, acq, slot) in [(&s.a, "acqA", 100), (&s.b, "acqB", 101)] {
        let mut l: Vec<Value> = shared_sigs
            .iter()
            .map(|x| sig_entry(x, 200, t0 + 60))
            .collect();
        l.push(sig_entry(acq, slot, t0));
        w.script.answer(
            "getSignaturesForAddress",
            &addr_of(&format!("ta-{who}")),
            json!(l),
        );
    }
    for x in &shared_sigs {
        w.script.answer(
            "getTransaction",
            x,
            tx(x, 200, t0 + 60, &s.a, &[], &[], &s.mint),
        );
    }
    // The base reads (3) and the traces (27) fit, then eight more: as many
    // as the shared transactions would take. F and P (each joining two
    // holders) still get their checks: the reads are kept back for them
    // (review F3).
    let mut p = plan(20);
    p.max_reads = 30 + 8;
    let b = read::build(&w.svc, &w.reader(), &s.mint, &p, now0())
        .await
        .unwrap();
    let checked: Vec<String> = w
        .script
        .calls("getSignaturesForAddress")
        .iter()
        .filter_map(|p| p[0].as_str().map(String::from))
        .collect();
    assert!(
        checked.contains(&s.f) && checked.contains(&s.p),
        "the third wallets were checked"
    );
    assert!(b.doc["trace"]["shared_read"].as_u64().unwrap() >= 6);
    assert!(b.reads as i64 <= p.max_reads);
    // Their checks are kept and cited (review F9).
    let vias = cited(&b.doc, "a third wallet's latest signatures");
    assert_eq!(vias.len(), 2, "{}", b.doc["reads"]["evidence"]);
    for e in &vias {
        assert!(kept(&w, e["hash"].as_str().unwrap()).await.is_some());
    }

    // A refresh of that map whose earlier map found F acting for many
    // people: F is still a service (no link through it), even with no read
    // left to check it and a recent check saying otherwise.
    let mut earlier = b.doc.clone();
    let h = "ab".repeat(32);
    earlier["services"] =
        json!([{"wallet": s.f, "transactions": 1000, "span_s": 700, "evidence": h}]);
    earlier["stage"] = json!("15m");
    let mut p = plan(20);
    p.stage = "1h".into();
    p.reuse = Some(earlier);
    p.new_trace = 0;
    p.max_reads = 3;
    let r = read::build(&w.svc, &w.reader(), &s.mint, &p, now0())
        .await
        .unwrap();
    assert_eq!(
        r.doc["services"][0]["wallet"],
        s.f.as_str(),
        "{}",
        r.doc["services"]
    );
    assert!(
        !r.doc["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["via"] == s.f.as_str()),
        "no link through a wallet acting for many people"
    );
    assert!(
        cited(
            &r.doc,
            "a third wallet's latest signatures (does it act for many people?) (read before)"
        )
        .iter()
        .any(|e| e["hash"] == h.as_str())
    );
    // The reused traces cite what showed them in the earlier map.
    assert!(
        !cited(
            &r.doc,
            "a holder's first transaction with the coin (read for the 15m map)"
        )
        .is_empty()
    );
}

#[tokio::test]
async fn lists_that_decide_busy_or_none_are_kept_and_cited_again() {
    let Some(w) = world().await else { return };
    let s = synth(&w.script, 250, false);
    // E's account has more than a thousand transactions: busy.
    let full: Vec<Value> = (0..1000)
        .map(|i| sig_entry(&format!("e250-{i}"), 300 + i, now0().timestamp() - i as i64))
        .collect();
    w.script.answer(
        "getSignaturesForAddress",
        &addr_of(&format!("ta-{}", s.e)),
        json!(full),
    );
    let b = read::build(&w.svc, &w.reader(), &s.mint, &plan(20), now0())
        .await
        .unwrap();
    let busy = cited(
        &b.doc,
        "a holder's token account's signatures (more than 1,000",
    );
    assert_eq!(busy.len(), 1, "{}", b.doc["reads"]["evidence"]);
    let bytes = kept(&w, busy[0]["hash"].as_str().unwrap()).await.unwrap();
    assert!(!bytes.is_empty());
    // C, E, G, H and the creator: no history, so no funding (each list kept).
    let none = cited(
        &b.doc,
        "a holder's wallet's signatures (no successful transaction)",
    );
    assert_eq!(none.len(), 5, "{}", b.doc["reads"]["evidence"]);
    let f = store::funders(w.pg(), std::slice::from_ref(&s.c))
        .await
        .unwrap();
    assert_eq!(f[&s.c].state, "none");
    assert!(f[&s.c].evidence.is_some(), "the state keeps what showed it");
    // A second map uses the kept states and cites what showed them (the
    // five empty lists are one stored answer, cited once).
    let hash: String = f[&s.c]
        .evidence
        .as_ref()
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let b2 = read::build(&w.svc, &w.reader(), &s.mint, &plan(20), now0())
        .await
        .unwrap();
    let again = cited(&b2.doc, "a holder's wallet's signatures (read before)");
    assert!(
        again.iter().any(|e| e["hash"] == hash.as_str()),
        "{again:?}"
    );
}

#[tokio::test]
async fn a_holders_first_transaction_another_holder_shares_is_read_for_their_link() {
    let Some(w) = world().await else { return };
    let s = synth(&w.script, 26, false);
    let pool = check::canonical_pool(&s.mint).unwrap();
    let t0 = now0().timestamp() - 3600;
    // E's first transaction: B (who had the coin already) bought in it too.
    let acq_e = tx(
        "acqE",
        103,
        t0 + 3,
        &s.p,
        &[(&pool, 640, 570), (&s.e, 0, 60), (&s.b, 90, 100)],
        &[],
        &s.mint,
    );
    w.script.answer("getTransaction", "acqE", acq_e);
    w.script.answer(
        "getSignaturesForAddress",
        &addr_of(&format!("ta-{}", s.b)),
        json!([
            sig_entry("acqE", 103, t0 + 3),
            sig_entry("acqB", 101, t0 + 1)
        ]),
    );
    let before = w.script.calls("getTransaction").len();
    let b = read::build(&w.svc, &w.reader(), &s.mint, &plan(20), now0())
        .await
        .unwrap();
    let l = link_set(&b.doc);
    assert!(has(&l, &s.b, &s.e, "bundle", "certain"), "{l:?}");
    // Read once, as E's first transaction (review F11).
    let reads_of_e = w.script.calls("getTransaction")[before..]
        .iter()
        .filter(|p| p[0] == "acqE")
        .count();
    assert_eq!(reads_of_e, 1);
    assert!(
        b.doc["trace"]["shared"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["tx"] == "acqE")
    );
}

// ---- serving: cache, caps, the public/keyed rule ----

#[tokio::test]
async fn maps_are_cached_per_token_and_capped_per_visitor_and_key() {
    let Some(w) = world().await else { return };
    let s = synth(&w.script, 40, false);
    let ask = |who: Who, depth: Option<usize>| Ask {
        at: At::Latest,
        depth,
        build: true,
        who,
    };
    let v = Who::Visitor("1.2.3.4".into());
    let Answer::Ready(d1) = serve::get(&w.svc, &w.c, &s.mint, ask(v.clone(), None))
        .await
        .unwrap()
    else {
        panic!("built")
    };
    let enumerations = w.calls("getProgramAccountsV2");
    let Answer::Ready(d2) = serve::get(&w.svc, &w.c, &s.mint, ask(v.clone(), None))
        .await
        .unwrap()
    else {
        panic!("cached")
    };
    assert_eq!(d1.id, d2.id, "the same map, from the cache");
    assert_eq!(
        w.calls("getProgramAccountsV2"),
        enumerations,
        "nothing read again"
    );
    assert_eq!(d1.stage, "demand");
    // Deeper than the public depth needs a key; past the most, refused.
    let e = serve::get(&w.svc, &w.c, &s.mint, ask(v.clone(), Some(30)))
        .await
        .unwrap_err();
    assert!(matches!(e, OwnError::KeyNeeded { max: 20 }));
    let e = serve::get(&w.svc, &w.c, &s.mint, ask(Who::Owner, Some(80)))
        .await
        .unwrap_err();
    assert!(matches!(e, OwnError::TooDeep { max: 50 }));
    // A key may go deeper: a new map (the cached one isn't as deep).
    let Answer::Ready(d3) = serve::get(
        &w.svc,
        &w.c,
        &s.mint,
        ask(Who::Key("dev.1".into()), Some(30)),
    )
    .await
    .unwrap() else {
        panic!("built deeper")
    };
    assert_eq!(d3.depth, 30);
    // A stored stage that isn't there.
    let e = serve::get(
        &w.svc,
        &w.c,
        &s.mint,
        Ask {
            at: At::Stage("15m".into()),
            depth: None,
            build: true,
            who: v.clone(),
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(e, OwnError::NotFound(_)));
    // The visitor's cap: one new map in 10 minutes.
    w.set("per_visitor", json!(1)).await;
    let other = synth(&w.script, 60, false);
    let v2 = Who::Visitor("9.9.9.9".into());
    assert!(
        serve::get(&w.svc, &w.c, &other.mint, ask(v2.clone(), None))
            .await
            .is_ok()
    );
    let third = synth(&w.script, 80, false);
    let e = serve::get(&w.svc, &w.c, &third.mint, ask(v2.clone(), None))
        .await
        .unwrap_err();
    assert!(matches!(e, OwnError::Visitor { .. }), "{e:?}");
    // A key's daily cap.
    w.set("per_key_per_day", json!(0)).await;
    let e = serve::get(
        &w.svc,
        &w.c,
        &third.mint,
        ask(Who::Key("dev.2".into()), None),
    )
    .await
    .unwrap_err();
    assert!(matches!(e, OwnError::KeyCap { .. }), "{e:?}");
    // The site's daily cap (the owner isn't counted).
    w.set("demand_per_day", json!(0)).await;
    let e = serve::get(
        &w.svc,
        &w.c,
        &third.mint,
        ask(Who::Visitor("5.5.5.5".into()), None),
    )
    .await
    .unwrap_err();
    assert!(matches!(e, OwnError::DayCap { .. }));
    assert!(
        serve::get(&w.svc, &w.c, &third.mint, ask(Who::Owner, None))
            .await
            .is_ok()
    );
    // MATRIOSHKA's own coin is refused.
    let e = serve::get(&w.svc, &w.c, &w.c.cfg.mint, ask(Who::Owner, None))
        .await
        .unwrap_err();
    assert!(matches!(e, OwnError::Own));
}

#[tokio::test]
async fn the_api_is_public_for_one_map_and_keyed_for_deeper_or_bulk() {
    let Some(w) = world().await else { return };
    let s = synth(&w.script, 90, false);
    let (st, v) = w.get("/api/v1/ownership/schema.json", None).await;
    assert_eq!(st, 200);
    assert_eq!(v["$id"], schema::ID);
    let (st, v) = w.get(&format!("/api/v1/ownership/{}", s.mint), None).await;
    assert_eq!(st, 200, "{v}");
    dump("synthetic-api", &v);
    assert_eq!(v["format"], "ownership/1");
    assert_eq!(v["sources"], json!(["solana"]));
    assert_eq!(v["check"]["rule"], hooks::RULE);
    assert_eq!(v["check"]["status"], "pass");
    // One view only when asked.
    let (_, v) = w
        .get(&format!("/api/v1/ownership/{}?view=strict", s.mint), None)
        .await;
    assert!(v["entities"]["likely"].is_null() && v["entities"]["strict"].is_array());
    let (st, v) = w
        .get(&format!("/api/v1/ownership/{}?depth=30", s.mint), None)
        .await;
    assert_eq!((st, v["code"].as_str()), (401, Some("key_needed")));
    let (st, _) = w
        .get(
            &format!("/api/v1/ownership/{}?depth=30", s.mint),
            Some(OWNER),
        )
        .await;
    assert_eq!(st, 200);
    let (st, v) = w
        .get(&format!("/api/v1/ownership?mints={}", s.mint), None)
        .await;
    assert_eq!((st, v["code"].as_str()), (401, Some("key_needed")));
    let (st, v) = w
        .get(
            &format!("/api/v1/ownership?mints={},{}", s.mint, addr(77)),
            Some(OWNER),
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(v["count"], 1);
    assert_eq!(v["missing"][0]["error"], "not_found");
    // A visitor's answer may sit in a shared cache; a key's, an agent's or
    // the owner's never does, and every answer varies by Authorization
    // (review F6).
    let one = format!("/api/v1/ownership/{}", s.mint);
    let (st, cc, vary) = w.caching(&one, None).await;
    assert_eq!((st, cc.as_str()), (200, "public, max-age=60"));
    assert!(vary.eq_ignore_ascii_case("authorization"), "{vary}");
    let (st, cc, vary) = w.caching(&format!("{one}?depth=30"), Some(OWNER)).await;
    assert_eq!((st, cc.as_str()), (200, "private, max-age=60"));
    assert!(vary.eq_ignore_ascii_case("authorization"));
    let (st, cc, _) = w
        .caching(&format!("/api/v1/ownership?mints={}", s.mint), Some(OWNER))
        .await;
    assert_eq!((st, cc.as_str()), (200, "private, max-age=60"));
    // An agent's token goes deeper, as the CLI says (review F23); an
    // unknown one is a visitor. `/api/v1` allows a visitor 10 requests in a
    // second, and agent tokens count there as visitors: a new second first,
    // so the requests above (when they answer fast) don't run it out.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let made = w
        .svc
        .run(
            &mb_service::agent::Actor::Owner,
            "keys.create",
            &json!({"name": "ownership-reader", "scope": "read"}),
        )
        .await
        .unwrap();
    let agent = made["token"].as_str().unwrap().to_string();
    let (st, v) = w.get(&format!("{one}?depth=30"), Some(&agent)).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["depth"], 30);
    let (st, cc, _) = w.caching(&format!("{one}?depth=30"), Some(&agent)).await;
    assert_eq!((st, cc.as_str()), (200, "private, max-age=60"));
    let (st, _) = w
        .get(&format!("/api/v1/ownership?mints={}", s.mint), Some(&agent))
        .await;
    assert_eq!(st, 200);
    let (st, v) = w.get(&format!("{one}?depth=30"), Some("mba_unknown")).await;
    assert_eq!((st, v["code"].as_str()), (401, Some("key_needed")));
    let (st, v) = w.get("/api/v1/ownership/not-an-address", None).await;
    assert_eq!((st, v["code"].as_str()), (400, Some("bad_address")));
    // The site's route, stored only: a coin with no map says so.
    let (st, _) = w
        .get(
            &format!("/api/community/ownership/{}?stored=1", addr(78)),
            None,
        )
        .await;
    assert_eq!(st, 404);
    let (st, v) = w
        .get(
            &format!("/api/community/ownership/{}?stored=1", s.mint),
            None,
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(v["stored"]["stage"], "demand");
    // MCP: the tool is listed and answers.
    let rpc = |m: Value| {
        let h = w.http.clone();
        let u = format!("{}/mcp", w.url);
        async move {
            h.post(u)
                .json(&m)
                .send()
                .await
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()
        }
    };
    let list = rpc(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).await;
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(names.contains(&"ownership"), "{names:?}");
    let r = rpc(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                       "params": {"name": "ownership", "arguments": {"mint": s.mint, "view": "likely"}}}))
    .await;
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert_eq!(r["result"]["structuredContent"]["format"], "ownership/1");
    let r = rpc(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
                       "params": {"name": "ownership", "arguments": {"mint": s.mint, "depth": 40}}}))
    .await;
    assert_eq!(r["result"]["isError"], true);
}

#[tokio::test]
async fn builds_run_on_the_main_pool_and_stored_maps_read_on_the_public_one() {
    let Some(w) = world().await else { return };
    let s = synth(&w.script, 120, false);
    // A pool that can only read (as the public reads' pool should only be
    // used): any write on it fails.
    let opts = (*w.pg().connect_options()).clone();
    let ro_pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET default_transaction_read_only = on")
                    .execute(conn)
                    .await?;
                Ok(())
            })
        })
        .connect_lazy_with(opts);
    let mut ro = w.svc.clone();
    ro.store.pg = ro_pool;
    let ask = || Ask {
        at: At::Latest,
        depth: None,
        build: true,
        who: Who::Visitor("7.7.7.7".into()),
    };
    // The build (its counts, reads' allowance, evidence and the stored map)
    // runs on the main pool (review F10).
    let a = serve::get_with(&ro, &w.svc, &w.c, &s.mint, ask())
        .await
        .unwrap();
    let Answer::Ready(d1) = a else {
        panic!("built")
    };
    // The stored map then reads on the public pool alone.
    let Answer::Ready(d2) = serve::get_with(&ro, &ro, &w.c, &s.mint, ask())
        .await
        .unwrap()
    else {
        panic!("stored")
    };
    assert_eq!(d1.id, d2.id);
}

#[tokio::test]
async fn an_asker_is_charged_only_for_a_build_that_starts() {
    let Some(w) = world().await else { return };
    let day = now0().date_naive();
    let count = |kind: &'static str| {
        let pg = w.pg().clone();
        async move {
            mb_store::community_narratives::outside_count(&pg, day, kind)
                .await
                .unwrap()
        }
    };
    // Another request takes the site's last new map the moment this key is
    // counted (a trigger stands in for it).
    sqlx::raw_sql(
        "CREATE FUNCTION own_race() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
           IF NEW.kind LIKE 'ownership.key.%' AND NEW.n > OLD.n THEN
             UPDATE community_outside_reads SET n = 1000000
             WHERE day = NEW.day AND kind = 'ownership.demand';
           END IF;
           RETURN NEW;
         END $$;
         CREATE TRIGGER own_race AFTER UPDATE ON community_outside_reads
           FOR EACH ROW EXECUTE FUNCTION own_race();",
    )
    .execute(w.pg())
    .await
    .unwrap();
    // The site has built maps today already (its count exists).
    mb_store::community_narratives::outside_spend(w.pg(), day, "ownership.demand", 2, i64::MAX)
        .await
        .unwrap();
    let s = synth(&w.script, 140, false);
    let ask = |who: Who| Ask {
        at: At::Latest,
        depth: None,
        build: true,
        who,
    };
    // The site's count and the build come first: the key is charged for the
    // map it got, not for one refused after it was counted (review F8).
    let a = serve::get(&w.svc, &w.c, &s.mint, ask(Who::Key("dev.race".into()))).await;
    assert!(matches!(a, Ok(Answer::Ready(_))), "{a:?}");
    assert_eq!(count("ownership.key.dev.race").await, 1);
    // A key at its cap: refused, and the site's count given back.
    sqlx::raw_sql(
        "DROP TRIGGER own_race ON community_outside_reads;
         UPDATE community_outside_reads SET n = 5 WHERE kind = 'ownership.demand';",
    )
    .execute(w.pg())
    .await
    .unwrap();
    w.set("per_key_per_day", json!(1)).await;
    let other = synth(&w.script, 145, false);
    let e = serve::get(&w.svc, &w.c, &other.mint, ask(Who::Key("dev.race".into()))).await;
    assert!(matches!(e, Err(OwnError::KeyCap { .. })), "{e:?}");
    assert_eq!(count("ownership.demand").await, 5);
    assert!(!w.c.ownership.builds.is_building(&other.mint));
    // A visitor out of new maps: the same.
    w.set("per_visitor", json!(0)).await;
    let e = serve::get(
        &w.svc,
        &w.c,
        &other.mint,
        ask(Who::Visitor("6.6.6.6".into())),
    )
    .await;
    assert!(matches!(e, Err(OwnError::Visitor { .. })), "{e:?}");
    assert_eq!(count("ownership.demand").await, 5);
}

// ---- graduates' snapshots ----

async fn graduate(w: &World, mint: &str, pool: &str, at: DateTime<Utc>) {
    mb_store::community::insert_graduation(
        w.pg(),
        &mb_store::community::NewGraduation {
            pool: pool.into(),
            mint: mint.into(),
            signature: format!("sig-{pool}"),
            slot: 1,
            graduated_at: at,
            seen_at: at,
            symbol: Some("OWN".into()),
            name: None,
            decimals: Some(6),
            base_raw: 1,
            quote_raw: 85_000_000_000,
            base_vault: addr(150),
            quote_vault: addr(151),
            lp_mint: addr(152),
            evidence: None,
            mint_facts: json!({}),
            mint_evidence: None,
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn graduates_get_snapshots_with_changes_and_feed_events() {
    let Some(w) = world().await else { return };
    let s = synth(&w.script, 110, false);
    let pool = check::canonical_pool(&s.mint).unwrap();
    w.creator(&s.mint, &s.cr).await;
    graduate(&w, &s.mint, &pool, now0() - Span::minutes(20)).await;
    let r = w.reader();
    let n = job::pass(&w.svc, &w.c, &r, now0()).await.unwrap();
    assert_eq!(n, 1);
    let d15 = store::by_stage(w.pg(), &s.mint, "15m")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(d15.pool.as_deref(), Some(pool.as_str()));
    assert_eq!(d15.depth, 20);
    // Not again.
    assert_eq!(job::pass(&w.svc, &w.c, &r, now0()).await.unwrap(), 0);
    let ev: Vec<(String, Value)> =
        sqlx::query_as("SELECT kind, body FROM community_fast_events ORDER BY id")
            .fetch_all(w.pg())
            .await
            .unwrap();
    let (kind, body) = ev.iter().find(|(k, _)| k == "ownership").unwrap();
    assert_eq!(kind, "ownership");
    assert_eq!(body["stage"], "15m");
    assert_eq!(body["measures"]["largest_entity_pct"], 27.0);
    let text = body.to_string();
    for full in [&s.a, &s.b, &s.c] {
        assert!(!text.contains(full.as_str()), "the event shortens wallets");
    }
    // An hour on: A sold everything. The refresh reads no traced holder again.
    let s2 = synth(&w.script, 110, true);
    assert_eq!(s2.mint, s.mint);
    let txs = w.calls("getTransaction");
    let later = now0() + Span::minutes(50);
    assert_eq!(job::pass(&w.svc, &w.c, &r, later).await.unwrap(), 1);
    assert_eq!(
        w.calls("getTransaction"),
        txs,
        "traces reused from the 15-minute map"
    );
    let d1h = store::by_stage(w.pg(), &s.mint, "1h")
        .await
        .unwrap()
        .unwrap();
    let ch = &d1h.doc["changes"];
    assert_eq!(ch["since"]["stage"], "15m");
    assert_eq!(ch["sold"], 1, "{ch}");
    assert!(
        ch["words"][0]
            .as_str()
            .unwrap()
            .contains("sold or sent elsewhere 10% of the supply")
    );
    // With A gone, B and C have no link left between them (A joined them);
    // D, E and the creator stay one entity.
    assert_eq!(
        d1h.doc["entities"]["likely"][0]["wallets"],
        json!([s.d, s.e, s.cr])
    );
    let evs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM community_fast_events WHERE kind = 'ownership'")
            .fetch_one(w.pg())
            .await
            .unwrap();
    assert_eq!(evs, 2);
}

#[tokio::test]
async fn graduates_that_keep_failing_never_hold_back_newer_ones() {
    let Some(w) = world().await else { return };
    let r = w.reader();
    // Six graduates whose maps fail (Solana has nothing scripted for them),
    // older than a seventh that maps fine; all due their 15-minute map.
    for i in 0..6u8 {
        graduate(
            &w,
            &addr(160 + i),
            &addr(170 + i),
            now0() - Span::minutes(40) + Span::seconds(i as i64),
        )
        .await;
    }
    let s = synth(&w.script, 180, false);
    let pool = check::canonical_pool(&s.mint).unwrap();
    graduate(&w, &s.mint, &pool, now0() - Span::minutes(30)).await;
    // Three passes: the six fail three times each and are given up.
    for _ in 0..job::TRIES {
        assert_eq!(job::pass(&w.svc, &w.c, &r, now0()).await.unwrap(), 0);
    }
    // The next pass reaches the seventh (review F12).
    assert_eq!(job::pass(&w.svc, &w.c, &r, now0()).await.unwrap(), 1);
    assert!(
        store::by_stage(w.pg(), &s.mint, "15m")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn a_refresh_with_no_fifteen_minute_map_traces_as_it_would_have() {
    let Some(w) = world().await else { return };
    let s = synth(&w.script, 225, false);
    let pool = check::canonical_pool(&s.mint).unwrap();
    let r = w.reader();
    let at = now0() - Span::minutes(5);
    graduate(&w, &s.mint, &pool, at).await;
    // The graduation snapshot (holders, no tracing)...
    assert_eq!(job::pass(&w.svc, &w.c, &r, now0()).await.unwrap(), 1);
    // ...then no 15-minute map (missed), and the hour's refresh.
    let later = at + Span::minutes(70);
    assert_eq!(job::pass(&w.svc, &w.c, &r, later).await.unwrap(), 1);
    let d = store::by_stage(w.pg(), &s.mint, "1h")
        .await
        .unwrap()
        .unwrap();
    // Every person holder (eight) traced, not three (review F19).
    assert_eq!(d.traced, 8, "{}", d.doc["trace"]);
    assert_eq!(d.doc["trace"]["budget_stopped"], false);
    assert_eq!(d.doc["reads"]["budget"], 100);
    assert_eq!(d.doc["changes"]["since"]["stage"], "graduation");
}

// ---- Ask, the hooks ----

#[tokio::test]
async fn ask_reads_a_map_with_shortened_wallets_and_draws_its_bubble_map() {
    let Some(w) = world().await else { return };
    let s = synth(&w.script, 130, false);
    w.creator(&s.mint, &s.cr).await;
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
        question: "Who really owns it?",
        settings: &settings,
        acquiring: vec![],
        suggest: None,
        held: 0.0,
        staked: 0.0,
        stake_note: None,
    };
    let out = tools::run(&mut cx, "ownership", &json!({"mint": s.mint}))
        .await
        .unwrap();
    assert_eq!(out.outcome, "found");
    let body = out.body.to_string();
    for full in [&s.a, &s.b, &s.c, &s.d, &s.cr, &s.f, &s.p] {
        assert!(
            !body.contains(full.as_str()),
            "a full wallet in what the model reads"
        );
    }
    assert!(body.contains(&format!("{}…", &s.a[..4])));
    assert_eq!(out.body["gap"]["largest_entity_pct"], 27.0);
    // The bubble map: drawn from the lookup's own series, never the model's numbers.
    let series = out.series.clone().unwrap();
    assert_eq!(series["kind"], "bubbles");
    assert!(
        !series.to_string().contains(s.a.as_str()),
        "nodes are shortened"
    );
    let ids = vec!["e1".to_string()];
    let lookups: BTreeMap<String, Value> = [("e1".to_string(), series)].into_iter().collect();
    let raw = "Who owns it:\n```chart\n{\"type\": \"bubbles\", \"from\": \"e1\", \"title\": \"Who owns the coin\"}\n```";
    let checked = answer::check_with(raw, &ids, &lookups, &answer::Grounding::default(), "");
    assert_eq!(checked.charts.len(), 1, "{:?}", checked.flagged);
    let c = &checked.charts[0];
    dump("ask-chart", c);
    dump("ask-body", &out.body);
    assert_eq!(c["type"], "bubbles");
    assert_eq!(c["view"], "likely");
    assert!(c["nodes"].as_array().unwrap().len() >= 8);
    assert!(
        c["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["type"] == "token_transfer")
    );
    // A bubble map not drawn from the lookup is left out.
    let raw = "```chart\n{\"type\": \"bubbles\", \"title\": \"x\", \"data\": [{\"a\": 1}]}\n```";
    let checked = answer::check_with(raw, &ids, &lookups, &answer::Grounding::default(), "");
    assert!(checked.charts.is_empty());
    // A price chart can't be drawn from it.
    let raw = "```chart\n{\"type\": \"line\", \"from\": \"e1\", \"title\": \"x\"}\n```";
    assert!(
        answer::check_with(raw, &ids, &lookups, &answer::Grounding::default(), "")
            .charts
            .is_empty()
    );
    // The suggested question.
    assert_eq!(
        ownership::ask::suggested(Some("FOO")),
        "Who really owns $FOO?"
    );
}

#[tokio::test]
async fn hooks_count_entities_for_narratives_watchlists_checks_and_base_rates() {
    let Some(w) = world().await else { return };
    let s = synth(&w.script, 150, false);
    w.creator(&s.mint, &s.cr).await;
    let pool = check::canonical_pool(&s.mint).unwrap();
    graduate(&w, &s.mint, &pool, now0() - Span::minutes(20)).await;
    job::pass(&w.svc, &w.c, &w.reader(), now0()).await.unwrap();
    // Narratives: wallets of one entity count once.
    let (people, folded) = hooks::as_entities(
        w.pg(),
        &s.mint,
        vec![s.a.clone(), s.b.clone(), s.c.clone(), addr(250)],
    )
    .await;
    assert_eq!(people, vec![s.a.clone(), addr(250)]);
    assert_eq!(folded, 2);
    // A coin without a map: unchanged.
    assert_eq!(
        hooks::as_entities(w.pg(), &addr(251), vec![s.a.clone()]).await,
        (vec![s.a.clone()], 0)
    );
    // Watchlists sample the largest entities' accounts.
    let accts = hooks::entity_accounts(w.pg(), &s.mint, 3).await;
    let roles: HashSet<&str> = accts.iter().map(|(_, r)| r.as_str()).collect();
    assert_eq!(
        roles,
        ["entity:E1", "entity:E2", "entity:E3"]
            .into_iter()
            .collect()
    );
    assert_eq!(accts.iter().filter(|(_, r)| r == "entity:E1").count(), 3);
    // The coin check gains the entity rule from the stored map.
    let mut v = json!({"mint": s.mint, "at": now0().timestamp_millis(), "rules": [{"rule": "holders", "status": "pass"}],
                       "verdict": {"state": "passes", "words": "x", "passed": 1, "failed": 0}});
    hooks::attach_check(&w.svc, &mut v).await;
    assert_eq!(v["rules"][1]["rule"], hooks::RULE);
    assert_eq!(
        v["verdict"]["words"],
        "No failed check among 2 automated checks (not a safety rating)"
    );
    assert_eq!(v["ownership"]["largest_entity_pct"], 27.0);
    w.set("entity_check_pct", json!(20)).await;
    let mut v = json!({"mint": s.mint, "at": now0().timestamp_millis(), "rules": [{"rule": "holders", "status": "pass"}],
                       "verdict": {"state": "passes", "words": "x", "passed": 1, "failed": 0}});
    hooks::attach_check(&w.svc, &mut v).await;
    assert_eq!(v["verdict"]["state"], "ruled_out");
    assert_eq!(
        v["verdict"]["words"],
        "Ruled out: one entity (3 linked wallets) holds 27% of the supply"
    );
    // A check read a day after the map: the map is shown, not counted.
    let mut v = json!({"mint": s.mint, "at": (now0() + Span::days(1)).timestamp_millis(),
                       "rules": [{"rule": "holders", "status": "pass"}],
                       "verdict": {"state": "passes", "words": "x", "passed": 1, "failed": 0}});
    hooks::attach_check(&w.svc, &mut v).await;
    assert_eq!(v["verdict"]["state"], "passes");
    assert_eq!(v["ownership"]["counted"], false);
    assert!(
        v["ownership"]["words"]
            .as_str()
            .unwrap()
            .contains("the 15-minute snapshot, built 24 hours before this check")
    );
    // Base rates read the largest entity's share at the same look.
    mb_store::community::insert_look(
        w.pg(),
        &pool,
        "15m",
        now0(),
        &json!({"sol": 80.0, "top1_pct": 10.0, "trades": 50}),
        &json!([]),
    )
    .await
    .unwrap();
    let looks = mb_store::community_facts::looks_of_pool(w.pg(), &pool)
        .await
        .unwrap();
    assert_eq!(looks[0].entity_top1_pct, Some(27.0));
    // breadth's reads: a wallet's entities across coins.
    let es = store::entities_of_wallet(w.pg(), &s.b, "likely", now0() - Span::days(1), 10)
        .await
        .unwrap();
    assert_eq!((es[0].entity, es[0].entity_size), (1, 3));
    let m = store::members_of(w.pg(), &s.mint, "strict").await.unwrap();
    assert!(m.iter().any(|x| x.wallet == s.a && x.entity_size == 2));
    // A sealed copy carries no creator address in any form, nor anything
    // made from one (decision A).
    let d = store::latest(w.pg(), &s.mint, 0, None)
        .await
        .unwrap()
        .unwrap();
    assert!(d.doc.to_string().contains(s.cr.as_str()));
    let sealed = hooks::sealed(&d.doc);
    let text = sealed.to_string();
    assert!(!text.contains(s.cr.as_str()));
    assert!(!text.contains(&mb_service::community::ask::viral::short(&s.cr)));
    assert!(sealed["creator"].get("commitment").is_none());
    assert_eq!(sealed["creator"]["wallet"], Value::Null);
    // Every holder in it is one model::sorted would keep (no zero balances).
    assert!(
        d.doc["holders"]["list"]
            .as_array()
            .unwrap()
            .iter()
            .all(|h| h["amount"] != "0")
    );
    let _ = model::FORMAT;
}
