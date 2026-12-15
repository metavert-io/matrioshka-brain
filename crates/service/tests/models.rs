//! The model registry (5.14) and the agents' model loop (5.16) against a
//! real database: import checks, idempotency, stages journaled with their
//! author, the scopes of each action, entering a model through the
//! proposal checks, and an MCP session that imports the trainer's fixture
//! and enters it. Runs only when `MB_TEST_DATABASE_URL` points at a
//! disposable database.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use chrono::Utc;
use mb_models::artifact::TestVectors;
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::agent::Actor;
use mb_service::models::ImportIn;
use mb_service::{Service, ServiceError, Status};
use mb_store::Store;
use mb_store::mind as m;
use mb_store::models as sm;
use serde_json::{Value, json};

const WSOL: &str = "So11111111111111111111111111111111111111112";
const OWNER: &str = "owner-token-for-model-tests-0123456789";

/// Tests that enter models take turns: they share the mandate's policy
/// count and the tournament's places.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct T {
    svc: Service,
    pool: String,
    dir: tempfile::TempDir,
}

fn rand_suffix() -> String {
    let n: u64 = rand::random();
    bs58::encode(n.to_le_bytes()).into_string()
}

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../trainer/fixtures/model")
}

fn fixture() -> ImportIn {
    ImportIn::from_dir(&fixture_dir()).unwrap()
}

fn expected_hash() -> String {
    std::fs::read_to_string(fixture_dir().join("../expected_hash.txt"))
        .unwrap()
        .trim()
        .to_string()
}

/// The fixture under a fresh name: the same model, a new artifact (the
/// manifest is part of the hash), so a test owns its model's stages.
fn unique() -> ImportIn {
    let mut i = fixture();
    i.manifest_toml = i.manifest_toml.replace(
        "name = \"gbdt-net-positive\"",
        &format!("name = \"t-{}\"", rand_suffix()),
    );
    i
}

fn hash_of(i: &ImportIn) -> String {
    i.files().unwrap().hash_hex()
}

async fn setup() -> Option<T> {
    let url = std::env::var("MB_TEST_DATABASE_URL").ok()?;
    let dir = tempfile::tempdir().unwrap();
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
        OWNER,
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
    Some(T { svc, pool, dir })
}

async fn key(t: &T, scope: &str) -> (String, Actor) {
    let name = format!("{scope}-{}", rand_suffix());
    let r = t
        .svc
        .run(
            &Actor::Owner,
            "keys.create",
            &json!({"name": name, "scope": scope}),
        )
        .await
        .unwrap();
    let token = r["token"].as_str().unwrap().to_string();
    let actor = t.svc.actor(Some(&token)).await.unwrap();
    (token, actor)
}

fn import_args(i: &ImportIn) -> Value {
    json!({"manifest_toml": i.manifest_toml, "model_bin_base64": i.model_bin_base64,
           "test_vectors_json": i.test_vectors_json})
}

