//! Community edition: the substance check (migration 9020): whether there is
//! code behind each coin with real
//! trading, in four classes with their evidence.
//!
//! - Coins: [`Substance`] rows ([`put`], [`get`], [`recent`]) and the coins
//!   due a check ([`to_check`]).
//! - Fee sharing: the GitHub accounts coins send creator fees to on
//!   pump.fun ([`put_fee_account`], [`link_fee`], [`coins_paying`]).
//! - The model's spend ([`add_call`], [`set_call_cost`], [`spent_since`]).
//! - Per-class numbers over a window, for Pump overall or one tag
//!   ([`class_stats`]), and per big narrative ([`class_stats_by_big`]).
//! - For the narratives' pages: coins per tag and class in one
//!   read ([`tag_class_counts`]) and checked coins' classes ([`classes_of`]).

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

/// A coin due a check: its narrative reading (what it claims, where its
/// metadata is kept), its names (a stored graduation's, else the
/// narratives' look-back's for a coin it found on chain, else the token
/// list's), and the last check when there was one.
#[derive(Clone, Debug, Default, PartialEq, sqlx::FromRow)]
pub struct ToCheck {
    pub mint: String,
    pub pool: Option<String>,
    pub started_at: DateTime<Utc>,
    pub claims_software: Option<bool>,
    pub about: Option<String>,
    pub shown: bool,
    pub metadata_hash: Option<Vec<u8>>,
    pub image_note: Option<String>,
    pub symbol: Option<String>,
    pub name: Option<String>,
    pub graduated: bool,
    /// The last check's state (`done`, `failed`), if any.
    pub prev_state: Option<String>,
    pub checks: i32,
}

const TO_CHECK: &str =
    "SELECT n.mint, coalesce(n.pool, g.pool, b.pool) AS pool, n.started_at, n.claims_software,
            n.about, n.shown, n.metadata_hash, n.image_note,
            coalesce(g.symbol, b.symbol, t.symbol) AS symbol,
            coalesce(g.name, b.name, t.name) AS name,
            (g.pool IS NOT NULL OR b.pool IS NOT NULL) AS graduated,
            s.state AS prev_state, coalesce(s.checks, 0) AS checks
     FROM community_coin_narratives n
     LEFT JOIN LATERAL (SELECT pool, symbol, name FROM community_graduations
                        WHERE mint = n.mint ORDER BY graduated_at LIMIT 1) g ON true
     LEFT JOIN community_backfill_graduates b ON b.mint = n.mint
     LEFT JOIN tokens t ON t.mint = n.mint
     LEFT JOIN community_coin_substance s ON s.mint = n.mint";

/// Coins whose narrative was read, that started since `since`, with no
/// check yet, a failed one tried fewer than `max_checks` times (the last
/// more than an hour before `now`), or a done one due again; new ones
/// first, then newest. Mints in `exclude` left out.
pub async fn to_check(
    pg: &PgPool,
    since: DateTime<Utc>,
    now: DateTime<Utc>,
    exclude: &[String],
    max_checks: i32,
    limit: i64,
) -> anyhow::Result<Vec<ToCheck>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{TO_CHECK}
         WHERE n.state = 'done' AND n.started_at >= $1 AND NOT (n.mint = ANY($3))
           AND (s.mint IS NULL
                OR (s.state = 'failed' AND s.checks < $4 AND s.checked_at < $2 - interval '1 hour')
                OR (s.state = 'done' AND s.next_at IS NOT NULL AND s.next_at <= $2))
         ORDER BY (s.mint IS NULL) DESC, n.started_at DESC
         LIMIT $5"
    )))
    .bind(since)
    .bind(now)
    .bind(exclude)
    .bind(max_checks)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// One coin as [`to_check`] reads it (the owner's check now), whatever its
/// state; `None` until its narrative has been read.
pub async fn to_check_one(pg: &PgPool, mint: &str) -> anyhow::Result<Option<ToCheck>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{TO_CHECK} WHERE n.state = 'done' AND n.mint = $1"
    )))
    .bind(mint)
    .fetch_optional(pg)
    .await?)
}

