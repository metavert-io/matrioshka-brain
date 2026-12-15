//! Tracked tokens and pools.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;

#[derive(Debug, Clone)]
pub struct PoolUpsert {
    pub address: String,
    pub dex: Option<String>,
    pub name: Option<String>,
    pub base_mint: String,
    pub quote_mint: String,
    pub created_at: Option<DateTime<Utc>>,
    pub reserve_usd: Option<f64>,
    pub volume_h24_usd: Option<f64>,
    pub tx_h1: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct TokenUpsert {
    pub mint: String,
    pub symbol: Option<String>,
    pub name: Option<String>,
    pub decimals: Option<i16>,
    pub coingecko_id: Option<String>,
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct PoolRow {
    pub address: String,
    pub instrument_id: i32,
    pub dex: Option<String>,
    pub name: Option<String>,
    pub base_mint: String,
    pub quote_mint: String,
    pub tier: String,
    pub tier_reason: Option<String>,
    pub base_vault: Option<String>,
    pub quote_vault: Option<String>,
    pub reserve_usd: Option<f64>,
    pub volume_h24_usd: Option<f64>,
    pub tx_h1: Option<i32>,
    pub last_seen: DateTime<Utc>,
    pub symbol: Option<String>,
    pub base_decimals: Option<i16>,
    pub quote_decimals: Option<i16>,
    pub created_at: Option<DateTime<Utc>>,
}

pub async fn upsert_tokens(pg: &PgPool, tokens: &[TokenUpsert]) -> anyhow::Result<()> {
    for t in tokens {
        sqlx::query(
            "INSERT INTO tokens (mint, symbol, name, decimals, coingecko_id, image_url) VALUES ($1,$2,$3,$4,$5,$6)
             ON CONFLICT (mint) DO UPDATE SET symbol = COALESCE(EXCLUDED.symbol, tokens.symbol), name = COALESCE(EXCLUDED.name, tokens.name),
               decimals = COALESCE(EXCLUDED.decimals, tokens.decimals), coingecko_id = COALESCE(EXCLUDED.coingecko_id, tokens.coingecko_id),
               image_url = COALESCE(EXCLUDED.image_url, tokens.image_url)",
        )
        .bind(&t.mint).bind(&t.symbol).bind(&t.name).bind(t.decimals).bind(&t.coingecko_id).bind(&t.image_url)
        .execute(pg)
        .await?;
    }
    Ok(())
}

/// Inserts or refreshes pools; returns their instrument ids in input order.
pub async fn upsert_pools(pg: &PgPool, pools: &[PoolUpsert]) -> anyhow::Result<Vec<i32>> {
    let mut ids = Vec::with_capacity(pools.len());
    for p in pools {
        let (id,): (i32,) = sqlx::query_as(
            "INSERT INTO pools (address, dex, name, base_mint, quote_mint, created_at, reserve_usd, volume_h24_usd, tx_h1)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
             ON CONFLICT (address) DO UPDATE SET last_seen = now(), name = COALESCE(EXCLUDED.name, pools.name),
               reserve_usd = COALESCE(EXCLUDED.reserve_usd, pools.reserve_usd), volume_h24_usd = COALESCE(EXCLUDED.volume_h24_usd, pools.volume_h24_usd),
               tx_h1 = COALESCE(EXCLUDED.tx_h1, pools.tx_h1)
             RETURNING instrument_id",
        )
        .bind(&p.address).bind(&p.dex).bind(&p.name).bind(&p.base_mint).bind(&p.quote_mint).bind(p.created_at)
        .bind(p.reserve_usd).bind(p.volume_h24_usd).bind(p.tx_h1)
        .fetch_one(pg)
        .await?;
        ids.push(id);
    }
    Ok(ids)
}

pub async fn set_vaults(
    pg: &PgPool,
    pool: &str,
    base_vault: &str,
    quote_vault: &str,
) -> anyhow::Result<()> {
    sqlx::query("UPDATE pools SET base_vault = $2, quote_vault = $3 WHERE address = $1")
        .bind(pool)
        .bind(base_vault)
        .bind(quote_vault)
        .execute(pg)
        .await?;
    Ok(())
}

/// Sets each listed pool's tier; pools not listed that hold `tier` drop to
/// `fallback`.
pub async fn set_tier(
    pg: &PgPool,
    tier: &str,
    pools: &[(String, String)],
    fallback: &str,
) -> anyhow::Result<()> {
    let addrs: Vec<&str> = pools.iter().map(|p| p.0.as_str()).collect();
    let reasons: Vec<&str> = pools.iter().map(|p| p.1.as_str()).collect();
    let mut tx = pg.begin().await?;
    sqlx::query("UPDATE pools SET tier = $2, tier_since = now(), tier_reason = 'left the set' WHERE tier = $1 AND NOT (address = ANY($3))")
        .bind(tier).bind(fallback).bind(&addrs)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE pools p SET tier = $1, tier_reason = t.r, tier_since = CASE WHEN p.tier = $1 THEN p.tier_since ELSE now() END
         FROM UNNEST($2::text[], $3::text[]) AS t(a, r) WHERE p.address = t.a",
    )
    .bind(tier).bind(&addrs).bind(&reasons)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn pools(pg: &PgPool) -> anyhow::Result<Vec<PoolRow>> {
    Ok(sqlx::query_as(
        "SELECT p.address, p.instrument_id, p.dex, p.name, p.base_mint, p.quote_mint, p.tier, p.tier_reason, p.base_vault, p.quote_vault,
                p.reserve_usd, p.volume_h24_usd, p.tx_h1, p.last_seen, b.symbol, b.decimals AS base_decimals, q.decimals AS quote_decimals, p.created_at
         FROM pools p LEFT JOIN tokens b ON b.mint = p.base_mint LEFT JOIN tokens q ON q.mint = p.quote_mint
         ORDER BY CASE p.tier WHEN 'hot' THEN 0 WHEN 'warm' THEN 1 ELSE 2 END, p.volume_h24_usd DESC NULLS LAST",
    )
    .fetch_all(pg)
    .await?)
}

/// Tokens whose info is missing or older than `max_age_s`, limited to tokens
/// of pools in the given tiers.
pub async fn tokens_needing_info(
    pg: &PgPool,
    tiers: &[&str],
    max_age_s: i64,
    limit: i64,
) -> anyhow::Result<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT DISTINCT t.mint FROM tokens t JOIN pools p ON p.base_mint = t.mint
         WHERE p.tier = ANY($1) AND (t.info_at IS NULL OR t.info_at < now() - make_interval(secs => $2))
         LIMIT $3",
    )
    .bind(tiers).bind(max_age_s as f64).bind(limit)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

pub async fn mark_info(pg: &PgPool, mint: &str, holders: bool) -> anyhow::Result<()> {
    let q = if holders {
        "UPDATE tokens SET holders_at = now() WHERE mint = $1"
    } else {
        "UPDATE tokens SET info_at = now() WHERE mint = $1"
    };
    sqlx::query(q).bind(mint).execute(pg).await?;
    Ok(())
}

pub async fn tokens_needing_holders(
    pg: &PgPool,
    max_age_s: i64,
    limit: i64,
) -> anyhow::Result<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT DISTINCT t.mint FROM tokens t JOIN pools p ON p.base_mint = t.mint
         WHERE p.tier = 'hot' AND (t.holders_at IS NULL OR t.holders_at < now() - make_interval(secs => $1)) LIMIT $2",
    )
    .bind(max_age_s as f64).bind(limit)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// Adds discovery tags to pools (kept as a set).
