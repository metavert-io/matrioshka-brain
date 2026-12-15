//! CoinGecko / GeckoTerminal adapters.

pub mod client;
pub mod parse;
pub mod probe;
pub mod ws;

pub use client::{CoinGecko, FetchError, Fetched};

/// GeckoTerminal network id for Solana.
pub const NETWORK: &str = "solana";
