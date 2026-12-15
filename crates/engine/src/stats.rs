//! Honest statistics for paper results (Phase 5.13): what a list of trades
//! says, and how much of it to believe. Pure functions over numbers the
//! caller computed (each trade's net P&L, in the accounting currency); the
//! simulations behind each figure are the caller's.
//!
//! - [`TradeSummary`]: net P&L, win rate, Sharpe per trade, maximum
//!   drawdown, the break-even cost per round trip.
//! - [`deflated_sharpe`]: the Sharpe ratio judged against the best of
//!   `trials` variants that had no edge (Bailey & López de Prado, "The
//!   Deflated Sharpe Ratio", 2014): the bar rises with the variant count.
//! - [`decay_curve`] (edge against entry delay) and [`capacity_curve`]
//!   (edge against trade size).
//! - [`missed_vs_filled`]: whether the trades we missed would have done
//!   better than the ones we filled.
//! - [`tail_loss`]: the expected result once a stated share of trades is a
//!   total loss.
//! - [`mean_lower_bound`]: a one-sided Student-t lower bound on the mean
//!   net P&L per trade, for promotion.

use serde::Serialize;

/// The entry delays (seconds) a decay curve is computed at.
pub const DECAY_DELAYS_S: [f64; 5] = [0.4, 1.0, 2.0, 5.0, 10.0];

/// The Euler–Mascheroni constant.
const EULER_GAMMA: f64 = std::f64::consts::EULER_GAMMA;

// ---------------------------------------------------------------------------
// Distributions

/// The error function's complement, to ~1e-14: a power series below 3, a
/// continued fraction above.
fn erfc(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x < 0.0 {
        return 2.0 - erfc(-x);
    }
    if x < 3.0 {
        // erf(x) = 2/√π Σ (−1)^n x^(2n+1) / (n! (2n+1))
        let (mut term, mut sum, x2) = (x, x, x * x);
        for n in 1..200 {
            term *= -x2 / n as f64;
            let t = term / (2 * n + 1) as f64;
            sum += t;
            if t.abs() < 1e-17 * sum.abs() {
                break;
            }
        }
        return 1.0 - sum * std::f64::consts::FRAC_2_SQRT_PI;
    }
    // erfc(x) = e^(−x²)/√π · 1/(x + (1/2)/(x + 1/(x + (3/2)/(x + …))))
    let mut f = x;
    for k in (1..=80).rev() {
        f = x + (k as f64 / 2.0) / f;
    }
    (-x * x).exp() / (std::f64::consts::PI.sqrt() * f)
}

/// The standard normal distribution function Φ.
pub fn norm_cdf(z: f64) -> f64 {
    0.5 * erfc(-z / std::f64::consts::SQRT_2)
}

/// Φ⁻¹: Acklam's approximation refined by one Halley step.
pub fn norm_quantile(p: f64) -> f64 {
    if p.is_nan() || !(0.0..=1.0).contains(&p) {
        return f64::NAN;
    }
    if p == 0.0 {
        return f64::NEG_INFINITY;
    }
    if p == 1.0 {
        return f64::INFINITY;
    }
    const A: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239,
    ];
    const B: [f64; 5] = [
        -5.447_609_879_822_406e1,
        1.615_858_368_580_409e2,
        -1.556_989_798_598_866e2,
        6.680_131_188_771_972e1,
        -1.328_068_155_288_572e1,
    ];
    const C: [f64; 6] = [
        -7.784_894_002_430_293e-3,
        -3.223_964_580_411_365e-1,
        -2.400_758_277_161_838,
        -2.549_732_539_343_734,
        4.374_664_141_464_968,
        2.938_163_982_698_783,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996,
        3.754_408_661_907_416,
    ];
    let lo = 0.02425;
    let x = if p < lo {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= 1.0 - lo {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    };
    let e = norm_cdf(x) - p;
    let u = e * (2.0 * std::f64::consts::PI).sqrt() * (x * x / 2.0).exp();
    x - u / (1.0 + x * u / 2.0)
}

