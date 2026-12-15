//! Entitlement probe: calls every endpoint the brain plans to use, once, and
//! records what the key can actually do — status, fields, latency, how far
//! back history goes, and what streams deliver.

use std::time::Duration;

use chrono::Utc;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};

use super::client::{CoinGecko, FetchError, Fetched};
use super::ws::{self, Channel, WsOut};
use super::{NETWORK, parse};
use crate::governor::Priority;

#[derive(Debug, Clone, Serialize)]
pub struct Case {
    pub name: String,
    pub endpoint: String,
    pub ok: bool,
    pub status: Option<u16>,
    pub latency_ms: Option<u32>,
    pub bytes: Option<usize>,
    pub items: Option<usize>,
    pub fields: Vec<String>,
    pub note: String,
    pub evidence: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Depth {
    pub timeframe: String,
    pub pool: String,
    /// Oldest probe offset (days back) that still returned data.
    pub deepest_days_with_data: Option<f64>,
    pub tried_days: Vec<(f64, bool)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Stream {
    pub channel: String,
    pub target: String,
    pub seconds: u64,
    pub messages: u64,
    pub credits: f64,
    pub sample: Option<Value>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub started_at: chrono::DateTime<Utc>,
    pub finished_at: chrono::DateTime<Utc>,
    pub key_used_before: Option<f64>,
    pub key_used_after: Option<f64>,
    pub calls_made: u32,
    pub cases: Vec<Case>,
    pub history_depth: Vec<Depth>,
    pub streams: Vec<Stream>,
    pub reference_pool: String,
    pub longtail_pool: String,
    pub longtail_token: String,
}

/// Raydium AMM v4 SOL/USDC.
pub const REFERENCE_POOL: &str = "58oQChx4yWmvKdwLLZzBi4ChoCc2fqCUWBkwMihLYQo2";

struct Ctx<'a> {
    cg: &'a CoinGecko,
    cases: Vec<Case>,
    calls: u32,
    progress: &'a (dyn Fn(String) + Send + Sync),
}

fn fields_of(v: &Value) -> Vec<String> {
    let a = if v["data"].is_array() {
        &v["data"][0]["attributes"]
    } else if v["data"].is_object() {
        &v["data"]["attributes"]
    } else {
        v
    };
    let mut f: Vec<String> = a
        .as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default();
    f.sort();
    f.truncate(40);
    f
}

fn items_of(v: &Value) -> Option<usize> {
    if let Some(a) = v["data"].as_array() {
        return Some(a.len());
    }
    if let Some(a) = v["data"]["attributes"]["ohlcv_list"].as_array() {
        return Some(a.len());
    }
    v.as_array().map(|a| a.len())
}

impl Ctx<'_> {
    async fn call(
        &mut self,
        name: &str,
        endpoint: &str,
        path: &str,
        q: &[(&str, String)],
        note: &str,
    ) -> Option<Fetched> {
        (self.progress)(name.to_string());
        self.calls += 1;
        let r = self.cg.get(endpoint, path, q, Priority::Operator).await;
        let case = match &r {
            Ok(f) => Case {
                name: name.into(),
                endpoint: endpoint.into(),
                ok: true,
                status: Some(f.status),
                latency_ms: Some(f.latency_ms),
                bytes: Some(f.bytes),
                items: items_of(&f.json),
                fields: fields_of(&f.json),
                note: note.into(),
                evidence: Some(mb_contracts::hex32::encode(&f.evidence)),
            },
            Err(e) => Case {
                name: name.into(),
                endpoint: endpoint.into(),
                ok: false,
                status: match e {
                    FetchError::Http { status, .. } => Some(*status),
                    _ => None,
                },
                latency_ms: None,
                bytes: None,
                items: None,
                fields: vec![],
                note: format!("{note} — {e}"),
                evidence: None,
            },
        };
        self.cases.push(case);
        r.ok()
    }
}

