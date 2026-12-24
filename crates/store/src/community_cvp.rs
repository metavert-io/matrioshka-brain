//! Community edition: Culture vs Pump. Reads only, over the culture radar's
//! tables (migration 9019) and the narratives' (9017): no table of its own.
//!
//! - [`linked_trends`]: the trends the radar saw lately, each with the
//!   cultural tag it links to (active tags only: a model-made tag waiting
//!   for review never shows, threat model TM-68; a trend the owner hid never
//!   shows, TM-81).
//! - [`source_days`]: per cultural tag, the days each source showed a trend
//!   linked to it (from the radar's reads, so "as the radar saw it").
//! - [`linked_slugs`]: the cultural tags any shown trend links to.
//! - [`series_for`]: the followed tags' series (news count, Wikipedia views)
//!   for a few tags only.
//! - [`latest_sources`]: each source's record in the latest daily run of
//!   which signals came before Pump, without the run's tries (which grow
//!   with every run; TM-51).
//! - [`Layer`]: the same reads at the big narratives' layer (`*_at`), for
//!   the page's fallback while no cultural narrative can be compared (the
//!   radar links every trend to a big narrative too): active big narratives
//!   only, shown trends only; each big narrative's first coin with real
//!   trading ([`first_coins_at`]); and the signals that begin each run of
//!   its signals, from its earliest ([`signal_runs_at`], for which came
//!   first).
//! - [`activity`]: the trends each source showed per UTC day (shown trends
//!   only), for the page when there's nothing to compare.

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

use crate::community_culture::SeriesPoint;

/// Which layer of the radar's links a read is at: cultural tags (the page's
/// own) or big narratives (its fallback). A link's layer and its tag's kind
/// carry the same word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Culture,
    Big,
}

impl Layer {
    pub fn key(self) -> &'static str {
        match self {
            Layer::Culture => "culture",
            Layer::Big => "big",
        }
    }
}

/// A trend as the page lists it, with the cultural tag it links to.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct LinkedTrend {
    pub id: i64,
    pub slug: String,
    pub source: String,
    pub title: String,
    pub url: Option<String>,
    pub unit: String,
    pub signal_at: DateTime<Utc>,
    pub first_seen: DateTime<Utc>,
    pub last_seen: DateTime<Utc>,
    pub peak_value: Option<f64>,
    pub best_rank: Option<i32>,
}

/// Trends seen from `since` on (the newest signal first), each linked to one
/// of the active cultural tags `slugs` (filtered before the limit, so other
/// tags' trends never push theirs out); at most `limit`. A trend linked to
/// two cultural tags comes once per tag.
pub async fn linked_trends(
    pg: &PgPool,
    since: DateTime<Utc>,
    slugs: &[String],
    limit: i64,
) -> anyhow::Result<Vec<LinkedTrend>> {
    linked_trends_at(pg, Layer::Culture, since, slugs, limit).await
}

/// [`linked_trends`] at a layer: each trend with the active tag of that
/// layer (and kind) it links to.
pub async fn linked_trends_at(
    pg: &PgPool,
    layer: Layer,
    since: DateTime<Utc>,
    slugs: &[String],
    limit: i64,
) -> anyhow::Result<Vec<LinkedTrend>> {
    Ok(sqlx::query_as(
        "SELECT x.id, l.slug, x.source, x.title, x.url, x.unit, x.signal_at, x.first_seen, x.last_seen,
                x.peak_value, x.best_rank
         FROM community_culture_trends x
         JOIN community_tag_links l ON l.kind = 'trend' AND l.ref = x.id::text AND l.layer = $4
         JOIN community_tags t ON t.slug = l.slug AND t.status = 'active' AND t.kind = $4
         WHERE x.last_seen >= $1 AND x.hidden_by IS NULL AND l.slug = ANY($2)
         ORDER BY x.signal_at DESC, x.id DESC, l.slug
         LIMIT $3",
    )
    .bind(since)
    .bind(slugs)
    .bind(limit)
    .bind(layer.key())
    .fetch_all(pg)
    .await?)
}

/// Per tag of `slugs` (active, of `layer`), the trends that begin a run of
/// its signals, oldest first: its first, and each one more than `gap_days`
/// days after the one before it, worked out over every shown trend seen
/// from `since` on (however many: a cap over the newest would cut off the
/// earliest, the ones before a narrative's first coin). Which came first
/// (`culture::leads::order`) needs no other: the latest run start at or
/// before the first coin, else the first signal, which starts a run. At
/// most `per_slug` a tag, the earliest (runs are over `gap_days` apart).
pub async fn signal_runs_at(
    pg: &PgPool,
    layer: Layer,
    since: DateTime<Utc>,
    slugs: &[String],
    gap_days: i32,
    per_slug: i64,
) -> anyhow::Result<Vec<LinkedTrend>> {
    Ok(sqlx::query_as(
        "WITH s AS (
             SELECT x.id, l.slug, x.source, x.title, x.url, x.unit, x.signal_at, x.first_seen, x.last_seen,
                    x.peak_value, x.best_rank,
                    lag(x.signal_at) OVER (PARTITION BY l.slug ORDER BY x.signal_at, x.id) AS prev_at
             FROM community_culture_trends x
             JOIN community_tag_links l ON l.kind = 'trend' AND l.ref = x.id::text AND l.layer = $3
             JOIN community_tags t ON t.slug = l.slug AND t.status = 'active' AND t.kind = $3
             WHERE x.last_seen >= $1 AND x.hidden_by IS NULL AND l.slug = ANY($2)
         ), r AS (
             SELECT s.*, row_number() OVER (PARTITION BY s.slug ORDER BY s.signal_at, s.id) AS n
             FROM s WHERE s.prev_at IS NULL OR s.signal_at - s.prev_at > make_interval(days => $4)
         )
         SELECT id, slug, source, title, url, unit, signal_at, first_seen, last_seen, peak_value, best_rank
         FROM r WHERE n <= $5
         ORDER BY slug, signal_at, id",
    )
    .bind(since)
    .bind(slugs)
    .bind(layer.key())
    .bind(gap_days)
    .bind(per_slug)
    .fetch_all(pg)
    .await?)
}

