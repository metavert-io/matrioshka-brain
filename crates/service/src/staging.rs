//! The model staging area (Phase 7, 7.1): how an agent without a shell
//! imports a model.
//!
//! `model.import` takes the artifact's files, with `model.bin` as base64,
//! which an agent sealed to its tools can't produce. So the owner stages
//! the trainer's `OUT/model/` folder instead (`mb model stage <dir>`, or
//! `make train STAGE=1`; `POST /api/models/staged`, owner only), and the
//! brain keeps the exact bytes under `<models_dir>/staging/<hash>/` (by
//! default `data/models/staging/`) without importing them. The hash is the
//! import's ([`crate::models::Files::hash_hex`], over the exact bytes), and
//! staging checks the artifact as import would, so a bad one is refused at
//! once. Staging the same files again changes nothing.
//!
//! Agents list what is ready with `model.staged` (read scope) and import it
//! with `model.import {"staged": "<hash>"}` (propose scope): the files are
//! read again and re-hashed, refused if they no longer match the hash they
//! were staged under, and then every import check runs, as for sent files.
//!
//! A staged artifact is removed [`KEEP_DAYS`] days after it was staged,
//! whenever the staging area is used (stage, list or import); imported
//! models live in `<models_dir>/<hash>/` and are not touched.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use mb_features::registry;
use mb_models::artifact::{self, Manifest};
use mb_store::models as sm;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::agent::{Actor, Scope};
use crate::models::{self, Files, ImportIn};
use crate::{Result, Service, ServiceError};

/// How long a staged artifact is kept.
pub const KEEP_DAYS: i64 = 7;

/// The record kept beside the staged files (not part of the hash).
const META_FILE: &str = "staged.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Meta {
    staged_at: DateTime<Utc>,
    staged_by: String,
}

/// One staged artifact, as listed.
#[derive(Clone, Debug, PartialEq)]
pub struct Staged {
    pub hash: String,
    pub name: Option<String>,
    /// gbdt, linear or rules.
    pub kind: Option<String>,
    pub registry_hash: Option<String>,
    pub staged_at: DateTime<Utc>,
    pub staged_by: Option<String>,
    pub size: u64,
}

fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn internal(e: std::io::Error) -> ServiceError {
    ServiceError::Internal(e.into())
}

/// Reads an artifact folder's three files, within the import's limits.
fn read_files(dir: &Path) -> std::result::Result<Files, String> {
    let read = |name: &str, max: usize, optional: bool| -> std::result::Result<_, String> {
        let p = dir.join(name);
        match std::fs::metadata(&p) {
            Ok(m) if m.len() > max as u64 => {
                return Err(format!("{name} is {} bytes; the limit is {max}", m.len()));
            }
            Ok(_) => {}
            Err(e) if optional && e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("{name}: {e}")),
        }
        std::fs::read(&p)
            .map(Some)
            .map_err(|e| format!("{name}: {e}"))
    };
    let f = Files {
        manifest: read(artifact::MANIFEST_FILE, models::MAX_MANIFEST, false)?.unwrap_or_default(),
        model: read(artifact::MODEL_FILE, models::MAX_MODEL, true)?,
        test_vectors: read(artifact::TEST_VECTORS_FILE, models::MAX_VECTORS, false)?
            .unwrap_or_default(),
    };
    f.check_limits()?;
    Ok(f)
}

fn read_meta(dir: &Path) -> Option<Meta> {
    serde_json::from_slice(&std::fs::read(dir.join(META_FILE)).ok()?).ok()
}

/// When an entry was staged: its record, else the folder's modification
/// time (a leftover with no record), else now.
fn staged_at(dir: &Path, now: DateTime<Utc>) -> DateTime<Utc> {
    if let Some(m) = read_meta(dir) {
        return m.staged_at;
    }
    std::fs::metadata(dir)
        .and_then(|m| m.modified())
        .map(DateTime::<Utc>::from)
        .unwrap_or(now)
}

/// Removes every entry staged more than [`KEEP_DAYS`] ago (and leftovers
/// of an interrupted stage of the same age). Returns the hashes removed.
pub fn prune(root: &Path, now: DateTime<Utc>) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(root) else {
        return vec![];
    };
    let cutoff = now - Duration::days(KEEP_DAYS);
    let mut gone = vec![];
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_dir() || staged_at(&p, now) > cutoff {
            continue;
        }
        if std::fs::remove_dir_all(&p).is_ok() {
            let name = e.file_name().to_string_lossy().into_owned();
            if is_hash(&name) {
                gone.push(name);
            }
        }
    }
    gone.sort();
    gone
}

