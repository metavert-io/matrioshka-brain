//! Honest reports (Phase 5.13): every figure a paper result must carry, for
//! one policy over a period of the recorded event log. Each figure comes
//! from its own replay; all of them run in one [`crate::batch`] pass (the
//! log is read once), each run under its own [`Conditions`].
//!
//! A report shows, in the accounting currency unless it says otherwise:
//!
//! - **base**: the configured landing model, costs and limits;
//! - **stressed** (exactly what [`Stress::STANDARD`] does, below), and
//!   **stressed at the 90th-percentile delay** (the figure promotion
//!   judges);
//! - **a decay curve**: the edge with every transaction landing after a
//!   fixed 0.4, 1, 2, 5 and 10 s (the rest of the landing model as
//!   configured), and the edge at the landing model's p90 delay;
//! - **missed against filled**: entries that failed to fill (never landed,
//!   slipped past the limit, no hop quote), valued as if they had filled at
//!   their decision price (an ideal replay: no delay, no failures, no
//!   sandwiches, matched by policy, pool and decision time), against the
//!   trades that did fill (base);
//! - **break-even cost per round trip** (base);
//! - **a capacity curve**: the edge at 0.5, 1, 2 and 4 times the policy's
//!   trade size (its notional and daily-loss limits, and the engine's
//!   exposure and daily-loss limits, scaled with it, so the curve shows the
//!   market's capacity rather than the limits');
//! - **variants tried** and the deflated Sharpe ratio, whose bar rises with
//!   them;
//! - **a stated tail-loss scenario**: a total loss of the trade's size at a
//!   set rate per trade (default [`DEFAULT_TAIL_LOSS_RATE`]);
//! - **profit in both currencies**: SOL from a SOL-mode replay, USDC from a
//!   USDC-mode replay, which needs Jupiter quotes in the log for its hop
//!   legs (without any: "USDC not available: no quotes recorded");
//! - **the universe-selection caveat** ([`UNIVERSE_CAVEAT`]).
//!
//! ## Stressed
//!
//! [`Stress::STANDARD`], applied to the configured landing model and pools:
//! - **one extra slot of delay**: every delay quantile + 400 ms;
//! - **double impact**: our own fills stay in the pool's reserves twice as
//!   long (impact half-life ×2, at least 40 s; a shorter half-life would
//!   make impact milder, not worse);
//! - **sandwiches up to the slippage limit**: every pool's measured
//!   sandwich rate ×2, at least 10% of our transactions (a sandwiched entry
//!   fills at its slippage limit; a sandwiched exit loses twice the
//!   configured share, at least 3%);
//! - **some exits failing**: the chance a transaction never lands ×2, at
//!   least 5%, and the extra per 1% the pool moved ×2, at least 1%; a
//!   failed exit retries after a real delay, sliding past its level;
//! - **correlated sell-offs**: 3 moments per day of the period (at least
//!   one), at seeded times; at each, every open position is forced out,
//!   with a seeded chance of one half, at a 15% loss of what it put in
//!   (its result becomes the lesser of what it made and that loss). The
//!   sell-off is applied to the closed trades after the replay, so it can
//!   only make results worse.
//!
//! Everything is deterministic: the landing model's draws and the sell-off
//! are seeded.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use mb_contracts::exec::{Currency, FeeBps, LandingModel, PoolParams, Record};
use mb_contracts::policy::Policy;
use mb_types::Ts;
use serde::Serialize;

use crate::batch::{BatchSpec, Variant, VariantResult, simulate_batch, trade_pnls_in};
use crate::core::CoreConfig;
use crate::sim::Conditions;
use crate::stats::{
    CapacityCurve, DECAY_DELAYS_S, DecayCurve, DeflatedSharpe, MissedVsFilled, TailLoss,
    TradeSummary, capacity_curve, decay_curve, deflated_sharpe_of, missed_vs_filled, tail_loss,
};

/// The universe-selection caveat every report carries.
pub const UNIVERSE_CAVEAT: &str = "The pools traded were chosen by the brain's screen and attention at the time, which a backtest can't undo: these results say nothing about pools it didn't pick.";

/// The stated tail-loss scenario's rate: 1% of trades a total loss.
pub const DEFAULT_TAIL_LOSS_RATE: f64 = 0.01;

/// The trade sizes of the capacity curve, as multiples of the policy's.
pub const CAPACITY_MULTIPLES: [f64; 4] = [0.5, 1.0, 2.0, 4.0];

/// One Solana slot, µs.
pub const SLOT_US: i64 = 400_000;

const DAY_US: f64 = 86_400e6;

