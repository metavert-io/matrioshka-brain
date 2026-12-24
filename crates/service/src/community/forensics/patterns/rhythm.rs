//! Item 8, operator rhythm (a supporting signal on pairs other evidence
//! names): when a wallet trades, from its trade history (read for
//! candidates; the tape alone says when coins graduated, not when the
//! operator works). Three similarities between two wallets:
//!
//! - active hours: the Bhattacharyya coefficient of their UTC-hour
//!   profiles;
//! - gaps between trades: the same over log-spaced gap bins;
//! - shared pauses: the Jaccard index of the hours each spent inside a
//!   silence of [`PAUSE_H`] hours or more, over the hours both were read
//!   (the intersection of their covered intervals: a capped history has
//!   an unread hole between its oldest and newest parts, review F11).
//!
//! Their mean is compared with the population's base rate: the same mean
//! over pairs of every wallet with a history ([`MIN_TRADES`] trades or
//! more; all pairs, or a deterministic sample of [`NULL_PAIRS`]); the
//! p-value is the share of population pairs at least as similar. Benjamini–
//! Hochberg over the pairs asked about. Always weak: people in one time zone
//! share hours, and bots never sleep.

use std::collections::{BTreeSet, HashMap};

use serde_json::{Value, json};

use super::super::model::{Link, Stat, Strength};
use super::super::run::{Params, Rng};
use super::super::tape::Id;
use super::stats::{self, Test};
use super::{History, Index};

/// Trades a history needs to have a rhythm.
pub const MIN_TRADES: usize = 30;
/// Wallets with a rhythm the population needs.
pub const MIN_POPULATION: usize = 20;
/// Population pairs sampled for the base rate.
pub const NULL_PAIRS: usize = 20_000;
/// A pause: this many silent hours or more.
pub const PAUSE_H: i64 = 6;
/// Gap bins (seconds, upper bounds).
pub const GAPS_S: [i64; 6] = [10, 60, 600, 3_600, 21_600, 86_400];

/// A wallet's rhythm.
#[derive(Clone, Debug, PartialEq)]
pub struct Rhythm {
    pub hours: [f64; 24],
    pub gaps: [f64; 7],
    /// Hours (unix hour numbers) inside long pauses.
    pub paused: Vec<i64>,
    /// The hours read (unix hour numbers, `[from, to)` intervals, sorted
    /// and apart): an hour counts when its start is inside a span read.
    pub cover: Vec<(i64, i64)>,
}

impl Rhythm {
    /// Whether hour `hr` was read.
    pub fn covers(&self, hr: i64) -> bool {
        let i = self.cover.partition_point(|x| x.1 <= hr);
        self.cover.get(i).is_some_and(|x| x.0 <= hr)
    }
}

/// The hours whose start lies inside the spans read (unix seconds), as
/// sorted, merged `[from, to)` intervals of hour numbers.
pub fn hours_read(spans: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let ceil = |x: i64| -(-x).div_euclid(3_600);
    let mut v: Vec<(i64, i64)> = spans
        .iter()
        .map(|(a, b)| (ceil(*a), ceil(*b)))
        .filter(|(a, b)| a < b)
        .collect();
    v.sort_unstable();
    let mut out: Vec<(i64, i64)> = vec![];
    for (a, b) in v {
        match out.last_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

pub fn rhythm(h: &History) -> Option<Rhythm> {
    if h.times.len() < MIN_TRADES {
        return None;
    }
    let mut hours = [0.0; 24];
    for t in &h.times {
        hours[(t.rem_euclid(86_400) / 3_600) as usize] += 1.0;
    }
    let mut gaps = [0.0; 7];
    for w in h.times.windows(2) {
        let g = w[1] - w[0];
        let k = GAPS_S.iter().position(|b| g < *b).unwrap_or(6);
        gaps[k] += 1.0;
    }
    let norm = |v: &mut [f64]| {
        let s: f64 = v.iter().sum();
        if s > 0.0 {
            v.iter_mut().for_each(|x| *x /= s);
        }
    };
    norm(&mut hours);
    norm(&mut gaps);
    let (s, e) = (h.start()?, h.end()?);
    // Silent hours inside the spans read, in runs of PAUSE_H or more.
    let active: BTreeSet<i64> = h.times.iter().map(|t| t.div_euclid(3_600)).collect();
    let mut paused = vec![];
    let mut run: Vec<i64> = vec![];
    for hr in s.div_euclid(3_600)..e.div_euclid(3_600) {
        if !active.contains(&hr) && h.covers(hr * 3_600) {
            run.push(hr);
            continue;
        }
        if run.len() as i64 >= PAUSE_H {
            paused.append(&mut run);
        }
        run.clear();
    }
    if run.len() as i64 >= PAUSE_H {
        paused.append(&mut run);
    }
    Some(Rhythm {
        hours,
        gaps,
        paused,
        cover: hours_read(&h.spans),
    })
}

fn bc(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x * y).sqrt())
        .sum::<f64>()
        .min(1.0)
}

