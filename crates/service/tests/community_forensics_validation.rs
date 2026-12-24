//! Wallet Forensics' validation suite and pairwise model (migration
//! 9039) against a real database (no network, no keys, no mainnet):
//!
//! - a pass over too little tape says "not enough yet", stores that, and
//!   writes no measurement (every link stays "not yet measured");
//! - a pass over a synthetic tape with planted operators and confounds
//!   writes the measured cells (only those with enough flagged pairs), the
//!   families' independence, the training export and the report (kept as
//!   evidence), and the publication gate follows it: behavioural links show
//!   with the setting on, measured above the bar and two families shown
//!   independent; not when the families weren't shown independent, and not
//!   once the measurements are older than the setting's age;
//! - a later pass whose precision fell raises the drift agenda item;
//! - the routes: the report (JSON and Markdown, failure examples without
//!   wallets; the owner's with) behind the section's holder gate like the
//!   method cards (keyless callers are refused; these tests read as an
//!   agent's token, which the gate answers as it answers a holder), the
//!   owner's routes (a pass now, the training export, the model's install
//!   and status), refusals;
//! - the trainer's model installs, is evaluated by the next pass, and only
//!   with the setting on and a passing evaluation orders behavioural links.
//!
//! Needs `MB_TEST_DATABASE_URL` (skipped without it).

use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use base64::Engine;
use chrono::{DateTime, Timelike, Utc};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::agent::Actor;
use mb_service::community::forensics::{pairs, run, validate, vjob};
use mb_service::community::{Community, Config, Network, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community_forensics as store;
use mb_store::community_forensics_validation as vstore;
use mb_types::Pubkey;
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-validation-tests-0123456789";

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_val_{n:x}");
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
    url: String,
    http: reqwest::Client,
    /// An agent's token (read scope): the section's gate answers it as it
    /// answers a holder (no internal findings).
    key: String,
    _db: Db,
    _dir: tempfile::TempDir,
}

/// The community clock is the wall clock's second (freshness is judged by
/// the database's clock).
fn now() -> DateTime<Utc> {
    Utc::now().with_nanosecond(0).unwrap()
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
    c.set_now(Some(now()));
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
            &json!({"name": "validation-reader", "scope": "read"}),
        )
        .await
        .unwrap();
    let key = made["token"].as_str().unwrap().to_string();
    Some(World {
        svc,
        c,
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

    async fn get(&self, path: &str, token: Option<&str>) -> (u16, Value) {
        let mut r = self.http.get(format!("{}{path}", self.url));
        if let Some(t) = token {
            r = r.bearer_auth(t);
        }
        let res = r.send().await.unwrap();
        let s = res.status().as_u16();
        (s, res.json().await.unwrap_or(Value::Null))
    }

    /// The reader's token (for now the section needs one, or a holder).
    fn rd(&self) -> Option<&str> {
        Some(&self.key)
    }

    async fn text(&self, path: &str, token: Option<&str>) -> (u16, String, String) {
        let mut r = self.http.get(format!("{}{path}", self.url));
        if let Some(t) = token {
            r = r.bearer_auth(t);
        }
        let res = r.send().await.unwrap();
        let s = res.status().as_u16();
        let ct = res
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        (s, ct, res.text().await.unwrap())
    }

    async fn post(&self, path: &str, body: Value, token: Option<&str>) -> (u16, Value) {
        let mut r = self.http.post(format!("{}{path}", self.url)).json(&body);
        if let Some(t) = token {
            r = r.bearer_auth(t);
        }
        let res = r.send().await.unwrap();
        let s = res.status().as_u16();
        (s, res.json().await.unwrap_or(Value::Null))
    }

    async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
            .fetch_one(self.pg())
            .await
            .unwrap()
    }
}

fn link_row(
    a: &str,
    b: &str,
    kind: &str,
    strength: &str,
    family: &str,
    rank: Option<f64>,
) -> store::LinkRow {
    let channel = if matches!(family, "timing" | "settings" | "holdings") {
        "coordination"
    } else {
        "ownership"
    };
    let mut facts = json!({"words": format!("{kind} {a} {b}"), "method": "co_trading"});
    if let Some(r) = rank {
        facts["rank"] = json!(r);
    }
    store::LinkRow {
        a: a.into(),
        b: b.into(),
        kind: kind.into(),
        channel: channel.into(),
        family: family.into(),
        strength: strength.into(),
        via: String::new(),
        coins: vec![],
        txs: vec![],
        evidence: vec![],
        facts,
    }
}

