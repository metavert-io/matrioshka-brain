//! Phase 5 (5.14) persistence: the model registry. Each imported artifact
//! has a row (by its content hash) and a stage; every stage change is
//! appended to `model_stages` with its author and reason, in the same
//! transaction as the change.
//!
//! Stages: `candidate` (imported) → `trial` (entered in the paper
//! tournament) → `promoted` (the owner's choice), and `retired` from any of
//! them. The artifact files themselves live in the models directory, where
//! the engine loads them; the engine never reads these tables.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

pub const STAGES: &[&str] = &["candidate", "trial", "promoted", "retired"];

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct ModelRow {
    pub hash: String,
    pub name: String,
    pub format: String,
    pub stage: String,
    pub manifest: Value,
    pub registry_hash: String,
    pub imported_at: DateTime<Utc>,
    pub author: String,
    pub stage_at: DateTime<Utc>,
}

const COLS: &str =
    "hash, name, format, stage, manifest, registry_hash, imported_at, author, stage_at";

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct StageChange {
    pub id: i64,
    pub hash: String,
    pub from_stage: Option<String>,
    pub to_stage: String,
    pub author: String,
    pub reason: String,
    pub at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct NewModel {
    pub hash: String,
    pub name: String,
    pub format: String,
    pub manifest: Value,
    pub registry_hash: String,
    pub author: String,
}

/// Registers an imported model as a candidate and journals the import.
/// Idempotent: a hash already registered is left exactly as it is (stage,
/// author, history) and returned with `false`.
pub async fn insert(pg: &PgPool, m: &NewModel) -> anyhow::Result<(ModelRow, bool)> {
    let mut tx = pg.begin().await?;
    let row: Option<ModelRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO models (hash, name, format, stage, manifest, registry_hash, author)
         VALUES ($1, $2, $3, 'candidate', $4, $5, $6)
         ON CONFLICT (hash) DO NOTHING RETURNING {COLS}"
    )))
    .bind(&m.hash)
    .bind(&m.name)
    .bind(&m.format)
    .bind(&m.manifest)
    .bind(&m.registry_hash)
    .bind(&m.author)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        tx.rollback().await?;
        let row = get(pg, &m.hash)
            .await?
            .ok_or_else(|| anyhow::anyhow!("model {} vanished", m.hash))?;
        return Ok((row, false));
    };
    sqlx::query(
        "INSERT INTO model_stages (hash, from_stage, to_stage, author, reason)
         VALUES ($1, NULL, 'candidate', $2, 'imported')",
    )
    .bind(&m.hash)
    .bind(&m.author)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((row, true))
}

pub async fn get(pg: &PgPool, hash: &str) -> anyhow::Result<Option<ModelRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM models WHERE hash = $1"
    )))
    .bind(hash)
    .fetch_optional(pg)
    .await?)
}

/// The models whose hash starts with `prefix` (lower-case hex), at most
/// `limit`: callers accept a unique prefix of a hash.
pub async fn by_prefix(pg: &PgPool, prefix: &str, limit: i64) -> anyhow::Result<Vec<ModelRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM models WHERE starts_with(hash, $1) ORDER BY hash LIMIT $2"
    )))
    .bind(prefix)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Models, newest stage change first; `stage` filters.
pub async fn list(pg: &PgPool, stage: Option<&str>, limit: i64) -> anyhow::Result<Vec<ModelRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM models WHERE $1::text IS NULL OR stage = $1
         ORDER BY stage_at DESC, hash LIMIT $2"
    )))
    .bind(stage)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

pub async fn count_in_stage(pg: &PgPool, stage: &str) -> anyhow::Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM models WHERE stage = $1")
            .bind(stage)
            .fetch_one(pg)
            .await?,
    )
}

/// Moves a model to `to` if its stage is one of `from`, journaling the
/// change with its author and reason in the same transaction. `None` when
/// the model is not in one of `from` (or doesn't exist): nothing changes.
pub async fn set_stage(
    pg: &PgPool,
    hash: &str,
    from: &[&str],
    to: &str,
    author: &str,
    reason: &str,
) -> anyhow::Result<Option<ModelRow>> {
    anyhow::ensure!(STAGES.contains(&to), "unknown stage {to}");
    let from: Vec<String> = from.iter().map(|s| s.to_string()).collect();
    let mut tx = pg.begin().await?;
    let prev: Option<(String,)> =
        sqlx::query_as("SELECT stage FROM models WHERE hash = $1 FOR UPDATE")
            .bind(hash)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((prev,)) = prev.filter(|(s,)| from.contains(s)) else {
        tx.rollback().await?;
        return Ok(None);
    };
    let row: ModelRow = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE models SET stage = $2, stage_at = now() WHERE hash = $1 RETURNING {COLS}"
    )))
    .bind(hash)
    .bind(to)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO model_stages (hash, from_stage, to_stage, author, reason)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(hash)
    .bind(&prev)
    .bind(to)
    .bind(author)
    .bind(reason)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(row))
}

/// A model's stage history, oldest first.
pub async fn history(pg: &PgPool, hash: &str) -> anyhow::Result<Vec<StageChange>> {
    Ok(sqlx::query_as(
        "SELECT id, hash, from_stage, to_stage, author, reason, at
         FROM model_stages WHERE hash = $1 ORDER BY id",
    )
    .bind(hash)
    .fetch_all(pg)
    .await?)
}

/// A policy whose current version (the one the owner's intent points at)
/// names a model.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct ModelPolicy {
    pub model: String,
    pub name: String,
    pub version: i32,
    pub hash: String,
    pub state: String,
    pub reason: String,
    pub expires_at: Option<i64>,
    pub loaded_at: DateTime<Utc>,
}

/// The current policies that use any of `models`.
pub async fn policies_using(pg: &PgPool, models: &[String]) -> anyhow::Result<Vec<ModelPolicy>> {
    Ok(sqlx::query_as(
        "SELECT p.body->>'model' AS model, i.name, p.version, encode(i.hash, 'hex') AS hash,
                i.state, i.reason, (p.body->>'expires_at')::bigint AS expires_at, p.loaded_at
         FROM policy_intent i JOIN policies p ON p.hash = i.hash
         WHERE p.body->>'model' = ANY($1)
         ORDER BY p.loaded_at DESC, i.name",
    )
    .bind(models)
    .fetch_all(pg)
    .await?)
}
