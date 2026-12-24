//! Proof of foresight over the API and the agent verbs, against a real
//! database: every kind of record proves (`Proof::check`), the proof's
//! four states, a database row changed after anchoring reads
//! `current_matches: false`, `GET /api/anchors`, and `find anchors` /
//! `describe proof` through MCP. Batches are written here directly through
//! `mb_store::anchors` (the brain's job has its own tests). Runs only when
//! `MB_TEST_DATABASE_URL` points at a disposable database.

use std::sync::{Arc, RwLock};

use chrono::Utc;
use mb_anchor::{Kind, Proof, RecordRef};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::agent::Actor;
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::anchors::{self as sa, Current, NewLeaf};
use mb_store::exec::JournalRow;
use serde_json::{Value, json};

struct T {
    svc: Service,
    _dir: tempfile::TempDir,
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
        store,
        cg,
        "owner-token-for-anchor-tests-0123456789",
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    Some(T { svc, _dir: dir })
}

/// The tests run at once: one at a time picks journal seqs above the
/// highest stored and inserts them.
static SEQS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn rand_bytes() -> [u8; 32] {
    rand::random()
}

/// A record of every kind: three journal rows (with their bytes), a policy
/// version with an intent after it, a model, a memo, a proposal.
async fn records(store: &Store) -> (Vec<RecordRef>, String) {
    let _seqs = SEQS.lock().await;
    let pg = &store.pg;
    let seq = mb_store::exec::journal_last_seq(pg).await.unwrap() + 1;
    let ph = rand_bytes();
    let hex = mb_anchor::hex(&ph);
    let name = format!("anchor-api-{}", &hex[..8]);
    mb_store::exec::put_policy(pg, &name, 1, &ph, &json!({"name": name, "version": 1}))
        .await
        .unwrap();
    let rows: Vec<JournalRow> = (0..3)
        .map(|k| JournalRow {
            seq: seq + k,
            kind: if k == 2 { "intent" } else { "kill" },
            at: Utc::now(),
            policy: (k == 2).then(|| name.clone()),
            instrument: None,
            record: json!({"policy_hash": hex, "k": k}),
            raw: Some(format!("payload-{seq}-{k}").into_bytes()),
        })
        .collect();
    mb_store::exec::insert_journal(pg, &rows).await.unwrap();
    let mut out: Vec<RecordRef> = rows
        .iter()
        .map(|r| RecordRef::new(Kind::Journal, r.seq.to_string()))
        .collect();
    out.push(RecordRef::new(Kind::Policy, hex.clone()));
    let mh = mb_anchor::hex(&rand_bytes());
    sqlx::query(
        "INSERT INTO models (hash, name, format, stage, manifest, registry_hash, author)
         VALUES ($1, 'anchor-api', 'rules', 'candidate', '{}', 'reg', 'owner')",
    )
    .bind(&mh)
    .execute(pg)
    .await
    .unwrap();
    out.push(RecordRef::new(Kind::Model, mh));
    let memo: i64 = sqlx::query_scalar(
        "INSERT INTO memos (subject, title, body, grounded, author, session)
         VALUES ('market', 'anchored memo', '{\"sections\": [{\"heading\": \"h\", \"statements\": [{\"text\": \"up 2.50%\"}]}]}', true, 'agent:x', 's1')
         RETURNING id",
    )
    .fetch_one(pg)
    .await
    .unwrap();
    out.push(RecordRef::new(Kind::Memo, memo.to_string()));
    let prop: i64 = sqlx::query_scalar(
        "INSERT INTO proposals (policy_name, policy_hash, body, author, checks, sim, accepted, memo_id)
         VALUES ($1, $2, '{\"limits\": {\"max\": 0.5}}', 'agent:x', '[{\"pass\": true}]', '{\"pnl\": -0.01}', true, $3)
         RETURNING id",
    )
    .bind(&name)
    .bind(&hex)
    .bind(memo)
    .fetch_one(pg)
    .await
    .unwrap();
    out.push(RecordRef::new(Kind::Proposal, prop.to_string()));
    (out, name)
}

