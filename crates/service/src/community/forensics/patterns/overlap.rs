//! Item 5, rarity-weighted coin overlap over days: two wallets that keep
//! trading the same *uncommon* coins, across days, more than their
//! activity and the coins' popularity allow.
//!
//! **Statistic**: the shared coins weighted by inverse popularity
//! (Adamic–Adar: 1 / ln(1 + n), n the coin's wallets in the coverage),
//! counted in whole units ([`UNITS`] / ln(1 + n), rounded, at least 1).
//!
//! **Null, degrees kept**: one wallet's coins fixed, the other's drawn
//! with probability proportional to each coin's popularity among the coins
//! that graduated while it was active (within [`ACTIVE_H`] hours of one of
//! its own coins), as many as it really played: P(coin) = min(1, d · n / Z)
//! (the bipartite configuration model's sparse form, restricted to the
//! wallet's active hours, so wallets that were simply active in the same
//! hours or days aren't "overlapping"). The weighted count's tail is a compound Poisson by
//! weight class (Panjer's recursion; conservative against the Bernoulli
//! sum), taken both ways (each wallet's coins fixed) and the larger kept.
//! Benjamini–Hochberg within activity strata against every pair of active
//! wallets whose spans overlap (an upper bound on what could be tested).
//! The shared coins must fall on at least [`MIN_DAYS`] UTC days, and a
//! link is robust when it holds with any one day's coins left out.
//!
//! **Wide interests**: a wallet whose coins overlap significantly with
//! [`WIDE`] wallets or more follows a niche many people follow (a caller's
//! audience, a narrative's fans): none of its overlaps is a link (a link
//! to everyone is a link to no one). And a pair's overlap must **stand
//! out** from each wallet's overlaps with everyone else: at least
//! [`STANDOUT`] times its [`WIDE`]-th largest overlap with another wallet
//! (an audience overlaps alike with all its members; an operator's wallets
//! overlap with each other far more than with anyone). The report counts
//! both.
//!
//! Candidates: pairs sharing at least two of the run's uncommon coins (at
//! most [`RARE_ENUM`] wallets, or the least popular [`RARE_SHARE`] of coins,
//! never more than [`RARE_MAX`] wallets: popular coins weigh little and
//! would enumerate too many pairs), and `min_coins` coins in all.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Value, json};

use super::super::cotrade::STRATA;
use super::super::model::Link;
use super::super::run::Params;
use super::super::tape::Id;
use super::Index;
use super::stats::{self, Cell, Test};

/// Weight units: round(UNITS / ln(1 + n)).
pub const UNITS: f64 = 20.0;
/// Coins with at most this many wallets enumerate candidate pairs.
pub const RARE_ENUM: usize = 50;
pub const RARE_SHARE: f64 = 0.2;
pub const RARE_MAX: usize = 150;
/// The days the shared coins must span.
pub const MIN_DAYS: usize = 2;
/// A wallet could have drawn a coin that graduated within this many hours
/// of one of its own.
pub const ACTIVE_H: i64 = 6;
/// Coins a moderate link needs.
pub const MODERATE_SUPPORT: usize = 8;
/// Significant overlaps with this many wallets: a wide interest.
pub const WIDE: usize = 6;
/// A pair's overlap over each wallet's WIDE-th largest with anyone else.
pub const STANDOUT: f64 = 1.5;

/// The method's result.
#[derive(Clone, Debug, Default)]
pub struct Out {
    pub tests: Vec<Test>,
    pub m: Vec<f64>,
    pub cut: Vec<f64>,
    pub candidates: usize,
    /// Wallets with a wide interest (their overlaps aren't links).
    pub wide: std::collections::BTreeSet<Id>,
    /// Significant pairs whose overlap doesn't stand out.
    pub blended: usize,
    /// The enumeration's popularity cut this run.
    pub rare: usize,
}

/// What the null needs: each coin's popularity, weight and time order;
/// each wallet's active hours (time-order position ranges) and their
/// popularity total; each wallet's span (first to last coin).
pub struct World {
    pub n: Vec<usize>,
    pub unit: Vec<u32>,
    pub day: Vec<i64>,
    /// Coins' positions in graduation order.
    pos: Vec<usize>,
    support: HashMap<Id, (Vec<(usize, usize)>, f64)>,
    degree: HashMap<Id, usize>,
    span: HashMap<Id, (i64, i64)>,
}