fn describe(dir: &Path, hash: &str, now: DateTime<Utc>) -> Staged {
    let meta = read_meta(dir);
    let manifest: Option<Manifest> = std::fs::read_to_string(dir.join(artifact::MANIFEST_FILE))
        .ok()
        .and_then(|t| toml::from_str(&t).ok());
    let size = [
        artifact::MANIFEST_FILE,
        artifact::MODEL_FILE,
        artifact::TEST_VECTORS_FILE,
    ]
    .iter()
    .filter_map(|f| std::fs::metadata(dir.join(f)).ok())
    .map(|m| m.len())
    .sum();
    Staged {
        hash: hash.to_string(),
        name: manifest.as_ref().map(|m| m.name.clone()),
        kind: manifest.as_ref().map(|m| {
            match m.format {
                artifact::Format::Linear => "linear",
                artifact::Format::Gbdt => "gbdt",
                artifact::Format::Rules => "rules",
            }
            .to_string()
        }),
        registry_hash: manifest.map(|m| m.registry_hash),
        staged_at: meta
            .as_ref()
            .map(|m| m.staged_at)
            .unwrap_or_else(|| staged_at(dir, now)),
        staged_by: meta.map(|m| m.staged_by),
        size,
    }
}

/// What is staged now (after removing what expired), newest first.
pub fn list(root: &Path, now: DateTime<Utc>) -> Vec<Staged> {
    prune(root, now);
    let Ok(rd) = std::fs::read_dir(root) else {
        return vec![];
    };
    let mut out: Vec<Staged> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            (is_hash(&name) && e.path().is_dir()).then(|| describe(&e.path(), &name, now))
        })
        .collect();
    out.sort_by(|a, b| b.staged_at.cmp(&a.staged_at).then(a.hash.cmp(&b.hash)));
    out
}

/// Stages files under their hash: checked as import checks them, written
/// beside the destination and moved into place. Returns the entry and
/// whether it is new; staging the same files again changes nothing.
pub fn stage(root: &Path, files: &Files, who: &str, now: DateTime<Utc>) -> Result<(Staged, bool)> {
    prune(root, now);
    let hash = files.hash_hex();
    let dest = root.join(&hash);
    let intact = |p: &Path| read_files(p).is_ok_and(|f| f.hash_hex() == hash);
    if dest.is_dir() && intact(&dest) && read_meta(&dest).is_some() {
        return Ok((describe(&dest, &hash, now), false));
    }
    std::fs::create_dir_all(root).map_err(internal)?;
    let n: u64 = rand::random();
    let tmp = root.join(format!(".stage-{hash}-{n:016x}"));
    let cleanup = |p: &PathBuf| {
        let _ = std::fs::remove_dir_all(p);
    };
    let written = files.write(&tmp).and_then(|()| {
        let meta = Meta {
            staged_at: now,
            staged_by: who.to_string(),
        };
        std::fs::write(
            tmp.join(META_FILE),
            serde_json::to_vec_pretty(&meta).map_err(std::io::Error::other)?,
        )
    });
    if let Err(e) = written {
        cleanup(&tmp);
        return Err(internal(e));
    }
    if let Err(e) = models::verify(&tmp) {
        cleanup(&tmp);
        return Err(ServiceError::BadRequest(e));
    }
    if dest.exists() {
        // Damaged or without its record: replaced.
        let _ = std::fs::remove_dir_all(&dest);
    }
    if let Err(e) = std::fs::rename(&tmp, &dest) {
        cleanup(&tmp);
        // The same files staged at the same moment by another request.
        if !intact(&dest) {
            return Err(internal(e));
        }
        return Ok((describe(&dest, &hash, now), false));
    }
    Ok((describe(&dest, &hash, now), true))
}

/// The staged artifact `id` names: its hash, or a unique prefix of at
/// least 8 hex characters.
pub fn resolve(root: &Path, id: &str) -> Result<String> {
    let id = id.trim().to_ascii_lowercase();
    if id.len() < 8 || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ServiceError::BadRequest(
            "staged: the staged artifact's hash (64 hex characters, or a unique prefix of at least 8; run model.staged)".into(),
        ));
    }
    let names: Vec<String> = std::fs::read_dir(root)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| is_hash(n) && n.starts_with(&id))
                .collect()
        })
        .unwrap_or_default();
    match names.len() {
        0 => Err(ServiceError::NotFound(format!(
            "nothing staged under {id}: run model.staged for what is ready, or ask the owner to stage the model (`mb model stage <folder>`); staged models are kept {KEEP_DAYS} days"
        ))),
        1 => Ok(names.into_iter().next().unwrap()),
        _ => Err(ServiceError::BadRequest(format!(
            "{id} matches more than one staged artifact: give more of the hash"
        ))),
    }
}