/// The three similarities and their mean.
pub fn similarity(a: &Rhythm, b: &Rhythm) -> [f64; 4] {
    let h = bc(&a.hours, &b.hours);
    let g = bc(&a.gaps, &b.gaps);
    // Each one's pauses where the other was read too: a pause inside the
    // other's unread hole says nothing either way.
    let inside = |v: &[i64], other: &Rhythm| -> BTreeSet<i64> {
        v.iter().copied().filter(|x| other.covers(*x)).collect()
    };
    let (pa, pb) = (inside(&a.paused, b), inside(&b.paused, a));
    let union = pa.union(&pb).count();
    let j = if union == 0 {
        0.0
    } else {
        pa.intersection(&pb).count() as f64 / union as f64
    };
    [h, g, j, (h + g + j) / 3.0]
}

/// The rhythm tests.
#[derive(Clone, Debug, Default)]
pub struct Out {
    pub tests: Vec<Test>,
    pub population: usize,
    pub null_pairs: usize,
    pub null_mean: f64,
    pub null_p99: f64,
}

/// Tests the pairs asked about.
pub fn run(ix: &Index, pairs: &BTreeSet<(Id, Id)>, p: &Params) -> Out {
    let mut rs: Vec<(Id, Rhythm)> =
        ix.d.histories
            .iter()
            .filter_map(|(w, h)| Some((*w, rhythm(h)?)))
            .collect();
    rs.sort_by_key(|x| x.0);
    let mut out = Out {
        population: rs.len(),
        ..Out::default()
    };
    if rs.len() < MIN_POPULATION {
        return out;
    }
    let n = rs.len();
    let mut null: Vec<f64> = vec![];
    if n * (n - 1) / 2 <= NULL_PAIRS {
        for i in 0..n {
            for j in i + 1..n {
                null.push(similarity(&rs[i].1, &rs[j].1)[3]);
            }
        }
    } else {
        let mut rng = Rng(0x7268_7974_686d);
        while null.len() < NULL_PAIRS {
            let i = rng.range(0, n as i64) as usize;
            let j = rng.range(0, n as i64) as usize;
            if i != j {
                null.push(similarity(&rs[i].1, &rs[j].1)[3]);
            }
        }
    }
    null.sort_by(f64::total_cmp);
    out.null_pairs = null.len();
    out.null_mean = null.iter().sum::<f64>() / null.len().max(1) as f64;
    out.null_p99 = null
        .get(((null.len() as f64 * 0.99) as usize).min(null.len().saturating_sub(1)))
        .copied()
        .unwrap_or(0.0);
    let by: HashMap<Id, &Rhythm> = rs.iter().map(|(w, r)| (*w, r)).collect();
    for (a, b) in pairs {
        let (Some(ra), Some(rb)) = (by.get(a), by.get(b)) else {
            continue;
        };
        let s = similarity(ra, rb);
        let above = null.len() - null.partition_point(|x| *x < s[3]);
        let pv = (1.0 + above as f64) / (1.0 + null.len() as f64);
        let r2 = |x: f64| (x * 1000.0).round() / 1000.0;
        out.tests.push(Test {
            a: *a,
            b: *b,
            cells: vec![],
            support: 1,
            expected: out.null_mean,
            p: pv,
            q: 1.0,
            stratum: 0,
            significant: false,
            robust: true,
            facts: json!({"method": "rhythm", "hours": r2(s[0]), "gaps": r2(s[1]),
                          "pauses": r2(s[2]), "similarity": r2(s[3]),
                          "population_share_as_similar": r2(pv)}),
        });
    }
    let m = vec![out.tests.len() as f64, 0.0, 0.0, 0.0];
    stats::fdr(&mut out.tests, &m, p.q, 1);
    out
}

/// Swaps a rhythm link cites from each history.
pub const CITED: usize = 5;

