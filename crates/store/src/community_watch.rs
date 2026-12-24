//! Watchlists, the Telegram bot and what staked holders ask about most
//! (migration 9016): each staked wallet's watched coins and its alerts inbox,
//! the per-wallet daily cap, the watch's own Solana calls a day, the sampled
//! holder balances of each watched coin, the wallet ↔ Telegram links and
//! their one-use codes, the demo bot's runs. The rules live in
//! `mb_service::community::{watch, telegram}`; this module only reads and
//! writes. Times and days are passed in (the service's clock).

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

const WSOL: &str = "So11111111111111111111111111111111111111112";

// ---- coins ----

/// A coin a watchlist can hold: a graduate, or a PumpSwap/SOL pool the brain
/// knows with both vaults.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Coin {
    pub mint: String,
    pub pool: String,
    pub symbol: Option<String>,
    pub base_vault: String,
    pub quote_vault: String,
    pub graduated: bool,
}

/// The coin `address` names (a mint or a pool): the brain's graduate first,
/// else the busiest PumpSwap/SOL pool it knows for it with both vaults.
pub async fn resolve_coin(pg: &PgPool, address: &str) -> anyhow::Result<Option<Coin>> {
    let g: Option<Coin> = sqlx::query_as(
        "SELECT mint, pool, symbol, base_vault, quote_vault, true AS graduated
         FROM community_graduations WHERE pool = $1 OR mint = $1
         ORDER BY graduated_at DESC LIMIT 1",
    )
    .bind(address)
    .fetch_optional(pg)
    .await?;
    if g.is_some() {
        return Ok(g);
    }
    Ok(sqlx::query_as(
        "SELECT p.base_mint AS mint, p.address AS pool, t.symbol, p.base_vault, p.quote_vault,
                false AS graduated
         FROM pools p LEFT JOIN tokens t ON t.mint = p.base_mint
         WHERE (p.address = $1 OR p.base_mint = $1) AND p.dex = 'pumpswap' AND p.quote_mint = $2
           AND p.base_vault IS NOT NULL AND p.quote_vault IS NOT NULL
         ORDER BY p.reserve_usd DESC NULLS LAST, p.address LIMIT 1",
    )
    .bind(address)
    .bind(WSOL)
    .fetch_optional(pg)
    .await?)
}

// ---- watchlists ----

/// One of a wallet's watched coins.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Watched {
    pub mint: String,
    pub pool: String,
    pub symbol: Option<String>,
    pub added_at: DateTime<Utc>,
}

pub async fn watchlist(pg: &PgPool, wallet: &str) -> anyhow::Result<Vec<Watched>> {
    Ok(sqlx::query_as(
        "SELECT mint, pool, symbol, added_at FROM community_watchlist
         WHERE wallet = $1 ORDER BY added_at, mint",
    )
    .bind(wallet)
    .fetch_all(pg)
    .await?)
}

/// What adding a coin came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Added {
    New,
    Already,
    /// The wallet watches `max` coins already.
    Full,
}

/// Adds `coin` to `wallet`'s watchlist, at most `max` coins (one change per
/// wallet at a time, so two adds can't pass it together).
pub async fn add_watch(
    pg: &PgPool,
    wallet: &str,
    coin: &Coin,
    now: DateTime<Utc>,
    max: i64,
) -> anyhow::Result<Added> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_watchlist:' || $1))")
        .bind(wallet)
        .execute(&mut *tx)
        .await?;
    let have: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM community_watchlist WHERE wallet = $1 AND mint = $2)",
    )
    .bind(wallet)
    .bind(&coin.mint)
    .fetch_one(&mut *tx)
    .await?;
    if have {
        return Ok(Added::Already);
    }
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM community_watchlist WHERE wallet = $1")
        .bind(wallet)
        .fetch_one(&mut *tx)
        .await?;
    if n >= max {
        return Ok(Added::Full);
    }
    sqlx::query(
        "INSERT INTO community_watchlist (wallet, mint, pool, symbol, added_at) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(wallet)
    .bind(&coin.mint)
    .bind(&coin.pool)
    .bind(&coin.symbol)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Added::New)
}

