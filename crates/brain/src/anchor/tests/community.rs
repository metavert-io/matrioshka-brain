//! The community edition's flags ("Prove the brain
//! called it") through the anchoring job and the in-memory chain: a
//! graduate's check and a shown take go into the next batch after the
//! upstream kinds as `community` leaves, prove against the batch's root and
//! the chain, and read back as receipts: "not yet sealed on Solana" before
//! the run, sealed (transaction, slot, block time) after. A take held back
//! and a screen of a pool that never graduated are never committed.

use chrono::{Duration, TimeZone};
use mb_service::community::ask::receipts;
use mb_store::anchors::Current;
use mb_store::community_receipts::{self as cr, Flag};
use serde_json::Value;

use super::*;

/// A graduate with its first check (failed: a split supply), a shown take
/// and a held-back one, and a screen of a pool that never graduated.
struct Flags {
    pool: String,
    screen: RecordRef,
    take: RecordRef,
    hidden: RecordRef,
    stranger: RecordRef,
    checked_at: DateTime<Utc>,
}

async fn flags(store: &Store) -> Flags {
    let pg = &store.pg;
    let tag = &rand_hex()[..16];
    let pool = format!("RcptPool{tag}");
    let at = Utc.with_ymd_and_hms(2026, 12, 19, 2, 17, 18).unwrap();
    sqlx::query(
        "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, symbol, base_raw,
            quote_raw, base_vault, quote_vault, lp_mint)
         VALUES ($1, $2, $3, 1, $4, 'USQR', 206900000000000, 84990359056, $5, $6, $7)",
    )
    .bind(&pool)
    .bind(format!("RcptMint{tag}"))
    .bind(format!("RcptSig{tag}"))
    .bind(at)
    .bind(format!("bv{tag}"))
    .bind(format!("qv{tag}"))
    .bind(format!("lp{tag}"))
    .execute(pg)
    .await
    .unwrap();
    let checked_at = at + Duration::seconds(15 * 60 + 10);
    let rules = json!([{"rule": "split_supply", "pass": false, "expr": "split_pct < 50",
                        "reason": "about 2,000 wallets hold exactly the same amount: 99.7% of the coin",
                        "read": {"split_pct": 99.7}},
                       {"rule": "authorities", "pass": true, "expr": "mint_authority == 0", "reason": null, "read": {}}]);
    let screen: i64 = sqlx::query_scalar(
        "INSERT INTO screens (pool, mint, at, config_hash, pass, rules, facts)
         VALUES ($1, $2, $3, 'cfg', false, $4, '{\"split_pct\": {\"value\": 99.7, \"evidence\": []}}') RETURNING id",
    )
    .bind(&pool)
    .bind(format!("RcptMint{tag}"))
    .bind(checked_at)
    .bind(&rules)
    .fetch_one(pg)
    .await
    .unwrap();
    // A screen of a pool the chain watch never saw graduate: not a flag.
    let stranger: i64 = sqlx::query_scalar(
        "INSERT INTO screens (pool, mint, at, config_hash, pass, rules, facts)
         VALUES ($1, 'm', now(), 'cfg', true, '[]', '{}') RETURNING id",
    )
    .bind(format!("NotAGraduate{tag}"))
    .fetch_one(pg)
    .await
    .unwrap();
    let take = |stage: &'static str, shown: bool| {
        sqlx::query_scalar::<_, i64>(
            "INSERT INTO community_takes (pool, stage, at, text, model, shown, why_hidden)
             VALUES ($1, $2, $3, $4, 'claude-haiku', $5, $6) RETURNING id",
        )
        .bind(&pool)
        .bind(stage)
        .bind(checked_at + Duration::seconds(5))
        .bind(if shown {
            "One wallet set holds nearly all of it; the pool's SOL is 5,068."
        } else {
            "Buy now."
        })
        .bind(shown)
        .bind((!shown).then_some("advice"))
        .fetch_one(pg)
    };
    let shown = take("15m", true).await.unwrap();
    let hidden = take("1h", false).await.unwrap();
    Flags {
        pool,
        screen: Flag::Screen(screen).record(),
        take: Flag::Take(shown).record(),
        hidden: Flag::Take(hidden).record(),
        stranger: Flag::Screen(stranger).record(),
        checked_at,
    }
}