/// Reads a staged artifact again and checks its bytes still have the hash
/// it was staged under.
pub fn load(root: &Path, hash: &str) -> Result<Files> {
    let files = read_files(&root.join(hash)).map_err(|e| {
        ServiceError::BadRequest(format!(
            "the staged artifact {hash} can't be read ({e}); ask the owner to stage it again"
        ))
    })?;
    let now = files.hash_hex();
    if now != hash {
        return Err(ServiceError::BadRequest(format!(
            "the staged artifact {hash} changed on disk after it was staged: its files now hash to {now}. Nothing was imported; ask the owner to stage the model again"
        )));
    }
    Ok(files)
}

fn to_json(s: &Staged, imported: bool) -> Value {
    let live = registry::hash_hex();
    json!({
        "hash": s.hash, "name": s.name, "kind": s.kind,
        "registry_hash": s.registry_hash,
        "registry_matches": s.registry_hash.as_deref() == Some(live.as_str()),
        "staged_at": s.staged_at, "staged_by": s.staged_by,
        "expires_at": s.staged_at + Duration::days(KEEP_DAYS),
        "size": s.size, "imported": imported,
    })
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| ServiceError::Internal(e.into()))?
}

impl Service {
    pub(crate) fn staging_dir(&self) -> PathBuf {
        self.models_dir().join("staging")
    }

    async fn is_imported(&self, hash: &str) -> Result<bool> {
        Ok(sm::get(&self.store.pg, hash).await?.is_some())
    }

    /// Owner only: stages an artifact for agents to import (`mb model
    /// stage`, `POST /api/models/staged`). Idempotent.
    pub async fn model_stage_artifact(&self, actor: &Actor, input: ImportIn) -> Result<Value> {
        actor.need(Scope::Owner, "staging a model")?;
        let files = input.files().map_err(ServiceError::BadRequest)?;
        let root = self.staging_dir();
        let who = actor.who();
        let (s, new) = blocking(move || stage(&root, &files, &who, Utc::now())).await?;
        let imported = self.is_imported(&s.hash).await?;
        let mut v = to_json(&s, imported);
        v["new"] = json!(new);
        v["next"] = json!(if imported {
            "this model is already in the registry; enter it with model.enter".to_string()
        } else {
            format!(
                "an agent with the propose scope can import it with model.import {{\"staged\": \"{}\"}}",
                s.hash
            )
        });
        Ok(v)
    }

    /// What the owner has staged for import, newest first (anyone may
    /// read it; `model.staged`, `GET /api/models/staged`).
    pub async fn models_staged(&self, actor: &Actor) -> Result<Value> {
        actor.need(Scope::Read, "model.staged")?;
        let root = self.staging_dir();
        let items = blocking(move || Ok(list(&root, Utc::now()))).await?;
        let mut out = Vec::with_capacity(items.len());
        for s in &items {
            out.push(to_json(s, self.is_imported(&s.hash).await?));
        }
        Ok(json!({
            "staged": out,
            "keep_days": KEEP_DAYS,
            "note": format!("Models the owner staged for import, kept {KEEP_DAYS} days. Import one with model.import {{\"staged\": \"<hash>\"}} (propose scope); imported says whether it is in the registry already. Nothing here? Ask the owner to stage the trained model (`mb model stage <folder>`)."),
        }))
    }

    /// Imports a staged artifact by its hash (or a unique prefix): read
    /// again, re-hashed, refused if it changed, then every import check.
    pub async fn model_import_staged(&self, actor: &Actor, id: &str) -> Result<Value> {
        actor.need(Scope::Propose, "model.import")?;
        let root = self.staging_dir();
        let id = id.to_string();
        let files = blocking(move || {
            prune(&root, Utc::now());
            let hash = resolve(&root, &id)?;
            load(&root, &hash)
        })
        .await?;
        let mut v = self.import_files(actor, files).await?;
        v["from"] = json!("staging");
        Ok(v)
    }