impl Out {
    /// The links, each citing both histories: a spread of their swaps (the
    /// first and last among them) and the answers they and their reads came
    /// from (review F12).
    pub fn links(&self, ix: &Index) -> Vec<Link> {
        self.tests
            .iter()
            .filter(|t| t.significant)
            .map(|t| {
                let mut l = Link::new(t.a, t.b, "same_rhythm", Strength::Weak);
                for w in [t.a, t.b] {
                    if let Some(h) = ix.d.histories.get(&w) {
                        h.cite(&mut l, CITED);
                    }
                }
                l.facts = Some(t.facts.clone());
                l.stat = Some(Stat {
                    shared: 0,
                    support: 1,
                    expected: t.expected,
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
        json!({"tested": self.tests.len(),
               "significant": self.tests.iter().filter(|t| t.significant).count(),
               "population": self.population, "population_needed": MIN_POPULATION,
               "null_pairs": self.null_pairs,
               "null_mean": (self.null_mean * 1000.0).round() / 1000.0,
               "null_p99": (self.null_p99 * 1000.0).round() / 1000.0})
    }

    pub fn get(&self, a: Id, b: Id) -> Option<&Test> {
        let k = (a.min(b), a.max(b));
        self.tests.iter().find(|x| (x.a, x.b) == k)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn rhythms_compare_hours_gaps_and_pauses() {
        // Trades every 20 minutes from 08:00 to 16:00 UTC, for 5 days.
        let day = |shift: i64| -> History {
            let mut times = vec![];
            for d in 0..5 {
                for k in 0..24 {
                    times.push(d * 86_400 + 8 * 3_600 + k * 1_200 + shift);
                }
            }
            History {
                spans: vec![(0, 5 * 86_400)],
                times,
                ..History::default()
            }
        };
        let a = rhythm(&day(0)).unwrap();
        let b = rhythm(&day(60)).unwrap();
        let c = rhythm(&day(12 * 3_600)).unwrap();
        let ab = similarity(&a, &b);
        let ac = similarity(&a, &c);
        assert!(ab[0] > 0.9 && ab[2] > 0.8, "{ab:?}");
        assert!(ac[0] < 0.2 && ac[3] < ab[3], "{ac:?}");
        // Too few trades: no rhythm.
        let mut h = day(0);
        h.times.truncate(10);
        assert!(rhythm(&h).is_none());
    }

    /// A capped history has an unread hole between its oldest and newest
    /// parts: the other wallet's pauses inside that hole are not compared
    /// (they can't be the first's, read or not). Two wallets with the same
    /// days agree fully on the hours both were read (review F11).
    #[test]
    fn pauses_are_compared_only_where_both_were_read() {
        // Trades every 20 minutes from 08:00 to 16:00 UTC on the days given.
        let trading = |days: &[i64], spans: Vec<(i64, i64)>| -> History {
            let mut times = vec![];
            for d in days {
                for k in 0..24 {
                    times.push(d * 86_400 + 8 * 3_600 + k * 1_200);
                }
            }
            History {
                spans,
                times,
                ..History::default()
            }
        };
        // A: read on days 0–1 and 4–5 (its days 2–3 unread).
        let a = trading(
            &[0, 1, 4, 5],
            vec![(0, 2 * 86_400), (4 * 86_400, 6 * 86_400)],
        );
        // B: read throughout, silent on days 2–3.
        let b = trading(&[0, 1, 4, 5], vec![(0, 6 * 86_400)]);
        let (ra, rb) = (rhythm(&a).unwrap(), rhythm(&b).unwrap());
        assert_eq!(ra.cover, vec![(0, 48), (96, 144)]);
        assert!(!ra.covers(60) && ra.covers(100) && rb.covers(60));
        // B paused through days 2–3; A wasn't read then.
        assert!(rb.paused.contains(&60) && !ra.paused.contains(&60));
        let s = similarity(&ra, &rb);
        assert!((s[2] - 1.0).abs() < 1e-12, "{s:?}");
        assert_eq!(similarity(&rb, &ra), s);
    }

    /// A history with read answers and sampled swaps, for links to cite.
    pub fn cited(tag: &str, n: i64) -> History {
        let times: Vec<i64> = (0..n).map(|k| 1_000 + k * 600).collect();
        let mut samples: Vec<super::super::Sample> = [0, 1, 3, n - 1]
            .iter()
            .map(|k| super::super::Sample {
                at: times[*k as usize],
                signature: format!("{tag}-sig-{k}"),
                evidence: format!("{tag}-swap-ev-{k}"),
            })
            .collect();
        samples.sort();
        History {
            spans: vec![(0, 1_000 + n * 600)],
            times,
            evidence: [format!("{tag}-read-ev")].into_iter().collect(),
            samples,
            ..History::default()
        }
    }

    /// A rhythm link cites both histories: some of their swaps (each
    /// one's first and last among them) and the answers behind them and
    /// their reads (review F12).
    #[test]
    fn rhythm_links_cite_both_histories() {
        use super::super::super::confound::Confounds;
        use super::super::super::tape::Tape;
        use super::super::{Data, Index};
        let t = Tape::default();
        let mut d = Data::default();
        d.histories.insert(1, cited("a", 40));
        d.histories.insert(2, cited("b", 40));
        let c = Confounds::default();
        let ix = Index::new(&t, &d, &c, 5);
        let mut tst = Test::new(1, 2, vec![], 1.0, 0);
        tst.significant = true;
        tst.facts = json!({"method": "rhythm"});
        let out = Out {
            tests: vec![tst],
            ..Out::default()
        };
        let ls = out.links(&ix);
        assert_eq!(ls.len(), 1);
        let l = &ls[0];
        for tag in ["a", "b"] {
            assert!(l.txs.contains(&format!("{tag}-sig-0")), "{:?}", l.txs);
            assert!(l.txs.contains(&format!("{tag}-sig-39")), "{:?}", l.txs);
            assert!(l.evs.contains(&format!("{tag}-read-ev")), "{:?}", l.evs);
            assert!(l.evs.contains(&format!("{tag}-swap-ev-0")), "{:?}", l.evs);
        }
    }
}
