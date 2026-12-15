//! Phase 4 persistence: discovery candidates, screens, attention changes,
//! claims (the knowledge store), agent keys, the agenda, memos, owner
//! settings and policy proposals.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

// ---- candidates ----

/// A pool discovery found, with why.
#[derive(Clone, Debug)]
pub struct NewCandidate {
    pub pool: String,
    pub mint: String,
    pub found_by: String,
    pub evidence: Value,
}

/// Records candidates; a pool found again gains the new reason. Returns how
/// many pools were new.
pub async fn add_candidates(pg: &PgPool, c: &[NewCandidate]) -> anyhow::Result<u64> {
    let mut new = 0;
    for x in c {
        let r = sqlx::query(
            "INSERT INTO candidates (pool, mint, found_by, evidence) VALUES ($1, $2, ARRAY[$3], $4)
             ON CONFLICT (pool) DO UPDATE SET
               found_by = CASE WHEN $3 = ANY(candidates.found_by) THEN candidates.found_by
                               ELSE candidates.found_by || $3 END,
               evidence = CASE WHEN $3 = ANY(candidates.found_by) THEN candidates.evidence
                               ELSE candidates.evidence || $4 END
             RETURNING (xmax = 0) AS inserted",
        )
        .bind(&x.pool)
        .bind(&x.mint)
        .bind(&x.found_by)
        .bind(&x.evidence)
        .fetch_one(pg)
        .await?;
        let inserted: bool = sqlx::Row::get(&r, "inserted");
        new += inserted as u64;
    }
    Ok(new)
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Candidate {
    pub pool: String,
    pub mint: String,
    pub found_at: DateTime<Utc>,
    pub found_by: Vec<String>,
    pub evidence: Value,
    pub screened_at: Option<DateTime<Utc>>,
}

/// Pools to screen: never screened first (oldest first), then screens older
/// than `rescreen_s` for pools in the given tiers.
pub async fn to_screen(
    pg: &PgPool,
    tiers: &[&str],
    rescreen_s: i64,
    limit: i64,
) -> anyhow::Result<Vec<(String, String)>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "(SELECT pool, mint FROM candidates WHERE screened_at IS NULL ORDER BY found_at LIMIT $3)
         UNION ALL
         (SELECT c.pool, c.mint FROM candidates c JOIN pools p ON p.address = c.pool
          WHERE c.screened_at < now() - make_interval(secs => $2) AND p.tier = ANY($1)
          ORDER BY c.screened_at LIMIT $3)
         LIMIT $3",
    )
    .bind(tiers)
    .bind(rescreen_s as f64)
    .bind(limit)
    .fetch_all(pg)
    .await?;
    Ok(rows)
}

pub async fn mark_screened(pg: &PgPool, pool: &str) -> anyhow::Result<()> {
    sqlx::query("UPDATE candidates SET screened_at = now() WHERE pool = $1")
        .bind(pool)
        .execute(pg)
        .await?;
    Ok(())
}

