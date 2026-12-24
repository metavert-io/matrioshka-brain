//! Community edition: narrative-level concentration (migration
//! 9034), over the ownership maps (`community_ownership`, migration 9033)
//! and the narratives' participation (migration 9017):
//!
//! - [`CoinFacts`]: each graduate's early facts from its maps
//!   ([`coins_due`], [`put_coin`], [`coins`]);
//! - [`NarrCoin`]: the narratives' coins in a window with their tags,
//!   creators and first-hour organic buyers ([`narrative_coins`]);
//! - wallets' first funders ([`funders_of`]) and how many wallets each
//!   funder funded ([`funded_counts`]);
//! - [`DayRow`]: each narrative's measures per UTC day ([`put_days`],
//!   [`days`], [`all_days`]);
//! - coordinated buying ([`record_campaign`], [`campaigns`],
//!   [`remove_campaign`]);
//! - the weekly salts of the pseudonymous labels ([`salt`]).

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

/// A graduate's early facts as stored.
#[derive(Clone, Debug, Default, PartialEq, sqlx::FromRow)]
pub struct CoinFacts {
    pub mint: String,
    pub pool: Option<String>,
    pub graduated_at: Option<DateTime<Utc>>,
    pub grad_slot: Option<i64>,
    pub creator: Option<String>,
    pub launch_service: bool,
    pub early_stage: Option<String>,
    pub doc_early: Option<i64>,
    pub doc_1h: Option<i64>,
    pub doc_6h: Option<i64>,
    pub doc_latest: i64,
    pub early: Value,
    pub groups: Value,
    pub services: Vec<String>,
    pub largest: Option<Value>,
}

const COIN_COLS: &str = "mint, pool, graduated_at, grad_slot, creator, launch_service, early_stage,
    doc_early, doc_1h, doc_6h, doc_latest, early, groups, services, largest";

/// Coins whose ownership maps changed since their facts were made (or that
/// have none yet), with a map built since `since`: (mint, its latest map's
/// id), oldest first, at most `limit`.
pub async fn coins_due(
    pg: &PgPool,
    since: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<(String, i64)>> {
    Ok(sqlx::query_as(
        "SELECT d.mint, max(d.id) AS latest FROM community_ownership_docs d
         LEFT JOIN community_breadth_coins b ON b.mint = d.mint
         WHERE d.built_at >= $1
         GROUP BY d.mint, b.doc_latest
         HAVING b.doc_latest IS NULL OR max(d.id) > b.doc_latest
         ORDER BY min(d.built_at) LIMIT $2",
    )
    .bind(since)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A graduate's graduation: (pool, slot, time).
pub async fn graduation(
    pg: &PgPool,
    mint: &str,
) -> anyhow::Result<Option<(String, i64, DateTime<Utc>)>> {
    Ok(sqlx::query_as(
        "SELECT pool, slot, graduated_at FROM community_graduations WHERE mint = $1
         ORDER BY graduated_at LIMIT 1",
    )
    .bind(mint)
    .fetch_optional(pg)
    .await?)
}

/// Stores (or replaces) a coin's facts.
pub async fn put_coin(pg: &PgPool, f: &CoinFacts) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_breadth_coins
             (mint, pool, graduated_at, grad_slot, creator, launch_service, early_stage, doc_early,
              doc_1h, doc_6h, doc_latest, early, groups, services, largest, at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, now())
         ON CONFLICT (mint) DO UPDATE SET pool = EXCLUDED.pool, graduated_at = EXCLUDED.graduated_at,
             grad_slot = EXCLUDED.grad_slot, creator = EXCLUDED.creator,
             launch_service = EXCLUDED.launch_service, early_stage = EXCLUDED.early_stage,
             doc_early = EXCLUDED.doc_early, doc_1h = EXCLUDED.doc_1h, doc_6h = EXCLUDED.doc_6h,
             doc_latest = EXCLUDED.doc_latest, early = EXCLUDED.early, groups = EXCLUDED.groups,
             services = EXCLUDED.services, largest = EXCLUDED.largest, at = now()",
    )
    .bind(&f.mint)
    .bind(&f.pool)
    .bind(f.graduated_at)
    .bind(f.grad_slot)
    .bind(&f.creator)
    .bind(f.launch_service)
    .bind(&f.early_stage)
    .bind(f.doc_early)
    .bind(f.doc_1h)
    .bind(f.doc_6h)
    .bind(f.doc_latest)
    .bind(&f.early)
    .bind(&f.groups)
    .bind(&f.services)
    .bind(&f.largest)
    .execute(pg)
    .await?;
    Ok(())
}

/// The facts of `mints` that have them.
pub async fn coins(pg: &PgPool, mints: &[String]) -> anyhow::Result<Vec<CoinFacts>> {
    let mut out = vec![];
    for chunk in mints.chunks(2000) {
        let rows: Vec<CoinFacts> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COIN_COLS} FROM community_breadth_coins WHERE mint = ANY($1)"
        )))
        .bind(chunk)
        .fetch_all(pg)
        .await?;
        out.extend(rows);
    }
    Ok(out)
}

