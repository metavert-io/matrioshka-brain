//! Shadow mode's agreement report (Phase 6, 6.9) and the round-trip
//! measurement (6.7).
//!
//! **Shadow.** The brain simulates sampled paper intents on mainnet (never
//! signed, never sent; see `mb_chain::shadow`) and stores each beside its
//! paper fill. The report, over a window: how many reached the shadow, how
//! many were simulated, the share that would succeed, failures by reason
//! (and skips and errors by reason), and how the program's own amounts
//! differ from paper's, in bps of paper's: the out amount signed (positive
//! = the chain gives more) and absolute, and the pool fees, as p50/p90.
//! Amounts are compared only where both sides filled.
//!
//! **Measurement.** The brain times round trips to the RPC and the
//! senders on a cadence; the latest is in status and here, and the owner
//! can ask for one now.

use std::collections::BTreeMap;

use chrono::{Duration, Utc};
use mb_store::shadow::{self as ss, LatencyRow, ShadowRow};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use crate::{Caller, Result, Service, ServiceError};

/// The format of the report.
pub const FORMAT: &str = "mb-shadow/1";
/// Recent shadows the report lists.
const RECENT: usize = 20;
/// Most rows a report reads.
const MAX_ROWS: i64 = 50_000;

/// A request to measure now; the brain answers on the channel.
pub type MeasureRequest = oneshot::Sender<anyhow::Result<Vec<LatencyRow>>>;
pub type MeasureTx = mpsc::Sender<MeasureRequest>;

/// A distribution's summary.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Dist {
    pub n: usize,
    pub p50: Option<f64>,
    pub p90: Option<f64>,
    pub mean: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

/// Nearest-rank percentile of sorted values.
fn pct(sorted: &[f64], q: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let rank = (q * sorted.len() as f64).ceil().max(1.0) as usize;
    Some(sorted[rank.min(sorted.len()) - 1])
}

