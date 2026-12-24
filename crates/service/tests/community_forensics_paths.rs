//! Wallet Forensics' hidden-ownership evidence (items 1–3;
//! migration 9040, docs/ownership-2.md §4a–§4c) against a real database, a
//! seeded tape and scripted Solana answers (no network, no keys):
//!
//! - the signed tier: two wallets buying in one transaction both signed it
//!   (`co_signed`), ranked above every other link on the wallet's page;
//! - money paths for candidates only: nothing is read before a run has
//!   found behavioural candidates; then their funding is followed back
//!   (stopping at an exchange), their SOL forward, the shared receiver read,
//!   every transfer read again and decoded; `funded_via` and `common_sweep`
//!   stored with their paths and evidence; cached (nothing read twice);
//!   inside its own allowance, the tape's and the chain watch's day;
//!   resumable after the allowance stops it;
//! - exchange deposits: a deposit address forwarding to Coinbase links its
//!   payers only once Coinbase is listed AND its check (run by the job on
//!   recorded mainnet answers) says per customer;
//! - reads that fail or come back empty: a transaction the node answers
//!   null for is unread (read again next run, then after a week), never a
//!   contradiction; one failed read never stops the rest of its stage;
//! - a funder the brain already counted as funding many wallets stops a
//!   chain wherever it meets one.
//!
//! For now the section is for holders: the pages are read with an agent's
//! token (what a holder's session gets).
//!
//! Needs `MB_TEST_DATABASE_URL` (skipped without it).

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::agent::Actor;
use mb_service::community::forensics::job;
use mb_service::community::live::{Reader, Script, Source};
use mb_service::community::{Community, Config, Network, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community_forensics as store;
use mb_store::community_forensics_paths as ps;
use mb_types::Pubkey;
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-forensics-paths-0123456789";
const COINS: u8 = 30;
const SOL: &str = "So11111111111111111111111111111111111111111";
const COINBASE_HW2: &str = "D89hHJT5Aqyx1trP6EnGY9jJUB3whgnq3aUvvCqedvzf";

fn addr(n: u8) -> String {
    Pubkey::new([n; 32]).to_string()
}

/// A wallet's address: a real key's (on the curve).
fn key(n: u8) -> String {
    use solana_signer::Signer;
    solana_keypair::Keypair::new_from_array([n; 32])
        .pubkey()
        .to_string()
}

fn tx(name: &str) -> String {
    use sha2::{Digest, Sha256};
    let a = Sha256::digest(name.as_bytes());
    let b = Sha256::digest(a);
    let mut v = a.to_vec();
    v.extend_from_slice(&b);
    bs58::encode(v).into_string()
}

fn now0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap()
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
        let name = format!("mb_fpa_{n:x}");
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
    url: String,
    http: reqwest::Client,
    /// An agent's token (read scope): answered as a holder is.
    key: String,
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
    let made = svc
        .run(
            &Actor::Owner,
            "keys.create",
            &json!({"name": "forensics-reader", "scope": "read"}),
        )
        .await
        .unwrap();
    let key = made["token"].as_str().unwrap().to_string();
    Some(World {
        svc,
        c,
        script,
        url,
        http: reqwest::Client::new(),
        key,
        _db: db,
        _dir: dir,
    })
}

impl World {
    fn pg(&self) -> &sqlx::PgPool {
        &self.svc.store.pg
    }

    async fn set(&self, key: &str, v: Value) {
        mb_store::mind::set_setting(self.pg(), &format!("community.wallets.{key}"), &v, "test")
            .await
            .unwrap();
        self.c.reads.answers.clear();
    }

    async fn get(&self, path: &str, token: Option<&str>) -> Value {
        let mut r = self.http.get(format!("{}{path}", self.url));
        if let Some(t) = token {
            r = r.bearer_auth(t);
        }
        r.send().await.unwrap().json().await.unwrap_or(Value::Null)
    }

    fn calls(&self, method: &str) -> Vec<Value> {
        self.script.calls(method)
    }
}

fn mint(i: u8) -> String {
    addr(10 + i)
}
fn pool(i: u8) -> String {
    addr(50 + i)
}
fn grad_at(i: u8) -> DateTime<Utc> {
    now0() - Span::hours(i64::from(COINS - i) + 1)
}
fn grad_slot(i: u8) -> i64 {
    300_000_000 + 10_000 * i64::from(i)
}

