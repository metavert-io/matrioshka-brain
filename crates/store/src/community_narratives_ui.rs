//! Community edition: the narratives' surfaces (migration 9021). Reads on
//! the narratives core's tables
//! (`community_narratives`) that the surfaces need, and the emerging-trend
//! alerts:
//!
//! - [`tags_by_address`]: the tags of items named by a pool or a mint (the
//!   Brain Cam, Ask's evidence, share cards, the developer API), keyed by
//!   the address asked;
//! - [`find_tag`]: a tag by its slug, label or one of its aliases ("Tell me
//!   about #pope-leo", "Pope Leo", "Leo XIV"), a merged tag followed to the
//!   tag it went into;
//! - [`tagged_after`]: coins read since a cursor (the developers' feed's
//!   `tags` events);
//! - [`record_alert`], [`alerts_since`], [`remove_alert`]: the
//!   emerging-trend alerts; [`watched_in`]: watched coins in a tag (their
//!   watchers' inboxes get the alert).

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

pub use crate::community_narratives::TagRef;

/// Whose words a tag's description and other names are: `(description,
/// aliases)` true when a person wrote them (a seeded or owner-made tag, or
/// the owner edited that field), false when the model did (SEC-G2: model
/// prose never goes back into Ask's tool-using model).
pub async fn owner_words(pg: &PgPool, slug: &str) -> anyhow::Result<(bool, bool)> {
    Ok(sqlx::query_as::<_, (bool, bool)>(
        "SELECT t.proposed_by <> 'model' OR EXISTS (SELECT 1 FROM community_tag_events e
                    WHERE e.slug = t.slug AND e.actor = 'owner' AND e.detail ? 'description'),
                t.proposed_by <> 'model' OR EXISTS (SELECT 1 FROM community_tag_events e
                    WHERE e.slug = t.slug AND e.actor = 'owner' AND e.detail ? 'aliases')
         FROM community_tags t WHERE t.slug = $1",
    )
    .bind(slug)
    .fetch_optional(pg)
    .await?
    .unwrap_or((false, false)))
}

/// The tags of each address in `addrs` (a coin's mint, or its pool: the
/// narrative's pool or its graduation's), big narrative first; active tags
/// only. Addresses without tags are absent from the map.
pub async fn tags_by_address(
    pg: &PgPool,
    addrs: &[String],
) -> anyhow::Result<HashMap<String, Vec<TagRef>>> {
    if addrs.is_empty() {
        return Ok(HashMap::new());
    }
    #[derive(sqlx::FromRow)]
    struct Row {
        addr: String,
        #[sqlx(flatten)]
        tag: TagRef,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "WITH a AS (SELECT DISTINCT unnest($1::text[]) AS addr),
         m AS (
             SELECT a.addr, coalesce(
                 (SELECT n.mint FROM community_coin_narratives n WHERE n.mint = a.addr),
                 (SELECT n.mint FROM community_coin_narratives n WHERE n.pool = a.addr LIMIT 1),
                 (SELECT g.mint FROM community_graduations g WHERE g.pool = a.addr),
                 a.addr) AS mint
             FROM a
         )
         SELECT m.addr, t.slug, t.label, t.parent, coalesce(t.color, p.color) AS color, l.layer
         FROM m
         JOIN community_tag_links l ON l.kind = 'coin' AND l.ref = m.mint
         JOIN community_tags t ON t.slug = l.slug
         LEFT JOIN community_tags p ON p.slug = t.parent
         WHERE t.status = 'active'
         ORDER BY m.addr, l.layer",
    )
    .bind(addrs)
    .fetch_all(pg)
    .await?;
    let mut out: HashMap<String, Vec<TagRef>> = HashMap::new();
    for r in rows {
        out.entry(r.addr).or_default().push(r.tag);
    }
    for v in out.values_mut() {
        v.sort_by_key(|t| (t.layer != "big") as u8);
    }
    Ok(out)
}

