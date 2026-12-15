//! Account subscriptions over Solana's WebSocket API, with reconnect and
//! resubscribe. The caller sets the wanted account list; the stream reports
//! every change, and a gap whenever the connection drops.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use mb_types::{Pubkey, Ts, now_us};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;

use super::meter::UsageMeter;

#[derive(Debug)]
pub enum AccountOut {
    Connected {
        accounts: usize,
    },
    Update {
        account: Pubkey,
        slot: u64,
        data: Vec<u8>,
        raw: String,
        received_at: Ts,
    },
    Disconnected {
        reason: String,
        at: Ts,
    },
}

pub async fn run(
    url: String,
    mut wanted: watch::Receiver<Vec<Pubkey>>,
    out: mpsc::Sender<AccountOut>,
    meter: Option<Arc<UsageMeter>>,
) {
    let mut backoff = Duration::from_secs(1);
    loop {
        if wanted.has_changed().is_err() {
            return;
        }
        let started = tokio::time::Instant::now();
        let r = session(&url, &mut wanted, &out, meter.as_deref()).await;
        let reason = match r {
            Ok(()) => "closed".into(),
            Err(e) => super::rpc::strip_url(&e.to_string()),
        };
        if out
            .send(AccountOut::Disconnected {
                reason,
                at: now_us(),
            })
            .await
            .is_err()
        {
            return;
        }
        if wanted.has_changed().is_err() {
            return;
        }
        if started.elapsed() > Duration::from_secs(60) {
            backoff = Duration::from_secs(1);
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(30));
    }
}

async fn session(
    url: &str,
    wanted: &mut watch::Receiver<Vec<Pubkey>>,
    out: &mpsc::Sender<AccountOut>,
    meter: Option<&UsageMeter>,
) -> anyhow::Result<()> {
    let (ws, _) = tokio::time::timeout(
        Duration::from_secs(15),
        tokio_tungstenite::connect_async(url),
    )
    .await??;
    if let Some(m) = meter {
        m.ws_connected();
    }
    let (mut sink, mut stream) = ws.split();
    let mut next_id: u64 = 1;
    // request id → account (pending), subscription id → account (active)
    let mut pending: HashMap<u64, Pubkey> = HashMap::new();
    let mut active: HashMap<u64, Pubkey> = HashMap::new();
    let mut by_account: HashMap<Pubkey, u64> = HashMap::new();
    let mut unsub_pending: HashMap<u64, u64> = HashMap::new();

    let list = wanted.borrow_and_update().clone();
    for a in &list {
        let id = next_id;
        next_id += 1;
        pending.insert(id, *a);
        sink.send(Message::Text(subscribe(id, a).into())).await?;
    }
    out.send(AccountOut::Connected {
        accounts: list.len(),
    })
    .await
    .ok();
    let mut ping = tokio::time::interval(Duration::from_secs(30));
    let mut last_rx = tokio::time::Instant::now();
    loop {
        tokio::select! {
            msg = stream.next() => {
                let Some(msg) = msg else { anyhow::bail!("stream ended") };
                last_rx = tokio::time::Instant::now();
                let msg = msg?;
                if let (Some(m), Message::Text(_) | Message::Binary(_)) = (meter, &msg) {
                    m.ws_received(msg.len());
                }
                match msg {
                    Message::Text(t) => {
                        let received_at = now_us();
                        let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
                        if let Some(id) = v.get("id").and_then(|x| x.as_u64()) {
                            if let Some(acct) = pending.remove(&id) {
                                match v["result"].as_u64() {
                                    Some(sub) => { active.insert(sub, acct); by_account.insert(acct, sub); }
                                    None => tracing::warn!(account = %acct, error = %v["error"], "subscribe failed"),
                                }
                            } else {
                                unsub_pending.remove(&id);
                            }
                            continue;
                        }
                        if v["method"] == "accountNotification" {
                            let sub = v["params"]["subscription"].as_u64().unwrap_or(0);
                            let Some(acct) = active.get(&sub).copied() else { continue };
                            let res = &v["params"]["result"];
                            let slot = res["context"]["slot"].as_u64().unwrap_or(0);
                            let Some(data) = res["value"]["data"][0].as_str().and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok()) else { continue };
                            if out.send(AccountOut::Update { account: acct, slot, data, raw: t.to_string(), received_at }).await.is_err() {
                                return Ok(());
                            }
                        }
                    }
                    Message::Ping(p) => sink.send(Message::Pong(p)).await?,
                    Message::Close(f) => anyhow::bail!("server closed: {f:?}"),
                    _ => {}
                }
            }
            changed = wanted.changed() => {
                if changed.is_err() {
                    let _ = sink.send(Message::Close(None)).await;
                    return Ok(());
                }
                let list = wanted.borrow_and_update().clone();
                // Unsubscribe what is no longer wanted.
                let drop: Vec<Pubkey> = by_account.keys().filter(|a| !list.contains(a)).copied().collect();
                for a in drop {
                    if let Some(sub) = by_account.remove(&a) {
                        active.remove(&sub);
                        let id = next_id; next_id += 1;
                        unsub_pending.insert(id, sub);
                        sink.send(Message::Text(json!({"jsonrpc":"2.0","id":id,"method":"accountUnsubscribe","params":[sub]}).to_string().into())).await?;
                    }
                }
                // Subscribe what is new.
                for a in &list {
                    if !by_account.contains_key(a) && !pending.values().any(|p| p == a) {
                        let id = next_id; next_id += 1;
                        pending.insert(id, *a);
                        sink.send(Message::Text(subscribe(id, a).into())).await?;
                    }
                }
            }
            _ = ping.tick() => {
                if last_rx.elapsed() > Duration::from_secs(90) {
                    anyhow::bail!("no traffic for 90 s");
                }
                sink.send(Message::Ping(Vec::new().into())).await?;
            }
        }
    }
}

fn subscribe(id: u64, account: &Pubkey) -> String {
    json!({
        "jsonrpc": "2.0", "id": id, "method": "accountSubscribe",
        "params": [account.to_string(), { "encoding": "base64", "commitment": "confirmed" }]
    })
    .to_string()
}
