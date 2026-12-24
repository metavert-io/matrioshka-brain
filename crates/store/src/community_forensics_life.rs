//! Wallet Forensics' whole-life reports (migration 9049): the latest report
//! per coin, and which coin to read next. Engine:
//! `crates/service/src/community/forensics/life/`; spec:
//! docs/ownership-2.md §7c.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;

/// A coin's stored report.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct LifeRow {
    pub mint: String,
    pub symbol: Option<String>,
    pub report: Option<Value>,
    pub credits: i32,
    pub built_at: Option<DateTime<Utc>>,
    pub tried_at: DateTime<Utc>,
    pub error: Option<String>,
}

pub async fn get(pg: &PgPool, mint: &str) -> anyhow::Result<Option<LifeRow>> {
    Ok(sqlx::query_as(
        "SELECT mint, symbol, report, credits, built_at, tried_at, error
         FROM community_forensics_life WHERE mint = $1",
    )
    .bind(mint)
    .fetch_optional(pg)
    .await?)
}

/// Stores a report in place of the coin's earlier one.
pub async fn put(
    pg: &PgPool,
    mint: &str,
    symbol: Option<&str>,
    report: &Value,
    credits: i64,
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_forensics_life (mint, symbol, report, credits, built_at, tried_at)
         VALUES ($1, $2, $3, $4, $5, $5)
         ON CONFLICT (mint) DO UPDATE SET symbol = EXCLUDED.symbol, report = EXCLUDED.report,
             credits = EXCLUDED.credits, built_at = EXCLUDED.built_at, tried_at = EXCLUDED.tried_at,
             error = NULL",
    )
    .bind(mint)
    .bind(symbol)
    .bind(report)
    .bind(credits as i32)
    .bind(at)
    .execute(pg)
    .await?;
    Ok(())
}

/// A read that made no report: the one there was stays.
pub async fn failed(
    pg: &PgPool,
    mint: &str,
    symbol: Option<&str>,
    why: &str,
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_forensics_life (mint, symbol, tried_at, error)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (mint) DO UPDATE SET tried_at = EXCLUDED.tried_at, error = EXCLUDED.error",
    )
    .bind(mint)
    .bind(symbol)
    .bind(at)
    .bind(why)
    .execute(pg)
    .await?;
    Ok(())
}

/// A coin to read next.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Next {
    pub mint: String,
    pub pool: String,
    pub symbol: Option<String>,
    /// A holder (or the owner) asked for this coin.
    pub asked: bool,
}

/// The coin to read next: one asked for since `since` first, then the one
/// most wallets bought early among run `run`'s reports; graduated before
/// `settled`, without a report (or, last, with one
/// from before the five questions), and not tried since `retry`. Never `own`.
pub async fn next(
    pg: &PgPool,
    own: &str,
    run: Option<i64>,
    since: DateTime<Utc>,
    settled: DateTime<Utc>,
    retry: DateTime<Utc>,
) -> anyhow::Result<Option<Next>> {
    Ok(sqlx::query_as(
        "WITH want AS (
             SELECT mint, true AS asked, min(requested_at) AS at, 0 AS buyers
             FROM community_wallet_requests WHERE requested_at >= $3 GROUP BY mint
             UNION ALL
             SELECT mint, false, NULL, coalesce(buyers, 0)
             FROM community_forensics_run_coins WHERE run_id = $2 AND full_map IS NOT NULL
         )
         SELECT w.mint, g.pool, g.symbol, w.asked
         FROM want w
         JOIN LATERAL (SELECT pool, symbol, graduated_at FROM community_graduations
                       WHERE mint = w.mint ORDER BY graduated_at DESC LIMIT 1) g ON true
         LEFT JOIN community_forensics_life l ON l.mint = w.mint
         WHERE w.mint <> $1 AND g.graduated_at <= $4
           AND (l.mint IS NULL OR ((l.report IS NULL OR NOT l.report ? 'signals') AND l.tried_at < $5))
         ORDER BY w.asked DESC, (l.report IS NOT NULL), w.at NULLS LAST, w.buyers DESC, w.mint LIMIT 1",
    )
    .bind(own)
    .bind(run)
    .bind(since)
    .bind(settled)
    .bind(retry)
    .fetch_optional(pg)
    .await?)
}

/// A graduate a wallet created, as the graduation named it.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Launched {
    pub mint: String,
    pub symbol: Option<String>,
    pub graduated_at: DateTime<Utc>,
}

/// The graduates the brain saw `creator` create, newest first (at most 200).
/// A payer named only by a first transaction (`origins`) doesn't count: it is
/// often a launch service.
pub async fn launches(pg: &PgPool, creator: &str) -> anyhow::Result<Vec<Launched>> {
    Ok(sqlx::query_as(
        "SELECT mint, symbol, graduated_at FROM (
             SELECT DISTINCT ON (g.mint) g.mint, g.symbol, g.graduated_at
             FROM community_coin_creators c JOIN community_graduations g ON g.mint = c.mint
             WHERE c.creator = $1 AND c.source <> 'origins'
             ORDER BY g.mint, g.graduated_at) x
         ORDER BY graduated_at DESC LIMIT 200",
    )
    .bind(creator)
    .fetch_all(pg)
    .await?)
}

/// How many graduates each of `wallets` created, where any.
pub async fn creator_counts(pg: &PgPool, wallets: &[String]) -> anyhow::Result<Vec<(String, i64)>> {
    Ok(sqlx::query_as(
        "SELECT c.creator, count(DISTINCT c.mint)
         FROM community_coin_creators c JOIN community_graduations g ON g.mint = c.mint
         WHERE c.creator = ANY($1) AND c.source <> 'origins' GROUP BY 1",
    )
    .bind(wallets)
    .fetch_all(pg)
    .await?)
}
