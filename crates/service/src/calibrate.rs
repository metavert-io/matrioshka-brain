//! Calibration trades (Phase 6, 6.10): a few tiny real round trips, each
//! with a paper twin decided at the same moment, so the simulator's
//! landing and cost models can be measured instead of assumed.
//!
//! `calibrate_live` (owner) refuses unless the gates pass: live trading is
//! on in the engine with a mandate, shadow mode agrees with paper, and the
//! devnet run is recorded. It loads two policies on the chosen pools: a
//! live one and its paper twin, identical but for the mode. They measure
//! execution, not edge: a 60 s maximum hold, so most round trips time out.
//!
//! `calibration_ledger` pairs each live trade with its twin's; `fit` turns
//! the ledger into a landing and cost model the engine can load
//! (`MB_LANDING_JSON`, `MB_COSTS_JSON`) in place of the pessimistic ones.

use chrono::{Duration, Utc};
use mb_contracts::exec::{CostModel, LandingModel};
use mb_contracts::policy::*;
use mb_types::InstrumentId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row as _;

use crate::{Caller, Result, Service, ServiceError};

/// Shadow simulations needed in the last day, and the success they need.
pub const SHADOW_MIN: u64 = 20;
pub const SHADOW_SUCCESS: f64 = 0.9;
/// The setting that records the devnet run (a transaction signature).
pub const DEVNET_SETTING: &str = "calibration.devnet_signature";

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalibrateIn {
    /// Instrument ids of the pools to trade (the router may still pick a
    /// sibling pool of the same token).
    pub pools: Vec<u32>,
    #[serde(default = "trades_default")]
    pub trades: u32,
    #[serde(default = "size_default")]
    pub size_sol: f64,
    #[serde(default = "hours_default")]
    pub hours: f64,
    /// Without it nothing loads: the gates and the policies are returned.
    #[serde(default)]
    pub confirm: bool,
}

fn trades_default() -> u32 {
    40
}
fn size_default() -> f64 {
    0.02
}
fn hours_default() -> f64 {
    24.0
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Gate {
    pub gate: &'static str,
    pub pass: bool,
    pub detail: String,
}

/// The live policy and its paper twin for `c`, valid from `now_us`.
pub fn policies(c: &CalibrateIn, tag: &str, now_us: i64) -> (Policy, Policy) {
    let per_hour = ((c.trades as f64 / c.hours.max(1.0)).ceil() as u32).max(1);
    let base = |name: String, mode: Mode| {
        Policy {
        contract: POLICY_CONTRACT,
        name,
        version: 1,
        description: "Calibration: tiny round trips to measure execution (landing, fees, slippage), live against a paper twin".into(),
        mode,
        instruments: Selector::Ids(c.pools.iter().map(|p| InstrumentId(*p)).collect()),
        model: None,
        entry: "price_usd > 0 and quote_reserve_usd > 20000".into(),
        exit: Exit {
            take_profit_pct: 15.0,
            stop_loss_pct: 10.0,
            max_hold_s: 60,
            rule: String::new(),
        },
        size: Sizing {
            quote_per_trade: c.size_sol,
        },
        limits: Limits {
            max_positions: 1,
            max_notional_quote: c.size_sol,
            max_entries_per_hour: per_hour,
            max_slippage_bps: 300,
            min_liquidity_quote: 20.0,
            daily_loss_quote: (c.size_sol * 5.0).max(0.05),
        },
        invalidations: Invalidations {
            max_ref_gap_pct: 0.0,
            reserve_drop_pct: 30.0,
            reserve_drop_window_s: 60,
            rules: vec![],
        },
        latency_budget_ms: 1500,
        valid_from: now_us,
        expires_at: now_us + (c.hours * 3600.0 * 1e6) as i64,
    }
    };
    (
        base(format!("calibration-live-{tag}"), Mode::Live),
        base(format!("calibration-paper-{tag}"), Mode::Paper),
    )
}

/// The gates, from what the brain knows now. Pure: the inputs are passed.
pub fn gates(
    live: Option<&mb_contracts::LiveExecStats>,
    shadow_simulated: u64,
    shadow_success: f64,
    devnet_signature: Option<&str>,
) -> Vec<Gate> {
    let live_ok = live.is_some_and(|l| l.state == "ok");
    vec![
        Gate {
            gate: "live",
            pass: live_ok,
            detail: match live {
                Some(_) if live_ok => "the engine trades live, with a signer and a mandate".into(),
                Some(l) => format!("the live executor is {}: {}", l.state, l.detail),
                None => "the engine reports no live executor (MB_LIVE=1, a signer and a mandate are needed)".into(),
            },
        },
        Gate {
            gate: "shadow",
            pass: shadow_simulated >= SHADOW_MIN && shadow_success >= SHADOW_SUCCESS,
            detail: format!(
                "{shadow_simulated} paper decisions simulated on mainnet in the last day, {:.0}% would succeed (need {SHADOW_MIN} and {:.0}%)",
                shadow_success * 100.0,
                SHADOW_SUCCESS * 100.0
            ),
        },
        Gate {
            gate: "devnet",
            pass: devnet_signature.is_some_and(|s| !s.is_empty()),
            detail: match devnet_signature {
                Some(s) if !s.is_empty() => format!("devnet run recorded: {s}"),
                _ => format!("no devnet run recorded (setting {DEVNET_SETTING})"),
            },
        },
    ]
}

/// A calibration pool's token: what the live policy buys and must be able
/// to sell.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct PoolToken {
    pub pool: u32,
    pub mint: String,
    pub symbol: Option<String>,
}

