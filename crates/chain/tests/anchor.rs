//! Anchors end to end without a network: `SocketSigner` against a real
//! `mb-signer` server in this process (its anchor key, its refusals, no
//! anchor key), and an anchor sent to the fake node and read back with
//! `transaction_memos`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mb_chain::{
    ANCHOR_CU_LIMIT, ChainRpc, Confirmation, Hash, MEMO_PROGRAM_ID, SignError, SocketSigner,
    anchor_tx,
};
use mb_fakes::FakeSolana;
use mb_signer::key::SessionKey;
use mb_signer::policy::AnchorLimits;
use mb_signer::{Journal, Signer};
use mb_swig::mandate::{Mandate, Mode};
use serde_json::json;
use solana_address::Address;

/// A real signer (session key, and an anchor key if `anchor`) serving a
/// socket in a temporary directory, on a thread of its own (left running
/// until the test process ends, so no runtime is dropped inside another).
struct Served {
    path: PathBuf,
    anchor: Option<Address>,
    _dir: tempfile::TempDir,
}

fn serve(anchor: bool, limits: AnchorLimits) -> Served {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mandate::c2_default();
    m.mode = Mode::Direct;
    let journal = Journal::open(&dir.path().join("j.jsonl")).unwrap();
    let mut s = Signer::new(SessionKey::generate(), m, journal).unwrap();
    let mut pk = None;
    if anchor {
        let k = SessionKey::generate();
        pk = Some(k.pubkey());
        s = s.with_anchor(k, limits).unwrap();
    }
    let path = dir.path().join("signer.sock");
    let (s, p) = (Arc::new(s), path.clone());
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _ = rt.block_on(mb_signer::server::serve(s, &p));
    });
    let t0 = Instant::now();
    while !path.exists() {
        assert!(t0.elapsed() < Duration::from_secs(10), "no socket");
        std::thread::sleep(Duration::from_millis(10));
    }
    Served {
        path,
        anchor: pk,
        _dir: dir,
    }
}

fn memo() -> String {
    mb_anchor::memo_text(&[0x33; 32], 5, 77)
}

#[test]
fn socket_signer_round_trip_with_a_real_signer() {
    let s = serve(true, AnchorLimits::default());
    let me = s.anchor.unwrap();
    let c = SocketSigner::new(&s.path);
    let info = c.anchor_pubkey().unwrap();
    assert_eq!(info.pubkey, me);
    assert_eq!((info.left_tx, info.left_lamports), (300, 3_000_000));

    let tx = anchor_tx(&me, &memo(), Hash::new_from_array([1; 32]), 10_000);
    let (signed, sig) = c.sign_anchor(tx.clone()).unwrap();
    assert_eq!(signed.message, tx.message);
    assert_eq!(signed.signatures, vec![sig]);
    assert!(sig.verify(me.as_ref(), &signed.message.serialize()));
    assert!(mb_chain::signer::fully_signed(&signed));
    let info = c.anchor_pubkey().unwrap();
    assert_eq!(
        (info.left_tx, info.left_lamports),
        (299, 3_000_000 - 5_000 - 300)
    );

    // A refusal comes back typed, with the signer's reason.
    let not_mine = anchor_tx(
        &Address::new_from_array([9; 32]),
        &memo(),
        Hash::new_from_array([1; 32]),
        1,
    );
    assert_eq!(
        c.sign_anchor(not_mine),
        Err(SignError::Refused(
            "the fee payer is not the anchor key".into()
        ))
    );
    let pricey = anchor_tx(&me, &memo(), Hash::new_from_array([1; 32]), 50_001);
    assert!(
        matches!(c.sign_anchor(pricey), Err(SignError::Refused(r)) if r.contains("compute-unit price"))
    );
}

#[test]
fn socket_signer_reports_a_reached_cap_as_a_refusal() {
    let s = serve(
        true,
        AnchorLimits {
            max_tx_per_day: 1,
            ..AnchorLimits::default()
        },
    );
    let me = s.anchor.unwrap();
    let c = SocketSigner::new(&s.path);
    let tx = anchor_tx(&me, &memo(), Hash::new_from_array([1; 32]), 1);
    c.sign_anchor(tx.clone()).unwrap();
    assert!(
        matches!(c.sign_anchor(tx), Err(SignError::Refused(r)) if r.starts_with("anchor cap reached"))
    );
}