pub async fn candidates(pg: &PgPool, limit: i64) -> anyhow::Result<Vec<Candidate>> {
    Ok(sqlx::query_as(
        "SELECT pool, mint, found_at, found_by, evidence, screened_at FROM candidates
         ORDER BY found_at DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

// ---- screens ----

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Screen {
    pub id: i64,
    pub pool: String,
    pub mint: String,
    pub at: DateTime<Utc>,
    pub config_hash: String,
    pub pass: bool,
    pub rules: Value,
    pub facts: Value,
}

pub async fn insert_screen(
    pg: &PgPool,
    pool: &str,
    mint: &str,
    config_hash: &str,
    pass: bool,
    rules: &Value,
    facts: &Value,
) -> anyhow::Result<i64> {
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO screens (pool, mint, config_hash, pass, rules, facts) VALUES ($1,$2,$3,$4,$5,$6) RETURNING id",
    )
    .bind(pool)
    .bind(mint)
    .bind(config_hash)
    .bind(pass)
    .bind(rules)
    .bind(facts)
    .fetch_one(pg)
    .await?;
    Ok(id)
}

pub async fn latest_screen(pg: &PgPool, pool: &str) -> anyhow::Result<Option<Screen>> {
    Ok(sqlx::query_as(
        "SELECT id, pool, mint, at, config_hash, pass, rules, facts FROM screens
         WHERE pool = $1 ORDER BY at DESC, id DESC LIMIT 1",
    )
    .bind(pool)
    .fetch_optional(pg)
    .await?)
}

pub async fn screen(pg: &PgPool, id: i64) -> anyhow::Result<Option<Screen>> {
    Ok(sqlx::query_as(
        "SELECT id, pool, mint, at, config_hash, pass, rules, facts FROM screens WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// The latest screen of each pool screened within `hours`, newest first.
pub async fn recent_screens(
    pg: &PgPool,
    hours: i64,
    pass: Option<bool>,
    limit: i64,
) -> anyhow::Result<Vec<Screen>> {
    Ok(sqlx::query_as(
        "SELECT * FROM (
           SELECT DISTINCT ON (pool) id, pool, mint, at, config_hash, pass, rules, facts FROM screens
           WHERE at > now() - make_interval(hours => $1::int)
           ORDER BY pool, at DESC, id DESC) s
         WHERE $2::boolean IS NULL OR s.pass = $2
         ORDER BY at DESC LIMIT $3",
    )
    .bind(hours as i32)
    .bind(pass)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

// ---- attention ----

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct AttentionChange {
    pub at: DateTime<Utc>,
    pub pool: String,
    pub tier_from: String,
    pub tier_to: String,
    pub score: f64,
    pub reason: String,
}

pub async fn log_attention(
    pg: &PgPool,
    changes: &[(String, String, String, f64, String)],
) -> anyhow::Result<()> {
    for (pool, from, to, score, reason) in changes {
        sqlx::query(
            "INSERT INTO attention_log (pool, tier_from, tier_to, score, reason) VALUES ($1,$2,$3,$4,$5)",
        )
        .bind(pool)
        .bind(from)
        .bind(to)
        .bind(score)
        .bind(reason)
        .execute(pg)
        .await?;
    }
    Ok(())
}

pub async fn attention_recent(
    pg: &PgPool,
    pool: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<AttentionChange>> {
    Ok(sqlx::query_as(
        "SELECT at, pool, tier_from, tier_to, score, reason FROM attention_log
         WHERE $1::text IS NULL OR pool = $1 ORDER BY at DESC LIMIT $2",
    )
    .bind(pool)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

// ---- claims ----

#[derive(Clone, Debug)]
pub struct NewClaim {
    pub subject: String,
    pub key: String,
    pub kind: String,
    pub value: Value,
    pub valid_from: DateTime<Utc>,
    pub valid_to: Option<DateTime<Utc>>,
    pub confidence: f32,
    pub evidence: Value,
    pub author: String,
    pub session: Option<String>,
    pub model: Option<String>,
    pub source: String,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Claim {
    pub id: i64,
    pub subject: String,
    pub key: String,
    pub kind: String,
    pub value: Value,
    pub valid_from: DateTime<Utc>,
    pub valid_to: Option<DateTime<Utc>>,
    pub confidence: f32,
    pub evidence: Value,
    pub superseded_by: Option<i64>,
    pub author: String,
    pub session: Option<String>,
    pub model: Option<String>,
    pub source: String,
    pub created_at: DateTime<Utc>,
}

const CLAIM_COLS: &str = "c.id, c.subject, c.key, c.kind, c.value, c.valid_from, c.valid_to, c.confidence, c.evidence, c.superseded_by, c.author, c.session, c.model, c.source, c.created_at";

/// Writes a claim. The same author's current claim on the subject under the
/// same key (if any) is superseded by it from the new claim's `valid_from`
/// on; other authors' claims stand beside it. The old claim's
/// own validity is kept, so a view as of an earlier time still sees it.
pub async fn insert_claim(pg: &PgPool, c: &NewClaim) -> anyhow::Result<i64> {
    let mut tx = pg.begin().await?;
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO claims (subject, key, kind, value, valid_from, valid_to, confidence, evidence, author, session, model, source)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) RETURNING id",
    )
    .bind(&c.subject)
    .bind(&c.key)
    .bind(&c.kind)
    .bind(&c.value)
    .bind(c.valid_from)
    .bind(c.valid_to)
    .bind(c.confidence)
    .bind(&c.evidence)
    .bind(&c.author)
    .bind(&c.session)
    .bind(&c.model)
    .bind(&c.source)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE claims SET superseded_by = $1
         WHERE subject = $2 AND key = $3 AND author = $4 AND id <> $1 AND superseded_by IS NULL",
    )
    .bind(id)
    .bind(&c.subject)
    .bind(&c.key)
    .bind(&c.author)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// What was known about `subject` at `t`: claims written by then, valid at
/// `t`, and not superseded by a claim written by then. Nothing written after
/// `t` is visible (the same rule replay follows).
pub async fn claims_as_of(
    pg: &PgPool,
    subject: &str,
    key: Option<&str>,
    t: DateTime<Utc>,
) -> anyhow::Result<Vec<Claim>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CLAIM_COLS} FROM claims c
         LEFT JOIN claims s ON s.id = c.superseded_by
         WHERE c.subject = $1 AND ($2::text IS NULL OR c.key = $2)
           AND c.created_at <= $3 AND c.valid_from <= $3
           AND (c.valid_to IS NULL OR c.valid_to > $3)
           AND (s.id IS NULL OR s.created_at > $3 OR s.valid_from > $3)
         ORDER BY c.key, c.valid_from DESC"
    )))
    .bind(subject)
    .bind(key)
    .bind(t)
    .fetch_all(pg)
    .await?)
}

/// Claims by subject (and optionally author), newest first, history included.
pub async fn claims_history(
    pg: &PgPool,
    subject: Option<&str>,
    author: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<Claim>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CLAIM_COLS} FROM claims c
         WHERE ($1::text IS NULL OR c.subject = $1) AND ($2::text IS NULL OR c.author = $2)
         ORDER BY c.created_at DESC, c.id DESC LIMIT $3"
    )))
    .bind(subject)
    .bind(author)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

pub async fn claim(pg: &PgPool, id: i64) -> anyhow::Result<Option<Claim>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CLAIM_COLS} FROM claims c WHERE c.id = $1"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

// ---- agent keys ----

#[derive(Clone, Debug, Serialize, sqlx::FromRow, PartialEq, Eq)]
pub struct AgentKey {
    pub name: String,
    pub scopes: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
}

