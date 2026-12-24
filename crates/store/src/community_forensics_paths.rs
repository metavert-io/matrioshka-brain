//! Wallet Forensics' hidden-ownership reads (migration 9040): the money
//! paths' per-wallet reads (funding, outflows, receivers, coins sent to a
//! seller, transactions decoded again), kept as the cache every run reads
//! and as the trail behind every number, and the per-exchange deposit
//! checks. Engine: `crates/service/src/community/forensics/{trace,paths,
//! exchanges}.rs`; spec: docs/ownership-2.md §4a–§4c.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

/// One read as stored.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct ReadRow {
    pub address: String,
    pub kind: String,
    pub key: String,
    pub state: String,
    pub rows: Value,
    pub facts: Value,
    pub evidence: Vec<String>,
    pub credits: i32,
    pub read_at: DateTime<Utc>,
}

const READ_COLS: &str = "address, kind, key, state, rows, facts, evidence, credits, read_at";

/// Stores a read (the latest of its address, kind and key replaces any
/// earlier one).
pub async fn put_read(pg: &PgPool, r: &ReadRow) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_wallet_reads (address, kind, key, state, rows, facts, evidence, credits, read_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (address, kind, key) DO UPDATE SET state = EXCLUDED.state, rows = EXCLUDED.rows,
             facts = EXCLUDED.facts, evidence = EXCLUDED.evidence, credits = EXCLUDED.credits,
             read_at = EXCLUDED.read_at",
    )
    .bind(&r.address)
    .bind(&r.kind)
    .bind(&r.key)
    .bind(&r.state)
    .bind(&r.rows)
    .bind(&r.facts)
    .bind(&r.evidence)
    .bind(r.credits)
    .bind(r.read_at)
    .execute(pg)
    .await?;
    Ok(())
}

/// The reads of `kind` for these addresses (any key).
pub async fn reads_of(
    pg: &PgPool,
    kind: &str,
    addresses: &[String],
) -> anyhow::Result<Vec<ReadRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {READ_COLS} FROM community_wallet_reads WHERE kind = $1 AND address = ANY($2)"
    )))
    .bind(kind)
    .bind(addresses)
    .fetch_all(pg)
    .await?)
}

/// A failed read's key: the item's own key with this in front, so a
/// failure never replaces an earlier good read of the same item.
pub const FAILED_KEY: &str = "failed:";

/// Remembers that a read failed or came back empty (state `failed`, key
/// [`FAILED_KEY`] + `key`), counting the failures in a row in
/// `facts.tries`; the stored answer's hash when there was one. Returns the
/// count.
pub async fn put_failure(
    pg: &PgPool,
    address: &str,
    kind: &str,
    key: &str,
    error: &str,
    evidence: &[String],
    at: DateTime<Utc>,
) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO community_wallet_reads (address, kind, key, state, facts, evidence, read_at)
         VALUES ($1, $2, $3 || $4, 'failed', jsonb_build_object('tries', 1, 'error', $5::text), $6, $7)
         ON CONFLICT (address, kind, key) DO UPDATE SET
             facts = jsonb_build_object('tries',
                 COALESCE((community_wallet_reads.facts->>'tries')::bigint, 0) + 1, 'error', $5::text),
             evidence = EXCLUDED.evidence, read_at = EXCLUDED.read_at
         RETURNING (facts->>'tries')::bigint",
    )
    .bind(address)
    .bind(kind)
    .bind(FAILED_KEY)
    .bind(key)
    .bind(error)
    .bind(evidence)
    .bind(at)
    .fetch_one(pg)
    .await?)
}

/// Forgets a read's failures (it has now been read).
pub async fn clear_failure(
    pg: &PgPool,
    address: &str,
    kind: &str,
    key: &str,
) -> anyhow::Result<()> {
    sqlx::query(
        "DELETE FROM community_wallet_reads WHERE address = $1 AND kind = $2 AND key = $3 || $4",
    )
    .bind(address)
    .bind(kind)
    .bind(FAILED_KEY)
    .bind(key)
    .execute(pg)
    .await?;
    Ok(())
}

