//! Integration tests against a real TimescaleDB. They run only when
//! `MB_TEST_DATABASE_URL` points at a disposable database (CI starts a
//! Timescale service container; locally: `createdb matrioshka_test`).

use chrono::Utc;
use mb_contracts::{Body, Event, EvidenceRef, Gap, Side, Source, Trade};
use mb_store::{NewEvidence, Store};
use mb_types::InstrumentId;

async fn store() -> Option<(Store, tempfile::TempDir)> {
    let url = std::env::var("MB_TEST_DATABASE_URL").ok()?;
    let dir = tempfile::tempdir().unwrap();
    let s = Store::connect(&url, dir.path()).await.unwrap();
    s.migrate().await.unwrap();
    Some((s, dir))
}

/// Acceptance test 3: event → evidence → the original bytes, which hash to
/// the recorded blake3; a tampered blob is refused.
#[tokio::test]
async fn evidence_round_trip_and_tamper_check() {
    let Some((s, dir)) = store().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let body = format!("{{\"data\":[],\"nonce\":\"{}\"}}", uuid::Uuid::new_v4());
    let ev = || NewEvidence {
        source: "coingecko_rest",
        endpoint: "/onchain/test",
        params: serde_json::json!({"page": 1}),
        status: 200,
        fetched_at: Utc::now(),
        latency_ms: Some(12),
        items: 1,
        bytes: body.as_bytes(),
    };
    let hash = s.evidence.put(ev()).await.unwrap();
    assert_eq!(hash, *blake3::hash(body.as_bytes()).as_bytes());
    // Same content stores once.
    assert_eq!(s.evidence.put(ev()).await.unwrap(), hash);
    let back = s.evidence.read(&hash).await.unwrap();
    assert_eq!(back, body.as_bytes());
    let meta = s.evidence.meta(&hash).await.unwrap().unwrap();
    assert_eq!(
        (meta.endpoint.as_str(), meta.bytes as usize),
        ("/onchain/test", body.len())
    );

    // An event that cites it resolves to the same bytes.
    let event = trade_event(1, hash);
    let cited = event.evidence.unwrap().hash;
    assert_eq!(s.evidence.read(&cited).await.unwrap(), body.as_bytes());

    // Tamper with the blob on disk: reading must fail, not return altered bytes.
    let path = mb_store::EvidenceStore::path_for(&dir.path().join("evidence"), &hash);
    std::fs::write(&path, zstd::encode_all(&b"tampered"[..], 3).unwrap()).unwrap();
    assert!(s.evidence.read(&hash).await.is_err());
}

fn trade_event(seq: u64, evidence: [u8; 32]) -> Event {
    let at = 1_796_000_000_000_000 + seq as i64;
    Event {
        seq,
        event_time: at,
        available_at: at + 500_000,
        source: Source::CoinGeckoRest,
        instrument: Some(InstrumentId(7)),
        evidence: Some(EvidenceRef {
            hash: evidence,
            index: 0,
        }),
        body: Body::Trade(Trade {
            id: format!("tx{seq}:1.000000"),
            side: Side::Buy,
            base_amount: 1.0,
            quote_amount: 0.01,
            price_usd: Some(2.0),
            volume_usd: Some(2.0),
            trader: None,
            block: Some(1),
        }),
    }
}

