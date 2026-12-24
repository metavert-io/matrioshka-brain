//! Item 7: lifecycle synchrony and splits.
//!
//! - [`levels`] (`exit_level`): two wallets' first exits from the same
//!   coins at the same price level (within [`LEVEL_TOL`] in log price: the
//!   pool's reserves say the price), at *different* moments (more than
//!   `SAME_TIME` slots apart): a shared trigger price, not a shared clock.
//!   Null per coin: the coin's crowd (the share of other wallets' exits at
//!   that level, away from that moment; prices where everyone sells make
//!   hits cheap) and each wallet's own take-profit habit (its entry price
//!   in this coin plus each gain it took elsewhere), the larger, both ways.
//! - [`splits`] (`split_buy`): buys of the same coin within
//!   [`SPLIT_SLOTS`] of each other that split one amount: equal amounts (to
//!   0.1%) or SOL amounts summing to a round tenth of a SOL (to 0.05%)
//!   where neither part is round; amounts many wallets use (defaults) never
//!   count. Null per coin: the share of the crowd's nearby buys that would
//!   match (smoothed towards the amount's base rate) and each wallet's own
//!   amounts, the larger, both ways.
//! - [`lifecycles`] (`same_lifecycle`, a supporting signal on pairs other
//!   evidence names): first and last activity (from trade histories when
//!   read, else the tape) within [`LIFE_H`] hours of each other, neither at
//!   the edge of what was read (censored; a history whose start was cut at
//!   the trades' retention has an unknown first activity, review F1),
//!   against the population's share of wallets with both that close. Each
//!   link cites the swaps of those first and last activities (review F12).
//!   Wallet creation and first funding are funding-derived: left to the
//!   funding links, never used here.
//!
//! The first two are tested like the others (exact Poisson-binomial over
//! shared coins, Benjamini–Hochberg within strata against the pairs that
//! could share `min_coins` coins, leave-one-coin-out); lifecycles with
//! Benjamini–Hochberg over the pairs asked about.

use std::collections::{BTreeSet, HashMap};

use serde_json::{Value, json};

use super::super::model::{Link, Strength};
use super::super::run::Params;
use super::super::tape::{Id, Ref};
use super::stats::{self, Cell, Test};
use super::{Index, Play, SAME_TIME};

/// Two exits at the same level: within this in log price (2%).
pub const LEVEL_TOL: f64 = 0.0198;
/// Buys that split one amount: within this many slots (5 minutes).
pub const SPLIT_SLOTS: i64 = 750;
/// Equal amounts: within this share.
pub const EQUAL_TOL: f64 = 0.001;
/// A round amount: a multiple of this (lamports), within [`ROUND_TOL`].
pub const ROUND_LAMPORTS: i64 = 100_000_000;
pub const ROUND_TOL: f64 = 0.0005;
/// An amount at least this many wallets use, and [`SPIKE`] times as many
/// as the amounts around it (±2%), is a default (0.1 SOL, an app's
/// preset): a spike in the amounts' distribution, not just a busy range.
pub const COMMON_AMOUNT: usize = 25;
pub const SPIKE: f64 = 4.0;
/// More neighbours than this: a crowd, not enumerated.
pub const CROWD_ENUM: usize = 40;
pub const ALPHA: f64 = 2.0;
pub const MODERATE_SUPPORT: usize = 8;
/// First (or last) activity this close (hours).
pub const LIFE_H: i64 = 6;
/// Activity within this of the edge of what was read is censored.
pub const EDGE_S: i64 = 86_400;

/// A method's result (levels and splits).
#[derive(Clone, Debug, Default)]
pub struct Out {
    pub tests: Vec<Test>,
    pub m: Vec<f64>,
    pub cut: Vec<f64>,
    pub candidates: usize,
    pub extra: Value,
}

impl Out {
    pub fn links(&self, ix: &Index, kind: &'static str) -> Vec<Link> {
        self.tests
            .iter()
            .filter(|t| t.significant)
            .map(|t| {
                let s = stats::strength(t, MODERATE_SUPPORT);
                stats::link(ix, t, kind, s, 0, kind == "exit_level")
            })
            .collect()
    }

    pub fn report(&self) -> Value {
        let mut e = self.extra.clone();
        e["candidates"] = json!(self.candidates);
        stats::summary(&self.tests, &self.m, &self.cut, e)
    }

