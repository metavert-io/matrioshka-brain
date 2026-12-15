//! Perception: adapters that turn provider data into events with evidence.

pub mod batch;
pub mod coingecko;
pub mod governor;
pub mod jupiter;
pub mod solana;

pub use governor::{Governor, GovernorConfig, GovernorStats, Priority};
