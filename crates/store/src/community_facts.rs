//! Community edition: what the trader facts read and keep (migration 9015):
//! the past graduates' features and
//! outcomes for base rates (read only, narrow columns), who created each coin
//! the brain saw, the coins whose first buyers Ask traced, the day's reads
//! under the facts' own caps, and the signed-in wallet's own trades.

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use sqlx::PgPool;

// ---- base rates: past graduates ----

/// A past graduate as base rates read it: when, what its pool started
/// with, and its first check after graduating (if any) with when.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct SampleGrad {
    pub pool: String,
    pub mint: String,
    pub symbol: Option<String>,
    pub graduated_at: DateTime<Utc>,
    pub sol_start: f64,
    pub passed: Option<bool>,
    pub checked_at: Option<DateTime<Utc>>,
}

/// One look at a graduate, only the figures base rates use. The longer
/// looks (24h, 3d, 7d) carry the SOL alone.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct SampleLook {
    pub pool: String,
    pub stage: String,
    pub at: DateTime<Utc>,
    pub sol: Option<f64>,
    pub top1_pct: Option<f64>,
    pub trades: Option<i64>,
    pub trades_more: Option<bool>,
    pub split_pct: Option<f64>,
    /// Whether the look read the holders for a split supply (older looks
    /// may not say).
    pub split_checked: Option<bool>,
    /// The largest entity's share (percent of the supply, likely view) in
    /// the coin's ownership map at the same stage (migration 9033), when
    /// one was built.
    pub entity_top1_pct: Option<f64>,
}

/// Graduates since `since` whose pool started with SOL, pools in `exclude`
/// left out, oldest first, with their first check.
pub async fn sample_grads(
    pg: &PgPool,
    since: DateTime<Utc>,
    exclude: &[String],
) -> anyhow::Result<Vec<SampleGrad>> {
    Ok(sqlx::query_as(
        "SELECT g.pool, g.mint, g.symbol, g.graduated_at, g.quote_raw::float8 / 1e9 AS sol_start,
                s.pass AS passed, s.at AS checked_at
         FROM community_graduations g
         LEFT JOIN LATERAL (SELECT pass, at FROM screens s WHERE s.pool = g.pool AND s.at >= g.graduated_at
                            ORDER BY s.at, s.id LIMIT 1) s ON true
         WHERE g.graduated_at >= $1 AND g.quote_raw > 0 AND NOT (g.pool = ANY($2))
         ORDER BY g.graduated_at",
    )
    .bind(since)
    .bind(exclude)
    .fetch_all(pg)
    .await?)
}

const LOOK_COLS: &str = "l.pool, l.stage, l.at,
    CASE WHEN jsonb_typeof(l.facts->'sol') = 'number' THEN (l.facts->>'sol')::float8 END AS sol,
    CASE WHEN jsonb_typeof(l.facts->'top1_pct') = 'number' THEN (l.facts->>'top1_pct')::float8 END AS top1_pct,
    CASE WHEN jsonb_typeof(l.facts->'trades') = 'number' THEN (l.facts->>'trades')::float8::int8 END AS trades,
    CASE WHEN jsonb_typeof(l.facts->'trades_more') = 'boolean' THEN (l.facts->>'trades_more')::bool END AS trades_more,
    CASE WHEN jsonb_typeof(l.facts->'split_pct') = 'number' THEN (l.facts->>'split_pct')::float8 END AS split_pct,
    CASE WHEN jsonb_typeof(l.facts->'split_checked') = 'boolean' THEN (l.facts->>'split_checked')::bool END AS split_checked,
    (SELECT d.top_entity_pct FROM community_ownership_docs d WHERE d.pool = l.pool AND d.stage = l.stage
     ORDER BY d.id LIMIT 1) AS entity_top1_pct";
const LONG_COLS: &str = "l.pool, l.stage, l.at,
    CASE WHEN jsonb_typeof(l.facts->'sol') = 'number' THEN (l.facts->>'sol')::float8 END,
    NULL::float8, NULL::int8, NULL::bool, NULL::float8, NULL::bool, NULL::float8";