/// Takes a coin (by its mint or pool) off `wallet`'s watchlist: the mint
/// removed, if it was there.
pub async fn remove_watch(
    pg: &PgPool,
    wallet: &str,
    address: &str,
) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "DELETE FROM community_watchlist WHERE wallet = $1 AND (mint = $2 OR pool = $2) RETURNING mint",
    )
    .bind(wallet)
    .bind(address)
    .fetch_optional(pg)
    .await?)
}

/// A coin some wallet watches, with its vaults and who watches it.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct WatchedCoin {
    pub pool: String,
    pub mint: String,
    pub symbol: Option<String>,
    pub base_vault: Option<String>,
    pub quote_vault: Option<String>,
    pub watchers: Vec<String>,
}

/// Every watched coin (`exclude`'s pools left out), the most watched first.
pub async fn watched_coins(pg: &PgPool, exclude: &[String]) -> anyhow::Result<Vec<WatchedCoin>> {
    Ok(sqlx::query_as(
        "SELECT w.pool, min(w.mint) AS mint, max(w.symbol) AS symbol,
                coalesce(max(g.base_vault), max(p.base_vault)) AS base_vault,
                coalesce(max(g.quote_vault), max(p.quote_vault)) AS quote_vault,
                array_agg(DISTINCT w.wallet ORDER BY w.wallet) AS watchers
         FROM community_watchlist w
         LEFT JOIN community_graduations g ON g.pool = w.pool
         LEFT JOIN pools p ON p.address = w.pool
         WHERE w.pool <> ALL($1)
         GROUP BY w.pool
         ORDER BY count(DISTINCT w.wallet) DESC, w.pool",
    )
    .bind(exclude)
    .fetch_all(pg)
    .await?)
}

/// Who watches `pool`: (wallet, mint, symbol) each.
pub async fn watched_of_pool(
    pg: &PgPool,
    pool: &str,
) -> anyhow::Result<Vec<(String, String, Option<String>)>> {
    Ok(sqlx::query_as(
        "SELECT wallet, mint, symbol FROM community_watchlist WHERE pool = $1 ORDER BY wallet",
    )
    .bind(pool)
    .fetch_all(pg)
    .await?)
}

/// Of `pools`, those the Brain Cam's moves watch reads already (hot
/// PumpSwap/SOL pools with a SOL vault).
pub async fn hot_of(pg: &PgPool, pools: &[String]) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT address FROM pools WHERE address = ANY($1) AND tier = 'hot' AND dex = 'pumpswap'
           AND quote_mint = $2 AND quote_vault IS NOT NULL",
    )
    .bind(pools)
    .bind(WSOL)
    .fetch_all(pg)
    .await?)
}

/// What the brain last saw of a watched pool: its SOL at graduation and its
/// latest look (stage, time, SOL), when it has them.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct PoolNow {
    pub pool: String,
    pub start_sol: Option<f64>,
    pub look_stage: Option<String>,
    pub look_at: Option<DateTime<Utc>>,
    pub look_sol: Option<f64>,
}

pub async fn pools_now(pg: &PgPool, pools: &[String]) -> anyhow::Result<Vec<PoolNow>> {
    Ok(sqlx::query_as(
        "SELECT p.pool, g.quote_raw::float8 / 1e9 AS start_sol, l.stage AS look_stage, l.at AS look_at,
                (l.facts->>'sol')::float8 AS look_sol
         FROM unnest($1::text[]) AS p(pool)
         LEFT JOIN community_graduations g ON g.pool = p.pool
         LEFT JOIN LATERAL (SELECT stage, at, facts FROM community_looks
                            WHERE pool = p.pool ORDER BY at DESC LIMIT 1) l ON true",
    )
    .bind(pools)
    .fetch_all(pg)
    .await?)
}

// ---- the inbox ----

/// An alert to put in watchers' inboxes.
#[derive(Clone, Debug, PartialEq)]
pub struct NewWatchAlert {
    pub mint: String,
    pub pool: String,
    pub symbol: Option<String>,
    pub kind: String,
    pub source: String,
    pub at: DateTime<Utc>,
    pub words: String,
    pub facts: Value,
    pub evidence: Option<Vec<u8>>,
}

/// What putting an alert in one wallet's inbox came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Notified {
    New(i64),
    /// The wallet has this alert already.
    Already,
    /// The wallet's alerts for the day are made: counted as left out.
    Capped,
}

