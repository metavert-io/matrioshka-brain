//! Community edition: what Ask's viral lookups read and keep (migration
//! 9010): graduates with their looks, first
//! screens and moves (read only); the split-supply facts filled in on older
//! looks from their stored holders' answers; a wallet's coins read from
//! Solana for `my_bags` (cached, a few reads a day); and a coin's origins
//! for `coin_origins` (cached for good, a few a day).

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use sqlx::PgPool;

/// A graduate: its pool and mint, names, when, its graduation transaction,
/// and what its pool started with (SOL, and the coin's raw tokens).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct GradRow {
    pub pool: String,
    pub mint: String,
    pub symbol: Option<String>,
    pub name: Option<String>,
    pub graduated_at: DateTime<Utc>,
    pub signature: String,
    pub sol_start: f64,
    pub base_raw: f64,
}

const GRAD_COLS: &str = "pool, mint, symbol, name, graduated_at, signature,
    quote_raw::float8 / 1e9 AS sol_start, base_raw::float8 AS base_raw";

/// Graduates from `from` to `to` (newest first, at most `limit`), pools in
/// `exclude` left out, and only those whose pool started with SOL.
pub async fn graduates_between(
    pg: &PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    exclude: &[String],
    limit: i64,
) -> anyhow::Result<Vec<GradRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GRAD_COLS} FROM community_graduations
         WHERE graduated_at >= $1 AND graduated_at < $2 AND quote_raw > 0 AND NOT (pool = ANY($3))
         ORDER BY graduated_at DESC LIMIT $4"
    )))
    .bind(from)
    .bind(to)
    .bind(exclude)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// The graduates among `mints` (a coin graduates once).
pub async fn graduates_of_mints(
    pg: &PgPool,
    mints: &[String],
    exclude: &[String],
) -> anyhow::Result<Vec<GradRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GRAD_COLS} FROM community_graduations
         WHERE mint = ANY($1) AND quote_raw > 0 AND NOT (pool = ANY($2))
         ORDER BY graduated_at DESC"
    )))
    .bind(mints)
    .bind(exclude)
    .fetch_all(pg)
    .await?)
}

/// The graduate of one mint, if the brain saw it graduate.
pub async fn graduate_of_mint(pg: &PgPool, mint: &str) -> anyhow::Result<Option<GradRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GRAD_COLS} FROM community_graduations WHERE mint = $1 ORDER BY graduated_at LIMIT 1"
    )))
    .bind(mint)
    .fetch_optional(pg)
    .await?)
}

/// A look at a graduate (the first looks and the longer ones).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct LookRow {
    pub pool: String,
    pub stage: String,
    pub at: DateTime<Utc>,
    pub facts: Value,
}

/// Every look at `pools`, oldest first.
pub async fn looks_of(pg: &PgPool, pools: &[String]) -> anyhow::Result<Vec<LookRow>> {
    Ok(sqlx::query_as(
        "SELECT pool, stage, at, facts FROM community_looks WHERE pool = ANY($1)
         UNION ALL
         SELECT pool, stage, at, facts FROM community_long_looks WHERE pool = ANY($1)
         ORDER BY at",
    )
    .bind(pools)
    .fetch_all(pg)
    .await?)
}

/// A graduate's first check after graduating (the 15-minute one).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct ScreenRow {
    pub pool: String,
    pub at: DateTime<Utc>,
    pub pass: bool,
    pub rules: Value,
}

/// The first check of each of `pools` after it graduated.
pub async fn first_screens(pg: &PgPool, pools: &[String]) -> anyhow::Result<Vec<ScreenRow>> {
    Ok(sqlx::query_as(
        "SELECT DISTINCT ON (s.pool) s.pool, s.at, s.pass, s.rules
         FROM screens s JOIN community_graduations g ON g.pool = s.pool
         WHERE s.pool = ANY($1) AND s.at >= g.graduated_at
         ORDER BY s.pool, s.at, s.id",
    )
    .bind(pools)
    .fetch_all(pg)
    .await?)
}

/// Money moving out of a watched pool (an outflow or a sharp drop).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct MoveRow {
    pub pool: String,
    pub kind: String,
    pub at: DateTime<Utc>,
    pub sol: f64,
    pub before_sol: f64,
    pub after_sol: f64,
}

/// The outflows and drops of `pools`, oldest first.
pub async fn outflows_of(pg: &PgPool, pools: &[String]) -> anyhow::Result<Vec<MoveRow>> {
    Ok(sqlx::query_as(
        "SELECT pool, kind, at, sol, before_sol, after_sol FROM community_moves
         WHERE pool = ANY($1) AND kind IN ('outflow', 'drop') ORDER BY at",
    )
    .bind(pools)
    .fetch_all(pg)
    .await?)
}

