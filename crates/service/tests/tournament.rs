//! The paper tournament (5.15) against a real database and a recorded
//! market: standings recomputed from the journal match what the API
//! returns, a pass judges an entrant from its stressed replay, a promoted
//! model below its bar is demoted (journaled by `tournament`), and the
//! entrant cap counts rule-search candidates. Runs only when
//! `MB_TEST_DATABASE_URL` points at a disposable database.

use std::sync::{Arc, RwLock};

use chrono::{DateTime, Utc};
use mb_contracts::policy::Policy;
use mb_engine::testkit::{T0, planted_market, planted_policy, write_log};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::agent::Actor;
use mb_service::models::{ImportIn, MAX_ENTRANTS};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::exec::JournalRow;
use mb_store::mind as m;
use mb_store::models as sm;
use mb_store::tournament as ts;
use serde_json::{Value, json};

const WSOL: &str = "So11111111111111111111111111111111111111112";
const MIN: i64 = 60_000_000;

/// Tests take turns: they share the tournament's places and its pass.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct T {
    svc: Service,
    pool: String,
    _dir: tempfile::TempDir,
}

fn rand_suffix() -> String {
    let n: u64 = rand::random();
    bs58::encode(n.to_le_bytes()).into_string()
}

fn ts_of(us: i64) -> DateTime<Utc> {
    DateTime::<Utc>::from_timestamp_micros(us).unwrap()
}

async fn setup() -> Option<T> {
    let url = std::env::var("MB_TEST_DATABASE_URL").ok()?;
    let dir = tempfile::tempdir().unwrap();
    // A recorded market under the data folder: the planted one.
    write_log(&dir.path().join("events"), &planted_market(3, 150, 2, 5)).unwrap();
    let store = Store::connect(&url, dir.path()).await.unwrap();
    store.migrate().await.unwrap();
    let gov = Arc::new(Governor::new(
        GovernorConfig {
            rpm: 10,
            daily_credits: 10.0,
            monthly_floor: 0.0,
        },
        0.0,
    ));
    let cg = CoinGecko::new("", gov, store.clone())
        .with_urls(Some("http://127.0.0.1:1"), Some("ws://127.0.0.1:1"));
    let (tx, _) = tokio::sync::broadcast::channel(16);
    let svc = Service::new(
        store.clone(),
        cg,
        "owner-token-for-tournament-tests-0123456789",
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    let pool = format!("Pool{}", rand_suffix());
    let mint = format!("Mint{}", rand_suffix());
    mb_store::universe::upsert_tokens(
        &store.pg,
        &[mb_store::universe::TokenUpsert {
            mint: mint.clone(),
            symbol: Some("TST".into()),
            name: None,
            decimals: Some(6),
            coingecko_id: None,
            image_url: None,
        }],
    )
    .await
    .unwrap();
    mb_store::universe::upsert_pools(
        &store.pg,
        &[mb_store::universe::PoolUpsert {
            address: pool.clone(),
            dex: Some("pumpswap".into()),
            name: Some("TST / SOL".into()),
            base_mint: mint.clone(),
            quote_mint: WSOL.into(),
            created_at: Some(Utc::now() - chrono::Duration::hours(3)),
            reserve_usd: Some(80_512.3),
            volume_h24_usd: Some(250_000.0),
            tx_h1: Some(1234),
        }],
    )
    .await
    .unwrap();
    m::insert_screen(
        &store.pg,
        &pool,
        &mint,
        "testcfg",
        true,
        &json!([{"rule": "liquidity", "pass": true}]),
        &json!({"reserve_usd": {"value": 80512.3, "evidence": []}}),
    )
    .await
    .unwrap();
    Some(T {
        svc,
        pool,
        _dir: dir,
    })
}

/// Stores a policy as the one to run under its name.
async fn load(t: &T, p: &Policy) {
    let body = serde_json::to_value(p).unwrap();
    let hash: [u8; 32] = rand::random();
    mb_store::exec::put_policy(&t.svc.store.pg, &p.name, p.version as i32, &hash, &body)
        .await
        .unwrap();
}

/// Closed trades in the journal for `policy`, from `at` on, one a minute.
async fn outcomes(t: &T, policy: &str, at: i64, pnls_lamports: &[i64]) -> Vec<i64> {
    let base: i64 = 1_000_000_000_000 + (rand::random::<u32>() as i64) * 1_000;
    let rows: Vec<JournalRow> = pnls_lamports
        .iter()
        .enumerate()
        .map(|(k, p)| JournalRow {
            seq: base + k as i64,
            kind: "outcome",
            at: ts_of(at + k as i64 * MIN),
            policy: Some(policy.into()),
            instrument: Some(1),
            record: json!({"policy": policy, "pnl_quote": p, "pnl_usdc": 0, "currency": "sol"}),
            raw: None,
        })
        .collect();
    mb_store::exec::insert_journal(&t.svc.store.pg, &rows)
        .await
        .unwrap();
    rows.iter().map(|r| r.seq).collect()
}

/// Earlier runs' leftovers out of the tournament.
async fn clear(t: &T) {
    let pg = &t.svc.store.pg;
    for e in ts::search_entrants(pg).await.unwrap() {
        ts::leave_search(pg, &e.policy_name, "test cleanup")
            .await
            .unwrap();
    }
    for r in sm::list(pg, None, 500).await.unwrap() {
        if r.stage != "retired" && r.name.starts_with("t-") {
            t.svc
                .model_stage(&Actor::Owner, &r.hash, "retired", "test cleanup")
                .await
                .unwrap();
        }
    }
}

fn entrant<'a>(tour: &'a Value, subject: &str) -> &'a Value {
    tour.as_array()
        .unwrap()
        .iter()
        .find(|x| x["subject"] == json!(subject))
        .unwrap_or_else(|| panic!("{subject} not in {tour}"))
}

