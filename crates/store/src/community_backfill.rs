//! Community edition: the narratives' look-back (migration 9022). What the
//! owner-run backfill keeps:
//!
//! - Runs ([`Run`]: [`latest_run`], [`start_run`], [`resume_run`],
//!   [`stop_run`], [`finish_run`], [`set_chain`], [`set_note`]): the days
//!   asked for, the anchor and window, the model budget, how far the chain's
//!   page-back got.
//! - Graduates found on chain ([`NewGraduate`], [`insert_graduate`]), their
//!   mints' names ([`mints_due`], [`put_mint`]) and one later read of their
//!   pools ([`now_due`], [`put_now`]): a table of their own, never
//!   `community_graduations`.
//! - What the look-back reads with the narratives' reader ([`to_read`]),
//!   which coins it read ([`mark_read`]), their participation from stored
//!   data only ([`participation_from_stored`]), its model spend
//!   ([`spent_since`], [`read_since`]).
//! - Culture history: a past day's list ([`upsert_past_trends`]), the days
//!   read and those that failed ([`list_days_read`], [`list_days_failed`]).
//! - The marks every surface shows ([`marks`], [`window_marks`]) and the
//!   substance check's share ([`substance_due`]).
//! - The plan's and the status's counts ([`Counts`], [`counts`],
//!   [`stored_rate`], [`coin_cost`]).

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use sqlx::PgPool;

use crate::community_culture::NewItem;
use crate::community_narratives::ToRead;
use crate::community_substance::ToCheck;

/// The call kind the look-back's model calls count under
/// (`community_narrative_calls`), apart from the reader's `distill`.
pub const CALL_KIND: &str = "backfill";

// ---- runs ----

/// A look-back as stored.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Run {
    pub id: i64,
    pub days: i32,
    pub anchor_sig: Option<String>,
    pub anchor_at: DateTime<Utc>,
    pub window_from: DateTime<Utc>,
    pub state: String,
    pub budget_usd: f64,
    pub chain_cursor: Option<String>,
    pub chain_cursor_at: Option<DateTime<Utc>>,
    pub chain_done: bool,
    pub signatures: i32,
    pub transactions: i32,
    pub unreadable: i32,
    pub note: Option<String>,
    pub started_at: DateTime<Utc>,
    pub started_by: String,
    pub stopped_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
}

const RUN_COLS: &str =
    "id, days, anchor_sig, anchor_at, window_from, state, budget_usd, chain_cursor,
    chain_cursor_at, chain_done, signatures, transactions, unreadable, note, started_at, started_by,
    stopped_at, finished_at, updated_at";

/// The latest look-back (any state), if one was ever started.
pub async fn latest_run(pg: &PgPool) -> anyhow::Result<Option<Run>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLS} FROM community_backfill_runs ORDER BY id DESC LIMIT 1"
    )))
    .fetch_optional(pg)
    .await?)
}

/// A new look-back, running.
#[derive(Clone, Debug, PartialEq)]
pub struct NewRun {
    pub days: i32,
    pub anchor_sig: Option<String>,
    pub anchor_at: DateTime<Utc>,
    pub window_from: DateTime<Utc>,
    pub budget_usd: f64,
    pub started_at: DateTime<Utc>,
    pub started_by: String,
}

/// Starts a look-back; `None` when one is already running.
pub async fn start_run(pg: &PgPool, r: &NewRun) -> anyhow::Result<Option<Run>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO community_backfill_runs (days, anchor_sig, anchor_at, window_from, state, budget_usd,
             started_at, started_by, updated_at)
         VALUES ($1, $2, $3, $4, 'running', $5, $6, $7, $6)
         ON CONFLICT DO NOTHING
         RETURNING {RUN_COLS}"
    )))
    .bind(r.days)
    .bind(&r.anchor_sig)
    .bind(r.anchor_at)
    .bind(r.window_from)
    .bind(r.budget_usd)
    .bind(r.started_at)
    .bind(&r.started_by)
    .fetch_optional(pg)
    .await?)
}

