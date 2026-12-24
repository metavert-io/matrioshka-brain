//! Co-trading statistics over `done` windows (item 4, with the prior-art
//! scan's corrections, §10): do two wallets enter (or exit) the same coins
//! within Δ slots of each other more often than chance allows?
//!
//! **Events.** A wallet's entry into a coin is its first buy on the tape;
//! its exit, its first sell at or after that entry, inside the windows.
//! Wallets the confound filters leave out have no events.
//!
//! **Null: launch-relative interval jitter** [Ama12]. Each event's offset
//! from the coin's graduation slot falls in an interval that grows with the
//! distance from the launch: `[0,1) [1,2) [2,4) [4,8) [8,16) [16,32)`, then
//! every [`JITTER_MAX`] slots (mirrored before graduation). Under the null
//! each wallet's event is uniform inside its own interval, independently,
//! so each wallet keeps its "how early do I buy" profile (exactly, in the
//! first slots, where launch-driven buying piles up) while synchrony finer
//! than its interval is destroyed. For a pair and a coin both entered, the
//! chance `p_c` that two such draws fall within Δ is computed exactly; the
//! co-entry count over their shared coins is then a sum of independent
//! Bernoulli(`p_c`) under the null, and its tail (the p-value) is computed
//! exactly (a Poisson-binomial). The null conditions on which coins the pair
//! shares, so how busy a pair is enters only through its own coins.
//!
//! **Null, second half: each wallet's own timing profile.** Interval jitter
//! assumes a wallet's moment is uniform inside its interval; a bot with a
//! steady reaction time (always 4–5 slots, or 50 slots, after the launch)
//! breaks that, and two such bots coincide far more often than the jitter
//! says. So each coin's chance is the larger of the jitter's `p_c` and the
//! pair's profile chance: two offsets drawn independently from each
//! wallet's own launch-relative offsets (across all its coins) falling
//! within Δ (`profile_near`). Two wallets with the same steady latency are
//! then no evidence at all, while two wallets meeting at moments that vary
//! from coin to coin still are. Taking the larger chance per coin keeps the
//! test conservative against both nulls.
//!
//! **Crowds.** An interval in which more than [`CROWD_MAX`] wallets entered a
//! coin is dropped from the test (coincidence there is cheap and the pairs
//! too many). Interval occupancy is what the null conditions on, so the
//! test stays exact.
//!
//! **Multiple testing.** Benjamini–Hochberg at level `q` within activity
//! strata (the less active wallet's coins: [`STRATA`]), with each stratum's
//! number of hypotheses bounded from above by the pairs that could share
//! `min_coins` coins (Σ over coins of C(k, 2) / min_coins, k the coin's
//! entries by wallets in the stratum or above): conservative. Only pairs
//! with at least `min_coins` synchronized coins (support) can be reported.
//!
//! **Lead–lag.** Over the pair's shared coins with both events within
//! [`LAG_WINDOW`] slots: same-slot, a-first and b-first counts and a sign
//! test. A steady lead ([`LEAD_SHARE`] one way, sign test p < [`LEAD_P`],
//! a typical lag of at least [`FOLLOW_LAG`] slots, fewer than half in the
//! same slot) is a copy-trading pattern ("follows"), not the same-slot or
//! back-to-back firing of one operator.

use std::collections::{BTreeMap, HashMap};

use super::confound::Confounds;
use super::run::Params;
use super::tape::{Id, Tape};

/// The widest jitter interval (slots, about 13 seconds).
pub const JITTER_MAX: i64 = 32;
/// More wallets than this entering a coin in one interval: a crowd.
pub const CROWD_MAX: usize = 30;
/// Slots either way the lead–lag test looks at.
pub const LAG_WINDOW: i64 = 25;
pub const LEAD_SHARE: f64 = 0.8;
pub const LEAD_P: f64 = 0.01;
/// The least typical lag (slots) of a copy-trading pattern.
pub const FOLLOW_LAG: i64 = 2;
/// Activity strata: lower bounds of the less active wallet's coins.
pub const STRATA: [usize; 4] = [0, 10, 30, 100];

/// Entries or exits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Entry,
    Exit,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Entry => "co_entry",
            Kind::Exit => "co_exit",
        }
    }
}

