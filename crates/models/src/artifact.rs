//! Model artifacts: a directory of three files, verified and hashed on load.
//!
//! - `manifest.toml`: [`Manifest`] (contract, name, format, input feature
//!   names in model input order, provenance; for rules the expression).
//! - `model.bin`: the [`Linear`] or [`Gbdt`] weights encoded with postcard;
//!   absent for rules. Model input `i` is manifest input `i`.
//! - `test_vectors.json`: `{"rows": [{"x": [...], "y": ...}], "tolerance": t}`
//!   with `x` in manifest input order. NaN (missing) is written as `null`;
//!   infinities cannot be written.
//!
//! [`load`] reads the files once, hashes those bytes, parses and validates
//! them, resolves every input name to a feature offset, and runs every test
//! vector, failing on the first row whose output differs from `y` by more than
//! the tolerance. An artifact's identity is its [`Artifact::hash`]: blake3
//! over the three files in a fixed order; [`write`] never overwrites a file,
//! so an artifact directory stays as it was imported.
//!
//! # Scoring against the engine's feature vector
//!
//! Models take inputs in manifest order; the engine holds a full feature
//! vector. Rather than gathering inputs into a scratch buffer on every call,
//! [`load`] binds a second copy of the model directly to the feature offsets
//! (linear inputs and tree features are remapped; rules are compiled against
//! the offsets), so [`Artifact::score`] reads the feature vector in place: no
//! copy, no scratch, no allocation. Every test vector is run through both the
//! manifest-order model and the bound model (the row scattered into a vector of
//! NaN at the resolved offsets), and the two must agree bit for bit.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::expr::{self, CompileError};
use crate::{Gbdt, Linear, Model};

/// Manifest contract version this build reads and writes.
pub const CONTRACT: u32 = 1;
pub const MANIFEST_FILE: &str = "manifest.toml";
pub const MODEL_FILE: &str = "model.bin";
pub const TEST_VECTORS_FILE: &str = "test_vectors.json";

/// Model format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Linear,
    Gbdt,
    Rules,
}

/// What the score means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Output {
    Score,
    Probability,
}

/// Where a model came from. Recorded, not interpreted. Every field is
/// optional; the fields after `seed` are written by the trainer (`trainer/`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    /// blake3 of the training data (for the trainer: the label export's CSV
    /// bytes, decompressed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dataset_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trainer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objective: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<String>,
    /// Format of the training data (e.g. `mb-labels/1`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dataset_format: Option<String>,
    /// Rows in the training data, and those the exported model was fitted on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub train_rows: Option<u64>,
    /// Walk-forward folds, the embargo before each validation window, and
    /// where the held-out rows start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folds: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embargo_us: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holdout_from_us: Option<i64>,
    /// The decision threshold θ chosen on validation (enter when the score is
    /// at least θ).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold: Option<f64>,
    /// The template policy the labels came from, its hash, and the
    /// accounting currency (`SOL` or `USDC`) of the labels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// Training parameters as canonical JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<String>,
    /// Library versions that can change the numbers.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub libraries: BTreeMap<String, String>,
}

/// `manifest.toml`. Unknown keys are rejected.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Must be [`CONTRACT`].
    pub contract: u32,
    pub name: String,
    pub format: Format,
    /// Feature names in model input order.
    pub inputs: Vec<String>,
    /// Feature set the model was trained on (provenance; the caller decides
    /// whether it must match the running registry).
    pub feature_set: String,
    /// Registry hash the model was trained against (provenance, as above).
    pub registry_hash: String,
    pub output: Output,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_budget_ns: Option<u64>,
    /// The rule expression; required for `rules`, absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expr: Option<String>,
    #[serde(default)]
    pub provenance: Provenance,
}

impl Manifest {
    fn validate(&self) -> Result<(), String> {
        if self.contract != CONTRACT {
            return Err(format!(
                "manifest contract {} is not supported (this build reads {CONTRACT})",
                self.contract
            ));
        }
        if self.name.trim().is_empty() {
            return Err("manifest name is empty".into());
        }
        for (i, name) in self.inputs.iter().enumerate() {
            if name.is_empty() {
                return Err(format!("manifest input {i} is empty"));
            }
            if self.inputs[..i].contains(name) {
                return Err(format!("manifest input '{name}' is listed twice"));
            }
        }
        match (self.format, &self.expr) {
            (Format::Rules, None) => Err("a rules manifest needs expr".into()),
            (Format::Linear | Format::Gbdt, Some(_)) => {
                Err("expr is only allowed in a rules manifest".into())
            }
            _ => Ok(()),
        }
    }
}

