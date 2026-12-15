//! Phase 6 persistence: shadow mode's simulations of paper intents
//! (`shadow_sims`, 6.9) and the round-trip measurements to the RPC and the
//! senders (`rpc_latency`, 6.7).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

/// One intent's shadow, beside its paper fill (see the migration for the
/// columns' meaning).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
pub struct ShadowRow {
    pub intent: i64,
    pub decided_us: i64,
    pub policy: String,
    pub instrument: i32,
    pub side: String,
    pub reason: String,
    pub simulated_at: DateTime<Utc>,
    pub outcome: String,
    pub why: String,
    pub detail: String,
    pub simulated_as: String,
    pub paper_ok: bool,
    pub paper_failure: String,
    pub paper_in: i64,
    pub paper_out: i64,
    pub paper_fees: i64,
    pub sim_in: Option<i64>,
    pub sim_out: Option<i64>,
    pub sim_fees: Option<i64>,
    pub balance_change: Option<i64>,
    pub out_diff_bps: Option<f64>,
    pub fees_diff_bps: Option<f64>,
    pub compute_units: Option<i64>,
    pub compute_limit: Option<i64>,
    pub intent_slot: i64,
    pub sim_slot: Option<i64>,
    pub rpc_calls: i32,
}

const COLS: &str = "intent, decided_us, policy, instrument, side, reason, simulated_at, \
    outcome, why, detail, simulated_as, paper_ok, paper_failure, paper_in, paper_out, \
    paper_fees, sim_in, sim_out, sim_fees, balance_change, out_diff_bps, fees_diff_bps, \
    compute_units, compute_limit, intent_slot, sim_slot, rpc_calls";

/// Stores a shadow; a second one for the same intent is ignored.
pub async fn insert(pg: &PgPool, r: &ShadowRow) -> anyhow::Result<bool> {
    let res = sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO shadow_sims ({COLS}) VALUES
         ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25,$26,$27)
         ON CONFLICT (intent, decided_us) DO NOTHING"
    )))
    .bind(r.intent)
    .bind(r.decided_us)
    .bind(&r.policy)
    .bind(r.instrument)
    .bind(&r.side)
    .bind(&r.reason)
    .bind(r.simulated_at)
    .bind(&r.outcome)
    .bind(&r.why)
    .bind(&r.detail)
    .bind(&r.simulated_as)
    .bind(r.paper_ok)
    .bind(&r.paper_failure)
    .bind(r.paper_in)
    .bind(r.paper_out)
    .bind(r.paper_fees)
    .bind(r.sim_in)
    .bind(r.sim_out)
    .bind(r.sim_fees)
    .bind(r.balance_change)
    .bind(r.out_diff_bps)
    .bind(r.fees_diff_bps)
    .bind(r.compute_units)
    .bind(r.compute_limit)
    .bind(r.intent_slot)
    .bind(r.sim_slot)
    .bind(r.rpc_calls)
    .execute(pg)
    .await?;
    Ok(res.rows_affected() > 0)
}

/// Shadows since `since`, newest first, at most `limit`.
pub async fn since(
    pg: &PgPool,
    since: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<ShadowRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM shadow_sims WHERE simulated_at >= $1
         ORDER BY simulated_at DESC, id DESC LIMIT $2"
    )))
    .bind(since)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// One target and method's round trips at one measurement.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
pub struct LatencyRow {
    pub measured_at: DateTime<Utc>,
    pub target: String,
    pub method: String,
    pub samples: i32,
    pub ok: i32,
    pub p50_ms: Option<f64>,
    pub p90_ms: Option<f64>,
    pub min_ms: Option<f64>,
    pub max_ms: Option<f64>,
    pub error: Option<String>,
}

const LAT_COLS: &str =
    "measured_at, target, method, samples, ok, p50_ms, p90_ms, min_ms, max_ms, error";

pub async fn insert_latency(pg: &PgPool, rows: &[LatencyRow]) -> anyhow::Result<()> {
    let mut tx = pg.begin().await?;
    for r in rows {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO rpc_latency ({LAT_COLS}) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)"
        )))
        .bind(r.measured_at)
        .bind(&r.target)
        .bind(&r.method)
        .bind(r.samples)
        .bind(r.ok)
        .bind(r.p50_ms)
        .bind(r.p90_ms)
        .bind(r.min_ms)
        .bind(r.max_ms)
        .bind(&r.error)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// The latest measurement (every row of the most recent `measured_at`).
pub async fn latest_latency(pg: &PgPool) -> anyhow::Result<Vec<LatencyRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LAT_COLS} FROM rpc_latency
         WHERE measured_at = (SELECT max(measured_at) FROM rpc_latency)
         ORDER BY id"
    )))
    .fetch_all(pg)
    .await?)
}

/// Measurements since `since`, oldest first (history for a chart).
pub async fn latency_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<Vec<LatencyRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LAT_COLS} FROM rpc_latency WHERE measured_at >= $1 ORDER BY measured_at, id"
    )))
    .bind(since)
    .fetch_all(pg)
    .await?)
}