/// The tag `q` names: its slug (a leading `#` allowed), its label or one of
/// its aliases (case and spacing aside); a merged tag followed (up to a few
/// steps) to the tag it went into. Active tags win over merged ones;
/// retired tags are never found.
pub async fn find_tag(pg: &PgPool, q: &str) -> anyhow::Result<Option<String>> {
    let q = q.trim().trim_start_matches('#').trim();
    if q.is_empty() || q.chars().count() > 60 {
        return Ok(None);
    }
    let norm = q.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut found: Option<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT slug, status, merged_into FROM community_tags
         WHERE status IN ('active', 'merged')
           AND (slug = lower($1) OR lower(label) = lower($1)
                OR EXISTS (SELECT 1 FROM unnest(aliases) a WHERE lower(a) = lower($1))
                OR slug = lower(regexp_replace($1, '[^A-Za-z0-9]+', '-', 'g')))
         ORDER BY (status = 'active') DESC, (slug = lower($1)) DESC, slug
         LIMIT 1",
    )
    .bind(&norm)
    .fetch_optional(pg)
    .await?;
    for _ in 0..5 {
        match found {
            Some((slug, status, _)) if status == "active" => return Ok(Some(slug)),
            Some((_, _, Some(into))) => {
                found = sqlx::query_as(
                    "SELECT slug, status, merged_into FROM community_tags WHERE slug = $1 AND status IN ('active', 'merged')",
                )
                .bind(&into)
                .fetch_optional(pg)
                .await?;
            }
            _ => return Ok(None),
        }
    }
    Ok(None)
}

/// A coin read since the feed's cursor.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Tagged {
    pub mint: String,
    pub pool: Option<String>,
    pub at: DateTime<Utc>,
    pub symbol: Option<String>,
    /// What it is about, only when the line passed its checks (never for a
    /// coin Ask fetched: those show only on the coin's own page).
    pub about: Option<String>,
    pub claims_software: Option<bool>,
}

/// Coins read (state `done`) after `(at, mint)`, oldest first, at most
/// `limit`.
pub async fn tagged_after(
    pg: &PgPool,
    at: DateTime<Utc>,
    mint: &str,
    limit: i64,
) -> anyhow::Result<Vec<Tagged>> {
    Ok(sqlx::query_as(
        "SELECT n.mint, coalesce(n.pool, g.pool) AS pool, n.at, coalesce(g.symbol, t.symbol) AS symbol,
                CASE WHEN n.shown AND n.source <> 'ask' THEN n.about END AS about, n.claims_software
         FROM community_coin_narratives n
         LEFT JOIN community_graduations g ON g.mint = n.mint
         LEFT JOIN tokens t ON t.mint = n.mint
         WHERE n.state = 'done' AND (n.at, n.mint) > ($1, $2)
         ORDER BY n.at, n.mint LIMIT $3",
    )
    .bind(at)
    .bind(mint)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// The newest reading's place (`at`, mint), where the feed starts.
pub async fn latest_tagged(pg: &PgPool) -> anyhow::Result<Option<(DateTime<Utc>, String)>> {
    Ok(sqlx::query_as(
        "SELECT at, mint FROM community_coin_narratives WHERE state = 'done' ORDER BY at DESC, mint DESC LIMIT 1",
    )
    .fetch_optional(pg)
    .await?)
}

// ---- emerging-trend alerts ----

/// An alert to record.
#[derive(Clone, Debug, PartialEq)]
pub struct NewNarrativeAlert {
    pub slug: String,
    pub kind: String,
    pub at: DateTime<Utc>,
    pub words: String,
    pub facts: Value,
}

/// An alert as stored, with its tag's label and colour.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct NarrativeAlert {
    pub id: i64,
    pub slug: String,
    pub kind: String,
    pub day: NaiveDate,
    pub at: DateTime<Utc>,
    pub words: String,
    pub facts: Value,
    pub removed_at: Option<DateTime<Utc>>,
    pub label: String,
    pub parent: Option<String>,
    pub color: Option<String>,
}

/// What recording an alert came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Recorded {
    New(i64),
    /// The tag has had this alert already.
    Already,
    /// The day's alerts are made.
    Capped,
}

/// Records an alert unless the tag had one of its kind, or the UTC day has
/// `per_day` already (one at a time: an advisory lock).
pub async fn record_alert(
    pg: &PgPool,
    a: &NewNarrativeAlert,
    per_day: i64,
) -> anyhow::Result<Recorded> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_narrative_alerts'))")
        .execute(&mut *tx)
        .await?;
    let had: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM community_narrative_alerts WHERE slug = $1 AND kind = $2)",
    )
    .bind(&a.slug)
    .bind(&a.kind)
    .fetch_one(&mut *tx)
    .await?;
    if had {
        return Ok(Recorded::Already);
    }
    let day = a.at.date_naive();
    let today: i64 =
        sqlx::query_scalar("SELECT count(*) FROM community_narrative_alerts WHERE day = $1")
            .bind(day)
            .fetch_one(&mut *tx)
            .await?;
    if today >= per_day {
        return Ok(Recorded::Capped);
    }
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO community_narrative_alerts (slug, kind, day, at, words, facts)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(&a.slug)
    .bind(&a.kind)
    .bind(day)
    .bind(a.at)
    .bind(&a.words)
    .bind(&a.facts)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Recorded::New(id))
}