/// What "stressed" means: see the module doc.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Stress {
    /// Added to every delay quantile.
    pub extra_delay_us: i64,
    /// The impact half-life is multiplied by this, and at least
    /// `impact_half_life_min_us`.
    pub impact_half_life_mult: f64,
    pub impact_half_life_min_us: i64,
    /// Each pool's sandwich rate is multiplied by this, and at least
    /// `sandwich_rate_floor_bps`.
    pub sandwich_rate_mult: f64,
    pub sandwich_rate_floor_bps: u32,
    /// What a sandwich takes from an exit: multiplied by
    /// `sandwich_rate_mult`, and at least this.
    pub exit_sandwich_floor_bps: u32,
    /// The chance a transaction never lands (and its per-move part) is
    /// multiplied by this, and at least the floors.
    pub fail_mult: f64,
    pub fail_floor_bps: u32,
    pub fail_per_move_floor_bps: u32,
    /// Correlated sell-offs: moments per day of the period (at least one),
    /// the share of open positions each forces out, and the loss on what
    /// they put in, percent.
    pub selloffs_per_day: f64,
    pub selloff_share: f64,
    pub selloff_loss_pct: f64,
    /// Seeds the sell-off's moments and which positions it takes.
    pub seed: u64,
}

impl Stress {
    pub const STANDARD: Stress = Stress {
        extra_delay_us: SLOT_US,
        impact_half_life_mult: 2.0,
        impact_half_life_min_us: 40_000_000,
        sandwich_rate_mult: 2.0,
        sandwich_rate_floor_bps: 1_000,
        exit_sandwich_floor_bps: 300,
        fail_mult: 2.0,
        fail_floor_bps: 500,
        fail_per_move_floor_bps: 100,
        selloffs_per_day: 3.0,
        selloff_share: 0.5,
        selloff_loss_pct: 15.0,
        seed: 0x6d62_2d73_7472_6573,
    };

    /// The configured landing model, stressed.
    pub fn landing(&self, base: &LandingModel) -> LandingModel {
        let mul = |x: u32, m: f64| (x as f64 * m).round().min(u32::MAX as f64) as u32;
        LandingModel {
            delay_us: base.delay_us.map(|d| d + self.extra_delay_us),
            impact_half_life_us: ((base.impact_half_life_us as f64 * self.impact_half_life_mult)
                as i64)
                .max(self.impact_half_life_min_us),
            fail_bps: mul(base.fail_bps, self.fail_mult).max(self.fail_floor_bps),
            fail_per_move_bps: mul(base.fail_per_move_bps, self.fail_mult)
                .max(self.fail_per_move_floor_bps),
            exit_sandwich_bps: mul(base.exit_sandwich_bps, self.sandwich_rate_mult)
                .max(self.exit_sandwich_floor_bps)
                .min(10_000),
            ..*base
        }
    }

    /// A run under stress: the stressed landing model on `cfg`, and the
    /// pools' sandwich rates raised.
    pub fn conditions(&self, cfg: &CoreConfig, currency: Currency) -> Conditions {
        let mut c = cfg.clone();
        c.landing = self.landing(&cfg.landing);
        Conditions {
            cfg: Some(c),
            sandwich_scale: self.sandwich_rate_mult,
            sandwich_floor_bps: self.sandwich_rate_floor_bps,
            currency,
        }
    }

    /// What it does, in words (for reports).
    pub fn describe(&self) -> Vec<String> {
        vec![
            format!(
                "one extra slot of delay: every delay quantile +{} ms",
                self.extra_delay_us / 1000
            ),
            format!(
                "double impact: our fills stay in the pool {}x as long (impact half-life at least {} s)",
                self.impact_half_life_mult,
                self.impact_half_life_min_us / 1_000_000
            ),
            format!(
                "sandwiches up to the slippage limit: each pool's sandwich rate x{}, at least {}%; an exit loses x{}, at least {}%",
                self.sandwich_rate_mult,
                self.sandwich_rate_floor_bps as f64 / 100.0,
                self.sandwich_rate_mult,
                self.exit_sandwich_floor_bps as f64 / 100.0
            ),
            format!(
                "some exits failing: the chance a transaction never lands x{}, at least {}% (+{}% per 1% move)",
                self.fail_mult,
                self.fail_floor_bps as f64 / 100.0,
                self.fail_per_move_floor_bps as f64 / 100.0
            ),
            format!(
                "correlated sell-offs: {} a day at seeded moments; each forces out {}% of open positions at a {}% loss",
                self.selloffs_per_day,
                self.selloff_share * 100.0,
                self.selloff_loss_pct
            ),
        ]
    }
}