/// Creates (or re-keys) an agent key.
pub async fn create_key(
    pg: &PgPool,
    name: &str,
    token_hash: &[u8; 32],
    scopes: &[String],
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO agent_keys (name, token_hash, scopes) VALUES ($1, $2, $3)
         ON CONFLICT (name) DO UPDATE SET token_hash = EXCLUDED.token_hash, scopes = EXCLUDED.scopes,
           revoked_at = NULL, created_at = now(), last_used_at = NULL",
    )
    .bind(name)
    .bind(token_hash.as_slice())
    .bind(scopes)
    .execute(pg)
    .await?;
    Ok(())
}

pub async fn revoke_key(pg: &PgPool, name: &str) -> anyhow::Result<bool> {
    let r = sqlx::query(
        "UPDATE agent_keys SET revoked_at = now() WHERE name = $1 AND revoked_at IS NULL",
    )
    .bind(name)
    .execute(pg)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// The live key with this hash; marks it used.
pub async fn key_by_hash(pg: &PgPool, token_hash: &[u8; 32]) -> anyhow::Result<Option<AgentKey>> {
    Ok(sqlx::query_as(
        "UPDATE agent_keys SET last_used_at = now() WHERE token_hash = $1 AND revoked_at IS NULL
         RETURNING name, scopes, created_at, revoked_at, last_used_at",
    )
    .bind(token_hash.as_slice())
    .fetch_optional(pg)
    .await?)
}

pub async fn keys(pg: &PgPool) -> anyhow::Result<Vec<AgentKey>> {
    Ok(sqlx::query_as(
        "SELECT name, scopes, created_at, revoked_at, last_used_at FROM agent_keys ORDER BY name",
    )
    .fetch_all(pg)
    .await?)
}

// ---- agenda ----

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct AgendaItem {
    pub id: i64,
    pub subject: String,
    pub kind: String,
    pub reason: String,
    pub score: f64,
    pub evidence: Value,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub state: String,
    pub claimed_by: Option<String>,
    pub claimed_until: Option<DateTime<Utc>>,
    pub done_at: Option<DateTime<Utc>>,
    pub done_by: Option<String>,
    pub outcome: Option<Value>,
}

const AGENDA_COLS: &str = "id, subject, kind, reason, score, evidence, created_at, expires_at, state, claimed_by, claimed_until, done_at, done_by, outcome";

/// Adds an open item, or refreshes the open item for the same subject and
/// kind (its reason, score, evidence and expiry). Returns its id.
pub async fn agenda_put(
    pg: &PgPool,
    subject: &str,
    kind: &str,
    reason: &str,
    score: f64,
    evidence: &Value,
    ttl_s: i64,
) -> anyhow::Result<i64> {
    let (id,): (i64,) = sqlx::query_as(AGENDA_PUT)
        .bind(subject)
        .bind(kind)
        .bind(reason)
        .bind(score)
        .bind(evidence)
        .bind(ttl_s as f64)
        .fetch_one(pg)
        .await?;
    Ok(id)
}

const AGENDA_PUT: &str = "INSERT INTO agenda (subject, kind, reason, score, evidence, expires_at)
     VALUES ($1, $2, $3, $4, $5, now() + make_interval(secs => $6))
     ON CONFLICT (subject, kind) WHERE state = 'open' DO UPDATE SET
       reason = EXCLUDED.reason, score = EXCLUDED.score, evidence = EXCLUDED.evidence,
       expires_at = GREATEST(agenda.expires_at, EXCLUDED.expires_at)
     RETURNING id";

/// Serializes writers of one (subject, kind) until the transaction ends:
/// the agenda job's refresh and an agent closing the item.
const AGENDA_LOCK: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1 || '|' || $2, 0))";

/// The agenda job's put: like [`agenda_put`], unless an agent already
/// settled this exact event (same subject, kind and triggering evidence,
/// completed or dismissed). Returns the open item's id, or `None` when the
/// event stays closed. Atomic with [`agenda_close`], so an item closed
/// meanwhile isn't reopened as a duplicate.
pub async fn agenda_refresh(
    pg: &PgPool,
    subject: &str,
    kind: &str,
    reason: &str,
    score: f64,
    evidence: &Value,
    ttl_s: i64,
) -> anyhow::Result<Option<i64>> {
    let mut tx = pg.begin().await?;
    sqlx::query(AGENDA_LOCK)
        .bind(subject)
        .bind(kind)
        .execute(&mut *tx)
        .await?;
    let settled: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM agenda WHERE subject = $1 AND kind = $2
                        AND evidence = $3 AND state IN ('done', 'dismissed'))",
    )
    .bind(subject)
    .bind(kind)
    .bind(evidence)
    .fetch_one(&mut *tx)
    .await?;
    if settled {
        return Ok(None);
    }
    let (id,): (i64,) = sqlx::query_as(AGENDA_PUT)
        .bind(subject)
        .bind(kind)
        .bind(reason)
        .bind(score)
        .bind(evidence)
        .bind(ttl_s as f64)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Some(id))
}

/// Marks open items past their expiry as expired. Returns how many.
pub async fn agenda_expire(pg: &PgPool) -> anyhow::Result<u64> {
    Ok(sqlx::query(
        "UPDATE agenda SET state = 'expired', done_at = now() WHERE state = 'open' AND expires_at < now()",
    )
    .execute(pg)
    .await?
    .rows_affected())
}