/// A narratives' coin in a window: when it started, its tags (every active
/// layer), its creator (by funder when known, as participation counts
/// creators), whether its buyers were read and its first-hour organic
/// buyers (the wallets read, and the estimate), and its graduation.
#[derive(Clone, Debug, Default, PartialEq, sqlx::FromRow)]
pub struct NarrCoin {
    pub mint: String,
    pub pool: Option<String>,
    pub started_at: DateTime<Utc>,
    pub graduated: bool,
    pub creator_key: Option<String>,
    pub buyers_state: String,
    pub organic_est: Option<i32>,
    pub organic_wallets: Vec<String>,
    pub slugs: Vec<String>,
    pub graduated_at: Option<DateTime<Utc>>,
    pub grad_slot: Option<i64>,
    pub symbol: Option<String>,
}

/// The narratives' coins that started in `[from, to)` with at least one
/// tag, oldest first (`narrative_coins`, as `stats_window` counts them).
pub async fn narrative_coins(
    pg: &PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Vec<NarrCoin>> {
    Ok(sqlx::query_as(
        "SELECT n.mint, n.pool, n.started_at, n.graduated, n.creator_key, n.buyers_state,
                n.organic_est, n.organic_wallets,
                array_agg(DISTINCT l.slug ORDER BY l.slug) AS slugs,
                g.graduated_at, g.slot AS grad_slot, g.symbol
         FROM narrative_coins n
         JOIN community_tag_links l ON l.kind = 'coin' AND l.ref = n.mint
         LEFT JOIN LATERAL (SELECT graduated_at, slot, symbol FROM community_graduations x
                            WHERE x.mint = n.mint ORDER BY graduated_at LIMIT 1) g ON true
         WHERE n.started_at >= $1 AND n.started_at < $2
         GROUP BY n.mint, n.pool, n.started_at, n.graduated, n.creator_key, n.buyers_state,
                  n.organic_est, n.organic_wallets, g.graduated_at, g.slot, g.symbol
         ORDER BY n.started_at, n.mint",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?)
}

/// A wallet's known first funder: (wallet, funder, when).
pub type FunderRow = (String, String, Option<DateTime<Utc>>);

/// The known first funders of `wallets`.
pub async fn funders_of(pg: &PgPool, wallets: &[String]) -> anyhow::Result<Vec<FunderRow>> {
    let mut out = vec![];
    for chunk in wallets.chunks(5000) {
        let rows: Vec<FunderRow> = sqlx::query_as(
            "SELECT wallet, funder, funded_at FROM community_ownership_funders
             WHERE wallet = ANY($1) AND state = 'known' AND funder IS NOT NULL",
        )
        .bind(chunk)
        .fetch_all(pg)
        .await?;
        out.extend(rows);
    }
    Ok(out)
}

/// How many wallets each of `funders` first funded (of those the brain
/// read).
pub async fn funded_counts(
    pg: &PgPool,
    funders: &[String],
) -> anyhow::Result<HashMap<String, i64>> {
    let mut out = HashMap::new();
    for chunk in funders.chunks(5000) {
        let rows: Vec<(String, i64)> = sqlx::query_as(
            "SELECT funder, count(*) FROM community_ownership_funders
             WHERE funder = ANY($1) AND state = 'known' GROUP BY funder",
        )
        .bind(chunk)
        .fetch_all(pg)
        .await?;
        out.extend(rows);
    }
    Ok(out)
}

// ---- days ----

/// A narrative's measures on one UTC day.
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct DayRow {
    pub slug: String,
    pub day: NaiveDate,
    pub coins: i32,
    pub coins_read: i32,
    pub coins_mapped: i32,
    pub buys: i32,
    pub entities: i32,
    pub wallets: i32,
    pub nakamoto: Option<i32>,
    pub top1_pct: Option<f64>,
    pub top5_pct: Option<f64>,
    pub effective: Option<f64>,
    pub people: i32,
    pub people_entities: i32,
    pub self_linked: i32,
    pub self_mapped: i32,
    pub cohorts: Value,
}

const DAY_COLS: &str = "slug, day, coins, coins_read, coins_mapped, buys, entities, wallets,
    nakamoto, top1_pct, top5_pct, effective, people, people_entities, self_linked, self_mapped,
    cohorts";

/// Stores (or replaces) days' rows.
pub async fn put_days(pg: &PgPool, rows: &[DayRow]) -> anyhow::Result<()> {
    let mut tx = pg.begin().await?;
    for r in rows {
        sqlx::query(
            "INSERT INTO community_breadth_days
                 (slug, day, coins, coins_read, coins_mapped, buys, entities, wallets, nakamoto,
                  top1_pct, top5_pct, effective, people, people_entities, self_linked, self_mapped,
                  cohorts, at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, now())
             ON CONFLICT (slug, day) DO UPDATE SET coins = EXCLUDED.coins,
                 coins_read = EXCLUDED.coins_read, coins_mapped = EXCLUDED.coins_mapped,
                 buys = EXCLUDED.buys, entities = EXCLUDED.entities, wallets = EXCLUDED.wallets,
                 nakamoto = EXCLUDED.nakamoto, top1_pct = EXCLUDED.top1_pct,
                 top5_pct = EXCLUDED.top5_pct, effective = EXCLUDED.effective,
                 people = EXCLUDED.people, people_entities = EXCLUDED.people_entities,
                 self_linked = EXCLUDED.self_linked, self_mapped = EXCLUDED.self_mapped,
                 cohorts = EXCLUDED.cohorts, at = now()",
        )
        .bind(&r.slug)
        .bind(r.day)
        .bind(r.coins)
        .bind(r.coins_read)
        .bind(r.coins_mapped)
        .bind(r.buys)
        .bind(r.entities)
        .bind(r.wallets)
        .bind(r.nakamoto)
        .bind(r.top1_pct)
        .bind(r.top5_pct)
        .bind(r.effective)
        .bind(r.people)
        .bind(r.people_entities)
        .bind(r.self_linked)
        .bind(r.self_mapped)
        .bind(&r.cohorts)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// A narrative's days from `from` to `to` (inclusive), oldest first.
pub async fn days(
    pg: &PgPool,
    slug: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> anyhow::Result<Vec<DayRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {DAY_COLS} FROM community_breadth_days WHERE slug = $1 AND day BETWEEN $2 AND $3
         ORDER BY day"
    )))
    .bind(slug)
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?)
}

/// Every narrative's days from `from` to `to` (inclusive), by slug then day.
pub async fn all_days(pg: &PgPool, from: NaiveDate, to: NaiveDate) -> anyhow::Result<Vec<DayRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {DAY_COLS} FROM community_breadth_days WHERE day BETWEEN $1 AND $2 ORDER BY slug, day"
    )))
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?)
}

