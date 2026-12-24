//! Community edition: the ownership model `ownership/1` (migration 9033).
//! Documents (`community_ownership_docs`: graduates' snapshots by stage and
//! on-demand builds by slot band), their holders by entity per view
//! (`community_ownership_members`, so any coin's entities, or every entity a
//! wallet was in, can be asked for), and wallets' first funders
//! (`community_ownership_funders`, read once and kept).
//!
//! What the next streams build on (items 9-15):
//! - [`members_of`]: a coin's holders by entity in its latest document;
//! - [`entities_of_wallet`]: every entity a wallet was in, across coins;
//! - [`entity_map`]: wallet → entity for one coin (what the narratives'
//!   participation counts by);
//! - [`latest_summary`] / [`summaries`]: the headline measures per coin.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;

/// Slots per band: a document built on demand stands for its token in its
/// band (750 slots, about five minutes).
pub const SLOT_BAND: i64 = 750;

/// A stored document.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Doc {
    pub id: i64,
    pub mint: String,
    pub pool: Option<String>,
    pub stage: String,
    pub slot: i64,
    pub band: i64,
    pub depth: i32,
    pub traced: i32,
    pub complete: bool,
    pub built_at: DateTime<Utc>,
    pub doc: Value,
    pub reads: i32,
    pub credits: i32,
}

const DOC_COLS: &str =
    "id, mint, pool, stage, slot, band, depth, traced, complete, built_at, doc, reads, credits";

/// One holder of an entity, as stored.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub view: String,
    pub entity: i32,
    pub wallet: String,
    pub amount: String,
    pub pct: f64,
    pub entity_pct: f64,
    pub entity_size: i32,
    pub links: Vec<String>,
}

/// A document to store, with its members.
pub struct NewDoc<'a> {
    pub mint: &'a str,
    pub pool: Option<&'a str>,
    pub stage: &'a str,
    pub slot: i64,
    pub depth: i32,
    pub traced: i32,
    pub complete: bool,
    pub built_at: DateTime<Utc>,
    pub doc: &'a Value,
    pub reads: i32,
    pub credits: i32,
    pub members: &'a [Member],
}

fn f(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

/// Stores a document and its members in one transaction: its id, or
/// `None` when that stage (or that band and depth, built on demand) is
/// stored already.
pub async fn insert(pg: &PgPool, d: &NewDoc<'_>) -> anyhow::Result<Option<i64>> {
    let m = &d.doc["measures"];
    let top = &d.doc["entities"]["likely"][0];
    let mut tx = pg.begin().await?;
    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO community_ownership_docs
             (mint, pool, stage, slot, band, depth, traced, complete, built_at, doc,
              top_entity_pct, top_entity_wallets, top_strict_pct, top_wallet_pct, nakamoto,
              effective_holders, coverage_pct, reads, credits)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19)
         ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(d.mint)
    .bind(d.pool)
    .bind(d.stage)
    .bind(d.slot)
    .bind(d.slot / SLOT_BAND)
    .bind(d.depth)
    .bind(d.traced)
    .bind(d.complete)
    .bind(d.built_at)
    .bind(d.doc)
    .bind(f(&m["gap"]["largest_entity_pct"]))
    .bind(top["size"].as_i64().map(|n| n as i32))
    .bind(f(&m["strict"]["top1_pct"]))
    .bind(f(&m["wallets"]["top1_pct"]))
    .bind(m["likely"]["nakamoto"].as_i64().map(|n| n as i32))
    .bind(f(&m["likely"]["effective_holders"]))
    .bind(f(&m["coverage"]["listed_pct"]))
    .bind(d.reads)
    .bind(d.credits)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(id) = id else {
        return Ok(None);
    };
    if !d.members.is_empty() {
        let views: Vec<&str> = d.members.iter().map(|m| m.view.as_str()).collect();
        let entities: Vec<i32> = d.members.iter().map(|m| m.entity).collect();
        let wallets: Vec<&str> = d.members.iter().map(|m| m.wallet.as_str()).collect();
        let amounts: Vec<&str> = d.members.iter().map(|m| m.amount.as_str()).collect();
        let pcts: Vec<f64> = d.members.iter().map(|m| m.pct).collect();
        let epcts: Vec<f64> = d.members.iter().map(|m| m.entity_pct).collect();
        let sizes: Vec<i32> = d.members.iter().map(|m| m.entity_size).collect();
        let links: Vec<String> = d.members.iter().map(|m| m.links.join(",")).collect();
        sqlx::query(
            "INSERT INTO community_ownership_members
                 (doc_id, mint, view, entity, wallet, amount, pct, entity_pct, entity_size, links)
             SELECT $1, $2, u.view, u.entity, u.wallet, u.amount::numeric, u.pct, u.epct, u.size,
                    CASE WHEN u.links = '' THEN '{}'::text[] ELSE string_to_array(u.links, ',') END
             FROM UNNEST($3::text[], $4::int4[], $5::text[], $6::text[], $7::float8[], $8::float8[],
                         $9::int4[], $10::text[])
                  AS u(view, entity, wallet, amount, pct, epct, size, links)
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(d.mint)
        .bind(&views)
        .bind(&entities)
        .bind(&wallets)
        .bind(&amounts)
        .bind(&pcts)
        .bind(&epcts)
        .bind(&sizes)
        .bind(&links)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(Some(id))
}

/// A document by its id.
pub async fn by_id(pg: &PgPool, id: i64) -> anyhow::Result<Option<Doc>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {DOC_COLS} FROM community_ownership_docs WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// The document of `mint` at `stage` in a slot band, `depth` deep.
pub async fn in_band(
    pg: &PgPool,
    mint: &str,
    stage: &str,
    slot: i64,
    depth: i32,
) -> anyhow::Result<Option<Doc>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {DOC_COLS} FROM community_ownership_docs
         WHERE mint = $1 AND stage = $2 AND band = $3 AND depth = $4"
    )))
    .bind(mint)
    .bind(stage)
    .bind(slot / SLOT_BAND)
    .bind(depth)
    .fetch_optional(pg)
    .await?)
}

