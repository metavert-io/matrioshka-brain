//! Community edition: narratives (migration 9017). What the the surfaces stream and
//! later ones build on:
//!
//! - Tags: [`Tag`] rows ([`tags`], [`tag`], [`insert_tag`], [`edit_tag`],
//!   [`merge_tag`], [`retire_tag`], [`restore_tag`]; model-made tags start
//!   `pending`, hidden until [`accept_tag`] or [`show_carried`], migration
//!   9023; the owner's lock, [`lock_tag`], [`locked_tags`], migration
//!   9024), their links to coins
//!   and anything else ([`set_links`], [`tag_refs`]: the item → its tags
//!   read every card needs), the model's merge proposals and the history.
//! - Coins: what each coin with real trading is about
//!   ([`CoinNarrative`], [`put_coin`], [`coin`], [`to_read`]) and the
//!   narratives' model spend ([`add_call`], [`spent_since`]).
//! - Participation: [`Participation`] per coin ([`put_creators`],
//!   [`put_buyers`], [`buyers_due`]), the `narrative_stats` view per tag per
//!   day ([`stats_days`]) and over a window ([`stats_window`]).
//! - The market's sectors ([`put_sectors`], [`sector_points`]) and the life
//!   cycles ([`put_stage`], [`stages`], [`latest_stages`]).
//! - Outside reads counted per day and kind ([`outside_spend`],
//!   [`fetch_spend`]).

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgPool;

// ---- tags ----

/// A tag as stored (see migrations 9017 and 9023). `status`: `active`
/// (public), `pending` (made by the model, waiting for the owner or for
/// enough creators: hidden everywhere but the owner's page), `merged`,
/// `retired`.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Tag {
    pub slug: String,
    pub kind: String,
    pub label: String,
    pub description: String,
    pub aliases: Vec<String>,
    pub parent: Option<String>,
    pub status: String,
    pub merged_into: Option<String>,
    /// A big narrative's own colour; a cultural tag's is its parent's
    /// (filled in by [`tags`] and [`tag`]).
    pub color: Option<String>,
    pub sort: i32,
    pub proposed_by: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Tag {
    /// The tag JSON shape every surface uses: `{"slug","label","parent","color"}`.
    pub fn json(&self) -> Value {
        json!({"slug": self.slug, "label": self.label, "parent": self.parent, "color": self.color})
    }
}

const TAG_COLS: &str = "t.slug, t.kind, t.label, t.description, t.aliases, t.parent, t.status,
    t.merged_into, coalesce(t.color, p.color) AS color, t.sort, t.proposed_by, t.created_at, t.updated_at";

/// Every tag (active only unless `all`: public surfaces read only active
/// ones), big narratives first by their order, then cultural tags by label.
pub async fn tags(pg: &PgPool, all: bool) -> anyhow::Result<Vec<Tag>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {TAG_COLS} FROM community_tags t LEFT JOIN community_tags p ON p.slug = t.parent
         WHERE $1 OR t.status = 'active'
         ORDER BY t.kind = 'culture', t.sort, lower(t.label)"
    )))
    .bind(all)
    .fetch_all(pg)
    .await?)
}

/// One tag by its slug, whatever its status.
pub async fn tag(pg: &PgPool, slug: &str) -> anyhow::Result<Option<Tag>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {TAG_COLS} FROM community_tags t LEFT JOIN community_tags p ON p.slug = t.parent
         WHERE t.slug = $1"
    )))
    .bind(slug)
    .fetch_optional(pg)
    .await?)
}

/// A tag to add.
#[derive(Clone, Debug)]
pub struct NewTag<'a> {
    pub slug: &'a str,
    pub kind: &'a str,
    pub label: &'a str,
    pub description: &'a str,
    pub aliases: &'a [String],
    pub parent: Option<&'a str>,
    pub color: Option<&'a str>,
    pub sort: i32,
    pub proposed_by: &'a str,
    /// `active`, or `pending` for a tag the model made (hidden until the
    /// owner accepts it or enough creators carry it).
    pub status: &'a str,
}

