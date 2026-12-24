//! Community edition: the strategy lab on paper and the public "called it"
//! record (migration 9018). The rules live
//! in `mb_service::community::lab`; this module only reads and writes. Times
//! and days are passed in (the service's clock).
//!
//! - Strategies, runs, follows and paper trades are private to their
//!   wallet: every read here that serves a holder takes the wallet and
//!   matches it, so another wallet's id reads as nothing.
//! - What a replay reads: graduates with the facts recorded at graduation,
//!   their looks, first checks, verdicts at graduation, creators, and the
//!   pool's reserves as the brain recorded them (`pool_reserves`, by when
//!   each reading was available), all with their record times, so the
//!   replay can use each fact only from when it existed.
//! - The record: every flag on a window's graduates (checks, verdicts at
//!   graduation, shown takes) with where each was sealed.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use sqlx::PgPool;

use crate::community_receipts::Seal;

// ---- strategies ----

/// A holder's strategy.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Strategy {
    pub id: i64,
    pub wallet: String,
    pub created_at: DateTime<Utc>,
    pub used_at: DateTime<Utc>,
    pub text: String,
    pub rule: Option<Value>,
    pub words: Option<String>,
    pub refusal: Option<String>,
    pub notes: Value,
    pub confirmed_at: Option<DateTime<Utc>>,
    pub model: Option<String>,
}

const STRATEGY_COLS: &str =
    "id, wallet, created_at, used_at, text, rule, words, refusal, notes, confirmed_at, model";

/// A strategy to store (after the model read it, or failed to).
#[derive(Clone, Debug)]
pub struct NewStrategy<'a> {
    pub wallet: &'a str,
    pub now: DateTime<Utc>,
    pub text: &'a str,
    pub rule: Option<&'a Value>,
    pub words: Option<&'a str>,
    pub refusal: Option<&'a str>,
    pub notes: &'a Value,
    pub model: Option<&'a str>,
    pub call_id: Option<i64>,
}

pub async fn insert_strategy(pg: &PgPool, s: &NewStrategy<'_>) -> anyhow::Result<Strategy> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO community_lab_strategies (wallet, created_at, used_at, text, rule, words, refusal, notes, model, call_id)
         VALUES ($1, $2, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING {STRATEGY_COLS}"
    )))
    .bind(s.wallet)
    .bind(s.now)
    .bind(s.text)
    .bind(s.rule)
    .bind(s.words)
    .bind(s.refusal)
    .bind(s.notes)
    .bind(s.model)
    .bind(s.call_id)
    .fetch_one(pg)
    .await?)
}

/// A wallet's strategy (`None` for another wallet's, or none).
pub async fn strategy(pg: &PgPool, id: i64, wallet: &str) -> anyhow::Result<Option<Strategy>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {STRATEGY_COLS} FROM community_lab_strategies WHERE id = $1 AND wallet = $2"
    )))
    .bind(id)
    .bind(wallet)
    .fetch_optional(pg)
    .await?)
}

/// A strategy whoever owns it (the follow job).
pub async fn strategy_by_id(pg: &PgPool, id: i64) -> anyhow::Result<Option<Strategy>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {STRATEGY_COLS} FROM community_lab_strategies WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// A wallet's strategies, newest first.
pub async fn strategies_of(pg: &PgPool, wallet: &str, limit: i64) -> anyhow::Result<Vec<Strategy>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {STRATEGY_COLS} FROM community_lab_strategies WHERE wallet = $1
         ORDER BY created_at DESC, id DESC LIMIT $2"
    )))
    .bind(wallet)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// The holder confirmed the rule as shown in words (once; later calls keep
/// the first time). False when it isn't theirs or has no rule.
pub async fn confirm(
    pg: &PgPool,
    id: i64,
    wallet: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "UPDATE community_lab_strategies SET confirmed_at = coalesce(confirmed_at, $3), used_at = $3
         WHERE id = $1 AND wallet = $2 AND rule IS NOT NULL",
    )
    .bind(id)
    .bind(wallet)
    .bind(now)
    .execute(pg)
    .await?
    .rows_affected()
        == 1)
}