/// Items in `state` (or all), best first for open items, newest first otherwise.
pub async fn agenda_list(
    pg: &PgPool,
    state: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<AgendaItem>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {AGENDA_COLS} FROM agenda WHERE $1::text IS NULL OR state = $1
         ORDER BY (state = 'open') DESC,
                  CASE WHEN state = 'open' THEN score END DESC NULLS LAST,
                  COALESCE(done_at, created_at) DESC, id DESC
         LIMIT $2"
    )))
    .bind(state)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

pub async fn agenda_get(pg: &PgPool, id: i64) -> anyhow::Result<Option<AgendaItem>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {AGENDA_COLS} FROM agenda WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// Takes a lease on an open item. Succeeds when nobody else holds a live
/// lease; renews the caller's own.
pub async fn agenda_claim(
    pg: &PgPool,
    id: i64,
    who: &str,
    lease_s: i64,
) -> anyhow::Result<Option<AgendaItem>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE agenda SET claimed_by = $2, claimed_until = now() + make_interval(secs => $3)
         WHERE id = $1 AND state = 'open'
           AND (claimed_by IS NULL OR claimed_by = $2 OR claimed_until < now())
         RETURNING {AGENDA_COLS}"
    )))
    .bind(id)
    .bind(who)
    .bind(lease_s as f64)
    .fetch_optional(pg)
    .await?)
}

/// Closes an open item as `done` or `dismissed`. Fails (returns None) when
/// someone else holds a live lease on it.
pub async fn agenda_close(
    pg: &PgPool,
    id: i64,
    who: &str,
    state: &str,
    outcome: &Value,
) -> anyhow::Result<Option<AgendaItem>> {
    anyhow::ensure!(matches!(state, "done" | "dismissed"), "bad agenda state");
    let mut tx = pg.begin().await?;
    let key: Option<(String, String)> =
        sqlx::query_as("SELECT subject, kind FROM agenda WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((subject, kind)) = key else {
        return Ok(None);
    };
    sqlx::query(AGENDA_LOCK)
        .bind(&subject)
        .bind(&kind)
        .execute(&mut *tx)
        .await?;
    let closed = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE agenda SET state = $3, done_at = now(), done_by = $2, outcome = $4
         WHERE id = $1 AND state = 'open'
           AND (claimed_by IS NULL OR claimed_by = $2 OR claimed_until < now())
         RETURNING {AGENDA_COLS}"
    )))
    .bind(id)
    .bind(who)
    .bind(state)
    .bind(outcome)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(closed)
}

pub async fn agenda_counts(pg: &PgPool) -> anyhow::Result<Vec<(String, i64)>> {
    Ok(
        sqlx::query_as("SELECT state, count(*) FROM agenda GROUP BY state ORDER BY state")
            .fetch_all(pg)
            .await?,
    )
}

// ---- memos ----

#[derive(Clone, Debug)]
pub struct NewMemo {
    pub subject: String,
    pub title: String,
    pub body: Value,
    pub grounded: bool,
    pub failures: Value,
    pub numbers: i32,
    pub author: String,
    pub session: Option<String>,
    pub model: Option<String>,
    pub agenda_id: Option<i64>,
    pub supersedes: Option<i64>,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Memo {
    pub id: i64,
    pub subject: String,
    pub title: String,
    pub body: Value,
    pub grounded: bool,
    pub failures: Value,
    pub numbers: i32,
    pub author: String,
    pub session: Option<String>,
    pub model: Option<String>,
    pub agenda_id: Option<i64>,
    pub supersedes: Option<i64>,
    pub reads: i32,
    pub fed_policy: Option<String>,
    pub created_at: DateTime<Utc>,
}

const MEMO_COLS: &str = "id, subject, title, body, grounded, failures, numbers, author, session, model, agenda_id, supersedes, reads, fed_policy, created_at";

pub async fn insert_memo(pg: &PgPool, m: &NewMemo) -> anyhow::Result<i64> {
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO memos (subject, title, body, grounded, failures, numbers, author, session, model, agenda_id, supersedes)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) RETURNING id",
    )
    .bind(&m.subject)
    .bind(&m.title)
    .bind(&m.body)
    .bind(m.grounded)
    .bind(&m.failures)
    .bind(m.numbers)
    .bind(&m.author)
    .bind(&m.session)
    .bind(&m.model)
    .bind(m.agenda_id)
    .bind(m.supersedes)
    .fetch_one(pg)
    .await?;
    Ok(id)
}

/// A memo; `read` counts the read.
pub async fn memo(pg: &PgPool, id: i64, read: bool) -> anyhow::Result<Option<Memo>> {
    let q = if read {
        format!("UPDATE memos SET reads = reads + 1 WHERE id = $1 RETURNING {MEMO_COLS}")
    } else {
        format!("SELECT {MEMO_COLS} FROM memos WHERE id = $1")
    };
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(q))
        .bind(id)
        .fetch_optional(pg)
        .await?)
}

pub async fn memos(
    pg: &PgPool,
    subject: Option<&str>,
    grounded: Option<bool>,
    limit: i64,
) -> anyhow::Result<Vec<Memo>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {MEMO_COLS} FROM memos
         WHERE ($1::text IS NULL OR subject = $1) AND ($2::boolean IS NULL OR grounded = $2)
         ORDER BY created_at DESC, id DESC LIMIT $3"
    )))
    .bind(subject)
    .bind(grounded)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

pub async fn memo_fed_policy(pg: &PgPool, id: i64, policy: &str) -> anyhow::Result<()> {
    sqlx::query("UPDATE memos SET fed_policy = $2 WHERE id = $1")
        .bind(id)
        .bind(policy)
        .execute(pg)
        .await?;
    Ok(())
}

