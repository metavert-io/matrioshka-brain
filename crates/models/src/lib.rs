//! Model inference for System 1's decision thread.
//!
//! - [`expr`]: a small expression language compiled to bytecode, for model
//!   rules, policy entry and exit conditions and invalidation conditions.
//! - [`Model`]: linear models, gradient-boosted trees and rules, scored over a
//!   `&[f64]` feature vector (missing values are NaN).
//! - [`artifact`]: model artifacts on disk (manifest, weights, test vectors),
//!   verified against their test vectors and content-hashed when loaded.
//!
//! Inference does no I/O, parsing, allocation or locking, and is
//! deterministic: the same inputs give bit-identical output on the same
//! machine (fixed summation order, no fused multiply-add, no threads).
//!
//! Scoring a model whose fields were filled by hand without calling
//! [`Model::validate`] may panic (a GBDT index out of range) or, for a GBDT
//! with a cycle, never return; everything loaded through [`artifact::load`]
//! is validated.

pub mod artifact;
pub mod expr;
pub mod gbdt;
pub mod linear;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

pub use artifact::{Artifact, LoadError, Manifest, TestRow, TestVectors, WriteError};
pub use expr::{CompileError, Program, compile, compile_with_width};
pub use gbdt::Gbdt;
pub use linear::{Linear, MissingPolicy};

/// The function applied to a model's raw sum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Link {
    #[default]
    Identity,
    /// `1 / (1 + e^-z)`.
    Sigmoid,
}

impl Link {
    #[inline(always)]
    pub fn apply(self, z: f64) -> f64 {
        match self {
            Link::Identity => z,
            Link::Sigmoid => 1.0 / (1.0 + (-z).exp()),
        }
    }
}

/// A scoring model.
#[derive(Debug, Clone, PartialEq)]
pub enum Model {
    Linear(Linear),
    Gbdt(Gbdt),
    /// A rule expression; its value is the score (`1.0` / `0.0` for a
    /// condition).
    Rules(Program),
}

impl Model {
    /// Scores a feature vector.
    #[inline]
    pub fn score(&self, x: &[f64]) -> f64 {
        match self {
            Model::Linear(m) => m.score(x),
            Model::Gbdt(m) => m.score(x),
            Model::Rules(p) => p.eval(x),
        }
    }

    /// Checks the model against an input width.
    pub fn validate(&self, width: usize) -> Result<(), String> {
        match self {
            Model::Linear(m) => m.validate(width),
            Model::Gbdt(m) => m.validate(width),
            Model::Rules(p) => {
                if p.width() > width {
                    Err(format!(
                        "rule reads offset {}, beyond the input width {width}",
                        p.width() - 1
                    ))
                } else {
                    Ok(())
                }
            }
        }
    }

    /// The artifact format name of this model.
    pub fn format(&self) -> artifact::Format {
        match self {
            Model::Linear(_) => artifact::Format::Linear,
            Model::Gbdt(_) => artifact::Format::Gbdt,
            Model::Rules(_) => artifact::Format::Rules,
        }
    }
}