async fn graduate(w: &World, i: u8) {
    mb_store::community::insert_graduation(
        w.pg(),
        &mb_store::community::NewGraduation {
            pool: pool(i),
            mint: mint(i),
            signature: format!("grad-{i}"),
            slot: grad_slot(i),
            graduated_at: grad_at(i),
            seen_at: grad_at(i),
            symbol: Some(format!("C{i}")),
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
    sqlx::query(
        "INSERT INTO community_wallet_windows
             (mint, kind, address, pool, graduated_at, from_at, to_at, state, planned_at, done_at)
         VALUES ($1, 'pool_first', $2, $2, $3, $3, $3 + interval '15 minutes', 'done', $3, $3 + interval '20 minutes')",
    )
    .bind(mint(i))
    .bind(pool(i))
    .bind(grad_at(i))
    .execute(w.pg())
    .await
    .unwrap();
}

async fn swap(w: &World, i: u8, off: i64, sig: &str, wallet: &str, payer: &str) {
    let at = grad_at(i) + Span::milliseconds(off * 400);
    sqlx::query(
        "INSERT INTO community_wallet_swaps
             (at, slot, signature, ix, venue, mint, pool, wallet, buy, token_raw, sol_raw, wallet_sol_raw,
              fee_raw, pool_sol_raw, pool_token_raw, fee_payer, window_kind, evidence)
         VALUES ($1, $2, $3, (SELECT count(*) FROM community_wallet_swaps WHERE signature = $3)::int2,
                 'pumpswap', $4, $5, $6, true, 1000, 100000000, 100000000, 1000,
                 85000000000, 1000000, $7, 'pool_first', decode(repeat('ab', 32), 'hex'))",
    )
    .bind(at)
    .bind(grad_slot(i) + off)
    .bind(tx(sig))
    .bind(mint(i))
    .bind(pool(i))
    .bind(wallet)
    .bind(payer)
    .execute(w.pg())
    .await
    .unwrap();
}

async fn print(
    w: &World,
    i: u8,
    off: i64,
    sig: &str,
    payer: &str,
    signers: i16,
    price: Option<i64>,
) {
    let at = grad_at(i) + Span::milliseconds(off * 400);
    sqlx::query(
        "INSERT INTO community_wallet_fingerprints
             (at, slot, signature, mint, fee_payer, signers, version, cu_limit, cu_price_micro,
              programs, alts, opens, closes, transfers, instructions, evidence)
         VALUES ($1, $2, $3, $4, $5, $6, '0', $7, $8, ARRAY['pAMM'], '{}', ARRAY['ata_idempotent'],
                 0, 0, 3, decode(repeat('cd', 32), 'hex'))",
    )
    .bind(at)
    .bind(grad_slot(i) + off)
    .bind(tx(sig))
    .bind(mint(i))
    .bind(payer)
    .bind(signers)
    .bind(price.map(|_| 123_456i64))
    .bind(price)
    .execute(w.pg())
    .await
    .unwrap();
}

/// The wallets of the story.
struct Cast {
    x: String,
    y: String,
    c1: String,
    c2: String,
    f1: String,
    f2: String,
    m: String,
    sink: String,
    dep: String,
}

fn cast() -> Cast {
    Cast {
        x: key(100),
        y: key(101),
        c1: key(102),
        c2: key(103),
        f1: key(104),
        f2: key(105),
        m: key(106),
        sink: key(107),
        dep: key(108),
    }
}

/// The tape: X and Y enter ten coins together (behavioural candidates);
/// C1 and C2 buy in one transaction with two signatures; filler buyers.
async fn seed(w: &World, n: &Cast) {
    for i in 0..COINS {
        graduate(w, i).await;
        if i % 3 == 0 {
            let off = 200 + 37 * i64::from(i);
            swap(w, i, off, &format!("x{i}"), &n.x, &n.x).await;
            swap(w, i, off, &format!("y{i}"), &n.y, &n.y).await;
            print(w, i, off, &format!("x{i}"), &n.x, 1, Some(777_777)).await;
            print(w, i, off, &format!("y{i}"), &n.y, 1, Some(777_777)).await;
        }
        for k in 0..20u8 {
            if (i + k) % 4 != 0 {
                continue;
            }
            let off = 7 + (i64::from(k) * 53 + i64::from(i) * 29) % 1100;
            let who = key(160 + k);
            swap(w, i, off, &format!("f{i}-{k}"), &who, &who).await;
        }
    }
    // C1 pays; C1 and C2 each buy in one transaction both signed.
    swap(w, 2, 950, "bundle", &n.c1, &n.c1).await;
    swap(w, 2, 950, "bundle", &n.c2, &n.c1).await;
    print(w, 2, 950, "bundle", &n.c1, 2, None).await;
    sqlx::query(
        "UPDATE community_wallet_windows w SET swaps =
             (SELECT count(*) FROM community_wallet_swaps s WHERE s.mint = w.mint)",
    )
    .execute(w.pg())
    .await
    .unwrap();
}

/// A transfer row as Helius's getTransfersByAddress gives it.
fn row(sig: &str, from: &str, to: &str, lamports: u64, at: i64) -> Value {
    json!({"signature": tx(sig), "slot": at, "blockTime": at, "type": "transfer",
           "fromUserAccount": from, "toUserAccount": to, "mint": SOL,
           "amount": lamports.to_string(), "innerInstructionIdx": 0})
}

fn page(rows: Vec<Value>) -> Value {
    json!({"data": rows, "paginationToken": null})
}

/// A transaction moving `lamports` from `from` (its signer and fee payer)
/// to `to`, for the brain's own decode.
fn transfer_tx(sig: &str, from: &str, to: &str, lamports: i64) -> Value {
    let pre = [50_000_000_000i64, 1_000_000];
    json!({"slot": 1, "blockTime": 1, "version": 0,
           "transaction": {"signatures": [tx(sig)],
               "message": {"header": {"numRequiredSignatures": 1, "numReadonlySignedAccounts": 0,
                                      "numReadonlyUnsignedAccounts": 0},
                           "accountKeys": [from, to], "instructions": [], "recentBlockhash": "x"}},
           "meta": {"err": null, "fee": 5000, "preBalances": pre,
                    "postBalances": [pre[0] - lamports - 5000, pre[1] + lamports],
                    "preTokenBalances": [], "postTokenBalances": [], "innerInstructions": [],
                    "loadedAddresses": {"writable": [], "readonly": []}}})
}

/// The chain's answers: X ← F1 ← M ← Coinbase, Y ← F2 ← M; X and Y each
/// sent SOL to SINK (a private wallet) and to DEP (a deposit address that
/// forwards to Coinbase). getTransfersByAddress is answered per address
/// (both directions in one list: the reader keeps what each read asks).
fn script_chain(w: &World, n: &Cast) {
    let t0 = 1_790_000_000i64;
    let s = &w.script;
    // A wallet with no transfers scripted has none, as Helius answers for one
    // (an empty page, never an error): the run's other links (the patterns'
    // too) can make more wallets candidates than the ones this world scripts.
    s.answer("getTransfersByAddress", "", page(vec![]));
    s.answer(
        "getTransfersByAddress",
        &n.x,
        page(vec![
            row("fx", &n.f1, &n.x, 3_000_000_000, t0 + 10),
            row("sx", &n.x, &n.sink, 2_000_000_000, t0 + 5_000),
            row("dx", &n.x, &n.dep, 1_000_000_000, t0 + 6_000),
        ]),
    );
    s.answer(
        "getTransfersByAddress",
        &n.y,
        page(vec![
            row("fy", &n.f2, &n.y, 3_000_000_000, t0 + 20),
            row("sy", &n.y, &n.sink, 2_000_000_000, t0 + 5_100),
            row("dy", &n.y, &n.dep, 1_000_000_000, t0 + 7_000),
        ]),
    );
    s.answer(
        "getTransfersByAddress",
        &n.f1,
        page(vec![row("f1", &n.m, &n.f1, 4_000_000_000, t0 + 1)]),
    );
    s.answer(
        "getTransfersByAddress",
        &n.f2,
        page(vec![row("f2", &n.m, &n.f2, 4_000_000_000, t0 + 2)]),
    );
    s.answer(
        "getTransfersByAddress",
        &n.m,
        page(vec![row(
            "fm",
            "FpwQQhQQoEaVu3WU2qZMfF1hx48YyfwsLoRgXG83E99Q",
            &n.m,
            9_000_000_000,
            t0,
        )]),
    );
    // SINK: paid by X and Y only, forwards nothing.
    s.answer(
        "getTransfersByAddress",
        &n.sink,
        page(vec![
            row("sx", &n.x, &n.sink, 2_000_000_000, t0 + 5_000),
            row("sy", &n.y, &n.sink, 2_000_000_000, t0 + 5_100),
        ]),
    );
    // DEP: each payment forwarded in full to Coinbase within minutes.
    s.answer(
        "getTransfersByAddress",
        &n.dep,
        page(vec![
            row("dy-fwd", &n.dep, COINBASE_HW2, 1_000_000_000, t0 + 7_100),
            row("dy", &n.y, &n.dep, 1_000_000_000, t0 + 7_000),
            row("dx-fwd", &n.dep, COINBASE_HW2, 1_000_000_000, t0 + 6_100),
            row("dx", &n.x, &n.dep, 1_000_000_000, t0 + 6_000),
        ]),
    );
    // Every wallet's signatures: a few, hours apart (no service).
    s.answer(
        "getSignaturesForAddress",
        "",
        json!([{"signature": "q1", "slot": 1, "blockTime": 1_700_000_000, "err": null}]),
    );
    for (sig, from, to, l) in [
        ("fx", &n.f1, &n.x, 3_000_000_000),
        ("fy", &n.f2, &n.y, 3_000_000_000),
        ("f1", &n.m, &n.f1, 4_000_000_000),
        ("f2", &n.m, &n.f2, 4_000_000_000),
        ("sx", &n.x, &n.sink, 2_000_000_000),
        ("sy", &n.y, &n.sink, 2_000_000_000),
        ("dx", &n.x, &n.dep, 1_000_000_000),
        ("dy", &n.y, &n.dep, 1_000_000_000),
    ] {
        s.answer("getTransaction", &tx(sig), transfer_tx(sig, from, to, l));
    }
}

async fn spent(w: &World, kind: &str) -> i64 {
    mb_store::community_narratives::outside_count(w.pg(), now0().date_naive(), kind)
        .await
        .unwrap()
}

#[tokio::test]
async fn co_signed_first_then_money_paths_for_candidates_cached_and_counted() {
    let Some(w) = world().await else { return };
    let n = cast();
    seed(&w, &n).await;
    script_chain(&w, &n);
    // Run 1: no earlier run, so no candidates: nothing read for paths.
    let r1 = job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    assert!(w.calls("getTransfersByAddress").is_empty());
    // The signed tier from the tape alone.
    let cs = store::links_between(w.pg(), r1, &n.c1, &n.c2)
        .await
        .unwrap();
    let co = cs
        .iter()
        .find(|l| l.kind == "co_signed")
        .expect("co_signed");
    assert_eq!(
        (co.channel.as_str(), co.strength.as_str()),
        ("ownership", "strong")
    );
    assert_eq!(co.facts["tier"], "signed");
    assert!(co.txs.contains(&tx("bundle")), "{:?}", co.txs);
    // Ranked above every other link of the wallet: C1 also paid C2's fee.
    let mine = store::links_of(w.pg(), r1, &n.c1, None, 50).await.unwrap();
    assert_eq!(
        mine[0].kind,
        "co_signed",
        "{:?}",
        mine.iter().map(|l| &l.kind).collect::<Vec<_>>()
    );
    assert!(mine.iter().any(|l| l.kind == "paid_for"));
    // X and Y move together: the next run's candidates.
    let xy = store::links_between(w.pg(), r1, &n.x, &n.y).await.unwrap();
    assert!(xy.iter().all(|l| l.channel == "coordination") && !xy.is_empty());

    // Run 2: the money paths for X and Y.
    let r2 = job::pass(&w.svc, &w.c, now0() + Span::hours(1))
        .await
        .unwrap()
        .unwrap();
    let run = store::latest_run(w.pg()).await.unwrap().unwrap();
    assert_eq!(run.id, r2);
    let rep = &run.report["paths_reads"];
    assert!(rep["wallets_read"].as_u64().unwrap() >= 2, "{rep}");
    assert!(rep["stopped"].is_null(), "{rep}");
    // M's funder is Coinbase's hot wallet: never read past it.
    let read: HashSet<String> = w
        .calls("getTransfersByAddress")
        .iter()
        .map(|p| p[0].as_str().unwrap().to_string())
        .collect();
    for a in [&n.x, &n.y, &n.f1, &n.f2, &n.m, &n.sink, &n.dep] {
        assert!(read.contains(a), "{a} read");
    }
    assert!(!read.contains("FpwQQhQQoEaVu3WU2qZMfF1hx48YyfwsLoRgXG83E99Q"));
    // Every call asked for what it should: funding oldest first, outflows
    // top-level SOL of at least 0.05 SOL, transactions at version 1.
    let calls = w.calls("getTransfersByAddress");
    assert!(
        calls
            .iter()
            .any(|p| p[1]["direction"] == "in" && p[1]["sortOrder"] == "asc")
    );
    assert!(calls.iter().any(|p| p[1]["direction"] == "out"
        && p[1]["topLevelInstruction"] == true
        && p[1]["filters"]["amount"]["gte"] == 50_000_000));
    assert!(
        w.calls("getTransaction")
            .iter()
            .all(|p| p[1]["maxSupportedTransactionVersion"] == 1)
    );
    // The links, with their paths and evidence.
    let xy = store::links_between(w.pg(), r2, &n.x, &n.y).await.unwrap();
    let kinds: HashSet<&str> = xy.iter().map(|l| l.kind.as_str()).collect();
    let fv = xy
        .iter()
        .find(|l| l.kind == "funded_via")
        .unwrap_or_else(|| panic!("{kinds:?} {}", run.report["paths"]));
    assert_eq!(fv.channel, "ownership");
    assert_eq!(fv.via, n.m);
    assert_eq!(fv.strength, "moderate");
    assert_eq!(fv.facts["path"].as_array().unwrap().len(), 4);
    assert!(fv.txs.contains(&tx("fx")) && fv.txs.contains(&tx("f2")));
    assert!(
        fv.evidence.len() >= 4,
        "every answer cited: {:?}",
        fv.evidence
    );
    let sw = xy
        .iter()
        .find(|l| l.kind == "common_sweep")
        .expect("common_sweep");
    assert_eq!(
        (sw.via.as_str(), sw.strength.as_str()),
        (n.sink.as_str(), "strong")
    );
    assert_eq!(sw.facts["found"]["receiver"]["class"], "private");
    // The deposit address doesn't link: Coinbase isn't listed.
    assert!(!kinds.contains("same_deposit"));
    assert_eq!(
        run.report["paths"]["receivers"]["deposits_of_exchanges_not_enabled"]["coinbase"],
        1
    );
    // An ownership group now joins X and Y.
    let og = store::groups_of_wallet(w.pg(), r2, &n.x, Some("ownership"))
        .await
        .unwrap();
    assert!(og.iter().any(|g| g.members.contains(&n.y)), "{og:?}");
    // Every read stored with its answer, and counted three times: the
    // money paths' allowance, the tape's and the chain watch's day.
    let reads = ps::reads_of(w.pg(), "funding", std::slice::from_ref(&n.x))
        .await
        .unwrap();
    assert_eq!(reads[0].state, "ok");
    assert!(!reads[0].evidence.is_empty());
    let credits = rep["credits"].as_i64().unwrap();
    assert!(credits >= 70, "{rep}");
    assert_eq!(spent(&w, "wallets.paths.credits").await, credits);
    assert!(spent(&w, "wallets.credits").await >= credits);
    let chain = mb_store::community::chain_spent(w.pg(), now0().date_naive())
        .await
        .unwrap();
    assert!(chain >= credits);
    // The wallet's page shows them (paper trails are public), with the path.
    let page = w
        .get(&format!("/api/v1/wallets/{}", n.x), Some(&w.key))
        .await;
    let shown: Vec<&Value> = page["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["type"] == "funded_via")
        .collect();
    assert_eq!(shown.len(), 1, "{page}");
    assert_eq!(shown[0]["tier"], "paper_trail");
    assert_eq!(shown[0]["path"].as_array().unwrap().len(), 4);
    assert!(
        shown[0]["alternative"]
            .as_str()
            .unwrap()
            .contains("common source")
    );
    let methods = w.get("/api/v1/wallets/methods", Some(&w.key)).await;
    for t in [
        "co_signed",
        "consolidated",
        "funded_via",
        "common_sweep",
        "same_deposit",
    ] {
        assert!(
            methods["types"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["type"] == t),
            "{t}"
        );
    }
    let s = page.to_string().to_lowercase();
    for bad in ["insider", "scam", "fraud", "certain"] {
        assert!(!s.contains(bad), "{bad}");
    }

    // Run 3: cached; nothing read again.
    let before = (
        w.calls("getTransfersByAddress").len(),
        w.calls("getTransaction").len(),
    );
    job::pass(&w.svc, &w.c, now0() + Span::hours(2))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            w.calls("getTransfersByAddress").len(),
            w.calls("getTransaction").len()
        ),
        before
    );
}

#[tokio::test]
async fn the_allowance_stops_the_reads_and_the_next_run_resumes() {
    let Some(w) = world().await else { return };
    let n = cast();
    seed(&w, &n).await;
    script_chain(&w, &n);
    job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    // 25 credits: two transfer reads and a decode, then stopped.
    w.set("path_credits", json!(25)).await;
    job::pass(&w.svc, &w.c, now0() + Span::hours(1))
        .await
        .unwrap()
        .unwrap();
    let run = store::latest_run(w.pg()).await.unwrap().unwrap();
    assert_eq!(
        run.report["paths_reads"]["stopped"],
        "the money paths' daily credits are used up"
    );
    assert!(spent(&w, "wallets.paths.credits").await <= 25);
    let first: Vec<String> = w
        .calls("getTransfersByAddress")
        .iter()
        .map(|p| format!("{}", p))
        .collect();
    assert!(!first.is_empty() && first.len() <= 2);
    // The same day, still stopped: nothing more read.
    job::pass(&w.svc, &w.c, now0() + Span::hours(2))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(w.calls("getTransfersByAddress").len(), first.len());
    // More allowance: it resumes where it stopped and never reads twice.
    w.set("path_credits", json!(5_000)).await;
    job::pass(&w.svc, &w.c, now0() + Span::hours(3))
        .await
        .unwrap()
        .unwrap();
    let all: Vec<String> = w
        .calls("getTransfersByAddress")
        .iter()
        .map(|p| format!("{}", p))
        .collect();
    let distinct: HashSet<&String> = all.iter().collect();
    assert_eq!(distinct.len(), all.len(), "a read twice: {all:?}");
    let id = store::latest_run(w.pg()).await.unwrap().unwrap().id;
    let xy = store::links_between(w.pg(), id, &n.x, &n.y).await.unwrap();
    assert!(
        xy.iter().any(|l| l.kind == "funded_via"),
        "resumed and finished"
    );
    // Off (0 credits): no reads at all.
    w.set("path_credits", json!(0)).await;
    let before = w.calls("getTransfersByAddress").len();
    job::pass(&w.svc, &w.c, now0() + Span::days(1))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(w.calls("getTransfersByAddress").len(), before);
}

/// The recorded Coinbase check answers (2026-12-21), scripted by address.
fn script_coinbase_check(w: &World) {
    let p = format!(
        "{}/tests/fixtures/community/forensics/check-coinbase.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    for h in v["hot"].as_array().unwrap() {
        w.script.answer(
            "getTransfersByAddress",
            h["params"][0].as_str().unwrap(),
            h["result"].clone(),
        );
    }
    for s in v["samples"].as_array().unwrap() {
        let a = s["address"].as_str().unwrap();
        w.script
            .answer("getTransfersByAddress", a, s["transfers"]["result"].clone());
        w.script.answer(
            "getSignaturesForAddress",
            a,
            s["signatures"]["result"].clone(),
        );
    }
}

#[tokio::test]
async fn deposit_reuse_links_only_for_a_listed_exchange_checked_per_customer() {
    let Some(w) = world().await else { return };
    let n = cast();
    seed(&w, &n).await;
    script_chain(&w, &n);
    script_coinbase_check(&w);
    job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    job::pass(&w.svc, &w.c, now0() + Span::hours(1))
        .await
        .unwrap()
        .unwrap();
    let id = store::latest_run(w.pg()).await.unwrap().unwrap().id;
    assert!(
        store::links_between(w.pg(), id, &n.x, &n.y)
            .await
            .unwrap()
            .iter()
            .all(|l| l.kind != "same_deposit")
    );
    // Listed: the job checks Coinbase on the recorded answers first.
    w.set("deposit_exchanges", json!(["coinbase"])).await;
    job::pass(&w.svc, &w.c, now0() + Span::hours(2))
        .await
        .unwrap()
        .unwrap();
    let checks = ps::exchange_checks(w.pg()).await.unwrap();
    let rep = store::latest_run(w.pg()).await.unwrap().unwrap().report;
    let cb = checks
        .iter()
        .find(|c| c.exchange == "coinbase")
        .unwrap_or_else(|| panic!("checked: {}", rep["paths_reads"]));
    assert_eq!(cb.result, "per_customer", "{}", cb.facts);
    assert!(cb.evidence.len() >= 3 && cb.credits > 0);
    assert!(cb.facts["words"].as_str().unwrap().contains("per-customer"));
    let run = store::latest_run(w.pg()).await.unwrap().unwrap();
    assert_eq!(
        run.report["paths_reads"]["exchange_check"]["result"],
        "per_customer"
    );
    let xy = store::links_between(w.pg(), run.id, &n.x, &n.y)
        .await
        .unwrap();
    let dep = xy
        .iter()
        .find(|l| l.kind == "same_deposit")
        .expect("same_deposit");
    assert_eq!(dep.via, n.dep);
    assert_eq!(dep.facts["found"]["receiver"]["exchange"], "coinbase");
    assert!(
        dep.facts["words"]
            .as_str()
            .unwrap()
            .contains("Coinbase deposit address")
    );
    // Checked again only after a month.
    let n_checks = w.calls("getSignaturesForAddress").len();
    job::pass(&w.svc, &w.c, now0() + Span::hours(3))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ps::exchange_checks(w.pg()).await.unwrap().len(), 1);
    assert_eq!(w.calls("getSignaturesForAddress").len(), n_checks);
    // A shared (inconclusive) check never enables it.
    ps::put_exchange_check(
        w.pg(),
        &ps::ExchangeCheck {
            exchange: "coinbase".into(),
            result: "shared".into(),
            method: "test".into(),
            facts: json!({}),
            evidence: vec![],
            credits: 0,
            checked_at: now0() + Span::hours(4),
        },
    )
    .await
    .unwrap();
    job::pass(&w.svc, &w.c, now0() + Span::hours(5))
        .await
        .unwrap()
        .unwrap();
    let id = store::latest_run(w.pg()).await.unwrap().unwrap().id;
    assert!(
        store::links_between(w.pg(), id, &n.x, &n.y)
            .await
            .unwrap()
            .iter()
            .all(|l| l.kind != "same_deposit")
    );
}

