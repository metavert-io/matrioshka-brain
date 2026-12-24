//! Community edition: the culture radar (migration 9019).
//!
//! - Reads: every read of an outside source ([`add_read`]), what each held
//!   ([`upsert_trends`]: one row per trend per source, a point per read).
//! - Linking: trends waiting for the model ([`trends_to_link`]), the outcome
//!   ([`set_link`]; the links themselves are `community_tag_links` rows
//!   with kind `trend`, written with `community_narratives::set_links`).
//! - Series: a cultural tag's news volume and Wikipedia views
//!   ([`put_series`], [`series`]), the tags worth following
//!   ([`tracked_tags`]) and their articles ([`article`]).
//! - The model's spend ([`add_call`], [`spent_since`]), the phenomena,
//!   the order of events per tag ([`put_order`]), the daily runs of which
//!   signals lead Pump with their memos ([`put_run`], [`runs`]).

use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

// ---- reads ----

/// A read as it is recorded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewRead {
    pub source: String,
    /// `list`, `series`, `token` or `lookup`.
    pub what: String,
    /// The tag a series or lookup was for.
    pub r#ref: Option<String>,
    pub at: DateTime<Utc>,
    pub ok: bool,
    pub status: Option<i32>,
    pub items: i32,
    /// Never a key.
    pub url: String,
    pub error: Option<String>,
    pub ms: Option<i32>,
    pub raw_bytes: Option<i32>,
    pub raw_hash: Option<Vec<u8>>,
    pub evidence: Option<Vec<u8>>,
    /// The day a daily list is for (Wikipedia's top views).
    pub data_day: Option<NaiveDate>,
}

pub async fn add_read(pg: &PgPool, r: &NewRead) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO community_culture_reads (source, what, ref, at, ok, status, items, url, error, ms,
             raw_bytes, raw_hash, evidence, data_day)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) RETURNING id",
    )
    .bind(&r.source)
    .bind(&r.what)
    .bind(&r.r#ref)
    .bind(r.at)
    .bind(r.ok)
    .bind(r.status)
    .bind(r.items)
    .bind(&r.url)
    .bind(&r.error)
    .bind(r.ms)
    .bind(r.raw_bytes)
    .bind(&r.raw_hash)
    .bind(&r.evidence)
    .bind(r.data_day)
    .fetch_one(pg)
    .await?)
}

/// A read as stored.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct ReadRow {
    pub id: i64,
    pub source: String,
    pub what: String,
    pub r#ref: Option<String>,
    pub at: DateTime<Utc>,
    pub ok: bool,
    pub status: Option<i32>,
    pub items: i32,
    pub url: String,
    pub error: Option<String>,
    pub evidence: Option<Vec<u8>>,
    pub data_day: Option<NaiveDate>,
}

const READ_COLS: &str =
    "id, source, what, ref, at, ok, status, items, url, error, evidence, data_day";

/// The latest read of `source` of kind `what` (for `ref` when given).
pub async fn last_read(
    pg: &PgPool,
    source: &str,
    what: &str,
    r#ref: Option<&str>,
) -> anyhow::Result<Option<ReadRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {READ_COLS} FROM community_culture_reads
         WHERE source = $1 AND what = $2 AND ($3::text IS NULL OR ref = $3)
         ORDER BY at DESC, id DESC LIMIT 1"
    )))
    .bind(source)
    .bind(what)
    .bind(r#ref)
    .fetch_optional(pg)
    .await?)
}

/// Whether a daily list for `day` was read well already.
pub async fn day_read(pg: &PgPool, source: &str, day: NaiveDate) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM community_culture_reads
                        WHERE source = $1 AND what = 'list' AND ok AND data_day = $2)",
    )
    .bind(source)
    .bind(day)
    .fetch_one(pg)
    .await?)
}

/// Each source's reads since `since`: reads, good ones, and its latest read
/// and latest good read of any kind.
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct SourceReads {
    pub source: String,
    pub reads: i64,
    pub ok: i64,
    pub last_at: Option<DateTime<Utc>>,
    pub last_ok_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub last_items: Option<i32>,
}