/// A coin's check as stored.
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct Substance {
    pub mint: String,
    pub pool: Option<String>,
    pub started_at: DateTime<Utc>,
    pub state: String,
    pub class: Option<String>,
    pub claims: Option<bool>,
    pub repo_url: Option<String>,
    pub repo_created: Option<DateTime<Utc>>,
    pub facts: Value,
    pub verdict: Option<Value>,
    pub words: String,
    pub evidence: Value,
    pub github_calls: i32,
    pub chain_reads: i32,
    pub fetches: i32,
    pub checks: i32,
    pub error: Option<String>,
    pub checked_at: DateTime<Utc>,
    pub next_at: Option<DateTime<Utc>>,
}

const COLS: &str =
    "mint, pool, started_at, state, class, claims, repo_url, repo_created, facts, verdict,
    words, evidence, github_calls, chain_reads, fetches, checks, error, checked_at, next_at";

/// Stores a check (a later one replaces the last; `checks` counts them).
pub async fn put(pg: &PgPool, s: &Substance) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_coin_substance
             (mint, pool, started_at, state, class, claims, repo_url, repo_created, facts, verdict, words,
              evidence, github_calls, chain_reads, fetches, checks, error, checked_at, next_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, 1, $16, $17, $18)
         ON CONFLICT (mint) DO UPDATE SET
             pool = excluded.pool, started_at = excluded.started_at, state = excluded.state,
             class = excluded.class, claims = excluded.claims, repo_url = excluded.repo_url,
             repo_created = excluded.repo_created, facts = excluded.facts, verdict = excluded.verdict,
             words = excluded.words, evidence = excluded.evidence, github_calls = excluded.github_calls,
             chain_reads = excluded.chain_reads, fetches = excluded.fetches,
             checks = community_coin_substance.checks + 1, error = excluded.error,
             checked_at = excluded.checked_at, next_at = excluded.next_at",
    )
    .bind(&s.mint)
    .bind(&s.pool)
    .bind(s.started_at)
    .bind(&s.state)
    .bind(&s.class)
    .bind(s.claims)
    .bind(&s.repo_url)
    .bind(s.repo_created)
    .bind(&s.facts)
    .bind(&s.verdict)
    .bind(&s.words)
    .bind(&s.evidence)
    .bind(s.github_calls)
    .bind(s.chain_reads)
    .bind(s.fetches)
    .bind(&s.error)
    .bind(s.checked_at)
    .bind(s.next_at)
    .execute(pg)
    .await?;
    Ok(())
}

/// A done coin whose check again failed: kept as it was, with no further
/// check due (the error noted).
pub async fn end_recheck(pg: &PgPool, mint: &str, error: &str) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_coin_substance SET next_at = NULL, error = $2
         WHERE mint = $1 AND state = 'done'",
    )
    .bind(mint)
    .bind(error)
    .execute(pg)
    .await?;
    Ok(())
}

pub async fn get(pg: &PgPool, mint: &str) -> anyhow::Result<Option<Substance>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM community_coin_substance WHERE mint = $1"
    )))
    .bind(mint)
    .fetch_optional(pg)
    .await?)
}

/// The latest checks, newest first (`class`: only that class).
pub async fn recent(
    pg: &PgPool,
    class: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<Substance>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM community_coin_substance
         WHERE $1::text IS NULL OR class = $1
         ORDER BY checked_at DESC, mint LIMIT $2"
    )))
    .bind(class)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Whether the brain read what the coin is about (so a check can follow).
pub async fn narrative_read(pg: &PgPool, mint: &str) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM community_coin_narratives WHERE mint = $1 AND state = 'done')",
    )
    .bind(mint)
    .fetch_one(pg)
    .await?)
}

/// The mint of a coin by its pool or mint, when the brain read its
/// narrative.
pub async fn mint_of(pg: &PgPool, coin: &str) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT mint FROM community_coin_narratives WHERE mint = $1 OR pool = $1
         UNION SELECT mint FROM community_graduations WHERE pool = $1
         LIMIT 1",
    )
    .bind(coin)
    .fetch_optional(pg)
    .await?)
}

/// Today's checks by state and class (the owner's view).
pub async fn counts_since(
    pg: &PgPool,
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<(String, Option<String>, i64)>> {
    Ok(sqlx::query_as(
        "SELECT state, class, count(*) FROM community_coin_substance WHERE checked_at >= $1
         GROUP BY state, class ORDER BY state, class",
    )
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// The symbol of the latest coin checked with code behind it (code or
/// developer), for Ask's suggested question.
pub async fn latest_with_code(pg: &PgPool) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce(g.symbol, t.symbol) FROM community_coin_substance s
         LEFT JOIN community_graduations g ON g.mint = s.mint
         LEFT JOIN tokens t ON t.mint = s.mint
         WHERE s.state = 'done' AND s.class IN ('code', 'developer')
           AND coalesce(g.symbol, t.symbol) IS NOT NULL
         ORDER BY s.checked_at DESC LIMIT 1",
    )
    .fetch_optional(pg)
    .await?
    .flatten())
}