/// The tokens gate: in Swig mode the role must have a limit for every token
/// the calibration buys, or Swig refuses to let it leave the wallet and the
/// position can't be sold. In direct mode the session key holds the tokens
/// and there is nothing to list. Returns the gate and the tokens still to
/// add to the mandate's per-token list.
pub fn tokens_gate(
    signer: std::result::Result<&mb_swig::mandate::Mandate, &str>,
    pools: &[u32],
    known: &[PoolToken],
) -> (Gate, Vec<PoolToken>) {
    let unknown: Vec<u32> = pools
        .iter()
        .copied()
        .filter(|p| !known.iter().any(|k| k.pool == *p))
        .collect();
    if !unknown.is_empty() {
        let list: Vec<String> = unknown.iter().map(|p| p.to_string()).collect();
        return (
            Gate {
                gate: "tokens",
                pass: false,
                detail: format!("the brain doesn't know pool(s) {}", list.join(", ")),
            },
            vec![],
        );
    }
    let m = match signer {
        Ok(m) => m,
        Err(why) => {
            return (
                Gate {
                    gate: "tokens",
                    pass: false,
                    detail: format!("the signer's mandate can't be read: {why}"),
                },
                vec![],
            );
        }
    };
    if m.mode == mb_swig::mandate::Mode::Direct {
        return (
            Gate {
                gate: "tokens",
                pass: true,
                detail: "direct mode: the session key holds the tokens, no Swig limits to list"
                    .into(),
            },
            vec![],
        );
    }
    let mut missing: Vec<PoolToken> = vec![];
    for k in known.iter().filter(|k| pools.contains(&k.pool)) {
        let listed = k
            .mint
            .parse::<mb_chain::Address>()
            .ok()
            .is_some_and(|a| m.quote(&a).is_some());
        if !listed && !missing.iter().any(|x| x.mint == k.mint) {
            missing.push(k.clone());
        }
    }
    let gate = if missing.is_empty() {
        Gate {
            gate: "tokens",
            pass: true,
            detail: "the mandate has a limit for every calibration token, so each can be sold"
                .into(),
        }
    } else {
        let names: Vec<String> = missing
            .iter()
            .map(|t| match &t.symbol {
                Some(s) => format!("{s} ({})", t.mint),
                None => t.mint.clone(),
            })
            .collect();
        Gate {
            gate: "tokens",
            pass: false,
            detail: format!(
                "Swig won't let these leave the wallet, so they couldn't be sold: add each to the mandate's per-token list in the Live view (its whole supply is a safe amount: the wallet only holds what the SOL limit bought): {}",
                names.join(", ")
            ),
        }
    };
    (gate, missing)
}