    /// `model.import`'s arguments, either form: `{"staged": "<hash>"}`, or
    /// the files themselves (`manifest_toml`, `model_bin_base64`,
    /// `test_vectors_json`). Used by the agent action and the HTTP import.
    pub async fn model_import_args(&self, actor: &Actor, a: &Value) -> Result<Value> {
        actor.need(Scope::Propose, "model.import")?;
        if let Some(staged) = a.get("staged") {
            let extra = a.as_object().is_some_and(|o| o.len() > 1);
            let Some(h) = staged.as_str().filter(|_| !extra) else {
                return Err(ServiceError::BadRequest(
                    "model.import: give either {\"staged\": \"<hash>\"} alone, or the files (manifest_toml, model_bin_base64, test_vectors_json)".into(),
                ));
            };
            return self.model_import_staged(actor, h).await;
        }
        let i: ImportIn = serde_json::from_value(a.clone()).map_err(|e| {
            ServiceError::BadRequest(format!(
                "model.import: {e}. Without a shell, import what the owner staged: {{\"staged\": \"<hash>\"}} (model.staged lists it)"
            ))
        })?;
        self.model_import(actor, i).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Files {
        let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../trainer/fixtures/model");
        ImportIn::from_dir(&d).unwrap().files().unwrap()
    }

    fn expected_hash() -> String {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../trainer/fixtures/expected_hash.txt");
        std::fs::read_to_string(p).unwrap().trim().to_string()
    }

    fn names(root: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(root)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn staging_keeps_the_exact_bytes_under_the_imports_hash() {
        let root = tempfile::tempdir().unwrap();
        let now = Utc::now();
        let f = fixture();
        let (s, new) = stage(root.path(), &f, "owner", now).unwrap();
        assert!(new);
        assert_eq!(s.hash, expected_hash());
        assert_eq!(s.kind.as_deref(), Some("gbdt"));
        assert_eq!(
            s.registry_hash.as_deref(),
            Some(registry::hash_hex().as_str())
        );
        assert_eq!(s.size, f.size() as u64);
        assert_eq!(s.staged_by.as_deref(), Some("owner"));
        assert_eq!(load(root.path(), &s.hash).unwrap(), f);
        assert_eq!(names(root.path()), vec![s.hash.clone()], "no leftovers");
        // Again, later: nothing changes, not even the time.
        let (again, new) = stage(root.path(), &f, "owner", now + Duration::hours(1)).unwrap();
        assert!(!new);
        assert_eq!(again, s);
        assert_eq!(list(root.path(), now), vec![s.clone()]);
        assert_eq!(resolve(root.path(), &s.hash[..10]).unwrap(), s.hash);
        assert!(matches!(
            resolve(root.path(), "../../etc"),
            Err(ServiceError::BadRequest(_))
        ));
        assert!(matches!(
            resolve(root.path(), "00000000"),
            Err(ServiceError::NotFound(_))
        ));
    }

    #[test]
    fn a_bad_artifact_is_refused_and_leaves_nothing() {
        let root = tempfile::tempdir().unwrap();
        let mut f = fixture();
        f.model = Some(b"junk".to_vec());
        assert!(matches!(
            stage(root.path(), &f, "owner", Utc::now()),
            Err(ServiceError::BadRequest(_))
        ));
        assert!(names(root.path()).is_empty());
    }

    #[test]
    fn a_changed_file_is_refused_and_a_damaged_copy_is_restaged() {
        let root = tempfile::tempdir().unwrap();
        let now = Utc::now();
        let f = fixture();
        let (s, _) = stage(root.path(), &f, "owner", now).unwrap();
        let p = root.path().join(&s.hash).join(artifact::TEST_VECTORS_FILE);
        let mut b = std::fs::read(&p).unwrap();
        b.push(b'\n');
        std::fs::write(&p, &b).unwrap();
        let e = match load(root.path(), &s.hash) {
            Err(ServiceError::BadRequest(e)) => e,
            other => panic!("{other:?}"),
        };
        assert!(e.contains("changed on disk after it was staged"), "{e}");
        // Staging the original files again repairs it.
        let (_, new) = stage(root.path(), &f, "owner", now).unwrap();
        assert!(new);
        assert_eq!(load(root.path(), &s.hash).unwrap(), f);
    }

    #[test]
    fn entries_expire_after_seven_days() {
        let root = tempfile::tempdir().unwrap();
        let t0 = Utc::now();
        let (s, _) = stage(root.path(), &fixture(), "owner", t0).unwrap();
        let stray = root.path().join(".stage-x");
        std::fs::create_dir(&stray).unwrap();
        assert_eq!(
            prune(
                root.path(),
                t0 + Duration::days(KEEP_DAYS) - Duration::minutes(1)
            ),
            Vec::<String>::new()
        );
        assert_eq!(list(root.path(), t0 + Duration::days(6)).len(), 1);
        assert_eq!(
            prune(
                root.path(),
                t0 + Duration::days(KEEP_DAYS) + Duration::minutes(1)
            ),
            vec![s.hash]
        );
        // A leftover without a record goes by its folder's time.
        assert!(!stray.exists());
        assert!(names(root.path()).is_empty());
        // No staging area at all is an empty list.
        assert!(list(&root.path().join("none"), t0).is_empty());
    }
}