/// One test vector: inputs in manifest order and the expected score. NaN is
/// `null` in JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestRow {
    #[serde(with = "nan_null_vec")]
    pub x: Vec<f64>,
    #[serde(with = "nan_null")]
    pub y: f64,
}

/// `test_vectors.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestVectors {
    pub rows: Vec<TestRow>,
    pub tolerance: f64,
}

mod nan_null {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
        if v.is_nan() {
            s.serialize_none()
        } else {
            s.serialize_some(v)
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        Ok(Option::<f64>::deserialize(d)?.unwrap_or(f64::NAN))
    }
}

mod nan_null_vec {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[f64], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(v.iter().map(|x| if x.is_nan() { None } else { Some(*x) }))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<f64>, D::Error> {
        Ok(Vec::<Option<f64>>::deserialize(d)?
            .into_iter()
            .map(|x| x.unwrap_or(f64::NAN))
            .collect())
    }
}

/// Why an artifact did not load.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("reading {path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{MANIFEST_FILE}: {0}")]
    ManifestParse(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{MODEL_FILE}: {0}")]
    ModelDecode(String),
    #[error("{TEST_VECTORS_FILE}: {0}")]
    TestVectorsParse(String),
    #[error("input feature '{name}' is not in the feature registry")]
    UnknownFeature { name: String },
    #[error("rule expression {0} (it may only use names listed in the manifest's inputs)")]
    Expr(CompileError),
    #[error("test vector row {row}: expected {expected}, got {got} (tolerance {tolerance})")]
    Mismatch {
        row: usize,
        expected: f64,
        got: f64,
        tolerance: f64,
    },
    #[error(
        "test vector row {row}: the model bound to feature offsets gave {bound}, the model in manifest order gave {direct}"
    )]
    BindMismatch { row: usize, direct: f64, bound: f64 },
}

/// Why an artifact could not be written.
#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error("writing {path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{0}")]
    Invalid(String),
    #[error("encoding: {0}")]
    Encode(String),
}

/// A loaded, verified model artifact.
#[derive(Debug, Clone)]
pub struct Artifact {
    manifest: Manifest,
    model: Model,
    bound: Model,
    offsets: Vec<usize>,
    test_vectors: TestVectors,
    hash: [u8; 32],
}

impl Artifact {
    /// Scores the engine's full feature vector (the model is bound to the
    /// resolved offsets; nothing is copied). Offsets past the end of
    /// `features` read as missing.
    #[inline]
    pub fn score(&self, features: &[f64]) -> f64 {
        self.bound.score(features)
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The model as stored: input `i` is manifest input `i`.
    pub fn model(&self) -> &Model {
        &self.model
    }

    /// The model bound to feature offsets, as [`score`](Self::score) uses it.
    pub fn bound(&self) -> &Model {
        &self.bound
    }

    /// Feature offset of each manifest input.
    pub fn offsets(&self) -> &[usize] {
        &self.offsets
    }

    pub fn test_vectors(&self) -> &TestVectors {
        &self.test_vectors
    }

    /// blake3 over the three files (see [`hash_files`]).
    pub fn hash(&self) -> [u8; 32] {
        self.hash
    }

    pub fn hash_hex(&self) -> String {
        blake3::Hash::from(self.hash).to_hex().to_string()
    }
}

/// The artifact hash: blake3 over a domain tag, then for each of
/// `manifest.toml`, `model.bin`, `test_vectors.json` in that order: the file
/// name, a zero byte, a presence byte and, when present, the length as u64
/// little-endian followed by the bytes.
pub fn hash_files(manifest: &[u8], model: Option<&[u8]>, test_vectors: &[u8]) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    h.update(b"mb-models artifact 1\n");
    for (name, bytes) in [
        (MANIFEST_FILE, Some(manifest)),
        (MODEL_FILE, model),
        (TEST_VECTORS_FILE, Some(test_vectors)),
    ] {
        h.update(name.as_bytes());
        h.update(&[0]);
        match bytes {
            Some(b) => {
                h.update(&[1]);
                h.update(&(b.len() as u64).to_le_bytes());
                h.update(b);
            }
            None => {
                h.update(&[0]);
            }
        }
    }
    *h.finalize().as_bytes()
}

