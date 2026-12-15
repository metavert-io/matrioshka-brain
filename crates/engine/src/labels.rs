//! Labels from the simulator (Phase 5, 5.9): for every pool a template
//! trades, every `interval_us`, what would entering the template's trade
//! there have netted, after every cost, in the accounting currency?
//!
//! The rows are made by the decision core itself, over the recorded event
//! log: at each sample moment the template's trade is entered through the
//! same router, venue math, network costs, landing model and currency as
//! any paper trade (`Core::force_entry`), and its exits (take-profit,
//! stop-loss, maximum hold, exit rule) run as they would live. Each
//! position's outcome is one row; its features are the pool's as of the
//! sample moment (`available_at <= t_us`), and nothing after its exit
//! reaches it. Our own impact is off (`impact_half_life_us = 0`): each row
//! is one trade on its own, not a stack of thousands.
//!
//! Written as `mb-labels/1` (see `trainer/README.md`): a CSV and a sidecar.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::ops::ControlFlow;
use std::path::Path;

use anyhow::bail;
use mb_contracts::Body;
use mb_contracts::exec::{Currency, FeeBps, PoolParams, Record, Stages};
use mb_contracts::log::segments;
use mb_contracts::policy::Policy;
use mb_features::registry;
use mb_features::replay::{for_each_in, hour_of_segment, start_segment};
use mb_types::{InstrumentId, Ts};
use serde::Serialize;

use crate::core::{Core, CoreConfig, compile};

const HOUR_US: i64 = 3_600_000_000;

pub struct LabelSpec<'a> {
    pub events: &'a Path,
    pub from: Ts,
    pub to: Ts,
    /// The template: its exits, size and slippage limit make the trade;
    /// its instruments selector picks the pools.
    pub template: Policy,
    pub cfg: CoreConfig,
    pub currency: Currency,
    /// Fee calibrations, applied from their time (as `mb sim`).
    pub fees: Vec<PoolParams>,
    pub default_fees: Option<FeeBps>,
    /// One row per pool per this long (10 s by default).
    pub interval_us: i64,
    pub tick_us: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub t_us: Ts,
    pub asset: String,
    pub pool: String,
    pub exit_at_us: Ts,
    pub features: Vec<f64>,
    pub label: u8,
    pub net_return: f64,
    pub outcome: &'static str,
}

#[derive(Debug, Default, Serialize)]
pub struct Labels {
    pub rows: Vec<Row>,
    /// Sampled entries that never filled (not landed, slippage, no
    /// liquidity, stale hop): the trade couldn't be had, so no row.
    pub entries_failed: u64,
    /// Still open at `to`: no outcome yet, no row.
    pub open_at_end: u64,
    /// Closed some other way (kill, written off counts as stop_loss).
    pub other_exits: u64,
}

/// The pool's address and its token's mint, as the rows name them.
type PoolNames = HashMap<InstrumentId, String>;

