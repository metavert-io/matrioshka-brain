//! Sharing (migration 9011): share cards (a frozen copy of a holder's answer
//! under an unguessable id) and the shares each wallet made a day, live
//! alerts from the moves watch, every post to Telegram or X, and the facts of
//! each day's Brain Brief. The rules live in `mb_service::community::social`;
//! this module only reads and writes. Times and days are passed in (the
//! service's clock).

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

// ---- shares ----

/// A stored share.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct ShareRow {
    pub id: String,
    pub wallet: String,
    pub turn: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub snapshot: Value,
    pub bytes: i32,
}

/// A share to make.
#[derive(Clone, Debug)]
pub struct NewShare<'a> {
    pub id: &'a str,
    pub wallet: &'a str,
    pub turn: i64,
    pub now: DateTime<Utc>,
    pub snapshot: &'a Value,
    pub bytes: i32,
    /// The wallet's shares a UTC day.
    pub cap: i64,
}

/// What making a share came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Made {
    New(ShareRow),
    /// The answer was shared already: that share.
    Existing(ShareRow),
    /// The wallet made its day's shares.
    Limit,
}

/// One share per answer: the share made from `turn`, if any.
pub async fn share_of_turn(pg: &PgPool, turn: i64) -> anyhow::Result<Option<ShareRow>> {
    Ok(sqlx::query_as(
        "SELECT id, wallet, turn, created_at, snapshot, bytes FROM community_shares WHERE turn = $1",
    )
    .bind(turn)
    .fetch_optional(pg)
    .await?)
}

/// Makes a share if the wallet has one left today, counted in the same
/// transaction (a lock on the wallet's day), so two at once can't pass the
/// cap; an answer already shared gives that share and counts nothing.
pub async fn make_share(pg: &PgPool, s: &NewShare<'_>) -> anyhow::Result<Made> {
    let day = s.now.date_naive();
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_share:' || $1))")
        .bind(s.wallet)
        .execute(&mut *tx)
        .await?;
    let existing: Option<ShareRow> = sqlx::query_as(
        "SELECT id, wallet, turn, created_at, snapshot, bytes FROM community_shares WHERE turn = $1",
    )
    .bind(s.turn)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(e) = existing {
        return Ok(Made::Existing(e));
    }
    let n: i64 = sqlx::query_scalar(
        "SELECT coalesce((SELECT n FROM community_share_days WHERE day = $1 AND wallet = $2), 0)::int8",
    )
    .bind(day)
    .bind(s.wallet)
    .fetch_one(&mut *tx)
    .await?;
    if n >= s.cap {
        return Ok(Made::Limit);
    }
    let row: ShareRow = sqlx::query_as(
        "INSERT INTO community_shares (id, wallet, turn, created_at, snapshot, bytes)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, wallet, turn, created_at, snapshot, bytes",
    )
    .bind(s.id)
    .bind(s.wallet)
    .bind(s.turn)
    .bind(s.now)
    .bind(s.snapshot)
    .bind(s.bytes)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO community_share_days (day, wallet, n) VALUES ($1, $2, 1)
         ON CONFLICT (day, wallet) DO UPDATE SET n = community_share_days.n + 1",
    )
    .bind(day)
    .bind(s.wallet)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Made::New(row))
}

/// The shares a wallet made in a UTC day (deleted ones too).
pub async fn shares_made(pg: &PgPool, day: NaiveDate, wallet: &str) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce((SELECT n FROM community_share_days WHERE day = $1 AND wallet = $2), 0)::int8",
    )
    .bind(day)
    .bind(wallet)
    .fetch_one(pg)
    .await?)
}