#[test]
fn without_an_anchor_key_the_socket_signer_says_so() {
    let s = serve(false, AnchorLimits::default());
    let c = SocketSigner::new(&s.path);
    assert_eq!(c.anchor_pubkey(), Err(SignError::NoAnchorKey));
    let tx = anchor_tx(
        &Address::new_from_array([9; 32]),
        &memo(),
        Hash::new_from_array([1; 32]),
        1,
    );
    assert_eq!(c.sign_anchor(tx), Err(SignError::NoAnchorKey));
    // Nobody listening: unavailable, not "no anchor key".
    let gone = SocketSigner::new(s.path.with_file_name("none.sock"));
    assert!(matches!(
        gone.anchor_pubkey(),
        Err(SignError::Unavailable(_))
    ));
}

/// Signed by the real signer, sent to the fake node, landed, and read back:
/// the memo from the Memo instruction, the anchor key as the only signer,
/// success, slot and block time.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn transaction_memos_reads_a_landed_anchor() {
    let s = serve(true, AnchorLimits::default());
    let me = s.anchor.unwrap();
    let node = FakeSolana::start();
    node.set_auto_land(true);
    let rpc = ChainRpc::new(&node.url, None);
    let b = rpc.latest_blockhash().await.unwrap();
    let c = SocketSigner::new(&s.path);
    let tx = anchor_tx(&me, &memo(), b.hash, 1_000);
    let (signed, sig) = tokio::task::spawn_blocking(move || c.sign_anchor(tx))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(rpc.send(&signed).await.unwrap(), sig);
    let landed = rpc
        .confirm(
            &sig,
            b.last_valid_block_height,
            Instant::now() + Duration::from_secs(5),
            Duration::from_millis(10),
        )
        .await;
    assert!(matches!(landed, Confirmation::Landed { err: None, .. }));

    let t = rpc.transaction_memos(&sig).await.unwrap().expect("indexed");
    assert_eq!(t.memos, [memo()]);
    assert!(t.succeeded);
    assert_eq!(t.signers, [me]);
    assert_eq!(t.slot, node.slot());
    assert!(t.block_time.is_some());
    let p = &node.calls("getTransaction")[0];
    assert_eq!(p[1]["encoding"], "json");
    assert_eq!(p[1]["maxSupportedTransactionVersion"], 0);

    // The record checks against a proof of that memo.
    let leaves = [mb_anchor::leaf(mb_anchor::Kind::Memo, "1", b"x")];
    let mut proof = mb_anchor::prove(
        &leaves,
        0,
        &mb_anchor::RecordRef::new(mb_anchor::Kind::Memo, "1"),
        b"x",
        5,
        "localnet",
    );
    proof.anchor_key = Some(me.to_string());
    assert_eq!(
        proof.check_chain(&t.chain_tx()),
        Err(mb_anchor::VerifyError::NotLanded)
    );
    proof.landing = Some(mb_anchor::Landing {
        signature: sig.to_string(),
        slot: t.slot,
        block_time: t.block_time,
    });
    // This proof's memo is its own root's, not the one sent.
    assert_eq!(
        proof.check_chain(&t.chain_tx()),
        Err(mb_anchor::VerifyError::ChainMemo)
    );
    let mut chain = t.chain_tx();
    assert_eq!((chain.slot, chain.block_time), (Some(t.slot), t.block_time));
    chain.memos.push(proof.memo.clone());
    assert_eq!(proof.check_chain(&chain), Ok(()));
    // A proof naming another slot than the chain's doesn't verify.
    let mut moved = proof.clone();
    moved.landing.as_mut().unwrap().slot = t.slot - 1;
    assert_eq!(
        moved.check_chain(&chain),
        Err(mb_anchor::VerifyError::Landing)
    );

    // A failed transaction, and one the node doesn't have.
    let failed = sig_of(7);
    node.set_transaction(
        &failed,
        json!({"slot": 3, "blockTime": null,
               "transaction": {"message": {
                   "header": {"numRequiredSignatures": 1},
                   "accountKeys": [me.to_string(), MEMO_PROGRAM_ID.to_string()],
                   "instructions": [{"programIdIndex": 1, "accounts": [],
                                     "data": bs58::encode(memo()).into_string()}]}},
               "meta": {"err": {"InstructionError": [0, {"Custom": 1}]}}}),
    );
    let t = rpc
        .transaction_memos(&failed.parse().unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!((t.succeeded, t.memos.len(), t.block_time), (false, 1, None));
    assert_eq!(
        rpc.transaction_memos(&sig_of(8).parse().unwrap())
            .await
            .unwrap(),
        None
    );
    let _ = ANCHOR_CU_LIMIT;
}

fn sig_of(n: u8) -> String {
    bs58::encode([n; 64]).into_string()
}