/// Runs a stopped or finished look-back again, for `days` (never fewer than
/// it had): a longer window pages the chain back further from where it got.
pub async fn resume_run(
    pg: &PgPool,
    id: i64,
    days: i32,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<Run>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE community_backfill_runs SET
             chain_done = chain_done AND greatest(days, $2) = days,
             days = greatest(days, $2),
             window_from = anchor_at - make_interval(days => greatest(days, $2)),
             state = 'running', stopped_at = NULL, finished_at = NULL, note = NULL, updated_at = $3
         WHERE id = $1 AND state <> 'running'
           AND NOT EXISTS (SELECT 1 FROM community_backfill_runs WHERE state = 'running')
         RETURNING {RUN_COLS}"
    )))
    .bind(id)
    .bind(days)
    .bind(now)
    .fetch_optional(pg)
    .await?)
}

/// Stops the running look-back (it resumes where it was when started
/// again); false when none runs.
pub async fn stop_run(pg: &PgPool, now: DateTime<Utc>) -> anyhow::Result<Option<Run>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE community_backfill_runs SET state = 'stopped', stopped_at = $1, updated_at = $1
         WHERE state = 'running' RETURNING {RUN_COLS}"
    )))
    .bind(now)
    .fetch_optional(pg)
    .await?)
}

/// Marks a running look-back finished, with why it ended when that isn't
/// "nothing left" (`note`: it stopped at its model budget).
pub async fn finish_run(
    pg: &PgPool,
    id: i64,
    now: DateTime<Utc>,
    note: Option<&str>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_backfill_runs SET state = 'done', finished_at = $2, note = $3, updated_at = $2
         WHERE id = $1 AND state = 'running'",
    )
    .bind(id)
    .bind(now)
    .bind(note)
    .execute(pg)
    .await?;
    Ok(())
}

/// Records the page-back's progress: the oldest signature looked at and its
/// time, whether it reached the window's start, and what was counted.
#[allow(clippy::too_many_arguments)]
pub async fn set_chain(
    pg: &PgPool,
    id: i64,
    cursor: Option<&str>,
    cursor_at: Option<DateTime<Utc>>,
    done: bool,
    signatures: i32,
    transactions: i32,
    unreadable: i32,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_backfill_runs SET
             chain_cursor = coalesce($2, chain_cursor), chain_cursor_at = coalesce($3, chain_cursor_at),
             chain_done = chain_done OR $4, signatures = signatures + $5,
             transactions = transactions + $6, unreadable = unreadable + $7, updated_at = $8
         WHERE id = $1",
    )
    .bind(id)
    .bind(cursor)
    .bind(cursor_at)
    .bind(done)
    .bind(signatures)
    .bind(transactions)
    .bind(unreadable)
    .bind(now)
    .execute(pg)
    .await?;
    Ok(())
}

/// Why the run is waiting, in plain words (`None` clears it).
pub async fn set_note(pg: &PgPool, id: i64, note: Option<&str>) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_backfill_runs SET note = $2 WHERE id = $1 AND note IS DISTINCT FROM $2",
    )
    .bind(id)
    .bind(note)
    .execute(pg)
    .await?;
    Ok(())
}

/// The oldest stored graduation (its signature and time): the page-back
/// starts just before it.
pub async fn anchor(pg: &PgPool) -> anyhow::Result<Option<(String, DateTime<Utc>)>> {
    Ok(sqlx::query_as(
        "SELECT signature, graduated_at FROM community_graduations
         ORDER BY graduated_at, slot, signature LIMIT 1",
    )
    .fetch_optional(pg)
    .await?)
}

// ---- graduates found on chain ----

/// A graduate as the page-back found it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewGraduate {
    pub pool: String,
    pub mint: String,
    pub signature: String,
    pub slot: i64,
    pub graduated_at: DateTime<Utc>,
    pub creator: Option<String>,
    pub base_raw: u64,
    pub quote_raw: u64,
    pub quote_vault: String,
    pub base_decimals: Option<i16>,
    pub evidence: Option<Vec<u8>>,
    pub run_id: i64,
}

