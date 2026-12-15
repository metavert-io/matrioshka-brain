use super::{Rng, same};
use crate::gbdt::LEAF;
use crate::{Gbdt, Linear, Link, MissingPolicy, Model, compile};

const NAN: f64 = f64::NAN;

fn linear(missing: MissingPolicy) -> Linear {
    Linear {
        inputs: vec![0, 2],
        weights: vec![2.0, -1.0],
        bias: 0.5,
        missing,
        link: Link::Identity,
    }
}

#[test]
fn linear_scores() {
    let m = linear(MissingPolicy::Zero);
    assert_eq!(m.score(&[1.0, 9.0, 3.0]), -0.5);
    assert_eq!(m.score(&[NAN, 9.0, 3.0]), -2.5);
    assert_eq!(m.score(&[1.0, 9.0, NAN]), 2.5);
    // An input past the end is missing.
    assert_eq!(m.score(&[1.0]), 2.5);
    let p = linear(MissingPolicy::Propagate);
    assert_eq!(p.score(&[1.0, 9.0, 3.0]), -0.5);
    assert!(p.score(&[NAN, 9.0, 3.0]).is_nan());
    assert!(p.score(&[1.0, 9.0, NAN]).is_nan());
    // NaN in an input the model does not read changes nothing.
    assert_eq!(p.score(&[1.0, NAN, 3.0]), -0.5);
    assert!(p.score(&[1.0]).is_nan());
}

#[test]
fn sigmoid_link() {
    let mut m = linear(MissingPolicy::Zero);
    m.link = Link::Sigmoid;
    // z = -0.5
    let want = 1.0 / (1.0 + 0.5f64.exp());
    assert_eq!(m.score(&[1.0, 0.0, 3.0]), want);
    m.weights = vec![0.0, 0.0];
    m.bias = 0.0;
    assert_eq!(m.score(&[1.0, 0.0, 3.0]), 0.5);
    assert_eq!(Link::Sigmoid.apply(1000.0), 1.0);
    assert_eq!(Link::Sigmoid.apply(-1000.0), 0.0);
}

#[test]
fn linear_validation() {
    assert!(linear(MissingPolicy::Zero).validate(3).is_ok());
    assert!(
        linear(MissingPolicy::Zero)
            .validate(2)
            .unwrap_err()
            .contains("beyond")
    );
    let mut m = linear(MissingPolicy::Zero);
    m.weights.pop();
    assert!(m.validate(3).unwrap_err().contains("1 weights"));
    let mut m = linear(MissingPolicy::Zero);
    m.weights[0] = NAN;
    assert!(m.validate(3).is_err());
    let mut m = linear(MissingPolicy::Zero);
    m.bias = f64::INFINITY;
    assert!(m.validate(3).is_err());
}

/// Tree 1: node 0 tests x0 <= 1 (NaN left) → leaf 1.0 | node 1;
/// node 1 tests x1 <= 0 (NaN right) → leaf 2.0 | leaf 3.0.
/// Tree 2: a single leaf 0.25. Base 0.5.
pub(crate) fn small_forest() -> Gbdt {
    Gbdt {
        feature: vec![0, 1],
        threshold: vec![1.0, 0.0],
        left: vec![LEAF, LEAF | 1],
        right: vec![1, LEAF | 2],
        default_left: vec![true, false],
        leaf_value: vec![1.0, 2.0, 3.0, 0.25],
        roots: vec![0, LEAF | 3],
        base_score: 0.5,
        link: Link::Identity,
    }
}

#[test]
fn gbdt_scores() {
    let f = small_forest();
    assert!(f.validate(2).is_ok());
    assert_eq!(f.score(&[0.5, 9.0]), 1.75);
    // Equal to the threshold goes left.
    assert_eq!(f.score(&[1.0, 9.0]), 1.75);
    assert_eq!(f.score(&[2.0, -1.0]), 2.75);
    assert_eq!(f.score(&[2.0, 0.0]), 2.75);
    assert_eq!(f.score(&[2.0, 1.0]), 3.75);
    assert_eq!(f.score(&[f64::INFINITY, 1.0]), 3.75);
    assert_eq!(f.score(&[f64::NEG_INFINITY, 1.0]), 1.75);
}

#[test]
fn gbdt_nan_default_direction() {
    let f = small_forest();
    // Node 0 sends NaN left.
    assert_eq!(f.score(&[NAN, 9.0]), 1.75);
    // Node 1 sends NaN right.
    assert_eq!(f.score(&[2.0, NAN]), 3.75);
    // Missing past the end is NaN too.
    assert_eq!(f.score(&[2.0]), 3.75);
    let mut g = small_forest();
    g.default_left = vec![false, true];
    assert_eq!(g.score(&[NAN, NAN]), 2.75);
}

#[test]
fn gbdt_sigmoid() {
    let mut f = small_forest();
    f.link = Link::Sigmoid;
    assert_eq!(f.score(&[0.5, 0.0]), 1.0 / (1.0 + (-1.75f64).exp()));
}

