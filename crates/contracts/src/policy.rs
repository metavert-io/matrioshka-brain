//! Policy contract v1: what System 2 hands System 1 to trade. A policy is
//! authored as JSON (or TOML) by the owner or the brain, content-hashed,
//! stored by the brain and sent to the engine in a `ToEngine::Policy` frame.
//!
//! Conditions are expressions in the rules language (`mb-models::expr`) over
//! feature names, plus the engine's own position variables for exits
//! (`pnl_pct`, `held_s`). Nothing in a policy can make the engine wait on the
//! network: a policy whose latency budget allows a quote round trip may ask
//! for the Jupiter guard, which then runs off the decision thread.

use mb_types::{InstrumentId, Ts};
use serde::{Deserialize, Serialize};

pub const POLICY_CONTRACT: u16 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Policy {
    /// Always [`POLICY_CONTRACT`] for this shape.
    pub contract: u16,
    /// Stable name; a new version of a policy keeps its name.
    pub name: String,
    pub version: u32,
    pub description: String,
    pub mode: Mode,
    pub instruments: Selector,
    /// A model artifact (its content hash, hex) whose score the entry
    /// condition can read as `score`. `None`: rules only.
    pub model: Option<String>,
    /// Enter when this holds (and every check passes).
    pub entry: String,
    pub exit: Exit,
    pub size: Sizing,
    pub limits: Limits,
    pub invalidations: Invalidations,
    /// Time from seeing the chain to acting that this policy can afford, in
    /// ms. Data older than this refuses entries (S5); a quote guard is used
    /// only when the budget allows a round trip (S4).
    pub latency_budget_ms: u64,
    /// The policy is inactive before `valid_from` and expires at `expires_at`
    /// (µs since the epoch).
    pub valid_from: Ts,
    pub expires_at: Ts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Simulated fills against live reserves.
    Paper,
    /// Real transactions, signed within the owner's on-chain mandate
    /// (Phase 6). Appended, so paper policies encode as before. The engine
    /// loads a live policy only when live trading is enabled.
    Live,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Selector {
    /// These instruments only.
    Ids(Vec<InstrumentId>),
    /// Every instrument the brain has in this tier (e.g. "hot") with a live
    /// Solana feed.
    Tier(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Exit {
    /// Take profit when the position is up this much (percent, e.g. 15.0).
    pub take_profit_pct: f64,
    /// Stop when down this much (percent, positive, e.g. 8.0).
    pub stop_loss_pct: f64,
    /// Close after this long regardless (seconds).
    pub max_hold_s: u64,
    /// An extra exit condition (rules language); empty for none.
    pub rule: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sizing {
    /// Quote (SOL) spent per entry, fees included.
    pub quote_per_trade: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    pub max_positions: u32,
    /// Total quote at risk across this policy's open positions.
    pub max_notional_quote: f64,
    pub max_entries_per_hour: u32,
    /// Entries only: refuse (or fail a paper fill) when the price moves more
    /// than this from the decision's expected price. Exits are not limited by
    /// it, on purpose: an exit must land, so a paper exit fills at whatever
    /// the pool gives and a live exit is bounded only by its exit floor.
    pub max_slippage_bps: u32,
    /// Minimum real quote in the pool (SOL, vault only), so exits stay
    /// possible.
    pub min_liquidity_quote: f64,
    /// Stop entering for the UTC day once realized losses reach this.
    pub daily_loss_quote: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Invalidations {
    /// Pool price vs the CoinGecko reference: suspend the instrument's
    /// entries past this gap (percent). 0 disables.
    pub max_ref_gap_pct: f64,
    /// The "drained pool" check: quote reserves falling by more than this
    /// percent within `reserve_drop_window_s` blocks the instrument.
    pub reserve_drop_pct: f64,
    pub reserve_drop_window_s: u64,
    /// Suspend the whole policy when any of these holds (rules language).
    pub rules: Vec<String>,
}

impl Policy {
    /// Content hash: blake3 of the canonical postcard encoding. Two equal
    /// policies have the same hash whatever file they came from.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("policy encodes")
    }

    /// Structural checks; expressions are checked when compiled.
    pub fn validate(&self) -> Result<(), String> {
        let bad = |m: &str| Err(m.to_string());
        if self.contract != POLICY_CONTRACT {
            return Err(format!(
                "policy contract {} (this build reads {POLICY_CONTRACT})",
                self.contract
            ));
        }
        if self.name.is_empty()
            || !self
                .name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return bad("name: letters, digits, '-' and '_' only");
        }
        if self.entry.trim().is_empty() {
            return bad("entry condition is empty");
        }
        let pos = |x: f64| x.is_finite() && x > 0.0;
        // False for NaN, unlike `x < 0.0`.
        let nonneg = |x: f64| x >= 0.0;
        if !pos(self.size.quote_per_trade) {
            return bad("size.quote_per_trade must be > 0");
        }
        if !pos(self.exit.take_profit_pct) || !pos(self.exit.stop_loss_pct) {
            return bad("exit take_profit_pct and stop_loss_pct must be > 0");
        }
        if self.exit.stop_loss_pct >= 100.0 {
            return bad("exit.stop_loss_pct must be < 100");
        }
        if self.exit.max_hold_s == 0 {
            return bad("exit.max_hold_s must be > 0");
        }
        let l = &self.limits;
        if l.max_positions == 0 || l.max_entries_per_hour == 0 {
            return bad("limits: max_positions and max_entries_per_hour must be > 0");
        }
        if !pos(l.max_notional_quote) || !pos(l.daily_loss_quote) {
            return bad("limits: max_notional_quote and daily_loss_quote must be > 0");
        }
        if l.max_notional_quote < self.size.quote_per_trade {
            return bad("limits.max_notional_quote is below one trade");
        }
        if l.max_slippage_bps == 0 || l.max_slippage_bps > 5_000 {
            return bad("limits.max_slippage_bps must be 1..=5000");
        }
        if !nonneg(l.min_liquidity_quote) {
            return bad("limits.min_liquidity_quote must be >= 0");
        }
        let i = &self.invalidations;
        if !nonneg(i.max_ref_gap_pct) || !nonneg(i.reserve_drop_pct) {
            return bad("invalidations: percentages must be >= 0");
        }
        if i.reserve_drop_pct > 0.0 && i.reserve_drop_window_s == 0 {
            return bad("invalidations.reserve_drop_window_s must be > 0");
        }
        if self.latency_budget_ms == 0 {
            return bad("latency_budget_ms must be > 0");
        }
        if self.expires_at <= self.valid_from {
            return bad("expires_at must be after valid_from");
        }
        if let Selector::Ids(v) = &self.instruments
            && v.is_empty()
        {
            return bad("instruments: no ids");
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn sample() -> Policy {
    Policy {
        contract: POLICY_CONTRACT,
        name: "hot-momentum".into(),
        version: 1,
        description: "Momentum on hot pools".into(),
        mode: Mode::Paper,
        instruments: Selector::Tier("hot".into()),
        model: None,
        entry: "ret_5m > 0.03 and buy_share_5m > 0.6".into(),
        exit: Exit {
            take_profit_pct: 15.0,
            stop_loss_pct: 8.0,
            max_hold_s: 1200,
            rule: String::new(),
        },
        size: Sizing {
            quote_per_trade: 0.5,
        },
        limits: Limits {
            max_positions: 3,
            max_notional_quote: 1.5,
            max_entries_per_hour: 6,
            max_slippage_bps: 300,
            min_liquidity_quote: 20.0,
            daily_loss_quote: 1.0,
        },
        invalidations: Invalidations {
            max_ref_gap_pct: 5.0,
            reserve_drop_pct: 30.0,
            reserve_drop_window_s: 60,
            rules: vec![],
        },
        latency_budget_ms: 1500,
        valid_from: 0,
        expires_at: i64::MAX,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_validates_and_round_trips_json() {
        let p = sample();
        p.validate().unwrap();
        let j = serde_json::to_string_pretty(&p).unwrap();
        let back: Policy = serde_json::from_str(&j).unwrap();
        assert_eq!(back, p);
        assert_eq!(back.canonical_bytes(), p.canonical_bytes());
    }

    #[test]
    fn validation_refuses_unsafe_shapes() {
        let mut p = sample();
        p.limits.max_notional_quote = 0.1;
        assert!(p.validate().unwrap_err().contains("below one trade"));
        let mut p = sample();
        p.expires_at = p.valid_from;
        assert!(p.validate().is_err());
        let mut p = sample();
        p.name = "a b".into();
        assert!(p.validate().is_err());
        let mut p = sample();
        p.exit.stop_loss_pct = f64::NAN;
        assert!(p.validate().is_err());
        let mut p = sample();
        p.instruments = Selector::Ids(vec![]);
        assert!(p.validate().is_err());
    }
}