/// Stores a graduate found on chain; false when it is known already (here
/// or as a stored graduation, which it never becomes).
pub async fn insert_graduate(pg: &PgPool, g: &NewGraduate) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "INSERT INTO community_backfill_graduates (pool, mint, signature, slot, graduated_at, creator,
             base_raw, quote_raw, quote_vault, base_decimals, evidence, run_id)
         SELECT $1, $2, $3, $4, $5, $6, $7::numeric, $8::numeric, $9, $10, $11, $12
         WHERE NOT EXISTS (SELECT 1 FROM community_graduations x WHERE x.pool = $1 OR x.mint = $2)
         ON CONFLICT DO NOTHING",
    )
    .bind(&g.pool)
    .bind(&g.mint)
    .bind(&g.signature)
    .bind(g.slot)
    .bind(g.graduated_at)
    .bind(&g.creator)
    .bind(g.base_raw.to_string())
    .bind(g.quote_raw.to_string())
    .bind(&g.quote_vault)
    .bind(g.base_decimals)
    .bind(&g.evidence)
    .bind(g.run_id)
    .execute(pg)
    .await?
    .rows_affected()
        == 1)
}

/// A graduate found on chain as stored.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Graduate {
    pub pool: String,
    pub mint: String,
    pub signature: String,
    pub graduated_at: DateTime<Utc>,
    pub creator: Option<String>,
    pub start_sol: f64,
    pub quote_vault: String,
    pub symbol: Option<String>,
    pub name: Option<String>,
    pub token_program: Option<String>,
    pub now_sol: Option<f64>,
    pub now_state: Option<String>,
    pub now_read_at: Option<DateTime<Utc>>,
}

const GRAD_COLS: &str =
    "pool, mint, signature, graduated_at, creator, quote_raw::float8 / 1e9 AS start_sol,
    quote_vault, symbol, name, token_program, now_sol, now_state, now_read_at";

pub async fn graduate(pg: &PgPool, mint: &str) -> anyhow::Result<Option<Graduate>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GRAD_COLS} FROM community_backfill_graduates WHERE mint = $1 OR pool = $1"
    )))
    .bind(mint)
    .fetch_optional(pg)
    .await?)
}

/// Graduates whose mint hasn't been read yet, newest first: (pool, mint).
pub async fn mints_due(pg: &PgPool, limit: i64) -> anyhow::Result<Vec<(String, String)>> {
    Ok(sqlx::query_as(
        "SELECT pool, mint FROM community_backfill_graduates WHERE mint_read_at IS NULL
         ORDER BY names_tries, graduated_at DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Counts a failed read of these pools' mints' Metaplex names: each pool's
/// failed reads so far (a mint waiting on them goes behind the others in
/// [`mints_due`]).
pub async fn names_failed(
    pg: &PgPool,
    pools: &[String],
) -> anyhow::Result<std::collections::HashMap<String, i32>> {
    let rows: Vec<(String, i32)> = sqlx::query_as(
        "UPDATE community_backfill_graduates SET names_tries = names_tries + 1
         WHERE pool = ANY($1) RETURNING pool, names_tries",
    )
    .bind(pools)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().collect())
}

/// A mint as read: its names (cleaned), token program, and the evidence
/// (`None` names when the read had none).
pub async fn put_mint(
    pg: &PgPool,
    pool: &str,
    symbol: Option<&str>,
    name: Option<&str>,
    token_program: Option<&str>,
    evidence: Option<&[u8]>,
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_backfill_graduates SET symbol = $2, name = $3, token_program = $4,
             mint_evidence = $5, mint_read_at = $6
         WHERE pool = $1",
    )
    .bind(pool)
    .bind(symbol)
    .bind(name)
    .bind(token_program)
    .bind(evidence)
    .bind(at)
    .execute(pg)
    .await?;
    Ok(())
}

/// Graduates whose pool hasn't had its later read: (pool, its SOL vault, the
/// SOL it started with).
pub async fn now_due(pg: &PgPool, limit: i64) -> anyhow::Result<Vec<(String, String, f64)>> {
    Ok(sqlx::query_as(
        "SELECT pool, quote_vault, quote_raw::float8 / 1e9 FROM community_backfill_graduates
         WHERE now_read_at IS NULL ORDER BY graduated_at DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A pool's later read: its SOL and state (`dead` with no SOL: its SOL
/// account no longer exists; neither: the answer couldn't be read).
pub async fn put_now(
    pg: &PgPool,
    pool: &str,
    sol: Option<f64>,
    state: Option<&str>,
    evidence: Option<&[u8]>,
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_backfill_graduates SET now_sol = $2, now_state = $3, now_evidence = $4,
             now_read_at = $5
         WHERE pool = $1",
    )
    .bind(pool)
    .bind(sol)
    .bind(state)
    .bind(evidence)
    .bind(at)
    .execute(pg)
    .await?;
    Ok(())
}

// ---- reading ----

/// The coins the look-back reads (`c`): stored graduates that started
/// before `$1` (the reader's own window), and graduates found on chain once
/// their mint was read; pools in `$3` left out.
const LOOKBACK_COINS: &str = "WITH c AS (
             SELECT g.mint, g.pool, 'graduation'::text AS source, g.graduated_at AS started_at,
                    g.symbol, g.name, g.mint_evidence, g.mint_facts->>'token_program' AS token_program
             FROM community_graduations g
             WHERE g.graduated_at < $1 AND g.quote_raw > 0 AND NOT (g.pool = ANY($3))
             UNION ALL
             SELECT b.mint, b.pool, 'backfill', b.graduated_at, b.symbol, b.name, b.mint_evidence,
                    b.token_program
             FROM community_backfill_graduates b
             WHERE b.mint_read_at IS NOT NULL AND b.quote_raw > 0 AND NOT (b.pool = ANY($3))
               AND NOT EXISTS (SELECT 1 FROM community_graduations x WHERE x.mint = b.mint)
         )";

/// Coins the look-back reads, newest first: stored graduates that started
/// before `before` (the reader's own window) with no reading yet, then
/// graduates found on chain (only once their mint was read), each with a
/// failed reading tried again up to `max_attempts` times an hour apart.
/// Pools in `exclude` left out.
pub async fn to_read(
    pg: &PgPool,
    before: DateTime<Utc>,
    now: DateTime<Utc>,
    exclude: &[String],
    max_attempts: i32,
    limit: i64,
) -> anyhow::Result<Vec<ToRead>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{LOOKBACK_COINS}
         SELECT c.mint, c.pool, c.source, c.started_at, c.symbol, c.name, c.mint_evidence,
                c.token_program, NULL::text AS image_url, coalesce(n.attempts, 0) AS attempts
         FROM c LEFT JOIN community_coin_narratives n ON n.mint = c.mint
         WHERE n.mint IS NULL
            OR (n.state = 'failed' AND n.attempts < $4 AND n.at < $2 - interval '1 hour')
         ORDER BY c.started_at DESC, c.mint LIMIT $5"
    )))
    .bind(before)
    .bind(now)
    .bind(exclude)
    .bind(max_attempts)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Coins of [`to_read`]'s that wait out a failed reading's hour before
