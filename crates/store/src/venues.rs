//! Venues and markets (Phase 5, 5.1): which programs the engine models,
//! and the pools each token trades in.

use serde::Serialize;
use sqlx::{PgPool, Row};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Venue {
    pub id: String,
    pub name: String,
    pub program_id: Option<String>,
    /// "exact", "external" or "none".
    pub support: String,
    /// CoinGecko DEX ids that are this venue.
    pub dexes: Vec<String>,
}

pub async fn venues(pg: &PgPool) -> anyhow::Result<Vec<Venue>> {
    let rows = sqlx::query(
        "SELECT v.id, v.name, v.program_id, v.support,
                coalesce(array_agg(d.dex ORDER BY d.dex) FILTER (WHERE d.dex IS NOT NULL), '{}') AS dexes
         FROM venues v LEFT JOIN venue_dexes d ON d.venue = v.id
         GROUP BY v.id ORDER BY v.id",
    )
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| Venue {
            id: r.get("id"),
            name: r.get("name"),
            program_id: r.get("program_id"),
            support: r.get("support"),
            dexes: r.get("dexes"),
        })
        .collect())
}

/// One market: a token against a quote mint.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Market {
    pub asset: String,
    pub quote_mint: String,
    pub pools: i32,
    /// Pools on a venue the engine models.
    pub modelled_pools: i32,
    pub reserve_usd: Option<f64>,
    pub volume_h24_usd: Option<f64>,
}

/// The markets of one token, deepest first.
pub async fn markets_of(pg: &PgPool, asset: &str) -> anyhow::Result<Vec<Market>> {
    let rows = sqlx::query(
        "SELECT asset, quote_mint, pools, modelled_pools, reserve_usd, volume_h24_usd
         FROM markets WHERE asset = $1 ORDER BY reserve_usd DESC NULLS LAST",
    )
    .bind(asset)
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| Market {
            asset: r.get("asset"),
            quote_mint: r.get("quote_mint"),
            pools: r.get("pools"),
            modelled_pools: r.get("modelled_pools"),
            reserve_usd: r.get("reserve_usd"),
            volume_h24_usd: r.get("volume_h24_usd"),
        })
        .collect())
}

/// One pool of a token, with the venue it maps to (None: not supported).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AssetPool {
    pub address: String,
    pub instrument_id: i32,
    pub dex: Option<String>,
    pub venue: Option<String>,
    pub quote_mint: String,
    pub tier: String,
    pub reserve_usd: Option<f64>,
    pub volume_h24_usd: Option<f64>,
}

/// Every known pool of a token, deepest first.
pub async fn pools_of(pg: &PgPool, asset: &str) -> anyhow::Result<Vec<AssetPool>> {
    let rows = sqlx::query(
        "SELECT p.address, p.instrument_id, p.dex, vd.venue, p.quote_mint, p.tier,
                p.reserve_usd, p.volume_h24_usd
         FROM pools p LEFT JOIN venue_dexes vd ON vd.dex = p.dex
         WHERE p.base_mint = $1 ORDER BY p.reserve_usd DESC NULLS LAST, p.address",
    )
    .bind(asset)
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| AssetPool {
            address: r.get("address"),
            instrument_id: r.get("instrument_id"),
            dex: r.get("dex"),
            venue: r.get("venue"),
            quote_mint: r.get("quote_mint"),
            tier: r.get("tier"),
            reserve_usd: r.get("reserve_usd"),
            volume_h24_usd: r.get("volume_h24_usd"),
        })
        .collect())
}
