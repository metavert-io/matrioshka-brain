//! `ChainRpc` against the fake Solana node: blockhash, send (to the RPC or
//! to a separate sender), the three ways `confirm` ends, `fill_from_chain`
//! over HTTP, and URLs kept out of errors.

use std::time::{Duration, Instant};

use mb_chain::{
    Blockhash, ChainRpc, Confirmation, Hash, LocalKeypair, TxSigner, VersionedTransaction,
    programs, tx_from_base64,
};
use mb_fakes::FakeSolana;
use serde_json::{Value, json};
use solana_keypair::Keypair;
use solana_message::{VersionedMessage, v0};
use solana_signer::Signer;

fn signed(k: &Keypair, hash: Hash) -> VersionedTransaction {
    let ix = programs::transfer(&k.pubkey(), &programs::NATIVE_MINT, 1);
    let m = v0::Message::try_compile(&k.pubkey(), &[ix], &[], hash).unwrap();
    let tx = VersionedTransaction {
        signatures: vec![Default::default()],
        message: VersionedMessage::V0(m),
    };
    LocalKeypair(k.insecure_clone()).sign(tx, "test").unwrap()
}

const POLL: Duration = Duration::from_millis(10);

#[tokio::test]
async fn blockhash_send_and_land() {
    let node = FakeSolana::start();
    node.set_blockhash("EkSnNWid2cvwEVnVx9aBqawnmiCNiDgp3gUdkDPTKN1N", 1_234);
    let rpc = ChainRpc::new(&node.url, None);
    let b = rpc.latest_blockhash().await.unwrap();
    assert_eq!(
        b,
        Blockhash {
            hash: "EkSnNWid2cvwEVnVx9aBqawnmiCNiDgp3gUdkDPTKN1N"
                .parse()
                .unwrap(),
            last_valid_block_height: 1_234
        }
    );
    let k = Keypair::new();
    let tx = signed(&k, b.hash);
    node.set_auto_land(true);
    let sig = rpc.send(&tx).await.unwrap();
    assert_eq!(sig, tx.signatures[0]);
    // The node got exactly the signed transaction, without preflight.
    let sent = node.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(tx_from_base64(&sent[0]).unwrap(), tx);
    let p = &node.calls("sendTransaction")[0];
    assert_eq!(p[1]["encoding"], "base64");
    assert_eq!(p[1]["skipPreflight"], true);
    let c = rpc
        .confirm(
            &sig,
            b.last_valid_block_height,
            Instant::now() + Duration::from_secs(5),
            POLL,
        )
        .await;
    assert_eq!(
        c,
        Confirmation::Landed {
            slot: node.slot(),
            err: None
        }
    );

    // An unsigned transaction is never sent.
    let mut unsigned = tx.clone();
    unsigned.signatures[0] = Default::default();
    assert!(rpc.send(&unsigned).await.is_err());
    assert_eq!(node.sent().len(), 1);
}

/// With a sender configured, transactions go there (no retries) and
/// everything else to the RPC.
#[tokio::test]
async fn sends_go_to_the_sender() {
    let node = FakeSolana::start();
    let sender = FakeSolana::start();
    let rpc = ChainRpc::new(&node.url, Some(&sender.url));
    let b = rpc.latest_blockhash().await.unwrap();
    let tx = signed(&Keypair::new(), b.hash);
    rpc.send(&tx).await.unwrap();
    assert_eq!(sender.sent().len(), 1);
    assert!(node.sent().is_empty());
    assert_eq!(sender.calls("sendTransaction")[0][1]["maxRetries"], 0);
    assert!(sender.calls("getLatestBlockhash").is_empty());
    sender.set_send_error(Some("Transaction must include a tip"));
    let e = rpc.send(&tx).await.unwrap_err().to_string();
    assert!(e.contains("must include a tip"), "{e}");
}