/// A graduate's document at `stage`.
pub async fn by_stage(pg: &PgPool, mint: &str, stage: &str) -> anyhow::Result<Option<Doc>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {DOC_COLS} FROM community_ownership_docs WHERE mint = $1 AND stage = $2
         ORDER BY built_at DESC LIMIT 1"
    )))
    .bind(mint)
    .bind(stage)
    .fetch_optional(pg)
    .await?)
}

/// The latest document of `mint` traced at least `depth` deep and built
/// since `since` (any time when `None`).
pub async fn latest(
    pg: &PgPool,
    mint: &str,
    depth: i32,
    since: Option<DateTime<Utc>>,
) -> anyhow::Result<Option<Doc>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {DOC_COLS} FROM community_ownership_docs
         WHERE mint = $1 AND depth >= $2 AND ($3::timestamptz IS NULL OR built_at >= $3)
         ORDER BY slot DESC, id DESC LIMIT 1"
    )))
    .bind(mint)
    .bind(depth)
    .bind(since)
    .fetch_optional(pg)
    .await?)
}

/// The latest document of `mint` at or before `slot` (the chain can't be
/// read in the past: a past slot is answered from what was stored).
pub async fn at_slot(pg: &PgPool, mint: &str, slot: i64) -> anyhow::Result<Option<Doc>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {DOC_COLS} FROM community_ownership_docs WHERE mint = $1 AND slot <= $2
         ORDER BY slot DESC, id DESC LIMIT 1"
    )))
    .bind(mint)
    .bind(slot)
    .fetch_optional(pg)
    .await?)
}

/// Every stored document of `mint`, oldest first (without the document).
pub async fn list(
    pg: &PgPool,
    mint: &str,
) -> anyhow::Result<Vec<(i64, String, i64, DateTime<Utc>)>> {
    Ok(sqlx::query_as(
        "SELECT id, stage, slot, built_at FROM community_ownership_docs WHERE mint = $1
         ORDER BY slot, id",
    )
    .bind(mint)
    .fetch_all(pg)
    .await?)
}

/// The latest documents of several mints (one each), for bulk reads.
pub async fn latest_of(pg: &PgPool, mints: &[String]) -> anyhow::Result<Vec<Doc>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT DISTINCT ON (mint) {DOC_COLS} FROM community_ownership_docs
         WHERE mint = ANY($1) ORDER BY mint, slot DESC, id DESC"
    )))
    .bind(mints)
    .fetch_all(pg)
    .await?)
}