/// Marks a strategy used now (kept from pruning).
pub async fn touch(pg: &PgPool, id: i64, now: DateTime<Utc>) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_lab_strategies SET used_at = greatest(used_at, $2) WHERE id = $1",
    )
    .bind(id)
    .bind(now)
    .execute(pg)
    .await?;
    Ok(())
}

/// Deletes a wallet's strategy with its runs, follow and paper trades (its
/// shares stay: they are copies, taken down on their own).
pub async fn delete_strategy(pg: &PgPool, id: i64, wallet: &str) -> anyhow::Result<bool> {
    Ok(
        sqlx::query("DELETE FROM community_lab_strategies WHERE id = $1 AND wallet = $2")
            .bind(id)
            .bind(wallet)
            .execute(pg)
            .await?
            .rows_affected()
            == 1,
    )
}

/// Deletes strategies not used since `before` and not followed now; how many.
pub async fn prune(pg: &PgPool, before: DateTime<Utc>, now: DateTime<Utc>) -> anyhow::Result<u64> {
    Ok(sqlx::query(
        "DELETE FROM community_lab_strategies s WHERE s.used_at < $1
           AND NOT EXISTS (SELECT 1 FROM community_lab_follows f
                           WHERE f.strategy = s.id AND f.stopped_at IS NULL AND f.ends_at > $2)",
    )
    .bind(before)
    .bind(now)
    .execute(pg)
    .await?
    .rows_affected())
}

// ---- what a wallet used today ----

/// What a use came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counted {
    /// Counted: the wallet's uses of that kind today, this one included.
    Yes(i64),
    /// The wallet used its day's.
    Limit,
}

/// Which use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Parse,
    Run,
}

impl Use {
    fn column(self) -> &'static str {
        match self {
            Use::Parse => "parses",
            Use::Run => "runs",
        }
    }
}

/// Counts one use if the wallet has one left today (`cap`), in one
/// statement, so two at once can't pass the cap.
pub async fn count_use(
    pg: &PgPool,
    day: NaiveDate,
    wallet: &str,
    what: Use,
    cap: i64,
) -> anyhow::Result<Counted> {
    if cap <= 0 {
        return Ok(Counted::Limit);
    }
    let col = what.column();
    let mut tx = pg.begin().await?;
    sqlx::query(
        "INSERT INTO community_lab_days (day, wallet) VALUES ($1, $2) ON CONFLICT (day, wallet) DO NOTHING",
    )
    .bind(day)
    .bind(wallet)
    .execute(&mut *tx)
    .await?;
    let n: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "UPDATE community_lab_days SET {col} = {col} + 1
         WHERE day = $1 AND wallet = $2 AND {col} < $3 RETURNING {col}"
    )))
    .bind(day)
    .bind(wallet)
    .bind(cap.min(i32::MAX as i64) as i32)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(match n {
        Some(n) => Counted::Yes(n as i64),
        None => Counted::Limit,
    })
}

/// Gives back one use counted today (the model couldn't be reached, so
/// nothing was read).
pub async fn give_back(pg: &PgPool, day: NaiveDate, wallet: &str, what: Use) -> anyhow::Result<()> {
    let col = what.column();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE community_lab_days SET {col} = greatest({col} - 1, 0) WHERE day = $1 AND wallet = $2"
    )))
    .bind(day)
    .bind(wallet)
    .execute(pg)
    .await?;
    Ok(())
}

/// (parses, runs) a wallet used in a UTC day.
pub async fn used(pg: &PgPool, day: NaiveDate, wallet: &str) -> anyhow::Result<(i64, i64)> {
    let r: Option<(i32, i32)> = sqlx::query_as(
        "SELECT parses, runs FROM community_lab_days WHERE day = $1 AND wallet = $2",
    )
    .bind(day)
    .bind(wallet)
    .fetch_optional(pg)
    .await?;
    Ok(r.map_or((0, 0), |(a, b)| (a as i64, b as i64)))
}

// ---- runs ----

/// A replay's results.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Run {
    pub id: i64,
    pub strategy: i64,
    pub wallet: String,
    pub at: DateTime<Utc>,
    pub from_at: DateTime<Utc>,
    pub to_at: DateTime<Utc>,
    pub result: Value,
    pub share: Option<String>,
}