#[tokio::test]
async fn confirm_reports_failed_expired_and_unknown() {
    let node = FakeSolana::start();
    let rpc = ChainRpc::new(&node.url, None);
    let b = rpc.latest_blockhash().await.unwrap();
    let k = Keypair::new();
    let soon = || Instant::now() + Duration::from_millis(300);

    // Landed, and failed on chain.
    let tx = signed(&k, b.hash);
    let sig = rpc.send(&tx).await.unwrap();
    let err = json!({"InstructionError": [3, {"Custom": 6004}]});
    node.set_status(&sig.to_string(), 77, err.clone(), "confirmed");
    assert_eq!(
        rpc.confirm(&sig, b.last_valid_block_height, soon(), POLL)
            .await,
        Confirmation::Landed {
            slot: 77,
            err: Some(err.to_string())
        }
    );

    // Not seen, blockhash still valid: unknown at the deadline.
    let other = signed(&Keypair::new(), b.hash);
    let sig2 = rpc.send(&other).await.unwrap();
    let t = Instant::now();
    assert_eq!(
        rpc.confirm(&sig2, b.last_valid_block_height, soon(), POLL)
            .await,
        Confirmation::Unknown
    );
    assert!(t.elapsed() >= Duration::from_millis(250));

    // Only processed: not enough, still unknown.
    node.set_status(&sig2.to_string(), 80, Value::Null, "processed");
    assert_eq!(
        rpc.confirm(&sig2, b.last_valid_block_height, soon(), POLL)
            .await,
        Confirmation::Unknown
    );

    // Not seen and the blockhash expired: it never will land.
    let third = signed(&Keypair::new(), b.hash);
    let sig3 = rpc.send(&third).await.unwrap();
    node.set_block_height(b.last_valid_block_height + 1);
    assert_eq!(
        rpc.confirm(&sig3, b.last_valid_block_height, soon(), POLL)
            .await,
        Confirmation::NotLanded
    );
    // A dead RPC: unknown, never "not landed".
    drop(node);
    assert_eq!(
        rpc.confirm(&sig3, b.last_valid_block_height, soon(), POLL)
            .await,
        Confirmation::Unknown
    );
}

/// Errors never carry the URL (it can hold an API key).
#[tokio::test]
async fn errors_leave_the_url_out() {
    let node = FakeSolana::start();
    let port = node
        .url
        .trim_end_matches('/')
        .rsplit(':')
        .next()
        .unwrap()
        .to_string();
    drop(node);
    let url = format!("http://127.0.0.1:{port}/?api-key=SECRET-KEY-123");
    let rpc = ChainRpc::new(&url, Some(&url));
    let e = rpc.latest_blockhash().await.unwrap_err();
    let tx = signed(&Keypair::new(), Hash::new_from_array([1; 32]));
    let e2 = rpc.send(&tx).await.unwrap_err();
    for s in [format!("{e:#}"), format!("{e2:#}"), format!("{rpc:?}")] {
        assert!(!s.contains("SECRET") && !s.contains("127.0.0.1"), "{s}");
    }
}

/// With a meter, every request to the RPC is counted by method (sends,
/// confirmations, account fetches alike); requests to the sender, which
/// Helius doesn't bill in credits, aren't.
#[tokio::test]
async fn the_meter_counts_rpc_calls_but_not_the_sender() {
    let node = FakeSolana::start();
    let sender = FakeSolana::start();
    let seen: std::sync::Arc<std::sync::Mutex<Vec<String>>> = Default::default();
    let s = seen.clone();
    let rpc = ChainRpc::new(&node.url, Some(&sender.url)).with_meter(std::sync::Arc::new(
        move |m: &str| s.lock().unwrap().push(m.into()),
    ));
    assert!(format!("{rpc:?}").contains("metered: true"));
    let b = rpc.latest_blockhash().await.unwrap();
    let tx = signed(&Keypair::new(), b.hash);
    let sig = rpc.send(&tx).await.unwrap();
    rpc.signature_status(&sig).await.unwrap();
    rpc.accounts(&[programs::NATIVE_MINT]).await.unwrap();
    rpc.slot().await.unwrap();
    rpc.health().await.unwrap();
    assert_eq!(
        *seen.lock().unwrap(),
        [
            "getLatestBlockhash",
            "getSignatureStatuses",
            "getMultipleAccounts",
            "getSlot",
            "getHealth"
        ]
    );
    // An error answer is still a billed request.
    let _ = rpc.call("noSuchMethod", json!([])).await;
    assert_eq!(seen.lock().unwrap().len(), 6);
}