/// Grounded memos written since `since`, how many were read, how many fed a policy.
pub async fn memo_usage(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<(i64, i64, i64)> {
    Ok(sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE reads > 0), count(*) FILTER (WHERE fed_policy IS NOT NULL)
         FROM memos WHERE grounded AND created_at >= $1",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}

// ---- settings ----

pub async fn settings(pg: &PgPool) -> anyhow::Result<Vec<(String, Value, DateTime<Utc>, String)>> {
    Ok(
        sqlx::query_as("SELECT key, value, updated_at, updated_by FROM settings ORDER BY key")
            .fetch_all(pg)
            .await?,
    )
}

pub async fn set_setting(pg: &PgPool, key: &str, value: &Value, by: &str) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO settings (key, value, updated_by) VALUES ($1, $2, $3)
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now(), updated_by = EXCLUDED.updated_by",
    )
    .bind(key)
    .bind(value)
    .bind(by)
    .execute(pg)
    .await?;
    Ok(())
}

// ---- proposals ----

#[derive(Clone, Debug)]
pub struct NewProposal {
    pub policy_name: String,
    pub policy_hash: Option<String>,
    pub body: Value,
    pub author: String,
    pub session: Option<String>,
    pub model: Option<String>,
    pub memo_id: Option<i64>,
    pub screen_id: Option<i64>,
    pub agenda_id: Option<i64>,
    pub evidence: Value,
    pub checks: Value,
    pub sim: Option<Value>,
    pub warnings: Value,
    pub accepted: bool,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Proposal {
    pub id: i64,
    pub policy_name: String,
    pub policy_hash: Option<String>,
    pub body: Value,
    pub author: String,
    pub session: Option<String>,
    pub model: Option<String>,
    pub memo_id: Option<i64>,
    pub screen_id: Option<i64>,
    pub agenda_id: Option<i64>,
    pub evidence: Value,
    pub checks: Value,
    pub sim: Option<Value>,
    pub warnings: Value,
    pub accepted: bool,
    pub created_at: DateTime<Utc>,
}

const PROPOSAL_COLS: &str = "id, policy_name, policy_hash, body, author, session, model, memo_id, screen_id, agenda_id, evidence, checks, sim, warnings, accepted, created_at";

pub async fn insert_proposal(pg: &PgPool, p: &NewProposal) -> anyhow::Result<i64> {
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO proposals (policy_name, policy_hash, body, author, session, model, memo_id, screen_id, agenda_id, evidence, checks, sim, warnings, accepted)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14) RETURNING id",
    )
    .bind(&p.policy_name)
    .bind(&p.policy_hash)
    .bind(&p.body)
    .bind(&p.author)
    .bind(&p.session)
    .bind(&p.model)
    .bind(p.memo_id)
    .bind(p.screen_id)
    .bind(p.agenda_id)
    .bind(&p.evidence)
    .bind(&p.checks)
    .bind(&p.sim)
    .bind(&p.warnings)
    .bind(p.accepted)
    .fetch_one(pg)
    .await?;
    Ok(id)
}

pub async fn proposals(
    pg: &PgPool,
    name: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<Proposal>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {PROPOSAL_COLS} FROM proposals WHERE $1::text IS NULL OR policy_name = $1
         ORDER BY created_at DESC, id DESC LIMIT $2"
    )))
    .bind(name)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

pub async fn proposal(pg: &PgPool, id: i64) -> anyhow::Result<Option<Proposal>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {PROPOSAL_COLS} FROM proposals WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// Policies agents generated that are active now: the owner's intent is
/// active, the version it points at came from an accepted proposal (by
/// hash, so an owner-loaded version under the same name doesn't count), and it has not
/// expired (`now_us`, µs since the epoch).
pub async fn active_generated(pg: &PgPool, now_us: i64) -> anyhow::Result<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT DISTINCT i.name FROM policy_intent i
         JOIN policies pol ON pol.hash = i.hash
         JOIN proposals p ON p.accepted AND p.policy_hash = encode(i.hash, 'hex')
         WHERE i.state = 'active' AND (pol.body->>'expires_at')::bigint > $1
         ORDER BY i.name",
    )
    .bind(now_us)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// Who stands behind the version of `name` the owner's intent points at:
/// `None` when no policy has that name, `Some(true)` when an accepted
/// proposal produced exactly that version, `Some(false)` when it was loaded
/// some other way (by the owner).
pub async fn current_from_proposal(pg: &PgPool, name: &str) -> anyhow::Result<Option<bool>> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM proposals p
                        WHERE p.accepted AND p.policy_hash = encode(i.hash, 'hex'))
         FROM policy_intent i WHERE i.name = $1",
    )
    .bind(name)
    .fetch_optional(pg)
    .await?)
}

// ---- screening inputs ----