pub async fn source_reads(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<Vec<SourceReads>> {
    Ok(sqlx::query_as(
        "WITH s AS (SELECT DISTINCT source FROM community_culture_reads)
         SELECT s.source,
                (SELECT count(*) FROM community_culture_reads r WHERE r.source = s.source AND r.at >= $1)::int8 AS reads,
                (SELECT count(*) FROM community_culture_reads r WHERE r.source = s.source AND r.at >= $1 AND r.ok)::int8 AS ok,
                (SELECT max(at) FROM community_culture_reads r WHERE r.source = s.source) AS last_at,
                (SELECT max(at) FROM community_culture_reads r WHERE r.source = s.source AND r.ok) AS last_ok_at,
                (SELECT r.error FROM community_culture_reads r WHERE r.source = s.source
                  ORDER BY r.at DESC, r.id DESC LIMIT 1) AS last_error,
                (SELECT r.items FROM community_culture_reads r WHERE r.source = s.source AND r.ok AND r.what = 'list'
                  ORDER BY r.at DESC, r.id DESC LIMIT 1) AS last_items
         FROM s ORDER BY s.source",
    )
    .bind(since)
    .fetch_all(pg)
    .await?)
}

// ---- trends ----

/// A trend as a source's list held it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct NewItem {
    pub key: String,
    pub title: String,
    /// Up to two short lines that say what it is (a news headline, the
    /// source's own one-line summary); given to the model as data.
    pub context: Vec<String>,
    pub url: Option<String>,
    pub value: Option<f64>,
    pub unit: String,
    pub rank: i32,
    /// When the source says it began.
    pub started_at: Option<DateTime<Utc>>,
}

/// How long before the brain first saw a trend its own start may be and
/// still be when it counts as a signal.
pub const STARTED_WITHIN_H: i64 = 48;

/// Stores a read's items: new trends inserted, known ones brought up to
/// date (last seen, last value, peak, best place), a point per item. Each
/// item's id and whether it was new.
pub async fn upsert_trends(
    pg: &PgPool,
    source: &str,
    at: DateTime<Utc>,
    items: &[NewItem],
    evidence: Option<&[u8]>,
) -> anyhow::Result<Vec<(i64, bool)>> {
    let mut out = vec![];
    let mut tx = pg.begin().await?;
    for it in items {
        let signal_at = match it.started_at {
            Some(s) if s <= at && s >= at - Duration::hours(STARTED_WITHIN_H) => s,
            _ => at,
        };
        let (id, new): (i64, bool) = sqlx::query_as(
            "INSERT INTO community_culture_trends (source, key, title, context, url, unit, started_at,
                 first_seen, last_seen, signal_at, peak_value, last_value, best_rank, evidence)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, $9, $10, $10, $11, $12)
             ON CONFLICT (source, key) DO UPDATE SET
                 last_seen = greatest(community_culture_trends.last_seen, EXCLUDED.last_seen),
                 last_value = EXCLUDED.last_value,
                 peak_value = CASE WHEN EXCLUDED.peak_value IS NULL THEN community_culture_trends.peak_value
                                   ELSE greatest(community_culture_trends.peak_value, EXCLUDED.peak_value) END,
                 best_rank = least(community_culture_trends.best_rank, EXCLUDED.best_rank),
                 seen = community_culture_trends.seen + 1,
                 url = coalesce(community_culture_trends.url, EXCLUDED.url)
             RETURNING id, (xmax = 0)",
        )
        .bind(source)
        .bind(&it.key)
        .bind(&it.title)
        .bind(&it.context)
        .bind(&it.url)
        .bind(&it.unit)
        .bind(it.started_at)
        .bind(at)
        .bind(signal_at)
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
        .bind(at)
        .bind(it.value)
        .bind(it.rank)
        .execute(&mut *tx)
        .await?;
        out.push((id, new));
    }
    tx.commit().await?;
    Ok(out)
}

/// A trend as stored.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Trend {
    pub id: i64,
    pub source: String,
    pub key: String,
    pub title: String,
    pub context: Vec<String>,
    pub url: Option<String>,
    pub unit: String,
    pub started_at: Option<DateTime<Utc>>,
    pub first_seen: DateTime<Utc>,
    pub last_seen: DateTime<Utc>,
    pub signal_at: DateTime<Utc>,
    pub peak_value: Option<f64>,
    pub last_value: Option<f64>,
    pub best_rank: Option<i32>,
    pub seen: i32,
    pub evidence: Option<Vec<u8>>,
    pub link_state: String,
    pub link_note: Option<String>,
    pub made_tag: Option<String>,
    pub attempts: i32,
}