/// Commits exactly `recs` in one batch, as the job would.
async fn batch(store: &Store, recs: &[RecordRef]) -> sa::Batch {
    let mut leaves = vec![];
    for r in recs {
        let Current::Bytes(content) = sa::current_content(&store.pg, r).await.unwrap() else {
            panic!("{r} has no bytes");
        };
        leaves.push(NewLeaf {
            kind: r.kind,
            reference: r.reference.clone(),
            content,
        });
    }
    sa::create_batch(&store.pg, &leaves, "devnet", Some("AnchorKeyTest"))
        .await
        .unwrap()
}

async fn land(store: &Store, b: &sa::Batch, sig: &str) {
    sa::mark_sent(&store.pg, b.id, sig, 99, "AnchorKeyTest")
        .await
        .unwrap();
    let t = chrono::DateTime::from_timestamp(1_796_806_800, 0);
    assert!(sa::mark_landed(&store.pg, b.id, sig, 777, t).await.unwrap());
}

async fn get(base: &str, path: &str) -> (u16, Value) {
    let r = reqwest::get(format!("{base}{path}")).await.unwrap();
    let code = r.status().as_u16();
    (code, r.json().await.unwrap_or(Value::Null))
}

async fn serve(t: &T) -> String {
    let app = mb_service::http::router(t.svc.clone(), None);
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    base
}

fn proof(v: &Value) -> Proof {
    serde_json::from_value(v["proof"].clone()).unwrap()
}

