//! Community edition: the narratives drawn (the
//! narrative map, the treemap, the leaderboard with movement, the
//! narrative weather, the narrative cards and the Brain Cam's movers).
//! Reads only, over the views migration 9017 made (`narrative_coins`,
//! `narrative_stats`), plus the narrative cards kept in `community_shares`:
//!
//! - [`windows`]: every tag's numbers over a window and the window of the
//!   same length before it, in one pass (people, graduations, coins, the
//!   coins whose first-hour buyers were counted, and the newer window's
//!   survival at 1 hour and 24 hours).
//! - [`days`]: every tag's people, graduations and coins per UTC day
//!   (`narrative_stats`); [`big_days`] only the active big narratives'.
//! - [`stages_on`]: each tag's stage as of a day (the Brain Brief's).
//! - [`card`], [`put_card`], [`cards_made`]: a narrative's card for a UTC
//!   day (one a narrative a day, under an id made from both); one the owner
//!   took down stays down ([`taken_down`], migration 9027: the share's
//!   delete keeps its id in `community_card_takedowns`).
//!
//! "People" is the participation the ranking uses: distinct creators (one
//! funder's creators once) plus organic first-hour buyers, never launches.

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

use crate::community_share::ShareRow;

/// A tag's numbers over a window (`now`) and the window before it (`prev`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct PairStats {
    pub slug: String,
    /// Distinct creators plus organic first-hour buyers.
    pub people_now: i32,
    pub people_prev: i32,
    pub grads_now: i32,
    pub grads_prev: i32,
    pub coins_now: i32,
    pub coins_prev: i32,
    /// Coins whose organic first-hour buyers were counted (the reader's;
    /// a coin read later by the look-back has its creator only).
    pub counted_now: i32,
    pub counted_prev: i32,
    /// The newer window's coins alive at 1 hour, and how many were looked at then.
    pub alive_1h: i32,
    pub known_1h: i32,
    pub alive_24h: i32,
    pub known_24h: i32,
}

/// Every tag with coins in `[from, to)`: its numbers in `[mid, to)` and in
/// `[from, mid)`, counted the way `community_narratives::stats_window`
/// counts a window (creators distinct within each window), by slug.
pub async fn windows(
    pg: &PgPool,
    from: DateTime<Utc>,
    mid: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Vec<PairStats>> {
    Ok(sqlx::query_as(
        "WITH c AS (
             SELECT l.slug, n.started_at >= $2 AS now, n.creator_key, n.organic_est,
                    n.buyers_state IN ('done', 'partial') AS read, n.graduated, n.at_1h, n.at_24h
             FROM community_tag_links l
             JOIN narrative_coins n ON l.kind = 'coin' AND l.ref = n.mint
             WHERE n.started_at >= $1 AND n.started_at < $3
         )
         SELECT slug,
                (count(DISTINCT creator_key) FILTER (WHERE now)
                 + coalesce(sum(organic_est) FILTER (WHERE now AND read), 0))::int AS people_now,
                (count(DISTINCT creator_key) FILTER (WHERE NOT now)
                 + coalesce(sum(organic_est) FILTER (WHERE NOT now AND read), 0))::int AS people_prev,
                count(*) FILTER (WHERE now AND graduated)::int AS grads_now,
                count(*) FILTER (WHERE NOT now AND graduated)::int AS grads_prev,
                count(*) FILTER (WHERE now)::int AS coins_now,
                count(*) FILTER (WHERE NOT now)::int AS coins_prev,
                count(*) FILTER (WHERE now AND read)::int AS counted_now,
                count(*) FILTER (WHERE NOT now AND read)::int AS counted_prev,
                count(*) FILTER (WHERE now AND at_1h = 'alive')::int AS alive_1h,
                count(*) FILTER (WHERE now AND at_1h IS NOT NULL)::int AS known_1h,
                count(*) FILTER (WHERE now AND at_24h = 'alive')::int AS alive_24h,
                count(*) FILTER (WHERE now AND at_24h IS NOT NULL)::int AS known_24h
         FROM c GROUP BY slug ORDER BY slug",
    )
    .bind(from)
    .bind(mid)
    .bind(to)
    .fetch_all(pg)
    .await?)
}

/// The first UTC day from `from` on whose coins mostly had their organic
/// first-hour buyers counted (read live, as they graduated: the look-back
/// reads coins after their first hour and never counts them), or `None`.
/// A few coins counted on days before the reader ran (it reads its window
/// back when it starts) don't make a day live.
pub async fn live_since(pg: &PgPool, from: DateTime<Utc>) -> anyhow::Result<Option<NaiveDate>> {
    Ok(sqlx::query_scalar(
        "SELECT min(day) FROM (
             SELECT (started_at AT TIME ZONE 'UTC')::date AS day
             FROM narrative_coins WHERE started_at >= $1
             GROUP BY 1
             HAVING 2 * count(*) FILTER (WHERE buyers_state IN ('done', 'partial')) >= count(*)
         ) d",
    )
    .bind(from)
    .fetch_one(pg)
    .await?)
}

