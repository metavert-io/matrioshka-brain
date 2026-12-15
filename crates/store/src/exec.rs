//! Policies and the engine's journal.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgPool, Row};

#[derive(Debug, Clone, Serialize)]
pub struct PolicyRow {
    pub name: String,
    pub version: i32,
    pub hash: String,
    pub body: Value,
    pub loaded_at: DateTime<Utc>,
    /// The owner's intent for the name: the version to run and its state.
    pub intent_hash: Option<String>,
    pub intent_state: Option<String>,
    pub intent_reason: Option<String>,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Stores a policy version (idempotent on its hash) and makes it the one to
/// run, active.
pub async fn put_policy(
    pg: &PgPool,
    name: &str,
    version: i32,
    hash: &[u8; 32],
    body: &Value,
) -> anyhow::Result<()> {
    let mut tx = pg.begin().await?;
    sqlx::query(
        "INSERT INTO policies (name, version, hash, body) VALUES ($1, $2, $3, $4)
         ON CONFLICT (hash) DO NOTHING",
    )
    .bind(name)
    .bind(version)
    .bind(&hash[..])
    .bind(body)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO policy_intent (name, hash, state, reason) VALUES ($1, $2, 'active', 'loaded')
         ON CONFLICT (name) DO UPDATE SET hash = EXCLUDED.hash, state = 'active',
           reason = 'loaded', updated_at = now()",
    )
    .bind(name)
    .bind(&hash[..])
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The hash stored for a policy version, if that version exists.
pub async fn version_hash(
    pg: &PgPool,
    name: &str,
    version: i32,
) -> anyhow::Result<Option<Vec<u8>>> {
    Ok(
        sqlx::query_scalar("SELECT hash FROM policies WHERE name = $1 AND version = $2")
            .bind(name)
            .bind(version)
            .fetch_optional(pg)
            .await?,
    )
}

/// Records the owner's wish for a policy name. False if unknown.
pub async fn set_intent(
    pg: &PgPool,
    name: &str,
    state: &str,
    reason: &str,
) -> anyhow::Result<bool> {
    let r = sqlx::query(
        "UPDATE policy_intent SET state = $2, reason = $3, updated_at = now() WHERE name = $1",
    )
    .bind(name)
    .bind(state)
    .bind(reason)
    .execute(pg)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// The latest version of each policy name, with the owner's intent.
pub async fn policies(pg: &PgPool) -> anyhow::Result<Vec<PolicyRow>> {
    let rows = sqlx::query(
        "SELECT DISTINCT ON (p.name) p.name, p.version, p.hash, p.body, p.loaded_at,
                i.hash AS ih, i.state, i.reason
         FROM policies p LEFT JOIN policy_intent i ON i.name = p.name
         ORDER BY p.name, p.version DESC",
    )
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| PolicyRow {
            name: r.get("name"),
            version: r.get("version"),
            hash: hex(&r.get::<Vec<u8>, _>("hash")),
            body: r.get("body"),
            loaded_at: r.get("loaded_at"),
            intent_hash: r.get::<Option<Vec<u8>>, _>("ih").map(|h| hex(&h)),
            intent_state: r.get("state"),
            intent_reason: r.get("reason"),
        })
        .collect())
}

/// The policy body for a hash.
pub async fn policy_by_hash(pg: &PgPool, hash: &[u8]) -> anyhow::Result<Option<Value>> {
    Ok(
        sqlx::query_scalar("SELECT body FROM policies WHERE hash = $1")
            .bind(hash)
            .fetch_optional(pg)
            .await?,
    )
}

/// Policies the owner wants loaded (active or suspended), as (state, body).
pub async fn wanted(pg: &PgPool) -> anyhow::Result<Vec<(String, Value)>> {
    let rows = sqlx::query(
        "SELECT i.state, p.body FROM policy_intent i JOIN policies p ON p.hash = i.hash
         WHERE i.state <> 'removed' ORDER BY i.name",
    )
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.get("state"), r.get("body")))
        .collect())
}

pub struct JournalRow {
    pub seq: i64,
    pub kind: &'static str,
    pub at: DateTime<Utc>,
    pub policy: Option<String>,
    pub instrument: Option<i32>,
    pub record: Value,
    /// The journal frame's payload, byte for byte (what an anchor commits
    /// to; `None` leaves the row out of anchoring).
    pub raw: Option<Vec<u8>>,
}

pub async fn insert_journal(pg: &PgPool, rows: &[JournalRow]) -> anyhow::Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let seq: Vec<i64> = rows.iter().map(|r| r.seq).collect();
    let kind: Vec<&str> = rows.iter().map(|r| r.kind).collect();
    let at: Vec<DateTime<Utc>> = rows.iter().map(|r| r.at).collect();
    let policy: Vec<Option<String>> = rows.iter().map(|r| r.policy.clone()).collect();
    let inst: Vec<Option<i32>> = rows.iter().map(|r| r.instrument).collect();
    let rec: Vec<Value> = rows.iter().map(|r| r.record.clone()).collect();
    let raw: Vec<Option<Vec<u8>>> = rows.iter().map(|r| r.raw.clone()).collect();
    sqlx::query(
        "INSERT INTO journal (seq, kind, at, policy, instrument, record, raw)
         SELECT * FROM UNNEST($1::int8[], $2::text[], $3::timestamptz[], $4::text[], $5::int4[], $6::jsonb[], $7::bytea[])
         ON CONFLICT (seq) DO NOTHING",
    )
    .bind(&seq)
    .bind(&kind)
    .bind(&at)
    .bind(&policy)
    .bind(&inst)
    .bind(&rec)
    .bind(&raw)
    .execute(pg)
    .await?;
    Ok(())
}