/// Adds a tag; false when its slug or (active or pending) label is taken.
pub async fn insert_tag(pg: &PgPool, t: &NewTag<'_>, by: &str) -> anyhow::Result<bool> {
    let mut tx = pg.begin().await?;
    let n = sqlx::query(
        "INSERT INTO community_tags (slug, kind, label, description, aliases, parent, color, sort, proposed_by, status)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) ON CONFLICT DO NOTHING",
    )
    .bind(t.slug)
    .bind(t.kind)
    .bind(t.label)
    .bind(t.description)
    .bind(t.aliases)
    .bind(t.parent)
    .bind(t.color)
    .bind(t.sort)
    .bind(t.proposed_by)
    .bind(t.status)
    .execute(&mut *tx)
    .await;
    let n = match n {
        Ok(r) => r.rows_affected(),
        // The label's unique index (another tag took it first).
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => 0,
        Err(e) => return Err(e.into()),
    };
    if n == 1 {
        event(
            &mut tx,
            t.slug,
            "created",
            json!({"label": t.label, "parent": t.parent, "status": t.status}),
            by,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(n == 1)
}

async fn event(
    tx: &mut sqlx::PgConnection,
    slug: &str,
    action: &str,
    detail: Value,
    by: &str,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_tag_events (slug, action, detail, actor) VALUES ($1, $2, $3, $4)",
    )
    .bind(slug)
    .bind(action)
    .bind(detail)
    .bind(by)
    .execute(tx)
    .await?;
    Ok(())
}

/// What an edit changes (`None`: left as it is).
#[derive(Clone, Debug, Default)]
pub struct TagEdit {
    pub label: Option<String>,
    pub description: Option<String>,
    pub aliases: Option<Vec<String>>,
    /// A cultural tag's big narrative.
    pub parent: Option<String>,
    /// A big narrative's colour.
    pub color: Option<String>,
}

/// Why a tag change didn't happen.
#[derive(Clone, Debug, PartialEq)]
pub enum TagRefusal {
    NotFound,
    /// Merged or retired: restore it first (or edit the tag it went into).
    NotActive,
    LabelTaken,
    /// The change doesn't fit the tag (a parent for a big narrative, a
    /// merge of big narratives, a parent that isn't an active big one).
    Invalid(String),
}

/// Edits an active (or pending) tag's label, description, aliases, parent
/// or colour.
pub async fn edit_tag(
    pg: &PgPool,
    slug: &str,
    e: &TagEdit,
    by: &str,
) -> anyhow::Result<Result<Tag, TagRefusal>> {
    let Some(t) = tag(pg, slug).await? else {
        return Ok(Err(TagRefusal::NotFound));
    };
    if t.status != "active" && t.status != "pending" {
        return Ok(Err(TagRefusal::NotActive));
    }
    if e.parent.is_some() && t.kind == "big" {
        return Ok(Err(TagRefusal::Invalid(
            "a big narrative has no parent".into(),
        )));
    }
    if e.color.is_some() && t.kind == "culture" {
        return Ok(Err(TagRefusal::Invalid(
            "a cultural tag takes its big narrative's colour".into(),
        )));
    }
    if let Some(p) = &e.parent {
        let ok = tag(pg, p)
            .await?
            .is_some_and(|p| p.kind == "big" && p.status == "active");
        if !ok {
            return Ok(Err(TagRefusal::Invalid(format!(
                "{p} isn't an active big narrative"
            ))));
        }
    }
    let mut tx = pg.begin().await?;
    let r = sqlx::query(
        "UPDATE community_tags SET
             label = coalesce($2, label), description = coalesce($3, description),
             aliases = coalesce($4, aliases), parent = coalesce($5, parent),
             color = coalesce($6, color), updated_at = now()
         WHERE slug = $1 AND status IN ('active', 'pending')",
    )
    .bind(slug)
    .bind(&e.label)
    .bind(&e.description)
    .bind(&e.aliases)
    .bind(&e.parent)
    .bind(&e.color)
    .execute(&mut *tx)
    .await;
    match r {
        Ok(_) => {}
        Err(sqlx::Error::Database(d)) if d.is_unique_violation() => {
            return Ok(Err(TagRefusal::LabelTaken));
        }
        Err(e) => return Err(e.into()),
    }
    let mut detail = json!({});
    if let Some(l) = &e.label {
        detail["label"] = json!({"from": t.label, "to": l});
    }
    if let Some(d) = &e.description {
        detail["description"] = json!({"from": t.description, "to": d});
    }
    if let Some(a) = &e.aliases {
        detail["aliases"] = json!({"from": t.aliases, "to": a});
    }
    if let Some(p) = &e.parent {
        detail["parent"] = json!({"from": t.parent, "to": p});
    }
    if let Some(c) = &e.color {
        detail["color"] = json!({"from": t.color, "to": c});
    }
    event(&mut tx, slug, "edited", detail, by).await?;
    tx.commit().await?;
    Ok(tag(pg, slug).await?.ok_or(TagRefusal::NotFound))
}

/// Merges cultural tag `from` into `into` (both active or pending, cultural,
/// not the same; a public tag never goes into a pending one): `from` becomes merged (its label and aliases join `into`'s
/// aliases), every link moves to `into` (an item linked to both keeps one),
/// tags merged into `from` before now point at `into`, and open proposals
/// naming `from` go stale. One transaction.
pub async fn merge_tag(
    pg: &PgPool,
    from: &str,
    into: &str,
    by: &str,
) -> anyhow::Result<Result<Tag, TagRefusal>> {
    if from == into {
        return Ok(Err(TagRefusal::Invalid(
            "a tag can't be merged into itself".into(),
        )));
    }
    let mut tx = pg.begin().await?;
    let rows: Vec<(String, String, String, String, Vec<String>)> = sqlx::query_as(
        "SELECT slug, kind, status, label, aliases FROM community_tags
         WHERE slug = $1 OR slug = $2 FOR UPDATE",
    )
    .bind(from)
    .bind(into)
    .fetch_all(&mut *tx)
    .await?;
    let get = |s: &str| rows.iter().find(|r| r.0 == s).cloned();
    let (Some(f), Some(i)) = (get(from), get(into)) else {
        return Ok(Err(TagRefusal::NotFound));
    };
    let live = |s: &str| s == "active" || s == "pending";
    if !live(&f.2) || !live(&i.2) || (f.2 == "active" && i.2 == "pending") {
        return Ok(Err(TagRefusal::NotActive));
    }
    if f.1 != "culture" || i.1 != "culture" {
        return Ok(Err(TagRefusal::Invalid(
            "only cultural tags merge; big narratives are edited".into(),
        )));
    }
    let mut aliases = i.4.clone();
    for a in std::iter::once(f.3.clone()).chain(f.4.iter().cloned()) {
        if !aliases.iter().any(|x| x.eq_ignore_ascii_case(&a)) && !a.eq_ignore_ascii_case(&i.3) {
            aliases.push(a);
        }
    }
    aliases.truncate(30);
    sqlx::query("UPDATE community_tags SET aliases = $2, updated_at = now() WHERE slug = $1")
        .bind(into)
        .bind(&aliases)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE community_tags SET status = 'merged', merged_into = $2, updated_at = now() WHERE slug = $1",
    )
    .bind(from)
    .bind(into)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE community_tags SET merged_into = $2 WHERE merged_into = $1 AND slug <> $2")
        .bind(from)
        .bind(into)
        .execute(&mut *tx)
        .await?;
    // Items linked to both keep `into`'s link; the rest move.
    sqlx::query(
        "DELETE FROM community_tag_links a USING community_tag_links b
         WHERE a.slug = $1 AND b.slug = $2 AND a.kind = b.kind AND a.ref = b.ref",
    )
    .bind(from)
    .bind(into)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE community_tag_links SET slug = $2 WHERE slug = $1")
        .bind(from)
        .bind(into)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE community_tag_proposals SET state = CASE WHEN from_slug = $1 AND into_slug = $2 THEN 'accepted' ELSE 'stale' END,
             decided_at = now()
         WHERE state = 'open' AND (from_slug = $1 OR into_slug = $1)",
    )
    .bind(from)
    .bind(into)
    .execute(&mut *tx)
    .await?;
    event(&mut tx, from, "merged", json!({"into": into}), by).await?;
    event(&mut tx, into, "absorbed", json!({"from": from}), by).await?;
    tx.commit().await?;
    Ok(tag(pg, into).await?.ok_or(TagRefusal::NotFound))
}

/// The tags the owner locked (TM-70): the model adds nothing to them.
pub async fn locked_tags(pg: &PgPool) -> anyhow::Result<std::collections::HashSet<String>> {
    Ok(sqlx::query_scalar::<_, String>(
        "SELECT slug FROM community_tags WHERE locked_by IS NOT NULL",
    )
    .fetch_all(pg)
    .await?
    .into_iter()
    .collect())
}