pub async fn share(pg: &PgPool, id: &str) -> anyhow::Result<Option<ShareRow>> {
    Ok(sqlx::query_as(
        "SELECT id, wallet, turn, created_at, snapshot, bytes FROM community_shares WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// A wallet's shares, newest first.
pub async fn shares_of(pg: &PgPool, wallet: &str, limit: i64) -> anyhow::Result<Vec<ShareRow>> {
    Ok(sqlx::query_as(
        "SELECT id, wallet, turn, created_at, snapshot, bytes FROM community_shares
         WHERE wallet = $1 ORDER BY created_at DESC, id LIMIT $2",
    )
    .bind(wallet)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Everyone's shares, newest first (the owner's list).
pub async fn recent_shares(pg: &PgPool, limit: i64) -> anyhow::Result<Vec<ShareRow>> {
    Ok(sqlx::query_as(
        "SELECT id, wallet, turn, created_at, snapshot, bytes FROM community_shares
         ORDER BY created_at DESC, id LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Deletes a share: the sharer's own (`wallet`), or any (`None`: the owner).
/// A narrative card's id is kept as taken down in the same statement
/// (migration 9027), so that day's card is never made again.
pub async fn delete_share(pg: &PgPool, id: &str, wallet: Option<&str>) -> anyhow::Result<bool> {
    let n: i64 = sqlx::query_scalar(
        "WITH d AS (
             DELETE FROM community_shares WHERE id = $1 AND ($2::text IS NULL OR wallet = $2)
             RETURNING id, wallet, created_at
         ), t AS (
             INSERT INTO community_card_takedowns (id, day)
             SELECT id, (created_at AT TIME ZONE 'UTC')::date FROM d WHERE wallet = $3
             ON CONFLICT (id) DO NOTHING
         )
         SELECT count(*) FROM d",
    )
    .bind(id)
    .bind(wallet)
    .bind(crate::community_narratives_viz::CARD_WALLET)
    .fetch_one(pg)
    .await?;
    Ok(n > 0)
}

/// An answer as sharing reads it: the wallet's own only.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct TurnToShare {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub question: String,
    pub about: Option<String>,
    pub answer: Option<String>,
    pub state: String,
    pub evidence: Value,
    pub flagged: Value,
    pub chart: Option<Value>,
    pub held_back: Option<String>,
}

pub async fn turn_to_share(
    pg: &PgPool,
    turn: i64,
    wallet: &str,
) -> anyhow::Result<Option<TurnToShare>> {
    Ok(sqlx::query_as(
        "SELECT id, at, question, about, answer, state, evidence, flagged, chart, held_back
         FROM community_ask_turns WHERE id = $1 AND wallet = $2",
    )
    .bind(turn)
    .bind(wallet)
    .fetch_optional(pg)
    .await?)
}

/// Whether a turn ran one of `tools` (from the lookups each ask records).
pub async fn turn_used(pg: &PgPool, turn: i64, tools: &[&str]) -> anyhow::Result<bool> {
    let tools: Vec<String> = tools.iter().map(|t| t.to_string()).collect();
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM community_ask_lookups WHERE turn = $1 AND tool = ANY($2))",
    )
    .bind(turn)
    .bind(&tools)
    .fetch_one(pg)
    .await?)
}

/// Whether `turn`, or an earlier turn of the same conversation, read the
/// asking wallet's own data: ran one of `tools`, or kept evidence of one of
/// `kinds`. From what was stored, never the model's words: a follow-up gets
/// the earlier answers as context, so it can carry their amounts (SEC-S2).
pub async fn conversation_read_wallet(
    pg: &PgPool,
    turn: i64,
    tools: &[&str],
    kinds: &[&str],
) -> anyhow::Result<bool> {
    let tools: Vec<String> = tools.iter().map(|t| t.to_string()).collect();
    let kinds: Vec<String> = kinds.iter().map(|k| k.to_string()).collect();
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (
           SELECT 1 FROM community_ask_turns me
           JOIN community_ask_turns t
             ON t.conversation = me.conversation AND t.wallet = me.wallet AND t.id <= me.id
           WHERE me.id = $1
             AND (EXISTS (SELECT 1 FROM community_ask_lookups l
                          WHERE l.turn = t.id AND l.tool = ANY($2))
                  OR EXISTS (SELECT 1 FROM jsonb_array_elements(
                               CASE WHEN jsonb_typeof(t.evidence) = 'array' THEN t.evidence
                                    ELSE '[]'::jsonb END) e
                             WHERE e->>'kind' = ANY($3))))",
    )
    .bind(turn)
    .bind(&tools)
    .bind(&kinds)
    .fetch_one(pg)
    .await?)
}

// ---- alerts ----

#[derive(Clone, Debug)]
pub struct NewAlert {
    pub pool: String,
    pub mint: Option<String>,
    pub symbol: Option<String>,
    pub at: DateTime<Utc>,
    pub from_sol: f64,
    pub to_sol: f64,
    pub lost_pct: f64,
    pub window_s: i32,
    pub graduated: bool,
    pub words: String,
    pub slot: Option<i64>,
    pub evidence: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct AlertRow {
    pub id: i64,
    pub pool: String,
    pub mint: Option<String>,
    pub symbol: Option<String>,
    pub day: NaiveDate,
    pub at: DateTime<Utc>,
    pub from_sol: f64,
    pub to_sol: f64,
    pub lost_pct: f64,
    pub window_s: i32,
    pub graduated: bool,
    pub words: String,
    pub slot: Option<i64>,
    pub removed_at: Option<DateTime<Utc>>,
}

const ALERT_COLS: &str = "id, pool, mint, symbol, day, at, from_sol, to_sol, lost_pct, window_s, graduated, words, slot, removed_at";

/// What recording an alert came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Recorded {
    New(i64),
    /// The pool has its alert for the day.
    Already,
    /// The hour's alerts are made.
    Capped,
}