/// How many times `method` was asked about `key`.
fn asked(w: &World, method: &str, key: &str) -> usize {
    w.calls(method).iter().filter(|p| p[0] == key).count()
}

async fn kinds_between(w: &World, a: &str, b: &str) -> HashSet<String> {
    let id = store::latest_run(w.pg()).await.unwrap().unwrap().id;
    store::links_between(w.pg(), id, a, b)
        .await
        .unwrap()
        .into_iter()
        .map(|l| l.kind)
        .collect()
}

/// Review F3: a transaction the node answers null for (not found yet, a
/// lagging node) is unread, never a contradiction: the link waits, the next
/// run reads it again, a second miss waits a week, and once found the link
/// stands.
#[tokio::test]
async fn a_missing_transaction_is_read_again_not_contradicted() {
    let Some(w) = world().await else { return };
    let n = cast();
    seed(&w, &n).await;
    script_chain(&w, &n);
    let f2 = tx("f2");
    w.script.answer("getTransaction", &f2, Value::Null);
    job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    job::pass(&w.svc, &w.c, now0() + Span::hours(1))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(asked(&w, "getTransaction", &f2), 1);
    assert!(!kinds_between(&w, &n.x, &n.y).await.contains("funded_via"));
    // The next run reads it again.
    job::pass(&w.svc, &w.c, now0() + Span::hours(2))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(asked(&w, "getTransaction", &f2), 2);
    // Missed twice: it waits a week.
    job::pass(&w.svc, &w.c, now0() + Span::hours(3))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(asked(&w, "getTransaction", &f2), 2);
    // Found a week on: read, decoded, and the path links.
    w.script.answer(
        "getTransaction",
        &f2,
        transfer_tx("f2", &n.m, &n.f2, 4_000_000_000),
    );
    job::pass(&w.svc, &w.c, now0() + Span::days(8))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(asked(&w, "getTransaction", &f2), 3);
    let kinds = kinds_between(&w, &n.x, &n.y).await;
    assert!(kinds.contains("funded_via"), "{kinds:?}");
}

