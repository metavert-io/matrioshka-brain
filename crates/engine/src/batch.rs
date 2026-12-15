//! `mb sim batch` (Phase 5.11): one replay of the event log feeds many
//! policy variants, each in its own core, in parallel.
//!
//! The log is read once, in chunks; each chunk is shared by every variant.
//! Variants are split into contiguous groups, one per thread, and each
//! variant sees every event in log order, so a variant's result is exactly
//! what [`crate::sim::simulate`] gives for it alone (the same code runs
//! both), whatever the thread count.

use std::collections::BTreeMap;
use std::ops::ControlFlow;
use std::path::Path;

use anyhow::bail;
use mb_contracts::Event;
use mb_contracts::exec::{Currency, FeeBps, PoolParams, Record};
use mb_contracts::policy::Policy;
use mb_types::Ts;
use serde::Serialize;

use crate::core::CoreConfig;
use crate::sim::{Conditions, REPLAY_CHUNK, Run, SimReport, Window, compile_for_range, replay};

/// One variant: the policies it runs together, named and with the
/// parameters that made it (for the caller's bookkeeping; the simulator
/// reads only the policies), under its own execution conditions (default:
/// the batch's).
#[derive(Clone, Debug)]
pub struct Variant {
    pub id: String,
    pub params: BTreeMap<String, f64>,
    pub policies: Vec<Policy>,
    pub conditions: Conditions,
}

impl Variant {
    /// A variant under the batch's own conditions.
    pub fn new(
        id: impl Into<String>,
        params: BTreeMap<String, f64>,
        policies: Vec<Policy>,
    ) -> Self {
        Variant {
            id: id.into(),
            params,
            policies,
            conditions: Conditions::default(),
        }
    }
}

pub struct BatchSpec<'a> {
    pub events: &'a Path,
    pub from: Ts,
    pub to: Ts,
    pub variants: Vec<Variant>,
    pub cfg: CoreConfig,
    pub fees: Vec<PoolParams>,
    pub default_fees: Option<FeeBps>,
    pub tick_us: i64,
    /// Worker threads (at least 1; more than the variants is wasted).
    pub threads: usize,
    /// Keep each run's records in its report (`SimReport::records`);
    /// otherwise they are dropped once tallied.
    pub keep_records: bool,
}

#[derive(Debug, Serialize)]
pub struct VariantResult {
    pub id: String,
    pub params: BTreeMap<String, f64>,
    /// The figures `mb sim` reports for this variant alone.
    #[serde(flatten)]
    pub report: SimReport,
    /// Each closed trade's net P&L, SOL, in the order they closed.
    pub trade_pnl_sol: Vec<f64>,
    /// The same in USDC, for a run judged in USDC (empty otherwise).
    pub trade_pnl_usdc: Vec<f64>,
}

impl VariantResult {
    /// Each closed trade's net P&L in `currency`.
    pub fn trade_pnls(&self, currency: Currency) -> &[f64] {
        match currency {
            Currency::Sol => &self.trade_pnl_sol,
            Currency::Usdc => &self.trade_pnl_usdc,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct BatchReport {
    pub from: Ts,
    pub to: Ts,
    pub events_read: u64,
    pub results: Vec<VariantResult>,
}

/// The threads to use when the caller doesn't say.
pub fn default_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// Runs every variant over `[from, to]` of the event log in one pass.
/// Fails before reading anything if a variant's policies don't compile.
pub fn simulate_batch(spec: &BatchSpec<'_>) -> anyhow::Result<BatchReport> {
    if spec.to <= spec.from {
        bail!("`to` must be after `from`");
    }
    if spec.variants.is_empty() {
        bail!("no variants");
    }
    let w = Window {
        from: spec.from,
        to: spec.to,
        cfg: &spec.cfg,
        fees: &spec.fees,
        default_fees: spec.default_fees,
        tick_us: spec.tick_us,
    };
    for v in &spec.variants {
        compile_for_range(&v.policies, &w).map_err(|e| anyhow::anyhow!("variant {}: {e}", v.id))?;
    }
    let mut runs: Vec<Run<'_>> = spec
        .variants
        .iter()
        .map(|v| Run::new(&w, &v.policies, &v.conditions))
        .collect();
    let threads = spec.threads.clamp(1, runs.len());
    let per = runs.len().div_ceil(threads);
    let read = replay(spec.events, spec.from, spec.to, REPLAY_CHUNK, |evs| {
        feed_all(&mut runs, evs, per);
        ControlFlow::Continue(())
    })?;
    let mut results = Vec::with_capacity(runs.len());
    for (run, v) in runs.into_iter().zip(&spec.variants) {
        let mut report = run
            .finish(read)
            .map_err(|e| anyhow::anyhow!("variant {}: {e}", v.id))?;
        let trade_pnl_sol = trade_pnls(&report.records);
        let trade_pnl_usdc = if v.conditions.currency == Currency::Usdc {
            trade_pnls_in(&report.records, Currency::Usdc)
        } else {
            vec![]
        };
        if !spec.keep_records {
            report.records = vec![];
        }
        results.push(VariantResult {
            id: v.id.clone(),
            params: v.params.clone(),
            report,
            trade_pnl_sol,
            trade_pnl_usdc,
        });
    }
    Ok(BatchReport {
        from: spec.from,
        to: spec.to,
        events_read: read,
        results,
    })
}

/// Each run takes the chunk in order; groups of `per` runs go to their own
/// thread.
fn feed_all(runs: &mut [Run<'_>], evs: &[Event], per: usize) {
    if runs.len() <= per {
        for r in runs.iter_mut() {
            for ev in evs {
                r.feed(ev);
            }
        }
        return;
    }
    std::thread::scope(|s| {
        for group in runs.chunks_mut(per) {
            s.spawn(move || {
                for r in group {
                    for ev in evs {
                        r.feed(ev);
                    }
                }
            });
        }
    });
}

/// Each closed trade's net P&L in SOL, in record order.
pub fn trade_pnls(records: &[Record]) -> Vec<f64> {
    trade_pnls_in(records, Currency::Sol)
}

/// Each closed trade's net P&L in `currency` (SOL, or USDC from a USDC-mode
/// run's hop legs), in record order.
pub fn trade_pnls_in(records: &[Record], currency: Currency) -> Vec<f64> {
    records
        .iter()
        .filter_map(|r| match r {
            Record::Outcome(o) => Some(match currency {
                Currency::Sol => o.pnl_quote as f64 / 1e9,
                Currency::Usdc => o.pnl_usdc as f64 / 1e6,
            }),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
#[path = "batch_tests.rs"]
mod tests;
