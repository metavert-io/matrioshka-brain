//! Persistence: PostgreSQL + TimescaleDB for everything queryable, and a
//! content-addressed evidence store on disk for the raw bytes behind every
//! observation.

pub mod anchors;
pub mod approvals;
pub mod chat;
pub mod clients;
pub mod community;
pub mod community_ask;
pub mod community_backfill;
pub mod community_breadth;
pub mod community_chart;
pub mod community_culture;
pub mod community_cvp;
pub mod community_dev;
pub mod community_facts;
pub mod community_fast;
pub mod community_forensics;
pub mod community_forensics_life;
pub mod community_forensics_paths;
pub mod community_forensics_patterns;
pub mod community_forensics_validation;
pub mod community_go;
pub mod community_lab;
pub mod community_narr_views;
pub mod community_narratives;
pub mod community_narratives_ui;
pub mod community_narratives_viz;
pub mod community_ownership;
pub mod community_pof;
pub mod community_receipts;
pub mod community_share;
pub mod community_substance;
pub mod community_viral;
pub mod community_wallets;
pub mod community_watch;
pub mod dexes;
pub mod events;
pub mod evidence;
pub mod exec;
pub mod features;
pub mod jobs;
pub mod market;
pub mod mind;
pub mod models;
pub mod regime;
pub mod shadow;
pub mod tournament;
pub mod universe;
pub mod usage;
pub mod venues;

use std::path::PathBuf;

use anyhow::Context;
use chrono::{DateTime, TimeZone, Utc};
use sqlx::postgres::{PgPool, PgPoolOptions};

pub use evidence::{EvidenceMeta, EvidenceStore, NewEvidence};

/// Database and evidence store handles. Cheap to clone.
#[derive(Clone)]
pub struct Store {
    pub pg: PgPool,
    pub evidence: EvidenceStore,
}

impl Store {
    pub async fn connect(database_url: &str, data_dir: impl Into<PathBuf>) -> anyhow::Result<Self> {
        let pg = PgPoolOptions::new()
            .max_connections(16)
            .acquire_timeout(std::time::Duration::from_secs(10))
            .connect(database_url)
            .await
            .context("connecting to PostgreSQL")?;
        let data_dir = data_dir.into();
        let evidence = EvidenceStore::new(pg.clone(), data_dir.join("evidence"));
        Ok(Store { pg, evidence })
    }

    pub async fn migrate(&self) -> anyhow::Result<()> {
        sqlx::migrate!("../../migrations")
            .run(&self.pg)
            .await
            .context("running migrations")?;
        Ok(())
    }

    /// Writes one telemetry sample per (key, value).
    pub async fn telemetry(
        &self,
        at: DateTime<Utc>,
        samples: &[(String, f64)],
    ) -> anyhow::Result<()> {
        if samples.is_empty() {
            return Ok(());
        }
        let keys: Vec<&str> = samples.iter().map(|s| s.0.as_str()).collect();
        let vals: Vec<f64> = samples.iter().map(|s| s.1).collect();
        sqlx::query("INSERT INTO telemetry (ts, key, value) SELECT $1, k, v FROM UNNEST($2::text[], $3::float8[]) AS t(k, v)")
            .bind(at)
            .bind(&keys)
            .bind(&vals)
            .execute(&self.pg)
            .await?;
        Ok(())
    }

    /// Telemetry series for charts: (unix seconds, value) per key, newest
    /// last, averaged into `bucket_s` buckets.
    pub async fn telemetry_series(
        &self,
        keys: &[String],
        since: DateTime<Utc>,
        bucket_s: i64,
    ) -> anyhow::Result<Vec<(String, Vec<(i64, f64)>)>> {
        let rows: Vec<(String, f64, f64)> = sqlx::query_as(
            "SELECT key, extract(epoch FROM time_bucket(make_interval(secs => $3), ts))::float8 AS b, avg(value)
             FROM telemetry WHERE key = ANY($1) AND ts >= $2 GROUP BY key, b ORDER BY key, b",
        )
        .bind(keys)
        .bind(since)
        .bind(bucket_s as f64)
        .fetch_all(&self.pg)
        .await?;
        let mut out: Vec<(String, Vec<(i64, f64)>)> =
            keys.iter().map(|k| (k.clone(), vec![])).collect();
        for (k, b, v) in rows {
            if let Some(slot) = out.iter_mut().find(|(kk, _)| *kk == k) {
                slot.1.push((b as i64, v));
            }
        }
        Ok(out)
    }

