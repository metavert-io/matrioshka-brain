//! Community edition: Wallet Forensics' validation suite and pairwise model
//! (migration 9039; spec docs/forensics-validation.md): each pass's
//! report, the measured error rates it writes into
//! `community_forensics_validation` (9038) when its sample is large enough,
//! the training export for the trainer, and the installed pairwise models.
//! The suite itself is `mb_service::community::forensics::{validate, vjob}`.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

/// Pairs exports kept (the latest).
pub const KEEP_EXPORTS: i64 = 4;

/// One measured cell (a link type at a strength) to write.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Cell {
    #[serde(rename = "type")]
    pub kind: String,
    pub strength: String,
    pub method: String,
    pub precision_rate: f64,
    pub error_rate: f64,
    pub n: i32,
    pub base_rate: Option<f64>,
    pub report: Value,
}

/// A training export to keep.
pub struct NewPairs<'a> {
    pub rows: i32,
    pub meta: &'a Value,
    pub csv: &'a [u8],
}

/// A pass to store.
pub struct NewReport<'a> {
    pub method: &'a str,
    pub suite: &'a str,
    pub measured_at: DateTime<Utc>,
    pub trigger: &'a str,
    pub state: &'a str,
    pub from_at: Option<DateTime<Utc>>,
    pub split_at: Option<DateTime<Utc>>,
    pub to_at: Option<DateTime<Utc>>,
    pub passed: &'a [String],
    pub independent: &'a [String],
    pub model: Option<&'a str>,
    pub model_passed: bool,
    pub evidence: Option<&'a [u8]>,
    pub report: &'a Value,
    pub internal: &'a Value,
    pub markdown: &'a str,
    /// Written only for a `measured` pass.
    pub cells: &'a [Cell],
    pub pairs: Option<NewPairs<'a>>,
}

/// Stores a pass, its measured cells and its export in one transaction;
/// older exports past [`KEEP_EXPORTS`] are removed.
pub async fn insert_report(pg: &PgPool, r: &NewReport<'_>) -> anyhow::Result<i64> {
    let mut tx = pg.begin().await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO community_forensics_reports
             (method, suite, measured_at, trigger, state, from_at, split_at, to_at, passed,
              independent, model, model_passed, evidence, report, internal, markdown)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)
         RETURNING id",
    )
    .bind(r.method)
    .bind(r.suite)
    .bind(r.measured_at)
    .bind(r.trigger)
    .bind(r.state)
    .bind(r.from_at)
    .bind(r.split_at)
    .bind(r.to_at)
    .bind(r.passed)
    .bind(r.independent)
    .bind(r.model)
    .bind(r.model_passed)
    .bind(r.evidence)
    .bind(r.report)
    .bind(r.internal)
    .bind(r.markdown)
    .fetch_one(&mut *tx)
    .await?;
    if r.state == "measured" {
        for c in r.cells {
            sqlx::query(
                "INSERT INTO community_forensics_validation
                     (type, strength, method, precision_rate, error_rate, n, base_rate,
                      measured_at, report, report_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
            )
            .bind(&c.kind)
            .bind(&c.strength)
            .bind(&c.method)
            .bind(c.precision_rate.clamp(0.0, 1.0))
            .bind(c.error_rate.clamp(0.0, 1.0))
            .bind(c.n)
            .bind(c.base_rate)
            .bind(r.measured_at)
            .bind(&c.report)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
    }
    if let Some(p) = &r.pairs {
        sqlx::query(
            "INSERT INTO community_forensics_pairs (report_id, rows, meta, csv, created_at)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(id)
        .bind(p.rows)
        .bind(p.meta)
        .bind(p.csv)
        .bind(r.measured_at)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM community_forensics_pairs WHERE report_id NOT IN
                 (SELECT report_id FROM community_forensics_pairs ORDER BY report_id DESC LIMIT $1)",
        )
        .bind(KEEP_EXPORTS)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(id)
}

/// A stored pass.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Report {
    pub id: i64,
    pub method: String,
    pub suite: String,
    pub measured_at: DateTime<Utc>,
    pub trigger: String,
    pub state: String,
    pub from_at: Option<DateTime<Utc>>,
    pub split_at: Option<DateTime<Utc>>,
    pub to_at: Option<DateTime<Utc>>,
    pub passed: Vec<String>,
    pub independent: Vec<String>,
    pub model: Option<String>,
    pub model_passed: bool,
    pub evidence: Option<Vec<u8>>,
    pub report: Value,
    pub internal: Value,
    pub markdown: String,
}

const REPORT_COLS: &str =
    "id, method, suite, measured_at, trigger, state, from_at, split_at, to_at,
     passed, independent, model, model_passed, evidence, report, internal, markdown";

/// The latest pass (any state).
pub async fn latest_report(pg: &PgPool) -> anyhow::Result<Option<Report>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {REPORT_COLS} FROM community_forensics_reports ORDER BY id DESC LIMIT 1"
    )))
    .fetch_optional(pg)
    .await?)
}