impl Dist {
    pub fn of(mut v: Vec<f64>) -> Self {
        v.retain(|x| x.is_finite());
        v.sort_by(|a, b| a.total_cmp(b));
        let n = v.len();
        Dist {
            n,
            p50: pct(&v, 0.5),
            p90: pct(&v, 0.9),
            mean: (n > 0).then(|| v.iter().sum::<f64>() / n as f64),
            min: v.first().copied(),
            max: v.last().copied(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ShadowReport {
    pub format: &'static str,
    pub mode: &'static str,
    pub note: &'static str,
    pub window_hours: i64,
    /// Intents that reached the shadow (every outcome).
    pub shadowed: usize,
    /// Simulated: ok + failed.
    pub simulated: usize,
    pub ok: usize,
    pub failed: usize,
    /// ok / simulated.
    pub success_rate: Option<f64>,
    pub failures: BTreeMap<String, usize>,
    pub skipped: BTreeMap<String, usize>,
    pub errors: BTreeMap<String, usize>,
    /// Simulated where paper and chain disagree on success.
    pub disagreements: usize,
    /// Over shadows where both filled: (chain − paper) / paper, bps.
    pub out_diff_bps: Dist,
    pub abs_out_diff_bps: Dist,
    pub fees_diff_bps: Dist,
    pub compute_units: Dist,
    /// Slots between the decision's reading and the simulation.
    pub slot_lag: Dist,
    /// RPC calls the shadows made (each about a Helius credit).
    pub rpc_calls: i64,
    pub recent: Vec<ShadowRow>,
}

pub const NOTE: &str = "Shadow mode: paper intents built as real transactions and simulated on mainnet; nothing is signed or sent. The chain is read when the shadow runs, after the decision.";

/// The report over `rows` (newest first, as stored).
pub fn report(rows: &[ShadowRow], window_hours: i64) -> ShadowReport {
    let mut r = ShadowReport {
        format: FORMAT,
        mode: "paper",
        note: NOTE,
        window_hours,
        shadowed: rows.len(),
        ..Default::default()
    };
    let (mut out, mut abs, mut fees, mut cu, mut lag) = (vec![], vec![], vec![], vec![], vec![]);
    for x in rows {
        r.rpc_calls += x.rpc_calls as i64;
        let why = if x.why.is_empty() { "unknown" } else { &x.why };
        match x.outcome.as_str() {
            "ok" => r.ok += 1,
            "failed" => {
                r.failed += 1;
                *r.failures.entry(why.into()).or_default() += 1;
            }
            "skipped" => *r.skipped.entry(why.into()).or_default() += 1,
            _ => *r.errors.entry(why.into()).or_default() += 1,
        }
        let simulated = matches!(x.outcome.as_str(), "ok" | "failed");
        if !simulated {
            continue;
        }
        if x.paper_ok != (x.outcome == "ok") {
            r.disagreements += 1;
        }
        if let Some(c) = x.compute_units {
            cu.push(c as f64);
        }
        if let Some(s) = x.sim_slot {
            lag.push((s - x.intent_slot) as f64);
        }
        if let Some(d) = x.out_diff_bps {
            out.push(d);
            abs.push(d.abs());
        }
        if let Some(d) = x.fees_diff_bps {
            fees.push(d);
        }
    }
    r.simulated = r.ok + r.failed;
    r.success_rate = (r.simulated > 0).then_some(r.ok as f64 / r.simulated as f64);
    r.out_diff_bps = Dist::of(out);
    r.abs_out_diff_bps = Dist::of(abs);
    r.fees_diff_bps = Dist::of(fees);
    r.compute_units = Dist::of(cu);
    r.slot_lag = Dist::of(lag);
    r.recent = rows.iter().take(RECENT).cloned().collect();
    r
}

/// (chain − paper) / paper in bps; None without both.
pub fn diff_bps(chain: Option<i64>, paper: i64) -> Option<f64> {
    let c = chain?;
    (paper > 0).then(|| (c - paper) as f64 / paper as f64 * 1e4)
}

impl Service {
    /// The agreement report over the last `hours` (default a week), with
    /// the shadow's live state.
    pub async fn shadow_report(&self, hours: Option<i64>) -> Result<Value> {
        let hours = hours.unwrap_or(24 * 7).clamp(1, 24 * 90);
        let rows = ss::since(
            &self.store.pg,
            Utc::now() - Duration::hours(hours),
            MAX_ROWS,
        )
        .await?;
        let mut v = serde_json::to_value(report(&rows, hours)).map_err(anyhow::Error::from)?;
        v["state"] = serde_json::to_value(&self.status.read().unwrap().shadow)
            .map_err(anyhow::Error::from)?;
        Ok(v)
    }

    /// The latest round-trip measurement and the last day's; with `now`
    /// (owner), measures first.
    pub async fn measure(&self, caller: Caller, now: bool) -> Result<Value> {
        let fresh = if now {
            if caller != Caller::Owner {
                return Err(ServiceError::Forbidden);
            }
            let tx = self.measure_now.as_ref().ok_or_else(|| {
                ServiceError::Conflict("no measurement job runs in this process".into())
            })?;
            let (rtx, rrx) = oneshot::channel();
            tx.try_send(rtx)
                .map_err(|_| ServiceError::Conflict("a measurement is already running".into()))?;
            let rows = tokio::time::timeout(std::time::Duration::from_secs(120), rrx)
                .await
                .map_err(|_| ServiceError::Conflict("the measurement timed out".into()))?
                .map_err(|_| ServiceError::Conflict("the measurement job stopped".into()))??;
            Some(rows)
        } else {
            None
        };
        let latest = match fresh {
            Some(r) => r,
            None => ss::latest_latency(&self.store.pg).await?,
        };
        let day = ss::latency_since(&self.store.pg, Utc::now() - Duration::hours(24)).await?;
        Ok(json!({
            "measured_at": latest.first().map(|r| r.measured_at),
            "latest": latest,
            "last_24h": day,
            "note": "Round trips from where the brain runs: RPC getSlot and getHealth, and each sender's ping; endpoints by label, never URL.",
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        outcome: &str,
        why: &str,
        paper_ok: bool,
        paper_out: i64,
        sim_out: Option<i64>,
    ) -> ShadowRow {
        ShadowRow {
            outcome: outcome.into(),
            why: why.into(),
            paper_ok,
            paper_out,
            paper_fees: 1_000,
            sim_out,
            sim_fees: sim_out.map(|_| 1_010),
            out_diff_bps: diff_bps(sim_out, paper_out),
            fees_diff_bps: sim_out.and_then(|_| diff_bps(Some(1_010), 1_000)),
            compute_units: matches!(outcome, "ok" | "failed").then_some(100_000),
            intent_slot: 100,
            sim_slot: matches!(outcome, "ok" | "failed").then_some(104),
            rpc_calls: 2,
            ..Default::default()
        }
    }

    #[test]
    fn diffs_are_bps_of_paper() {
        assert_eq!(diff_bps(Some(10_100), 10_000), Some(100.0));
        assert_eq!(diff_bps(Some(9_950), 10_000), Some(-50.0));
        assert_eq!(diff_bps(None, 10_000), None);
        assert_eq!(diff_bps(Some(5), 0), None);
    }

    #[test]
    fn percentiles_are_nearest_rank() {
        let d = Dist::of(vec![5.0, 1.0, 4.0, 2.0, 3.0, f64::NAN]);
        assert_eq!(d.n, 5);
        assert_eq!((d.p50, d.p90), (Some(3.0), Some(5.0)));
        assert_eq!((d.min, d.max, d.mean), (Some(1.0), Some(5.0), Some(3.0)));
        let ten = Dist::of((1..=10).map(f64::from).collect());
        assert_eq!((ten.p50, ten.p90), (Some(5.0), Some(9.0)));
        assert_eq!(Dist::of(vec![]), Dist::default());
    }

    /// The report's figures on fixed records.
    #[test]
    fn the_agreement_report_on_fixed_records() {
        let rows = vec![
            // Chain gives 1% more, 0.5% less, 2% less, exactly paper.
            row("ok", "", true, 10_000, Some(10_100)),
            row("ok", "", true, 10_000, Some(9_950)),
            row("ok", "", true, 10_000, Some(9_800)),
            row("ok", "", true, 10_000, Some(10_000)),
            // Paper filled, the chain would refuse: a disagreement.
            row("failed", "ExceededSlippage", true, 10_000, None),
            row("failed", "ExceededSlippage", true, 10_000, None),
            // Both failed: agreement.
            row("failed", "custom:6023", false, 0, None),
            row("skipped", "budget", true, 10_000, None),
            row("skipped", "no_holder", true, 10_000, None),
            row("error", "rpc", true, 10_000, None),
        ];
        let r = report(&rows, 24);
        assert_eq!((r.shadowed, r.simulated, r.ok, r.failed), (10, 7, 4, 3));
        assert_eq!(r.success_rate, Some(4.0 / 7.0));
        assert_eq!(r.failures["ExceededSlippage"], 2);
        assert_eq!(r.failures["custom:6023"], 1);
        assert_eq!((r.skipped["budget"], r.skipped["no_holder"]), (1, 1));
        assert_eq!(r.errors["rpc"], 1);
        assert_eq!(r.disagreements, 2);
        // Signed: -200, -50, 0, 100 → p50 -50, p90 100.
        assert_eq!(r.out_diff_bps.n, 4);
        assert_eq!(
            (r.out_diff_bps.p50, r.out_diff_bps.p90),
            (Some(-50.0), Some(100.0))
        );
        assert_eq!(r.out_diff_bps.mean, Some(-37.5));
        // Absolute: 0, 50, 100, 200 → p50 50, p90 200.
        assert_eq!(
            (r.abs_out_diff_bps.p50, r.abs_out_diff_bps.p90),
            (Some(50.0), Some(200.0))
        );
        assert_eq!(r.fees_diff_bps.p50, Some(100.0));
        assert_eq!(
            (r.compute_units.n, r.compute_units.p90),
            (7, Some(100_000.0))
        );
        assert_eq!(r.slot_lag.p50, Some(4.0));
        assert_eq!(r.rpc_calls, 20);
        assert_eq!(r.recent.len(), 10);
        assert_eq!((r.format, r.mode), (FORMAT, "paper"));

        // Nothing simulated: no rate, empty distributions.
        let r = report(&rows[7..], 24);
        assert_eq!((r.simulated, r.success_rate), (0, None));
        assert_eq!(r.out_diff_bps, Dist::default());
    }
}
