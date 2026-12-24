//! Statistics the pattern methods share: per-coin Bernoulli cells and their
//! exact Poisson-binomial tail (`cotrade::tail`), Benjamini–Hochberg within
//! activity strata against an upper bound on the hypotheses, leave-one-coin
//! -out robustness, a compound-Poisson tail for weighted counts (Panjer's
//! recursion), and the smoothed crowd fraction every crowd null uses.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::super::cotrade::{STRATA, tail};
use super::super::model::{Link, Stat, Strength};
use super::super::tape::{Id, Ref};
use super::Index;

/// One shared coin of a pair: the chance of a hit under the null, and
/// whether it was one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub coin: u32,
    pub p: f64,
    pub hit: bool,
}

/// One tested pair (`a < b`).
#[derive(Clone, Debug, PartialEq)]
pub struct Test {
    pub a: Id,
    pub b: Id,
    pub cells: Vec<Cell>,
    pub support: usize,
    pub expected: f64,
    pub p: f64,
    pub q: f64,
    pub stratum: usize,
    pub significant: bool,
    pub robust: bool,
    /// Method-specific facts (stored with the link).
    pub facts: Value,
}

impl Test {
    /// A test from its cells: the support, what chance gives, the exact
    /// tail; `mult` multiplies the p-value (a Bonferroni factor).
    pub fn new(a: Id, b: Id, cells: Vec<Cell>, mult: f64, stratum: usize) -> Test {
        let support = cells.iter().filter(|c| c.hit).count();
        let ps: Vec<f64> = cells.iter().map(|c| c.p).collect();
        let expected = ps.iter().sum();
        let p = (tail(&ps, support) * mult).clamp(f64::MIN_POSITIVE, 1.0);
        Test {
            a: a.min(b),
            b: a.max(b),
            cells,
            support,
            expected,
            p,
            q: 1.0,
            stratum,
            significant: false,
            robust: false,
            facts: Value::Null,
        }
    }

    pub fn hits(&self) -> impl Iterator<Item = u32> + '_ {
        self.cells.iter().filter(|c| c.hit).map(|c| c.coin)
    }
}

/// The stratum of a pair from the less active wallet's coins.
pub fn stratum(activity: usize) -> usize {
    STRATA.iter().rposition(|lo| activity >= *lo).unwrap_or(0)
}

/// Benjamini–Hochberg within each stratum, `m[s]` an upper bound on the
/// stratum's hypotheses (at least its tests): sets `q` and `significant`
/// (support ≥ `min`); the step-up's critical value per stratum.
pub fn fdr(tests: &mut [Test], m: &[f64], q: f64, min: usize) -> Vec<f64> {
    let mut cut = vec![0.0; STRATA.len()];
    for (s, cut_s) in cut.iter_mut().enumerate() {
        let mut idx: Vec<usize> = (0..tests.len())
            .filter(|i| tests[*i].stratum == s)
            .collect();
        let ms = m
            .get(s)
            .copied()
            .unwrap_or(0.0)
            .max(idx.len() as f64)
            .max(1.0);
        idx.sort_by(|x, y| tests[*x].p.total_cmp(&tests[*y].p).then(x.cmp(y)));
        let mut running = 1.0f64;
        for (r, i) in idx.iter().enumerate().rev() {
            let v = (tests[*i].p * ms / (r as f64 + 1.0)).min(1.0);
            running = running.min(v);
            tests[*i].q = running;
        }
        let mut rejected = 0usize;
        for i in idx {
            if tests[i].q <= q && tests[i].support >= min {
                tests[i].significant = true;
                rejected += 1;
            }
        }
        *cut_s = if rejected > 0 {
            q * rejected as f64 / ms
        } else {
            0.0
        };
    }
    cut
}

/// Whether a significant test still passes with any one of its coins left
/// out (its p-value at or under the stratum's critical value, `mult` as in
/// [`Test::new`], support still ≥ `min`).
pub fn survives(t: &Test, cutoff: f64, min: usize, mult: f64) -> bool {
    if !t.significant {
        return false;
    }
    (0..t.cells.len()).all(|k| {
        let ps: Vec<f64> = t
            .cells
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != k)
            .map(|(_, c)| c.p)
            .collect();
        let support = t.support - usize::from(t.cells[k].hit);
        support >= min && tail(&ps, support) * mult <= cutoff
    })
}