const TREND_COLS: &str = "id, source, key, title, context, url, unit, started_at, first_seen, last_seen,
    signal_at, peak_value, last_value, best_rank, seen, evidence, link_state, link_note, made_tag, attempts";

pub async fn trend(pg: &PgPool, id: i64) -> anyhow::Result<Option<Trend>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {TREND_COLS} FROM community_culture_trends WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// Trends waiting for the model, first seen since `since`: the best placed
/// first, then the oldest; at most `limit`, each tried fewer than
/// `max_attempts` times.
pub async fn trends_to_link(
    pg: &PgPool,
    since: DateTime<Utc>,
    max_attempts: i32,
    limit: i64,
) -> anyhow::Result<Vec<Trend>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {TREND_COLS} FROM community_culture_trends
         WHERE link_state = 'pending' AND first_seen >= $1 AND attempts < $2
         ORDER BY best_rank NULLS LAST, first_seen, id LIMIT $3"
    )))
    .bind(since)
    .bind(max_attempts)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Trends still waiting that were first seen before `before`: skipped.
pub async fn skip_stale(pg: &PgPool, before: DateTime<Utc>) -> anyhow::Result<u64> {
    Ok(sqlx::query(
        "UPDATE community_culture_trends SET link_state = 'skipped', link_note = 'too old to link'
         WHERE link_state = 'pending' AND first_seen < $1",
    )
    .bind(before)
    .execute(pg)
    .await?
    .rows_affected())
}

/// The model's reading of a trend: its state, a note, the call, the tag it
/// made (if it made one).
pub async fn set_link(
    pg: &PgPool,
    id: i64,
    state: &str,
    note: Option<&str>,
    call: Option<i64>,
    made_tag: Option<&str>,
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_culture_trends SET link_state = $2, link_note = $3, link_call = $4,
             made_tag = coalesce($5, made_tag), linked_at = $6, attempts = attempts + 1
         WHERE id = $1",
    )
    .bind(id)
    .bind(state)
    .bind(note)
    .bind(call)
    .bind(made_tag)
    .bind(at)
    .execute(pg)
    .await?;
    Ok(())
}

/// One more try for trends the model's answer left out (failed after
/// `max_attempts`).
pub async fn try_again(pg: &PgPool, ids: &[i64], max_attempts: i32) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_culture_trends SET attempts = attempts + 1,
             link_state = CASE WHEN attempts + 1 >= $2 THEN 'failed' ELSE link_state END,
             link_note = CASE WHEN attempts + 1 >= $2 THEN 'the model left it out' ELSE link_note END
         WHERE id = ANY($1) AND link_state = 'pending'",
    )
    .bind(ids)
    .bind(max_attempts)
    .execute(pg)
    .await?;
    Ok(())
}

/// Trends the model has read since `since` (any outcome).
pub async fn links_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*)::int8 FROM community_culture_trends
         WHERE linked_at >= $1 AND link_state IN ('linked', 'none')",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}

/// Cultural tags the radar's linking made since `since`.
pub async fn made_tags_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*)::int8 FROM community_culture_trends WHERE made_tag IS NOT NULL AND linked_at >= $1",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}

/// Trends seen since `since` (the newest signal first), from `source` when
/// given; at most `limit`.
pub async fn trends_since(
    pg: &PgPool,
    since: DateTime<Utc>,
    source: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<Trend>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {TREND_COLS} FROM community_culture_trends
         WHERE last_seen >= $1 AND ($2::text IS NULL OR source = $2) AND hidden_by IS NULL
         ORDER BY signal_at DESC, best_rank NULLS LAST, id DESC LIMIT $3"
    )))
    .bind(since)
    .bind(source)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Trends linked to the tag `slug` (either layer) whose signal came from
/// `since` on, oldest first.
pub async fn tag_trends(
    pg: &PgPool,
    slug: &str,
    since: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<Trend>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {TREND_COLS} FROM community_culture_trends x
         WHERE x.signal_at >= $2 AND x.hidden_by IS NULL AND EXISTS (
             SELECT 1 FROM community_tag_links l
             WHERE l.kind = 'trend' AND l.ref = x.id::text AND l.slug = $1)
         ORDER BY x.signal_at, x.id LIMIT $3"
    )))
    .bind(slug)
    .bind(since)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A trend's signal as the lead work reads it: the cultural tag it was
