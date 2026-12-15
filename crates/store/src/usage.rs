//! Per-minute usage of metered providers other than CoinGecko (whose calls
//! go through the credit ledger).

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;

/// Adds usage to the minute `bucket` (counts accumulate).
#[allow(clippy::too_many_arguments)]
pub async fn add(
    pg: &PgPool,
    provider: &str,
    product: &str,
    bucket: DateTime<Utc>,
    calls: i64,
    messages: i64,
    bytes: i64,
    credits: f64,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO provider_usage (provider, product, bucket, calls, messages, bytes, credits)
         VALUES ($1, $2, date_trunc('minute', $3), $4, $5, $6, $7)
         ON CONFLICT (provider, product, bucket) DO UPDATE SET
           calls = provider_usage.calls + EXCLUDED.calls,
           messages = provider_usage.messages + EXCLUDED.messages,
           bytes = provider_usage.bytes + EXCLUDED.bytes,
           credits = provider_usage.credits + EXCLUDED.credits",
    )
    .bind(provider)
    .bind(product)
    .bind(bucket)
    .bind(calls)
    .bind(messages)
    .bind(bytes)
    .bind(credits)
    .execute(pg)
    .await?;
    Ok(())
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct ProductTotal {
    pub product: String,
    pub calls: i64,
    pub messages: i64,
    pub bytes: i64,
    pub credits: f64,
}

/// Totals per product from `since` on.
pub async fn totals(
    pg: &PgPool,
    provider: &str,
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<ProductTotal>> {
    Ok(sqlx::query_as(
        "SELECT product, sum(calls)::bigint AS calls, sum(messages)::bigint AS messages,
                sum(bytes)::bigint AS bytes, sum(credits) AS credits
         FROM provider_usage WHERE provider = $1 AND bucket >= $2
         GROUP BY product ORDER BY product",
    )
    .bind(provider)
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// The first minute with any recorded usage.
pub async fn first_bucket(pg: &PgPool, provider: &str) -> anyhow::Result<Option<DateTime<Utc>>> {
    let (t,): (Option<DateTime<Utc>>,) =
        sqlx::query_as("SELECT min(bucket) FROM provider_usage WHERE provider = $1")
            .bind(provider)
            .fetch_one(pg)
            .await?;
    Ok(t)
}