#[tokio::test]
async fn standings_match_the_journal_and_a_pass_judges_from_the_stressed_replay() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else { return };
    clear(&t).await;
    let pg = &t.svc.store.pg;
    let name = format!("tour-{}", rand_suffix());
    load(&t, &planted_policy(&name, 0.035, 8.0)).await;
    ts::enter_search(pg, &name, "1a2b3c4d", None, "owner")
        .await
        .unwrap();
    let entered = T0 + 10 * MIN;
    sqlx::query("UPDATE tournament_entrants SET entered_at = $2 WHERE policy_name = $1")
        .bind(&name)
        .bind(ts_of(entered))
        .execute(pg)
        .await
        .unwrap();
    let pnls = [
        50_000_000i64,
        -20_000_000,
        30_000_000,
        10_000_000,
        -5_000_000,
    ];
    outcomes(&t, &name, entered + MIN, &pnls).await;
    // One before it entered doesn't count.
    outcomes(&t, &name, entered - 5 * MIN, &[999_000_000]).await;

    let subject = format!("policy:{name}");
    // Before any pass: live standings, no replay yet.
    let tour = t.svc.tournament().await.unwrap();
    let e = entrant(&tour, &subject);
    assert_eq!(e["kind"], "search");
    assert_eq!(e["search_id"], "1a2b3c4d");
    assert!(e["standings"]["stressed_p90"].is_null());

    let pass = t.svc.tournament_pass_at(T0 + 150 * MIN).await.unwrap();
    assert!(
        pass["judged"]
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["subject"] == json!(subject)),
        "{pass}"
    );
    let st = ts::standings(pg, std::slice::from_ref(&subject))
        .await
        .unwrap();
    let st = &st[0];
    assert_eq!(st.role, "entrant");
    assert_eq!((st.from_us, st.to_us), (entered, T0 + 150 * MIN));
    assert_eq!(st.error, None);
    let stressed = st.stressed.as_ref().unwrap();
    // The planted rule trades in the replay; at the p90 delay of the
    // pessimistic landing model (2.5 s) plus the extra slot.
    assert!(
        stressed["summary"]["trades"].as_u64().unwrap() > 0,
        "{stressed}"
    );
    assert_eq!(stressed["delay_s"], 2.9);
    let verdict = st.verdict.as_ref().unwrap();
    assert_eq!(verdict["verdict"], "too_few_trades");
    assert_eq!(verdict["closed_trades"], 5);

    // The API's standings, recomputed from the journal's rows.
    let rows = ts::live_outcomes(pg, &name, ts_of(entered)).await.unwrap();
    assert_eq!(rows.len(), pnls.len());
    let live = mb_service::tournament::live_record(&rows, mb_contracts::exec::Currency::Sol);
    let tour = t.svc.tournament().await.unwrap();
    let s = &entrant(&tour, &subject)["standings"];
    assert_eq!(s["trades"], json!(pnls.len()));
    assert_eq!(s["wins"], 3);
    let sum = pnls.iter().sum::<i64>() as f64 / 1e9;
    assert!(
        (s["pnl"]["sol"].as_f64().unwrap() - sum).abs() < 1e-12,
        "{s}"
    );
    assert_eq!(s["pnl"], serde_json::to_value(live.pnl).unwrap());
    assert!(s["pnl"]["usdc"].is_null());
    assert_eq!(s["currency"], "SOL");
    assert_eq!(s["eligible"], false);
    assert_eq!(s["promotion"]["verdict"], "too_few_trades");
    assert_eq!(
        s["stressed_p90"]["trades"], stressed["summary"]["trades"],
        "{s}"
    );
    assert_eq!(s["stressed_p90"]["delay_s"], 2.9);
    // The HTTP shape carries the same entrant, and the rules.
    let o = t.svc.tournament_overview().await.unwrap();
    assert_eq!(o["max_entrants"], MAX_ENTRANTS);
    assert_eq!(o["rules"]["min_trades"], 30);
    let via = o["entrants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["subject"] == json!(subject))
        .unwrap();
    assert_eq!(via["standings"]["trades"], s["trades"]);
    assert_eq!(via["standings"]["pnl"], s["pnl"]);
    assert_eq!(via["standings"]["stressed_p90"], s["stressed_p90"]);

    // Removed, it leaves at once, and its standing goes at the next pass.
    t.svc
        .policy_cmd(
            mb_service::Caller::Owner,
            &name,
            mb_contracts::exec::PolicyCmd::Remove,
        )
        .await
        .unwrap();
    let row = ts::search_entrant(pg, &name).await.unwrap().unwrap();
    assert!(row.left_at.is_some());
    assert_eq!(row.left_reason.as_deref(), Some("policy removed"));
    let pass = t.svc.tournament_pass_at(T0 + 151 * MIN).await.unwrap();
    assert!(
        pass["judged"]
            .as_array()
            .unwrap()
            .iter()
            .all(|j| j["subject"] != json!(subject)),
        "{pass}"
    );
    assert!(
        ts::standings(pg, &[subject]).await.unwrap().is_empty(),
        "pruned"
    );
}

