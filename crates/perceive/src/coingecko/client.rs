//! REST client: every call goes through the governor, is stored as evidence
//! and is written to the credit ledger.

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use mb_store::{NewEvidence, Store};
use mb_types::{Ts, now_us};
use serde_json::Value;

use crate::governor::{Denied, Governor, Priority};

const BASE: &str = "https://pro-api.coingecko.com/api/v3";
/// The largest answer read: a longer one is an error, stopped there and
/// never read whole (threat model TM-35).
const MAX_ANSWER: usize = 32 << 20;

#[derive(Clone)]
pub struct CoinGecko {
    http: reqwest::Client,
    key: Arc<str>,
    base: Arc<str>,
    ws_url: Arc<str>,
    pub gov: Arc<Governor>,
    store: Store,
}

/// A successful response with its evidence.
#[derive(Debug, Clone)]
pub struct Fetched {
    pub json: Value,
    pub evidence: [u8; 32],
    pub received_at: Ts,
    pub latency_ms: u32,
    pub status: u16,
    pub bytes: usize,
}

#[derive(Debug)]
pub enum FetchError {
    Denied(Denied),
    Http { status: u16, body: String },
    Network(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::Denied(d) => write!(f, "not sent: {d}"),
            FetchError::Http { status, body } => write!(
                f,
                "HTTP {status}: {}",
                body.chars().take(200).collect::<String>()
            ),
            FetchError::Network(e) => write!(f, "network: {e}"),
        }
    }
}
impl std::error::Error for FetchError {}

impl CoinGecko {
    pub fn new(key: &str, gov: Arc<Governor>, store: Store) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent("matrioshka-brain/0.1")
            .build()
            .expect("http client");
        CoinGecko {
            http,
            key: key.into(),
            base: BASE.into(),
            ws_url: super::ws::URL.into(),
            gov,
            store,
        }
    }

    /// Points the client somewhere else (tests: a fake CoinGecko). `None`
    /// keeps the production address.
    pub fn with_urls(mut self, rest: Option<&str>, ws: Option<&str>) -> Self {
        if let Some(r) = rest {
            self.base = r.trim_end_matches('/').into();
        }
        if let Some(w) = ws {
            self.ws_url = w.into();
        }
        self
    }

    /// Whether there is a key to ask with. Without one nothing is sent.
    pub fn has_key(&self) -> bool {
        !self.key.is_empty()
    }

    /// The stream's address.
    pub fn ws_url(&self) -> &str {
        &self.ws_url
    }

    /// GET `path` (relative to the API base). `endpoint` is the path template
    /// used for ledger and evidence labels, e.g. "/onchain/networks/{n}/pools/multi/{a}".
    pub async fn get(
        &self,
        endpoint: &str,
        path: &str,
        query: &[(&str, String)],
        prio: Priority,
    ) -> Result<Fetched, FetchError> {
        if !self.has_key() {
            return Err(FetchError::Denied(Denied::NoKey));
        }
        let mut attempt = 0u32;
        loop {
            let reservation = self
                .gov
                .acquire(prio, 1.0)
                .await
                .map_err(FetchError::Denied)?;
            let started = Instant::now();
            let res = self
                .http
                .get(format!("{}{}", self.base, path))
                .header("x-cg-pro-api-key", &*self.key)
                .header("accept", "application/json")
                .query(query)
                .send()
                .await;
            let res = match res {
                Ok(r) => r,
                Err(e) if attempt < 2 => {
                    attempt += 1;
                    tracing::debug!(endpoint, error = %e, "retrying after network error");
                    tokio::time::sleep(Duration::from_millis(500 << attempt)).await;
                    continue;
                }
                Err(e) => return Err(FetchError::Network(e.to_string())),
            };
            let status = res.status().as_u16();
            // Read up to MAX_ANSWER only (threat model TM-35).
            let body = crate::solana::rpc::read_capped(res, MAX_ANSWER)
                .await
                .map_err(|e| FetchError::Network(crate::solana::rpc::strip_url(&e)))?;
            let latency_ms = started.elapsed().as_millis() as u32;
            let received_at = now_us();
            let ok = (200..300).contains(&status);
            // Charged calls: successful responses. Errors are logged at zero cost.
            let credits = if ok { 1.0 } else { 0.0 };
            reservation.settle(credits, false);
            let params = serde_json::json!(
                query
                    .iter()
                    .map(|(k, v)| (k.to_string(), Value::String(v.clone())))
                    .collect::<serde_json::Map<_, _>>()
            );
            let evidence = self
                .store
                .evidence
                .put(NewEvidence {
                    source: "coingecko_rest",
                    endpoint,
                    params: serde_json::json!({ "path": path, "query": params }),
                    status: status as i32,
                    fetched_at: Utc::now(),
                    latency_ms: Some(latency_ms as i32),
                    items: 1,
                    bytes: &body,
                })
                .await
                .map_err(|e| FetchError::Network(format!("evidence store: {e}")))?;
            if let Err(e) = self
                .store
                .credit(
                    Utc::now(),
                    "coingecko",
                    endpoint,
                    prio.as_str(),
                    credits as f32,
                    Some(status as i32),
                    Some(&evidence),
                )
                .await
            {
                tracing::warn!(error = %e, "credit ledger write failed");
            }
            if (status == 429 || status >= 500) && attempt < 3 {
                attempt += 1;
                let wait = Duration::from_secs(2u64.pow(attempt));
                tracing::warn!(endpoint, status, ?wait, "backing off");
                tokio::time::sleep(wait).await;
                continue;
            }
            if !ok {
                return Err(FetchError::Http {
                    status,
                    body: String::from_utf8_lossy(&body).into_owned(),
                });
            }
            let json: Value = serde_json::from_slice(&body).map_err(|e| FetchError::Http {
                status,
                body: format!("invalid JSON: {e}"),
            })?;
            return Ok(Fetched {
                json,
                evidence,
                received_at,
                latency_ms,
                status,
                bytes: body.len(),
            });
        }
    }

    /// Provider-reported usage for this key: (used this month, monthly limit).
    /// The `/key` endpoint is not metered; it is not run through the budget.
    pub async fn key_usage(&self) -> Result<(f64, f64), FetchError> {
        if !self.has_key() {
            return Err(FetchError::Denied(Denied::NoKey));
        }
        let res = self
            .http
            .get(format!("{}/key", self.base))
            .header("x-cg-pro-api-key", &*self.key)
            .send()
            .await
            .map_err(|e| FetchError::Network(e.to_string()))?;
        let status = res.status().as_u16();
        let v: Value = res
            .json()
            .await
            .map_err(|e| FetchError::Network(e.to_string()))?;
        if status != 200 {
            return Err(FetchError::Http {
                status,
                body: v.to_string(),
            });
        }
        let used = v["current_total_monthly_calls"].as_f64().unwrap_or(0.0);
        let limit = v["monthly_call_credit"].as_f64().unwrap_or(0.0);
        self.gov.reconcile(used, limit, Utc::now());
        Ok((used, limit))
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn key(&self) -> &str {
        &self.key
    }
}