/// Writes are idempotent (REST backfill and the live stream can deliver the
/// same trade), events for unknown instruments are skipped, gaps are kept.
#[tokio::test]
async fn event_writes_are_idempotent() {
    let Some((s, _dir)) = store().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let pool = format!("TestPool{}", uuid::Uuid::new_v4().simple());
    let p = pool.clone();
    let pool_of = move |i: InstrumentId| (i == InstrumentId(7)).then(|| p.clone());
    let mut events: Vec<Event> = (1..=3).map(|i| trade_event(i, [9; 32])).collect();
    let mut orphan = trade_event(4, [9; 32]);
    orphan.instrument = Some(InstrumentId(8));
    events.push(orphan);
    let reason = format!("test gap {pool}");
    events.push(Event {
        seq: 5,
        event_time: 1_796_000_000_000_005,
        available_at: 1_796_000_000_000_005,
        source: Source::Derived,
        instrument: None,
        evidence: None,
        body: Body::Gap(Gap {
            feed: "test".into(),
            missing: Some(3),
            reason: reason.clone(),
        }),
    });

    let w = mb_store::events::write(&s.pg, &events, &pool_of)
        .await
        .unwrap();
    assert_eq!((w.trades, w.gaps, w.skipped), (3, 1, 1));
    mb_store::events::write(&s.pg, &events[..3], &pool_of)
        .await
        .unwrap();
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM trades WHERE pool = $1")
        .bind(&pool)
        .fetch_one(&s.pg)
        .await
        .unwrap();
    assert_eq!(n, 3, "a repeated trade must not be stored twice");
    let (g,): (i64,) = sqlx::query_as("SELECT count(*) FROM gaps WHERE reason = $1")
        .bind(&reason)
        .fetch_one(&s.pg)
        .await
        .unwrap();
    assert_eq!(g, 1);
}

/// A cancelled job stays cancelled when its worker finishes afterwards.
#[tokio::test]
async fn finishing_a_cancelled_job_keeps_it_cancelled() {
    let Some((s, _dir)) = store().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let id = mb_store::jobs::create(&s.pg, "test", serde_json::json!({}))
        .await
        .unwrap();
    mb_store::jobs::start(&s.pg, id).await.unwrap();
    assert!(mb_store::jobs::cancel(&s.pg, id).await.unwrap());
    mb_store::jobs::finish(&s.pg, id, Ok(serde_json::json!({"late": true})))
        .await
        .unwrap();
    assert!(mb_store::jobs::cancelled(&s.pg, id).await.unwrap());
}

/// Client tokens, interest caps and revocation.
#[tokio::test]
async fn clients_interest_and_revoke() {
    use mb_store::clients;
    let Some((s, _dir)) = store().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let name = format!("test-{}", uuid::Uuid::new_v4());
    let hash = *blake3::hash(name.as_bytes()).as_bytes();
    clients::create(&s.pg, &name, &hash, 100.0, 2)
        .await
        .unwrap();
    let c = clients::by_hash(&s.pg, &hash).await.unwrap().unwrap();
    assert_eq!((c.name.as_str(), c.max_pools), (name.as_str(), 2));

    let until = Utc::now() + chrono::Duration::hours(1);
    let pools = |n: &[&str]| n.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(
        clients::add_interest(&s.pg, &name, 2, &pools(&["PoolA", "PoolB"]), until)
            .await
            .unwrap(),
        Ok(2)
    );
    // Re-adding one already held doesn't count twice; a third pool is over the cap.
    assert!(
        clients::add_interest(&s.pg, &name, 2, &pools(&["PoolA"]), until)
            .await
            .unwrap()
            .is_ok()
    );
    assert_eq!(
        clients::add_interest(&s.pg, &name, 2, &pools(&["PoolC"]), until)
            .await
            .unwrap(),
        Err(3)
    );
    let mine = clients::interests(&s.pg, Some(&name)).await.unwrap();
    assert_eq!(mine.len(), 2);
    assert_eq!(
        clients::remove_interest(&s.pg, &name, &pools(&["PoolA"]))
            .await
            .unwrap(),
        1
    );

    assert!(clients::revoke(&s.pg, &name).await.unwrap());
    assert!(clients::by_hash(&s.pg, &hash).await.unwrap().is_none());
    assert!(
        clients::interests(&s.pg, Some(&name))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        !clients::revoke(&s.pg, &name).await.unwrap(),
        "already revoked"
    );
}