/// Puts `a` in `wallet`'s inbox within its `cap` a UTC day (`day`): one
/// alert per wallet per source; past the cap it is counted as left out.
pub async fn notify(
    pg: &PgPool,
    wallet: &str,
    a: &NewWatchAlert,
    day: NaiveDate,
    cap: i64,
) -> anyhow::Result<Notified> {
    let mut tx = pg.begin().await?;
    sqlx::query(
        "INSERT INTO community_watch_days (day, wallet) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(day)
    .bind(wallet)
    .execute(&mut *tx)
    .await?;
    let made: i32 = sqlx::query_scalar(
        "SELECT alerts FROM community_watch_days WHERE day = $1 AND wallet = $2 FOR UPDATE",
    )
    .bind(day)
    .bind(wallet)
    .fetch_one(&mut *tx)
    .await?;
    let have: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM community_watch_alerts WHERE wallet = $1 AND source = $2)",
    )
    .bind(wallet)
    .bind(&a.source)
    .fetch_one(&mut *tx)
    .await?;
    if have {
        return Ok(Notified::Already);
    }
    if made as i64 >= cap {
        sqlx::query(
            "UPDATE community_watch_days SET dropped = dropped + 1 WHERE day = $1 AND wallet = $2",
        )
        .bind(day)
        .bind(wallet)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(Notified::Capped);
    }
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO community_watch_alerts (wallet, mint, pool, symbol, kind, source, at, words, facts, evidence)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
    )
    .bind(wallet)
    .bind(&a.mint)
    .bind(&a.pool)
    .bind(&a.symbol)
    .bind(&a.kind)
    .bind(&a.source)
    .bind(a.at)
    .bind(&a.words)
    .bind(&a.facts)
    .bind(&a.evidence)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE community_watch_days SET alerts = alerts + 1 WHERE day = $1 AND wallet = $2",
    )
    .bind(day)
    .bind(wallet)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Notified::New(id))
}

/// Whether an alert of `kind` about `pool` from another source than
/// `source` was made since `since` (for any wallet).
pub async fn recent_kind(
    pg: &PgPool,
    pool: &str,
    kind: &str,
    since: DateTime<Utc>,
    source: &str,
) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM community_watch_alerts
                        WHERE pool = $1 AND kind = $2 AND at >= $3 AND source <> $4)",
    )
    .bind(pool)
    .bind(kind)
    .bind(since)
    .bind(source)
    .fetch_one(pg)
    .await?)
}

/// An alert in a wallet's inbox.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct WatchAlert {
    pub id: i64,
    pub wallet: String,
    pub mint: String,
    pub pool: String,
    pub symbol: Option<String>,
    pub kind: String,
    pub at: DateTime<Utc>,
    pub words: String,
    pub facts: Value,
    pub read_at: Option<DateTime<Utc>>,
    pub dm: String,
}

const ALERT_COLS: &str = "id, wallet, mint, pool, symbol, kind, at, words, facts, read_at, dm";

/// A wallet's alerts, newest first: at most `limit`, older than `before`
/// when given.
pub async fn inbox(
    pg: &PgPool,
    wallet: &str,
    limit: i64,
    before: Option<i64>,
) -> anyhow::Result<Vec<WatchAlert>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ALERT_COLS} FROM community_watch_alerts
         WHERE wallet = $1 AND ($3::bigint IS NULL OR id < $3)
         ORDER BY id DESC LIMIT $2"
    )))
    .bind(wallet)
    .bind(limit)
    .bind(before)
    .fetch_all(pg)
    .await?)
}

/// A wallet's unread alerts, and its newest alert's id.
pub async fn unread(pg: &PgPool, wallet: &str) -> anyhow::Result<(i64, Option<i64>)> {
    Ok(sqlx::query_as(
        "SELECT count(*) FILTER (WHERE read_at IS NULL), max(id) FROM community_watch_alerts WHERE wallet = $1",
    )
    .bind(wallet)
    .fetch_one(pg)
    .await?)
}

/// Marks `wallet`'s alerts up to `upto` read: how many were unread.
pub async fn mark_read(
    pg: &PgPool,
    wallet: &str,
    upto: i64,
    now: DateTime<Utc>,
) -> anyhow::Result<u64> {
    Ok(sqlx::query(
        "UPDATE community_watch_alerts SET read_at = $3 WHERE wallet = $1 AND id <= $2 AND read_at IS NULL",
    )
    .bind(wallet)
    .bind(upto)
    .bind(now)
    .execute(pg)
    .await?
    .rows_affected())
}

