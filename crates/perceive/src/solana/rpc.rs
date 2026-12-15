//! Minimal Solana JSON-RPC client (no SDK dependency).

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use mb_types::Pubkey;
use serde_json::{Value, json};

use super::meter::UsageMeter;

#[derive(Clone)]
pub struct Rpc {
    http: reqwest::Client,
    url: String,
    meter: Option<Arc<UsageMeter>>,
}

#[derive(Debug, Clone)]
pub struct Account {
    pub owner: Pubkey,
    pub lamports: u64,
    pub data: Vec<u8>,
}

impl Rpc {
    pub fn new(url: String) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .expect("http client");
        Rpc {
            http,
            url,
            meter: None,
        }
    }

    /// Counts every request this client makes (see `meter`).
    pub fn with_meter(mut self, meter: Arc<UsageMeter>) -> Self {
        self.meter = Some(meter);
        self
    }

    /// Returns the `result` value; errors carry the RPC error message.
    pub async fn call(&self, method: &str, params: Value) -> anyhow::Result<Value> {
        Ok(self.call_raw(method, params).await?.result)
    }

    /// Like `call`, but also returns the response bytes and latency, so the
    /// caller can store them as evidence.
    /// Rate limits (429) and server errors are retried up to three times.
    pub async fn call_raw(&self, method: &str, params: Value) -> anyhow::Result<RawResponse> {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let mut wait = Duration::from_millis(400);
        for attempt in 0..4 {
            let started = std::time::Instant::now();
            let res = self
                .http
                .post(&self.url)
                .json(&body)
                .send()
                .await
                .map_err(|e| anyhow::anyhow!("{method}: {}", strip_url(&e.to_string())))?;
            let status = res.status();
            // A request refused for the plan's limit is not billed.
            if status.as_u16() != 429
                && let Some(m) = &self.meter
            {
                m.rpc_call(method);
            }
            let text = res
                .text()
                .await
                .map_err(|e| anyhow::anyhow!("{method}: {}", strip_url(&e.to_string())))?;
            if (status.as_u16() == 429 || status.is_server_error()) && attempt < 3 {
                tokio::time::sleep(wait).await;
                wait *= 2;
                continue;
            }
            let v: Value = serde_json::from_str(&text).map_err(|_| {
                anyhow::anyhow!("{method}: HTTP {status}, not JSON: {}", excerpt(&text))
            })?;
            if let Some(err) = v.get("error") {
                anyhow::bail!("{method}: {err}");
            }
            anyhow::ensure!(status.is_success(), "{method}: HTTP {status}");
            return Ok(RawResponse {
                result: v["result"].clone(),
                bytes: text.into_bytes(),
                latency_ms: started.elapsed().as_millis() as u32,
            });
        }
        unreachable!("the last attempt returns")
    }

    pub async fn slot(&self) -> anyhow::Result<u64> {
        let v = self
            .call("getSlot", json!([{ "commitment": "confirmed" }]))
            .await?;
        parse_slot(&v)
    }

    /// Up to 100 accounts per call.
    pub async fn multiple_accounts(
        &self,
        keys: &[Pubkey],
    ) -> anyhow::Result<(u64, Vec<Option<Account>>)> {
        let r = self.multiple_accounts_raw(keys).await?;
        Ok(parse_multiple_accounts(&r.result))
    }

    /// `getMultipleAccounts` with its raw response (parse with `parse_multiple_accounts`).
    pub async fn multiple_accounts_raw(&self, keys: &[Pubkey]) -> anyhow::Result<RawResponse> {
        let ks: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
        self.call_raw(
            "getMultipleAccounts",
            json!([ks, { "encoding": "base64", "commitment": "confirmed" }]),
        )
        .await
    }
}

/// A JSON-RPC response: its `result`, the bytes as received, and the latency.
pub struct RawResponse {
    pub result: Value,
    pub bytes: Vec<u8>,
    pub latency_ms: u32,
}

pub fn parse_slot(v: &Value) -> anyhow::Result<u64> {
    v.as_u64()
        .ok_or_else(|| anyhow::anyhow!("getSlot: not a number"))
}

/// (context slot, accounts in request order) from a `getMultipleAccounts` result.
pub fn parse_multiple_accounts(v: &Value) -> (u64, Vec<Option<Account>>) {
    let slot = v["context"]["slot"].as_u64().unwrap_or(0);
    let out = v["value"]
        .as_array()
        .into_iter()
        .flatten()
        .map(parse_account)
        .collect();
    (slot, out)
}

/// Recent prioritization fees (micro-lamports per CU) → (p50, p90).
pub fn parse_priority_fees(v: &Value) -> (Option<u64>, Option<u64>) {
    let mut fees: Vec<u64> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x["prioritizationFee"].as_u64())
        .collect();
    fees.sort_unstable();
    (percentile(&fees, 0.5), percentile(&fees, 0.9))
}

/// Transactions per second over the most recent performance sample.
pub fn parse_tps(v: &Value) -> Option<f64> {
    let s = &v[0];
    let n = s["numTransactions"].as_f64();
    let secs = s["samplePeriodSecs"].as_f64();
    n.zip(secs).filter(|(_, p)| *p > 0.0).map(|(n, p)| n / p)
}

pub fn parse_account(a: &Value) -> Option<Account> {
    if a.is_null() {
        return None;
    }
    let data = a["data"][0]
        .as_str()
        .and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok())?;
    Some(Account {
        owner: a["owner"].as_str()?.parse().ok()?,
        lamports: a["lamports"].as_u64().unwrap_or(0),
        data,
    })
}

fn percentile(sorted: &[u64], q: f64) -> Option<u64> {
    if sorted.is_empty() {
        return None;
    }
    let i = ((sorted.len() - 1) as f64 * q).round() as usize;
    Some(sorted[i])
}

fn excerpt(s: &str) -> String {
    let t: String = s.chars().take(120).collect();
    strip_url(t.trim())
}

/// Removes any URL (which may carry an API key) from an error message.
pub fn strip_url(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            if w.contains("://") || w.contains("api-key") {
                "<url>"
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
