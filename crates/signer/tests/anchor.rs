//! The anchor key (Phase 8): it signs one `mb-anchor/1` Memo transaction
//! paid by itself and refuses everything else; its daily caps hold across
//! restarts (rebuilt from the journal); it and the session key never sign
//! each other's transactions; without one the anchor ops say so.

mod common;

use std::sync::atomic::{AtomicU64, Ordering};

use common::*;
use mb_signer::key::SessionKey;
use mb_signer::policy::{AnchorLimits, MEMO};
use mb_signer::{ANCHOR_ACCOUNT, Entry, Journal, Signer};
use mb_swig::mandate::{Mandate, Mode};
use mb_swig::programs::{COMPUTE_BUDGET, TOKEN};
use serde_json::{Value, json};
use solana_address::Address;
use solana_hash::Hash;
use solana_instruction::{AccountMeta, Instruction};
use solana_transaction::versioned::VersionedTransaction;

const T0: u64 = 1_800_000_000_000;

fn clock() -> u64 {
    T0
}

/// A clock only the rolling-window test moves.
static NOW: AtomicU64 = AtomicU64::new(T0);
fn moving_clock() -> u64 {
    NOW.load(Ordering::SeqCst)
}

fn direct() -> Mandate {
    let mut m = Mandate::c2_default();
    m.mode = Mode::Direct;
    m
}

fn copy(k: &SessionKey) -> SessionKey {
    SessionKey::from_base58(&k.insecure_base58()).unwrap()
}

struct T {
    s: Signer,
    session: Address,
    anchor: Address,
    session_key: SessionKey,
    anchor_key: SessionKey,
    journal: std::path::PathBuf,
    _dir: tempfile::TempDir,
}

impl T {
    fn new(limits: AnchorLimits) -> T {
        Self::with(limits, clock, None)
    }

    fn with(limits: AnchorLimits, clock: fn() -> u64, dir: Option<tempfile::TempDir>) -> T {
        let (session_key, anchor_key) = (SessionKey::generate(), SessionKey::generate());
        let dir = dir.unwrap_or_else(|| tempfile::tempdir().unwrap());
        let journal = dir.path().join("j.jsonl");
        let s = Signer::with_clock(
            copy(&session_key),
            direct(),
            Journal::open(&journal).unwrap(),
            clock,
        )
        .unwrap()
        .with_anchor(copy(&anchor_key), limits)
        .unwrap();
        T {
            s,
            session: session_key.pubkey(),
            anchor: anchor_key.pubkey(),
            session_key,
            anchor_key,
            journal,
            _dir: dir,
        }
    }

    /// The same keys and journal in a new signer, as after a restart.
    fn restart(self, limits: AnchorLimits, clock: fn() -> u64) -> T {
        let s = Signer::with_clock(
            copy(&self.session_key),
            direct(),
            Journal::open(&self.journal).unwrap(),
            clock,
        )
        .unwrap()
        .with_anchor(copy(&self.anchor_key), limits)
        .unwrap();
        T { s, ..self }
    }

    fn ask(&self, req: Value) -> Value {
        self.s.handle(&req.to_string())
    }

    fn sign_anchor(&self, tx: &VersionedTransaction) -> Value {
        self.ask(json!({"op": "sign_anchor", "tx": b64(tx), "purpose": "batch 1"}))
    }

    fn sign(&self, tx: &VersionedTransaction) -> Value {
        self.ask(json!({"op": "sign", "tx": b64(tx), "purpose": "test"}))
    }

    /// A valid anchor at `price` micro-lamports per compute unit.
    fn anchor_tx(&self, price: u64) -> VersionedTransaction {
        mb_chain::anchor_tx(&self.anchor, &memo(), Hash::new_from_array([4; 32]), price)
    }

    fn entries(&self) -> Vec<Entry> {
        Journal::open(&self.journal).unwrap().entries().unwrap()
    }
}

fn memo() -> String {
    mb_anchor::memo_text(&[0x5a; 32], 17, 1_234)
}

fn memo_ix(data: &[u8], accounts: Vec<AccountMeta>) -> Instruction {
    Instruction {
        program_id: MEMO,
        accounts,
        data: data.to_vec(),
    }
}

fn refused(v: &Value, why: &str) {
    assert_eq!(v["ok"], false, "{v}");
    let r = v["refused"].as_str().unwrap_or_else(|| panic!("{v}"));
    assert!(r.contains(why), "refused for {r:?}, expected {why:?}");
}

