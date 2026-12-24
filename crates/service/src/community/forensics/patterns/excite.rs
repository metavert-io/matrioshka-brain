//! Item 4, mutual excitation: does one wallet trade a coin within a lag of
//! the other's trade in it (entries near entries, exits near exits), at
//! lags up to minutes, in more coins than chance allows? A robust
//! cross-excitation estimator rather than a fitted multivariate Hawkes
//! process (tens of thousands of wallets): for each pair and lag scale ℓ
//! ([`SCALES_S`], up to `community.wallets.max_lag_s`), each shared coin is
//! one Bernoulli cell, "a hit within ℓ".
//!
//! **Null, controlled for the coin's popularity and its moments**: one
//! wallet's event is replaced by a random event of the coin's own crowd
//! (every other wallet's entries, or exits, in the coverage), so a burst of
//! buying that pulls many wallets in at once (a price move, a post) makes
//! hits cheap there; smoothed towards uniform over the coverage for thin
//! coins ([`ALPHA`]). Second null: each wallet's own launch-relative timing
//! profile (a bot with a steady latency). Each cell's chance is the larger
//! of the two, taken both ways (each wallet's event replaced), and entries
//! and exits joined as a union (conservative when they are correlated).
//! The count of hits is then an exact Poisson-binomial tail; the best scale
//! is taken with a Bonferroni factor for the scales tried; Benjamini–
//! Hochberg within activity strata (the hypotheses bounded by the pairs that
//! could share `min_coins` coins); leave-one-coin-out robustness.
//!
//! **Copy-trading** is tested on its own, on every shared coin (bursts
//! included: copy-traders follow busy wallets at busy moments): one wallet
//! entering a steady few slots after the other (the median lag of the
//! leading side, 2 to [`LAG_WINDOW`] slots, with an interquartile range ≤
//! [`TIGHT_IQR`]), counted against the coin's crowd at that lag and the
//! follower's own timing profile, with a Bonferroni factor for the lags and
//! sides tried, Benjamini–Hochberg as above. A pair that follows is
//! "follows" (weak), never co-movement; a wallet following two or more is
//! tagged a copy-trader (left out).
//!
//! **Bursts**: a coin where more than [`BURST`] other wallets traded within
//! [`BURST_SLOTS`] (two minutes) of either wallet's moment is left out of
//! the test at every scale (as `cotrade` drops crowded intervals: the null
//! conditions on how busy the moment was). A burst is many people
//! answering the same signal (a caller, a post, a listing): inside it two
//! of them meet within seconds far more often than the coin's crowd as a
//! whole says, and that says nothing about the two. Co-movement minutes
//! apart is looked for in quiet moments; the launch's busy minutes are
//! `cotrade`'s (same-slot entries).
//!
//! Candidates are pairs with events within the widest scale whose
//! neighbourhood isn't a crowd (more than [`CROWD_ENUM`] events within the
//! scale), in at least `min_coins` coins; the test then uses every shared
//! coin that isn't a burst at the scale.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::super::confound::{Class, Confounds};
use super::super::cotrade::{LAG_WINDOW, LEAD_P, LEAD_SHARE, sign_p};
use super::super::model::{Link, Strength};
use super::super::run::Params;
use super::super::tape::Id;
use super::stats::{self, Cell, Test};
use super::{Index, Play, SLOTS_PER_S};

/// The lag scales (seconds) tried, up to the setting's longest.
pub const SCALES_S: [i64; 4] = [5, 30, 120, 300];
/// More events than this within a scale of a moment: a crowd (the pair
/// isn't enumerated there; the test still counts the coin).
pub const CROWD_ENUM: usize = 40;
/// Pseudo-members pulling a thin coin's crowd towards uniform.
pub const ALPHA: f64 = 2.0;
/// More other wallets than this trading within [`BURST_SLOTS`] of a
/// moment: a burst, left out of the test.
pub const BURST: usize = 12;
pub const BURST_SLOTS: i64 = 300;
/// A copy-trading lag is this steady (interquartile range, slots).
pub const TIGHT_IQR: i64 = 10;
/// Coins a moderate link needs.
pub const MODERATE_SUPPORT: usize = 8;

/// One tested pair.
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub t: Test,
    pub scale: i64,
    /// The copy-trading pattern's follower.
    pub follower: Option<Id>,
}