/// Feature vectors round-trip bit for bit (NaN included); `at` returns the
/// vector in force and `range` thins to the step.
#[tokio::test]
async fn feature_vectors_round_trip() {
    use mb_features::{FeatureVector, N};
    let Some((s, _dir)) = store().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let registry = *blake3::hash(uuid::Uuid::new_v4().as_bytes()).as_bytes();
    let id = InstrumentId(rand_id());
    let t0 = (Utc::now().timestamp() / 60 * 60 - 3600) * 1_000_000;
    let vs: Vec<FeatureVector> = (0..30)
        .map(|i| {
            let mut values = [f64::NAN; N];
            values[0] = 1e-7 * (i as f64 + 1.0);
            values[3] = -0.0;
            FeatureVector {
                at: t0 + i * 10_000_000,
                instrument: id,
                values,
            }
        })
        .collect();
    mb_store::features::write(&s.pg, &registry, &vs)
        .await
        .unwrap();

    let ts = |us: i64| chrono::DateTime::<Utc>::from_timestamp_micros(us).unwrap();
    let got = mb_store::features::at(&s.pg, &registry, id, ts(t0 + 95_000_000))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(got.at, t0 + 90_000_000);
    let bits = |v: &FeatureVector| v.values.map(f64::to_bits);
    assert_eq!(bits(&got), bits(&vs[9]));

    let all = mb_store::features::range(
        &s.pg,
        &registry,
        Some(id),
        ts(t0),
        ts(t0 + 3_600_000_000),
        10,
    )
    .await
    .unwrap();
    assert_eq!(all.len(), 30);
    assert!(
        all.iter()
            .zip(&vs)
            .all(|(a, b)| a.at == b.at && bits(a) == bits(b))
    );
    let thin = mb_store::features::range(
        &s.pg,
        &registry,
        Some(id),
        ts(t0),
        ts(t0 + 3_600_000_000),
        60,
    )
    .await
    .unwrap();
    assert_eq!(thin.len(), 5, "one per minute over 300 s");
}

fn rand_id() -> u32 {
    let b = uuid::Uuid::new_v4().into_bytes();
    1_000_000_000 + u32::from_le_bytes([b[0], b[1], b[2], b[3]]) % 1_000_000_000
}

/// Provider usage accumulates per minute and product.
#[tokio::test]
async fn provider_usage_accumulates_per_minute() {
    let Some((s, _dir)) = store().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    // A provider name unique to this run, so reruns start clean.
    let p = format!("test-{}", Utc::now().timestamp_micros());
    let t = Utc::now() - chrono::Duration::minutes(10);
    use mb_store::usage;
    usage::add(&s.pg, &p, "rpc", t, 3, 0, 900, 3.0)
        .await
        .unwrap();
    usage::add(
        &s.pg,
        &p,
        "rpc",
        t + chrono::Duration::seconds(1),
        2,
        0,
        100,
        2.0,
    )
    .await
    .unwrap();
    usage::add(&s.pg, &p, "websocket", t, 0, 40, 200_000, 4.0)
        .await
        .unwrap();
    let all = usage::totals(&s.pg, &p, t - chrono::Duration::minutes(1))
        .await
        .unwrap();
    assert_eq!(all.len(), 2);
    let rpc = all.iter().find(|x| x.product == "rpc").unwrap();
    assert_eq!((rpc.calls, rpc.bytes, rpc.credits), (5, 1000, 5.0));
    let ws = all.iter().find(|x| x.product == "websocket").unwrap();
    assert_eq!((ws.messages, ws.bytes, ws.credits), (40, 200_000, 4.0));
    assert!(
        usage::totals(&s.pg, &p, Utc::now())
            .await
            .unwrap()
            .is_empty()
    );
    let first = usage::first_bucket(&s.pg, &p).await.unwrap().unwrap();
    assert!(first <= t && t - first < chrono::Duration::minutes(1));
}

