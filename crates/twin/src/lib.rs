//! Layer 2 of the Solana twin (`crates/venue-check` is layer 1): a local
//! chain with mainnet's PumpSwap state and real programs, and the things
//! that go wrong between us and a real one.
//!
//! - [`validator`]: Surfpool on localhost, preloaded from the venue-check
//!   fixtures (offline) or forking mainnet through an RPC URL.
//! - [`proxy`]: a fault-injecting RPC proxy (drops sends, delays
//!   confirmations, expires blockhashes, returns stale reads, cuts the
//!   stream), deterministic by seed.
//! - [`market`]: the recorded-market driver, which makes a pool follow a
//!   recorded reserves path.
//! - [`sandwich`]: a hostile actor that sandwiches our buys.
//! - [`trader`]: our side (PumpSwap swaps from `pumpswap::ix`) and the
//!   LiteSVM [`trader::Mirror`] its results are checked against.
//!
//! Test-only, and local only: everything listens on 127.0.0.1, and nothing
//! here sends to mainnet (a fork reads from it, never writes to it).

/// Swig (anagrambuild/swig-wallet), the on-chain mandate's program; the
/// same id on mainnet and devnet.
pub const SWIG_PROGRAM_ID: solana_address::Address =
    solana_address::Address::from_str_const("swigypWHEksbC64pWKwah1WTeh9JXwx8H1rJHLdbQMB");

pub mod market;
pub mod proxy;
pub mod rpc;
pub mod sandwich;
pub mod trader;
pub mod validator;
