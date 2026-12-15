//! Approvals for consequential actions (7.2) against a real database: each
//! of the four actions an agent asks for waits in the queue and is not
//! done; the owner's approval does it after checking again (the calibration
//! gates still refuse); a request that went stale is refused at approval;
//! an expired one can't be approved; only the owner decides; read keys are
//! still refused; the row records who asked and who decided; an agent sees
//! only its own requests. Runs only when `MB_TEST_DATABASE_URL` points at a
//! disposable database.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use mb_contracts::ToEngine;
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::agent::Actor;
use mb_service::models::ImportIn;
use mb_service::{Service, ServiceError, Status};
use mb_store::Store;
use mb_store::models as sm;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

const OWNER: &str = "owner-token-for-approval-tests-0123456789";

/// Tests that change the shared settings take turns.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The setting these tests change (and put back): nothing else in the
/// service tests depends on it.
const KEY: &str = "signer.exit_reserve_sol";

struct T {
    svc: Service,
    engine: UnboundedReceiver<ToEngine>,
    _dir: tempfile::TempDir,
}

fn rand_suffix() -> String {
    let n: u64 = rand::random();
    bs58::encode(n.to_le_bytes()).into_string()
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
    let mut svc = Service::new(
        store,
        cg,
        OWNER,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    // The engine link's queue, so a test sees what would reach the engine.
    let (etx, engine) = tokio::sync::mpsc::unbounded_channel();
    svc.engine_ctl = Some(etx);
    Some(T {
        svc,
        engine,
        _dir: dir,
    })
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

/// A fresh model (the trainer's fixture under a new name), imported by
/// `by` and moved to trial, as entering it would.
async fn model_in_trial(t: &T, by: &Actor) -> String {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../trainer/fixtures/model");
    let mut i = ImportIn::from_dir(&dir).unwrap();
    i.manifest_toml = i.manifest_toml.replace(
        "name = \"gbdt-net-positive\"",
        &format!("name = \"t-{}\"", rand_suffix()),
    );
    let hash = i.files().unwrap().hash_hex();
    t.svc
        .run(
            by,
            "model.import",
            &json!({"manifest_toml": i.manifest_toml, "model_bin_base64": i.model_bin_base64,
                    "test_vectors_json": i.test_vectors_json}),
        )
        .await
        .unwrap();
    sm::set_stage(
        &t.svc.store.pg,
        &hash,
        &["candidate"],
        "trial",
        &by.who(),
        "entered (test)",
    )
    .await
    .unwrap()
    .unwrap();
    hash
}

async fn stage(t: &T, hash: &str) -> String {
    sm::get(&t.svc.store.pg, hash).await.unwrap().unwrap().stage
}

async fn setting(t: &T) -> Value {
    mb_service::settings::load(&t.svc.store.pg)
        .await
        .unwrap()
        .get(KEY)
        .clone()
}

async fn put_back(t: &T) {
    t.svc
        .run(
            &Actor::Owner,
            "settings.set",
            &json!({"key": KEY, "value": 0.06}),
        )
        .await
        .unwrap();
}

async fn calibration_policies(t: &T) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM policies WHERE name LIKE 'calibration-%'")
        .fetch_one(&t.svc.store.pg)
        .await
        .unwrap()
}

fn awaiting(v: &Value) -> i64 {
    assert_eq!(v["status"], "awaiting_approval", "{v}");
    assert!(v["expires_at"].is_string(), "{v}");
    assert!(v["what"].as_str().is_some_and(|w| w.len() > 20), "{v}");
    v["approval"].as_i64().unwrap()
}

fn kills(rx: &mut UnboundedReceiver<ToEngine>) -> Vec<(bool, String)> {
    let mut out = vec![];
    while let Ok(m) = rx.try_recv() {
        if let ToEngine::Kill { engaged, by, .. } = m {
            out.push((engaged, by));
        }
    }
    out
}

async fn approve(t: &T, id: i64) -> Value {
    t.svc
        .approval_decide(&Actor::Owner, id, true, None)
        .await
        .unwrap()
}

#[tokio::test]
async fn each_action_an_agent_asks_for_waits_and_the_owner_approval_does_it() {
    let _turn = TURN.lock().await;
    let Some(mut t) = setup().await else { return };
    let (_, a) = key(&t, "propose").await;
    let hash = model_in_trial(&t, &a).await;
    let policies_before = calibration_policies(&t).await;
    put_back(&t).await;

    // 1. A live policy (the calibration trades).
    let cal = awaiting(
        &t.svc
            .run(
                &a,
                "calibrate.live",
                &json!({"pools": [1, 2], "trades": 4, "size_sol": 0.01, "confirm": true, "reason": "measure landing"}),
            )
            .await
            .unwrap(),
    );
    // 2. A promotion.
    let promote = awaiting(
        &t.svc
            .run(
                &a,
                "model.promote",
                &json!({"hash": &hash[..12], "reason": "beat momentum on stressed paper results"}),
            )
            .await
            .unwrap(),
    );
    // 3. The kill switch off.
    let kill = awaiting(
        &t.svc
            .run(&a, "kill.off", &json!({"reason": "the outage is over"}))
            .await
            .unwrap(),
    );
    // 4. A mandate limit.
    let limit = awaiting(
        &t.svc
            .run(&a, "mandate.change", &json!({"key": KEY, "value": 0.08}))
            .await
            .unwrap(),
    );

    // Nothing was done.
    assert_eq!(calibration_policies(&t).await, policies_before);
    assert_eq!(stage(&t, &hash).await, "trial");
    assert!(kills(&mut t.engine).is_empty());
    assert_eq!(setting(&t).await, json!(0.06));

    // The owner sees each, in plain words, with who asked.
    let list = t
        .svc
        .approvals_list(&Actor::Owner, false, 500)
        .await
        .unwrap();
    for id in [cal, promote, kill, limit] {
        let r = list["approvals"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("{id} not listed"));
        assert_eq!(r["status"], "pending");
        assert_eq!(r["requested_by"], json!(a.who()));
        assert!(r["decided_by"].is_null());
    }
    let p = t.svc.approval_show(&Actor::Owner, promote).await.unwrap();
    assert_eq!(p["request"]["hash"], json!(hash), "the full hash is kept");
    assert!(p["summary"].as_str().unwrap().contains("beat momentum"));

    // Approved: each is done after its checks pass again …
    let r = approve(&t, kill).await;
    assert_eq!(r["status"], "approved", "{r}");
    let k = kills(&mut t.engine);
    assert_eq!(k.len(), 1);
    assert!(!k[0].0, "turned off");
    assert!(k[0].1.contains(&format!("approval {kill}")), "{}", k[0].1);

    // (over MCP with the owner's key, the same)
    let r = mb_service::mcp::call(
        &t.svc,
        &Actor::Owner,
        "run",
        &json!({"action": "approval.decide", "args": {"id": promote, "decision": "approve"}}),
    )
    .await
    .unwrap();
    assert_eq!(r["status"], "approved", "{r}");
    assert_eq!(stage(&t, &hash).await, "promoted");
    let hist = sm::history(&t.svc.store.pg, &hash).await.unwrap();
    let last = hist.last().unwrap();
    assert_eq!(last.to_stage, "promoted");
    assert_eq!(last.author, "owner");
    assert!(
        last.reason.contains("beat momentum")
            && last.reason.contains(&format!("asked by {}", a.who())),
        "{}",
        last.reason
    );

    let r = approve(&t, limit).await;
    assert_eq!(r["status"], "approved", "{r}");
    assert_eq!(setting(&t).await, json!(0.08));

    // … except the live load: no engine runs here, so its gates still
    // refuse and nothing loads.
    let r = approve(&t, cal).await;
    assert_eq!(r["status"], "failed", "{r}");
    assert!(r["outcome"]["refused"].as_str().unwrap().contains("gate"));
    assert_eq!(r["outcome"]["gates"][0]["gate"], "live");
    assert_eq!(r["outcome"]["gates"][0]["pass"], false);
    assert_eq!(calibration_policies(&t).await, policies_before);

    // The audit trail: who asked, who decided, when.
    for id in [cal, promote, kill, limit] {
        let r = t.svc.approval_show(&Actor::Owner, id).await.unwrap();
        assert_eq!(r["requested_by"], json!(a.who()));
        assert_eq!(r["decided_by"], "owner");
        assert!(
            r["decided_at"].is_string() && r["done_at"].is_string(),
            "{r}"
        );
        assert!(r["outcome"].is_object(), "{r}");
    }
    // It can't be rewritten or deleted, and a decision is made once.
    let pg = &t.svc.store.pg;
    for sql in [
        "UPDATE approvals SET requested_by = 'owner' WHERE id = $1",
        "UPDATE approvals SET decided_by = 'agent:x' WHERE id = $1",
        "UPDATE approvals SET status = 'pending' WHERE id = $1",
        "DELETE FROM approvals WHERE id = $1",
    ] {
        assert!(
            sqlx::query(sql).bind(kill).execute(pg).await.is_err(),
            "{sql}"
        );
    }
    assert!(matches!(
        t.svc.approval_decide(&Actor::Owner, kill, true, None).await,
        Err(ServiceError::Conflict(_))
    ));

    // The owner acts at once, without the queue.
    let v = t
        .svc
        .run(&Actor::Owner, "kill.off", &json!({}))
        .await
        .unwrap();
    assert_eq!(v["engaged"], false, "{v}");
    assert_eq!(kills(&mut t.engine).len(), 1);
    put_back(&t).await;
}

#[tokio::test]
async fn a_request_that_went_stale_is_refused_at_approval() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else { return };
    let (_, a) = key(&t, "propose").await;
    put_back(&t).await;

    // The setting changed after the agent asked.
    let id = awaiting(
        &t.svc
            .run(&a, "mandate.change", &json!({"key": KEY, "value": 0.1}))
            .await
            .unwrap(),
    );
    t.svc
        .run(
            &Actor::Owner,
            "settings.set",
            &json!({"key": KEY, "value": 0.07}),
        )
        .await
        .unwrap();
    let r = approve(&t, id).await;
    assert_eq!(r["status"], "failed", "{r}");
    assert!(
        r["outcome"]["refused"]
            .as_str()
            .unwrap()
            .contains("changed since the request"),
        "{r}"
    );
    assert_eq!(setting(&t).await, json!(0.07), "not applied");

    // The model was retired after the agent asked.
    let hash = model_in_trial(&t, &a).await;
    let id = awaiting(
        &t.svc
            .run(
                &a,
                "model.promote",
                &json!({"hash": hash, "reason": "good"}),
            )
            .await
            .unwrap(),
    );
    t.svc
        .model_stage(&Actor::Owner, &hash, "retired", "decayed")
        .await
        .unwrap();
    let r = approve(&t, id).await;
    assert_eq!(r["status"], "failed", "{r}");
    assert!(
        r["outcome"]["refused"]
            .as_str()
            .unwrap()
            .contains("retired"),
        "{r}"
    );
    assert_eq!(stage(&t, &hash).await, "retired");

    // A request that couldn't be carried out isn't queued at all.
    assert!(matches!(
        t.svc
            .run(&a, "model.promote", &json!({"hash": hash, "reason": "x"}))
            .await,
        Err(ServiceError::Conflict(_))
    ));
    for bad in [
        json!({"key": "screen.rules", "value": null}),
        json!({"key": KEY, "value": 7}),
        json!({"key": KEY, "value": 0.07}),
    ] {
        assert!(
            matches!(
                t.svc.run(&a, "mandate.change", &bad).await,
                Err(ServiceError::BadRequest(_))
            ),
            "{bad}"
        );
    }
    assert!(matches!(
        t.svc
            .run(
                &a,
                "calibrate.live",
                &json!({"pools": [1], "size_sol": 0.5})
            )
            .await,
        Err(ServiceError::BadRequest(_))
    ));
    put_back(&t).await;
}

