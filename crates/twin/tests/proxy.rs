//! The fault-injecting proxy against stand-in nodes (no Surfpool, no
//! network): the CI subset of the twin's scenarios. A small stub node
//! answers sends, statuses, blockhashes and reads; `mb-fakes`' fake Solana
//! serves the account WebSocket.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::routing::post;
use futures_util::future::BoxFuture;
use futures_util::{FutureExt, SinkExt, StreamExt};
use mb_twin::proxy::{self, Faults, Kind, Rate, SendHook};
use mb_twin::rpc::{Landing, Rpc, RpcError};
use serde_json::{Value, json};
use solana_hash::Hash;
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_signer::Signer;
use solana_transaction::Transaction;
use tokio_tungstenite::tungstenite::Message;

const BLOCKHASH: [u8; 32] = [9; 32];

/// A node that lands every transaction signed with its one blockhash,
/// refuses others, and answers `getBalance` with a value tests change.
#[derive(Clone, Default)]
struct Stub {
    landed: Arc<Mutex<HashSet<String>>>,
    sends: Arc<Mutex<u64>>,
    balance: Arc<Mutex<u64>>,
}

async fn stub_rpc(State(s): State<Stub>, axum::Json(req): axum::Json<Value>) -> axum::Json<Value> {
    let id = req["id"].clone();
    let p = &req["params"];
    let ok = |r: Value| json!({"jsonrpc": "2.0", "id": id, "result": r});
    let ctx = json!({"slot": 100});
    axum::Json(match req["method"].as_str().unwrap_or("") {
        "getLatestBlockhash" => ok(json!({"context": ctx, "value": {
            "blockhash": Hash::new_from_array(BLOCKHASH).to_string(), "lastValidBlockHeight": 1_000}})),
        "sendTransaction" => {
            *s.sends.lock().unwrap() += 1;
            let b = proxy::send_tx_bytes(p).unwrap();
            let tx = mb_twin::rpc::parse_wire(&b).unwrap();
            if tx.message.recent_blockhash != Hash::new_from_array(BLOCKHASH) {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32002,
                    "message": "Transaction simulation failed: Blockhash not found"}})
            } else {
                let sig = tx.signatures[0].to_string();
                s.landed.lock().unwrap().insert(sig.clone());
                ok(json!(sig))
            }
        }
        "getSignatureStatuses" => {
            let l = s.landed.lock().unwrap();
            let v: Vec<Value> = p[0]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| {
                    if l.contains(x.as_str().unwrap()) {
                        json!({"slot": 101, "confirmations": null, "err": null, "confirmationStatus": "processed"})
                    } else {
                        Value::Null
                    }
                })
                .collect();
            ok(json!({"context": ctx, "value": v}))
        }
        "getBalance" => ok(json!({"context": ctx, "value": *s.balance.lock().unwrap()})),
        _ => {
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Method not found"}})
        }
    })
}

async fn stub() -> (Stub, String) {
    let s = Stub::default();
    let app = Router::new()
        .route("/", post(stub_rpc))
        .with_state(s.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (s, url)
}

fn tx(key: &Keypair, n: u8, blockhash: Hash) -> Transaction {
    let ix = Instruction {
        program_id: solana_address::Address::new_from_array([3; 32]),
        accounts: vec![AccountMeta::new(key.pubkey(), true)],
        data: vec![n],
    };
    Transaction::new_signed_with_payer(&[ix], Some(&key.pubkey()), &[key], blockhash)
}

#[tokio::test]
async fn drops_sends_deterministically_by_seed() {
    let key = Keypair::new_from_array([1; 32]);
    let run = |seed: u64| {
        let key = key.insecure_clone();
        async move {
            let (s, url) = stub().await;
            let p = proxy::start(
                &url,
                None,
                Faults {
                    seed,
                    drop_send: Rate::Probability(0.5),
                    ..Default::default()
                },
                0,
            )
            .await
            .unwrap();
            let rpc = Rpc::new(p.url());
            let mut landed = Vec::new();
            for n in 0..16 {
                let t = tx(&key, n, Hash::new_from_array(BLOCKHASH));
                let sig = rpc.send(&t).await.unwrap();
                assert_eq!(
                    sig,
                    t.signatures[0].to_string(),
                    "a drop still answers the signature"
                );
                landed.push(rpc.status(&sig).await.unwrap() != Landing::Unknown);
            }
            let dropped = landed.iter().filter(|l| !**l).count();
            assert_eq!(p.injected(Kind::DropSend), dropped);
            assert_eq!(
                *s.sends.lock().unwrap() as usize,
                16 - dropped,
                "drops never reach the node"
            );
            landed
        }
    };
    let a = run(5).await;
    assert_eq!(a, run(5).await, "same seed, same drops");
    assert_ne!(a, run(6).await);
    assert!(a.iter().any(|l| *l) && a.iter().any(|l| !*l));
}

#[tokio::test]
async fn delays_confirmations() {
    let (_, url) = stub().await;
    let p = proxy::start(
        &url,
        None,
        Faults {
            confirm_delay_ms: 400,
            ..Default::default()
        },
        0,
    )
    .await
    .unwrap();
    let rpc = Rpc::new(p.url());
    let key = Keypair::new_from_array([2; 32]);
    let sig = rpc
        .send(&tx(&key, 0, Hash::new_from_array(BLOCKHASH)))
        .await
        .unwrap();
    assert_eq!(rpc.status(&sig).await.unwrap(), Landing::Unknown);
    assert_eq!(
        Rpc::new(&url).status(&sig).await.unwrap(),
        Landing::Landed {
            slot: 101,
            err: None
        }
    );
    tokio::time::sleep(Duration::from_millis(450)).await;
    assert!(rpc.status(&sig).await.unwrap().succeeded());
    assert_eq!(p.injected(Kind::DelayConfirmation), 1);
}

#[tokio::test]
async fn expires_blockhashes() {
    let (_, url) = stub().await;
    let p = proxy::start(
        &url,
        None,
        Faults {
            seed: 9,
            expire_blockhash: Rate::Every(2),
            ..Default::default()
        },
        0,
    )
    .await
    .unwrap();
    let rpc = Rpc::new(p.url());
    let key = Keypair::new_from_array([3; 32]);
    let (fresh, h0) = rpc.latest_blockhash().await.unwrap();
    let (stale, h1) = rpc.latest_blockhash().await.unwrap();
    assert_eq!(fresh, Hash::new_from_array(BLOCKHASH));
    assert_ne!(stale, fresh);
    assert!(h1 < h0, "already past its last valid height");
    let err = rpc.send(&tx(&key, 0, stale)).await.unwrap_err();
    assert!(
        err.downcast_ref::<RpcError>()
            .unwrap()
            .is_blockhash_not_found()
    );
    assert!(rpc.send(&tx(&key, 0, fresh)).await.is_ok());
    let log = p.log();
    assert_eq!(log.len(), 1);
    assert_eq!((log[0].kind, log[0].n), (Kind::ExpireBlockhash, 1));
    assert_eq!(log[0].detail, stale.to_string());
}

#[tokio::test]
async fn serves_stale_reads() {
    let (s, url) = stub().await;
    let p = proxy::start(
        &url,
        None,
        Faults {
            stale_reads: Rate::First(1),
            ..Default::default()
        },
        0,
    )
    .await
    .unwrap();
    let rpc = Rpc::new(p.url());
    let who = solana_address::Address::new_from_array([4; 32]);
    *s.balance.lock().unwrap() = 10;
    assert_eq!(rpc.balance(&who).await.unwrap(), 10);
    *s.balance.lock().unwrap() = 20;
    assert_eq!(rpc.balance(&who).await.unwrap(), 10, "stale");
    assert_eq!(rpc.balance(&who).await.unwrap(), 20, "fresh again");
    assert_eq!(p.injected(Kind::StaleRead), 1);
    assert_eq!(p.calls()["getBalance"], 3);
    assert_eq!(p.upstream_calls()["getBalance"], 2);
}

struct Recorder(Arc<Mutex<Vec<String>>>);

impl SendHook for Recorder {
    fn before(&self, _tx: Vec<u8>) -> BoxFuture<'static, bool> {
        let log = self.0.clone();
        async move {
            log.lock().unwrap().push("before".into());
            true
        }
        .boxed()
    }
    fn after(&self, _tx: Vec<u8>, sig: String) -> BoxFuture<'static, ()> {
        let log = self.0.clone();
        async move { log.lock().unwrap().push(format!("after {sig}")) }.boxed()
    }
}

