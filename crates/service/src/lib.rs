//! The service layer. Every capability is implemented once here; the HTTP
//! API (and later MCP and the CLI) are thin adapters over [`Service`].

pub mod agent;
pub mod anchors;
pub mod approvals;
pub mod calibrate;
pub mod chat;
pub mod chat_http;
pub mod community;
pub mod devnet;
pub mod exec;
pub mod features;
pub mod grounding;
pub mod http;
pub mod http_v1;
pub mod mandate;
pub mod mcp;
pub mod models;
pub mod propose;
pub mod screen;
pub mod settings;
pub mod shadow;
pub mod staging;
pub mod status;
pub mod tournament;
pub mod v1;
pub mod venues;

use std::sync::{Arc, RwLock};

use chrono::{Duration, Utc};
use mb_contracts::Event;
use mb_perceive::coingecko::CoinGecko;
use mb_store::{Store, jobs};
use serde_json::{Value, json};
use tokio::sync::broadcast;
use uuid::Uuid;

pub use community::owner::token_ok as owner_token_ok;
pub use features::{FeatureHub, Watched};
pub use status::{FeedState, Status};

#[derive(Clone)]
pub struct Service {
    pub store: Store,
    pub status: Arc<RwLock<Status>>,
    pub events: broadcast::Sender<Arc<Event>>,
    pub cg: CoinGecko,
    pub features: FeatureHub,
    /// Woken when a client's interest changes, so the universe refreshes.
    pub interest_changed: Arc<tokio::sync::Notify>,
    /// Woken when a proposed policy loads, so its pool gets attention now.
    pub policies_changed: Arc<tokio::sync::Notify>,
    /// Pools `/stream` clients are watching; the trade stream follows them.
    pub watched: Watched,
    clients: v1::ClientCache,
    owner_token: Arc<str>,
    data_dir: std::path::PathBuf,
    /// Running jobs, so a cancel can stop the work itself.
    running: Arc<std::sync::Mutex<std::collections::HashMap<Uuid, tokio::task::AbortHandle>>>,
    /// Credits reserved by client calls still in flight, so concurrent
    /// requests can't overrun a client's cap together.
    reserved: v1::Reserved,
    /// Control messages to the engine (policies, commands, kill switch);
    /// none when no engine link runs.
    pub engine_ctl: Option<tokio::sync::mpsc::UnboundedSender<mb_contracts::ToEngine>>,
    /// Asks the brain's measurement job to measure now (`POST /measure`);
    /// none when no job runs.
    pub measure_now: Option<shadow::MeasureTx>,
    /// The mandate panel's support (`GET|POST /mandate…`), or why it is off.
    pub mandates: mandate::Slot,
    /// The built-in chat's API key and endpoint (`chat.rs`).
    pub chat: chat::ChatConfig,
    /// The community edition's Developers program (keys, usage).
    pub dev: community::dev::Dev,
    /// Wrong owner tokens per visitor (`community::owner`).
    owner_tries: community::owner::Tries,
}

/// Who is calling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caller {
    Owner,
    Public,
}

#[derive(Debug)]
pub enum ServiceError {
    Forbidden,
    /// A client or owner token is required.
    Unauthorized,
    NotFound(String),
    BadRequest(String),
    /// The client's daily credit cap would be exceeded.
    OverBudget(String),
    /// An agent token that is unknown or revoked.
    BadToken(String),
    /// The caller's scope doesn't allow this.
    Scope(String),
    /// The object is in a state that refuses this (e.g. leased by another agent).
    Conflict(String),
    Internal(anyhow::Error),
}

impl From<anyhow::Error> for ServiceError {
    fn from(e: anyhow::Error) -> Self {
        ServiceError::Internal(e)
    }
}

pub type Result<T> = std::result::Result<T, ServiceError>;

impl Service {
    pub fn new(
        store: Store,
        cg: CoinGecko,
        owner_token: &str,
        data_dir: std::path::PathBuf,
        status: Arc<RwLock<Status>>,
        events: broadcast::Sender<Arc<Event>>,
        features: FeatureHub,
    ) -> Self {
        Service {
            store,
            status,
            events,
            cg,
            features,
            interest_changed: Default::default(),
            policies_changed: Default::default(),
            watched: Default::default(),
            clients: Default::default(),
            owner_token: owner_token.into(),
            data_dir,
            running: Default::default(),
            reserved: Default::default(),
            engine_ctl: None,
            measure_now: None,
            mandates: Err("the mandate isn't set up in this process".into()),
            chat: chat::ChatConfig::from_env(),
            dev: Default::default(),
            owner_tries: Default::default(),
        }
    }

    /// Constant-time comparison of a presented bearer token. A visitor
    /// whose wrong owner tokens reached `community::owner::OWNER_TRIES` in
    /// its window is refused even the right one until the window lets
    /// another try in (threat model TM-3).
    pub fn caller(&self, bearer: Option<&str>) -> Caller {
        match bearer {
            Some(t)
                if !self.owner_token.is_empty()
                    && community::owner::owner_try(t)
                    && self
                        .owner_tries
                        .check(|| ct_eq(t.as_bytes(), self.owner_token.as_bytes())) =>
            {
                Caller::Owner
            }
            _ => Caller::Public,
        }
    }

    pub fn status(&self) -> Value {
        let mut s = self.status.read().unwrap().clone();
        s.governor = self.cg.gov.stats();
        s.refresh_derived();
        serde_json::to_value(s).unwrap_or(Value::Null)
    }

    pub async fn universe(&self) -> Result<Value> {
        let pools = mb_store::universe::pools(&self.store.pg).await?;
        Ok(json!({ "pools": pools }))
    }