async fn stored_run(w: &World, links: &[store::LinkRow]) -> i64 {
    store::insert_run(
        w.pg(),
        &store::NewRun {
            method: "ownership/2.0",
            built_at: now(),
            from_at: now() - chrono::Duration::days(14),
            to_at: now(),
            coins: 1,
            wallets: 1,
            alarm: false,
            report: &json!({}),
            links,
            groups: &[],
            roles: &[],
        },
    )
    .await
    .unwrap()
}

/// Writes an answer for the web's fixtures (FORENSICS_DUMP=<dir>).
fn dump(name: &str, v: &Value) {
    if let Ok(dir) = std::env::var("FORENSICS_DUMP") {
        std::fs::write(
            format!("{dir}/{name}.json"),
            serde_json::to_string_pretty(v).unwrap(),
        )
        .unwrap();
    }
}

fn addr(n: u8) -> String {
    Pubkey::new([n; 32]).to_string()
}

fn types_of(v: &Value) -> Vec<String> {
    v["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|l| l["type"].as_str().map(String::from))
        .collect()
}

#[tokio::test]
async fn too_little_tape_is_not_enough_yet_and_writes_nothing() {
    let Some(w) = world().await else { return };
    let id = vjob::pass(&w.svc, &w.c, now(), "owner").await.unwrap();
    let r = vstore::latest_report(w.pg()).await.unwrap().unwrap();
    assert_eq!((r.id, r.state.as_str()), (id, "not_enough"));
    assert!(r.passed.is_empty() && r.independent.is_empty());
    assert_eq!(
        w.count("SELECT count(*) FROM community_forensics_validation")
            .await,
        0
    );
    assert_eq!(
        w.count("SELECT count(*) FROM community_forensics_pairs")
            .await,
        0
    );
    let (s, v) = w.get("/api/community/forensics/validation", w.rd()).await;
    assert_eq!(s, 200);
    assert_eq!(v["state"], "not_enough");
    assert!(
        v["headline"]
            .as_str()
            .unwrap()
            .starts_with("Not enough yet")
    );
    let (s, ct, md) = w
        .text("/api/community/forensics/validation.md", w.rd())
        .await;
    assert_eq!(s, 200);
    assert!(ct.starts_with("text/markdown"));
    assert!(md.contains("Not enough yet") && md.contains("Nothing was written"));
    // The methods: still not measured, and the report summarised.
    let (_, m) = w.get("/api/community/forensics", w.rd()).await;
    dump("methods-not-enough", &m);
    assert_eq!(m["validation"]["state"], "not_enough");
    assert!(
        m["methods"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["error_rate"] == "not yet measured")
    );
    // The schedule: a pass that found too little is tried again after a day.
    assert_eq!(
        vjob::tick(&w.svc, &w.c, now() + chrono::Duration::hours(2))
            .await
            .unwrap(),
        None
    );
    // Off: no pass at all.
    w.set("validate", json!(false)).await;
    assert_eq!(
        vjob::tick(&w.svc, &w.c, now() + chrono::Duration::days(3))
            .await
            .unwrap(),
        None
    );
    assert_eq!(w.c.forensics.validation.get().0, "off");
}

#[tokio::test]
async fn a_measured_pass_writes_its_cells_and_the_gate_follows_it() {
    let Some(w) = world().await else { return };
    let t = validate::planted(7, 320, 500, 0.8, 0.7);
    let id = vjob::pass_on(&w.svc, &w.c, t, now(), "schedule")
        .await
        .unwrap();
    let r = vstore::latest_report(w.pg()).await.unwrap().unwrap();
    assert_eq!((r.id, r.state.as_str()), (id, "measured"));
    assert!(
        r.passed.contains(&"co_entry/strong".to_string()),
        "{:?}",
        r.passed
    );
    assert!(r.independent.contains(&"settings+timing".to_string()));
    // Only cells with enough flagged pairs are written, each with its report.
    let written: Vec<(String, String, f64, i32, Option<i64>)> = sqlx::query_as(
        "SELECT type, strength, precision_rate, n, report_id FROM community_forensics_validation ORDER BY type, strength",
    )
    .fetch_all(w.pg())
    .await
    .unwrap();
    assert!(!written.is_empty());
    assert!(
        written
            .iter()
            .all(|x| x.3 >= validate::MIN_FLAGGED as i32 && x.4 == Some(id))
    );
    assert!(
        written
            .iter()
            .any(|x| x.0 == "co_entry" && x.1 == "strong" && x.2 >= 0.9)
    );
    assert!(
        written.iter().all(|x| x.0 != "follows"),
        "30 flagged: too few"
    );
    // The report is kept as evidence, the export beside it.
    let ev = r.report["evidence"].as_str().unwrap();
    let (s, _) = w.get(&format!("/api/evidence/{ev}"), None).await;
    assert_eq!(s, 200);
    let (pid, rows, meta, csv) = vstore::latest_pairs(w.pg()).await.unwrap().unwrap();
    assert_eq!(pid, id);
    assert_eq!(meta["rows"], rows);
    assert!(
        String::from_utf8(csv)
            .unwrap()
            .starts_with("period,t_us,stratum,label")
    );

    // The gate: a stored run with a pair joined by two validated families.
    let (a, b, c2) = (addr(1), addr(2), addr(3));
    stored_run(
        &w,
        &[
            link_row(&a, &b, "co_entry", "strong", "timing", None),
            link_row(&a, &b, "same_settings", "moderate", "settings", None),
            link_row(&a, &c2, "co_entry", "strong", "timing", None),
        ],
    )
    .await;
    let (_, v) = w.get(&format!("/api/v1/wallets/{a}"), w.rd()).await;
    assert!(types_of(&v).is_empty(), "public_links is off");
    w.set("public_links", json!(true)).await;
    let (_, v) = w.get(&format!("/api/v1/wallets/{a}"), w.rd()).await;
    let shown = types_of(&v);
    assert_eq!(shown.len(), 2, "{v}");
    assert!(shown.contains(&"same_settings".to_string()));
    let co = v["links"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["b"] == b.as_str() || l["a"] == b.as_str())
        .unwrap()
        .clone();
    assert!(co["error_rate"]["measured_at"].is_string());
    // The methods say when they were measured.
    let (_, m) = w.get("/api/community/forensics", w.rd()).await;
    let card = m["methods"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["method"] == "co_trading")
        .unwrap();
    assert!(
        card["error_rate"]
            .as_str()
            .unwrap()
            .starts_with("measured 20"),
        "{card}"
    );
    assert!(card["measured_at"].is_string());
    assert_eq!(m["validation"]["state"], "measured");
    // Families not shown independent: the two-family bar isn't met.
    sqlx::query("UPDATE community_forensics_reports SET independent = '{}' WHERE id = $1")
        .bind(id)
        .execute(w.pg())
        .await
        .unwrap();
    w.c.reads.answers.clear();
    let (_, v) = w.get(&format!("/api/v1/wallets/{a}"), w.rd()).await;
    assert!(types_of(&v).is_empty(), "{v}");
    sqlx::query("UPDATE community_forensics_reports SET independent = $2 WHERE id = $1")
        .bind(id)
        .bind(vec!["settings+timing".to_string()])
        .execute(w.pg())
        .await
        .unwrap();
    // Older than the setting's age: they stop counting (drift).
    sqlx::query(
        "UPDATE community_forensics_validation SET measured_at = measured_at - interval '40 days'",
    )
    .execute(w.pg())
    .await
    .unwrap();
    w.c.reads.answers.clear();
    let (_, v) = w.get(&format!("/api/v1/wallets/{a}"), w.rd()).await;
    assert!(types_of(&v).is_empty(), "stale measurements: {v}");
    w.set("validation_max_age_days", json!(60)).await;
    let (_, v) = w.get(&format!("/api/v1/wallets/{a}"), w.rd()).await;
    assert_eq!(types_of(&v).len(), 2);

    // A later pass whose precision fell: written lower, and on the agenda.
    let worse = validate::planted(11, 320, 300, 0.3, 0.0);
    vjob::pass_on(
        &w.svc,
        &w.c,
        worse,
        now() + chrono::Duration::seconds(5),
        "schedule",
    )
    .await
    .unwrap();
    let r2 = vstore::latest_report(w.pg()).await.unwrap().unwrap();
    assert!(!r2.passed.contains(&"co_entry/strong".to_string()));
    assert!(
        !r2.report["drift"].as_array().unwrap().is_empty(),
        "{}",
        r2.report["drift"]
    );
    let items: i64 = w
        .count("SELECT count(*) FROM agenda WHERE kind = 'wallets_validation_drift'")
        .await;
    assert_eq!(items, 1);
    w.c.reads.answers.clear();
    let (_, v) = w.get(&format!("/api/v1/wallets/{a}"), w.rd()).await;
    assert!(
        !types_of(&v).contains(&"co_entry".to_string()),
        "the newest measurement is below the bar"
    );
}

// ---- F5: a database tape split into halves ----

fn f5_addr(n: u8) -> String {
    Pubkey::new([n; 32]).to_string()
}

fn f5_tx(name: &str) -> String {
    use sha2::{Digest, Sha256};
    let a = Sha256::digest(name.as_bytes());
    let b = Sha256::digest(a);
    let mut v = a.to_vec();
    v.extend_from_slice(&b);
    bs58::encode(v).into_string()
}

/// Coin `i` of four, graduated `4 - i` days before `now`.
fn f5_at(i: u8) -> DateTime<Utc> {
    now() - chrono::Duration::days(i64::from(4 - i))
}

async fn f5_coin(w: &World, i: u8) {
    let (mint, pool) = (f5_addr(10 + i), f5_addr(50 + i));
    mb_store::community::insert_graduation(
        w.pg(),
        &mb_store::community::NewGraduation {
            pool: pool.clone(),
            mint: mint.clone(),
            signature: format!("grad-{i}"),
            slot: 300_000_000 + 10_000 * i64::from(i),
            graduated_at: f5_at(i),
            seen_at: f5_at(i),
            symbol: Some(format!("C{i}")),
            name: None,
            decimals: Some(6),
            base_raw: 1,
            quote_raw: 85_000_000_000,
            base_vault: f5_addr(150),
            quote_vault: f5_addr(151),
            lp_mint: f5_addr(152),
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
    .bind(&mint)
    .bind(&pool)
    .bind(f5_at(i))
    .execute(w.pg())
    .await
    .unwrap();
}

/// A trade by `payer` in coin `i` with an informative setting (compute
/// price 777) through lookup table `alt`, `off` slots after graduation.
async fn f5_trade(w: &World, i: u8, off: i64, sig: &str, payer: &str, alt: &str) {
    let at = f5_at(i) + chrono::Duration::milliseconds(off * 400);
    let slot = 300_000_000 + 10_000 * i64::from(i) + off;
    sqlx::query(
        "INSERT INTO community_wallet_swaps
             (at, slot, signature, ix, venue, mint, pool, wallet, buy, token_raw, sol_raw, wallet_sol_raw,
              fee_raw, pool_sol_raw, pool_token_raw, fee_payer, window_kind, evidence)
         VALUES ($1, $2, $3, 0, 'pumpswap', $4, $5, $6, true, 1000, 100000000, 100000000, 1000,
                 85000000000, 1000000, $6, 'pool_first', decode(repeat('ab', 32), 'hex'))",
    )
    .bind(at)
    .bind(slot)
    .bind(f5_tx(sig))
    .bind(f5_addr(10 + i))
    .bind(f5_addr(50 + i))
    .bind(payer)
    .execute(w.pg())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO community_wallet_fingerprints
             (at, slot, signature, mint, fee_payer, signers, version, cu_limit, cu_price_micro,
              programs, alts, opens, closes, transfers, instructions, evidence)
         VALUES ($1, $2, $3, $4, $5, 1, '0', 200000, 777, ARRAY['pAMM'], ARRAY[$6], ARRAY['ata_idempotent'],
                 0, 0, 3, decode(repeat('cd', 32), 'hex'))",
    )
    .bind(at)
    .bind(slot)
    .bind(f5_tx(sig))
    .bind(f5_addr(10 + i))
    .bind(payer)
    .bind(alt)
    .execute(w.pg())
    .await
    .unwrap();
}

/// F5: settings and lookup tables read from the database are aggregated
/// within each half, so a payer whose combination (and table) it used in
/// both halves keeps its later-half use in the later half, and the earlier
/// half counts only its own transactions. Read over the whole span (as a
/// run reads it) the use carries the first coin and every count: the later
/// half would lose it.
#[tokio::test]
async fn settings_and_tables_are_read_within_each_half() {
    let Some(w) = world().await else { return };
    for i in 0..4 {
        f5_coin(&w, i).await;
    }
    let (p, alt) = (f5_addr(100), f5_addr(113));
    // Two transactions in the earlier half (coins 0 and 1), one in the
    // later (coin 3).
    f5_trade(&w, 0, 30, "e1", &p, &alt).await;
    f5_trade(&w, 1, 30, "e2", &p, &alt).await;
    f5_trade(&w, 3, 30, "l1", &p, &alt).await;
    let (from, to) = (now() - chrono::Duration::days(6), now());
    let t = mb_service::community::forensics::tape::load_halves(w.pg(), from, to, 100, 1_000_000)
        .await
        .unwrap();
    assert_eq!(t.coins.len(), 4);
    let split = mb_service::community::forensics::tape::split_time(&t.coins).unwrap();
    let half = |late: bool| -> Vec<u32> {
        (0..t.coins.len() as u32)
            .filter(|c| (t.coins[*c as usize].graduated_at >= split) == late)
            .collect()
    };
    let (early, late) = (half(false), half(true));
    assert_eq!((early.len(), late.len()), (2, 2));
    let pid = t.names.get(&p).unwrap();
    let aid = t.names.get(&alt).unwrap();
    let ev = validate::masked(&t, &late);
    let uses: Vec<_> = ev.combos.iter().filter(|u| u.payer == pid).collect();
    assert_eq!(uses.len(), 1, "the later half keeps its own use");
    assert_eq!(uses[0].txs, 1);
    assert!(ev.alt_uses.iter().any(|u| u.payer == pid && u.alt == aid));
    let fit = validate::masked(&t, &early);
    let uses: Vec<_> = fit.combos.iter().filter(|u| u.payer == pid).collect();
    assert_eq!(uses.len(), 1);
    assert_eq!(uses[0].txs, 2, "the earlier half counts only its own");
    // The whole tape still counts the payer once, with every transaction.
    let total: u32 = t
        .combos
        .iter()
        .filter(|u| u.payer == pid)
        .map(|u| u.txs)
        .sum();
    assert_eq!(total, 3);
    // Read over the whole span, the use is the first coin's alone: the
    // later half would have lost it (what this fixes).
    let whole = mb_service::community::forensics::tape::load(w.pg(), from, to, 100, 1_000_000)
        .await
        .unwrap();
    let late_whole: Vec<u32> = (0..whole.coins.len() as u32)
        .filter(|c| whole.coins[*c as usize].graduated_at >= split)
        .collect();
    let lost = validate::masked(&whole, &late_whole);
    let wid = whole.names.get(&p).unwrap();
    assert!(!lost.combos.iter().any(|u| u.payer == wid));
}

/// F3: the model install's big body is read only for the owner. Without a
/// key (or with a made-up one) a 1 MiB body is refused at the public body
/// cap (413) before it is read; with someone else's key the owner check
/// comes first (403), even when the body never arrives; the owner's own
/// install is read as before (the model test).
#[tokio::test]
async fn the_model_install_reads_no_body_but_the_owners() {
    use mb_service::community::web::PUBLIC_BODY;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let Some(w) = world().await else { return };
    let path = "/api/community/owner/forensics/model";
    // A body just over the public cap, sent whole: 413 without a key.
    let over = format!("{{\"manifest\":\"{}\"}}", "x".repeat(PUBLIC_BODY + 1));
    for bearer in [None, Some("made-up-token")] {
        let mut r = w
            .http
            .post(format!("{}{path}", w.url))
            .header("content-type", "application/json")
            .body(over.clone());
        if let Some(t) = bearer {
            r = r.bearer_auth(t);
        }
        let res = r.send().await.unwrap();
        assert_eq!(res.status().as_u16(), 413, "{bearer:?}");
    }
    // A declared 1 MiB (or 8 MB) body that never comes: answered at once,
    // so nothing was read: 413 without a key or with a made-up one, 403 for
    // a reader's key (the owner check comes before the body).
    let raw = |bearer: Option<String>, len: usize| {
        let url = w.url.clone();
        async move {
            let host = url.trim_start_matches("http://").to_string();
            let mut sock = tokio::net::TcpStream::connect(&host).await.unwrap();
            let auth = bearer
                .map(|t| format!("Authorization: Bearer {t}\r\n"))
                .unwrap_or_default();
            let head = format!(
                "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n{auth}Content-Length: {len}\r\n\r\n{{"
            );
            sock.write_all(head.as_bytes()).await.unwrap();
            let mut buf = vec![0u8; 4096];
            let n = tokio::time::timeout(Duration::from_secs(10), sock.read(&mut buf))
                .await
                .expect("answered without waiting for the body")
                .unwrap();
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            text.split_whitespace().nth(1).unwrap_or("").to_string()
        }
    };
    let mib = 1024 * 1024;
    assert_eq!(raw(None, mib).await, "413");
    assert_eq!(raw(Some("made-up-token".into()), mib).await, "413");
    assert_eq!(raw(Some(w.key.clone()), mib).await, "403");
    assert_eq!(raw(Some(w.key.clone()), 8_000_000).await, "403");
}

/// F1: one admission for scheduled, drift and owner passes. While a pass
/// holds it, a scheduled look skips (writing nothing and leaving the flag
/// set), a direct pass is refused and the owner gets 409; once it ends the
/// owner's pass runs and clears the flag itself.
#[tokio::test]
async fn one_pass_at_a_time_and_only_its_holder_clears_the_flag() {
    let Some(w) = world().await else { return };
    let v = &w.c.forensics.validation;
    let held = v.claim().expect("free");
    // A scheduled look (no pass yet: one is due) skips.
    assert_eq!(vjob::tick(&w.svc, &w.c, now()).await.unwrap(), None);
    assert!(vstore::latest_report(w.pg()).await.unwrap().is_none());
    assert!(v.busy(), "the skipped look didn't clear the holder's flag");
    let e = vjob::pass(&w.svc, &w.c, now(), "schedule")
        .await
        .unwrap_err();
    assert!(e.to_string().contains("already under way"), "{e}");
    assert!(v.busy());
    // The owner: 409 while it is held.
    let (s, b) = w
        .post(
            "/api/community/owner/forensics/validate",
            json!({}),
            Some(OWNER),
        )
        .await;
    assert_eq!((s, b["code"].as_str()), (409, Some("busy")), "{b}");
    assert!(v.busy());
    drop(held);
    assert!(!v.busy());
    // Now the owner's pass is admitted; it holds the flag until it ends.
    let (s, _) = w
        .post(
            "/api/community/owner/forensics/validate",
            json!({}),
            Some(OWNER),
        )
        .await;
    assert_eq!(s, 202);
    let (s, _) = w
        .post(
            "/api/community/owner/forensics/validate",
            json!({}),
            Some(OWNER),
        )
        .await;
    assert!(s == 409 || s == 202, "{s}");
    for _ in 0..200 {
        if !v.busy() && vstore::latest_report(w.pg()).await.unwrap().is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!v.busy(), "the owner's pass cleared its own flag");
    let r = vstore::latest_report(w.pg()).await.unwrap().unwrap();
    assert_eq!(r.trigger, "owner");
}

#[tokio::test]
async fn the_routes_tell_visitors_no_wallets_and_the_owner_everything() {
    let Some(w) = world().await else { return };
    vjob::pass_on(
        &w.svc,
        &w.c,
        validate::planted(7, 320, 500, 0.8, 0.7),
        now(),
        "owner",
    )
    .await
    .unwrap();
    let (s, v) = w.get("/api/community/forensics/validation", w.rd()).await;
    assert_eq!(s, 200);
    assert_eq!(v["state"], "measured");
    assert!(v.get("internal").is_none());
    let (_, m) = w.get("/api/community/forensics", w.rd()).await;
    dump("methods-measured", &m);
    assert!(!m.to_string().contains("OPX"));
    let text = v.to_string();
    assert!(
        !text.contains("OPX") && !text.contains("CP1"),
        "no wallets for visitors"
    );
    let fx = &v["failures"]["flagged_without_paper_trail"];
    assert!(fx.as_object().is_some_and(|o| !o.is_empty()));
    let (_, o) = w
        .get("/api/community/forensics/validation", Some(OWNER))
        .await;
    let mine = o["internal"]["failures"]["flagged_without_paper_trail"].to_string();
    assert!(mine.contains("\"a\""), "the owner sees the wallets");
    let (_, _, md) = w
        .text("/api/community/forensics/validation.md", w.rd())
        .await;
    assert!(md.contains("## Error rates per link type and strength") && md.contains("Measured 20"));
    // The report sits behind the section's gate, as the method cards do:
    // keyless callers are refused on the site's door and the API's.
    let (s, v) = w.get("/api/community/forensics/validation", None).await;
    assert_eq!((s, v["code"].as_str()), (401, Some("signed_out")), "{v}");
    assert_eq!(w.get("/api/community/forensics", None).await.0, 401);
    let (s, _, no) = w.text("/api/community/forensics/validation.md", None).await;
    assert_eq!(s, 401);
    assert!(!no.contains("Error rates"), "{no}");
    let (s, v) = w.get("/api/v1/wallets/validation", None).await;
    assert_eq!((s, v["code"].as_str()), (401, Some("needs_key")), "{v}");
    assert_eq!(w.text("/api/v1/wallets/validation.md", None).await.0, 401);
    // Through the API's door with a key: the same report.
    let (s, k) = w.get("/api/v1/wallets/validation", w.rd()).await;
    assert_eq!(s, 200);
    assert_eq!(k["id"], o["id"]);
    assert!(k.get("internal").is_none());
    let (s, ct, kmd) = w.text("/api/v1/wallets/validation.md", w.rd()).await;
    assert_eq!(s, 200);
    assert!(ct.starts_with("text/markdown"));
    assert_eq!(kmd, md);
    // Owner routes refuse anyone else.
    for p in [
        "/api/community/owner/forensics/pairs",
        "/api/community/owner/forensics/model",
    ] {
        assert_eq!(w.get(p, None).await.0, 403, "{p}");
        assert_eq!(w.get(p, Some("nope")).await.0, 403, "{p}");
    }
    assert_eq!(
        w.post("/api/community/owner/forensics/validate", json!({}), None)
            .await
            .0,
        403
    );
    // The export, for the trainer.
    let (s, e) = w
        .get("/api/community/owner/forensics/pairs", Some(OWNER))
        .await;
    assert_eq!(s, 200);
    let csv = base64::engine::general_purpose::STANDARD
        .decode(e["csv"].as_str().unwrap())
        .unwrap();
    assert!(csv.starts_with(b"period,t_us,stratum,label,route,sample,act_min"));
    assert_eq!(e["meta"]["registry_hash"], pairs::registry_hash());
    // A pass now, for the owner.
    let (s, v) = w
        .post(
            "/api/community/owner/forensics/validate",
            json!({}),
            Some(OWNER),
        )
        .await;
    assert!(s == 202 || s == 409, "{s} {v}");
}

fn fixture_model() -> (String, Vec<u8>, String) {
    let d =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../trainer/fixtures/pairs/model");
    (
        std::fs::read_to_string(d.join("manifest.toml")).unwrap(),
        std::fs::read(d.join("model.bin")).unwrap(),
        std::fs::read_to_string(d.join("test_vectors.json")).unwrap(),
    )
}

#[tokio::test]
async fn the_model_installs_is_evaluated_and_orders_links_only_once_it_passed() {
    let Some(w) = world().await else { return };
    let (manifest, model, vectors) = fixture_model();
    let body = json!({"manifest": manifest, "model": base64::engine::general_purpose::STANDARD.encode(&model),
                      "test_vectors": vectors, "report": {"note": "fixture"}});
    // Anyone but the owner: refused. A model trained on other features: refused.
    assert_eq!(
        w.post("/api/community/owner/forensics/model", body.clone(), None)
            .await
            .0,
        403
    );
    let mut bad = body.clone();
    bad["manifest"] = json!(manifest.replace("forensics-pair/1", "core"));
    let (s, v) = w
        .post("/api/community/owner/forensics/model", bad, Some(OWNER))
        .await;
    assert_eq!(s, 422, "{v}");
    let (s, v) = w
        .post("/api/community/owner/forensics/model", body, Some(OWNER))
        .await;
    assert_eq!(s, 200, "{v}");
    let hash = v["hash"].as_str().unwrap().to_string();
    let (_, st) = w
        .get("/api/community/owner/forensics/model", Some(OWNER))
        .await;
    assert_eq!(
        (st["installed"].clone(), st["used"].clone()),
        (json!(true), json!(false))
    );
    // Not evaluated yet, setting off: no ranker.
    assert!(vjob::ranker(&w.svc).await.is_none());
    vjob::pass_on(
        &w.svc,
        &w.c,
        validate::planted(7, 320, 500, 0.8, 0.7),
        now(),
        "owner",
    )
    .await
    .unwrap();
    let r = vstore::latest_report(w.pg()).await.unwrap().unwrap();
    assert_eq!(r.model.as_deref(), Some(hash.as_str()));
    assert!(r.model_passed, "{}", r.report["model"]);
    assert!(vjob::ranker(&w.svc).await.is_none(), "the setting is off");
    w.set("model", json!(true)).await;
    let m = vjob::ranker(&w.svc).await.expect("passed and on");
    assert_eq!(m.hash(), hash);
    // It ranks over the window its evaluation used (the later half's).
    let w_days = r.report["model"]["evaluated_on"]["window_days"]
        .as_f64()
        .unwrap();
    assert!((m.window_days - w_days).abs() < 1e-9);
    // It orders a run's behavioural links (facts.rank), never others.
    let t = validate::planted(7, 320, 500, 0.8, 0.7);
    let a = run::analyse(&t, &run::Params::default());
    let mut rows = mb_service::community::forensics::job::records(&t, &a).0;
    assert!(vjob::rank(&t, &mut rows, &m, &run::Params::default()));
    assert!(
        rows.iter()
            .filter(|r| r.channel == "coordination")
            .all(|r| r.facts["rank"].is_number())
    );
    assert!(
        rows.iter()
            .filter(|r| r.channel == "ownership")
            .all(|r| r.facts.get("rank").is_none())
    );
    // A wallet's behavioural links come in the model's order within a
    // strength (shown to the owner here; the rank itself is never shown).
    let (x, y1, y2) = (addr(10), addr(11), addr(12));
    stored_run(
        &w,
        &[
            link_row(&x, &y1, "co_entry", "strong", "timing", Some(0.2)),
            link_row(&x, &y2, "co_entry", "strong", "timing", Some(0.9)),
        ],
    )
    .await;
    let (_, v) = w.get(&format!("/api/v1/wallets/{x}"), Some(OWNER)).await;
    let ls = v["links"].as_array().unwrap();
    assert_eq!(ls.len(), 2, "{v}");
    let other = |l: &Value| {
        if l["a"] == x.as_str() {
            l["b"].clone()
        } else {
            l["a"].clone()
        }
    };
    assert_eq!(other(&ls[0]), json!(y2));
    assert!(
        ls.iter()
            .all(|l| l.get("rank").is_none() && l["statistic"].get("rank").is_none())
    );
    let (_, st) = w
        .get("/api/community/owner/forensics/model", Some(OWNER))
        .await;
    assert_eq!(st["used"], true);
    // F8: runs that read fewer days than the window it was evaluated on
    // can't build its features the same way: it doesn't rank, and says why.
    mb_store::mind::set_setting(w.pg(), "community.wallets.link_days", &json!(3), "test")
        .await
        .unwrap();
    assert!(vjob::ranker(&w.svc).await.is_none());
    let (_, st) = w
        .get("/api/community/owner/forensics/model", Some(OWNER))
        .await;
    assert_eq!(st["used"], false);
    assert!(st["words"].as_str().unwrap().contains("link_days"), "{st}");
}