/// One event: its slot (the transaction and the answer behind it are read
/// back for the links found, by coin, wallet, slot and side).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub slot: i64,
}

/// Every wallet's events by coin.
#[derive(Clone, Debug, Default)]
pub struct Events {
    pub entries: HashMap<Id, BTreeMap<u32, Event>>,
    pub exits: HashMap<Id, BTreeMap<u32, Event>>,
}

impl Events {
    pub fn of(&self, k: Kind) -> &HashMap<Id, BTreeMap<u32, Event>> {
        match k {
            Kind::Entry => &self.entries,
            Kind::Exit => &self.exits,
        }
    }

    /// The coins a wallet entered (its activity).
    pub fn activity(&self, w: Id) -> usize {
        self.entries.get(&w).map_or(0, BTreeMap::len)
    }
}

/// The events of every wallet the filters keep.
pub fn events(t: &Tape, c: &Confounds) -> Events {
    let mut order: Vec<usize> = (0..t.swaps.len()).collect();
    order.sort_by_key(|i| {
        let s = &t.swaps[*i];
        (s.slot, s.tx, s.ix)
    });
    let mut e = Events::default();
    for i in order {
        let s = &t.swaps[i];
        if c.excluded(s.wallet) {
            continue;
        }
        let ev = Event { slot: s.slot };
        if s.buy {
            e.entries
                .entry(s.wallet)
                .or_default()
                .entry(s.coin)
                .or_insert(ev);
        } else if let Some(entry) = e.entries.get(&s.wallet).and_then(|m| m.get(&s.coin))
            && s.slot >= entry.slot
        {
            e.exits
                .entry(s.wallet)
                .or_default()
                .entry(s.coin)
                .or_insert(ev);
        }
    }
    e
}

/// The jitter interval `[lo, hi)` an offset from the launch falls in.
pub fn interval(o: i64) -> (i64, i64) {
    fn pos(m: i64) -> (i64, i64) {
        match m {
            0 => (0, 1),
            1 => (1, 2),
            2..=3 => (2, 4),
            4..=7 => (4, 8),
            8..=15 => (8, 16),
            16..=31 => (16, 32),
            _ => {
                let k = (m - 32) / JITTER_MAX;
                (32 + k * JITTER_MAX, 32 + (k + 1) * JITTER_MAX)
            }
        }
    }
    if o >= 0 {
        pos(o)
    } else {
        let (lo, hi) = pos(-o - 1);
        (-hi, -lo)
    }
}

/// The chance that two independent uniform draws from `[a1, b1)` and
/// `[a2, b2)` (whole slots) fall within `d` of each other.
pub fn p_near((a1, b1): (i64, i64), (a2, b2): (i64, i64), d: i64) -> f64 {
    let (n1, n2) = (b1 - a1, b2 - a2);
    if n1 <= 0 || n2 <= 0 {
        return 0.0;
    }
    let mut n = 0i64;
    for u in a1..b1 {
        let lo = a2.max(u - d);
        let hi = (b2 - 1).min(u + d);
        if hi >= lo {
            n += hi - lo + 1;
        }
    }
    n as f64 / (n1 * n2) as f64
}

/// The chance that two offsets drawn independently from two wallets' own
/// (sorted) launch-relative offsets fall within `d` of each other.
pub fn profile_near(a: &[i64], b: &[i64], d: i64) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut n = 0usize;
    for x in a {
        let lo = b.partition_point(|y| *y < x - d);
        let hi = b.partition_point(|y| *y <= x + d);
        n += hi - lo;
    }
    n as f64 / (a.len() * b.len()) as f64
}

/// P(S ≥ s) for S a sum of independent Bernoulli(p_i), exactly (the mass
/// at s and above is absorbed, never subtracted).
pub fn tail(ps: &[f64], s: usize) -> f64 {
    if s == 0 {
        return 1.0;
    }
    if s > ps.len() {
        return 0.0;
    }
    let mut d = vec![0.0f64; s + 1];
    d[0] = 1.0;
    for &p in ps {
        let p = p.clamp(0.0, 1.0);
        // The absorbing top first, then downwards.
        d[s] += d[s - 1] * p;
        for k in (1..s).rev() {
            d[k] = d[k] * (1.0 - p) + d[k - 1] * p;
        }
        d[0] *= 1.0 - p;
    }
    d[s].clamp(0.0, 1.0)
}