/// A wallet's alerts and those left out on `day`.
pub async fn day_counts(pg: &PgPool, wallet: &str, day: NaiveDate) -> anyhow::Result<(i64, i64)> {
    Ok(sqlx::query_as(
        "SELECT alerts::bigint, dropped::bigint FROM community_watch_days WHERE day = $1 AND wallet = $2",
    )
    .bind(day)
    .bind(wallet)
    .fetch_optional(pg)
    .await?
    .unwrap_or((0, 0)))
}

/// An alert still to be sent by DM, with its wallet's Telegram chat (if
/// linked) and whether DMs to it are paused.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct DmDue {
    pub id: i64,
    pub wallet: String,
    pub mint: String,
    pub symbol: Option<String>,
    pub pool: String,
    pub kind: String,
    pub at: DateTime<Utc>,
    pub words: String,
    pub chat_id: Option<i64>,
    pub paused: bool,
}

/// Alerts not yet sent by DM (since `since`), oldest first, at most `limit`.
pub async fn dm_due(pg: &PgPool, since: DateTime<Utc>, limit: i64) -> anyhow::Result<Vec<DmDue>> {
    Ok(sqlx::query_as(
        "SELECT a.id, a.wallet, a.mint, a.symbol, a.pool, a.kind, a.at, a.words, l.chat_id,
                (l.dm_paused_at IS NOT NULL) AS paused
         FROM community_watch_alerts a
         LEFT JOIN community_telegram_links l ON l.wallet = a.wallet
         WHERE a.dm = 'none' AND a.at >= $1
         ORDER BY a.id LIMIT $2",
    )
    .bind(since)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Alerts older than `before` still waiting for a DM: marked as never sent
/// (`off`), so they don't wait for ever.
pub async fn dm_expire(pg: &PgPool, before: DateTime<Utc>) -> anyhow::Result<u64> {
    Ok(
        sqlx::query("UPDATE community_watch_alerts SET dm = 'off' WHERE dm = 'none' AND at < $1")
            .bind(before)
            .execute(pg)
            .await?
            .rows_affected(),
    )
}

/// What became of an alert's DM.
pub async fn set_dm(pg: &PgPool, id: i64, state: &str, now: DateTime<Utc>) -> anyhow::Result<()> {
    sqlx::query("UPDATE community_watch_alerts SET dm = $2, dm_at = $3 WHERE id = $1")
        .bind(id)
        .bind(state)
        .bind(now)
        .execute(pg)
        .await?;
    Ok(())
}

// ---- the Brain Cam's own alerts and moves, for watched pools ----

/// A live alert (`community_alerts`) of a watched pool.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct SiteAlert {
    pub id: i64,
    pub pool: String,
    pub at: DateTime<Utc>,
    pub words: String,
    pub from_sol: f64,
    pub to_sol: f64,
    pub lost_pct: f64,
    pub window_s: i32,
    pub evidence: Option<Vec<u8>>,
}

/// Live alerts after id `after` of `pools`, oldest first; and the newest
/// alert's id overall (the next cursor).
pub async fn site_alerts_after(
    pg: &PgPool,
    after: i64,
    pools: &[String],
) -> anyhow::Result<(Vec<SiteAlert>, i64)> {
    let rows: Vec<SiteAlert> = sqlx::query_as(
        "SELECT id, pool, at, words, from_sol, to_sol, lost_pct, window_s, evidence
         FROM community_alerts WHERE id > $1 AND pool = ANY($2) AND removed_at IS NULL
         ORDER BY id LIMIT 500",
    )
    .bind(after)
    .bind(pools)
    .fetch_all(pg)
    .await?;
    let top: i64 = sqlx::query_scalar("SELECT coalesce(max(id), 0) FROM community_alerts")
        .fetch_one(pg)
        .await?;
    let next = match rows.last() {
        Some(r) if rows.len() == 500 => r.id,
        _ => top.max(after),
    };
    Ok((rows, next))
}

/// A Brain Cam move (`community_moves`) of a watched pool.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct SiteMove {
    pub id: i64,
    pub pool: String,
    pub kind: String,
    pub at: DateTime<Utc>,
    pub sol: f64,
    pub share: f64,
    pub before_sol: f64,
    pub after_sol: f64,
    pub window_s: i32,
    pub evidence: Option<Vec<u8>>,
}