#[test]
fn gbdt_validation() {
    let ok = small_forest();
    assert!(
        ok.validate(1)
            .unwrap_err()
            .contains("beyond the input width 1")
    );
    let mut f = ok.clone();
    f.right[0] = 0; // a cycle
    assert!(
        f.validate(2)
            .unwrap_err()
            .contains("children must come after")
    );
    let mut f = ok.clone();
    f.left[1] = LEAF | 9;
    assert!(f.validate(2).unwrap_err().contains("leaf 9"));
    let mut f = ok.clone();
    f.roots.push(7);
    assert!(f.validate(2).unwrap_err().contains("node 7"));
    let mut f = ok.clone();
    f.threshold.pop();
    assert!(f.validate(2).unwrap_err().contains("threshold"));
    let mut f = ok.clone();
    f.threshold[0] = NAN;
    assert!(f.validate(2).unwrap_err().contains("NaN threshold"));
    let mut f = ok.clone();
    f.leaf_value[0] = f64::INFINITY;
    assert!(f.validate(2).is_err());
    let mut f = ok;
    f.roots.clear();
    f.base_score = 2.0;
    assert!(f.validate(2).is_ok());
    assert_eq!(f.score(&[]), 2.0);
}

/// A random full tree of `depth` levels appended to `g` (nodes in breadth
/// order, so children always follow parents).
pub(crate) fn add_tree(g: &mut Gbdt, r: &mut Rng, depth: u32, features: u32) {
    let base = g.feature.len() as u32;
    let internal = (1u32 << depth) - 1;
    let leaf_base = g.leaf_value.len() as u32;
    for i in 0..internal {
        g.feature.push(r.below(features as u64) as u32);
        g.threshold.push(r.range(-1.0, 1.0));
        g.default_left.push(r.below(2) == 0);
        let child = |c: u32| {
            if c < internal {
                base + c
            } else {
                LEAF | (leaf_base + c - internal)
            }
        };
        g.left.push(child(2 * i + 1));
        g.right.push(child(2 * i + 2));
    }
    for _ in 0..=internal {
        g.leaf_value.push(r.range(-0.1, 0.1));
    }
    g.roots.push(if internal == 0 {
        LEAF | leaf_base
    } else {
        base
    });
}

pub(crate) fn random_forest(r: &mut Rng, trees: usize, depth: u32, features: u32) -> Gbdt {
    let mut g = Gbdt {
        feature: vec![],
        threshold: vec![],
        left: vec![],
        right: vec![],
        default_left: vec![],
        leaf_value: vec![],
        roots: vec![],
        base_score: 0.1,
        link: Link::Identity,
    };
    for _ in 0..trees {
        add_tree(&mut g, r, depth, features);
    }
    g
}

fn walk(g: &Gbdt, r: u32, x: &[f64]) -> f64 {
    if r & LEAF != 0 {
        return g.leaf_value[(r & !LEAF) as usize];
    }
    let n = r as usize;
    let v = x[g.feature[n] as usize];
    let left = if v.is_nan() {
        g.default_left[n]
    } else {
        v <= g.threshold[n]
    };
    walk(g, if left { g.left[n] } else { g.right[n] }, x)
}

#[test]
fn random_forests_match_recursive_walk() {
    let mut r = Rng::new(11);
    for depth in 0..7 {
        let g = random_forest(&mut r, 20, depth, 8);
        g.validate(8).unwrap();
        for _ in 0..200 {
            let x: Vec<f64> = (0..8)
                .map(|_| {
                    if r.below(5) == 0 {
                        NAN
                    } else {
                        r.range(-1.2, 1.2)
                    }
                })
                .collect();
            let want = g
                .roots
                .iter()
                .fold(g.base_score, |s, &root| s + walk(&g, root, &x));
            assert!(same(g.score(&x), want));
        }
    }
}

#[test]
fn random_linear_matches_naive() {
    let mut r = Rng::new(3);
    for _ in 0..200 {
        let n = r.below(40) as usize;
        let m = Linear {
            inputs: (0..n).map(|_| r.below(50) as usize).collect(),
            weights: (0..n).map(|_| r.range(-2.0, 2.0)).collect(),
            bias: r.range(-1.0, 1.0),
            missing: if r.below(2) == 0 {
                MissingPolicy::Zero
            } else {
                MissingPolicy::Propagate
            },
            link: Link::Identity,
        };
        let x: Vec<f64> = (0..50)
            .map(|_| {
                if r.below(10) == 0 {
                    NAN
                } else {
                    r.range(-5.0, 5.0)
                }
            })
            .collect();
        let mut want = m.bias;
        let mut any_nan = false;
        for (&i, &w) in m.inputs.iter().zip(&m.weights) {
            if x[i].is_nan() {
                any_nan = true;
            } else {
                want += w * x[i];
            }
        }
        if any_nan && m.missing == MissingPolicy::Propagate {
            want = NAN;
        }
        assert!(same(m.score(&x), want));
    }
}

#[test]
fn model_enum_dispatches() {
    let x = [1.0, 9.0, 3.0];
    assert_eq!(Model::Linear(linear(MissingPolicy::Zero)).score(&x), -0.5);
    assert_eq!(Model::Gbdt(small_forest()).score(&x), 1.75);
    let rule = compile("x0 < x2", &|n: &str| {
        n.strip_prefix('x').and_then(|i| i.parse().ok())
    })
    .unwrap();
    let m = Model::Rules(rule);
    assert_eq!(m.score(&x), 1.0);
    assert!(m.validate(3).is_ok());
    assert!(m.validate(2).is_err());
}