/// A graduate due a document at a stage.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Due {
    pub pool: String,
    pub mint: String,
    pub graduated_at: DateTime<Utc>,
}

/// Graduates that graduated between `after` and `after + grace` minutes
/// before `now` with no document at `stage` yet, `exclude` (mints or pools)
/// and `given_up` (mints) left out before the limit, oldest first.
#[allow(clippy::too_many_arguments)]
pub async fn due(
    pg: &PgPool,
    stage: &str,
    now: DateTime<Utc>,
    after_min: i64,
    grace_min: i64,
    exclude: &[String],
    given_up: &[String],
    limit: i64,
) -> anyhow::Result<Vec<Due>> {
    Ok(sqlx::query_as(
        "SELECT g.pool, g.mint, g.graduated_at FROM community_graduations g
         WHERE g.graduated_at <= $2 - make_interval(mins => $3::int)
           AND g.graduated_at > $2 - make_interval(mins => ($3 + $4)::int)
           AND NOT (g.mint = ANY($5)) AND NOT (g.pool = ANY($5))
           AND NOT (g.mint = ANY($7))
           AND NOT EXISTS (SELECT 1 FROM community_ownership_docs d
                           WHERE d.mint = g.mint AND d.stage = $1)
         ORDER BY g.graduated_at LIMIT $6",
    )
    .bind(stage)
    .bind(now)
    .bind(after_min as i32)
    .bind(grace_min as i32)
    .bind(exclude)
    .bind(limit)
    .bind(given_up)
    .fetch_all(pg)
    .await?)
}

// ---- funders ----

/// A wallet's first funder as read.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Funder {
    pub wallet: String,
    pub state: String,
    pub funder: Option<String>,
    pub signature: Option<String>,
    pub slot: Option<i64>,
    pub funded_at: Option<DateTime<Utc>>,
    pub evidence: Option<Vec<u8>>,
    pub read_at: DateTime<Utc>,
}

/// The funders known for `wallets`.
pub async fn funders(pg: &PgPool, wallets: &[String]) -> anyhow::Result<HashMap<String, Funder>> {
    let rows: Vec<Funder> = sqlx::query_as(
        "SELECT wallet, state, funder, signature, slot, funded_at, evidence, read_at
         FROM community_ownership_funders WHERE wallet = ANY($1)",
    )
    .bind(wallets)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(|f| (f.wallet.clone(), f)).collect())
}

/// Records (or replaces) a wallet's first funder.
pub async fn put_funder(pg: &PgPool, f: &Funder) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_ownership_funders
             (wallet, state, funder, signature, slot, funded_at, evidence, read_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (wallet) DO UPDATE SET state = EXCLUDED.state, funder = EXCLUDED.funder,
             signature = EXCLUDED.signature, slot = EXCLUDED.slot, funded_at = EXCLUDED.funded_at,
             evidence = EXCLUDED.evidence, read_at = EXCLUDED.read_at",
    )
    .bind(&f.wallet)
    .bind(&f.state)
    .bind(&f.funder)
    .bind(&f.signature)
    .bind(f.slot)
    .bind(f.funded_at)
    .bind(&f.evidence)
    .bind(f.read_at)
    .execute(pg)
    .await?;
    Ok(())
}

// ---- what the next streams read ----

type MemberRow = (String, i32, String, String, f64, f64, i32, Vec<String>);

fn member(r: MemberRow) -> Member {
    Member {
        view: r.0,
        entity: r.1,
        wallet: r.2,
        amount: r.3,
        pct: r.4,
        entity_pct: r.5,
        entity_size: r.6,
        links: r.7,
    }
}

/// The holders by entity in `mint`'s latest document, for one view
/// (`strict` or `likely`), entity by entity, largest first.
pub async fn members_of(pg: &PgPool, mint: &str, view: &str) -> anyhow::Result<Vec<Member>> {
    let rows: Vec<MemberRow> = sqlx::query_as(
        "SELECT m.view, m.entity, m.wallet, m.amount::text, m.pct, m.entity_pct, m.entity_size, m.links
         FROM community_ownership_members m
         WHERE m.doc_id = (SELECT id FROM community_ownership_docs WHERE mint = $1
                           ORDER BY slot DESC, id DESC LIMIT 1)
           AND m.view = $2
         ORDER BY m.entity, m.amount DESC, m.wallet",
    )
    .bind(mint)
    .bind(view)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(member).collect())
}