fn signed_by(v: &Value, key: &Address) -> VersionedTransaction {
    assert_eq!(v["ok"], true, "{v}");
    let tx = from_b64(v["tx"].as_str().unwrap());
    assert_eq!(tx.signatures.len(), 1);
    assert!(tx.signatures[0].verify(key.as_ref(), &tx.message.serialize()));
    assert_eq!(v["signature"], tx.signatures[0].to_string());
    tx
}

#[test]
fn the_anchor_policy_signs_a_valid_memo_tx_with_the_anchor_key() {
    let t = T::new(AnchorLimits::default());
    let unsigned_tx = t.anchor_tx(50_000);
    let tx = signed_by(&t.sign_anchor(&unsigned_tx), &t.anchor);
    assert_eq!(tx.message, unsigned_tx.message);
    let e = t.entries();
    let last = e.last().unwrap();
    assert_eq!(last.op, "sign_anchor");
    assert_eq!(last.account.as_deref(), Some(ANCHOR_ACCOUNT));
    assert_eq!(last.verdict, "signed");
    assert_eq!(last.purpose.as_deref(), Some("batch 1"));
    // 5,000 for the signature + 60,000 units × 50,000 micro-lamports.
    assert_eq!(last.outflow.as_ref().unwrap().lamports, 5_000 + 3_000);
    assert!(last.programs.contains(&MEMO.to_string()));
    let v = t.ask(json!({"op": "anchor_pubkey"}));
    assert_eq!(
        v,
        json!({"ok": true, "pubkey": t.anchor.to_string(),
               "left": {"tx": 299, "lamports": 3_000_000 - 8_000}})
    );
}

#[test]
fn the_anchor_policy_refuses_a_transfer() {
    let t = T::new(AnchorLimits::default());
    let ixs = [
        memo_ix(memo().as_bytes(), vec![]),
        transfer(&t.anchor, &Address::new_from_array([9; 32]), 1_000),
    ];
    refused(
        &t.sign_anchor(&unsigned(&ixs, &t.anchor)),
        "only the Memo program",
    );
}

#[test]
fn the_anchor_policy_refuses_a_token_instruction() {
    let t = T::new(AnchorLimits::default());
    let mut data = vec![3];
    data.extend(5u64.to_le_bytes());
    let token = Instruction {
        program_id: TOKEN,
        accounts: vec![
            AccountMeta::new(Address::new_from_array([1; 32]), false),
            AccountMeta::new(Address::new_from_array([2; 32]), false),
            AccountMeta::new_readonly(t.anchor, true),
        ],
        data,
    };
    let ixs = [memo_ix(memo().as_bytes(), vec![]), token];
    refused(
        &t.sign_anchor(&unsigned(&ixs, &t.anchor)),
        "only the Memo program",
    );
}

#[test]
fn the_anchor_policy_refuses_another_program() {
    let t = T::new(AnchorLimits::default());
    let other = Instruction {
        program_id: Address::new_from_array([77; 32]),
        accounts: vec![],
        data: memo().into_bytes(),
    };
    refused(
        &t.sign_anchor(&unsigned(&[other], &t.anchor)),
        "only the Memo program",
    );
    // The old Memo program (v1) is another program too.
    let v1 = Instruction {
        program_id: Address::from_str_const("Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo"),
        accounts: vec![],
        data: memo().into_bytes(),
    };
    refused(
        &t.sign_anchor(&unsigned(&[v1], &t.anchor)),
        "only the Memo program",
    );
}

#[test]
fn the_anchor_policy_refuses_a_second_signer() {
    let t = T::new(AnchorLimits::default());
    let other = Address::new_from_array([8; 32]);
    let ix = memo_ix(
        memo().as_bytes(),
        vec![AccountMeta::new_readonly(other, true)],
    );
    refused(
        &t.sign_anchor(&unsigned(&[ix], &t.anchor)),
        "signatures besides the anchor key's",
    );
    // An account that isn't a signer is refused as well.
    let ix = memo_ix(
        memo().as_bytes(),
        vec![AccountMeta::new_readonly(other, false)],
    );
    refused(
        &t.sign_anchor(&unsigned(&[ix], &t.anchor)),
        "an account other than the anchor key",
    );
}

