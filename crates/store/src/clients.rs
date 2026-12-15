//! Client apps and the pools they asked the brain to track.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Client {
    pub name: String,
    pub daily_credits: f32,
    pub max_pools: i32,
    pub created_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
}

pub async fn create(
    pg: &PgPool,
    name: &str,
    token_hash: &[u8; 32],
    daily_credits: f32,
    max_pools: i32,
) -> anyhow::Result<bool> {
    let r = sqlx::query(
        "INSERT INTO clients (name, token_hash, daily_credits, max_pools) VALUES ($1, $2, $3, $4)
         ON CONFLICT (name) DO UPDATE SET token_hash = EXCLUDED.token_hash, daily_credits = EXCLUDED.daily_credits,
           max_pools = EXCLUDED.max_pools, revoked_at = NULL",
    )
    .bind(name)
    .bind(token_hash.as_slice())
    .bind(daily_credits)
    .bind(max_pools)
    .execute(pg)
    .await?;
    Ok(r.rows_affected() == 1)
}

pub async fn revoke(pg: &PgPool, name: &str) -> anyhow::Result<bool> {
    let r =
        sqlx::query("UPDATE clients SET revoked_at = now() WHERE name = $1 AND revoked_at IS NULL")
            .bind(name)
            .execute(pg)
            .await?;
    sqlx::query("DELETE FROM interest WHERE client = $1")
        .bind(name)
        .execute(pg)
        .await?;
    Ok(r.rows_affected() == 1)
}

pub async fn by_hash(pg: &PgPool, token_hash: &[u8; 32]) -> anyhow::Result<Option<Client>> {
    Ok(sqlx::query_as(
        "SELECT name, daily_credits, max_pools, created_at, revoked_at FROM clients
         WHERE token_hash = $1 AND revoked_at IS NULL",
    )
    .bind(token_hash.as_slice())
    .fetch_optional(pg)
    .await?)
}

pub async fn list(pg: &PgPool) -> anyhow::Result<Vec<Client>> {
    Ok(sqlx::query_as(
        "SELECT name, daily_credits, max_pools, created_at, revoked_at FROM clients ORDER BY name",
    )
    .fetch_all(pg)
    .await?)
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Interest {
    pub client: String,
    pub pool: String,
    pub until: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

/// Registers (or extends) interest in `pools` until `until`. Fails if the
/// client would hold more live interests than `max_pools`.
pub async fn add_interest(
    pg: &PgPool,
    client: &str,
    max_pools: i32,
    pools: &[String],
    until: DateTime<Utc>,
) -> anyhow::Result<Result<usize, i64>> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT 1 FROM clients WHERE name = $1 FOR UPDATE")
        .bind(client)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM interest WHERE client = $1 AND until < now()")
        .bind(client)
        .execute(&mut *tx)
        .await?;
    let (after,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM (SELECT pool FROM interest WHERE client = $1 UNION SELECT unnest($2::text[])) x",
    )
    .bind(client)
    .bind(pools)
    .fetch_one(&mut *tx)
    .await?;
    if after > max_pools as i64 {
        return Ok(Err(after));
    }
    sqlx::query(
        "INSERT INTO interest (client, pool, until) SELECT $1, unnest($2::text[]), $3
         ON CONFLICT (client, pool) DO UPDATE SET until = GREATEST(interest.until, EXCLUDED.until)",
    )
    .bind(client)
    .bind(pools)
    .bind(until)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Ok(pools.len()))
}

pub async fn remove_interest(pg: &PgPool, client: &str, pools: &[String]) -> anyhow::Result<u64> {
    Ok(
        sqlx::query("DELETE FROM interest WHERE client = $1 AND pool = ANY($2)")
            .bind(client)
            .bind(pools)
            .execute(pg)
            .await?
            .rows_affected(),
    )
}

pub async fn interests(pg: &PgPool, client: Option<&str>) -> anyhow::Result<Vec<Interest>> {
    Ok(sqlx::query_as(
        "SELECT i.client, i.pool, i.until, i.created_at FROM interest i JOIN clients c ON c.name = i.client
         WHERE c.revoked_at IS NULL AND i.until > now() AND ($1::text IS NULL OR i.client = $1)
         ORDER BY i.client, i.pool",
    )
    .bind(client)
    .fetch_all(pg)
    .await?)
}

/// Credits spent for a client since `since`.
pub async fn spent(pg: &PgPool, client: &str, since: DateTime<Utc>) -> anyhow::Result<f64> {
    let (v,): (Option<f64>,) = sqlx::query_as(
        "SELECT sum(credits)::float8 FROM credit_ledger WHERE client = $1 AND ts >= $2",
    )
    .bind(client)
    .bind(since)
    .fetch_one(pg)
    .await?;
    Ok(v.unwrap_or(0.0))
}

/// A row for the owner, so the owner's own interest has a client to belong to.
/// Its token hash is random and never handed out.
pub async fn create_owner_row(pg: &PgPool) -> anyhow::Result<()> {
    let unusable = blake3::hash(uuid::Uuid::new_v4().as_bytes());
    sqlx::query(
        "INSERT INTO clients (name, token_hash, daily_credits, max_pools) VALUES ('owner', $1, 0, 1000)
         ON CONFLICT (name) DO NOTHING",
    )
    .bind(unusable.as_bytes().as_slice())
    .execute(pg)
    .await?;
    Ok(())
}
