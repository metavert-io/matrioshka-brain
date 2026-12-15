//! Phase 5 (5.4, 5.5): CoinGecko's DEXes and their venues, pool quality,
//! what the venue report reads, and external quotes.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgPool, Row};

use crate::mind::TokenInfoRow;

/// One CoinGecko DEX and the venue it maps to (None: not supported).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DexRow {
    pub id: String,
    pub name: String,
    pub venue: Option<String>,
    /// The venue's support ("exact", "external"), or "none".
    pub support: String,
    /// Known pools on this DEX.
    pub pools: i64,
    pub last_seen: DateTime<Utc>,
}

/// Records CoinGecko's DEX list (`evidence`: the response it came from).
/// Returns how many were new.
pub async fn upsert(
    pg: &PgPool,
    dexes: &[(String, String)],
    evidence: &[u8; 32],
) -> anyhow::Result<u64> {
    let ids: Vec<&str> = dexes.iter().map(|d| d.0.as_str()).collect();
    let names: Vec<&str> = dexes.iter().map(|d| d.1.as_str()).collect();
    let known: i64 = sqlx::query_scalar("SELECT count(*) FROM dexes WHERE id = ANY($1)")
        .bind(&ids)
        .fetch_one(pg)
        .await?;
    sqlx::query(
        "INSERT INTO dexes (id, name, evidence) SELECT i, n, $3 FROM UNNEST($1::text[], $2::text[]) AS t(i, n)
         ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, last_seen = now(), evidence = EXCLUDED.evidence",
    )
    .bind(&ids)
    .bind(&names)
    .bind(evidence.as_slice())
    .execute(pg)
    .await?;
    Ok((ids.len() as i64 - known).max(0) as u64)
}

/// Every DEX CoinGecko listed, with its venue mapping and pool count.
pub async fn list(pg: &PgPool) -> anyhow::Result<Vec<DexRow>> {
    let rows = sqlx::query(
        "SELECT d.id, d.name, vd.venue, coalesce(v.support, 'none') AS support, d.last_seen,
                (SELECT count(*) FROM pools p WHERE p.dex = d.id) AS pools
         FROM dexes d LEFT JOIN venue_dexes vd ON vd.dex = d.id LEFT JOIN venues v ON v.id = vd.venue
         ORDER BY pools DESC, d.id",
    )
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| DexRow {
            id: r.get("id"),
            name: r.get("name"),
            venue: r.get("venue"),
            support: r.get("support"),
            pools: r.get("pools"),
            last_seen: r.get("last_seen"),
        })
        .collect())
}

/// Quality figures for one pool from a CoinGecko response.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PoolQuality {
    pub address: String,
    pub buyers_h24: Option<i32>,
    pub sellers_h24: Option<i32>,
    pub tx_h24: Option<i32>,
    /// Only the single-pool and pools/multi endpoints report it.
    pub locked_liquidity_pct: Option<f64>,
}

/// Stores pool quality from a response (`evidence`). Locked liquidity is
/// kept from an earlier response when this one leaves it out. `listed`:
/// the response is a token's pool list (sets `listed_at`).
pub async fn set_quality(
    pg: &PgPool,
    rows: &[PoolQuality],
    evidence: &[u8; 32],
    listed: bool,
) -> anyhow::Result<()> {
    let a: Vec<&str> = rows.iter().map(|r| r.address.as_str()).collect();
    let b: Vec<Option<i32>> = rows.iter().map(|r| r.buyers_h24).collect();
    let s: Vec<Option<i32>> = rows.iter().map(|r| r.sellers_h24).collect();
    let t: Vec<Option<i32>> = rows.iter().map(|r| r.tx_h24).collect();
    let l: Vec<Option<f64>> = rows.iter().map(|r| r.locked_liquidity_pct).collect();
    sqlx::query(
        "UPDATE pools p SET
           buyers_h24 = coalesce(x.b, p.buyers_h24), sellers_h24 = coalesce(x.s, p.sellers_h24),
           tx_h24 = coalesce(x.t, p.tx_h24),
           locked_liquidity_pct = coalesce(x.l, p.locked_liquidity_pct),
           locked_at = CASE WHEN x.l IS NULL THEN p.locked_at ELSE now() END,
           locked_evidence = CASE WHEN x.l IS NULL THEN p.locked_evidence ELSE $6 END,
           listed_at = CASE WHEN $7 THEN now() ELSE p.listed_at END,
           listed_evidence = CASE WHEN $7 THEN $6 ELSE p.listed_evidence END
         FROM UNNEST($1::text[], $2::int4[], $3::int4[], $4::int4[], $5::float8[]) AS x(a, b, s, t, l)
         WHERE p.address = x.a",
    )
    .bind(&a)
    .bind(&b)
    .bind(&s)
    .bind(&t)
    .bind(&l)
    .bind(evidence.as_slice())
    .bind(listed)
    .execute(pg)
    .await?;
    Ok(())
}

