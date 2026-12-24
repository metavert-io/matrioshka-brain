//! Community edition: the verdict seconds after graduation and the
//! developers' feed (migration 9014): the brain's first checks with
//! the time each stage took, today's speed by stage, the feed's events in
//! order, and what the feed follows from the other tables (moves, alerts).

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;

// ---- creators (read from community_coin_creators, the trader facts' table) ----

/// One of a creator's graduates and how its pool did: the SOL it started
/// with, and at its hour look (when taken) the SOL left.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct CreatorGrad {
    pub pool: String,
    pub mint: String,
    pub symbol: Option<String>,
    pub graduated_at: DateTime<Utc>,
    pub sol_start: f64,
    pub sol_1h: Option<f64>,
}

/// A creator's graduates before `before` (newest first, at most `limit`),
/// `pool` itself left out.
pub async fn creator_graduates(
    pg: &PgPool,
    creator: &str,
    before: DateTime<Utc>,
    pool: &str,
    limit: i64,
) -> anyhow::Result<Vec<CreatorGrad>> {
    Ok(sqlx::query_as(
        "SELECT g.pool, g.mint, g.symbol, g.graduated_at, g.quote_raw::float8 / 1e9 AS sol_start,
                (SELECT (k.facts->>'sol')::float8 FROM community_looks k WHERE k.pool = g.pool AND k.stage = '1h') AS sol_1h
         FROM community_coin_creators c JOIN community_graduations g ON g.mint = c.mint
         WHERE c.creator = $1 AND g.graduated_at < $2 AND g.pool <> $3 AND c.source <> 'origins'
         ORDER BY g.graduated_at DESC LIMIT $4",
    )
    .bind(creator)
    .bind(before)
    .bind(pool)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// The creator recorded for a graduate, as pump.fun names it (never the
/// payer of its first transaction, which is often a launch service: TM-57).
pub async fn creator_of(pg: &PgPool, pool: &str) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT c.creator FROM community_graduations g
             JOIN community_coin_creators c ON c.mint = g.mint WHERE g.pool = $1 AND c.source <> 'origins'",
    )
    .bind(pool)
    .fetch_optional(pg)
    .await?)
}

// ---- verdicts ----

/// A verdict to store.
#[derive(Clone, Debug)]
pub struct NewVerdict {
    pub pool: String,
    pub mint: String,
    pub via: String,
    pub slot: Option<i64>,
    pub chain_at: DateTime<Utc>,
    pub received_at: DateTime<Utc>,
    pub stored_at: DateTime<Utc>,
    pub checked_at: DateTime<Utc>,
    pub published_at: DateTime<Utc>,
    pub pass: bool,
    pub failed: Value,
    pub checks: Value,
    pub facts: Value,
    pub words: String,
    pub creator: Option<String>,
    pub first_minute: Option<Value>,
    pub evidence: Value,
    pub reads: i32,
}

/// Stores a verdict; false when the pool has one already.
pub async fn insert_verdict(pg: &PgPool, v: &NewVerdict) -> anyhow::Result<bool> {
    let r = sqlx::query(
        "INSERT INTO community_fast_verdicts (pool, mint, via, slot, chain_at, received_at, stored_at, checked_at,
            published_at, pass, failed, checks, facts, words, creator, first_minute, first_minute_at, evidence, reads)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,
                 CASE WHEN $16::jsonb IS NULL THEN NULL ELSE $9 END, $17, $18)
         ON CONFLICT (pool) DO NOTHING",
    )
    .bind(&v.pool)
    .bind(&v.mint)
    .bind(&v.via)
    .bind(v.slot)
    .bind(v.chain_at)
    .bind(v.received_at)
    .bind(v.stored_at)
    .bind(v.checked_at)
    .bind(v.published_at)
    .bind(v.pass)
    .bind(&v.failed)
    .bind(&v.checks)
    .bind(&v.facts)
    .bind(&v.words)
    .bind(&v.creator)
    .bind(&v.first_minute)
    .bind(&v.evidence)
    .bind(v.reads)
    .execute(pg)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// Adds the first minute's buyers to a verdict published without them
