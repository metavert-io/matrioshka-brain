//! Stored feature vectors.

use chrono::{DateTime, Utc};
use mb_features::{FeatureVector, N};
use mb_types::InstrumentId;
use sqlx::PgPool;

use crate::ts;

pub fn encode(values: &[f64; N]) -> Vec<u8> {
    let mut b = Vec::with_capacity(8 * N);
    for v in values {
        b.extend_from_slice(&v.to_bits().to_le_bytes());
    }
    b
}

pub fn decode(b: &[u8]) -> Option<[f64; N]> {
    if b.len() != 8 * N {
        return None;
    }
    let mut v = [0.0; N];
    for (i, c) in b.as_chunks::<8>().0.iter().enumerate() {
        v[i] = f64::from_bits(u64::from_le_bytes(*c));
    }
    Some(v)
}

pub async fn write(pg: &PgPool, registry: &[u8; 32], vs: &[FeatureVector]) -> anyhow::Result<()> {
    for chunk in vs.chunks(5000) {
        let at: Vec<DateTime<Utc>> = chunk.iter().map(|v| ts(v.at)).collect();
        let id: Vec<i32> = chunk.iter().map(|v| v.instrument.0 as i32).collect();
        let vals: Vec<Vec<u8>> = chunk.iter().map(|v| encode(&v.values)).collect();
        sqlx::query(
            "INSERT INTO features (at, instrument_id, registry, vals)
             SELECT a, i, $3, v FROM UNNEST($1::timestamptz[], $2::int4[], $4::bytea[]) AS t(a, i, v)
             ON CONFLICT DO NOTHING",
        )
        .bind(&at)
        .bind(&id)
        .bind(registry.as_slice())
        .bind(&vals)
        .execute(pg)
        .await?;
    }
    Ok(())
}

fn rows_to_vectors(rows: Vec<(DateTime<Utc>, i32, Vec<u8>)>) -> Vec<FeatureVector> {
    rows.into_iter()
        .filter_map(|(at, id, b)| {
            Some(FeatureVector {
                at: at.timestamp_micros(),
                instrument: InstrumentId(id as u32),
                values: decode(&b)?,
            })
        })
        .collect()
}

/// The vector in force at `at`: the latest boundary at or before it.
pub async fn at(
    pg: &PgPool,
    registry: &[u8; 32],
    id: InstrumentId,
    at: DateTime<Utc>,
) -> anyhow::Result<Option<FeatureVector>> {
    let rows: Vec<(DateTime<Utc>, i32, Vec<u8>)> = sqlx::query_as(
        "SELECT at, instrument_id, vals FROM features
         WHERE instrument_id = $1 AND registry = $2 AND at <= $3 AND at > $3 - INTERVAL '1 hour'
         ORDER BY at DESC LIMIT 1",
    )
    .bind(id.0 as i32)
    .bind(registry.as_slice())
    .bind(at)
    .fetch_all(pg)
    .await?;
    Ok(rows_to_vectors(rows).pop())
}

/// Vectors for one instrument in `[from, to]`, thinned to at most one per `step_s`.
pub async fn range(
    pg: &PgPool,
    registry: &[u8; 32],
    id: Option<InstrumentId>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    step_s: i64,
) -> anyhow::Result<Vec<FeatureVector>> {
    let rows: Vec<(DateTime<Utc>, i32, Vec<u8>)> = sqlx::query_as(
        "SELECT at, instrument_id, vals FROM features
         WHERE ($1::int4 IS NULL OR instrument_id = $1) AND registry = $2 AND at >= $3 AND at <= $4
           AND (extract(epoch FROM at)::bigint % $5) = 0
         ORDER BY at, instrument_id",
    )
    .bind(id.map(|i| i.0 as i32))
    .bind(registry.as_slice())
    .bind(from)
    .bind(to)
    .bind(step_s.max(10))
    .fetch_all(pg)
    .await?;
    Ok(rows_to_vectors(rows))
}
