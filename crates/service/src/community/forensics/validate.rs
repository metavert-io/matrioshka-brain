//! The validation suite (spec
//! docs/forensics-validation.md). Pure: no reads, no clock. `vjob` runs it
//! weekly, on the owner's request and on drift, and stores what it says.
//!
//! What it measures, for every behavioural (coordination) link type at
//! every strength it can take:
//!
//! - **Positives** are pairs joined by a paper trail (an ownership-channel
//!   link, moderate or strong) on the whole tape, by two routes chosen
//!   differently: the **funding route** (funding, transfers, lookup-table
//!   authority) and the **co-signed route** (transactions both signed).
//!   Each route's recall is reported on its own.
//! - **Masked funding**: the behaviour is computed on a copy of the tape
//!   with every funding-derived and paper-trail input removed (first
//!   funders and their times, how many each funded, every destination and
//!   rent-return target, the ownership map's paper trails), so the hubs those
//!   made are gone too. Does behaviour alone recover the pairs?
//! - **Time split**: graduates ordered by time; the earlier half fits the
//!   pairwise model, the later half is where everything is measured (the
//!   rule-based types have nothing fitted: they are measured exactly as a
//!   run computes them, on the later half).
//! - **Activity strata**: every pair of the later half's traders is in the
//!   stratum of its less active wallet (`cotrade::STRATA`); recall, the
//!   false-positive rate and the activity-matched false-positive rate are
//!   given per stratum.
//! - **PU-aware**: pairs without a paper trail are unlabelled, never
//!   "negative". The labelled precision (every flagged unlabelled pair
//!   counted wrong) is a lower bound; the share of related pairs a paper
//!   trail shows (the label frequency c) is estimated from the two routes'
//!   overlap (capture–recapture: positive dependence between the routes
//!   makes it too high, so the corrected precision too low: conservative),
//!   and the precision at the deployed base rate is the labelled precision
//!   over c. When the routes' recalls disagree (the labels aren't a fair
//!   sample of related pairs) or the overlap is too small, c is taken as 1.
//! - **Precision at the deployed base rate with a confidence interval**: the
//!   value written (and the gate reads) is the lower end of the 95%
//!   interval, never the point estimate.
//! - **Independence of the families** the two-family bar counts: for each
//!   pair of coordination families, the pairs both flag among unlabelled
//!   pairs against what independence gives within each stratum (and the
//!   same among positives); a pair of families counts only when its
//!   co-occurrence among unlabelled pairs is not significantly above
//!   [`MAX_LIFT`] times chance and each family flagged enough pairs to see.
//! - **Without the filters**: the same measurement with the confound filters
//!   off, to show what they are worth.
//! - **The pairwise model** (item 7): the training export (`mb-pairs/1`)
//!   from both halves, and, when a model is installed, its evaluation on the
//!   later half (AUC with an interval, calibration, and whether ordering the
//!   flagged pairs by it keeps the best first).
//!
//! It measures nothing and writes nothing when the data are too few
//! ([`MIN_TAPE_DAYS`], [`MIN_EVAL_COINS`], [`MIN_POSITIVES`]); a cell is
//! written only with [`MIN_FLAGGED`] flagged pairs or more.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use serde_json::{Value, json};

use super::confound;
use super::cotrade::STRATA;
use super::model::{self, Channel, Link, Strength, TYPES};
use super::pairs::{self, FEATURES, PairModel};
use super::prints;
use super::run::{self, Params, Rng};
use super::tape::{Id, Tape};

/// The suite's version (a change to what it measures or how is a new one).
pub const SUITE: &str = "validation/1";
/// The precision a behavioural type needs (decision C).
pub const BAR: f64 = super::serve::PUBLIC_PRECISION;
/// The fewest days of graduates a pass needs (both halves).
pub const MIN_TAPE_DAYS: f64 = 7.0;
/// The fewest graduates with `done` windows in the later half.
pub const MIN_EVAL_COINS: usize = 150;
/// The fewest paper-trail pairs among the later half's traders.
pub const MIN_POSITIVES: usize = 50;
/// The fewest flagged pairs a (type, strength) needs to be written.
pub const MIN_FLAGGED: usize = 50;
/// The fewest pairs both routes label before the label frequency is
/// estimated (else it is taken as 1).
pub const MIN_OVERLAP: usize = 20;
/// The fewest positives a route needs for its own recall to be compared.
pub const MIN_ROUTE: usize = 20;
/// The fewest flagged pairs each family needs for the independence check.
pub const MIN_FAMILY: usize = 50;
/// The fewest paper-trail pairs in the earlier half for a training export.
pub const MIN_TRAIN_POSITIVES: usize = 100;
/// Co-occurrence among unlabelled pairs above this many times chance is
/// dependence.
pub const MAX_LIFT: f64 = 3.0;
/// Without the filters, a setting combination used by more payers than
/// this links only the pairs among this many of them (chosen by the seed):
/// the measurement without the filters is sampled for such combinations,
/// and the report says so (F4). At most C(200, 2) = 19,900 pairs a
/// combination.
pub const UNFILTERED_SETTINGS_CAP: usize = 200;
/// Unlabelled pairs sampled per positive, within its stratum (half at
/// random, half among pairs that traded a coin together).
pub const NEG_PER_POS: usize = 20;
/// Failure examples kept per cell.
pub const FAILURES: usize = 5;
/// The normal quantile of the 95% intervals.
pub const Z: f64 = 1.96;
/// The model passes with an AUC whose interval's lower end is at least
/// this, a calibration error at most [`MODEL_ECE`], and an order that
/// keeps the labelled pairs first among the flagged ones.
pub const MODEL_AUC: f64 = 0.8;
pub const MODEL_ECE: f64 = 0.05;
/// The export's format.
pub const PAIRS_FORMAT: &str = "mb-pairs/1";
/// The coordination families the two-family bar counts that this suite
/// measures: the first three of `serve::COORD_FAMILIES`. The pattern
/// families (spec §11: overlap, playbook, price, lifecycle, rhythm) join
/// once the suite runs their methods; until then their types stay
/// unmeasured, so they never count toward the bar.
pub const FAMILIES: [&str; 3] = [
    super::serve::COORD_FAMILIES[0],
    super::serve::COORD_FAMILIES[1],
    super::serve::COORD_FAMILIES[2],
];

/// The suite's parameters.
#[derive(Clone, Debug)]
pub struct VParams {
    /// The analysis' parameters (as the runs use them).
    pub run: Params,
    /// The samples' seed.
    pub seed: u64,
    /// Also measure with the confound filters off.
    pub confound_check: bool,
    /// The days a link run reads (`community.wallets.link_days`): the
    /// window of the run-comparable baseline the drift watch compares runs
    /// with (F9). None: no baseline.
    pub run_days: Option<f64>,
}

impl Default for VParams {
    fn default() -> Self {
        VParams {
            run: Params {
                placebo: false,
                ..Params::default()
            },
            seed: 0x7661_6c69_6461_7465,
            confound_check: true,
            run_days: None,
        }
    }
}

/// A pair, smaller id first.
pub type Pair = (Id, Id);

fn pair(a: Id, b: Id) -> Pair {
    (a.min(b), a.max(b))
}

fn stratum(act: usize) -> usize {
    STRATA.iter().rposition(|lo| act >= *lo).unwrap_or(0)
}

fn round(x: f64, d: i32) -> f64 {
    let k = 10f64.powi(d);
    (x * k).round() / k
}

fn num(x: f64) -> Value {
    if x.is_finite() {
        json!(round(x, 6))
    } else {
        Value::Null
    }
}