const RUN_COLS: &str = "id, strategy, wallet, at, from_at, to_at, result, share";

#[allow(clippy::too_many_arguments)]
pub async fn insert_run(
    pg: &PgPool,
    strategy: i64,
    wallet: &str,
    at: DateTime<Utc>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    result: &Value,
) -> anyhow::Result<Run> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO community_lab_runs (strategy, wallet, at, from_at, to_at, result)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING {RUN_COLS}"
    )))
    .bind(strategy)
    .bind(wallet)
    .bind(at)
    .bind(from)
    .bind(to)
    .bind(result)
    .fetch_one(pg)
    .await?)
}

/// A wallet's run (`None` for another wallet's).
pub async fn run(pg: &PgPool, id: i64, wallet: &str) -> anyhow::Result<Option<Run>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLS} FROM community_lab_runs WHERE id = $1 AND wallet = $2"
    )))
    .bind(id)
    .bind(wallet)
    .fetch_optional(pg)
    .await?)
}

/// A strategy's runs, newest first.
pub async fn runs_of(pg: &PgPool, strategy: i64, limit: i64) -> anyhow::Result<Vec<Run>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLS} FROM community_lab_runs WHERE strategy = $1 ORDER BY at DESC, id DESC LIMIT $2"
    )))
    .bind(strategy)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// What sharing a run came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Shared {
    /// A new share's id.
    New(String),
    /// The run was shared already (and the share is still up): its id.
    Existing(String),
    /// The wallet made its day's shares.
    Limit,
    /// Not the wallet's run.
    NotFound,
}

/// Shares a run: a public snapshot in `community_shares` (no answer turn),
/// counted against the wallet's shares a UTC day like an answer's, in one
/// transaction (a lock on the wallet's day); a run shared already gives its
/// share and counts nothing.
#[allow(clippy::too_many_arguments)]
pub async fn share_run(
    pg: &PgPool,
    run: i64,
    wallet: &str,
    id: &str,
    snapshot: &Value,
    bytes: i32,
    now: DateTime<Utc>,
    cap: i64,
) -> anyhow::Result<Shared> {
    let day = now.date_naive();
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_share:' || $1))")
        .bind(wallet)
        .execute(&mut *tx)
        .await?;
    let r: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT share FROM community_lab_runs WHERE id = $1 AND wallet = $2 FOR UPDATE",
    )
    .bind(run)
    .bind(wallet)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((existing,)) = r else {
        return Ok(Shared::NotFound);
    };
    if let Some(s) = existing {
        return Ok(Shared::Existing(s));
    }
    let n: i64 = sqlx::query_scalar(
        "SELECT coalesce((SELECT n FROM community_share_days WHERE day = $1 AND wallet = $2), 0)::int8",
    )
    .bind(day)
    .bind(wallet)
    .fetch_one(&mut *tx)
    .await?;
    if n >= cap {
        return Ok(Shared::Limit);
    }
    sqlx::query(
        "INSERT INTO community_shares (id, wallet, turn, created_at, snapshot, bytes)
         VALUES ($1, $2, NULL, $3, $4, $5)",
    )
    .bind(id)
    .bind(wallet)
    .bind(now)
    .bind(snapshot)
    .bind(bytes)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO community_share_days (day, wallet, n) VALUES ($1, $2, 1)
         ON CONFLICT (day, wallet) DO UPDATE SET n = community_share_days.n + 1",
    )
    .bind(day)
    .bind(wallet)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE community_lab_runs SET share = $2 WHERE id = $1")
        .bind(run)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Shared::New(id.to_string()))
}

// ---- following on paper ----

/// A strategy followed on paper.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Follow {
    pub strategy: i64,
    pub wallet: String,
    pub started_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub stopped_at: Option<DateTime<Utc>>,
    pub checked_at: Option<DateTime<Utc>>,
}

impl Follow {
    /// Following now (not stopped, not over).
    pub fn live(&self, now: DateTime<Utc>) -> bool {
        self.stopped_at.is_none() && self.ends_at > now
    }
}

const FOLLOW_COLS: &str = "strategy, wallet, started_at, ends_at, stopped_at, checked_at";

