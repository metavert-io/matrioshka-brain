//! The brain's memory against a real database: claims as of a time (no
//! look-ahead, supersession), the evidence constraint, the agenda's expiry
//! and leases, memo usage counters, screen requests. Runs only when
//! `MB_TEST_DATABASE_URL` points at a disposable database.

use chrono::{Duration, Utc};
use mb_store::Store;
use mb_store::mind as m;
use serde_json::json;

async fn store() -> Option<(Store, tempfile::TempDir)> {
    let url = std::env::var("MB_TEST_DATABASE_URL").ok()?;
    let dir = tempfile::tempdir().unwrap();
    let s = Store::connect(&url, dir.path()).await.unwrap();
    s.migrate().await.unwrap();
    Some((s, dir))
}

fn uniq(p: &str) -> String {
    let n: u64 = rand::random();
    format!("{p}{n:x}")
}

fn claim(subject: &str, key: &str, value: serde_json::Value, author: &str) -> m::NewClaim {
    m::NewClaim {
        subject: subject.into(),
        key: key.into(),
        kind: "computed".into(),
        value,
        valid_from: Utc::now(),
        valid_to: None,
        confidence: 1.0,
        evidence: json!([{"screen": 1}]),
        author: author.into(),
        session: None,
        model: None,
        source: "test".into(),
    }
}

#[tokio::test]
async fn claims_as_of_never_see_the_future_and_follow_supersession() {
    let Some((s, _d)) = store().await else { return };
    let subj = uniq("pool:");
    let t0 = Utc::now();
    let first = m::insert_claim(&s.pg, &claim(&subj, "verdict", json!("pass"), "brain"))
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    let t1 = Utc::now();
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    let second = m::insert_claim(&s.pg, &claim(&subj, "verdict", json!("fail"), "brain"))
        .await
        .unwrap();
    // Another author's claim stands beside the brain's, superseding nothing.
    let other = m::insert_claim(&s.pg, &claim(&subj, "verdict", json!("unsure"), "agent:x"))
        .await
        .unwrap();
    let ids = |v: Vec<m::Claim>| v.into_iter().map(|c| c.id).collect::<Vec<_>>();
    // Before anything was written: nothing.
    assert!(
        m::claims_as_of(&s.pg, &subj, None, t0 - Duration::seconds(1))
            .await
            .unwrap()
            .is_empty()
    );
    // Between the two: only the first (the second didn't exist yet).
    assert_eq!(
        ids(m::claims_as_of(&s.pg, &subj, None, t1).await.unwrap()),
        vec![first]
    );
    // Now: the second replaced the first; the agent's stands beside it.
    let mut now = ids(m::claims_as_of(&s.pg, &subj, Some("verdict"), Utc::now())
        .await
        .unwrap());
    now.sort();
    assert_eq!(now, vec![second, other]);
    assert_eq!(
        m::claim(&s.pg, first).await.unwrap().unwrap().superseded_by,
        Some(second)
    );
    assert_eq!(
        m::claim(&s.pg, other).await.unwrap().unwrap().superseded_by,
        None
    );
    // History keeps everything, newest first, and filters by author.
    let h = m::claims_history(&s.pg, Some(&subj), Some("brain"), 10)
        .await
        .unwrap();
    assert_eq!(ids(h), vec![second, first]);
}

#[tokio::test]
async fn a_claim_without_evidence_is_refused_by_the_database() {
    let Some((s, _d)) = store().await else { return };
    let mut c = claim(&uniq("pool:"), "k", json!(1), "brain");
    c.evidence = json!([]);
    assert!(m::insert_claim(&s.pg, &c).await.is_err());
    c.evidence = json!({"not": "an array"});
    assert!(m::insert_claim(&s.pg, &c).await.is_err());
}