    pub fn get(&self, a: Id, b: Id) -> Option<&Test> {
        let k = (a.min(b), a.max(b));
        self.tests
            .binary_search_by_key(&k, |x| (x.a, x.b))
            .ok()
            .map(|i| &self.tests[i])
    }
}

fn finish(ix: &Index, p: &Params, out: &mut Out) {
    let min = p.min_coins;
    out.m = stats::bound(ix, min);
    out.cut = stats::fdr(&mut out.tests, &out.m, p.q, min);
    for t in out.tests.iter_mut().filter(|t| t.significant) {
        t.robust = stats::survives(t, out.cut[t.stratum], min, 1.0);
    }
}

fn candidates(counts: HashMap<(Id, Id), u16>, min: usize) -> Vec<(Id, Id)> {
    let mut v: Vec<(Id, Id)> = counts
        .into_iter()
        .filter(|(_, k)| *k as usize >= min)
        .map(|(k, _)| k)
        .collect();
    v.sort_unstable();
    v
}

// ---- exits at the same price level ----

/// A coin's exits: (log price, slot, wallet), by price.
fn exits_of(ps: &[Play]) -> Vec<(f64, i64, Id)> {
    let mut v: Vec<(f64, i64, Id)> = ps
        .iter()
        .filter(|p| p.exits())
        .map(|p| (f64::from(p.exit_px), p.exit, p.wallet))
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    v
}

fn level_range(list: &[(f64, i64, Id)], px: f64) -> (usize, usize) {
    (
        list.partition_point(|x| x.0 < px - LEVEL_TOL),
        list.partition_point(|x| x.0 <= px + LEVEL_TOL),
    )
}

/// Runs the price-level method.
pub fn levels(ix: &Index, p: &Params) -> Out {
    let mut out = Out::default();
    let min = p.min_coins;
    let nc = ix.t.coins.len() as u32;
    let ex: Vec<Vec<(f64, i64, Id)>> = (0..nc).map(|c| exits_of(ix.coin(c))).collect();
    let mut counts: HashMap<(Id, Id), u16> = HashMap::new();
    let mut crowded = 0usize;
    for list in &ex {
        let mut seen: BTreeSet<(Id, Id)> = BTreeSet::new();
        for (i, (px, slot, w)) in list.iter().enumerate() {
            if !ix.active.contains(w) {
                continue;
            }
            let (lo, hi) = level_range(list, *px);
            if hi - lo > CROWD_ENUM + 1 {
                crowded += 1;
                continue;
            }
            for (_, s2, w2) in &list[i + 1..hi] {
                if w2 != w && ix.active.contains(w2) && (s2 - slot).abs() > SAME_TIME {
                    seen.insert(((*w).min(*w2), (*w).max(*w2)));
                }
            }
        }
        for k in seen {
            let x = counts.entry(k).or_default();
            *x = x.saturating_add(1);
        }
    }
    let cands = candidates(counts, min);
    out.candidates = cands.len();
    // Each active wallet's gains (exit over entry, log) across its coins.
    let mut gains: HashMap<Id, Vec<f64>> = HashMap::new();
    for w in &ix.active {
        let mut g: Vec<f64> = ix
            .plays(*w)
            .filter(|p| p.exits())
            .map(|p| f64::from(p.exit_px - p.entry_px))
            .collect();
        g.sort_by(f64::total_cmp);
        gains.insert(*w, g);
    }
    let empty = vec![];
    for (a, b) in cands {
        let (ga, gb) = (
            gains.get(&a).unwrap_or(&empty),
            gains.get(&b).unwrap_or(&empty),
        );
        let cells: Vec<Cell> = ix
            .shared(a, b)
            .into_iter()
            .filter(|(x, y)| x.exits() && y.exits())
            .map(|(x, y)| {
                let list = &ex[x.coin as usize];
                let (xa, xb) = (f64::from(x.exit_px), f64::from(y.exit_px));
                let hit = (xa - xb).abs() <= LEVEL_TOL && (x.exit - y.exit).abs() > SAME_TIME;
                let span = list.last().map_or(0.0, |l| l.0) - list.first().map_or(0.0, |f| f.0);
                let u = (2.0 * LEVEL_TOL / (span + 2.0 * LEVEL_TOL)).min(1.0);
                let crowd = |px: f64, slot: i64| {
                    let (lo, hi) = level_range(list, px);
                    let k = list[lo..hi]
                        .iter()
                        .filter(|(_, s, w)| *w != a && *w != b && (s - slot).abs() > SAME_TIME)
                        .count();
                    stats::crowd(k, list.len().saturating_sub(2), u, ALPHA)
                };
                // Own habit: its entry here plus a gain it took elsewhere.
                let own = |g: &[f64], entry: f64, target: f64| {
                    if g.is_empty() {
                        return 0.0;
                    }
                    let lo = g.partition_point(|v| *v < target - entry - LEVEL_TOL);
                    let hi = g.partition_point(|v| *v <= target - entry + LEVEL_TOL);
                    (hi - lo) as f64 / g.len() as f64
                };
                let pc = crowd(xa, x.exit)
                    .max(crowd(xb, y.exit))
                    .max(own(gb, f64::from(y.entry_px), xa))
                    .max(own(ga, f64::from(x.entry_px), xb));
                Cell {
                    coin: x.coin,
                    p: pc,
                    hit,
                }
            })
            .collect();
        let mut t = Test::new(
            a,
            b,
            cells,
            1.0,
            stats::stratum(ix.activity(a).min(ix.activity(b))),
        );
        let gaps: Vec<i64> = t
            .hits()
            .filter_map(|c| Some((ix.play(a, c)?.exit - ix.play(b, c)?.exit).abs()))
            .collect();
        t.facts = json!({"method": "exit_levels", "tolerance_log": LEVEL_TOL,
                         "gap_median_slots": median(&gaps)});
        out.tests.push(t);
    }
    out.extra = json!({"crowded_exits": crowded, "tolerance_log": LEVEL_TOL});
    finish(ix, p, &mut out);
    out
}