/// What the screen reads about a pool and its token, each with the hash of
/// the response it came from.
#[derive(Clone, Debug, Default, Serialize)]
pub struct ScreenInputs {
    pub dex: Option<String>,
    pub base_mint: Option<String>,
    pub quote_mint: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
    /// The latest pool stats: reserve (USD) and its evidence.
    pub reserve_usd: Option<(f64, Option<Vec<u8>>, DateTime<Utc>)>,
    /// The latest token info row: gt_score, top10_pct, mint/freeze authority,
    /// honeypot, and its evidence and time.
    pub info: Option<TokenInfoRow>,
    /// The latest top-holder list, its evidence and time.
    pub holders: Option<(Value, Option<Vec<u8>>, DateTime<Utc>)>,
    /// Every known pool of the same token: (address, reserve_usd).
    pub siblings: Vec<(String, Option<f64>)>,
    /// Every known pool of the same token: (address, 24 h volume, USD).
    pub sibling_volumes: Vec<(String, Option<f64>)>,
    /// The share of the pool's liquidity CoinGecko reports locked or
    /// burned (percent), its evidence and when it was read.
    pub locked_pct: Option<(f64, Option<Vec<u8>>, DateTime<Utc>)>,
    /// The pool row's reserve (USD) and trades in the last hour, from the
    /// discovery response it came in (see `found_evidence`).
    pub pool_reserve_usd: Option<f64>,
    pub tx_h1: Option<i32>,
    /// The discovery responses that found the pool.
    pub found_evidence: Value,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct TokenInfoRow {
    pub gt_score: Option<f64>,
    pub top10_pct: Option<f64>,
    pub mint_authority: Option<bool>,
    pub freeze_authority: Option<bool>,
    pub honeypot: Option<bool>,
    pub evidence: Option<Vec<u8>>,
    pub event_time: DateTime<Utc>,
}

/// What the screen reads for `pool`, whose traded token is `mint` (the side
/// that isn't SOL or a stablecoin).
pub async fn screen_inputs(pg: &PgPool, pool: &str, mint: &str) -> anyhow::Result<ScreenInputs> {
    let mut out = ScreenInputs::default();
    type PoolCols = (
        Option<String>,
        String,
        String,
        Option<DateTime<Utc>>,
        Option<f64>,
        Option<i32>,
    );
    let p: Option<PoolCols> = sqlx::query_as(
        "SELECT dex, base_mint, quote_mint, created_at, reserve_usd, tx_h1 FROM pools WHERE address = $1",
    )
    .bind(pool)
    .fetch_optional(pg)
    .await?;
    let Some((dex, base, quote, created, reserve, tx_h1)) = p else {
        return Ok(out);
    };
    out.dex = dex;
    out.created_at = created;
    out.pool_reserve_usd = reserve;
    out.tx_h1 = tx_h1;
    out.found_evidence =
        sqlx::query_as::<_, (Value,)>("SELECT evidence FROM candidates WHERE pool = $1")
            .bind(pool)
            .fetch_optional(pg)
            .await?
            .map(|r| r.0)
            .unwrap_or_else(|| Value::Array(vec![]));
    out.reserve_usd = sqlx::query_as::<_, (Option<f64>, Option<Vec<u8>>, DateTime<Utc>)>(
        "SELECT reserve_usd, evidence, event_time FROM pool_stats WHERE pool = $1
         ORDER BY event_time DESC LIMIT 1",
    )
    .bind(pool)
    .fetch_optional(pg)
    .await?
    .and_then(|(r, e, t)| r.map(|r| (r, e, t)));
    out.info = sqlx::query_as(
        "SELECT gt_score, top10_pct, mint_authority, freeze_authority, honeypot, evidence, event_time
         FROM token_info WHERE mint = $1 ORDER BY event_time DESC LIMIT 1",
    )
    .bind(mint)
    .fetch_optional(pg)
    .await?;
    out.holders = sqlx::query_as(
        "SELECT top, evidence, event_time FROM holders WHERE mint = $1 ORDER BY event_time DESC LIMIT 1",
    )
    .bind(mint)
    .fetch_optional(pg)
    .await?;
    out.siblings = sqlx::query_as(
        "SELECT address, reserve_usd FROM pools WHERE base_mint = $1 OR quote_mint = $1 ORDER BY address",
    )
    .bind(mint)
    .fetch_all(pg)
    .await?;
    out.sibling_volumes = sqlx::query_as(
        "SELECT address, volume_h24_usd FROM pools WHERE base_mint = $1 OR quote_mint = $1 ORDER BY address",
    )
    .bind(mint)
    .fetch_all(pg)
    .await?;
    out.locked_pct = sqlx::query_as::<_, (Option<f64>, Option<Vec<u8>>, Option<DateTime<Utc>>)>(
        "SELECT locked_liquidity_pct, locked_evidence, locked_at FROM pools WHERE address = $1",
    )
    .bind(pool)
    .fetch_optional(pg)
    .await?
    .and_then(|(l, e, t)| Some((l?, e, t?)));
    out.base_mint = Some(base);
    out.quote_mint = Some(quote);
    Ok(out)
}

/// When the token's info and holders were last fetched.
pub async fn token_fetched(
    pg: &PgPool,
    mint: &str,
) -> anyhow::Result<(Option<DateTime<Utc>>, Option<DateTime<Utc>>)> {
    Ok(
        sqlx::query_as::<_, (Option<DateTime<Utc>>, Option<DateTime<Utc>>)>(
            "SELECT info_at, holders_at FROM tokens WHERE mint = $1",
        )
        .bind(mint)
        .fetch_optional(pg)
        .await?
        .unwrap_or((None, None)),
    )
}

/// The latest screen verdict for each of `pools` that has one.
pub async fn latest_verdicts(
    pg: &PgPool,
    pools: &[String],
) -> anyhow::Result<std::collections::HashMap<String, bool>> {
    let rows: Vec<(String, bool)> = sqlx::query_as(
        "SELECT DISTINCT ON (pool) pool, pass FROM screens WHERE pool = ANY($1)
         ORDER BY pool, at DESC, id DESC",
    )
    .bind(pools)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Subjects of open agenda items an agent holds a live lease on.
pub async fn agenda_claimed_subjects(pg: &PgPool) -> anyhow::Result<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT DISTINCT subject FROM agenda WHERE state = 'open' AND claimed_by IS NOT NULL AND claimed_until > now()",
    )
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// Pool rows by address: (address, dex, quote_mint, reserve_usd, tx_h1, created_at, tier).
pub type PoolBrief = (
    String,
    Option<String>,
    String,
    Option<f64>,
    Option<i32>,
    Option<DateTime<Utc>>,
    String,
);

pub async fn pool_briefs(pg: &PgPool, addrs: &[String]) -> anyhow::Result<Vec<PoolBrief>> {
    Ok(sqlx::query_as(
        "SELECT address, dex, quote_mint, reserve_usd, tx_h1, created_at, tier FROM pools WHERE address = ANY($1)",
    )
    .bind(addrs)
    .fetch_all(pg)
    .await?)
}

/// Instruments named by policies the owner wants active (`Selector::Ids`)
/// that haven't expired by `now_us`, plus the instruments where any policy
/// still holds an open position (its exits need prices). An expired policy's
/// intent stays "active", so expiry is read from the policy body.
pub async fn active_policy_instruments(pg: &PgPool, now_us: i64) -> anyhow::Result<Vec<i32>> {
    let rows = crate::exec::wanted(pg).await?;
    let mut out = vec![];
    for (state, body) in rows {
        if state != "active" || body["expires_at"].as_i64().is_some_and(|e| e <= now_us) {
            continue;
        }
        if let Some(ids) = body["instruments"]["ids"].as_array() {
            out.extend(ids.iter().filter_map(|i| i.as_i64()).map(|i| i as i32));
        }
    }
    for (intent, _) in crate::exec::open_positions(pg).await? {
        if let Some(i) = intent["instrument"].as_i64() {
            out.push(i as i32);
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

// ---- lookups for the agent interface ----

const POOL_COLS: &str = "p.address, p.instrument_id, p.dex, p.name, p.base_mint, p.quote_mint, p.tier, p.tier_reason, p.base_vault, p.quote_vault,
                p.reserve_usd, p.volume_h24_usd, p.tx_h1, p.last_seen, b.symbol, b.decimals AS base_decimals, q.decimals AS quote_decimals, p.created_at";

/// One pool by address.
pub async fn pool_row(
    pg: &PgPool,
    address: &str,
) -> anyhow::Result<Option<crate::universe::PoolRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {POOL_COLS} FROM pools p LEFT JOIN tokens b ON b.mint = p.base_mint
         LEFT JOIN tokens q ON q.mint = p.quote_mint WHERE p.address = $1"
    )))
    .bind(address)
    .fetch_optional(pg)
    .await?)
}

