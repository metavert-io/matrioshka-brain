//! The live adapter's chain side (Phase 6, 6.4).
//!
//! - [`build`]: an intent's whole route as one unsigned transaction:
//!   compute budget and priority price, the owner's token accounts (wrapped
//!   SOL in and out, the asset's account opened before a buy and closed
//!   after a full sell), PumpSwap legs from [`pumpswap::ix`] with `min_out`
//!   from the slippage limit, Jupiter hop legs from its swap-instructions
//!   API ([`jupiter`]), and an optional tip.
//! - [`Authority`]: who owns the tokens and who pays; it wraps the owner's
//!   instructions (a Swig authority wraps them in its sign instruction;
//!   [`Direct`] leaves them as they are).
//! - [`TxSigner`]: signs a built transaction ([`LocalKeypair`] for tests,
//!   [`SocketSigner`] for the `mb-signer` process).
//! - [`ChainRpc`]: blockhash, send (Helius's sender when configured),
//!   confirm, and [`ChainRpc::fill_from_chain`], which reads what the
//!   transaction actually did into a [`LiveFill`].
//! - [`anchor`]: the anchor Memo transaction ([`anchor_tx`], signed by
//!   `mb-signer`'s anchor key through [`SocketSigner::sign_anchor`]) and
//!   what a landed one carries ([`ChainRpc::transaction_memos`]).
//!
//! Nothing here runs on the engine's hot path: the engine hands intents to
//! a task that calls `build`, signs, sends and confirms. URLs (which can
//! carry API keys) are never logged or put in errors.

pub mod anchor;
pub mod authority;
pub mod build;
pub mod fill;
pub mod jupiter;
pub mod measure;
pub mod programs;
pub mod pumpswap;
pub mod rpc;
pub mod shadow;
pub mod signer;
pub mod simulate;

pub use anchor::{ANCHOR_CU_LIMIT, MEMO_PROGRAM_ID, TxMemos, anchor_tx};
pub use authority::{Authority, Direct};
pub use build::{BuildCtx, BuildError, Built, BuiltLeg, ComputeUnits, PumpPool, Tip, build};
pub use fill::{FillCtx, LiveFill, parse_fill};
pub use jupiter::{HopRequest, JupiterHttp, JupiterSwap, JupiterSwaps};
pub use rpc::{AccountInfo, Blockhash, ChainRpc, Confirmation, Meter, TokenHolding};
pub use shadow::{Outcome, PoolRef, Shadow, ShadowResult};
pub use signer::{AnchorInfo, LocalKeypair, SignError, SocketSigner, TxSigner};
pub use simulate::Simulation;

/// Removes anything that looks like a URL (which can carry an API key)
/// from a message.
pub fn strip_urls(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            if w.contains("://") || w.contains("api-key") {
                "<url>"
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub use solana_address::Address;
pub use solana_hash::Hash;
pub use solana_instruction::{AccountMeta, Instruction};
pub use solana_signature::Signature;
pub use solana_transaction::versioned::VersionedTransaction;

/// An `mb_types` address as the SDK's.
pub fn addr(p: &mb_types::Pubkey) -> Address {
    Address::new_from_array(p.0)
}

/// An SDK address as `mb_types`'.
pub fn pubkey(a: &Address) -> mb_types::Pubkey {
    mb_types::Pubkey(a.to_bytes())
}

/// A transaction's wire bytes (bincode-compatible).
pub fn encode_tx(tx: &VersionedTransaction) -> Vec<u8> {
    wincode::serialize(tx).expect("a transaction serializes")
}

pub fn decode_tx(b: &[u8]) -> anyhow::Result<VersionedTransaction> {
    wincode::deserialize(b).map_err(|e| anyhow::anyhow!("not a transaction: {e}"))
}

/// Base64 of the wire bytes, as `sendTransaction` and the signer take it.
pub fn tx_base64(tx: &VersionedTransaction) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(encode_tx(tx))
}

pub fn tx_from_base64(s: &str) -> anyhow::Result<VersionedTransaction> {
    use base64::Engine as _;
    decode_tx(&base64::engine::general_purpose::STANDARD.decode(s)?)
}