/// What starting a follow came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Followed {
    Started(Follow),
    /// Followed already (live): that follow.
    Already(Follow),
    /// The wallet follows its most at once.
    Limit,
}

/// Starts following a wallet's strategy (one at a time under a lock on the
/// wallet, so the cap holds); a stopped or ended follow starts again from
/// now (its earlier paper trades stay).
pub async fn start_follow(
    pg: &PgPool,
    strategy: i64,
    wallet: &str,
    now: DateTime<Utc>,
    ends_at: DateTime<Utc>,
    cap: i64,
) -> anyhow::Result<Followed> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_lab_follow:' || $1))")
        .bind(wallet)
        .execute(&mut *tx)
        .await?;
    let existing: Option<Follow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FOLLOW_COLS} FROM community_lab_follows WHERE strategy = $1"
    )))
    .bind(strategy)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(f) = existing.as_ref().filter(|f| f.live(now)) {
        return Ok(Followed::Already(f.clone()));
    }
    let live: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM community_lab_follows WHERE wallet = $1 AND stopped_at IS NULL AND ends_at > $2",
    )
    .bind(wallet)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;
    if live >= cap {
        return Ok(Followed::Limit);
    }
    let f: Follow = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO community_lab_follows (strategy, wallet, started_at, ends_at)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (strategy) DO UPDATE SET started_at = $3, ends_at = $4, stopped_at = NULL, checked_at = NULL
         RETURNING {FOLLOW_COLS}"
    )))
    .bind(strategy)
    .bind(wallet)
    .bind(now)
    .bind(ends_at)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Followed::Started(f))
}

/// Stops following (the paper trades so far stay).
pub async fn stop_follow(
    pg: &PgPool,
    strategy: i64,
    wallet: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "UPDATE community_lab_follows SET stopped_at = $3
         WHERE strategy = $1 AND wallet = $2 AND stopped_at IS NULL",
    )
    .bind(strategy)
    .bind(wallet)
    .bind(now)
    .execute(pg)
    .await?
    .rows_affected()
        == 1)
}

pub async fn follow_of(pg: &PgPool, strategy: i64) -> anyhow::Result<Option<Follow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FOLLOW_COLS} FROM community_lab_follows WHERE strategy = $1"
    )))
    .bind(strategy)
    .fetch_optional(pg)
    .await?)
}

/// The follows live at `now`, oldest checked first.
pub async fn live_follows(
    pg: &PgPool,
    now: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<Follow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FOLLOW_COLS} FROM community_lab_follows WHERE stopped_at IS NULL AND ends_at > $1
         ORDER BY checked_at NULLS FIRST, strategy LIMIT $2"
    )))
    .bind(now)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// How many strategies a wallet follows now.
pub async fn live_follows_of(pg: &PgPool, wallet: &str, now: DateTime<Utc>) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM community_lab_follows WHERE wallet = $1 AND stopped_at IS NULL AND ends_at > $2",
    )
    .bind(wallet)
    .bind(now)
    .fetch_one(pg)
    .await?)
}

pub async fn set_checked(pg: &PgPool, strategy: i64, now: DateTime<Utc>) -> anyhow::Result<()> {
    sqlx::query("UPDATE community_lab_follows SET checked_at = $2 WHERE strategy = $1")
        .bind(strategy)
        .bind(now)
        .execute(pg)
        .await?;
    Ok(())
}

/// A paper trade of a followed strategy.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Trade {
    pub strategy: i64,
    pub pool: String,
    pub mint: String,
    pub symbol: Option<String>,
    pub stage: String,
    pub decided_at: DateTime<Utc>,
    pub entry_sol: f64,
    pub entry_price: f64,
    pub facts: Value,
    pub recorded_at: DateTime<Utc>,
    pub exit_at: Option<DateTime<Utc>>,
    pub exit_reason: Option<String>,
    pub exit_price: Option<f64>,
    pub sol_back: Option<f64>,
    pub exit_recorded_at: Option<DateTime<Utc>>,
}

const TRADE_COLS: &str =
    "strategy, pool, mint, symbol, stage, decided_at, entry_sol, entry_price, facts,
    recorded_at, exit_at, exit_reason, exit_price, sol_back, exit_recorded_at";

