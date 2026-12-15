//! The paper tournament's rules (Phase 5.15): when an entrant may be
//! promoted, and when a promoted model is demoted. Pure functions over
//! numbers the brain computes (live trade counts from the journal, and the
//! stressed replay of the live period at the 90th-percentile delay from
//! [`crate::report::stressed_p90`]), all in the accounting currency.
//!
//! **Eligibility:** at least [`MIN_TRADES`] closed trades (live, from the
//! journal) and [`MIN_DAYS`] days since entry.
//!
//! **Promotion:** on the stressed replay at the p90 delay, net of every
//! cost, the one-sided [`CONFIDENCE`] lower bound on the mean result per
//! trade ([`mean_lower_bound`]), after the tail-loss scenario (a share
//! `tail_rate` of trades loses what it put in: `(1 − q)·L − q·size`), must
//! be above zero and above the incumbent's expected result per trade under
//! the same stress and the same scenario (momentum, or the promoted model).
//! Entrants trade at the incumbent's size, so results per trade compare.
//! An eligible entrant that passes goes on the agenda; the owner promotes.
//!
//! **Demotion:** a promoted model whose live period since promotion (at
//! least [`MIN_TRADES`] closed trades), judged the same way, has an
//! expected result per trade below zero after the tail scenario is demoted
//! to trial automatically.

use serde::Serialize;

use crate::stats::{MeanBound, mean_lower_bound, tail_loss};

/// Closed trades an entrant needs before it is judged.
pub const MIN_TRADES: usize = 30;
/// Days in the tournament an entrant needs before it is judged.
pub const MIN_DAYS: f64 = 2.0;
/// The lower bound's confidence.
pub const CONFIDENCE: f64 = 0.95;

/// One side of a comparison: a policy's record in the tournament.
#[derive(Clone, Debug, PartialEq)]
pub struct Record<'a> {
    pub policy: &'a str,
    /// Live closed trades (the journal).
    pub closed_trades: usize,
    /// Days since it entered (or, for demotion, since it was promoted).
    pub days: f64,
    /// Each trade's result in the stressed replay of that period at the
    /// p90 delay, net of every cost, in the accounting currency.
    pub stressed: &'a [f64],
    /// What a trade puts in (lost in full in the tail scenario).
    pub size: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    TooFewTrades,
    TooYoung,
    FailsBound,
    LosesToIncumbent,
    Passes,
}

/// The promotion rule's answer for one entrant.
///
/// JSON: `{verdict: "too_few_trades"|"too_young"|"fails_bound"|
/// "loses_to_incumbent"|"passes", eligible, passes, reason, closed_trades,
/// min_trades, days, min_days, bound: {trades, mean, std_error,
/// confidence, lower}, tail_rate, lower_after_tail, incumbent,
/// incumbent_after_tail}`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Promotion {
    pub verdict: Verdict,
    /// Enough trades and days to be judged.
    pub eligible: bool,
    pub passes: bool,
    pub reason: String,
    pub closed_trades: usize,
    pub min_trades: usize,
    pub days: f64,
    pub min_days: f64,
    /// The lower bound on the stressed mean per trade.
    pub bound: MeanBound,
    pub tail_rate: f64,
    /// `(1 − q)·lower − q·size`: what promotion requires above zero and
    /// above the incumbent.
    pub lower_after_tail: f64,
    pub incumbent: Option<String>,
    /// The incumbent's expected result per trade under the same stress and
    /// tail scenario (0 when it made no trades).
    pub incumbent_after_tail: Option<f64>,
}

/// The expected result per trade after the tail scenario (0 with no
/// trades).
fn after_tail(pnls: &[f64], size: f64, q: f64) -> f64 {
    if pnls.is_empty() {
        return 0.0;
    }
    tail_loss(pnls, size, q).expected_pnl_per_trade
}

/// The promotion rule (see the module doc).
pub fn promotion(e: &Record<'_>, incumbent: Option<&Record<'_>>, tail_rate: f64) -> Promotion {
    let q = tail_rate.clamp(0.0, 1.0);
    let bound = mean_lower_bound(e.stressed, CONFIDENCE);
    let lower_after_tail = (1.0 - q) * bound.lower - q * e.size;
    let inc = incumbent.map(|i| after_tail(i.stressed, i.size, q));
    let mut p = Promotion {
        verdict: Verdict::Passes,
        eligible: true,
        passes: false,
        reason: String::new(),
        closed_trades: e.closed_trades,
        min_trades: MIN_TRADES,
        days: e.days,
        min_days: MIN_DAYS,
        bound,
        tail_rate: q,
        lower_after_tail,
        incumbent: incumbent.map(|i| i.policy.to_string()),
        incumbent_after_tail: inc,
    };
    let (verdict, reason) = if e.closed_trades < MIN_TRADES {
        (
            Verdict::TooFewTrades,
            format!(
                "{} closed trades; judged from {MIN_TRADES}",
                e.closed_trades
            ),
        )
    } else if e.days < MIN_DAYS {
        (
            Verdict::TooYoung,
            format!("{:.1} days in; judged from {MIN_DAYS}", e.days),
        )
    } else if lower_after_tail.is_nan() || lower_after_tail <= 0.0 {
        (
            Verdict::FailsBound,
            format!(
                "the {:.0}% lower bound per trade, stressed at the p90 delay and after a {}% total-loss tail, is {lower_after_tail:.6}: not above zero",
                CONFIDENCE * 100.0,
                q * 100.0
            ),
        )
    } else if inc.is_some_and(|x| lower_after_tail <= x) {
        (
            Verdict::LosesToIncumbent,
            format!(
                "its bound {lower_after_tail:.6} per trade doesn't beat {}'s {:.6}",
                p.incumbent.as_deref().unwrap_or("the incumbent"),
                inc.unwrap_or(0.0)
            ),
        )
    } else {
        (
            Verdict::Passes,
            format!(
                "passes: {lower_after_tail:.6} per trade at {:.0}% confidence, stressed at the p90 delay, after the tail{}",
                CONFIDENCE * 100.0,
                match (&p.incumbent, inc) {
                    (Some(n), Some(x)) => format!(", beating {n}'s {x:.6}"),
                    _ => String::new(),
                }
            ),
        )
    };
    p.eligible = !matches!(verdict, Verdict::TooFewTrades | Verdict::TooYoung);
    p.passes = verdict == Verdict::Passes;
    p.verdict = verdict;
    p.reason = reason;
    p
}

/// The demotion rule: `Some(reason)` when a promoted model's record since
/// promotion falls below its bar.
pub fn demotion(r: &Record<'_>, tail_rate: f64) -> Option<String> {
    if r.closed_trades < MIN_TRADES {
        return None;
    }
    let q = tail_rate.clamp(0.0, 1.0);
    let x = after_tail(r.stressed, r.size, q);
    (x < 0.0).then(|| {
        format!(
            "since promotion: {} closed trades; stressed at the p90 delay and after a {}% total-loss tail, {x:.6} per trade, below zero",
            r.closed_trades,
            q * 100.0
        )
    })
}

#[cfg(test)]
#[path = "tournament_tests.rs"]
mod tests;