/// Which (address, key) of `kind` were read (not failed) since `since`.
pub async fn read_keys_since(
    pg: &PgPool,
    kind: &str,
    addresses: &[String],
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<(String, String)>> {
    Ok(sqlx::query_as(
        "SELECT address, key FROM community_wallet_reads
         WHERE kind = $1 AND address = ANY($2) AND read_at >= $3 AND state <> 'failed'",
    )
    .bind(kind)
    .bind(addresses)
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// Prunes reads older than `before`, funding aside (a wallet's first SOL
/// never changes; a failed funding read is pruned like the others).
pub async fn prune_reads(pg: &PgPool, before: DateTime<Utc>) -> anyhow::Result<u64> {
    Ok(sqlx::query(
        "DELETE FROM community_wallet_reads
         WHERE (kind NOT IN ('funding', 'life_first') OR state = 'failed') AND read_at < $1",
    )
    .bind(before)
    .execute(pg)
    .await?
    .rows_affected())
}

/// A per-exchange deposit check.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct ExchangeCheck {
    pub exchange: String,
    pub result: String,
    pub method: String,
    pub facts: Value,
    pub evidence: Vec<String>,
    pub credits: i32,
    pub checked_at: DateTime<Utc>,
}

pub async fn put_exchange_check(pg: &PgPool, c: &ExchangeCheck) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO community_wallet_exchange_checks
             (exchange, result, method, facts, evidence, credits, checked_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(&c.exchange)
    .bind(&c.result)
    .bind(&c.method)
    .bind(&c.facts)
    .bind(&c.evidence)
    .bind(c.credits)
    .bind(c.checked_at)
    .fetch_one(pg)
    .await?)
}

/// The latest check of every exchange.
pub async fn exchange_checks(pg: &PgPool) -> anyhow::Result<Vec<ExchangeCheck>> {
    Ok(sqlx::query_as(
        "SELECT DISTINCT ON (exchange) exchange, result, method, facts, evidence, credits, checked_at
         FROM community_wallet_exchange_checks ORDER BY exchange, checked_at DESC, id DESC",
    )
    .fetch_all(pg)
    .await?)
}

/// The money paths' candidates from a run: the members of its coordination
/// groups (the strongest, most robust and largest first), then the ends of
/// its behavioural and fingerprint links (the strongest first; co-trading
/// links by their adjusted chance), each address once, at most `limit`.
pub async fn candidates(pg: &PgPool, run: i64, limit: i64) -> anyhow::Result<Vec<String>> {
    let groups: Vec<(Vec<String>,)> = sqlx::query_as(
        "SELECT members FROM community_forensics_groups WHERE run_id = $1 AND kind = 'coordination'
         ORDER BY CASE strength WHEN 'strong' THEN 0 WHEN 'moderate' THEN 1 ELSE 2 END,
                  robustness DESC, size DESC, gid
         LIMIT $2",
    )
    .bind(run)
    .bind(limit)
    .fetch_all(pg)
    .await?;
    let links: Vec<(String, String)> = sqlx::query_as(
        "SELECT a, b FROM community_forensics_links WHERE run_id = $1 AND channel = 'coordination'
         ORDER BY CASE strength WHEN 'strong' THEN 0 WHEN 'moderate' THEN 1 ELSE 2 END,
                  (facts->'statistic'->>'q')::float8 ASC NULLS LAST, type, a, b
         LIMIT $2",
    )
    .bind(run)
    .bind(limit)
    .fetch_all(pg)
    .await?;
    let mut out: Vec<String> = vec![];
    let mut push = |w: String| {
        if !out.contains(&w) {
            out.push(w);
        }
    };
    for (m,) in groups {
        for w in m {
            push(w);
        }
    }
    for (a, b) in links {
        push(a);
        push(b);
    }
    out.truncate(limit.max(0) as usize);
    Ok(out)
}