/// The Wilson score interval of `k` of `n`: (share, lower, upper).
pub fn wilson(k: usize, n: usize) -> (f64, f64, f64) {
    if n == 0 {
        return (0.0, 0.0, 1.0);
    }
    let (k, n) = (k as f64, n as f64);
    let p = k / n;
    let z2 = Z * Z;
    let d = 1.0 + z2 / n;
    let c = (p + z2 / (2.0 * n)) / d;
    let h = Z * (p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt() / d;
    (p, (c - h).max(0.0), (c + h).min(1.0))
}

/// ln Γ(x) for x > 0 (Lanczos, g = 7, nine terms; about 15 digits).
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
        // Reflection.
        return (std::f64::consts::PI / (std::f64::consts::PI * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut a = G[0];
    let t = x + 7.5;
    for (i, g) in G.iter().enumerate().skip(1) {
        a += g / (x + i as f64);
    }
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + a.ln()
}

/// The continued fraction of the incomplete beta (modified Lentz).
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
    for m in 1..=100_000 {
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
        if (del - 1.0).abs() < 1e-15 {
            break;
        }
    }
    h
}

/// The regularised incomplete beta I_x(a, b).
fn beta_inc(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let ln_front = ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln();
    if x < (a + 1.0) / (a + b + 2.0) {
        (ln_front.exp() * beta_cf(a, b, x) / a).clamp(0.0, 1.0)
    } else {
        (1.0 - ln_front.exp() * beta_cf(b, a, 1.0 - x) / b).clamp(0.0, 1.0)
    }
}

/// P(X ≥ k) for X ~ Binomial(n, p): I_p(k, n − k + 1).
pub fn binom_at_least(k: usize, n: usize, p: f64) -> f64 {
    if k == 0 {
        return 1.0;
    }
    if k > n {
        return 0.0;
    }
    beta_inc(k as f64, (n - k + 1) as f64, p)
}

/// The Clopper–Pearson (exact) 95% interval of `k` of `n`: each end
/// one-sided at 2.5%, so the lower end is above the true share at most 2.5%
/// of the time at any n and share (Wilson's can be a little more often near
/// 0 and 1 at small n).
pub fn clopper_pearson(k: usize, n: usize) -> (f64, f64) {
    if n == 0 {
        return (0.0, 1.0);
    }
    let alpha: f64 = (1.0 - 0.95) / 2.0;
    // P(X ≥ k | p) rises with p: the lower end is where it reaches alpha,
    // the upper end where P(X ≥ k + 1 | p) reaches 1 − alpha.
    let solve = |k: usize, target: f64| {
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        for _ in 0..100 {
            let mid = 0.5 * (lo + hi);
            if binom_at_least(k, n, mid) < target {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    };
    let lower = if k == 0 {
        0.0
    } else if k == n {
        alpha.powf(1.0 / n as f64)
    } else {
        solve(k, alpha)
    };
    let upper = if k >= n {
        1.0
    } else if k == 0 {
        1.0 - alpha.powf(1.0 / n as f64)
    } else {
        solve(k + 1, 1.0 - alpha)
    };
    (lower, upper)
}

fn interval(k: usize, n: usize) -> Value {
    let (p, lo, hi) = wilson(k, n);
    json!({"value": num(p), "low": num(lo), "high": num(hi), "k": k, "n": n})
}

fn log_sum_exp(xs: &[f64]) -> f64 {
    let m = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if !m.is_finite() {
        return m;
    }
    m + xs.iter().map(|x| (x - m).exp()).sum::<f64>().ln()
}

/// P(X ≥ k) for X ~ Poisson(λ), in log space (no underflow at large λ).
pub fn poisson_at_least(k: usize, lambda: f64) -> f64 {
    if k == 0 {
        return 1.0;
    }
    if lambda <= 0.0 {
        return 0.0;
    }
    let ln_l = lambda.ln();
    // log P(X = i), iteratively.
    let log_pmf = |i: usize| -> f64 {
        let mut v = -lambda;
        for j in 1..=i {
            v += ln_l - (j as f64).ln();
        }
        v
    };
    if (k as f64) > lambda {
        // The upper tail directly: from k until the terms vanish.
        let mut terms = vec![];
        let mut v = log_pmf(k);
        let mut i = k;
        loop {
            terms.push(v);
            i += 1;
            v += ln_l - (i as f64).ln();
            if v < terms[0] - 40.0 || i > k + 100_000 {
                break;
            }
        }
        log_sum_exp(&terms).exp().clamp(0.0, 1.0)
    } else {
        let mut terms = vec![];
        let mut v = -lambda;
        for i in 0..k {
            if i > 0 {
                v += ln_l - (i as f64).ln();
            }
            terms.push(v);
        }
        (1.0 - log_sum_exp(&terms).exp()).clamp(0.0, 1.0)
    }
}

// ---- the data ----

/// The later (or earlier) half of a tape with every funding-derived and
/// paper-trail input masked: no first funders or funding times, no funded
/// counts, no destinations or rent-return targets, and of the ownership
/// map's links only its coordination ones (split holdings, same-slot
/// buying, a likely shared fee payer). Addresses keep their ids.
pub fn masked(t: &Tape, keep: &[u32]) -> Tape {
    restricted(t, keep, true)
}

/// The coins `keep` of a tape with everything a run reads (nothing masked):
/// a run's tape over a shorter span.
pub fn window(t: &Tape, keep: &[u32]) -> Tape {
    restricted(t, keep, false)
}

fn restricted(t: &Tape, keep: &[u32], mask: bool) -> Tape {
    let mut out = Tape {
        names: t.names.clone(),
        texts: t.texts.clone(),
        signers: t.signers.clone(),
        tips: t.tips.clone(),
        alts: t.alts.clone(),
        checked: t.checked.clone(),
        missing: t.missing,
        cut: t.cut,
        ..Tape::default()
    };
    let mut map: HashMap<u32, u32> = HashMap::new();
    for &c in keep {
        let i = out.coin(t.coins[c as usize].clone());
        map.insert(c, i);
    }
    out.from = out.coins.iter().map(|c| c.graduated_at).min().unwrap_or(0);
    out.to = out
        .coins
        .iter()
        .map(|c| c.graduated_at + 1)
        .max()
        .unwrap_or(0);
    for s in &t.swaps {
        if let Some(&c) = map.get(&s.coin) {
            let mut x = s.clone();
            x.coin = c;
            out.swaps.push(x);
        }
    }
    for u in &t.combos {
        if let Some(&c) = map.get(&u.coin) {
            let mut x = u.clone();
            x.coin = c;
            out.combos.push(x);
        }
    }
    for u in &t.alt_uses {
        if let Some(&c) = map.get(&u.coin) {
            let mut x = u.clone();
            x.coin = c;
            out.alt_uses.push(x);
        }
    }
    if !mask {
        out.funders = t.funders.clone();
        out.funded = t.funded.clone();
        for d in &t.dests {
            let coins: Vec<u32> = d.coins.iter().filter_map(|c| map.get(c).copied()).collect();
            if !coins.is_empty() {
                let mut x = d.clone();
                x.coins = coins;
                out.dests.push(x);
            }
        }
    }
    for o in &t.own1 {
        let Some(&c) = map.get(&o.coin) else { continue };
        let coordination = match (o.kind.as_str(), o.strength.as_str(), o.how.as_deref()) {
            ("split", _, _) => true,
            ("bundle" | "fee_payer", s, _) => s != "certain",
            ("creator", _, Some("same_slot")) => true,
            _ => false,
        };
        if coordination || !mask {
            let mut x = o.clone();
            x.coin = c;
            out.own1.push(x);
        }
    }
    out
}

/// The paper-trail pairs (moderate or strong ownership links) on the whole
/// tape, by route: 1 the funding route (funding, transfers, lookup-table
/// authority), 2 the co-signed route.
#[derive(Clone, Debug, Default)]
pub struct Labels {
    pub routes: HashMap<Pair, u8>,
    pub kinds: BTreeMap<&'static str, usize>,
}

pub const FUNDING_ROUTE: u8 = 1;
pub const CO_SIGNED: u8 = 2;

impl Labels {
    pub fn route(&self, p: &Pair) -> u8 {
        self.routes.get(p).copied().unwrap_or(0)
    }
}

pub fn labels(t: &Tape, p: &Params) -> Labels {
    let p = Params {
        filters: true,
        ..p.clone()
    };
    let c = confound::classify(t, &p);
    let mut out = Labels::default();
    for l in prints::links(t, &c, &p) {
        if l.channel() != Channel::Ownership || l.strength < Strength::Moderate || l.from == l.to {
            continue;
        }
        let r = if l.ty().family == "co_signed" {
            CO_SIGNED
        } else {
            FUNDING_ROUTE
        };
        *out.routes.entry(l.pair()).or_default() |= r;
        *out.kinds.entry(l.kind).or_default() += 1;
    }
    out
}

/// The later half's traders and every pair of them by stratum.
#[derive(Clone, Debug, Default)]
pub struct Pop {
    pub traders: HashSet<Id>,
    pub act: HashMap<Id, usize>,
    /// Pairs per stratum (the population).
    pub pairs: [u64; 4],
    /// Wallets at each stratum's activity or above, in address order.
    pub at_least: [Vec<Id>; 4],
    /// The coins each wallet entered.
    pub coins_of: HashMap<Id, BTreeSet<u32>>,
    /// Each coin's entrants (address order) and each wallet's latest
    /// graduation (µs).
    pub entrants: Vec<Vec<Id>>,
    /// The coins two wallets or more entered (where "together" pairs are drawn).
    pub shared_coins: Vec<u32>,
    pub latest_us: HashMap<Id, i64>,
}

fn choose2(n: usize) -> u64 {
    let n = n as u64;
    n * n.saturating_sub(1) / 2
}

impl Pop {
    pub fn of(t: &Tape) -> Pop {
        let mut pop = Pop::default();
        for s in &t.swaps {
            pop.traders.insert(s.wallet);
        }
        let entries = confound::entries(t);
        let mut entrants: Vec<BTreeSet<Id>> = vec![BTreeSet::new(); t.coins.len()];
        for (w, coin) in entries.keys() {
            pop.coins_of.entry(*w).or_default().insert(*coin);
            entrants[*coin as usize].insert(*w);
        }
        for w in &pop.traders {
            let n = pop.coins_of.get(w).map_or(0, BTreeSet::len);
            pop.act.insert(*w, n);
            let latest = pop
                .coins_of
                .get(w)
                .into_iter()
                .flatten()
                .map(|c| t.coins[*c as usize].graduated_at * 1_000_000)
                .max()
                .unwrap_or(t.from * 1_000_000);
            pop.latest_us.insert(*w, latest);
        }
        let mut all: Vec<Id> = pop.traders.iter().copied().collect();
        all.sort_by(|a, b| t.name(*a).cmp(t.name(*b)));
        for (s, lo) in STRATA.iter().enumerate() {
            pop.at_least[s] = all.iter().copied().filter(|w| pop.act[w] >= *lo).collect();
        }
        for s in 0..STRATA.len() {
            let next = pop.at_least.get(s + 1).map_or(0, Vec::len);
            pop.pairs[s] = choose2(pop.at_least[s].len()) - choose2(next);
        }
        pop.entrants = entrants
            .into_iter()
            .map(|e| {
                let mut v: Vec<Id> = e.into_iter().collect();
                v.sort_by(|a, b| t.name(*a).cmp(t.name(*b)));
                v
            })
            .collect();
        pop.shared_coins = (0..pop.entrants.len() as u32)
            .filter(|c| pop.entrants[*c as usize].len() >= 2)
            .collect();
        pop
    }

    pub fn has(&self, p: &Pair) -> bool {
        p.0 != p.1 && self.traders.contains(&p.0) && self.traders.contains(&p.1)
    }

    pub fn stratum(&self, p: &Pair) -> usize {
        let a = self.act.get(&p.0).copied().unwrap_or(0);
        let b = self.act.get(&p.1).copied().unwrap_or(0);
        stratum(a.min(b))
    }

    pub fn shared(&self, p: &Pair) -> usize {
        match (self.coins_of.get(&p.0), self.coins_of.get(&p.1)) {
            (Some(a), Some(b)) => a.intersection(b).count(),
            _ => 0,
        }
    }

    pub fn total(&self) -> u64 {
        self.pairs.iter().sum()
    }
}

/// The label frequency: the share of related pairs a paper trail shows.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelFreq {
    pub c: f64,
    /// The spread of log c that puts c's 97.5% upper end at
    /// c · exp(Z √var_log) ([`LabelFreq::high`]); 0 when not estimated.
    pub var_log: f64,
    pub estimated: bool,
    pub funding: usize,
    pub co_signed: usize,
    pub both: usize,
    pub any: usize,
}

impl LabelFreq {
    /// Capture–recapture over the two routes among the population's
    /// positives: the funding route's capture rate among co-signed pairs
    /// estimates its rate among all related pairs.
    pub fn of(funding: usize, co_signed: usize, both: usize, any: usize) -> LabelFreq {
        let mut f = LabelFreq {
            c: 1.0,
            var_log: 0.0,
            estimated: false,
            funding,
            co_signed,
            both,
            any,
        };
        if both >= MIN_OVERLAP && co_signed >= MIN_OVERLAP && funding > 0 {
            let c1 = both as f64 / co_signed as f64;
            let c = any as f64 * c1 / funding as f64;
            if c < 1.0 {
                // c's upper end from the exact (Clopper–Pearson) upper end of
                // the funding route's capture rate among co-signed pairs: a
                // spread that doesn't vanish as the rate nears 1 (the Wald
                // variance (1 − c1)/(n c1) does).
                let (_, c1_hi) = clopper_pearson(both, co_signed);
                let hi = (any as f64 * c1_hi / funding as f64).min(1.0);
                f.c = c;
                f.var_log = ((hi / c).ln() / Z).powi(2);
                f.estimated = true;
            }
        }
        f
    }

    /// The 97.5% upper end of c (at most 1).
    pub fn high(&self) -> f64 {
        if !self.estimated {
            return 1.0;
        }
        let h = self.c * (Z * self.var_log.max(0.0).sqrt()).exp();
        // An upper end at 1 (rounding included) is 1: no correction.
        if h >= 1.0 - 1e-9 { 1.0 } else { h }
    }

    /// Whether the correction may be used on a cell whose labelled share is
    /// `tp` of `f`: not when that share is above c's upper end (more of the
    /// cell's pairs carry a paper trail than related pairs ever do: the
    /// labels aren't a fair sample of related pairs for it, so the
    /// correction would overstate its precision).
    pub fn fits(&self, tp: usize, f: usize) -> bool {
        f > 0 && (tp as f64 / f as f64) <= self.high()
    }

    fn json(&self) -> Value {
        json!({
            "c": num(self.c), "estimated": self.estimated,
            "funding_route": self.funding, "co_signed": self.co_signed, "both": self.both, "any": self.any,
            "words": if self.estimated {
                format!("About {:.0}% of related pairs carry a paper trail (from the two routes' overlap: {} of {} co-signed pairs also have a funding-route trail); the precision is corrected for the related pairs without one.", self.c * 100.0, self.both, self.co_signed)
            } else {
                "Not estimated (the two routes overlap in too few pairs): every flagged pair without a paper trail counts as wrong, so the precision is a lower bound.".to_string()
            },
        })
    }
}

/// The precision a cell is gated on (and its corrected point estimate when
/// the label frequency is used): the exact (Clopper–Pearson) 97.5% lower end
/// of the labelled precision over the 97.5% upper end of the label frequency
/// c. Each end misses at most 2.5% of the time, so the quotient is above the
/// precision at the deployed base rate at most 5% of the time and, in the
/// suite's simulation, under 2.5% at 50 flagged pairs for every precision
/// from 0.9 to 1 (`validate::tests`). Without the frequency (not estimated,
/// the routes disagree, or the cell's labelled share is above c's upper end:
/// [`LabelFreq::fits`]) it is the labelled precision's exact lower end.
/// Never above 1, and 1 only with every flagged pair labelled and no
/// correction.
pub fn gate_precision(tp: usize, f: usize, lf: &LabelFreq, use_c: bool) -> (f64, Option<f64>) {
    if f == 0 {
        return (0.0, None);
    }
    let (lo, _) = clopper_pearson(tp, f);
    if !use_c || !lf.estimated || tp == 0 || !lf.fits(tp, f) {
        return (lo, None);
    }
    let p = tp as f64 / f as f64;
    let low = (lo / lf.high()).min(1.0);
    (low, Some((p / lf.c).min(1.0)))
}

// ---- measuring ----

/// One measured cell (or the two-family rule).
#[derive(Clone, Debug)]
pub struct Measured {
    pub kind: String,
    pub strength: String,
    pub flagged: usize,
    pub labelled: usize,
    pub gate: f64,
    pub labelled_precision: f64,
    pub enough: bool,
    pub passed: bool,
    pub base_rate: f64,
    pub json: Value,
}

struct Ctx<'a> {
    pop: &'a Pop,
    labels: &'a Labels,
    lf: &'a LabelFreq,
    /// Positives in the population per stratum, by route.
    pos: [[usize; 3]; 4],
    pos_any: usize,
}

impl<'a> Ctx<'a> {
    fn new(pop: &'a Pop, labels: &'a Labels, lf: &'a LabelFreq) -> Ctx<'a> {
        let mut pos = [[0usize; 3]; 4];
        let mut any = 0;
        for (p, r) in &labels.routes {
            if !pop.has(p) {
                continue;
            }
            let s = pop.stratum(p);
            pos[s][0] += 1;
            any += 1;
            if r & FUNDING_ROUTE != 0 {
                pos[s][1] += 1;
            }
            if r & CO_SIGNED != 0 {
                pos[s][2] += 1;
            }
        }
        Ctx {
            pop,
            labels,
            lf,
            pos,
            pos_any: any,
        }
    }

    fn route_total(&self, i: usize) -> usize {
        self.pos.iter().map(|x| x[i]).sum()
    }

    fn measure(&self, kind: &str, strength: &str, flagged: &BTreeSet<Pair>) -> Measured {
        let mut f = [0usize; 4];
        let mut tp = [[0usize; 3]; 4];
        for p in flagged {
            let s = self.pop.stratum(p);
            f[s] += 1;
            let r = self.labels.route(p);
            if r != 0 {
                tp[s][0] += 1;
            }
            if r & FUNDING_ROUTE != 0 {
                tp[s][1] += 1;
            }
            if r & CO_SIGNED != 0 {
                tp[s][2] += 1;
            }
        }
        let n: usize = f.iter().sum();
        let k: usize = tp.iter().map(|x| x[0]).sum();
        let k1: usize = tp.iter().map(|x| x[1]).sum();
        let k2: usize = tp.iter().map(|x| x[2]).sum();
        let (n1, n2) = (self.route_total(1), self.route_total(2));
        // Do the two routes' recalls agree? (Are the labels a fair sample of
        // related pairs, as the correction assumes?)
        let fair = if n1 >= MIN_ROUTE && n2 >= MIN_ROUTE {
            let (_, lo1, hi1) = wilson(k1, n1);
            let (_, lo2, hi2) = wilson(k2, n2);
            lo1 <= hi2 && lo2 <= hi1
        } else {
            true
        };
        let (gate, pu) = gate_precision(k, n, self.lf, fair);
        let fits = !self.lf.estimated || n == 0 || self.lf.fits(k, n);
        let (p_lab, ..) = wilson(k, n);
        let total = self.pop.total().max(1) as f64;
        // The deployed base rate with the label frequency this cell used.
        let c = if pu.is_some() { self.lf.c } else { 1.0 };
        let base = self.pos_any as f64 / (c * total);
        // Per stratum: recall, the false-positive rate over every unlabelled
        // pair (exact: no sample), and the activity-matched rate.
        let mut strata = vec![];
        let mut matched = 0.0;
        for s in 0..STRATA.len() {
            let pos = self.pos[s][0];
            let unl = (self.pop.pairs[s] as f64 - pos as f64).max(1.0);
            let fpr = (f[s] - tp[s][0]) as f64 / unl;
            if self.pos_any > 0 {
                matched += pos as f64 / self.pos_any as f64 * fpr;
            }
            strata.push(json!({
                "stratum": s, "from_coins": STRATA[s], "population": self.pop.pairs[s],
                "positives": pos, "flagged": f[s], "labelled": tp[s][0],
                "recall": if pos > 0 { num(tp[s][0] as f64 / pos as f64) } else { Value::Null },
                "false_positive_rate": num(fpr),
            }));
        }
        let recall = if self.pos_any > 0 {
            k as f64 / self.pos_any as f64
        } else {
            0.0
        };
        let lift = if matched > 0.0 {
            num(recall / matched)
        } else {
            Value::Null
        };
        let enough = n >= MIN_FLAGGED;
        let passed = enough && gate >= BAR;
        let json = json!({
            "type": kind, "strength": strength,
            "family": model::of(kind).map(|t| t.family),
            "flagged": n, "labelled": k, "enough": enough, "passed": passed,
            "precision": {
                "gate": num(gate),
                "labelled": interval(k, n),
                "corrected": pu.map(num),
                "label_frequency_used": pu.is_some(),
                "label_frequency_high": num(self.lf.high()),
                "label_frequency_fits": fits,
                "lower_end": "Clopper–Pearson",
                "routes_agree": fair,
            },
            "recall": {
                "any": interval(k, self.pos_any),
                "funding_route": interval(k1, n1),
                "co_signed": interval(k2, n2),
            },
            "false_positive_rate_matched": num(matched),
            "lift": lift,
            "base_rate": num(base),
            "strata": strata,
        });
        Measured {
            kind: kind.to_string(),
            strength: strength.to_string(),
            flagged: n,
            labelled: k,
            gate,
            labelled_precision: p_lab,
            enough,
            passed,
            base_rate: base,
            json,
        }
    }
}

/// What the masked analysis flagged among the population: each
/// (type, strength)'s pairs, each pair's families, one link per cell and
/// pair (failure examples).
#[derive(Default)]
struct Flags<'a> {
    cells: BTreeMap<(&'static str, Strength), BTreeSet<Pair>>,
    families: BTreeMap<Pair, BTreeSet<&'static str>>,
    links: HashMap<(&'static str, Strength, Pair), &'a Link>,
    outside: usize,
}

fn flags<'a>(links: &'a [Link], pop: &Pop) -> Flags<'a> {
    let mut f = Flags::default();
    for l in links {
        if l.channel() != Channel::Coordination {
            continue;
        }
        let p = l.pair();
        if !pop.has(&p) {
            f.outside += 1;
            continue;
        }
        f.cells.entry((l.kind, l.strength)).or_default().insert(p);
        f.families.entry(p).or_default().insert(l.ty().family);
        f.links.entry((l.kind, l.strength, p)).or_insert(l);
    }
    f
}

fn example(l: &Link, pop: &Pop, t: &Tape, internal: bool) -> Value {
    let p = l.pair();
    let s = l.stat.as_ref();
    let mut v = json!({
        "type": l.kind, "strength": l.strength.word(), "stratum": pop.stratum(&p),
        "coins_both_entered": pop.shared(&p),
        "support": s.map(|s| s.support), "shared_coins": s.map(|s| s.shared),
        "expected": s.map(|s| num(s.expected)), "q": s.map(|s| num(s.q)),
        "base_rate": l.base,
    });
    if internal {
        v["a"] = json!(t.name(p.0));
        v["b"] = json!(t.name(p.1));
        v["words"] = json!(model::words(l, &|i| super::short(t.name(i)), t.coins.len()));
    }
    v
}

/// The independence check of one pair of families: the pairs both flag
/// among unlabelled pairs against what independence gives within each
/// stratum, after taking out the related pairs without a paper trail that
/// the label frequency says are among them (they fire both families as the
/// labelled ones do). Dependent when that excess is significantly above
/// [`MAX_LIFT`] times chance **and** larger than the bar's error allowance
/// of the pairs both families flag (it would let more unrelated pairs over
/// the two-family bar than the bar tolerates); not enough when either family
/// flagged fewer than [`MIN_FAMILY`] pairs.
fn independence(
    a: &str,
    b: &str,
    fl: &Flags,
    pop: &Pop,
    labels: &Labels,
    ctx: &Ctx,
) -> (Value, bool) {
    let mut n = [[0usize; 3]; 4]; // unlabelled: A, B, both
    let mut m = [[0usize; 3]; 4]; // labelled
    let (mut na, mut nb) = (0usize, 0usize);
    for (p, fams) in &fl.families {
        let (ha, hb) = (fams.contains(a), fams.contains(b));
        if !ha && !hb {
            continue;
        }
        na += usize::from(ha);
        nb += usize::from(hb);
        let s = pop.stratum(p);
        let row = if labels.route(p) != 0 {
            &mut m[s]
        } else {
            &mut n[s]
        };
        row[0] += usize::from(ha);
        row[1] += usize::from(hb);
        row[2] += usize::from(ha && hb);
    }
    let (mut e_u, mut o_u, mut e_l, mut o_l) = (0.0, 0usize, 0.0, 0usize);
    for s in 0..STRATA.len() {
        let pos = ctx.pos[s][0];
        let unl = pop.pairs[s] as f64 - pos as f64;
        if unl > 0.0 {
            e_u += n[s][0] as f64 * n[s][1] as f64 / unl;
        }
        o_u += n[s][2];
        if pos > 0 {
            e_l += m[s][0] as f64 * m[s][1] as f64 / pos as f64;
        }
        o_l += m[s][2];
    }
    // Related pairs without a paper trail among the unlabelled ones.
    let hidden = if ctx.lf.estimated {
        o_l as f64 * (1.0 - ctx.lf.c) / ctx.lf.c
    } else {
        0.0
    };
    let excess = (o_u as f64 - hidden).max(0.0);
    let p_dep = poisson_at_least(excess.round() as usize, MAX_LIFT * e_u);
    let allowance = (1.0 - BAR) * (o_u + o_l) as f64;
    let verdict = if na < MIN_FAMILY || nb < MIN_FAMILY {
        "not_enough"
    } else if excess >= 1.0 && p_dep < 0.05 && excess > allowance {
        "dependent"
    } else {
        "independent"
    };
    let lift = |o: f64, e: f64| if e > 0.0 { num(o / e) } else { Value::Null };
    let key = family_key(a, b);
    (
        json!({
            "families": key, "verdict": verdict,
            "flagged": {a: na, b: nb},
            "unlabelled": {"both": o_u, "related_without_trail": num(hidden), "excess": num(excess),
                           "expected_if_independent": num(e_u), "lift": lift(excess, e_u),
                           "p_above_max_lift": num(p_dep), "allowance": num(allowance)},
            "positives": {"both": o_l, "expected_if_independent": num(e_l), "lift": lift(o_l as f64, e_l)},
            "max_lift": MAX_LIFT,
        }),
        verdict == "independent",
    )
}

/// "settings+timing": a family pair's key (sorted).
pub fn family_key(a: &str, b: &str) -> String {
    if a <= b {
        format!("{a}+{b}")
    } else {
        format!("{b}+{a}")
    }
}

/// Each behavioural type and strength's flagged pairs in a run's links and
/// how many of them a paper trail (an ownership link, moderate or strong)
/// joins in the same run: the drift watch's measure, computed the same way
/// on a run (`vjob::watch`) and on the validation pass's run-comparable
/// baseline ([`run_baseline`]). Rows are `(a, b, type, channel, strength)`.
pub fn live_shares<'a>(
    rows: impl Iterator<Item = (&'a str, &'a str, &'a str, &'a str, &'a str)> + Clone,
) -> BTreeMap<(String, String), (usize, usize)> {
    let key = |a: &str, b: &str| {
        if a <= b {
            (a.to_string(), b.to_string())
        } else {
            (b.to_string(), a.to_string())
        }
    };
    let trails: HashSet<(String, String)> = rows
        .clone()
        .filter(|r| r.3 == "ownership" && r.4 != "weak")
        .map(|r| key(r.0, r.1))
        .collect();
    let mut cells: BTreeMap<(String, String), HashSet<(String, String)>> = BTreeMap::new();
    for r in rows.filter(|r| r.3 == "coordination") {
        cells
            .entry((r.2.to_string(), r.4.to_string()))
            .or_default()
            .insert(key(r.0, r.1));
    }
    cells
        .into_iter()
        .map(|(k, ps)| {
            let n = ps.iter().filter(|x| trails.contains(*x)).count();
            (k, (ps.len(), n))
        })
        .collect()
}

/// The coins of a tape's latest `days` of graduates (its newest graduate's
/// time back), oldest first; `None` when the tape doesn't reach that far
/// back (its oldest graduate is more than half a day inside the window).
pub fn latest_days(t: &Tape, days: f64) -> Option<Vec<u32>> {
    let newest = t.coins.iter().map(|c| c.graduated_at).max()?;
    let oldest = t.coins.iter().map(|c| c.graduated_at).min()?;
    let cutoff = newest - (days * 86_400.0).round() as i64;
    if oldest > cutoff + 43_200 {
        return None;
    }
    Some(
        (0..t.coins.len() as u32)
            .filter(|c| t.coins[*c as usize].graduated_at >= cutoff)
            .collect(),
    )
}

/// The run-comparable baseline (F9): a run's analysis over the tape's
/// latest `days` (unmasked, with the filters, as the link job reads it),
/// and each behavioural cell's share of flagged pairs with a paper trail in
/// it ([`live_shares`] over the run's records, as `vjob::watch` reads a
/// run). The drift watch compares a run's share with this, never with the
/// masked labelled precision.
pub fn run_baseline(t: &Tape, p: &Params, days: f64) -> BTreeMap<(String, String), (usize, usize)> {
    // A tape shorter than the window: all of it.
    let keep = latest_days(t, days).unwrap_or_else(|| (0..t.coins.len() as u32).collect());
    let w = window(t, &keep);
    let a = run::analyse(&w, p);
    let rows = super::job::records(&w, &a).0;
    live_shares(rows.iter().map(|r| {
        (
            r.a.as_str(),
            r.b.as_str(),
            r.kind.as_str(),
            r.channel.as_str(),
            r.strength.as_str(),
        )
    }))
}

/// Which setting combinations the measurement without the filters samples
/// (used by more than `cap` payers among the later half's), and the pairs
/// it leaves out: counted from the combinations' users, never paired.
fn settings_sampled(t: &Tape, cap: usize) -> Value {
    let mut users: HashMap<&super::tape::Combo, HashSet<Id>> = HashMap::new();
    for u in t.combos.iter().filter(|u| u.combo.informative()) {
        users.entry(&u.combo).or_default().insert(u.payer);
    }
    let (mut combos, mut left_out, mut largest) = (0usize, 0u64, 0usize);
    for us in users.values().filter(|u| u.len() > cap) {
        combos += 1;
        left_out += choose2(us.len()) - choose2(cap);
        largest = largest.max(us.len());
    }
    json!({
        "sampled": combos > 0, "cap": cap, "combinations": combos, "largest": largest,
        "pairs_left_out": left_out,
        "words": if combos > 0 {
            format!("Sampled: {combos} setting combination{} used by more than {cap} payers (the largest by {largest}) link only the pairs among {cap} of their payers, chosen by the seed, so the same_settings figures without the filters are from a sample.", if combos == 1 { "" } else { "s" })
        } else {
            "Not sampled: no setting combination has more than the cap's payers.".to_string()
        },
    })
}

// ---- the pairwise model's data ----

/// One row of the training export.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub eval: bool,
    pub t_us: i64,
    pub stratum: usize,
    pub label: bool,
    pub route: u8,
    pub sample: &'static str,
    pub pair: Pair,
    pub x: Vec<f64>,
}