fn median(v: &[i64]) -> Option<i64> {
    let mut v = v.to_vec();
    v.sort_unstable();
    v.get(v.len() / 2).copied()
}

// ---- buys that split one amount ----

fn round_dist(x: i64) -> f64 {
    let r = x.rem_euclid(ROUND_LAMPORTS);
    r.min(ROUND_LAMPORTS - r) as f64
}

/// Whether two first buys split one amount: equal (same unit), or SOL
/// parts summing to a round tenth where neither part is a round hundredth.
pub fn splits_one(a: i64, a_sol: bool, b: i64, b_sol: bool) -> bool {
    if a <= 0 || b <= 0 || a_sol != b_sol {
        return false;
    }
    let equal = (a - b).abs() as f64 <= (EQUAL_TOL * a.max(b) as f64).max(1.0);
    if equal {
        return true;
    }
    if !a_sol {
        return false;
    }
    let part_round = |x: i64| {
        let r = x.rem_euclid(ROUND_LAMPORTS / 10);
        (r.min(ROUND_LAMPORTS / 10 - r) as f64) <= ROUND_TOL * x as f64
    };
    let s = a + b;
    round_dist(s) <= ROUND_TOL * s as f64 && !part_round(a) && !part_round(b)
}

/// An amount's bucket (unit, 0.1% steps).
fn amount_key(x: i64, sol: bool) -> (bool, i64) {
    (
        sol,
        ((x.max(1) as f64).ln() / (1.0 + EQUAL_TOL).ln()).round() as i64,
    )
}

