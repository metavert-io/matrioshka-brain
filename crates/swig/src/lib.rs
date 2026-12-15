//! The brain's on-chain mandate, held by a [Swig](https://github.com/anagrambuild/swig-wallet)
//! smart wallet.
//!
//! The owner's wallet creates a Swig wallet and stays its root authority.
//! The brain's session key gets a role carrying the [`Mandate`]'s limits:
//! the programs it may call with the wallet as signer, how many lamports
//! may leave the wallet per window, and how much of each quote asset (wSOL,
//! USDC) may leave its token accounts per window. Every trade the brain
//! makes runs through [`ix::wrap`]: Swig's `SignV2` executes the inner
//! instructions with the wallet's address as signer, after checking the
//! role, and charges the limits from the balances it saw change.
//!
//! The instructions are built by hand from the program's public account
//! layouts (Swig 3.0.0, the source tagged `upgrade-11-c64127837995`, which
//! is what mainnet runs: see `fixtures/swig/README.md`), as `mb-venue-check`
//! does for PumpSwap. This crate does not link Swig's own crates.
//!
//! What Swig enforces and what only `mb-signer` does is listed in
//! [`mandate`]'s module doc.

pub mod ix;
pub mod mandate;
pub mod owner;
pub mod state;

pub use ix::{SignV2View, SwigWallet, wrap};
pub use mandate::{Mandate, MandateError, NamedProgram, QuoteAsset};

use solana_address::Address;

/// The Swig program, the same address on mainnet and devnet.
pub const PROGRAM_ID: Address =
    Address::from_str_const("swigypWHEksbC64pWKwah1WTeh9JXwx8H1rJHLdbQMB");

/// The programs the default mandate allows (C2), and the quote mints.
pub mod programs {
    use solana_address::Address;

    pub const PUMPSWAP: Address =
        Address::from_str_const("pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA");
    pub const JUPITER: Address =
        Address::from_str_const("JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4");
    pub const TOKEN: Address =
        Address::from_str_const("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
    pub const TOKEN_2022: Address =
        Address::from_str_const("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
    pub const ASSOCIATED_TOKEN: Address =
        Address::from_str_const("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");
    pub const COMPUTE_BUDGET: Address =
        Address::from_str_const("ComputeBudget111111111111111111111111111111");
    pub const SYSTEM: Address = Address::from_str_const("11111111111111111111111111111111");

    pub const WSOL_MINT: Address =
        Address::from_str_const("So11111111111111111111111111111111111111112");
    pub const USDC_MINT: Address =
        Address::from_str_const("EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v");

    /// The associated token account of `owner` for `mint`.
    pub fn ata(owner: &Address, token_program: &Address, mint: &Address) -> Address {
        Address::find_program_address(
            &[owner.as_ref(), token_program.as_ref(), mint.as_ref()],
            &ASSOCIATED_TOKEN,
        )
        .0
    }
}

/// Swig's own error codes the brain needs to recognise (`Custom(n)`).
pub mod errors {
    /// `SwigError::InvalidAuthorityNotFoundByRoleId`: the role is gone
    /// (revoked) or never existed.
    pub const ROLE_NOT_FOUND: u32 = 12;
    /// `SwigAuthenticateError::PermissionDenied`: the authority didn't sign.
    pub const PERMISSION_DENIED: u32 = 3005;
    /// `SwigAuthenticateError::PermissionDeniedMissingPermission`: a program
    /// outside the allowlist, or an asset the role has no limit for.
    pub const MISSING_PERMISSION: u32 = 3006;
}