/// Locks (`by`) or unlocks (`None`) a tag. Whether there was such a tag.
pub async fn lock_tag(pg: &PgPool, slug: &str, by: Option<&str>) -> anyhow::Result<bool> {
    Ok(
        sqlx::query("UPDATE community_tags SET locked_by = $2 WHERE slug = $1")
            .bind(slug)
            .bind(by)
            .execute(pg)
            .await?
            .rows_affected()
            == 1,
    )
}

/// Retires an active (or pending) cultural tag: no longer given to coins or
/// shown; its links stay (restoring it brings them back). Big narratives
/// aren't retired.
pub async fn retire_tag(
    pg: &PgPool,
    slug: &str,
    by: &str,
) -> anyhow::Result<Result<Tag, TagRefusal>> {
    set_status(pg, slug, &["active", "pending"], "retired", "retired", by).await
}

/// Restores a retired tag (a merged one stays merged).
pub async fn restore_tag(
    pg: &PgPool,
    slug: &str,
    by: &str,
) -> anyhow::Result<Result<Tag, TagRefusal>> {
    set_status(pg, slug, &["retired"], "active", "restored", by).await
}

/// Accepts a pending tag (one the model made): it shows from now on, on
/// every surface that shows tags.
pub async fn accept_tag(
    pg: &PgPool,
    slug: &str,
    by: &str,
) -> anyhow::Result<Result<Tag, TagRefusal>> {
    set_status(pg, slug, &["pending"], "active", "accepted", by).await
}

async fn set_status(
    pg: &PgPool,
    slug: &str,
    from: &[&str],
    to: &str,
    action: &str,
    by: &str,
) -> anyhow::Result<Result<Tag, TagRefusal>> {
    let Some(t) = tag(pg, slug).await? else {
        return Ok(Err(TagRefusal::NotFound));
    };
    if t.kind == "big" {
        return Ok(Err(TagRefusal::Invalid(
            "big narratives aren't retired; edit them instead".into(),
        )));
    }
    if !from.contains(&t.status.as_str()) {
        return Ok(Err(TagRefusal::NotActive));
    }
    let mut tx = pg.begin().await?;
    let r = sqlx::query(
        "UPDATE community_tags SET status = $3, updated_at = now() WHERE slug = $1 AND status = $2",
    )
    .bind(slug)
    .bind(&t.status)
    .bind(to)
    .execute(&mut *tx)
    .await;
    match r {
        Ok(_) => {}
        Err(sqlx::Error::Database(d)) if d.is_unique_violation() => {
            return Ok(Err(TagRefusal::LabelTaken));
        }
        Err(e) => return Err(e.into()),
    }
    if to == "retired" {
        sqlx::query(
            "UPDATE community_tag_proposals SET state = 'stale', decided_at = now()
             WHERE state = 'open' AND (from_slug = $1 OR into_slug = $1)",
        )
        .bind(slug)
        .execute(&mut *tx)
        .await?;
    }
    event(&mut tx, slug, action, json!({"from": t.status}), by).await?;
    tx.commit().await?;
    Ok(tag(pg, slug).await?.ok_or(TagRefusal::NotFound))
}

/// What counts as real participation for showing a pending tag: coins
/// carrying it (as their cultural tag) whose first-hour buyers were read
/// and had organic buyers, by distinct creator (the creator's funder when
/// known, so one funder's creators count once).
const CARRIERS: &str = "SELECT l.slug, count(DISTINCT n.creator_key)::int8 AS creators
     FROM community_tag_links l
     JOIN narrative_coins n ON l.kind = 'coin' AND l.ref = n.mint
     WHERE l.layer = 'culture' AND n.creator_key IS NOT NULL
       AND n.buyers_state IN ('done', 'partial') AND coalesce(n.organic_est, 0) > 0
     GROUP BY l.slug";

/// Distinct creators of coins with organic buyers carrying each cultural
/// tag (see [`CARRIERS`]), for the owner's review.
pub async fn tag_creators(pg: &PgPool) -> anyhow::Result<HashMap<String, i64>> {
    let rows: Vec<(String, i64)> = sqlx::query_as(CARRIERS).fetch_all(pg).await?;
    Ok(rows.into_iter().collect())
}

/// Shows the pending tags that coins from at least `min_creators` distinct
/// creators with organic buyers carry (see [`CARRIERS`]); `min_creators`
/// below 1 shows none (only the owner then). Each one shown and how many
/// creators carried it.
pub async fn show_carried(pg: &PgPool, min_creators: i64) -> anyhow::Result<Vec<(String, i64)>> {
    if min_creators < 1 {
        return Ok(vec![]);
    }
    let mut tx = pg.begin().await?;
    let shown: Vec<(String, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "WITH c AS ({CARRIERS})
         UPDATE community_tags t SET status = 'active', updated_at = now()
         FROM c WHERE t.slug = c.slug AND t.status = 'pending' AND c.creators >= $1
         RETURNING t.slug, c.creators"
    )))
    .bind(min_creators)
    .fetch_all(&mut *tx)
    .await?;
    for (slug, n) in &shown {
        event(
            &mut tx,
            slug,
            "shown",
            json!({"from": "pending", "creators": n}),
            "brain",
        )
        .await?;
    }
    tx.commit().await?;
    Ok(shown)
}

/// Cultural tags the model added since `since` (for the day's cap).
pub async fn model_tags_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM community_tags WHERE proposed_by = 'model' AND created_at >= $1",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}

/// A tag's history, newest first.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct TagEvent {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub slug: String,
    pub action: String,
    pub detail: Value,
    pub actor: String,
}