/// For one coin: wallet → (entity, entity size) in its latest document's
/// `view`; empty when the coin has no document.
pub async fn entity_map(
    pg: &PgPool,
    mint: &str,
    view: &str,
) -> anyhow::Result<HashMap<String, (i32, i32)>> {
    Ok(members_of(pg, mint, view)
        .await?
        .into_iter()
        .map(|m| (m.wallet, (m.entity, m.entity_size)))
        .collect())
}

/// One entity a wallet was in.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct WalletEntity {
    pub mint: String,
    pub doc_id: i64,
    pub stage: String,
    pub built_at: DateTime<Utc>,
    pub entity: i32,
    pub entity_pct: f64,
    pub entity_size: i32,
}

/// Every entity `wallet` was in (in `view`), across coins, since `since`,
/// newest first, at most `limit`.
pub async fn entities_of_wallet(
    pg: &PgPool,
    wallet: &str,
    view: &str,
    since: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<WalletEntity>> {
    Ok(sqlx::query_as(
        "SELECT m.mint, m.doc_id, d.stage, d.built_at, m.entity, m.entity_pct, m.entity_size
         FROM community_ownership_members m JOIN community_ownership_docs d ON d.id = m.doc_id
         WHERE m.wallet = $1 AND m.view = $2 AND d.built_at >= $3
         ORDER BY d.built_at DESC LIMIT $4",
    )
    .bind(wallet)
    .bind(view)
    .bind(since)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A coin's headline measures (likely view).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Summary {
    pub id: i64,
    pub mint: String,
    pub pool: Option<String>,
    pub stage: String,
    pub slot: i64,
    pub built_at: DateTime<Utc>,
    pub top_entity_pct: Option<f64>,
    pub top_entity_wallets: Option<i32>,
    pub top_strict_pct: Option<f64>,
    pub top_wallet_pct: Option<f64>,
    pub nakamoto: Option<i32>,
    pub effective_holders: Option<f64>,
    pub coverage_pct: Option<f64>,
}

const SUMMARY_COLS: &str =
    "id, mint, pool, stage, slot, built_at, top_entity_pct, top_entity_wallets,
    top_strict_pct, top_wallet_pct, nakamoto, effective_holders, coverage_pct";

/// `mint`'s latest document's headline measures.
pub async fn latest_summary(pg: &PgPool, mint: &str) -> anyhow::Result<Option<Summary>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SUMMARY_COLS} FROM community_ownership_docs WHERE mint = $1
         ORDER BY slot DESC, id DESC LIMIT 1"
    )))
    .bind(mint)
    .fetch_optional(pg)
    .await?)
}

/// The latest headline measures of each of `mints` that has a document.
pub async fn summaries(pg: &PgPool, mints: &[String]) -> anyhow::Result<Vec<Summary>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT DISTINCT ON (mint) {SUMMARY_COLS} FROM community_ownership_docs
         WHERE mint = ANY($1) ORDER BY mint, slot DESC, id DESC"
    )))
    .bind(mints)
    .fetch_all(pg)
    .await?)
}

/// Deletes graduates' documents built before `grads` and on-demand ones
/// before `demand` (their members go with them), and funders read before
/// `funders`. Returns the documents deleted.
pub async fn prune(
    pg: &PgPool,
    grads: DateTime<Utc>,
    demand: DateTime<Utc>,
    funders: DateTime<Utc>,
) -> anyhow::Result<u64> {
    let n = sqlx::query(
        "DELETE FROM community_ownership_docs
         WHERE (stage <> 'demand' AND built_at < $1) OR (stage = 'demand' AND built_at < $2)",
    )
    .bind(grads)
    .bind(demand)
    .execute(pg)
    .await?
    .rows_affected();
    sqlx::query("DELETE FROM community_ownership_funders WHERE read_at < $1")
        .bind(funders)
        .execute(pg)
        .await?;
    Ok(n)
}