/// One pool as the venue report sees it.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct ReportPool {
    pub address: String,
    pub dex: Option<String>,
    pub venue: Option<String>,
    /// "exact", "external" or "none".
    pub support: String,
    pub base_mint: String,
    pub quote_mint: String,
    pub tier: String,
    pub reserve_usd: Option<f64>,
    pub volume_h24_usd: Option<f64>,
    pub tx_h1: Option<i32>,
    pub created_at: Option<DateTime<Utc>>,
    pub locked_liquidity_pct: Option<f64>,
    pub locked_evidence: Option<Vec<u8>>,
    pub listed_evidence: Option<Vec<u8>>,
}

/// Every known pool of the tokens the brain tracks (tokens with a hot or
/// warm pool), with its DEX's venue.
pub async fn report_pools(pg: &PgPool) -> anyhow::Result<Vec<ReportPool>> {
    Ok(sqlx::query_as(
        "WITH tracked AS (
           SELECT DISTINCT t.m FROM pools, LATERAL (VALUES (base_mint), (quote_mint)) AS t(m)
           WHERE tier IN ('hot', 'warm'))
         SELECT p.address, p.dex, vd.venue, coalesce(v.support, 'none') AS support,
                p.base_mint, p.quote_mint, p.tier, p.reserve_usd, p.volume_h24_usd, p.tx_h1,
                p.created_at, p.locked_liquidity_pct, p.locked_evidence, p.listed_evidence
         FROM pools p
         LEFT JOIN venue_dexes vd ON vd.dex = p.dex LEFT JOIN venues v ON v.id = vd.venue
         WHERE p.base_mint IN (SELECT m FROM tracked) OR p.quote_mint IN (SELECT m FROM tracked)
         ORDER BY p.address",
    )
    .fetch_all(pg)
    .await?)
}

/// The latest holder list: (top holders, evidence, time).
pub type HoldersRow = (Value, Option<Vec<u8>>, DateTime<Utc>);

/// The latest token info and holder list per mint (what the screen reads).
pub async fn token_facts(
    pg: &PgPool,
    mints: &[String],
) -> anyhow::Result<HashMap<String, (Option<TokenInfoRow>, Option<HoldersRow>)>> {
    let mut out: HashMap<String, (Option<TokenInfoRow>, Option<HoldersRow>)> = HashMap::new();
    let info = sqlx::query(
        "SELECT DISTINCT ON (mint) mint, gt_score, top10_pct, mint_authority, freeze_authority, honeypot, evidence, event_time
         FROM token_info WHERE mint = ANY($1) ORDER BY mint, event_time DESC",
    )
    .bind(mints)
    .fetch_all(pg)
    .await?;
    for r in info {
        let row = TokenInfoRow {
            gt_score: r.get("gt_score"),
            top10_pct: r.get("top10_pct"),
            mint_authority: r.get("mint_authority"),
            freeze_authority: r.get("freeze_authority"),
            honeypot: r.get("honeypot"),
            evidence: r.get("evidence"),
            event_time: r.get("event_time"),
        };
        out.entry(r.get::<String, _>("mint")).or_default().0 = Some(row);
    }
    let holders = sqlx::query(
        "SELECT DISTINCT ON (mint) mint, top, evidence, event_time FROM holders
         WHERE mint = ANY($1) ORDER BY mint, event_time DESC",
    )
    .bind(mints)
    .fetch_all(pg)
    .await?;
    for r in holders {
        out.entry(r.get::<String, _>("mint")).or_default().1 =
            Some((r.get("top"), r.get("evidence"), r.get("event_time")));
    }
    Ok(out)
}

