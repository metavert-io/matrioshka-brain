//! Anchors (Phase 8, proof of foresight): the Memo transaction that puts a
//! batch's Merkle root on Solana, and what a landed one carries.
//!
//! [`anchor_tx`] builds it unsigned for `mb-signer`'s anchor key
//! ([`crate::SocketSigner::sign_anchor`]); [`crate::ChainRpc::transaction_memos`]
//! reads a landed one back. The memo's text is `mb_anchor::memo_text`.

use serde_json::Value;
use solana_address::Address;
use solana_hash::Hash;
use solana_instruction::Instruction;
use solana_message::{VersionedMessage, v0};
use solana_signature::Signature;
use solana_transaction::versioned::VersionedTransaction;

use crate::programs::{set_compute_unit_limit, set_compute_unit_price};

/// The SPL Memo program (v2).
pub const MEMO_PROGRAM_ID: Address = Address::from_str_const(mb_anchor::MEMO_PROGRAM);

/// The compute-unit limit an anchor sets. The real Memo program (v2) costs
/// about 370 units a byte: a 90-byte anchor memo used 33,388 units on both
/// mainnet and devnet (simulated 2026-12-16), so 30,000 failed on chain with
/// `ProgramFailedToComplete`. LiteSVM's bundled Memo program costs less, so
/// its tests can't catch this; [`tests::limit_covers_the_longest_memo`]
/// holds the limit to the measured cost instead.
pub const ANCHOR_CU_LIMIT: u32 = 60_000;

/// What the real Memo program (v2) cost per byte of memo, measured on
/// mainnet and devnet (33,388 units for 90 bytes, 2026-12-16), rounded up.
pub const MEMO_CU_PER_BYTE_MEASURED: u32 = 375;

/// The anchor transaction for `memo`, unsigned: a v0 message without lookup
/// tables, paid by `payer` (the anchor key, its only signer), with
/// `SetComputeUnitLimit(ANCHOR_CU_LIMIT)`, `SetComputeUnitPrice(cu_price_micro)`
/// and one Memo instruction carrying `memo` and naming no accounts.
pub fn anchor_tx(
    payer: &Address,
    memo: &str,
    blockhash: Hash,
    cu_price_micro: u64,
) -> VersionedTransaction {
    let ixs = [
        set_compute_unit_limit(ANCHOR_CU_LIMIT),
        set_compute_unit_price(cu_price_micro),
        Instruction {
            program_id: MEMO_PROGRAM_ID,
            accounts: vec![],
            data: memo.as_bytes().to_vec(),
        },
    ];
    let m = v0::Message::try_compile(payer, &ixs, &[], blockhash)
        .expect("a message without lookup tables compiles");
    VersionedTransaction {
        signatures: vec![Signature::default(); m.header.num_required_signatures as usize],
        message: VersionedMessage::V0(m),
    }
}

/// What a landed transaction carries, as `getTransaction` reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxMemos {
    /// The data of its top-level Memo instructions, as UTF-8 (instructions
    /// whose data isn't UTF-8 are left out). Read from the instructions,
    /// never the logs.
    pub memos: Vec<String>,
    /// `meta.err` was null.
    pub succeeded: bool,
    /// Its signers: the first `numRequiredSignatures` account keys.
    pub signers: Vec<Address>,
    pub slot: u64,
    /// Unix seconds, when the node knows the block's time.
    pub block_time: Option<i64>,
}

impl TxMemos {
    /// As `mb_anchor`'s verifier takes it ([`mb_anchor::Proof::check_chain`]).
    pub fn chain_tx(&self) -> mb_anchor::ChainTx {
        mb_anchor::ChainTx {
            memos: self.memos.clone(),
            succeeded: self.succeeded,
            signers: self.signers.iter().map(|s| s.to_string()).collect(),
            slot: Some(self.slot),
            block_time: self.block_time,
        }
    }
}