/// A new paper entry (once per coin; a later write keeps the first).
#[derive(Clone, Debug)]
pub struct NewEntry<'a> {
    pub strategy: i64,
    pub pool: &'a str,
    pub mint: &'a str,
    pub symbol: Option<&'a str>,
    pub stage: &'a str,
    pub decided_at: DateTime<Utc>,
    pub entry_sol: f64,
    pub entry_price: f64,
    pub facts: &'a Value,
    pub recorded_at: DateTime<Utc>,
}

pub async fn insert_entry(pg: &PgPool, e: &NewEntry<'_>) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "INSERT INTO community_lab_trades (strategy, pool, mint, symbol, stage, decided_at, entry_sol, entry_price,
            facts, recorded_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) ON CONFLICT (strategy, pool) DO NOTHING",
    )
    .bind(e.strategy)
    .bind(e.pool)
    .bind(e.mint)
    .bind(e.symbol)
    .bind(e.stage)
    .bind(e.decided_at)
    .bind(e.entry_sol)
    .bind(e.entry_price)
    .bind(e.facts)
    .bind(e.recorded_at)
    .execute(pg)
    .await?
    .rows_affected()
        == 1)
}

/// Writes a paper trade's exit (once).
#[allow(clippy::too_many_arguments)]
pub async fn close_trade(
    pg: &PgPool,
    strategy: i64,
    pool: &str,
    exit_at: DateTime<Utc>,
    reason: &str,
    price: f64,
    sol_back: f64,
    recorded_at: DateTime<Utc>,
) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "UPDATE community_lab_trades SET exit_at = $3, exit_reason = $4, exit_price = $5, sol_back = $6,
                exit_recorded_at = $7
         WHERE strategy = $1 AND pool = $2 AND exit_at IS NULL AND $7 >= $3",
    )
    .bind(strategy)
    .bind(pool)
    .bind(exit_at)
    .bind(reason)
    .bind(price)
    .bind(sol_back)
    .bind(recorded_at)
    .execute(pg)
    .await?
    .rows_affected()
        == 1)
}

/// Paper trades still open, of any strategy, the ones looked at longest
/// ago first (never looked at before any), at most `limit` (REV-F12: one
/// that can't be judged never holds a place ahead of the rest).
pub async fn open_trades(pg: &PgPool, limit: i64) -> anyhow::Result<Vec<Trade>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {TRADE_COLS} FROM community_lab_trades WHERE exit_at IS NULL
         ORDER BY exit_checked_at NULLS FIRST, decided_at, strategy, pool LIMIT $1"
    )))
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Marks open trades as looked at for their exit at `at`.
pub async fn mark_exit_checked(
    pg: &PgPool,
    trades: &[(i64, String)],
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    if trades.is_empty() {
        return Ok(());
    }
    let (strategies, pools): (Vec<i64>, Vec<String>) = trades.iter().cloned().unzip();
    sqlx::query(
        "UPDATE community_lab_trades t SET exit_checked_at = $3
         FROM unnest($1::bigint[], $2::text[]) AS x(strategy, pool)
         WHERE t.strategy = x.strategy AND t.pool = x.pool AND t.exit_at IS NULL",
    )
    .bind(&strategies)
    .bind(&pools)
    .bind(at)
    .execute(pg)
    .await?;
    Ok(())
}

/// A strategy's paper trades, newest first.
pub async fn trades_of(pg: &PgPool, strategy: i64, limit: i64) -> anyhow::Result<Vec<Trade>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {TRADE_COLS} FROM community_lab_trades WHERE strategy = $1
         ORDER BY decided_at DESC, pool LIMIT $2"
    )))
    .bind(strategy)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

// ---- what a replay reads ----

/// A graduate as the replay reads it: what was recorded at graduation.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Grad {
    pub pool: String,
    pub mint: String,
    pub symbol: Option<String>,
    pub graduated_at: DateTime<Utc>,
    /// When the brain recorded the graduation (and the mint's facts).
    pub seen_at: DateTime<Utc>,
    pub sol_start: f64,
    pub base_start: f64,
    pub mint_facts: Value,
}