/// The landing model with every transaction landing after exactly
/// `delay_us` (the rest as configured).
pub fn fixed_delay(base: &LandingModel, delay_us: i64) -> LandingModel {
    LandingModel {
        delay_us: [delay_us; 4],
        ..*base
    }
}

/// The landing model's 90th-percentile delay, µs.
pub fn p90_delay_us(landing: &LandingModel) -> i64 {
    landing.delay_us[2]
}

/// What a report is computed over.
pub struct ReportSpec<'a> {
    pub events: &'a Path,
    pub from: Ts,
    pub to: Ts,
    /// Base: the configured landing model, costs and limits.
    pub cfg: CoreConfig,
    pub fees: Vec<PoolParams>,
    pub default_fees: Option<FeeBps>,
    pub tick_us: i64,
    pub threads: usize,
    /// The accounting currency: every figure is in it, except `profit`,
    /// which shows both.
    pub currency: Currency,
    /// Variants tried to find the policy (1 for a hand-written one).
    pub variants_tried: u64,
    pub tail_loss_rate: f64,
    pub stress: Stress,
}

impl ReportSpec<'_> {
    /// Fills in the usual defaults around the replay's essentials.
    pub fn new(events: &Path, from: Ts, to: Ts, cfg: CoreConfig) -> ReportSpec<'_> {
        ReportSpec {
            events,
            from,
            to,
            cfg,
            fees: vec![],
            default_fees: Some(crate::sim::DEFAULT_FEES),
            tick_us: 100_000,
            threads: crate::batch::default_threads(),
            currency: Currency::Sol,
            variants_tried: 1,
            tail_loss_rate: DEFAULT_TAIL_LOSS_RATE,
            stress: Stress::STANDARD,
        }
    }
}

/// An amount in both currencies, whole units (SOL, USDC); `None` where
/// that currency wasn't computed (a stressed run is judged in the
/// accounting currency only; USDC needs recorded quotes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Both {
    pub sol: Option<f64>,
    pub usdc: Option<f64>,
}

impl Both {
    pub fn in_currency(c: Currency, x: f64) -> Both {
        match c {
            Currency::Sol => Both {
                sol: Some(x),
                usdc: None,
            },
            Currency::Usdc => Both {
                sol: None,
                usdc: Some(x),
            },
        }
    }
}

/// What a run paid, in the accounting currency.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Costs {
    /// Pool fees on every leg that filled.
    pub pool_fees: f64,
    /// Network costs (base, priority, tip, rent net of refunds; failed
    /// transactions' fees too).
    pub network: f64,
    /// What the SOL/USDC hop legs cost against SOL's reference price (USDC
    /// mode only; `None` in SOL mode).
    pub hop_legs: Option<f64>,
    /// Hop legs are priced on recorded Jupiter quotes: never modelled.
    pub hop_modelled: bool,
}

/// One replay's results.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Run {
    pub summary: TradeSummary,
    pub pnl: Both,
    pub costs: Costs,
    pub entries: u64,
    pub fills_ok: u64,
    pub fills_failed: u64,
    pub fill_failures: BTreeMap<String, u64>,
    pub refusals: BTreeMap<String, u64>,
    pub open_at_end: u32,
    pub mean_slippage_bps: f64,
    pub decisions_digest: String,
}

/// The correlated sell-offs applied to a stressed run.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Selloff {
    pub moments: Vec<Ts>,
    /// Trades open at a moment and drawn (their result made no better).
    pub forced: usize,
    pub share: f64,
    pub loss_pct: f64,
}

/// What a stressed run did to the market and execution.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Scenario {
    pub description: Vec<String>,
    pub stress: Stress,
    /// The stressed landing model.
    pub landing: LandingModel,
    pub selloff: Selloff,
}

/// A stressed run: its results and what stressed it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StressedRun {
    #[serde(flatten)]
    pub run: Run,
    pub scenario: Scenario,
    /// The fixed delay every transaction landed after (the p90 run), s.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delay_s: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Missed {
    #[serde(flatten)]
    pub stats: MissedVsFilled,
    /// Entries that failed to fill.
    pub failed_entries: usize,
    /// Of them, ones the ideal replay didn't make (its path differed).
    pub unmatched: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Profit {
    pub sol: Option<f64>,
    pub sol_trades: Option<usize>,
    pub usdc: Option<f64>,
    pub usdc_trades: Option<usize>,
    /// Why a currency is missing.
    pub note: Option<String>,
}