    /// Evidence metadata plus the original payload (parsed when it is JSON;
    /// stream batches are returned as an array of their messages).
    pub async fn evidence(&self, hash_hex: &str, raw: bool) -> Result<Value> {
        let hash = mb_contracts::hex32::decode(hash_hex)
            .ok_or_else(|| ServiceError::BadRequest("expected a 64-character hex hash".into()))?;
        let meta = self
            .store
            .evidence
            .meta(&hash)
            .await?
            .ok_or_else(|| ServiceError::NotFound("no such evidence".into()))?;
        let bytes = self.store.evidence.read(&hash).await?;
        let body = if raw {
            Value::String(String::from_utf8_lossy(&bytes).into_owned())
        } else if meta.items > 1 || meta.params["format"] == "jsonl" {
            Value::Array(
                bytes
                    .split(|b| *b == b'\n')
                    .filter(|l| !l.is_empty())
                    .map(|l| serde_json::from_slice(l).unwrap_or(Value::Null))
                    .collect(),
            )
        } else {
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
        };
        Ok(json!({ "meta": meta, "verified": true, "body": body }))
    }

    pub async fn recent_evidence(&self, limit: i64) -> Result<Value> {
        Ok(json!({ "evidence": self.store.evidence.recent(limit.clamp(1, 200)).await? }))
    }

    pub async fn telemetry(&self, keys: &[String], hours: i64, bucket_s: i64) -> Result<Value> {
        if keys.is_empty() || keys.len() > 20 {
            return Err(ServiceError::BadRequest("1–20 keys".into()));
        }
        let since = Utc::now() - Duration::hours(hours.clamp(1, 24 * 31));
        let series = self
            .store
            .telemetry_series(keys, since, bucket_s.clamp(10, 86_400))
            .await?;
        Ok(
            json!({ "series": series.into_iter().map(|(k, v)| json!({"key": k, "points": v})).collect::<Vec<_>>() }),
        )
    }

    /// Upstream request latency (p50, p95 in ms) per source.
    pub async fn latency(&self, hours: i64, bucket_s: i64) -> Result<Value> {
        let since = Utc::now() - Duration::hours(hours.clamp(1, 24 * 31));
        let rows = self
            .store
            .latency_series(since, bucket_s.clamp(60, 86_400))
            .await?;
        let mut by: std::collections::BTreeMap<String, Vec<Value>> = Default::default();
        for (src, t, p50, p95, n) in rows {
            by.entry(src).or_default().push(json!([t, p50, p95, n]));
        }
        Ok(
            json!({ "series": by.into_iter().map(|(k, v)| json!({"source": k, "points": v})).collect::<Vec<_>>() }),
        )
    }

    // ---- jobs ----

    pub async fn start_probe(&self, caller: Caller, stream_seconds: u64) -> Result<Uuid> {
        if caller != Caller::Owner {
            return Err(ServiceError::Forbidden);
        }
        let id = jobs::create(
            &self.store.pg,
            "probe_coingecko",
            json!({ "stream_seconds": stream_seconds }),
        )
        .await?;
        let svc = self.clone();
        tokio::spawn(async move {
            let _ = jobs::start(&svc.store.pg, id).await;
            let pg = svc.store.pg.clone();
            let cg = svc.cg.clone();
            // The probe runs as its own task so a cancel can abort it, which
            // also closes any stream it has open.
            let work = tokio::spawn(async move {
                let progress = move |s: String| {
                    let pg = pg.clone();
                    tokio::spawn(async move {
                        let _ = jobs::progress(&pg, id, &s).await;
                    });
                };
                mb_perceive::coingecko::probe::run(&cg, stream_seconds.clamp(5, 120), &progress)
                    .await
            });
            svc.running.lock().unwrap().insert(id, work.abort_handle());
            let joined = work.await;
            svc.running.lock().unwrap().remove(&id);
            let Ok(r) = joined else {
                return; // cancelled: the job keeps its cancelled state
            };
            let out = match r {
                Ok(report) => {
                    let v = serde_json::to_value(&report).unwrap_or(Value::Null);
                    let dir = svc.data_dir.join("probe");
                    let _ = tokio::fs::create_dir_all(&dir).await;
                    let path = dir.join(format!(
                        "coingecko-{}.json",
                        report.started_at.format("%Y%m%dT%H%M%SZ")
                    ));
                    let _ =
                        tokio::fs::write(&path, serde_json::to_vec_pretty(&v).unwrap_or_default())
                            .await;
                    Ok(v)
                }
                Err(e) => Err(e.to_string()),
            };
            let _ = jobs::finish(&svc.store.pg, id, out).await;
        });
        Ok(id)
    }

    pub async fn job(&self, id: Uuid) -> Result<Value> {
        let j = jobs::get(&self.store.pg, id)
            .await?
            .ok_or_else(|| ServiceError::NotFound("no such job".into()))?;
        Ok(serde_json::to_value(j).unwrap_or(Value::Null))
    }

    pub async fn jobs(&self) -> Result<Value> {
        Ok(json!({ "jobs": jobs::list(&self.store.pg, 50).await? }))
    }

    pub async fn cancel_job(&self, caller: Caller, id: Uuid) -> Result<Value> {
        if caller != Caller::Owner {
            return Err(ServiceError::Forbidden);
        }
        let cancelled = jobs::cancel(&self.store.pg, id).await?;
        if let Some(h) = self.running.lock().unwrap().remove(&id) {
            h.abort();
        }
        Ok(json!({ "cancelled": cancelled }))
    }
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