#[tokio::test]
async fn a_promoted_model_below_its_bar_is_demoted_by_the_tournament() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else { return };
    clear(&t).await;
    let pg = &t.svc.store.pg;
    // A registered model, promoted.
    let dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../trainer/fixtures/model");
    let mut i = ImportIn::from_dir(&dir).unwrap();
    i.manifest_toml = i.manifest_toml.replace(
        "name = \"gbdt-net-positive\"",
        &format!("name = \"t-{}\"", rand_suffix()),
    );
    let h = i.files().unwrap().hash_hex();
    t.svc.model_import(&Actor::Owner, i).await.unwrap();
    sm::set_stage(pg, &h, &["candidate"], "trial", "owner", "test")
        .await
        .unwrap()
        .unwrap();
    sm::set_stage(pg, &h, &["trial"], "promoted", "owner", "test")
        .await
        .unwrap()
        .unwrap();
    let promoted_at = T0 + 10 * MIN;
    sqlx::query("UPDATE models SET stage_at = $2 WHERE hash = $1")
        .bind(&h)
        .bind(ts_of(promoted_at))
        .execute(pg)
        .await
        .unwrap();
    // Its policy: one that buys anything and sells half a minute later,
    // paying the fees each way: it loses.
    let mut p = planted_policy(&format!("loser-{}", rand_suffix()), -1.0, 50.0);
    p.exit.max_hold_s = 30;
    p.exit.stop_loss_pct = 50.0;
    p.model = Some(h.clone());
    load(&t, &p).await;
    // Too few trades since promotion: not judged yet.
    outcomes(&t, &p.name, promoted_at + MIN, &[-10_000_000; 10]).await;
    let pass = t.svc.tournament_pass_at(T0 + 150 * MIN).await.unwrap();
    assert_eq!(pass["demoted"], json!([]), "{pass}");
    assert_eq!(sm::get(pg, &h).await.unwrap().unwrap().stage, "promoted");
    let st = ts::standings(pg, &[format!("model:{h}")]).await.unwrap();
    assert_eq!(st[0].role, "promoted");
    assert!(
        st[0].stressed.as_ref().unwrap()["summary"]["net_pnl"]
            .as_f64()
            .unwrap()
            < 0.0,
        "{:?} {:?}",
        st[0].stressed,
        st[0].error
    );
    // Thirty and more, and the stressed replay loses: demoted.
    outcomes(&t, &p.name, promoted_at + 20 * MIN, &[-10_000_000; 25]).await;
    let pass = t.svc.tournament_pass_at(T0 + 150 * MIN).await.unwrap();
    let d = pass["demoted"].as_array().unwrap();
    assert_eq!(d.len(), 1, "{pass}");
    assert_eq!(d[0]["model"], json!(h));
    let row = sm::get(pg, &h).await.unwrap().unwrap();
    assert_eq!(row.stage, "trial");
    let last = sm::history(pg, &h).await.unwrap().pop().unwrap();
    assert_eq!(
        (
            last.from_stage.as_deref(),
            last.to_stage.as_str(),
            last.author.as_str()
        ),
        (Some("promoted"), "trial", "tournament")
    );
    assert!(last.reason.contains("below zero"), "{}", last.reason);
    assert_eq!(d[0]["to"], "trial");
    // Demoted, it is an entrant again; until the next pass judges it as
    // one, its stored (promoted) standing is not shown as an entrant's.
    let tour = t.svc.tournament().await.unwrap();
    let e = entrant(&tour, &format!("model:{h}"));
    assert_eq!(e["kind"], "model");
    assert!(e["standings"]["stressed_p90"].is_null(), "{e}");
    assert!(e["standings"]["promotion"].is_null(), "{e}");
    assert!(e["standings"]["demotion"].is_null(), "{e}");
    let st = ts::standings(pg, &[format!("model:{h}")]).await.unwrap();
    assert_eq!(st[0].role, "promoted", "still the old one in the table");
    // Not promotable on an old pass's verdict either.
    assert!(
        ts::promotable(pg)
            .await
            .unwrap()
            .iter()
            .all(|s| s.subject != format!("model:{h}"))
    );
    t.svc
        .model_stage(&Actor::Owner, &h, "retired", "test cleanup")
        .await
        .unwrap();
}