/// The hypotheses' upper bound per stratum for tests of pairs sharing at
/// least `min` coins: Σ over coins of C(k, 2) / `min`, k the coin's active
/// wallets at the stratum's activity or above (a pair sharing `min` coins
/// is counted at least `min` times).
pub fn bound(ix: &Index, min: usize) -> Vec<f64> {
    let mut m = vec![0.0; STRATA.len()];
    for c in 0..ix.t.coins.len() as u32 {
        let acts: Vec<usize> = ix
            .coin(c)
            .iter()
            .filter(|p| ix.active.contains(&p.wallet))
            .map(|p| ix.activity(p.wallet))
            .collect();
        for (s, lo) in STRATA.iter().enumerate() {
            let k = acts.iter().filter(|a| **a >= *lo).count() as f64;
            m[s] += k * (k - 1.0) / 2.0;
        }
    }
    let min = min.max(1) as f64;
    m.iter().map(|x| x / min).collect()
}

/// The smoothed share of `k` of `n` crowd members matching, pulled towards
/// a base rate `u` by `alpha` pseudo-members (thin coins say little).
pub fn crowd(k: usize, n: usize, u: f64, alpha: f64) -> f64 {
    ((k as f64 + alpha * u.clamp(0.0, 1.0)) / (n as f64 + alpha)).clamp(0.0, 1.0)
}

/// P(S ≥ s) for S = Σ_u u · N_u, N_u ~ Poisson(λ_u) independent (unit
/// weights `u` ≥ 1): Panjer's recursion, exact up to rounding; a normal
/// approximation past a total rate of 200 (never reached by the pairs
/// tested). A Poisson count's tail is at least its Bernoulli sum's with the
/// same mean (it is the larger in convex order), so this is conservative
/// for weighted Bernoulli counts.
pub fn compound_tail(lambda: &[(u32, f64)], s: u64) -> f64 {
    if s == 0 {
        return 1.0;
    }
    let total: f64 = lambda.iter().map(|(_, l)| l.max(0.0)).sum();
    if total <= 0.0 {
        return 0.0;
    }
    if total > 200.0 {
        let mean: f64 = lambda.iter().map(|(u, l)| f64::from(*u) * l).sum();
        let var: f64 = lambda.iter().map(|(u, l)| f64::from(*u).powi(2) * l).sum();
        let z = (s as f64 - 0.5 - mean) / var.sqrt().max(1e-12);
        return 0.5 * erfc(z / std::f64::consts::SQRT_2);
    }
    let n = s as usize;
    let mut pk = vec![0.0f64; n];
    pk[0] = (-total).exp();
    let mut cdf = pk[0];
    for k in 1..n {
        let mut acc = 0.0;
        for (u, l) in lambda {
            let u = *u as usize;
            if u <= k {
                acc += u as f64 * l * pk[k - u];
            }
        }
        pk[k] = acc / k as f64;
        cdf += pk[k];
    }
    (1.0 - cdf).clamp(1e-15, 1.0)
}

/// The complementary error function (Numerical Recipes' erfcc, relative
/// error under 1.2e-7).
pub fn erfc(x: f64) -> f64 {
    let z = x.abs();
    let t = 1.0 / (1.0 + 0.5 * z);
    let r = t
        * (-z * z - 1.265_512_23
            + t * (1.000_023_68
                + t * (0.374_091_96
                    + t * (0.096_784_18
                        + t * (-0.186_288_06
                            + t * (0.278_868_07
                                + t * (-1.135_203_98
                                    + t * (1.488_515_87
                                        + t * (-0.822_152_23 + t * 0.170_872_77)))))))))
            .exp();
    if x >= 0.0 { r } else { 2.0 - r }
}

/// A method's summary for the report.
pub fn summary(tests: &[Test], m: &[f64], cut: &[f64], extra: Value) -> Value {
    let mut v = json!({
        "tested": tests.len(),
        "significant": tests.iter().filter(|x| x.significant).count(),
        "robust": tests.iter().filter(|x| x.robust).count(),
        "hypotheses_bound": m.iter().map(|x| x.round()).collect::<Vec<_>>(),
        "cutoff_p": cut,
    });
    if let (Some(o), Value::Object(e)) = (v.as_object_mut(), extra) {
        o.extend(e);
    }
    v
}