/// (once), with their reads' evidence and calls.
pub async fn add_first_minute(
    pg: &PgPool,
    pool: &str,
    first_minute: &Value,
    evidence: &Value,
    reads: i32,
    at: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let r = sqlx::query(
        "UPDATE community_fast_verdicts SET first_minute = $2, first_minute_at = $5,
                evidence = evidence || $3, reads = reads + $4
         WHERE pool = $1 AND first_minute IS NULL",
    )
    .bind(pool)
    .bind(first_minute)
    .bind(evidence)
    .bind(reads)
    .bind(at)
    .execute(pg)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// A stored verdict, with its coin's symbol.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct VerdictRow {
    pub pool: String,
    pub mint: String,
    pub symbol: Option<String>,
    pub via: String,
    pub slot: Option<i64>,
    pub chain_at: DateTime<Utc>,
    pub received_at: DateTime<Utc>,
    pub stored_at: DateTime<Utc>,
    pub checked_at: DateTime<Utc>,
    pub published_at: DateTime<Utc>,
    pub pass: bool,
    pub failed: Value,
    pub checks: Value,
    pub facts: Value,
    pub words: String,
    pub creator: Option<String>,
    pub first_minute: Option<Value>,
    pub first_minute_at: Option<DateTime<Utc>>,
    pub reads: i32,
}

const VERDICT_COLS: &str = "v.pool, v.mint, g.symbol, v.via, v.slot, v.chain_at, v.received_at, v.stored_at,
    v.checked_at, v.published_at, v.pass, v.failed, v.checks, v.facts, v.words, v.creator, v.first_minute,
    v.first_minute_at, v.reads";

/// A graduate's verdict.
pub async fn verdict(pg: &PgPool, pool: &str) -> anyhow::Result<Option<VerdictRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {VERDICT_COLS} FROM community_fast_verdicts v JOIN community_graduations g ON g.pool = v.pool
         WHERE v.pool = $1"
    )))
    .bind(pool)
    .fetch_optional(pg)
    .await?)
}

/// Verdicts published from `since` to `until`, newest first, pools in
/// `exclude` left out.
pub async fn verdicts_between(
    pg: &PgPool,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
    exclude: &[String],
    limit: i64,
) -> anyhow::Result<Vec<VerdictRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {VERDICT_COLS} FROM community_fast_verdicts v JOIN community_graduations g ON g.pool = v.pool
         WHERE v.published_at >= $1 AND v.published_at <= $2 AND NOT (v.pool = ANY($3))
         ORDER BY v.published_at DESC LIMIT $4"
    )))
    .bind(since)
    .bind(until)
    .bind(exclude)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Verdicts published since `since` (the daily cap counts them).
pub async fn verdicts_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM community_fast_verdicts WHERE published_at >= $1")
            .bind(since)
            .fetch_one(pg)
            .await?,
    )
}

/// How fast the verdicts since `since` came, per stage: p50 and p95 in
/// milliseconds (`None` without verdicts), and how many came by each path.
#[derive(Clone, Debug, Default, PartialEq, sqlx::FromRow)]
pub struct Speed {
    pub n: i64,
    pub socket: i64,
    pub poll: i64,
    pub heard_p50: Option<f64>,
    pub heard_p95: Option<f64>,
    pub checked_p50: Option<f64>,
    pub checked_p95: Option<f64>,
    pub published_p50: Option<f64>,
    pub published_p95: Option<f64>,
    pub total_p50: Option<f64>,
    pub total_p95: Option<f64>,
}

/// [`Speed`] since `since`, pools in `exclude` left out.
pub async fn speed(pg: &PgPool, since: DateTime<Utc>, exclude: &[String]) -> anyhow::Result<Speed> {
    Ok(sqlx::query_as(
        "WITH s AS (
            SELECT via,
                   extract(epoch FROM received_at - chain_at) * 1000 AS heard,
                   extract(epoch FROM checked_at - received_at) * 1000 AS checked,
                   extract(epoch FROM published_at - checked_at) * 1000 AS published,
                   extract(epoch FROM published_at - chain_at) * 1000 AS total
            FROM community_fast_verdicts WHERE published_at >= $1 AND NOT (pool = ANY($2)))
         SELECT count(*) AS n,
                count(*) FILTER (WHERE via = 'socket') AS socket,
                count(*) FILTER (WHERE via = 'poll') AS poll,
                percentile_cont(0.5) WITHIN GROUP (ORDER BY heard)::float8 AS heard_p50,
                percentile_cont(0.95) WITHIN GROUP (ORDER BY heard)::float8 AS heard_p95,
                percentile_cont(0.5) WITHIN GROUP (ORDER BY checked)::float8 AS checked_p50,
                percentile_cont(0.95) WITHIN GROUP (ORDER BY checked)::float8 AS checked_p95,
                percentile_cont(0.5) WITHIN GROUP (ORDER BY published)::float8 AS published_p50,
                percentile_cont(0.95) WITHIN GROUP (ORDER BY published)::float8 AS published_p95,
                percentile_cont(0.5) WITHIN GROUP (ORDER BY total)::float8 AS total_p50,
                percentile_cont(0.95) WITHIN GROUP (ORDER BY total)::float8 AS total_p95
         FROM s",
    )
    .bind(since)
    .bind(exclude)
    .fetch_one(pg)
    .await?)
}