/// Every look at the graduates since `since` (`exclude` left out).
pub async fn sample_looks(
    pg: &PgPool,
    since: DateTime<Utc>,
    exclude: &[String],
) -> anyhow::Result<Vec<SampleLook>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LOOK_COLS}
         FROM community_looks l JOIN community_graduations g ON g.pool = l.pool
         WHERE g.graduated_at >= $1 AND NOT (g.pool = ANY($2))
         UNION ALL
         SELECT {LONG_COLS}
         FROM community_long_looks l JOIN community_graduations g ON g.pool = l.pool
         WHERE g.graduated_at >= $1 AND NOT (g.pool = ANY($2))"
    )))
    .bind(since)
    .bind(exclude)
    .fetch_all(pg)
    .await?)
}

/// Every look at one graduate.
pub async fn looks_of_pool(pg: &PgPool, pool: &str) -> anyhow::Result<Vec<SampleLook>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LOOK_COLS} FROM community_looks l WHERE l.pool = $1
         UNION ALL
         SELECT {LONG_COLS} FROM community_long_looks l WHERE l.pool = $1"
    )))
    .bind(pool)
    .fetch_all(pg)
    .await?)
}

/// One graduate with everything base rates use (for a coin older than the
/// lookback window): its row and its looks.
pub async fn sample_of(
    pg: &PgPool,
    pool: &str,
) -> anyhow::Result<Option<(SampleGrad, Vec<SampleLook>)>> {
    let g: Option<SampleGrad> = sqlx::query_as(
        "SELECT g.pool, g.mint, g.symbol, g.graduated_at, g.quote_raw::float8 / 1e9 AS sol_start,
                s.pass AS passed, s.at AS checked_at
         FROM community_graduations g
         LEFT JOIN LATERAL (SELECT pass, at FROM screens s WHERE s.pool = g.pool AND s.at >= g.graduated_at
                            ORDER BY s.at, s.id LIMIT 1) s ON true
         WHERE g.pool = $1 AND g.quote_raw > 0",
    )
    .bind(pool)
    .fetch_optional(pg)
    .await?;
    let Some(g) = g else { return Ok(None) };
    let looks = looks_of_pool(pg, pool).await?;
    Ok(Some((g, looks)))
}

/// A graduate's pool and mint by either address.
pub async fn graduate_by(pg: &PgPool, address: &str) -> anyhow::Result<Option<(String, String)>> {
    Ok(sqlx::query_as(
        "SELECT pool, mint FROM community_graduations WHERE pool = $1 OR mint = $1
         ORDER BY graduated_at LIMIT 1",
    )
    .bind(address)
    .fetch_optional(pg)
    .await?)
}

// ---- creators ----

/// Who created a coin, from where, and when it was recorded.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct CreatorRow {
    pub mint: String,
    pub creator: String,
    pub pool: Option<String>,
    pub source: String,
    pub at: DateTime<Utc>,
}

/// Records a coin's creator. A coin's row is replaced only by a better
/// source (graduation > curve > origins) or the same one (a pool filled
/// in); true when something changed.
#[allow(clippy::too_many_arguments)]
pub async fn put_creator(
    pg: &PgPool,
    mint: &str,
    creator: &str,
    pool: Option<&str>,
    source: &str,
    at: DateTime<Utc>,
    evidence: Option<&[u8]>,
    recorded_at: DateTime<Utc>,
) -> anyhow::Result<bool> {
    // `recorded_at`: when the brain learned it (a changed creator or source
    // is learned anew; filling in the pool changes nothing it knew).
    let r = sqlx::query(
        "INSERT INTO community_coin_creators (mint, creator, pool, source, at, evidence, recorded_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (mint) DO UPDATE SET creator = EXCLUDED.creator,
             pool = coalesce(EXCLUDED.pool, community_coin_creators.pool),
             source = EXCLUDED.source, evidence = coalesce(EXCLUDED.evidence, community_coin_creators.evidence),
             recorded_at = CASE WHEN community_coin_creators.creator IS DISTINCT FROM EXCLUDED.creator
                                  OR community_coin_creators.source IS DISTINCT FROM EXCLUDED.source
                                THEN EXCLUDED.recorded_at ELSE community_coin_creators.recorded_at END
         WHERE (CASE EXCLUDED.source WHEN 'graduation' THEN 3 WHEN 'curve' THEN 2 ELSE 1 END)
               >= (CASE community_coin_creators.source WHEN 'graduation' THEN 3 WHEN 'curve' THEN 2 ELSE 1 END)
           AND (community_coin_creators.creator IS DISTINCT FROM EXCLUDED.creator
                OR community_coin_creators.source IS DISTINCT FROM EXCLUDED.source
                OR (community_coin_creators.pool IS NULL AND EXCLUDED.pool IS NOT NULL))",
    )
    .bind(mint)
    .bind(creator)
    .bind(pool)
    .bind(source)
    .bind(at)
    .bind(evidence)
    .bind(recorded_at)
    .execute(pg)
    .await?;
    Ok(r.rows_affected() == 1)
}