/// A pattern link's strength: moderate at q ≤ 0.001 with `strong_support`
/// coins or more and robust to any one coin; weak otherwise. Behaviour
/// that isn't atomic never reads as strong on its own.
pub fn strength(t: &Test, moderate_support: usize) -> Strength {
    if t.q <= 0.001 && t.support >= moderate_support && t.robust {
        Strength::Moderate
    } else {
        Strength::Weak
    }
}

/// A link for a significant test: its hit coins, the swaps behind its
/// first eight (entries, or exits when `exits`), its statistic and facts.
pub fn link(
    ix: &Index,
    t: &Test,
    kind: &'static str,
    s: Strength,
    delta: i64,
    exits: bool,
) -> Link {
    let mut l = Link::new(t.a, t.b, kind, s);
    let hits: BTreeSet<u32> = t.hits().collect();
    l.coins.extend(hits.iter().copied());
    for c in hits.iter().take(8) {
        for w in [t.a, t.b] {
            if let Some(p) = ix.play(w, *c) {
                let (slot, buy) = if exits && p.exits() {
                    (p.exit, false)
                } else {
                    (p.entry, true)
                };
                l.refs.insert(Ref {
                    coin: *c,
                    wallet: w,
                    slot,
                    buy,
                });
            }
        }
    }
    l.stat = Some(Stat {
        shared: t.cells.len(),
        support: t.support,
        expected: t.expected,
        p: t.p,
        q: t.q,
        stratum: t.stratum,
        same_slot: 0,
        from_first: 0,
        to_first: 0,
        delta,
        robust: t.robust,
    });
    l.facts = Some(t.facts.clone());
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compound_tails_match_the_poisson_and_its_sums() {
        // One class of unit weight: the Poisson tail.
        let l = 2.5f64;
        let pois = |k: u64| -> f64 {
            let mut p = (-l).exp();
            let mut c = p;
            for i in 1..k {
                p *= l / i as f64;
                c += p;
            }
            1.0 - c
        };
        for s in 1..10 {
            assert!((compound_tail(&[(1, l)], s) - pois(s)).abs() < 1e-12, "{s}");
        }
        // Weight 2 only: P(2N ≥ 3) = P(N ≥ 2).
        assert!((compound_tail(&[(2, l)], 3) - pois(2)).abs() < 1e-12);
        assert_eq!(compound_tail(&[(1, 0.0)], 1), 0.0);
        assert_eq!(compound_tail(&[(1, 1.0)], 0), 1.0);
        // A large rate falls back to the normal and stays sensible.
        let big = compound_tail(&[(1, 400.0)], 400);
        assert!((0.4..0.6).contains(&big), "{big}");
        assert!((erfc(0.0) - 1.0).abs() < 1e-6 && erfc(3.0) < 3e-5);
    }

    #[test]
    fn fdr_controls_within_strata_and_cells_count() {
        let mk = |a: u32, p: f64, support: usize| Test {
            a,
            b: a + 100,
            cells: vec![],
            support,
            expected: 0.0,
            p,
            q: 1.0,
            stratum: 0,
            significant: false,
            robust: false,
            facts: Value::Null,
        };
        let mut ts = vec![mk(1, 1e-6, 6), mk(2, 0.01, 6), mk(3, 1e-6, 2)];
        let cut = fdr(&mut ts, &[100.0, 0.0, 0.0, 0.0], 0.05, 5);
        assert!(ts[0].significant && !ts[1].significant);
        // Support below the minimum: never significant.
        assert!(!ts[2].significant);
        assert!(cut[0] > 0.0);
        let t = Test::new(
            5,
            2,
            vec![
                Cell {
                    coin: 1,
                    p: 0.1,
                    hit: true,
                },
                Cell {
                    coin: 2,
                    p: 0.1,
                    hit: false,
                },
            ],
            1.0,
            0,
        );
        assert_eq!((t.a, t.b, t.support), (2, 5, 1));
        assert!((t.p - 0.19).abs() < 1e-12);
        assert!((crowd(0, 0, 0.3, 2.0) - 0.3).abs() < 1e-12);
    }
}