#[test]
fn the_anchor_policy_refuses_a_memo_that_is_not_mb_anchor() {
    let t = T::new(AnchorLimits::default());
    for bad in [
        "hello".to_string(),
        "mb-anchor/2 ".to_string() + &"ab".repeat(32) + " 1 1",
        "mb-anchor/1 not-a-root 1 1".to_string(),
        memo() + " extra",
    ] {
        let ix = memo_ix(bad.as_bytes(), vec![]);
        refused(
            &t.sign_anchor(&unsigned(&[ix], &t.anchor)),
            "not an mb-anchor/1 anchor",
        );
    }
    let ix = memo_ix(&[0xff, 0xfe, 0xfd], vec![]);
    refused(&t.sign_anchor(&unsigned(&[ix], &t.anchor)), "not UTF-8");
    let two = [
        memo_ix(memo().as_bytes(), vec![]),
        memo_ix(memo().as_bytes(), vec![]),
    ];
    refused(
        &t.sign_anchor(&unsigned(&two, &t.anchor)),
        "exactly one memo",
    );
    let none = [Instruction {
        program_id: COMPUTE_BUDGET,
        accounts: vec![],
        data: vec![2, 0x30, 0x75, 0, 0],
    }];
    refused(
        &t.sign_anchor(&unsigned(&none, &t.anchor)),
        "exactly one memo",
    );
}

#[test]
fn the_anchor_policy_refuses_a_too_long_memo() {
    let t = T::new(AnchorLimits::default());
    // A well-formed line made long with a huge batch number's zeros is
    // still over 200 bytes.
    let long = format!(
        "{} {} 1 1{}",
        mb_anchor::DOMAIN,
        "ab".repeat(32),
        "0".repeat(150)
    );
    assert!(long.len() > 200);
    let ix = memo_ix(long.as_bytes(), vec![]);
    refused(
        &t.sign_anchor(&unsigned(&[ix], &t.anchor)),
        "over the anchor's 200",
    );
}

#[test]
fn the_anchor_policy_refuses_an_over_price_compute_budget() {
    let t = T::new(AnchorLimits::default());
    refused(
        &t.sign_anchor(&t.anchor_tx(50_001)),
        "compute-unit price of 50001 micro-lamports, over the anchor's 50000",
    );
    // Anything but a limit and a price is refused too.
    let heap = Instruction {
        program_id: COMPUTE_BUDGET,
        accounts: vec![],
        data: vec![1, 0, 0, 1, 0],
    };
    let ixs = [heap, memo_ix(memo().as_bytes(), vec![])];
    refused(
        &t.sign_anchor(&unsigned(&ixs, &t.anchor)),
        "only SetComputeUnitLimit and SetComputeUnitPrice",
    );
    signed_by(&t.sign_anchor(&t.anchor_tx(50_000)), &t.anchor);
}

#[test]
fn the_daily_transaction_cap_holds_and_is_rebuilt_after_a_restart() {
    let limits = AnchorLimits {
        max_tx_per_day: 2,
        ..AnchorLimits::default()
    };
    let t = T::new(limits);
    signed_by(&t.sign_anchor(&t.anchor_tx(1)), &t.anchor);
    signed_by(&t.sign_anchor(&t.anchor_tx(2)), &t.anchor);
    refused(
        &t.sign_anchor(&t.anchor_tx(3)),
        "anchor cap reached: 2 transactions",
    );
    let t = t.restart(limits, clock);
    refused(&t.sign_anchor(&t.anchor_tx(4)), "anchor cap reached");
    assert_eq!(t.ask(json!({"op": "anchor_pubkey"}))["left"]["tx"], 0);
}

#[test]
fn the_daily_fee_cap_holds_and_is_rebuilt_after_a_restart() {
    // Two anchors at 8,000 lamports fit in 21,100; a third doesn't.
    let limits = AnchorLimits {
        max_lamports_per_day: 21_100,
        ..AnchorLimits::default()
    };
    let t = T::new(limits);
    signed_by(&t.sign_anchor(&t.anchor_tx(50_000)), &t.anchor);
    signed_by(&t.sign_anchor(&t.anchor_tx(50_000)), &t.anchor);
    refused(
        &t.sign_anchor(&t.anchor_tx(50_000)),
        "anchor cap reached: a fee of up to 8000 lamports, 5100 left of 21100",
    );
    let t = t.restart(limits, clock);
    refused(&t.sign_anchor(&t.anchor_tx(50_000)), "anchor cap reached");
    // A cheaper one still fits what is left (5,000 + 60 lamports), and
    // then nothing does.
    signed_by(&t.sign_anchor(&t.anchor_tx(1_000)), &t.anchor);
    refused(&t.sign_anchor(&t.anchor_tx(0)), "anchor cap reached");
}