/// One synchronized (or not) shared coin of a pair.
#[derive(Clone, Debug, PartialEq)]
pub struct Shared {
    pub coin: u32,
    pub a: Event,
    pub b: Event,
    pub p: f64,
    pub near: bool,
}

/// The lead–lag test of a pair.
#[derive(Clone, Debug, PartialEq)]
pub struct Lag {
    pub same_slot: usize,
    pub a_first: usize,
    pub b_first: usize,
    pub sign_p: f64,
    /// The pattern of one following the other: the follower.
    pub follower: Option<Id>,
}

/// A tested pair (`a < b` by interned id).
#[derive(Clone, Debug, PartialEq)]
pub struct Test {
    pub a: Id,
    pub b: Id,
    pub kind: Kind,
    pub shared: Vec<Shared>,
    /// Synchronized shared coins (the observed count).
    pub support: usize,
    /// What chance alone would give (Σ p_c).
    pub expected: f64,
    pub p: f64,
    /// Benjamini–Hochberg adjusted, within its stratum.
    pub q: f64,
    pub stratum: usize,
    pub lag: Lag,
    pub significant: bool,
}

/// The statistics of one kind.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub tests: Vec<Test>,
    /// Per stratum: the hypotheses' upper bound and the step-up's critical
    /// value at the rejections made (`q · R / m`; 0 when none).
    pub m: Vec<f64>,
    pub cutoff: Vec<f64>,
    /// Intervals dropped as crowds, and events in them.
    pub crowds: usize,
    pub crowded_events: usize,
}

fn stratum(activity: usize) -> usize {
    STRATA.iter().rposition(|lo| activity >= *lo).unwrap_or(0)
}

/// An event's interval in absolute slots for its coin.
fn abs_interval(t: &Tape, coin: u32, slot: i64) -> (i64, i64) {
    let a = t.coins[coin as usize].anchor;
    let (lo, hi) = interval(slot - a);
    (a + lo, a + hi)
}

/// The sign test's two-sided p-value for `k` of `n` one way, in log space
/// (no overflow or underflow for any `n`: binomial coefficients past about
/// 1,030 exceed f64).
pub fn sign_p(k: usize, n: usize) -> f64 {
    if n == 0 {
        return 1.0;
    }
    let k = k.max(n - k);
    // log P(X = j) for X ~ Binomial(n, 1/2), from j = k up, summed with
    // log-sum-exp.
    let ln2 = std::f64::consts::LN_2;
    let mut log_c = 0.0f64; // log C(n, 0)
    for j in 0..k {
        log_c += ((n - j) as f64).ln() - ((j + 1) as f64).ln();
    }
    let mut terms = vec![];
    for j in k..=n {
        terms.push(log_c - n as f64 * ln2);
        if j < n {
            log_c += ((n - j) as f64).ln() - ((j + 1) as f64).ln();
        }
    }
    let max = terms.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let sum: f64 = terms.iter().map(|x| (x - max).exp()).sum();
    let log_tail = max + sum.ln();
    (2.0 * log_tail.exp()).min(1.0)
}

fn lag_of(a: Id, b: Id, shared: &[Shared]) -> Lag {
    let (mut same, mut af, mut bf) = (0, 0, 0);
    let (mut a_lags, mut b_lags) = (vec![], vec![]);
    for s in shared {
        let d = s.b.slot - s.a.slot;
        if d.abs() > LAG_WINDOW {
            continue;
        }
        match d.cmp(&0) {
            std::cmp::Ordering::Equal => same += 1,
            std::cmp::Ordering::Greater => {
                af += 1;
                a_lags.push(d);
            }
            std::cmp::Ordering::Less => {
                bf += 1;
                b_lags.push(-d);
            }
        }
    }
    let n = af + bf;
    let p = sign_p(af.max(bf), n);
    let total = same + n;
    // The follower's typical lag: one slot apart is how one operator's two
    // transactions land back to back; copying takes longer.
    let mut lags = if af >= bf { a_lags } else { b_lags };
    lags.sort_unstable();
    let median = lags.get(lags.len() / 2).copied().unwrap_or(0);
    let steady = n >= 5
        && af.max(bf) as f64 >= LEAD_SHARE * n as f64
        && p < LEAD_P
        && median >= FOLLOW_LAG
        && (same as f64) < 0.5 * total as f64;
    Lag {
        same_slot: same,
        a_first: af,
        b_first: bf,
        sign_p: p,
        follower: steady.then_some(if af > bf { b } else { a }),
    }
}