pub async fn creator_of(pg: &PgPool, mint: &str) -> anyhow::Result<Option<CreatorRow>> {
    Ok(sqlx::query_as(
        "SELECT mint, creator, pool, source, at FROM community_coin_creators WHERE mint = $1",
    )
    .bind(mint)
    .fetch_optional(pg)
    .await?)
}

/// The coins the brain saw `creator` create, newest first (the pool of a
/// graduate filled in from its graduation).
pub async fn coins_by_creator(
    pg: &PgPool,
    creator: &str,
    limit: i64,
) -> anyhow::Result<Vec<CreatorRow>> {
    Ok(sqlx::query_as(
        "SELECT c.mint, c.creator, coalesce(c.pool, g.pool) AS pool, c.source,
                coalesce(g.graduated_at, c.at) AS at
         FROM community_coin_creators c
         LEFT JOIN community_graduations g ON g.mint = c.mint
         WHERE c.creator = $1
         ORDER BY coalesce(g.graduated_at, c.at) DESC LIMIT $2",
    )
    .bind(creator)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// How many coins the brain saw `creator` create, in all.
pub async fn creator_count(pg: &PgPool, creator: &str) -> anyhow::Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM community_coin_creators WHERE creator = $1")
            .bind(creator)
            .fetch_one(pg)
            .await?,
    )
}

/// A graduation whose creator isn't recorded yet: its pool, mint, when, and
/// the stored graduation transaction's hash.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Uncreated {
    pub pool: String,
    pub mint: String,
    pub graduated_at: DateTime<Utc>,
    pub evidence: Option<Vec<u8>>,
}