/// Drops and outflows after id `after` of `pools`, oldest first; and the
/// next cursor.
pub async fn site_moves_after(
    pg: &PgPool,
    after: i64,
    pools: &[String],
) -> anyhow::Result<(Vec<SiteMove>, i64)> {
    let rows: Vec<SiteMove> = sqlx::query_as(
        "SELECT id, pool, kind, at, sol, share, before_sol, after_sol, window_s, evidence
         FROM community_moves WHERE id > $1 AND pool = ANY($2) AND kind IN ('drop', 'outflow')
         ORDER BY id LIMIT 500",
    )
    .bind(after)
    .bind(pools)
    .fetch_all(pg)
    .await?;
    let top: i64 = sqlx::query_scalar("SELECT coalesce(max(id), 0) FROM community_moves")
        .fetch_one(pg)
        .await?;
    let next = match rows.last() {
        Some(r) if rows.len() == 500 => r.id,
        _ => top.max(after),
    };
    Ok((rows, next))
}

/// The newest live alert's and move's ids (where a fresh watch starts).
pub async fn site_tops(pg: &PgPool) -> anyhow::Result<(i64, i64)> {
    Ok(sqlx::query_as(
        "SELECT (SELECT coalesce(max(id), 0) FROM community_alerts),
                (SELECT coalesce(max(id), 0) FROM community_moves)",
    )
    .fetch_one(pg)
    .await?)
}

// ---- the watch's own reads ----

/// Takes `n` calls from the day's `cap`: whether they were taken.
pub async fn take_reads(pg: &PgPool, day: NaiveDate, n: i64, cap: i64) -> anyhow::Result<bool> {
    sqlx::query("INSERT INTO community_watch_reads (day) VALUES ($1) ON CONFLICT DO NOTHING")
        .bind(day)
        .execute(pg)
        .await?;
    Ok(sqlx::query(
        "UPDATE community_watch_reads SET calls = calls + $2 WHERE day = $1 AND calls + $2 <= $3",
    )
    .bind(day)
    .bind(n as i32)
    .bind(cap)
    .execute(pg)
    .await?
    .rows_affected()
        == 1)
}

pub async fn reads_used(pg: &PgPool, day: NaiveDate) -> anyhow::Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT calls::bigint FROM community_watch_reads WHERE day = $1")
            .bind(day)
            .fetch_optional(pg)
            .await?
            .unwrap_or(0),
    )
}

// ---- holder samples ----

/// A watched coin's sampled holder accounts (`accounts`: a list of
/// `{address, role, amount}`, amounts as strings of raw units).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Sample {
    pub pool: String,
    pub mint: String,
    pub supply: Option<f64>,
    pub decimals: Option<i16>,
    pub listed_at: Option<DateTime<Utc>>,
    pub sampled_at: Option<DateTime<Utc>>,
    pub accounts: Value,
    pub split_accounts: Option<i64>,
    pub evidence: Option<Vec<u8>>,
}

pub async fn samples(pg: &PgPool, pools: &[String]) -> anyhow::Result<Vec<Sample>> {
    Ok(sqlx::query_as(
        "SELECT pool, mint, supply::float8 AS supply, decimals, listed_at, sampled_at, accounts,
                split_accounts, evidence
         FROM community_watch_samples WHERE pool = ANY($1)",
    )
    .bind(pools)
    .fetch_all(pg)
    .await?)
}

pub async fn put_sample(pg: &PgPool, s: &Sample) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_watch_samples
             (pool, mint, supply, decimals, listed_at, sampled_at, accounts, split_accounts, evidence)
         VALUES ($1, $2, $3::float8::numeric(20,0), $4, $5, $6, $7, $8, $9)
         ON CONFLICT (pool) DO UPDATE SET mint = EXCLUDED.mint, supply = EXCLUDED.supply,
             decimals = EXCLUDED.decimals, listed_at = EXCLUDED.listed_at,
             sampled_at = EXCLUDED.sampled_at, accounts = EXCLUDED.accounts,
             split_accounts = EXCLUDED.split_accounts, evidence = EXCLUDED.evidence",
    )
    .bind(&s.pool)
    .bind(&s.mint)
    .bind(s.supply)
    .bind(s.decimals)
    .bind(s.listed_at)
    .bind(s.sampled_at)
    .bind(&s.accounts)
    .bind(s.split_accounts)
    .bind(&s.evidence)
    .execute(pg)
    .await?;
    Ok(())
}