/// Policies, the owner's intent, and the journal as the tailer stores it.
#[tokio::test]
async fn policies_and_journal_queries() {
    use chrono::Duration;
    use mb_store::exec as sx;
    use serde_json::json;
    let Some((s, _dir)) = store().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let pg = &s.pg;
    let name = format!("p-{}", uuid::Uuid::new_v4());
    let h1 = *blake3::hash(format!("{name}1").as_bytes()).as_bytes();
    let h2 = *blake3::hash(format!("{name}2").as_bytes()).as_bytes();
    sx::put_policy(pg, &name, 1, &h1, &json!({"name": name, "v": 1}))
        .await
        .unwrap();
    // Loading the same content again is a no-op.
    sx::put_policy(pg, &name, 1, &h1, &json!({"name": name, "v": 1}))
        .await
        .unwrap();
    assert_eq!(
        sx::version_hash(pg, &name, 1).await.unwrap(),
        Some(h1.to_vec())
    );
    assert_eq!(sx::version_hash(pg, &name, 2).await.unwrap(), None);
    sx::put_policy(pg, &name, 2, &h2, &json!({"name": name, "v": 2}))
        .await
        .unwrap();
    let rows = sx::policies(pg).await.unwrap();
    let r = rows.iter().find(|r| r.name == name).unwrap();
    assert_eq!(r.version, 2);
    assert_eq!(r.intent_state.as_deref(), Some("active"));
    let wanted = |w: Vec<(String, serde_json::Value)>| {
        w.into_iter().find(|(_, b)| b["name"] == name.as_str())
    };
    let (st, body) = wanted(sx::wanted(pg).await.unwrap()).unwrap();
    assert_eq!((st.as_str(), body["v"].as_i64()), ("active", Some(2)));
    assert!(
        sx::set_intent(pg, &name, "suspended", "test")
            .await
            .unwrap()
    );
    assert_eq!(
        wanted(sx::wanted(pg).await.unwrap()).unwrap().0,
        "suspended"
    );
    assert!(sx::set_intent(pg, &name, "removed", "test").await.unwrap());
    assert!(wanted(sx::wanted(pg).await.unwrap()).is_none());
    assert!(
        !sx::set_intent(pg, "no-such-policy", "removed", "x")
            .await
            .unwrap()
    );

    // The journal: an entry, its fill, then its exit; seqs above any stored.
    let base = sx::journal_last_seq(pg).await.unwrap() + 1_000;
    let id = base; // intent ids, unique to this run
    let now = Utc::now();
    let since = now - Duration::seconds(1);
    let (pnl0, n0, _) = sx::pnl_since(pg, since).await.unwrap();
    let refused0 = sx::refusal_counts(pg, since).await.unwrap();
    let row = |seq: i64, kind: &'static str, policy: Option<&str>, inst: Option<i32>, record| {
        sx::JournalRow {
            seq,
            kind,
            at: now,
            policy: policy.map(String::from),
            instrument: inst,
            record,
            raw: None,
        }
    };
    let entry = vec![
        row(
            base,
            "intent",
            Some(&name),
            Some(7),
            json!({"id": id, "side": "buy", "position": id}),
        ),
        row(
            base + 1,
            "fill",
            Some(&name),
            Some(7),
            json!({"intent": id, "ok": true}),
        ),
        row(
            base + 2,
            "refusal",
            Some(&name),
            Some(7),
            json!({"check": "test_check"}),
        ),
    ];
    sx::insert_journal(pg, &entry).await.unwrap();
    // Re-shipping the same seqs changes nothing.
    sx::insert_journal(pg, &entry).await.unwrap();
    assert_eq!(sx::journal_last_seq(pg).await.unwrap(), base + 2);
    assert_eq!(
        sx::intent_owner(pg, id).await.unwrap(),
        Some((name.clone(), 7))
    );
    let open = sx::open_positions(pg).await.unwrap();
    assert!(open.iter().any(|(i, _)| i["id"] == id));
    let refused = sx::refusal_counts(pg, since).await.unwrap();
    let count = |v: &[(String, i64)]| v.iter().find(|(c, _)| c == "test_check").map_or(0, |x| x.1);
    assert_eq!(count(&refused) - count(&refused0), 1);
    sx::insert_journal(
        pg,
        &[row(
            base + 3,
            "outcome",
            Some(&name),
            Some(7),
            json!({"position": id, "pnl_quote": 12_345}),
        )],
    )
    .await
    .unwrap();
    let open = sx::open_positions(pg).await.unwrap();
    assert!(
        !open.iter().any(|(i, _)| i["id"] == id),
        "closed by its outcome"
    );
    let (pnl, n, _) = sx::pnl_since(pg, since).await.unwrap();
    assert_eq!((pnl - pnl0, n - n0), (12_345, 1));
    let recent = sx::journal_recent(pg, &["fill"], Some(&name), 10)
        .await
        .unwrap();
    assert_eq!(recent.len(), 1);
}