/// The SOL in a pool read from its reserves, per minute from `from` to
/// `to`: (minute, the most, the least, the last).
pub async fn pool_sol_minutes(
    pg: &PgPool,
    pool: &str,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Vec<(DateTime<Utc>, f64, f64, f64)>> {
    Ok(sqlx::query_as(
        "SELECT time_bucket('1 minute', event_time) AS t,
                max(quote_raw)::float8 / 1e9, min(quote_raw)::float8 / 1e9,
                last(quote_raw, event_time)::float8 / 1e9
         FROM pool_reserves
         WHERE pool = $1 AND event_time >= $2 AND event_time <= $3 AND available_at <= $3
         GROUP BY 1 ORDER BY 1",
    )
    .bind(pool)
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?)
}

// ---- split supply on older looks ----

/// A look without its split-supply facts yet: pool, stage, facts and the
/// stored answers they came from.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Unsplit {
    pub pool: String,
    pub stage: String,
    pub facts: Value,
    pub evidence: Value,
    pub base_vault: String,
}

/// Looks taken since `since` whose facts don't say whether the supply was
/// split (taken before the check existed), newest first.
pub async fn looks_unsplit(
    pg: &PgPool,
    since: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<Unsplit>> {
    Ok(sqlx::query_as(
        "SELECT l.pool, l.stage, l.facts, l.evidence, g.base_vault
         FROM community_looks l JOIN community_graduations g ON g.pool = l.pool
         WHERE l.at >= $1 AND NOT (l.facts ? 'split_checked')
         ORDER BY l.at DESC LIMIT $2",
    )
    .bind(since)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Adds `patch`'s keys to a look's facts.
pub async fn patch_look(pg: &PgPool, pool: &str, stage: &str, patch: &Value) -> anyhow::Result<()> {
    sqlx::query("UPDATE community_looks SET facts = facts || $3 WHERE pool = $1 AND stage = $2")
        .bind(pool)
        .bind(stage)
        .bind(patch)
        .execute(pg)
        .await?;
    Ok(())
}

// ---- my_bags ----

/// A wallet's coins as last read from Solana: the mints it held (no
/// amounts), when, the answers' evidence, and today's reads.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Bags {
    pub wallet: String,
    pub day: NaiveDate,
    pub reads: i32,
    pub at: Option<DateTime<Utc>>,
    pub mints: Value,
    pub evidence: Value,
}

pub async fn bags(pg: &PgPool, wallet: &str) -> anyhow::Result<Option<Bags>> {
    Ok(sqlx::query_as(
        "SELECT wallet, day, reads, at, mints, evidence FROM community_bags WHERE wallet = $1",
    )
    .bind(wallet)
    .fetch_optional(pg)
    .await?)
}

/// What came of asking for a read of a wallet's coins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BagsTake {
    /// Counted: the wallet's reads today so far.
    Taken(i32),
    /// The wallet's reads today are used.
    WalletFull,
    /// The site's reads today are used.
    SiteFull,
}

/// Takes one of the wallet's reads for `day` (at most `per_wallet`, and at
/// most `per_day` for the whole site), in one transaction under a lock, so
/// asks at the same time can't pass either cap.
pub async fn take_bags_read(
    pg: &PgPool,
    wallet: &str,
    day: NaiveDate,
    per_wallet: i32,
    per_day: i64,
) -> anyhow::Result<BagsTake> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_bags'))")
        .execute(&mut *tx)
        .await?;
    let (site,): (i64,) =
        sqlx::query_as("SELECT coalesce(sum(reads), 0)::int8 FROM community_bags WHERE day = $1")
            .bind(day)
            .fetch_one(&mut *tx)
            .await?;
    let mine: Option<i32> =
        sqlx::query_scalar("SELECT reads FROM community_bags WHERE wallet = $1 AND day = $2")
            .bind(wallet)
            .bind(day)
            .fetch_optional(&mut *tx)
            .await?;
    let out = if mine.unwrap_or(0) >= per_wallet {
        BagsTake::WalletFull
    } else if site >= per_day {
        BagsTake::SiteFull
    } else {
        let n: i32 = sqlx::query_scalar(
            "INSERT INTO community_bags (wallet, day, reads) VALUES ($1, $2, 1)
             ON CONFLICT (wallet) DO UPDATE
                SET reads = CASE WHEN community_bags.day = $2 THEN community_bags.reads + 1 ELSE 1 END,
                    day = $2
             RETURNING reads",
        )
        .bind(wallet)
        .bind(day)
        .fetch_one(&mut *tx)
        .await?;
        BagsTake::Taken(n)
    };
    tx.commit().await?;
    Ok(out)
}

/// Keeps what a read found.
pub async fn put_bags(
    pg: &PgPool,
    wallet: &str,
    at: DateTime<Utc>,
    mints: &Value,
    evidence: &Value,
) -> anyhow::Result<()> {
    sqlx::query("UPDATE community_bags SET at = $2, mints = $3, evidence = $4 WHERE wallet = $1")
        .bind(wallet)
        .bind(at)
        .bind(mints)
        .bind(evidence)
        .execute(pg)
        .await?;
    Ok(())
}