pub async fn tag_events(
    pg: &PgPool,
    slug: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<TagEvent>> {
    Ok(sqlx::query_as(
        "SELECT id, at, slug, action, detail, actor FROM community_tag_events
         WHERE $1::text IS NULL OR slug = $1 ORDER BY at DESC, id DESC LIMIT $2",
    )
    .bind(slug)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

// ---- links ----

/// Links an item (`kind`, `ref`) to its big narrative and, when there is
/// one, its cultural tag (replacing what it had).
pub async fn set_links(
    pg: &PgPool,
    kind: &str,
    item: &str,
    big: &str,
    culture: Option<&str>,
) -> anyhow::Result<()> {
    let mut tx = pg.begin().await?;
    sqlx::query("DELETE FROM community_tag_links WHERE kind = $1 AND ref = $2")
        .bind(kind)
        .bind(item)
        .execute(&mut *tx)
        .await?;
    for (layer, slug) in [("big", Some(big)), ("culture", culture)] {
        let Some(slug) = slug else { continue };
        sqlx::query(
            "INSERT INTO community_tag_links (kind, ref, layer, slug) VALUES ($1, $2, $3, $4)",
        )
        .bind(kind)
        .bind(item)
        .bind(layer)
        .bind(slug)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// A tag as an item carries it: the tag JSON shape plus its layer.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct TagRef {
    pub slug: String,
    pub label: String,
    pub parent: Option<String>,
    pub color: Option<String>,
    /// `big` or `culture`.
    pub layer: String,
}

impl TagRef {
    /// `{"slug","label","parent","color"}`.
    pub fn json(&self) -> Value {
        json!({"slug": self.slug, "label": self.label, "parent": self.parent, "color": self.color})
    }
}

/// The tags of each item of `kind` among `refs` (a coin's mint), big
/// narrative first, then the cultural tag; retired tags left out. Items
/// without tags are absent from the map.
pub async fn tag_refs(
    pg: &PgPool,
    kind: &str,
    refs: &[String],
) -> anyhow::Result<HashMap<String, Vec<TagRef>>> {
    #[derive(sqlx::FromRow)]
    struct Row {
        item: String,
        #[sqlx(flatten)]
        tag: TagRef,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT l.ref AS item, t.slug, t.label, t.parent, coalesce(t.color, p.color) AS color, l.layer
             FROM community_tag_links l
             JOIN community_tags t ON t.slug = l.slug
             LEFT JOIN community_tags p ON p.slug = t.parent
             WHERE l.kind = $1 AND l.ref = ANY($2) AND t.status = 'active'
             ORDER BY l.ref, l.layer",
    )
    .bind(kind)
    .bind(refs)
    .fetch_all(pg)
    .await?;
    let mut out: HashMap<String, Vec<TagRef>> = HashMap::new();
    for r in rows {
        out.entry(r.item).or_default().push(r.tag);
    }
    Ok(out)
}

// ---- proposals ----

#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Proposal {
    pub id: i64,
    pub from_slug: String,
    pub into_slug: String,
    pub why: String,
    pub state: String,
    pub proposed_at: DateTime<Utc>,
    pub decided_at: Option<DateTime<Utc>>,
}

/// Records a proposed merge (once per pair, ever); true when new.
pub async fn add_proposal(
    pg: &PgPool,
    from: &str,
    into: &str,
    why: &str,
    call_id: Option<i64>,
) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "INSERT INTO community_tag_proposals (from_slug, into_slug, why, call_id)
         SELECT $1, $2, $3, $4
         WHERE NOT EXISTS (SELECT 1 FROM community_tag_proposals
                           WHERE (from_slug = $1 AND into_slug = $2) OR (from_slug = $2 AND into_slug = $1))
         ON CONFLICT DO NOTHING",
    )
    .bind(from)
    .bind(into)
    .bind(why)
    .bind(call_id)
    .execute(pg)
    .await?
    .rows_affected()
        == 1)
}

