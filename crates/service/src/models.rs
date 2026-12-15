//! The model registry (Phase 5, 5.14) and its agent actions (5.16).
//!
//! An artifact (the trainer's `OUT/model/`: `manifest.toml`, `model.bin`,
//! `test_vectors.json`) is imported by content: its hash is
//! [`mb_models::artifact::hash_files`] over the exact bytes, and it is
//! stored at `<models_dir>/<hash>/`, where the engine loads a policy's model.
//! Import refuses an artifact unless
//! - it was trained against this brain's feature registry (same feature set
//!   and registry hash; a mismatch names both and what differs),
//! - every input is a feature in the registry,
//! - every test vector passes through the Rust scorer (a failing row is
//!   named with its inputs).
//!
//! Importing the same files again changes nothing. Stages: candidate →
//! trial (`model.enter`, through the policy proposal checks) → promoted
//! (owner), and retired (owner) from any of them; every change is journaled
//! in `model_stages` with its author and reason. The engine needs no stage:
//! it runs policies, and retiring a model suspends the policies that use it.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use mb_features::registry;
use mb_models::artifact::{self, Artifact, LoadError, Manifest, Output, TestVectors};
use mb_store::models as sm;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::agent::{Actor, Scope};
use crate::propose::{Entrant, ProposeIn};
use crate::{Result, Service, ServiceError};

/// The paper tournament's entrants at once (decision C4: up to 6).
pub const MAX_ENTRANTS: i64 = 6;

pub(crate) const MAX_MANIFEST: usize = 1 << 20;
pub(crate) const MAX_MODEL: usize = 32 << 20;
pub(crate) const MAX_VECTORS: usize = 16 << 20;

/// An artifact as sent to the brain: the three files' exact bytes (the hash
/// is over the bytes, so text files travel as strings, unchanged).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportIn {
    /// `manifest.toml`, verbatim.
    pub manifest_toml: String,
    /// `model.bin`, base64 (standard alphabet); absent for a rules model.
    #[serde(default)]
    pub model_bin_base64: Option<String>,
    /// `test_vectors.json`, verbatim.
    pub test_vectors_json: String,
}

/// The three files' bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Files {
    pub manifest: Vec<u8>,
    pub model: Option<Vec<u8>>,
    pub test_vectors: Vec<u8>,
}

impl ImportIn {
    pub fn files(&self) -> std::result::Result<Files, String> {
        let model = match &self.model_bin_base64 {
            None => None,
            Some(b) => Some(
                base64::engine::general_purpose::STANDARD
                    .decode(b.trim())
                    .map_err(|e| format!("model_bin_base64: not base64 ({e})"))?,
            ),
        };
        let f = Files {
            manifest: self.manifest_toml.as_bytes().to_vec(),
            model,
            test_vectors: self.test_vectors_json.as_bytes().to_vec(),
        };
        f.check_limits()?;
        Ok(f)
    }