/// Records an alert unless the pool has one for its UTC day or the last hour
/// has `per_hour` already (one at a time: an advisory lock).
pub async fn record_alert(pg: &PgPool, a: &NewAlert, per_hour: i64) -> anyhow::Result<Recorded> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_alerts'))")
        .execute(&mut *tx)
        .await?;
    let day = a.at.date_naive();
    let had: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM community_alerts WHERE pool = $1 AND day = $2)",
    )
    .bind(&a.pool)
    .bind(day)
    .fetch_one(&mut *tx)
    .await?;
    if had {
        return Ok(Recorded::Already);
    }
    let hour: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM community_alerts WHERE at > $1 - interval '1 hour' AND at <= $1",
    )
    .bind(a.at)
    .fetch_one(&mut *tx)
    .await?;
    if hour >= per_hour {
        return Ok(Recorded::Capped);
    }
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO community_alerts (pool, mint, symbol, day, at, from_sol, to_sol, lost_pct, window_s,
                                       graduated, words, slot, evidence)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) RETURNING id",
    )
    .bind(&a.pool)
    .bind(&a.mint)
    .bind(&a.symbol)
    .bind(day)
    .bind(a.at)
    .bind(a.from_sol)
    .bind(a.to_sol)
    .bind(a.lost_pct)
    .bind(a.window_s)
    .bind(a.graduated)
    .bind(&a.words)
    .bind(a.slot)
    .bind(&a.evidence)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Recorded::New(id))
}

/// Alerts since `since`, newest first (taken-down ones only when asked).
pub async fn alerts_since(
    pg: &PgPool,
    since: DateTime<Utc>,
    removed_too: bool,
    limit: i64,
) -> anyhow::Result<Vec<AlertRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ALERT_COLS} FROM community_alerts
         WHERE at >= $1 AND ($2 OR removed_at IS NULL) ORDER BY at DESC, id DESC LIMIT $3"
    )))
    .bind(since)
    .bind(removed_too)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

pub async fn alert(pg: &PgPool, id: i64) -> anyhow::Result<Option<AlertRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ALERT_COLS} FROM community_alerts WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// Takes an alert down (no longer shown); false when there is none.
pub async fn remove_alert(pg: &PgPool, id: i64, now: DateTime<Utc>) -> anyhow::Result<bool> {
    let n = sqlx::query(
        "UPDATE community_alerts SET removed_at = coalesce(removed_at, $2) WHERE id = $1",
    )
    .bind(id)
    .bind(now)
    .execute(pg)
    .await?
    .rows_affected();
    Ok(n > 0)
}

/// A pool's coin as alerts name it: its mint and symbol, and whether it
/// graduated from pump.fun (the brain saw it).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct PoolCoin {
    pub mint: Option<String>,
    pub symbol: Option<String>,
    pub graduated: bool,
}

pub async fn pool_coin(pg: &PgPool, pool: &str) -> anyhow::Result<PoolCoin> {
    Ok(sqlx::query_as(
        "SELECT coalesce(g.mint, p.base_mint) AS mint, coalesce(g.symbol, t.symbol) AS symbol,
                g.pool IS NOT NULL AS graduated
         FROM (SELECT $1::text AS pool) x
         LEFT JOIN community_graduations g ON g.pool = x.pool
         LEFT JOIN pools p ON p.address = x.pool
         LEFT JOIN tokens t ON t.mint = p.base_mint",
    )
    .bind(pool)
    .fetch_one(pg)
    .await?)
}

/// Pools that graduated since `since` (newest first), with their SOL vault,
/// leaving out `exclude`: read with the moves watch's call for the alerts.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct GradVault {
    pub pool: String,
    pub quote_vault: String,
}

