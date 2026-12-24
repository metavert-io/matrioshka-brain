//! Proof of foresight, format `mb-anchor/1`: what is committed, how it is
//! hashed into a Merkle tree, the memo that puts the tree's root on
//! Solana, and the inclusion proof that ties one record to that memo.
//!
//! Everything here is SHA-256, so any tool can check it (the standalone
//! verifier `scripts/verify_anchor.py` uses Python's standard library, the
//! web app the browser's `crypto.subtle`). `vectors.json` beside this
//! crate pins the format; all three verifiers test against it.
//!
//! ## Leaves
//! A leaf commits to one record: its kind, its reference and its exact
//! bytes as they were when the batch was built.
//!
//! ```text
//! leaf = SHA-256( 0x00 ‖ "mb-anchor/1" ‖ 0x00 ‖ kind ‖ 0x00 ‖ ref ‖ 0x00 ‖ content )
//! ```
//!
//! | kind | ref | content |
//! |---|---|---|
//! | `journal` | the record's seq, decimal | the engine journal frame's payload, byte for byte (the journal on disk is the source of truth; the database's JSON copy is not byte-stable) |
//! | `policy` | the policy's content hash, 64 hex (blake3 of its canonical encoding) | [`canonical_json`] of `{name, version, hash}` |
//! | `model` | the artifact hash, 64 hex | [`canonical_json`] of `{hash, name, format, registry_hash}` |
//! | `memo` | the memo id, decimal | [`canonical_json`] of the memo as accepted |
//! | `proposal` | the proposal id, decimal | [`canonical_json`] of the proposal as decided |
//! | `community` | `screen.<id>`, `take.<id>` or `verdict.<id>` (the community edition's flags) | [`canonical_json`] of the flag as recorded (`mb_store::community_receipts`) |
//!
//! ## Tree
//! `node = SHA-256( 0x01 ‖ left ‖ right )`. Leaves are paired left to
//! right, level by level; an odd node at the end of a level moves up
//! unchanged (it is never paired with itself, so two different leaf lists
//! can't share a root). One leaf is its own root.
//!
//! ## Memo
//! One Memo transaction per batch, signed by the anchor key alone:
//! `mb-anchor/1 <root, 64 hex> <batch id> <leaf count>`.
//!
//! ## Proof
//! [`Proof`] (`mb-proof/1`, JSON): the record's kind, ref and content
//! (base64), the leaf, its index, the path (each step the sibling's hash
//! and which side it is on), the root, the batch and its memo, and, once it
//! landed, the transaction's signature, slot and block time. [`Proof::check`]
//! checks everything that doesn't need the chain; [`Proof::check_chain`]
//! checks a fetched transaction against it, including that it landed at the
//! slot (and block time) the proof says. A verifier shows the slot and time
//! it read from the chain, never the brain's. [`Proof::check_key`] checks
//! the proof's anchor key against one the verifier already trusts (a pin).

use std::fmt;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The format tag in every leaf and memo.
pub const DOMAIN: &str = "mb-anchor/1";
/// The proof's format tag.
pub const PROOF_FORMAT: &str = "mb-proof/1";
/// The SPL Memo program (v2), the only program an anchor calls besides the
/// compute budget.
pub const MEMO_PROGRAM: &str = "MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr";

pub type Hash = [u8; 32];

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

/// What a leaf commits to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Journal,
    Policy,
    Model,
    Memo,
    Proposal,
    /// The community edition's flags (a graduate's check, a take).
    Community,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::Journal,
        Kind::Policy,
        Kind::Model,
        Kind::Memo,
        Kind::Proposal,
        Kind::Community,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Journal => "journal",
            Kind::Policy => "policy",
            Kind::Model => "model",
            Kind::Memo => "memo",
            Kind::Proposal => "proposal",
            Kind::Community => "community",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A record as a person names it: `1234` or `journal:1234` (a journal
/// seq), `policy:<hash>`, `model:<hash>`, `memo:<id>`, `proposal:<id>`,
/// `community:screen.<id>`, `community:take.<id>` or `community:verdict.<id>`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RecordRef {
    pub kind: Kind,
    #[serde(rename = "ref")]
    pub reference: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RefError {
    #[error(
        "name a record as a journal seq (1234), policy:<hash>, model:<hash>, memo:<id> or proposal:<id>"
    )]
    Unknown,
    #[error("{0} takes a 64-character hex hash")]
    BadHash(Kind),
    #[error("{0} takes a whole number")]
    BadNumber(Kind),
    #[error("community takes screen.<id>, take.<id> or verdict.<id>")]
    BadFlag,
}