/// A graduate's stored facts the samples need: the getTransaction answer it
/// was found in (for the coin's creator), its mint facts (supply, decimals,
/// token program).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct GradFacts {
    pub pool: String,
    pub evidence: Option<Vec<u8>>,
    pub mint_facts: Value,
    pub decimals: Option<i16>,
}

pub async fn grad_facts(pg: &PgPool, pool: &str) -> anyhow::Result<Option<GradFacts>> {
    Ok(sqlx::query_as(
        "SELECT pool, evidence, mint_facts, decimals FROM community_graduations WHERE pool = $1",
    )
    .bind(pool)
    .fetch_optional(pg)
    .await?)
}

/// The latest look's split-supply facts of a pool (`split_accounts`,
/// `split_pct`), when that look saw a split.
pub async fn latest_split(pg: &PgPool, pool: &str) -> anyhow::Result<Option<(f64, f64)>> {
    let row: Option<(Option<f64>, Option<f64>)> = sqlx::query_as(
        "SELECT (facts->>'split_accounts')::float8, (facts->>'split_pct')::float8
         FROM community_looks WHERE pool = $1 ORDER BY at DESC LIMIT 1",
    )
    .bind(pool)
    .fetch_optional(pg)
    .await?;
    Ok(match row {
        Some((Some(a), Some(p))) if a >= 10.0 => Some((a, p)),
        _ => None,
    })
}

// ---- Telegram ----

/// A wallet linked to a Telegram chat.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Link {
    pub wallet: String,
    pub chat_id: i64,
    pub username: Option<String>,
    pub linked_at: DateTime<Utc>,
    pub dm_paused_at: Option<DateTime<Utc>>,
    pub dm_error: Option<String>,
}

const LINK_COLS: &str = "wallet, chat_id, username, linked_at, dm_paused_at, dm_error";

/// Stores a linking code's hash for `wallet` (valid until `expires`), at
/// most `per_day` a UTC day per wallet: false past it.
pub async fn put_code(
    pg: &PgPool,
    hash: &[u8],
    wallet: &str,
    now: DateTime<Utc>,
    expires: DateTime<Utc>,
    per_day: i64,
) -> anyhow::Result<bool> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_telegram_codes:' || $1))")
        .bind(wallet)
        .execute(&mut *tx)
        .await?;
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM community_telegram_codes
         WHERE wallet = $1 AND created_at >= date_trunc('day', $2 AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'",
    )
    .bind(wallet)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;
    if n >= per_day {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO community_telegram_codes (hash, wallet, created_at, expires_at) VALUES ($1, $2, $3, $4)",
    )
    .bind(hash)
    .bind(wallet)
    .bind(now)
    .bind(expires)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// Uses a code (by its hash) for `chat`: its wallet, when it is valid, not
/// expired and not used before (it can't be used again).
pub async fn use_code(
    pg: &PgPool,
    hash: &[u8],
    chat: i64,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "UPDATE community_telegram_codes SET used_at = $3, chat_id = $2
         WHERE hash = $1 AND used_at IS NULL AND expires_at > $3 RETURNING wallet",
    )
    .bind(hash)
    .bind(chat)
    .bind(now)
    .fetch_optional(pg)
    .await?)
}

/// Links `wallet` to `chat` (any earlier link of either is replaced).
pub async fn link(
    pg: &PgPool,
    wallet: &str,
    chat: i64,
    username: Option<&str>,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    let mut tx = pg.begin().await?;
    sqlx::query("DELETE FROM community_telegram_links WHERE wallet = $1 OR chat_id = $2")
        .bind(wallet)
        .bind(chat)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO community_telegram_links (wallet, chat_id, username, linked_at) VALUES ($1, $2, $3, $4)",
    )
    .bind(wallet)
    .bind(chat)
    .bind(username)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn link_of_wallet(pg: &PgPool, wallet: &str) -> anyhow::Result<Option<Link>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LINK_COLS} FROM community_telegram_links WHERE wallet = $1"
    )))
    .bind(wallet)
    .fetch_optional(pg)
    .await?)
}