/// linked to.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct TagSignal {
    pub slug: String,
    pub source: String,
    pub trend_id: i64,
    pub signal_at: DateTime<Utc>,
    pub title: String,
    pub url: Option<String>,
}

/// Every trend linked to an active cultural tag with its signal from
/// `since` on.
pub async fn culture_signals(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<Vec<TagSignal>> {
    Ok(sqlx::query_as(
        "SELECT l.slug, x.source, x.id AS trend_id, x.signal_at, x.title, x.url
         FROM community_culture_trends x
         JOIN community_tag_links l ON l.kind = 'trend' AND l.ref = x.id::text AND l.layer = 'culture'
         JOIN community_tags t ON t.slug = l.slug AND t.status = 'active' AND t.kind = 'culture'
         WHERE x.signal_at >= $1 AND x.hidden_by IS NULL
         ORDER BY l.slug, x.signal_at",
    )
    .bind(since)
    .fetch_all(pg)
    .await?)
}

// ---- series ----

/// One bucket of a tag's series.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct SeriesPoint {
    pub slug: String,
    pub source: String,
    pub at: DateTime<Utc>,
    pub value: f64,
    pub unit: String,
    pub span_s: i32,
    pub title: String,
    pub url: Option<String>,
    pub evidence: Option<Vec<u8>>,
}

/// Stores a series read (the newer value wins a bucket read twice).
#[allow(clippy::too_many_arguments)]
pub async fn put_series(
    pg: &PgPool,
    slug: &str,
    source: &str,
    points: &[(DateTime<Utc>, f64)],
    unit: &str,
    span_s: i32,
    title: &str,
    url: Option<&str>,
    evidence: Option<&[u8]>,
    read_at: DateTime<Utc>,
) -> anyhow::Result<usize> {
    if points.is_empty() {
        return Ok(0);
    }
    let ats: Vec<DateTime<Utc>> = points.iter().map(|p| p.0).collect();
    let values: Vec<f64> = points.iter().map(|p| p.1).collect();
    let n = sqlx::query(
        "INSERT INTO community_culture_series (slug, source, at, value, unit, span_s, title, url, evidence, read_at)
         SELECT $1, $2, a, v, $5, $6, $7, $8, $9, $10 FROM UNNEST($3::timestamptz[], $4::float8[]) AS p(a, v)
         ON CONFLICT (slug, source, at) DO UPDATE SET value = EXCLUDED.value, unit = EXCLUDED.unit,
             span_s = EXCLUDED.span_s, title = EXCLUDED.title, url = EXCLUDED.url,
             evidence = EXCLUDED.evidence, read_at = EXCLUDED.read_at",
    )
    .bind(slug)
    .bind(source)
    .bind(&ats)
    .bind(&values)
    .bind(unit)
    .bind(span_s)
    .bind(title)
    .bind(url)
    .bind(evidence)
    .bind(read_at)
    .execute(pg)
    .await?
    .rows_affected();
    Ok(n as usize)
}