#[tokio::test]
async fn an_expired_request_cannot_be_approved() {
    let _turn = TURN.lock().await;
    let Some(mut t) = setup().await else { return };
    let (_, a) = key(&t, "propose").await;
    // The expiry is the owner's setting.
    t.svc
        .run(
            &Actor::Owner,
            "settings.set",
            &json!({"key": "approvals.expiry_hours", "value": 2}),
        )
        .await
        .unwrap();
    let v = t.svc.run(&a, "kill.off", &json!({})).await.unwrap();
    let id = awaiting(&v);
    let expires: chrono::DateTime<chrono::Utc> = v["expires_at"].as_str().unwrap().parse().unwrap();
    let left = (expires - chrono::Utc::now()).num_minutes();
    assert!((115..=120).contains(&left), "{left} min");
    t.svc
        .run(
            &Actor::Owner,
            "settings.set",
            &json!({"key": "approvals.expiry_hours", "value": 24}),
        )
        .await
        .unwrap();
    // Fast-forward past its expiry.
    sqlx::query("UPDATE approvals SET expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(id)
        .execute(&t.svc.store.pg)
        .await
        .unwrap();
    let e = t
        .svc
        .approval_decide(&Actor::Owner, id, true, None)
        .await
        .unwrap_err();
    assert!(
        matches!(&e, ServiceError::Conflict(m) if m.contains("expired")),
        "{e:?}"
    );
    assert!(kills(&mut t.engine).is_empty(), "not acted on");
    let r = t.svc.approval_show(&Actor::Owner, id).await.unwrap();
    assert_eq!(r["status"], "expired");
    assert!(r["decided_by"].is_null());
    // It no longer waits in the owner's list.
    let list = t
        .svc
        .approvals_list(&Actor::Owner, false, 500)
        .await
        .unwrap();
    assert!(
        !list["approvals"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == id)
    );
}

#[tokio::test]
async fn only_the_owner_decides_and_lower_scopes_are_still_refused() {
    let Some(mut t) = setup().await else { return };
    let (token, a) = key(&t, "propose").await;
    let (read_token, read) = key(&t, "read").await;
    let (_, memo) = key(&t, "memo").await;
    let gated = [
        ("calibrate.live", json!({"pools": [1]})),
        (
            "model.promote",
            json!({"hash": "ab".repeat(32), "reason": "x"}),
        ),
        ("kill.off", json!({})),
        ("mandate.change", json!({"key": KEY, "value": 0.09})),
    ];
    for who in [&Actor::Public, &read, &memo] {
        for (action, args) in &gated {
            assert!(
                matches!(
                    t.svc.run(who, action, args).await,
                    Err(ServiceError::Scope(_))
                ),
                "{action} by {who:?}"
            );
        }
    }
    let id = awaiting(&t.svc.run(&a, "kill.off", &json!({})).await.unwrap());
    // An agent can't list or decide, through any door.
    for who in [&a, &read] {
        assert!(matches!(
            t.svc
                .run(
                    who,
                    "approval.decide",
                    &json!({"id": id, "decision": "approve"})
                )
                .await,
            Err(ServiceError::Scope(_))
        ));
        assert!(matches!(
            t.svc.run(who, "approval.list", &json!({})).await,
            Err(ServiceError::Scope(_))
        ));
        assert!(matches!(
            t.svc.approval_decide(who, id, true, None).await,
            Err(ServiceError::Scope(_))
        ));
    }
    let app = mb_service::http::router(t.svc.clone(), None);
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let http = reqwest::Client::new();
    for tok in [Some(token.as_str()), Some(read_token.as_str()), None] {
        let mut r = http.post(format!("{base}/approvals/{id}/approve"));
        if let Some(tok) = tok {
            r = r.bearer_auth(tok);
        }
        assert_eq!(r.send().await.unwrap().status(), 403);
        let mut r = http.get(format!("{base}/approvals"));
        if let Some(tok) = tok {
            r = r.bearer_auth(tok);
        }
        assert_eq!(r.send().await.unwrap().status(), 403);
    }
    assert_eq!(
        t.svc.approval_show(&Actor::Owner, id).await.unwrap()["status"],
        "pending"
    );
    // Over HTTP an agent's /kill off waits too; a read key, or turning it
    // on, is refused as before.
    let r = http
        .post(format!("{base}/kill"))
        .bearer_auth(&token)
        .json(&json!({"engaged": false}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    let id2 = awaiting(&v);
    for (tok, engaged) in [(&read_token, false), (&token, true)] {
        let r = http
            .post(format!("{base}/kill"))
            .bearer_auth(tok)
            .json(&json!({"engaged": engaged}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 403);
    }
    assert!(kills(&mut t.engine).is_empty());
    // The owner decides over HTTP: declined with a reason, nothing done.
    let r: Value = http
        .post(format!("{base}/approvals/{id2}/decline"))
        .bearer_auth(OWNER)
        .json(&json!({"reason": "not yet"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(r["status"], "declined", "{r}");
    assert_eq!(r["reason"], "not yet");
    assert_eq!(r["decided_by"], "owner");
    assert!(kills(&mut t.engine).is_empty());
    let all: Value = http
        .get(format!("{base}/approvals?all=true"))
        .bearer_auth(OWNER)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        all["approvals"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == id2 && r["status"] == "declined")
    );
}

#[tokio::test]
async fn an_agent_sees_only_its_own_requests() {
    let Some(t) = setup().await else { return };
    let (_, a) = key(&t, "propose").await;
    let (_, b) = key(&t, "propose").await;
    let mine = awaiting(&t.svc.run(&a, "kill.off", &json!({})).await.unwrap());
    let theirs = awaiting(&t.svc.run(&b, "kill.off", &json!({})).await.unwrap());
    let s = t.svc.run(&a, "approval.status", &json!({})).await.unwrap();
    let ids: Vec<i64> = s["approvals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, vec![mine]);
    let one = t
        .svc
        .run(&a, "approval.status", &json!({"id": mine}))
        .await
        .unwrap();
    assert_eq!(one["status"], "pending");
    assert!(matches!(
        t.svc
            .run(&a, "approval.status", &json!({"id": theirs}))
            .await,
        Err(ServiceError::NotFound(_))
    ));
    // The agent sees the owner's decision and reason.
    t.svc
        .approval_decide(&Actor::Owner, mine, false, Some("the market is unsettled"))
        .await
        .unwrap();
    let one = t
        .svc
        .run(&a, "approval.status", &json!({"id": mine}))
        .await
        .unwrap();
    assert_eq!(one["status"], "declined");
    assert_eq!(one["reason"], "the market is unsettled");
    // The owner sees both.
    for id in [mine, theirs] {
        t.svc
            .run(&Actor::Owner, "approval.status", &json!({"id": id}))
            .await
            .unwrap();
    }
    // The built-in chat's tools ask as `agent:chat.<id>` (7.3); the row
    // names that asker.
    let v = t
        .svc
        .request_approval("agent:chat.7", "kill.off", &json!({}))
        .await
        .unwrap();
    let r = t
        .svc
        .approval_show(&Actor::Owner, awaiting(&v))
        .await
        .unwrap();
    assert_eq!(r["requested_by"], "agent:chat.7");
}

/// Journals the kill switch turning on, as the engine would (the brain
/// tails the engine's journal into this table).
async fn journal_kill_on(t: &T) {
    let pg = &t.svc.store.pg;
    let seq = mb_store::exec::journal_last_seq(pg).await.unwrap() + 1;
    let at = chrono::Utc::now();
    mb_store::exec::insert_journal(
        pg,
        &[mb_store::exec::JournalRow {
            seq,
            kind: "kill",
            at,
            policy: None,
            instrument: None,
            record: json!({"engaged": true, "flatten": false, "by": "owner", "at": at.timestamp_micros()}),
            raw: None,
        }],
    )
    .await
    .unwrap();
}

/// Review 20261208-114631 (F5): a request to turn the kill switch off is
/// stale if the switch was turned on again after it was made: approving
/// it fails with a plain reason and nothing reaches the engine. A request
/// made after the switch went on is carried out.
#[tokio::test]
async fn a_kill_off_request_is_stale_once_the_switch_is_turned_on_again() {
    let _turn = TURN.lock().await;
    let Some(mut t) = setup().await else { return };
    let (_, a) = key(&t, "propose").await;
    journal_kill_on(&t).await;
    let stale = awaiting(&t.svc.run(&a, "kill.off", &json!({})).await.unwrap());
    // The owner turns it on again after the request.
    journal_kill_on(&t).await;
    let fresh = awaiting(&t.svc.run(&a, "kill.off", &json!({})).await.unwrap());
    let r = approve(&t, stale).await;
    assert_eq!(r["status"], "failed", "{r}");
    assert!(
        r["outcome"]["refused"]
            .as_str()
            .unwrap()
            .contains("turned on again"),
        "{r}"
    );
    assert!(kills(&mut t.engine).is_empty(), "the switch stays on");
    let r = approve(&t, fresh).await;
    assert_eq!(r["status"], "approved", "{r}");
    let k = kills(&mut t.engine);
    assert_eq!(k.len(), 1);
    assert!(!k[0].0, "turned off");
}

/// Review 20261208-114631 (F14): the owner's own `run calibrate.live`
/// takes the documented `reason` (and `why`) as the approval path does,
/// rather than refusing them as unknown fields.
#[tokio::test]
async fn the_owner_can_give_a_reason_for_the_calibration_trades() {
    let Some(t) = setup().await else { return };
    for extra in ["reason", "why"] {
        let r = t
            .svc
            .run(
                &Actor::Owner,
                "calibrate.live",
                &json!({"pools": [1], extra: "measure the real costs"}),
            )
            .await;
        if let Err(ServiceError::BadRequest(m)) = &r {
            panic!("{extra}: refused as a bad request: {m}");
        }
        let v = r.unwrap();
        assert_ne!(v["loaded"], json!(true), "no confirm: nothing loads");
    }
}
