//! Durable jobs: long-running work with an id that survives restarts.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Job {
    pub id: Uuid,
    pub kind: String,
    pub status: String,
    pub params: serde_json::Value,
    pub progress: Option<String>,
    pub result: Option<serde_json::Value>,
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

pub async fn create(pg: &PgPool, kind: &str, params: serde_json::Value) -> anyhow::Result<Uuid> {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO jobs (id, kind, status, params) VALUES ($1, $2, 'queued', $3)")
        .bind(id)
        .bind(kind)
        .bind(params)
        .execute(pg)
        .await?;
    Ok(id)
}

pub async fn start(pg: &PgPool, id: Uuid) -> anyhow::Result<()> {
    sqlx::query("UPDATE jobs SET status = 'running', started_at = now() WHERE id = $1")
        .bind(id)
        .execute(pg)
        .await?;
    Ok(())
}

pub async fn progress(pg: &PgPool, id: Uuid, text: &str) -> anyhow::Result<()> {
    sqlx::query("UPDATE jobs SET progress = $2 WHERE id = $1")
        .bind(id)
        .bind(text)
        .execute(pg)
        .await?;
    Ok(())
}

pub async fn finish(
    pg: &PgPool,
    id: Uuid,
    result: Result<serde_json::Value, String>,
) -> anyhow::Result<()> {
    match result {
        Ok(v) => {
            sqlx::query(
                "UPDATE jobs SET status = 'done', result = $2, finished_at = now() WHERE id = $1 AND status = 'running'",
            )
            .bind(id)
            .bind(v)
            .execute(pg)
            .await?
        }
        Err(e) => {
            sqlx::query(
                "UPDATE jobs SET status = 'failed', error = $2, finished_at = now() WHERE id = $1 AND status = 'running'",
            )
            .bind(id)
            .bind(e)
            .execute(pg)
            .await?
        }
    };
    Ok(())
}

/// Whether the job was cancelled (checked by the worker between steps).
pub async fn cancelled(pg: &PgPool, id: Uuid) -> anyhow::Result<bool> {
    let (s,): (String,) = sqlx::query_as("SELECT status FROM jobs WHERE id = $1")
        .bind(id)
        .fetch_one(pg)
        .await?;
    Ok(s == "cancelled")
}

pub async fn cancel(pg: &PgPool, id: Uuid) -> anyhow::Result<bool> {
    let r = sqlx::query("UPDATE jobs SET status = 'cancelled', finished_at = now() WHERE id = $1 AND status IN ('queued','running')")
        .bind(id)
        .execute(pg)
        .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn get(pg: &PgPool, id: Uuid) -> anyhow::Result<Option<Job>> {
    Ok(sqlx::query_as("SELECT * FROM jobs WHERE id = $1")
        .bind(id)
        .fetch_optional(pg)
        .await?)
}

pub async fn list(pg: &PgPool, limit: i64) -> anyhow::Result<Vec<Job>> {
    Ok(
        sqlx::query_as("SELECT * FROM jobs ORDER BY created_at DESC LIMIT $1")
            .bind(limit)
            .fetch_all(pg)
            .await?,
    )
}

/// Jobs left running by a previous process are marked failed at startup.
pub async fn fail_orphans(pg: &PgPool) -> anyhow::Result<u64> {
    let r = sqlx::query("UPDATE jobs SET status = 'failed', error = 'interrupted by restart', finished_at = now() WHERE status IN ('queued','running')")
        .execute(pg)
        .await?;
    Ok(r.rows_affected())
}