#[tokio::test]
async fn agenda_items_expire_and_leases_lapse() {
    let Some((s, _d)) = store().await else { return };
    let subj = uniq("pool:");
    let id = m::agenda_put(&s.pg, &subj, "candidate", "r", 1.0, &json!([]), 3600)
        .await
        .unwrap();
    // A lease that has run out lets another agent in.
    assert!(
        m::agenda_claim(&s.pg, id, "agent:a", 1)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        m::agenda_claim(&s.pg, id, "agent:b", 60)
            .await
            .unwrap()
            .is_none()
    );
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let b = m::agenda_claim(&s.pg, id, "agent:b", 60)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(b.claimed_by.as_deref(), Some("agent:b"));
    // An item past its expiry is expired by the job, and a new one can open.
    let gone = m::agenda_put(&s.pg, &subj, "stale_memo", "r", 1.0, &json!([]), 0)
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    assert!(m::agenda_expire(&s.pg).await.unwrap() >= 1);
    assert_eq!(
        m::agenda_get(&s.pg, gone).await.unwrap().unwrap().state,
        "expired"
    );
    let fresh = m::agenda_put(&s.pg, &subj, "stale_memo", "r", 1.0, &json!([]), 60)
        .await
        .unwrap();
    assert_ne!(fresh, gone);
    // Open items list best first.
    let hi = m::agenda_put(&s.pg, &uniq("pool:"), "candidate", "r", 1e9, &json!([]), 60)
        .await
        .unwrap();
    assert_eq!(
        m::agenda_list(&s.pg, Some("open"), 1).await.unwrap()[0].id,
        hi
    );
}

#[tokio::test]
async fn memo_usage_counts_reads_and_policies_fed() {
    let Some((s, _d)) = store().await else { return };
    let since = Utc::now() - Duration::seconds(1);
    let id = m::insert_memo(
        &s.pg,
        &m::NewMemo {
            subject: uniq("pool:"),
            title: "t".into(),
            body: json!({}),
            grounded: true,
            failures: json!([]),
            numbers: 0,
            author: "agent:x".into(),
            session: None,
            model: None,
            agenda_id: None,
            supersedes: None,
        },
    )
    .await
    .unwrap();
    let (n0, r0, f0) = m::memo_usage(&s.pg, since).await.unwrap();
    m::memo(&s.pg, id, true).await.unwrap();
    m::memo_fed_policy(&s.pg, id, "momentum-x").await.unwrap();
    let (n1, r1, f1) = m::memo_usage(&s.pg, since).await.unwrap();
    assert_eq!(n1, n0);
    assert_eq!(r1, r0 + 1);
    assert_eq!(f1, f0 + 1);
    assert_eq!(m::memo(&s.pg, id, false).await.unwrap().unwrap().reads, 1);
}

#[tokio::test]
async fn a_screen_request_requeues_a_known_pool_only() {
    let Some((s, _d)) = store().await else { return };
    let pool = uniq("Pool");
    assert!(!m::request_screen(&s.pg, &pool, "agent:x").await.unwrap());
    mb_store::universe::upsert_pools(
        &s.pg,
        &[mb_store::universe::PoolUpsert {
            address: pool.clone(),
            dex: Some("pumpswap".into()),
            name: None,
            base_mint: uniq("Mint"),
            quote_mint: "So11111111111111111111111111111111111111112".into(),
            created_at: None,
            reserve_usd: None,
            volume_h24_usd: None,
            tx_h1: None,
        }],
    )
    .await
    .unwrap();
    assert!(m::request_screen(&s.pg, &pool, "agent:x").await.unwrap());
    m::mark_screened(&s.pg, &pool).await.unwrap();
    assert!(m::request_screen(&s.pg, &pool, "agent:y").await.unwrap());
    let c = m::candidates(&s.pg, 500).await.unwrap();
    let c = c.iter().find(|c| c.pool == pool).unwrap();
    assert!(c.screened_at.is_none(), "requeued");
    assert_eq!(c.found_by, vec!["agent:x", "agent:y"]);
}

/// A stored policy (name, random hash) the owner wants in `state`, with
/// `body` (expiry, instruments). Returns its hash.
async fn policy(pg: &sqlx::PgPool, name: &str, state: &str, body: serde_json::Value) -> Vec<u8> {
    let hash: [u8; 32] = rand::random();
    sqlx::query("INSERT INTO policies (name, version, hash, body) VALUES ($1, 1 + (SELECT count(*) FROM policies WHERE name = $1)::int, $2, $3)")
        .bind(name)
        .bind(&hash[..])
        .bind(&body)
        .execute(pg)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO policy_intent (name, hash, state) VALUES ($1, $2, $3)
         ON CONFLICT (name) DO UPDATE SET hash = $2, state = $3",
    )
    .bind(name)
    .bind(&hash[..])
    .bind(state)
    .execute(pg)
    .await
    .unwrap();
    hash.to_vec()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