/// Review F4: a receiver read that fails never stops the other receivers'
/// reads in the run; it is read again at the next run, then waits a week.
#[tokio::test]
async fn a_failed_receiver_read_never_stops_the_others() {
    let Some(w) = world().await else { return };
    let mut n = cast();
    // DEP is read first (both are paid by two candidates; by address).
    if n.dep > n.sink {
        std::mem::swap(&mut n.dep, &mut n.sink);
    }
    seed(&w, &n).await;
    script_chain(&w, &n);
    w.script.fail("getTransfersByAddress", &n.dep);
    job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    job::pass(&w.svc, &w.c, now0() + Span::hours(1))
        .await
        .unwrap()
        .unwrap();
    let rep = store::latest_run(w.pg()).await.unwrap().unwrap().report;
    assert!(rep["paths_reads"]["stopped"].is_null(), "{rep}");
    assert_eq!(asked(&w, "getTransfersByAddress", &n.dep), 1);
    assert_eq!(
        asked(&w, "getTransfersByAddress", &n.sink),
        1,
        "SINK read after DEP failed"
    );
    assert_eq!(rep["paths_reads"]["receivers_read"], 1);
    let kinds = kinds_between(&w, &n.x, &n.y).await;
    assert!(kinds.contains("common_sweep"), "{kinds:?}");
    // Read again at the next run; failed twice, it waits a week.
    for h in [2, 3] {
        job::pass(&w.svc, &w.c, now0() + Span::hours(h))
            .await
            .unwrap()
            .unwrap();
    }
    assert_eq!(asked(&w, "getTransfersByAddress", &n.dep), 2);
}

