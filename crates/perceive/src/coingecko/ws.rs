//! CoinGecko WebSocket client for one channel. Each data message costs 0.1
//! credit, so callers keep the pool list small and the governor counts every
//! message.
//!
//! CoinGecko's `set_pools` adds to a subscription and only `unset_pools`
//! takes pools away, so a changed list is sent as the difference. An empty
//! list closes the connection: no socket stays open while nothing is wanted.

use std::collections::BTreeSet;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use mb_types::{Ts, now_us};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

pub const URL: &str = "wss://stream.coingecko.com/v1";
pub const CREDIT_PER_MESSAGE: f64 = 0.1;

#[derive(Debug)]
pub enum WsOut {
    Connected,
    /// A data message for the channel (raw text kept for evidence).
    Data {
        raw: String,
        json: Value,
        received_at: Ts,
    },
    Disconnected {
        reason: String,
    },
}

/// Channel settings, e.g. `("OnchainTrade", "G2", {})` or
/// `("OnchainOHLCV", "G3", {"interval":"1m","token":"base"})`.
#[derive(Clone, Debug)]
pub struct Channel {
    pub name: &'static str,
    pub code: &'static str,
    pub extra: serde_json::Map<String, Value>,
}

/// Runs until `pools` is closed (`url`: [`URL`] in production). Connects
/// only while the list has pools, reconnects with backoff after an error,
/// and follows every change of the list. Pools are "solana:<address>"
/// strings.
pub async fn run(
    url: String,
    key: String,
    ch: Channel,
    mut pools: watch::Receiver<Vec<String>>,
    out: mpsc::Sender<WsOut>,
) {
    let mut backoff = Duration::from_secs(1);
    loop {
        if pools.wait_for(|p| !p.is_empty()).await.is_err() {
            return;
        }
        let res = session(&url, &key, &ch, &mut pools, &out).await;
        if pools.has_changed().is_err() {
            return;
        }
        let (reason, failed) = match res {
            Ok(()) => ("idle: no pools wanted".to_string(), false),
            Err(e) => (e.to_string().replace(&key, "***"), true),
        };
        if out.send(WsOut::Disconnected { reason }).await.is_err() {
            return;
        }
        if failed {
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(Duration::from_secs(60));
        } else {
            backoff = Duration::from_secs(1);
        }
    }
}

/// The messages that turn subscription `had` into `want`: `unset_pools` for
/// the pools to drop, then `set_pools` for the new ones (each only if
/// non-empty).
pub fn pool_changes(
    had: &BTreeSet<String>,
    want: &BTreeSet<String>,
) -> Vec<(&'static str, Vec<String>)> {
    let gone: Vec<String> = had.difference(want).cloned().collect();
    let new: Vec<String> = want.difference(had).cloned().collect();
    let mut v = vec![];
    if !gone.is_empty() {
        v.push(("unset_pools", gone));
    }
    if !new.is_empty() {
        v.push(("set_pools", new));
    }
    v
}

async fn session(
    url: &str,
    key: &str,
    ch: &Channel,
    pools: &mut watch::Receiver<Vec<String>>,
    out: &mpsc::Sender<WsOut>,
) -> anyhow::Result<()> {
    let mut req = url.into_client_request()?;
    req.headers_mut().insert("x-cg-pro-api-key", key.parse()?);
    let (ws, _) = tokio::time::timeout(
        Duration::from_secs(15),
        tokio_tungstenite::connect_async(req),
    )
    .await??;
    let (mut sink, mut stream) = ws.split();
    let ident = json!({ "channel": ch.name }).to_string();
    sink.send(Message::Text(
        json!({ "command": "subscribe", "identifier": ident })
            .to_string()
            .into(),
    ))
    .await?;
    let pools_msg = |action: &str, list: &Vec<String>| {
        let mut data = ch.extra.clone();
        data.insert("network_id:pool_addresses".into(), json!(list));
        data.insert("action".into(), json!(action));
        Message::Text(json!({ "command": "message", "identifier": ident, "data": Value::Object(data).to_string() }).to_string().into())
    };
    let mut subscribed: BTreeSet<String> = pools.borrow_and_update().iter().cloned().collect();
    if subscribed.is_empty() {
        let _ = sink.send(Message::Close(None)).await;
        return Ok(());
    }
    sink.send(pools_msg(
        "set_pools",
        &subscribed.iter().cloned().collect(),
    ))
    .await?;
    out.send(WsOut::Connected).await.ok();
    let mut last_rx = tokio::time::Instant::now();
    let mut tick = tokio::time::interval(Duration::from_secs(10));
    loop {
        tokio::select! {
            msg = stream.next() => {
                let Some(msg) = msg else { anyhow::bail!("stream ended") };
                last_rx = tokio::time::Instant::now();
                match msg? {
                    Message::Text(t) => {
                        let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
                        let code = v.get("c").or_else(|| v.get("ch")).and_then(|c| c.as_str());
                        if code == Some(ch.code) {
                            let _ = out.send(WsOut::Data { raw: t.to_string(), json: v, received_at: now_us() }).await;
                        }
                    }
                    Message::Ping(p) => sink.send(Message::Pong(p)).await?,
                    Message::Close(f) => anyhow::bail!("server closed: {f:?}"),
                    _ => {}
                }
            }
            changed = pools.changed() => {
                if changed.is_err() {
                    let _ = sink.send(Message::Close(None)).await;
                    return Ok(());
                }
                let want: BTreeSet<String> = pools.borrow_and_update().iter().cloned().collect();
                if want.is_empty() {
                    // Nothing wanted: drop the subscription and the socket,
                    // so no further message is sent (or billed).
                    let all: Vec<String> = subscribed.iter().cloned().collect();
                    let _ = sink.send(pools_msg("unset_pools", &all)).await;
                    let _ = sink.send(Message::Close(None)).await;
                    return Ok(());
                }
                for (action, list) in pool_changes(&subscribed, &want) {
                    sink.send(pools_msg(action, &list)).await?;
                }
                subscribed = want;
            }
            _ = tick.tick() => {
                if last_rx.elapsed() > Duration::from_secs(40) {
                    anyhow::bail!("no traffic for 40 s");
                }
            }
        }
    }
}
