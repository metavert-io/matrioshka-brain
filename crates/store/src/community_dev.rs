//! The Developers program (migration 9008): holders' developer keys and the
//! API's usage counts. The rules (who may make a key, when it identifies
//! its wallet, how callers are named) live in
//! `mb_service::community::dev`; this module only reads and writes. Times
//! and days are passed in (the service's clock).

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use sqlx::PgPool;

/// A developer key as stored (never its token).
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct DevKey {
    pub id: i64,
    pub wallet: String,
    pub name: String,
    pub prefix: String,
    pub created_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
}

const KEY_COLS: &str = "id, wallet, name, prefix, created_at, revoked_at, last_used_at";

/// What creating a key did.
#[derive(Clone, Debug, PartialEq)]
pub enum Created {
    Key(DevKey),
    /// The wallet already has `max_live` live keys.
    TooMany,
}

/// Creates a key for `wallet` unless it already has `max_live` live ones
/// (checked and written under a lock on the wallet, so two requests at once
/// can't both make the fourth).
pub async fn create_key(
    pg: &PgPool,
    wallet: &str,
    name: &str,
    token_hash: &[u8; 32],
    prefix: &str,
    max_live: i64,
    now: DateTime<Utc>,
) -> anyhow::Result<Created> {
    let mut tx = pg.begin().await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('community_dev_keys:' || $1, 9008))",
    )
    .bind(wallet)
    .execute(&mut *tx)
    .await?;
    let live: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM community_dev_keys WHERE wallet = $1 AND revoked_at IS NULL",
    )
    .bind(wallet)
    .fetch_one(&mut *tx)
    .await?;
    if live >= max_live {
        return Ok(Created::TooMany);
    }
    let k: DevKey = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO community_dev_keys (wallet, name, token_hash, prefix, created_at)
         VALUES ($1, $2, $3, $4, $5) RETURNING {KEY_COLS}"
    )))
    .bind(wallet)
    .bind(name)
    .bind(token_hash.as_slice())
    .bind(prefix)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Created::Key(k))
}

/// A wallet's live keys, oldest first.
pub async fn keys_of(pg: &PgPool, wallet: &str) -> anyhow::Result<Vec<DevKey>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {KEY_COLS} FROM community_dev_keys WHERE wallet = $1 AND revoked_at IS NULL
         ORDER BY created_at, id"
    )))
    .bind(wallet)
    .fetch_all(pg)
    .await?)
}

/// The live key with this token hash.
pub async fn key_by_hash(pg: &PgPool, token_hash: &[u8; 32]) -> anyhow::Result<Option<DevKey>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {KEY_COLS} FROM community_dev_keys WHERE token_hash = $1 AND revoked_at IS NULL"
    )))
    .bind(token_hash.as_slice())
    .fetch_optional(pg)
    .await?)
}

/// Keys by id, revoked ones too (the owner's usage names them).
pub async fn keys_by_ids(pg: &PgPool, ids: &[i64]) -> anyhow::Result<Vec<DevKey>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {KEY_COLS} FROM community_dev_keys WHERE id = ANY($1) ORDER BY id"
    )))
    .bind(ids)
    .fetch_all(pg)
    .await?)
}

/// Revokes `id` if it is `wallet`'s and still live; false otherwise (another
/// wallet's key, an unknown id and a revoked key all look the same).
pub async fn revoke_key(
    pg: &PgPool,
    id: i64,
    wallet: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let r = sqlx::query(
        "UPDATE community_dev_keys SET revoked_at = $3
         WHERE id = $1 AND wallet = $2 AND revoked_at IS NULL",
    )
    .bind(id)
    .bind(wallet)
    .bind(now)
    .execute(pg)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// One counted cell: requests on a day by a caller to an endpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct UsageRow {
    pub day: NaiveDate,
    pub kind: String,
    pub caller: String,
    pub endpoint: String,
    pub requests: i64,
}

/// Adds counted requests to the stored ones.
pub async fn add_usage(pg: &PgPool, rows: &[UsageRow]) -> anyhow::Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let days: Vec<NaiveDate> = rows.iter().map(|r| r.day).collect();
    let kinds: Vec<&str> = rows.iter().map(|r| r.kind.as_str()).collect();
    let callers: Vec<&str> = rows.iter().map(|r| r.caller.as_str()).collect();
    let endpoints: Vec<&str> = rows.iter().map(|r| r.endpoint.as_str()).collect();
    let n: Vec<i64> = rows.iter().map(|r| r.requests).collect();
    sqlx::query(
        "INSERT INTO community_api_usage (day, caller_kind, caller, endpoint, requests)
         SELECT * FROM unnest($1::date[], $2::text[], $3::text[], $4::text[], $5::bigint[])
         ON CONFLICT (day, caller_kind, caller, endpoint)
         DO UPDATE SET requests = community_api_usage.requests + EXCLUDED.requests",
    )
    .bind(&days)
    .bind(&kinds)
    .bind(&callers)
    .bind(&endpoints)
    .bind(&n)
    .execute(pg)
    .await?;
    Ok(())
}

