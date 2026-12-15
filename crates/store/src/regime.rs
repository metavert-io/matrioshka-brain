//! Inputs to the brain's market-wide `Regime` readings, read point in time:
//! nothing that became known after the reading's boundary.

use mb_types::Ts;
use sqlx::PgPool;

use crate::ts;

/// A reference price is used for a moment only if it is at most this old then.
pub const PRICE_MAX_AGE_US: Ts = 30 * 60 * 1_000_000;

/// The latest USD reference price of `asset` at `at` (by event time, at most
/// [`PRICE_MAX_AGE_US`] before it), counting only prices available by `known_by`.
pub async fn price_at(
    pg: &PgPool,
    asset: &str,
    at: Ts,
    known_by: Ts,
) -> anyhow::Result<Option<f64>> {
    let row: Option<(f64,)> = sqlx::query_as(
        "SELECT usd FROM price_refs
         WHERE asset = $1 AND event_time <= $2 AND event_time > $3 AND available_at <= $4
         ORDER BY event_time DESC LIMIT 1",
    )
    .bind(asset)
    .bind(ts(at))
    .bind(ts(at - PRICE_MAX_AGE_US))
    .bind(ts(known_by))
    .fetch_optional(pg)
    .await?;
    Ok(row.map(|r| r.0))
}

/// Pools created in `(to - window, to]` that the brain had discovered by `to`.
pub async fn new_pools(pg: &PgPool, to: Ts, window_us: Ts) -> anyhow::Result<u32> {
    let (n,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM pools
         WHERE created_at > $1 AND created_at <= $2 AND first_seen <= $2",
    )
    .bind(ts(to - window_us))
    .bind(ts(to))
    .fetch_one(pg)
    .await?;
    Ok(n.max(0) as u32)
}