// ---- coordinated buying ----

/// An alert's wallets kept at most (as salted hashes), the newest first:
/// the one cap for what a run hands over and what a row keeps.
pub const MEMBERS_KEPT: usize = 2000;

/// A campaign to record.
#[derive(Clone, Debug, PartialEq)]
pub struct NewCampaign {
    pub slug: String,
    /// The week it is recorded under (its first buy's).
    pub week: NaiveDate,
    pub entity: String,
    /// The entity's wallets as that week's salted hashes.
    pub members: Vec<String>,
    pub label: String,
    pub coins: i32,
    pub span_s: i32,
    pub first_at: DateTime<Utc>,
    pub last_at: DateTime<Utc>,
    pub mints: Vec<String>,
    pub at: DateTime<Utc>,
    pub words: String,
    pub facts: Value,
}

/// A campaign as stored, with its tag's label and colour.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Campaign {
    pub id: i64,
    pub slug: String,
    pub week: NaiveDate,
    pub label: String,
    pub coins: i32,
    pub span_s: i32,
    pub first_at: DateTime<Utc>,
    pub last_at: DateTime<Utc>,
    pub mints: Vec<String>,
    pub day: NaiveDate,
    pub at: DateTime<Utc>,
    pub words: String,
    pub facts: Value,
    pub removed_at: Option<DateTime<Utc>>,
    pub tag_label: String,
    pub parent: Option<String>,
    pub color: Option<String>,
}

