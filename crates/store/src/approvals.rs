//! Phase 7 (7.2) persistence: the approvals queue (`approvals`). A row is
//! its own audit trail; the table's trigger keeps what was asked and by
//! whom fixed, lets a decision be made once and refuses deletes.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

#[derive(Clone, Debug, Serialize, sqlx::FromRow, PartialEq)]
pub struct Approval {
    pub id: i64,
    pub action: String,
    pub request: Value,
    pub summary: String,
    pub requested_by: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub status: String,
    pub decided_by: Option<String>,
    pub decided_at: Option<DateTime<Utc>>,
    pub reason: Option<String>,
    pub outcome: Option<Value>,
    pub done_at: Option<DateTime<Utc>>,
}

const COLS: &str = "id, action, request, summary, requested_by, created_at, expires_at, status, \
                    decided_by, decided_at, reason, outcome, done_at";

pub async fn insert(
    pg: &PgPool,
    action: &str,
    request: &Value,
    summary: &str,
    requested_by: &str,
    expires_at: DateTime<Utc>,
) -> anyhow::Result<Approval> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO approvals (action, request, summary, requested_by, expires_at)
         VALUES ($1, $2, $3, $4, $5) RETURNING {COLS}"
    )))
    .bind(action)
    .bind(request)
    .bind(summary)
    .bind(requested_by)
    .bind(expires_at)
    .fetch_one(pg)
    .await?)
}

/// Marks pending requests past their expiry as expired.
pub async fn expire(pg: &PgPool) -> anyhow::Result<u64> {
    let r = sqlx::query(
        "UPDATE approvals SET status = 'expired', done_at = now()
         WHERE status = 'pending' AND expires_at <= now()",
    )
    .execute(pg)
    .await?;
    Ok(r.rows_affected())
}

pub async fn get(pg: &PgPool, id: i64) -> anyhow::Result<Option<Approval>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM approvals WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// Requests, newest first: pending only unless `all`; only `requested_by`'s
/// when given.
pub async fn list(
    pg: &PgPool,
    all: bool,
    requested_by: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<Approval>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM approvals
         WHERE ($1 OR status = 'pending') AND ($2::text IS NULL OR requested_by = $2)
         ORDER BY id DESC LIMIT $3"
    )))
    .bind(all)
    .bind(requested_by)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Takes the decision on a pending, unexpired request: `approved` or
/// `declined`. `None` when it isn't pending any more (or has expired), so
/// two decisions can't both act.
pub async fn decide(
    pg: &PgPool,
    id: i64,
    status: &str,
    by: &str,
    reason: Option<&str>,
) -> anyhow::Result<Option<Approval>> {
    anyhow::ensure!(
        matches!(status, "approved" | "declined"),
        "unknown decision {status}"
    );
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE approvals SET status = $2, decided_by = $3, decided_at = now(), reason = $4,
           done_at = CASE WHEN $2 = 'declined' THEN now() END
         WHERE id = $1 AND status = 'pending' AND expires_at > now()
         RETURNING {COLS}"
    )))
    .bind(id)
    .bind(status)
    .bind(by)
    .bind(reason)
    .fetch_optional(pg)
    .await?)
}

/// Records what an approved request did (`failed` when its re-check
/// refused it or the action failed).
pub async fn finish(
    pg: &PgPool,
    id: i64,
    failed: bool,
    outcome: &Value,
) -> anyhow::Result<Approval> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE approvals SET status = CASE WHEN $2 THEN 'failed' ELSE status END,
           outcome = $3, done_at = now()
         WHERE id = $1 AND status = 'approved' AND outcome IS NULL
         RETURNING {COLS}"
    )))
    .bind(id)
    .bind(failed)
    .bind(outcome)
    .fetch_one(pg)
    .await?)
}