#[test]
fn the_caps_roll_over_24_hours() {
    let limits = AnchorLimits {
        max_tx_per_day: 1,
        ..AnchorLimits::default()
    };
    let t = T::with(limits, moving_clock, None);
    signed_by(&t.sign_anchor(&t.anchor_tx(1)), &t.anchor);
    NOW.store(T0 + 23 * 3_600_000, Ordering::SeqCst);
    refused(&t.sign_anchor(&t.anchor_tx(2)), "anchor cap reached");
    NOW.store(T0 + 24 * 3_600_000 + 1, Ordering::SeqCst);
    let t = t.restart(limits, moving_clock);
    signed_by(&t.sign_anchor(&t.anchor_tx(3)), &t.anchor);
}

#[test]
fn the_session_keys_sign_refuses_an_anchor_memo_tx() {
    let t = T::new(AnchorLimits::default());
    // Paid by the session key: the Memo program isn't in the mandate.
    let tx = mb_chain::anchor_tx(&t.session, &memo(), Hash::new_from_array([4; 32]), 1_000);
    refused(
        &t.sign(&tx),
        &format!("program {MEMO} is not in the mandate"),
    );
    // In Swig mode a memo at top level is refused as well.
    let key = SessionKey::generate();
    let me = key.pubkey();
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mandate::c2_default();
    let config = Address::new_from_array([21; 32]);
    m.swig = Some(config);
    m.wallet = Some(mb_swig::ix::wallet_address(&config).0);
    m.role_id = Some(1);
    let s =
        Signer::with_clock(key, m, Journal::open(&dir.path().join("j")).unwrap(), clock).unwrap();
    let tx = mb_chain::anchor_tx(&me, &memo(), Hash::new_from_array([4; 32]), 1_000);
    let v = s.handle(&json!({"op": "sign", "tx": b64(&tx)}).to_string());
    refused(&v, "at top level");
}

#[test]
fn sign_never_signs_with_the_anchor_key() {
    let t = T::new(AnchorLimits::default());
    // A valid anchor, paid by the anchor key, sent to `sign`.
    let v = t.sign(&t.anchor_tx(1_000));
    refused(&v, "the fee payer is not the session key");
    let last = t.entries().pop().unwrap();
    assert_eq!((last.op.as_str(), last.account), ("sign", None));
}

#[test]
fn sign_anchor_never_signs_with_the_session_key() {
    let t = T::new(AnchorLimits::default());
    let tx = mb_chain::anchor_tx(&t.session, &memo(), Hash::new_from_array([4; 32]), 1_000);
    refused(&t.sign_anchor(&tx), "the fee payer is not the anchor key");
    // And a trade paid by the session key.
    let a = swap_accounts(t.session);
    refused(
        &t.sign_anchor(&unsigned(&[buy_exact(&a, SOL / 10)], &t.session)),
        "the fee payer is not the anchor key",
    );
}

#[test]
fn anchors_never_count_against_the_mandate() {
    let t = T::new(AnchorLimits::default());
    let before = t.ask(json!({"op": "mandate"}))["left"].clone();
    signed_by(&t.sign_anchor(&t.anchor_tx(50_000)), &t.anchor);
    let t = t.restart(AnchorLimits::default(), clock);
    assert_eq!(t.ask(json!({"op": "mandate"}))["left"], before);
}