/// ln Γ(x) for x > 0 (Lanczos, g = 7).
fn ln_gamma(x: f64) -> f64 {
    const G: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        let pi = std::f64::consts::PI;
        return (pi / (pi * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut a = G[0];
    let t = x + 7.5;
    for (i, g) in G.iter().enumerate().skip(1) {
        a += g / (x + i as f64);
    }
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + a.ln()
}

/// The continued fraction of the incomplete beta function (modified Lentz).
fn beta_cf(a: f64, b: f64, x: f64) -> f64 {
    const TINY: f64 = 1e-300;
    let (qab, qap, qam) = (a + b, a + 1.0, a - 1.0);
    let mut c = 1.0;
    let mut d = 1.0 - qab * x / qap;
    if d.abs() < TINY {
        d = TINY;
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..500 {
        let m = m as f64;
        let m2 = 2.0 * m;
        let aa = m * (b - m) * x / ((qam + m2) * (a + m2));
        d = 1.0 + aa * d;
        if d.abs() < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        h *= d * c;
        let aa = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2));
        d = 1.0 + aa * d;
        if d.abs() < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-16 {
            break;
        }
    }
    h
}

/// The regularized incomplete beta function I_x(a, b).
fn beta_inc(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let bt = (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln()).exp();
    if x < (a + 1.0) / (a + b + 2.0) {
        bt * beta_cf(a, b, x) / a
    } else {
        1.0 - bt * beta_cf(b, a, 1.0 - x) / b
    }
}

/// Student's t distribution function with `df` degrees of freedom.
pub fn student_t_cdf(t: f64, df: f64) -> f64 {
    if t.is_nan() || df.is_nan() || df <= 0.0 {
        return f64::NAN;
    }
    let tail = 0.5 * beta_inc(df / 2.0, 0.5, df / (df + t * t));
    if t > 0.0 { 1.0 - tail } else { tail }
}

/// Student's t quantile, by bisection on [`student_t_cdf`].
pub fn student_t_quantile(p: f64, df: f64) -> f64 {
    if p.is_nan() || !(0.0..=1.0).contains(&p) || df.is_nan() || df <= 0.0 {
        return f64::NAN;
    }
    if p == 0.0 {
        return f64::NEG_INFINITY;
    }
    if p == 1.0 {
        return f64::INFINITY;
    }
    let (mut lo, mut hi) = (-1e7, 1e7);
    for _ in 0..400 {
        let mid = 0.5 * (lo + hi);
        if student_t_cdf(mid, df) < p {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi - lo <= 1e-13 * mid.abs().max(1.0) {
            break;
        }
    }
    0.5 * (lo + hi)
}

// ---------------------------------------------------------------------------
// Summaries

/// Sample moments. `std` divides by n − 1; skew and kurtosis are the
/// population (moment) estimates Bailey and López de Prado use, kurtosis
/// not in excess (a normal distribution has 3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Moments {
    pub n: usize,
    pub mean: f64,
    pub std: f64,
    pub skew: f64,
    pub kurtosis: f64,
}

pub fn moments(xs: &[f64]) -> Moments {
    let n = xs.len();
    if n == 0 {
        return Moments {
            n,
            mean: f64::NAN,
            std: f64::NAN,
            skew: f64::NAN,
            kurtosis: f64::NAN,
        };
    }
    let nf = n as f64;
    let mean = xs.iter().sum::<f64>() / nf;
    let (mut m2, mut m3, mut m4) = (0.0, 0.0, 0.0);
    for x in xs {
        let d = x - mean;
        m2 += d * d;
        m3 += d * d * d;
        m4 += d * d * d * d;
    }
    let std = if n > 1 {
        (m2 / (nf - 1.0)).sqrt()
    } else {
        f64::NAN
    };
    let (m2, m3, m4) = (m2 / nf, m3 / nf, m4 / nf);
    let (skew, kurtosis) = if m2 > 0.0 {
        (m3 / m2.powf(1.5), m4 / (m2 * m2))
    } else {
        (0.0, 3.0)
    };
    Moments {
        n,
        mean,
        std,
        skew,
        kurtosis,
    }
}

/// The largest fall of cumulative P&L from its running peak (the peak
/// starts at zero, before the first trade), as a non-negative number.
pub fn max_drawdown(pnls: &[f64]) -> f64 {
    let (mut cum, mut peak, mut dd) = (0.0f64, 0.0f64, 0.0f64);
    for p in pnls {
        cum += p;
        peak = peak.max(cum);
        dd = dd.max(peak - cum);
    }
    dd
}

/// A list of trades (each one's net P&L, in order) in a few numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct TradeSummary {
    pub trades: usize,
    pub wins: usize,
    pub net_pnl: f64,
    /// Wins (P&L > 0) over trades; 0 with no trades.
    pub win_rate: f64,
    pub mean_pnl: f64,
    /// Sample standard deviation (n − 1).
    pub std_pnl: f64,
    /// Mean over standard deviation, per trade (not annualized); 0 when
    /// there is no spread to measure.
    pub sharpe_per_trade: f64,
    pub max_drawdown: f64,
    /// The extra cost per round trip that would bring net P&L to zero:
    /// net P&L over trades (negative when it already loses).
    pub break_even_cost_per_round_trip: f64,
}