pub async fn add_sources(pg: &PgPool, tags: &[(String, Vec<String>)]) -> anyhow::Result<()> {
    let addrs: Vec<&str> = tags.iter().map(|t| t.0.as_str()).collect();
    let joined: Vec<String> = tags.iter().map(|t| t.1.join(",")).collect();
    sqlx::query(
        "UPDATE pools p SET sources = ARRAY(SELECT DISTINCT x FROM unnest(p.sources || string_to_array(t.tags, ',')) AS x ORDER BY x)
         FROM UNNEST($1::text[], $2::text[]) AS t(a, tags) WHERE p.address = t.a",
    )
    .bind(&addrs)
    .bind(&joined)
    .execute(pg)
    .await?;
    Ok(())
}

/// Which of `addrs` the database already knows.
pub async fn known(pg: &PgPool, addrs: &[String]) -> anyhow::Result<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as("SELECT address FROM pools WHERE address = ANY($1)")
        .bind(addrs)
        .fetch_all(pg)
        .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// Attributes a call's credits to a client (the ledger row that cites `evidence`).
pub async fn attribute(pg: &PgPool, evidence: &[u8; 32], client: &str) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE credit_ledger SET client = $2 WHERE evidence = $1 AND ts > now() - INTERVAL '10 minutes' AND client IS NULL",
    )
    .bind(evidence.as_slice())
    .bind(client)
    .execute(pg)
    .await?;
    Ok(())
}