/// One live trade beside its paper twin.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Pair {
    pub decided_at: i64,
    pub pool: Option<i32>,
    pub live: Leg,
    pub paper: Leg,
    /// Live P&L less paper P&L, lamports (negative: reality cost more).
    pub shortfall_lamports: Option<i64>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Leg {
    pub entry_ok: Option<bool>,
    pub failure: Option<String>,
    /// Decision to fill, µs (the entry).
    pub landing_us: Option<i64>,
    pub slippage_bps: Option<f64>,
    pub network_lamports: Option<i64>,
    pub pnl_lamports: Option<i64>,
    pub exit_reason: Option<String>,
}

/// A journal row as the ledger reads it.
#[derive(Clone, Debug)]
pub struct Row {
    pub kind: String,
    pub policy: Option<String>,
    pub instrument: Option<i32>,
    pub record: Value,
}

/// Pairs live entries with their paper twins' (same decision time and
/// pool), with each side's fill and outcome. Pure.
pub fn pair(rows: &[Row]) -> Vec<Pair> {
    use std::collections::HashMap;
    let side = |p: &Option<String>| -> Option<bool> {
        let p = p.as_deref()?;
        if p.starts_with("calibration-live-") {
            Some(true)
        } else if p.starts_with("calibration-paper-") {
            Some(false)
        } else {
            None
        }
    };
    // Entry intents: id → (live?, decided_at, pool, position).
    let mut entries: HashMap<i64, (bool, i64, Option<i32>, i64)> = HashMap::new();
    for r in rows.iter().filter(|r| r.kind == "intent") {
        let Some(live) = side(&r.policy) else {
            continue;
        };
        if r.record["reason"] != "entry" {
            continue;
        }
        let id = r.record["id"].as_i64().unwrap_or(-1);
        let at = r.record["stages"]["decided_at"].as_i64().unwrap_or(0);
        let pos = r.record["position"].as_i64().unwrap_or(-1);
        entries.insert(id, (live, at, r.instrument, pos));
    }
    let mut legs: HashMap<i64, Leg> = HashMap::new(); // by position
    // (decided_at, pool) → (live position, paper position).
    type Twins = (Option<i64>, Option<i64>);
    let mut keyed: HashMap<(i64, Option<i32>), Twins> = HashMap::new();
    for (id, (live, at, pool, pos)) in &entries {
        let _ = id;
        let k = keyed.entry((*at, *pool)).or_default();
        if *live {
            k.0 = Some(*pos);
        } else {
            k.1 = Some(*pos);
        }
        legs.entry(*pos).or_default();
    }
    for r in rows.iter().filter(|r| r.kind == "fill") {
        let intent = r.record["intent"].as_i64().unwrap_or(-1);
        let Some((_, at, _, pos)) = entries.get(&intent) else {
            continue;
        };
        let l = legs.entry(*pos).or_default();
        let ok = r.record["ok"].as_bool();
        l.entry_ok = ok;
        if ok == Some(false) {
            l.failure = r.record["failure"].as_str().map(String::from);
        }
        l.landing_us = r.record["filled_at"].as_i64().map(|f| f - at);
        l.slippage_bps = r.record["slippage_bps"].as_f64();
    }
    for r in rows.iter().filter(|r| r.kind == "outcome") {
        let pos = r.record["position"].as_i64().unwrap_or(-1);
        if let Some(l) = legs.get_mut(&pos) {
            l.pnl_lamports = r.record["pnl_quote"].as_i64();
            l.network_lamports = r.record["network_quote"].as_i64();
            l.exit_reason = r.record["exit_reason"].as_str().map(String::from);
        }
    }
    let mut out: Vec<Pair> = keyed
        .into_iter()
        .filter_map(|((at, pool), (lp, pp))| {
            let live = legs.get(&lp?).cloned().unwrap_or_default();
            let paper = pp.and_then(|p| legs.get(&p).cloned()).unwrap_or_default();
            let shortfall = live
                .pnl_lamports
                .zip(paper.pnl_lamports)
                .map(|(a, b)| a - b);
            Some(Pair {
                decided_at: at,
                pool,
                live,
                paper,
                shortfall_lamports: shortfall,
            })
        })
        .collect();
    out.sort_by_key(|p| p.decided_at);
    out
}