// ---- fee sharing ----

/// A GitHub account's pump.fun fee account as read from Solana.
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct FeeAccount {
    pub account: String,
    pub user_id: String,
    pub platform: i16,
    pub login: Option<String>,
    pub total_claimed: i64,
    pub last_claimed: Option<DateTime<Utc>>,
    pub read_at: DateTime<Utc>,
}

/// Stores the latest read of a fee account (the login is kept once known).
pub async fn put_fee_account(pg: &PgPool, a: &FeeAccount) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_substance_fee_accounts
             (account, user_id, platform, login, total_claimed, last_claimed, read_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (account) DO UPDATE SET
             user_id = excluded.user_id, platform = excluded.platform,
             login = coalesce(excluded.login, community_substance_fee_accounts.login),
             total_claimed = excluded.total_claimed, last_claimed = excluded.last_claimed,
             read_at = excluded.read_at",
    )
    .bind(&a.account)
    .bind(&a.user_id)
    .bind(a.platform)
    .bind(&a.login)
    .bind(a.total_claimed)
    .bind(a.last_claimed)
    .bind(a.read_at)
    .execute(pg)
    .await?;
    Ok(())
}

pub async fn fee_account(pg: &PgPool, account: &str) -> anyhow::Result<Option<FeeAccount>> {
    Ok(sqlx::query_as(
        "SELECT account, user_id, platform, login, total_claimed, last_claimed, read_at
         FROM community_substance_fee_accounts WHERE account = $1",
    )
    .bind(account)
    .fetch_optional(pg)
    .await?)
}

/// Records that `mint` sends `share_bps` of its creator fees to `account`.
pub async fn link_fee(
    pg: &PgPool,
    mint: &str,
    account: &str,
    share_bps: i32,
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_substance_fee_links (mint, account, share_bps, at) VALUES ($1, $2, $3, $4)
         ON CONFLICT (mint, account) DO UPDATE SET share_bps = excluded.share_bps, at = excluded.at",
    )
    .bind(mint)
    .bind(account)
    .bind(share_bps)
    .bind(at)
    .execute(pg)
    .await?;
    Ok(())
}

/// How many coins the brain has seen paying `account`.
pub async fn coins_paying(pg: &PgPool, account: &str) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(DISTINCT mint) FROM community_substance_fee_links WHERE account = $1",
    )
    .bind(account)
    .fetch_one(pg)
    .await?)
}

// ---- the model's spend ----

pub async fn add_call(
    pg: &PgPool,
    mint: Option<&str>,
    call_id: Option<i64>,
    at: DateTime<Utc>,
) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO community_substance_calls (at, mint, call_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(at)
    .bind(mint)
    .bind(call_id)
    .fetch_one(pg)
    .await?)
}

pub async fn set_call_cost(pg: &PgPool, id: i64, cost_usd: f64) -> anyhow::Result<()> {
    sqlx::query("UPDATE community_substance_calls SET cost_usd = $2 WHERE id = $1")
        .bind(id)
        .bind(cost_usd)
        .execute(pg)
        .await?;
    Ok(())
}

/// The substance check's model spend since `since` (USD).
pub async fn spent_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<f64> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce(sum(cost_usd), 0)::float8 FROM community_substance_calls WHERE at >= $1",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}

/// Model calls since `since`.
pub async fn calls_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM community_substance_calls WHERE at >= $1")
            .bind(since)
            .fetch_one(pg)
            .await?,
    )
}

// ---- per-class numbers ----

/// One class's numbers over a window (`class` "unchecked" for coins not
/// checked yet).
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct ClassStats {
    pub class: String,
    pub coins: i32,
    pub graduated: i32,
    pub creators: i32,
    pub buyers: i32,
    pub coins_read: i32,
    /// Distinct creators plus organic buyers (the narratives' definition).
    pub participation: i32,
    pub alive_1h: i32,
    pub dying_1h: i32,
    pub dead_1h: i32,
    pub alive_24h: i32,
    pub dying_24h: i32,
    pub dead_24h: i32,
    pub alive_7d: i32,
    pub dying_7d: i32,
    pub dead_7d: i32,
}