/// What the report is about.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Subject {
    /// "policy".
    pub kind: &'static str,
    pub name: String,
    /// The model it runs, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Window {
    pub from: Ts,
    pub to: Ts,
    pub days: f64,
}

/// The variants tried and the deflated Sharpe ratio's verdict.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Variants {
    pub tried: u64,
    /// On the base trades.
    pub deflated: DeflatedSharpe,
    pub confidence: f64,
    pub passes: bool,
    /// On the stressed trades at the p90 delay.
    pub deflated_stressed_p90: DeflatedSharpe,
}

/// The pools the trades were in, and why that limits what they say.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Universe {
    pub pools: usize,
    pub tokens: usize,
    pub selection: &'static str,
    pub caveat: &'static str,
}

/// The deflated Sharpe ratio's confidence.
pub const DSR_CONFIDENCE: f64 = 0.95;

/// Every figure 5.13 asks for; see the module doc. A backtest: replays of
/// the recorded event log, paper only.
///
/// JSON (`format: "mb-report/1"`, read by the Lab view): `{format, basis:
/// "backtest", mode: "paper", subject: {kind, name, hash?}, currency:
/// "SOL"|"USDC", window: {from, to, days}, size, base: Run, stressed: Run &
/// {scenario}, stressed_p90: Run & {scenario, delay_s}, decay, capacity,
/// variants: {tried, deflated, confidence, passes, deflated_stressed_p90},
/// tail, tail_stressed_p90, missed_vs_filled, break_even_cost_per_round_trip,
/// profit: {sol, sol_trades, usdc, usdc_trades, note}, universe: {pools,
/// tokens, selection, caveat}}` where `Run = {summary, pnl: {sol, usdc},
/// costs: {pool_fees, network, hop_legs, hop_modelled}, entries, fills_ok,
/// fills_failed, fill_failures, refusals, open_at_end, mean_slippage_bps,
/// decisions_digest}`; `summary`, `decay`, `capacity`, `deflated` and
/// `tail` are `stats`' types as they serialize (a NaN goes out as null).
/// Amounts are in the accounting currency, whole units; `base.pnl` has both
/// currencies (as `profit`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HonestReport {
    pub format: &'static str,
    pub basis: &'static str,
    pub mode: &'static str,
    pub subject: Subject,
    /// "SOL" or "USDC".
    pub currency: &'static str,
    #[serde(skip)]
    pub accounting: Currency,
    pub window: Window,
    /// Quote (SOL) per trade.
    pub size: f64,
    pub base: Run,
    pub stressed: StressedRun,
    /// Stressed, with every transaction at the 90th-percentile delay plus
    /// the extra slot: what promotion judges.
    pub stressed_p90: StressedRun,
    pub decay: DecayCurve,
    pub capacity: CapacityCurve,
    pub variants: Variants,
    pub tail: TailLoss,
    pub tail_stressed_p90: TailLoss,
    pub missed_vs_filled: Missed,
    pub break_even_cost_per_round_trip: f64,
    pub profit: Profit,
    pub universe: Universe,
}

/// "SOL" or "USDC".
pub fn currency_label(c: Currency) -> &'static str {
    match c {
        Currency::Sol => "SOL",
        Currency::Usdc => "USDC",
    }
}

/// The runs behind one report, in this order.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Base,
    Stressed,
    StressedP90,
    Ideal,
    OtherCurrency,
    Delay(usize),
    Size(usize),
}

fn kinds() -> Vec<Kind> {
    let mut v = vec![
        Kind::Base,
        Kind::Stressed,
        Kind::StressedP90,
        Kind::Ideal,
        Kind::OtherCurrency,
    ];
    v.extend((0..DECAY_DELAYS_S.len()).map(Kind::Delay));
    v.extend(
        CAPACITY_MULTIPLES
            .iter()
            .enumerate()
            .filter(|(_, m)| **m != 1.0)
            .map(|(i, _)| Kind::Size(i)),
    );
    v
}

fn other(c: Currency) -> Currency {
    match c {
        Currency::Sol => Currency::Usdc,
        Currency::Usdc => Currency::Sol,
    }
}

/// The policy at `m` times its size, its money limits scaled with it.
fn scaled(p: &Policy, m: f64) -> Policy {
    let mut p = p.clone();
    p.size.quote_per_trade *= m;
    p.limits.max_notional_quote *= m;
    p.limits.daily_loss_quote *= m;
    p
}