/// A copy-trading test: the pair (`t`), who leads and follows, the lag.
#[derive(Clone, Debug, PartialEq)]
pub struct Copy {
    pub t: Test,
    pub leader: Id,
    pub follower: Id,
    pub lag: i64,
    pub iqr: i64,
}

/// The method's result.
#[derive(Clone, Debug, Default)]
pub struct Out {
    pub tests: Vec<Pair>,
    pub copies: Vec<Copy>,
    pub m: Vec<f64>,
    pub cut: Vec<f64>,
    pub scales: Vec<i64>,
    pub crowded: usize,
    pub candidates: usize,
}

/// A coin's events: (slot, wallet), sorted.
struct Events {
    entries: Vec<(i64, Id)>,
    exits: Vec<(i64, Id)>,
}

fn events(ps: &[Play]) -> Events {
    let mut entries: Vec<(i64, Id)> = ps.iter().map(|p| (p.entry, p.wallet)).collect();
    let mut exits: Vec<(i64, Id)> = ps
        .iter()
        .filter(|p| p.exits())
        .map(|p| (p.exit, p.wallet))
        .collect();
    entries.sort_unstable();
    exits.sort_unstable();
    Events { entries, exits }
}

fn count_in(list: &[(i64, Id)], lo: i64, hi: i64) -> usize {
    let a = list.partition_point(|x| x.0 < lo);
    let b = list.partition_point(|x| x.0 <= hi);
    b - a
}

fn frac_in(sorted: &[i64], lo: i64, hi: i64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let a = sorted.partition_point(|x| *x < lo);
    let b = sorted.partition_point(|x| *x <= hi);
    (b - a) as f64 / sorted.len() as f64
}

/// Each active wallet's launch-relative entry and exit offsets, sorted.
struct Profiles {
    entry: HashMap<Id, Vec<i64>>,
    exit: HashMap<Id, Vec<i64>>,
}

fn profiles(ix: &Index) -> Profiles {
    let mut entry: HashMap<Id, Vec<i64>> = HashMap::new();
    let mut exit: HashMap<Id, Vec<i64>> = HashMap::new();
    for w in &ix.active {
        for p in ix.plays(*w) {
            let a = ix.anchor(p.coin);
            entry.entry(*w).or_default().push(p.entry - a);
            if p.exits() {
                exit.entry(*w).or_default().push(p.exit - a);
            }
        }
    }
    for v in entry.values_mut().chain(exit.values_mut()) {
        v.sort_unstable();
    }
    Profiles { entry, exit }
}

/// What a pair's test needs: the coins' events, the wallets' profiles,
/// the scales.
pub struct Ctx<'a> {
    ix: &'a Index<'a>,
    ev: Vec<Events>,
    prof: Profiles,
    scales: Vec<i64>,
}

impl<'a> Ctx<'a> {
    pub fn new(ix: &'a Index<'a>, max_lag: i64) -> Ctx<'a> {
        let n = ix.t.coins.len() as u32;
        Ctx {
            ix,
            ev: (0..n).map(|c| events(ix.coin(c))).collect(),
            prof: profiles(ix),
            scales: scales_for(max_lag),
        }
    }

    /// The pair's test at its best scale (the p-value with the scales'
    /// Bonferroni factor), and the scale. The best is the smallest p-value
    /// among the scales with `min_coins` hits or more (a scale with fewer
    /// could never be significant), else among all of them (review F15).
    pub fn test(&self, a: Id, b: Id) -> Option<(Test, i64)> {
        let ix = self.ix;
        let empty: Vec<i64> = vec![];
        let mult = self.scales.len() as f64;
        let shared = ix.shared(a, b);
        let st = stats::stratum(ix.activity(a).min(ix.activity(b)));
        let get =
            |m: &HashMap<Id, Vec<i64>>, w: Id| m.get(&w).cloned().unwrap_or_else(|| empty.clone());
        let (pea, peb) = (get(&self.prof.entry, a), get(&self.prof.entry, b));
        let (pxa, pxb) = (get(&self.prof.exit, a), get(&self.prof.exit, b));
        let mut best: Option<(Test, i64)> = None;
        for l in &self.scales {
            let cells: Vec<Cell> = shared
                .iter()
                .filter_map(|(x, y)| {
                    let coin = x.coin;
                    let e = &self.ev[coin as usize];
                    // Other wallets' events within two minutes of either
                    // wallet's moment.
                    let busy = |list: &[(i64, Id)], m: i64, n: i64| {
                        let w = BURST_SLOTS;
                        let own = |z: i64| usize::from((z - m).abs() <= w);
                        count_in(list, m - w, m + w).saturating_sub(own(m) + own(n))
                    };
                    if busy(&e.entries, x.entry, y.entry).max(busy(&e.entries, y.entry, x.entry))
                        > BURST
                    {
                        return None;
                    }
                    let anchor = ix.anchor(coin);
                    let u = ((2 * l + 1) as f64 / ix.cover(coin).len() as f64).min(1.0);
                    let fe = chance(&e.entries, x.entry, y.entry, *l, u, anchor, &pea, &peb);
                    let mut hit = (x.entry - y.entry).abs() <= *l;
                    let mut pc = fe;
                    if x.exits()
                        && y.exits()
                        && busy(&e.exits, x.exit, y.exit).max(busy(&e.exits, y.exit, x.exit))
                            <= BURST
                    {
                        let fx = chance(&e.exits, x.exit, y.exit, *l, u, anchor, &pxa, &pxb);
                        hit |= (x.exit - y.exit).abs() <= *l;
                        pc = 1.0 - (1.0 - fe) * (1.0 - fx);
                    }
                    Some(Cell { coin, p: pc, hit })
                })
                .collect();
            let t = Test::new(a, b, cells, mult, st);
            let enough = |x: &Test| x.support >= ix.min_coins;
            let better = best
                .as_ref()
                .is_none_or(|(bt, _)| (enough(&t), -t.p) > (enough(bt), -bt.p));
            if better {
                best = Some((t, *l));
            }
        }
        best
    }
}

