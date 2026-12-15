//! Contracts shared by the brain, the engine and the event log.
//!
//! Every type here is part of a versioned wire format. Changing a type's
//! shape means bumping [`CONTRACT_VERSION`] and updating the golden tests.

pub mod event;
pub mod exec;
pub mod frame;
pub mod legacy;
pub mod log;
pub mod policy;

pub use event::*;
pub use frame::*;

/// Version of the event and frame contracts. Bump on any wire change.
/// 3: `PoolReserves::virtual_quote`; `Source::SolanaProcessed`.
/// 4: `Body::Regime` (appended, so contract-3 bytes decode unchanged).
/// 5: `Body::Quote` and `Source::Jupiter` (both appended, so contract-4
/// bytes decode unchanged).
pub const CONTRACT_VERSION: u16 = 5;