/// A tag's series from `since` on, by source then time.
pub async fn series(
    pg: &PgPool,
    slug: &str,
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<SeriesPoint>> {
    Ok(sqlx::query_as(
        "SELECT slug, source, at, value, unit, span_s, title, url, evidence
         FROM community_culture_series WHERE slug = $1 AND at >= $2 ORDER BY source, at",
    )
    .bind(slug)
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// Every active cultural tag's series from `since` on.
pub async fn all_series(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<Vec<SeriesPoint>> {
    Ok(sqlx::query_as(
        "SELECT s.slug, s.source, s.at, s.value, s.unit, s.span_s, s.title, s.url, s.evidence
         FROM community_culture_series s
         JOIN community_tags t ON t.slug = s.slug AND t.status = 'active'
         WHERE s.at >= $1 ORDER BY s.slug, s.source, s.at",
    )
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// A cultural tag the series follow.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Tracked {
    pub slug: String,
    pub label: String,
    pub aliases: Vec<String>,
}

/// The cultural tags worth following outside (at most `limit`): those with
/// coins that started from `coins_since` or trends seen from
/// `trends_since`, the most taken part in first.
pub async fn tracked_tags(
    pg: &PgPool,
    coins_since: DateTime<Utc>,
    trends_since: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<Tracked>> {
    Ok(sqlx::query_as(
        "WITH c AS (
             SELECT l.slug, count(*) AS coins, coalesce(sum(n.organic_est), 0) AS buyers,
                    count(DISTINCT n.creator_key) AS creators
             FROM community_tag_links l JOIN narrative_coins n ON l.kind = 'coin' AND l.ref = n.mint
             WHERE l.layer = 'culture' AND n.started_at >= $1 GROUP BY l.slug
         ), t AS (
             SELECT l.slug, count(*) AS trends
             FROM community_tag_links l JOIN community_culture_trends x ON l.kind = 'trend' AND l.ref = x.id::text
             WHERE l.layer = 'culture' AND x.last_seen >= $2 GROUP BY l.slug
         )
         SELECT g.slug, g.label, g.aliases FROM community_tags g
         LEFT JOIN c ON c.slug = g.slug LEFT JOIN t ON t.slug = g.slug
         WHERE g.kind = 'culture' AND g.status = 'active' AND (c.slug IS NOT NULL OR t.slug IS NOT NULL)
         ORDER BY coalesce(c.creators, 0) + coalesce(c.buyers, 0) DESC, coalesce(c.coins, 0) DESC,
                  coalesce(t.trends, 0) DESC, g.slug
         LIMIT $3",
    )
    .bind(coins_since)
    .bind(trends_since)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A tag's Wikipedia article as found: (the article or none, how, when).
pub async fn article(
    pg: &PgPool,
    slug: &str,
) -> anyhow::Result<Option<(Option<String>, String, DateTime<Utc>)>> {
    Ok(sqlx::query_as(
        "SELECT article, found_by, at FROM community_culture_articles WHERE slug = $1",
    )
    .bind(slug)
    .fetch_optional(pg)
    .await?)
}

/// Records a tag's article. One a trend found is never replaced by a search.
pub async fn put_article(
    pg: &PgPool,
    slug: &str,
    article: Option<&str>,
    found_by: &str,
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_culture_articles (slug, article, found_by, at) VALUES ($1, $2, $3, $4)
         ON CONFLICT (slug) DO UPDATE SET article = EXCLUDED.article, found_by = EXCLUDED.found_by, at = EXCLUDED.at
         WHERE community_culture_articles.found_by <> 'trend' OR EXCLUDED.found_by = 'trend'",
    )
    .bind(slug)
    .bind(article)
    .bind(found_by)
    .bind(at)
    .execute(pg)
    .await?;
    Ok(())
}

// ---- the model's spend ----

pub async fn add_call(
    pg: &PgPool,
    kind: &str,
    r#ref: Option<&str>,
    call_id: Option<i64>,
    cost_usd: f64,
    at: DateTime<Utc>,
) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO community_culture_calls (at, kind, ref, call_id, cost_usd) VALUES ($1, $2, $3, $4, $5)
         RETURNING id",
    )
    .bind(at)
    .bind(kind)
    .bind(r#ref)
    .bind(call_id)
    .bind(cost_usd)
    .fetch_one(pg)
    .await?)
}

pub async fn set_call_cost(pg: &PgPool, id: i64, cost_usd: f64) -> anyhow::Result<()> {
    sqlx::query("UPDATE community_culture_calls SET cost_usd = $2 WHERE id = $1")
        .bind(id)
        .bind(cost_usd)
        .execute(pg)
        .await?;
    Ok(())
}

/// The radar's model spend since `since` (USD).
pub async fn spent_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<f64> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce(sum(cost_usd), 0)::float8 FROM community_culture_calls WHERE at >= $1",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}

/// Calls of `kind` since `since`.
pub async fn calls_since(pg: &PgPool, kind: &str, since: DateTime<Utc>) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*)::int8 FROM community_culture_calls WHERE kind = $1 AND at >= $2",
    )
    .bind(kind)
    .bind(since)
    .fetch_one(pg)
    .await?)
}

// ---- phenomena ----

#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct Phenomenon {
    pub slug: String,
    pub at: DateTime<Utc>,
    pub state: String,
    pub words: Option<String>,
    pub why_held: Option<String>,
    pub signals: i32,
    pub coins: i32,
    pub model: Option<String>,
    pub call_id: Option<i64>,
    pub input_hash: Option<Vec<u8>>,
}

