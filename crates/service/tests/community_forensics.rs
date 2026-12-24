//! Wallet Forensics' methods (`ownership/2`, the linking job, migration 9038)
//! against a real database, a seeded tape and scripted Solana answers (no
//! network, no keys, no mainnet):
//!
//! - a run reads `done` windows only (a skipped window's rows never count),
//!   tags the sniper, finds the planted pair moving together (co-entries and
//!   the same uncommon settings: coordination, never ownership), the
//!   paper trails (a funder, a fee payer) as ownership groups, and stores
//!   everything with its evidence; group ids are the same in the next run;
//! - the chain checks: a lookup table's authority read and linked; a shared
//!   payer read by the relayer rule as a service, after which no link goes
//!   through it; both kept as evidence;
//! - the publication gate: visitors see paper trails only and the words
//!   that behaviour is being validated; the owner sees it marked internal;
//!   with `public_links` on, behaviour shows only once each type's measured
//!   precision is ≥ 90% and the pair has two independent families;
//! - the routes (site and `/api/v1`), keyed deep and bulk answers, the
//!   schema, caching headers; the MCP tool; Ask's two lookups (no full
//!   wallet in what the model reads); no intent words anywhere;
//! - for now the section is for holders: keyless callers are refused on
//!   every route and in MCP, so these tests read as an agent's token (the
//!   answers a holder's session gets); Ask's lookups only for a turn whose
//!   wallet holds or stakes `community.wallets.min_hold`, never the
//!   Telegram demo's; an answer that read them is never shared as a card.
//!   Sessions and developer keys against stakes on a fake chain are in
//!   `community_dev.rs` (`wallet_forensics_is_for_holders_for_now`).
//!
//! Needs `MB_TEST_DATABASE_URL` (skipped without it).

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use base64::Engine;
use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::agent::Actor;
use mb_service::community::ask::{AskSettings, tools};
use mb_service::community::forensics::{self, job, mcp};
use mb_service::community::live::{Reader, Script, Source};
use mb_service::community::{Community, Config, Network, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community_forensics as store;
use mb_types::Pubkey;
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-forensics-tests-0123456789";
const COINS: u8 = 30;

fn addr(n: u8) -> String {
    Pubkey::new([n; 32]).to_string()
}

/// A transaction's signature for a short name: 64 bytes from SHA-256, in
/// base58 (the form Solana gives).
fn tx(name: &str) -> String {
    use sha2::{Digest, Sha256};
    let a = Sha256::digest(name.as_bytes());
    let b = Sha256::digest(a);
    let mut v = a.to_vec();
    v.extend_from_slice(&b);
    bs58::encode(v).into_string()
}

/// A tool's refusal in words (as MCP shows it).
fn err_words(e: mb_service::ServiceError) -> String {
    use mb_service::ServiceError as E;
    match e {
        E::BadToken(m) | E::Scope(m) | E::Conflict(m) | E::NotFound(m) | E::BadRequest(m) => m,
        e => format!("{e:?}"),
    }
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
        let name = format!("mb_for_{n:x}");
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
    /// An agent's token (read scope): Wallet Forensics answers it as it
    /// answers a holder (no internal findings, no deep answers unasked).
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

    /// The reader's token (for now the section needs one, or a holder).
    fn rd(&self) -> Option<&str> {
        Some(&self.key)
    }

    /// The reader as MCP sees it.
    fn agent(&self) -> Actor {
        Actor::Agent {
            scope: mb_service::agent::Scope::Read,
            name: "forensics-reader".into(),
        }
    }

    async fn set(&self, key: &str, v: Value) {
        mb_store::mind::set_setting(self.pg(), &format!("community.wallets.{key}"), &v, "test")
            .await
            .unwrap();
        self.c.reads.answers.clear();
    }

    async fn get(&self, path: &str, token: Option<&str>) -> (u16, Value, String) {
        let mut r = self.http.get(format!("{}{path}", self.url));
        if let Some(t) = token {
            r = r.bearer_auth(t);
        }
        let res = r.send().await.unwrap();
        let s = res.status().as_u16();
        let cc = res
            .headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        (s, res.json().await.unwrap_or(Value::Null), cc)
    }
}

// ---- the seeded tape ----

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

/// Wallet names used in the seeded tape.
struct Names {
    x: String,
    y: String,
    s: String,
    p: String,
    t1: String,
    a: String,
    b: String,
    z: String,
    u1: String,
    u2: String,
    p2: String,
    t2: String,
    t3: String,
    alt: String,
}

fn names() -> Names {
    Names {
        x: addr(100),
        y: addr(101),
        s: addr(102),
        p: addr(103),
        t1: addr(104),
        a: addr(105),
        b: addr(106),
        z: addr(107),
        u1: addr(108),
        u2: addr(109),
        p2: addr(110),
        t2: addr(111),
        t3: addr(112),
        alt: addr(113),
    }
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
}

async fn window(w: &World, i: u8, state: &str) {
    sqlx::query(
        "INSERT INTO community_wallet_windows
             (mint, kind, address, pool, graduated_at, from_at, to_at, state, planned_at, done_at)
         VALUES ($1, 'pool_first', $2, $2, $3, $3, $3 + interval '15 minutes', $4, $3, $3 + interval '20 minutes')",
    )
    .bind(mint(i))
    .bind(pool(i))
    .bind(grad_at(i))
    .bind(state)
    .execute(w.pg())
    .await
    .unwrap();
}

/// A swap `off` slots after coin `i`'s graduation.
#[allow(clippy::too_many_arguments)]
async fn swap(w: &World, i: u8, off: i64, sig: &str, wallet: &str, payer: &str, buy: bool) {
    let at = grad_at(i) + Span::milliseconds(off * 400);
    sqlx::query(
        "INSERT INTO community_wallet_swaps
             (at, slot, signature, ix, venue, mint, pool, wallet, buy, token_raw, sol_raw, wallet_sol_raw,
              fee_raw, pool_sol_raw, pool_token_raw, fee_payer, window_kind, evidence)
         VALUES ($1, $2, $3, 0, 'pumpswap', $4, $5, $6, $7, 1000, 100000000, 100000000, 1000,
                 85000000000, 1000000, $8, 'pool_first', decode(repeat('ab', 32), 'hex'))",
    )
    .bind(at)
    .bind(grad_slot(i) + off)
    .bind(tx(sig))
    .bind(mint(i))
    .bind(pool(i))
    .bind(wallet)
    .bind(buy)
    .bind(payer)
    .execute(w.pg())
    .await
    .unwrap();
}

#[allow(clippy::too_many_arguments)]
async fn print(
    w: &World,
    i: u8,
    off: i64,
    sig: &str,
    payer: &str,
    signers: i16,
    price: Option<i64>,
    alts: &[&str],
) {
    let at = grad_at(i) + Span::milliseconds(off * 400);
    sqlx::query(
        "INSERT INTO community_wallet_fingerprints
             (at, slot, signature, mint, fee_payer, signers, version, cu_limit, cu_price_micro,
              programs, alts, opens, closes, transfers, instructions, evidence)
         VALUES ($1, $2, $3, $4, $5, $6, '0', $7, $8, ARRAY['pAMM'], $9, ARRAY['ata_idempotent'],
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
    .bind(alts.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    .execute(w.pg())
    .await
    .unwrap();
}

async fn funder(w: &World, wallet: &str, by: &str) {
    mb_store::community_ownership::put_funder(
        w.pg(),
        &mb_store::community_ownership::Funder {
            wallet: wallet.into(),
            state: "known".into(),
            funder: Some(by.into()),
            signature: Some(format!("fund-{}", &wallet[..6])),
            slot: Some(1),
            funded_at: Some(now0() - Span::days(3)),
            evidence: Some(vec![9, 9]),
            read_at: now0(),
        },
    )
    .await
    .unwrap();
}

/// The seeded tape: thirty graduates read, one skipped.
async fn seed(w: &World) -> Names {
    let n = names();
    for i in 0..COINS {
        graduate(w, i).await;
        window(w, i, "done").await;
        // X and Y enter together late in ten coins (every third), with the
        // same uncommon settings; S snipes every launch; twenty others buy
        // a quarter of the coins at spread times.
        if i % 3 == 0 {
            let off = 200 + 37 * i64::from(i);
            swap(w, i, off, &format!("x{i}"), &n.x, &n.x, true).await;
            swap(w, i, off, &format!("y{i}"), &n.y, &n.y, true).await;
            print(w, i, off, &format!("x{i}"), &n.x, 1, Some(777_777), &[]).await;
            print(w, i, off, &format!("y{i}"), &n.y, 1, Some(777_777), &[]).await;
        }
        swap(w, i, 0, &format!("s{i}"), &n.s, &n.s, true).await;
        for k in 0..20u8 {
            if (i + k) % 4 != 0 {
                continue;
            }
            let off = 7 + (i64::from(k) * 53 + i64::from(i) * 29) % 1100;
            let who = addr(160 + k);
            swap(w, i, off, &format!("f{i}-{k}"), &who, &who, true).await;
        }
    }
    // P pays for T1's trade (both signed): a paper trail.
    swap(w, 0, 900, "pt1", &n.t1, &n.p, true).await;
    print(w, 0, 900, "pt1", &n.p, 2, None, &[]).await;
    // A first funded B; both buy coin 3.
    swap(w, 3, 800, "a3", &n.a, &n.a, true).await;
    swap(w, 3, 1500, "b3", &n.b, &n.b, true).await;
    funder(w, &n.b, &n.a).await;
    // U1 and U2 use one lookup table (whose authority U1 is, once read).
    swap(w, 4, 950, "u1", &n.u1, &n.u1, true).await;
    print(w, 4, 950, "u1", &n.u1, 1, None, &[&n.alt]).await;
    swap(w, 5, 960, "u2", &n.u2, &n.u2, true).await;
    print(w, 5, 960, "u2", &n.u2, 1, None, &[&n.alt]).await;
    // P2 pays for T2 and T3 (a relayer, once read).
    swap(w, 6, 990, "t2", &n.t2, &n.p2, true).await;
    print(w, 6, 990, "t2", &n.p2, 2, None, &[]).await;
    swap(w, 7, 995, "t3", &n.t3, &n.p2, true).await;
    print(w, 7, 995, "t3", &n.p2, 2, None, &[]).await;
    // A skipped window: its rows never count.
    let sk = COINS;
    graduate(w, sk).await;
    window(w, sk, "skipped").await;
    swap(w, sk, 50, "z1", &n.z, &n.z, true).await;
    // What the reader counts per window.
    sqlx::query(
        "UPDATE community_wallet_windows w SET swaps =
             (SELECT count(*) FROM community_wallet_swaps s WHERE s.mint = w.mint)
         WHERE state = 'done'",
    )
    .execute(w.pg())
    .await
    .unwrap();
    n
}

fn script_checks(w: &World, n: &Names) {
    // The table's first 56 bytes: a table, authority U1.
    let mut b = vec![0u8; 56];
    b[0] = 1;
    b[21] = 1;
    b[22..54].copy_from_slice(&[108u8; 32]);
    let data = base64::engine::general_purpose::STANDARD.encode(&b);
    w.script.answer(
        "getMultipleAccounts",
        "",
        json!({"context": {"slot": 1}, "value": [{"owner": job::ALT_PROGRAM, "data": [data, "base64"],
                "lamports": 1, "executable": false}]}),
    );
    // P2's latest 1,000 signatures span ten minutes: it acts for many.
    let sigs: Vec<Value> = (0..1000)
        .map(|k| json!({"signature": format!("p2s{k}"), "slot": 1, "blockTime": 1_800_000_600 - k, "err": null}))
        .collect();
    w.script
        .answer("getSignaturesForAddress", &n.p2, json!(sigs));
    // Anyone else: a quiet wallet.
    w.script.answer(
        "getSignaturesForAddress",
        "",
        json!([{"signature": "q1", "slot": 1, "blockTime": 1_700_000_000, "err": null}]),
    );
}

/// `FORENSICS_DUMP=<dir>`: keeps an answer as JSON (the web's fixtures are
/// made from these).
fn dump(name: &str, v: &Value) {
    if let Ok(dir) = std::env::var("FORENSICS_DUMP") {
        std::fs::write(
            format!("{dir}/{name}.json"),
            serde_json::to_string_pretty(v).unwrap(),
        )
        .unwrap();
    }
}

fn no_intent_words(v: &Value, what: &str) {
    let s = v.to_string().to_lowercase();
    for bad in ["insider", "scam", "fraud", "smart money", "certain", "rug"] {
        assert!(!s.contains(bad), "{what} says {bad}");
    }
}

#[tokio::test]
async fn a_run_reads_done_windows_and_finds_coordination_and_paper_trails() {
    let Some(w) = world().await else { return };
    let n = seed(&w).await;
    script_checks(&w, &n);
    let id = job::pass(&w.svc, &w.c, now0())
        .await
        .unwrap()
        .expect("a run");
    let run = store::latest_run(w.pg()).await.unwrap().unwrap();
    assert_eq!(run.id, id);
    assert_eq!(run.coins, i32::from(COINS), "the skipped coin isn't read");
    assert_eq!(
        store::latest_run_with_coins(w.pg()).await.unwrap(),
        Some(id),
        "the run's reports are stored with it"
    );
    assert_eq!(run.report["missing_windows"], 1);
    assert_eq!(run.report["checks"]["tables_read"], 1, "{}", run.report);
    assert!(run.report["checks"]["wallets_checked"].as_u64().unwrap() >= 1);
    assert!(
        run.report["placebo"]["entries_significant"]
            .as_u64()
            .unwrap()
            <= 1
    );
    // The sniper is tagged and left out.
    let (classes, facts) = store::role_of(w.pg(), id, &n.s).await.unwrap().unwrap();
    assert!(classes.contains(&"sniper".to_string()), "{classes:?}");
    assert_eq!(facts["sniper"]["left_out_of_behaviour"], true);
    // X and Y: coordination (co-entries, the same uncommon settings), never ownership.
    let xy = store::links_between(w.pg(), id, &n.x, &n.y).await.unwrap();
    let kinds: HashSet<&str> = xy.iter().map(|l| l.kind.as_str()).collect();
    assert!(kinds.contains("co_entry"), "{kinds:?}");
    assert!(kinds.contains("same_settings"), "{kinds:?}");
    assert!(xy.iter().all(|l| l.channel == "coordination"));
    let co = xy.iter().find(|l| l.kind == "co_entry").unwrap();
    assert_eq!(co.strength, "strong");
    assert_eq!(co.facts["statistic"]["support"], 10);
    assert!(co.facts["statistic"]["q"].as_f64().unwrap() < 0.001);
    assert_eq!(co.coins.len(), 10);
    assert!(!co.txs.is_empty() && co.evidence.contains(&"ab".repeat(32)));
    let gs = store::groups_of_wallet(w.pg(), id, &n.x, None)
        .await
        .unwrap();
    assert_eq!(gs.len(), 1);
    assert_eq!(gs[0].kind, "coordination");
    assert!(gs[0].members.contains(&n.y));
    // Co-entries and settings; the non-atomic methods (§11) may add the
    // overlap and playbook families the planted pair also shows.
    assert!(
        gs[0].families.contains(&"settings".to_string())
            && gs[0].families.contains(&"timing".to_string()),
        "{:?}",
        gs[0].families
    );
    assert!(gs[0].families.iter().all(|f| {
        [
            "timing",
            "settings",
            "holdings",
            "overlap",
            "playbook",
            "price",
            "lifecycle",
            "rhythm",
        ]
        .contains(&f.as_str())
    }));
    // The paper trails: P paid for T1; A funded B; U1's table.
    let pt = store::links_between(w.pg(), id, &n.p, &n.t1).await.unwrap();
    assert_eq!(pt[0].kind, "paid_for");
    assert_eq!(
        (pt[0].a.as_str(), pt[0].strength.as_str()),
        (n.p.as_str(), "strong")
    );
    let ab = store::links_between(w.pg(), id, &n.a, &n.b).await.unwrap();
    assert_eq!(ab[0].kind, "funded");
    assert_eq!(ab[0].channel, "ownership");
    let og = store::groups_of_wallet(w.pg(), id, &n.a, Some("ownership"))
        .await
        .unwrap();
    assert_eq!(og.len(), 1);
    assert!(og[0].members.contains(&n.b));
    let alt = store::alts(w.pg(), std::slice::from_ref(&n.alt))
        .await
        .unwrap();
    assert_eq!(alt[0].authority.as_deref(), Some(n.u1.as_str()));
    assert!(alt[0].evidence.is_some(), "the read is kept");
    let uu = store::links_between(w.pg(), id, &n.u1, &n.u2)
        .await
        .unwrap();
    assert_eq!(uu[0].kind, "alt_authority");
    assert_eq!(uu[0].a, n.u1);
    // P2 acts for many: read, kept, and no link through it.
    let svc = store::services(w.pg()).await.unwrap();
    let p2 = svc.iter().find(|s| s.wallet == n.p2).unwrap();
    assert!(p2.service && p2.evidence.is_some());
    assert!(
        store::links_of(w.pg(), id, &n.p2, None, 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        store::links_between(w.pg(), id, &n.t2, &n.t3)
            .await
            .unwrap()
            .is_empty()
    );
    // The skipped window's wallet is nowhere.
    assert!(
        store::links_of(w.pg(), id, &n.z, None, 10)
            .await
            .unwrap()
            .is_empty()
    );
    let act = store::activity(w.pg(), &n.z, now0() - Span::days(60))
        .await
        .unwrap();
    assert_eq!(act.coins, 0);
    // The filler buyers: no co-trading link among them. (Fillers k and
    // k + 4 buy exactly the same coins by construction, which the
    // rarity-weighted overlap of §11 may report; timing never.)
    let fill = store::links_of(w.pg(), id, &addr(160), Some("coordination"), 10)
        .await
        .unwrap();
    assert!(fill.iter().all(|l| l.kind == "rare_overlap"), "{fill:?}");
    // The size cap: the newest coins first, the rest counted as cut.
    let t = forensics::tape::load(w.pg(), now0() - Span::days(14), now0(), 4000, 30)
        .await
        .unwrap();
    assert!(!t.coins.is_empty() && t.coins.len() < usize::from(COINS));
    assert_eq!(t.cut as usize, usize::from(COINS) - t.coins.len());
    assert_eq!(t.coins[0].mint, mint(COINS - 1), "the newest first");
    assert_eq!(run.report["coins_cut"], 0);
    // The next run: the same groups, the same ids.
    let id2 = job::pass(&w.svc, &w.c, now0() + Span::hours(1))
        .await
        .unwrap()
        .unwrap();
    let gs2 = store::groups_of_wallet(w.pg(), id2, &n.x, None)
        .await
        .unwrap();
    assert_eq!(gs2[0].gid, gs[0].gid);
    no_intent_words(&run.report, "the report");
}

#[tokio::test]
async fn behaviour_is_internal_until_validated_and_paper_trails_are_public() {
    let Some(w) = world().await else { return };
    let n = seed(&w).await;
    script_checks(&w, &n);
    job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    // A reader (a holder, a key): no behavioural link, the words say so.
    let (st, v, cc) = w
        .get(&format!("/api/community/forensics/wallet/{}", n.x), w.rd())
        .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(cc, "private, max-age=60");
    assert_eq!(v["format"], "ownership/2");
    assert_eq!(v["behaviour"]["shown"], false);
    assert!(v["links"].as_array().unwrap().is_empty(), "{}", v["links"]);
    assert!(v["groups"].as_array().unwrap().is_empty());
    assert!(
        v["words"]["notes"][0]
            .as_str()
            .unwrap()
            .contains("being validated")
    );
    assert_eq!(v["activity"]["coins"], 10);
    dump("wallet-visitor", &v);
    no_intent_words(&v, "a wallet's page");
    // Paper trails are public.
    let (_, v, _) = w.get(&format!("/api/v1/wallets/{}", n.b), w.rd()).await;
    dump("wallet-paper-trail", &v);
    let l = &v["links"][0];
    assert_eq!(l["type"], "funded");
    assert_eq!(l["error_rate"]["words"], "not yet measured");
    assert!(l["alternative"].as_str().unwrap().contains("first SOL"));
    assert_eq!(v["groups"][0]["kind"], "ownership");
    // The owner sees behaviour, marked internal.
    let (_, v, cc) = w
        .get(
            &format!("/api/community/forensics/wallet/{}", n.x),
            Some(OWNER),
        )
        .await;
    assert_eq!(cc, "private, max-age=60");
    let co = v["links"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["type"] == "co_entry")
        .cloned()
        .unwrap();
    assert_eq!(co["internal"], true);
    assert_eq!(co["claim"], "coordination, not ownership");
    dump("wallet-owner", &v);
    // On, but nothing measured: still hidden, and still said to be validated.
    w.set("public_links", json!(true)).await;
    let (_, v, _) = w.get(&format!("/api/v1/wallets/{}", n.x), w.rd()).await;
    assert!(v["links"].as_array().unwrap().is_empty());
    assert_eq!(v["behaviour"]["shown"], false);
    // Measured above the bar for one type only: still hidden (the pair's
    // other family isn't measured; groups need every type measured).
    let measure = |kind: &'static str, strength: &'static str, p: f64| {
        let pg = w.pg().clone();
        async move {
            sqlx::query(
                "INSERT INTO community_forensics_validation
                     (type, strength, method, precision_rate, error_rate, n, measured_at)
                 VALUES ($1, $2, 'masked_funding', $3, $4, 200, now())",
            )
            .bind(kind)
            .bind(strength)
            .bind(p)
            .bind(1.0 - p)
            .execute(&pg)
            .await
            .unwrap();
            independent_families(&pg).await;
        }
    };
    measure("same_settings", "moderate", 0.8).await;
    w.c.reads.answers.clear();
    let (_, v, _) = w.get(&format!("/api/v1/wallets/{}", n.x), w.rd()).await;
    assert!(v["groups"].as_array().unwrap().is_empty());
    let shown: Vec<&str> = v["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|l| l["type"].as_str())
        .collect();
    assert!(!shown.contains(&"same_settings"), "below 90%: {shown:?}");
    // Both measured above the bar: the pair (two families) and its group show
    // (a group shows only with every type among its links measured: the
    // non-atomic types the planted pair also has, §11, too).
    measure("co_entry", "strong", 0.95).await;
    measure("same_settings", "moderate", 0.93).await;
    for kind in [
        "rare_overlap",
        "same_playbook",
        "split_buy",
        "exit_level",
        "co_excite",
    ] {
        for strength in ["moderate", "weak"] {
            measure(kind, strength, 0.92).await;
        }
    }
    w.c.reads.answers.clear();
    let (_, v, _) = w.get(&format!("/api/v1/wallets/{}", n.x), w.rd()).await;
    let shown: HashSet<&str> = v["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|l| l["type"].as_str())
        .collect();
    assert!(
        shown.contains("co_entry") && shown.contains("same_settings"),
        "{shown:?}"
    );
    assert_eq!(v["groups"][0]["kind"], "coordination");
    dump("wallet-public", &v);
    let co = v["links"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["type"] == "co_entry")
        .unwrap();
    assert_eq!(co["internal"], false);
    assert!(co["error_rate"]["value"].as_f64().unwrap() < 0.06);
    // Do they move together?
    let (st, v, _) = w
        .get(&format!("/api/v1/wallets/{}/together/{}", n.x, n.y), w.rd())
        .await;
    assert_eq!(st, 200);
    assert_eq!(v["verdict"], "coordination");
    dump("pair-public", &v);
    let (_, v, _) = w
        .get(&format!("/api/v1/wallets/coins/{}", mint(0)), w.rd())
        .await;
    dump("coin-public", &v);
    let (_, v, _) = w.get("/api/v1/wallets/methods", w.rd()).await;
    dump("methods-public", &v);
    no_intent_words(&v, "a pair");
}

#[tokio::test]
async fn the_routes_coin_page_keys_mcp_and_ask() {
    let Some(w) = world().await else { return };
    let n = seed(&w).await;
    script_checks(&w, &n);
    job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    // A coin: coverage, the early buyers' roles, the paper-trail group.
    let (st, v, _) = w
        .get(&format!("/api/v1/wallets/coins/{}", mint(3)), w.rd())
        .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["coverage"]["read"], true);
    assert_eq!(v["symbol"], "C3");
    let roles = v["early_buying"]["roles"].as_array().unwrap();
    assert!(roles.iter().any(|r| r["role"] == "sniper"));
    // Each class says whether it is left out of the behaviour tests: a
    // template wallet stays in (its links are capped instead).
    for r in roles {
        let kept = r["role"] == "template";
        assert_eq!(r["left_out_of_behaviour"], json!(!kept), "{r}");
    }
    let g = &v["groups"]["ownership"][0];
    assert_eq!(g["members_here"], 2);
    assert!(g["early_buying_pct"].as_f64().unwrap() > 0.0);
    assert!(v["groups"]["coordination"].as_array().unwrap().is_empty());
    dump("coin-visitor", &v);
    // The skipped coin: missing, not quiet.
    let (_, v, _) = w
        .get(
            &format!("/api/community/forensics/coin/{}", mint(COINS)),
            w.rd(),
        )
        .await;
    assert_eq!(v["coverage"]["read"], false);
    assert!(v["words"]["headline"].as_str().unwrap().contains("missing"));
    dump("coin-missing", &v);
    // The methods.
    let (st, v, _) = w.get("/api/v1/wallets/methods", w.rd()).await;
    assert_eq!(st, 200);
    dump("methods-visitor", &v);
    assert_eq!(v["validated"], false);
    assert!(v["types"].as_array().unwrap().len() >= 18);
    assert!(
        v["summary"]["coordination_groups"].is_null(),
        "no behavioural counts"
    );
    assert_eq!(v["summary"]["coins"], i64::from(COINS));
    no_intent_words(&v, "the methods");
    let (st, v, _) = w.get("/api/community/forensics", Some(OWNER)).await;
    assert_eq!(st, 200);
    assert!(
        v["summary"]["report"].is_object(),
        "the owner's whole report"
    );
    // Keys: deep and bulk.
    let (st, v, _) = w
        .get(&format!("/api/v1/wallets/{}?deep=1", n.x), None)
        .await;
    assert_eq!((st, v["code"].as_str()), (401, Some("needs_key")));
    let (st, _, cc) = w
        .get(&format!("/api/v1/wallets/{}?deep=1", n.x), Some(OWNER))
        .await;
    assert_eq!((st, cc.as_str()), (200, "private, max-age=60"));
    let (st, _, _) = w
        .get(&format!("/api/v1/wallets?addresses={}", n.x), None)
        .await;
    assert_eq!(st, 401);
    let (st, v, _) = w
        .get(
            &format!("/api/v1/wallets?addresses={},{},nope", n.x, n.b),
            Some(OWNER),
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(v["count"], 2);
    assert_eq!(v["missing"][0]["error"], "bad_request");
    let (st, v, _) = w.get("/api/v1/wallets/schema.json", None).await;
    assert_eq!(st, 200);
    assert_eq!(v["properties"]["format"]["const"], "ownership/2");
    let (st, _, _) = w.get("/api/v1/wallets/not-an-address", w.rd()).await;
    assert_eq!(st, 400);
    // The community's own coin is left out.
    let (st, _, _) = w
        .get(
            &format!("/api/v1/wallets/coins/{}", Pubkey::new([200; 32])),
            w.rd(),
        )
        .await;
    assert_eq!(st, 403);
    // For now the section is for holders: no answer without a key or a
    // holder's session, on any route, in words that say so; the schema is
    // documentation and stays open (above).
    let site = [
        "/api/community/forensics".to_string(),
        format!("/api/community/forensics/wallet/{}", n.x),
        format!("/api/community/forensics/wallet/{}/together/{}", n.a, n.b),
        format!("/api/community/forensics/coin/{}", mint(3)),
    ];
    for p in &site {
        let (st, v, cc) = w.get(p, None).await;
        assert_eq!((st, v["code"].as_str()), (401, Some("signed_out")), "{p}");
        assert!(
            v["error"]
                .as_str()
                .unwrap()
                .starts_with("Wallet Forensics is currently for MATRIOSHKA holders"),
            "{v}"
        );
        assert_eq!(v["min_hold"], 200_000.0);
        assert_eq!(cc, "no-store");
        // An unknown key is no key.
        let (st, _, _) = w.get(p, Some("mba_unknown")).await;
        assert_eq!(st, 401, "{p}");
    }
    let api = [
        "/api/v1/wallets/methods".to_string(),
        format!("/api/v1/wallets/{}", n.x),
        format!("/api/v1/wallets/{}/together/{}", n.a, n.b),
        format!("/api/v1/wallets/coins/{}", mint(3)),
        format!("/api/v1/wallets?addresses={}", n.x),
    ];
    for p in &api {
        // `/api/v1` lets one address make 10 requests a second, and agent
        // tokens count there as visitors: a new second for each route.
        tokio::time::sleep(Duration::from_millis(1100)).await;
        let (st, v, _) = w.get(p, None).await;
        assert_eq!((st, v["code"].as_str()), (401, Some("needs_key")), "{p}");
        assert!(
            v["error"].as_str().unwrap().contains("Developer keys"),
            "{v}"
        );
        let (st, v, cc) = w.get(p, w.rd()).await;
        assert_eq!((st, cc.as_str()), (200, "private, max-age=60"), "{p}: {v}");
    }
    // The owner's token, on the site too.
    for p in &site {
        let (st, _, _) = w.get(p, Some(OWNER)).await;
        assert_eq!(st, 200, "{p}");
    }
    // Every answer varies by the caller's token and cookie.
    let r = w
        .http
        .get(format!("{}{}", w.url, site[1]))
        .bearer_auth(&w.key)
        .send()
        .await
        .unwrap();
    assert_eq!(r.headers()["vary"], "Authorization, Cookie");
    // The page's gate: open to anyone, no forensics data in it.
    let (st, v, cc) = w.get("/api/community/forensics/access", None).await;
    assert_eq!((st, cc.as_str()), (200, "no-store"));
    assert_eq!(
        (
            v["open"].as_bool(),
            v["signed_in"].as_bool(),
            v["code"].as_str()
        ),
        (Some(false), Some(false), Some("signed_out"))
    );
    assert_eq!(v["min_hold"], 200_000.0);
    assert!(v.get("links").is_none() && v.get("summary").is_none());
    let (_, v, _) = w.get("/api/community/forensics/access", Some(OWNER)).await;
    assert_eq!(v["open"], true);
    // The minimum is the owner's setting.
    mb_store::mind::set_setting(
        w.pg(),
        "community.wallets.min_hold",
        &json!(300_000),
        "test",
    )
    .await
    .unwrap();
    let (_, v, _) = w.get(&site[0], None).await;
    assert_eq!(v["min_hold"], 300_000.0);
    assert!(v["error"].as_str().unwrap().contains("300,000"), "{v}");
    mb_store::mind::set_setting(
        w.pg(),
        "community.wallets.min_hold",
        &json!(200_000),
        "test",
    )
    .await
    .unwrap();
    // MCP: listed; refused without a key (as /api/v1/wallets), the same
    // answers with an agent's token.
    let tools_list = mcp::with(&w.svc, json!([]));
    assert_eq!(tools_list[0]["name"], "wallets");
    assert!(
        tools_list[0]["description"]
            .as_str()
            .unwrap()
            .contains("currently for MATRIOSHKA holders")
    );
    for args in [
        json!({"wallet": n.a, "with": n.b}),
        json!({"coin": mint(3)}),
        json!({}),
    ] {
        let e = mcp::call(&w.svc, &Actor::Public, &args).await.unwrap_err();
        let words = err_words(e);
        assert!(
            words.contains("currently for MATRIOSHKA holders"),
            "{words}"
        );
    }
    let v = mcp::call(&w.svc, &w.agent(), &json!({"wallet": n.a, "with": n.b}))
        .await
        .unwrap();
    assert_eq!(v["verdict"], "paper_trail");
    dump("pair-paper-trail", &v);
    let v = mcp::call(&w.svc, &w.agent(), &json!({"coin": mint(3)}))
        .await
        .unwrap();
    assert_eq!(v["kind"], "coin");
    // MCP's coin answer leaves the map's fields out (agents never draw
    // them; the site and /api/v1 carry them).
    for k in [
        "buyers",
        "buyers_total",
        "trades",
        "trades_cut",
        "edges",
        "edges_cut",
    ] {
        assert!(v.get(k).is_none(), "{k}: {v}");
    }
    let v = mcp::call(&w.svc, &w.agent(), &json!({})).await.unwrap();
    assert_eq!(v["kind"], "methods");
    // Ask: the two lookups, with no full wallet in what the model reads,
    // for a holder of the section's minimum only.
    let settings = AskSettings::from_settings(&mb_service::settings::load(w.pg()).await.unwrap());
    // What Ask's gate read when each turn began is carried on the turn
    // (`held`, `staked`): 100,000 held + 50,000 staked is Ask's minimum, not
    // this one's; the demo asks as no wallet.
    let (holder, small) = (addr(240), addr(241));
    for (asker, held, staked, why) in [
        (
            small.as_str(),
            100_000.0,
            50_000.0,
            "this wallet has 150,000",
        ),
        ("brain:demo", 0.0, 0.0, "wasn't asked by one"),
        (holder.as_str(), 0.0, 0.0, "this wallet has 0"),
    ] {
        let mut cx = tools::Ctx {
            svc: &w.svc,
            c: &w.c,
            ip: "127.0.0.1",
            now: w.c.now(),
            ours: HashSet::new(),
            checks: 0,
            wallet: asker,
            turn: 1,
            question: "Who's behind the early buying?",
            settings: &settings,
            acquiring: vec![],
            suggest: None,
            held,
            staked,
            stake_note: None,
        };
        for (tool, input) in [
            ("early_buyers", json!({"mint": mint(3)})),
            ("wallets_together", json!({"wallets": [n.a, n.b]})),
        ] {
            let Err(miss) = tools::run(&mut cx, tool, &input).await else {
                panic!("{asker} {tool}: answered");
            };
            assert_eq!(miss.outcome, "refused", "{asker} {tool}");
            assert!(
                miss.words
                    .starts_with("Wallet Forensics is currently for wallets holding or staking at least 200,000 MATRIOSHKA")
                    && miss.words.contains(why),
                "{asker} {tool}: {}",
                miss.words
            );
        }
    }
    // 150,000 held + 50,000 staked: in. A turn that began before midnight UTC
    // and looks it up after (no allowance for the new day) is judged on what
    // it began with (review F2).
    let mut cx = tools::Ctx {
        svc: &w.svc,
        c: &w.c,
        ip: "127.0.0.1",
        now: (w.c.now() + Span::days(1))
            .date_naive()
            .and_hms_opt(0, 0, 5)
            .unwrap()
            .and_utc(),
        ours: HashSet::new(),
        checks: 0,
        wallet: &holder,
        turn: 1,
        question: "Who's behind the early buying?",
        settings: &settings,
        acquiring: vec![],
        suggest: None,
        held: 150_000.0,
        staked: 50_000.0,
        stake_note: None,
    };
    let out = tools::run(&mut cx, "early_buyers", &json!({"mint": mint(3)}))
        .await
        .unwrap();
    assert_eq!(out.outcome, "found");
    assert_eq!(out.kind, "forensics_coin");
    let body = out.body.to_string();
    for full in [&n.a, &n.b, &n.s, &n.x, &n.y] {
        assert!(
            !body.contains(full.as_str()),
            "a full wallet in what the model reads"
        );
    }
    assert!(body.contains("being validated"));
    let out = tools::run(&mut cx, "wallets_together", &json!({"wallets": [n.a, n.b]}))
        .await
        .unwrap();
    assert_eq!(out.outcome, "found");
    assert_eq!(out.body["pairs"][0]["verdict"], "paper_trail");
    let body = out.body.to_string();
    assert!(!body.contains(n.a.as_str()) && !body.contains(n.b.as_str()));
    assert!(body.contains(&format!("{}…", &n.a[..4])));
    let miss = tools::run(&mut cx, "wallets_together", &json!({"wallets": [n.a]})).await;
    assert!(miss.is_err());
    no_intent_words(&out.body, "Ask's answer");
    forensics::Cfg::load(w.pg()).await.unwrap();
}

// ---- review fixes (F1–F19), against stored runs made by hand ----

fn link_row(a: &str, b: &str, kind: &str, strength: &str) -> store::LinkRow {
    let ty = mb_service::community::forensics::model::of(kind).unwrap();
    store::LinkRow {
        a: a.into(),
        b: b.into(),
        kind: kind.into(),
        channel: ty.channel.word().into(),
        family: ty.family.into(),
        strength: strength.into(),
        via: String::new(),
        coins: vec![],
        txs: vec![tx(&format!("{a}{b}{kind}"))],
        evidence: vec![],
        facts: json!({"words": format!("{kind} between them"), "method": ty.method}),
    }
}

fn group_row(
    gid: &str,
    kind: &str,
    members: &[&str],
    types: &[&str],
    families: &[&str],
) -> store::GroupRow {
    store::GroupRow {
        gid: gid.into(),
        kind: kind.into(),
        strength: "strong".into(),
        size: members.len() as i32,
        core: members.iter().take(2).map(|m| m.to_string()).collect(),
        members: members.iter().map(|m| m.to_string()).collect(),
        coins: vec![],
        types: types.iter().map(|m| m.to_string()).collect(),
        families: families.iter().map(|m| m.to_string()).collect(),
        robustness: 1.0,
        capped: false,
        facts: json!({"words": format!("{} wallets", members.len())}),
    }
}

async fn stored_run(w: &World, links: &[store::LinkRow], groups: &[store::GroupRow]) -> i64 {
    store::insert_run(
        w.pg(),
        &store::NewRun {
            method: "test",
            built_at: now0(),
            from_at: now0() - Span::days(14),
            to_at: now0(),
            coins: 1,
            wallets: 1,
            alarm: false,
            report: &json!({}),
            links,
            groups,
            roles: &[],
        },
    )
    .await
    .unwrap()
}

async fn measure(w: &World, kind: &str, strength: &str, p: f64) {
    sqlx::query(
        "INSERT INTO community_forensics_validation
             (type, strength, method, precision_rate, error_rate, n, measured_at)
         VALUES ($1, $2, 'masked_funding', $3, $4, 200, now())",
    )
    .bind(kind)
    .bind(strength)
    .bind(p)
    .bind(1.0 - p)
    .execute(w.pg())
    .await
    .unwrap();
    independent_families(w.pg()).await;
}

/// A measured validation pass that showed every pair of coordination
/// families close to independent (the two-family bar counts only those).
async fn independent_families(pg: &sqlx::PgPool) {
    sqlx::query(
        "INSERT INTO community_forensics_reports
             (method, suite, measured_at, trigger, state, independent, report, markdown)
         VALUES ('ownership/2.0', 'validation/1', now(), 'owner', 'measured',
                 ARRAY['holdings+settings', 'holdings+timing', 'settings+timing'], '{}', '')",
    )
    .execute(pg)
    .await
    .unwrap();
}

/// F1: a group is gated on all its links, not on the page a visitor sees;
/// F10: a wallet's links are gated before the display limit, paper trails
/// first.
#[tokio::test]
async fn groups_and_links_are_gated_on_everything_before_any_limit() {
    let Some(w) = world().await else { return };
    let (a, b) = (addr(100), addr(101));
    // A group of 8: 28 strong co-entries (validated) and one weak
    // same_settings (not measured), past the first 20 by strength.
    let ms: Vec<String> = (0..8).map(|i| addr(120 + i)).collect();
    let mut links = vec![];
    for i in 0..8 {
        for j in i + 1..8 {
            links.push(link_row(&ms[i], &ms[j], "co_entry", "strong"));
        }
    }
    links.push(link_row(&ms[0], &ms[1], "same_settings", "weak"));
    // A wallet with 60 strong single-family co-entries and one paper trail.
    for k in 0..60u8 {
        links.push(link_row(&a, &addr(180 + (k % 60)), "co_entry", "strong"));
    }
    links.push(link_row(&b, &a, "funded", "moderate"));
    let refs: Vec<&str> = ms.iter().map(String::as_str).collect();
    let groups = vec![group_row(
        "g8",
        "coordination",
        &refs,
        &["co_entry", "same_settings"],
        &["settings", "timing"],
    )];
    stored_run(&w, &links, &groups).await;
    w.set("public_links", json!(true)).await;
    measure(&w, "co_entry", "strong", 0.95).await;
    measure(&w, "same_settings", "moderate", 0.95).await;
    w.c.reads.answers.clear();
    let (_, v, _) = w.get(&format!("/api/v1/wallets/{}", ms[2]), w.rd()).await;
    assert!(
        v["groups"].as_array().unwrap().is_empty(),
        "an unmeasured link inside: {}",
        v["groups"]
    );
    let (_, v, _) = w
        .get(&format!("/api/v1/wallets/{}", ms[2]), Some(OWNER))
        .await;
    assert_eq!(
        v["groups"][0]["internal"], true,
        "the owner sees it, marked internal (F4)"
    );
    // F10: the paper trail is there for a visitor despite 60 gated links.
    let (_, v, _) = w.get(&format!("/api/v1/wallets/{a}"), w.rd()).await;
    let ls = v["links"].as_array().unwrap();
    assert!(ls.iter().any(|l| l["type"] == "funded"), "{ls:?}");
    assert!(
        ls.iter().all(|l| l["channel"] == "ownership"),
        "single-family co-entries stay hidden"
    );
}

/// F2: once behaviour is public, a pair's answer doesn't tell that a hidden
/// finding exists; F14: a group holding both counts in the verdict.
#[tokio::test]
async fn pairs_tell_nothing_hidden_and_count_shared_groups() {
    let Some(w) = world().await else { return };
    let (a, b, c, d) = (addr(100), addr(101), addr(102), addr(103));
    let (e, f) = (addr(104), addr(105));
    let links = vec![
        // a-b: one hidden co-entry (one family).
        link_row(&a, &b, "co_entry", "strong"),
        // c and d share a group through e, with no direct link.
        link_row(&e, &c, "funded", "strong"),
        link_row(&e, &d, "funded", "strong"),
    ];
    let groups = vec![group_row(
        "own3",
        "ownership",
        &[&e, &c, &d],
        &["funded"],
        &["funding"],
    )];
    stored_run(&w, &links, &groups).await;
    w.set("public_links", json!(true)).await;
    measure(&w, "co_entry", "strong", 0.95).await;
    w.c.reads.answers.clear();
    let (_, hidden, _) = w
        .get(&format!("/api/v1/wallets/{a}/together/{b}"), w.rd())
        .await;
    let (_, nothing, _) = w
        .get(&format!("/api/v1/wallets/{a}/together/{f}"), w.rd())
        .await;
    assert_eq!(hidden["verdict"], "none_found");
    assert_eq!(
        hidden["words"]["notes"], nothing["words"]["notes"],
        "no tell"
    );
    assert_eq!(hidden["links"], json!([]));
    let (_, v, _) = w
        .get(&format!("/api/v1/wallets/{c}/together/{d}"), w.rd())
        .await;
    assert_eq!(v["verdict"], "paper_trail", "{v}");
    assert!(
        v["words"]["headline"]
            .as_str()
            .unwrap()
            .contains("through its other members")
    );
    assert_eq!(v["groups"][0]["id"], "own3");
    dump("pair-group", &v);
}

/// F6: MATRIOSHKA's own pool is refused like its mint; F3: Ask names each
/// wallet once whatever the order; F13: the methods give each type's rate at
/// the strengths it can have; F9: the tape's indexes by coin and time.
#[tokio::test]
async fn own_pool_refused_ask_dedups_methods_strengths_and_indexes() {
    let Some(w) = world().await else { return };
    let n = seed(&w).await;
    job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    let own_mint = Pubkey::new([200; 32]).to_string();
    let own_pool = addr(199);
    mb_store::community::insert_graduation(
        w.pg(),
        &mb_store::community::NewGraduation {
            pool: own_pool.clone(),
            mint: own_mint.clone(),
            signature: "own-grad".into(),
            slot: 1,
            graduated_at: now0(),
            seen_at: now0(),
            symbol: Some("MATRIOSHKA".into()),
            name: None,
            decimals: Some(6),
            base_raw: 1,
            quote_raw: 1,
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
    let (st, v, _) = w
        .get(&format!("/api/v1/wallets/coins/{own_pool}"), w.rd())
        .await;
    assert_eq!((st, v["code"].as_str()), (403, Some("own_coin")));
    let e = mcp::call(&w.svc, &w.agent(), &json!({"coin": own_pool})).await;
    assert!(err_words(e.unwrap_err()).contains("MATRIOSHKA, the community's own coin"));
    // Ask: [A, B, A] is the pair A-B.
    let settings = AskSettings::from_settings(&mb_service::settings::load(w.pg()).await.unwrap());
    let holder = addr(240);
    let mut cx = tools::Ctx {
        svc: &w.svc,
        c: &w.c,
        ip: "127.0.0.1",
        now: w.c.now(),
        ours: HashSet::new(),
        checks: 0,
        wallet: &holder,
        turn: 1,
        question: "Do these move together?",
        settings: &settings,
        acquiring: vec![],
        suggest: None,
        held: 250_000.0,
        staked: 0.0,
        stake_note: None,
    };
    let out = tools::run(
        &mut cx,
        "wallets_together",
        &json!({"wallets": [n.a, n.b, n.a]}),
    )
    .await
    .unwrap();
    assert_eq!(out.body["pairs"].as_array().unwrap().len(), 1);
    assert_eq!(out.body["pairs"][0]["verdict"], "paper_trail");
    // The methods: each type's rate at its own strengths.
    let (_, v, _) = w.get("/api/v1/wallets/methods", w.rd()).await;
    let ss = v["types"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["type"] == "same_settings")
        .unwrap()
        .clone();
    assert_eq!(ss["strengths"], json!(["moderate", "weak"]));
    assert!(ss["error_rate"]["moderate"].is_object() && ss["error_rate"].get("strong").is_none());
    let idx: Vec<String> = sqlx::query_scalar(
        "SELECT indexname FROM pg_indexes WHERE indexname IN
             ('community_wallet_fingerprints_mint', 'community_wallet_destinations_mint')",
    )
    .fetch_all(w.pg())
    .await
    .unwrap();
    assert_eq!(idx.len(), 2);
}

/// F16: a relayer-rule check older than a week is read again; F19: a
/// coin whose tape is gone reads as expired, never as zero buyers.
#[tokio::test]
async fn stale_checks_refresh_and_expired_coins_say_so() {
    let Some(w) = world().await else { return };
    let n = seed(&w).await;
    script_checks(&w, &n);
    // P2 was read ten days ago as not a service.
    store::put_service(
        w.pg(),
        &store::ServiceRow {
            wallet: n.p2.clone(),
            service: false,
            transactions: 3,
            span_s: Some(1_000_000),
            evidence: None,
            read_at: now0() - Span::days(10),
        },
    )
    .await
    .unwrap();
    job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    let svc = store::services(w.pg()).await.unwrap();
    let p2 = svc.iter().find(|s| s.wallet == n.p2).unwrap();
    assert!(p2.service, "read again and found acting for many");
    // Coin 3's tape pruned: expired.
    sqlx::query("UPDATE community_wallet_windows SET pruned_at = now() WHERE mint = $1")
        .bind(mint(3))
        .execute(w.pg())
        .await
        .unwrap();
    sqlx::query("DELETE FROM community_wallet_swaps WHERE mint = $1")
        .bind(mint(3))
        .execute(w.pg())
        .await
        .unwrap();
    w.c.reads.answers.clear();
    let (_, v, _) = w
        .get(&format!("/api/v1/wallets/coins/{}", mint(3)), w.rd())
        .await;
    assert_eq!(v["coverage"]["read"], false);
    assert_eq!(v["coverage"]["expired"], true);
    assert_eq!(v["coverage"]["windows"][0]["state"], "expired");
    assert!(
        v["early_buying"]["wallets"].is_null(),
        "never zero: {}",
        v["early_buying"]
    );
    assert!(v["words"]["headline"].as_str().unwrap().contains("expired"));
    dump("coin-expired", &v);
}

/// The data layer's coverage rule: a window read to its end with
/// transactions it couldn't read in full isn't `complete`: missing, left out
/// of every statistic and said so, never counted as observed.
#[tokio::test]
async fn incomplete_windows_are_missing_not_observed() {
    let Some(w) = world().await else { return };
    let n = seed(&w).await;
    sqlx::query("UPDATE community_wallet_windows SET unread = 2 WHERE mint = $1")
        .bind(mint(0))
        .execute(w.pg())
        .await
        .unwrap();
    let id = job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    let run = store::latest_run(w.pg()).await.unwrap().unwrap();
    assert_eq!(run.id, id);
    assert_eq!(run.coins, i32::from(COINS) - 1, "coin 0 isn't observed");
    assert_eq!(
        run.report["missing_windows"], 2,
        "the skipped one and the incomplete one"
    );
    // P paid T1's fee only in coin 0: no link from an incomplete window.
    assert!(
        store::links_between(w.pg(), id, &n.p, &n.t1)
            .await
            .unwrap()
            .is_empty()
    );
    let (_, v, _) = w
        .get(&format!("/api/v1/wallets/coins/{}", mint(0)), w.rd())
        .await;
    assert_eq!(v["coverage"]["read"], false);
    assert_eq!(v["coverage"]["windows"][0]["state"], "incomplete");
    assert!(
        v["coverage"]["words"][0]
            .as_str()
            .unwrap()
            .contains("couldn't be read in full")
    );
    assert!(v["early_buying"]["wallets"].is_null());
}

// ---- the pictures, the scanner and the group answer (§7a) and the
// holders' setting (§6) ----

/// A wallet address for the larger seeded coins (beyond `addr`'s 256).
fn addr2(k: u16) -> String {
    let mut b = [7u8; 32];
    b[0] = (k >> 8) as u8;
    b[1] = k as u8;
    Pubkey::new(b).to_string()
}

fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap()
}

fn find<'a>(v: &'a Value, key: &str, want: &str) -> Option<&'a Value> {
    arr(v).iter().find(|x| x[key] == want)
}

fn close(x: &Value, want: f64) -> bool {
    x.as_f64().is_some_and(|f| (f - want).abs() < 1e-6)
}

/// Names A as coin `i`'s creator in an ownership map.
async fn creator_doc(w: &World, i: u8, creator: &str) {
    sqlx::query(
        "INSERT INTO community_ownership_docs (mint, pool, stage, slot, band, depth, traced, complete, built_at, doc)
         VALUES ($1, $2, '15m', 1, 0, 1, 1, true, now(), $3)",
    )
    .bind(mint(i))
    .bind(pool(i))
    .bind(json!({"creator": {"wallet": creator}}))
    .execute(w.pg())
    .await
    .unwrap();
}

/// The coin answer's map and timeline on the seeded tape: the buyers with
/// their first buy, role (as the wallet answer's), groups, creator and the
/// filters' classes; the trades earliest first; the links among them gated
/// (a visitor sees paper trails only, the owner the coordination marked
/// internal, a holder with the setting on marked unvalidated).
#[tokio::test]
async fn the_coin_answer_draws_its_buyers_trades_and_links() {
    let Some(w) = world().await else { return };
    let n = seed(&w).await;
    script_checks(&w, &n);
    job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    creator_doc(&w, 3, &n.a).await;
    w.c.reads.answers.clear();
    let (st, v, _) = w
        .get(&format!("/api/v1/wallets/coins/{}", mint(3)), w.rd())
        .await;
    assert_eq!(st, 200, "{v}");
    dump("coin-visual-visitor", &v);
    let buyers = arr(&v["buyers"]);
    assert_eq!(v["buyers_total"], v["early_buying"]["wallets"]);
    assert_eq!(buyers.len() as u64, v["buyers_total"].as_u64().unwrap());
    let sols: Vec<f64> = buyers
        .iter()
        .map(|b| b["sol_in"].as_f64().unwrap())
        .collect();
    assert!(sols.windows(2).all(|p| p[0] >= p[1]), "{sols:?}");
    // X's first buy: 311 slots of 0.4 s after graduation.
    let x = find(&v["buyers"], "wallet", &n.x).unwrap();
    assert!(close(&x["first_s"], 124.4), "{x}");
    assert_eq!(
        x["short"],
        format!("{}…{}", &n.x[..4], &n.x[n.x.len() - 4..])
    );
    assert_eq!(
        (x["buys"].as_i64(), x["sells"].as_i64()),
        (Some(1), Some(0))
    );
    assert!(close(&x["sol_in"], 0.1) && close(&x["sol_out"], 0.0));
    // The sniper: its class, left out of the behaviour tests.
    let s = find(&v["buyers"], "wallet", &n.s).unwrap();
    assert_eq!(s["role"], "sniper");
    assert!(arr(&s["roles"]).contains(&json!("sniper")));
    assert_eq!(s["left_out"], true);
    assert_eq!(x["left_out"], false);
    // A created the coin (its map says so): its role, as its own answer's.
    let a = find(&v["buyers"], "wallet", &n.a).unwrap();
    assert_eq!(
        (a["creator"].as_bool(), a["role"].as_str()),
        (Some(true), Some("creator"))
    );
    let (_, wa, _) = w.get(&format!("/api/v1/wallets/{}", n.a), w.rd()).await;
    assert_eq!(wa["role"], a["role"]);
    let (_, wx, _) = w.get(&format!("/api/v1/wallets/{}", n.x), w.rd()).await;
    assert_eq!(wx["role"], x["role"]);
    // A and B: in the paper-trail group the answer returns.
    let gid = v["groups"]["ownership"][0]["id"].as_str().unwrap();
    assert_eq!(a["groups"], json!([gid]));
    let b = find(&v["buyers"], "wallet", &n.b).unwrap();
    assert_eq!(b["groups"], json!([gid]));
    assert_eq!(x["groups"], json!([]), "coordination isn't shown yet");
    // The trades: earliest first, the listed buyers' only.
    let trades = arr(&v["trades"]);
    assert_eq!(v["trades_cut"], false);
    let ts: Vec<f64> = trades.iter().map(|t| t["t"].as_f64().unwrap()).collect();
    assert!(ts.windows(2).all(|p| p[0] <= p[1]), "{ts:?}");
    let listed: HashSet<&str> = buyers
        .iter()
        .map(|b| b["wallet"].as_str().unwrap())
        .collect();
    assert!(
        trades
            .iter()
            .all(|t| listed.contains(t["wallet"].as_str().unwrap()))
    );
    let xt = find(&v["trades"], "wallet", &n.x).unwrap();
    assert!(close(&xt["t"], 124.4) && xt["side"] == "buy" && close(&xt["sol"], 0.1));
    // The links among them: a visitor sees the paper trail, never the
    // coordination (no count either).
    let edges = arr(&v["edges"]);
    assert_eq!(v["edges_cut"], false);
    assert!(
        edges
            .iter()
            .any(|e| e["type"] == "funded" && e["a"] == n.a && e["b"] == n.b),
        "{edges:?}"
    );
    assert!(
        edges.iter().all(|e| e["channel"] == "ownership"),
        "{edges:?}"
    );
    assert!(
        edges
            .iter()
            .all(|e| e["internal"] == false && e.get("unvalidated").is_none())
    );
    no_intent_words(&v, "the coin's map");
    // The owner: the coordination too, marked internal.
    let (_, v, _) = w
        .get(&format!("/api/v1/wallets/coins/{}", mint(3)), Some(OWNER))
        .await;
    dump("coin-visual-owner", &v);
    let co = arr(&v["edges"])
        .iter()
        .find(|e| e["type"] == "co_entry")
        .expect("the owner sees X and Y move together");
    assert_eq!(
        (&co["internal"], co.get("unvalidated")),
        (&json!(true), None)
    );
    let x = find(&v["buyers"], "wallet", &n.x).unwrap();
    assert_eq!(
        arr(&x["groups"]).len(),
        1,
        "X's coordination group, for the owner"
    );
    // Holders with the owner's setting on: the coordination, marked
    // unvalidated (not internal); paper trails unmarked.
    w.set("holders_see_unvalidated", json!(true)).await;
    let (_, v, _) = w
        .get(
            &format!("/api/community/forensics/coin/{}", mint(3)),
            w.rd(),
        )
        .await;
    dump("coin-visual-unvalidated", &v);
    assert_eq!(v["behaviour"]["shown"], true);
    assert_eq!(v["behaviour"]["unvalidated"], true);
    let co = arr(&v["edges"])
        .iter()
        .find(|e| e["type"] == "co_entry")
        .unwrap();
    assert_eq!(
        (&co["unvalidated"], &co["internal"]),
        (&json!(true), &json!(false))
    );
    let f = arr(&v["edges"])
        .iter()
        .find(|e| e["type"] == "funded")
        .unwrap();
    assert!(f.get("unvalidated").is_none() && f["internal"] == false);
    let cg = &v["groups"]["coordination"][0];
    assert_eq!(
        (&cg["unvalidated"], &cg["internal"]),
        (&json!(true), &json!(false))
    );
    assert!(
        arr(&v["words"]["notes"])
            .iter()
            .any(|x| x.as_str().unwrap().contains("not yet validated"))
    );
    // The owner's view doesn't change with it.
    let (_, v, _) = w
        .get(&format!("/api/v1/wallets/coins/{}", mint(3)), Some(OWNER))
        .await;
    let co = arr(&v["edges"])
        .iter()
        .find(|e| e["type"] == "co_entry")
        .unwrap();
    assert_eq!(
        (&co["internal"], co.get("unvalidated")),
        (&json!(true), None)
    );
    assert_eq!(v["behaviour"]["unvalidated"], false);
    // A coin not read: nothing drawn, and missing is never zero.
    let (_, v, _) = w
        .get(&format!("/api/v1/wallets/coins/{}", mint(COINS)), w.rd())
        .await;
    assert_eq!(
        (&v["buyers"], &v["trades"], &v["edges"], &v["buyers_total"]),
        (&json!([]), &json!([]), &json!([]), &Value::Null)
    );
}

/// A coin with `n` buyers, 21 swaps each (17 buys, 4 sells), wallet k
/// spending k + 1 thousandths of a SOL a buy.
async fn many_buyers(w: &World, i: u8, n: u16) -> Vec<String> {
    graduate(w, i).await;
    window(w, i, "done").await;
    let ws: Vec<String> = (0..n).map(addr2).collect();
    sqlx::query(
        "INSERT INTO community_wallet_swaps
             (at, slot, signature, ix, venue, mint, pool, wallet, buy, token_raw, sol_raw, wallet_sol_raw,
              fee_raw, pool_sol_raw, pool_token_raw, fee_payer, window_kind, evidence)
         SELECT $1 + make_interval(secs => ((u.k - 1) * 21 + j) * 0.1), $2 + (u.k - 1) * 21 + j,
                'cap-' || $3 || u.k || '-' || j, 0, 'pumpswap', $3, $4, u.w, j % 5 <> 4, 1000,
                u.k * 1000000, u.k * 1000000, 1000, 85000000000, 1000000, u.w, 'pool_first',
                decode(repeat('ab', 32), 'hex')
         FROM unnest($5::text[]) WITH ORDINALITY AS u(w, k), generate_series(0, 20) AS j",
    )
    .bind(grad_at(i))
    .bind(grad_slot(i))
    .bind(mint(i))
    .bind(pool(i))
    .bind(&ws)
    .execute(w.pg())
    .await
    .unwrap();
    ws
}

/// The caps: 200 buyers (the 110 with the most SOL in, then those linked to
/// another buyer, then by SOL), 3,000 trades, 800 links (the signed tier
/// first), each said when cut; links are gated before anything is chosen or
/// cut.
#[tokio::test]
async fn the_coin_pictures_keep_to_their_caps() {
    let Some(w) = world().await else { return };
    let ws = many_buyers(&w, 1, 260).await;
    // A run: 820 paper trails among the 41 biggest buyers, three
    // transactions signed together (listed last, shown first), and a
    // coordination link between two small buyers (hidden from visitors).
    let top: Vec<&String> = ws.iter().rev().take(41).collect();
    let mut links = vec![];
    for i in 0..top.len() {
        for j in i + 1..top.len() {
            links.push(link_row(top[i], top[j], "funded", "moderate"));
        }
    }
    for k in 0..3 {
        links.push(link_row(&ws[259 - k], &ws[200], "co_signed", "strong"));
    }
    links.push(link_row(&ws[10], &ws[11], "co_entry", "strong"));
    // The smallest buyer is linked to the biggest: listed for it.
    links.push(link_row(&ws[0], &ws[259], "co_signed", "strong"));
    // Linked to a wallet that never bought: no reason to list it.
    links.push(link_row(&ws[1], &addr(90), "co_signed", "strong"));
    stored_run(&w, &links, &[]).await;
    let path = format!("/api/v1/wallets/coins/{}", mint(1));
    let (st, v, _) = w.get(&path, w.rd()).await;
    assert_eq!(st, 200, "{v}");
    let buyers = arr(&v["buyers"]);
    assert_eq!(buyers.len(), 200);
    assert_eq!(v["buyers_total"], 260);
    assert_eq!(buyers[0]["wallet"], ws[259], "the most SOL in first");
    assert!(close(&buyers[0]["sol_in"], 17.0 * 0.26));
    assert_eq!(buyers[198]["wallet"], ws[61], "the room left goes by SOL");
    assert_eq!(buyers[199]["wallet"], ws[0], "linked, in its place by SOL");
    assert_eq!(
        (buyers[0]["buys"].as_i64(), buyers[0]["sells"].as_i64()),
        (Some(17), Some(4))
    );
    assert!(close(&buyers[0]["first_s"], 259.0 * 21.0 * 0.1));
    let trades = arr(&v["trades"]);
    assert_eq!(trades.len(), 3000);
    assert_eq!(v["trades_cut"], true);
    assert!(
        trades.iter().all(|t| t["wallet"] != ws[60].as_str()),
        "a buyer not listed"
    );
    assert_eq!(
        trades[0]["wallet"], ws[0],
        "earliest first: the first listed buyer's"
    );
    assert!(trades.iter().any(|t| t["side"] == "sell"));
    let edges = arr(&v["edges"]);
    assert_eq!(edges.len(), 800);
    assert_eq!(v["edges_cut"], true);
    for e in &edges[..4] {
        assert_eq!(
            (e["type"].as_str(), e["tier"].as_str()),
            (Some("co_signed"), Some("signed"))
        );
    }
    assert!(edges.iter().all(|e| e["channel"] == "ownership"));
    assert!(
        edges
            .iter()
            .any(|e| e["a"] == ws[0].as_str() || e["b"] == ws[0].as_str())
    );
    assert!(
        !edges.iter().any(|e| e["type"] == "co_entry"),
        "hidden from a visitor"
    );
    // The owner sees the coordination link, so its two wallets are listed.
    let (_, v, _) = w.get(&path, Some(OWNER)).await;
    let buyers = arr(&v["buyers"]);
    assert_eq!(buyers.len(), 200);
    let last: Vec<&str> = buyers[196..]
        .iter()
        .map(|b| b["wallet"].as_str().unwrap())
        .collect();
    assert_eq!(last, vec![&ws[63], &ws[11], &ws[10], &ws[0]]);
}

/// The recent reports: newest first, small coins left out, clusters and
/// bubbles as the map would show them; a caller who doesn't see
/// coordination gets nothing that tells it exists; the coin to open on;
/// what the caller may ask for; a run without them answers an empty list.
#[tokio::test]
async fn the_reports_list_recent_coins_as_small_maps() {
    use mb_service::community::forensics::{reports, tape::Coin};
    let Some(w) = world().await else { return };
    let site = "/api/community/forensics/reports";
    let (st, v, _) = w.get(site, Some(OWNER)).await;
    assert_eq!((st, v["items"].clone()), (200, json!([])));
    assert_eq!(v["featured"], Value::Null);

    // Four coins read (one with too few buyers), and one still being read.
    let ws = many_buyers(&w, 1, 60).await;
    many_buyers(&w, 2, 12).await;
    many_buyers(&w, 3, 4).await;
    many_buyers(&w, 4, 6).await;
    many_buyers(&w, 5, 20).await;
    sqlx::query(
        "INSERT INTO community_wallet_windows (mint, kind, address, pool, graduated_at, from_at, to_at, planned_at)
         SELECT mint, 'curve_last', 'curve', pool, graduated_at, graduated_at, graduated_at, graduated_at
         FROM community_wallet_windows WHERE mint = $1",
    )
    .bind(mint(5))
    .execute(w.pg())
    .await
    .unwrap();
    // Coin 1: ten joined by money (a chain of 6 and one of 4), nine moving
    // together; coin 2 shares the smallest of them.
    let mut links = vec![];
    for k in [0, 1, 2, 3, 4, 6, 7, 8] {
        links.push(link_row(&ws[k], &ws[k + 1], "funded", "moderate"));
    }
    for k in 20..28 {
        links.push(link_row(&ws[k], &ws[k + 1], "co_entry", "strong"));
    }
    links.push(link_row(&ws[0], &ws[1], "co_entry", "strong"));
    let id = stored_run(&w, &links, &[]).await;
    w.c.reads.answers.clear();
    let (_, v, _) = w.get(site, Some(OWNER)).await;
    assert_eq!(v["items"], json!([]), "a run without its coins stored");
    let coins: Vec<Coin> = (1..=5)
        .map(|i| Coin {
            mint: mint(i),
            symbol: Some(format!("C{i}")),
            graduated_at: grad_at(i).timestamp(),
            anchor: grad_slot(i),
            pool_done: true,
            curve_done: false,
            creator: None,
        })
        .collect();
    reports::store_run(w.pg(), id, &coins, &links)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM community_forensics_run_coins")
            .fetch_one(w.pg())
            .await
            .unwrap(),
        5
    );
    w.c.reads.answers.clear();

    let (st, v, cc) = w.get(site, Some(OWNER)).await;
    assert_eq!((st, cc.as_str()), (200, "private, max-age=60"));
    assert_eq!(
        (v["format"].as_str(), v["kind"].as_str()),
        (Some("ownership/2"), Some("reports"))
    );
    let mints: Vec<&str> = arr(&v["items"])
        .iter()
        .map(|x| x["mint"].as_str().unwrap())
        .collect();
    assert_eq!(mints, vec![mint(4), mint(2), mint(1)], "newest first");
    let one = find(&v["items"], "mint", &mint(1)).unwrap();
    assert_eq!(
        (one["symbol"].as_str(), one["buyers"].as_i64()),
        (Some("C1"), Some(60))
    );
    assert_eq!(one["money"], json!({"wallets": 10, "clusters": 2}));
    assert_eq!(one["together"], json!({"wallets": 11, "clusters": 2}));
    let bubbles = arr(&one["bubbles"]);
    assert_eq!(bubbles.len(), 48);
    // ws[28] leads (the most SOL among the joined): 17 buys of 0.029.
    assert!(close(&bubbles[0][0], 17.0 * 0.029), "{}", bubbles[0]);
    assert_eq!(
        (bubbles[0][1].as_i64(), bubbles[0][2].as_i64()),
        (Some(-1), Some(0))
    );
    // ws[9]: the money chain of four; ws[0]: the one of six, and a pair.
    assert_eq!(
        (bubbles[9][1].as_i64(), bubbles[9][2].as_i64()),
        (Some(1), Some(-1))
    );
    assert_eq!(
        (bubbles[18][1].as_i64(), bubbles[18][2].as_i64()),
        (Some(0), Some(1))
    );
    assert_eq!(
        (bubbles[19][1].as_i64(), bubbles[19][2].as_i64()),
        (Some(-1), Some(-1))
    );
    assert_eq!(v["featured"], mint(1), "the only one rich in both views");
    assert_eq!(v["requests"], Value::Null, "nothing is read on this brain");
    w.set("on", json!(true)).await;
    let (_, v, _) = w.get(&format!("{site}?limit=1"), Some(OWNER)).await;
    assert_eq!(v["requests"], json!({"left_today": null, "per_day": 3}));
    assert_eq!(arr(&v["items"]).len(), 1);
    assert_eq!(
        v["featured"],
        mint(1),
        "among the 24 newest, whatever the page"
    );

    // A reader: paper trails only, until the owner's setting shows them all.
    let api = "/api/v1/wallets/reports";
    let (st, v, _) = w.get(api, w.rd()).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["requests"], Value::Null, "a key can't ask");
    let one = find(&v["items"], "mint", &mint(1)).unwrap();
    assert_eq!(
        (one["money"]["wallets"].as_i64(), one["together"].clone()),
        (Some(10), Value::Null)
    );
    assert!(arr(&one["bubbles"]).iter().all(|b| b[2] == -1));
    assert_eq!(one["bubbles"][10][1], -1, "ordered by money links alone");
    assert!(close(&one["bubbles"][10][0], 17.0 * 0.06));
    let m = mcp::call(&w.svc, &w.agent(), &json!({"reports": true}))
        .await
        .unwrap();
    assert_eq!(m["items"], v["items"]);
    w.set("holders_see_unvalidated", json!(true)).await;
    let (_, v, _) = w.get(api, w.rd()).await;
    let one = find(&v["items"], "mint", &mint(1)).unwrap();
    assert_eq!(one["together"]["wallets"], 11);
    assert_eq!(w.get(&format!("{api}?limit=x"), w.rd()).await.0, 400);
    // They go with their run.
    sqlx::query("DELETE FROM community_forensics_runs")
        .execute(w.pg())
        .await
        .unwrap();
    assert_eq!(
        mb_store::community_forensics::latest_run_with_coins(w.pg())
            .await
            .unwrap(),
        None
    );
}

/// The scanner on the seeded tape: paper-trail groups for a holder (no
/// coordination counted anywhere until it is shown), the coins their
/// members bought early together, the filters, the orders, paging, the
/// family counts, the gate, bad queries in words; the owner's view; the
/// holders' setting.
#[tokio::test]
async fn the_scanner_lists_groups_by_their_evidence() {
    let Some(w) = world().await else { return };
    let n = seed(&w).await;
    script_checks(&w, &n);
    job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    let (st, v, cc) = w.get("/api/v1/wallets/scan", w.rd()).await;
    assert_eq!((st, cc.as_str()), (200, "private, max-age=60"), "{v}");
    dump("scan-visitor", &v);
    assert_eq!(
        (v["format"].as_str(), v["kind"].as_str()),
        (Some("ownership/2"), Some("scan"))
    );
    assert_eq!(
        v["filters"],
        json!({"channel": "all", "tier": null, "family": null, "min_size": 2,
               "sort": "strength", "limit": 24, "offset": 0})
    );
    let items = arr(&v["items"]);
    assert!(!items.is_empty());
    assert_eq!(v["total"].as_u64().unwrap() as usize, items.len());
    assert!(
        items
            .iter()
            .all(|g| g["kind"] == "ownership" && g["internal"] == false)
    );
    assert!(
        items
            .iter()
            .all(|g| ["signed", "paper_trail"].contains(&g["tier"].as_str().unwrap()))
    );
    assert_eq!(v["behaviour"]["shown"], false);
    assert!(
        v["behaviour"]["words"]
            .as_str()
            .unwrap()
            .contains("being validated")
    );
    // Nothing hidden counts: the families are paper trails' only, and the
    // total is the paper-trail groups'.
    let fams: Vec<&str> = arr(&v["families"])
        .iter()
        .map(|f| f["family"].as_str().unwrap())
        .collect();
    for f in ["timing", "settings", "overlap", "playbook"] {
        assert!(!fams.contains(&f), "{fams:?}");
    }
    let (_, own_only, _) = w
        .get(
            "/api/community/forensics/scan?channel=ownership",
            Some(OWNER),
        )
        .await;
    assert_eq!(v["total"], own_only["total"]);
    // A and B: one coin bought early together (coin 3), 0.2 SOL in.
    let ab = items
        .iter()
        .find(|g| arr(&g["members"]).contains(&json!(n.a)))
        .unwrap();
    assert_eq!(ab["coins_together"], 1);
    assert_eq!(
        ab["coins_bought_together"],
        json!([{"mint": mint(3), "symbol": "C3"}])
    );
    // `coins` stays the group's evidence coins, as in every other answer.
    assert!(arr(&ab["coins"]).iter().all(|c| c.is_string()));
    assert!(ab["coins_count"].as_u64().unwrap() >= arr(&ab["coins"]).len() as u64);
    assert!(close(&ab["sol_in"], 0.2));
    assert_eq!(ab["tier"], "paper_trail");
    let mi = find(&ab["members_info"], "wallet", &n.b).unwrap();
    assert!(close(&mi["sol_in"], 0.1) && mi["role"] == "holder", "{mi}");
    assert!(mi["short"].as_str().unwrap().contains('…'));
    assert!(!arr(&ab["links"]).is_empty());
    no_intent_words(&v, "the scanner");
    // Coordination isn't shown yet: none listed, counted or chipped.
    let (_, v, _) = w
        .get("/api/community/forensics/scan?channel=coordination", w.rd())
        .await;
    assert_eq!((v["total"].as_u64(), arr(&v["items"]).len()), (Some(0), 0));
    assert_eq!(v["families"], json!([]));
    assert!(
        v["words"]["headline"]
            .as_str()
            .unwrap()
            .contains("being validated")
    );
    let (_, v, _) = w
        .get("/api/community/forensics/scan?tier=behaviour", w.rd())
        .await;
    assert_eq!(v["total"], 0);
    // The owner: the coordination group too, marked internal, after the
    // paper trails (an order of evidence).
    let (_, v, _) = w.get("/api/v1/wallets/scan", Some(OWNER)).await;
    dump("scan-owner", &v);
    let items = arr(&v["items"]);
    let xy = items
        .iter()
        .find(|g| arr(&g["members"]).contains(&json!(n.x)))
        .expect("X and Y's group");
    assert_eq!(
        (xy["kind"].as_str(), xy["tier"].as_str()),
        (Some("coordination"), Some("behaviour"))
    );
    assert_eq!(xy["internal"], true);
    assert_eq!(xy["coins_together"], 10);
    assert_eq!(arr(&xy["coins_bought_together"]).len(), 5);
    assert!(close(&xy["sol_in"], 2.0));
    let tiers: Vec<u8> = items
        .iter()
        .map(|g| match g["tier"].as_str().unwrap() {
            "signed" => 0,
            "paper_trail" => 1,
            _ => 2,
        })
        .collect();
    assert!(tiers.windows(2).all(|p| p[0] <= p[1]), "{tiers:?}");
    let total = v["total"].as_u64().unwrap();
    assert!(arr(&v["families"]).iter().any(|f| f["family"] == "timing"));
    // Coins together first.
    let (_, v, _) = w.get("/api/v1/wallets/scan?sort=coins", Some(OWNER)).await;
    assert_eq!(v["items"][0]["id"], xy["id"]);
    assert_eq!(v["filters"]["sort"], "coins");
    // The newest coin bought together first, none last: A and B's (coin 3)
    // before the paper trails with none.
    let (_, v, _) = w
        .get(
            "/api/v1/wallets/scan?sort=recent&channel=ownership",
            Some(OWNER),
        )
        .await;
    assert!(arr(&v["items"][0]["members"]).contains(&json!(n.a)), "{v}");
    assert!(
        arr(&v["items"])
            .iter()
            .skip(1)
            .all(|g| g["coins_together"] == 0)
    );
    // The order's coins together were counted once, when the run was
    // stored; a run stored without them (before migration 9047) is counted
    // on the request, in the same order.
    let run = store::latest_run(w.pg()).await.unwrap().unwrap();
    let stored = store::group_together(w.pg(), run.id).await.unwrap();
    let groups = store::groups_of_run(w.pg(), run.id, None).await.unwrap();
    assert_eq!(stored.len(), groups.len());
    assert_eq!(stored[xy["id"].as_str().unwrap()].0, 10);
    // Every group's link kinds read at once are each group's own.
    let mut kinds = store::link_kinds_of_groups(w.pg(), run.id, &groups)
        .await
        .unwrap();
    assert!(!kinds.is_empty());
    for g in &groups {
        assert_eq!(
            kinds.remove(&g.gid).unwrap_or_default(),
            store::link_kinds_among(w.pg(), run.id, &g.members, &g.kind)
                .await
                .unwrap(),
            "{}",
            g.gid
        );
    }
    // The planner knows the run as soon as it is stored.
    for t in ["links", "groups"] {
        let known: Option<bool> = sqlx::query_scalar(
            "SELECT $2 = ANY(most_common_vals::text::bigint[]) FROM pg_stats
             WHERE schemaname = current_schema() AND tablename = $1 AND attname = 'run_id'",
        )
        .bind(format!("community_forensics_{t}"))
        .bind(run.id)
        .fetch_one(w.pg())
        .await
        .unwrap();
        assert_eq!(known, Some(true), "{t}");
    }
    let ids =
        |v: &Value| -> Vec<Value> { arr(&v["items"]).iter().map(|g| g["id"].clone()).collect() };
    let (_, by_coins, _) = w
        .get("/api/v1/wallets/scan?sort=coins&limit=50", Some(OWNER))
        .await;
    let (_, by_recent, _) = w
        .get("/api/v1/wallets/scan?sort=recent&limit=50", Some(OWNER))
        .await;
    sqlx::query("DELETE FROM community_forensics_group_together WHERE run_id = $1")
        .bind(run.id)
        .execute(w.pg())
        .await
        .unwrap();
    let (_, again, _) = w
        .get("/api/v1/wallets/scan?sort=coins&limit=49", Some(OWNER))
        .await;
    assert_eq!(ids(&again), ids(&by_coins));
    let (_, again, _) = w
        .get("/api/v1/wallets/scan?sort=recent&limit=49", Some(OWNER))
        .await;
    assert_eq!(ids(&again), ids(&by_recent));
    // Back as the job stored them, for the rest of the test.
    let rows: Vec<store::GroupTogether> = stored
        .iter()
        .map(|(gid, (coins, newest))| store::GroupTogether {
            gid: gid.clone(),
            coins: *coins,
            newest: *newest,
        })
        .collect();
    store::insert_group_together(w.pg(), run.id, &rows)
        .await
        .unwrap();
    // One family: only the groups that have it; the chips keep every family.
    let (_, v, _) = w
        .get("/api/v1/wallets/scan?family=timing", Some(OWNER))
        .await;
    assert!(
        arr(&v["items"])
            .iter()
            .all(|g| arr(&g["families"]).contains(&json!("timing")))
    );
    assert!(arr(&v["items"]).iter().any(|g| g["id"] == xy["id"]));
    assert!(arr(&v["families"]).iter().any(|f| f["family"] == "funding"));
    let (_, v, _) = w
        .get("/api/v1/wallets/scan?tier=paper_trail", Some(OWNER))
        .await;
    assert!(arr(&v["items"]).iter().all(|g| g["tier"] == "paper_trail"));
    let (_, v, _) = w.get("/api/v1/wallets/scan?min_size=41", Some(OWNER)).await;
    assert_eq!(v["total"], 0);
    // Paging: the pages are the list, in order.
    let mut paged = vec![];
    for off in 0..total {
        let (_, p, _) = w
            .get(
                &format!("/api/v1/wallets/scan?limit=1&offset={off}"),
                Some(OWNER),
            )
            .await;
        assert_eq!(p["total"].as_u64(), Some(total));
        assert_eq!(arr(&p["items"]).len(), 1);
        paged.push(p["items"][0]["id"].clone());
    }
    let all: Vec<Value> = items.iter().map(|g| g["id"].clone()).collect();
    assert_eq!(paged, all);
    let (_, p, _) = w
        .get(&format!("/api/v1/wallets/scan?offset={total}"), Some(OWNER))
        .await;
    assert_eq!(arr(&p["items"]).len(), 0);
    // A bad query, in words; but only once the caller may read the section.
    let (st, v, cc) = w.get("/api/v1/wallets/scan?sort=rank", w.rd()).await;
    assert_eq!(
        (st, v["code"].as_str(), cc.as_str()),
        (400, Some("bad_request"), "no-store")
    );
    assert!(
        v["error"].as_str().unwrap().starts_with("sort is one of"),
        "{v}"
    );
    let (st, _, _) = w.get("/api/v1/wallets/scan?limit=x", w.rd()).await;
    assert_eq!(st, 400);
    let (st, v, _) = w.get("/api/v1/wallets/scan?sort=rank", None).await;
    assert_eq!((st, v["code"].as_str()), (401, Some("needs_key")));
    let (st, v, _) = w.get("/api/community/forensics/scan", None).await;
    assert_eq!((st, v["code"].as_str()), (401, Some("signed_out")));
    // Holders with the owner's setting on: the coordination group, marked
    // unvalidated (not internal), and counted.
    w.set("holders_see_unvalidated", json!(true)).await;
    let (_, v, _) = w.get("/api/community/forensics/scan", w.rd()).await;
    dump("scan-unvalidated", &v);
    let g = arr(&v["items"])
        .iter()
        .find(|g| g["id"] == xy["id"])
        .expect("shown before validation");
    assert_eq!(
        (&g["unvalidated"], &g["internal"]),
        (&json!(true), &json!(false))
    );
    assert!(arr(&g["links"]).iter().all(|l| l["unvalidated"] == true));
    assert_eq!(v["total"].as_u64(), Some(total));
    assert_eq!(v["behaviour"]["unvalidated"], true);
    let ab = arr(&v["items"])
        .iter()
        .find(|g| arr(&g["members"]).contains(&json!(n.a)))
        .unwrap();
    assert!(
        ab.get("unvalidated").is_none(),
        "paper trails are unaffected"
    );
    // MCP: the scanner with its filters, numbers as numbers too.
    let v = mcp::call(
        &w.svc,
        &w.agent(),
        &json!({"scan": {"limit": 1, "channel": "ownership"}}),
    )
    .await
    .unwrap();
    assert_eq!(
        (v["kind"].as_str(), arr(&v["items"]).len()),
        (Some("scan"), 1)
    );
    assert_eq!(v["filters"]["channel"], "ownership");
    let v = mcp::call(&w.svc, &w.agent(), &json!({"scan": {}}))
        .await
        .unwrap();
    assert_eq!(v["filters"]["limit"], 24);
    let e = mcp::call(&w.svc, &w.agent(), &json!({"scan": {"sort": "rank"}}))
        .await
        .unwrap_err();
    assert!(
        matches!(e, mb_service::ServiceError::BadRequest(_)),
        "{e:?}"
    );
    let e = mcp::call(&w.svc, &Actor::Public, &json!({"scan": {}}))
        .await
        .unwrap_err();
    assert!(err_words(e).contains("currently for MATRIOSHKA holders"));
}

/// The order on a stored run: the signed tier before other paper trails
/// whatever their strength, then strength, robustness, size; a group with
/// a link not validated stays out of everything for a visitor.
#[tokio::test]
async fn the_scanners_order_is_one_of_evidence() {
    let Some(w) = world().await else { return };
    let m = |k: u16| addr2(500 + k);
    let links = vec![
        link_row(&m(0), &m(1), "co_signed", "moderate"),
        link_row(&m(2), &m(3), "funded", "strong"),
        link_row(&m(2), &m(4), "funded", "strong"),
        link_row(&m(3), &m(4), "funded", "strong"),
        link_row(&m(5), &m(6), "funded", "strong"),
        link_row(&m(7), &m(8), "funded", "moderate"),
        link_row(&m(9), &m(10), "co_entry", "strong"),
        link_row(&m(9), &m(10), "same_settings", "moderate"),
        link_row(&m(11), &m(12), "co_entry", "strong"),
    ];
    let mut groups = vec![
        group_row(
            "sig",
            "ownership",
            &[&m(0), &m(1)],
            &["co_signed"],
            &["co_signed"],
        ),
        group_row(
            "pt3",
            "ownership",
            &[&m(2), &m(3), &m(4)],
            &["funded"],
            &["funding"],
        ),
        group_row(
            "pt2",
            "ownership",
            &[&m(5), &m(6)],
            &["funded"],
            &["funding"],
        ),
        group_row(
            "ptm",
            "ownership",
            &[&m(7), &m(8)],
            &["funded"],
            &["funding"],
        ),
        group_row(
            "co2",
            "coordination",
            &[&m(9), &m(10)],
            &["co_entry", "same_settings"],
            &["settings", "timing"],
        ),
        group_row(
            "co1",
            "coordination",
            &[&m(11), &m(12)],
            &["co_entry"],
            &["timing"],
        ),
    ];
    groups[0].strength = "moderate".into();
    groups[3].strength = "moderate".into();
    groups[2].robustness = 0.5;
    stored_run(&w, &links, &groups).await;
    let ids = |v: &Value| -> Vec<String> {
        arr(&v["items"])
            .iter()
            .map(|g| g["id"].as_str().unwrap().to_string())
            .collect()
    };
    let (_, v, _) = w.get("/api/v1/wallets/scan", w.rd()).await;
    assert_eq!(ids(&v), ["sig", "pt3", "pt2", "ptm"], "{v}");
    assert_eq!(v["items"][0]["tier"], "signed");
    let (_, v, _) = w.get("/api/v1/wallets/scan?sort=size", w.rd()).await;
    assert_eq!(ids(&v), ["pt3", "sig", "pt2", "ptm"]);
    // Validated (two families, every type measured): co2 shows; co1 (one
    // family) stays out of the list, the total and the chips.
    w.set("public_links", json!(true)).await;
    measure(&w, "co_entry", "strong", 0.95).await;
    measure(&w, "same_settings", "moderate", 0.95).await;
    w.c.reads.answers.clear();
    let (_, v, _) = w.get("/api/v1/wallets/scan", w.rd()).await;
    assert_eq!(ids(&v), ["sig", "pt3", "pt2", "ptm", "co2"]);
    assert_eq!(v["total"], 5);
    assert_eq!(v["items"][4]["internal"], false);
    let fam = |v: &Value, f: &str| find(&v["families"], "family", f).map(|x| x["groups"].clone());
    assert_eq!(fam(&v, "timing"), Some(json!(1)), "co1 isn't counted");
    assert_eq!(fam(&v, "funding"), Some(json!(3)));
    // The owner sees co1 too, marked internal (tied with co2: by id).
    let (_, v, _) = w.get("/api/v1/wallets/scan", Some(OWNER)).await;
    assert_eq!(ids(&v), ["sig", "pt3", "pt2", "ptm", "co1", "co2"]);
    assert_eq!(v["items"][4]["internal"], true);
    assert_eq!(v["items"][5]["internal"], false);
    assert_eq!(fam(&v, "timing"), Some(json!(2)));
}

/// A group's answer: its members (median first buy, coins), the coins they
/// bought early together; not found alike for an id not in the latest run
/// and a group the caller may not see; the owner's view; the holders'
/// setting; MCP.
#[tokio::test]
async fn a_group_answers_with_its_members_and_coins_together() {
    let Some(w) = world().await else { return };
    let n = seed(&w).await;
    script_checks(&w, &n);
    let id = job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    let gid = |who: &str, kind: &str| {
        let pg = w.pg().clone();
        let who = who.to_string();
        let kind = kind.to_string();
        async move {
            store::groups_of_wallet(&pg, id, &who, Some(&kind))
                .await
                .unwrap()[0]
                .gid
                .clone()
        }
    };
    let ab = gid(&n.a, "ownership").await;
    let xy = gid(&n.x, "coordination").await;
    let (st, v, cc) = w.get(&format!("/api/v1/wallets/group/{ab}"), w.rd()).await;
    assert_eq!((st, cc.as_str()), (200, "private, max-age=60"), "{v}");
    dump("group-paper-trail", &v);
    assert_eq!(
        (v["format"].as_str(), v["kind"].as_str()),
        (Some("ownership/2"), Some("group"))
    );
    assert_eq!(v["group"]["id"], ab.as_str());
    assert_eq!(v["group"]["tier"], "paper_trail");
    assert_eq!(v["group"]["coins_together"], 1);
    assert!(!arr(&v["group"]["links"]).is_empty());
    let a = find(&v["members_info"], "wallet", &n.a).unwrap();
    assert!(
        close(&a["first_s"], 320.0) && a["coins"] == 1 && close(&a["sol_in"], 0.1),
        "{a}"
    );
    let b = find(&v["members_info"], "wallet", &n.b).unwrap();
    assert!(close(&b["first_s"], 600.0), "{b}");
    assert_eq!(arr(&v["coins"]).len(), 1);
    let c = &v["coins"][0];
    assert_eq!(
        (c["mint"].as_str(), c["symbol"].as_str()),
        (Some(mint(3).as_str()), Some("C3"))
    );
    assert_eq!(c["graduated_at"], json!(grad_at(3)));
    assert_eq!(c["members"][0]["wallet"], n.a, "earliest first");
    assert!(close(&c["members"][1]["first_s"], 600.0) && c["members"][1]["sells"] == 0);
    assert!(
        v["words"]["headline"]
            .as_str()
            .unwrap()
            .contains("paper trail")
    );
    no_intent_words(&v, "a group");
    // The site's route answers the same.
    let (st, s, _) = w
        .get(&format!("/api/community/forensics/group/{ab}"), w.rd())
        .await;
    assert_eq!((st, &s["group"]["id"]), (200, &v["group"]["id"]));
    // X and Y's: newest coin first, ten of them; but not for a visitor yet,
    // and answered exactly like an id that isn't there.
    let (st, hidden, _) = w.get(&format!("/api/v1/wallets/group/{xy}"), w.rd()).await;
    assert_eq!((st, hidden["code"].as_str()), (404, Some("not_found")));
    let (st, absent, _) = w
        .get("/api/v1/wallets/group/ffffffffffffffff", w.rd())
        .await;
    assert_eq!(st, 404);
    assert_eq!(hidden, absent, "no tell");
    let (st, _, _) = w.get("/api/v1/wallets/group/no%20such..id", w.rd()).await;
    assert_eq!(st, 404);
    let (st, v, _) = w.get(&format!("/api/v1/wallets/group/{ab}"), None).await;
    assert_eq!((st, v["code"].as_str()), (401, Some("needs_key")));
    let (st, v, _) = w
        .get(&format!("/api/community/forensics/group/{ab}"), None)
        .await;
    assert_eq!((st, v["code"].as_str()), (401, Some("signed_out")));
    let (st, v, _) = w
        .get(&format!("/api/v1/wallets/group/{xy}"), Some(OWNER))
        .await;
    assert_eq!(st, 200);
    dump("group-owner", &v);
    assert_eq!(v["group"]["internal"], true);
    assert_eq!(v["group"]["coins_together"], 10);
    assert_eq!(arr(&v["coins"]).len(), 10);
    assert_eq!(v["coins"][0]["mint"], mint(27), "newest first");
    let x = find(&v["members_info"], "wallet", &n.x).unwrap();
    assert_eq!(x["coins"], 10);
    // Holders with the owner's setting on.
    w.set("holders_see_unvalidated", json!(true)).await;
    let (st, v, _) = w.get(&format!("/api/v1/wallets/group/{xy}"), w.rd()).await;
    assert_eq!(st, 200, "{v}");
    dump("group-unvalidated", &v);
    assert_eq!(
        (&v["group"]["unvalidated"], &v["group"]["internal"]),
        (&json!(true), &json!(false))
    );
    assert!(
        v["words"]["headline"]
            .as_str()
            .unwrap()
            .contains("coordination, not ownership")
    );
    // MCP.
    let v = mcp::call(&w.svc, &w.agent(), &json!({"group": ab}))
        .await
        .unwrap();
    assert_eq!(
        (v["kind"].as_str(), v["group"]["id"].as_str()),
        (Some("group"), Some(ab.as_str()))
    );
    let e = mcp::call(&w.svc, &w.agent(), &json!({"group": "ffffffffffffffff"}))
        .await
        .unwrap_err();
    assert!(matches!(e, mb_service::ServiceError::NotFound(_)));
}

/// `community.wallets.holders_see_unvalidated`: seeded off by its
/// migration, off by default, and never shown through Ask.
#[tokio::test]
async fn the_holders_setting_is_seeded_off_and_never_reaches_ask() {
    let Some(w) = world().await else { return };
    let (value, by): (Value, String) = sqlx::query_as(
        "SELECT value, updated_by FROM settings WHERE key = 'community.wallets.holders_see_unvalidated'",
    )
    .fetch_one(w.pg())
    .await
    .unwrap();
    assert_eq!((value, by.as_str()), (json!(false), "migration 9046"));
    assert!(
        !forensics::Cfg::load(w.pg())
            .await
            .unwrap()
            .holders_see_unvalidated
    );
    let n = seed(&w).await;
    script_checks(&w, &n);
    job::pass(&w.svc, &w.c, now0()).await.unwrap().unwrap();
    let (_, v, _) = w.get(&format!("/api/v1/wallets/{}", n.x), w.rd()).await;
    assert_eq!(
        v["behaviour"],
        json!({"shown": false, "public": false, "unvalidated": false,
                                      "words": forensics::serve::VALIDATING})
    );
    w.set("holders_see_unvalidated", json!(true)).await;
    assert!(
        forensics::Cfg::load(w.pg())
            .await
            .unwrap()
            .holders_see_unvalidated
    );
    let (_, v, _) = w.get(&format!("/api/v1/wallets/{}", n.x), w.rd()).await;
    let co = find(&v["links"], "type", "co_entry").expect("shown, marked");
    assert_eq!(co["unvalidated"], true);
    assert_eq!(v["groups"][0]["unvalidated"], true);
    let (_, p, _) = w
        .get(&format!("/api/v1/wallets/{}/together/{}", n.x, n.y), w.rd())
        .await;
    assert_eq!(p["verdict"], "coordination");
    assert!(arr(&p["links"]).iter().all(|l| l["unvalidated"] == true));
    // Ask's lookups stay as they were: the model never reads it.
    let settings = AskSettings::from_settings(&mb_service::settings::load(w.pg()).await.unwrap());
    let holder = addr(240);
    let mut cx = tools::Ctx {
        svc: &w.svc,
        c: &w.c,
        ip: "127.0.0.1",
        now: w.c.now(),
        ours: HashSet::new(),
        checks: 0,
        wallet: &holder,
        turn: 1,
        question: "Who's behind the early buying?",
        settings: &settings,
        acquiring: vec![],
        suggest: None,
        held: 250_000.0,
        staked: 0.0,
        stake_note: None,
    };
    let out = tools::run(&mut cx, "wallets_together", &json!({"wallets": [n.x, n.y]}))
        .await
        .unwrap();
    assert_eq!(out.body["pairs"][0]["verdict"], "none_found");
    assert_eq!(out.body["behaviour"], forensics::serve::VALIDATING);
    let out = tools::run(&mut cx, "early_buyers", &json!({"mint": mint(3)}))
        .await
        .unwrap();
    assert_eq!(
        out.body["moving_together_groups"],
        forensics::serve::VALIDATING
    );
    assert!(!out.body.to_string().contains("unvalidated"));
}