impl TradeSummary {
    pub fn of(pnls: &[f64]) -> TradeSummary {
        let n = pnls.len();
        if n == 0 {
            return TradeSummary::default();
        }
        let m = moments(pnls);
        let net: f64 = pnls.iter().sum();
        let wins = pnls.iter().filter(|p| **p > 0.0).count();
        TradeSummary {
            trades: n,
            wins,
            net_pnl: net,
            win_rate: wins as f64 / n as f64,
            mean_pnl: m.mean,
            std_pnl: if n > 1 { m.std } else { 0.0 },
            sharpe_per_trade: if n > 1 && m.std > 0.0 {
                m.mean / m.std
            } else {
                0.0
            },
            max_drawdown: max_drawdown(pnls),
            break_even_cost_per_round_trip: net / n as f64,
        }
    }
}

// ---------------------------------------------------------------------------
// The deflated Sharpe ratio

/// The Sharpe ratio expected from the best of `trials` variants that have
/// no edge, when their estimated Sharpe ratios vary with `sr_variance`:
/// √V · ((1 − γ) Φ⁻¹(1 − 1/N) + γ Φ⁻¹(1 − 1/(N e))). Zero for one trial.
pub fn expected_max_sharpe(trials: u64, sr_variance: f64) -> f64 {
    if trials <= 1 {
        return 0.0;
    }
    let n = trials as f64;
    sr_variance.max(0.0).sqrt()
        * ((1.0 - EULER_GAMMA) * norm_quantile(1.0 - 1.0 / n)
            + EULER_GAMMA * norm_quantile(1.0 - 1.0 / (n * std::f64::consts::E)))
}

/// The probability that the true Sharpe ratio exceeds `bar`, given one
/// estimated over `n` observations with these skew and kurtosis (Bailey &
/// López de Prado's probabilistic Sharpe ratio).
pub fn probabilistic_sharpe(sharpe: f64, bar: f64, n: usize, skew: f64, kurtosis: f64) -> f64 {
    if n < 2 || !sharpe.is_finite() {
        return f64::NAN;
    }
    let var = (1.0 - skew * sharpe + (kurtosis - 1.0) / 4.0 * sharpe * sharpe).max(1e-12);
    norm_cdf((sharpe - bar) * ((n - 1) as f64).sqrt() / var.sqrt())
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct DeflatedSharpe {
    /// The estimate, per trade.
    pub sharpe: f64,
    pub trades: usize,
    pub skew: f64,
    pub kurtosis: f64,
    /// Variants tried to find this one.
    pub trials: u64,
    /// The variance of Sharpe estimates across the trials used for the bar.
    pub sr_variance: f64,
    /// The bar: the Sharpe ratio the best of `trials` edgeless variants
    /// would show.
    pub bar: f64,
    /// Probability the true Sharpe ratio is above zero, ignoring selection.
    pub psr: f64,
    /// Probability it is above the bar: the deflated Sharpe ratio.
    pub dsr: f64,
}

impl DeflatedSharpe {
    /// Passes at this confidence (e.g. 0.95).
    pub fn passes(&self, confidence: f64) -> bool {
        self.dsr >= confidence
    }
}

/// The deflated Sharpe ratio of a per-trade Sharpe estimate over `trades`
/// trades with these skew and kurtosis, found among `trials` variants.
/// `sr_variance` is the variance of the trials' Sharpe estimates; `None`
/// uses that of one estimate when the true ratio is zero, 1/(trades − 1).
pub fn deflated_sharpe(
    sharpe: f64,
    trades: usize,
    skew: f64,
    kurtosis: f64,
    trials: u64,
    sr_variance: Option<f64>,
) -> DeflatedSharpe {
    let v = sr_variance.unwrap_or(if trades > 1 {
        1.0 / (trades - 1) as f64
    } else {
        f64::NAN
    });
    let bar = expected_max_sharpe(trials, v);
    DeflatedSharpe {
        sharpe,
        trades,
        skew,
        kurtosis,
        trials,
        sr_variance: v,
        bar,
        psr: probabilistic_sharpe(sharpe, 0.0, trades, skew, kurtosis),
        dsr: probabilistic_sharpe(sharpe, bar, trades, skew, kurtosis),
    }
}

/// [`deflated_sharpe`] from a list of trades.
pub fn deflated_sharpe_of(pnls: &[f64], trials: u64, sr_variance: Option<f64>) -> DeflatedSharpe {
    let m = moments(pnls);
    let sr = TradeSummary::of(pnls).sharpe_per_trade;
    deflated_sharpe(sr, pnls.len(), m.skew, m.kurtosis, trials, sr_variance)
}

// ---------------------------------------------------------------------------
// Curves

/// One point of an edge curve: the trades at one setting (a delay, a size).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct CurvePoint {
    pub x: f64,
    pub trades: usize,
    pub net_pnl: f64,
    /// Mean net P&L per trade (0 with no trades).
    pub edge: f64,
    /// Edge over the edge at the first point (NaN if that is not positive).
    pub retained: f64,
}