/// they are tried again: how many, and when the first of them is due.
pub async fn retrying(
    pg: &PgPool,
    before: DateTime<Utc>,
    now: DateTime<Utc>,
    exclude: &[String],
    max_attempts: i32,
) -> anyhow::Result<(i64, Option<DateTime<Utc>>)> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{LOOKBACK_COINS}
         SELECT count(*), min(n.at) + interval '1 hour'
         FROM c JOIN community_coin_narratives n ON n.mint = c.mint
         WHERE n.state = 'failed' AND n.attempts < $4 AND n.at >= $2 - interval '1 hour'"
    )))
    .bind(before)
    .bind(now)
    .bind(exclude)
    .bind(max_attempts)
    .fetch_one(pg)
    .await?)
}

/// Records that the look-back read `mint` (`stored` or `chain`).
pub async fn mark_read(
    pg: &PgPool,
    mint: &str,
    kind: &str,
    run_id: i64,
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_backfill_reads (mint, kind, run_id, read_at) VALUES ($1, $2, $3, $4)
         ON CONFLICT (mint) DO UPDATE SET read_at = EXCLUDED.read_at, run_id = EXCLUDED.run_id",
    )
    .bind(mint)
    .bind(kind)
    .bind(run_id)
    .bind(at)
    .execute(pg)
    .await?;
    Ok(())
}

/// The creator a stored graduate's graduation recorded (the facts' table).
pub async fn stored_creator(pg: &PgPool, mint: &str) -> anyhow::Result<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT creator FROM community_coin_creators WHERE mint = $1")
            .bind(mint)
            .fetch_optional(pg)
            .await?,
    )
}