impl Ctx<'_> {
    /// The copy-trading test of a pair: the side that leads (two to
    /// LAG_WINDOW slots) steadily, as `lead()` and `cotrade` read a lead:
    /// at least [`LEAD_SHARE`] of the leads one way with a sign test under
    /// [`LEAD_P`] (ties are no lead), fewer than half of the entries within
    /// the window in the same slot (review F13); its median lag; each shared
    /// coin a hit when the follower entered within two slots of that lag
    /// after the leader; the chance of that from the coin's crowd at that
    /// moment and the follower's own profile (the larger).
    pub fn copy(&self, a: Id, b: Id) -> Option<Copy> {
        let ix = self.ix;
        let shared = ix.shared(a, b);
        let all: Vec<i64> = shared
            .iter()
            .map(|(x, y)| y.entry - x.entry)
            .filter(|d| d.abs() <= LAG_WINDOW)
            .collect();
        let same = all.iter().filter(|x| **x == 0).count();
        let d: Vec<i64> = all.into_iter().filter(|x| *x != 0).collect();
        let pos = d.iter().filter(|x| **x > 0).count();
        let neg = d.len() - pos;
        let n = pos + neg;
        let lead = pos.max(neg);
        if lead < 5
            || pos == neg
            || (lead as f64) < LEAD_SHARE * n as f64
            || sign_p(lead, n) >= LEAD_P
            || same as f64 >= 0.5 * (same + n) as f64
        {
            return None;
        }
        let mut lags: Vec<i64> = d
            .iter()
            .filter(|x| if pos > neg { **x > 0 } else { **x < 0 })
            .map(|x| x.abs())
            .collect();
        lags.sort_unstable();
        let q = |f: f64| lags[((lags.len() - 1) as f64 * f).round() as usize];
        let (lag, iqr) = (q(0.5), q(0.75) - q(0.25));
        if iqr > TIGHT_IQR || lag < 2 {
            return None;
        }
        let (leader, follower) = if pos > neg { (a, b) } else { (b, a) };
        let empty = vec![];
        let prof = self.prof.entry.get(&follower).unwrap_or(&empty);
        let cells: Vec<Cell> = shared
            .iter()
            .map(|(x, y)| {
                let (l, f) = if leader == a { (x, y) } else { (y, x) };
                let coin = x.coin;
                // After the leader: the same slot is no follow.
                let (lo, hi) = ((l.entry + lag - 2).max(l.entry + 1), l.entry + lag + 2);
                let list = &self.ev[coin as usize].entries;
                let own = usize::from((lo..=hi).contains(&l.entry))
                    + usize::from((lo..=hi).contains(&f.entry));
                let k = count_in(list, lo, hi).saturating_sub(own);
                let u = (5.0 / ix.cover(coin).len() as f64).min(1.0);
                let crowd = stats::crowd(k, list.len().saturating_sub(2), u, ALPHA);
                let anchor = ix.anchor(coin);
                let pf = frac_in(prof, lo - anchor, hi - anchor);
                Cell {
                    coin,
                    p: crowd.max(pf),
                    hit: (lo..=hi).contains(&f.entry),
                }
            })
            .collect();
        let st = stats::stratum(ix.activity(a).min(ix.activity(b)));
        let t = Test::new(a, b, cells, 2.0 * LAG_WINDOW as f64, st);
        Some(Copy {
            t,
            leader,
            follower,
            lag,
            iqr,
        })
    }
}

