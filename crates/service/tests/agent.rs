//! The agent interface end to end against a real database: scoped keys,
//! the agenda's leases, memo grounding and storage, claims, proposals, the
//! MCP protocol and parity between MCP and the HTTP API. Runs only when
//! `MB_TEST_DATABASE_URL` points at a disposable database.

use std::sync::{Arc, RwLock};

use chrono::Utc;
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::agent::{Actor, Scope};
use mb_service::{Service, ServiceError, Status};
use mb_store::mind as m;
use mb_store::{NewEvidence, Store};
use serde_json::{Value, json};

const WSOL: &str = "So11111111111111111111111111111111111111112";
const OWNER: &str = "owner-token-for-tests-0123456789";

/// Tests that change the mandate's policy count, or depend on it, take
/// turns (the database's settings are shared).
static MANDATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Removes (as the owner) the generated policies earlier test runs left
/// active in the shared test database: their pools are all named `Pool…`.
async fn clear_test_policies(svc: &Service) {
    let names = m::active_generated(&svc.store.pg, mb_types::now_us())
        .await
        .unwrap();
    for n in names.iter().filter(|n| n.starts_with("momentum-Pool")) {
        svc.policy_cmd(
            mb_service::Caller::Owner,
            n,
            mb_contracts::exec::PolicyCmd::Remove,
        )
        .await
        .unwrap();
    }
}