fn pctl(v: &mut [i64], p: f64) -> Option<i64> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    Some(v[((v.len() - 1) as f64 * p).round() as usize])
}

/// The landing and cost models the ledger supports. Delay quantiles come
/// from live entries that filled; the never-landed share from live entries
/// that didn't land; network costs from closed live trades. Where there is
/// too little data a field keeps the pessimistic default.
pub fn fit(pairs: &[Pair]) -> (LandingModel, CostModel, Value) {
    let mut landing = LandingModel::PESSIMISTIC;
    let costs = CostModel::PESSIMISTIC;
    let mut delays: Vec<i64> = pairs
        .iter()
        .filter(|p| p.live.entry_ok == Some(true))
        .filter_map(|p| p.live.landing_us)
        .collect();
    // Entries that went out: one never sent (no signature) says nothing
    // about landing.
    let not_sent = pairs
        .iter()
        .filter(|p| p.live.failure.as_deref() == Some("not_sent"))
        .count();
    let attempted = pairs.iter().filter(|p| p.live.entry_ok.is_some()).count() - not_sent;
    let not_landed = pairs
        .iter()
        .filter(|p| p.live.failure.as_deref() == Some("not_landed"))
        .count();
    let n = delays.len();
    if n >= 10 {
        landing.delay_us = [
            pctl(&mut delays, 0.10).unwrap(),
            pctl(&mut delays, 0.50).unwrap(),
            pctl(&mut delays, 0.90).unwrap(),
            pctl(&mut delays, 0.99).unwrap(),
        ];
    }
    if attempted >= 10 {
        landing.fail_bps = (not_landed as f64 / attempted as f64 * 1e4).round() as u32;
    }
    let shortfalls: Vec<i64> = pairs.iter().filter_map(|p| p.shortfall_lamports).collect();
    let mean_shortfall = (!shortfalls.is_empty())
        .then(|| shortfalls.iter().sum::<i64>() as f64 / shortfalls.len() as f64);
    let note = json!({
        "live_entries_filled": n,
        "live_entries_attempted": attempted,
        "not_landed": not_landed,
        "not_sent": not_sent,
        "delay_quantiles_from_data": n >= 10,
        "fail_rate_from_data": attempted >= 10,
        "mean_shortfall_lamports": mean_shortfall,
        "costs": "network costs stay at the pessimistic defaults until per-transaction fees are broken out by the executor",
    });
    (landing, costs, note)
}

/// A calibration request without the words an agent or the owner may add
/// for the record (`reason`, `why`), which [`CalibrateIn`] doesn't take.
pub fn without_reason(body: &Value) -> Value {
    let mut body = body.clone();
    if let Some(o) = body.as_object_mut() {
        o.remove("reason");
        o.remove("why");
    }
    body
}

/// The request's own limits: pools, trades > 0, at most 0.1 SOL a trade.
pub fn check_input(c: &CalibrateIn) -> Result<()> {
    if c.pools.is_empty()
        || c.trades == 0
        || !(c.size_sol > 0.0 && c.size_sol <= 0.1)
        || !(c.hours.is_finite() && c.hours > 0.0)
    {
        return Err(ServiceError::BadRequest(
            "calibration: give pools, trades > 0, a size up to 0.1 SOL and hours > 0".into(),
        ));
    }
    Ok(())
}