fn sample_random(pop: &Pop, s: usize, skip: &dyn Fn(&Pair) -> bool, rng: &mut Rng) -> Option<Pair> {
    let ws = &pop.at_least[s];
    if ws.len() < 2 {
        return None;
    }
    for _ in 0..400 {
        let a = ws[rng.range(0, ws.len() as i64) as usize];
        let b = ws[rng.range(0, ws.len() as i64) as usize];
        let p = pair(a, b);
        if a == b || pop.stratum(&p) != s || skip(&p) {
            continue;
        }
        return Some(p);
    }
    None
}

fn sample_together(
    pop: &Pop,
    s: usize,
    skip: &dyn Fn(&Pair) -> bool,
    rng: &mut Rng,
) -> Option<Pair> {
    let coins = &pop.shared_coins;
    if coins.is_empty() {
        return None;
    }
    for _ in 0..800 {
        let e = &pop.entrants[coins[rng.range(0, coins.len() as i64) as usize] as usize];
        let a = e[rng.range(0, e.len() as i64) as usize];
        let b = e[rng.range(0, e.len() as i64) as usize];
        let p = pair(a, b);
        if a == b || pop.stratum(&p) != s || skip(&p) {
            continue;
        }
        return Some(p);
    }
    None
}

/// The rows of one half: every positive among its traders, and
/// [`NEG_PER_POS`] unlabelled pairs per positive within its stratum (half
/// at random over the population, half among pairs that entered a coin
/// together), each pair once. Features come from that half's tape alone, so
/// a pair active in both halves is two independent rows (the time split
/// keeps the halves' behaviour apart, never their pairs). `c` is that half's
/// complete classification ([`run::confounds`], copy-traders included, as
/// the evaluation and the ranking use it).
fn half_rows(
    t: &Tape,
    c: &confound::Confounds,
    eval: bool,
    labels: &Labels,
    rng: &mut Rng,
    p: &Params,
) -> Vec<Row> {
    let pop = Pop::of(t);
    let ctx = pairs::Ctx::new(t, c, p.delta);
    let mut pos: Vec<(Pair, u8)> = labels
        .routes
        .iter()
        .filter(|(p, _)| pop.has(p))
        .map(|(p, r)| (*p, *r))
        .collect();
    pos.sort_by(|x, y| (t.name(x.0.0), t.name(x.0.1)).cmp(&(t.name(y.0.0), t.name(y.0.1))));
    let mut taken: HashSet<Pair> = pos.iter().map(|x| x.0).collect();
    let mut rows = vec![];
    let row = |p: Pair, label: bool, route: u8, sample: &'static str| Row {
        eval,
        t_us: pop.latest_us[&p.0].max(pop.latest_us[&p.1]),
        stratum: pop.stratum(&p),
        label,
        route,
        sample,
        pair: p,
        x: ctx.features(p.0, p.1),
    };
    for (p, r) in &pos {
        rows.push(row(*p, true, *r, "positive"));
        let s = pop.stratum(p);
        for k in 0..NEG_PER_POS {
            let skip = |q: &Pair| labels.route(q) != 0 || taken.contains(q);
            let got = if k % 2 == 0 {
                sample_random(&pop, s, &skip, rng).map(|q| (q, "random"))
            } else {
                sample_together(&pop, s, &skip, rng).map(|q| (q, "together"))
            };
            if let Some((q, kind)) = got {
                taken.insert(q);
                rows.push(row(q, false, 0, kind));
            }
        }
    }
    rows
}