/// A tag's people, graduations and coins on one UTC day.
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct DayPeople {
    pub slug: String,
    pub day: NaiveDate,
    pub people: i32,
    pub graduations: i32,
    pub coins: i32,
}

/// Every tag's days from `from` to `to` (inclusive), by slug then day;
/// days without coins are absent.
pub async fn days(pg: &PgPool, from: NaiveDate, to: NaiveDate) -> anyhow::Result<Vec<DayPeople>> {
    Ok(sqlx::query_as(
        "SELECT slug, day, participation AS people, graduations, coins
         FROM narrative_stats WHERE day BETWEEN $1 AND $2 ORDER BY slug, day",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?)
}

/// The active big narratives' days from `from` to `to` (inclusive), by
/// slug then day; days without coins are absent.
pub async fn big_days(
    pg: &PgPool,
    from: NaiveDate,
    to: NaiveDate,
) -> anyhow::Result<Vec<DayPeople>> {
    Ok(sqlx::query_as(
        "SELECT s.slug, s.day, s.participation AS people, s.graduations, s.coins
         FROM narrative_stats s
         JOIN community_tags t ON t.slug = s.slug AND t.kind = 'big' AND t.status = 'active'
         WHERE s.day BETWEEN $1 AND $2 ORDER BY s.slug, s.day",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?)
}

/// Each tag's stage as of `day`: its latest stage row on or before the day,
/// when that row has a stage (`(slug, stage)`).
pub async fn stages_on(pg: &PgPool, day: NaiveDate) -> anyhow::Result<Vec<(String, String)>> {
    Ok(sqlx::query_as(
        "SELECT slug, stage FROM (
             SELECT DISTINCT ON (slug) slug, stage FROM community_narrative_stages
             WHERE day <= $1 AND day > $1 - 7 ORDER BY slug, day DESC
         ) s WHERE stage IS NOT NULL ORDER BY slug",
    )
    .bind(day)
    .fetch_all(pg)
    .await?)
}

// ---- narrative cards ----

/// What a narrative card's row is stored with in `community_shares`: no
/// sharer (the card is the site's own, one a narrative a UTC day).
pub const CARD_WALLET: &str = "site:narratives";

const SHARE_COLS: &str = "id, wallet, turn, created_at, snapshot, bytes";

/// The narrative card stored under `id`, if any.
pub async fn card(pg: &PgPool, id: &str) -> anyhow::Result<Option<ShareRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SHARE_COLS} FROM community_shares
         WHERE id = $1 AND wallet = $2 AND snapshot->>'kind' = 'narrative'"
    )))
    .bind(id)
    .bind(CARD_WALLET)
    .fetch_optional(pg)
    .await?)
}

/// Whether the owner took down the narrative card `id` (its day's card
/// stays down: `community_share::delete_share` keeps the id).
pub async fn taken_down(pg: &PgPool, id: &str) -> anyhow::Result<bool> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM community_card_takedowns WHERE id = $1)")
            .bind(id)
            .fetch_one(pg)
            .await?,
    )
}

/// Stores a narrative card under `id` unless one is there or the owner
/// took that card down: the row kept (the first one made, when two are
/// made at once) and whether this call made it; `None` when it was taken
/// down.
pub async fn put_card(
    pg: &PgPool,
    id: &str,
    now: DateTime<Utc>,
    snapshot: &Value,
    bytes: i32,
) -> anyhow::Result<Option<(ShareRow, bool)>> {
    let made = sqlx::query(
        "INSERT INTO community_shares (id, wallet, turn, created_at, snapshot, bytes)
         SELECT $1, $2, NULL, $3, $4, $5
         WHERE NOT EXISTS (SELECT 1 FROM community_card_takedowns WHERE id = $1)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(id)
    .bind(CARD_WALLET)
    .bind(now)
    .bind(snapshot)
    .bind(bytes)
    .execute(pg)
    .await?
    .rows_affected()
        == 1;
    let row: Option<ShareRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SHARE_COLS} FROM community_shares WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?;
    Ok(row.map(|r| (r, made)))
}

/// Narrative cards made on a UTC day, the ones taken down included (a
/// take-down never gives the day a card back).
pub async fn cards_made(pg: &PgPool, day: NaiveDate) -> anyhow::Result<i64> {
    let from = day.and_hms_opt(0, 0, 0).unwrap_or_default().and_utc();
    Ok(sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM community_shares
                 WHERE wallet = $1 AND created_at >= $2 AND created_at < $3)
              + (SELECT count(*) FROM community_card_takedowns WHERE day = $4)",
    )
    .bind(CARD_WALLET)
    .bind(from)
    .bind(from + chrono::Duration::days(1))
    .bind(day)
    .fetch_one(pg)
    .await?)
}