/// Graduations since `since` without a creator from their graduation yet,
/// newest first, at most `limit`.
pub async fn graduations_without_creator(
    pg: &PgPool,
    since: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<Uncreated>> {
    Ok(sqlx::query_as(
        "SELECT g.pool, g.mint, g.graduated_at, g.evidence
         FROM community_graduations g
         LEFT JOIN community_coin_creators c ON c.mint = g.mint
         WHERE g.graduated_at >= $1 AND (c.mint IS NULL OR c.source <> 'graduation')
         ORDER BY g.graduated_at DESC LIMIT $2",
    )
    .bind(since)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Coins whose origins were read (done) and have no creator recorded yet:
/// (mint, the creator the origins name, when read).
pub async fn origins_without_creator(
    pg: &PgPool,
    limit: i64,
) -> anyhow::Result<Vec<(String, String, DateTime<Utc>)>> {
    Ok(sqlx::query_as(
        "SELECT o.mint, o.result->>'creator', coalesce(o.done_at, o.requested_at)
         FROM community_origins o LEFT JOIN community_coin_creators c ON c.mint = o.mint
         WHERE o.state = 'done' AND c.mint IS NULL
           AND coalesce(o.result->>'creator', '') <> ''
         ORDER BY o.requested_at DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

// ---- coins whose first buyers were traced (coin_origins) ----

/// A coin's traced origins: its mint and what the read found.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Traced {
    pub mint: String,
    pub done_at: Option<DateTime<Utc>>,
    pub result: Value,
}

/// The coins whose first buyers were read in full, newest first.
pub async fn traced(pg: &PgPool, limit: i64) -> anyhow::Result<Vec<Traced>> {
    Ok(sqlx::query_as(
        "SELECT mint, done_at, result FROM community_origins
         WHERE state = 'done' AND result IS NOT NULL AND result->>'found' = 'true'
         ORDER BY requested_at DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

// ---- the day's reads ----

/// Counts one read of `kind` for `day` if fewer than `cap` were made (one
/// statement, so reads at the same time can't pass it). True when counted.
pub async fn take_read(pg: &PgPool, day: NaiveDate, kind: &str, cap: i64) -> anyhow::Result<bool> {
    if cap <= 0 {
        return Ok(false);
    }
    let n: Option<i32> = sqlx::query_scalar(
        "INSERT INTO community_facts_days AS d (day, kind, n) VALUES ($1, $2, 1)
         ON CONFLICT (day, kind) DO UPDATE SET n = d.n + 1 WHERE d.n < $3
         RETURNING n",
    )
    .bind(day)
    .bind(kind)
    .bind(cap.min(i32::MAX as i64) as i32)
    .fetch_optional(pg)
    .await?;
    Ok(n.is_some())
}

/// The reads of `kind` made on `day`.
pub async fn reads(pg: &PgPool, day: NaiveDate, kind: &str) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce(max(n), 0)::int8 FROM community_facts_days WHERE day = $1 AND kind = $2",
    )
    .bind(day)
    .bind(kind)
    .fetch_one(pg)
    .await?)
}

// ---- a pool's SOL in the past ----

/// The pool's SOL read nearest to `t` within `within` (its reserves the
/// brain recorded, else a look), and when.
pub async fn pool_sol_near(
    pg: &PgPool,
    pool: &str,
    t: DateTime<Utc>,
    within: chrono::Duration,
) -> anyhow::Result<Option<(DateTime<Utc>, f64, String)>> {
    let (from, to) = (t - within, t + within);
    let r: Option<(DateTime<Utc>, f64)> = sqlx::query_as(
        "SELECT event_time, quote_raw::float8 / 1e9 FROM pool_reserves
         WHERE pool = $1 AND event_time BETWEEN $2 AND $3 AND quote_raw > 0
         ORDER BY abs(extract(epoch FROM event_time - $4)) LIMIT 1",
    )
    .bind(pool)
    .bind(from)
    .bind(to)
    .bind(t)
    .fetch_optional(pg)
    .await?;
    if let Some((at, sol)) = r {
        return Ok(Some((at, sol, "reserves".into())));
    }
    let l: Option<(DateTime<Utc>, f64)> = sqlx::query_as(
        "SELECT at, (facts->>'sol')::float8 FROM (
            SELECT at, facts FROM community_looks WHERE pool = $1
            UNION ALL SELECT at, facts FROM community_long_looks WHERE pool = $1) x
         WHERE at BETWEEN $2 AND $3 AND jsonb_typeof(facts->'sol') = 'number'
         ORDER BY abs(extract(epoch FROM at - $4)) LIMIT 1",
    )
    .bind(pool)
    .bind(from)
    .bind(to)
    .bind(t)
    .fetch_optional(pg)
    .await?;
    Ok(l.map(|(at, sol)| (at, sol, "look".into())))
}

/// A pool's coin and vaults: (mint, base vault, quote vault, decimals,
/// token program).
pub type PoolAccounts = (String, String, String, Option<i16>, Option<String>);

/// A pool's vaults and its coin, as the brain recorded them, from its
/// graduation, else the pools table (token program unknown there).
pub async fn pool_accounts(pg: &PgPool, pool: &str) -> anyhow::Result<Option<PoolAccounts>> {
    let g: Option<PoolAccounts> = sqlx::query_as(
        "SELECT mint, base_vault, quote_vault, decimals, mint_facts->>'token_program'
         FROM community_graduations WHERE pool = $1",
    )
    .bind(pool)
    .fetch_optional(pg)
    .await?;
    if g.is_some() {
        return Ok(g);
    }
    Ok(sqlx::query_as(
        "SELECT p.base_mint, p.base_vault, p.quote_vault, t.decimals, NULL::text
         FROM pools p LEFT JOIN tokens t ON t.mint = p.base_mint
         WHERE p.address = $1 AND p.base_vault IS NOT NULL AND p.quote_vault IS NOT NULL",
    )
    .bind(pool)
    .fetch_optional(pg)
    .await?)
}

/// A coin's PumpSwap pools the brain knows (graduation first).
pub async fn pools_of(pg: &PgPool, mint: &str) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT pool FROM (
            SELECT pool, 0 AS o FROM community_graduations WHERE mint = $1
            UNION ALL SELECT address, 1 FROM pools WHERE base_mint = $1 AND dex = 'pumpswap') x
         GROUP BY pool ORDER BY min(o), pool",
    )
    .bind(mint)
    .fetch_all(pg)
    .await?)
}

// ---- the signed-in wallet's own trades ----

/// A wallet's trades as last read: when, what was found (`result`), the
/// answers' evidence, and today's reads.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Trades {
    pub wallet: String,
    pub day: NaiveDate,
    pub reads: i32,
    pub at: Option<DateTime<Utc>>,
    pub result: Value,
    pub evidence: Value,
}