fn curve(results: &[(f64, &[f64])]) -> Vec<CurvePoint> {
    let mut pts: Vec<CurvePoint> = results
        .iter()
        .map(|(x, pnls)| {
            let s = TradeSummary::of(pnls);
            CurvePoint {
                x: *x,
                trades: s.trades,
                net_pnl: s.net_pnl,
                edge: s.mean_pnl,
                retained: f64::NAN,
            }
        })
        .collect();
    pts.sort_by(|a, b| a.x.total_cmp(&b.x));
    if let Some(first) = pts.first().map(|p| p.edge)
        && first > 0.0
    {
        for p in &mut pts {
            p.retained = p.edge / first;
        }
    }
    pts
}

/// The edge at `x`, linear between points; `None` outside them.
fn interpolate(pts: &[CurvePoint], x: f64) -> Option<f64> {
    let first = pts.first()?;
    if x < first.x || x > pts.last()?.x {
        return None;
    }
    for w in pts.windows(2) {
        if x <= w[1].x {
            let span = w[1].x - w[0].x;
            if span == 0.0 {
                return Some(w[1].edge);
            }
            return Some(w[0].edge + (w[1].edge - w[0].edge) * (x - w[0].x) / span);
        }
    }
    Some(first.edge)
}

/// The first `x` where the edge falls to `level` from above, linear between
/// points; `None` if it never does (or starts at or below it).
fn first_fall_to(pts: &[CurvePoint], level: f64) -> Option<f64> {
    if pts.first()?.edge <= level {
        return None;
    }
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b.edge <= level {
            return Some(a.x + (b.x - a.x) * (a.edge - level) / (a.edge - b.edge));
        }
    }
    None
}

/// Edge against entry delay.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DecayCurve {
    /// By delay (seconds), ascending.
    pub points: Vec<CurvePoint>,
    /// The delay at which the edge has halved from the first point's.
    pub half_life_s: Option<f64>,
    /// The delay at which the edge reaches zero.
    pub break_even_delay_s: Option<f64>,
    /// The delay promotion judges at (the 90th-percentile landing delay)
    /// and the edge there.
    pub p90_delay_s: Option<f64>,
    pub edge_at_p90: Option<f64>,
}

impl DecayCurve {
    /// The edge at a delay inside the curve, linear between points.
    pub fn edge_at(&self, delay_s: f64) -> Option<f64> {
        interpolate(&self.points, delay_s)
    }
}

/// Shapes the results of simulations at several entry delays (usually
/// [`DECAY_DELAYS_S`]): `(delay_s, the trades' P&L)` each.
pub fn decay_curve(results: &[(f64, &[f64])], p90_delay_s: Option<f64>) -> DecayCurve {
    let points = curve(results);
    let half = points
        .first()
        .filter(|p| p.edge > 0.0)
        .and_then(|p| first_fall_to(&points, p.edge / 2.0));
    DecayCurve {
        half_life_s: half,
        break_even_delay_s: first_fall_to(&points, 0.0),
        p90_delay_s,
        edge_at_p90: p90_delay_s.and_then(|d| interpolate(&points, d)),
        points,
    }
}

/// Edge against trade size.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CapacityCurve {
    /// By size (quote per trade), ascending. `edge` is per trade, in the
    /// accounting currency.
    pub points: Vec<CurvePoint>,
    /// Edge per unit of size at each point (a return), in the same order.
    pub edge_per_unit: Vec<f64>,
    /// The size with the largest edge per trade.
    pub best_size: Option<f64>,
    /// The size at which the edge per trade falls to zero.
    pub max_profitable_size: Option<f64>,
}

/// Shapes the results of simulations at several trade sizes: `(size, the
/// trades' P&L)` each.
pub fn capacity_curve(results: &[(f64, &[f64])]) -> CapacityCurve {
    let points = curve(results);
    let edge_per_unit = points
        .iter()
        .map(|p| if p.x > 0.0 { p.edge / p.x } else { f64::NAN })
        .collect();
    let best_size = points
        .iter()
        .filter(|p| p.trades > 0)
        .max_by(|a, b| a.edge.total_cmp(&b.edge).then(b.x.total_cmp(&a.x)))
        .map(|p| p.x);
    CapacityCurve {
        max_profitable_size: first_fall_to(&points, 0.0),
        edge_per_unit,
        best_size,
        points,
    }
}