/// Reads a `getTransaction` result (JSON encoding). Program ids may sit in
/// the loaded addresses (writable, then read-only) after the static keys.
pub fn parse_tx_memos(v: &Value) -> anyhow::Result<TxMemos> {
    use anyhow::Context as _;
    let parse = |s: &Value| -> anyhow::Result<Address> {
        s.as_str()
            .context("an account key is not text")?
            .parse()
            .map_err(|_| anyhow::anyhow!("an account key is not an address"))
    };
    let msg = &v["transaction"]["message"];
    let mut keys: Vec<Address> = msg["accountKeys"]
        .as_array()
        .context("the transaction has no account keys")?
        .iter()
        .map(parse)
        .collect::<anyhow::Result<_>>()?;
    let n = msg["header"]["numRequiredSignatures"]
        .as_u64()
        .context("the transaction has no header")? as usize;
    let signers = keys.iter().take(n).copied().collect();
    let loaded = &v["meta"]["loadedAddresses"];
    for part in ["writable", "readonly"] {
        for k in loaded[part].as_array().into_iter().flatten() {
            keys.push(parse(k)?);
        }
    }
    let mut memos = vec![];
    for ix in msg["instructions"].as_array().into_iter().flatten() {
        let Some(program) = ix["programIdIndex"]
            .as_u64()
            .and_then(|i| keys.get(i as usize))
        else {
            continue;
        };
        if *program != MEMO_PROGRAM_ID {
            continue;
        }
        let data = bs58::decode(ix["data"].as_str().unwrap_or_default())
            .into_vec()
            .context("a memo's data is not base58")?;
        if let Ok(s) = String::from_utf8(data) {
            memos.push(s);
        }
    }
    let meta = &v["meta"];
    Ok(TxMemos {
        memos,
        succeeded: meta.is_object() && meta["err"].is_null(),
        signers,
        slot: v["slot"].as_u64().context("the transaction has no slot")?,
        block_time: v["blockTime"].as_i64(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programs::{COMPUTE_BUDGET_PROGRAM_ID, decode_compute_budget};

    /// The limit covers the longest memo the anchor format can produce
    /// (largest batch number and count) at the real Memo program's measured
    /// cost, with a quarter to spare for runtime cost changes.
    #[test]
    fn limit_covers_the_longest_memo() {
        let longest = mb_anchor::memo_text(&[0xff; 32], i64::MAX, u64::MAX);
        let needed = longest.len() as u64 * u64::from(MEMO_CU_PER_BYTE_MEASURED);
        assert!(
            u64::from(ANCHOR_CU_LIMIT) * 4 >= needed * 5,
            "{} bytes need about {needed} units; the limit {ANCHOR_CU_LIMIT} leaves under 25% spare",
            longest.len()
        );
        // The measurement itself: 90 bytes cost 33,388 units on chain.
        const { assert!(90 * MEMO_CU_PER_BYTE_MEASURED >= 33_388) };
    }

    /// One signer that pays; the compute budget and the memo only; the
    /// memo's bytes exactly, with no accounts; a v0 message without lookup
    /// tables.
    #[test]
    fn anchor_tx_shape() {
        let payer = Address::new_from_array([7; 32]);
        let root = [0xab; 32];
        let memo = mb_anchor::memo_text(&root, 42, 1_000);
        let bh = Hash::new_from_array([9; 32]);
        let tx = anchor_tx(&payer, &memo, bh, 12_345);
        let VersionedMessage::V0(m) = &tx.message else {
            panic!("not v0");
        };
        assert!(m.address_table_lookups.is_empty());
        assert_eq!(m.recent_blockhash, bh);
        assert_eq!(m.header.num_required_signatures, 1);
        assert_eq!(m.header.num_readonly_signed_accounts, 0);
        assert_eq!(tx.signatures, vec![Signature::default()]);
        assert_eq!(m.account_keys[0], payer, "the anchor key pays");
        let mut keys = m.account_keys.clone();
        keys.sort();
        let mut want = vec![payer, COMPUTE_BUDGET_PROGRAM_ID, MEMO_PROGRAM_ID];
        want.sort();
        assert_eq!(keys, want, "only the payer and the two programs");

        let ixs: Vec<Instruction> = m
            .instructions
            .iter()
            .map(|ci| Instruction {
                program_id: m.account_keys[ci.program_id_index as usize],
                accounts: vec![],
                data: ci.data.clone(),
            })
            .collect();
        assert_eq!(ixs.len(), 3);
        assert_eq!(
            decode_compute_budget(&ixs[0]),
            Some((Some(ANCHOR_CU_LIMIT), None))
        );
        assert_eq!(decode_compute_budget(&ixs[1]), Some((None, Some(12_345))));
        assert_eq!(ixs[2].program_id, MEMO_PROGRAM_ID);
        assert_eq!(ixs[2].data, memo.as_bytes());
        assert!(
            m.instructions[2].accounts.is_empty(),
            "the memo names no accounts"
        );
        assert!(m.instructions.iter().all(|ci| ci.accounts.is_empty()));
    }

    #[test]
    fn parses_memos_from_instructions_not_logs() {
        let payer = Address::new_from_array([7; 32]);
        let memo_b58 = bs58::encode(b"mb-anchor/1 hello").into_string();
        let v = serde_json::json!({
            "slot": 9, "blockTime": 1_800_000_000,
            "transaction": {"message": {
                "header": {"numRequiredSignatures": 1, "numReadonlySignedAccounts": 0,
                           "numReadonlyUnsignedAccounts": 1},
                "accountKeys": [payer.to_string(), COMPUTE_BUDGET_PROGRAM_ID.to_string()],
                "instructions": [
                    {"programIdIndex": 1, "accounts": [], "data": "3gJqkocMWaMm"},
                    {"programIdIndex": 2, "accounts": [], "data": memo_b58},
                    {"programIdIndex": 2, "accounts": [], "data": bs58::encode([0xff, 0xfe]).into_string()},
                ]}},
            "meta": {"err": null, "logMessages": ["Program log: Memo (len 3): \"not this\""],
                     "loadedAddresses": {"writable": [], "readonly": [MEMO_PROGRAM_ID.to_string()]}},
        });
        let t = parse_tx_memos(&v).unwrap();
        assert_eq!(t.memos, ["mb-anchor/1 hello"]);
        assert!(t.succeeded);
        assert_eq!(t.signers, [payer]);
        assert_eq!((t.slot, t.block_time), (9, Some(1_800_000_000)));
        assert_eq!(t.chain_tx().signers, [payer.to_string()]);
        assert_eq!(
            (t.chain_tx().slot, t.chain_tx().block_time),
            (Some(9), Some(1_800_000_000))
        );

        let mut failed = v.clone();
        failed["meta"]["err"] = serde_json::json!({"InstructionError": [0, "Custom"]});
        failed["blockTime"] = Value::Null;
        let t = parse_tx_memos(&failed).unwrap();
        assert!(!t.succeeded);
        assert_eq!(t.block_time, None);
    }
}
