//! Community edition: what a coin's chart reads besides its prices (the
//! candles come from `community_ask`'s price readers): the coin a pasted
//! address stands for, and every stored record of what the brain saw about
//! it, for the markers on its chart and the "what happened" timeline. Read
//! only; no new tables.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;

const WSOL: &str = "So11111111111111111111111111111111111111112";

/// The coin an address stands for: its pool (the one the brain charts) and
/// mint, and its symbol where the brain knows it.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Coin {
    pub pool: String,
    pub mint: String,
    pub symbol: Option<String>,
    /// The pool's name as CoinGecko gives it ("ABC / SOL"), when known.
    pub name: Option<String>,
    pub graduated: bool,
}

/// The coin `address` stands for: a pool the chain watch saw graduate (by
/// its pool or its mint), else a pool the brain knows (by its address),
/// else the largest pool of that mint the brain knows. Pools in `exclude`
/// (MATRIOSHKA's own) are never returned.
pub async fn resolve(
    pg: &PgPool,
    address: &str,
    exclude: &[String],
) -> anyhow::Result<Option<Coin>> {
    let g: Option<Coin> = sqlx::query_as(
        "SELECT pool, mint, symbol, name, true AS graduated FROM community_graduations
         WHERE (pool = $1 OR mint = $1) AND NOT pool = ANY($2) AND NOT mint = ANY($2)
         ORDER BY graduated_at DESC LIMIT 1",
    )
    .bind(address)
    .bind(exclude)
    .fetch_optional(pg)
    .await?;
    if g.is_some() {
        return Ok(g);
    }
    Ok(sqlx::query_as(
        "SELECT p.address AS pool, p.base_mint AS mint,
                nullif(split_part(p.name, ' / ', 1), '') AS symbol, p.name, false AS graduated
         FROM pools p
         WHERE (p.address = $1 OR p.base_mint = $1)
           AND NOT p.address = ANY($2) AND NOT p.base_mint = ANY($2)
         ORDER BY (p.address = $1) DESC, (p.quote_mint = $3) DESC,
                  p.reserve_usd DESC NULLS LAST, p.volume_h24_usd DESC NULLS LAST, p.address
         LIMIT 1",
    )
    .bind(address)
    .bind(exclude)
    .bind(WSOL)
    .fetch_optional(pg)
    .await?)
}

/// A graduation: when, its transaction, and the SOL its pool started with.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Graduation {
    pub at: DateTime<Utc>,
    pub signature: String,
    pub sol_start: f64,
}

pub async fn graduation(pg: &PgPool, pool: &str) -> anyhow::Result<Option<Graduation>> {
    Ok(sqlx::query_as(
        "SELECT graduated_at AS at, signature, quote_raw::float8 / 1e9 AS sol_start
         FROM community_graduations WHERE pool = $1",
    )
    .bind(pool)
    .fetch_optional(pg)
    .await?)
}

/// One of the brain's checks (a `screens` row).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Screen {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub pass: bool,
    pub rules: Value,
}

/// The pool's latest `limit` checks, oldest first.
pub async fn screens(pg: &PgPool, pool: &str, limit: i64) -> anyhow::Result<Vec<Screen>> {
    Ok(sqlx::query_as(
        "SELECT id, at, pass, rules FROM (
             SELECT id, at, pass, rules FROM screens WHERE pool = $1 ORDER BY at DESC, id DESC LIMIT $2
         ) s ORDER BY at, id",
    )
    .bind(pool)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A look at a graduate (15 minutes to 7 days after): the facts read then
/// and the stored answers they came from.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Look {
    pub stage: String,
    pub at: DateTime<Utc>,
    pub facts: Value,
    pub evidence: Value,
}

/// Every look at the pool, oldest first.
pub async fn looks(pg: &PgPool, pool: &str) -> anyhow::Result<Vec<Look>> {
    Ok(sqlx::query_as(
        "SELECT stage, at, facts, evidence FROM community_looks WHERE pool = $1
         UNION ALL
         SELECT stage, at, facts, evidence FROM community_long_looks WHERE pool = $1
         ORDER BY at",
    )
    .bind(pool)
    .fetch_all(pg)
    .await?)
}