/// Records when keys were last used (never moving a time back).
pub async fn touch_keys(pg: &PgPool, seen: &[(i64, DateTime<Utc>)]) -> anyhow::Result<()> {
    if seen.is_empty() {
        return Ok(());
    }
    let ids: Vec<i64> = seen.iter().map(|s| s.0).collect();
    let ats: Vec<DateTime<Utc>> = seen.iter().map(|s| s.1).collect();
    sqlx::query(
        "UPDATE community_dev_keys k SET last_used_at = GREATEST(k.last_used_at, s.at)
         FROM unnest($1::bigint[], $2::timestamptz[]) AS s(id, at) WHERE k.id = s.id",
    )
    .bind(&ids)
    .bind(&ats)
    .execute(pg)
    .await?;
    Ok(())
}

/// Records when callers of a kind were last seen (partners).
pub async fn touch_callers(
    pg: &PgPool,
    kind: &str,
    seen: &[(String, DateTime<Utc>)],
) -> anyhow::Result<()> {
    if seen.is_empty() {
        return Ok(());
    }
    let callers: Vec<&str> = seen.iter().map(|s| s.0.as_str()).collect();
    let ats: Vec<DateTime<Utc>> = seen.iter().map(|s| s.1).collect();
    sqlx::query(
        "INSERT INTO community_api_last_used (caller_kind, caller, last_used_at)
         SELECT $1, c, a FROM unnest($2::text[], $3::timestamptz[]) AS s(c, a)
         ON CONFLICT (caller_kind, caller)
         DO UPDATE SET last_used_at = GREATEST(community_api_last_used.last_used_at, EXCLUDED.last_used_at)",
    )
    .bind(kind)
    .bind(&callers)
    .bind(&ats)
    .execute(pg)
    .await?;
    Ok(())
}

/// When each caller of a kind was last seen.
pub async fn last_used(pg: &PgPool, kind: &str) -> anyhow::Result<Vec<(String, DateTime<Utc>)>> {
    Ok(sqlx::query_as(
        "SELECT caller, last_used_at FROM community_api_last_used WHERE caller_kind = $1",
    )
    .bind(kind)
    .fetch_all(pg)
    .await?)
}

/// Deletes counts from before `before`; how many rows went.
pub async fn prune_usage(pg: &PgPool, before: NaiveDate) -> anyhow::Result<u64> {
    Ok(
        sqlx::query("DELETE FROM community_api_usage WHERE day < $1")
            .bind(before)
            .execute(pg)
            .await?
            .rows_affected(),
    )
}