#[test]
fn without_an_anchor_key_the_ops_say_so() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("j.jsonl");
    let key = SessionKey::generate();
    let me = key.pubkey();
    let s = Signer::with_clock(key, direct(), Journal::open(&path).unwrap(), clock).unwrap();
    assert_eq!(s.anchor_pubkey(), None);
    let no = json!({"ok": false, "error": "no anchor key"});
    assert_eq!(s.handle(r#"{"op":"anchor_pubkey"}"#), no);
    let tx = mb_chain::anchor_tx(&me, &memo(), Hash::new_from_array([4; 32]), 1);
    let v = s.handle(&json!({"op": "sign_anchor", "tx": b64(&tx)}).to_string());
    assert_eq!(v, no);
    let e = Journal::open(&path).unwrap().entries().unwrap();
    assert_eq!(e.len(), 2);
    assert!(
        e.iter()
            .all(|e| e.account.as_deref() == Some(ANCHOR_ACCOUNT)
                && e.verdict == "error"
                && e.signature.is_none())
    );
}

#[test]
fn the_anchor_key_cannot_be_the_session_key() {
    let dir = tempfile::tempdir().unwrap();
    let key = SessionKey::generate();
    let same = copy(&key);
    let s = Signer::with_clock(
        key,
        direct(),
        Journal::open(&dir.path().join("j")).unwrap(),
        clock,
    )
    .unwrap();
    let e = s
        .with_anchor(same, AnchorLimits::default())
        .err()
        .unwrap()
        .to_string();
    assert!(e.contains("must not be the session key"), "{e}");
}

/// What the signer signs runs in LiteSVM, which loads the real Memo
/// program (v2), within the anchor's compute limit.
#[test]
fn a_signed_anchor_lands_in_litesvm() {
    let t = T::new(AnchorLimits::default());
    let mut svm = litesvm::LiteSVM::new();
    svm.airdrop(&t.anchor, 1_000_000_000).unwrap();
    let tx = mb_chain::anchor_tx(&t.anchor, &memo(), svm.latest_blockhash(), 50_000);
    let signed = signed_by(&t.sign_anchor(&tx), &t.anchor);
    let meta = svm.send_transaction(signed).expect("the anchor lands");
    assert!(
        meta.compute_units_consumed < mb_chain::ANCHOR_CU_LIMIT as u64,
        "{} compute units",
        meta.compute_units_consumed
    );
    assert!(
        meta.logs.iter().any(|l| l.contains(&memo())),
        "{:?}",
        meta.logs
    );
    let fee = 1_000_000_000 - svm.get_account(&t.anchor).unwrap().lamports;
    assert_eq!(fee, 8_000, "the fee the policy counted");
}

/// Anchor-only (the community edition): the anchor key and no session key.
/// Anchors are signed under the same policy and caps (rebuilt after a
/// restart); everything the session key would do is refused, with the
/// reason journaled, and a trade paid by any key is never signed.
#[test]
fn an_anchor_only_signer_signs_anchors_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("j.jsonl");
    let anchor_key = SessionKey::generate();
    let anchor = anchor_key.pubkey();
    let limits = AnchorLimits {
        max_tx_per_day: 2,
        ..AnchorLimits::default()
    };
    let s = Signer::anchor_only_with_clock(
        copy(&anchor_key),
        limits,
        Journal::open(&path).unwrap(),
        clock,
    )
    .unwrap();
    assert!(s.is_anchor_only());
    assert_eq!(s.pubkey(), None);
    assert_eq!(s.anchor_pubkey(), Some(anchor));
    let ask = |s: &Signer, v: Value| s.handle(&v.to_string());
    let tx = mb_chain::anchor_tx(&anchor, &memo(), Hash::new_from_array([4; 32]), 1_000);
    signed_by(
        &ask(&s, json!({"op": "sign_anchor", "tx": b64(&tx)})),
        &anchor,
    );
    assert_eq!(
        ask(&s, json!({"op": "anchor_pubkey"})),
        json!({"ok": true, "pubkey": anchor.to_string(),
               "left": {"tx": 1, "lamports": 3_000_000 - 5_060}})
    );
    // The session key's ops: nothing to answer with, nothing signed.
    let no = json!({"ok": false, "error": mb_signer::ANCHOR_ONLY});
    for op in ["pubkey", "mandate", "reload"] {
        assert_eq!(ask(&s, json!({"op": op})), no, "{op}");
    }
    // A trade paid by the anchor key, and the anchor itself, through `sign`.
    let a = swap_accounts(anchor);
    for t in [unsigned(&[buy_exact(&a, SOL / 10)], &anchor), tx.clone()] {
        refused(
            &ask(&s, json!({"op": "sign", "tx": b64(&t)})),
            "anchor-only",
        );
    }
    // A trade through `sign_anchor` is still refused by the anchor policy.
    refused(
        &ask(
            &s,
            json!({"op": "sign_anchor", "tx": b64(&unsigned(&[buy_exact(&a, SOL / 10)], &anchor))}),
        ),
        "",
    );
    let e = Journal::open(&path).unwrap().entries().unwrap();
    let signed: Vec<&Entry> = e.iter().filter(|e| e.verdict == "signed").collect();
    assert_eq!(signed.len(), 1);
    assert_eq!(signed[0].account.as_deref(), Some(ANCHOR_ACCOUNT));
    assert!(
        e.iter()
            .filter(|e| e.op == "sign")
            .all(|e| e.verdict == "refused" && e.reason.as_deref() == Some(mb_signer::ANCHOR_ONLY))
    );
    // Restarted: the cap still counts the anchor signed before.
    drop(s);
    let s =
        Signer::anchor_only_with_clock(anchor_key, limits, Journal::open(&path).unwrap(), clock)
            .unwrap();
    assert_eq!(ask(&s, json!({"op": "anchor_pubkey"}))["left"]["tx"], 1);
    signed_by(
        &ask(&s, json!({"op": "sign_anchor", "tx": b64(&tx)})),
        &anchor,
    );
    refused(
        &ask(&s, json!({"op": "sign_anchor", "tx": b64(&tx)})),
        "anchor cap reached",
    );
}
