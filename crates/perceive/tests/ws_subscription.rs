//! The stream client against a server that keeps subscriptions the way
//! CoinGecko does: `set_pools` adds pools, only `unset_pools` removes them,
//! and every subscribed pool gets a (billed) message on each tick. The client
//! must send the difference when its list changes and hold no connection
//! while the list is empty.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use mb_perceive::coingecko::ws::{self, Channel, WsOut, pool_changes};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;

#[derive(Default)]
struct Seen {
    /// Pools subscribed on the open connection (empty when none is open).
    pools: BTreeSet<String>,
    open: usize,
    connections: usize,
    /// Messages sent to clients ("billed").
    sent: usize,
}

async fn server() -> (String, Arc<Mutex<Seen>>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", l.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Seen::default()));
    let s = seen.clone();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = l.accept().await {
            let s = s.clone();
            tokio::spawn(async move {
                let Ok(ws) = tokio_tungstenite::accept_async(tcp).await else {
                    return;
                };
                conn(ws, s).await;
            });
        }
    });
    (url, seen)
}

async fn conn(
    ws: tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
    seen: Arc<Mutex<Seen>>,
) {
    let (mut sink, mut stream) = ws.split();
    {
        let mut s = seen.lock().unwrap();
        s.open += 1;
        s.connections += 1;
    }
    let mut mine: BTreeSet<String> = BTreeSet::new();
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    loop {
        tokio::select! {
            m = stream.next() => {
                let Some(Ok(Message::Text(t))) = m else { break };
                let v: Value = serde_json::from_str(&t).unwrap();
                if v["command"] != "message" { continue }
                let data: Value = serde_json::from_str(v["data"].as_str().unwrap()).unwrap();
                let list: Vec<String> = serde_json::from_value(data["network_id:pool_addresses"].clone()).unwrap();
                match data["action"].as_str().unwrap() {
                    "set_pools" => mine.extend(list),
                    "unset_pools" => for p in list { mine.remove(&p); },
                    other => panic!("unknown action {other}"),
                }
                seen.lock().unwrap().pools = mine.clone();
            }
            _ = tick.tick() => {
                for p in &mine {
                    let addr = p.split_once(':').unwrap().1;
                    if sink.send(Message::Text(json!({"c": "G2", "pa": addr}).to_string().into())).await.is_err() {
                        break;
                    }
                    seen.lock().unwrap().sent += 1;
                }
            }
        }
    }
    let mut s = seen.lock().unwrap();
    s.open -= 1;
    s.pools.clear();
}

fn set(v: &[&str]) -> BTreeSet<String> {
    v.iter().map(|s| s.to_string()).collect()
}

async fn eventually(what: &str, f: impl Fn() -> bool) {
    for _ in 0..200 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

/// Data messages received so far, by pool address.
fn drain(rx: &mut mpsc::Receiver<WsOut>) -> Vec<String> {
    let mut v = vec![];
    while let Ok(m) = rx.try_recv() {
        if let WsOut::Data { json, .. } = m {
            v.push(json["pa"].as_str().unwrap().to_string());
        }
    }
    v
}

#[test]
fn changes_are_sent_as_differences() {
    assert_eq!(
        pool_changes(&set(&["a", "b"]), &set(&["b", "c"])),
        vec![
            ("unset_pools", vec!["a".to_string()]),
            ("set_pools", vec!["c".to_string()])
        ]
    );
    assert!(pool_changes(&set(&["a"]), &set(&["a"])).is_empty());
    assert_eq!(
        pool_changes(&set(&[]), &set(&["a"])),
        vec![("set_pools", vec!["a".to_string()])]
    );
}

#[tokio::test]
async fn the_subscription_follows_the_list_and_an_empty_list_stops_the_stream() {
    let (url, seen) = server().await;
    let (tx, prx) = watch::channel(vec![]);
    let (otx, mut orx) = mpsc::channel(10_000);
    let ch = Channel {
        name: "OnchainTrade",
        code: "G2",
        extra: Default::default(),
    };
    let task = tokio::spawn(ws::run(url, "k".into(), ch, prx, otx));

    // Nothing wanted: no connection at all.
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(
        seen.lock().unwrap().connections,
        0,
        "connected with nothing to stream"
    );

    tx.send(vec!["solana:a".into(), "solana:b".into()]).unwrap();
    eventually("a and b subscribed", || {
        seen.lock().unwrap().pools == set(&["solana:a", "solana:b"])
    })
    .await;

    // Dropping a pool must take it off the server's subscription.
    tx.send(vec!["solana:b".into()]).unwrap();
    eventually("only b subscribed", || {
        seen.lock().unwrap().pools == set(&["solana:b"])
    })
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    drain(&mut orx);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let got = drain(&mut orx);
    assert!(
        !got.is_empty() && got.iter().all(|p| p == "b"),
        "after dropping a: {got:?}"
    );

    // An empty list closes the connection, and the messages (and credits) stop.
    tx.send(vec![]).unwrap();
    eventually("connection closed", || seen.lock().unwrap().open == 0).await;
    let sent = seen.lock().unwrap().sent;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        seen.lock().unwrap().sent,
        sent,
        "messages kept coming with nothing wanted"
    );

    // A new list connects again, with only the new pool.
    tx.send(vec!["solana:c".into()]).unwrap();
    eventually("c subscribed", || {
        seen.lock().unwrap().pools == set(&["solana:c"])
    })
    .await;
    assert_eq!(seen.lock().unwrap().connections, 2);

    drop(tx);
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("run returns once the list is dropped")
        .unwrap();
}