/// Pools whose address, mint, name or symbol matches `q` (case-insensitive
/// substring; an exact address or mint first), busiest first.
pub async fn pools_search(
    pg: &PgPool,
    q: &str,
    limit: i64,
) -> anyhow::Result<Vec<crate::universe::PoolRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {POOL_COLS} FROM pools p LEFT JOIN tokens b ON b.mint = p.base_mint
         LEFT JOIN tokens q ON q.mint = p.quote_mint
         WHERE $1 = '' OR p.address = $1 OR p.base_mint = $1 OR p.quote_mint = $1
            OR p.name ILIKE '%' || $1 || '%' OR b.symbol ILIKE '%' || $1 || '%'
         ORDER BY (p.address = $1 OR p.base_mint = $1) DESC,
                  CASE p.tier WHEN 'hot' THEN 0 WHEN 'warm' THEN 1 ELSE 2 END,
                  p.volume_h24_usd DESC NULLS LAST
         LIMIT $2"
    )))
    .bind(q)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// The highest stored version of a policy name (0 when none).
pub async fn policy_max_version(pg: &PgPool, name: &str) -> anyhow::Result<i32> {
    Ok(
        sqlx::query_scalar::<_, Option<i32>>("SELECT max(version) FROM policies WHERE name = $1")
            .bind(name)
            .fetch_one(pg)
            .await?
            .unwrap_or(0),
    )
}

/// Subjects with a grounded memo in the last `hours`: the latest memo's id
/// and time (the agenda uses it to find memos gone stale).
pub async fn memo_subjects_recent(
    pg: &PgPool,
    hours: i64,
) -> anyhow::Result<Vec<(String, i64, DateTime<Utc>)>> {
    Ok(sqlx::query_as(
        "SELECT subject, max(id), max(created_at) FROM memos
         WHERE grounded AND created_at > now() - make_interval(hours => $1::int)
         GROUP BY subject",
    )
    .bind(hours)
    .fetch_all(pg)
    .await?)
}