impl RecordRef {
    pub fn new(kind: Kind, reference: impl Into<String>) -> RecordRef {
        RecordRef {
            kind,
            reference: reference.into(),
        }
    }

    pub fn parse(s: &str) -> Result<RecordRef, RefError> {
        let s = s.trim();
        let (kind, r) = match s.split_once(':') {
            Some((k, r)) => (Kind::parse(k).ok_or(RefError::Unknown)?, r),
            None => (Kind::Journal, s),
        };
        match kind {
            Kind::Policy | Kind::Model => {
                let r = r.to_ascii_lowercase();
                if r.len() != 64 || !r.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(RefError::BadHash(kind));
                }
                Ok(RecordRef::new(kind, r))
            }
            Kind::Journal | Kind::Memo | Kind::Proposal => {
                let n: u64 = r.parse().map_err(|_| {
                    if s.contains(':') {
                        RefError::BadNumber(kind)
                    } else {
                        RefError::Unknown
                    }
                })?;
                Ok(RecordRef::new(kind, n.to_string()))
            }
            Kind::Community => {
                let (what, n) = r.split_once('.').ok_or(RefError::BadFlag)?;
                let n: u64 = n.parse().map_err(|_| RefError::BadFlag)?;
                if !matches!(what, "screen" | "take" | "verdict") {
                    return Err(RefError::BadFlag);
                }
                Ok(RecordRef::new(kind, format!("{what}.{n}")))
            }
        }
    }
}

impl fmt::Display for RecordRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.kind, self.reference)
    }
}

fn sha256(parts: &[&[u8]]) -> Hash {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

/// The leaf for one record.
pub fn leaf(kind: Kind, reference: &str, content: &[u8]) -> Hash {
    sha256(&[
        &[0x00],
        DOMAIN.as_bytes(),
        &[0x00],
        kind.as_str().as_bytes(),
        &[0x00],
        reference.as_bytes(),
        &[0x00],
        content,
    ])
}

/// An inner node.
pub fn node(left: &Hash, right: &Hash) -> Hash {
    sha256(&[&[0x01], left, right])
}

/// The root over `leaves` in order; `None` for no leaves.
pub fn root(leaves: &[Hash]) -> Option<Hash> {
    if leaves.is_empty() {
        return None;
    }
    let mut level = leaves.to_vec();
    while level.len() > 1 {
        level = up(&level);
    }
    Some(level[0])
}

fn up(level: &[Hash]) -> Vec<Hash> {
    level
        .chunks(2)
        .map(|c| {
            if c.len() == 2 {
                node(&c[0], &c[1])
            } else {
                c[0]
            }
        })
        .collect()
}

/// Which side of the path the sibling sits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    /// The sibling is on the left: `node(sibling, current)`.
    Left,
    /// The sibling is on the right: `node(current, sibling)`.
    Right,
}

/// One step of an inclusion proof.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub side: Side,
    /// The sibling's hash, 64 hex.
    pub hash: String,
}

/// The path from leaf `index` to the root. Panics if `index` is out of
/// range.
pub fn path(leaves: &[Hash], index: usize) -> Vec<Step> {
    assert!(index < leaves.len(), "leaf {index} of {}", leaves.len());
    let mut steps = vec![];
    let mut level = leaves.to_vec();
    let mut i = index;
    while level.len() > 1 {
        let sib = i ^ 1;
        if sib < level.len() {
            steps.push(Step {
                side: if sib < i { Side::Left } else { Side::Right },
                hash: hex(&level[sib]),
            });
        }
        level = up(&level);
        i /= 2;
    }
    steps
}

/// The root a path leads to from `leaf`; `None` if a step's hash isn't 64
/// hex.
pub fn fold(leaf: &Hash, path: &[Step]) -> Option<Hash> {
    let mut cur = *leaf;
    for s in path {
        let sib = unhex(&s.hash)?;
        cur = match s.side {
            Side::Left => node(&sib, &cur),
            Side::Right => node(&cur, &sib),
        };
    }
    Some(cur)
}