/// Runs the split method.
pub fn splits(ix: &Index, p: &Params) -> Out {
    let mut out = Out::default();
    let min = p.min_coins;
    // Amounts' base rates: wallets per 0.1% bucket.
    let mut users: HashMap<(bool, i64), BTreeSet<Id>> = HashMap::new();
    for pl in &ix.d.plays {
        users
            .entry(amount_key(pl.chosen, pl.chosen_sol))
            .or_default()
            .insert(pl.wallet);
    }
    let total = ix.d.plays.len().max(1) as f64;
    let users_near = |x: i64, sol: bool| -> usize {
        let (u, k) = amount_key(x, sol);
        (k - 1..=k + 1)
            .map(|j| users.get(&(u, j)).map_or(0, BTreeSet::len))
            .sum()
    };
    let common = |x: i64, sol: bool| {
        let near = users_near(x, sol);
        if near < COMMON_AMOUNT {
            return false;
        }
        // The amounts around it: ±2% in 0.1% steps, its own ±0.1% left out.
        let (u, k) = amount_key(x, sol);
        let around: usize = (k - 20..=k + 20)
            .filter(|j| (j - k).abs() > 1)
            .map(|j| users.get(&(u, j)).map_or(0, BTreeSet::len))
            .sum();
        near as f64 >= SPIKE * 3.0 * around as f64 / 38.0
    };
    // A random buy's chance of matching x: its equal share plus a round-sum
    // allowance for SOL amounts.
    let base = |x: i64, sol: bool| -> f64 {
        let eq = users_near(x, sol) as f64 / total;
        // A partner of about the same size lands within ROUND_TOL of a
        // round sum about this often.
        let round = (4.0 * ROUND_TOL * x as f64 / ROUND_LAMPORTS as f64).min(1.0);
        if sol { (eq + round).min(1.0) } else { eq }
    };
    let nc = ix.t.coins.len() as u32;
    let buys: Vec<Vec<(i64, Id, i64, bool)>> = (0..nc)
        .map(|c| {
            let mut v: Vec<(i64, Id, i64, bool)> = ix
                .coin(c)
                .iter()
                .map(|p| (p.entry, p.wallet, p.chosen, p.chosen_sol))
                .collect();
            v.sort_unstable();
            v
        })
        .collect();
    let mut counts: HashMap<(Id, Id), u16> = HashMap::new();
    let mut crowded = 0usize;
    for list in &buys {
        let mut seen: BTreeSet<(Id, Id)> = BTreeSet::new();
        for (i, (s, w, x, sol)) in list.iter().enumerate() {
            if !ix.active.contains(w) || common(*x, *sol) {
                continue;
            }
            let hi = list.partition_point(|y| y.0 <= s + SPLIT_SLOTS);
            let lo = list.partition_point(|y| y.0 < s - SPLIT_SLOTS);
            if hi - lo > CROWD_ENUM + 1 {
                crowded += 1;
                continue;
            }
            for (_, w2, x2, sol2) in &list[i + 1..hi] {
                if w2 != w
                    && ix.active.contains(w2)
                    && !common(*x2, *sol2)
                    && splits_one(*x, *sol, *x2, *sol2)
                {
                    seen.insert(((*w).min(*w2), (*w).max(*w2)));
                }
            }
        }
        for k in seen {
            let x = counts.entry(k).or_default();
            *x = x.saturating_add(1);
        }
    }
    let cands = candidates(counts, min);
    out.candidates = cands.len();
    let amounts = |w: Id| -> Vec<(i64, bool, u32)> {
        ix.plays(w)
            .map(|p| (p.chosen, p.chosen_sol, p.coin))
            .collect()
    };
    for (a, b) in cands {
        let (am_a, am_b) = (amounts(a), amounts(b));
        let cells: Vec<Cell> = ix
            .shared(a, b)
            .into_iter()
            .map(|(x, y)| {
                let list = &buys[x.coin as usize];
                let near = (x.entry - y.entry).abs() <= SPLIT_SLOTS;
                let ok = !common(x.chosen, x.chosen_sol) && !common(y.chosen, y.chosen_sol);
                let hit = near && ok && splits_one(x.chosen, x.chosen_sol, y.chosen, y.chosen_sol);
                if !ok {
                    return Cell {
                        coin: x.coin,
                        p: 0.0,
                        hit: false,
                    };
                }
                // The crowd's nearby buys that would split with this one.
                let crowd = |pl: &Play| {
                    let lo = list.partition_point(|z| z.0 < pl.entry - SPLIT_SLOTS);
                    let hi = list.partition_point(|z| z.0 <= pl.entry + SPLIT_SLOTS);
                    let others: Vec<&(i64, Id, i64, bool)> = list[lo..hi]
                        .iter()
                        .filter(|z| z.1 != a && z.1 != b)
                        .collect();
                    let k = others
                        .iter()
                        .filter(|z| splits_one(pl.chosen, pl.chosen_sol, z.2, z.3))
                        .count();
                    stats::crowd(k, others.len(), base(pl.chosen, pl.chosen_sol), ALPHA)
                };
                // Own amounts elsewhere that would split with the other's.
                let own = |am: &[(i64, bool, u32)], pl: &Play| {
                    let rest: Vec<&(i64, bool, u32)> =
                        am.iter().filter(|z| z.2 != pl.coin).collect();
                    if rest.is_empty() {
                        return 0.0;
                    }
                    let k = rest
                        .iter()
                        .filter(|z| splits_one(pl.chosen, pl.chosen_sol, z.0, z.1))
                        .count();
                    k as f64 / rest.len() as f64
                };
                let pc = crowd(x).max(crowd(y)).max(own(&am_b, x)).max(own(&am_a, y));
                Cell {
                    coin: x.coin,
                    p: pc,
                    hit,
                }
            })
            .collect();
        let mut t = Test::new(
            a,
            b,
            cells,
            1.0,
            stats::stratum(ix.activity(a).min(ix.activity(b))),
        );
        let equal = t
            .hits()
            .filter(|c| {
                let (Some(x), Some(y)) = (ix.play(a, *c), ix.play(b, *c)) else {
                    return false;
                };
                (x.chosen - y.chosen).abs() as f64
                    <= (EQUAL_TOL * x.chosen.max(y.chosen) as f64).max(1.0)
            })
            .count();
        t.facts = json!({"method": "splits", "equal_parts": equal, "round_sums": t.support - equal,
                         "within_slots": SPLIT_SLOTS});
        out.tests.push(t);
    }
    out.extra = json!({"crowded_buys": crowded, "common_amount_wallets": COMMON_AMOUNT});
    finish(ix, p, &mut out);
    out
}