/// Requests since `since` by kind (keyless included).
pub async fn totals(pg: &PgPool, since: NaiveDate) -> anyhow::Result<Vec<(String, i64)>> {
    Ok(sqlx::query_as(
        "SELECT caller_kind, sum(requests)::bigint FROM community_api_usage
         WHERE day >= $1 GROUP BY 1 ORDER BY 1",
    )
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// Distinct keyless callers since `since`, counted per day (the salt changes
/// every day, so one caller on two days counts twice).
pub async fn keyless_callers(pg: &PgPool, since: NaiveDate) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM (SELECT DISTINCT day, caller FROM community_api_usage
                               WHERE day >= $1 AND caller_kind = 'keyless') x",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}

/// Requests since `since` per (kind, caller, endpoint), keyless callers left
/// out: they are never listed one by one.
pub async fn by_caller_endpoint(
    pg: &PgPool,
    since: NaiveDate,
) -> anyhow::Result<Vec<(String, String, String, i64)>> {
    Ok(sqlx::query_as(
        "SELECT caller_kind, caller, endpoint, sum(requests)::bigint FROM community_api_usage
         WHERE day >= $1 AND caller_kind <> 'keyless' GROUP BY 1, 2, 3 ORDER BY 4 DESC, 1, 2, 3",
    )
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// Requests since `since` per endpoint, everyone together, busiest first.
pub async fn by_endpoint(
    pg: &PgPool,
    since: NaiveDate,
    limit: i64,
) -> anyhow::Result<Vec<(String, i64)>> {
    Ok(sqlx::query_as(
        "SELECT endpoint, sum(requests)::bigint FROM community_api_usage
         WHERE day >= $1 GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT $2",
    )
    .bind(since)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Requests per day since `since` for some callers of a kind:
/// (caller, day, requests).
pub async fn daily(
    pg: &PgPool,
    kind: &str,
    callers: &[String],
    since: NaiveDate,
) -> anyhow::Result<Vec<(String, NaiveDate, i64)>> {
    Ok(sqlx::query_as(
        "SELECT caller, day, sum(requests)::bigint FROM community_api_usage
         WHERE caller_kind = $1 AND caller = ANY($2) AND day >= $3 GROUP BY 1, 2 ORDER BY 1, 2",
    )
    .bind(kind)
    .bind(callers)
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// A graduate as the API lists it.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct GraduateRow {
    pub pool: String,
    pub mint: String,
    pub symbol: Option<String>,
    pub name: Option<String>,
    pub signature: String,
    pub slot: i64,
    pub graduated_at: DateTime<Utc>,
    pub decimals: Option<i16>,
    pub base_raw: f64,
    pub quote_raw: f64,
    pub lp_mint: String,
    pub passed: Option<bool>,
    pub looks: Vec<String>,
}

/// Coins that graduated since `since`, newest first, those whose mint is in
/// `exclude` left out. `passed` is the first check after graduating.
pub async fn graduates(
    pg: &PgPool,
    since: DateTime<Utc>,
    exclude_mints: &[String],
    limit: i64,
) -> anyhow::Result<Vec<GraduateRow>> {
    Ok(sqlx::query_as(
        "SELECT g.pool, g.mint, g.symbol, g.name, g.signature, g.slot, g.graduated_at, g.decimals,
                g.base_raw::float8 AS base_raw, g.quote_raw::float8 AS quote_raw, g.lp_mint,
                (SELECT s.pass FROM screens s WHERE s.pool = g.pool AND s.at >= g.graduated_at
                 ORDER BY s.at, s.id LIMIT 1) AS passed,
                coalesce((SELECT array_agg(k.stage ORDER BY k.at) FROM community_looks k WHERE k.pool = g.pool),
                         '{}'::text[]) AS looks
         FROM community_graduations g
         WHERE g.graduated_at >= $1 AND g.mint <> ALL($2)
         ORDER BY g.graduated_at DESC, g.pool LIMIT $3",
    )
    .bind(since)
    .bind(exclude_mints)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// One graduate by its pool.
pub async fn graduate(pg: &PgPool, pool: &str) -> anyhow::Result<Option<GraduateRow>> {
    Ok(sqlx::query_as(
        "SELECT g.pool, g.mint, g.symbol, g.name, g.signature, g.slot, g.graduated_at, g.decimals,
                g.base_raw::float8 AS base_raw, g.quote_raw::float8 AS quote_raw, g.lp_mint,
                (SELECT s.pass FROM screens s WHERE s.pool = g.pool AND s.at >= g.graduated_at
                 ORDER BY s.at, s.id LIMIT 1) AS passed,
                coalesce((SELECT array_agg(k.stage ORDER BY k.at) FROM community_looks k WHERE k.pool = g.pool),
                         '{}'::text[]) AS looks
         FROM community_graduations g WHERE g.pool = $1",
    )
    .bind(pool)
    .fetch_optional(pg)
    .await?)
}

/// A look at a graduate: its stage, when, the facts read and the stored
/// responses they came from.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct LookRow {
    pub stage: String,
    pub at: DateTime<Utc>,
    pub facts: serde_json::Value,
    pub evidence: serde_json::Value,
}

/// A graduate's looks, earliest first.
pub async fn looks(pg: &PgPool, pool: &str) -> anyhow::Result<Vec<LookRow>> {
    Ok(sqlx::query_as(
        "SELECT stage, at, facts, evidence FROM community_looks WHERE pool = $1 ORDER BY at, stage",
    )
    .bind(pool)
    .fetch_all(pg)
    .await?)
}

/// The first check after graduating: (when, passed, the rules' verdicts).
pub async fn first_check(
    pg: &PgPool,
    pool: &str,
    graduated_at: DateTime<Utc>,
) -> anyhow::Result<Option<(DateTime<Utc>, bool, serde_json::Value)>> {
    Ok(sqlx::query_as(
        "SELECT at, pass, rules FROM screens WHERE pool = $1 AND at >= $2 ORDER BY at, id LIMIT 1",
    )
    .bind(pool)
    .bind(graduated_at)
    .fetch_optional(pg)
    .await?)
}

/// A graduate's price path (`ask_price_paths`, migration 9007).
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct PricePathRow {
    pub pool: String,
    pub mint: String,
    pub symbol: Option<String>,
    pub graduated_at: DateTime<Utc>,
    pub passed: Option<bool>,
    pub sol_start: Option<f64>,
    pub sol_15m: Option<f64>,
    pub sol_1h: Option<f64>,
    pub sol_6h: Option<f64>,
    pub price_change_15m_pct: Option<f64>,
    pub price_change_1h_pct: Option<f64>,
    pub price_change_6h_pct: Option<f64>,
    pub peak_change_pct: Option<f64>,
    pub market_value_15m_usd: Option<f64>,
    pub market_value_1h_usd: Option<f64>,
    pub market_value_6h_usd: Option<f64>,
    pub top1_pct_15m: Option<f64>,
}

/// Price paths of coins that graduated since `since`, newest first.
pub async fn price_paths(
    pg: &PgPool,
    since: DateTime<Utc>,
    exclude_mints: &[String],
    limit: i64,
) -> anyhow::Result<Vec<PricePathRow>> {
    Ok(sqlx::query_as(
        "SELECT pool, mint, symbol, graduated_at, passed, sol_start, sol_15m, sol_1h, sol_6h,
                price_change_15m_pct, price_change_1h_pct, price_change_6h_pct, peak_change_pct,
                market_value_15m_usd, market_value_1h_usd, market_value_6h_usd, top1_pct_15m
         FROM ask_price_paths WHERE graduated_at >= $1 AND mint <> ALL($2)
         ORDER BY graduated_at DESC, pool LIMIT $3",
    )
    .bind(since)
    .bind(exclude_mints)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}