fn variant(spec: &ReportSpec<'_>, k: usize, p: &Policy, kind: Kind) -> Variant {
    let base = &spec.cfg;
    let with = |landing: LandingModel| {
        let mut c = base.clone();
        c.landing = landing;
        c
    };
    let p90 = p90_delay_us(&base.landing);
    let (policy, conditions) = match kind {
        Kind::Base => (
            p.clone(),
            Conditions {
                currency: spec.currency,
                ..Conditions::default()
            },
        ),
        Kind::Stressed => (p.clone(), spec.stress.conditions(base, spec.currency)),
        Kind::StressedP90 => (
            p.clone(),
            spec.stress
                .conditions(&with(fixed_delay(&base.landing, p90)), spec.currency),
        ),
        Kind::Ideal => (
            p.clone(),
            Conditions {
                cfg: Some(with(LandingModel {
                    delay_us: [0; 4],
                    fail_bps: 0,
                    fail_per_move_bps: 0,
                    exit_sandwich_bps: 0,
                    no_chasing: false,
                    ..base.landing
                })),
                sandwich_scale: 0.0,
                sandwich_floor_bps: 0,
                currency: spec.currency,
            },
        ),
        Kind::OtherCurrency => (
            p.clone(),
            Conditions {
                currency: other(spec.currency),
                ..Conditions::default()
            },
        ),
        Kind::Delay(i) => (
            p.clone(),
            Conditions {
                cfg: Some(with(fixed_delay(
                    &base.landing,
                    (DECAY_DELAYS_S[i] * 1e6).round() as i64,
                ))),
                currency: spec.currency,
                ..Conditions::default()
            },
        ),
        Kind::Size(i) => {
            let m = CAPACITY_MULTIPLES[i];
            let mut c = base.clone();
            c.max_exposure_quote *= m;
            c.daily_loss_quote *= m;
            (
                scaled(p, m),
                Conditions {
                    cfg: Some(c),
                    currency: spec.currency,
                    ..Conditions::default()
                },
            )
        }
    };
    Variant {
        id: format!("{k}:{kind:?}"),
        params: BTreeMap::new(),
        policies: vec![policy],
        conditions,
    }
}

/// A closed trade as the report needs it.
#[derive(Clone, Copy, Debug)]
struct Trade {
    position: u64,
    opened_at: Ts,
    closed_at: Ts,
    pnl: f64,
    /// What it put in, in the currency.
    size_in: f64,
}

fn trades(records: &[Record], c: Currency) -> Vec<Trade> {
    records
        .iter()
        .filter_map(|r| match r {
            Record::Outcome(o) => Some(Trade {
                position: o.position,
                opened_at: o.opened_at,
                closed_at: o.closed_at,
                pnl: match c {
                    Currency::Sol => o.pnl_quote as f64 / 1e9,
                    Currency::Usdc => o.pnl_usdc as f64 / 1e6,
                },
                size_in: match c {
                    Currency::Sol => o.quote_in as f64 / 1e9,
                    Currency::Usdc => o.usdc_in as f64 / 1e6,
                },
            }),
            _ => None,
        })
        .collect()
}