pub async fn link_of_chat(pg: &PgPool, chat: i64) -> anyhow::Result<Option<Link>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LINK_COLS} FROM community_telegram_links WHERE chat_id = $1"
    )))
    .bind(chat)
    .fetch_optional(pg)
    .await?)
}

/// Unlinks a wallet: the chat it was linked to.
pub async fn unlink_wallet(pg: &PgPool, wallet: &str) -> anyhow::Result<Option<i64>> {
    Ok(sqlx::query_scalar(
        "DELETE FROM community_telegram_links WHERE wallet = $1 RETURNING chat_id",
    )
    .bind(wallet)
    .fetch_optional(pg)
    .await?)
}

/// Unlinks a chat: the wallet it was linked to.
pub async fn unlink_chat(pg: &PgPool, chat: i64) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "DELETE FROM community_telegram_links WHERE chat_id = $1 RETURNING wallet",
    )
    .bind(chat)
    .fetch_optional(pg)
    .await?)
}

/// DMs to `chat` refused by Telegram (`why`): paused until the holder
/// writes to the bot again.
pub async fn pause_dm(pg: &PgPool, chat: i64, why: &str, now: DateTime<Utc>) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_telegram_links SET dm_paused_at = $2, dm_error = $3 WHERE chat_id = $1",
    )
    .bind(chat)
    .bind(now)
    .bind(why)
    .execute(pg)
    .await?;
    Ok(())
}

pub async fn resume_dm(pg: &PgPool, chat: i64) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_telegram_links SET dm_paused_at = NULL, dm_error = NULL
         WHERE chat_id = $1 AND dm_paused_at IS NOT NULL",
    )
    .bind(chat)
    .execute(pg)
    .await?;
    Ok(())
}

// ---- the demo bot ----

pub async fn demo_start(pg: &PgPool, at: DateTime<Utc>, question: &str) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO community_telegram_demos (at, question, state) VALUES ($1, $2, 'asking') RETURNING id",
    )
    .bind(at)
    .bind(question)
    .fetch_one(pg)
    .await?)
}

#[allow(clippy::too_many_arguments)]
pub async fn demo_finish(
    pg: &PgPool,
    id: i64,
    state: &str,
    turn: Option<i64>,
    share: Option<&str>,
    detail: Option<&str>,
    cost_usd: f64,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_telegram_demos SET state = $2, turn = $3, share = $4, detail = $5, cost_usd = $6
         WHERE id = $1",
    )
    .bind(id)
    .bind(state)
    .bind(turn)
    .bind(share)
    .bind(detail)
    .bind(cost_usd)
    .execute(pg)
    .await?;
    Ok(())
}

/// A demo run.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Demo {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub question: String,
    pub turn: Option<i64>,
    pub share: Option<String>,
    pub state: String,
    pub detail: Option<String>,
    pub cost_usd: f64,
}

/// The share a demo run posted (its post's `ref` is the run's id).
pub async fn demo_share(pg: &PgPool, run: i64) -> anyhow::Result<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT share FROM community_telegram_demos WHERE id = $1")
            .bind(run)
            .fetch_optional(pg)
            .await?
            .flatten(),
    )
}

pub async fn demos_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<Vec<Demo>> {
    Ok(sqlx::query_as(
        "SELECT id, at, question, turn, share, state, detail, cost_usd FROM community_telegram_demos
         WHERE at >= $1 ORDER BY id DESC",
    )
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// The demo runs of the UTC day of `now` that asked (not skipped), and the
/// newest run's time.
pub async fn demo_day(
    pg: &PgPool,
    now: DateTime<Utc>,
) -> anyhow::Result<(i64, Option<DateTime<Utc>>)> {
    Ok(sqlx::query_as(
        "SELECT count(*) FILTER (WHERE state <> 'skipped'
                  AND at >= date_trunc('day', $1 AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'),
                max(at) FILTER (WHERE state <> 'skipped')
         FROM community_telegram_demos",
    )
    .bind(now)
    .fetch_one(pg)
    .await?)
}

/// What `wallet`'s asks have cost since `since` (USD).
pub async fn ask_spend(pg: &PgPool, wallet: &str, since: DateTime<Utc>) -> anyhow::Result<f64> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce(sum(cost_usd), 0)::float8 FROM community_ask_turns WHERE wallet = $1 AND at >= $2",
    )
    .bind(wallet)
    .bind(since)
    .fetch_one(pg)
    .await?)
}