/// The scales (slots) up to the longest lag.
pub fn scales_for(max_lag: i64) -> Vec<i64> {
    SCALES_S
        .iter()
        .map(|s| (*s as f64 * SLOTS_PER_S).round() as i64)
        .filter(|l| *l <= max_lag.max(1))
        .collect()
}

/// The chance, under the larger of the two nulls taken both ways, that
/// the two events (`x` of A, `y` of B, slots) fall within `l`.
#[allow(clippy::too_many_arguments)]
fn chance(
    list: &[(i64, Id)],
    x: i64,
    y: i64,
    l: i64,
    u: f64,
    anchor: i64,
    prof_a: &[i64],
    prof_b: &[i64],
) -> f64 {
    let near = |c: i64| {
        let k = count_in(list, c - l, c + l);
        // The two wallets' own events are not their crowd.
        let own = 1 + usize::from((x - y).abs() <= l);
        let n = list.len().saturating_sub(2);
        stats::crowd(k.saturating_sub(own), n, u, ALPHA)
    };
    let c_b = near(x); // B's event replaced by the crowd's, around A's
    let c_a = near(y);
    let p_b = frac_in(prof_b, x - anchor - l, x - anchor + l);
    let p_a = frac_in(prof_a, y - anchor - l, y - anchor + l);
    c_b.max(c_a).max(p_b).max(p_a)
}

/// The candidates both tests share: pairs with events within the widest
/// scale whose neighbourhood isn't a crowd, in at least `min_coins` coins.
pub struct Prep {
    pub cands: Vec<(Id, Id)>,
    pub crowded: usize,
    pub scales: Vec<i64>,
    pub max_lag: i64,
}

/// Finds the candidates among the index's active wallets.
pub fn prepare(ix: &Index, max_lag: i64) -> Prep {
    let scales = scales_for(max_lag);
    let mut prep = Prep {
        cands: vec![],
        crowded: 0,
        scales: scales.clone(),
        max_lag,
    };
    if scales.is_empty() || ix.active.len() < 2 {
        return prep;
    }
    let min = ix.min_coins;
    let n = ix.t.coins.len() as u32;
    let mut counts: HashMap<(Id, Id), u16> = HashMap::new();
    for c in 0..n {
        let e = events(ix.coin(c));
        let mut seen: HashSet<(Id, Id)> = HashSet::new();
        for list in [&e.entries, &e.exits] {
            for i in 0..list.len() {
                let (s, w) = list[i];
                if !ix.active.contains(&w) {
                    continue;
                }
                let win = scales
                    .iter()
                    .rev()
                    .copied()
                    .find(|l| count_in(list, s - l, s + l) <= CROWD_ENUM + 1);
                let Some(win) = win else {
                    prep.crowded += 1;
                    continue;
                };
                for (s2, w2) in list[i + 1..].iter() {
                    if s2 - s > win {
                        break;
                    }
                    if *w2 != w && ix.active.contains(w2) {
                        seen.insert((w.min(*w2), w.max(*w2)));
                    }
                }
            }
        }
        for k in seen {
            let x = counts.entry(k).or_default();
            *x = x.saturating_add(1);
        }
    }
    prep.cands = counts
        .into_iter()
        .filter(|(_, k)| *k as usize >= min)
        .map(|(k, _)| k)
        .collect();
    prep.cands.sort_unstable();
    prep
}