/// Proposals in `state` (`None`: every one), newest first.
pub async fn proposals(
    pg: &PgPool,
    state: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<Proposal>> {
    Ok(sqlx::query_as(
        "SELECT id, from_slug, into_slug, why, state, proposed_at, decided_at
         FROM community_tag_proposals WHERE $1::text IS NULL OR state = $1
         ORDER BY proposed_at DESC, id DESC LIMIT $2",
    )
    .bind(state)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

pub async fn proposal(pg: &PgPool, id: i64) -> anyhow::Result<Option<Proposal>> {
    Ok(sqlx::query_as(
        "SELECT id, from_slug, into_slug, why, state, proposed_at, decided_at
         FROM community_tag_proposals WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// Dismisses an open proposal; false when it wasn't open.
pub async fn dismiss_proposal(pg: &PgPool, id: i64, by: &str) -> anyhow::Result<bool> {
    let mut tx = pg.begin().await?;
    let row: Option<(String, String)> = sqlx::query_as(
        "UPDATE community_tag_proposals SET state = 'dismissed', decided_at = now()
         WHERE id = $1 AND state = 'open' RETURNING from_slug, into_slug",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((f, i)) = &row {
        event(
            &mut tx,
            f,
            "merge_dismissed",
            json!({"into": i, "proposal": id}),
            by,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(row.is_some())
}

// ---- what each coin is about ----

/// A coin waiting to be read: a graduate, or a coin Ask fetched with a pool.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct ToRead {
    pub mint: String,
    pub pool: String,
    pub source: String,
    pub started_at: DateTime<Utc>,
    pub symbol: Option<String>,
    pub name: Option<String>,
    /// The mint account's stored answer (a graduate's), for its metadata
    /// link.
    pub mint_evidence: Option<Vec<u8>>,
    pub token_program: Option<String>,
    /// CoinGecko's image for a fetched coin.
    pub image_url: Option<String>,
    /// Earlier attempts (a failed row is tried again).
    pub attempts: i32,
}

/// Coins with real trading that started since `since` and have no reading
/// yet (or a failed one tried fewer than `max_attempts` times, last more
/// than an hour before `now`), newest first; pools in `exclude` left out.
pub async fn to_read(
    pg: &PgPool,
    since: DateTime<Utc>,
    now: DateTime<Utc>,
    exclude: &[String],
    max_attempts: i32,
    limit: i64,
) -> anyhow::Result<Vec<ToRead>> {
    Ok(sqlx::query_as(
        "WITH a AS (
             SELECT DISTINCT ON (p.base_mint) p.base_mint AS mint, a.pool,
                    coalesce(a.ready_at, a.requested_at) AS started_at,
                    coalesce(t.symbol, a.symbol) AS symbol, t.name, t.image_url
             FROM community_ask_acquisitions a
             JOIN pools p ON p.address = a.pool
             LEFT JOIN tokens t ON t.mint = p.base_mint
             WHERE a.state = 'ready' AND a.pool IS NOT NULL AND coalesce(a.ready_at, a.requested_at) >= $1
               AND NOT (a.pool = ANY($3))
               AND NOT EXISTS (SELECT 1 FROM community_graduations g2 WHERE g2.mint = p.base_mint)
             ORDER BY p.base_mint, coalesce(a.ready_at, a.requested_at)
         ), c AS (
             SELECT g.mint, g.pool, 'graduation'::text AS source, g.graduated_at AS started_at,
                    g.symbol, g.name, g.mint_evidence, g.mint_facts->>'token_program' AS token_program,
                    NULL::text AS image_url
             FROM community_graduations g
             WHERE g.graduated_at >= $1 AND g.quote_raw > 0 AND NOT (g.pool = ANY($3))
             UNION ALL
             SELECT a.mint, a.pool, 'ask', a.started_at, a.symbol, a.name, NULL::bytea, NULL::text, a.image_url
             FROM a
         )
         SELECT c.mint, c.pool, c.source, c.started_at, c.symbol, c.name, c.mint_evidence,
                c.token_program, c.image_url, coalesce(n.attempts, 0) AS attempts
         FROM c LEFT JOIN community_coin_narratives n ON n.mint = c.mint
         WHERE n.mint IS NULL
            OR (n.state = 'failed' AND n.attempts < $4 AND n.at < $2 - interval '1 hour')
         ORDER BY c.started_at DESC LIMIT $5",
    )
    .bind(since)
    .bind(now)
    .bind(exclude)
    .bind(max_attempts)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A coin's reading as stored.
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct CoinNarrative {
    pub mint: String,
    pub pool: Option<String>,
    pub source: String,
    pub started_at: DateTime<Utc>,
    pub state: String,
    pub about: Option<String>,
    pub shown: bool,
    pub why_held: Option<String>,
    pub big_said: Option<String>,
    pub culture_said: Option<String>,
    pub culture_new: Option<bool>,
    pub claims_software: Option<bool>,
    pub confidence: Option<String>,
    pub model: Option<String>,
    pub call_id: Option<i64>,
    pub input_hash: Option<Vec<u8>>,
    pub metadata_hash: Option<Vec<u8>>,
    pub image_hash: Option<Vec<u8>>,
    pub image_note: Option<String>,
    pub attempts: i32,
    pub error: Option<String>,
    pub at: DateTime<Utc>,
}

/// Stores a coin's reading (a later attempt replaces a failed one; a done
/// one is never replaced, so it returns false).
pub async fn put_coin(pg: &PgPool, n: &CoinNarrative) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "INSERT INTO community_coin_narratives
             (mint, pool, source, started_at, state, about, shown, why_held, big_said, culture_said,
              culture_new, claims_software, confidence, model, call_id, input_hash, metadata_hash,
              image_hash, image_note, attempts, error, at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, 1, $20, $21)
         ON CONFLICT (mint) DO UPDATE SET
             pool = excluded.pool, state = excluded.state, about = excluded.about, shown = excluded.shown,
             why_held = excluded.why_held, big_said = excluded.big_said, culture_said = excluded.culture_said,
             culture_new = excluded.culture_new, claims_software = excluded.claims_software,
             confidence = excluded.confidence, model = excluded.model, call_id = excluded.call_id,
             input_hash = excluded.input_hash, metadata_hash = excluded.metadata_hash,
             image_hash = excluded.image_hash, image_note = excluded.image_note,
             attempts = community_coin_narratives.attempts + 1, error = excluded.error, at = excluded.at
         WHERE community_coin_narratives.state = 'failed'",
    )
    .bind(&n.mint)
    .bind(&n.pool)
    .bind(&n.source)
    .bind(n.started_at)
    .bind(&n.state)
    .bind(&n.about)
    .bind(n.shown)
    .bind(&n.why_held)
    .bind(&n.big_said)
    .bind(&n.culture_said)
    .bind(n.culture_new)
    .bind(n.claims_software)
    .bind(&n.confidence)
    .bind(&n.model)
    .bind(n.call_id)
    .bind(&n.input_hash)
    .bind(&n.metadata_hash)
    .bind(&n.image_hash)
    .bind(&n.image_note)
    .bind(&n.error)
    .bind(n.at)
    .execute(pg)
    .await?
    .rows_affected()
        == 1)
}

const COIN_COLS: &str = "mint, pool, source, started_at, state, about, shown, why_held, big_said,
    culture_said, culture_new, claims_software, confidence, model, call_id, input_hash, metadata_hash,
    image_hash, image_note, attempts, error, at";

pub async fn coin(pg: &PgPool, mint: &str) -> anyhow::Result<Option<CoinNarrative>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COIN_COLS} FROM community_coin_narratives WHERE mint = $1"
    )))
    .bind(mint)
    .fetch_optional(pg)
    .await?)
}

/// The readings of several coins (by mint).
pub async fn coins(pg: &PgPool, mints: &[String]) -> anyhow::Result<Vec<CoinNarrative>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COIN_COLS} FROM community_coin_narratives WHERE mint = ANY($1)"
    )))
    .bind(mints)
    .fetch_all(pg)
    .await?)
}

/// Readings made since `since` (done, failed or skipped; each attempt of a
/// failed one counts once more), for the day's cap.
pub async fn read_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM community_narrative_calls WHERE kind = 'distill' AND at >= $1",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}

/// Records a narratives model call and what it cost.
pub async fn add_call(
    pg: &PgPool,
    kind: &str,
    item: Option<&str>,
    call_id: Option<i64>,
    cost_usd: f64,
    at: DateTime<Utc>,
) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO community_narrative_calls (at, kind, ref, call_id, cost_usd)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(at)
    .bind(kind)
    .bind(item)
    .bind(call_id)
    .bind(cost_usd)
    .fetch_one(pg)
    .await?)
}

/// Sets a recorded call's cost once it is known.
pub async fn set_call_cost(pg: &PgPool, id: i64, cost_usd: f64) -> anyhow::Result<()> {
    sqlx::query("UPDATE community_narrative_calls SET cost_usd = $2 WHERE id = $1")
        .bind(id)
        .bind(cost_usd)
        .execute(pg)
        .await?;
    Ok(())
}

/// The narratives' model spend since `since` (USD); the owner's look-back
/// (kind `backfill`, its own budget) left out.
pub async fn spent_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<f64> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce(sum(cost_usd), 0)::float8 FROM community_narrative_calls
         WHERE at >= $1 AND kind <> 'backfill'",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}

// ---- outside reads ----