impl World {
    pub fn new(ix: &Index) -> World {
        let nc = ix.t.coins.len();
        let n: Vec<usize> = (0..nc as u32).map(|c| ix.coin(c).len()).collect();
        let unit: Vec<u32> = n
            .iter()
            .map(|k| ((UNITS / ((1 + (*k).max(1)) as f64).ln()).round() as u32).max(1))
            .collect();
        let day: Vec<i64> =
            ix.t.coins
                .iter()
                .map(|c| c.graduated_at.div_euclid(86_400))
                .collect();
        let mut order: Vec<usize> = (0..nc).collect();
        order.sort_by_key(|c| (ix.t.coins[*c].graduated_at, *c));
        let mut pos = vec![0; nc];
        let mut times = vec![0; nc];
        for (i, c) in order.iter().enumerate() {
            pos[*c] = i;
            times[i] = ix.t.coins[*c].graduated_at;
        }
        let h = ACTIVE_H * 3600;
        let mut support = HashMap::new();
        let mut degree = HashMap::new();
        let mut span = HashMap::new();
        for w in &ix.active {
            let mut ts: Vec<i64> = ix
                .plays(*w)
                .map(|p| ix.t.coins[p.coin as usize].graduated_at)
                .collect();
            ts.sort_unstable();
            let (Some(first), Some(last)) = (ts.first(), ts.last()) else {
                continue;
            };
            span.insert(*w, (*first, *last));
            degree.insert(*w, ts.len());
            // Merged ranges of positions within ACTIVE_H of its coins.
            let mut ranges: Vec<(usize, usize)> = vec![];
            for t in &ts {
                let lo = times.partition_point(|x| *x < t - h);
                let hi = times.partition_point(|x| *x <= t + h);
                if hi == 0 || lo >= hi {
                    continue;
                }
                match ranges.last_mut() {
                    Some(r) if lo <= r.1 + 1 => r.1 = r.1.max(hi - 1),
                    _ => ranges.push((lo, hi - 1)),
                }
            }
            // The scale k with Σ min(1, k·n) = d over the coins it could
            // have drawn (popular coins are drawn at most once).
            let d = ts.len() as f64;
            let ns: Vec<f64> = ranges
                .iter()
                .flat_map(|(a, b)| (*a..=*b).map(|i| n[order[i]] as f64))
                .collect();
            let mass = |k: f64| ns.iter().map(|x| (k * x).min(1.0)).sum::<f64>();
            let total: f64 = ns.iter().sum();
            let k = if ns.len() as f64 <= d || total <= 0.0 {
                f64::INFINITY
            } else {
                let (mut lo, mut hi) = (d / total, 1.0f64.max(d / total));
                while mass(hi) < d {
                    hi *= 2.0;
                }
                for _ in 0..60 {
                    let mid = 0.5 * (lo + hi);
                    if mass(mid) < d { lo = mid } else { hi = mid }
                }
                hi
            };
            support.insert(*w, (ranges, k));
        }
        World {
            n,
            unit,
            day,
            pos,
            support,
            degree,
            span,
        }
    }

    /// P(wallet `w` draws coin `c`) under the null: min(1, k·n) with its
    /// own k (as many coins drawn as it played; `d` coins out of its own
    /// when some are left out, the k scaled down with them).
    pub fn draw(&self, w: Id, d: usize, c: u32) -> f64 {
        let Some((ranges, k)) = self.support.get(&w) else {
            return 0.0;
        };
        let p = self.pos[c as usize];
        let i = ranges.partition_point(|r| r.1 < p);
        if i >= ranges.len() || ranges[i].0 > p {
            return 0.0;
        }
        let full = self.degree.get(&w).copied().unwrap_or(d).max(1);
        (k * d as f64 / full as f64 * self.n[c as usize] as f64).min(1.0)
    }
}

/// The tail with `fixed`'s coins fixed and `drawn`'s drawn, leaving out the
/// coins of `skip_day`.
fn one_way(
    ix: &Index,
    w: &World,
    fixed: Id,
    drawn: Id,
    shared: &BTreeSet<u32>,
    skip_day: Option<i64>,
) -> (f64, f64) {
    let d = ix
        .plays(drawn)
        .filter(|p| skip_day != Some(w.day[p.coin as usize]))
        .count();
    let mut lam: BTreeMap<u32, f64> = BTreeMap::new();
    let mut s: u64 = 0;
    for p in ix.plays(fixed) {
        let c = p.coin;
        if skip_day == Some(w.day[c as usize]) {
            continue;
        }
        let u = w.unit[c as usize];
        *lam.entry(u).or_default() += w.draw(drawn, d, c);
        if shared.contains(&c) {
            s += u64::from(u);
        }
    }
    let l: Vec<(u32, f64)> = lam.into_iter().collect();
    let expected: f64 = l.iter().map(|(u, x)| f64::from(*u) * x).sum::<f64>() / UNITS;
    (stats::compound_tail(&l, s), expected)
}