/// A coin's participation from stored data only: its creator as recorded,
/// its funder not looked for, its buyers not counted (`note` says why). A
/// row that exists is left as it is.
pub async fn participation_from_stored(
    pg: &PgPool,
    mint: &str,
    pool: &str,
    creator: Option<&str>,
    note: &str,
) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "INSERT INTO community_coin_participation (mint, pool, creator, funder_read, buyers_state, note)
         VALUES ($1, $2, $3, true, 'skipped', $4)
         ON CONFLICT (mint) DO NOTHING",
    )
    .bind(mint)
    .bind(pool)
    .bind(creator)
    .bind(note)
    .execute(pg)
    .await?
    .rows_affected()
        == 1)
}

/// The look-back's model spend since `since` (USD).
pub async fn spent_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<f64> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce(sum(cost_usd), 0)::float8 FROM community_narrative_calls
         WHERE kind = 'backfill' AND at >= $1",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}

/// The look-back's readings since `since` (each attempt counts).
pub async fn read_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM community_narrative_calls WHERE kind = 'backfill' AND at >= $1",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}

// ---- culture history ----

/// A past day's list items (`day_at`: the day's start), read at `read_at`:
/// new trends first seen now, at their day as their signal; known ones keep
/// when they were first seen and take the earlier signal; a point each, at
/// its day. Each item's id and whether it was new.
pub async fn upsert_past_trends(
    pg: &PgPool,
    source: &str,
    read_at: DateTime<Utc>,
    day_at: DateTime<Utc>,
    items: &[NewItem],
    evidence: Option<&[u8]>,
) -> anyhow::Result<Vec<(i64, bool)>> {
    let mut out = vec![];
    let mut tx = pg.begin().await?;
    for it in items {
        let (id, new): (i64, bool) = sqlx::query_as(
            "INSERT INTO community_culture_trends (source, key, title, context, url, unit, started_at,
                 first_seen, last_seen, signal_at, peak_value, last_value, best_rank, evidence)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, $7, $9, $9, $10, $11)
             ON CONFLICT (source, key) DO UPDATE SET
                 signal_at = least(community_culture_trends.signal_at, EXCLUDED.signal_at),
                 started_at = least(coalesce(community_culture_trends.started_at, EXCLUDED.started_at),
                                    EXCLUDED.started_at),
                 peak_value = CASE WHEN EXCLUDED.peak_value IS NULL THEN community_culture_trends.peak_value
                                   ELSE greatest(community_culture_trends.peak_value, EXCLUDED.peak_value) END,
                 best_rank = least(community_culture_trends.best_rank, EXCLUDED.best_rank),
                 url = coalesce(community_culture_trends.url, EXCLUDED.url)
             RETURNING id, (xmax = 0)",
        )
        .bind(source)
        .bind(&it.key)
        .bind(&it.title)
        .bind(&it.context)
        .bind(&it.url)
        .bind(&it.unit)
        .bind(day_at)
        .bind(read_at)
        .bind(it.value)
        .bind(it.rank)
        .bind(evidence)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO community_culture_points (trend_id, at, value, rank) VALUES ($1, $2, $3, $4)
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(day_at)
        .bind(it.value)
        .bind(it.rank)
        .execute(&mut *tx)
        .await?;
        out.push((id, new));
    }
    tx.commit().await?;
    Ok(out)
}

/// The days from `from` to `to` (inclusive) whose daily list of `source`
/// has a good read.
pub async fn list_days_read(
    pg: &PgPool,
    source: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> anyhow::Result<Vec<NaiveDate>> {
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT data_day FROM community_culture_reads
         WHERE source = $1 AND what = 'list' AND ok AND data_day BETWEEN $2 AND $3 ORDER BY 1",
    )
    .bind(source)
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?)
}

/// The days from `from` to `to` (inclusive) whose daily list of `source`
/// failed to be read since `since`: each day, how many times and when last.
pub async fn list_days_failed(
    pg: &PgPool,
    source: &str,
    from: NaiveDate,
    to: NaiveDate,
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<(NaiveDate, i64, DateTime<Utc>)>> {
    Ok(sqlx::query_as(
        "SELECT data_day, count(*), max(at) FROM community_culture_reads
         WHERE source = $1 AND what = 'list' AND NOT ok AND data_day BETWEEN $2 AND $3
           AND at >= $4
         GROUP BY data_day ORDER BY data_day",
    )
    .bind(source)
    .bind(from)
    .bind(to)
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// The followed tags' series reads (`source`) made since `since`, by tag.
pub async fn series_read_since(
    pg: &PgPool,
    source: &str,
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT ref FROM community_culture_reads
         WHERE source = $1 AND what = 'series' AND at >= $2 AND ref IS NOT NULL",
    )
    .bind(source)
    .bind(since)
    .fetch_all(pg)
    .await?)
}

// ---- what every surface shows ----

/// A coin the look-back read, as a surface marks it.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Mark {
    pub mint: String,
    /// `stored` or `chain`.
    pub kind: String,
    pub read_at: DateTime<Utc>,
    pub graduated_at: Option<DateTime<Utc>>,
    pub symbol: Option<String>,
    pub name: Option<String>,
    pub start_sol: Option<f64>,
    pub later_sol: Option<f64>,
    pub later_state: Option<String>,
    pub later_read_at: Option<DateTime<Utc>>,
}