/// The copy-trading tests, their own family (Benjamini–Hochberg as the
/// others, at least five coins): the significant ones. Run first, so the
/// copy-traders they show are left out before any other method (review
/// F2).
pub fn copies(ix: &Index, p: &Params, prep: &Prep) -> Vec<Copy> {
    if prep.scales.is_empty() || ix.active.len() < 2 {
        return vec![];
    }
    let ctx = Ctx::new(ix, prep.max_lag);
    let mut out: Vec<Copy> = prep
        .cands
        .iter()
        .filter_map(|(a, b)| ctx.copy(*a, *b))
        .collect();
    let m = stats::bound(ix, p.min_coins);
    let mut cs: Vec<Test> = out.iter().map(|x| x.t.clone()).collect();
    stats::fdr(&mut cs, &m, p.q, 5);
    for (x, t) in out.iter_mut().zip(cs) {
        x.t = t;
        x.t.facts = json!({"method": "excitation", "copy_pattern": true, "lag_slots": x.lag,
                           "lag_iqr_slots": x.iqr, "within_lag": x.t.support,
                           "leader_first": x.t.support});
    }
    out.retain(|x| x.t.significant);
    out
}

/// Runs the excitation test on the candidates both of whose wallets the
/// index keeps (`ix` built after the copy-traders were tagged), with the
/// copy-trading patterns found before (`copies`): a pair that follows is
/// marked so, never co-movement.
pub fn run(ix: &Index, p: &Params, prep: Prep, copies: Vec<Copy>) -> Out {
    let scales = prep.scales.clone();
    let mut out = Out {
        scales: scales.clone(),
        crowded: prep.crowded,
        copies,
        ..Out::default()
    };
    if scales.is_empty() || ix.active.len() < 2 {
        out.m = vec![0.0; 4];
        out.cut = vec![0.0; 4];
        return out;
    }
    let min = p.min_coins;
    let cands: Vec<(Id, Id)> = prep
        .cands
        .into_iter()
        .filter(|(a, b)| ix.active.contains(a) && ix.active.contains(b))
        .collect();
    out.candidates = cands.len();
    let ctx = Ctx::new(ix, prep.max_lag);
    for (a, b) in cands {
        if let Some((t, scale)) = ctx.test(a, b) {
            out.tests.push(Pair {
                t,
                scale,
                follower: None,
            });
        }
    }
    let mult = scales.len() as f64;
    out.m = stats::bound(ix, min);
    let mut ts: Vec<Test> = out.tests.iter().map(|x| x.t.clone()).collect();
    out.cut = stats::fdr(&mut ts, &out.m, p.q, min);
    for (x, t) in out.tests.iter_mut().zip(ts) {
        x.t = t;
        if !x.t.significant {
            continue;
        }
        x.t.robust = stats::survives(&x.t, out.cut[x.t.stratum], min, mult);
        let (facts, _) = lead(ix, &x.t, x.scale);
        x.t.facts = facts;
    }
    let follower: HashMap<(Id, Id), Id> = out
        .copies
        .iter()
        .map(|c| ((c.t.a, c.t.b), c.follower))
        .collect();
    for x in out.tests.iter_mut() {
        x.follower = follower.get(&(x.t.a, x.t.b)).copied();
    }
    out
}

/// Both tests in one (tests and tools): the copy-trading patterns, then
/// the excitation test on the same index.
pub fn run_all(ix: &Index, p: &Params, max_lag: i64) -> Out {
    let prep = prepare(ix, max_lag);
    let cs = copies(ix, p, &prep);
    run(ix, p, prep, cs)
}

/// The lead–lag facts at the pair's scale, and the follower when the lead
/// is a copy-trading pattern.
fn lead(ix: &Index, t: &Test, scale: i64) -> (Value, Option<Id>) {
    let (mut same, mut af, mut bf, mut atomic, mut exits) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut lags: Vec<i64> = vec![];
    for c in t.hits() {
        let (Some(x), Some(y)) = (ix.play(t.a, c), ix.play(t.b, c)) else {
            continue;
        };
        let d = y.entry - x.entry;
        if d.abs() <= scale {
            match d.cmp(&0) {
                std::cmp::Ordering::Equal => same += 1,
                std::cmp::Ordering::Greater => af += 1,
                std::cmp::Ordering::Less => bf += 1,
            }
            lags.push(d.abs());
            if d.abs() <= 2 {
                atomic += 1;
            }
        }
        if x.exits() && y.exits() && (x.exit - y.exit).abs() <= scale {
            exits += 1;
        }
    }
    lags.sort_unstable();
    let q = |f: f64| -> i64 {
        if lags.is_empty() {
            return 0;
        }
        lags[((lags.len() - 1) as f64 * f).round() as usize]
    };
    let (median, iqr) = (q(0.5), q(0.75) - q(0.25));
    let n = af + bf;
    let sp = sign_p(af.max(bf), n);
    let steady = n >= 5
        && af.max(bf) as f64 >= LEAD_SHARE * n as f64
        && sp < LEAD_P
        && iqr <= TIGHT_IQR
        && median >= 2
        && (same as f64) < 0.5 * (same + n) as f64;
    let follower = steady.then_some(if af > bf { t.b } else { t.a });
    let facts = json!({
        "method": "excitation",
        "scale_slots": scale,
        "scale_s": (scale as f64 / SLOTS_PER_S).round(),
        "entries_within": same + n,
        "exits_within": exits,
        "same_slot": same,
        "a_first": af,
        "b_first": bf,
        "sign_p": sp,
        "lag_median_slots": median,
        "lag_iqr_slots": iqr,
        "atomic_coins": atomic,
        "copy_pattern": steady,
    });
    (facts, follower)
}