/// Tests every pair with at least `min_coins` synchronized coins.
pub fn test(t: &Tape, e: &Events, kind: Kind, p: &Params) -> Stats {
    let ev = e.of(kind);
    let d = p.delta;
    // Per coin: (slot, wallet, event), crowds dropped.
    let mut per: HashMap<u32, Vec<(i64, Id)>> = HashMap::new();
    for (w, m) in ev {
        for (coin, x) in m {
            per.entry(*coin).or_default().push((x.slot, *w));
        }
    }
    let mut stats = Stats {
        m: vec![0.0; STRATA.len()],
        cutoff: vec![0.0; STRATA.len()],
        ..Stats::default()
    };
    let mut crowded: std::collections::HashSet<(Id, u32)> = std::collections::HashSet::new();
    let mut counts: HashMap<(Id, Id), usize> = HashMap::new();
    let act = |w: Id| e.activity(w);
    let mut coins: Vec<u32> = per.keys().copied().collect();
    coins.sort_unstable();
    for coin in coins {
        let list = per.get_mut(&coin).expect("listed");
        list.sort_unstable();
        let mut by_iv: HashMap<(i64, i64), usize> = HashMap::new();
        for (slot, _) in list.iter() {
            *by_iv.entry(abs_interval(t, coin, *slot)).or_default() += 1;
        }
        let crowds: Vec<(i64, i64)> = by_iv
            .iter()
            .filter(|(_, n)| **n > CROWD_MAX)
            .map(|(iv, _)| *iv)
            .collect();
        if !crowds.is_empty() {
            stats.crowds += crowds.len();
            let before = list.len();
            list.retain(|(slot, w)| {
                let keep = !crowds.contains(&abs_interval(t, coin, *slot));
                if !keep {
                    crowded.insert((*w, coin));
                }
                keep
            });
            stats.crowded_events += before - list.len();
        }
        // The hypotheses' bound, per stratum: pairs of this coin's events
        // by wallets at the stratum's activity or above.
        for (s, lo) in STRATA.iter().enumerate() {
            let k = list.iter().filter(|(_, w)| act(*w) >= *lo).count() as f64;
            stats.m[s] += k * (k - 1.0) / 2.0;
        }
        for i in 0..list.len() {
            for j in i + 1..list.len() {
                if list[j].0 - list[i].0 > d {
                    break;
                }
                let (x, y) = (list[i].1, list[j].1);
                if x == y {
                    continue;
                }
                let key = if x < y { (x, y) } else { (y, x) };
                *counts.entry(key).or_default() += 1;
            }
        }
    }
    let min = p.min_coins.max(1);
    for m in stats.m.iter_mut() {
        *m /= min as f64;
    }
    // Each wallet's launch-relative offsets (crowded events left out), sorted.
    let mut offsets: HashMap<Id, Vec<i64>> = HashMap::new();
    for (w, m) in ev {
        let mut v: Vec<i64> = m
            .iter()
            .filter(|(coin, _)| !crowded.contains(&(*w, **coin)))
            .map(|(coin, x)| x.slot - t.coins[*coin as usize].anchor)
            .collect();
        v.sort_unstable();
        offsets.insert(*w, v);
    }
    let mut cands: Vec<(Id, Id)> = counts
        .into_iter()
        .filter(|(_, n)| *n >= min)
        .map(|(k, _)| k)
        .collect();
    cands.sort_unstable();
    for (a, b) in cands {
        let (ma, mb) = (&ev[&a], &ev[&b]);
        let profile = profile_near(&offsets[&a], &offsets[&b], d);
        let mut shared = vec![];
        for (coin, xa) in ma {
            let Some(xb) = mb.get(coin) else { continue };
            if crowded.contains(&(a, *coin)) || crowded.contains(&(b, *coin)) {
                continue;
            }
            let pc = p_near(
                abs_interval(t, *coin, xa.slot),
                abs_interval(t, *coin, xb.slot),
                d,
            )
            .max(profile);
            shared.push(Shared {
                coin: *coin,
                a: *xa,
                b: *xb,
                p: pc,
                near: (xa.slot - xb.slot).abs() <= d,
            });
        }
        let support = shared.iter().filter(|s| s.near).count();
        let ps: Vec<f64> = shared.iter().map(|s| s.p).collect();
        let expected: f64 = ps.iter().sum();
        let pv = tail(&ps, support).max(f64::MIN_POSITIVE);
        let lag = lag_of(a, b, &shared);
        stats.tests.push(Test {
            a,
            b,
            kind,
            support,
            expected,
            p: pv,
            q: 1.0,
            stratum: stratum(act(a).min(act(b))),
            lag,
            significant: false,
            shared,
        });
    }
    // Benjamini–Hochberg within each stratum.
    for s in 0..STRATA.len() {
        let mut idx: Vec<usize> = (0..stats.tests.len())
            .filter(|i| stats.tests[*i].stratum == s)
            .collect();
        let m = stats.m[s].max(idx.len() as f64).max(1.0);
        stats.m[s] = m;
        idx.sort_by(|x, y| {
            stats.tests[*x]
                .p
                .total_cmp(&stats.tests[*y].p)
                .then(x.cmp(y))
        });
        let mut running = 1.0f64;
        for (r, i) in idx.iter().enumerate().rev() {
            let q = (stats.tests[*i].p * m / (r as f64 + 1.0)).min(1.0);
            running = running.min(q);
            stats.tests[*i].q = running;
        }
        let mut rejected = 0usize;
        for i in idx {
            let tst = &mut stats.tests[i];
            if tst.q <= p.q && tst.support >= min {
                tst.significant = true;
                rejected += 1;
            }
        }
        // The step-up's critical value at the rejections made.
        stats.cutoff[s] = if rejected > 0 {
            p.q * rejected as f64 / m
        } else {
            0.0
        };
    }
    stats
}