/// The training export's CSV (`mb-pairs/1`): no addresses.
pub fn csv(rows: &[Row]) -> String {
    let mut s = String::from("period,t_us,stratum,label,route,sample");
    for f in FEATURES {
        s.push(',');
        s.push_str(f);
    }
    s.push('\n');
    for r in rows {
        let route = match r.route {
            0 => "",
            FUNDING_ROUTE => "funding",
            CO_SIGNED => "co_signed",
            _ => "both",
        };
        let _ = write!(
            s,
            "{},{},{},{},{},{}",
            if r.eval { "eval" } else { "fit" },
            r.t_us,
            r.stratum,
            u8::from(r.label),
            route,
            r.sample
        );
        for x in &r.x {
            s.push(',');
            if x.is_finite() {
                let _ = write!(s, "{x}");
            }
        }
        s.push('\n');
    }
    s
}

/// The Mann–Whitney AUC of labelled over unlabelled scores (ties half).
pub fn auc(pos: &[f64], neg: &[f64]) -> f64 {
    if pos.is_empty() || neg.is_empty() {
        return f64::NAN;
    }
    let mut all: Vec<(f64, bool)> = pos
        .iter()
        .map(|x| (*x, true))
        .chain(neg.iter().map(|x| (*x, false)))
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut rank_sum = 0.0;
    let mut i = 0;
    while i < all.len() {
        let mut j = i;
        while j < all.len() && all[j].0 == all[i].0 {
            j += 1;
        }
        let r = (i + j + 1) as f64 / 2.0;
        rank_sum += r * all[i..j].iter().filter(|x| x.1).count() as f64;
        i = j;
    }
    let (n1, n0) = (pos.len() as f64, neg.len() as f64);
    (rank_sum - n1 * (n1 + 1.0) / 2.0) / (n1 * n0)
}