// ---- first and last activity ----

/// A wallet's first and last activity (unix seconds), each `None` when at
/// the edge of what was read (censored).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Life {
    pub first: Option<i64>,
    pub last: Option<i64>,
    pub from_history: bool,
    /// From the tape: the plays' first buys at the first and last
    /// activity (what a link cites, read back like the other links').
    pub refs: [Option<Ref>; 2],
}

/// Each wallet's lifecycle: from its history when read, else its plays on
/// the tape (the run's span).
pub fn lives(ix: &Index) -> HashMap<Id, Life> {
    let mut out = HashMap::new();
    let (t0, t1) = (ix.t.from, ix.t.to);
    for (w, idx) in &ix.by_wallet {
        let life = if let Some(h) = ix.d.histories.get(w).filter(|h| !h.times.is_empty()) {
            let (s, e) = (h.start().unwrap_or(0), h.end().unwrap_or(0));
            // A start cut at the retention horizon: what came before is
            // gone, so the first activity is unknown.
            let first = h
                .times
                .first()
                .copied()
                .filter(|f| *f - s > EDGE_S && !h.partial && !h.clipped);
            let last = h
                .times
                .last()
                .copied()
                .filter(|l| e - *l > EDGE_S && !h.partial);
            Life {
                first,
                last,
                from_history: true,
                refs: [None, None],
            }
        } else {
            let ps: Vec<&Play> = idx.iter().map(|i| &ix.d.plays[*i as usize]).collect();
            let (Some(f), Some(l)) = (
                ps.iter().min_by_key(|p| (p.entry_at, p.coin)),
                ps.iter().max_by_key(|p| (p.entry_at, p.coin)),
            ) else {
                continue;
            };
            let r = |p: &Play| Ref {
                coin: p.coin,
                wallet: p.wallet,
                slot: p.entry,
                buy: true,
            };
            Life {
                first: Some(f.entry_at).filter(|x| x - t0 > EDGE_S),
                last: Some(l.entry_at).filter(|x| t1 - x > EDGE_S),
                from_history: false,
                refs: [Some(r(f)), Some(r(l))],
            }
        };
        out.insert(*w, life);
    }
    out
}

/// The lifecycle tests.
#[derive(Clone, Debug, Default)]
pub struct LifeOut {
    pub tests: Vec<Test>,
    pub population: usize,
    /// Pairs asked about that could be tested (the hypotheses).
    pub asked: usize,
    /// The lifecycles of the wallets with a hit (what their links cite).
    pub lives: HashMap<Id, Life>,
}