pub async fn trades(pg: &PgPool, wallet: &str) -> anyhow::Result<Option<Trades>> {
    Ok(sqlx::query_as(
        "SELECT wallet, day, reads, at, result, evidence FROM community_wallet_trades WHERE wallet = $1",
    )
    .bind(wallet)
    .fetch_optional(pg)
    .await?)
}

/// What came of asking for a read of a wallet's trades.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TradesTake {
    /// Counted: the wallet's reads today so far.
    Taken(i32),
    WalletFull,
    SiteFull,
}

/// Takes one of the wallet's reads for `day` (at most `per_wallet`, and
/// `per_day` for the whole site), in one transaction under a lock.
pub async fn take_trades_read(
    pg: &PgPool,
    wallet: &str,
    day: NaiveDate,
    per_wallet: i32,
    per_day: i64,
) -> anyhow::Result<TradesTake> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_wallet_trades'))")
        .execute(&mut *tx)
        .await?;
    let (site,): (i64,) = sqlx::query_as(
        "SELECT coalesce(sum(reads), 0)::int8 FROM community_wallet_trades WHERE day = $1",
    )
    .bind(day)
    .fetch_one(&mut *tx)
    .await?;
    let mine: Option<i32> = sqlx::query_scalar(
        "SELECT reads FROM community_wallet_trades WHERE wallet = $1 AND day = $2",
    )
    .bind(wallet)
    .bind(day)
    .fetch_optional(&mut *tx)
    .await?;
    let out = if mine.unwrap_or(0) >= per_wallet {
        TradesTake::WalletFull
    } else if site >= per_day {
        TradesTake::SiteFull
    } else {
        let n: i32 = sqlx::query_scalar(
            "INSERT INTO community_wallet_trades (wallet, day, reads) VALUES ($1, $2, 1)
             ON CONFLICT (wallet) DO UPDATE
                SET reads = CASE WHEN community_wallet_trades.day = $2 THEN community_wallet_trades.reads + 1 ELSE 1 END,
                    day = $2
             RETURNING reads",
        )
        .bind(wallet)
        .bind(day)
        .fetch_one(&mut *tx)
        .await?;
        TradesTake::Taken(n)
    };
    tx.commit().await?;
    Ok(out)
}

/// Keeps what a read found.
pub async fn put_trades(
    pg: &PgPool,
    wallet: &str,
    at: DateTime<Utc>,
    result: &Value,
    evidence: &Value,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_wallet_trades SET at = $2, result = $3, evidence = $4 WHERE wallet = $1",
    )
    .bind(wallet)
    .bind(at)
    .bind(result)
    .bind(evidence)
    .execute(pg)
    .await?;
    Ok(())
}

/// Forgets wallets' trades read before `before`.
pub async fn prune_trades(pg: &PgPool, before: DateTime<Utc>) -> anyhow::Result<u64> {
    Ok(sqlx::query(
        "DELETE FROM community_wallet_trades WHERE coalesce(at, '-infinity') < $1 AND day < $2",
    )
    .bind(before)
    .bind(before.date_naive())
    .execute(pg)
    .await?
    .rows_affected())
}

/// The mints of `mints` that graduated while the brain watched, with their
/// pool and symbol.
pub async fn graduates_among(
    pg: &PgPool,
    mints: &[String],
) -> anyhow::Result<Vec<(String, String, Option<String>, DateTime<Utc>)>> {
    Ok(sqlx::query_as(
        "SELECT mint, pool, symbol, graduated_at FROM community_graduations WHERE mint = ANY($1)",
    )
    .bind(mints)
    .fetch_all(pg)
    .await?)
}

/// When the oldest graduation the brain recorded since `since` happened.
pub async fn oldest_graduation(
    pg: &PgPool,
    since: DateTime<Utc>,
) -> anyhow::Result<Option<DateTime<Utc>>> {
    Ok(sqlx::query_scalar(
        "SELECT min(graduated_at) FROM community_graduations WHERE graduated_at >= $1",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}