struct T {
    svc: Service,
    pool: String,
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
    let svc = Service::new(
        store.clone(),
        cg,
        OWNER,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    // A pool, its token and a passing screen.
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

async fn evidence(t: &T, body: &Value) -> String {
    let bytes = serde_json::to_vec(body).unwrap();
    let h = t
        .svc
        .store
        .evidence
        .put(NewEvidence {
            source: "test",
            endpoint: "/fixture",
            params: json!({}),
            status: 200,
            fetched_at: Utc::now(),
            latency_ms: None,
            items: 1,
            bytes: &bytes,
        })
        .await
        .unwrap();
    mb_contracts::hex32::encode(&h)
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

#[tokio::test]
async fn keys_resolve_to_their_scope_and_revoked_keys_are_refused() {
    let Some(t) = setup().await else { return };
    let (token, a) = key(&t, "memo").await;
    let Actor::Agent { name, scope } = &a else {
        panic!("{a:?}")
    };
    assert_eq!(*scope, Scope::Memo);
    assert_eq!(t.svc.actor(Some(OWNER)).await.unwrap(), Actor::Owner);
    assert_eq!(t.svc.actor(None).await.unwrap(), Actor::Public);
    assert!(matches!(
        t.svc.actor(Some("mba_nope")).await,
        Err(ServiceError::BadToken(_))
    ));
    // The key list never shows tokens.
    let list = t
        .svc
        .run(&Actor::Owner, "keys.list", &json!({}))
        .await
        .unwrap();
    assert!(!list.to_string().contains(&token));
    t.svc
        .run(&Actor::Owner, "keys.revoke", &json!({"name": name}))
        .await
        .unwrap();
    assert!(matches!(
        t.svc.actor(Some(&token)).await,
        Err(ServiceError::BadToken(_))
    ));
}

#[tokio::test]
async fn agents_cannot_reach_owner_actions() {
    let Some(t) = setup().await else { return };
    let (_, a) = key(&t, "propose").await;
    for (action, args) in [
        (
            "settings.set",
            json!({"key": "mandate.max_generated", "value": 50}),
        ),
        ("keys.create", json!({"name": "x", "scope": "propose"})),
        ("keys.list", json!({})),
        ("keys.revoke", json!({"name": "x"})),
    ] {
        assert!(
            matches!(
                t.svc.run(&a, action, &args).await,
                Err(ServiceError::Scope(_))
            ),
            "{action}"
        );
    }
    // Hand-loaded policies can't be suspended by an agent.
    assert!(matches!(
        t.svc
            .run(
                &a,
                "policy.suspend",
                &json!({"name": "momentum", "reason": "x"})
            )
            .await,
        Err(ServiceError::Scope(_))
    ));
    // Public can read but not write.
    assert!(
        t.svc
            .find(&Actor::Public, "agenda", &json!({}))
            .await
            .is_ok()
    );
    assert!(matches!(
        t.svc
            .run(&Actor::Public, "agenda.claim", &json!({"id": 1}))
            .await,
        Err(ServiceError::Scope(_))
    ));
}

#[tokio::test]
async fn the_agenda_leases_and_closes_with_reasons() {
    let Some(t) = setup().await else { return };
    let pg = &t.svc.store.pg;
    let subject = format!("pool:{}", t.pool);
    let id = m::agenda_put(
        pg,
        &subject,
        "candidate",
        "passed screen",
        3.0,
        &json!([]),
        3600,
    )
    .await
    .unwrap();
    // The same subject and kind refreshes rather than duplicates.
    let again = m::agenda_put(
        pg,
        &subject,
        "candidate",
        "passed again",
        4.0,
        &json!([]),
        3600,
    )
    .await
    .unwrap();
    assert_eq!(id, again);
    let (_, a) = key(&t, "memo").await;
    let (_, b) = key(&t, "memo").await;
    let r = t
        .svc
        .run(&a, "agenda.claim", &json!({"id": id}))
        .await
        .unwrap();
    assert_eq!(r["item"]["claimed_by"], json!(a.who()));
    // Another agent can neither claim nor close it while the lease lives.
    assert!(matches!(
        t.svc.run(&b, "agenda.claim", &json!({"id": id})).await,
        Err(ServiceError::Conflict(_))
    ));
    assert!(matches!(
        t.svc
            .run(
                &b,
                "agenda.dismiss",
                &json!({"id": id, "reason": "mine now"})
            )
            .await,
        Err(ServiceError::Conflict(_))
    ));
    let r = t
        .svc
        .run(
            &a,
            "agenda.dismiss",
            &json!({"id": id, "reason": "thin liquidity"}),
        )
        .await
        .unwrap();
    assert_eq!(r["item"]["state"], "dismissed");
    assert_eq!(r["item"]["outcome"]["reason"], "thin liquidity");
    assert_eq!(r["item"]["done_by"], json!(a.who()));
    // Closed: refused with its state.
    let e = t.svc.run(&a, "agenda.claim", &json!({"id": id})).await;
    assert!(matches!(e, Err(ServiceError::Conflict(m)) if m.contains("dismissed")));
}

#[tokio::test]
async fn a_memo_is_stored_only_when_grounded_and_completes_its_agenda_item() {
    let Some(t) = setup().await else { return };
    let pg = &t.svc.store.pg;
    let ev = evidence(&t, &json!({"data": [{"attributes": {"reserve_in_usd": "80512.3", "transactions": {"h1": {"buys": 700, "sells": 534}}}}]})).await;
    let subject = format!("pool:{}", t.pool);
    let item = m::agenda_put(pg, &subject, "candidate", "r", 1.0, &json!([]), 3600)
        .await
        .unwrap();
    let (_, a) = key(&t, "memo").await;
    t.svc
        .run(&a, "agenda.claim", &json!({"id": item}))
        .await
        .unwrap();
    let screen = m::latest_screen(pg, &t.pool).await.unwrap().unwrap().id;
    let memo = |reserve: &str| {
        json!({"memo": {
            "subject": subject, "title": "Liquidity check", "agenda_id": item,
            "session": "s-1", "model": "claude-opus-5-5",
            "sections": [{"heading": "Pool", "statements": [
                {"text": format!("The pool holds {reserve} of liquidity."),
                 "cites": [{"evidence": ev, "index": 0, "path": "/attributes/reserve_in_usd"}]},
                {"text": "Buys were 57% of the hour's 1,234 trades.",
                 "cites": [{"calc": "b / (b + s) * 100", "inputs": {
                     "b": {"evidence": ev, "index": 0, "path": "/attributes/transactions/h1/buys"},
                     "s": {"evidence": ev, "index": 0, "path": "/attributes/transactions/h1/sells"}}},
                           {"calc": "b + s", "inputs": {
                     "b": {"evidence": ev, "index": 0, "path": "/attributes/transactions/h1/buys"},
                     "s": {"evidence": ev, "index": 0, "path": "/attributes/transactions/h1/sells"}}}]},
                {"text": "The screen saw $80.5k.", "cites": [{"screen": screen, "fact": "reserve_usd"}]}
            ]}]
        }})
    };
    let bad = t.svc.run(&a, "memo.submit", &memo("$95k")).await.unwrap();
    assert_eq!(bad["stored"], false);
    let f = &bad["report"]["failures"];
    assert_eq!(f.as_array().unwrap().len(), 1, "{f}");
    assert_eq!(f[0]["number"], "$95k");
    // Checking is free and stores nothing.
    let check = t
        .svc
        .run(&Actor::Public, "memo.check", &memo("$80.5k"))
        .await
        .unwrap();
    assert_eq!(check["report"]["grounded"], true, "{check}");
    assert_eq!(check["stored"], false);
    let ok = t.svc.run(&a, "memo.submit", &memo("$80.5k")).await.unwrap();
    assert_eq!(ok["stored"], true, "{ok}");
    assert_eq!(ok["agenda"], "done");
    let id = ok["memo"].as_i64().unwrap();
    let stored = m::memo(pg, id, false).await.unwrap().unwrap();
    assert!(stored.grounded);
    assert_eq!(stored.author, a.who());
    assert_eq!(stored.session.as_deref(), Some("s-1"));
    assert_eq!(stored.model.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(stored.numbers, 4);
    // Reading through describe counts.
    t.svc
        .describe(&a, "memo", &id.to_string(), &json!({}))
        .await
        .unwrap();
    t.svc
        .describe(&a, "memo", &id.to_string(), &json!({}))
        .await
        .unwrap();
    assert_eq!(m::memo(pg, id, false).await.unwrap().unwrap().reads, 2);
    let item = m::agenda_get(pg, item).await.unwrap().unwrap();
    assert_eq!(item.state, "done");
    assert_eq!(item.outcome.unwrap()["memo"], json!(id));
}

#[tokio::test]
async fn agent_claims_need_resolvable_evidence_and_record_their_author() {
    let Some(t) = setup().await else { return };
    let (_, a) = key(&t, "memo").await;
    let subject = format!("pool:{}", t.pool);
    let args = |ev: Value| {
        json!({"subject": subject, "key": "dev_wallet_sold", "kind": "inferred",
               "value": true, "confidence": 0.7, "evidence": ev, "session": "s-2"})
    };
    for bad in [
        json!([]),
        json!([{"evidence": "00".repeat(32)}]),
        json!([{"claim": -5}]),
    ] {
        assert!(
            matches!(
                t.svc.run(&a, "claim.add", &args(bad.clone())).await,
                Err(ServiceError::BadRequest(_))
            ),
            "{bad}"
        );
    }
    let mut observed = args(json!([{"screen": 1}]));
    observed["kind"] = json!("observed");
    assert!(
        t.svc.run(&a, "claim.add", &observed).await.is_err(),
        "observed is the brain's"
    );
    let ev = evidence(&t, &json!({"sold": true})).await;
    let r = t
        .svc
        .run(&a, "claim.add", &args(json!([{"evidence": ev}])))
        .await
        .unwrap();
    let c = m::claim(&t.svc.store.pg, r["claim"].as_i64().unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(c.author, a.who());
    assert_eq!(c.kind, "inferred");
    assert_eq!(c.session.as_deref(), Some("s-2"));
    let found = t
        .svc
        .find(&a, "claims", &json!({"subject": subject}))
        .await
        .unwrap();
    assert!(
        found["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["id"] == r["claim"])
    );
}

#[tokio::test]
async fn a_proposal_is_checked_recorded_and_refused_or_loaded() {
    let _turn = MANDATE.lock().await;
    let Some(t) = setup().await else { return };
    clear_test_policies(&t.svc).await;
    let pg = &t.svc.store.pg;
    // Earlier runs' policies may still be active in the shared database:
    // leave room for this test's own.
    let active = m::active_generated(pg, mb_types::now_us())
        .await
        .unwrap()
        .len();
    t.svc
        .run(
            &Actor::Owner,
            "settings.set",
            &json!({"key": "mandate.max_generated", "value": active + 3}),
        )
        .await
        .unwrap();
    let (_, memo_key) = key(&t, "memo").await;
    let (_, a) = key(&t, "propose").await;
    // The memo scope can replay but not propose.
    assert!(matches!(
        t.svc
            .run(
                &memo_key,
                "policy.propose",
                &json!({"template": "momentum", "pool": t.pool})
            )
            .await,
        Err(ServiceError::Scope(_))
    ));
    let dry = t
        .svc
        .run(
            &memo_key,
            "sim.run",
            &json!({"template": "momentum", "pool": t.pool}),
        )
        .await
        .unwrap();
    assert_eq!(dry["dry_run"], true);
    assert_eq!(dry["accepted"], false);
    assert!(
        dry["checks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["pass"] == true),
        "{dry}"
    );
    assert!(
        dry["sim"]["skipped"].is_string(),
        "no event log in a test brain: {}",
        dry["sim"]
    );
    assert_eq!(dry["defaults_added"].as_array().unwrap().len(), 3);
    // Over the mandate: recorded, refused, not loaded.
    let over = t
        .svc
        .run(
            &a,
            "policy.propose",
            &json!({"template": "momentum", "pool": t.pool,
              "overrides": {"limits": {"max_notional_quote": 9.0}}}),
        )
        .await
        .unwrap();
    assert_eq!(over["accepted"], false);
    let failed: Vec<&str> = over["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["pass"] == false)
        .map(|c| c["check"].as_str().unwrap())
        .collect();
    assert_eq!(failed, vec!["notional"]);
    let rec = m::proposal(pg, over["proposal"].as_i64().unwrap())
        .await
        .unwrap()
        .unwrap();
    assert!(!rec.accepted);
    assert_eq!(rec.author, a.who());
    // Within the mandate: loaded on paper (no engine link in the test).
    let ok = t
        .svc
        .run(
            &a,
            "policy.propose",
            &json!({"template": "momentum", "pool": t.pool, "expiry_h": 1.0, "session": "s-3"}),
        )
        .await
        .unwrap();
    assert_eq!(ok["accepted"], true, "{ok}");
    assert_eq!(ok["loaded"]["mode"], "paper");
    // The brain's attention pass is woken, so the pool gets its feed now.
    assert!(
        tokio::time::timeout(
            std::time::Duration::from_millis(500),
            t.svc.policies_changed.notified()
        )
        .await
        .is_ok(),
        "the attention pass wasn't told"
    );
    let name = ok["name"].as_str().unwrap();
    assert!(
        m::active_generated(pg, mb_types::now_us())
            .await
            .unwrap()
            .contains(&name.to_string())
    );
    let d = t
        .svc
        .describe(&a, "policy", name, &json!({}))
        .await
        .unwrap();
    assert_eq!(d["generated"], true);
    assert_eq!(d["proposal"]["session"], "s-3");
    // The agent may suspend its own generated policy.
    t.svc
        .run(
            &a,
            "policy.suspend",
            &json!({"name": name, "reason": "invalidated by memo"}),
        )
        .await
        .unwrap();
    // The owner loads their own version under that name. Agents can then
    // neither replace it with a new proposal nor suspend it, though an
    // accepted proposal for the name exists.
    let mut own = ok["policy"].clone();
    own["version"] = json!(own["version"].as_u64().unwrap() + 1);
    own["limits"]["max_quote_per_trade"] = json!(0.25);
    t.svc
        .policy_load(mb_service::Caller::Owner, own)
        .await
        .unwrap();
    let again = t
        .svc
        .run(
            &a,
            "policy.propose",
            &json!({"template": "momentum", "pool": t.pool, "expiry_h": 1.0}),
        )
        .await
        .unwrap();
    assert_eq!(again["accepted"], false, "{again}");
    assert!(
        again["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["check"] == "owner_policy" && c["pass"] == false),
        "{again}"
    );
    assert!(matches!(
        t.svc
            .run(
                &a,
                "policy.suspend",
                &json!({"name": name, "reason": "mine now"})
            )
            .await,
        Err(ServiceError::Scope(_))
    ));
    // A full mandate refuses the next one.
    t.svc
        .run(
            &Actor::Owner,
            "settings.set",
            &json!({"key": "mandate.max_generated", "value": 0}),
        )
        .await
        .unwrap();
    let full = t
        .svc
        .run(
            &a,
            "policy.propose",
            &json!({"template": "momentum", "pool": t.pool, "dry_run": true}),
        )
        .await
        .unwrap();
    let gen_check = full["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["check"] == "generated")
        .cloned()
        .unwrap();
    assert_eq!(gen_check["pass"], false, "{gen_check}");
    t.svc
        .run(
            &Actor::Owner,
            "settings.set",
            &json!({"key": "mandate.max_generated", "value": 5}),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn mcp_speaks_the_protocol_and_matches_the_http_api() {
    let Some(t) = setup().await else { return };
    let (token, _) = key(&t, "memo").await;
    let app = mb_service::http::router(t.svc.clone(), None);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = reqwest::Client::new();
    let rpc = |body: Value| {
        let http = http.clone();
        let token = token.clone();
        async move {
            http.post(format!("http://{addr}/mcp"))
                .bearer_auth(token)
                .json(&body)
                .send()
                .await
                .unwrap()
        }
    };
    let init = rpc(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}}))
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert!(init["result"]["capabilities"]["tools"].is_object());
    // A notification gets 202 and no body.
    let n = rpc(json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).await;
    assert_eq!(n.status(), 202);
    let list: Value = rpc(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}))
        .await
        .json()
        .await
        .unwrap();
    // The four verbs, then the maps and Wallet Forensics (with no token
    // configured this is someone's own copy, which has them all).
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names[..4], ["status", "find", "describe", "run"]);
    assert!(names.contains(&"wallets") && names.len() <= 8, "{names:?}");
    // Unknown methods are JSON-RPC errors; tool failures are tool results.
    let e: Value = rpc(json!({"jsonrpc": "2.0", "id": 3, "method": "nope"}))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(e["error"]["code"], -32601);
    let denied: Value = rpc(json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call",
        "params": {"name": "run", "arguments": {"action": "keys.list"}}}))
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(denied["result"]["isError"], true);
    assert!(
        denied["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("owner")
    );
    // Parity: the same call through MCP and HTTP gives the same answer.
    let via_mcp: Value = rpc(json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call",
        "params": {"name": "describe", "arguments": {"kind": "pool", "id": t.pool}}}))
    .await
    .json()
    .await
    .unwrap();
    let via_http: Value = http
        .post(format!("http://{addr}/api/agent/describe"))
        .bearer_auth(&token)
        .json(&json!({"kind": "pool", "id": t.pool}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let mut a = via_mcp["result"]["structuredContent"].clone();
    let mut b = via_http;
    // Attention and claims are stable; only last_seen could tick between calls.
    a["pool"]["last_seen"] = Value::Null;
    b["pool"]["last_seen"] = Value::Null;
    assert_eq!(a, b);
    // A revoked or unknown key is refused before any method runs.
    let r = http
        .post(format!("http://{addr}/mcp"))
        .bearer_auth("mba_unknown")
        .json(&json!({"jsonrpc": "2.0", "id": 6, "method": "tools/list"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    // A foreign browser origin is refused.
    let r = http
        .post(format!("http://{addr}/mcp"))
        .header("origin", "https://evil.example")
        .json(&json!({"jsonrpc": "2.0", "id": 7, "method": "tools/list"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
}

#[tokio::test]
async fn settings_change_without_a_restart_and_bad_values_are_refused() {
    let Some(t) = setup().await else { return };
    let r = t
        .svc
        .run(
            &Actor::Owner,
            "settings.set",
            &json!({"key": "agenda.lease_s", "value": 5}),
        )
        .await;
    assert!(matches!(r, Err(ServiceError::BadRequest(_))));
    t.svc
        .run(
            &Actor::Owner,
            "settings.set",
            &json!({"key": "mandate.sim_hours", "value": 2.0}),
        )
        .await
        .unwrap();
    let s = t.svc.agent_status(&Actor::Owner).await.unwrap();
    assert_eq!(s["mandate"]["sim_hours"], 2.0);
    t.svc
        .run(
            &Actor::Owner,
            "settings.set",
            &json!({"key": "mandate.sim_hours", "value": 6.0}),
        )
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_proposals_cannot_overfill_the_mandate() {
    let _turn = MANDATE.lock().await;
    let Some(t0) = setup().await else { return };
    clear_test_policies(&t0.svc).await;
    let (_, a) = key(&t0, "propose").await;
    // The race is a matter of timing, so it gets several tries.
    for round in 0..8 {
        let (t1, t2) = (setup().await.unwrap(), setup().await.unwrap());
        let pg = &t1.svc.store.pg;
        // Room for exactly one more generated policy.
        let active = m::active_generated(pg, mb_types::now_us())
            .await
            .unwrap()
            .len();
        t1.svc
            .run(
                &Actor::Owner,
                "settings.set",
                &json!({"key": "mandate.max_generated", "value": active + 1}),
            )
            .await
            .unwrap();
        let go = |pool: &str| {
            let (svc, a) = (t1.svc.clone(), a.clone());
            let args = json!({"template": "momentum", "pool": pool, "expiry_h": 0.5});
            tokio::spawn(async move { svc.run(&a, "policy.propose", &args).await })
        };
        let (hx, hy) = (go(&t1.pool), go(&t2.pool));
        let (x, y) = (hx.await.unwrap().unwrap(), hy.await.unwrap().unwrap());
        let accepted = [&x, &y].iter().filter(|r| r["accepted"] == true).count();
        assert_eq!(
            accepted, 1,
            "round {round}: both loaded past the limit:\n{x}\n{y}"
        );
        let refused = if x["accepted"] == true { &y } else { &x };
        assert!(
            refused["checks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["check"] == "generated" && c["pass"] == false),
            "{refused}"
        );
    }
    clear_test_policies(&t0.svc).await;
    t0.svc
        .run(
            &Actor::Owner,
            "settings.set",
            &json!({"key": "mandate.max_generated", "value": 5}),
        )
        .await
        .unwrap();
}

/// A policy write holds the policy lock, so it must never wait on the
/// engine; and no change may be dropped, so the engine's queue, read in
/// order, always ends at the stored intent.
#[tokio::test]
async fn policy_changes_never_wait_on_the_engine_and_none_are_dropped() {
    use mb_contracts::ToEngine;
    use mb_contracts::exec::PolicyCmd;
    use std::time::Duration;
    let Some(mut t) = setup().await else { return };
    // A queue nobody reads, as when the engine is away.
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    t.svc.engine_ctl = Some(tx);
    let mut p: Value =
        serde_json::from_str(include_str!("../../engine/tests/data/proposed_policy.json")).unwrap();
    let name = format!("owner-queue-{}", rand_suffix());
    p["name"] = json!(name);
    let quick = Duration::from_millis(500);
    let owner = mb_service::Caller::Owner;
    let r = tokio::time::timeout(quick, t.svc.policy_load(owner, p))
        .await
        .expect("the load waited for the engine")
        .unwrap();
    assert_eq!(r["sent_to_engine"], false);
    let suspend = || PolicyCmd::Suspend {
        reason: "queue test".into(),
    };
    // Far more changes than the old bounded queue held.
    let mut want = "active";
    for i in 0..300 {
        let (cmd, state) = if i % 2 == 0 {
            (suspend(), "suspended")
        } else {
            (PolicyCmd::Resume, "active")
        };
        tokio::time::timeout(quick, t.svc.policy_cmd(owner, &name, cmd))
            .await
            .expect("a command waited for the engine")
            .unwrap();
        want = state;
    }
    let stored = |v: &Value| {
        v["policies"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .map(|p| p["owner_state"].as_str().unwrap().to_string())
    };
    assert_eq!(
        stored(&t.svc.policies().await.unwrap()).as_deref(),
        Some(want)
    );
    // Everything is queued, in order: the load, then all 300 commands, the
    // last of them matching the stored intent.
    let mut got = vec![];
    while let Ok(m) = rx.try_recv() {
        got.push(m);
    }
    assert_eq!(got.len(), 301);
    assert!(matches!(&got[0], ToEngine::Policy { policy, .. } if policy.name == name));
    for (i, m) in got[1..].iter().enumerate() {
        let ToEngine::PolicyCmd { name: n, cmd } = m else {
            panic!("message {i} is not a command")
        };
        assert_eq!(n, &name);
        assert_eq!(
            matches!(cmd, PolicyCmd::Suspend { .. }),
            i % 2 == 0,
            "order at {i}"
        );
    }
    // A connected engine hears at once.
    t.svc.status.write().unwrap().engine.connected = true;
    let r = t
        .svc
        .policy_cmd(owner, &name, PolicyCmd::Remove)
        .await
        .unwrap();
    assert_eq!(r["sent_to_engine"], true);
    assert!(matches!(
        rx.try_recv(),
        Ok(ToEngine::PolicyCmd {
            cmd: PolicyCmd::Remove,
            ..
        })
    ));
}

#[tokio::test]
async fn the_accounting_currency_reaches_the_engine_when_set() {
    use mb_contracts::ToEngine;
    use mb_contracts::exec::Currency;
    let Some(mut t) = setup().await else { return };
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    t.svc.engine_ctl = Some(tx);
    let set = |v: &str| json!({"key": "accounting.currency", "value": v});
    // Only "sol" or "usdc".
    assert!(matches!(
        t.svc.run(&Actor::Owner, "settings.set", &set("eur")).await,
        Err(ServiceError::BadRequest(_))
    ));
    t.svc
        .run(&Actor::Owner, "settings.set", &set("usdc"))
        .await
        .unwrap();
    assert_eq!(rx.try_recv().unwrap(), ToEngine::Currency(Currency::Usdc));
    // Agents can't change it.
    let (_, a) = key(&t, "propose").await;
    assert!(matches!(
        t.svc.run(&a, "settings.set", &set("sol")).await,
        Err(ServiceError::Scope(_))
    ));
    t.svc
        .run(&Actor::Owner, "settings.set", &set("sol"))
        .await
        .unwrap();
    assert_eq!(rx.try_recv().unwrap(), ToEngine::Currency(Currency::Sol));
}