/// Forgets wallets' coins read before `before`.
pub async fn prune_bags(pg: &PgPool, before: DateTime<Utc>) -> anyhow::Result<u64> {
    Ok(
        sqlx::query("DELETE FROM community_bags WHERE coalesce(at, '-infinity') < $1 AND day < $2")
            .bind(before)
            .bind(before.date_naive())
            .execute(pg)
            .await?
            .rows_affected(),
    )
}

// ---- coin_origins ----

/// A coin's origins: read once and kept for good (`done`), being read
/// (`running`) or not read (`failed`, tried again on a later day).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Origin {
    pub mint: String,
    pub state: String,
    pub requested_at: DateTime<Utc>,
    pub done_at: Option<DateTime<Utc>>,
    pub result: Option<Value>,
    pub reads: i32,
}

pub async fn origin(pg: &PgPool, mint: &str) -> anyhow::Result<Option<Origin>> {
    Ok(sqlx::query_as(
        "SELECT mint, state, requested_at, done_at, result, reads FROM community_origins WHERE mint = $1",
    )
    .bind(mint)
    .fetch_optional(pg)
    .await?)
}

/// What came of asking to read a coin's origins.
#[derive(Clone, Debug, PartialEq)]
pub enum Take {
    /// Counted: read it now.
    Taken,
    /// Already read, or being read.
    Known(Origin),
    /// Today's coins site-wide are used.
    SiteFull,
    /// The wallet's coins today are used.
    WalletFull,
}

/// Counts a coin's origins read for `wallet` on `now`'s UTC day, under the
/// caps, in one transaction (a lock, so asks at the same time can't pass
/// them). A coin read before (or being read) is never counted again; one
/// that failed on an earlier day is tried again; a `running` one older than
/// `stale` (a read cut off part way) is tried again at once, any day.
pub async fn take_origin(
    pg: &PgPool,
    mint: &str,
    wallet: &str,
    now: DateTime<Utc>,
    per_day: i64,
    per_wallet: i64,
    stale: chrono::Duration,
) -> anyhow::Result<Take> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_origins'))")
        .execute(&mut *tx)
        .await?;
    let day_start = now
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc())
        .unwrap_or(now);
    let known: Option<Origin> = sqlx::query_as(
        "SELECT mint, state, requested_at, done_at, result, reads FROM community_origins WHERE mint = $1",
    )
    .bind(mint)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(o) = &known {
        // A read cut off part way (a restart) is tried again once it is
        // stale, the same day too; a failed one on a later day.
        let stale_run = o.state == "running" && o.requested_at < now - stale;
        let retry = stale_run || (o.state == "failed" && o.requested_at < day_start);
        if !retry {
            tx.commit().await?;
            return Ok(Take::Known(o.clone()));
        }
    }
    // The coin's own row is used again, so it isn't counted twice.
    let (site, mine): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE wallet = $2) FROM community_origins
         WHERE requested_at >= $1 AND mint <> $3",
    )
    .bind(day_start)
    .bind(wallet)
    .bind(mint)
    .fetch_one(&mut *tx)
    .await?;
    if site >= per_day {
        tx.commit().await?;
        return Ok(Take::SiteFull);
    }
    if mine >= per_wallet {
        tx.commit().await?;
        return Ok(Take::WalletFull);
    }
    sqlx::query(
        "INSERT INTO community_origins (mint, state, wallet, requested_at) VALUES ($1, 'running', $2, $3)
         ON CONFLICT (mint) DO UPDATE SET state = 'running', wallet = $2, requested_at = $3,
             done_at = NULL, result = NULL, evidence = '[]', reads = 0",
    )
    .bind(mint)
    .bind(wallet)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Take::Taken)
}

/// Records what reading a coin's origins found (or that it failed).
pub async fn finish_origin(
    pg: &PgPool,
    mint: &str,
    state: &str,
    result: Option<&Value>,
    evidence: &Value,
    reads: i32,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_origins SET state = $2, result = $3, evidence = $4, reads = $5, done_at = $6
         WHERE mint = $1",
    )
    .bind(mint)
    .bind(state)
    .bind(result)
    .bind(evidence)
    .bind(reads)
    .bind(now)
    .execute(pg)
    .await?;
    Ok(())
}

/// Coins read today, site-wide and by `wallet` (for the lookup's words).
pub async fn origins_today(
    pg: &PgPool,
    day: NaiveDate,
    wallet: &str,
) -> anyhow::Result<(i64, i64)> {
    let start = day.and_hms_opt(0, 0, 0).map(|d| d.and_utc());
    Ok(sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE wallet = $2) FROM community_origins WHERE requested_at >= $1",
    )
    .bind(start)
    .bind(wallet)
    .fetch_one(pg)
    .await?)
}

/// Each pool's symbol from the pools table's name ("USQR / SOL"), for
/// graduates whose own record has none.
pub async fn pool_symbols(
    pg: &PgPool,
    pools: &[String],
) -> anyhow::Result<HashMap<String, String>> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT address, nullif(split_part(name, ' / ', 1), '') FROM pools WHERE address = ANY($1)",
    )
    .bind(pools)
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(p, s)| s.map(|s| (p, s)))
        .collect())
}