/// A uniform draw in [0, 1) from two numbers (SplitMix64's finalizer).
fn unit(a: u64, b: u64) -> f64 {
    let mut z = a ^ b.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

/// The correlated sell-offs over `[from, to]`: each trade open at one of
/// the seeded moments is, with the stated chance, forced out at the stated
/// loss of what it put in; its result becomes the lesser of the two. The
/// trades' results, in order, and what happened.
pub fn apply_selloffs(
    trades: &[(u64, Ts, Ts, f64, f64)],
    from: Ts,
    to: Ts,
    s: &Stress,
) -> (Vec<f64>, Selloff) {
    let days = (to - from).max(0) as f64 / DAY_US;
    let n = ((days * s.selloffs_per_day).round() as usize).max(1);
    let mut moments: Vec<Ts> = (0..n as u64)
        .map(|k| from + (unit(s.seed, k) * (to - from).max(0) as f64) as i64)
        .collect();
    moments.sort_unstable();
    let mut forced = 0;
    let pnls = trades
        .iter()
        .map(|&(pos, opened, closed, pnl, size_in)| {
            let hit = moments.iter().enumerate().any(|(k, &t)| {
                opened <= t
                    && t < closed
                    && unit(
                        s.seed ^ pos.wrapping_mul(0xd1b5_4a32_d192_ed03),
                        k as u64 + 1,
                    ) < s.selloff_share
            });
            if hit {
                forced += 1;
                pnl.min(-s.selloff_loss_pct / 100.0 * size_in)
            } else {
                pnl
            }
        })
        .collect();
    (
        pnls,
        Selloff {
            moments,
            forced,
            share: s.selloff_share,
            loss_pct: s.selloff_loss_pct,
        },
    )
}

/// What a run's fills paid, in `c`: pool fees, network costs, and in USDC
/// mode what the hop legs cost against SOL's reference price.
fn costs(records: &[Record], c: Currency) -> Costs {
    use mb_contracts::exec::Venue;
    let (mut pool, mut net, mut hop) = (0.0, 0.0, 0.0);
    let in_c = |lamports: f64, sol_usd: f64| match c {
        Currency::Sol => lamports / 1e9,
        Currency::Usdc if sol_usd.is_finite() => lamports / 1e9 * sol_usd,
        Currency::Usdc => 0.0,
    };
    for r in records {
        let Record::Fill(f) = r else { continue };
        net += in_c(f.network.total() as f64, f.sol_usd);
        if !f.ok {
            continue;
        }
        let n = f.legs.len();
        for (i, l) in f.legs.iter().enumerate() {
            if l.venue == Venue::Jupiter {
                if !f.sol_usd.is_finite() {
                    continue;
                }
                // USDC → SOL first on a buy; SOL → USDC last on a sale.
                hop += if i == 0 && n > 1 {
                    l.amount_in as f64 / 1e6 - l.amount_out as f64 / 1e9 * f.sol_usd
                } else {
                    l.amount_in as f64 / 1e9 * f.sol_usd - l.amount_out as f64 / 1e6
                };
            } else {
                pool += in_c(l.fees as f64, f.sol_usd);
            }
        }
    }
    Costs {
        pool_fees: pool,
        network: net,
        hop_legs: (c == Currency::Usdc).then_some(hop),
        hop_modelled: false,
    }
}

fn run_of(r: &VariantResult, pnls: &[f64], c: Currency) -> Run {
    let s = &r.report;
    let summary = TradeSummary::of(pnls);
    Run {
        pnl: Both::in_currency(c, summary.net_pnl),
        summary,
        costs: costs(&s.records, c),
        entries: s.entries,
        fills_ok: s.fills_ok,
        fills_failed: s.fills_failed,
        fill_failures: s.fill_failures.clone(),
        refusals: s.refusals.clone(),
        open_at_end: s.open_at_end,
        mean_slippage_bps: s.mean_slippage_bps,
        decisions_digest: s.decisions_digest.clone(),
    }
}

/// A stressed run's results, its trades after the sell-offs. `delay_s`:
/// the fixed delay (p90 plus the extra slot) it ran at, if any.
fn stressed(
    r: &VariantResult,
    spec: &ReportSpec<'_>,
    delay_s: Option<f64>,
) -> (StressedRun, Vec<f64>) {
    let t: Vec<(u64, Ts, Ts, f64, f64)> = trades(&r.report.records, spec.currency)
        .iter()
        .map(|t| (t.position, t.opened_at, t.closed_at, t.pnl, t.size_in))
        .collect();
    let (pnls, sell) = apply_selloffs(&t, spec.from, spec.to, &spec.stress);
    let base = match delay_s {
        Some(_) => fixed_delay(&spec.cfg.landing, p90_delay_us(&spec.cfg.landing)),
        None => spec.cfg.landing,
    };
    (
        StressedRun {
            run: run_of(r, &pnls, spec.currency),
            scenario: Scenario {
                description: spec.stress.describe(),
                stress: spec.stress,
                landing: spec.stress.landing(&base),
                selloff: sell,
            },
            delay_s,
        },
        pnls,
    )
}

/// Pools and tokens a run traded.
fn universe(records: &[Record]) -> Universe {
    let mut pools = std::collections::BTreeSet::new();
    let mut tokens = std::collections::BTreeSet::new();
    for r in records {
        if let Record::Outcome(o) = r {
            pools.insert(o.instrument.0);
            pools.insert(o.exit_instrument.0);
            tokens.insert(o.asset);
        }
    }
    Universe {
        pools: pools.len(),
        tokens: tokens.len(),
        selection: "the brain's screen and attention at the time",
        caveat: UNIVERSE_CAVEAT,
    }
}

/// An entry by who decided it, where and when.
type EntryKey = (String, u32, Ts);

/// Entries that failed to fill (by key), and every filled entry's position.
fn entries(records: &[Record]) -> (Vec<EntryKey>, HashMap<EntryKey, u64>) {
    let mut by_id: HashMap<u64, (EntryKey, u64)> = HashMap::new();
    let mut failed = vec![];
    let mut filled = HashMap::new();
    for r in records {
        match r {
            Record::Intent(i) if i.reason == "entry" => {
                by_id.insert(
                    i.id,
                    (
                        (i.policy.clone(), i.instrument.0, i.stages.decided_at),
                        i.position,
                    ),
                );
            }
            Record::Fill(f) => {
                if let Some((k, pos)) = by_id.remove(&f.intent) {
                    if f.ok {
                        filled.insert(k, pos);
                    } else {
                        failed.push(k);
                    }
                }
            }
            _ => {}
        }
    }
    (failed, filled)
}

fn missed(base: &VariantResult, ideal: &VariantResult, c: Currency, filled: &[f64]) -> Missed {
    let (failed, _) = entries(&base.report.records);
    let (_, ideal_filled) = entries(&ideal.report.records);
    let ideal_pnl: HashMap<u64, f64> = trades(&ideal.report.records, c)
        .into_iter()
        .map(|t| (t.position, t.pnl))
        .collect();
    let mut would = vec![];
    let mut unmatched = 0;
    for k in &failed {
        match ideal_filled.get(k).and_then(|pos| ideal_pnl.get(pos)) {
            Some(p) => would.push(*p),
            None => unmatched += 1,
        }
    }
    Missed {
        stats: missed_vs_filled(filled, &would),
        failed_entries: failed.len(),
        unmatched,
    }
}

/// Reports for each policy over the same period, all from one replay.
pub fn honest_reports(
    spec: &ReportSpec<'_>,
    policies: &[Policy],
) -> anyhow::Result<Vec<HonestReport>> {
    if policies.is_empty() {
        return Ok(vec![]);
    }
    let ks = kinds();
    let variants: Vec<Variant> = policies
        .iter()
        .enumerate()
        .flat_map(|(k, p)| ks.iter().map(move |kind| (k, p, *kind)))
        .map(|(k, p, kind)| variant(spec, k, p, kind))
        .collect();
    let b = simulate_batch(&BatchSpec {
        events: spec.events,
        from: spec.from,
        to: spec.to,
        variants,
        cfg: spec.cfg.clone(),
        fees: spec.fees.clone(),
        default_fees: spec.default_fees,
        tick_us: spec.tick_us,
        threads: spec.threads,
        keep_records: true,
    })?;
    let c = spec.currency;
    let trials = spec.variants_tried.max(1);
    let p90 = p90_delay_us(&spec.cfg.landing);
    let mut out = vec![];
    for (k, p) in policies.iter().enumerate() {
        let rs = &b.results[k * ks.len()..(k + 1) * ks.len()];
        let at = |kind: Kind| &rs[ks.iter().position(|x| *x == kind).expect("a run")];
        let pnls = |r: &VariantResult| trade_pnls_in(&r.report.records, c);
        let base = at(Kind::Base);
        let base_pnls = pnls(base);
        let (st, _) = stressed(at(Kind::Stressed), spec, None);
        let p90_s = (p90 + spec.stress.extra_delay_us) as f64 / 1e6;
        let (st90, st90_pnls) = stressed(at(Kind::StressedP90), spec, Some(p90_s));
        let decay_runs: Vec<(f64, Vec<f64>)> = DECAY_DELAYS_S
            .iter()
            .enumerate()
            .map(|(i, d)| (*d, pnls(at(Kind::Delay(i)))))
            .collect();
        let decay_refs: Vec<(f64, &[f64])> =
            decay_runs.iter().map(|(d, v)| (*d, v.as_slice())).collect();
        let size_runs: Vec<(f64, Vec<f64>)> = CAPACITY_MULTIPLES
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let v = if *m == 1.0 {
                    base_pnls.clone()
                } else {
                    pnls(at(Kind::Size(i)))
                };
                (p.size.quote_per_trade * m, v)
            })
            .collect();
        let size_refs: Vec<(f64, &[f64])> =
            size_runs.iter().map(|(s, v)| (*s, v.as_slice())).collect();
        // The tail scenario loses what each trade put in, in the currency.
        let mean_in = |r: &VariantResult| {
            let t = trades(&r.report.records, c);
            if t.is_empty() {
                match c {
                    Currency::Sol => p.size.quote_per_trade,
                    Currency::Usdc => f64::NAN,
                }
            } else {
                t.iter().map(|t| t.size_in).sum::<f64>() / t.len() as f64
            }
        };
        let oc = at(Kind::OtherCurrency);
        let other_pnls = trade_pnls_in(&oc.report.records, other(c));
        let quotes = base.report.quotes_seen > 0;
        let mut profit = Profit {
            sol: None,
            sol_trades: None,
            usdc: None,
            usdc_trades: None,
            note: None,
        };
        for (cur, v) in [(c, &base_pnls), (other(c), &other_pnls)] {
            if cur == Currency::Usdc && !quotes {
                profit.note = Some("USDC not available: no quotes recorded".into());
                continue;
            }
            let net: f64 = v.iter().sum();
            match cur {
                Currency::Sol => {
                    profit.sol = Some(net);
                    profit.sol_trades = Some(v.len());
                }
                Currency::Usdc => {
                    profit.usdc = Some(net);
                    profit.usdc_trades = Some(v.len());
                }
            }
        }
        let mut base_run = run_of(base, &base_pnls, c);
        base_run.pnl = Both {
            sol: profit.sol,
            usdc: profit.usdc,
        };
        let deflated = deflated_sharpe_of(&base_pnls, trials, None);
        out.push(HonestReport {
            format: "mb-report/1",
            basis: "backtest",
            mode: "paper",
            subject: Subject {
                kind: "policy",
                name: p.name.clone(),
                hash: p.model.clone(),
            },
            currency: currency_label(c),
            accounting: c,
            window: Window {
                from: spec.from,
                to: spec.to,
                days: (spec.to - spec.from) as f64 / DAY_US,
            },
            size: p.size.quote_per_trade,
            break_even_cost_per_round_trip: base_run.summary.break_even_cost_per_round_trip,
            missed_vs_filled: missed(base, at(Kind::Ideal), c, &base_pnls),
            decay: decay_curve(&decay_refs, Some(p90 as f64 / 1e6)),
            capacity: capacity_curve(&size_refs),
            variants: Variants {
                tried: trials,
                deflated,
                confidence: DSR_CONFIDENCE,
                passes: deflated.passes(DSR_CONFIDENCE),
                deflated_stressed_p90: deflated_sharpe_of(&st90_pnls, trials, None),
            },
            tail: tail_loss(&base_pnls, mean_in(base), spec.tail_loss_rate),
            tail_stressed_p90: tail_loss(
                &st90_pnls,
                mean_in(at(Kind::StressedP90)),
                spec.tail_loss_rate,
            ),
            profit,
            universe: universe(&base.report.records),
            base: base_run,
            stressed: st,
            stressed_p90: st90,
        });
    }
    Ok(out)
}