    /// Reads an artifact directory (what `mb model import <dir>` sends).
    pub fn from_dir(dir: &Path) -> std::io::Result<ImportIn> {
        let model = match std::fs::read(dir.join(artifact::MODEL_FILE)) {
            Ok(b) => Some(base64::engine::general_purpose::STANDARD.encode(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        Ok(ImportIn {
            manifest_toml: std::fs::read_to_string(dir.join(artifact::MANIFEST_FILE))?,
            model_bin_base64: model,
            test_vectors_json: std::fs::read_to_string(dir.join(artifact::TEST_VECTORS_FILE))?,
        })
    }
}

impl Files {
    /// Refuses a file over its size limit.
    pub(crate) fn check_limits(&self) -> std::result::Result<(), String> {
        for (what, n, max) in [
            (artifact::MANIFEST_FILE, self.manifest.len(), MAX_MANIFEST),
            (
                artifact::MODEL_FILE,
                self.model.as_ref().map_or(0, |m| m.len()),
                MAX_MODEL,
            ),
            (
                artifact::TEST_VECTORS_FILE,
                self.test_vectors.len(),
                MAX_VECTORS,
            ),
        ] {
            if n > max {
                return Err(format!("{what} is {n} bytes; the limit is {max}"));
            }
        }
        Ok(())
    }

    /// The files' total size in bytes.
    pub fn size(&self) -> usize {
        self.manifest.len() + self.model.as_ref().map_or(0, |m| m.len()) + self.test_vectors.len()
    }

    pub fn hash_hex(&self) -> String {
        let h = artifact::hash_files(&self.manifest, self.model.as_deref(), &self.test_vectors);
        mb_contracts::hex32::encode(&h)
    }

    pub(crate) fn write(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join(artifact::MANIFEST_FILE), &self.manifest)?;
        if let Some(m) = &self.model {
            std::fs::write(dir.join(artifact::MODEL_FILE), m)?;
        }
        std::fs::write(dir.join(artifact::TEST_VECTORS_FILE), &self.test_vectors)
    }
}

/// Refuses a manifest trained against another feature registry, naming the
/// difference.
pub fn registry_check(m: &Manifest) -> std::result::Result<(), String> {
    let live = registry::hash_hex();
    if m.feature_set == registry::SET_NAME && m.registry_hash == live {
        return Ok(());
    }
    let mut diff = vec![];
    if m.feature_set != registry::SET_NAME {
        diff.push(format!(
            "the feature sets differ (the model's '{}', this brain's '{}')",
            m.feature_set,
            registry::SET_NAME
        ));
    }
    if m.registry_hash != live {
        diff.push(
            "the registry hashes differ: a feature's definition or window, or the engine's computation (revision), changed since the model was trained"
                .into(),
        );
    }
    let missing: Vec<&str> = m
        .inputs
        .iter()
        .filter(|n| registry::index_of(n).is_none())
        .map(String::as_str)
        .collect();
    diff.push(if missing.is_empty() {
        format!(
            "all {} of its inputs still exist here, but may now mean something else",
            m.inputs.len()
        )
    } else {
        format!(
            "{} of its inputs are not in this registry: {}",
            missing.len(),
            missing.join(", ")
        )
    });
    Err(format!(
        "feature registry mismatch: the model was trained against registry {} (feature set '{}'); this brain runs registry {live} (feature set '{}', engine revision {}). {}. Retrain on a label export from this brain (its sidecar's registry_hash is {live}).",
        m.registry_hash,
        m.feature_set,
        registry::SET_NAME,
        registry::ENGINE_REVISION,
        diff.join("; ")
    ))
}

/// A test vector row's inputs by name (`null` is missing), for errors.
fn row_inputs(m: Option<&Manifest>, tv: Option<&TestVectors>, row: usize) -> String {
    let (Some(m), Some(r)) = (m, tv.and_then(|t| t.rows.get(row))) else {
        return String::new();
    };
    let o: Map<String, Value> = m
        .inputs
        .iter()
        .zip(&r.x)
        .map(|(n, v)| (n.clone(), if v.is_nan() { Value::Null } else { json!(v) }))
        .collect();
    format!("; its inputs: {}", Value::Object(o))
}

/// Checks an artifact directory as the registry imports it: the feature
/// registry, every input, every test vector. Returns the loaded artifact.
pub fn verify(dir: &Path) -> std::result::Result<Artifact, String> {
    let manifest: Option<Manifest> = std::fs::read_to_string(dir.join(artifact::MANIFEST_FILE))
        .ok()
        .and_then(|t| toml::from_str(&t).ok());
    if let Some(m) = &manifest {
        registry_check(m)?;
    }
    artifact::load(dir, &registry::index_of).map_err(|e| {
        let tv = || -> Option<TestVectors> {
            serde_json::from_slice(&std::fs::read(dir.join(artifact::TEST_VECTORS_FILE)).ok()?)
                .ok()
        };
        match e {
            LoadError::UnknownFeature { name } => format!(
                "input '{name}' is not in this brain's feature registry ({}, {} features): the model can't be scored here",
                registry::hash_hex(),
                registry::N
            ),
            LoadError::Mismatch {
                row,
                expected,
                got,
                tolerance,
            } => format!(
                "test vector row {row} failed: expected {expected}, the Rust scorer gave {got} (difference {:e}, tolerance {tolerance}){}. The weights don't reproduce the trainer's predictions: re-export the artifact.",
                (got - expected).abs(),
                row_inputs(manifest.as_ref(), tv().as_ref(), row)
            ),
            LoadError::BindMismatch { row, direct, bound } => format!(
                "test vector row {row} failed: the model bound to the engine's feature offsets gave {bound}, in manifest order {direct}{}",
                row_inputs(manifest.as_ref(), tv().as_ref(), row)
            ),
            e => format!("the artifact doesn't load: {e}"),
        }
    })
}

pub(crate) fn format_name(a: &Artifact) -> &'static str {
    match a.manifest().format {
        artifact::Format::Linear => "linear",
        artifact::Format::Gbdt => "gbdt",
        artifact::Format::Rules => "rules",
    }
}

/// What `model.enter` takes.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnterIn {
    /// The model's hash (or a unique prefix of at least 8 characters).
    pub hash: String,
    pub pool: String,
    /// The template whose exits, size and limits the policy uses; default:
    /// the template the model's labels came from.
    #[serde(default)]
    pub template: Option<String>,
    /// Enter when the score is at least this; default: the θ in the
    /// manifest's provenance.
    #[serde(default)]
    pub threshold: Option<f64>,
    #[serde(default)]
    pub overrides: Map<String, Value>,
    #[serde(default)]
    pub expiry_h: Option<f64>,
    #[serde(default)]
    pub memo_id: Option<i64>,
    #[serde(default)]
    pub agenda_id: Option<i64>,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub dry_run: bool,
}

