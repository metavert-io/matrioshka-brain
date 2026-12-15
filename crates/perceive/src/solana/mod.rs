//! Solana adapters: JSON-RPC, account subscriptions and on-chain decoders.

pub mod meter;
pub mod pumpswap;
pub mod rpc;
pub mod ws;

/// Reads a little-endian u64 at `offset`.
pub fn read_u64(data: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        data.get(offset..offset + 8)?.try_into().ok()?,
    ))
}

/// The `amount` field of an SPL Token / Token-2022 account (same offset in
/// both programs).
pub fn token_account_amount(data: &[u8]) -> Option<u64> {
    if data.len() < 165 {
        return None;
    }
    read_u64(data, 64)
}

/// The `decimals` field of an SPL Token / Token-2022 mint account.
pub fn mint_decimals(data: &[u8]) -> Option<u8> {
    if data.len() < 82 {
        return None;
    }
    data.get(44).copied()
}