/// The anchor memo's text for a batch.
pub fn memo_text(root: &Hash, batch: i64, count: u64) -> String {
    format!("{DOMAIN} {} {batch} {count}", hex(root))
}

/// A memo parsed back: root, batch, count. `None` if it isn't an
/// `mb-anchor/1` memo.
pub fn parse_memo(s: &str) -> Option<(Hash, i64, u64)> {
    let mut it = s.trim().split(' ');
    if it.next()? != DOMAIN {
        return None;
    }
    let root = unhex(it.next()?)?;
    let batch = it.next()?.parse().ok()?;
    let count = it.next()?.parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some((root, batch, count))
}

/// Lowercase hex.
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// 64 hex → a hash (either case).
pub fn unhex(s: &str) -> Option<Hash> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

/// The bytes a database-held record is committed as: JSON with object keys
/// sorted, no whitespace, numbers as serde_json writes them. Computed once
/// when the batch is built and stored with the leaf, so a later change to
/// the row shows as a difference instead of changing the proof.
pub fn canonical_json(v: &serde_json::Value) -> Vec<u8> {
    fn sort(v: &serde_json::Value) -> serde_json::Value {
        use serde_json::Value;
        match v {
            Value::Object(m) => {
                let mut keys: Vec<&String> = m.keys().collect();
                keys.sort();
                let mut out = serde_json::Map::new();
                for k in keys {
                    out.insert(k.clone(), sort(&m[k]));
                }
                Value::Object(out)
            }
            Value::Array(a) => Value::Array(a.iter().map(sort).collect()),
            other => other.clone(),
        }
    }
    // serde_json's Map keeps insertion order only with `preserve_order`;
    // inserting in sorted order gives sorted output either way.
    serde_json::to_vec(&sort(v)).expect("a Value always serializes")
}

/// Where an anchored batch is on chain.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Landing {
    /// The Memo transaction's signature, base58.
    pub signature: String,
    pub slot: u64,
    /// Unix seconds, from the block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_time: Option<i64>,
}

/// An inclusion proof, `mb-proof/1`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proof {
    pub format: String,
    pub kind: Kind,
    #[serde(rename = "ref")]
    pub reference: String,
    /// The committed bytes, base64.
    pub content: String,
    /// 64 hex.
    pub leaf: String,
    pub index: u64,
    pub count: u64,
    pub path: Vec<Step>,
    /// 64 hex.
    pub root: String,
    pub batch: i64,
    /// The memo text the batch's transaction carries.
    pub memo: String,
    /// `mainnet`, `devnet` or `localnet`.
    pub network: String,
    /// The anchor key's public key (base58), the transaction's only signer.
    /// Required: a proof without it fails [`Proof::check`] (`format`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_key: Option<String>,
    /// Absent until the batch's transaction lands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landing: Option<Landing>,
}

/// Why a proof does not verify.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VerifyError {
    #[error("not an {PROOF_FORMAT} proof")]
    Format,
    #[error("the content is not valid base64")]
    Content,
    #[error("the content does not hash to the leaf (the record differs from what was committed)")]
    Leaf,
    #[error("the path does not lead from the leaf to the root")]
    Path,
    #[error("the memo does not name this root, batch and count")]
    Memo,
    #[error("the batch has not landed on Solana yet")]
    NotLanded,
    #[error("the transaction failed on chain")]
    TxFailed,
    #[error("the transaction is not signed by the anchor key")]
    Signer,
    #[error("the transaction carries no memo matching this proof")]
    ChainMemo,
    #[error("the proof's landing slot or time differs from the chain's")]
    Landing,
}

impl VerifyError {
    /// A stable code, the same in every verifier: `format`, `content`,
    /// `leaf`, `path`, `memo`, `not_landed`, `tx_failed`, `signer`,
    /// `chain_memo`, `landing`.
    pub fn code(&self) -> &'static str {
        match self {
            VerifyError::Format => "format",
            VerifyError::Content => "content",
            VerifyError::Leaf => "leaf",
            VerifyError::Path => "path",
            VerifyError::Memo => "memo",
            VerifyError::NotLanded => "not_landed",
            VerifyError::TxFailed => "tx_failed",
            VerifyError::Signer => "signer",
            VerifyError::ChainMemo => "chain_memo",
            VerifyError::Landing => "landing",
        }
    }
}