#[tokio::test]
async fn the_brains_flags_are_anchored_and_read_back_as_receipts() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let pg = &t.store.pg;
    let recs = records(&t.store).await;
    let f = flags(&t.store).await;
    let now = Utc.with_ymd_and_hms(2026, 12, 19, 14, 0, 0).unwrap();

    // Before the run: recorded, in no batch; the receipt says so in the
    // spec's words while anchoring is off.
    let before = cr::flags_of(pg, std::slice::from_ref(&f.pool), "devnet", 4)
        .await
        .unwrap();
    assert_eq!(
        before.iter().map(|x| x.flag.record()).collect::<Vec<_>>(),
        vec![f.screen.clone(), f.take.clone()],
        "the check, then the shown take; never the one held back"
    );
    assert!(before.iter().all(|x| x.seal.is_none()));
    assert_eq!(
        receipts::receipt(before[0].at, None, false, now),
        "recorded at 02:32 UTC; not yet sealed on Solana"
    );
    assert!(sa::unbatched(pg, "devnet").await.unwrap() >= 2);
    for r in [&f.screen, &f.take] {
        assert!(sa::proof(pg, r, "devnet").await.unwrap().is_none(), "{r}");
        assert!(matches!(
            sa::current_content(pg, r).await.unwrap(),
            Current::Bytes(_)
        ));
    }

    // The run: one batch, the upstream records first, the flags after.
    let chain = FakeChain::new();
    let mut j = t.job(chain.clone());
    j.tick().await.unwrap();
    let mut all = recs.clone();
    all.push(f.screen.clone());
    all.push(f.take.clone());
    let batches = each_once(&t.store, &all).await;
    assert!(batches.windows(2).all(|w| w[0] == w[1]), "{batches:?}");
    let mut positions = vec![];
    for r in &all {
        positions.push(proof_of(&t.store, r).await.0.index);
    }
    assert!(positions.windows(2).all(|w| w[0] < w[1]), "{positions:?}");
    // Each flag proves against the chain, and what was committed is the
    // row as the database holds it now: the check with its failed reason.
    for r in [&f.screen, &f.take] {
        let (p, b) = proof_of(&t.store, r).await;
        assert_eq!(b.state, "landed");
        let tx = mb_anchor::ChainTx {
            memos: vec![p.memo.clone()],
            succeeded: true,
            signers: vec![p.anchor_key.clone().unwrap()],
            slot: b.slot.map(|s| s as u64),
            block_time: Some(1_765_000_000),
        };
        assert_eq!(p.check_chain(&tx), Ok(()), "{r}");
        assert_eq!(
            sa::current_content(pg, r).await.unwrap(),
            Current::Bytes(p.content_bytes().unwrap()),
            "{r}"
        );
    }
    let (p, _) = proof_of(&t.store, &f.screen).await;
    let committed: Value = serde_json::from_slice(&p.content_bytes().unwrap()).unwrap();
    assert_eq!(committed["pass"], false);
    assert_eq!(committed["rules"][0]["rule"], "split_supply");
    assert_eq!(committed["pool"], f.pool.as_str());
    assert_eq!(committed["at"], "2026-12-19T02:32:28.000000Z");
    let (p, _) = proof_of(&t.store, &f.take).await;
    let committed: Value = serde_json::from_slice(&p.content_bytes().unwrap()).unwrap();
    assert_eq!(committed["stage"], "15m");
    assert!(committed.get("why_hidden").is_none());
    // Never committed: the take held back and a screen of a non-graduate.
    for r in [&f.hidden, &f.stranger] {
        assert!(sa::proof(pg, r, "devnet").await.unwrap().is_none(), "{r}");
        assert_eq!(sa::current_content(pg, r).await.unwrap(), Current::Missing);
    }
    let about = sa::about(pg, &f.screen).await.unwrap().unwrap();
    assert_eq!(about["failed"], json!(["split_supply"]));

    // After: the receipt names where it was sealed.
    let after = cr::flags_of(pg, std::slice::from_ref(&f.pool), "devnet", 4)
        .await
        .unwrap();
    let seal = after[0].seal.clone().expect("in a batch");
    assert_eq!(
        (seal.state.as_str(), seal.network.as_str()),
        ("landed", "devnet")
    );
    let (_, b) = proof_of(&t.store, &f.screen).await;
    assert_eq!(seal.signature, b.signature);
    assert_eq!(seal.slot, b.slot);
    assert_eq!(seal.block_time.map(|t| t.timestamp()), Some(1_765_000_000));
    let words = receipts::receipt(after[0].at, Some(&seal), true, now);
    assert!(
        words.starts_with("recorded at 02:32 UTC; sealed on Solana devnet at "),
        "{words}"
    );
    assert!(
        words.ends_with(&format!(
            "(slot {})",
            mb_service::community::mind::thousands(b.slot.unwrap() as f64)
        )),
        "{words}"
    );
    assert_eq!(receipts::seal_state(Some(&seal)), "sealed");
    assert_eq!(after[0].at, f.checked_at);
    // Nothing new: the next run sends nothing.
    j.tick().await.unwrap();
    assert_eq!(chain.with(|s| s.sent.len()), 1);
}

#[tokio::test]
async fn a_flag_in_a_batch_on_its_way_is_not_yet_sealed() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let pg = &t.store.pg;
    let f = flags(&t.store).await;
    let chain = FakeChain::new();
    chain.with(|s| s.confirms.push_back(Outcome::Unknown));
    let mut j = t.job(chain.clone());
    j.tick().await.unwrap();
    let rows = cr::flags_of(pg, std::slice::from_ref(&f.pool), "devnet", 4)
        .await
        .unwrap();
    let seal = rows[0].seal.clone().expect("in a batch");
    assert_eq!(seal.state, "pending");
    assert_eq!(seal.signature, None, "no transaction shown before it lands");
    assert_eq!(receipts::seal_state(Some(&seal)), "sealing");
    assert!(
        receipts::receipt(rows[0].at, Some(&seal), true, Utc::now())
            .ends_with("not yet sealed on Solana: its batch is on its way")
    );
    // It lands: sealed.
    chain.with(|s| {
        s.chain.insert(
            "sig1".into(),
            Outcome::Landed {
                slot: 4242,
                block_time: Some(1_765_000_100),
                err: None,
            },
        )
    });
    j.tick().await.unwrap();
    let rows = cr::flags_of(pg, std::slice::from_ref(&f.pool), "devnet", 4)
        .await
        .unwrap();
    let seal = rows[0].seal.clone().unwrap();
    assert_eq!(
        (seal.state.as_str(), seal.slot, seal.signature.as_deref()),
        ("landed", Some(4242), Some("sig1"))
    );
}