/// Queues a known pool for the next screening pass (an agent asked). Returns
/// false when the pool is unknown.
pub async fn request_screen(pg: &PgPool, pool: &str, who: &str) -> anyhow::Result<bool> {
    let r = sqlx::query(
        "INSERT INTO candidates (pool, mint, found_by, evidence)
         SELECT p.address,
                CASE WHEN p.quote_mint = 'So11111111111111111111111111111111111111112' THEN p.base_mint ELSE p.quote_mint END,
                ARRAY[$2], '[]'::jsonb
         FROM pools p WHERE p.address = $1
         ON CONFLICT (pool) DO UPDATE SET screened_at = NULL,
           found_by = CASE WHEN $2 = ANY(candidates.found_by) THEN candidates.found_by
                           ELSE candidates.found_by || $2 END",
    )
    .bind(pool)
    .bind(who)
    .execute(pg)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// Pools whose latest screen (within `hours`) reached the opposite verdict
/// from the one before it: (pool, latest screen id, latest pass).
pub async fn screen_flips(pg: &PgPool, hours: i64) -> anyhow::Result<Vec<(String, i64, bool)>> {
    Ok(sqlx::query_as(
        "SELECT pool, id, pass FROM (
           SELECT pool, id, pass, at,
                  lag(pass) OVER (PARTITION BY pool ORDER BY at, id) AS prev,
                  row_number() OVER (PARTITION BY pool ORDER BY at DESC, id DESC) AS rn
           FROM screens WHERE pool IN (
             SELECT pool FROM screens WHERE at > now() - make_interval(hours => $1::int))
         ) s
         WHERE rn = 1 AND prev IS NOT NULL AND prev <> pass
           AND at > now() - make_interval(hours => $1::int)",
    )
    .bind(hours)
    .fetch_all(pg)
    .await?)
}

// ---- consolidation ----

/// A screen a day later: (id, pool, pass, reserve at the screen, lowest
/// reserve in the 24 h after).
pub type ScreenLater = (i64, String, bool, Option<f64>, Option<f64>);

/// A closed paper trade: (policy, pnl in lamports, exit reason, the author
/// of the proposal behind the version that opened it, and the screen config
/// that proposal rested on; both `None` for the owner's own versions).
pub type DayOutcome = (String, i64, String, Option<String>, Option<String>);

/// What the daily consolidation reads for `[from, to)`.
#[derive(Clone, Debug, Default, Serialize)]
pub struct DayInputs {
    /// Closed paper trades, each attributed through its entry's policy hash.
    pub outcomes: Vec<DayOutcome>,
    /// Proposals made: (id, policy, author, accepted).
    pub proposals: Vec<(i64, String, String, bool)>,
    /// Suspensions journaled: (policy, reason).
    pub suspensions: Vec<(String, String)>,
    /// Screens a day old (made in `[from - 24h, to - 24h)`), with the
    /// pool's reserve then and its lowest since: (id, pool, pass, reserve
    /// at the screen, lowest reserve in the 24 h after).
    pub screens: Vec<ScreenLater>,
    /// The journal's sequence range in the window.
    pub seqs: Option<(i64, i64)>,
}

pub async fn day_inputs(
    pg: &PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<DayInputs> {
    // Each outcome's entry intent names the exact policy version (its
    // hash), and that version's proposal names the author: successive
    // versions under one name keep their own trades.
    let outcomes = sqlx::query_as(
        "SELECT coalesce(o.policy, o.record->>'policy', ''),
                coalesce((o.record->>'pnl_quote')::bigint, 0),
                coalesce(o.record->>'exit_reason', 'unknown'), pr.author, pr.config_hash
         FROM journal o
         LEFT JOIN LATERAL (
           SELECT i.record->>'policy_hash' AS hash FROM journal i
           WHERE i.kind = 'intent' AND i.record->>'side' = 'buy'
             AND i.record->>'position' = o.record->>'position' AND i.seq < o.seq
           ORDER BY i.seq DESC LIMIT 1) e ON true
         LEFT JOIN LATERAL (
           SELECT p.author, s.config_hash FROM proposals p
           LEFT JOIN screens s ON s.id = p.screen_id
           WHERE p.accepted AND p.policy_hash = e.hash
           ORDER BY p.id DESC LIMIT 1) pr ON true
         WHERE o.kind = 'outcome' AND o.at >= $1 AND o.at < $2 ORDER BY o.seq",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?;
    let proposals = sqlx::query_as(
        "SELECT id, policy_name, author, accepted FROM proposals
         WHERE created_at >= $1 AND created_at < $2 ORDER BY id",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?;
    let suspensions = sqlx::query_as(
        "SELECT coalesce(policy, record->>'name'), coalesce(record->>'reason', '')
         FROM journal WHERE kind = 'policy_state' AND record->>'state' = 'suspended'
           AND at >= $1 AND at < $2 ORDER BY seq",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?;
    let screens = sqlx::query_as(
        "SELECT s.id, s.pool, s.pass, (s.facts->'reserve_usd'->>'value')::float8,
                (SELECT min(ps.reserve_usd) FROM pool_stats ps
                 WHERE ps.pool = s.pool AND ps.available_at > s.at
                   AND ps.available_at <= s.at + interval '24 hours')
         FROM screens s
         WHERE s.at >= $1 - interval '24 hours' AND s.at < $2 - interval '24 hours'
         ORDER BY s.id",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?;
    let seqs: Option<(Option<i64>, Option<i64>)> =
        sqlx::query_as("SELECT min(seq), max(seq) FROM journal WHERE at >= $1 AND at < $2")
            .bind(from)
            .bind(to)
            .fetch_optional(pg)
            .await?;
    Ok(DayInputs {
        outcomes,
        proposals,
        suspensions,
        screens,
        seqs: seqs.and_then(|(a, b)| Some((a?, b?))),
    })
}