pub async fn put_phenomenon(pg: &PgPool, p: &Phenomenon) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_culture_phenomena (slug, at, state, words, why_held, signals, coins, model, call_id, input_hash)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         ON CONFLICT (slug) DO UPDATE SET at = EXCLUDED.at, state = EXCLUDED.state, words = EXCLUDED.words,
             why_held = EXCLUDED.why_held, signals = EXCLUDED.signals, coins = EXCLUDED.coins,
             model = EXCLUDED.model, call_id = EXCLUDED.call_id, input_hash = EXCLUDED.input_hash",
    )
    .bind(&p.slug)
    .bind(p.at)
    .bind(&p.state)
    .bind(&p.words)
    .bind(&p.why_held)
    .bind(p.signals)
    .bind(p.coins)
    .bind(&p.model)
    .bind(p.call_id)
    .bind(&p.input_hash)
    .execute(pg)
    .await?;
    Ok(())
}

pub async fn phenomena(
    pg: &PgPool,
    slugs: &[String],
) -> anyhow::Result<HashMap<String, Phenomenon>> {
    // A hidden one reads as held (TM-81), so it is never shown and isn't
    // named again until it is due a rename (which stays hidden).
    let rows: Vec<Phenomenon> = sqlx::query_as(
        "SELECT slug, at,
                CASE WHEN hidden_by IS NULL THEN state ELSE 'held' END AS state,
                CASE WHEN hidden_by IS NULL THEN words END AS words,
                CASE WHEN hidden_by IS NULL THEN why_held ELSE 'hidden by the owner' END AS why_held,
                signals, coins, model, call_id, input_hash
         FROM community_culture_phenomena WHERE slug = ANY($1)",
    )
    .bind(slugs)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(|p| (p.slug.clone(), p)).collect())
}

/// A new cluster of coins: a cultural tag whose first coin came from
/// `since` on, with at least `min_coins` coins.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Cluster {
    pub slug: String,
    pub label: String,
    pub description: String,
    pub aliases: Vec<String>,
    pub parent: Option<String>,
    pub first_at: DateTime<Utc>,
    pub coins: i64,
    pub creators: i64,
    pub buyers: i64,
}