/// What a verifier read from the chain about the proof's transaction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChainTx {
    /// Every memo the transaction carries (its Memo instructions' data, as
    /// UTF-8).
    pub memos: Vec<String>,
    /// `meta.err` was null.
    pub succeeded: bool,
    /// The signer accounts, base58.
    pub signers: Vec<String>,
    /// The slot the transaction landed in, as the chain says.
    pub slot: Option<u64>,
    /// The block's time (Unix seconds), when the chain knows it.
    pub block_time: Option<i64>,
}

impl Proof {
    /// The committed bytes.
    pub fn content_bytes(&self) -> Result<Vec<u8>, VerifyError> {
        B64.decode(&self.content).map_err(|_| VerifyError::Content)
    }

    /// Everything that doesn't need the chain: the proof names its anchor
    /// key, the content hashes to the leaf, the path leads to the root, the
    /// memo names that root, batch and count.
    pub fn check(&self) -> Result<(), VerifyError> {
        if self.format != PROOF_FORMAT || self.anchor_key.is_none() {
            return Err(VerifyError::Format);
        }
        let content = self.content_bytes()?;
        let l = leaf(self.kind, &self.reference, &content);
        if unhex(&self.leaf) != Some(l) {
            return Err(VerifyError::Leaf);
        }
        let r = unhex(&self.root).ok_or(VerifyError::Path)?;
        if fold(&l, &self.path) != Some(r) {
            return Err(VerifyError::Path);
        }
        if parse_memo(&self.memo) != Some((r, self.batch, self.count)) {
            return Err(VerifyError::Memo);
        }
        Ok(())
    }

    /// [`Proof::check`], then the transaction as fetched from Solana: it
    /// succeeded, the anchor key signed it, it carries this proof's memo,
    /// and it landed where the proof says: the chain's slot is the proof's
    /// (a chain that doesn't say counts as different), and the block times
    /// agree when both are known.
    pub fn check_chain(&self, tx: &ChainTx) -> Result<(), VerifyError> {
        self.check()?;
        let Some(landing) = &self.landing else {
            return Err(VerifyError::NotLanded);
        };
        if !tx.succeeded {
            return Err(VerifyError::TxFailed);
        }
        if let Some(k) = &self.anchor_key
            && !tx.signers.iter().any(|s| s == k)
        {
            return Err(VerifyError::Signer);
        }
        if !tx.memos.iter().any(|m| m.trim() == self.memo.trim()) {
            return Err(VerifyError::ChainMemo);
        }
        if tx.slot != Some(landing.slot) {
            return Err(VerifyError::Landing);
        }
        if let (Some(a), Some(b)) = (landing.block_time, tx.block_time)
            && a != b
        {
            return Err(VerifyError::Landing);
        }
        Ok(())
    }

    /// The proof's anchor key is `pinned`, a key the verifier already trusts
    /// (else `signer`: the transaction can't be signed by the pinned key).
    pub fn check_key(&self, pinned: &str) -> Result<(), VerifyError> {
        if self.anchor_key.as_deref() == Some(pinned.trim()) {
            Ok(())
        } else {
            Err(VerifyError::Signer)
        }
    }
}

/// Builds the proof for leaf `index` of a batch, without its landing.
pub fn prove(
    leaves: &[Hash],
    index: usize,
    record: &RecordRef,
    content: &[u8],
    batch: i64,
    network: &str,
) -> Proof {
    let r = root(leaves).expect("a batch has leaves");
    Proof {
        format: PROOF_FORMAT.into(),
        kind: record.kind,
        reference: record.reference.clone(),
        content: B64.encode(content),
        leaf: hex(&leaves[index]),
        index: index as u64,
        count: leaves.len() as u64,
        path: path(leaves, index),
        root: hex(&r),
        batch,
        memo: memo_text(&r, batch, leaves.len() as u64),
        network: network.into(),
        anchor_key: None,
        landing: None,
    }
}

#[cfg(test)]
mod tests;