/// Takes `n` from today's reads of `kind` (at most `cap` a day): the day's
/// count after, or `None` at the cap (nothing taken).
pub async fn outside_spend(
    pg: &PgPool,
    day: NaiveDate,
    kind: &str,
    n: i64,
    cap: i64,
) -> anyhow::Result<Option<i64>> {
    sqlx::query(
        "INSERT INTO community_outside_reads (day, kind, n) VALUES ($1, $2, 0) ON CONFLICT DO NOTHING",
    )
    .bind(day)
    .bind(kind)
    .execute(pg)
    .await?;
    Ok(sqlx::query_scalar(
        "UPDATE community_outside_reads SET n = n + $3
         WHERE day = $1 AND kind = $2 AND n + $3 <= $4 RETURNING n::int8",
    )
    .bind(day)
    .bind(kind)
    .bind(n as i32)
    .bind(cap)
    .fetch_optional(pg)
    .await?)
}

/// [`outside_spend`] of one fetch.
pub async fn fetch_spend(
    pg: &PgPool,
    day: NaiveDate,
    kind: &str,
    cap: i64,
) -> anyhow::Result<Option<i64>> {
    outside_spend(pg, day, kind, 1, cap).await
}

/// Today's count of `kind`.
pub async fn outside_count(pg: &PgPool, day: NaiveDate, kind: &str) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT n::int8 FROM community_outside_reads WHERE day = $1 AND kind = $2",
    )
    .bind(day)
    .bind(kind)
    .fetch_optional(pg)
    .await?
    .unwrap_or(0))
}

// ---- participation ----

/// A coin's participation as stored.
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct Participation {
    pub mint: String,
    pub pool: String,
    pub creator: Option<String>,
    pub creator_funder: Option<String>,
    pub funder_read: bool,
    pub buyers_state: String,
    pub trades_1h: Option<i32>,
    pub tx_read: Option<i32>,
    pub buyers: Option<i32>,
    pub snipers: Option<i32>,
    pub clustered: Option<i32>,
    pub split: Option<i32>,
    pub organic: Option<i32>,
    pub organic_est: Option<i32>,
    pub exact: Option<bool>,
    pub organic_wallets: Vec<String>,
    pub note: Option<String>,
    pub reads: i32,
    pub evidence: Value,
    pub at: DateTime<Utc>,
}

pub async fn participation(pg: &PgPool, mint: &str) -> anyhow::Result<Option<Participation>> {
    Ok(sqlx::query_as(
        "SELECT mint, pool, creator, creator_funder, funder_read, buyers_state, trades_1h, tx_read,
                buyers, snipers, clustered, split, organic, organic_est, exact, organic_wallets, note,
                reads, evidence, at
         FROM community_coin_participation WHERE mint = $1",
    )
    .bind(mint)
    .fetch_optional(pg)
    .await?)
}

/// Read coins whose creator isn't known yet (no participation row), newest
/// first: (mint, pool).
pub async fn creators_due(pg: &PgPool, limit: i64) -> anyhow::Result<Vec<(String, String)>> {
    Ok(sqlx::query_as(
        "SELECT n.mint, coalesce(n.pool, '') FROM community_coin_narratives n
         LEFT JOIN community_coin_participation p ON p.mint = n.mint
         WHERE n.state = 'done' AND n.pool IS NOT NULL AND p.mint IS NULL
         ORDER BY n.started_at DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Stores coins' creators as read (`None`: the curve had none to read);
/// each coin's row made if missing.
pub async fn put_creators(
    pg: &PgPool,
    rows: &[(String, String, Option<String>)],
    evidence: &Value,
) -> anyhow::Result<()> {
    for (mint, pool, creator) in rows {
        sqlx::query(
            "INSERT INTO community_coin_participation (mint, pool, creator, evidence)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (mint) DO UPDATE SET creator = coalesce(excluded.creator, community_coin_participation.creator)",
        )
        .bind(mint)
        .bind(pool)
        .bind(creator)
        .bind(evidence)
        .execute(pg)
        .await?;
    }
    Ok(())
}

/// Creators whose funder hasn't been read yet, newest coins first:
/// (mint, creator).
pub async fn funders_due(pg: &PgPool, limit: i64) -> anyhow::Result<Vec<(String, String)>> {
    Ok(sqlx::query_as(
        "SELECT p.mint, p.creator FROM community_coin_participation p
         JOIN community_coin_narratives n ON n.mint = p.mint
         WHERE p.creator IS NOT NULL AND NOT p.funder_read
         ORDER BY n.started_at DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// The creator's funder as read (`None`: not found within one page).
pub async fn put_funder(
    pg: &PgPool,
    mint: &str,
    funder: Option<&str>,
    evidence: &Value,
    reads: i32,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_coin_participation SET creator_funder = $2, funder_read = true,
             reads = reads + $4, evidence = evidence || $3
         WHERE mint = $1",
    )
    .bind(mint)
    .bind(funder)
    .bind(evidence)
    .bind(reads)
    .execute(pg)
    .await?;
    Ok(())
}

/// A graduate whose first-hour buyers are due: its 1-hour look is in and
/// it graduated within the reading window.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct BuyersDue {
    pub mint: String,
    pub pool: String,
    pub signature: String,
    pub slot: i64,
    pub graduated_at: DateTime<Utc>,
    pub base_vault: String,
}

/// Graduates due for their buyers' read, newest first.
pub async fn buyers_due(
    pg: &PgPool,
    since: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<BuyersDue>> {
    Ok(sqlx::query_as(
        "SELECT g.mint, g.pool, g.signature, g.slot, g.graduated_at, g.base_vault
         FROM community_coin_participation p
         JOIN community_graduations g ON g.mint = p.mint AND g.pool = p.pool
         WHERE p.buyers_state = 'pending' AND g.graduated_at >= $1
           AND EXISTS (SELECT 1 FROM community_looks l WHERE l.pool = g.pool AND l.stage = '1h')
         ORDER BY g.graduated_at DESC LIMIT $2",
    )
    .bind(since)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Pending buyers' reads that won't happen: a coin that isn't a graduate
/// (buyers are counted in a graduate's first hour on PumpSwap), or one past
/// the window. Skipped with why (said so, never guessed).
pub async fn skip_stale_buyers(pg: &PgPool, before: DateTime<Utc>) -> anyhow::Result<u64> {
    let not_graduates = sqlx::query(
        "UPDATE community_coin_participation p SET buyers_state = 'skipped',
             note = 'buyers not counted: they are counted in a graduate''s first hour on PumpSwap'
         WHERE p.buyers_state = 'pending'
           AND NOT EXISTS (SELECT 1 FROM community_graduations g WHERE g.mint = p.mint)",
    )
    .execute(pg)
    .await?
    .rows_affected();
    Ok(not_graduates
        + sqlx::query(
            "UPDATE community_coin_participation p SET buyers_state = 'skipped',
             note = 'buyers not counted: not read within its window'
         FROM community_coin_narratives n
         WHERE n.mint = p.mint AND p.buyers_state = 'pending' AND n.started_at < $1",
        )
        .bind(before)
        .execute(pg)
        .await?
        .rows_affected())
}

/// A coin's looks: (stage, facts, evidence list).
pub async fn looks_of(pg: &PgPool, pool: &str) -> anyhow::Result<Vec<(String, Value, Value)>> {
    Ok(sqlx::query_as(
        "SELECT stage, facts, evidence FROM community_looks WHERE pool = $1 ORDER BY at",
    )
    .bind(pool)
    .fetch_all(pg)
    .await?)
}

/// What a coin's buyers' read found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BuyersRead {
    pub state: String,
    pub trades_1h: i32,
    pub tx_read: i32,
    pub buyers: i32,
    pub snipers: i32,
    pub clustered: i32,
    pub split: i32,
    pub organic: i32,
    pub organic_est: i32,
    pub exact: bool,
    pub organic_wallets: Vec<String>,
    pub note: Option<String>,
    pub reads: i32,
    pub evidence: Value,
}

pub async fn put_buyers(pg: &PgPool, mint: &str, b: &BuyersRead) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_coin_participation SET buyers_state = $2, trades_1h = $3, tx_read = $4,
             buyers = $5, snipers = $6, clustered = $7, split = $8, organic = $9, organic_est = $10,
             exact = $11, organic_wallets = $12, note = $13, reads = reads + $14,
             evidence = evidence || $15, at = now()
         WHERE mint = $1",
    )
    .bind(mint)
    .bind(&b.state)
    .bind(b.trades_1h)
    .bind(b.tx_read)
    .bind(b.buyers)
    .bind(b.snipers)
    .bind(b.clustered)
    .bind(b.split)
    .bind(b.organic)
    .bind(b.organic_est)
    .bind(b.exact)
    .bind(&b.organic_wallets)
    .bind(&b.note)
    .bind(b.reads)
    .bind(&b.evidence)
    .execute(pg)
    .await?;
    Ok(())
}

// ---- stats ----

/// One tag's participation on one UTC day (the `narrative_stats` view).
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct DayStats {
    pub slug: String,
    pub day: NaiveDate,
    pub coins: i32,
    pub graduations: i32,
    pub creators: i32,
    pub creators_unknown: i32,
    pub coins_read: i32,
    pub buyers: i32,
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

const STATS_COLS: &str = "slug, day, coins, graduations, creators, creators_unknown, coins_read,
    buyers, participation, alive_1h, dying_1h, dead_1h, alive_24h, dying_24h, dead_24h, alive_7d,
    dying_7d, dead_7d";

/// A tag's days from `from` to `to` (inclusive), oldest first; days without
/// coins are absent.
pub async fn stats_days(
    pg: &PgPool,
    slug: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> anyhow::Result<Vec<DayStats>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {STATS_COLS} FROM narrative_stats WHERE slug = $1 AND day BETWEEN $2 AND $3 ORDER BY day"
    )))
    .bind(slug)
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?)
}

/// Every tag's days from `from` to `to`.
pub async fn stats_all_days(
    pg: &PgPool,
    from: NaiveDate,
    to: NaiveDate,
) -> anyhow::Result<Vec<DayStats>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {STATS_COLS} FROM narrative_stats WHERE day BETWEEN $1 AND $2 ORDER BY slug, day"
    )))
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?)
}

