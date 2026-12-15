//! Layer 1 of the Solana twin: each venue's real on-chain program runs in
//! LiteSVM against accounts copied from mainnet, and the engine's swap math
//! must match what the program actually moved, to the raw unit.
//!
//! Test-only: nothing in the engine or the brain depends on this crate.
//! PumpSwap's account layouts and instruction builders live in `mb-chain`
//! (the live adapter builds real transactions from them) and are
//! re-exported here as `pumpswap`.

pub mod fixtures;
pub use mb_chain::pumpswap;

pub mod check;
pub mod harness;