/// Whether a pair still passes without one of its shared coins (the
/// leave-one-out check): every coin's removal must keep its p-value at or
/// under its stratum's critical value with the support it needs.
pub fn survives_any_coin(tst: &Test, cutoff: f64, min: usize) -> bool {
    if !tst.significant {
        return false;
    }
    (0..tst.shared.len()).all(|k| {
        let ps: Vec<f64> = tst
            .shared
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != k)
            .map(|(_, s)| s.p)
            .collect();
        let support = tst.support - usize::from(tst.shared[k].near);
        support >= min && tail(&ps, support) <= cutoff
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::community::forensics::tape::Coin;

    #[test]
    fn intervals_grow_from_the_launch_both_ways() {
        assert_eq!(interval(0), (0, 1));
        assert_eq!(interval(1), (1, 2));
        assert_eq!(interval(3), (2, 4));
        assert_eq!(interval(31), (16, 32));
        assert_eq!(interval(32), (32, 64));
        assert_eq!(interval(70), (64, 96));
        assert_eq!(interval(-1), (-1, 0));
        assert_eq!(interval(-3), (-4, -2));
        // Every offset is inside its interval, and intervals tile.
        for o in -300..300 {
            let (lo, hi) = interval(o);
            assert!(lo <= o && o < hi, "{o}");
            assert!(hi - lo <= JITTER_MAX);
            for x in lo..hi {
                assert_eq!(interval(x), (lo, hi));
            }
        }
    }

    #[test]
    fn near_chances_and_tails_are_exact() {
        // One slot each: certain.
        assert_eq!(p_near((0, 1), (0, 1), 0), 1.0);
        // [0,4) against itself within 0: 4 of 16.
        assert!((p_near((0, 4), (0, 4), 0) - 0.25).abs() < 1e-12);
        // Within 1: 10 of 16.
        assert!((p_near((0, 4), (0, 4), 1) - 10.0 / 16.0).abs() < 1e-12);
        assert_eq!(p_near((0, 4), (10, 12), 2), 0.0);
        // Tails against the binomial.
        let ps = vec![0.5; 10];
        let b = |k: usize| -> f64 {
            let mut s = 0.0;
            for j in k..=10 {
                let c = (0..j).fold(1.0, |c, i| c * (10 - i) as f64 / (i + 1) as f64);
                s += c / 1024.0;
            }
            s
        };
        for k in 0..=11 {
            let want = if k > 10 { 0.0 } else { b(k) };
            assert!((tail(&ps, k) - want).abs() < 1e-12, "{k}");
        }
        // Tiny tails keep their precision (no subtraction from 1).
        let t = tail(&[1e-9; 5], 5);
        assert!(t > 0.0 && (t / 1e-45 - 1.0).abs() < 1e-6, "{t}");
        assert!((sign_p(10, 10) - 2.0 / 1024.0).abs() < 1e-12);
        assert_eq!(sign_p(0, 0), 1.0);
        assert!((sign_p(5, 10) - 1.0).abs() < 1e-12);
        assert!((sign_p(8, 10) - 2.0 * 56.0 / 1024.0).abs() < 1e-12);
    }

    fn tape_of(coins: usize) -> Tape {
        let mut t = Tape::default();
        for i in 0..coins {
            t.coin(Coin {
                mint: format!("M{i}"),
                symbol: None,
                graduated_at: 1000 + i as i64,
                anchor: 1_000_000 + 10_000 * i as i64,
                pool_done: true,
                curve_done: false,
                creator: None,
            });
        }
        t
    }

    #[test]
    fn same_slot_entries_late_in_the_window_are_found_and_launch_crowds_are_not() {
        let mut t = tape_of(12);
        for c in 0..12u32 {
            let a = t.coins[c as usize].anchor;
            // X and Y enter together late in each window (offsets vary).
            let o = 200 + 37 * c as i64;
            t.swap(c, "X", "X", &format!("x{c}"), 0, a + o, true, 1, "e");
            t.swap(c, "Y", "Y", &format!("y{c}"), 0, a + o, true, 1, "e");
            // L1 and L2 always buy in the launch slot: no evidence there.
            t.swap(c, "L1", "L1", &format!("l1{c}"), 0, a, true, 1, "e");
            t.swap(c, "L2", "L2", &format!("l2{c}"), 0, a, true, 1, "e");
        }
        let conf = Confounds::default();
        let e = events(&t, &conf);
        let s = test(&t, &e, Kind::Entry, &Params::default());
        let id = |w: &str| t.names.get(w).unwrap();
        let find = |a: &str, b: &str| {
            let (x, y) = (id(a).min(id(b)), id(a).max(id(b)));
            s.tests.iter().find(|t| t.a == x && t.b == y).cloned()
        };
        let xy = find("X", "Y").expect("tested");
        assert_eq!(xy.support, 12);
        assert!(xy.significant, "{xy:?}");
        assert!(xy.expected < 2.0);
        assert_eq!(xy.lag.same_slot, 12);
        assert_eq!(xy.lag.follower, None);
        let l = find("L1", "L2").expect("tested");
        assert_eq!(l.support, 12);
        assert!((l.p - 1.0).abs() < 1e-12, "launch slot: chance is certain");
        assert!(!l.significant);
        assert!(survives_any_coin(&xy, s.cutoff[xy.stratum], 5));
    }

    /// F7: the sign test holds its precision past n = 1,030 (where the
    /// binomial coefficients overflow f64).
    #[test]
    fn the_sign_test_works_for_prolific_wallets() {
        for n in [1_028usize, 1_030, 1_075, 2_000, 5_000] {
            // 80% one way: far beyond chance.
            let p = sign_p(n * 4 / 5, n);
            assert!(p.is_finite() && p < 1e-50, "n {n}: {p}");
            // Half one way: no evidence.
            let h = sign_p(n / 2, n);
            assert!(h > 0.9 && h <= 1.0, "n {n}: {h}");
            // Just over half: a moderate p, never NaN.
            let m = sign_p(n / 2 + (n as f64).sqrt() as usize, n);
            assert!(m > 0.01 && m < 0.2, "n {n}: {m}");
        }
    }

    #[test]
    fn two_bots_with_the_same_steady_latency_are_no_evidence() {
        assert!((profile_near(&[4, 5], &[4, 5], 2) - 1.0).abs() < 1e-12);
        assert!((profile_near(&[0, 100], &[0, 300], 2) - 0.25).abs() < 1e-12);
        assert_eq!(profile_near(&[], &[1], 2), 0.0);
        let mut t = tape_of(40);
        for c in 0..40u32 {
            let a = t.coins[c as usize].anchor;
            // B1 and B2 always buy 4 or 5 slots after the launch (each on
            // its own): they meet within Δ in every coin, by their latency.
            let o1 = 4 + i64::from(c % 2);
            let o2 = 4 + i64::from((c / 2) % 2);
            t.swap(c, "B1", "B1", &format!("b1{c}"), 0, a + o1, true, 1, "e");
            t.swap(c, "B2", "B2", &format!("b2{c}"), 0, a + o2, true, 1, "e");
            // L1 and L2: a steady 50 slots, give or take one.
            let o3 = 50 + i64::from(c % 3) - 1;
            let o4 = 50 + i64::from((c / 3) % 3) - 1;
            t.swap(c, "L1", "L1", &format!("l1{c}"), 0, a + o3, true, 1, "e");
            t.swap(c, "L2", "L2", &format!("l2{c}"), 0, a + o4, true, 1, "e");
        }
        let e = events(&t, &Confounds::default());
        let s = test(&t, &e, Kind::Entry, &Params::default());
        assert!(!s.tests.is_empty());
        assert!(
            s.tests.iter().all(|x| !x.significant),
            "{:?}",
            s.tests.iter().map(|x| x.p).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_steady_follower_is_a_lead_lag_pattern() {
        let mut t = tape_of(10);
        for c in 0..10u32 {
            let a = t.coins[c as usize].anchor;
            let o = 300 + 41 * c as i64;
            t.swap(c, "LEAD", "LEAD", &format!("a{c}"), 0, a + o, true, 1, "e");
            t.swap(
                c,
                "COPY",
                "COPY",
                &format!("b{c}"),
                0,
                a + o + 2,
                true,
                1,
                "e",
            );
        }
        let e = events(&t, &Confounds::default());
        let s = test(&t, &e, Kind::Entry, &Params::default());
        let tst = &s.tests[0];
        assert!(tst.significant);
        assert_eq!(tst.lag.follower, t.names.get("COPY"));
        assert_eq!(tst.lag.same_slot, 0);
    }

    #[test]
    fn exits_after_entries_are_tested_too() {
        let mut t = tape_of(8);
        for c in 0..8u32 {
            let a = t.coins[c as usize].anchor;
            t.swap(
                c,
                "X",
                "X",
                &format!("xb{c}"),
                0,
                a + 40 + c as i64,
                true,
                1,
                "e",
            );
            t.swap(
                c,
                "Y",
                "Y",
                &format!("yb{c}"),
                0,
                a + 90 + 3 * c as i64,
                true,
                1,
                "e",
            );
            let o = 600 + 53 * c as i64;
            t.swap(c, "X", "X", &format!("xs{c}"), 0, a + o, false, 1, "e");
            t.swap(c, "Y", "Y", &format!("ys{c}"), 0, a + o + 1, false, 1, "e");
        }
        let e = events(&t, &Confounds::default());
        let s = test(&t, &e, Kind::Exit, &Params::default());
        assert_eq!(s.tests.len(), 1);
        assert!(s.tests[0].significant);
        assert_eq!(s.tests[0].support, 8);
        let en = test(&t, &e, Kind::Entry, &Params::default());
        assert!(en.tests.is_empty(), "entries never within Δ");
    }

    #[test]
    fn crowded_intervals_are_dropped() {
        let mut t = tape_of(6);
        for c in 0..6u32 {
            let a = t.coins[c as usize].anchor;
            for k in 0..40 {
                t.swap(
                    c,
                    &format!("W{k}"),
                    &format!("W{k}"),
                    &format!("s{c}-{k}"),
                    0,
                    a + 100,
                    true,
                    1,
                    "e",
                );
            }
        }
        let e = events(&t, &Confounds::default());
        let s = test(&t, &e, Kind::Entry, &Params::default());
        assert!(s.tests.is_empty());
        assert_eq!(s.crowds, 6);
        assert_eq!(s.crowded_events, 240);
    }
}
