//! The owner's built-in chat (migration 0070): conversations, their
//! messages (Messages API content blocks, kept exactly as sent or received)
//! and one row of usage and cost per model call.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Conversation {
    pub id: i64,
    pub title: String,
    pub scope: String,
    pub model: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// What its model calls cost, all told (USD).
    pub cost_usd: f64,
}

const CONV_COLS: &str = "c.id, c.title, c.scope, c.model, c.created_at, c.updated_at,
    COALESCE((SELECT sum(cost_usd) FROM chat_calls k WHERE k.conversation_id = c.id), 0)::float8 AS cost_usd";

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Message {
    pub seq: i32,
    pub role: String,
    pub content: Value,
    pub call_id: Option<i64>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Default, Serialize, sqlx::FromRow)]
pub struct Call {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub model: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_write_tokens: i64,
    pub cache_read_tokens: i64,
    pub cost_usd: f64,
    pub stop_reason: Option<String>,
}

/// One call's token counts, as the API reported them so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Usage {
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_write_tokens: i64,
    pub cache_read_tokens: i64,
}

pub async fn create(pg: &PgPool, title: &str, scope: &str, model: &str) -> anyhow::Result<i64> {
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO chat_conversations (title, scope, model) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(title)
    .bind(scope)
    .bind(model)
    .fetch_one(pg)
    .await?;
    Ok(id)
}

pub async fn get(pg: &PgPool, id: i64) -> anyhow::Result<Option<Conversation>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CONV_COLS} FROM chat_conversations c WHERE c.id = $1"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// Conversations, most recently active first.
pub async fn list(pg: &PgPool, limit: i64) -> anyhow::Result<Vec<Conversation>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CONV_COLS} FROM chat_conversations c ORDER BY c.updated_at DESC, c.id DESC LIMIT $1"
    )))
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

pub async fn set_title(pg: &PgPool, id: i64, title: &str) -> anyhow::Result<()> {
    sqlx::query("UPDATE chat_conversations SET title = $2 WHERE id = $1 AND title = ''")
        .bind(id)
        .bind(title)
        .execute(pg)
        .await?;
    Ok(())
}

pub async fn messages(pg: &PgPool, id: i64) -> anyhow::Result<Vec<Message>> {
    Ok(sqlx::query_as(
        "SELECT seq, role, content, call_id, created_at FROM chat_messages
         WHERE conversation_id = $1 ORDER BY seq",
    )
    .bind(id)
    .fetch_all(pg)
    .await?)
}

/// Appends a message (the next sequence number) and marks the
/// conversation active. Returns its sequence number.
pub async fn append(
    pg: &PgPool,
    id: i64,
    role: &str,
    content: &Value,
    call_id: Option<i64>,
) -> anyhow::Result<i32> {
    let mut tx = pg.begin().await?;
    // One writer per conversation at a time: the row lock orders appends.
    sqlx::query("UPDATE chat_conversations SET updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let (seq,): (i32,) = sqlx::query_as(
        "INSERT INTO chat_messages (conversation_id, seq, role, content, call_id)
         VALUES ($1, COALESCE((SELECT max(seq) + 1 FROM chat_messages WHERE conversation_id = $1), 0), $2, $3, $4)
         RETURNING seq",
    )
    .bind(id)
    .bind(role)
    .bind(content)
    .bind(call_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(seq)
}

/// Records a model call as it starts (its usage is updated as the stream
/// reports it, so a call cut off part way still counts towards the cap).
pub async fn call_start(pg: &PgPool, conversation: i64, model: &str) -> anyhow::Result<i64> {
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO chat_calls (conversation_id, model) VALUES ($1, $2) RETURNING id",
    )
    .bind(conversation)
    .bind(model)
    .fetch_one(pg)
    .await?;
    Ok(id)
}

pub async fn call_update(
    pg: &PgPool,
    id: i64,
    model: &str,
    u: &Usage,
    cost_usd: f64,
    stop_reason: Option<&str>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE chat_calls SET model = $2, input_tokens = $3, output_tokens = $4,
           cache_write_tokens = $5, cache_read_tokens = $6, cost_usd = $7,
           stop_reason = COALESCE($8, stop_reason)
         WHERE id = $1",
    )
    .bind(id)
    .bind(model)
    .bind(u.input_tokens)
    .bind(u.output_tokens)
    .bind(u.cache_write_tokens)
    .bind(u.cache_read_tokens)
    .bind(cost_usd)
    .bind(stop_reason)
    .execute(pg)
    .await?;
    Ok(())
}

pub async fn calls(pg: &PgPool, conversation: i64) -> anyhow::Result<Vec<Call>> {
    Ok(sqlx::query_as(
        "SELECT id, at, model, input_tokens, output_tokens, cache_write_tokens, cache_read_tokens,
                cost_usd, stop_reason
         FROM chat_calls WHERE conversation_id = $1 ORDER BY id",
    )
    .bind(conversation)
    .fetch_all(pg)
    .await?)
}

/// What every conversation's model calls have cost since 00:00 UTC today.
pub async fn spent_today(pg: &PgPool) -> anyhow::Result<f64> {
    let (v,): (f64,) = sqlx::query_as(
        "SELECT COALESCE(sum(cost_usd), 0)::float8 FROM chat_calls
         WHERE at >= date_trunc('day', now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'",
    )
    .fetch_one(pg)
    .await?;
    Ok(v)
}

/// What a conversation wrote into the brain's memory: memos, claims and
/// proposals carry its session (`chat:<id>`); agenda items it claimed or
/// closed name its caller (`agent:chat.<id>`).
pub async fn links(pg: &PgPool, session: &str, who: &str) -> anyhow::Result<Value> {
    let memos: Vec<(i64, String, String, bool)> = sqlx::query_as(
        "SELECT id, subject, title, grounded FROM memos WHERE session = $1 ORDER BY id",
    )
    .bind(session)
    .fetch_all(pg)
    .await?;
    let claims: Vec<(i64, String, String)> =
        sqlx::query_as("SELECT id, subject, key FROM claims WHERE session = $1 ORDER BY id")
            .bind(session)
            .fetch_all(pg)
            .await?;
    let proposals: Vec<(i64, String, bool)> = sqlx::query_as(
        "SELECT id, policy_name, accepted FROM proposals WHERE session = $1 ORDER BY id",
    )
    .bind(session)
    .fetch_all(pg)
    .await?;
    let agenda: Vec<(i64, String, String, String)> = sqlx::query_as(
        "SELECT id, subject, kind, state FROM agenda WHERE claimed_by = $1 OR done_by = $1 ORDER BY id",
    )
    .bind(who)
    .fetch_all(pg)
    .await?;
    Ok(serde_json::json!({
        "memos": memos.into_iter().map(|(id, subject, title, grounded)|
            serde_json::json!({"id": id, "subject": subject, "title": title, "grounded": grounded})).collect::<Vec<_>>(),
        "claims": claims.into_iter().map(|(id, subject, key)|
            serde_json::json!({"id": id, "subject": subject, "key": key})).collect::<Vec<_>>(),
        "proposals": proposals.into_iter().map(|(id, name, accepted)|
            serde_json::json!({"id": id, "policy": name, "accepted": accepted})).collect::<Vec<_>>(),
        "agenda": agenda.into_iter().map(|(id, subject, kind, state)|
            serde_json::json!({"id": id, "subject": subject, "kind": kind, "state": state})).collect::<Vec<_>>(),
    }))
}