    /// Request latency percentiles per source and time bucket, from the
    /// evidence rows (every REST call is recorded there with its latency).
    pub async fn latency_series(
        &self,
        since: DateTime<Utc>,
        bucket_s: i64,
    ) -> anyhow::Result<Vec<(String, i64, f64, f64, i64)>> {
        let rows: Vec<(String, f64, f64, f64, i64)> = sqlx::query_as(
            "SELECT source, extract(epoch FROM time_bucket(make_interval(secs => $2), fetched_at))::float8 AS b,
                    percentile_cont(0.5) WITHIN GROUP (ORDER BY latency_ms)::float8,
                    percentile_cont(0.95) WITHIN GROUP (ORDER BY latency_ms)::float8,
                    count(*)
             FROM evidence WHERE fetched_at >= $1 AND latency_ms IS NOT NULL
             GROUP BY source, b ORDER BY source, b",
        )
        .bind(since)
        .bind(bucket_s as f64)
        .fetch_all(&self.pg)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(s, b, p50, p95, n)| (s, b as i64, p50, p95, n))
            .collect())
    }

    /// Records a credit-costing call or stream message batch.
    #[allow(clippy::too_many_arguments)] // one column each in the ledger row
    pub async fn credit(
        &self,
        at: DateTime<Utc>,
        provider: &str,
        endpoint: &str,
        priority: &str,
        credits: f32,
        status: Option<i32>,
        evidence: Option<&[u8; 32]>,
    ) -> anyhow::Result<()> {
        sqlx::query("INSERT INTO credit_ledger (ts, provider, endpoint, priority, credits, status, evidence) VALUES ($1,$2,$3,$4,$5,$6,$7)")
            .bind(at)
            .bind(provider)
            .bind(endpoint)
            .bind(priority)
            .bind(credits)
            .bind(status)
            .bind(evidence.map(|h| h.to_vec()))
            .execute(&self.pg)
            .await?;
        Ok(())
    }

    /// Credits spent by provider since `since`.
    pub async fn credits_since(&self, provider: &str, since: DateTime<Utc>) -> anyhow::Result<f64> {
        let (v,): (Option<f64>,) = sqlx::query_as(
            "SELECT sum(credits)::float8 FROM credit_ledger WHERE provider = $1 AND ts >= $2",
        )
        .bind(provider)
        .bind(since)
        .fetch_one(&self.pg)
        .await?;
        Ok(v.unwrap_or(0.0))
    }

    /// Credits spent on endpoints matching a LIKE pattern since `since`.
    pub async fn credits_since_like(
        &self,
        provider: &str,
        pattern: &str,
        since: DateTime<Utc>,
    ) -> anyhow::Result<f64> {
        let (v,): (Option<f64>,) = sqlx::query_as("SELECT sum(credits)::float8 FROM credit_ledger WHERE provider = $1 AND endpoint LIKE $2 AND ts >= $3")
            .bind(provider)
            .bind(pattern)
            .bind(since)
            .fetch_one(&self.pg)
            .await?;
        Ok(v.unwrap_or(0.0))
    }

    pub async fn gap(
        &self,
        at: DateTime<Utc>,
        feed: &str,
        missing: Option<i64>,
        reason: &str,
    ) -> anyhow::Result<()> {
        sqlx::query("INSERT INTO gaps (ts, feed, missing, reason) VALUES ($1,$2,$3,$4)")
            .bind(at)
            .bind(feed)
            .bind(missing)
            .bind(reason)
            .execute(&self.pg)
            .await?;
        Ok(())
    }
}

/// Microseconds since the epoch to a database timestamp.
pub fn ts(us: i64) -> DateTime<Utc> {
    Utc.timestamp_micros(us).single().unwrap_or_default()
}