/// The marks of `mints` that the look-back read.
pub async fn marks(pg: &PgPool, mints: &[String]) -> anyhow::Result<Vec<Mark>> {
    Ok(sqlx::query_as(
        "SELECT r.mint, r.kind, r.read_at, g.graduated_at, g.symbol, g.name,
                g.quote_raw::float8 / 1e9 AS start_sol, g.now_sol AS later_sol,
                g.now_state AS later_state, g.now_read_at AS later_read_at
         FROM community_backfill_reads r
         LEFT JOIN community_backfill_graduates g ON g.mint = r.mint
         WHERE r.mint = ANY($1)",
    )
    .bind(mints)
    .fetch_all(pg)
    .await?)
}

/// A tag's coins over a window that the look-back read: how many, how many
/// it found on chain, and those coins' pools as read later.
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct WindowMark {
    pub slug: String,
    pub coins: i32,
    pub chain: i32,
    pub later_alive: i32,
    pub later_dying: i32,
    pub later_dead: i32,
    pub later_unknown: i32,
    pub first_read: Option<DateTime<Utc>>,
    pub last_read: Option<DateTime<Utc>>,
}

/// Every tag's look-back marks over coins that started from `from`
/// (inclusive) to `to` (exclusive); tags without such coins are absent.
pub async fn window_marks(
    pg: &PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Vec<WindowMark>> {
    Ok(sqlx::query_as(
        "SELECT l.slug,
                count(*)::int AS coins,
                count(*) FILTER (WHERE n.source = 'backfill')::int AS chain,
                count(*) FILTER (WHERE n.later_state = 'alive')::int AS later_alive,
                count(*) FILTER (WHERE n.later_state = 'dying')::int AS later_dying,
                count(*) FILTER (WHERE n.later_state = 'dead')::int AS later_dead,
                count(*) FILTER (WHERE n.source = 'backfill' AND n.later_state IS NULL)::int AS later_unknown,
                min(n.looked_back_at) AS first_read,
                max(n.looked_back_at) AS last_read
         FROM community_tag_links l
         JOIN narrative_coins n ON l.kind = 'coin' AND l.ref = n.mint
         WHERE n.looked_back_at IS NOT NULL AND n.started_at >= $1 AND n.started_at < $2
         GROUP BY l.slug ORDER BY l.slug",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?)
}

/// Coins the look-back read that started before `before` and the substance
/// check hasn't done yet (no check, or a failed one tried fewer than
/// `max_checks` times, the last more than an hour before `now`): those that
/// claim software first, then newest. Mints in `exclude` left out.
pub async fn substance_due(
    pg: &PgPool,
    before: DateTime<Utc>,
    now: DateTime<Utc>,
    exclude: &[String],
    max_checks: i32,
    limit: i64,
) -> anyhow::Result<Vec<ToCheck>> {
    Ok(sqlx::query_as(
        "SELECT n.mint, coalesce(n.pool, gg.pool, b.pool) AS pool, n.started_at, n.claims_software,
                n.about, n.shown, n.metadata_hash, n.image_note,
                coalesce(gg.symbol, b.symbol, t.symbol) AS symbol, coalesce(gg.name, b.name, t.name) AS name,
                true AS graduated, s.state AS prev_state, coalesce(s.checks, 0) AS checks
         FROM community_backfill_reads r
         JOIN community_coin_narratives n ON n.mint = r.mint AND n.state = 'done'
         LEFT JOIN community_graduations gg ON gg.mint = n.mint
         LEFT JOIN community_backfill_graduates b ON b.mint = n.mint
         LEFT JOIN tokens t ON t.mint = n.mint
         LEFT JOIN community_coin_substance s ON s.mint = n.mint
         WHERE NOT (n.mint = ANY($2)) AND n.started_at < $5
           AND (s.mint IS NULL
                OR (s.state = 'failed' AND s.checks < $3 AND s.checked_at < $1 - interval '1 hour'))
         ORDER BY coalesce(n.claims_software, false) DESC, n.started_at DESC, n.mint
         LIMIT $4",
    )
    .bind(now)
    .bind(exclude)
    .bind(max_checks)
    .bind(limit)
    .bind(before)
    .fetch_all(pg)
    .await?)
}

// ---- counts for the plan and the status ----

/// What the look-back has and has left.
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct Counts {
    /// Stored graduates older than the reader's window with no reading.
    pub stored_unread: i64,
    pub stored_read: i64,
    pub chain_found: i64,
    pub chain_mints_read: i64,
    pub chain_unread: i64,
    pub chain_read: i64,
    pub later_read: i64,
    pub later_alive: i64,
    pub later_dying: i64,
    pub later_dead: i64,
    pub substance_checked: i64,
    pub substance_claims: i64,
}

/// The counts, with `before` the start of the reader's window.
pub async fn counts(pg: &PgPool, before: DateTime<Utc>) -> anyhow::Result<Counts> {
    Ok(sqlx::query_as(
        "SELECT
             (SELECT count(*) FROM community_graduations g
              WHERE g.graduated_at < $1 AND g.quote_raw > 0
                AND NOT EXISTS (SELECT 1 FROM community_coin_narratives n
                                WHERE n.mint = g.mint AND n.state IN ('done', 'skipped')))
                 AS stored_unread,
             (SELECT count(*) FROM community_backfill_reads WHERE kind = 'stored') AS stored_read,
             (SELECT count(*) FROM community_backfill_graduates) AS chain_found,
             (SELECT count(*) FROM community_backfill_graduates WHERE mint_read_at IS NOT NULL)
                 AS chain_mints_read,
             (SELECT count(*) FROM community_backfill_graduates b
              WHERE NOT EXISTS (SELECT 1 FROM community_coin_narratives n
                                WHERE n.mint = b.mint AND n.state IN ('done', 'skipped')))
                 AS chain_unread,
             (SELECT count(*) FROM community_backfill_reads WHERE kind = 'chain') AS chain_read,
             (SELECT count(*) FROM community_backfill_graduates WHERE now_read_at IS NOT NULL) AS later_read,
             (SELECT count(*) FROM community_backfill_graduates WHERE now_state = 'alive') AS later_alive,
             (SELECT count(*) FROM community_backfill_graduates WHERE now_state = 'dying') AS later_dying,
             (SELECT count(*) FROM community_backfill_graduates WHERE now_state = 'dead') AS later_dead,
             (SELECT count(*) FROM community_backfill_reads r
              JOIN community_coin_substance s ON s.mint = r.mint AND s.state = 'done') AS substance_checked,
             (SELECT count(*) FROM community_backfill_reads r
              JOIN community_coin_narratives n ON n.mint = r.mint AND n.claims_software) AS substance_claims",
    )
    .bind(before)
    .fetch_one(pg)
    .await?)
}

/// Stored graduations: how many and over what span (the plan's daily rate).
pub async fn stored_rate(
    pg: &PgPool,
) -> anyhow::Result<(i64, Option<DateTime<Utc>>, Option<DateTime<Utc>>)> {
    Ok(sqlx::query_as(
        "SELECT count(*), min(graduated_at), max(graduated_at) FROM community_graduations",
    )
    .fetch_one(pg)
    .await?)
}

/// The reader's coin readings since `since` that cost something: how many,
/// their average cost, and the share that claimed software.
pub async fn coin_cost(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<(i64, f64, f64)> {
    Ok(sqlx::query_as(
        "SELECT count(*), coalesce(avg(c.cost_usd), 0)::float8,
                coalesce(avg(CASE WHEN n.claims_software THEN 1.0 ELSE 0.0 END), 0)::float8
         FROM community_narrative_calls c
         LEFT JOIN community_coin_narratives n ON n.mint = c.ref
         WHERE c.kind IN ('distill', 'backfill') AND c.at >= $1 AND c.cost_usd > 0",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}