/// Money moving into or out of the pool between two reads, or a sharp drop.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Move {
    pub id: i64,
    pub kind: String,
    pub at: DateTime<Utc>,
    pub sol: f64,
    pub share: f64,
    pub before_sol: f64,
    pub after_sol: f64,
    pub window_s: i32,
    /// The stored read that showed it (hex), when kept.
    pub evidence: Option<String>,
}

/// The pool's latest `limit` moves, oldest first.
pub async fn moves(pg: &PgPool, pool: &str, limit: i64) -> anyhow::Result<Vec<Move>> {
    Ok(sqlx::query_as(
        "SELECT * FROM (
             SELECT id, kind, at, sol, share, before_sol, after_sol, window_s,
                    encode(evidence, 'hex') AS evidence
             FROM community_moves WHERE pool = $1 ORDER BY at DESC, id DESC LIMIT $2
         ) m ORDER BY at, id",
    )
    .bind(pool)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A live alert: the pool lost most of its SOL within minutes.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Alert {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub from_sol: f64,
    pub to_sol: f64,
    pub lost_pct: f64,
    pub window_s: i32,
    pub evidence: Option<String>,
}

/// The pool's live alerts still shown (the owner's take-downs left out).
pub async fn alerts(pg: &PgPool, pool: &str) -> anyhow::Result<Vec<Alert>> {
    Ok(sqlx::query_as(
        "SELECT id, at, from_sol, to_sol, lost_pct, window_s, encode(evidence, 'hex') AS evidence
         FROM community_alerts WHERE pool = $1 AND removed_at IS NULL ORDER BY at, id LIMIT 50",
    )
    .bind(pool)
    .fetch_all(pg)
    .await?)
}

/// A take the brain showed (never one held back).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Take {
    pub id: i64,
    pub stage: String,
    pub at: DateTime<Utc>,
    pub text: String,
}

pub async fn takes(pg: &PgPool, pool: &str) -> anyhow::Result<Vec<Take>> {
    Ok(sqlx::query_as(
        "SELECT id, stage, at, text FROM community_takes WHERE pool = $1 AND shown ORDER BY at, id",
    )
    .bind(pool)
    .fetch_all(pg)
    .await?)
}

/// A coin's origins, once read (`coin_origins`): what was found and the
/// first stored answer it came from.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Origin {
    pub done_at: Option<DateTime<Utc>>,
    pub result: Value,
    pub evidence: Option<String>,
}

pub async fn origin(pg: &PgPool, mint: &str) -> anyhow::Result<Option<Origin>> {
    Ok(sqlx::query_as(
        "SELECT done_at, result, evidence->0->>'hash' AS evidence
         FROM community_origins WHERE mint = $1 AND state = 'done' AND result IS NOT NULL",
    )
    .bind(mint)
    .fetch_optional(pg)
    .await?)
}

/// The latest request to collect a coin (by its address or its pool) made
/// since `since`: its state, and when.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Collecting {
    pub id: i64,
    pub state: String,
    pub requested_at: DateTime<Utc>,
    pub ready_at: Option<DateTime<Utc>>,
    pub reason: Option<String>,
}

pub async fn collecting(
    pg: &PgPool,
    keys: &[String],
    since: DateTime<Utc>,
) -> anyhow::Result<Option<Collecting>> {
    Ok(sqlx::query_as(
        "SELECT id, state, requested_at, ready_at, reason FROM community_ask_acquisitions
         WHERE (coin = ANY($1) OR pool = ANY($1)) AND requested_at > $2
         ORDER BY requested_at DESC LIMIT 1",
    )
    .bind(keys)
    .bind(since)
    .fetch_optional(pg)
    .await?)
}

/// When the brain last stored a price for the pool, from any of the sources
/// a chart draws on (CoinGecko's candles, its reserve readings, its looks),
/// however long ago; `None` when it has never stored one.
pub async fn latest_price(pg: &PgPool, pool: &str) -> anyhow::Result<Option<DateTime<Utc>>> {
    Ok(sqlx::query_scalar(
        "SELECT greatest(
             (SELECT max(bucket) FROM ohlcv_1m WHERE pool = $1),
             (SELECT max(event_time) FROM pool_reserves WHERE pool = $1 AND base_raw > 0 AND quote_raw > 0),
             (SELECT max(at) FROM community_looks WHERE pool = $1 AND facts ? 'sol'),
             (SELECT max(at) FROM community_long_looks WHERE pool = $1 AND facts ? 'sol'))",
    )
    .bind(pool)
    .fetch_one(pg)
    .await?)
}
