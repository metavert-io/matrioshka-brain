//! Community edition: more ways to size the narratives (migration
//! 9035). Volume (GeckoTerminal's 24-hour pool volume, read every few hours
//! through the governor), SOL still in pools (the looks the brain already
//! reads, `narrative_pool_sol`), and a narrative's coins in a window.
//!
//! - [`due_pools`]: the graduates of the last 28 days still alive at their
//!   latest look (pool SOL at or above a floor), newest first; a graduate
//!   with no look yet counts while it is under an hour old.
//! - [`start_run`], [`finish_run`], [`runs`], [`run_for`]: one read per clock
//!   slot; [`put_readings`] its readings; [`prune`] old ones.
//! - [`volume_by_pool`]: each pool's 24-hour SOL volume nearest each point
//!   (within a tolerance), summed per pool, for two sets of points (a window
//!   and the window before; every reading counts, a partial read's too);
//!   [`covered`]: which points a finished read is near. The 24-hour window
//!   instead takes the latest finished read at or before each of its points
//!   ([`latest_done_runs`], [`volume_of_runs`]).
//! - [`outside_refund`]: gives back a call counted but never made.
//! - [`tag_volume`], [`tag_pool_sol`]: per tag, the two windows' volume and
//!   SOL in pools.
//! - [`tag_coins`]: a tag's coins that started in a window or whose pools
//!   traded in it, with what the coin treemap shows.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use sqlx::PgPool;

/// A pool due a volume read.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct DuePool {
    pub pool: String,
    pub mint: String,
    pub graduated_at: DateTime<Utc>,
}

/// The graduates since `since` whose latest look's SOL is at least `floor`
/// (or that have no look yet and graduated within the hour before `now`),
/// `own` mints left out, newest first.
pub async fn due_pools(
    pg: &PgPool,
    now: DateTime<Utc>,
    since: DateTime<Utc>,
    floor: f64,
    own: &[String],
) -> anyhow::Result<Vec<DuePool>> {
    Ok(sqlx::query_as(
        "SELECT pool, mint, graduated_at FROM narrative_pool_sol
         WHERE graduated_at >= $1 AND graduated_at <= $2
           AND (sol >= $3 OR (sol IS NULL AND graduated_at > $2 - interval '1 hour'))
           AND NOT (mint = ANY($4))
         ORDER BY graduated_at DESC, pool",
    )
    .bind(since)
    .bind(now)
    .bind(floor)
    .bind(own)
    .fetch_all(pg)
    .await?)
}

/// One read of the pools' volume.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct VolumeRun {
    pub id: i64,
    pub slot: DateTime<Utc>,
    pub at: DateTime<Utc>,
    pub due: i32,
    pub planned: i32,
    pub read: i32,
    pub calls: i32,
    pub state: String,
    pub note: Option<String>,
    pub finished_at: Option<DateTime<Utc>>,
}

const RUN_COLS: &str = "id, slot, at, due, planned, read, calls, state, note, finished_at";

/// Starts the read for `slot`: its id, or `None` when that slot was read
/// (or is being read) already.
pub async fn start_run(
    pg: &PgPool,
    slot: DateTime<Utc>,
    at: DateTime<Utc>,
    due: i32,
    planned: i32,
) -> anyhow::Result<Option<i64>> {
    Ok(sqlx::query_scalar(
        "INSERT INTO community_volume_runs (slot, at, due, planned) VALUES ($1, $2, $3, $4)
         ON CONFLICT (slot) DO NOTHING RETURNING id",
    )
    .bind(slot)
    .bind(at)
    .bind(due)
    .bind(planned)
    .fetch_optional(pg)
    .await?)
}

/// Ends a read: what it read, the calls it made, how it ended and why.
pub async fn finish_run(
    pg: &PgPool,
    id: i64,
    read: i32,
    calls: i32,
    state: &str,
    note: Option<&str>,
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_volume_runs SET read = $2, calls = $3, state = $4, note = $5, finished_at = $6
         WHERE id = $1",
    )
    .bind(id)
    .bind(read)
    .bind(calls)
    .bind(state)
    .bind(note)
    .bind(at)
    .execute(pg)
    .await?;
    Ok(())
}

/// The read for `slot`, if any.
pub async fn run_for(pg: &PgPool, slot: DateTime<Utc>) -> anyhow::Result<Option<VolumeRun>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLS} FROM community_volume_runs WHERE slot = $1"
    )))
    .bind(slot)
    .fetch_optional(pg)
    .await?)
}

