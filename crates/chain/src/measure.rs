//! Measurement (Phase 6, 6.7): round trips from where this process runs to
//! the RPC (`getSlot`, `getHealth`) and to each sender (`GET /ping`, which
//! Helius's sender answers with "ok" and doesn't bill), N samples each,
//! summarised as p50 and p90.
//!
//! Targets are named by a label, never by URL (URLs can carry API keys);
//! errors are stripped of URLs. RPC samples go through the [`ChainRpc`]'s
//! meter like any other call.

use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use serde::Serialize;

use crate::rpc::ChainRpc;

/// What to time.
#[derive(Clone)]
pub enum Target {
    /// `getSlot` and `getHealth` on a JSON-RPC endpoint.
    Rpc { label: String, rpc: ChainRpc },
    /// `GET <url>` (a sender's ping URL), expecting a 2xx.
    Ping { label: String, url: String },
}

impl std::fmt::Debug for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Target::Rpc { label, .. } => write!(f, "Rpc({label})"),
            Target::Ping { label, .. } => write!(f, "Ping({label})"),
        }
    }
}

/// One target and method's samples.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Measured {
    pub target: String,
    pub method: String,
    /// Samples asked for.
    pub samples: u32,
    /// Round trips that succeeded, ms.
    pub ok: u32,
    pub p50_ms: Option<f64>,
    pub p90_ms: Option<f64>,
    pub min_ms: Option<f64>,
    pub max_ms: Option<f64>,
    /// The last error, if any failed (no URLs).
    pub error: Option<String>,
}

/// The ping URL for a sender's send URL: Helius's senders take
/// transactions at `…/fast` and answer pings at `…/ping` on the same host.
pub fn ping_url(sender: &str) -> String {
    // The ping takes no key: the query is dropped.
    let base = sender.split('?').next().unwrap_or(sender);
    let base = base.trim_end_matches('/');
    let root = match base.rsplit_once('/') {
        Some((r, last)) if !r.ends_with('/') && !last.contains(':') && r.contains("://") => r,
        _ => base,
    };
    format!("{root}/ping")
}

/// A label for a sender: its host when it's one of Helius's public sender
/// hosts (they carry no secret), else `sender-<n>`.
pub fn sender_label(url: &str, n: usize) -> String {
    let host = url
        .split("://")
        .nth(1)
        .and_then(|r| r.split(['/', '?']).next())
        .unwrap_or("");
    if host.ends_with(".helius-rpc.com") && !host.contains('@') {
        format!("sender:{host}")
    } else {
        format!("sender-{n}")
    }
}

fn percentile(sorted: &[f64], q: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let i = ((sorted.len() - 1) as f64 * q).round() as usize;
    Some(sorted[i])
}

fn summarise(
    target: &str,
    method: &str,
    n: u32,
    mut ms: Vec<f64>,
    error: Option<String>,
) -> Measured {
    ms.sort_by(|a, b| a.total_cmp(b));
    Measured {
        target: target.into(),
        method: method.into(),
        samples: n,
        ok: ms.len() as u32,
        p50_ms: percentile(&ms, 0.5),
        p90_ms: percentile(&ms, 0.9),
        min_ms: ms.first().copied(),
        max_ms: ms.last().copied(),
        error,
    }
}

async fn ping(http: &reqwest::Client, url: &str) -> Result<()> {
    let r = http
        .get(url)
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("ping: {}", e.without_url()))?;
    ensure!(r.status().is_success(), "ping: HTTP {}", r.status());
    Ok(())
}

/// Times `n` round trips per target and method, one after another (the
/// first includes connecting; that's part of what a cold send pays), with
/// `gap` between samples.
pub async fn measure(targets: &[Target], n: u32, gap: Duration) -> Vec<Measured> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("http client");
    let mut out = vec![];
    for t in targets {
        match t {
            Target::Rpc { label, rpc } => {
                for method in ["getSlot", "getHealth"] {
                    let (mut ms, mut error) = (vec![], None);
                    for i in 0..n {
                        if i > 0 {
                            tokio::time::sleep(gap).await;
                        }
                        let t0 = Instant::now();
                        let r = match method {
                            "getSlot" => rpc.slot().await.map(|_| ()),
                            _ => rpc.health().await,
                        };
                        match r {
                            Ok(()) => ms.push(t0.elapsed().as_secs_f64() * 1e3),
                            Err(e) => error = Some(crate::strip_urls(&format!("{e:#}"))),
                        }
                    }
                    out.push(summarise(label, method, n, ms, error));
                }
            }
            Target::Ping { label, url } => {
                let (mut ms, mut error) = (vec![], None);
                for i in 0..n {
                    if i > 0 {
                        tokio::time::sleep(gap).await;
                    }
                    let t0 = Instant::now();
                    match ping(&http, url).await {
                        Ok(()) => ms.push(t0.elapsed().as_secs_f64() * 1e3),
                        Err(e) => error = Some(crate::strip_urls(&format!("{e:#}"))),
                    }
                }
                out.push(summarise(label, "ping", n, ms, error));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_senders_ping_is_beside_its_send_path() {
        assert_eq!(
            ping_url("http://ewr-sender.helius-rpc.com/fast"),
            "http://ewr-sender.helius-rpc.com/ping"
        );
        assert_eq!(
            ping_url("https://sender.helius-rpc.com/fast?api-key=k"),
            "https://sender.helius-rpc.com/ping"
        );
        assert_eq!(
            ping_url("http://127.0.0.1:9000"),
            "http://127.0.0.1:9000/ping"
        );
        assert_eq!(
            ping_url("http://127.0.0.1:9000/"),
            "http://127.0.0.1:9000/ping"
        );
    }

    #[test]
    fn labels_never_carry_a_private_url() {
        assert_eq!(
            sender_label("http://ewr-sender.helius-rpc.com/fast", 0),
            "sender:ewr-sender.helius-rpc.com"
        );
        assert_eq!(
            sender_label("https://my-node.example.com/abc123secret/", 2),
            "sender-2"
        );
    }

    #[test]
    fn percentiles_of_samples() {
        let m = summarise(
            "rpc",
            "getSlot",
            5,
            vec![50.0, 10.0, 30.0, 20.0, 40.0],
            None,
        );
        assert_eq!((m.ok, m.p50_ms, m.p90_ms), (5, Some(30.0), Some(50.0)));
        assert_eq!((m.min_ms, m.max_ms), (Some(10.0), Some(50.0)));
        let e = summarise("rpc", "getSlot", 3, vec![], Some("x".into()));
        assert_eq!((e.ok, e.p50_ms, e.error.as_deref()), (0, None, Some("x")));
    }
}