pub async fn graduate_vaults(
    pg: &PgPool,
    since: DateTime<Utc>,
    exclude: &[String],
    limit: i64,
) -> anyhow::Result<Vec<GradVault>> {
    Ok(sqlx::query_as(
        "SELECT pool, quote_vault FROM community_graduations
         WHERE graduated_at >= $1 AND pool <> ALL($2) ORDER BY graduated_at DESC, pool LIMIT $3",
    )
    .bind(since)
    .bind(exclude)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

// ---- posts ----

#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct PostRow {
    pub id: i64,
    pub channel: String,
    pub kind: String,
    #[sqlx(rename = "ref")]
    #[serde(rename = "ref")]
    pub reference: String,
    pub at: DateTime<Utc>,
    pub text: String,
    pub state: String,
    pub remote_id: Option<String>,
    pub error: Option<String>,
    pub removed_at: Option<DateTime<Utc>>,
}

const POST_COLS: &str = "id, channel, kind, ref, at, text, state, remote_id, error, removed_at";

/// What claiming a post's slot came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Claim {
    /// The post's row, `sending`: post it, then [`finish_post`].
    Go(i64),
    /// Posted (or tried) already.
    Exists,
    /// The channel's hour or day is full: which.
    Capped(&'static str),
}

/// Takes a slot for one post on `channel` if its last hour has fewer than
/// `per_hour` and its UTC day fewer than `per_day` (every try counts, so a
/// failing channel is never hammered), one at a time per channel.
#[allow(clippy::too_many_arguments)]
pub async fn claim_post(
    pg: &PgPool,
    channel: &str,
    kind: &str,
    reference: &str,
    text: &str,
    now: DateTime<Utc>,
    per_hour: i64,
    per_day: i64,
) -> anyhow::Result<Claim> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_posts:' || $1))")
        .bind(channel)
        .execute(&mut *tx)
        .await?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM community_posts WHERE channel = $1 AND kind = $2 AND ref = $3)",
    )
    .bind(channel)
    .bind(kind)
    .bind(reference)
    .fetch_one(&mut *tx)
    .await?;
    if exists {
        return Ok(Claim::Exists);
    }
    let (hour, day): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE at > $2 - interval '1 hour'),
                count(*) FILTER (WHERE at >= date_trunc('day', $2 AT TIME ZONE 'UTC') AT TIME ZONE 'UTC')
         FROM community_posts WHERE channel = $1 AND at <= $2",
    )
    .bind(channel)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;
    if hour >= per_hour {
        return Ok(Claim::Capped("hour"));
    }
    if day >= per_day {
        return Ok(Claim::Capped("day"));
    }
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO community_posts (channel, kind, ref, at, text, state)
         VALUES ($1, $2, $3, $4, $5, 'sending') RETURNING id",
    )
    .bind(channel)
    .bind(kind)
    .bind(reference)
    .bind(now)
    .bind(text)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Claim::Go(id))
}

/// A post's outcome: `sent` with the channel's id, or `failed` with why.
/// True when the owner asked to take it down while it was being sent
/// ([`request_removal`]): one that went out is to be deleted now; one that
/// didn't is recorded as removed here.
pub async fn finish_post(
    pg: &PgPool,
    id: i64,
    remote_id: Option<&str>,
    error: Option<&str>,
) -> anyhow::Result<bool> {
    let asked: Option<bool> = sqlx::query_scalar(
        "UPDATE community_posts SET
                state = CASE WHEN $2::text IS NOT NULL THEN 'sent'
                             WHEN remove_requested_at IS NOT NULL THEN 'removed'
                             ELSE 'failed' END,
                removed_at = CASE WHEN $2::text IS NULL AND remove_requested_at IS NOT NULL
                                  THEN remove_requested_at ELSE removed_at END,
                remote_id = $2, error = $3
         WHERE id = $1
         RETURNING remove_requested_at IS NOT NULL",
    )
    .bind(id)
    .bind(remote_id)
    .bind(error)
    .fetch_optional(pg)
    .await?;
    Ok(asked.unwrap_or(false))
}

/// Records the owner's take-down of a post still being sent (no channel id
/// yet): `remove_failed` with `why` until the channel answers and
/// [`finish_post`] says to delete it. False when it isn't being sent any
/// more (it landed or failed meanwhile: read it again).
pub async fn request_removal(
    pg: &PgPool,
    id: i64,
    why: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let n = sqlx::query(
        "UPDATE community_posts SET remove_requested_at = coalesce(remove_requested_at, $2),
                state = 'remove_failed', error = $3
         WHERE id = $1 AND remote_id IS NULL AND (state = 'sending' OR remove_requested_at IS NOT NULL)
               AND state <> 'removed'",
    )
    .bind(id)
    .bind(now)
    .bind(why)
    .execute(pg)
    .await?
    .rows_affected();
    Ok(n > 0)
}

/// A post taken down (`ok`), or the channel's refusal to.
pub async fn post_removed(
    pg: &PgPool,
    id: i64,
    ok: bool,
    error: Option<&str>,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_posts SET state = CASE WHEN $2 THEN 'removed' ELSE 'remove_failed' END,
                removed_at = CASE WHEN $2 THEN $4 ELSE removed_at END,
                error = CASE WHEN $2 THEN error ELSE $3 END
         WHERE id = $1",
    )
    .bind(id)
    .bind(ok)
    .bind(error)
    .bind(now)
    .execute(pg)
    .await?;
    Ok(())
}