// ---------------------------------------------------------------------------
// Missed against filled, tail loss, the promotion bound

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct MissedVsFilled {
    pub filled: TradeSummary,
    /// The missed trades' hypothetical results.
    pub missed: TradeSummary,
    /// Filled over filled and missed.
    pub fill_rate: f64,
    /// Mean missed minus mean filled, per trade.
    pub mean_difference: f64,
    /// Welch's t for that difference (NaN with fewer than two of either).
    pub welch_t: f64,
    /// The missed trades did better on average: fills are adversely
    /// selected.
    pub missed_better: bool,
}

pub fn missed_vs_filled(filled: &[f64], missed: &[f64]) -> MissedVsFilled {
    let (f, m) = (TradeSummary::of(filled), TradeSummary::of(missed));
    let total = f.trades + m.trades;
    let diff = if f.trades > 0 && m.trades > 0 {
        m.mean_pnl - f.mean_pnl
    } else {
        f64::NAN
    };
    let welch_t = if f.trades > 1 && m.trades > 1 {
        let se = (f.std_pnl.powi(2) / f.trades as f64 + m.std_pnl.powi(2) / m.trades as f64).sqrt();
        if se > 0.0 { diff / se } else { f64::NAN }
    } else {
        f64::NAN
    };
    MissedVsFilled {
        filled: f,
        missed: m,
        fill_rate: if total > 0 {
            f.trades as f64 / total as f64
        } else {
            f64::NAN
        },
        mean_difference: diff,
        welch_t,
        missed_better: diff > 0.0,
    }
}

/// The trades again, with a stated share of them a total loss (the token
/// can't be sold, the pool is drained): each trade keeps its result with
/// probability 1 − rate and loses its whole size otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct TailLoss {
    pub trades: usize,
    /// The stated total-loss rate per trade.
    pub total_loss_rate: f64,
    /// Quote at risk per trade (lost in full in the tail).
    pub size: f64,
    pub mean_pnl: f64,
    /// (1 − rate) · mean − rate · size.
    pub expected_pnl_per_trade: f64,
    /// Over all the trades.
    pub expected_net_pnl: f64,
    /// What the tail costs over all the trades: rate · (mean + size) each.
    pub expected_tail_cost: f64,
    /// The total-loss rate at which the expected result is zero (0 when
    /// the trades lose already).
    pub break_even_loss_rate: f64,
}

pub fn tail_loss(pnls: &[f64], size: f64, total_loss_rate: f64) -> TailLoss {
    let s = TradeSummary::of(pnls);
    let n = s.trades as f64;
    let q = total_loss_rate.clamp(0.0, 1.0);
    let per = (1.0 - q) * s.mean_pnl - q * size;
    TailLoss {
        trades: s.trades,
        total_loss_rate: q,
        size,
        mean_pnl: s.mean_pnl,
        expected_pnl_per_trade: per,
        expected_net_pnl: per * n,
        expected_tail_cost: q * (s.mean_pnl + size) * n,
        break_even_loss_rate: if s.mean_pnl > 0.0 {
            s.mean_pnl / (s.mean_pnl + size)
        } else {
            0.0
        },
    }
}

/// A one-sided lower confidence bound on the mean net P&L per trade.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct MeanBound {
    pub trades: usize,
    pub mean: f64,
    pub std_error: f64,
    pub confidence: f64,
    /// mean − t(confidence, n − 1) · s/√n; NaN with fewer than two trades.
    pub lower: f64,
}

impl MeanBound {
    /// The bound is above zero: the edge is positive at this confidence.
    pub fn positive(&self) -> bool {
        self.lower > 0.0
    }
}

pub fn mean_lower_bound(pnls: &[f64], confidence: f64) -> MeanBound {
    let s = TradeSummary::of(pnls);
    let n = s.trades;
    if n < 2 {
        return MeanBound {
            trades: n,
            mean: if n == 1 { s.mean_pnl } else { f64::NAN },
            std_error: f64::NAN,
            confidence,
            lower: f64::NAN,
        };
    }
    let se = s.std_pnl / (n as f64).sqrt();
    let t = student_t_quantile(confidence, (n - 1) as f64);
    MeanBound {
        trades: n,
        mean: s.mean_pnl,
        std_error: se,
        confidence,
        lower: s.mean_pnl - t * se,
    }
}

#[cfg(test)]
#[path = "stats_tests.rs"]
mod tests;