/// Runs the probe. `progress` receives a short label before each step.
pub async fn run(
    cg: &CoinGecko,
    stream_seconds: u64,
    progress: &(dyn Fn(String) + Send + Sync),
) -> anyhow::Result<Report> {
    let started_at = Utc::now();
    let before = cg.key_usage().await.ok().map(|u| u.0);
    let mut c = Ctx {
        cg,
        cases: vec![],
        calls: 0,
        progress,
    };
    let n = NETWORK;

    // Discovery.
    let top = c
        .call(
            "top pools by volume",
            "/onchain/networks/{n}/pools",
            &format!("/onchain/networks/{n}/pools"),
            &[
                ("sort", "h24_volume_usd_desc".into()),
                ("include", "base_token,quote_token,dex".into()),
            ],
            "deep, liquid pools",
        )
        .await;
    let mega = c
        .call(
            "megafilter (pumpswap, trending 1h)",
            "/onchain/pools/megafilter",
            "/onchain/pools/megafilter",
            &[
                ("networks", n.into()),
                ("dexes", "pumpswap".into()),
                ("sort", "h1_trending".into()),
                ("reserve_in_usd_min", "20000".into()),
                ("include", "base_token,quote_token,dex".into()),
            ],
            "Analyst-only screener",
        )
        .await;
    c.call(
        "trending pools 1h",
        "/onchain/networks/{n}/trending_pools",
        &format!("/onchain/networks/{n}/trending_pools"),
        &[("duration", "1h".into())],
        "",
    )
    .await;
    c.call(
        "new pools",
        "/onchain/networks/{n}/new_pools",
        &format!("/onchain/networks/{n}/new_pools"),
        &[],
        "",
    )
    .await;
    c.call(
        "onchain categories",
        "/onchain/categories",
        "/onchain/categories",
        &[],
        "",
    )
    .await;

    let top_pools = top
        .as_ref()
        .map(|f| parse::pools(&f.json))
        .unwrap_or_default();
    let mega_pools = mega
        .as_ref()
        .map(|f| parse::pools(&f.json))
        .unwrap_or_default();
    // Reference: Raydium's SOL/USDC AMM pool, live since 2021, so history
    // depth reflects the plan rather than the pool's age. Long tail: the
    // hottest PumpSwap pool.
    let longtail = mega_pools
        .first()
        .cloned()
        .or_else(|| top_pools.last().cloned());
    let Some(longtail) = longtail else {
        anyhow::bail!("discovery calls failed; cannot choose pools to probe");
    };
    let rp = REFERENCE_POOL.to_string();
    let lp = longtail.address.clone();
    let lt = longtail.base_mint.clone();

    // Pools and tokens.
    c.call(
        "pools/multi (2 pools)",
        "/onchain/networks/{n}/pools/multi/{a}",
        &format!("/onchain/networks/{n}/pools/multi/{rp},{lp}"),
        &[],
        "up to 50 per call on Analyst; reports locked liquidity",
    )
    .await;
    c.call(
        "pool info",
        "/onchain/networks/{n}/pools/{a}/info",
        &format!("/onchain/networks/{n}/pools/{lp}/info"),
        &[],
        "",
    )
    .await;
    c.call(
        "token data",
        "/onchain/networks/{n}/tokens/{a}",
        &format!("/onchain/networks/{n}/tokens/{lt}"),
        &[],
        "",
    )
    .await;
    // Venues (Phase 5, 5.5): every pool of a token with its DEX, the DEX
    // list, a DEX's pools, and many tokens with their top pools at once.
    c.call(
        "token pools",
        "/onchain/networks/{n}/tokens/{a}/pools",
        &format!("/onchain/networks/{n}/tokens/{lt}/pools"),
        &[("include", "base_token,quote_token,dex".into())],
        "20 per page, each with its DEX; no locked liquidity",
    )
    .await;
    c.call(
        "solana dexes",
        "/onchain/networks/{n}/dexes",
        &format!("/onchain/networks/{n}/dexes"),
        &[],
        "~40 DEXes, one page",
    )
    .await;
    c.call(
        "pools by dex (pumpswap)",
        "/onchain/networks/{n}/dexes/{d}/pools",
        &format!("/onchain/networks/{n}/dexes/pumpswap/pools"),
        &[("include", "base_token,quote_token,dex".into())],
        "20 per page",
    )
    .await;
    c.call(
        "tokens/multi with top pools",
        "/onchain/networks/{n}/tokens/multi/{a}",
        &format!(
            "/onchain/networks/{n}/tokens/multi/{lt},{}",
            *mb_types::known::USDC
        ),
        &[("include", "top_pools".into())],
        "the top pool of each token, up to 30 tokens a call",
    )
    .await;
    c.call(
        "token info",
        "/onchain/networks/{n}/tokens/{a}/info",
        &format!("/onchain/networks/{n}/tokens/{lt}/info"),
        &[],
        "security flags, GT score, holders",
    )
    .await;
    c.call(
        "top holders",
        "/onchain/networks/{n}/tokens/{a}/top_holders",
        &format!("/onchain/networks/{n}/tokens/{lt}/top_holders"),
        &[],
        "Analyst-only, beta",
    )
    .await;
    c.call(
        "holders chart",
        "/onchain/networks/{n}/tokens/{a}/holders_chart",
        &format!("/onchain/networks/{n}/tokens/{lt}/holders_chart"),
        &[],
        "",
    )
    .await;
    let traders = c
        .call(
            "top traders",
            "/onchain/networks/{n}/tokens/{a}/top_traders",
            &format!("/onchain/networks/{n}/tokens/{lt}/top_traders"),
            &[],
            "Analyst-only, beta",
        )
        .await;
    c.call(
        "token price (onchain)",
        "/onchain/simple/networks/{n}/token_price/{a}",
        &format!("/onchain/simple/networks/{n}/token_price/{lt}"),
        &[],
        "",
    )
    .await;
    c.call(
        "simple price SOL",
        "/simple/price",
        "/simple/price",
        &[("ids", "solana".into()), ("vs_currencies", "usd".into())],
        "",
    )
    .await;

    // Trades.
    c.call(
        "pool trades (recent)",
        "/onchain/networks/{n}/pools/{a}/trades",
        &format!("/onchain/networks/{n}/pools/{lp}/trades"),
        &[],
        "last 300 / 24 h",
    )
    .await;
    let day = Utc::now() - chrono::Duration::days(1);
    let fmt = |t: chrono::DateTime<Utc>| t.timestamp().to_string();
    c.call(
        "pool trades range (1 h, a day ago)",
        "/onchain/networks/{n}/pools/{a}/trades/range",
        &format!("/onchain/networks/{n}/pools/{rp}/trades/range"),
        &[
            ("from", fmt(day)),
            ("to", fmt(day + chrono::Duration::hours(1))),
            ("per_page", "300".into()),
        ],
        "Analyst-only historical trades",
    )
    .await;
    let old = Utc::now() - chrono::Duration::days(60);
    c.call(
        "pool trades range (1 h, 60 days ago)",
        "/onchain/networks/{n}/pools/{a}/trades/range",
        &format!("/onchain/networks/{n}/pools/{rp}/trades/range"),
        &[
            ("from", fmt(old)),
            ("to", fmt(old + chrono::Duration::hours(1))),
            ("per_page", "300".into()),
        ],
        "how far back trades go",
    )
    .await;
    c.call(
        "liquidity events",
        "/onchain/networks/{n}/pools/{a}/liquidity_events",
        &format!("/onchain/networks/{n}/pools/{lp}/liquidity_events"),
        &[],
        "Analyst-only, from May 2026",
    )
    .await;

    // OHLCV and its history depth.
    for tf in ["second", "minute", "hour", "day"] {
        c.call(
            &format!("pool ohlcv {tf}"),
            "/onchain/networks/{n}/pools/{a}/ohlcv/{tf}",
            &format!("/onchain/networks/{n}/pools/{lp}/ohlcv/{tf}"),
            &[("limit", "10".into())],
            "",
        )
        .await;
    }
    c.call(
        "token ohlcv minute",
        "/onchain/networks/{n}/tokens/{a}/ohlcv/{tf}",
        &format!("/onchain/networks/{n}/tokens/{lt}/ohlcv/minute"),
        &[("limit", "10".into())],
        "Analyst-only",
    )
    .await;
    let mut depths = vec![];
    for (tf, days) in [
        ("second", vec![1.0 / 24.0, 1.0, 7.0, 30.0]),
        ("minute", vec![1.0, 30.0, 90.0, 180.0, 365.0, 730.0, 1460.0]),
        ("hour", vec![30.0, 180.0, 365.0, 730.0, 1460.0]),
        ("day", vec![365.0, 730.0, 1460.0, 1800.0]),
    ] {
        let mut tried = vec![];
        for d in days {
            let before = Utc::now().timestamp() - (d * 86_400.0) as i64;
            let f = c
                .call(
                    &format!("ohlcv {tf} depth {d:.2} d"),
                    "/onchain/networks/{n}/pools/{a}/ohlcv/{tf}",
                    &format!("/onchain/networks/{n}/pools/{rp}/ohlcv/{tf}"),
                    &[
                        ("before_timestamp", before.to_string()),
                        ("limit", "1".into()),
                    ],
                    "history depth",
                )
                .await;
            let has = f
                .map(|f| !parse::ohlcv(&f.json).is_empty())
                .unwrap_or(false);
            tried.push((d, has));
            if !has {
                break;
            }
        }
        depths.push(Depth {
            timeframe: tf.into(),
            pool: rp.clone(),
            deepest_days_with_data: tried
                .iter()
                .filter(|t| t.1)
                .map(|t| t.0)
                .fold(None, |a: Option<f64>, x| Some(a.map_or(x, |a| a.max(x)))),
            tried_days: tried,
        });
    }

    // Wallets (one of the token's top traders, if any).
    let wallet = traders
        .as_ref()
        .and_then(|f| {
            let a = &f.json["data"]["attributes"];
            a["traders"]
                .as_array()
                .or_else(|| a["top_traders"].as_array())
                .and_then(|v| v.first().cloned())
        })
        .and_then(|t| t["address"].as_str().map(str::to_string));
    if let Some(w) = &wallet {
        c.call(
            "wallet pnl",
            "/onchain/wallets/{w}/pnl",
            &format!("/onchain/wallets/{w}/pnl"),
            &[("networks", n.into())],
            "Analyst-only",
        )
        .await;
        c.call(
            "wallet trades",
            "/onchain/networks/{n}/wallets/{w}/trades",
            &format!("/onchain/networks/{n}/wallets/{w}/trades"),
            &[],
            "Analyst-only",
        )
        .await;
        c.call(
            "wallet token balances",
            "/onchain/wallets/{w}/balances",
            &format!("/onchain/wallets/{w}/balances"),
            &[("networks", n.into())],
            "Analyst-only",
        )
        .await;
    }

    // Context.
    c.call("global", "/global", "/global", &[], "").await;
    c.call(
        "coin insights (solana)",
        "/coins/{id}/insights",
        "/coins/solana/insights",
        &[],
        "AI coin insights (plan-dependent)",
    )
    .await;

    // Streams.
    let mut streams = vec![];
    let key = cg.key().to_string();
    for (ch, target, extra) in [
        (
            Channel {
                name: "OnchainTrade",
                code: "G2",
                extra: Default::default(),
            },
            format!("{n}:{lp}"),
            "pool",
        ),
        (
            Channel {
                name: "OnchainPoolStats",
                code: "G5",
                extra: Default::default(),
            },
            format!("{n}:{lp}"),
            "pool",
        ),
        (
            Channel {
                name: "OnchainOHLCV",
                code: "G3",
                extra: json!({"interval": "1m", "token": "base"})
                    .as_object()
                    .unwrap()
                    .clone(),
            },
            format!("{n}:{lp}"),
            "pool",
        ),
        (
            Channel {
                name: "OnchainSimpleTokenPrice",
                code: "G1",
                extra: Default::default(),
            },
            format!("{n}:{lt}"),
            "token",
        ),
    ] {
        (progress)(format!("stream {}", ch.name));
        // A busy pool sends ~10 messages a second at 0.1 credit each.
        let estimate = stream_seconds as f64;
        if !cg.gov.allows(Priority::Operator, estimate) {
            streams.push(Stream {
                channel: ch.name.to_string(),
                target: format!("{extra} {target}"),
                seconds: 0,
                messages: 0,
                credits: 0.0,
                sample: None,
                note: format!("skipped: the daily budget has no room for ~{estimate:.0} credits"),
            });
            continue;
        }
        let s = probe_stream(cg, &key, ch.clone(), target.clone(), extra, stream_seconds).await;
        streams.push(s);
    }

    // The provider's usage counter lags; give it a moment.
    tokio::time::sleep(Duration::from_secs(5)).await;
    let after = cg.key_usage().await.ok().map(|u| u.0);
    Ok(Report {
        started_at,
        finished_at: Utc::now(),
        key_used_before: before,
        key_used_after: after,
        calls_made: c.calls,
        cases: c.cases,
        history_depth: depths,
        streams,
        reference_pool: rp,
        longtail_pool: lp,
        longtail_token: lt,
    })
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Charges stream messages as they arrive: each goes to the governor at once,
/// and the ledger row is written when this is dropped, even if the probe is
/// cancelled mid-stream.
struct StreamCharge {
    cg: CoinGecko,
    channel: String,
    messages: u64,
}

impl StreamCharge {
    fn message(&mut self) {
        self.messages += 1;
        self.cg.gov.spend(ws::CREDIT_PER_MESSAGE, true);
    }
}

impl Drop for StreamCharge {
    fn drop(&mut self) {
        if self.messages == 0 {
            return;
        }
        let credits = self.messages as f64 * ws::CREDIT_PER_MESSAGE;
        let store = self.cg.store().clone();
        let what = format!("ws:{}", self.channel);
        tokio::spawn(async move {
            let _ = store
                .credit(
                    Utc::now(),
                    "coingecko",
                    &what,
                    "operator",
                    credits as f32,
                    Some(200),
                    None,
                )
                .await;
        });
    }
}

async fn probe_stream(
    cg: &CoinGecko,
    key: &str,
    ch: Channel,
    target: String,
    kind: &str,
    seconds: u64,
) -> Stream {
    let (ptx, prx) = watch::channel(vec![target.clone()]);
    let (otx, mut orx) = mpsc::channel(4096);
    let name = ch.name.to_string();
    let ch_name_for_charge = name.clone();
    // Aborted on drop too, so cancelling the probe also closes the socket.
    let handle = AbortOnDrop(tokio::spawn(ws::run(
        ws::URL.to_string(),
        key.to_string(),
        ch,
        prx,
        otx,
    )));
    let mut charge = StreamCharge {
        cg: cg.clone(),
        channel: ch_name_for_charge.clone(),
        messages: 0,
    };
    let mut sample = None;
    let mut note = String::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(seconds);
    loop {
        match tokio::time::timeout_at(deadline, orx.recv()).await {
            Ok(Some(WsOut::Data { json, .. })) => {
                charge.message();
                if sample.is_none() {
                    sample = Some(json);
                }
            }
            Ok(Some(WsOut::Disconnected { reason })) => note = format!("disconnected: {reason}"),
            Ok(Some(WsOut::Connected)) => {}
            Ok(None) | Err(_) => break,
        }
    }
    drop(ptx);
    drop(handle);
    Stream {
        channel: name,
        target: format!("{kind} {target}"),
        seconds,
        messages: charge.messages,
        credits: charge.messages as f64 * ws::CREDIT_PER_MESSAGE,
        sample,
        note,
    }
}
