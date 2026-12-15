//! The signer against the chain (LiteSVM with the real Swig and PumpSwap
//! programs): what it signs lands; what it refuses, forced through with the
//! same key, fails on chain as well.

mod common;

use common::{b64, from_b64};
use mb_signer::key::SessionKey;
use mb_signer::{Journal, Signer};
use mb_swig::errors;
use mb_swig::ix;
use mb_swig::mandate::{Mandate, SOL};
use mb_swig_testkit::{Env, setup_keyed, transfer};
use serde_json::json;
use solana_instruction::{AccountMeta, Instruction};
use solana_signer::Signer as _;
use solana_transaction::Transaction;

struct T {
    e: Env,
    s: Signer,
    _dir: tempfile::TempDir,
}

fn setup() -> T {
    let key = SessionKey::generate();
    let e = setup_keyed(Mandate::c2_default(), key.insecure_keypair());
    let dir = tempfile::tempdir().unwrap();
    let j = Journal::open(&dir.path().join("j.jsonl")).unwrap();
    let s = Signer::new(key, e.live_mandate(), j).unwrap();
    T { e, s, _dir: dir }
}

impl T {
    /// Asks the signer to sign `inner` wrapped through the role.
    fn ask(&mut self, inner: Vec<Instruction>) -> (Transaction, serde_json::Value) {
        let me = self.e.session.pubkey();
        let w = ix::wrap(&self.e.swig, self.e.role, &me, inner);
        let tx = self.e.unsigned(&w, &me);
        let v = self.s.handle(
            &json!({"op": "sign", "tx": b64(&tx.clone().into()), "purpose": "chain test"})
                .to_string(),
        );
        (tx, v)
    }

    /// Signs `tx` with the session key directly, around the signer.
    fn force(
        &mut self,
        mut tx: Transaction,
    ) -> anyhow::Result<litesvm::types::TransactionMetadata> {
        let bh = tx.message.recent_blockhash;
        tx.sign(&[&self.e.session], bh);
        self.e.send_tx(tx.into())
    }
}

#[test]
fn what_the_signer_signs_lands() {
    let mut t = setup();
    let buy = t.e.buy_ix(SOL / 10);
    let (_, v) = t.ask(vec![buy]);
    assert_eq!(v["ok"], true, "{v}");
    let signed = from_b64(v["tx"].as_str().unwrap());
    t.e.send_tx(signed).expect("the signed swap lands");
    assert!(t.e.token(&t.e.a.user_base_token_account) > 0);
}

#[test]
fn over_the_limit_refused_locally_and_on_chain() {
    let mut t = setup();
    let buy = t.e.buy_ix(6 * SOL / 10);
    let (tx, v) = t.ask(vec![buy]);
    assert_eq!(v["ok"], false);
    assert!(
        v["refused"]
            .as_str()
            .unwrap()
            .contains("over the daily limit")
    );
    let err = t.force(tx).unwrap_err().to_string();
    assert!(err.contains("InsufficientFunds"), "{err}");
}

#[test]
fn a_disallowed_program_refused_locally_and_on_chain() {
    let mut t = setup();
    let ix = Instruction {
        program_id: mb_venue_check::pumpswap::ix::FEE_PROGRAM_ID,
        accounts: vec![AccountMeta::new(t.e.swig.wallet, true)],
        data: vec![0; 8],
    };
    let (tx, v) = t.ask(vec![ix]);
    assert!(
        v["refused"]
            .as_str()
            .unwrap()
            .contains("not in the mandate"),
        "{v}"
    );
    let err = t.force(tx).unwrap_err().to_string();
    assert!(
        err.contains(&format!("Custom({})", errors::MISSING_PERMISSION)),
        "{err}"
    );
}

/// A foreign destination is refused by the signer; Swig would let it
/// through (it limits amounts, not destinations), which is why the signer
/// checks.
#[test]
fn a_foreign_destination_refused_locally_though_swig_allows_it() {
    let mut t = setup();
    let stranger = solana_address::Address::new_from_array([99; 32]);
    let w = t.e.swig.wallet;
    let (tx, v) = t.ask(vec![transfer(&w, &stranger, SOL / 10)]);
    assert!(
        v["refused"]
            .as_str()
            .unwrap()
            .contains("not the wallet's own"),
        "{v}"
    );
    t.force(tx).expect("Swig alone lets it through");
}