const ALERT_COLS: &str =
    "a.id, a.slug, a.kind, a.day, a.at, a.words, a.facts, a.removed_at, t.label, t.parent,
    coalesce(t.color, p.color) AS color";

/// Alerts from `since`, newest first (taken-down ones only when `all`);
/// their tag's current label and colour (a retired or pending tag's alerts
/// left out unless `all`).
pub async fn alerts_since(
    pg: &PgPool,
    since: DateTime<Utc>,
    all: bool,
    limit: i64,
) -> anyhow::Result<Vec<NarrativeAlert>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ALERT_COLS} FROM community_narrative_alerts a
         JOIN community_tags t ON t.slug = a.slug
         LEFT JOIN community_tags p ON p.slug = t.parent
         WHERE a.at >= $1 AND ($2 OR (a.removed_at IS NULL AND t.status NOT IN ('retired', 'pending')))
         ORDER BY a.at DESC, a.id DESC LIMIT $3"
    )))
    .bind(since)
    .bind(all)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A UTC day's public alerts of `kind`, newest first, at most `limit` (the
/// day bounded before the limit, so later days' alerts never crowd it out).
pub async fn alerts_on(
    pg: &PgPool,
    day: chrono::NaiveDate,
    kind: &str,
    limit: i64,
) -> anyhow::Result<Vec<NarrativeAlert>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ALERT_COLS} FROM community_narrative_alerts a
         JOIN community_tags t ON t.slug = a.slug
         LEFT JOIN community_tags p ON p.slug = t.parent
         WHERE a.day = $1 AND a.kind = $2
           AND a.removed_at IS NULL AND t.status NOT IN ('retired', 'pending')
         ORDER BY a.at DESC, a.id DESC LIMIT $3"
    )))
    .bind(day)
    .bind(kind)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Takes an alert down (it stays in the table, marked): whether it was up.
pub async fn remove_alert(pg: &PgPool, id: i64, at: DateTime<Utc>) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "UPDATE community_narrative_alerts SET removed_at = $2 WHERE id = $1 AND removed_at IS NULL",
    )
    .bind(id)
    .bind(at)
    .execute(pg)
    .await?
    .rows_affected()
        > 0)
}

/// The watched coins tagged with `slug` (each pool once): (pool, mint,
/// symbol as a watchlist stored it).
pub async fn watched_in(
    pg: &PgPool,
    slug: &str,
) -> anyhow::Result<Vec<(String, String, Option<String>)>> {
    Ok(sqlx::query_as(
        "SELECT DISTINCT ON (w.pool) w.pool, w.mint, w.symbol FROM community_watchlist w
         JOIN community_tag_links l ON l.kind = 'coin' AND l.ref = w.mint
         WHERE l.slug = $1
         ORDER BY w.pool, w.symbol NULLS LAST",
    )
    .bind(slug)
    .fetch_all(pg)
    .await?)
}

/// The mint an address names: a coin read for its narrative (by its mint or
/// pool), else a graduate's (by its pool or mint).
pub async fn mint_of(pg: &PgPool, addr: &str) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT mint FROM (
             SELECT mint, 0 AS o FROM community_coin_narratives WHERE mint = $1 OR pool = $1
             UNION ALL
             SELECT mint, 1 AS o FROM community_graduations WHERE pool = $1 OR mint = $1
         ) x ORDER BY o LIMIT 1",
    )
    .bind(addr)
    .fetch_optional(pg)
    .await?)
}

/// A coin's symbol and its graduate pool, as the brain stored them (the
/// graduation's first, else the token's).
pub async fn coin_of(pg: &PgPool, mint: &str) -> anyhow::Result<(Option<String>, Option<String>)> {
    let r: Option<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT coalesce(g.symbol, t.symbol) AS symbol, g.pool
         FROM (SELECT $1::text AS mint) m
         LEFT JOIN community_graduations g ON g.mint = m.mint
         LEFT JOIN tokens t ON t.mint = m.mint
         LIMIT 1",
    )
    .bind(mint)
    .fetch_optional(pg)
    .await?;
    Ok(r.unwrap_or((None, None)))
}