/// The latest pass that looked at the measurements (`measured` or
/// `not_enough`: a failed pass compared nothing), for drift: a cell lost
/// since is reported once, by the first pass that can't measure it.
pub async fn latest_compared(pg: &PgPool) -> anyhow::Result<Option<i64>> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM community_forensics_reports WHERE state <> 'failed'
         ORDER BY id DESC LIMIT 1",
    )
    .fetch_optional(pg)
    .await?)
}

/// The latest pass that measured something within the last `max_age_days`
/// (by the database's clock).
pub async fn latest_measured(pg: &PgPool, max_age_days: i64) -> anyhow::Result<Option<Report>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {REPORT_COLS} FROM community_forensics_reports
         WHERE state = 'measured' AND measured_at >= now() - make_interval(days => $1::int)
         ORDER BY id DESC LIMIT 1"
    )))
    .bind(max_age_days)
    .fetch_optional(pg)
    .await?)
}

/// The family pairs the latest fresh measured pass showed close to
/// independent (what the two-family bar may count).
pub async fn independent_fresh(pg: &PgPool, max_age_days: i64) -> anyhow::Result<Vec<String>> {
    let got: Option<Vec<String>> = sqlx::query_scalar(
        "SELECT independent FROM community_forensics_reports
         WHERE state = 'measured' AND measured_at >= now() - make_interval(days => $1::int)
         ORDER BY id DESC LIMIT 1",
    )
    .bind(max_age_days)
    .fetch_optional(pg)
    .await?;
    Ok(got.unwrap_or_default())
}

/// The latest measurement per type and strength measured within the last
/// `max_age_days` (older ones no longer count: drift).
pub async fn validation_fresh(
    pg: &PgPool,
    max_age_days: i64,
) -> anyhow::Result<Vec<crate::community_forensics::Measured>> {
    Ok(sqlx::query_as(
        "SELECT DISTINCT ON (type, strength) type, strength, method, precision_rate, error_rate, n,
                base_rate, measured_at
         FROM community_forensics_validation
         WHERE measured_at >= now() - make_interval(days => $1::int)
         ORDER BY type, strength, measured_at DESC, id DESC",
    )
    .bind(max_age_days)
    .fetch_all(pg)
    .await?)
}

/// A cell's latest measurement with what it was measured from (drift).
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct LastCell {
    #[sqlx(rename = "type")]
    #[serde(rename = "type")]
    pub kind: String,
    pub strength: String,
    pub precision_rate: f64,
    pub n: i32,
    pub measured_at: DateTime<Utc>,
    pub report: Value,
    /// The pass that measured it (null for measurements written before
    /// migration 9039).
    pub report_id: Option<i64>,
}

/// Every cell's latest measurement (any age).
pub async fn last_cells(pg: &PgPool) -> anyhow::Result<Vec<LastCell>> {
    Ok(sqlx::query_as(
        "SELECT DISTINCT ON (type, strength) type, strength, precision_rate, n, measured_at, report,
                report_id
         FROM community_forensics_validation
         ORDER BY type, strength, measured_at DESC, id DESC",
    )
    .fetch_all(pg)
    .await?)
}

/// The latest training export: its report, rows, sidecar and bytes.
pub async fn latest_pairs(pg: &PgPool) -> anyhow::Result<Option<(i64, i32, Value, Vec<u8>)>> {
    Ok(sqlx::query_as(
        "SELECT report_id, rows, meta, csv FROM community_forensics_pairs
         ORDER BY report_id DESC LIMIT 1",
    )
    .fetch_optional(pg)
    .await?)
}

/// An installed pairwise model.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Model {
    pub hash: String,
    pub name: String,
    #[serde(skip)]
    pub manifest: Vec<u8>,
    #[serde(skip)]
    pub model: Vec<u8>,
    #[serde(skip)]
    pub test_vectors: Vec<u8>,
    pub report: Value,
    pub installed_at: DateTime<Utc>,
    pub installed_by: String,
}

/// Installs a model (installing the same files again moves it to the top).
pub async fn put_model(pg: &PgPool, m: &Model) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_forensics_models
             (hash, name, manifest, model, test_vectors, report, installed_at, installed_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (hash) DO UPDATE SET installed_at = EXCLUDED.installed_at,
             installed_by = EXCLUDED.installed_by, report = EXCLUDED.report",
    )
    .bind(&m.hash)
    .bind(&m.name)
    .bind(&m.manifest)
    .bind(&m.model)
    .bind(&m.test_vectors)
    .bind(&m.report)
    .bind(m.installed_at)
    .bind(&m.installed_by)
    .execute(pg)
    .await?;
    Ok(())
}

/// The latest installed model.
pub async fn latest_model(pg: &PgPool) -> anyhow::Result<Option<Model>> {
    Ok(sqlx::query_as(
        "SELECT hash, name, manifest, model, test_vectors, report, installed_at, installed_by
         FROM community_forensics_models ORDER BY installed_at DESC, hash LIMIT 1",
    )
    .fetch_optional(pg)
    .await?)
}
