#![allow(dead_code)]

use base64::Engine as _;
use mb_swig::programs::{TOKEN, WSOL_MINT, ata};
use mb_venue_check::pumpswap::ix::{self as pix, SwapAccounts};
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use solana_message::{Message, VersionedMessage};
use solana_signature::Signature;
use solana_transaction::versioned::VersionedTransaction;

pub const SOL: u64 = 1_000_000_000;

/// An unsigned transaction paid by `payer`.
pub fn unsigned(ixs: &[Instruction], payer: &Address) -> VersionedTransaction {
    let m = Message::new(ixs, Some(payer));
    let n = m.header.num_required_signatures as usize;
    VersionedTransaction {
        signatures: vec![Signature::default(); n],
        message: VersionedMessage::Legacy(m),
    }
}

pub fn b64(tx: &VersionedTransaction) -> String {
    base64::engine::general_purpose::STANDARD.encode(bincode::serialize(tx).unwrap())
}

pub fn from_b64(s: &str) -> VersionedTransaction {
    bincode::deserialize(&base64::engine::general_purpose::STANDARD.decode(s).unwrap()).unwrap()
}

pub fn transfer(from: &Address, to: &Address, lamports: u64) -> Instruction {
    let mut data = 2u32.to_le_bytes().to_vec();
    data.extend(lamports.to_le_bytes());
    Instruction {
        program_id: mb_swig::programs::SYSTEM,
        accounts: vec![AccountMeta::new(*from, true), AccountMeta::new(*to, false)],
        data,
    }
}

/// PumpSwap accounts for `user` in a made-up wSOL pool.
pub fn swap_accounts(user: Address) -> SwapAccounts {
    let base_mint = Address::new_from_array([50; 32]);
    SwapAccounts {
        pool: Address::new_from_array([51; 32]),
        user,
        base_mint,
        quote_mint: WSOL_MINT,
        user_base_token_account: ata(&user, &TOKEN, &base_mint),
        user_quote_token_account: ata(&user, &TOKEN, &WSOL_MINT),
        pool_base_token_account: Address::new_from_array([52; 32]),
        pool_quote_token_account: Address::new_from_array([53; 32]),
        base_token_program: TOKEN,
        quote_token_program: TOKEN,
        protocol_fee_recipient: Address::new_from_array([54; 32]),
        buyback_fee_recipient: Address::new_from_array([55; 32]),
        coin_creator: Address::new_from_array([56; 32]),
    }
}

pub fn buy(a: &SwapAccounts, max_in: u64) -> Instruction {
    pix::buy(a, 1_000, max_in, false, true)
}

pub fn buy_exact(a: &SwapAccounts, spend: u64) -> Instruction {
    pix::buy_exact_quote_in(a, spend, 1, false, true)
}

pub fn sell(a: &SwapAccounts, base_in: u64) -> Instruction {
    pix::sell(a, base_in, 0, true)
}