/// The AUC's 95% interval (Hanley–McNeil).
pub fn auc_interval(a: f64, n1: usize, n0: usize) -> (f64, f64) {
    if !a.is_finite() || n1 == 0 || n0 == 0 {
        return (0.0, 1.0);
    }
    let (n1, n0) = (n1 as f64, n0 as f64);
    let q1 = a / (2.0 - a);
    let q2 = 2.0 * a * a / (1.0 + a);
    let v = (a * (1.0 - a) + (n1 - 1.0) * (q1 - a * a) + (n0 - 1.0) * (q2 - a * a)) / (n1 * n0);
    let se = v.max(0.0).sqrt();
    ((a - Z * se).max(0.0), (a + Z * se).min(1.0))
}

fn model_eval(
    m: &PairModel,
    rows: &[Row],
    flagged: &BTreeSet<Pair>,
    labels: &Labels,
    ctx: &pairs::Ctx,
    window_days: f64,
) -> (Value, bool) {
    let eval: Vec<&Row> = rows.iter().filter(|r| r.eval).collect();
    let scored: Vec<(f64, bool)> = eval.iter().map(|r| (m.score(&r.x), r.label)).collect();
    let pos: Vec<f64> = scored.iter().filter(|x| x.1).map(|x| x.0).collect();
    let neg: Vec<f64> = scored.iter().filter(|x| !x.1).map(|x| x.0).collect();
    let a = auc(&pos, &neg);
    let (lo, hi) = auc_interval(a, pos.len(), neg.len());
    // Calibration: ten equal bins of the score.
    let mut bins = vec![(0usize, 0.0f64, 0usize); 10];
    for (s, l) in &scored {
        let b = ((s * 10.0) as usize).min(9);
        bins[b].0 += 1;
        bins[b].1 += s;
        bins[b].2 += usize::from(*l);
    }
    let n = scored.len().max(1) as f64;
    let mut ece = 0.0;
    let reliability: Vec<Value> = bins
        .iter()
        .enumerate()
        .filter(|(_, b)| b.0 > 0)
        .map(|(i, b)| {
            let mean = b.1 / b.0 as f64;
            let share = b.2 as f64 / b.0 as f64;
            ece += b.0 as f64 / n * (mean - share).abs();
            json!({"bin": i, "n": b.0, "mean_score": num(mean), "labelled_share": num(share)})
        })
        .collect();
    // Ordering the flagged pairs: do the best-scored keep the labelled first?
    let mut fl: Vec<(f64, Pair)> = flagged
        .iter()
        .map(|p| (m.score(&ctx.features(p.0, p.1)), *p))
        .collect();
    fl.sort_by(|x, y| y.0.total_cmp(&x.0).then(x.1.cmp(&y.1)));
    let lab = |v: &[(f64, Pair)]| {
        if v.is_empty() {
            0.0
        } else {
            v.iter().filter(|x| labels.route(&x.1) != 0).count() as f64 / v.len() as f64
        }
    };
    let all = lab(&fl);
    let top = lab(&fl[..fl.len().div_ceil(2)]);
    let mut reasons = vec![];
    if pos.len() < MIN_POSITIVES {
        reasons.push(format!(
            "{} paper-trail pairs in the later half's sample (at least {MIN_POSITIVES})",
            pos.len()
        ));
    }
    if lo.is_nan() || lo < MODEL_AUC {
        reasons.push(format!("AUC's lower end {lo:.3} is under {MODEL_AUC}"));
    }
    if ece.is_nan() || ece > MODEL_ECE {
        reasons.push(format!("calibration error {ece:.3} is over {MODEL_ECE}"));
    }
    if fl.len() >= 2 && top < all {
        reasons.push(format!(
            "ordering the flagged pairs by the model lowers the labelled share at the top ({top:.3} against {all:.3})"
        ));
    }
    let passed = reasons.is_empty();
    (
        json!({
            "positives": pos.len(), "unlabelled": neg.len(),
            "auc": {"value": num(a), "low": num(lo), "high": num(hi), "words": "PU AUC: paper-trail pairs against unlabelled pairs sampled within their strata (a lower bound on the AUC against unrelated pairs)"},
            "calibration_error": num(ece), "reliability": reliability,
            "flagged_order": {"flagged": fl.len(), "labelled_share_all": num(all), "labelled_share_top_half": num(top)},
            "passed": passed, "reasons": reasons,
            // What the evaluation's features were computed on: the ranking
            // uses the model only on features built the same way, over a
            // window of the same length (F8).
            "evaluated_on": {"feature_set": pairs::FEATURE_SET, "registry_hash": pairs::registry_hash(),
                             "window_days": num(window_days), "masked": true,
                             "classification": "run::confounds"},
        }),
        passed,
    )
}

// ---- the pass ----

/// A pass's result.
#[derive(Clone, Debug)]
pub struct Outcome {
    /// `measured` or `not_enough`.
    pub state: &'static str,
    pub report: Value,
    /// The owner's failure examples (with wallets).
    pub internal: Value,
    pub markdown: String,
    /// The cells to write (enough flagged pairs).
    pub cells: Vec<Measured>,
    /// "type/strength" at or above the bar.
    pub passed: Vec<String>,
    /// Family pairs shown close to independent.
    pub independent: Vec<String>,
    pub model: Option<String>,
    pub model_passed: bool,
    /// The training export: the CSV, its sidecar and its rows.
    pub export: Option<(String, Value, usize)>,
    /// Unix seconds: the first graduation, the split, the last.
    pub span: Option<(i64, i64, i64)>,
    pub rows: Vec<Row>,
}

impl Outcome {
    fn not_enough(report: Value, span: Option<(i64, i64, i64)>) -> Outcome {
        let markdown = markdown(&report);
        Outcome {
            state: "not_enough",
            report,
            internal: json!({}),
            markdown,
            cells: vec![],
            passed: vec![],
            independent: vec![],
            model: None,
            model_passed: false,
            export: None,
            span,
            rows: vec![],
        }
    }
}

fn minimums() -> Value {
    json!({
        "tape_days": MIN_TAPE_DAYS, "later_half_graduates": MIN_EVAL_COINS,
        "paper_trail_pairs": MIN_POSITIVES, "flagged_pairs_per_cell": MIN_FLAGGED,
        "route_overlap_for_label_frequency": MIN_OVERLAP, "route_positives_for_recall": MIN_ROUTE,
        "flagged_pairs_per_family": MIN_FAMILY, "training_positives": MIN_TRAIN_POSITIVES,
        "model_auc_low": MODEL_AUC, "model_calibration_error": MODEL_ECE, "bar": BAR,
    })
}

