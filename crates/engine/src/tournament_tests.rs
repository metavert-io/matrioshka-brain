//! The promotion rule on fixed trade lists, each way it can go, and
//! demotion.

use super::*;

/// `n` trades alternating `a` and `b`.
fn alternating(n: usize, a: f64, b: f64) -> Vec<f64> {
    (0..n).map(|i| if i % 2 == 0 { a } else { b }).collect()
}

fn rec<'a>(trades: usize, days: f64, stressed: &'a [f64]) -> Record<'a> {
    Record {
        policy: "entrant",
        closed_trades: trades,
        days,
        stressed,
        size: 0.5,
    }
}

#[test]
fn too_few_trades_is_not_judged() {
    let good = alternating(40, 0.06, 0.04);
    let p = promotion(&rec(29, 5.0, &good), None, 0.01);
    assert_eq!(p.verdict, Verdict::TooFewTrades);
    assert!(!p.eligible && !p.passes);
    assert!(p.reason.contains("29 closed trades"), "{}", p.reason);
}

#[test]
fn too_young_is_not_judged() {
    let good = alternating(40, 0.06, 0.04);
    let p = promotion(&rec(40, 1.9, &good), None, 0.01);
    assert_eq!(p.verdict, Verdict::TooYoung);
    assert!(!p.eligible && !p.passes);
}

#[test]
fn a_bound_at_or_below_zero_fails() {
    // A positive mean, but too noisy: mean 0.01, spread ±0.2.
    let noisy = alternating(40, 0.21, -0.19);
    let p = promotion(&rec(40, 3.0, &noisy), None, 0.0);
    assert_eq!(p.verdict, Verdict::FailsBound);
    assert!(p.eligible && !p.passes);
    assert!(p.bound.mean > 0.0 && p.bound.lower < 0.0);
    // Steady, but the tail scenario eats it: mean 0.004 per trade, and 1%
    // of 0.5 SOL lost in the tail is 0.005 a trade.
    let thin = alternating(40, 0.0041, 0.0039);
    let p = promotion(&rec(40, 3.0, &thin), None, 0.0);
    assert_eq!(p.verdict, Verdict::Passes, "without the tail it passes");
    let p = promotion(&rec(40, 3.0, &thin), None, 0.01);
    assert_eq!(p.verdict, Verdict::FailsBound, "{}", p.reason);
    // By hand: L = 0.004 − t(0.95, 39)·s/√40, s = √(40/39)·0.0001.
    let s = (40.0f64 / 39.0).sqrt() * 0.0001;
    let l = 0.004 - crate::stats::student_t_quantile(0.95, 39.0) * s / 40f64.sqrt();
    assert!((p.bound.lower - l).abs() < 1e-12);
    assert!((p.lower_after_tail - (0.99 * l - 0.01 * 0.5)).abs() < 1e-12);
}

#[test]
fn losing_to_the_incumbent_fails() {
    let good = alternating(40, 0.06, 0.04);
    let better = alternating(60, 0.11, 0.09);
    let inc = Record {
        policy: "momentum",
        ..rec(60, 9.0, &better)
    };
    let p = promotion(&rec(40, 3.0, &good), Some(&inc), 0.01);
    assert_eq!(p.verdict, Verdict::LosesToIncumbent, "{}", p.reason);
    assert_eq!(p.incumbent.as_deref(), Some("momentum"));
    // 0.99 · 0.1 − 0.01 · 0.5.
    assert!((p.incumbent_after_tail.unwrap() - 0.094).abs() < 1e-12);
    assert!(p.reason.contains("momentum"));
}

#[test]
fn a_good_entrant_passes_and_beats_the_incumbent() {
    let good = alternating(40, 0.06, 0.04);
    let worse = alternating(60, 0.012, 0.008);
    let inc = Record {
        policy: "momentum",
        ..rec(60, 9.0, &worse)
    };
    let p = promotion(&rec(40, 3.0, &good), Some(&inc), 0.01);
    assert_eq!(p.verdict, Verdict::Passes, "{}", p.reason);
    assert!(p.eligible && p.passes);
    assert!(p.lower_after_tail > p.incumbent_after_tail.unwrap());
    // An incumbent with no trades in the period counts as zero.
    let idle = Record {
        policy: "momentum",
        ..rec(0, 9.0, &[])
    };
    let p = promotion(&rec(40, 3.0, &good), Some(&idle), 0.01);
    assert_eq!(p.incumbent_after_tail, Some(0.0));
    assert!(p.passes);
    // And with none at all, against zero.
    assert!(promotion(&rec(40, 3.0, &good), None, 0.01).passes);
}

#[test]
fn eligibility_uses_the_live_count_and_the_bound_the_stressed_trades() {
    // Thirty live trades, but the stressed replay made one: no bound.
    let one = [0.5];
    let p = promotion(&rec(30, 2.0, &one), None, 0.01);
    assert_eq!(p.verdict, Verdict::FailsBound);
    assert!(p.bound.lower.is_nan());
}

#[test]
fn demotion_when_the_record_falls_below_the_bar() {
    let losing = alternating(40, 0.01, -0.02);
    // Too few trades since promotion: not yet.
    assert_eq!(demotion(&rec(20, 5.0, &losing), 0.01), None);
    let why = demotion(&rec(40, 5.0, &losing), 0.01).expect("demoted");
    assert!(why.contains("below zero"), "{why}");
    // Still earning after the tail: stays.
    let fine = alternating(40, 0.03, 0.01);
    assert_eq!(demotion(&rec(40, 5.0, &fine), 0.01), None);
    // Earning, but not enough to pay for the tail.
    let thin = alternating(40, 0.003, 0.001);
    assert!(demotion(&rec(40, 5.0, &thin), 0.01).is_some());
}