async fn accepted_proposal(pg: &sqlx::PgPool, name: &str, hash: &[u8]) {
    sqlx::query(
        "INSERT INTO proposals (policy_name, policy_hash, body, author, checks, accepted)
         VALUES ($1, $2, '{}', 'agent:test', '[]', true)",
    )
    .bind(name)
    .bind(hex(hash))
    .execute(pg)
    .await
    .unwrap();
}

#[tokio::test]
async fn attention_follows_live_policies_and_open_positions_only() {
    let Some((s, _d)) = store().await else { return };
    let pg = &s.pg;
    let now = mb_types::now_us();
    let id = || 1_500_000_000 + (rand::random::<u32>() % 500_000_000) as i32;
    let (live, expired, holding) = (id(), id(), id());
    let body =
        |ids: i32, expires: i64| json!({"expires_at": expires, "instruments": {"ids": [ids]}});
    policy(
        pg,
        &uniq("live-"),
        "active",
        body(live, now + 3_600_000_000),
    )
    .await;
    policy(pg, &uniq("expired-"), "active", body(expired, now - 1)).await;
    let holder = uniq("holder-");
    policy(pg, &holder, "active", body(holding, now - 1)).await;
    // The expired holder still has an open position: an entry filled, no outcome.
    let (seq, intent, position) = (
        8_000_000_000_000_000 + (rand::random::<u32>() as i64),
        rand::random::<u32>() as i64 + 1_000_000_000,
        rand::random::<u32>() as i64 + 1_000_000_000,
    );
    for (k, kind, record) in [
        (
            seq,
            "intent",
            json!({"id": intent, "side": "buy", "position": position, "instrument": holding, "policy": holder}),
        ),
        (seq + 1, "fill", json!({"intent": intent, "ok": true})),
    ] {
        sqlx::query("INSERT INTO journal (seq, kind, at, policy, instrument, record) VALUES ($1, $2, now(), $3, $4, $5)")
            .bind(k)
            .bind(kind)
            .bind(&holder)
            .bind(holding)
            .bind(record)
            .execute(pg)
            .await
            .unwrap();
    }
    let got = m::active_policy_instruments(pg, now).await.unwrap();
    assert!(got.contains(&live), "a live policy's pool");
    assert!(
        !got.contains(&expired),
        "an expired policy keeps its pool hot"
    );
    assert!(
        got.contains(&holding),
        "a pool with an open position lost attention"
    );
}

#[tokio::test]
async fn provenance_is_read_from_the_running_version() {
    let Some((s, _d)) = store().await else { return };
    let pg = &s.pg;
    let now = mb_types::now_us();
    let name = uniq("momentum-");
    assert_eq!(m::current_from_proposal(pg, &name).await.unwrap(), None);
    let body = json!({"expires_at": now + 3_600_000_000, "instruments": {"ids": [1]}});
    let agents = policy(pg, &name, "active", body.clone()).await;
    accepted_proposal(pg, &name, &agents).await;
    assert_eq!(
        m::current_from_proposal(pg, &name).await.unwrap(),
        Some(true)
    );
    assert!(m::active_generated(pg, now).await.unwrap().contains(&name));
    // The owner loads their own version under the same name: it is no longer
    // an agent's, though an accepted proposal for the name exists.
    policy(pg, &name, "active", body).await;
    assert_eq!(
        m::current_from_proposal(pg, &name).await.unwrap(),
        Some(false)
    );
    assert!(!m::active_generated(pg, now).await.unwrap().contains(&name));
}