#[tokio::test]
async fn the_entrant_cap_counts_rule_search_candidates() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else { return };
    clear(&t).await;
    let pg = &t.svc.store.pg;
    t.svc
        .run(
            &Actor::Owner,
            "settings.set",
            &json!({"key": "mandate.max_generated", "value": 50}),
        )
        .await
        .unwrap();
    // Fill every place left with rule-search entrants.
    let mut mine = vec![];
    while t.svc.places_taken().await.unwrap() < MAX_ENTRANTS {
        let name = format!("filler-{}", rand_suffix());
        load(&t, &planted_policy(&name, 0.035, 8.0)).await;
        ts::enter_search(pg, &name, "0000abcd", None, "owner")
            .await
            .unwrap();
        mine.push(name);
    }
    let propose = |id: &str, dry: bool| {
        json!({"template": "momentum", "pool": t.pool, "search_candidate": id,
               "overrides": {"entry": "ret_5m > 0.041"}, "dry_run": dry})
    };
    let full = t
        .svc
        .run(&Actor::Owner, "policy.propose", &propose("feedbeef", true))
        .await
        .unwrap();
    let failed: Vec<&str> = full["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["pass"] == false)
        .map(|c| c["check"].as_str().unwrap())
        .collect();
    assert_eq!(failed, vec!["entrants"], "{full}");
    // A place frees: the candidate enters, as a proposal, and takes it.
    ts::leave_search(pg, &mine.pop().unwrap(), "test")
        .await
        .unwrap();
    let ok = t
        .svc
        .run(&Actor::Owner, "policy.propose", &propose("FEEDBEEF", false))
        .await
        .unwrap();
    assert_eq!(ok["accepted"], true, "{ok}");
    let name = ok["name"].as_str().unwrap().to_string();
    assert!(name.ends_with("-sfeedbeef"), "{name}");
    assert_eq!(ok["tournament"]["search_id"], "feedbeef");
    assert_eq!(t.svc.places_taken().await.unwrap(), MAX_ENTRANTS);
    let tour = t.svc.tournament().await.unwrap();
    assert_eq!(
        entrant(&tour, &format!("policy:{name}"))["proposal"],
        ok["proposal"]
    );
    // A new version of an entrant takes no new place.
    let again = t
        .svc
        .run(&Actor::Owner, "policy.propose", &propose("feedbeef", true))
        .await
        .unwrap();
    assert!(
        again["checks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["check"] != "entrants"),
        "{again}"
    );
    // A model can't enter while the places are full either.
    let dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../trainer/fixtures/model");
    let mut i = ImportIn::from_dir(&dir).unwrap();
    i.manifest_toml = i.manifest_toml.replace(
        "name = \"gbdt-net-positive\"",
        &format!("name = \"t-{}\"", rand_suffix()),
    );
    let h = i.files().unwrap().hash_hex();
    t.svc.model_import(&Actor::Owner, i).await.unwrap();
    let m = t
        .svc
        .run(
            &Actor::Owner,
            "model.enter",
            &json!({"hash": h, "pool": t.pool, "dry_run": true}),
        )
        .await
        .unwrap();
    assert!(
        m["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["check"] == "entrants" && c["pass"] == false),
        "{m}"
    );
    // Cleanup: out of the tournament.
    for n in mine.iter().chain(std::iter::once(&name)) {
        ts::leave_search(pg, n, "test cleanup").await.unwrap();
    }
    t.svc
        .model_stage(&Actor::Owner, &h, "retired", "test cleanup")
        .await
        .unwrap();
}

/// A registered model: the trainer's fixture under a new name.
async fn import_model(t: &T) -> String {
    let dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../trainer/fixtures/model");
    let mut i = ImportIn::from_dir(&dir).unwrap();
    i.manifest_toml = i.manifest_toml.replace(
        "name = \"gbdt-net-positive\"",
        &format!("name = \"t-{}\"", rand_suffix()),
    );
    let h = i.files().unwrap().hash_hex();
    t.svc.model_import(&Actor::Owner, i).await.unwrap();
    h
}

/// Fills every place left with rule-search entrants; their names.
async fn fill(t: &T) -> Vec<String> {
    let mut mine = vec![];
    while t.svc.places_taken().await.unwrap() < MAX_ENTRANTS {
        let name = format!("filler-{}", rand_suffix());
        load(t, &planted_policy(&name, 0.035, 8.0)).await;
        ts::enter_search(&t.svc.store.pg, &name, "0000abcd", None, "owner")
            .await
            .unwrap();
        mine.push(name);
    }
    mine
}

async fn intent_state(t: &T, name: &str) -> Option<String> {
    mb_store::exec::policies(&t.svc.store.pg)
        .await
        .unwrap()
        .into_iter()
        .find(|p| p.name == name)
        .and_then(|p| p.intent_state)
}

#[tokio::test]
async fn a_demotion_with_no_place_free_goes_back_to_candidate() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else { return };
    clear(&t).await;
    let pg = &t.svc.store.pg;
    let h = import_model(&t).await;
    sm::set_stage(pg, &h, &["candidate"], "trial", "owner", "test")
        .await
        .unwrap()
        .unwrap();
    sm::set_stage(pg, &h, &["trial"], "promoted", "owner", "test")
        .await
        .unwrap()
        .unwrap();
    let promoted_at = T0 + 10 * MIN;
    sqlx::query("UPDATE models SET stage_at = $2 WHERE hash = $1")
        .bind(&h)
        .bind(ts_of(promoted_at))
        .execute(pg)
        .await
        .unwrap();
    let mut p = planted_policy(&format!("loser-{}", rand_suffix()), -1.0, 50.0);
    p.exit.max_hold_s = 30;
    p.exit.stop_loss_pct = 50.0;
    p.model = Some(h.clone());
    load(&t, &p).await;
    outcomes(&t, &p.name, promoted_at + MIN, &[-10_000_000; 35]).await;
    // Every place is taken.
    let mine = fill(&t).await;
    assert_eq!(t.svc.places_taken().await.unwrap(), MAX_ENTRANTS);
    let pass = t.svc.tournament_pass_at(T0 + 150 * MIN).await.unwrap();
    let d = pass["demoted"].as_array().unwrap();
    assert_eq!(d.len(), 1, "{pass}");
    assert_eq!(d[0]["to"], "candidate", "{pass}");
    assert_eq!(sm::get(pg, &h).await.unwrap().unwrap().stage, "candidate");
    // The cap holds.
    assert_eq!(t.svc.places_taken().await.unwrap(), MAX_ENTRANTS);
    let last = sm::history(pg, &h).await.unwrap().pop().unwrap();
    assert_eq!(
        (
            last.from_stage.as_deref(),
            last.to_stage.as_str(),
            last.author.as_str()
        ),
        (Some("promoted"), "candidate", "tournament")
    );
    assert!(
        last.reason.contains("below zero") && last.reason.contains("tournament is full"),
        "{}",
        last.reason
    );
    // A candidate doesn't trade: its policy is suspended.
    assert_eq!(
        intent_state(&t, &p.name).await.as_deref(),
        Some("suspended")
    );
    let tour = t.svc.tournament().await.unwrap();
    assert!(
        tour.as_array()
            .unwrap()
            .iter()
            .all(|e| e["subject"] != json!(format!("model:{h}")))
    );
    for n in &mine {
        ts::leave_search(pg, n, "test cleanup").await.unwrap();
    }
    t.svc
        .model_stage(&Actor::Owner, &h, "retired", "test cleanup")
        .await
        .unwrap();
}

#[tokio::test]
async fn a_removed_search_entrant_reenters_afresh_and_the_owner_can_adopt_it() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else { return };
    clear(&t).await;
    let pg = &t.svc.store.pg;
    t.svc
        .run(
            &Actor::Owner,
            "settings.set",
            &json!({"key": "mandate.max_generated", "value": 50}),
        )
        .await
        .unwrap();
    let propose = |dry: bool| {
        json!({"template": "momentum", "pool": t.pool, "search_candidate": "c0ffee01",
               "overrides": {"entry": "ret_5m > 0.041"}, "dry_run": dry})
    };
    let ok = t
        .svc
        .run(&Actor::Owner, "policy.propose", &propose(false))
        .await
        .unwrap();
    assert_eq!(ok["accepted"], true, "{ok}");
    let name = ok["name"].as_str().unwrap().to_string();
    let subject = format!("policy:{name}");
    // It entered an hour ago and made three trades since.
    let now = Utc::now();
    sqlx::query("UPDATE tournament_entrants SET entered_at = $2 WHERE policy_name = $1")
        .bind(&name)
        .bind(now - chrono::Duration::hours(1))
        .execute(pg)
        .await
        .unwrap();
    outcomes(
        &t,
        &name,
        (now - chrono::Duration::minutes(30)).timestamp_micros(),
        &[1_000_000; 3],
    )
    .await;
    let tour = t.svc.tournament().await.unwrap();
    assert_eq!(entrant(&tour, &subject)["standings"]["trades"], 3);
    let first = ts::search_entrant(pg, &name).await.unwrap().unwrap();

    // Removed: it leaves at once, before any pass.
    t.svc
        .policy_cmd(
            mb_service::Caller::Owner,
            &name,
            mb_contracts::exec::PolicyCmd::Remove,
        )
        .await
        .unwrap();
    let row = ts::search_entrant(pg, &name).await.unwrap().unwrap();
    assert_eq!(row.left_reason.as_deref(), Some("policy removed"));
    // Re-proposed with every place taken: it needs a place like any other.
    let mut mine = fill(&t).await;
    let full = t
        .svc
        .run(&Actor::Owner, "policy.propose", &propose(true))
        .await
        .unwrap();
    let failed: Vec<&str> = full["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["pass"] == false)
        .map(|c| c["check"].as_str().unwrap())
        .collect();
    assert_eq!(failed, vec!["entrants"], "{full}");
    // With a place free it enters afresh: a new entry time, no old trades.
    ts::leave_search(pg, &mine.pop().unwrap(), "test")
        .await
        .unwrap();
    let again = t
        .svc
        .run(&Actor::Owner, "policy.propose", &propose(false))
        .await
        .unwrap();
    assert_eq!(again["accepted"], true, "{again}");
    assert_eq!(again["name"], json!(name));
    let row = ts::search_entrant(pg, &name).await.unwrap().unwrap();
    assert!(row.left_at.is_none());
    assert!(row.entered_at > first.entered_at, "{row:?} {first:?}");
    let tour = t.svc.tournament().await.unwrap();
    assert_eq!(entrant(&tour, &subject)["standings"]["trades"], 0);
    assert_eq!(t.svc.places_taken().await.unwrap(), MAX_ENTRANTS);

    // The owner adopts it by loading it as their own policy: it leaves.
    let mut body = again["policy"].clone();
    body["version"] = json!(body["version"].as_u64().unwrap() + 1);
    t.svc
        .policy_load(mb_service::Caller::Owner, body)
        .await
        .unwrap();
    let row = ts::search_entrant(pg, &name).await.unwrap().unwrap();
    assert_eq!(row.left_reason.as_deref(), Some("loaded by the owner"));
    assert_eq!(t.svc.places_taken().await.unwrap(), MAX_ENTRANTS - 1);
    for n in &mine {
        ts::leave_search(pg, n, "test cleanup").await.unwrap();
    }
}

#[tokio::test]
async fn expired_entrants_take_no_place_and_suspended_policies_are_not_judged() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else { return };
    clear(&t).await;
    let pg = &t.svc.store.pg;
    let now = mb_types::now_us();
    // Expired: still marked in, but gone; it takes no place.
    let old = format!("old-{}", rand_suffix());
    let mut p = planted_policy(&old, 0.035, 8.0);
    // (Before both the pass's time below and now.)
    p.expires_at = (T0 + 100 * MIN).min(now - MIN);
    load(&t, &p).await;
    let before = t.svc.places_taken().await.unwrap();
    ts::enter_search(pg, &old, "0000abcd", None, "owner")
        .await
        .unwrap();
    assert_eq!(
        ts::search_state(pg, &old, now).await.unwrap(),
        ts::SearchState::Gone("policy expired")
    );
    assert_eq!(t.svc.places_taken().await.unwrap(), before);
    assert_eq!(
        ts::search_state(pg, "no-such-policy", now).await.unwrap(),
        ts::SearchState::Out
    );
    // Suspended: still an entrant, but neither replayed nor counted.
    let name = format!("sus-{}", rand_suffix());
    load(&t, &planted_policy(&name, 0.035, 8.0)).await;
    ts::enter_search(pg, &name, "1a2b3c4d", None, "owner")
        .await
        .unwrap();
    assert_eq!(
        ts::search_state(pg, &name, now).await.unwrap(),
        ts::SearchState::Running
    );
    let entered = T0 + 10 * MIN;
    sqlx::query("UPDATE tournament_entrants SET entered_at = $2 WHERE policy_name = $1")
        .bind(&name)
        .bind(ts_of(entered))
        .execute(pg)
        .await
        .unwrap();
    outcomes(&t, &name, entered + MIN, &[5_000_000; 3]).await;
    t.svc
        .policy_cmd(
            mb_service::Caller::Owner,
            &name,
            mb_contracts::exec::PolicyCmd::Suspend {
                reason: "test".into(),
            },
        )
        .await
        .unwrap();
    let pass = t.svc.tournament_pass_at(T0 + 150 * MIN).await.unwrap();
    let subject = format!("policy:{name}");
    let j = pass["judged"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["subject"] == json!(subject))
        .unwrap_or_else(|| panic!("{pass}"));
    assert_eq!(j["live_trades"], 0, "{pass}");
    let st = ts::standings(pg, std::slice::from_ref(&subject))
        .await
        .unwrap();
    assert!(st[0].policies.is_empty(), "{:?}", st[0].policies);
    assert_eq!(
        st[0].stressed.as_ref().unwrap()["summary"]["trades"],
        0,
        "{:?}",
        st[0].stressed
    );
    // The expired one left on the pass.
    assert!(
        pass["left"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["subject"] == json!(format!("policy:{old}"))
                && l["reason"] == "policy expired"),
        "{pass}"
    );
    ts::leave_search(pg, &name, "test cleanup").await.unwrap();
}