impl Service {
    /// Calibration trades (owner): the gates, and with `confirm` and every
    /// gate passing, the live policy and its paper twin loaded.
    pub async fn calibrate_live(&self, caller: Caller, body: Value) -> Result<Value> {
        if caller != Caller::Owner {
            return Err(ServiceError::Forbidden);
        }
        let c: CalibrateIn = serde_json::from_value(body)
            .map_err(|e| ServiceError::BadRequest(format!("calibration: {e}")))?;
        check_input(&c)?;
        let mut g = self.current_gates().await?;
        let known: Vec<PoolToken> = mb_store::universe::pools(&self.store.pg)
            .await?
            .into_iter()
            .filter(|p| c.pools.contains(&(p.instrument_id as u32)))
            .map(|p| PoolToken {
                pool: p.instrument_id as u32,
                mint: p.base_mint,
                symbol: p.symbol,
            })
            .collect();
        let signer = self.signer_mandate().await;
        let (tg, missing) = tokens_gate(signer.as_ref().map_err(|e| e.as_str()), &c.pools, &known);
        g.push(tg);
        let tag = format!("{:x}", Utc::now().timestamp() & 0xffff_ffff);
        let (lp, pp) = policies(&c, &tag, mb_types::now_us());
        let all_pass = g.iter().all(|x| x.pass);
        let mut v = json!({
            "gates": g,
            "token_limits_to_add": missing,
            "policies": [&lp, &pp],
            "loaded": false,
            "note": "Real money: each live trade has a paper twin decided at the same moment; see GET /api/calibration.",
        });
        if !all_pass || !c.confirm {
            v["why_not"] = json!(if all_pass {
                "add confirm: true to start"
            } else {
                "a gate hasn't passed"
            });
            return Ok(v);
        }
        // The twin first, so no live trade runs without its paper twin.
        self.load_checked(pp).await?;
        self.load_checked(lp).await?;
        v["loaded"] = json!(true);
        Ok(v)
    }

    /// The gates as they stand now: live trading, shadow mode's agreement
    /// over the last day, the recorded devnet run.
    async fn current_gates(&self) -> Result<Vec<Gate>> {
        let live = self
            .status
            .read()
            .unwrap()
            .engine
            .stats
            .as_ref()
            .map(|s| s.live.clone());
        let shadow = self.shadow_report(Some(24)).await?;
        let simulated = shadow["simulated"].as_u64().unwrap_or(0);
        let success = shadow["success_rate"].as_f64().unwrap_or(0.0);
        let st = crate::settings::load(&self.store.pg).await?;
        let devnet = st.get(DEVNET_SETTING).as_str().map(String::from);
        Ok(gates(live.as_ref(), simulated, success, devnet.as_deref()))
    }

    /// The gates alone (read-only, like the ledger): what must pass before
    /// the owner can start the calibration trades. Loads nothing.
    pub async fn calibration_gates(&self) -> Result<Value> {
        let g = self.current_gates().await?;
        Ok(json!({
            "all_pass": g.iter().all(|x| x.pass),
            "gates": g,
            "note": "Starting the calibration trades is the owner's (POST /api/calibrate with confirm, or mb calibrate live).",
        }))
    }

    /// The calibration ledger: every live trade beside its paper twin, a
    /// summary, and the models the data supports so far.
    pub async fn calibration_ledger(&self, hours: Option<i64>) -> Result<Value> {
        let since = Utc::now() - Duration::hours(hours.unwrap_or(24 * 14).clamp(1, 24 * 90));
        let rows: Vec<Row> = sqlx::query(
            "SELECT kind, policy, instrument, record FROM journal
             WHERE at >= $1 AND kind IN ('intent', 'fill', 'outcome')
               AND (policy LIKE 'calibration-live-%' OR policy LIKE 'calibration-paper-%')
             ORDER BY seq",
        )
        .bind(since)
        .fetch_all(&self.store.pg)
        .await
        .map_err(anyhow::Error::from)?
        .into_iter()
        .map(|r| Row {
            kind: r.get("kind"),
            policy: r.get("policy"),
            instrument: r.get("instrument"),
            record: r.get("record"),
        })
        .collect();
        let pairs = pair(&rows);
        let (landing, costs, note) = fit(&pairs);
        Ok(json!({
            "format": "mb-calibration/1",
            "basis": "live",
            "trades": pairs.len(),
            "pairs": pairs,
            "fit": {"landing": landing, "costs": costs, "note": note},
            "load_with": "MB_LANDING_JSON='<fit.landing>' MB_COSTS_JSON='<fit.costs>' on the engine",
        }))
    }
}

#[cfg(test)]
#[path = "calibrate_tests.rs"]
mod tests;