// ---- what staked holders ask about (item 12) ----

/// The (coin, wallet) and (lookup, wallet) pairs of today's asks by
/// eligible staked wallets (a share-based allowance above zero that day and
/// at least `min_staked` staked: held tokens alone, excluded wallets and
/// anything not a holder's never count), each pair once. Seeded lookups
/// count (they come from the question); lookups refused never do.
pub async fn asked_since(
    pg: &PgPool,
    since: DateTime<Utc>,
    day: NaiveDate,
    min_staked: f64,
) -> anyhow::Result<(Vec<(String, String)>, Vec<(String, String)>)> {
    let coins: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT l.coin, t.wallet FROM community_ask_lookups l
         JOIN community_ask_turns t ON t.id = l.turn
         JOIN community_ask_allowances a ON a.wallet = t.wallet AND a.day = $2
         WHERE l.at >= $1 AND l.coin IS NOT NULL AND a.allowance > 0 AND a.staked > 0
           AND a.staked >= $3 AND l.outcome <> 'refused'",
    )
    .bind(since)
    .bind(day)
    .bind(min_staked)
    .fetch_all(pg)
    .await?;
    let tools: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT l.tool, t.wallet FROM community_ask_lookups l
         JOIN community_ask_turns t ON t.id = l.turn
         JOIN community_ask_allowances a ON a.wallet = t.wallet AND a.day = $2
         WHERE l.at >= $1 AND a.allowance > 0 AND a.staked > 0 AND a.staked >= $3
           AND l.outcome <> 'refused'",
    )
    .bind(since)
    .bind(day)
    .bind(min_staked)
    .fetch_all(pg)
    .await?;
    Ok((coins, tools))
}

/// What the brain knows of each of `addresses` as a coin: (the address, its
/// pool, its mint, its symbol). Addresses it doesn't know are left out.
pub async fn coins_named(
    pg: &PgPool,
    addresses: &[String],
) -> anyhow::Result<Vec<(String, String, String, Option<String>)>> {
    Ok(sqlx::query_as(
        "SELECT a, x.pool, x.mint, x.symbol FROM unnest($1::text[]) AS a
         JOIN LATERAL (
             SELECT g.pool, g.mint, g.symbol FROM community_graduations g
             WHERE g.pool = a OR g.mint = a
             UNION ALL
             SELECT p.address, p.base_mint, t.symbol FROM pools p
             LEFT JOIN tokens t ON t.mint = p.base_mint
             WHERE (p.address = a OR p.base_mint = a) AND p.quote_mint = $2
             LIMIT 1
         ) x ON true",
    )
    .bind(addresses)
    .bind(WSOL)
    .fetch_all(pg)
    .await?)
}

// ---- retention ----

/// Forgets what is past keeping: alerts after 30 days, days and reads after
/// 7, codes a day after they expire, samples of pools nobody watches, demo
/// runs after 90 days.
pub async fn prune(pg: &PgPool, now: DateTime<Utc>) -> anyhow::Result<u64> {
    let mut n = 0;
    for (sql, cut) in [
        (
            "DELETE FROM community_watch_alerts WHERE at < $1",
            now - chrono::Duration::days(30),
        ),
        (
            "DELETE FROM community_telegram_codes WHERE expires_at < $1",
            now - chrono::Duration::days(1),
        ),
        (
            "DELETE FROM community_telegram_demos WHERE at < $1",
            now - chrono::Duration::days(90),
        ),
    ] {
        n += sqlx::query(sql)
            .bind(cut)
            .execute(pg)
            .await?
            .rows_affected();
    }
    let week = (now - chrono::Duration::days(7)).date_naive();
    for sql in [
        "DELETE FROM community_watch_days WHERE day < $1",
        "DELETE FROM community_watch_reads WHERE day < $1",
    ] {
        n += sqlx::query(sql)
            .bind(week)
            .execute(pg)
            .await?
            .rows_affected();
    }
    n += sqlx::query(
        "DELETE FROM community_watch_samples s
         WHERE NOT EXISTS (SELECT 1 FROM community_watchlist w WHERE w.pool = s.pool)",
    )
    .execute(pg)
    .await?
    .rows_affected();
    Ok(n)
}