/// Runs the suite over a tape (the job reads it as a run does, over
/// `community.wallets.validate_days`).
pub fn validate(t: &Tape, vp: &VParams, model: Option<&PairModel>) -> Outcome {
    // The filters stay as asked (the suite's own check turns them off to
    // show what they are worth); the labels always use them.
    let p = Params {
        placebo: false,
        ..vp.run.clone()
    };
    let mut order: Vec<u32> = (0..t.coins.len() as u32).collect();
    order.sort_by(|a, b| {
        let (x, y) = (&t.coins[*a as usize], &t.coins[*b as usize]);
        (x.graduated_at, &x.mint).cmp(&(y.graduated_at, &y.mint))
    });
    let at = |i: u32| t.coins[i as usize].graduated_at;
    let mut reasons: Vec<String> = vec![];
    // The split is the loader's (`tape::split_time`): the database's
    // settings and tables are aggregated within each half of it (F5).
    let span = super::tape::split_time(&t.coins)
        .map(|split| (at(order[0]), split, at(order[order.len() - 1])));
    let days = span.map_or(0.0, |(a, _, b)| (b - a) as f64 / 86_400.0);
    let (fit, eval): (Vec<u32>, Vec<u32>) = match span {
        Some((_, split, _)) => order.iter().partition(|i| at(**i) < split),
        None => (vec![], order.clone()),
    };
    if days < MIN_TAPE_DAYS {
        reasons.push(format!(
            "the tape covers {days:.1} days of graduates; the suite needs at least {MIN_TAPE_DAYS}"
        ));
    }
    if eval.len() < MIN_EVAL_COINS {
        reasons.push(format!(
            "{} graduates in the later half; the suite needs at least {MIN_EVAL_COINS}",
            eval.len()
        ));
    }
    let labels = labels(t, &p);
    let ev_tape = masked(t, &eval);
    let pop = Pop::of(&ev_tape);
    let mut r_any = [0usize; 4]; // any, funding, co-signed, both
    for (q, r) in &labels.routes {
        if !pop.has(q) {
            continue;
        }
        r_any[0] += 1;
        r_any[1] += usize::from(r & FUNDING_ROUTE != 0);
        r_any[2] += usize::from(r & CO_SIGNED != 0);
        r_any[3] += usize::from(*r == FUNDING_ROUTE | CO_SIGNED);
    }
    if r_any[0] < MIN_POSITIVES {
        reasons.push(format!(
            "{} paper-trail pairs among the later half's traders; the suite needs at least {MIN_POSITIVES}",
            r_any[0]
        ));
    }
    let data = json!({
        "from": span.map(|s| s.0), "split": span.map(|s| s.1), "to": span.map(|s| s.2),
        "days": round(days, 2),
        "graduates": {"all": t.coins.len(), "earlier_half": fit.len(), "later_half": eval.len()},
        "swaps_later_half": ev_tape.swaps.len(), "traders_later_half": pop.traders.len(),
        "population_pairs": pop.pairs, "strata_from_coins": STRATA,
        "coins_cut": t.cut, "missing_windows": t.missing,
        "paper_trail_pairs": {"later_half_traders": {"any": r_any[0], "funding_route": r_any[1],
                              "co_signed": r_any[2], "both": r_any[3]},
                              "whole_tape": labels.routes.len(), "by_type": labels.kinds},
    });
    let head = |state: &str| {
        json!({
            "format": SUITE, "method": super::METHOD, "state": state, "data": data,
            "params": {"delta_slots": p.delta, "min_coins": p.min_coins, "fdr_q": p.q, "filters": p.filters,
                       "hub_fan_in": p.hub_fan_in, "seed": format!("{:016x}", vp.seed)},
            "minimums": minimums(),
        })
    };
    if !reasons.is_empty() {
        let mut r = head("not_enough");
        r["reasons"] = json!(reasons);
        r["words"] = json!({
            "headline": "Not enough yet: the tape hasn't collected enough graduates and paper-trail pairs to measure the behavioural links. Nothing was written; behavioural links stay internal.",
            "notes": reasons,
        });
        return Outcome::not_enough(r, span);
    }
    // The masked analysis on the later half, with the filters.
    let a = run::analyse(&ev_tape, &p);
    let fl = flags(&a.links, &pop);
    let lf = LabelFreq::of(r_any[1], r_any[2], r_any[3], r_any[0]);
    let ctx = Ctx::new(&pop, &labels, &lf);
    let mut cells = vec![];
    let mut cells_json = vec![];
    let mut failures = serde_json::Map::new();
    let mut failures_internal = serde_json::Map::new();
    let empty = BTreeSet::new();
    for ty in TYPES.iter().filter(|t| t.channel == Channel::Coordination) {
        for s in model::strengths(ty.name) {
            let set = fl.cells.get(&(ty.name, *s)).unwrap_or(&empty);
            let m = ctx.measure(ty.name, s.word(), set);
            // Failure examples: flagged pairs without a paper trail, the
            // most supported first.
            let mut wrong: Vec<&Link> = set
                .iter()
                .filter(|q| labels.route(q) == 0)
                .filter_map(|q| fl.links.get(&(ty.name, *s, *q)).copied())
                .collect();
            wrong.sort_by(|x, y| {
                let k = |l: &Link| l.stat.as_ref().map_or(0, |s| s.support);
                k(y).cmp(&k(x)).then(x.pair().cmp(&y.pair()))
            });
            if !wrong.is_empty() {
                let key = format!("{}/{}", ty.name, s.word());
                let ex: Vec<Value> = wrong
                    .iter()
                    .take(FAILURES)
                    .map(|l| example(l, &pop, t, false))
                    .collect();
                let exi: Vec<Value> = wrong
                    .iter()
                    .take(FAILURES)
                    .map(|l| example(l, &pop, t, true))
                    .collect();
                failures.insert(key.clone(), json!(ex));
                failures_internal.insert(key, json!(exi));
            }
            cells_json.push(m.json.clone());
            cells.push(m);
        }
    }
    // The two-family rule, measured as a rule of its own.
    let two: BTreeSet<Pair> = fl
        .families
        .iter()
        .filter(|(_, f)| f.iter().filter(|x| FAMILIES.contains(x)).count() >= 2)
        .map(|(q, _)| *q)
        .collect();
    let two_m = ctx.measure("two_families", "any", &two);
    // Independence of the families.
    let mut indep_json = vec![];
    let mut independent = vec![];
    for (i, x) in FAMILIES.iter().enumerate() {
        for y in &FAMILIES[i + 1..] {
            let (v, ok) = independence(x, y, &fl, &pop, &labels, &ctx);
            if ok {
                independent.push(family_key(x, y));
            }
            indep_json.push(v);
        }
    }
    // Paper-trail pairs behaviour didn't find (the most co-traded first).
    let flagged_any: BTreeSet<Pair> = fl.families.keys().copied().collect();
    let mut missed: Vec<(usize, Pair, u8)> = labels
        .routes
        .iter()
        .filter(|(q, _)| pop.has(q) && !flagged_any.contains(q))
        .map(|(q, r)| (pop.shared(q), *q, *r))
        .collect();
    missed.sort_by(|x, y| {
        y.0.cmp(&x.0)
            .then((t.name(x.1.0), t.name(x.1.1)).cmp(&(t.name(y.1.0), t.name(y.1.1))))
    });
    let miss = |internal: bool| -> Vec<Value> {
        missed
            .iter()
            .take(FAILURES)
            .map(|(n, q, r)| {
                let mut v = json!({"stratum": pop.stratum(q), "coins_both_entered": n,
                                   "route": if *r == FUNDING_ROUTE | CO_SIGNED { "both" } else if *r == CO_SIGNED { "co_signed" } else { "funding" }});
                if internal {
                    v["a"] = json!(t.name(q.0));
                    v["b"] = json!(t.name(q.1));
                }
                v
            })
            .collect()
    };
    // Without the filters: what they are worth.
    let mut sampled = Value::Null;
    let without = if vp.confound_check && p.filters {
        let q = Params {
            filters: false,
            settings_cap: Some((UNFILTERED_SETTINGS_CAP, vp.seed)),
            ..p.clone()
        };
        sampled = settings_sampled(&ev_tape, UNFILTERED_SETTINGS_CAP);
        let b = run::analyse(&ev_tape, &q);
        let fb = flags(&b.links, &pop);
        let mut out = vec![];
        for ty in TYPES.iter().filter(|t| t.channel == Channel::Coordination) {
            for s in model::strengths(ty.name) {
                let set = fb.cells.get(&(ty.name, *s)).unwrap_or(&empty);
                if set.is_empty() {
                    continue;
                }
                let m = ctx.measure(ty.name, s.word(), set);
                out.push(json!({"type": ty.name, "strength": s.word(), "flagged": m.flagged,
                                "labelled": m.labelled, "precision_gate": num(m.gate),
                                "labelled_precision": num(m.labelled_precision), "passed": m.passed}));
            }
        }
        json!(out)
    } else {
        Value::Null
    };
    // The pairwise model: the export from both halves, and its evaluation.
    let mut rng = Rng(vp.seed);
    let fit_tape = masked(t, &fit);
    // One classification path for the export, the evaluation and the
    // ranking: the run's own (`run::confounds`), copy-traders included. The
    // later half's is the masked analysis' own.
    let fit_c = run::confounds(&fit_tape, &p);
    let fit_rows = half_rows(&fit_tape, &fit_c, false, &labels, &mut rng, &p);
    let seen: HashSet<Pair> = fit_rows.iter().map(|r| r.pair).collect();
    let eval_rows = half_rows(&ev_tape, &a.confounds, true, &labels, &mut rng, &p);
    let in_both = eval_rows
        .iter()
        .filter(|r| r.label && seen.contains(&r.pair))
        .count();
    let fit_pos = fit_rows.iter().filter(|r| r.label).count();
    let eval_pos = eval_rows.iter().filter(|r| r.label).count();
    let mut rows = fit_rows;
    rows.extend(eval_rows);
    let export = if fit_pos >= MIN_TRAIN_POSITIVES {
        let body = csv(&rows);
        let (from, split, to) = span.unwrap_or((0, 0, 0));
        let meta = json!({
            "format": PAIRS_FORMAT, "feature_set": pairs::FEATURE_SET,
            "registry_hash": pairs::registry_hash(), "features": FEATURES,
            "from_us": from * 1_000_000, "split_us": split * 1_000_000, "to_us": to * 1_000_000,
            "rows": rows.len(), "fit_rows": rows.iter().filter(|r| !r.eval).count(),
            "eval_rows": rows.iter().filter(|r| r.eval).count(),
            "fit_positives": fit_pos, "eval_positives": eval_pos, "neg_per_pos": NEG_PER_POS,
            "seed": format!("{:016x}", vp.seed), "method": super::METHOD, "suite": SUITE,
        });
        Some((body, meta, rows.len()))
    } else {
        None
    };
    let all_flagged: BTreeSet<Pair> = fl.families.keys().copied().collect();
    let pctx = pairs::Ctx::new(&ev_tape, &a.confounds, p.delta);
    let (model_json, model_passed) = match model {
        Some(m) => {
            let window_days = span.map_or(0.0, |(_, split, last)| (last - split) as f64 / 86_400.0);
            let (v, ok) = model_eval(m, &rows, &all_flagged, &labels, &pctx, window_days);
            let mut v = v;
            v["hash"] = json!(m.hash());
            v["name"] = json!(m.artifact.manifest().name);
            (v, ok)
        }
        None => (json!({"installed": false}), false),
    };
    // The run-comparable baseline (F9): each cell's share with a paper trail
    // in a run over the deployed window, stored with the cell for the drift
    // watch.
    if let Some(days) = vp.run_days {
        let base = run_baseline(t, &p, days);
        for c in cells.iter_mut() {
            let v = match base.get(&(c.kind.clone(), c.strength.clone())) {
                Some((n, k)) if *n >= MIN_FLAGGED => json!({
                    "flagged": n, "with_trail": k, "share": num(*k as f64 / *n as f64),
                    "days": num(days),
                    "words": "the share of the type's flagged pairs with a paper trail in a run over the deployed window (unmasked, as the link runs compute it): what the drift watch compares runs with"}),
                Some((n, _)) => json!({"flagged": n, "share": Value::Null, "days": num(days),
                                      "words": "too few flagged pairs in a run's window to compare runs with"}),
                None => json!({"flagged": 0, "share": Value::Null, "days": num(days)}),
            };
            c.json["run_baseline"] = v;
        }
        cells_json = cells.iter().map(|c| c.json.clone()).collect();
    }
    let passed: Vec<String> = cells
        .iter()
        .filter(|c| c.passed)
        .map(|c| format!("{}/{}", c.kind, c.strength))
        .collect();
    let written = cells.iter().filter(|c| c.enough).count();
    let mut report = head("measured");
    report["label_frequency"] = lf.json();
    report["cells"] = json!(cells_json);
    report["two_families"] = two_m.json.clone();
    report["independence"] = json!(indep_json);
    report["independent"] = json!(independent);
    report["without_filters"] = without;
    report["without_filters_sampled"] = sampled;
    report["model"] = model_json;
    report["model"]["export"] = json!({"rows": rows.len(), "fit_positives": fit_pos,
                                       "eval_positives": eval_pos, "eval_positives_also_in_fit": in_both,
                                       "written": export.is_some(),
                                       "needs_fit_positives": MIN_TRAIN_POSITIVES});
    report["failures"] = json!({"flagged_without_paper_trail": failures, "missed": miss(false)});
    report["masked"] = json!({"links_outside_population": fl.outside,
        "removed": ["first funders and their times", "how many wallets each funder funded",
                    "every destination and rent-return target", "the ownership map's paper trails"]});
    report["passed"] = json!(passed);
    report["words"] = json!({
        "headline": if passed.is_empty() {
            format!("Measured {written} behavioural link types and strengths on {} later graduates; none reaches {:.0}% precision at the deployed base rate yet, so behavioural links stay internal.", eval.len(), BAR * 100.0)
        } else {
            format!("Measured {written} behavioural link types and strengths on {} later graduates; {} reach {:.0}% precision at the deployed base rate (the lower end of the 95% interval).", eval.len(), passed.len(), BAR * 100.0)
        },
        "notes": [
            "Positives are pairs with a paper trail; behaviour is computed with every funding-derived input hidden, on the later half of the tape, and checked against them.",
            "Pairs without a paper trail are unlabelled, not unrelated: the labelled precision is a lower bound, corrected by the share of related pairs a paper trail shows when the two routes allow estimating it.",
            "Every written rate is the lower end of its 95% interval.",
        ],
    });
    let internal = json!({"failures": {"flagged_without_paper_trail": failures_internal, "missed": miss(true)}});
    let markdown = markdown(&report);
    Outcome {
        state: "measured",
        report,
        internal,
        markdown,
        cells,
        passed,
        independent,
        model: model.map(PairModel::hash),
        model_passed,
        export,
        span,
        rows,
    }
}