/// A pair's p-value (the larger of both ways) and expected weighted
/// overlap, leaving out `skip_day`'s coins.
pub fn test_pair(ix: &Index, w: &World, a: Id, b: Id, skip_day: Option<i64>) -> (f64, f64) {
    let shared: BTreeSet<u32> = ix
        .shared(a, b)
        .iter()
        .map(|(x, _)| x.coin)
        .filter(|c| skip_day != Some(w.day[*c as usize]))
        .collect();
    let (pa, ea) = one_way(ix, w, a, b, &shared, skip_day);
    let (pb, eb) = one_way(ix, w, b, a, &shared, skip_day);
    (pa.max(pb), ea.max(eb))
}

/// Pairs of active wallets (activity at each stratum's bound or above)
/// whose spans (first to last coin) overlap: an upper bound on the pairs
/// that could share coins.
fn overlapping_pairs(ix: &Index, w: &World) -> Vec<f64> {
    STRATA
        .iter()
        .map(|lo| {
            let mut spans: Vec<(i64, i64)> = w
                .span
                .iter()
                .filter(|(id, _)| ix.activity(**id) >= *lo)
                .map(|(_, s)| *s)
                .collect();
            let n = spans.len() as f64;
            spans.sort_unstable();
            let starts: Vec<i64> = spans.iter().map(|s| s.0).collect();
            // Pairs that don't overlap: one starts after the other ends.
            let apart: usize = spans
                .iter()
                .map(|(_, end)| starts.len() - starts.partition_point(|s| s <= end))
                .sum();
            (n * (n - 1.0) / 2.0 - apart as f64).max(0.0)
        })
        .collect()
}