async fn model_in(t: &T, path: &[&str]) -> String {
    let pg = &t.svc.store.pg;
    let h = format!("{:064x}", rand::random::<u128>());
    sm::insert(
        pg,
        &sm::NewModel {
            hash: h.clone(),
            name: format!("t-{}", rand_suffix()),
            format: "rules".into(),
            manifest: json!({}),
            registry_hash: String::new(),
            author: "owner".into(),
        },
    )
    .await
    .unwrap();
    let mut from = "candidate";
    for to in path {
        sm::set_stage(pg, &h, &[from], to, "owner", "test")
            .await
            .unwrap()
            .unwrap();
        from = to;
    }
    h
}

#[tokio::test]
async fn only_current_entrants_are_promotable() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else { return };
    clear(&t).await;
    let pg = &t.svc.store.pg;
    let trial = model_in(&t, &["trial"]).await;
    let promoted = model_in(&t, &["trial", "promoted"]).await;
    let retired = model_in(&t, &["retired"]).await;
    let (inside, left) = (
        format!("in-{}", rand_suffix()),
        format!("out-{}", rand_suffix()),
    );
    for n in [&inside, &left] {
        load(&t, &planted_policy(n, 0.035, 8.0)).await;
        ts::enter_search(pg, n, "0000abcd", None, "owner")
            .await
            .unwrap();
    }
    ts::leave_search(pg, &left, "test").await.unwrap();
    let subjects = [
        format!("model:{trial}"),
        format!("model:{promoted}"),
        format!("model:{retired}"),
        format!("policy:{inside}"),
        format!("policy:{left}"),
    ];
    for s in &subjects {
        ts::put_standing(
            pg,
            &ts::Standing {
                subject: s.clone(),
                policies: vec![],
                role: "entrant".into(),
                kind: if s.starts_with("model:") {
                    "model"
                } else {
                    "search"
                }
                .into(),
                model_hash: s.strip_prefix("model:").map(String::from),
                from_us: 0,
                to_us: 1,
                currency: "sol".into(),
                p90_delay_s: 2.9,
                stressed: None,
                verdict: Some(json!({"passes": true, "reason": "passes"})),
                error: None,
                computed_at: Utc::now(),
            },
        )
        .await
        .unwrap();
    }
    let got: Vec<String> = ts::promotable(pg)
        .await
        .unwrap()
        .into_iter()
        .map(|s| s.subject)
        .filter(|s| subjects.contains(s))
        .collect();
    let mut want = vec![subjects[0].clone(), subjects[3].clone()];
    want.sort();
    assert_eq!(got, want);
    sqlx::query("DELETE FROM tournament_standings WHERE subject = ANY($1)")
        .bind(&subjects[..])
        .execute(pg)
        .await
        .unwrap();
    ts::leave_search(pg, &inside, "test cleanup").await.unwrap();
    for h in [&trial, &promoted] {
        sm::set_stage(
            pg,
            h,
            &["trial", "promoted"],
            "retired",
            "owner",
            "test cleanup",
        )
        .await
        .unwrap();
    }
}
