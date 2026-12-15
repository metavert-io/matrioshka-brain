//! Gradient-boosted decision trees stored as flat arrays.
//!
//! Internal nodes of every tree live in one set of parallel arrays (`feature`,
//! `threshold`, `left`, `right`, `default_left`); leaf values live in
//! `leaf_value`. A child or root reference is a `u32`: with the [`LEAF`] bit
//! set, the low 31 bits index `leaf_value`; otherwise they index the node
//! arrays. A tree may be a single leaf.
//!
//! Decision rule (as LightGBM): go left when `x[feature] <= threshold`; a NaN
//! value goes left when `default_left` is set. Score is `link(base_score +
//! Σ leaf of each tree)`, summed in tree order.
//!
//! [`Gbdt::validate`] requires every internal child to have a larger index
//! than its parent, so walking a tree always terminates.

use serde::{Deserialize, Serialize};

use crate::Link;

/// Marks a child or root reference as a leaf index.
pub const LEAF: u32 = 1 << 31;

/// A forest of binary decision trees.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gbdt {
    /// Per internal node: the input offset it tests.
    pub feature: Vec<u32>,
    /// Per internal node: go left when the input is `<=` this.
    pub threshold: Vec<f64>,
    /// Per internal node: left child reference.
    pub left: Vec<u32>,
    /// Per internal node: right child reference.
    pub right: Vec<u32>,
    /// Per internal node: where NaN goes.
    pub default_left: Vec<bool>,
    /// Leaf values.
    pub leaf_value: Vec<f64>,
    /// Per tree: root reference.
    pub roots: Vec<u32>,
    pub base_score: f64,
    pub link: Link,
}

impl Gbdt {
    /// Scores `x`. An offset past the end of `x` reads as NaN.
    #[inline]
    pub fn score(&self, x: &[f64]) -> f64 {
        let mut sum = self.base_score;
        for &root in &self.roots {
            let mut r = root;
            while r & LEAF == 0 {
                let n = r as usize;
                let v = x.get(self.feature[n] as usize).copied().unwrap_or(f64::NAN);
                // Bitwise `|` and `&`, not `||` and `&&`: a short circuit
                // here is a data-dependent branch that mispredicts about half
                // the time and doubles the cost of a walk.
                let go_left = (v <= self.threshold[n]) | (v.is_nan() & self.default_left[n]);
                let (l, r_) = (self.left[n], self.right[n]);
                r = if go_left { l } else { r_ };
            }
            sum += self.leaf_value[(r & !LEAF) as usize];
        }
        self.link.apply(sum)
    }

    /// Number of internal nodes.
    pub fn nodes(&self) -> usize {
        self.feature.len()
    }

    /// Checks array lengths, references, thresholds and leaf values, and that
    /// every feature is below `width`.
    pub fn validate(&self, width: usize) -> Result<(), String> {
        let n = self.feature.len();
        for (name, len) in [
            ("threshold", self.threshold.len()),
            ("left", self.left.len()),
            ("right", self.right.len()),
            ("default_left", self.default_left.len()),
        ] {
            if len != n {
                return Err(format!("gbdt has {n} features but {len} {name} entries"));
            }
        }
        if n >= LEAF as usize || self.leaf_value.len() >= LEAF as usize {
            return Err("gbdt is too large".into());
        }
        let check_ref = |r: u32, parent: Option<usize>| -> Result<(), String> {
            if r & LEAF != 0 {
                let l = (r & !LEAF) as usize;
                if l >= self.leaf_value.len() {
                    return Err(format!(
                        "gbdt references leaf {l} of {}",
                        self.leaf_value.len()
                    ));
                }
            } else {
                let c = r as usize;
                if c >= n {
                    return Err(format!("gbdt references node {c} of {n}"));
                }
                if let Some(p) = parent
                    && c <= p
                {
                    return Err(format!(
                        "gbdt node {p} has child {c}; children must come after their parent"
                    ));
                }
            }
            Ok(())
        };
        for &r in &self.roots {
            check_ref(r, None)?;
        }
        for i in 0..n {
            check_ref(self.left[i], Some(i))?;
            check_ref(self.right[i], Some(i))?;
            if self.feature[i] as usize >= width {
                return Err(format!(
                    "gbdt node {i} tests input {}, beyond the input width {width}",
                    self.feature[i]
                ));
            }
            if self.threshold[i].is_nan() {
                return Err(format!("gbdt node {i} has a NaN threshold"));
            }
        }
        if let Some(v) = self.leaf_value.iter().find(|v| !v.is_finite()) {
            return Err(format!("gbdt has a non-finite leaf value {v}"));
        }
        if !self.base_score.is_finite() {
            return Err(format!(
                "gbdt has a non-finite base score {}",
                self.base_score
            ));
        }
        Ok(())
    }

    /// The same forest reading input `i` at `map[i]`.
    pub(crate) fn remap(&self, map: &[u32]) -> Gbdt {
        Gbdt {
            feature: self.feature.iter().map(|&f| map[f as usize]).collect(),
            ..self.clone()
        }
    }
}