/// A tag's participation over a window: distinct creators and distinct
/// organic wallets counted across the whole window (not summed per day).
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct WindowStats {
    pub slug: String,
    pub coins: i32,
    pub graduations: i32,
    pub creators: i32,
    pub creators_unknown: i32,
    pub coins_read: i32,
    /// Organic buyers, estimated where sampled (summed over its coins).
    pub buyers: i32,
    /// Distinct organic wallets among the trades read, across its coins.
    pub buyers_seen: i32,
    /// Distinct creators plus organic buyers.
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
    pub claims_software: i32,
}

/// Every tag's participation over coins that started from `from` (inclusive)
/// to `to` (exclusive), most participation first.
pub async fn stats_window(
    pg: &PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Vec<WindowStats>> {
    Ok(sqlx::query_as(
        "WITH c AS (
             SELECT l.slug, n.* FROM community_tag_links l
             JOIN narrative_coins n ON l.kind = 'coin' AND l.ref = n.mint
             WHERE n.started_at >= $1 AND n.started_at < $2
         ), seen AS (
             SELECT slug, count(DISTINCT w)::int AS buyers_seen
             FROM c, unnest(c.organic_wallets) w GROUP BY slug
         )
         SELECT c.slug,
                count(*)::int AS coins,
                count(*) FILTER (WHERE graduated)::int AS graduations,
                count(DISTINCT creator_key)::int AS creators,
                count(*) FILTER (WHERE creator_key IS NULL)::int AS creators_unknown,
                count(*) FILTER (WHERE buyers_state IN ('done', 'partial'))::int AS coins_read,
                coalesce(sum(organic_est) FILTER (WHERE buyers_state IN ('done', 'partial')), 0)::int AS buyers,
                coalesce(max(seen.buyers_seen), 0)::int AS buyers_seen,
                (count(DISTINCT creator_key)
                 + coalesce(sum(organic_est) FILTER (WHERE buyers_state IN ('done', 'partial')), 0))::int AS participation,
                count(*) FILTER (WHERE at_1h = 'alive')::int AS alive_1h,
                count(*) FILTER (WHERE at_1h = 'dying')::int AS dying_1h,
                count(*) FILTER (WHERE at_1h = 'dead')::int AS dead_1h,
                count(*) FILTER (WHERE at_24h = 'alive')::int AS alive_24h,
                count(*) FILTER (WHERE at_24h = 'dying')::int AS dying_24h,
                count(*) FILTER (WHERE at_24h = 'dead')::int AS dead_24h,
                count(*) FILTER (WHERE at_7d = 'alive')::int AS alive_7d,
                count(*) FILTER (WHERE at_7d = 'dying')::int AS dying_7d,
                count(*) FILTER (WHERE at_7d = 'dead')::int AS dead_7d,
                count(*) FILTER (WHERE claims_software)::int AS claims_software
         FROM c LEFT JOIN seen ON seen.slug = c.slug
         GROUP BY c.slug
         ORDER BY participation DESC, coins DESC, c.slug",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?)
}

/// A coin as a tag's page lists it.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct TagCoin {
    pub mint: String,
    pub pool: Option<String>,
    pub symbol: Option<String>,
    pub name: Option<String>,
    pub about: Option<String>,
    pub started_at: DateTime<Utc>,
    pub graduated: bool,
    pub organic_est: Option<i32>,
    pub exact: Option<bool>,
    pub buyers_state: String,
    pub at_1h: Option<String>,
    pub at_24h: Option<String>,
    pub at_7d: Option<String>,
    pub claims_software: Option<bool>,
}

/// A tag's coins, newest first (the about line only when it was shown, and
/// never for a coin Ask fetched: those show only on the coin's own page).
pub async fn tag_coins(pg: &PgPool, slug: &str, limit: i64) -> anyhow::Result<Vec<TagCoin>> {
    Ok(sqlx::query_as(
        "SELECT c.mint, c.pool, coalesce(g.symbol, t.symbol) AS symbol, coalesce(g.name, t.name) AS name,
                CASE WHEN n.shown AND n.source <> 'ask' THEN n.about END AS about, c.started_at, c.graduated, c.organic_est,
                c.exact, c.buyers_state, c.at_1h, c.at_24h, c.at_7d, c.claims_software
         FROM community_tag_links l
         JOIN narrative_coins c ON l.kind = 'coin' AND l.ref = c.mint
         JOIN community_coin_narratives n ON n.mint = c.mint
         LEFT JOIN community_graduations g ON g.mint = c.mint
         LEFT JOIN tokens t ON t.mint = c.mint
         WHERE l.slug = $1
         ORDER BY c.started_at DESC LIMIT $2",
    )
    .bind(slug)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

// ---- the market's sectors ----

/// One category as read.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Sector {
    pub category: String,
    pub name: String,
    pub market_cap: Option<f64>,
    pub change_24h: Option<f64>,
    pub volume_24h: Option<f64>,
}

/// Stores one read's categories at `at`.
pub async fn put_sectors(
    pg: &PgPool,
    at: DateTime<Utc>,
    rows: &[Sector],
    evidence: Option<&[u8]>,
) -> anyhow::Result<usize> {
    let mut n = 0;
    for s in rows {
        n += sqlx::query(
            "INSERT INTO community_market_sectors (category, at, name, market_cap, change_24h, volume_24h, evidence)
             VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT DO NOTHING",
        )
        .bind(&s.category)
        .bind(at)
        .bind(&s.name)
        .bind(s.market_cap)
        .bind(s.change_24h)
        .bind(s.volume_24h)
        .bind(evidence)
        .execute(pg)
        .await?
        .rows_affected() as usize;
    }
    Ok(n)
}

/// When the categories were last read.
pub async fn sectors_read_at(pg: &PgPool) -> anyhow::Result<Option<DateTime<Utc>>> {
    Ok(
        sqlx::query_scalar("SELECT max(at) FROM community_market_sectors")
            .fetch_one(pg)
            .await?,
    )
}

/// Each category's readings since `since`: (category, at, market cap,
/// 24-hour change, name), oldest first.
/// A category's reading: (category, at, market cap, 24-hour change, name).
pub type SectorPoint = (String, DateTime<Utc>, Option<f64>, Option<f64>, String);

pub async fn sector_points(
    pg: &PgPool,
    categories: &[String],
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<SectorPoint>> {
    Ok(sqlx::query_as(
        "SELECT category, at, market_cap, change_24h, name FROM community_market_sectors
         WHERE category = ANY($1) AND at >= $2 ORDER BY at",
    )
    .bind(categories)
    .bind(since)
    .fetch_all(pg)
    .await?)
}

// ---- life cycles ----

/// A tag's stage on a day.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct StageRow {
    pub slug: String,
    pub day: NaiveDate,
    pub stage: Option<String>,
    pub last3: f64,
    pub prev3: f64,
    pub peak3: f64,
    pub peak_day: Option<NaiveDate>,
    pub first_day: Option<NaiveDate>,
    pub coins_28d: i32,
    pub words: String,
}

/// Stores (or replaces) a tag's stage for a day.
pub async fn put_stage(pg: &PgPool, s: &StageRow) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_narrative_stages
             (slug, day, stage, last3, prev3, peak3, peak_day, first_day, coins_28d, words, at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, now())
         ON CONFLICT (slug, day) DO UPDATE SET stage = excluded.stage, last3 = excluded.last3,
             prev3 = excluded.prev3, peak3 = excluded.peak3, peak_day = excluded.peak_day,
             first_day = excluded.first_day, coins_28d = excluded.coins_28d, words = excluded.words,
             at = now()",
    )
    .bind(&s.slug)
    .bind(s.day)
    .bind(&s.stage)
    .bind(s.last3)
    .bind(s.prev3)
    .bind(s.peak3)
    .bind(s.peak_day)
    .bind(s.first_day)
    .bind(s.coins_28d)
    .bind(&s.words)
    .execute(pg)
    .await?;
    Ok(())
}

const STAGE_COLS: &str =
    "slug, day, stage, last3, prev3, peak3, peak_day, first_day, coins_28d, words";

/// A tag's stages from `from`, oldest first.
pub async fn stages(pg: &PgPool, slug: &str, from: NaiveDate) -> anyhow::Result<Vec<StageRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {STAGE_COLS} FROM community_narrative_stages WHERE slug = $1 AND day >= $2 ORDER BY day"
    )))
    .bind(slug)
    .bind(from)
    .fetch_all(pg)
    .await?)
}

/// Every tag's latest stage.
pub async fn latest_stages(pg: &PgPool) -> anyhow::Result<HashMap<String, StageRow>> {
    let rows: Vec<StageRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT DISTINCT ON (slug) {STAGE_COLS} FROM community_narrative_stages ORDER BY slug, day DESC"
    )))
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(|r| (r.slug.clone(), r)).collect())
}

/// Stages older than `before` deleted (kept for weeks, not for ever).
pub async fn prune_stages(pg: &PgPool, before: NaiveDate) -> anyhow::Result<u64> {
    Ok(
        sqlx::query("DELETE FROM community_narrative_stages WHERE day < $1")
            .bind(before)
            .execute(pg)
            .await?
            .rows_affected(),
    )
}