/// Whether a migration's signature was stored as a graduation.
pub async fn signature_stored(pg: &PgPool, signature: &str) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM community_graduations WHERE signature = $1)",
    )
    .bind(signature)
    .fetch_one(pg)
    .await?)
}

// ---- the feed's events ----

/// One event of the feed.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Event {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub kind: String,
    pub pool: Option<String>,
    pub mint: Option<String>,
    pub body: Value,
}

/// Stores an event: its id, or `None` when one of that kind and reference
/// is there already.
pub async fn insert_event(
    pg: &PgPool,
    kind: &str,
    reference: &str,
    at: DateTime<Utc>,
    pool: Option<&str>,
    mint: Option<&str>,
    body: &Value,
) -> anyhow::Result<Option<i64>> {
    Ok(sqlx::query_scalar(
        "INSERT INTO community_fast_events (at, kind, ref, pool, mint, body) VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (kind, ref) DO NOTHING RETURNING id",
    )
    .bind(at)
    .bind(kind)
    .bind(reference)
    .bind(pool)
    .bind(mint)
    .bind(body)
    .fetch_optional(pg)
    .await?)
}

/// Events after `after` (oldest first, at most `limit`) of `kinds`.
pub async fn events_after(
    pg: &PgPool,
    after: i64,
    kinds: &[String],
    limit: i64,
) -> anyhow::Result<Vec<Event>> {
    Ok(sqlx::query_as(
        "SELECT id, at, kind, pool, mint, body FROM community_fast_events
         WHERE id > $1 AND kind = ANY($2) ORDER BY id LIMIT $3",
    )
    .bind(after)
    .bind(kinds)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// The oldest event id kept, and the newest (`None` when there are none).
pub async fn event_ids(pg: &PgPool) -> anyhow::Result<(Option<i64>, Option<i64>)> {
    Ok(
        sqlx::query_as("SELECT min(id), max(id) FROM community_fast_events")
            .fetch_one(pg)
            .await?,
    )
}

/// Deletes events from before `before`; how many went.
pub async fn prune_events(pg: &PgPool, before: DateTime<Utc>) -> anyhow::Result<u64> {
    Ok(
        sqlx::query("DELETE FROM community_fast_events WHERE at < $1")
            .bind(before)
            .execute(pg)
            .await?
            .rows_affected(),
    )
}

/// A pool losing SOL (a `drop` or an `outflow` move), for the feed.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct DrainRow {
    pub id: i64,
    pub pool: String,
    pub mint: Option<String>,
    pub name: Option<String>,
    pub kind: String,
    pub at: DateTime<Utc>,
    pub sol: f64,
    pub share: f64,
    pub before_sol: f64,
    pub after_sol: f64,
    pub window_s: i32,
    pub slot: Option<i64>,
}

/// Drops and outflows after move `after`, oldest first.
pub async fn drains_after(pg: &PgPool, after: i64, limit: i64) -> anyhow::Result<Vec<DrainRow>> {
    Ok(sqlx::query_as(
        "SELECT m.id, m.pool, p.base_mint AS mint, p.name, m.kind, m.at, m.sol, m.share, m.before_sol, m.after_sol,
                m.window_s, m.slot
         FROM community_moves m LEFT JOIN pools p ON p.address = m.pool
         WHERE m.id > $1 AND m.kind IN ('drop', 'outflow') ORDER BY m.id LIMIT $2",
    )
    .bind(after)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A live alert (not taken down), for the feed.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct AlertRow {
    pub id: i64,
    pub pool: String,
    pub mint: Option<String>,
    pub symbol: Option<String>,
    pub at: DateTime<Utc>,
    pub from_sol: f64,
    pub to_sol: f64,
    pub lost_pct: f64,
    pub window_s: i32,
    pub graduated: bool,
    pub words: String,
    pub slot: Option<i64>,
}

/// Alerts after `after`, oldest first.
pub async fn alerts_after(pg: &PgPool, after: i64, limit: i64) -> anyhow::Result<Vec<AlertRow>> {
    Ok(sqlx::query_as(
        "SELECT id, pool, mint, symbol, at, from_sol, to_sol, lost_pct, window_s, graduated, words, slot
         FROM community_alerts WHERE id > $1 AND removed_at IS NULL ORDER BY id LIMIT $2",
    )
    .bind(after)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// The newest move's and alert's ids now (where the feed starts following
/// them on its first run).
pub async fn latest_sources(pg: &PgPool) -> anyhow::Result<(i64, i64)> {
    Ok(sqlx::query_as(
        "SELECT coalesce((SELECT max(id) FROM community_moves), 0),
                coalesce((SELECT max(id) FROM community_alerts), 0)",
    )
    .fetch_one(pg)
    .await?)
}