/// Tests the pairs asked about: both wallets' lifecycles from the same
/// source (histories, or the tape), against the population from that
/// source: the share of other wallets as close to the pair's first (and,
/// when both are, last) activity, (k + 1) / (n + 1). Benjamini–Hochberg
/// over every pair asked about that could be tested (with or without a
/// hit).
pub fn lifecycles(ix: &Index, pairs: &BTreeSet<(Id, Id)>, p: &Params) -> LifeOut {
    let lv = lives(ix);
    let h = LIFE_H * 3600;
    // Per source: (first, last) of every wallet, uncensored ones only.
    let pop = |hist: bool| -> (Vec<i64>, Vec<i64>, Vec<(i64, i64)>) {
        let src: Vec<&Life> = lv.values().filter(|l| l.from_history == hist).collect();
        let mut f: Vec<i64> = src.iter().filter_map(|l| l.first).collect();
        let mut l: Vec<i64> = src.iter().filter_map(|l| l.last).collect();
        let both: Vec<(i64, i64)> = src
            .iter()
            .filter_map(|x| Some((x.first?, x.last?)))
            .collect();
        f.sort_unstable();
        l.sort_unstable();
        (f, l, both)
    };
    let pops = [pop(false), pop(true)];
    // The share of others within h, leaving the pair out, with one added
    // to both (a valid p-value however few are close).
    let share =
        |k: usize, n: usize| (k.saturating_sub(2) + 1) as f64 / (n.saturating_sub(2) + 1) as f64;
    let near =
        |v: &[i64], x: i64| v.partition_point(|y| *y <= x + h) - v.partition_point(|y| *y < x - h);
    let mut out = LifeOut {
        population: lv.len(),
        ..LifeOut::default()
    };
    for (a, b) in pairs {
        let (Some(la), Some(lb)) = (lv.get(a), lv.get(b)) else {
            continue;
        };
        if la.from_history != lb.from_history {
            continue;
        }
        let testable =
            (la.first.is_some() && lb.first.is_some()) || (la.last.is_some() && lb.last.is_some());
        if !testable {
            continue;
        }
        out.asked += 1;
        let (firsts, lasts, both) = &pops[usize::from(la.from_history)];
        let hit_f = matches!((la.first, lb.first), (Some(x), Some(y)) if (x - y).abs() <= h);
        let hit_l = matches!((la.last, lb.last), (Some(x), Some(y)) if (x - y).abs() <= h);
        if !hit_f && !hit_l {
            continue;
        }
        let pv = if hit_f && hit_l {
            let joint = |f: i64, l: i64| {
                let k = both
                    .iter()
                    .filter(|(x, y)| (x - f).abs() <= h && (y - l).abs() <= h)
                    .count();
                share(k, both.len())
            };
            joint(la.first.unwrap_or(0), la.last.unwrap_or(0))
                .max(joint(lb.first.unwrap_or(0), lb.last.unwrap_or(0)))
        } else if hit_f {
            let (x, y) = (la.first.unwrap_or(0), lb.first.unwrap_or(0));
            share(near(firsts, x), firsts.len()).max(share(near(firsts, y), firsts.len()))
        } else {
            let (x, y) = (la.last.unwrap_or(0), lb.last.unwrap_or(0));
            share(near(lasts, x), lasts.len()).max(share(near(lasts, y), lasts.len()))
        };
        let gap = |x: Option<i64>, y: Option<i64>| match (x, y) {
            (Some(x), Some(y)) => Some(((x - y).abs() as f64 / 360.0).round() / 10.0),
            _ => None,
        };
        out.lives.insert(*a, *la);
        out.lives.insert(*b, *lb);
        out.tests.push(Test {
            a: *a,
            b: *b,
            cells: vec![],
            support: usize::from(hit_f) + usize::from(hit_l),
            expected: 0.0,
            p: pv.clamp(f64::MIN_POSITIVE, 1.0),
            q: 1.0,
            stratum: 0,
            significant: false,
            robust: true,
            facts: json!({"method": "lifecycle", "first_gap_h": gap(la.first, lb.first),
                          "last_gap_h": gap(la.last, lb.last), "first_together": hit_f,
                          "last_together": hit_l, "from_history": la.from_history}),
        });
    }
    let m = vec![out.asked as f64, 0.0, 0.0, 0.0];
    stats::fdr(&mut out.tests, &m, p.q, 1);
    out
}

impl LifeOut {
    /// The links, each citing what its lifecycles rest on (review F12):
    /// from histories, the swaps at both wallets' first and last activity
    /// and their reads' answers; from the tape, the first buys at them
    /// (read back after the run like the other links').
    pub fn links(&self, ix: &Index) -> Vec<Link> {
        self.tests
            .iter()
            .filter(|t| t.significant)
            .map(|t| {
                let mut l = Link::new(t.a, t.b, "same_lifecycle", Strength::Weak);
                for w in [t.a, t.b] {
                    let Some(life) = self.lives.get(&w) else {
                        continue;
                    };
                    if life.from_history {
                        let Some(h) = ix.d.histories.get(&w) else {
                            continue;
                        };
                        let (first, last) = h.ends();
                        for s in [first, last].into_iter().flatten() {
                            l.txs.insert(s.signature.clone());
                            l.evs.insert(s.evidence.clone());
                        }
                        l.evs.extend(h.evidence.iter().take(4).cloned());
                    } else {
                        for r in life.refs.iter().flatten() {
                            l.refs.insert(*r);
                            l.coins.insert(r.coin);
                        }
                    }
                }
                l.facts = Some(t.facts.clone());
                l.stat = Some(super::super::model::Stat {
                    shared: 0,
                    support: t.support,
                    expected: 0.0,
                    p: t.p,
                    q: t.q,
                    stratum: 0,
                    same_slot: 0,
                    from_first: 0,
                    to_first: 0,
                    delta: 0,
                    robust: true,
                });
                l
            })
            .collect()
    }