/// The latest `n` reads, newest first.
pub async fn runs(pg: &PgPool, n: i64) -> anyhow::Result<Vec<VolumeRun>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLS} FROM community_volume_runs ORDER BY slot DESC LIMIT $1"
    )))
    .bind(n)
    .fetch_all(pg)
    .await?)
}

/// The first finished (`done`) read, if any: volume is known from then on.
pub async fn first_done(pg: &PgPool) -> anyhow::Result<Option<DateTime<Utc>>> {
    Ok(
        sqlx::query_scalar("SELECT min(at) FROM community_volume_runs WHERE state = 'done'")
            .fetch_one(pg)
            .await?,
    )
}

/// A pool's 24-hour volume as read.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub pool: String,
    pub at: DateTime<Utc>,
    pub h24_usd: f64,
    pub sol_usd: f64,
    pub sol_usd_source: &'static str,
    pub reserve_usd: Option<f64>,
    pub evidence: Vec<u8>,
    pub evidence_index: i32,
}

/// Stores a read's readings (a pool read twice at the same instant keeps
/// the first). How many were stored.
pub async fn put_readings(pg: &PgPool, run: i64, rows: &[Reading]) -> anyhow::Result<u64> {
    let mut n = 0;
    for r in rows {
        n += sqlx::query(
            "INSERT INTO community_pool_volume (pool, at, run_id, h24_usd, sol_usd, sol_usd_source,
                                                reserve_usd, evidence, evidence_index)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) ON CONFLICT DO NOTHING",
        )
        .bind(&r.pool)
        .bind(r.at)
        .bind(run)
        .bind(r.h24_usd)
        .bind(r.sol_usd)
        .bind(r.sol_usd_source)
        .bind(r.reserve_usd)
        .bind(&r.evidence)
        .bind(r.evidence_index)
        .execute(pg)
        .await?
        .rows_affected();
    }
    Ok(n)
}

/// Removes readings (and reads) older than `before`.
pub async fn prune(pg: &PgPool, before: DateTime<Utc>) -> anyhow::Result<u64> {
    let n = sqlx::query("DELETE FROM community_pool_volume WHERE at < $1")
        .bind(before)
        .execute(pg)
        .await?
        .rows_affected();
    sqlx::query("DELETE FROM community_volume_runs WHERE at < $1")
        .bind(before)
        .execute(pg)
        .await?;
    Ok(n)
}

/// A pool's SOL volume over a window's points and the window before's.
#[derive(Clone, Debug, Default, PartialEq, sqlx::FromRow)]
pub struct PoolVolume {
    pub pool: String,
    pub now: f64,
    pub prev: f64,
}

/// Each pool's 24-hour SOL volume at each point (the reading nearest it,
/// within `tol`), summed over `now` and over `prev` points.
pub async fn volume_by_pool(
    pg: &PgPool,
    now: &[DateTime<Utc>],
    prev: &[DateTime<Utc>],
    tol: Duration,
) -> anyhow::Result<Vec<PoolVolume>> {
    let mut at: Vec<DateTime<Utc>> = now.to_vec();
    at.extend_from_slice(prev);
    let is_now: Vec<bool> = (0..at.len()).map(|i| i < now.len()).collect();
    if at.is_empty() {
        return Ok(vec![]);
    }
    let (lo, hi) = (
        at.iter().min().copied().unwrap_or_default() - tol,
        at.iter().max().copied().unwrap_or_default() + tol,
    );
    Ok(sqlx::query_as(
        "WITH p AS (SELECT * FROM unnest($1::timestamptz[], $2::bool[]) AS p(at, now)),
         r AS (
             SELECT DISTINCT ON (v.pool, p.at) v.pool, p.now, v.h24_sol
             FROM p JOIN community_pool_volume v
               ON v.at >= p.at - $3 AND v.at <= p.at + $3 AND v.at >= $4 AND v.at <= $5
             ORDER BY v.pool, p.at, abs(extract(epoch FROM v.at - p.at)), v.at
         )
         SELECT pool,
                coalesce(sum(h24_sol) FILTER (WHERE now), 0)::float8 AS now,
                coalesce(sum(h24_sol) FILTER (WHERE NOT now), 0)::float8 AS prev
         FROM r GROUP BY pool ORDER BY pool",
    )
    .bind(&at)
    .bind(&is_now)
    .bind(tol)
    .bind(lo)
    .bind(hi)
    .fetch_all(pg)
    .await?)
}