/// The hook runs before the send is forwarded and after it is answered.
#[tokio::test]
async fn holds_sends_for_the_hook() {
    let (s, url) = stub().await;
    let p = proxy::start(&url, None, Faults::default(), 0)
        .await
        .unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    p.set_hook(Some(Arc::new(Recorder(log.clone()))));
    let key = Keypair::new_from_array([5; 32]);
    let sig = Rpc::new(p.url())
        .send(&tx(&key, 0, Hash::new_from_array(BLOCKHASH)))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        *log.lock().unwrap(),
        vec!["before".to_string(), format!("after {sig}")]
    );
    assert_eq!(*s.sends.lock().unwrap(), 1);
    assert_eq!(p.injected(Kind::HoldSend), 1);
}

async fn next_note(
    ws: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
) -> Option<Value> {
    loop {
        match tokio::time::timeout(Duration::from_secs(3), ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => {
                let v: Value = serde_json::from_str(&t).unwrap();
                if v["method"] == "accountNotification" {
                    return Some(v);
                }
            }
            Ok(Some(Ok(_))) => {}
            _ => return None,
        }
    }
}

/// The stream is cut after N notifications, and on request; a new
/// connection works.
#[tokio::test]
async fn cuts_the_stream() {
    let fake = mb_fakes::solana::FakeSolana::start();
    let p = proxy::start(
        &fake.url,
        Some(fake.ws_url.clone()),
        Faults {
            cut_ws_after: Some(2),
            ..Default::default()
        },
        0,
    )
    .await
    .unwrap();
    let key = "Vau1t11111111111111111111111111111111111111";
    let sub = json!({"jsonrpc": "2.0", "id": 1, "method": "accountSubscribe",
        "params": [key, {"encoding": "base64"}]})
    .to_string();
    let connect = || async {
        let (mut ws, _) = tokio_tungstenite::connect_async(p.ws_url()).await.unwrap();
        ws.send(Message::Text(sub.clone().into())).await.unwrap();
        // The subscription's answer.
        let _ = tokio::time::timeout(Duration::from_secs(3), ws.next()).await;
        ws
    };
    let mut ws = connect().await;
    let mut got = 0;
    for amount in 1..=3 {
        fake.set_token_amount(key, amount);
        if next_note(&mut ws).await.is_some() {
            got += 1;
        } else {
            break;
        }
    }
    assert_eq!(got, 2, "cut after two notifications");
    assert_eq!(p.injected(Kind::CutStream), 1);
    // On request.
    let mut f = p.faults();
    f.cut_ws_after = None;
    p.set_faults(f);
    let mut ws = connect().await;
    fake.set_token_amount(key, 10);
    assert!(next_note(&mut ws).await.is_some());
    p.cut_streams();
    fake.set_token_amount(key, 11);
    assert!(next_note(&mut ws).await.is_none(), "cut");
    assert_eq!(p.injected(Kind::CutStream), 2);
    assert_eq!(p.ws_connects(), 2);
}