/// Graduates from `from` to `to` (oldest first, at most `limit`), pools and
/// mints in `exclude` left out, only those whose pool started with SOL.
pub async fn graduates(
    pg: &PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    exclude: &[String],
    limit: i64,
) -> anyhow::Result<Vec<Grad>> {
    Ok(sqlx::query_as(
        "SELECT g.pool, g.mint, coalesce(g.symbol, p.name) AS symbol, g.graduated_at, g.seen_at,
                g.quote_raw::float8 / 1e9 AS sol_start, g.base_raw::float8 AS base_start, g.mint_facts
         FROM community_graduations g LEFT JOIN pools p ON p.address = g.pool
         WHERE g.graduated_at >= $1 AND g.graduated_at < $2 AND g.quote_raw > 0 AND g.base_raw > 0
           AND NOT (g.pool = ANY($3)) AND NOT (g.mint = ANY($3))
         ORDER BY g.graduated_at, g.pool LIMIT $4",
    )
    .bind(from)
    .bind(to)
    .bind(exclude)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// The graduates whose pools are `pools`.
pub async fn graduates_of_pools(pg: &PgPool, pools: &[String]) -> anyhow::Result<Vec<Grad>> {
    Ok(sqlx::query_as(
        "SELECT g.pool, g.mint, coalesce(g.symbol, p.name) AS symbol, g.graduated_at, g.seen_at,
                g.quote_raw::float8 / 1e9 AS sol_start, g.base_raw::float8 AS base_start, g.mint_facts
         FROM community_graduations g LEFT JOIN pools p ON p.address = g.pool
         WHERE g.pool = ANY($1) AND g.quote_raw > 0 AND g.base_raw > 0
         ORDER BY g.graduated_at, g.pool",
    )
    .bind(pools)
    .fetch_all(pg)
    .await?)
}

/// A verdict at graduation as the replay reads it: when published, its
/// verdict and the facts it read then (`look`).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct VerdictAt {
    pub pool: String,
    pub published_at: DateTime<Utc>,
    pub pass: bool,
    pub look: Value,
}

pub async fn verdicts_of(pg: &PgPool, pools: &[String]) -> anyhow::Result<Vec<VerdictAt>> {
    Ok(sqlx::query_as(
        "SELECT pool, published_at, pass, coalesce(facts->'look', '{}'::jsonb) AS look
         FROM community_fast_verdicts WHERE pool = ANY($1)",
    )
    .bind(pools)
    .fetch_all(pg)
    .await?)
}

/// Who created a graduate and from when the brain knew it: when the brain
/// recorded it (`recorded_at`, review REV-F10), never the chain's time of
/// the graduation (`at`), which would let a replay count a creator's coin
/// before the brain had recorded whose it was. Creators named only as the
/// payer of a coin's first transaction (`origins`, often a launch service)
/// are left out (TM-57).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct CreatorOf {
    pub pool: String,
    pub creator: String,
    pub known_at: DateTime<Utc>,
}

/// The creators of `pools` (graduates), with when each was known.
pub async fn creators_of(pg: &PgPool, pools: &[String]) -> anyhow::Result<Vec<CreatorOf>> {
    Ok(sqlx::query_as(
        "SELECT g.pool, c.creator, greatest(g.seen_at, c.recorded_at) AS known_at
         FROM community_graduations g JOIN community_coin_creators c ON c.mint = g.mint
         WHERE g.pool = ANY($1) AND c.source <> 'origins'",
    )
    .bind(pools)
    .fetch_all(pg)
    .await?)
}

/// One of a creator's graduates, when the brain knew it was theirs, and its
/// hour look (when it was taken).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct CreatorGrad {
    pub creator: String,
    pub pool: String,
    pub graduated_at: DateTime<Utc>,
    pub known_at: DateTime<Utc>,
    pub sol_start: f64,
    pub at_1h: Option<DateTime<Utc>>,
    pub sol_1h: Option<f64>,
}