impl Out {
    /// Links: `co_excite` (coordination, timing), or `follows` for a
    /// copy-trading pattern; none for copy-traders.
    pub fn links(&self, ix: &Index, c: &Confounds) -> Vec<Link> {
        let mut out = vec![];
        for x in &self.copies {
            let mut l = stats::link(ix, &x.t, "follows", Strength::Weak, x.lag, false);
            l.from = x.leader;
            l.to = x.follower;
            if let Some(s) = l.stat.as_mut() {
                (s.from_first, s.to_first) = (x.t.support, 0);
            }
            out.push(l);
        }
        for x in self.tests.iter().filter(|x| x.t.significant) {
            if x.follower.is_some() {
                continue;
            }
            if c.has(x.t.a, Class::CopyTrader) || c.has(x.t.b, Class::CopyTrader) {
                continue;
            }
            let s = stats::strength(&x.t, MODERATE_SUPPORT);
            let mut l = stats::link(ix, &x.t, "co_excite", s, x.scale, false);
            if let Some(st) = l.stat.as_mut() {
                st.same_slot = x.t.facts["same_slot"].as_u64().unwrap_or(0) as usize;
                st.from_first = x.t.facts["a_first"].as_u64().unwrap_or(0) as usize;
                st.to_first = x.t.facts["b_first"].as_u64().unwrap_or(0) as usize;
            }
            out.push(l);
        }
        out
    }

    pub fn report(&self) -> Value {
        let ts: Vec<Test> = self.tests.iter().map(|x| x.t.clone()).collect();
        stats::summary(
            &ts,
            &self.m,
            &self.cut,
            json!({"scales_slots": self.scales, "candidates": self.candidates,
                   "crowded_events": self.crowded,
                   "copy_patterns": self.copies.len()}),
        )
    }