/// New clusters (see [`Cluster`]), the most taken part in first.
pub async fn new_clusters(
    pg: &PgPool,
    since: DateTime<Utc>,
    min_coins: i64,
    limit: i64,
) -> anyhow::Result<Vec<Cluster>> {
    Ok(sqlx::query_as(
        "WITH c AS (
             SELECT l.slug, min(n.started_at) AS first_at, count(*)::int8 AS coins,
                    count(DISTINCT n.creator_key)::int8 AS creators,
                    coalesce(sum(n.organic_est) FILTER (WHERE n.buyers_state IN ('done', 'partial')), 0)::int8 AS buyers
             FROM community_tag_links l JOIN narrative_coins n ON l.kind = 'coin' AND l.ref = n.mint
             WHERE l.layer = 'culture' GROUP BY l.slug
         )
         SELECT g.slug, g.label, g.description, g.aliases, g.parent, c.first_at, c.coins, c.creators, c.buyers
         FROM c JOIN community_tags g ON g.slug = c.slug AND g.status = 'active' AND g.kind = 'culture'
         WHERE c.first_at >= $1 AND c.coins >= $2
         ORDER BY c.creators + c.buyers DESC, c.coins DESC, g.slug LIMIT $3",
    )
    .bind(since)
    .bind(min_coins)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// What the phenomenon's model reads of a tag's coins: name, ticker and
/// the about line when it was shown (at most `limit`, oldest first).
pub async fn cluster_coins(
    pg: &PgPool,
    slug: &str,
    limit: i64,
) -> anyhow::Result<
    Vec<(
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        DateTime<Utc>,
    )>,
> {
    Ok(sqlx::query_as(
        "SELECT c.mint, coalesce(g.name, t.name) AS name, coalesce(g.symbol, t.symbol) AS symbol,
                CASE WHEN n.shown AND n.source <> 'ask' THEN n.about END AS about, c.started_at
         FROM community_tag_links l
         JOIN narrative_coins c ON l.kind = 'coin' AND l.ref = c.mint
         JOIN community_coin_narratives n ON n.mint = c.mint
         LEFT JOIN community_graduations g ON g.mint = c.mint
         LEFT JOIN tokens t ON t.mint = c.mint
         WHERE l.slug = $1 ORDER BY c.started_at LIMIT $2",
    )
    .bind(slug)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

// ---- coins for the order and the leads ----

/// A coin of a cultural tag, as the order and the leads read it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct LeadCoin {
    pub slug: String,
    pub mint: String,
    pub started_at: DateTime<Utc>,
    pub creator_key: Option<String>,
    pub organic_est: Option<i32>,
    pub buyers_state: String,
    pub at_1h: Option<String>,
    pub at_24h: Option<String>,
}

/// Every coin of an active cultural tag that started from `from` to `to`,
/// by tag then time.
pub async fn lead_coins(
    pg: &PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Vec<LeadCoin>> {
    Ok(sqlx::query_as(
        "SELECT l.slug, n.mint, n.started_at, n.creator_key, n.organic_est, n.buyers_state, n.at_1h, n.at_24h
         FROM community_tag_links l
         JOIN narrative_coins n ON l.kind = 'coin' AND l.ref = n.mint
         JOIN community_tags t ON t.slug = l.slug AND t.kind = 'culture' AND t.status = 'active'
         WHERE l.layer = 'culture' AND n.started_at >= $1 AND n.started_at < $2
         ORDER BY l.slug, n.started_at, n.mint",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?)
}

/// Hides (or shows again) a trend everywhere: lists, tag pages, the
/// radar's numbers (TM-81). Whether there was such a trend.
pub async fn hide_trend(pg: &PgPool, id: i64, by: Option<&str>) -> anyhow::Result<bool> {
    Ok(
        sqlx::query("UPDATE community_culture_trends SET hidden_by = $2 WHERE id = $1")
            .bind(id)
            .bind(by)
            .execute(pg)
            .await?
            .rows_affected()
            == 1,
    )
}

/// Hides (or shows again) a narrative's phenomenon line (TM-81).
pub async fn hide_phenomenon(pg: &PgPool, slug: &str, by: Option<&str>) -> anyhow::Result<bool> {
    Ok(
        sqlx::query("UPDATE community_culture_phenomena SET hidden_by = $2 WHERE slug = $1")
            .bind(slug)
            .bind(by)
            .execute(pg)
            .await?
            .rows_affected()
            == 1,
    )
}

/// When the radar first read anything successfully (TM-80: times before it
/// can't say which came first).
pub async fn radar_since(pg: &PgPool) -> anyhow::Result<Option<DateTime<Utc>>> {
    Ok(
        sqlx::query_scalar("SELECT min(at) FROM community_culture_reads WHERE ok")
            .fetch_one(pg)
            .await?,
    )
}

/// Each active cultural tag's first coin with real trading: (slug, mint,
/// when it started).
pub async fn first_coins(pg: &PgPool) -> anyhow::Result<Vec<(String, String, DateTime<Utc>)>> {
    Ok(sqlx::query_as(
        "SELECT DISTINCT ON (l.slug) l.slug, n.mint, n.started_at
         FROM community_tag_links l
         JOIN narrative_coins n ON l.kind = 'coin' AND l.ref = n.mint
         JOIN community_tags t ON t.slug = l.slug AND t.kind = 'culture' AND t.status = 'active'
         WHERE l.layer = 'culture'
         ORDER BY l.slug, n.started_at, n.mint",
    )
    .fetch_all(pg)
    .await?)
}

/// [`first_coins`] for one tag only (one tag's page reads just its own).
pub async fn first_coin(
    pg: &PgPool,
    slug: &str,
) -> anyhow::Result<Option<(String, String, DateTime<Utc>)>> {
    Ok(sqlx::query_as(
        "SELECT l.slug, n.mint, n.started_at
         FROM community_tag_links l
         JOIN narrative_coins n ON l.kind = 'coin' AND l.ref = n.mint
         JOIN community_tags t ON t.slug = l.slug AND t.kind = 'culture' AND t.status = 'active'
         WHERE l.layer = 'culture' AND l.slug = $1
         ORDER BY n.started_at, n.mint LIMIT 1",
    )
    .bind(slug)
    .fetch_optional(pg)
    .await?)
}

// ---- the order of events ----

#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct Order {
    pub slug: String,
    pub at: DateTime<Utc>,
    pub culture_at: Option<DateTime<Utc>>,
    pub culture_source: Option<String>,
    pub culture_title: Option<String>,
    pub culture_url: Option<String>,
    pub pump_at: Option<DateTime<Utc>>,
    pub pump_mint: Option<String>,
    pub lead_hours: Option<f64>,
    pub words: String,
}

pub async fn put_order(pg: &PgPool, o: &Order) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_culture_orders (slug, at, culture_at, culture_source, culture_title, culture_url,
             pump_at, pump_mint, lead_hours, words)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         ON CONFLICT (slug) DO UPDATE SET at = EXCLUDED.at, culture_at = EXCLUDED.culture_at,
             culture_source = EXCLUDED.culture_source, culture_title = EXCLUDED.culture_title,
             culture_url = EXCLUDED.culture_url, pump_at = EXCLUDED.pump_at, pump_mint = EXCLUDED.pump_mint,
             lead_hours = EXCLUDED.lead_hours, words = EXCLUDED.words",
    )
    .bind(&o.slug)
    .bind(o.at)
    .bind(o.culture_at)
    .bind(&o.culture_source)
    .bind(&o.culture_title)
    .bind(&o.culture_url)
    .bind(o.pump_at)
    .bind(&o.pump_mint)
    .bind(o.lead_hours)
    .bind(&o.words)
    .execute(pg)
    .await?;
    Ok(())
}

pub async fn orders(pg: &PgPool, slugs: &[String]) -> anyhow::Result<HashMap<String, Order>> {
    let rows: Vec<Order> = sqlx::query_as(
        "SELECT slug, at, culture_at, culture_source, culture_title, culture_url, pump_at, pump_mint,
                lead_hours, words
         FROM community_culture_orders WHERE slug = ANY($1)",
    )
    .bind(slugs)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(|o| (o.slug.clone(), o)).collect())
}

// ---- runs (which signals lead Pump) ----

#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Run {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub day: NaiveDate,
    pub window_days: i32,
    pub results: Value,
    pub memo_title: String,
    pub memo: String,
    pub ballot: Option<String>,
    pub evidence: Option<Vec<u8>>,
}