/// Every graduate of `creators` the brain recorded.
pub async fn creator_graduates(
    pg: &PgPool,
    creators: &[String],
) -> anyhow::Result<Vec<CreatorGrad>> {
    Ok(sqlx::query_as(
        "SELECT c.creator, g.pool, g.graduated_at,
                greatest(g.seen_at, c.recorded_at) AS known_at,
                g.quote_raw::float8 / 1e9 AS sol_start, k.at AS at_1h, (k.facts->>'sol')::float8 AS sol_1h
         FROM community_coin_creators c JOIN community_graduations g ON g.mint = c.mint
         LEFT JOIN community_looks k ON k.pool = g.pool AND k.stage = '1h'
         WHERE c.creator = ANY($1) AND g.quote_raw > 0 AND c.source <> 'origins'
         ORDER BY c.creator, g.graduated_at",
    )
    .bind(creators)
    .fetch_all(pg)
    .await?)
}

/// A pool's reserves as the brain recorded them, the last reading of each
/// minute: when that reading was available, the pool's SOL and tokens (raw).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Reserve {
    pub pool: String,
    pub at: DateTime<Utc>,
    pub quote_raw: f64,
    pub base_raw: f64,
}

/// The reserves of `pools` available from `from` to `to`, a reading a
/// minute at most, oldest first (at most `limit`). Only finished minutes
/// (review REV-F11): the minute `to` falls in is still filling, and its
/// last reading so far could later be replaced by a later one, so a follow
/// pass and a later replay of the same time would read different prices.
pub async fn reserves_of(
    pg: &PgPool,
    pools: &[String],
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<Reserve>> {
    Ok(sqlx::query_as(
        "SELECT pool, max(available_at) AS at,
                last(quote_raw::float8, available_at) AS quote_raw,
                last(base_raw::float8, available_at) AS base_raw
         FROM pool_reserves
         WHERE pool = ANY($1) AND available_at > $2 AND available_at <= $3 AND base_raw > 0
           AND available_at < time_bucket(INTERVAL '1 minute', $3::timestamptz)
         GROUP BY pool, time_bucket(INTERVAL '1 minute', available_at)
         ORDER BY pool, max(available_at) LIMIT $4",
    )
    .bind(pools)
    .bind(from)
    .bind(to)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// [`reserves_of`] with each pool read from its own time: `pools[i]` from
/// `froms[i]`.
pub async fn reserves_since(
    pg: &PgPool,
    pools: &[String],
    froms: &[DateTime<Utc>],
    to: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<Reserve>> {
    Ok(sqlx::query_as(
        "SELECT r.pool, max(r.available_at) AS at,
                last(r.quote_raw::float8, r.available_at) AS quote_raw,
                last(r.base_raw::float8, r.available_at) AS base_raw
         FROM unnest($1::text[], $2::timestamptz[]) AS w(pool, since)
         JOIN pool_reserves r ON r.pool = w.pool AND r.available_at > w.since
         WHERE r.available_at <= $3 AND r.base_raw > 0
         GROUP BY r.pool, time_bucket(INTERVAL '1 minute', r.available_at)
         ORDER BY r.pool, max(r.available_at) LIMIT $4",
    )
    .bind(pools)
    .bind(froms)
    .bind(to)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

// ---- the record ----

/// One of the brain's flags on a graduate, for the record: a check
/// (`screen`), a verdict at graduation (`verdict`) or a shown take (`take`).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct FlagRow {
    pub what: String,
    pub id: i64,
    pub pool: String,
    pub at: DateTime<Utc>,
    pub pass: Option<bool>,
    /// A check's rules, or a verdict's checks (each with its verdict).
    pub rules: Option<Value>,
    /// A take's look, or how a verdict heard of the graduation.
    pub stage: Option<String>,
    /// A take's words, or a verdict's sentence.
    pub text: Option<String>,
}

/// How long after graduating a coin's first check may come and still be in
/// the record (its 15-minute check; threat model TM-71 (a), SEC-S4).
pub const FIRST_CHECK_WITHIN: &str = "1 hour";

/// The flags on the graduates of `pools`: each coin's first check after
/// graduating, when it came within [`FIRST_CHECK_WITHIN`] (never the later
/// re-checks), their verdicts at graduation and their shown takes, oldest
/// first.
pub async fn flags_of(pg: &PgPool, pools: &[String]) -> anyhow::Result<Vec<FlagRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT * FROM (
             SELECT 'screen' AS what, s.id, s.pool, s.at, s.pass, s.rules, NULL::text AS stage, NULL::text AS text
             FROM (SELECT DISTINCT ON (s.pool) s.id, s.pool, s.at, s.pass, s.rules, g.graduated_at
                   FROM screens s JOIN community_graduations g ON g.pool = s.pool AND s.at >= g.graduated_at
                   WHERE s.pool = ANY($1)
                   ORDER BY s.pool, s.at, s.id) s
             WHERE s.at < s.graduated_at + interval '{FIRST_CHECK_WITHIN}'
           UNION ALL
             SELECT 'verdict', v.id, v.pool, v.published_at, v.pass, v.checks, v.via, v.words
             FROM community_fast_verdicts v WHERE v.pool = ANY($1)
           UNION ALL
             SELECT 'take', t.id, t.pool, t.at, NULL, NULL, t.stage, t.text
             FROM community_takes t WHERE t.shown AND t.pool = ANY($1)
         ) f ORDER BY f.at, f.what, f.id"
    )))
    .bind(pools)
    .fetch_all(pg)
    .await?)
}