/// For each point, the latest finished (`done`) read that started at or
/// before it and no more than `max_age` before it (the 24-hour window's
/// points: its readings are each pool's latest 24-hour volume then).
pub async fn latest_done_runs(
    pg: &PgPool,
    points: &[DateTime<Utc>],
    max_age: Duration,
) -> anyhow::Result<Vec<Option<i64>>> {
    if points.is_empty() {
        return Ok(vec![]);
    }
    let rows: Vec<(DateTime<Utc>, Option<i64>)> = sqlx::query_as(
        "SELECT p.at, (SELECT r.id FROM community_volume_runs r
                       WHERE r.state = 'done' AND r.at <= p.at AND r.at >= p.at - $2
                       ORDER BY r.at DESC LIMIT 1)
         FROM unnest($1::timestamptz[]) AS p(at)",
    )
    .bind(points)
    .bind(max_age)
    .fetch_all(pg)
    .await?;
    let by: HashMap<DateTime<Utc>, Option<i64>> = rows.into_iter().collect();
    Ok(points
        .iter()
        .map(|p| by.get(p).copied().flatten())
        .collect())
}

/// Each pool's 24-hour SOL volume as read by the `now` reads and by the
/// `prev` reads, summed per pool.
pub async fn volume_of_runs(
    pg: &PgPool,
    now: &[i64],
    prev: &[i64],
) -> anyhow::Result<Vec<PoolVolume>> {
    if now.is_empty() && prev.is_empty() {
        return Ok(vec![]);
    }
    Ok(sqlx::query_as(
        "SELECT pool,
                coalesce(sum(h24_sol) FILTER (WHERE run_id = ANY($1)), 0)::float8 AS now,
                coalesce(sum(h24_sol) FILTER (WHERE run_id = ANY($2)), 0)::float8 AS prev
         FROM community_pool_volume WHERE run_id = ANY($1) OR run_id = ANY($2)
         GROUP BY pool ORDER BY pool",
    )
    .bind(now)
    .bind(prev)
    .fetch_all(pg)
    .await?)
}

/// Gives back calls counted in `community_outside_reads` that were never
/// made (the governor refused them).
pub async fn outside_refund(
    pg: &PgPool,
    day: chrono::NaiveDate,
    kind: &str,
    n: i64,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_outside_reads SET n = greatest(n - $3, 0) WHERE day = $1 AND kind = $2",
    )
    .bind(day)
    .bind(kind)
    .bind(n as i32)
    .execute(pg)
    .await?;
    Ok(())
}

/// For each point, whether a finished (`done`) read started within `tol`
/// of it.
pub async fn covered(
    pg: &PgPool,
    points: &[DateTime<Utc>],
    tol: Duration,
) -> anyhow::Result<Vec<bool>> {
    if points.is_empty() {
        return Ok(vec![]);
    }
    let rows: Vec<(DateTime<Utc>, bool)> = sqlx::query_as(
        "SELECT p.at, EXISTS (SELECT 1 FROM community_volume_runs r
                              WHERE r.state = 'done' AND r.at >= p.at - $2 AND r.at <= p.at + $2)
         FROM unnest($1::timestamptz[]) AS p(at)",
    )
    .bind(points)
    .bind(tol)
    .fetch_all(pg)
    .await?;
    let by: HashMap<DateTime<Utc>, bool> = rows.into_iter().collect();
    Ok(points
        .iter()
        .map(|p| by.get(p).copied().unwrap_or(false))
        .collect())
}

/// A tag's volume over a window and the window before (SOL), and how many
/// of its coins traded in each.
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct TagVolume {
    pub slug: String,
    pub now: f64,
    pub prev: f64,
    pub coins_now: i32,
    pub coins_prev: i32,
}