/// What recording a campaign came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Recorded {
    New(i64),
    /// This entity's campaign in this narrative this week is recorded
    /// (its coins and span are brought up to date).
    Already(i64),
    /// The day's campaigns are made.
    Capped,
}

/// Records a campaign unless the narrative has this entity's that week:
/// the same entity hash, or any of its wallets' hashes in an earlier
/// alert's (new maps may have joined more wallets to the entity and changed
/// its key); then that alert's numbers, wallets and label are brought up to
/// date (one pseudonym per entity and week: the page's), never its day or
/// words; its wallets are deduplicated and the newest [`MEMBERS_KEPT`]
/// kept, so the ones a run just joined always match the next run. Else
/// recorded unless the UTC day has `per_day` already (one at a time: an
/// advisory lock).
pub async fn record_campaign(
    pg: &PgPool,
    c: &NewCampaign,
    per_day: i64,
) -> anyhow::Result<Recorded> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_narrative_campaigns'))")
        .execute(&mut *tx)
        .await?;
    let members: &[String] = &c.members[..c.members.len().min(MEMBERS_KEPT)];
    let had: Option<i64> = sqlx::query_scalar(
        "UPDATE community_narrative_campaigns
            SET coins = greatest(coins, $4), span_s = CASE WHEN $4 > coins THEN $5 ELSE span_s END,
                first_at = least(first_at, $6), last_at = greatest(last_at, $7),
                mints = CASE WHEN $4 > coins THEN $8 ELSE mints END,
                label = $10, facts = jsonb_set(facts, '{label}', to_jsonb($10::text)),
                members = (SELECT coalesce(array_agg(m ORDER BY i), '{}') FROM
                           (SELECT m, min(i) AS i
                            FROM unnest($9::text[] || members) WITH ORDINALITY AS u(m, i)
                            GROUP BY m ORDER BY min(i) LIMIT $11) k)
          WHERE id = (SELECT id FROM community_narrative_campaigns
                      WHERE slug = $1 AND week = $2 AND (entity = $3 OR members && $9::text[])
                      ORDER BY id LIMIT 1)
          RETURNING id",
    )
    .bind(&c.slug)
    .bind(c.week)
    .bind(&c.entity)
    .bind(c.coins)
    .bind(c.span_s)
    .bind(c.first_at)
    .bind(c.last_at)
    .bind(&c.mints)
    .bind(members)
    .bind(&c.label)
    .bind(MEMBERS_KEPT as i64)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(id) = had {
        tx.commit().await?;
        return Ok(Recorded::Already(id));
    }
    let day = c.at.date_naive();
    let today: i64 =
        sqlx::query_scalar("SELECT count(*) FROM community_narrative_campaigns WHERE day = $1")
            .bind(day)
            .fetch_one(&mut *tx)
            .await?;
    if today >= per_day {
        return Ok(Recorded::Capped);
    }
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO community_narrative_campaigns
             (slug, week, entity, label, coins, span_s, first_at, last_at, mints, day, at, words, facts,
              members)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) RETURNING id",
    )
    .bind(&c.slug)
    .bind(c.week)
    .bind(&c.entity)
    .bind(&c.label)
    .bind(c.coins)
    .bind(c.span_s)
    .bind(c.first_at)
    .bind(c.last_at)
    .bind(&c.mints)
    .bind(day)
    .bind(c.at)
    .bind(&c.words)
    .bind(&c.facts)
    .bind(members)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Recorded::New(id))
}