/// Where each of `refs` (`screen.12`, `verdict.3`, ...) was committed, for
/// the record: its batch on `prefer` (the anchor network) if it has one,
/// whatever its state, so a seal elsewhere never hides one on its way
/// there; else elsewhere, landed first, then pending, then given up. Refs
/// in no batch are left out.
pub async fn seals_of(
    pg: &PgPool,
    refs: &[String],
    prefer: &str,
) -> anyhow::Result<HashMap<String, Seal>> {
    if refs.is_empty() {
        return Ok(HashMap::new());
    }
    #[derive(sqlx::FromRow)]
    struct SealRow {
        r: String,
        batch: i64,
        state: String,
        network: String,
        signature: Option<String>,
        slot: Option<i64>,
        block_time: Option<DateTime<Utc>>,
        landed_at: Option<DateTime<Utc>>,
    }
    let rows: Vec<SealRow> = sqlx::query_as(
        "SELECT DISTINCT ON (l.ref) l.ref AS r, b.id AS batch, b.state, b.network, b.signature, b.slot,
                b.block_time, b.landed_at
         FROM anchor_leaves l JOIN anchor_batches b ON b.id = l.batch_id
         WHERE l.kind = 'community' AND l.ref = ANY($1)
         ORDER BY l.ref, (b.network = $2) DESC, (b.state = 'landed') DESC,
                  (b.state = 'pending') DESC, b.id DESC",
    )
    .bind(refs)
    .bind(prefer)
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .map(|x| {
            let landed = x.state == "landed";
            (
                x.r,
                Seal {
                    batch: x.batch,
                    sent: x.signature.is_some(),
                    signature: if landed { x.signature } else { None },
                    state: x.state,
                    network: x.network,
                    slot: x.slot,
                    block_time: x.block_time,
                    landed_at: x.landed_at,
                },
            )
        })
        .collect())
}

/// When the first batch on `network` landed on Solana (its block time, or
/// when the brain saw it land if the block time isn't known yet): the
/// record counts flags from that day on unless the owner set another
/// (PoF Phase 0). `None` before any has landed.
pub async fn first_landed_anchor(
    pg: &PgPool,
    network: &str,
) -> anyhow::Result<Option<DateTime<Utc>>> {
    Ok(sqlx::query_scalar(
        "SELECT min(coalesce(block_time, landed_at)) FROM anchor_batches
         WHERE state = 'landed' AND network = $1",
    )
    .bind(network)
    .fetch_one(pg)
    .await?)
}

// ---- the model's spend ----

/// What a chat conversation's model calls cost in all (the lab keeps one a
/// UTC day, so this is the day's spend).
pub async fn conversation_spent(pg: &PgPool, conversation: i64) -> anyhow::Result<f64> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce(sum(cost_usd), 0)::float8 FROM chat_calls WHERE conversation_id = $1",
    )
    .bind(conversation)
    .fetch_one(pg)
    .await?)
}