/// The latest screen of each of `pools` that has one: (id, pass, rules).
pub async fn latest_screens(
    pg: &PgPool,
    pools: &[String],
) -> anyhow::Result<HashMap<String, (i64, bool, Value)>> {
    let rows = sqlx::query(
        "SELECT DISTINCT ON (pool) pool, id, pass, rules FROM screens WHERE pool = ANY($1)
         ORDER BY pool, at DESC, id DESC",
    )
    .bind(pools)
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            (
                r.get::<String, _>("pool"),
                (r.get("id"), r.get("pass"), r.get("rules")),
            )
        })
        .collect())
}

/// The latest external quote per (venue, pair, size), within a day.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct QuoteRow {
    pub venue: String,
    pub mint_in: String,
    pub mint_out: String,
    pub amount_in: String,
    pub amount_out: String,
    pub min_out: String,
    pub slippage_bps: i32,
    pub context_slot: Option<i64>,
    pub price_impact_pct: Option<f64>,
    pub route_label: String,
    pub valid_for_us: i64,
    pub event_time: DateTime<Utc>,
    pub available_at: DateTime<Utc>,
    pub evidence: Option<String>,
    pub age_s: f64,
    /// Older than `valid_for_us` now.
    pub stale: bool,
}

pub async fn latest_quotes(pg: &PgPool) -> anyhow::Result<Vec<QuoteRow>> {
    let rows = sqlx::query(
        "SELECT DISTINCT ON (venue, mint_in, mint_out, amount_in)
                venue, mint_in, mint_out, amount_in::text AS amount_in, amount_out::text AS amount_out,
                min_out::text AS min_out, slippage_bps, context_slot, price_impact_pct, route_label,
                valid_for_us, event_time, available_at, evidence,
                extract(epoch FROM now() - event_time)::float8 AS age_s
         FROM external_quotes WHERE event_time > now() - interval '1 day'
         ORDER BY venue, mint_in, mint_out, amount_in, event_time DESC",
    )
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let age_s: f64 = r.get("age_s");
            let valid: i64 = r.get("valid_for_us");
            let ev: Option<Vec<u8>> = r.get("evidence");
            QuoteRow {
                venue: r.get("venue"),
                mint_in: r.get("mint_in"),
                mint_out: r.get("mint_out"),
                amount_in: r.get("amount_in"),
                amount_out: r.get("amount_out"),
                min_out: r.get("min_out"),
                slippage_bps: r.get("slippage_bps"),
                context_slot: r.get("context_slot"),
                price_impact_pct: r.get("price_impact_pct"),
                route_label: r.get("route_label"),
                valid_for_us: valid,
                event_time: r.get("event_time"),
                available_at: r.get("available_at"),
                evidence: ev.and_then(|h| {
                    <[u8; 32]>::try_from(h.as_slice())
                        .ok()
                        .map(|a| mb_contracts::hex32::encode(&a))
                }),
                stale: age_s * 1e6 > valid as f64,
                age_s,
            }
        })
        .collect())
}

/// Credits spent since `since` by a ledger client (e.g. the pool refresh),
/// and how many calls that was.
pub async fn client_spend(
    pg: &PgPool,
    client: &str,
    since: DateTime<Utc>,
) -> anyhow::Result<(f64, i64)> {
    let (c, n): (Option<f64>, i64) = sqlx::query_as(
        "SELECT sum(credits)::float8, count(*) FROM credit_ledger WHERE client = $1 AND ts >= $2",
    )
    .bind(client)
    .bind(since)
    .fetch_one(pg)
    .await?;
    Ok((c.unwrap_or(0.0), n))
}