    /// The pair's test, if tested.
    pub fn get(&self, a: Id, b: Id) -> Option<&Pair> {
        let k = (a.min(b), a.max(b));
        self.tests
            .binary_search_by_key(&k, |x| (x.t.a, x.t.b))
            .ok()
            .map(|i| &self.tests[i])
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::confound::Confounds;
    use super::super::super::tape::{Coin, Tape};
    use super::super::{Cover, Data, Index, Trade};
    use super::*;

    /// Coins an hour apart, each read for `cover` slots, and first buys
    /// `(coin, wallet, slot after graduation)`.
    fn world(coins: usize, cover: i64, buys: &[(usize, &str, i64)]) -> (Tape, Data) {
        let mut t = Tape::default();
        for i in 0..coins {
            t.coins.push(Coin {
                mint: format!("M{i}"),
                symbol: None,
                graduated_at: 1_800_000_000 + i as i64 * 3_600,
                anchor: 400_000_000 + i as i64 * 100_000,
                pool_done: true,
                curve_done: false,
                creator: None,
            });
        }
        let trades: Vec<Trade> = buys
            .iter()
            .enumerate()
            .map(|(k, (c, w, off))| {
                let coin = &t.coins[*c];
                let (anchor, at) = (coin.anchor, coin.graduated_at);
                Trade {
                    slot: anchor + off,
                    at: at + (*off as f64 / SLOTS_PER_S) as i64,
                    coin: *c as u32,
                    wallet: t.names.id(w),
                    buy: true,
                    sol: 0.1,
                    token: 1_000.0,
                    chosen: 100_000_000 + k as i64,
                    chosen_sol: true,
                    px: 0.0,
                }
            })
            .collect();
        let mut d = Data::new(&t, trades, 300);
        d.cover = t
            .coins
            .iter()
            .map(|c| Cover {
                from_slot: c.anchor,
                to_slot: c.anchor + cover,
                extended: cover > 2_250,
            })
            .collect();
        (t, d)
    }

    /// Two wallets of one operator taking turns going first (7 and 7, 3–8
    /// slots apart) are no copy: ties and near-ties are not a lead. A
    /// pair entering mostly in the same slot isn't either. A wallet
    /// steadily 4–6 slots behind another still is (review F13).
    #[test]
    fn the_copy_test_needs_a_steady_one_way_lead() {
        let mut buys = vec![];
        for i in 0..14usize {
            let off = 300 + 37 * i as i64;
            let gap = 3 + (i as i64 % 6);
            if i % 2 == 0 {
                buys.extend([(i, "A", off), (i, "B", off + gap)]);
            } else {
                buys.extend([(i, "B", off), (i, "A", off + gap)]);
            }
        }
        let (t, d) = world(14, 2_250, &buys);
        let c = Confounds::default();
        let ix = Index::new(&t, &d, &c, 5);
        let ctx = Ctx::new(&ix, d.max_lag);
        let (a, b) = (t.names.get("A").unwrap(), t.names.get("B").unwrap());
        assert!(ctx.copy(a, b).is_none(), "{:?}", ctx.copy(a, b));
        // Mostly the same slot: 12 together, 6 two slots apart.
        let mut buys = vec![];
        for i in 0..18usize {
            let off = 300 + 37 * i as i64;
            buys.extend([(i, "A", off), (i, "B", off + if i < 12 { 0 } else { 2 })]);
        }
        let (t, d) = world(18, 2_250, &buys);
        let ix = Index::new(&t, &d, &c, 5);
        let ctx = Ctx::new(&ix, d.max_lag);
        let (a, b) = (t.names.get("A").unwrap(), t.names.get("B").unwrap());
        assert!(ctx.copy(a, b).is_none(), "{:?}", ctx.copy(a, b));
        // A real follower: B 4–6 slots after A on every coin.
        let mut buys = vec![];
        for i in 0..14usize {
            let off = 300 + 37 * i as i64;
            buys.extend([(i, "A", off), (i, "B", off + 4 + (i as i64 % 3))]);
        }
        let (t, d) = world(14, 2_250, &buys);
        let ix = Index::new(&t, &d, &c, 5);
        let ctx = Ctx::new(&ix, d.max_lag);
        let (a, b) = (t.names.get("A").unwrap(), t.names.get("B").unwrap());
        let cp = ctx.copy(a, b).expect("a steady follower");
        assert_eq!((cp.leader, cp.follower, cp.lag), (a, b, 5));
        assert_eq!(cp.t.support, 14);
    }

    /// The best scale is the best among those with enough coins: a pair
    /// with four very tight coins and a fifth within two minutes is tested
    /// at a scale where it has five, never at one it can't pass with
    /// (review F15).
    #[test]
    fn the_best_scale_has_enough_coins() {
        let mut buys = vec![];
        // Twelve shared coins: four within 2 slots, one 250 slots apart,
        // the rest far apart.
        for i in 0..12usize {
            let off = 500 + 1_400 * i as i64;
            let gap = match i {
                0..=3 => 2,
                4 => 250,
                _ => 2_000,
            };
            buys.extend([(i, "A", off), (i, "B", off + gap)]);
        }
        // Each wallet's other coins, spread over the coverage (its own
        // timing profile).
        for k in 0..150usize {
            buys.push((12 + k, "A", 100 + 113 * k as i64));
            buys.push((162 + k, "B", 150 + 113 * k as i64));
        }
        let (t, d) = world(312, 18_000, &buys);
        let c = Confounds::default();
        let ix = Index::new(&t, &d, &c, 5);
        let ctx = Ctx::new(&ix, d.max_lag);
        let (a, b) = (t.names.get("A").unwrap(), t.names.get("B").unwrap());
        let (tst, scale) = ctx.test(a, b).unwrap();
        assert!(
            tst.support >= 5,
            "support {} at {scale} slots, p {:e}",
            tst.support,
            tst.p
        );
        assert_eq!(scale, 300);
    }
}