pub async fn post(pg: &PgPool, id: i64) -> anyhow::Result<Option<PostRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {POST_COLS} FROM community_posts WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// The posts of one alert or brief.
pub async fn posts_of(pg: &PgPool, kind: &str, reference: &str) -> anyhow::Result<Vec<PostRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {POST_COLS} FROM community_posts WHERE kind = $1 AND ref = $2 ORDER BY id"
    )))
    .bind(kind)
    .bind(reference)
    .fetch_all(pg)
    .await?)
}

/// Posts since `since`, newest first.
pub async fn posts_since(
    pg: &PgPool,
    since: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<PostRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {POST_COLS} FROM community_posts WHERE at >= $1 ORDER BY at DESC, id DESC LIMIT $2"
    )))
    .bind(since)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A channel's tries in the last hour and the UTC day (the caps' counts).
pub async fn channel_counts(
    pg: &PgPool,
    channel: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<(i64, i64)> {
    Ok(sqlx::query_as(
        "SELECT count(*) FILTER (WHERE at > $2 - interval '1 hour'),
                count(*) FILTER (WHERE at >= date_trunc('day', $2 AT TIME ZONE 'UTC') AT TIME ZONE 'UTC')
         FROM community_posts WHERE channel = $1 AND at <= $2",
    )
    .bind(channel)
    .bind(now)
    .fetch_one(pg)
    .await?)
}

// ---- the Brain Brief ----

#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct BriefRow {
    pub day: NaiveDate,
    pub made_at: DateTime<Utc>,
    pub facts: Value,
}

pub async fn brief(pg: &PgPool, day: NaiveDate) -> anyhow::Result<Option<BriefRow>> {
    Ok(
        sqlx::query_as("SELECT day, made_at, facts FROM community_briefs WHERE day = $1")
            .bind(day)
            .fetch_optional(pg)
            .await?,
    )
}

pub async fn latest_brief(pg: &PgPool) -> anyhow::Result<Option<BriefRow>> {
    Ok(
        sqlx::query_as(
            "SELECT day, made_at, facts FROM community_briefs ORDER BY day DESC LIMIT 1",
        )
        .fetch_optional(pg)
        .await?,
    )
}

/// Stores a day's brief once: true when this call made it.
pub async fn put_brief(
    pg: &PgPool,
    day: NaiveDate,
    facts: &Value,
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let n = sqlx::query(
        "INSERT INTO community_briefs (day, made_at, facts) VALUES ($1, $2, $3) ON CONFLICT (day) DO NOTHING",
    )
    .bind(day)
    .bind(now)
    .bind(facts)
    .execute(pg)
    .await?
    .rows_affected();
    Ok(n > 0)
}

/// A graduate and every look the brain took of it (the first ones and the
/// longer ones): `looks` is `[{stage, at (ms), sol}]`, oldest first.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct GradLooks {
    pub pool: String,
    pub mint: String,
    pub symbol: Option<String>,
    pub graduated_at: DateTime<Utc>,
    pub sol_start: f64,
    pub looks: Value,
}

/// The graduates of [`from`, `until`), with their looks.
pub async fn graduates_with_looks(
    pg: &PgPool,
    from: DateTime<Utc>,
    until: DateTime<Utc>,
) -> anyhow::Result<Vec<GradLooks>> {
    Ok(sqlx::query_as(
        "WITH k AS (
             SELECT pool, stage, at, (facts->>'sol')::float8 AS sol FROM community_looks
             UNION ALL
             SELECT pool, stage, at, (facts->>'sol')::float8 FROM community_long_looks
         )
         SELECT g.pool, g.mint, g.symbol, g.graduated_at, g.quote_raw::float8 / 1e9 AS sol_start,
                coalesce((SELECT jsonb_agg(jsonb_build_object('stage', k.stage,
                                   'at', (extract(epoch FROM k.at) * 1000)::int8, 'sol', k.sol) ORDER BY k.at)
                          FROM k WHERE k.pool = g.pool AND k.sol IS NOT NULL), '[]'::jsonb) AS looks
         FROM community_graduations g
         WHERE g.graduated_at >= $1 AND g.graduated_at < $2 AND g.quote_raw > 0
         ORDER BY g.graduated_at, g.pool",
    )
    .bind(from)
    .bind(until)
    .fetch_all(pg)
    .await?)
}