fn is_hex_prefix(s: &str) -> bool {
    s.len() >= 8 && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Service {
    /// The registered model `id` names: its full hash or a unique prefix of
    /// at least 8 hex characters.
    pub async fn model_row(&self, id: &str) -> Result<sm::ModelRow> {
        let id = id.trim().to_ascii_lowercase();
        if !is_hex_prefix(&id) {
            return Err(ServiceError::BadRequest(
                "a model is named by its hash (64 hex characters, or a unique prefix of at least 8)"
                    .into(),
            ));
        }
        let rows = sm::by_prefix(&self.store.pg, &id, 2).await?;
        match rows.len() {
            0 => Err(ServiceError::NotFound(format!(
                "no model {id} in the registry (find models)"
            ))),
            1 => Ok(rows.into_iter().next().unwrap()),
            _ => Err(ServiceError::BadRequest(format!(
                "{id} matches more than one model: give more of the hash"
            ))),
        }
    }

    /// Imports an artifact into the registry as a candidate (agents need the
    /// propose scope). Idempotent.
    pub async fn model_import(&self, actor: &Actor, input: ImportIn) -> Result<Value> {
        actor.need(Scope::Propose, "model.import")?;
        let files = input.files().map_err(ServiceError::BadRequest)?;
        self.import_files(actor, files).await
    }

    /// Imports files already read (sent, or from the staging area): every
    /// check, stored by content, registered as a candidate. Idempotent.
    pub(crate) async fn import_files(&self, actor: &Actor, files: Files) -> Result<Value> {
        actor.need(Scope::Propose, "model.import")?;
        let hash = files.hash_hex();
        let root = self.models_dir();
        let a = tokio::task::spawn_blocking({
            let root = root.clone();
            let hash = hash.clone();
            move || place(&root, &hash, &files)
        })
        .await
        .map_err(|e| ServiceError::Internal(e.into()))??;
        let m = a.manifest();
        let (row, new) = sm::insert(
            &self.store.pg,
            &sm::NewModel {
                hash: hash.clone(),
                name: m.name.clone(),
                format: format_name(&a).into(),
                manifest: serde_json::to_value(m).map_err(|e| ServiceError::Internal(e.into()))?,
                registry_hash: m.registry_hash.clone(),
                author: actor.who(),
            },
        )
        .await?;
        Ok(json!({
            "hash": hash, "name": row.name, "format": row.format, "stage": row.stage,
            "new": new, "imported_by": row.author, "imported_at": row.imported_at,
            "checks": {
                "registry": format!("matches ({})", registry::hash_hex()),
                "inputs": format!("all {} are registry features", m.inputs.len()),
                "test_vectors": format!("{} rows pass (tolerance {})",
                                        a.test_vectors().rows.len(), a.test_vectors().tolerance),
            },
            "threshold": m.provenance.threshold, "template": m.provenance.template,
            "next": if row.stage == "retired" {
                "this model was retired by the owner; it can't be entered again".to_string()
            } else {
                format!("run model.enter {{\"hash\": \"{hash}\", \"pool\": <address>}} to propose a paper policy that uses it")
            },
        }))
    }

    /// The registry, newest stage change first.
    pub async fn models_list(&self, stage: Option<&str>, limit: i64) -> Result<Value> {
        if let Some(s) = stage
            && !sm::STAGES.contains(&s)
        {
            return Err(ServiceError::BadRequest(format!(
                "stage: one of {}",
                sm::STAGES.join(", ")
            )));
        }
        let rows = sm::list(&self.store.pg, stage, limit.clamp(1, 500)).await?;
        Ok(Value::Array(rows.into_iter().map(summary).collect()))
    }

    /// One model: manifest, provenance, stage history, the policies that use
    /// it, and whether its artifact still verifies.
    pub async fn model_show(&self, id: &str) -> Result<Value> {
        let row = self.model_row(id).await?;
        let pg = &self.store.pg;
        let history = sm::history(pg, &row.hash).await?;
        let policies = sm::policies_using(pg, std::slice::from_ref(&row.hash)).await?;
        let dir = self.models_dir().join(&row.hash);
        let artifact = match tokio::task::spawn_blocking(move || verify(&dir)).await {
            Ok(Ok(a)) => json!({"verified": true, "test_vectors": a.test_vectors().rows.len()}),
            Ok(Err(e)) => json!({"verified": false, "error": e}),
            Err(e) => return Err(ServiceError::Internal(e.into())),
        };
        let live = registry::hash_hex();
        Ok(json!({
            "mode": "paper",
            "hash": row.hash, "name": row.name, "format": row.format, "stage": row.stage,
            "stage_at": row.stage_at, "imported_at": row.imported_at, "imported_by": row.author,
            "inputs": row.manifest["inputs"], "output": row.manifest["output"],
            "feature_set": row.manifest["feature_set"],
            "registry": {"model": row.registry_hash, "brain": live, "matches": row.registry_hash == live},
            "threshold": row.manifest["provenance"]["threshold"],
            "provenance": row.manifest["provenance"],
            "artifact": artifact,
            "history": history,
            "policies": policies,
            "links": {
                "enter": "run model.enter {hash, pool} (propose scope)",
                "promote": "run model.promote {hash, reason} (owner)",
                "retire": "run model.retire {hash, reason} (owner)",
            },
        }))
    }

    /// Owner only: promote a model in trial, or retire a model (which
    /// suspends the active policies that use it).
    pub async fn model_stage(
        &self,
        actor: &Actor,
        id: &str,
        to: &str,
        reason: &str,
    ) -> Result<Value> {
        actor.need(Scope::Owner, &format!("model stage {to}"))?;
        if reason.trim().is_empty() {
            return Err(ServiceError::BadRequest("a reason is required".into()));
        }
        let from: &[&str] = match to {
            "promoted" => &["trial"],
            "retired" => &["candidate", "trial", "promoted"],
            _ => {
                return Err(ServiceError::BadRequest(
                    "the owner promotes or retires a model".into(),
                ));
            }
        };
        let row = self.model_row(id).await?;
        let pg = &self.store.pg;
        // Under the policy-write lock, so no proposal enters the model while
        // it is being retired.
        let _w = crate::exec::POLICY_WRITES.lock().await;
        let Some(changed) = sm::set_stage(pg, &row.hash, from, to, &actor.who(), reason).await?
        else {
            let now = sm::get(pg, &row.hash).await?.map(|r| r.stage);
            return Err(ServiceError::Conflict(format!(
                "model {} is {}; it can become {to} only from {}",
                row.hash,
                now.unwrap_or_default(),
                from.join(" or ")
            )));
        };
        let mut suspended = vec![];
        if to == "retired" {
            for p in sm::policies_using(pg, std::slice::from_ref(&row.hash)).await? {
                if p.state == "active" {
                    self.policy_cmd_locked(
                        &p.name,
                        mb_contracts::exec::PolicyCmd::Suspend {
                            reason: format!("model {} retired: {reason}", &row.hash[..12]),
                        },
                    )
                    .await?;
                    suspended.push(p.name);
                }
            }
        }
        Ok(json!({
            "hash": changed.hash, "from": row.stage, "stage": changed.stage,
            "by": actor.who(), "reason": reason, "policies_suspended": suspended,
        }))
    }

    /// Enters a model: proposes a paper policy that uses it, through every
    /// proposal check. Accepted, the model moves from candidate to trial.
    pub async fn model_enter(&self, actor: &Actor, e: EnterIn) -> Result<Value> {
        actor.need(Scope::Propose, "model.enter")?;
        let row = self.model_row(&e.hash).await?;
        let manifest: Manifest = serde_json::from_value(row.manifest.clone())
            .map_err(|x| ServiceError::Internal(x.into()))?;
        let prov = &manifest.provenance;
        let template = e
            .template
            .clone()
            .or_else(|| prov.template.clone())
            .ok_or_else(|| {
                ServiceError::BadRequest(
                "template is required: the manifest doesn't name the template its labels came from"
                    .into(),
            )
            })?;
        let threshold = e.threshold.or(prov.threshold).ok_or_else(|| {
            ServiceError::BadRequest(
                "threshold is required: the manifest's provenance has no θ".into(),
            )
        })?;
        let ok = threshold.is_finite()
            && (manifest.output != Output::Probability || (threshold > 0.0 && threshold < 1.0));
        if !ok {
            return Err(ServiceError::BadRequest(format!(
                "threshold {threshold}: a probability model needs 0 < θ < 1; any model a finite θ"
            )));
        }
        let p = ProposeIn {
            template,
            pool: e.pool,
            overrides: e.overrides,
            expiry_h: e.expiry_h,
            memo_id: e.memo_id,
            agenda_id: e.agenda_id,
            session: e.session,
            model: e.model,
            dry_run: e.dry_run,
            search_candidate: None,
            entrant: Some(Entrant {
                hash: row.hash.clone(),
                name: row.name.clone(),
                threshold,
                trained_on: prov.template.clone(),
            }),
        };
        self.propose(actor, p).await
    }

    /// The model checks a proposal that enters one adds: the model is in
    /// the registry and not retired, and the tournament has room.
    pub(crate) async fn entrant_checks(&self, e: &Entrant) -> Result<Vec<crate::propose::Check>> {
        let pg = &self.store.pg;
        let mut out = vec![];
        let row = sm::get(pg, &e.hash).await?;
        let stage = row.as_ref().map(|r| r.stage.clone());
        out.push(crate::propose::Check {
            check: "model".into(),
            pass: matches!(stage.as_deref(), Some("candidate" | "trial" | "promoted")),
            detail: match stage.as_deref() {
                None => format!("model {} is not in the registry", e.hash),
                Some("retired") => format!("model {} was retired by the owner", e.hash),
                Some(s) => format!("model {} is a {s}", &e.hash[..12]),
            },
        });
        if stage.as_deref() == Some("candidate") {
            out.push(self.places_check().await?);
        }
        Ok(out)
    }

    /// Room in the tournament: trial models and running rule-search
    /// entrants together take up to [`MAX_ENTRANTS`] places.
    pub(crate) async fn places_check(&self) -> Result<crate::propose::Check> {
        let n = self.places_taken().await?;
        Ok(crate::propose::Check {
            check: "entrants".into(),
            pass: n < MAX_ENTRANTS,
            detail: format!(
                "{n} entrants (models in trial and rule-search candidates; the tournament takes up to {MAX_ENTRANTS})"
            ),
        })
    }

    /// After an accepted entry: candidate → trial, journaled.
    pub(crate) async fn entrant_entered(
        &self,
        actor: &Actor,
        e: &Entrant,
        policy: &str,
        version: u32,
        proposal: i64,
    ) -> Result<Value> {
        let pg = &self.store.pg;
        let changed = sm::set_stage(
            pg,
            &e.hash,
            &["candidate"],
            "trial",
            &actor.who(),
            &format!("entered as {policy} v{version} (proposal {proposal})"),
        )
        .await?;
        let stage = match changed {
            Some(r) => r.stage,
            None => sm::get(pg, &e.hash)
                .await?
                .map(|r| r.stage)
                .unwrap_or_default(),
        };
        Ok(json!({"hash": e.hash, "stage": stage}))
    }
}

pub(crate) fn summary(r: sm::ModelRow) -> Value {
    json!({
        "hash": r.hash, "name": r.name, "format": r.format, "stage": r.stage,
        "stage_at": r.stage_at, "imported_at": r.imported_at, "imported_by": r.author,
        "inputs": r.manifest["inputs"].as_array().map(|a| a.len()),
        "threshold": r.manifest["provenance"]["threshold"],
        "template": r.manifest["provenance"]["template"],
        "currency": r.manifest["provenance"]["currency"],
        "registry_matches": r.registry_hash == registry::hash_hex(),
    })
}

/// Writes the files to a staging folder, verifies them there and moves them
/// to `<root>/<hash>/`. An existing folder that verifies with the same hash
/// is kept (a repeat import); one that doesn't is replaced.
pub(crate) fn place(root: &Path, hash: &str, files: &Files) -> Result<Artifact> {
    let internal = |e: std::io::Error| ServiceError::Internal(e.into());
    std::fs::create_dir_all(root).map_err(internal)?;
    let n: u64 = rand::random();
    let staging = root.join(format!(".import-{hash}-{n:016x}"));
    let cleanup = |p: &PathBuf| {
        let _ = std::fs::remove_dir_all(p);
    };
    if let Err(e) = files.write(&staging) {
        cleanup(&staging);
        return Err(internal(e));
    }
    let a = match verify(&staging) {
        Ok(a) => a,
        Err(e) => {
            cleanup(&staging);
            return Err(ServiceError::BadRequest(e));
        }
    };
    debug_assert_eq!(a.hash_hex(), hash);
    let dest = root.join(hash);
    let good = |p: &Path| verify(p).is_ok_and(|x| x.hash_hex() == hash);
    if dest.exists() {
        if good(&dest) {
            cleanup(&staging);
            return Ok(a);
        }
        let _ = std::fs::remove_dir_all(&dest);
    }
    if let Err(e) = std::fs::rename(&staging, &dest) {
        cleanup(&staging);
        // Another import of the same files may have landed first.
        if !good(&dest) {
            return Err(internal(e));
        }
    }
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../trainer/fixtures/model")
    }

    fn copy(src: &Path) -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        for f in [
            artifact::MANIFEST_FILE,
            artifact::MODEL_FILE,
            artifact::TEST_VECTORS_FILE,
        ] {
            std::fs::copy(src.join(f), t.path().join(f)).unwrap();
        }
        t
    }

    fn edit(dir: &Path, file: &str, f: impl FnOnce(String) -> String) {
        let p = dir.join(file);
        let s = std::fs::read_to_string(&p).unwrap();
        std::fs::write(&p, f(s)).unwrap();
    }

    #[test]
    fn the_trainer_fixture_verifies_and_hashes_as_pinned() {
        let a = verify(&fixture()).unwrap();
        let want = std::fs::read_to_string(fixture().join("../expected_hash.txt")).unwrap();
        assert_eq!(a.hash_hex(), want.trim());
        let files = ImportIn::from_dir(&fixture()).unwrap().files().unwrap();
        assert_eq!(files.hash_hex(), want.trim(), "the bytes survive the trip");
    }

    #[test]
    fn corrupted_weights_fail() {
        let t = copy(&fixture());
        let p = t.path().join(artifact::MODEL_FILE);
        let mut b = std::fs::read(&p).unwrap();
        // The top byte of base_score (the f64 before the link's one byte):
        // still decodes, scores differently.
        let k = b.len() - 2;
        b[k] ^= 0x3f;
        std::fs::write(&p, &b).unwrap();
        let e = verify(t.path()).unwrap_err();
        assert!(e.starts_with("test vector row 0 failed"), "{e}");
        // Truncated: it doesn't even decode.
        std::fs::write(&p, &b[..b.len() / 2]).unwrap();
        let e = verify(t.path()).unwrap_err();
        assert!(e.contains("model.bin"), "{e}");
    }

    #[test]
    fn a_failing_vector_is_refused_with_its_row_and_inputs() {
        let t = copy(&fixture());
        let p = t.path().join(artifact::TEST_VECTORS_FILE);
        let mut tv: TestVectors = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        tv.rows[3].y += 0.01;
        std::fs::write(&p, serde_json::to_vec(&tv).unwrap()).unwrap();
        let e = verify(t.path()).unwrap_err();
        assert!(e.starts_with("test vector row 3 failed"), "{e}");
        assert!(e.contains("\"ret_5m\":"), "{e}");
        assert!(e.contains(&format!("{}", tv.rows[3].y)), "{e}");
    }

    #[test]
    fn a_missing_input_is_refused() {
        let t = copy(&fixture());
        edit(t.path(), artifact::MANIFEST_FILE, |s| {
            s.replace("\"top10_pct\"", "\"top10_pct_v9\"")
        });
        let e = verify(t.path()).unwrap_err();
        assert!(e.contains("input 'top10_pct_v9' is not in"), "{e}");
    }

    #[test]
    fn another_registry_is_refused_naming_the_difference() {
        let t = copy(&fixture());
        let live = registry::hash_hex();
        let other = "ab".repeat(32);
        edit(t.path(), artifact::MANIFEST_FILE, |s| {
            s.replace(&live, &other)
        });
        let e = verify(t.path()).unwrap_err();
        assert!(e.starts_with("feature registry mismatch"), "{e}");
        assert!(e.contains(&other) && e.contains(&live), "{e}");
        assert!(e.contains("registry hashes differ"), "{e}");
        assert!(e.contains("all 8 of its inputs still exist"), "{e}");

        let t = copy(&fixture());
        edit(t.path(), artifact::MANIFEST_FILE, |s| {
            s.replace(&live, &other)
                .replace("feature_set = \"core\"", "feature_set = \"wide\"")
                .replace("\"mkt_sol_ret_1h\"", "\"mkt_eth_ret_1h\"")
        });
        let e = verify(t.path()).unwrap_err();
        assert!(e.contains("feature sets differ (the model's 'wide'"), "{e}");
        assert!(
            e.contains("1 of its inputs are not in this registry: mkt_eth_ret_1h"),
            "{e}"
        );
    }

    #[test]
    fn import_input_limits_and_base64() {
        let mut i = ImportIn::from_dir(&fixture()).unwrap();
        i.model_bin_base64 = Some("not base64!".into());
        assert!(i.files().unwrap_err().contains("not base64"));
        i.model_bin_base64 = None;
        i.test_vectors_json = "x".repeat(MAX_VECTORS + 1);
        assert!(i.files().unwrap_err().contains("test_vectors.json is"));
        assert!(
            serde_json::from_value::<ImportIn>(
                json!({"manifest_toml": "", "test_vectors_json": "", "dir": "/etc"})
            )
            .is_err(),
            "no paths: the brain reads only what it is sent"
        );
    }

    #[test]
    fn placing_is_idempotent_and_repairs_a_damaged_copy() {
        let root = tempfile::tempdir().unwrap();
        let files = ImportIn::from_dir(&fixture()).unwrap().files().unwrap();
        let h = files.hash_hex();
        place(root.path(), &h, &files).unwrap();
        place(root.path(), &h, &files).unwrap();
        let names: Vec<_> = std::fs::read_dir(root.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec![h.clone()], "one folder, no staging left");
        // Damage the stored copy: the next import replaces it.
        std::fs::write(root.path().join(&h).join(artifact::MODEL_FILE), b"x").unwrap();
        place(root.path(), &h, &files).unwrap();
        assert!(verify(&root.path().join(&h)).is_ok());
        // A refused artifact leaves nothing behind.
        let mut bad = files.clone();
        bad.model = Some(b"junk".to_vec());
        let bh = bad.hash_hex();
        assert!(matches!(
            place(root.path(), &bh, &bad),
            Err(ServiceError::BadRequest(_))
        ));
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    }
}