/// Review F4: one failed decode never stops the rest of the decodes, and
/// only real decodes are counted.
#[tokio::test]
async fn a_failed_decode_never_stops_the_others() {
    let Some(w) = world().await else { return };
    let n = cast();
    seed(&w, &n).await;
    script_chain(&w, &n);
    // The two sweeps to SINK wait for the run's last stage; the first of
    // them in order fails, as does X's funding.
    let (sx, sy) = (tx("sx"), tx("sy"));
    let (bad, good) = if sx < sy { (sx, sy) } else { (sy, sx) };
    w.script.fail("getTransaction", &bad);
    w.script.fail("getTransaction", &tx("fx"));
    job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    job::pass(&w.svc, &w.c, now0() + Span::hours(1))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(asked(&w, "getTransaction", &bad), 1);
    assert_eq!(
        asked(&w, "getTransaction", &good),
        1,
        "decoded past the failure"
    );
    let rep = store::latest_run(w.pg()).await.unwrap().unwrap().report;
    let all = w.calls("getTransaction").len();
    let failed = asked(&w, "getTransaction", &bad) + asked(&w, "getTransaction", &tx("fx"));
    assert_eq!(
        rep["paths_reads"]["transactions_decoded"],
        (all - failed) as u64,
        "{}",
        rep["paths_reads"]
    );
    assert!(rep["paths_reads"]["stopped"].is_null());
}