pub fn label(spec: &LabelSpec<'_>) -> anyhow::Result<Labels> {
    if spec.to <= spec.from {
        bail!("`to` must be after `from`");
    }
    if spec.interval_us <= 0 || spec.tick_us <= 0 {
        bail!("the sample interval and tick must be positive");
    }
    let mut cfg = spec.cfg.clone();
    cfg.landing.impact_half_life_us = 0;
    cfg.landing.no_chasing = false;
    let mut core = Core::new(cfg);
    let mut out: Vec<Record> = vec![];
    core.on_currency(spec.currency, &mut out);
    // The template trades only when told to: its own entry never fires.
    let mut t = spec.template.clone();
    t.entry = "price_usd < 0".into();
    t.valid_from = t.valid_from.min(spec.from);
    t.expires_at = t.expires_at.max(spec.to + 1);
    let hash = *blake3::hash(&t.canonical_bytes()).as_bytes();
    let name = t.name.clone();
    let loaded = compile(t, hash, spec.cfg.models_dir.as_deref())
        .map_err(|e| anyhow::anyhow!("template {name}: {e}"))?;
    core.load_policy(loaded, &mut out);
    let slot = core.slot_of(&name).expect("just loaded");

    let mut fees: Vec<&PoolParams> = spec.fees.iter().collect();
    fees.sort_by_key(|p| p.at);
    let mut next_fee = 0;
    let mut priced: HashSet<InstrumentId> = HashSet::new();
    let mut pools: PoolNames = HashMap::new();
    let mut next_tick = spec.from;
    let mut next_sample = spec.from;
    // Open sample positions: position → (t, pool, features).
    let mut open: BTreeMap<u64, (Ts, InstrumentId, [f64; registry::N])> = BTreeMap::new();
    let mut labels = Labels::default();
    // Entry intents whose fill hasn't come yet: intent → position.
    let mut entry_of: HashMap<u64, u64> = HashMap::new();

    let sample =
        |core: &mut Core,
         out: &mut Vec<Record>,
         open: &mut BTreeMap<u64, (Ts, InstrumentId, [f64; registry::N])>| {
            for id in core.enterable(slot) {
                let Some(f) = core.features_now(id) else {
                    continue;
                };
                if let Some(pos) = core.force_entry(slot, id, out) {
                    open.insert(pos, (core.clock(), id, f));
                }
            }
        };

    let segs = segments(spec.events)?;
    let start = start_segment(&segs, spec.from)?;
    let to_hour = spec.to.div_euclid(HOUR_US);
    for seg in &segs[start..] {
        if hour_of_segment(seg).is_some_and(|h| h > to_hour) {
            break;
        }
        let (_, broke) = for_each_in(seg, |ev| {
            if ev.available_at > spec.to {
                return ControlFlow::Break(());
            }
            if ev.available_at >= spec.from {
                while next_tick <= ev.available_at {
                    core.on_tick(next_tick, &mut out);
                    if next_tick >= next_sample {
                        sample(&mut core, &mut out, &mut open);
                        next_sample += spec.interval_us;
                    }
                    next_tick += spec.tick_us;
                }
            }
            while next_fee < fees.len() && fees[next_fee].at <= ev.available_at {
                core.on_pool_params(fees[next_fee], &mut out);
                priced.insert(fees[next_fee].id);
                next_fee += 1;
            }
            if let Body::Instrument(info) = &ev.body {
                pools.insert(info.def.id, info.def.pool.to_string());
                if let Some(f) = spec.default_fees
                    && info.def.dex == "pumpswap"
                    && priced.insert(info.def.id)
                {
                    core.on_pool_params(
                        &PoolParams {
                            id: info.def.id,
                            fees: f,
                            fees_source: "default".into(),
                            base_supply: 0,
                            at: ev.available_at,
                            sandwich_rate_bps: 0,
                        },
                        &mut out,
                    );
                }
            }
            let at = ev.available_at.max(core.clock());
            core.on_event(&ev, at, Stages::default(), &mut out);
            collect(
                &mut out,
                &mut entry_of,
                &mut open,
                &pools,
                spec.currency,
                &mut labels,
            );
            ControlFlow::Continue(())
        })?;
        if broke {
            break;
        }
    }
    while next_tick <= spec.to {
        core.on_tick(next_tick, &mut out);
        next_tick += spec.tick_us;
    }
    collect(
        &mut out,
        &mut entry_of,
        &mut open,
        &pools,
        spec.currency,
        &mut labels,
    );
    labels.open_at_end = open.len() as u64;
    labels
        .rows
        .sort_by(|a, b| (a.t_us, &a.asset, &a.pool).cmp(&(b.t_us, &b.asset, &b.pool)));
    Ok(labels)
}