/// (tag, source, UTC day) for every day from `since` on that the radar read
/// a source's list holding a trend linked to the tag (active cultural tags,
/// shown trends only).
pub async fn source_days(
    pg: &PgPool,
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<(String, String, NaiveDate)>> {
    source_days_at(pg, Layer::Culture, since).await
}

/// [`source_days`] at a layer.
pub async fn source_days_at(
    pg: &PgPool,
    layer: Layer,
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<(String, String, NaiveDate)>> {
    Ok(sqlx::query_as(
        "SELECT DISTINCT l.slug, x.source, (p.at AT TIME ZONE 'UTC')::date AS day
         FROM community_culture_points p
         JOIN community_culture_trends x ON x.id = p.trend_id AND x.hidden_by IS NULL
         JOIN community_tag_links l ON l.kind = 'trend' AND l.ref = x.id::text AND l.layer = $2
         JOIN community_tags t ON t.slug = l.slug AND t.status = 'active' AND t.kind = $2
         WHERE p.at >= $1
         ORDER BY 1, 2, 3",
    )
    .bind(since)
    .bind(layer.key())
    .fetch_all(pg)
    .await?)
}

/// The active cultural tags at least one shown trend links to (ever).
pub async fn linked_slugs(pg: &PgPool) -> anyhow::Result<Vec<String>> {
    linked_slugs_at(pg, Layer::Culture).await
}

/// [`linked_slugs`] at a layer.
pub async fn linked_slugs_at(pg: &PgPool, layer: Layer) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT l.slug
         FROM community_tag_links l
         JOIN community_culture_trends x ON l.kind = 'trend' AND l.ref = x.id::text AND x.hidden_by IS NULL
         JOIN community_tags t ON t.slug = l.slug AND t.status = 'active' AND t.kind = $1
         WHERE l.layer = $1
         ORDER BY 1",
    )
    .bind(layer.key())
    .fetch_all(pg)
    .await?)
}

/// Each active tag of a layer's first coin with real trading: (slug, mint,
/// when it started).
pub async fn first_coins_at(
    pg: &PgPool,
    layer: Layer,
) -> anyhow::Result<Vec<(String, String, DateTime<Utc>)>> {
    Ok(sqlx::query_as(
        "SELECT DISTINCT ON (l.slug) l.slug, n.mint, n.started_at
         FROM community_tag_links l
         JOIN narrative_coins n ON l.kind = 'coin' AND l.ref = n.mint
         JOIN community_tags t ON t.slug = l.slug AND t.kind = $1 AND t.status = 'active'
         WHERE l.layer = $1
         ORDER BY l.slug, n.started_at, n.mint",
    )
    .bind(layer.key())
    .fetch_all(pg)
    .await?)
}

/// What the radar saw, per source and UTC day from `since` on: the shown
/// trends (not hidden, TM-81) it read in that source's lists that day.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Activity {
    pub source: String,
    pub day: NaiveDate,
    pub trends: i64,
}

pub async fn activity(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<Vec<Activity>> {
    Ok(sqlx::query_as(
        "SELECT x.source, (p.at AT TIME ZONE 'UTC')::date AS day, count(DISTINCT x.id)::int8 AS trends
         FROM community_culture_points p
         JOIN community_culture_trends x ON x.id = p.trend_id AND x.hidden_by IS NULL
         WHERE p.at >= $1
         GROUP BY 1, 2
         ORDER BY 1, 2",
    )
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// The series of the tags `slugs` from `since` on, by tag, source, time.
pub async fn series_for(
    pg: &PgPool,
    slugs: &[String],
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<SeriesPoint>> {
    if slugs.is_empty() {
        return Ok(vec![]);
    }
    Ok(sqlx::query_as(
        "SELECT slug, source, at, value, unit, span_s, title, url, evidence
         FROM community_culture_series WHERE slug = ANY($1) AND at >= $2
         ORDER BY slug, source, at",
    )
    .bind(slugs)
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// The latest daily run's day, its sources' numbers (`results.sources`)
/// and its `min_tries`, read without its tries.
pub async fn latest_sources(
    pg: &PgPool,
) -> anyhow::Result<Option<(NaiveDate, Value, Option<i64>)>> {
    let row: Option<(NaiveDate, Option<Value>, Option<Value>)> = sqlx::query_as(
        "SELECT day, results->'sources', results->'min_tries'
         FROM community_culture_runs ORDER BY day DESC LIMIT 1",
    )
    .fetch_optional(pg)
    .await?;
    Ok(row.map(|(day, s, m)| (day, s.unwrap_or(Value::Null), m.and_then(|m| m.as_i64()))))
}
