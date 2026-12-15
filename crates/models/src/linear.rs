//! Linear models: `link(bias + Σ weights[i] · x[inputs[i]])`.

use serde::{Deserialize, Serialize};

use crate::Link;

/// What a linear model does with a NaN (missing) input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MissingPolicy {
    /// A missing input contributes nothing (treated as 0).
    Zero,
    /// Any missing input makes the score NaN.
    Propagate,
}

/// A linear model. `inputs[i]` is the offset in the input slice that
/// `weights[i]` multiplies. The sum runs in `inputs` order, one accumulator,
/// no fused multiply-add, so results are reproducible.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Linear {
    pub inputs: Vec<usize>,
    pub weights: Vec<f64>,
    pub bias: f64,
    pub missing: MissingPolicy,
    pub link: Link,
}

impl Linear {
    /// Scores `x`. An offset past the end of `x` reads as missing.
    #[inline]
    pub fn score(&self, x: &[f64]) -> f64 {
        let mut z = self.bias;
        match self.missing {
            // NaN times a weight is NaN and NaN plus anything is NaN, so the
            // plain sum already propagates.
            MissingPolicy::Propagate => {
                for (&i, &w) in self.inputs.iter().zip(&self.weights) {
                    z += w * x.get(i).copied().unwrap_or(f64::NAN);
                }
            }
            MissingPolicy::Zero => {
                for (&i, &w) in self.inputs.iter().zip(&self.weights) {
                    let v = x.get(i).copied().unwrap_or(0.0);
                    z += w * if v.is_nan() { 0.0 } else { v };
                }
            }
        }
        self.link.apply(z)
    }

    /// Checks the model's shape against an input width.
    pub fn validate(&self, width: usize) -> Result<(), String> {
        if self.inputs.len() != self.weights.len() {
            return Err(format!(
                "linear model has {} inputs but {} weights",
                self.inputs.len(),
                self.weights.len()
            ));
        }
        if let Some(&i) = self.inputs.iter().find(|&&i| i >= width) {
            return Err(format!(
                "linear model reads input {i}, beyond the input width {width}"
            ));
        }
        if let Some(w) = self.weights.iter().find(|w| !w.is_finite()) {
            return Err(format!("linear model has a non-finite weight {w}"));
        }
        if !self.bias.is_finite() {
            return Err(format!("linear model has a non-finite bias {}", self.bias));
        }
        Ok(())
    }

    /// The same model reading input `i` at `map[i]`.
    pub(crate) fn remap(&self, map: &[usize]) -> Linear {
        Linear {
            inputs: self.inputs.iter().map(|&i| map[i]).collect(),
            ..self.clone()
        }
    }
}