const CLASS_COLS: &str = "count(*)::int AS coins,
    count(*) FILTER (WHERE c.graduated)::int AS graduated,
    count(DISTINCT c.creator_key)::int AS creators,
    coalesce(sum(c.organic_est) FILTER (WHERE c.buyers_state IN ('done', 'partial')), 0)::int AS buyers,
    count(*) FILTER (WHERE c.buyers_state IN ('done', 'partial'))::int AS coins_read,
    (count(DISTINCT c.creator_key)
     + coalesce(sum(c.organic_est) FILTER (WHERE c.buyers_state IN ('done', 'partial')), 0))::int AS participation,
    count(*) FILTER (WHERE c.at_1h = 'alive')::int AS alive_1h,
    count(*) FILTER (WHERE c.at_1h = 'dying')::int AS dying_1h,
    count(*) FILTER (WHERE c.at_1h = 'dead')::int AS dead_1h,
    count(*) FILTER (WHERE c.at_24h = 'alive')::int AS alive_24h,
    count(*) FILTER (WHERE c.at_24h = 'dying')::int AS dying_24h,
    count(*) FILTER (WHERE c.at_24h = 'dead')::int AS dead_24h,
    count(*) FILTER (WHERE c.at_7d = 'alive')::int AS alive_7d,
    count(*) FILTER (WHERE c.at_7d = 'dying')::int AS dying_7d,
    count(*) FILTER (WHERE c.at_7d = 'dead')::int AS dead_7d";

/// Per class, the coins that started from `from` (inclusive) to `to`
/// (exclusive): Pump overall (`slug` None, each coin once) or the coins
/// linked to one tag.
pub async fn class_stats(
    pg: &PgPool,
    slug: Option<&str>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Vec<ClassStats>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT coalesce(c.class, 'unchecked') AS class, {CLASS_COLS}
         FROM substance_coins c
         WHERE c.started_at >= $1 AND c.started_at < $2
           AND ($3::text IS NULL OR EXISTS (
                SELECT 1 FROM community_tag_links l
                WHERE l.kind = 'coin' AND l.ref = c.mint AND l.slug = $3))
         GROUP BY 1 ORDER BY 1"
    )))
    .bind(from)
    .bind(to)
    .bind(slug)
    .fetch_all(pg)
    .await?)
}

/// Per big narrative and class, the same window (each coin under its one
/// big narrative).
pub async fn class_stats_by_big(
    pg: &PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Vec<(String, ClassStats)>> {
    #[derive(sqlx::FromRow)]
    struct Row {
        slug: String,
        #[sqlx(flatten)]
        s: ClassStats,
    }
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT l.slug, coalesce(c.class, 'unchecked') AS class, {CLASS_COLS}
         FROM substance_coins c
         JOIN community_tag_links l ON l.kind = 'coin' AND l.ref = c.mint AND l.layer = 'big'
         WHERE c.started_at >= $1 AND c.started_at < $2
         GROUP BY 1, 2 ORDER BY 1, 2"
    )))
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(|r| (r.slug, r.s)).collect())
}

/// Coins per tag (either layer) and class that started from `from`
/// (inclusive) to `to` (exclusive), the window the narratives' ranking
/// counts (`class` "unchecked" for coins not checked yet): `(slug, class,
/// coins)`, one read for every tag.
pub async fn tag_class_counts(
    pg: &PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Vec<(String, String, i32)>> {
    Ok(sqlx::query_as(
        "SELECT l.slug, coalesce(c.class, 'unchecked') AS class, count(*)::int AS coins
         FROM substance_coins c
         JOIN community_tag_links l ON l.kind = 'coin' AND l.ref = c.mint
         WHERE c.started_at >= $1 AND c.started_at < $2
         GROUP BY 1, 2 ORDER BY 1, 2",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?)
}

/// The class of each of `mints` whose check is done (coins not checked, or
/// whose check didn't finish, are left out).
pub async fn classes_of(pg: &PgPool, mints: &[String]) -> anyhow::Result<HashMap<String, String>> {
    if mints.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT mint, class FROM community_coin_substance
         WHERE mint = ANY($1) AND state = 'done' AND class IS NOT NULL",
    )
    .bind(mints)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().collect())
}