/// Regime inputs are read point in time: a price counts only once it was
/// available, and only if it isn't too old; new pools only once discovered.
#[tokio::test]
async fn regime_inputs_are_point_in_time() {
    let Some((s, _dir)) = store().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    use mb_store::{regime, ts};
    let asset = format!("test-asset-{}", uuid::Uuid::new_v4());
    // A window far from other tests' data, offset per run.
    let t0: i64 =
        2_200_000_000_000_000 + (uuid::Uuid::new_v4().as_u128() % 1_000_000) as i64 * 1_000_000_000;
    let min = 60_000_000;
    for (et, avail, usd) in [
        (t0 - 10 * min, t0 - 10 * min, 100.0),
        (t0 - min, t0 + min, 105.0),
    ] {
        sqlx::query(
            "INSERT INTO price_refs (asset, event_time, available_at, usd, source) VALUES ($1,$2,$3,$4,'test')",
        )
        .bind(&asset)
        .bind(ts(et))
        .bind(ts(avail))
        .bind(usd)
        .execute(&s.pg)
        .await
        .unwrap();
    }
    let at = |t, known| regime::price_at(&s.pg, &asset, t, known);
    // At t0 only the first price was available.
    assert_eq!(at(t0, t0).await.unwrap(), Some(100.0));
    // Known later, the newer one counts.
    assert_eq!(at(t0, t0 + 2 * min).await.unwrap(), Some(105.0));
    // An hour on, nothing within the 30 minutes before.
    assert_eq!(at(t0 + 60 * min, t0 + 60 * min).await.unwrap(), None);
    // Nothing before any price.
    assert_eq!(at(t0 - 20 * min, t0).await.unwrap(), None);

    // Pools: created inside the hour and discovered by then count.
    let base = regime::new_pools(&s.pg, t0, 60 * min).await.unwrap();
    let later = regime::new_pools(&s.pg, t0 + 10 * min, 60 * min)
        .await
        .unwrap();
    let tag = uuid::Uuid::new_v4().simple().to_string();
    for (i, (created, seen)) in [
        (t0 - 30 * min, t0 - 20 * min), // counts
        (t0 - 5 * min, t0 + 5 * min),   // discovered after t0
        (t0 - 90 * min, t0 - 80 * min), // created before the hour
    ]
    .into_iter()
    .enumerate()
    {
        sqlx::query(
            "INSERT INTO pools (address, base_mint, quote_mint, created_at, first_seen) VALUES ($1,$2,$3,$4,$5)",
        )
        .bind(format!("pool-{tag}-{i}"))
        .bind("base")
        .bind("quote")
        .bind(ts(created))
        .bind(ts(seen))
        .execute(&s.pg)
        .await
        .unwrap();
    }
    assert_eq!(
        regime::new_pools(&s.pg, t0, 60 * min).await.unwrap(),
        base + 1
    );
    // Ten minutes on, the second has been discovered too.
    assert_eq!(
        regime::new_pools(&s.pg, t0 + 10 * min, 60 * min)
            .await
            .unwrap(),
        later + 2
    );
}