const CAMPAIGN_COLS: &str = "c.id, c.slug, c.week, c.label, c.coins, c.span_s, c.first_at,
    c.last_at, c.mints, c.day, c.at, c.words, c.facts, c.removed_at, t.label AS tag_label, t.parent,
    coalesce(t.color, p.color) AS color";

/// Campaigns from `since`, newest first, one narrative's or all; taken-down
/// ones and those of tags not shown only when `all`.
pub async fn campaigns(
    pg: &PgPool,
    slug: Option<&str>,
    since: DateTime<Utc>,
    all: bool,
    limit: i64,
) -> anyhow::Result<Vec<Campaign>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CAMPAIGN_COLS} FROM community_narrative_campaigns c
         JOIN community_tags t ON t.slug = c.slug
         LEFT JOIN community_tags p ON p.slug = t.parent
         WHERE c.at >= $1 AND ($2::text IS NULL OR c.slug = $2)
           AND ($3 OR (c.removed_at IS NULL AND t.status NOT IN ('retired', 'pending', 'merged')))
         ORDER BY c.at DESC, c.id DESC LIMIT $4"
    )))
    .bind(since)
    .bind(slug)
    .bind(all)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Takes a campaign down (kept, marked): whether it was up.
pub async fn remove_campaign(pg: &PgPool, id: i64, at: DateTime<Utc>) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "UPDATE community_narrative_campaigns SET removed_at = $2 WHERE id = $1 AND removed_at IS NULL",
    )
    .bind(id)
    .bind(at)
    .execute(pg)
    .await?
    .rows_affected()
        > 0)
}

// ---- weekly salts ----

/// The salt of the ISO week starting `week` (a Monday): `fresh` (32 random
/// bytes the caller made) when the week has none yet, else the one kept.
pub async fn salt(pg: &PgPool, week: NaiveDate, fresh: [u8; 32]) -> anyhow::Result<[u8; 32]> {
    sqlx::query(
        "INSERT INTO community_breadth_salts (week, salt) VALUES ($1, $2) ON CONFLICT (week) DO NOTHING",
    )
    .bind(week)
    .bind(fresh.as_slice())
    .execute(pg)
    .await?;
    let v: Vec<u8> = sqlx::query_scalar("SELECT salt FROM community_breadth_salts WHERE week = $1")
        .bind(week)
        .fetch_one(pg)
        .await?;
    v.try_into()
        .map_err(|_| anyhow::anyhow!("a weekly salt isn't 32 bytes"))
}

/// Deletes salts of weeks before `before`, days' rows before `days_before`,
/// and coins' facts made before `coins_before`.
pub async fn prune(
    pg: &PgPool,
    before: NaiveDate,
    days_before: NaiveDate,
    coins_before: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM community_breadth_salts WHERE week < $1")
        .bind(before)
        .execute(pg)
        .await?;
    sqlx::query("DELETE FROM community_breadth_days WHERE day < $1")
        .bind(days_before)
        .execute(pg)
        .await?;
    sqlx::query("DELETE FROM community_breadth_coins WHERE at < $1")
        .bind(coins_before)
        .execute(pg)
        .await?;
    Ok(())
}