#[tokio::test]
async fn each_outcome_is_credited_to_the_version_that_opened_it() {
    let Some((s, _d)) = store().await else { return };
    let pg = &s.pg;
    let name = uniq("momentum-");
    let body =
        json!({"expires_at": mb_types::now_us() + 3_600_000_000, "instruments": {"ids": [1]}});
    let base = 8_100_000_000_000_000 + (rand::random::<u32>() as i64) * 10;
    let mut seq = base;
    for (author, pnl) in [
        ("agent:first", 50_000_000i64),
        ("agent:second", -20_000_000),
    ] {
        let hash = policy(pg, &name, "active", body.clone()).await;
        sqlx::query(
            "INSERT INTO proposals (policy_name, policy_hash, body, author, checks, accepted)
             VALUES ($1, $2, '{}', $3, '[]', true)",
        )
        .bind(&name)
        .bind(hex(&hash))
        .bind(author)
        .execute(pg)
        .await
        .unwrap();
        let position = seq; // unique enough for this test
        for (kind, record) in [
            (
                "intent",
                json!({"id": seq, "side": "buy", "position": position, "policy": name, "policy_hash": hex(&hash)}),
            ),
            (
                "outcome",
                json!({"position": position, "policy": name, "pnl_quote": pnl, "exit_reason": "test"}),
            ),
        ] {
            sqlx::query("INSERT INTO journal (seq, kind, at, policy, record) VALUES ($1, $2, now(), $3, $4)")
                .bind(seq)
                .bind(kind)
                .bind(&name)
                .bind(record)
                .execute(pg)
                .await
                .unwrap();
            seq += 1;
        }
    }
    let now = Utc::now();
    let day = m::day_inputs(pg, now - Duration::hours(1), now + Duration::hours(1))
        .await
        .unwrap();
    let mine: Vec<(i64, Option<String>)> = day
        .outcomes
        .iter()
        .filter(|o| o.0 == name)
        .map(|o| (o.1, o.3.clone()))
        .collect();
    assert_eq!(
        mine,
        vec![
            (50_000_000, Some("agent:first".into())),
            (-20_000_000, Some("agent:second".into()))
        ],
        "the second version took credit for the first one's trade"
    );
}

#[tokio::test]
async fn a_settled_agenda_event_stays_closed_and_a_new_one_opens() {
    let Some((s, _d)) = store().await else { return };
    let pg = &s.pg;
    let subj = uniq("pool:");
    let first = json!([{"screen": 1}]);
    let id = m::agenda_refresh(pg, &subj, "screen_changed", "r", 1.0, &first, 3600)
        .await
        .unwrap()
        .expect("opened");
    // Refreshing the open item keeps one item.
    assert_eq!(
        m::agenda_refresh(pg, &subj, "screen_changed", "r2", 1.0, &first, 3600)
            .await
            .unwrap(),
        Some(id)
    );
    m::agenda_close(pg, id, "agent:x", "dismissed", &json!({"why": "seen it"}))
        .await
        .unwrap()
        .expect("closed");
    assert_eq!(
        m::agenda_refresh(pg, &subj, "screen_changed", "r", 1.0, &first, 3600)
            .await
            .unwrap(),
        None,
        "a dismissed event came back"
    );
    // A later flip of the same pool is new work.
    let next = m::agenda_refresh(
        pg,
        &subj,
        "screen_changed",
        "r",
        1.0,
        &json!([{"screen": 2}]),
        3600,
    )
    .await
    .unwrap();
    assert!(next.is_some_and(|n| n != id));
}

#[tokio::test]
async fn closing_and_refreshing_at_once_never_leave_a_duplicate() {
    let Some((s, _d)) = store().await else { return };
    let pg = &s.pg;
    for _ in 0..20 {
        let subj = uniq("pool:");
        let ev = json!([{"screen": 7}]);
        let id = m::agenda_refresh(pg, &subj, "screen_changed", "r", 1.0, &ev, 3600)
            .await
            .unwrap()
            .unwrap();
        let outcome = json!({});
        let (a, b) = tokio::join!(
            m::agenda_close(pg, id, "agent:x", "done", &outcome),
            m::agenda_refresh(pg, &subj, "screen_changed", "r", 1.0, &ev, 3600),
        );
        a.unwrap();
        b.unwrap();
        let open: i64 =
            sqlx::query_scalar("SELECT count(*) FROM agenda WHERE subject = $1 AND state = 'open'")
                .bind(&subj)
                .fetch_one(pg)
                .await
                .unwrap();
        assert_eq!(open, 0, "the closed event was reopened");
    }
}