/// Turns the records since the last call into rows, and counts sampled
/// entries that failed; then drops them.
fn collect(
    out: &mut Vec<Record>,
    entry_of: &mut HashMap<u64, u64>,
    open: &mut BTreeMap<u64, (Ts, InstrumentId, [f64; registry::N])>,
    pools: &PoolNames,
    currency: Currency,
    labels: &mut Labels,
) {
    for r in out.iter() {
        match r {
            Record::Intent(i) if i.reason == "entry" => {
                entry_of.insert(i.id, i.position);
            }
            Record::Fill(f) => {
                // The entry's position never opened.
                if let Some(pos) = entry_of.remove(&f.intent)
                    && !f.ok
                    && open.remove(&pos).is_some()
                {
                    labels.entries_failed += 1;
                }
            }
            Record::Outcome(o) => {
                let Some((t, id, f)) = open.remove(&o.position) else {
                    continue;
                };
                let outcome = match o.exit_reason.as_str() {
                    "take_profit" => "take_profit",
                    "stop_loss" | "written_off" => "stop_loss",
                    "max_hold" => "timeout",
                    "rule" => "rule",
                    _ => {
                        labels.other_exits += 1;
                        continue;
                    }
                };
                let net = match currency {
                    Currency::Sol => o.pnl_quote as f64 / o.quote_in.max(1) as f64,
                    Currency::Usdc => o.pnl_usdc as f64 / o.usdc_in.max(1) as f64,
                };
                labels.rows.push(Row {
                    t_us: t,
                    asset: o.asset.to_string(),
                    pool: pools.get(&id).cloned().unwrap_or_else(|| id.0.to_string()),
                    exit_at_us: o.closed_at,
                    features: f.to_vec(),
                    label: (net > 0.0) as u8,
                    net_return: net,
                    outcome,
                });
            }
            _ => {}
        }
    }
    out.clear();
}

/// The rows as `mb-labels/1` CSV (columns in the order the trainer reads).
pub fn write_csv(labels: &Labels, w: &mut impl Write) -> std::io::Result<()> {
    let mut head = vec!["t_us", "asset", "pool", "exit_at_us"];
    head.extend(registry::FEATURES.iter().map(|f| f.name));
    head.extend(["label", "net_return", "outcome"]);
    writeln!(w, "{}", head.join(","))?;
    for r in &labels.rows {
        write!(w, "{},{},{},{}", r.t_us, r.asset, r.pool, r.exit_at_us)?;
        for x in &r.features {
            if x.is_finite() {
                write!(w, ",{x}")?;
            } else {
                write!(w, ",")?;
            }
        }
        writeln!(w, ",{},{},{}", r.label, r.net_return, r.outcome)?;
    }
    Ok(())
}

/// The `mb-labels/1` sidecar.
pub fn meta(labels: &Labels, spec: &LabelSpec<'_>) -> serde_json::Value {
    let template_hash = *blake3::hash(&spec.template.canonical_bytes()).as_bytes();
    serde_json::json!({
        "format": "mb-labels/1",
        "feature_set": registry::SET_NAME,
        "registry_hash": registry::hash_hex(),
        "template": spec.template.name,
        "template_policy_hash": mb_contracts::hex32::encode(&template_hash),
        "accounting_currency": match spec.currency { Currency::Sol => "SOL", Currency::Usdc => "USDC" },
        // The template's maximum hold, or longer: a timeout exit still
        // takes its landing delay. The trainer embargoes by this.
        "max_hold_us": labels
            .rows
            .iter()
            .map(|r| r.exit_at_us - r.t_us)
            .fold(spec.template.exit.max_hold_s as i64 * 1_000_000, i64::max)
            .saturating_add(999_999)
            / 1_000_000
            * 1_000_000,
        "sample_interval_us": spec.interval_us,
        "from_us": spec.from,
        "to_us": spec.to,
        "rows": labels.rows.len(),
        "features": registry::FEATURES.iter().map(|f| f.name).collect::<Vec<_>>(),
        "note": format!(
            "{} sampled entries failed to fill, {} still open at the end, {} closed otherwise: no rows for them",
            labels.entries_failed, labels.open_at_end, labels.other_exits
        ),
    })
}

#[cfg(test)]
#[path = "labels_tests.rs"]
mod tests;