/// Runs the method.
pub fn run(ix: &Index, p: &Params) -> Out {
    let mut out = Out::default();
    let w = World::new(ix);
    let min = p.min_coins;
    // The run's uncommon coins.
    let rare = {
        let mut v: Vec<usize> = w.n.iter().copied().filter(|n| *n > 0).collect();
        v.sort_unstable();
        let q = v
            .get((v.len() as f64 * RARE_SHARE) as usize)
            .copied()
            .unwrap_or(0);
        q.clamp(RARE_ENUM, RARE_MAX)
    };
    out.rare = rare;
    let mut counts: HashMap<(Id, Id), u16> = HashMap::new();
    for c in 0..ix.t.coins.len() as u32 {
        if w.n[c as usize] > rare {
            continue;
        }
        let ws: Vec<Id> = ix
            .coin(c)
            .iter()
            .map(|p| p.wallet)
            .filter(|x| ix.active.contains(x))
            .collect();
        for i in 0..ws.len() {
            for j in i + 1..ws.len() {
                let k = (ws[i].min(ws[j]), ws[i].max(ws[j]));
                let x = counts.entry(k).or_default();
                *x = x.saturating_add(1);
            }
        }
    }
    let mut cands: Vec<(Id, Id)> = counts
        .into_iter()
        .filter(|(_, k)| *k >= 2)
        .map(|(k, _)| k)
        .collect();
    cands.sort_unstable();
    out.candidates = cands.len();
    for (a, b) in cands {
        let shared = ix.shared(a, b);
        if shared.len() < min {
            continue;
        }
        let (pv, expected) = test_pair(ix, &w, a, b, None);
        let days: BTreeSet<i64> = shared.iter().map(|(x, _)| w.day[x.coin as usize]).collect();
        let pops: Vec<usize> = {
            let mut v: Vec<usize> = shared.iter().map(|(x, _)| w.n[x.coin as usize]).collect();
            v.sort_unstable();
            v
        };
        let units: u64 = shared
            .iter()
            .map(|(x, _)| u64::from(w.unit[x.coin as usize]))
            .sum();
        let cells: Vec<Cell> = shared
            .iter()
            .map(|(x, _)| Cell {
                coin: x.coin,
                p: 0.0,
                hit: true,
            })
            .collect();
        out.tests.push(Test {
            a,
            b,
            support: cells.len(),
            cells,
            expected,
            p: pv.clamp(f64::MIN_POSITIVE, 1.0),
            q: 1.0,
            stratum: stats::stratum(ix.activity(a).min(ix.activity(b))),
            significant: false,
            robust: false,
            facts: json!({
                "method": "overlap",
                "shared_coins": shared.len(),
                "weighted_overlap": units as f64 / UNITS,
                "expected_weighted": (expected * 1000.0).round() / 1000.0,
                "days": days.len(),
                "rarest_popularity": pops.first(),
                "median_popularity": pops.get(pops.len() / 2),
                "activity": [ix.activity(a), ix.activity(b)],
            }),
        });
    }
    out.m = overlapping_pairs(ix, &w);
    out.cut = stats::fdr(&mut out.tests, &out.m, p.q, min);
    for t in out.tests.iter_mut().filter(|t| t.significant) {
        let days: BTreeSet<i64> = t.hits().map(|c| w.day[c as usize]).collect();
        if days.len() < MIN_DAYS {
            t.significant = false;
            continue;
        }
        let cut = out.cut[t.stratum];
        t.robust = days.iter().all(|d| {
            let left = t.hits().filter(|c| w.day[*c as usize] != *d).count();
            left >= min && test_pair(ix, &w, t.a, t.b, Some(*d)).0 <= cut
        });
    }
    // Each wallet's weighted overlap with every other active wallet.
    let mut theirs: HashMap<Id, Vec<(Id, u64)>> = HashMap::new();
    let ends: BTreeSet<Id> = out
        .tests
        .iter()
        .filter(|t| t.significant)
        .flat_map(|t| [t.a, t.b])
        .collect();
    for a in &ends {
        let mut m: HashMap<Id, u64> = HashMap::new();
        for p in ix.plays(*a) {
            let u = u64::from(w.unit[p.coin as usize]);
            for q in ix.coin(p.coin) {
                if q.wallet != *a && ix.active.contains(&q.wallet) {
                    *m.entry(q.wallet).or_default() += u;
                }
            }
        }
        let mut v: Vec<(Id, u64)> = m.into_iter().collect();
        v.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
        v.truncate(WIDE + 1);
        theirs.insert(*a, v);
    }
    let stands = |a: Id, b: Id, s: u64| -> bool {
        let v = theirs.get(&a).map(Vec::as_slice).unwrap_or(&[]);
        let rest: Vec<u64> = v.iter().filter(|x| x.0 != b).map(|x| x.1).collect();
        let r = rest.get(WIDE - 1).copied().unwrap_or(0);
        s as f64 >= STANDOUT * r as f64
    };
    for t in out.tests.iter_mut().filter(|t| t.significant) {
        let units: u64 = t.hits().map(|c| u64::from(w.unit[c as usize])).sum();
        if !stands(t.a, t.b, units) || !stands(t.b, t.a, units) {
            t.significant = false;
            t.facts["stands_out"] = json!(false);
            out.blended += 1;
        }
    }
    let mut degree: HashMap<Id, usize> = HashMap::new();
    for t in out.tests.iter().filter(|t| t.significant) {
        *degree.entry(t.a).or_default() += 1;
        *degree.entry(t.b).or_default() += 1;
    }
    out.wide = degree
        .into_iter()
        .filter(|(_, n)| *n >= WIDE)
        .map(|(w, _)| w)
        .collect();
    out
}

impl Out {
    pub fn links(&self, ix: &Index) -> Vec<Link> {
        self.tests
            .iter()
            .filter(|t| t.significant && !self.wide.contains(&t.a) && !self.wide.contains(&t.b))
            .map(|t| {
                let s = stats::strength(t, MODERATE_SUPPORT);
                stats::link(ix, t, "rare_overlap", s, 0, false)
            })
            .collect()
    }

    pub fn report(&self) -> Value {
        stats::summary(
            &self.tests,
            &self.m,
            &self.cut,
            json!({"candidates": self.candidates, "rare_enum": self.rare, "units": UNITS,
                   "min_days": MIN_DAYS, "wide_interest_wallets": self.wide.len(),
                   "wide_at": WIDE, "not_standing_out": self.blended, "standout": STANDOUT}),
        )
    }

    pub fn get(&self, a: Id, b: Id) -> Option<&Test> {
        let k = (a.min(b), a.max(b));
        self.tests
            .binary_search_by_key(&k, |x| (x.a, x.b))
            .ok()
            .map(|i| &self.tests[i])
    }
}