/// Review F11: a funder the brain already counted as funding 500 wallets
/// (the ownership maps' funders) is a hub two hops back as anywhere: the
/// chains stop before it, its own funding is never read, and nothing links
/// through it.
#[tokio::test]
async fn a_known_hub_two_hops_back_stops_the_chain() {
    let Some(w) = world().await else { return };
    let n = cast();
    seed(&w, &n).await;
    script_chain(&w, &n);
    sqlx::query(
        "INSERT INTO community_ownership_funders (wallet, state, funder, signature, slot, funded_at, read_at)
         SELECT 'funded-' || k, 'known', $1, 'sig-' || k, 1, $2, $2 FROM generate_series(1, 500) k",
    )
    .bind(&n.m)
    .bind(now0())
    .execute(w.pg())
    .await
    .unwrap();
    job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    job::pass(&w.svc, &w.c, now0() + Span::hours(1))
        .await
        .unwrap()
        .unwrap();
    let kinds = kinds_between(&w, &n.x, &n.y).await;
    assert!(
        !kinds.contains("funded_via") && !kinds.contains("shared_funder"),
        "{kinds:?}"
    );
    assert_eq!(
        asked(&w, "getTransfersByAddress", &n.m),
        0,
        "never read past a hub"
    );
    let run = store::latest_run(w.pg()).await.unwrap().unwrap();
    assert!(
        run.report["paths"]["chains_stopped"]["hub"]
            .as_u64()
            .unwrap_or(0)
            >= 2,
        "{}",
        run.report["paths"]
    );
    // Its funding transactions to F1 and F2 aren't decoded either.
    assert_eq!(asked(&w, "getTransaction", &tx("f1")), 0);
}