/// The report for one policy.
pub fn honest_report(spec: &ReportSpec<'_>, policy: &Policy) -> anyhow::Result<HonestReport> {
    Ok(honest_reports(spec, std::slice::from_ref(policy))?
        .pop()
        .expect("one report per policy"))
}

/// Only the figure promotion judges, for several policies over one replay:
/// each policy stressed at the 90th-percentile delay, with its trades'
/// results (after the sell-offs) in the accounting currency.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StressedP90 {
    pub policy: String,
    #[serde(flatten)]
    pub run: StressedRun,
    pub pnls: Vec<f64>,
    /// Mean of what each trade put in (the tail scenario's loss), in the
    /// accounting currency. With no trades: the policy's size in SOL; NaN
    /// in USDC (serialized as null).
    pub mean_size_in: f64,
}

pub fn stressed_p90(
    spec: &ReportSpec<'_>,
    policies: &[Policy],
) -> anyhow::Result<Vec<StressedP90>> {
    if policies.is_empty() {
        return Ok(vec![]);
    }
    let variants = policies
        .iter()
        .enumerate()
        .map(|(k, p)| variant(spec, k, p, Kind::StressedP90))
        .collect();
    let b = simulate_batch(&BatchSpec {
        events: spec.events,
        from: spec.from,
        to: spec.to,
        variants,
        cfg: spec.cfg.clone(),
        fees: spec.fees.clone(),
        default_fees: spec.default_fees,
        tick_us: spec.tick_us,
        threads: spec.threads,
        keep_records: true,
    })?;
    Ok(b.results
        .iter()
        .zip(policies)
        .map(|(r, p)| {
            let d = (p90_delay_us(&spec.cfg.landing) + spec.stress.extra_delay_us) as f64 / 1e6;
            let (run, pnls) = stressed(r, spec, Some(d));
            let t = trades(&r.report.records, spec.currency);
            StressedP90 {
                policy: p.name.clone(),
                run,
                pnls,
                // With no trades: the policy's size in SOL, but no figure
                // in USDC (NaN, shown as null), as in the honest report.
                mean_size_in: if t.is_empty() {
                    match spec.currency {
                        Currency::Sol => p.size.quote_per_trade,
                        Currency::Usdc => f64::NAN,
                    }
                } else {
                    t.iter().map(|t| t.size_in).sum::<f64>() / t.len() as f64
                },
            }
        })
        .collect())
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