#[tokio::test]
async fn every_kind_of_record_proves_through_the_api() {
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let store = &t.svc.store;
    let (recs, _) = records(store).await;
    let b = batch(store, &recs).await;
    land(store, &b, "5LandedSig").await;
    let base = serve(&t).await;
    for (i, r) in recs.iter().enumerate() {
        let (code, v) = get(&base, &format!("/proofs/{r}")).await;
        assert_eq!(code, 200, "{r}: {v}");
        assert_eq!(v["format"], "mb-proof-view/1");
        assert_eq!(v["record"], r.to_string());
        assert_eq!(v["state"], "landed", "{r}: {v}");
        assert_eq!(v["current_matches"], true, "{r}");
        assert_eq!(
            v["explorer"],
            "https://explorer.solana.com/tx/5LandedSig?cluster=devnet"
        );
        let p = proof(&v);
        assert_eq!(p.check(), Ok(()), "{r}");
        assert_eq!(
            (p.batch, p.index, p.count),
            (b.id, i as u64, recs.len() as u64)
        );
        assert_eq!(p.network, "devnet");
        assert_eq!(p.anchor_key.as_deref(), Some("AnchorKeyTest"));
        let l = p.landing.clone().unwrap();
        assert_eq!(
            (l.signature.as_str(), l.slot, l.block_time),
            ("5LandedSig", 777, Some(1_796_806_800))
        );
        let tx = mb_anchor::ChainTx {
            memos: vec![b.memo.clone()],
            succeeded: true,
            signers: vec!["AnchorKeyTest".into()],
            slot: Some(777),
            block_time: Some(1_796_806_800),
        };
        assert_eq!(p.check_chain(&tx), Ok(()));
    }
    // A bare seq names a journal record.
    let (_, v) = get(&base, &format!("/proofs/{}", recs[0].reference)).await;
    assert_eq!(v["record"], recs[0].to_string());
    // The anchors list.
    let (code, v) = get(&base, "/anchors?limit=5").await;
    assert_eq!(code, 200);
    assert_eq!(v["format"], "mb-anchors/1");
    let mine = v["batches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == json!(b.id))
        .cloned()
        .expect("our batch among the latest");
    assert_eq!(mine["state"], "landed");
    assert_eq!(mine["count"], recs.len());
    assert_eq!(mine["signature"], "5LandedSig");
    assert_eq!(mine["slot"], 777);
    assert_eq!(mine["root"], b.root);
    assert_eq!(mine["ranges"]["journal"][0], recs[0].reference);
    assert_eq!(mine["ranges"]["proposal"][1], recs[6].reference);
    assert!(mine["explorer"].as_str().unwrap().contains("5LandedSig"));
    assert!(v["state"]["state"].is_string());
    assert_eq!(v["anchor_key_pinned"], false);
    let unpinned = v["anchor_key"].clone();
    assert!(unpinned.is_string(), "{v}");
    // A pinned key (MB_ANCHOR_PUBKEY_PINNED) is the one published, said so.
    let pin = "AnchorPin1111111111111111111111111111111111".to_string();
    assert_eq!(pin.parse::<mb_types::Pubkey>().unwrap().to_string(), pin);
    t.svc.status.write().unwrap().anchor.pinned_key = Some(pin.clone());
    let (_, v) = get(&base, "/anchors?limit=1").await;
    assert_eq!(
        (v["anchor_key"].as_str(), v["anchor_key_pinned"].as_bool()),
        (Some(pin.as_str()), Some(true))
    );
    assert_eq!(v["state"]["pinned_key"], pin);
    // Review F9: a pin that isn't a Solana address (a typo) is never
    // published as the key proofs are signed with; the key in use (or the
    // last batch's) is, unpinned. The status still shows what was set.
    for bad in [
        "PinnedKey111",
        "0OIl-not-base58",
        "1AnchorPin1111111111111111111111111111111111",
    ] {
        t.svc.status.write().unwrap().anchor.pinned_key = Some(bad.into());
        let (_, v) = get(&base, "/anchors?limit=1").await;
        assert_eq!(v["anchor_key_pinned"], false, "{bad}");
        assert_ne!(v["anchor_key"], bad, "{bad}");
        assert_eq!(v["anchor_key"], unpinned, "{bad}");
        assert_eq!(v["state"]["pinned_key"], bad);
    }
    t.svc.status.write().unwrap().anchor.pinned_key = None;
}

#[tokio::test]
async fn proofs_say_pending_not_batched_and_not_found() {
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let store = &t.svc.store;
    let (recs, _) = records(store).await;
    let base = serve(&t).await;
    // Not in a batch yet.
    let (code, v) = get(&base, &format!("/proofs/{}", recs[5])).await;
    assert_eq!(code, 200);
    assert_eq!(v["state"], "not_batched", "{v}");
    assert_eq!(
        (v["proof"].clone(), v["current_matches"].clone()),
        (Value::Null, Value::Null)
    );
    // Anchoring is off (the default status): it says so.
    assert!(
        v["detail"]
            .as_str()
            .unwrap()
            .contains("anchoring is off here"),
        "{v}"
    );
    t.svc.status.write().unwrap().anchor.state = "waiting".into();
    let (_, v) = get(&base, &format!("/proofs/{}", recs[5])).await;
    assert!(v["detail"].as_str().unwrap().contains("next anchoring run"));
    // In a batch that hasn't landed: a proof without its landing.
    let b = batch(store, &recs[5..6]).await;
    sa::mark_sent(&store.pg, b.id, "5InFlight", 99, "AnchorKeyTest")
        .await
        .unwrap();
    let (_, v) = get(&base, &format!("/proofs/{}", recs[5])).await;
    assert_eq!(v["state"], "pending", "{v}");
    assert_eq!(v["explorer"], Value::Null);
    let p = proof(&v);
    assert_eq!(p.check(), Ok(()));
    assert!(p.landing.is_none());
    assert_eq!(
        p.check_chain(&mb_anchor::ChainTx::default())
            .unwrap_err()
            .code(),
        "not_landed"
    );
    // Land it, so the shared database has no batch stuck in flight for the
    // brain's anchoring tests.
    assert!(
        sa::mark_landed(&store.pg, b.id, "5InFlight", 1, None)
            .await
            .unwrap()
    );
    // A journal row copied before Phase 8 (no bytes): never anchored.
    let seqs = SEQS.lock().await;
    let seq = mb_store::exec::journal_last_seq(&store.pg).await.unwrap() + 1;
    mb_store::exec::insert_journal(
        &store.pg,
        &[JournalRow {
            seq,
            kind: "kill",
            at: Utc::now(),
            policy: None,
            instrument: None,
            record: json!({}),
            raw: None,
        }],
    )
    .await
    .unwrap();
    drop(seqs);
    let (_, v) = get(&base, &format!("/proofs/journal:{seq}")).await;
    assert_eq!(v["state"], "not_batched");
    assert!(
        v["detail"].as_str().unwrap().contains("never anchored"),
        "{v}"
    );
    // No such records.
    for r in [
        format!("journal:{}", seq + 1_000_000),
        format!("policy:{}", "0".repeat(64)),
        format!("model:{}", "0".repeat(64)),
        "memo:999999999999".to_string(),
        "proposal:999999999999".to_string(),
    ] {
        let (code, v) = get(&base, &format!("/proofs/{r}")).await;
        assert_eq!(code, 200);
        assert_eq!(v["state"], "not_found", "{r}: {v}");
        assert_eq!(v["proof"], Value::Null);
    }
    // A name that isn't a record.
    let (code, v) = get(&base, "/proofs/policy:nothex").await;
    assert_eq!(code, 400);
    assert!(v["error"].as_str().unwrap().contains("64-character"), "{v}");
}

#[tokio::test]
async fn numbers_past_the_databases_range_are_not_found() {
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let base = serve(&t).await;
    let big = u64::MAX.to_string();
    let past = (i64::MAX as u64 + 1).to_string();
    for r in [
        big.clone(),
        format!("journal:{past}"),
        format!("memo:{big}"),
        format!("proposal:{past}"),
    ] {
        let (code, v) = get(&base, &format!("/proofs/{r}")).await;
        assert_eq!(code, 200, "{r}: {v}");
        assert_eq!(v["state"], "not_found", "{r}: {v}");
        assert_eq!(v["proof"], Value::Null);
        let d = t.svc.describe_proof(&r).await.unwrap();
        assert_eq!(d["state"], "not_found", "{r}");
        assert_eq!(d["about"], Value::Null, "{r}");
    }
    // Past u64 it isn't a record name at all.
    let (code, _) = get(&base, "/proofs/memo:18446744073709551616").await;
    assert_eq!(code, 400);
}

#[tokio::test]
async fn a_record_in_a_given_up_batch_is_failed() {
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let store = &t.svc.store;
    let (recs, _) = records(store).await;
    let b = batch(store, &recs[5..6]).await;
    sa::mark_sent(&store.pg, b.id, "5GivenUp", 99, "AnchorKeyTest")
        .await
        .unwrap();
    // The owner gives the batch up.
    sqlx::query("UPDATE anchor_batches SET state = 'failed' WHERE id = $1")
        .bind(b.id)
        .execute(&store.pg)
        .await
        .unwrap();
    let base = serve(&t).await;
    let (_, v) = get(&base, &format!("/proofs/{}", recs[5])).await;
    assert_eq!(v["state"], "failed", "{v}");
    assert_eq!(v["explorer"], Value::Null);
    assert!(v["detail"].as_str().unwrap().contains("given up"), "{v}");
    let p = proof(&v);
    assert_eq!(p.check(), Ok(()));
    assert!(p.landing.is_none());
    let d = t.svc.describe_proof(&recs[5].to_string()).await.unwrap();
    assert_eq!(d["state"], "failed");
    // Anchored again on another network and landed there: that proof wins.
    let Current::Bytes(content) = sa::current_content(&store.pg, &recs[5]).await.unwrap() else {
        panic!("bytes");
    };
    let other = sa::create_batch(
        &store.pg,
        &[NewLeaf {
            kind: recs[5].kind,
            reference: recs[5].reference.clone(),
            content,
        }],
        "localnet",
        Some("AnchorKeyTest"),
    )
    .await
    .unwrap();
    land(store, &other, "5OnLocalnet").await;
    let (_, v) = get(&base, &format!("/proofs/{}", recs[5])).await;
    assert_eq!(v["state"], "landed", "{v}");
    assert_eq!(proof(&v).network, "localnet");
    assert_eq!(proof(&v).batch, other.id);
}

#[tokio::test]
async fn a_row_changed_after_anchoring_no_longer_matches() {
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let store = &t.svc.store;
    let (recs, _) = records(store).await;
    let b = batch(store, &recs).await;
    land(store, &b, "5Tamper").await;
    // The memo's title, the proposal's verdict and a journal row's bytes
    // change in the database; the memo's read count (not committed) too.
    sqlx::query("UPDATE memos SET title = 'rewritten', reads = reads + 5 WHERE id = $1")
        .bind(recs[5].reference.parse::<i64>().unwrap())
        .execute(&store.pg)
        .await
        .unwrap();
    sqlx::query("UPDATE proposals SET accepted = false WHERE id = $1")
        .bind(recs[6].reference.parse::<i64>().unwrap())
        .execute(&store.pg)
        .await
        .unwrap();
    sqlx::query("UPDATE journal SET raw = 'other' WHERE seq = $1")
        .bind(recs[0].reference.parse::<i64>().unwrap())
        .execute(&store.pg)
        .await
        .unwrap();
    // A model's stage isn't committed: changing it changes nothing.
    sqlx::query("UPDATE models SET stage = 'trial' WHERE hash = $1")
        .bind(&recs[4].reference)
        .execute(&store.pg)
        .await
        .unwrap();
    for (r, matches) in [
        (&recs[0], false),
        (&recs[1], true),
        (&recs[4], true),
        (&recs[5], false),
        (&recs[6], false),
    ] {
        let v = t.svc.proof_view(&r.to_string()).await.unwrap();
        assert_eq!(v["current_matches"], matches, "{r}: {v}");
        // The proof itself still holds for what was committed.
        assert_eq!(proof(&v).check(), Ok(()), "{r}");
        if !matches {
            assert!(v["detail"].as_str().unwrap().contains("changed"), "{v}");
        }
    }
    // Leaves and batches can't be rewritten.
    assert!(
        sqlx::query("UPDATE anchor_leaves SET content = 'x' WHERE batch_id = $1")
            .bind(b.id)
            .execute(&store.pg)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE anchor_batches SET memo = 'x' WHERE id = $1")
            .bind(b.id)
            .execute(&store.pg)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("DELETE FROM anchor_batches WHERE id = $1")
            .bind(b.id)
            .execute(&store.pg)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn agents_find_anchors_and_describe_proofs() {
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let store = &t.svc.store;
    let (recs, name) = records(store).await;
    // The policy version is committed; its first intent comes after it.
    let b = batch(store, &recs[3..4]).await;
    land(store, &b, "5Policy").await;
    let msg = |tool: &str, args: Value| {
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
               "params": {"name": tool, "arguments": args}})
    };
    let r = mb_service::mcp::handle(
        &t.svc,
        &Actor::Public,
        &msg("find", json!({"kind": "anchors", "limit": 10})),
    )
    .await
    .unwrap();
    let out = &r["result"]["structuredContent"];
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert_eq!(out["kind"], "anchors");
    assert!(
        out["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["id"] == json!(b.id) && x["state"] == "landed")
    );
    let r = mb_service::mcp::handle(
        &t.svc,
        &Actor::Public,
        &msg(
            "describe",
            json!({"kind": "proof", "id": recs[3].to_string()}),
        ),
    )
    .await
    .unwrap();
    assert_eq!(r["result"]["isError"], false, "{r}");
    let v = &r["result"]["structuredContent"];
    assert_eq!(v["state"], "landed");
    assert_eq!(proof(v).check(), Ok(()));
    assert_eq!(v["about"]["name"], name);
    assert_eq!(v["about"]["version"], 1);
    assert_eq!(
        v["about"]["first_intent"]["seq"],
        recs[2].reference.parse::<i64>().unwrap()
    );
    assert!(v["how_to_check"].as_str().unwrap().contains("mb verify"));
    // A record that isn't one: a plain error, not a crash.
    let r = mb_service::mcp::handle(
        &t.svc,
        &Actor::Public,
        &msg("describe", json!({"kind": "proof", "id": "nonsense:1"})),
    )
    .await
    .unwrap();
    assert_eq!(r["result"]["isError"], true);
    // The tools say how.
    let tools = mb_service::mcp::handle(
        &t.svc,
        &Actor::Public,
        &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    )
    .await
    .unwrap();
    let text = tools.to_string();
    assert!(text.contains("anchors") && text.contains("proof (id = a record"));
}