/// Every tag's volume from `pools` ([`volume_by_pool`]): each pool's coin
/// (a graduate whose narrative was read, as `narrative_coins` lists it,
/// started since `since`) counted in its tags.
pub async fn tag_volume(
    pg: &PgPool,
    pools: &[PoolVolume],
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<TagVolume>> {
    if pools.is_empty() {
        return Ok(vec![]);
    }
    let names: Vec<&str> = pools.iter().map(|p| p.pool.as_str()).collect();
    let now: Vec<f64> = pools.iter().map(|p| p.now).collect();
    let prev: Vec<f64> = pools.iter().map(|p| p.prev).collect();
    Ok(sqlx::query_as(
        "WITH v AS (SELECT * FROM unnest($1::text[], $2::float8[], $3::float8[]) AS v(pool, now, prev))
         SELECT l.slug,
                coalesce(sum(v.now), 0)::float8 AS now,
                coalesce(sum(v.prev), 0)::float8 AS prev,
                count(*) FILTER (WHERE v.now > 0)::int AS coins_now,
                count(*) FILTER (WHERE v.prev > 0)::int AS coins_prev
         FROM v
         JOIN narrative_coins c ON c.pool = v.pool AND c.graduated AND c.started_at >= $4
         JOIN community_tag_links l ON l.kind = 'coin' AND l.ref = c.mint
         GROUP BY l.slug ORDER BY l.slug",
    )
    .bind(&names)
    .bind(&now)
    .bind(&prev)
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// A tag's SOL in pools over a window and the window before: the coins that
/// started in each, at their pools' latest looks, and how many of them were
/// looked at.
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct TagPoolSol {
    pub slug: String,
    pub now: f64,
    pub prev: f64,
    pub looked_now: i32,
    pub looked_prev: i32,
}

/// Every tag with coins in `[from, to)`: SOL in the pools of its coins that
/// started in `[mid, to)` and in `[from, mid)`, at each pool's latest look.
pub async fn tag_pool_sol(
    pg: &PgPool,
    from: DateTime<Utc>,
    mid: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Vec<TagPoolSol>> {
    Ok(sqlx::query_as(
        "WITH c AS (
             SELECT l.slug, n.started_at >= $2 AS now, s.sol
             FROM community_tag_links l
             JOIN narrative_coins n ON l.kind = 'coin' AND l.ref = n.mint
             JOIN narrative_pool_sol s ON s.mint = n.mint AND s.sol IS NOT NULL
             WHERE n.started_at >= $1 AND n.started_at < $3
         )
         SELECT slug,
                coalesce(sum(sol) FILTER (WHERE now), 0)::float8 AS now,
                coalesce(sum(sol) FILTER (WHERE NOT now), 0)::float8 AS prev,
                count(*) FILTER (WHERE now)::int AS looked_now,
                count(*) FILTER (WHERE NOT now)::int AS looked_prev
         FROM c GROUP BY slug ORDER BY slug",
    )
    .bind(from)
    .bind(mid)
    .bind(to)
    .fetch_all(pg)
    .await?)
}

/// One of a tag's coins with what the coin treemap shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct WindowCoin {
    pub mint: String,
    pub pool: Option<String>,
    pub symbol: Option<String>,
    pub name: Option<String>,
    pub started_at: DateTime<Utc>,
    pub graduated: bool,
    pub graduated_at: Option<DateTime<Utc>>,
    pub creator_known: bool,
    pub organic_est: Option<i32>,
    pub buyers_state: String,
    pub at_1h: Option<String>,
    /// The graduation deposit, and the SOL in its pool at its latest look.
    pub start_sol: Option<f64>,
    pub sol: Option<f64>,
    pub look_at: Option<DateTime<Utc>>,
}

/// A tag's coins that started in `[from, to)` or whose pool is one of
/// `pools` (it traded in the window), newest first.
pub async fn tag_coins(
    pg: &PgPool,
    slug: &str,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    pools: &[String],
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<WindowCoin>> {
    Ok(sqlx::query_as(
        "SELECT c.mint, c.pool,
                coalesce(g.symbol, b.symbol, t.symbol) AS symbol,
                coalesce(g.name, b.name, t.name) AS name,
                c.started_at, c.graduated, s.graduated_at,
                c.creator_key IS NOT NULL AS creator_known,
                CASE WHEN c.buyers_state IN ('done', 'partial') THEN c.organic_est END AS organic_est,
                c.buyers_state, c.at_1h, s.start_sol, s.sol, s.at AS look_at
         FROM community_tag_links l
         JOIN narrative_coins c ON l.kind = 'coin' AND l.ref = c.mint
         LEFT JOIN narrative_pool_sol s ON s.mint = c.mint
         LEFT JOIN community_graduations g ON g.mint = c.mint
         LEFT JOIN community_backfill_graduates b ON b.mint = c.mint
         LEFT JOIN tokens t ON t.mint = c.mint
         WHERE l.slug = $1 AND c.started_at >= $5
           AND ((c.started_at >= $2 AND c.started_at < $3) OR c.pool = ANY($4))
         ORDER BY c.started_at DESC, c.mint",
    )
    .bind(slug)
    .bind(from)
    .bind(to)
    .bind(pools)
    .bind(since)
    .fetch_all(pg)
    .await?)
}
