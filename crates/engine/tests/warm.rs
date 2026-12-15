//! Warm-keeping (Phase 4, item 4.14) must never change a decision: the same
//! updates give the same journal whether or not the decision path was
//! rehearsed between them.

use std::time::Duration;

use mb_contracts::exec::{Record, Stages};
use mb_engine::core::{Core, CoreConfig, compile, decisions_digest};
use mb_engine::feed::VaultUpdate;
use mb_engine::idle::Idle;
use mb_engine::testkit::{Market, hot_core, momentum};

/// Runs `n` updates through a fresh hot core, rehearsing `rehearsals`
/// times before each one. Returns the records and the final statuses.
fn run(n: usize, rehearsals: usize) -> (Vec<Record>, Vec<u8>, f64) {
    let mut m = Market::new(20);
    let (mut core, mut t) = hot_core(&mut m, 600);
    let mut sink: Vec<Record> = vec![];
    // A loose policy beside momentum, so the run makes decisions: entries,
    // refusals, fills and exits.
    let mut loose = momentum();
    loose.name = "loose".into();
    loose.entry = "vault_swaps_pm_1m >= 1".into();
    loose.limits.max_entries_per_hour = 1_000;
    loose.limits.max_positions = 5;
    loose.limits.max_notional_quote = 5.0;
    loose.exit.max_hold_s = 30;
    let hash = *blake3::hash(&loose.canonical_bytes()).as_bytes();
    core.load_policy(compile(loose, hash, None).expect("compiles"), &mut sink);
    let mut cursor = 0;
    let mut work = 0.0;
    let mut last: Option<VaultUpdate> = None;
    for k in 0..n {
        for _ in 0..rehearsals {
            work += core.rehearse(&mut cursor);
            if let Some(u) = &last
                && let Some(ev) = core.compose_feed(u)
            {
                work += ev.available_at as f64;
            }
        }
        t += 50_000;
        let u = m.update(t);
        if let Some(e) = core.compose_feed(&u) {
            core.on_event(&e, t, Stages::default(), &mut sink);
        }
        last = Some(u);
        if k % 2 == 0 {
            core.on_tick(t, &mut sink);
        }
    }
    let statuses = format!("{:?}", core.statuses()).into_bytes();
    (sink, statuses, work)
}

#[test]
fn rehearsing_never_changes_a_decision() {
    let (plain, st_plain, w0) = run(4_000, 0);
    let (warm, st_warm, w1) = run(4_000, 3);
    assert_eq!(w0, 0.0);
    assert!(w1 != 0.0, "the rehearsals did no work");
    assert!(
        plain
            .iter()
            .any(|r| matches!(r, Record::Intent(_) | Record::Refusal(_))),
        "the run made no decisions, so it proves nothing"
    );
    assert_eq!(plain.len(), warm.len(), "same number of journal records");
    assert_eq!(
        decisions_digest(&plain),
        decisions_digest(&warm),
        "same decisions"
    );
    // Every record, not only decisions, and the policies' states.
    // Timings (`Intent.stages`) are measured, not decided, so they differ
    // between any two runs; everything else must match byte for byte.
    let enc = |rs: &[Record]| {
        rs.iter()
            .flat_map(|r| match r {
                Record::Intent(i) => {
                    let mut i = (**i).clone();
                    i.stages = Stages::default();
                    Record::Intent(Box::new(i)).encode()
                }
                r => r.encode(),
            })
            .collect::<Vec<u8>>()
    };
    assert!(
        enc(&plain) == enc(&warm),
        "the journal differs with rehearsals"
    );
    assert_eq!(st_plain, st_warm);
}

#[test]
fn rehearsing_an_empty_core_does_nothing() {
    let core = Core::new(CoreConfig::default());
    let mut cursor = 0;
    assert_eq!(core.rehearse(&mut cursor), 0.0);
    assert_eq!(cursor, 0);
}

#[test]
fn rehearsal_walks_every_pool_a_policy_trades() {
    let mut m = Market::new(20);
    let (core, _) = hot_core(&mut m, 600);
    let mut cursor = 0;
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..60 {
        core.rehearse(&mut cursor);
        seen.insert(cursor);
    }
    // The momentum policy trades the hot tier: all 20 pools.
    assert!(seen.len() >= 20, "visited {} pools", seen.len());
}

#[test]
fn idle_rehearses_only_when_parked_and_due() {
    let mut m = Market::new(5);
    let (core, _) = hot_core(&mut m, 60);
    // Off: never rehearses.
    let mut off = Idle::new(None);
    assert!(!off.warm_enabled());
    for _ in 0..3_000 {
        off.wait(&core);
    }
    assert_eq!(off.warm_runs, 0);

    // On: spins first (no rehearsal), then rehearses while parked.
    let mut on = Idle::new(Some(Duration::from_micros(50)));
    on.worked(None);
    for _ in 0..1_000 {
        on.wait(&core);
    }
    assert_eq!(on.warm_runs, 0, "no rehearsal while still spinning");
    for _ in 0..1_100 {
        on.wait(&core);
    }
    assert!(on.warm_runs > 0, "rehearses once parked");
    // Work resets the spin phase.
    let before = on.warm_runs;
    on.worked(None);
    for _ in 0..1_000 {
        on.wait(&core);
    }
    assert_eq!(on.warm_runs, before);
}