/// Room for this test's policies and entrants in the shared database:
/// earlier runs' test policies removed, their test models retired, the
/// mandate's count raised.
async fn make_room(t: &T) {
    let pg = &t.svc.store.pg;
    for n in m::active_generated(pg, mb_types::now_us())
        .await
        .unwrap()
        .iter()
        .filter(|n| n.starts_with("momentum-Pool"))
    {
        t.svc
            .policy_cmd(
                mb_service::Caller::Owner,
                n,
                mb_contracts::exec::PolicyCmd::Remove,
            )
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
    let active = m::active_generated(pg, mb_types::now_us())
        .await
        .unwrap()
        .len();
    t.svc
        .run(
            &Actor::Owner,
            "settings.set",
            &json!({"key": "mandate.max_generated", "value": active + 4}),
        )
        .await
        .unwrap();
}

fn failed_checks(v: &Value) -> Vec<String> {
    v["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["pass"] == false)
        .map(|c| c["check"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn importing_twice_is_idempotent_and_the_import_is_journaled() {
    // make_room (in the entering tests) retires every test model: not while
    // this one is looking for its candidate.
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else { return };
    let (_, a) = key(&t, "propose").await;
    let i = unique();
    let h = hash_of(&i);
    let first = t
        .svc
        .run(&a, "model.import", &import_args(&i))
        .await
        .unwrap();
    assert_eq!(first["hash"], json!(h));
    assert_eq!(first["new"], true);
    assert_eq!(first["stage"], "candidate");
    assert_eq!(first["imported_by"], json!(a.who()));
    assert_eq!(first["threshold"], 0.41);
    // Stored by content where the engine loads it.
    let dir = t.dir.path().join("models").join(&h);
    assert!(mb_service::models::verify(&dir).is_ok());
    // Again, by the owner this time: nothing changes.
    let again = t.svc.model_import(&Actor::Owner, i.clone()).await.unwrap();
    assert_eq!(again["hash"], json!(h));
    assert_eq!(again["new"], false);
    assert_eq!(
        again["imported_by"],
        json!(a.who()),
        "the first author stays"
    );
    // Other test files use the same fixture model and retire it when they
    // finish ("test cleanup"), possibly while this runs: leave those out.
    let hist: Vec<_> = sm::history(&t.svc.store.pg, &h)
        .await
        .unwrap()
        .into_iter()
        .filter(|c| c.reason != "test cleanup")
        .collect();
    assert_eq!(hist.len(), 1, "{hist:?}");
    assert_eq!(hist[0].from_stage, None);
    assert_eq!(hist[0].to_stage, "candidate");
    assert_eq!(hist[0].author, a.who());
    assert_eq!(
        std::fs::read_dir(t.dir.path().join("models"))
            .unwrap()
            .count(),
        1,
        "no staging folders left"
    );
    // find and describe see it; a prefix names it.
    let found = t
        .svc
        .find(&Actor::Public, "models", &json!({"stage": "candidate"}))
        .await
        .unwrap();
    assert!(
        found["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["hash"] == json!(h))
    );
    let d = t
        .svc
        .describe(&Actor::Public, "model", &h[..10], &json!({}))
        .await
        .unwrap();
    assert_eq!(d["hash"], json!(h));
    assert_eq!(d["artifact"]["verified"], true);
    assert_eq!(d["registry"]["matches"], true);
    assert_eq!(d["provenance"]["dataset_format"], "mb-labels/1");
    assert!(matches!(
        t.svc
            .find(&Actor::Public, "models", &json!({"stage": "x"}))
            .await,
        Err(ServiceError::BadRequest(_))
    ));
}

#[tokio::test]
async fn bad_artifacts_are_refused_and_nothing_is_registered() {
    let Some(t) = setup().await else { return };
    let (_, a) = key(&t, "propose").await;
    let refuse = |i: ImportIn| {
        let svc = t.svc.clone();
        let a = a.clone();
        async move {
            let h = hash_of(&i);
            let e = match svc.run(&a, "model.import", &import_args(&i)).await {
                Err(ServiceError::BadRequest(e)) => e,
                other => panic!("{other:?}"),
            };
            assert!(sm::get(&svc.store.pg, &h).await.unwrap().is_none());
            e
        }
    };
    // A failing test vector: refused with the row and its inputs.
    let mut i = unique();
    let mut tv: TestVectors = serde_json::from_str(&i.test_vectors_json).unwrap();
    tv.rows[5].y = 0.123;
    i.test_vectors_json = serde_json::to_string(&tv).unwrap();
    let e = refuse(i).await;
    assert!(
        e.starts_with("test vector row 5 failed: expected 0.123"),
        "{e}"
    );
    assert!(e.contains("\"flow_imbalance_5m\":"), "{e}");
    // Corrupted weights.
    let mut i = unique();
    let mut b = i.files().unwrap().model.unwrap();
    let k = b.len() - 2;
    b[k] ^= 0x3f;
    use base64::Engine as _;
    i.model_bin_base64 = Some(base64::engine::general_purpose::STANDARD.encode(&b));
    let e = refuse(i.clone()).await;
    assert!(e.starts_with("test vector row 0 failed"), "{e}");
    i.model_bin_base64 = Some(base64::engine::general_purpose::STANDARD.encode(&b[..100]));
    let e = refuse(i).await;
    assert!(e.contains("model.bin"), "{e}");
    // A missing input.
    let mut i = unique();
    i.manifest_toml = i.manifest_toml.replace("\"rvol_5m\"", "\"rvol_7m\"");
    let e = refuse(i).await;
    assert!(e.contains("input 'rvol_7m' is not in"), "{e}");
    // Another feature registry.
    let mut i = unique();
    let live = mb_features::registry::hash_hex();
    i.manifest_toml = i.manifest_toml.replace(&live, &"cd".repeat(32));
    let e = refuse(i).await;
    assert!(e.starts_with("feature registry mismatch"), "{e}");
    assert!(e.contains(&live) && e.contains(&"cd".repeat(32)), "{e}");
    // Only the staging folders' parent is left, empty.
    let n = std::fs::read_dir(t.dir.path().join("models"))
        .map(|d| d.count())
        .unwrap_or(0);
    assert_eq!(n, 0);
}

#[tokio::test]
async fn each_model_action_has_its_scope() {
    let Some(t) = setup().await else { return };
    let i = unique();
    let h = hash_of(&i);
    let args = import_args(&i);
    let enter = json!({"hash": h, "pool": t.pool, "dry_run": true});
    let stage = json!({"hash": h, "reason": "x"});
    let (_, read) = key(&t, "read").await;
    let (_, memo) = key(&t, "memo").await;
    let (_, propose) = key(&t, "propose").await;
    for who in [&Actor::Public, &read, &memo] {
        for (action, a) in [("model.import", &args), ("model.enter", &enter)] {
            assert!(
                matches!(t.svc.run(who, action, a).await, Err(ServiceError::Scope(_))),
                "{action} by {who:?}"
            );
        }
    }
    t.svc.run(&propose, "model.import", &args).await.unwrap();
    t.svc.run(&propose, "model.enter", &enter).await.unwrap();
    for who in [&Actor::Public, &read, &memo, &propose] {
        for action in ["model.promote", "model.retire"] {
            // A propose key may ask for a promotion (it waits for the
            // owner's approval: tests/approvals.rs), but only of a model in
            // trial; this one is a candidate.
            let want_conflict = action == "model.promote" && who == &propose;
            let r = t.svc.run(who, action, &stage).await;
            assert!(
                if want_conflict {
                    matches!(r, Err(ServiceError::Conflict(_)))
                } else {
                    matches!(r, Err(ServiceError::Scope(_)))
                },
                "{action} by {who:?}: {r:?}"
            );
        }
    }
    // Reading is public.
    t.svc
        .find(&Actor::Public, "tournament", &json!({}))
        .await
        .unwrap();
    t.svc
        .describe(&Actor::Public, "model", &h, &json!({}))
        .await
        .unwrap();
    // The owner may do all of it; promotion needs a model in trial.
    assert!(matches!(
        t.svc.run(&Actor::Owner, "model.promote", &stage).await,
        Err(ServiceError::Conflict(_))
    ));
    t.svc
        .run(&Actor::Owner, "model.retire", &stage)
        .await
        .unwrap();
}

#[tokio::test]
async fn entering_proposes_a_policy_and_stage_changes_are_journaled_with_their_author() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else { return };
    make_room(&t).await;
    let pg = &t.svc.store.pg;
    let (_, a) = key(&t, "propose").await;
    let i = unique();
    let h = hash_of(&i);
    t.svc
        .run(&a, "model.import", &import_args(&i))
        .await
        .unwrap();
    // A dry run checks and changes nothing.
    let dry = t
        .svc
        .run(
            &a,
            "model.enter",
            &json!({"hash": &h[..12], "pool": t.pool, "dry_run": true}),
        )
        .await
        .unwrap();
    assert_eq!(dry["accepted"], false);
    assert!(failed_checks(&dry).is_empty(), "{dry}");
    assert_eq!(sm::get(pg, &h).await.unwrap().unwrap().stage, "candidate");
    // A threshold outside (0, 1) for a probability model is refused.
    assert!(matches!(
        t.svc
            .run(
                &a,
                "model.enter",
                &json!({"hash": h, "pool": t.pool, "threshold": 1.5})
            )
            .await,
        Err(ServiceError::BadRequest(_))
    ));
    // Entered: a policy that uses the model, through the proposal checks.
    let ok = t
        .svc
        .run(
            &a,
            "model.enter",
            &json!({"hash": h, "pool": t.pool, "expiry_h": 1.0, "session": "s-9"}),
        )
        .await
        .unwrap();
    assert_eq!(ok["accepted"], true, "{ok}");
    assert_eq!(ok["loaded"]["mode"], "paper");
    assert_eq!(ok["model"]["stage"], "trial");
    let name = ok["name"].as_str().unwrap().to_string();
    assert!(name.ends_with(&h[..8]), "{name}");
    assert_eq!(ok["policy"]["model"], json!(h));
    assert_eq!(ok["policy"]["entry"], "score >= 0.41");
    let rec = m::proposal(pg, ok["proposal"].as_i64().unwrap())
        .await
        .unwrap()
        .unwrap();
    assert!(rec.accepted);
    assert_eq!(rec.author, a.who());
    assert_eq!(rec.session.as_deref(), Some("s-9"));
    // The tournament lists it with its policy.
    let tour = t.svc.find(&a, "tournament", &json!({})).await.unwrap();
    let mine = tour["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["hash"] == json!(h))
        .cloned()
        .expect("entered");
    assert_eq!(mine["policies"][0]["name"], json!(name));
    assert_eq!(mine["policies"][0]["state"], "active");
    // The owner promotes, then retires: the policy is suspended.
    t.svc
        .run(
            &Actor::Owner,
            "model.promote",
            &json!({"hash": h, "reason": "beat momentum on stressed paper results"}),
        )
        .await
        .unwrap();
    let r = t
        .svc
        .run(
            &Actor::Owner,
            "model.retire",
            &json!({"hash": h, "reason": "decayed"}),
        )
        .await
        .unwrap();
    assert_eq!(r["policies_suspended"], json!([name]));
    let ps = sm::policies_using(pg, std::slice::from_ref(&h))
        .await
        .unwrap();
    assert_eq!(ps[0].state, "suspended");
    assert!(
        ps[0].reason.contains("retired: decayed"),
        "{}",
        ps[0].reason
    );
    // Every change, in order, with its author and reason.
    let hist = sm::history(pg, &h).await.unwrap();
    let got: Vec<(Option<&str>, &str, &str)> = hist
        .iter()
        .map(|c| {
            (
                c.from_stage.as_deref(),
                c.to_stage.as_str(),
                c.author.as_str(),
            )
        })
        .collect();
    let agent = a.who();
    assert_eq!(
        got,
        vec![
            (None, "candidate", agent.as_str()),
            (Some("candidate"), "trial", agent.as_str()),
            (Some("trial"), "promoted", "owner"),
            (Some("promoted"), "retired", "owner"),
        ]
    );
    assert!(hist[1].reason.contains(&name), "{}", hist[1].reason);
    assert_eq!(hist[3].reason, "decayed");
    // The journal can't be rewritten.
    assert!(
        sqlx::query("UPDATE model_stages SET author = 'x' WHERE hash = $1")
            .bind(&h)
            .execute(pg)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("DELETE FROM model_stages WHERE hash = $1")
            .bind(&h)
            .execute(pg)
            .await
            .is_err()
    );
    // A retired model can't be entered again, and re-importing doesn't
    // revive it.
    let again = t
        .svc
        .run(
            &a,
            "model.enter",
            &json!({"hash": h, "pool": t.pool, "dry_run": true}),
        )
        .await
        .unwrap();
    assert_eq!(failed_checks(&again), vec!["model"]);
    let re = t
        .svc
        .run(&a, "model.import", &import_args(&i))
        .await
        .unwrap();
    assert_eq!(re["stage"], "retired");
    assert_eq!(re["new"], false);
    // A retired model can't be promoted or retired again.
    assert!(matches!(
        t.svc
            .run(
                &Actor::Owner,
                "model.retire",
                &json!({"hash": h, "reason": "x"})
            )
            .await,
        Err(ServiceError::Conflict(_))
    ));
}

#[tokio::test]
async fn the_tournament_takes_at_most_six_entrants() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else { return };
    make_room(&t).await;
    let pg = &t.svc.store.pg;
    let (_, a) = key(&t, "propose").await;
    // Fill the trial stage directly up to the limit (other runs' entrants,
    // such as the MCP test's fixture, count too).
    let mut filled = vec![];
    while sm::count_in_stage(pg, "trial").await.unwrap() < mb_service::models::MAX_ENTRANTS {
        let i = unique();
        let h = hash_of(&i);
        t.svc.model_import(&Actor::Owner, i).await.unwrap();
        sm::set_stage(pg, &h, &["candidate"], "trial", "owner", "test fill")
            .await
            .unwrap()
            .unwrap();
        filled.push(h);
    }
    let i = unique();
    let h = hash_of(&i);
    t.svc
        .run(&a, "model.import", &import_args(&i))
        .await
        .unwrap();
    let full = t
        .svc
        .run(&a, "model.enter", &json!({"hash": h, "pool": t.pool}))
        .await
        .unwrap();
    assert_eq!(full["accepted"], false);
    assert_eq!(failed_checks(&full), vec!["entrants"], "{full}");
    assert_eq!(sm::get(pg, &h).await.unwrap().unwrap().stage, "candidate");
    for h in filled {
        t.svc
            .model_stage(&Actor::Owner, &h, "retired", "test cleanup")
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn an_mcp_session_imports_the_trainers_fixture_and_enters_it() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else { return };
    make_room(&t).await;
    let (token, a) = key(&t, "propose").await;
    let app = mb_service::http::router(t.svc.clone(), None);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = reqwest::Client::new();
    let call = |id: u64, name: &str, arguments: Value| {
        let http = http.clone();
        let token = token.clone();
        let body = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                          "params": {"name": name, "arguments": arguments}});
        async move {
            let r: Value = http
                .post(format!("http://{addr}/mcp"))
                .bearer_auth(token)
                .json(&body)
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            r["result"].clone()
        }
    };
    // The run tool lists the new actions.
    let list: Value = http
        .post(format!("http://{addr}/mcp"))
        .bearer_auth(&token)
        .json(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let run_desc = list["result"]["tools"][3]["description"].as_str().unwrap();
    assert!(run_desc.contains("model.import") && run_desc.contains("model.enter"));

    // Import the committed fixture (it may be registered by an earlier run).
    let r = call(
        2,
        "run",
        json!({"action": "model.import", "args": import_args(&fixture())}),
    )
    .await;
    assert_eq!(r["isError"], false, "{r}");
    let h = expected_hash();
    assert_eq!(r["structuredContent"]["hash"], json!(h));
    assert_ne!(r["structuredContent"]["stage"], "retired");

    // Failing test vectors come back as a tool error naming the row.
    let mut bad = fixture();
    let mut tv: TestVectors = serde_json::from_str(&bad.test_vectors_json).unwrap();
    tv.rows[7].y = 0.999;
    bad.test_vectors_json = serde_json::to_string(&tv).unwrap();
    let e = call(
        3,
        "run",
        json!({"action": "model.import", "args": import_args(&bad)}),
    )
    .await;
    assert_eq!(e["isError"], true);
    let text = e["content"][0]["text"].as_str().unwrap();
    assert!(
        text.starts_with("test vector row 7 failed: expected 0.999"),
        "{text}"
    );

    // Enter it: a proposal results, accepted and loaded on paper.
    let r = call(
        4,
        "run",
        json!({"action": "model.enter", "args": {"hash": h, "pool": t.pool, "expiry_h": 1.0}}),
    )
    .await;
    assert_eq!(r["isError"], false, "{r}");
    let out = &r["structuredContent"];
    assert_eq!(out["accepted"], true, "{out}");
    let pid = out["proposal"].as_i64().expect("a proposal");
    let rec = m::proposal(&t.svc.store.pg, pid).await.unwrap().unwrap();
    assert_eq!(rec.author, a.who());
    assert_eq!(rec.body["model"], json!(h));
    assert_eq!(out["model"]["stage"], "trial");

    // find tournament and describe model show it, the same through HTTP.
    let tour = call(5, "find", json!({"kind": "tournament"})).await;
    assert!(
        tour["structuredContent"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["hash"] == json!(h)
                && x["policies"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p["name"] == out["name"])),
        "{tour}"
    );
    let d = call(6, "describe", json!({"kind": "model", "id": h})).await;
    assert_eq!(d["structuredContent"]["stage"], "trial");
    let via_http: Value = http
        .get(format!("http://{addr}/api/models/{h}"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(via_http, d["structuredContent"]);
    // The HTTP import is the same import (idempotent), for agent keys too.
    let again: Value = http
        .post(format!("http://{addr}/api/models/import"))
        .bearer_auth(&token)
        .json(&import_args(&fixture()))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(again["new"], false);
    assert_eq!(again["hash"], json!(h));
    // Retirement is the owner's.
    let r = http
        .post(format!("http://{addr}/api/models/{h}/retire"))
        .bearer_auth(&token)
        .json(&json!({"reason": "mine"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
    let list: Value = http
        .get(format!("http://{addr}/api/models?stage=trial"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        list["models"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["hash"] == json!(h))
    );
    // Leave the fixture's policy out of later runs' way.
    t.svc
        .policy_cmd(
            mb_service::Caller::Owner,
            out["name"].as_str().unwrap(),
            mb_contracts::exec::PolicyCmd::Remove,
        )
        .await
        .unwrap();
}