/// Stores the day's run (a second run the same day replaces it).
#[allow(clippy::too_many_arguments)]
pub async fn put_run(
    pg: &PgPool,
    at: DateTime<Utc>,
    window_days: i32,
    results: &Value,
    memo_title: &str,
    memo: &str,
    ballot: Option<&str>,
    evidence: Option<&[u8]>,
) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO community_culture_runs (at, day, window_days, results, memo_title, memo, ballot, evidence)
         VALUES ($1, ($1 AT TIME ZONE 'UTC')::date, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (day) DO UPDATE SET at = EXCLUDED.at, window_days = EXCLUDED.window_days,
             results = EXCLUDED.results, memo_title = EXCLUDED.memo_title, memo = EXCLUDED.memo,
             ballot = EXCLUDED.ballot, evidence = EXCLUDED.evidence
         RETURNING id",
    )
    .bind(at)
    .bind(window_days)
    .bind(results)
    .bind(memo_title)
    .bind(memo)
    .bind(ballot)
    .bind(evidence)
    .fetch_one(pg)
    .await?)
}

/// The newest runs first.
pub async fn runs(pg: &PgPool, limit: i64) -> anyhow::Result<Vec<Run>> {
    Ok(sqlx::query_as(
        "SELECT id, at, day, window_days, results, memo_title, memo, ballot, evidence
         FROM community_culture_runs ORDER BY day DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// [`runs`] without their `results` (null), which the memos never show
/// and which grow with every run.
pub async fn memo_runs(pg: &PgPool, limit: i64) -> anyhow::Result<Vec<Run>> {
    Ok(sqlx::query_as(
        "SELECT id, at, day, window_days, 'null'::jsonb AS results, memo_title, memo, ballot, evidence
         FROM community_culture_runs ORDER BY day DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

// ---- upkeep ----

/// Old reads, points and series dropped: reads and points after
/// `keep_days`, series after twice that. Trends stay (the leads read them).
pub async fn prune(pg: &PgPool, now: DateTime<Utc>, keep_days: i64) -> anyhow::Result<u64> {
    let cut = now - Duration::days(keep_days);
    let a = sqlx::query("DELETE FROM community_culture_reads WHERE at < $1")
        .bind(cut)
        .execute(pg)
        .await?
        .rows_affected();
    let b = sqlx::query("DELETE FROM community_culture_points WHERE at < $1")
        .bind(cut)
        .execute(pg)
        .await?
        .rows_affected();
    let c = sqlx::query("DELETE FROM community_culture_series WHERE at < $1")
        .bind(now - Duration::days(keep_days * 2))
        .execute(pg)
        .await?
        .rows_affected();
    Ok(a + b + c)
}