// ---- the page ----

fn pct(v: &Value) -> String {
    v.as_f64()
        .map(|x| format!("{:.1}%", x * 100.0))
        .unwrap_or_else(|| "–".into())
}

fn iv(v: &Value) -> String {
    match (v["value"].as_f64(), v["low"].as_f64(), v["high"].as_f64()) {
        (Some(p), Some(lo), Some(hi)) if v["n"].as_u64().unwrap_or(0) > 0 => format!(
            "{:.1}% ({:.1}–{:.1}%, {} of {})",
            p * 100.0,
            lo * 100.0,
            hi * 100.0,
            v["k"],
            v["n"]
        ),
        _ => "–".into(),
    }
}

fn date(v: &Value) -> String {
    v.as_i64()
        .and_then(|s| chrono::DateTime::from_timestamp(s, 0))
        .map(|d| d.format("%Y-%m-%d %H:%M UTC").to_string())
        .unwrap_or_else(|| "–".into())
}

/// The report as Markdown (the public page; no wallets).
pub fn markdown(r: &Value) -> String {
    let mut s = String::new();
    let measured = r["measured_at"].as_str().unwrap_or("");
    let _ = writeln!(s, "# Wallet Forensics: validation report");
    let _ = writeln!(s);
    if !measured.is_empty() {
        let _ = writeln!(
            s,
            "Measured {measured} ({}, method {}).",
            r["format"].as_str().unwrap_or(SUITE),
            r["method"].as_str().unwrap_or("")
        );
        let _ = writeln!(s);
    }
    let _ = writeln!(s, "{}", r["words"]["headline"].as_str().unwrap_or(""));
    let _ = writeln!(s);
    let d = &r["data"];
    let _ = writeln!(s, "## The data");
    let _ = writeln!(s);
    let _ = writeln!(
        s,
        "- Graduates {} to {} ({} days): {} read, {} in the earlier half (fits the pairwise model), {} in the later half (measured). Split at {}.",
        date(&d["from"]),
        date(&d["to"]),
        d["days"],
        d["graduates"]["all"],
        d["graduates"]["earlier_half"],
        d["graduates"]["later_half"],
        date(&d["split"])
    );
    let _ = writeln!(
        s,
        "- Later half: {} swaps by {} traders; pairs of traders by stratum (the less active wallet's coins from {:?}): {:?}.",
        d["swaps_later_half"],
        d["traders_later_half"],
        d["strata_from_coins"],
        d["population_pairs"]
    );
    let pt = &d["paper_trail_pairs"]["later_half_traders"];
    let _ = writeln!(
        s,
        "- Paper-trail pairs among them: {} (funding route {}, co-signed {}, both {}).",
        pt["any"], pt["funding_route"], pt["co_signed"], pt["both"]
    );
    let _ = writeln!(
        s,
        "- Windows missing from the tape: {}; older graduates left out by the size bound: {}.",
        d["missing_windows"], d["coins_cut"]
    );
    let _ = writeln!(s);
    if r["state"] == "not_enough" {
        let _ = writeln!(s, "## Not enough yet");
        let _ = writeln!(s);
        for x in r["reasons"].as_array().into_iter().flatten() {
            let _ = writeln!(s, "- {}", x.as_str().unwrap_or(""));
        }
        let _ = writeln!(s);
        let _ = writeln!(
            s,
            "Nothing was written: every behavioural link stays \"not yet measured\" and internal."
        );
        return s;
    }
    let _ = writeln!(s, "## How it was measured");
    let _ = writeln!(s);
    for n in r["words"]["notes"].as_array().into_iter().flatten() {
        let _ = writeln!(s, "- {}", n.as_str().unwrap_or(""));
    }
    let _ = writeln!(
        s,
        "- Label frequency: {}",
        r["label_frequency"]["words"].as_str().unwrap_or("")
    );
    let _ = writeln!(s);
    let _ = writeln!(s, "## Error rates per link type and strength");
    let _ = writeln!(s);
    let _ = writeln!(
        s,
        "| type | strength | flagged | precision (gate) | labelled precision | recall (any) | recall: funding / co-signed | matched FPR | lift | written |"
    );
    let _ = writeln!(s, "|---|---|---|---|---|---|---|---|---|---|");
    for c in r["cells"].as_array().into_iter().flatten() {
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} | {} | {} / {} | {} | {} | {} |",
            c["type"].as_str().unwrap_or(""),
            c["strength"].as_str().unwrap_or(""),
            c["flagged"],
            if c["enough"] == true {
                pct(&c["precision"]["gate"])
            } else {
                "not enough".into()
            },
            iv(&c["precision"]["labelled"]),
            iv(&c["recall"]["any"]),
            pct(&c["recall"]["funding_route"]["value"]),
            pct(&c["recall"]["co_signed"]["value"]),
            c["false_positive_rate_matched"]
                .as_f64()
                .map(|x| format!("{x:.2e}"))
                .unwrap_or_else(|| "–".into()),
            c["lift"]
                .as_f64()
                .map(|x| format!("{x:.0}"))
                .unwrap_or_else(|| "–".into()),
            if c["passed"] == true {
                "yes, above the bar"
            } else if c["enough"] == true {
                "yes"
            } else {
                "no"
            },
        );
    }
    let _ = writeln!(s);
    let tf = &r["two_families"];
    let _ = writeln!(
        s,
        "Two families or more (the public bar's rule): {} flagged pairs, labelled precision {}.",
        tf["flagged"],
        iv(&tf["precision"]["labelled"])
    );
    let _ = writeln!(s);
    let _ = writeln!(s, "## Are the families independent?");
    let _ = writeln!(s);
    let _ = writeln!(
        s,
        "| families | verdict | both, unlabelled (expected) | both, positives (expected) |"
    );
    let _ = writeln!(s, "|---|---|---|---|");
    for x in r["independence"].as_array().into_iter().flatten() {
        let _ = writeln!(
            s,
            "| {} | {} | {} ({}) | {} ({}) |",
            x["families"].as_str().unwrap_or(""),
            x["verdict"].as_str().unwrap_or(""),
            x["unlabelled"]["both"],
            x["unlabelled"]["expected_if_independent"]
                .as_f64()
                .map(|v| format!("{v:.2}"))
                .unwrap_or_default(),
            x["positives"]["both"],
            x["positives"]["expected_if_independent"]
                .as_f64()
                .map(|v| format!("{v:.2}"))
                .unwrap_or_default(),
        );
    }
    let _ = writeln!(s);
    if let Some(w) = r["without_filters"].as_array() {
        let _ = writeln!(s, "## Without the confound filters");
        let _ = writeln!(s);
        let _ = writeln!(s, "| type | strength | flagged | labelled precision |");
        let _ = writeln!(s, "|---|---|---|---|");
        for x in w {
            let _ = writeln!(
                s,
                "| {} | {} | {} | {} |",
                x["type"].as_str().unwrap_or(""),
                x["strength"].as_str().unwrap_or(""),
                x["flagged"],
                pct(&x["labelled_precision"])
            );
        }
        let _ = writeln!(s);
        if r["without_filters_sampled"]["sampled"] == true {
            let _ = writeln!(
                s,
                "{}",
                r["without_filters_sampled"]["words"].as_str().unwrap_or("")
            );
            let _ = writeln!(s);
        }
    }
    let m = &r["model"];
    let _ = writeln!(s, "## The pairwise model");
    let _ = writeln!(s);
    if m["hash"].is_string() {
        let _ = writeln!(
            s,
            "Model {} ({}): AUC {} (from {}), calibration error {}; {}.",
            m["name"].as_str().unwrap_or(""),
            m["hash"]
                .as_str()
                .map(|h| &h[..h.len().min(16)])
                .unwrap_or(""),
            m["auc"]["value"]
                .as_f64()
                .map(|x| format!("{x:.3}"))
                .unwrap_or_default(),
            m["auc"]["low"]
                .as_f64()
                .map(|x| format!("{x:.3}"))
                .unwrap_or_default(),
            m["calibration_error"]
                .as_f64()
                .map(|x| format!("{x:.3}"))
                .unwrap_or_default(),
            if m["passed"] == true {
                "passed: it may order behavioural links once the owner turns community.wallets.model on"
            } else {
                "not passed"
            }
        );
        for x in m["reasons"].as_array().into_iter().flatten() {
            let _ = writeln!(s, "- {}", x.as_str().unwrap_or(""));
        }
    } else {
        let _ = writeln!(s, "No model installed.");
    }
    let _ = writeln!(
        s,
        "Training export: {} rows ({} positives in the earlier half; written: {}).",
        m["export"]["rows"], m["export"]["fit_positives"], m["export"]["written"]
    );
    let _ = writeln!(s);
    let _ = writeln!(s, "## Failure examples");
    let _ = writeln!(s);
    let f = &r["failures"]["flagged_without_paper_trail"];
    if let Some(o) = f.as_object() {
        for (k, v) in o {
            for x in v.as_array().into_iter().flatten() {
                let _ = writeln!(
                    s,
                    "- {k}: flagged without a paper trail (stratum {}, {} coins both entered, support {}, q {}).",
                    x["stratum"], x["coins_both_entered"], x["support"], x["q"]
                );
            }
        }
    }
    for x in r["failures"]["missed"].as_array().into_iter().flatten() {
        let _ = writeln!(
            s,
            "- missed: a {} paper-trail pair behaviour didn't find (stratum {}, {} coins both entered).",
            x["route"].as_str().unwrap_or(""),
            x["stratum"],
            x["coins_both_entered"]
        );
    }
    s
}