fn read(path: PathBuf) -> Result<Vec<u8>, LoadError> {
    fs::read(&path).map_err(|source| LoadError::Io { path, source })
}

fn same(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
}

fn within(got: f64, expected: f64, tolerance: f64) -> bool {
    if expected.is_nan() || got.is_nan() {
        return expected.is_nan() && got.is_nan();
    }
    got == expected || (got - expected).abs() <= tolerance
}

/// Loads and verifies the artifact in `dir`, resolving input names to feature
/// offsets with `resolve`.
pub fn load(dir: &Path, resolve: &dyn Fn(&str) -> Option<usize>) -> Result<Artifact, LoadError> {
    let manifest_bytes = read(dir.join(MANIFEST_FILE))?;
    let model_path = dir.join(MODEL_FILE);
    let model_bytes = match fs::read(&model_path) {
        Ok(b) => Some(b),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(source) => {
            return Err(LoadError::Io {
                path: model_path,
                source,
            });
        }
    };
    let tv_bytes = read(dir.join(TEST_VECTORS_FILE))?;
    let hash = hash_files(&manifest_bytes, model_bytes.as_deref(), &tv_bytes);

    let text = std::str::from_utf8(&manifest_bytes)
        .map_err(|e| LoadError::ManifestParse(format!("not UTF-8: {e}")))?;
    let manifest: Manifest =
        toml::from_str(text).map_err(|e| LoadError::ManifestParse(e.to_string()))?;
    manifest.validate().map_err(LoadError::Invalid)?;

    let offsets = manifest
        .inputs
        .iter()
        .map(|name| resolve(name).ok_or_else(|| LoadError::UnknownFeature { name: name.clone() }))
        .collect::<Result<Vec<_>, _>>()?;

    let width = manifest.inputs.len();
    let model = match (manifest.format, &model_bytes) {
        (Format::Rules, Some(_)) => {
            return Err(LoadError::Invalid(format!(
                "a rules artifact has no {MODEL_FILE}"
            )));
        }
        (Format::Linear | Format::Gbdt, None) => {
            return Err(LoadError::Invalid(format!("{MODEL_FILE} is missing")));
        }
        (Format::Rules, None) => {
            let src = manifest.expr.as_deref().unwrap_or_default();
            let position = |n: &str| manifest.inputs.iter().position(|i| i == n);
            Model::Rules(expr::compile_with_width(src, width, &position).map_err(LoadError::Expr)?)
        }
        (Format::Linear, Some(b)) => Model::Linear(decode::<Linear>(b)?),
        (Format::Gbdt, Some(b)) => Model::Gbdt(decode::<Gbdt>(b)?),
    };
    model.validate(width).map_err(LoadError::Invalid)?;
    let bound = bind(&model, &manifest, &offsets)?;

    let tv: TestVectors = serde_json::from_slice(&tv_bytes)
        .map_err(|e| LoadError::TestVectorsParse(e.to_string()))?;
    if tv.rows.is_empty() {
        return Err(LoadError::Invalid(format!(
            "{TEST_VECTORS_FILE} has no rows"
        )));
    }
    if !(tv.tolerance >= 0.0 && tv.tolerance.is_finite()) {
        return Err(LoadError::Invalid(format!(
            "{TEST_VECTORS_FILE} tolerance {} must be finite and >= 0",
            tv.tolerance
        )));
    }
    let full_width = offsets.iter().map(|o| o + 1).max().unwrap_or(0);
    let mut full = vec![f64::NAN; full_width];
    for (row, r) in tv.rows.iter().enumerate() {
        if r.x.len() != width {
            return Err(LoadError::Invalid(format!(
                "{TEST_VECTORS_FILE} row {row} has {} inputs; the manifest lists {width}",
                r.x.len()
            )));
        }
        let got = model.score(&r.x);
        if !within(got, r.y, tv.tolerance) {
            return Err(LoadError::Mismatch {
                row,
                expected: r.y,
                got,
                tolerance: tv.tolerance,
            });
        }
        full.fill(f64::NAN);
        for (&off, &v) in offsets.iter().zip(&r.x) {
            full[off] = v;
        }
        let b = bound.score(&full);
        if !same(got, b) {
            return Err(LoadError::BindMismatch {
                row,
                direct: got,
                bound: b,
            });
        }
    }

    Ok(Artifact {
        manifest,
        model,
        bound,
        offsets,
        test_vectors: tv,
        hash,
    })
}

fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, LoadError> {
    let (v, rest) =
        postcard::take_from_bytes(bytes).map_err(|e| LoadError::ModelDecode(e.to_string()))?;
    if !rest.is_empty() {
        return Err(LoadError::ModelDecode(format!(
            "{} trailing bytes",
            rest.len()
        )));
    }
    Ok(v)
}

/// The model reading the engine's feature vector at `offsets` instead of
/// manifest positions.
fn bind(model: &Model, manifest: &Manifest, offsets: &[usize]) -> Result<Model, LoadError> {
    Ok(match model {
        Model::Linear(m) => Model::Linear(m.remap(offsets)),
        Model::Gbdt(m) => {
            let map = offsets
                .iter()
                .map(|&o| {
                    u32::try_from(o)
                        .map_err(|_| LoadError::Invalid(format!("feature offset {o} is too large")))
                })
                .collect::<Result<Vec<_>, _>>()?;
            Model::Gbdt(m.remap(&map))
        }
        Model::Rules(p) => {
            let resolve = |n: &str| {
                manifest
                    .inputs
                    .iter()
                    .position(|i| i == n)
                    .map(|k| offsets[k])
            };
            Model::Rules(expr::compile(p.source(), &resolve).map_err(LoadError::Expr)?)
        }
    })
}

fn create_new(path: PathBuf, bytes: &[u8]) -> Result<(), WriteError> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .and_then(|mut f| {
            f.write_all(bytes)?;
            f.sync_all()
        })
        .map_err(|source| WriteError::Io { path, source })
}

/// Writes an artifact into `dir` (created if needed) and returns its hash.
/// `model` is in manifest input order; for rules, `manifest.expr` must be the
/// program's source and no `model.bin` is written. Existing files are never
/// overwritten. Does not run the test vectors: [`load`] does.
pub fn write(
    dir: &Path,
    manifest: &Manifest,
    model: &Model,
    test_vectors: &TestVectors,
) -> Result<[u8; 32], WriteError> {
    manifest.validate().map_err(WriteError::Invalid)?;
    if manifest.format != model.format() {
        return Err(WriteError::Invalid(format!(
            "manifest format {:?} does not match the model ({:?})",
            manifest.format,
            model.format()
        )));
    }
    if let Model::Rules(p) = model
        && manifest.expr.as_deref() != Some(p.source())
    {
        return Err(WriteError::Invalid(
            "manifest expr differs from the rule program's source".into(),
        ));
    }
    for (i, r) in test_vectors.rows.iter().enumerate() {
        if r.x.iter().chain([&r.y]).any(|v| v.is_infinite()) {
            return Err(WriteError::Invalid(format!(
                "test vector row {i} has an infinity, which JSON cannot hold"
            )));
        }
    }
    let manifest_text = toml::to_string(manifest).map_err(|e| WriteError::Encode(e.to_string()))?;
    let model_bytes = match model {
        Model::Linear(m) => Some(postcard::to_stdvec(m)),
        Model::Gbdt(m) => Some(postcard::to_stdvec(m)),
        Model::Rules(_) => None,
    }
    .transpose()
    .map_err(|e| WriteError::Encode(e.to_string()))?;
    let mut tv =
        serde_json::to_vec_pretty(test_vectors).map_err(|e| WriteError::Encode(e.to_string()))?;
    tv.push(b'\n');

    fs::create_dir_all(dir).map_err(|source| WriteError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    create_new(dir.join(MANIFEST_FILE), manifest_text.as_bytes())?;
    if let Some(b) = &model_bytes {
        create_new(dir.join(MODEL_FILE), b)?;
    }
    create_new(dir.join(TEST_VECTORS_FILE), &tv)?;
    Ok(hash_files(
        manifest_text.as_bytes(),
        model_bytes.as_deref(),
        &tv,
    ))
}