/// The highest journal seq stored (0 if none).
pub async fn journal_last_seq(pg: &PgPool) -> anyhow::Result<i64> {
    Ok(
        sqlx::query_scalar::<_, Option<i64>>("SELECT max(seq) FROM journal")
            .fetch_one(pg)
            .await?
            .unwrap_or(0),
    )
}

/// The latest time the engine journaled the kill switch turning on, as
/// (journal seq, when); `None` if it never has.
pub async fn last_kill_on(pg: &PgPool) -> anyhow::Result<Option<(i64, DateTime<Utc>)>> {
    Ok(sqlx::query_as::<_, (i64, DateTime<Utc>)>(
        "SELECT seq, at FROM journal
         WHERE kind = 'kill' AND (record->>'engaged')::boolean
         ORDER BY seq DESC LIMIT 1",
    )
    .fetch_optional(pg)
    .await?)
}

#[derive(Debug, Clone, Serialize)]
pub struct JournalEntry {
    pub seq: i64,
    pub kind: String,
    pub at: DateTime<Utc>,
    pub policy: Option<String>,
    pub instrument: Option<i32>,
    pub record: Value,
}

/// Recent journal entries, newest first; `kinds` empty = all.
pub async fn journal_recent(
    pg: &PgPool,
    kinds: &[&str],
    policy: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<JournalEntry>> {
    let kinds: Vec<String> = kinds.iter().map(|s| s.to_string()).collect();
    let rows = sqlx::query(
        "SELECT seq, kind, at, policy, instrument, record FROM journal
         WHERE (cardinality($1::text[]) = 0 OR kind = ANY($1))
           AND ($2::text IS NULL OR policy = $2)
         ORDER BY seq DESC LIMIT $3",
    )
    .bind(&kinds)
    .bind(policy)
    .bind(limit)
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| JournalEntry {
            seq: r.get("seq"),
            kind: r.get("kind"),
            at: r.get("at"),
            policy: r.get("policy"),
            instrument: r.get("instrument"),
            record: r.get("record"),
        })
        .collect())
}

/// Recent fills, newest first, each with the intent it filled.
pub async fn fills_with_intents(
    pg: &PgPool,
    limit: i64,
) -> anyhow::Result<Vec<(JournalEntry, Option<Value>)>> {
    let rows = sqlx::query(
        "SELECT f.seq, f.kind, f.at, f.policy, f.instrument, f.record, i.record AS intent
         FROM journal f
         LEFT JOIN journal i ON i.kind = 'intent'
           AND (i.record->>'id')::bigint = (f.record->>'intent')::bigint
         WHERE f.kind = 'fill' ORDER BY f.seq DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            (
                JournalEntry {
                    seq: r.get("seq"),
                    kind: r.get("kind"),
                    at: r.get("at"),
                    policy: r.get("policy"),
                    instrument: r.get("instrument"),
                    record: r.get("record"),
                },
                r.get("intent"),
            )
        })
        .collect())
}

/// Refusals by check since `since`.
pub async fn refusal_counts(
    pg: &PgPool,
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<(String, i64)>> {
    let rows = sqlx::query(
        "SELECT record->>'check' AS c, count(*) AS n FROM journal
         WHERE kind = 'refusal' AND at >= $1 GROUP BY 1 ORDER BY 2 DESC",
    )
    .bind(since)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(|r| (r.get("c"), r.get("n"))).collect())
}

/// Open paper positions: filled entries with no outcome yet, as
/// (intent record, fill record).
pub async fn open_positions(pg: &PgPool) -> anyhow::Result<Vec<(Value, Value)>> {
    let rows = sqlx::query(
        "SELECT i.record AS intent, f.record AS fill FROM journal i
         JOIN journal f ON f.kind = 'fill'
           AND (f.record->>'intent')::bigint = (i.record->>'id')::bigint
           AND (f.record->>'ok')::boolean
         WHERE i.kind = 'intent' AND i.record->>'side' = 'buy'
           AND NOT EXISTS (SELECT 1 FROM journal o WHERE o.kind = 'outcome'
                           AND o.record->>'position' = i.record->>'position')
         ORDER BY i.seq DESC LIMIT 100",
    )
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.get("intent"), r.get("fill")))
        .collect())
}

/// Realized paper P&L in lamports since `since`: (sum, trades, wins).
pub async fn pnl_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<(i64, i64, i64)> {
    let r = sqlx::query(
        "SELECT COALESCE(sum((record->>'pnl_quote')::bigint), 0)::int8 AS pnl, count(*) AS n,
                count(*) FILTER (WHERE (record->>'pnl_quote')::bigint > 0) AS w
         FROM journal WHERE kind = 'outcome' AND at >= $1",
    )
    .bind(since)
    .fetch_one(pg)
    .await?;
    Ok((r.get("pnl"), r.get("n"), r.get("w")))
}

/// The policy and pool of an intent, by its id.
pub async fn intent_owner(pg: &PgPool, intent: i64) -> anyhow::Result<Option<(String, i32)>> {
    let r = sqlx::query(
        "SELECT policy, instrument FROM journal
         WHERE kind = 'intent' AND (record->>'id')::bigint = $1 LIMIT 1",
    )
    .bind(intent)
    .fetch_optional(pg)
    .await?;
    Ok(r.and_then(|r| {
        let p: Option<String> = r.get("policy");
        let i: Option<i32> = r.get("instrument");
        p.zip(i)
    }))
}