// ---- synthetic worlds (tests, and the trainer's fixture) ----

/// A synthetic tape with planted operators: `operators` pairs of wallets
/// that enter the same coins within a slot at offsets that vary by coin,
/// with a paper trail by the funding route (a private funder of both) with
/// probability `funded`, by the co-signed route (one pays the other's fees)
/// with probability `co_signed`, independently, or neither (behaviour
/// only); and confounds: background wallets with heavy-tailed activity,
/// launch-slot snipers, and copy-traders who follow one leader with a
/// trading app's common settings (a software template that 30 payers use).
pub fn planted(seed: u64, coins: usize, operators: usize, funded: f64, co_signed: f64) -> Tape {
    use super::tape::{Coin, ComboUse, Funding};
    let mut r = Rng(seed);
    let mut t = Tape::default();
    let days = 20.0;
    for i in 0..coins {
        t.coin(Coin {
            mint: format!("SYN{i:04}"),
            symbol: None,
            graduated_at: 1_800_000_000 + (i as f64 * days * 86_400.0 / coins as f64) as i64,
            anchor: 300_000_000 + 5_000 * i as i64,
            pool_done: true,
            curve_done: false,
            creator: None,
        });
    }
    let mut n = 0u64;
    let mut sig = || {
        n += 1;
        format!("sig{n}")
    };
    let progs = t.texts.id("pAMM");
    let opens = t.texts.id("ata_idempotent");
    let combo = |price: i64, limit: i64| super::tape::Combo {
        cu_limit: Some(limit),
        cu_price: Some(price),
        tip: None,
        programs: progs,
        opens,
    };
    // Background wallets.
    for w in 0..(coins * 3) {
        let rate = 0.01 + 0.3 * r.unit().powi(6);
        let name = format!("BG{w:05}");
        for c in 0..coins as u32 {
            if r.unit() >= rate {
                continue;
            }
            let a = t.coins[c as usize].anchor;
            let off = ((-r.unit().max(1e-12).ln() * 150.0) as i64).min(2_200);
            let s = sig();
            t.swap(c, &name, &name, &s, 0, a + off, true, 1, "syn");
            if r.unit() < 0.4 {
                let hold = (-r.unit().max(1e-12).ln() * 300.0) as i64;
                let s = sig();
                t.swap(c, &name, &name, &s, 0, a + off + 1 + hold, false, 1, "syn");
            }
        }
    }
    // Snipers: every launch, in its first slots.
    for k in 0..6 {
        let name = format!("SN{k}");
        for c in 0..coins as u32 {
            if r.unit() < 0.9 {
                let a = t.coins[c as usize].anchor;
                let s = sig();
                t.swap(c, &name, &name, &s, 0, a + r.range(0, 3), true, 1, "syn");
            }
        }
    }
    // A trading app's copy-traders: thirty wallets following one leader two
    // slots behind (each on its own), on the app's common settings, which
    // ten other app users share too.
    let app = combo(1_000_000, 200_000);
    let leader = "LEAD";
    for c in 0..coins as u32 {
        if r.unit() >= 0.35 {
            continue;
        }
        let a = t.coins[c as usize].anchor;
        let off = r.range(60, 1_800);
        let s = sig();
        t.swap(c, leader, leader, &s, 0, a + off, true, 1, "syn");
        for f in 0..30 {
            if r.unit() < 0.85 {
                let name = format!("CP{f}");
                let s = sig();
                t.swap(c, &name, &name, &s, 0, a + off + 2, true, 1, "syn");
                let id = t.names.id(&name);
                t.combos.push(ComboUse {
                    payer: id,
                    combo: app.clone(),
                    txs: 1,
                    sig: s,
                    coin: c,
                    ev: "syn".into(),
                });
            }
        }
    }
    for u in 0..10 {
        let name = format!("APP{u}");
        let id = t.names.id(&name);
        for _ in 0..6 {
            let c = r.range(0, coins as i64) as u32;
            let a = t.coins[c as usize].anchor;
            let s = sig();
            t.swap(
                c,
                &name,
                &name,
                &s,
                0,
                a + r.range(40, 2_000),
                true,
                1,
                "syn",
            );
            t.combos.push(ComboUse {
                payer: id,
                combo: app.clone(),
                txs: 1,
                sig: s,
                coin: c,
                ev: "syn".into(),
            });
        }
    }
    // The planted operators.
    for k in 0..operators {
        let (x, y) = (format!("OPX{k:04}"), format!("OPY{k:04}"));
        let by_funding = r.unit() < funded;
        let by_signing = r.unit() < co_signed;
        let mut used = BTreeSet::new();
        // Spread over the whole span: both halves see each operator.
        while used.len() < 24.min(coins) {
            used.insert(r.range(0, coins as i64) as u32);
        }
        let private = combo(1_000 + k as i64 * 7, 250_000 + k as i64);
        let (xi, yi) = (t.names.id(&x), t.names.id(&y));
        for (i, c) in used.into_iter().enumerate() {
            let a = t.coins[c as usize].anchor;
            let off = r.range(40, 2_000);
            let s1 = sig();
            t.swap(c, &x, &x, &s1, 0, a + off, true, 1, "syn");
            let s2 = sig();
            // The co-signed route: X pays the fee of some of Y's trades.
            let payer = if by_signing && i % 3 == 0 { &x } else { &y };
            t.swap(
                c,
                &y,
                payer,
                &s2,
                0,
                a + off + r.range(0, 2),
                true,
                1,
                "syn",
            );
            // Their own settings, in a quarter of their coins (both halves).
            if i % 4 == 0 {
                t.combos.push(ComboUse {
                    payer: xi,
                    combo: private.clone(),
                    txs: 1,
                    sig: s1,
                    coin: c,
                    ev: "syn".into(),
                });
                t.combos.push(ComboUse {
                    payer: yi,
                    combo: private.clone(),
                    txs: 1,
                    sig: s2,
                    coin: c,
                    ev: "syn".into(),
                });
            }
        }
        if by_funding {
            let f = t.names.id(&format!("FUND{k:04}"));
            let at = 1_799_000_000 + k as i64 * 10;
            for (w, dt) in [(xi, 0), (yi, 600)] {
                t.funders.insert(
                    w,
                    Funding {
                        funder: f,
                        at: at + dt,
                        sig: format!("fund{k}-{w}"),
                        ev: None,
                    },
                );
            }
            t.funded.insert(f, 2);
        }
    }
    t.from = t.coins.first().map_or(0, |c| c.graduated_at);
    t.to = t.coins.last().map_or(0, |c| c.graduated_at + 1);
    t
}

#[cfg(test)]
mod tests;