    pub fn report(&self) -> Value {
        json!({"tested": self.asked, "with_a_hit": self.tests.len(),
               "significant": self.tests.iter().filter(|t| t.significant).count(),
               "population": self.population, "within_hours": LIFE_H,
               "funding_derived": "never used (wallet creation and first funding are the funding links')"})
    }

    pub fn get(&self, a: Id, b: Id) -> Option<&Test> {
        let k = (a.min(b), a.max(b));
        self.tests.iter().find(|x| (x.a, x.b) == k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_are_equal_parts_or_round_sums() {
        let sol = 1_000_000_000i64;
        // Equal non-round amounts.
        assert!(splits_one(734_100_000, true, 734_200_000, true));
        assert!(!splits_one(734_100_000, true, 744_100_000, true));
        // 0.3741 + 0.4259 = 0.8 SOL.
        assert!(splits_one(374_100_000, true, 425_900_000, true));
        // Round parts don't count as a split sum.
        assert!(!splits_one(sol / 2, true, 3 * sol / 10, true));
        // Units must agree; tokens split only into equal parts.
        assert!(!splits_one(374_100_000, true, 374_100_000, false));
        assert!(splits_one(12_345_678, false, 12_345_678, false));
        assert!(!splits_one(12_345_678, false, 87_654_322, false));
    }

    /// A lifecycle link cites what its lifecycles rest on: from histories,
    /// the swaps at both wallets' first and last activity and their reads'
    /// answers; from the tape, the first buys at them, read back after the
    /// run like the other links' (review F12).
    #[test]
    fn lifecycle_links_cite_their_first_and_last_swaps() {
        use super::super::super::confound::Confounds;
        use super::super::super::tape::Tape;
        use super::super::rhythm::tests::cited;
        use super::super::{Data, Index};
        let t = Tape::default();
        let mut d = Data::default();
        d.histories.insert(1, cited("a", 40));
        d.histories.insert(2, cited("b", 40));
        let c = Confounds::default();
        let ix = Index::new(&t, &d, &c, 5);
        let test = |a: Id, b: Id| {
            let mut x = Test::new(a, b, vec![], 1.0, 0);
            x.significant = true;
            x.facts = json!({"method": "lifecycle"});
            x
        };
        let hist = Life {
            first: Some(1_000),
            last: Some(24_400),
            from_history: true,
            refs: [None, None],
        };
        let r = |w: Id, coin: u32| Ref {
            coin,
            wallet: w,
            slot: 100 + i64::from(coin),
            buy: true,
        };
        let tape = |w: Id| Life {
            first: Some(1),
            last: Some(2),
            from_history: false,
            refs: [Some(r(w, 0)), Some(r(w, 3))],
        };
        let out = LifeOut {
            tests: vec![test(1, 2), test(3, 4)],
            lives: [(1, hist), (2, hist), (3, tape(3)), (4, tape(4))]
                .into_iter()
                .collect(),
            ..LifeOut::default()
        };
        let ls = out.links(&ix);
        assert_eq!(ls.len(), 2);
        let h = &ls[0];
        for tag in ["a", "b"] {
            for k in [0, 39] {
                assert!(h.txs.contains(&format!("{tag}-sig-{k}")), "{:?}", h.txs);
                assert!(h.evs.contains(&format!("{tag}-swap-ev-{k}")), "{:?}", h.evs);
            }
            assert!(h.evs.contains(&format!("{tag}-read-ev")), "{:?}", h.evs);
        }
        let tp = &ls[1];
        assert_eq!(tp.refs.len(), 4, "{:?}", tp.refs);
        assert!(tp.refs.contains(&r(3, 0)) && tp.refs.contains(&r(4, 3)));
    }
}
