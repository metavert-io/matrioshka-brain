//! The few instructions of the system, compute-budget and token programs
//! the adapter needs, built by hand (their layouts are stable and tiny).

use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};

pub use crate::pumpswap::ix::{
    ATA_PROGRAM_ID, NATIVE_MINT, SYSTEM_PROGRAM_ID, TOKEN_2022_PROGRAM_ID, TOKEN_PROGRAM_ID, ata,
    create_ata_idempotent,
};

pub const COMPUTE_BUDGET_PROGRAM_ID: Address =
    Address::from_str_const("ComputeBudget111111111111111111111111111111");
pub const ADDRESS_LOOKUP_TABLE_PROGRAM_ID: Address =
    Address::from_str_const("AddressLookupTab1e1111111111111111111111111");

/// Helius's sender requires a tip to one of these (mainnet; from its docs,
/// December 2026) as well as a compute-unit price.
pub const HELIUS_SENDER_TIP_ACCOUNTS: [Address; 10] = [
    Address::from_str_const("4ACfpUFoaSD9bfPdeu6DBt89gB6ENTeHBXCAi87NhDEE"),
    Address::from_str_const("D2L6yPZ2FmmmTKPgzaMKdhu6EWZcTpLy1Vhx8uvZe7NZ"),
    Address::from_str_const("9bnz4RShgq1hAnLnZbP8kbgBg1kEmcJBYQq3gQbmnSta"),
    Address::from_str_const("5VY91ws6B2hMmBFRsXkoAAdsPHBJwRfBht4DXox3xkwn"),
    Address::from_str_const("2nyhqdwKcJZR2vcqCyrYsaPVdAnFoJjiksCXJ7hfEYgD"),
    Address::from_str_const("2q5pghRs6arqVjRvT5gfgWfWcHWmw1ZuCzphgd5KfWGJ"),
    Address::from_str_const("wyvPkWjVZz1M8fHQnMMCDTQDbkManefNNhweYk5WkcF"),
    Address::from_str_const("3KCKozbAaF75qEU33jtzozcJ29yJuaLJTy2jFdzUY8bT"),
    Address::from_str_const("4vieeGHPYPG2MmyPRcYjdiDmmhN3ww7hsFNap8pVN3Ey"),
    Address::from_str_const("4TQLFNWK8AovT1gFvda5jfw2oJeRMKEmw7aH6MGBJ3or"),
];

/// The lamports every signature pays.
pub const LAMPORTS_PER_SIGNATURE: u64 = 5_000;

/// `SetComputeUnitLimit`.
pub fn set_compute_unit_limit(units: u32) -> Instruction {
    let mut data = vec![2];
    data.extend(units.to_le_bytes());
    Instruction {
        program_id: COMPUTE_BUDGET_PROGRAM_ID,
        accounts: vec![],
        data,
    }
}

/// `SetComputeUnitPrice`, micro-lamports per compute unit.
pub fn set_compute_unit_price(micro_lamports: u64) -> Instruction {
    let mut data = vec![3];
    data.extend(micro_lamports.to_le_bytes());
    Instruction {
        program_id: COMPUTE_BUDGET_PROGRAM_ID,
        accounts: vec![],
        data,
    }
}

/// What a compute-unit price costs at a limit, lamports (rounded up, as
/// the runtime charges it).
pub fn priority_fee(limit: u32, micro_lamports: u64) -> u64 {
    (limit as u128 * micro_lamports as u128).div_ceil(1_000_000) as u64
}

/// The system program's `Transfer`.
pub fn transfer(from: &Address, to: &Address, lamports: u64) -> Instruction {
    let mut data = 2u32.to_le_bytes().to_vec();
    data.extend(lamports.to_le_bytes());
    Instruction {
        program_id: SYSTEM_PROGRAM_ID,
        accounts: vec![AccountMeta::new(*from, true), AccountMeta::new(*to, false)],
        data,
    }
}

/// The token program's `SyncNative`: a wrapped-SOL account's amount
/// catches up with its lamports.
pub fn sync_native(token_program: &Address, account: &Address) -> Instruction {
    Instruction {
        program_id: *token_program,
        accounts: vec![AccountMeta::new(*account, false)],
        data: vec![17],
    }
}

/// The token program's `CloseAccount`: the account's lamports (rent, and
/// for wrapped SOL its amount) go to `destination`. A non-native account
/// must be empty.
pub fn close_account(
    token_program: &Address,
    account: &Address,
    destination: &Address,
    owner: &Address,
) -> Instruction {
    Instruction {
        program_id: *token_program,
        accounts: vec![
            AccountMeta::new(*account, false),
            AccountMeta::new(*destination, false),
            AccountMeta::new_readonly(*owner, true),
        ],
        data: vec![9],
    }
}

/// Decodes a compute-budget instruction: `(limit, price)`, one of them.
pub fn decode_compute_budget(ix: &Instruction) -> Option<(Option<u32>, Option<u64>)> {
    if ix.program_id != COMPUTE_BUDGET_PROGRAM_ID {
        return None;
    }
    match ix.data.first()? {
        2 => Some((
            Some(u32::from_le_bytes(ix.data.get(1..5)?.try_into().ok()?)),
            None,
        )),
        3 => Some((
            None,
            Some(u64::from_le_bytes(ix.data.get(1..9)?.try_into().ok()?)),
        )),
        _ => None,
    }
}

/// The addresses an address lookup table holds (its account data: a
/// 56-byte header, then the addresses).
pub fn decode_lookup_table(data: &[u8]) -> Option<Vec<Address>> {
    const META: usize = 56;
    // `ProgramState::LookupTable` is variant 1.
    if data.len() < META
        || data[..4] != 1u32.to_le_bytes()
        || !(data.len() - META).is_multiple_of(32)
    {
        return None;
    }
    Some(
        data[META..]
            .as_chunks::<32>()
            .0
            .iter()
            .map(|c| Address::new_from_array(*c))
            .collect(),
    )
}

/// A lookup table's account data holding `addresses` (for tests and fakes).
pub fn encode_lookup_table(addresses: &[Address]) -> Vec<u8> {
    let mut d = vec![0u8; 56];
    d[..4].copy_from_slice(&1u32.to_le_bytes());
    // Not deactivated.
    d[4..12].copy_from_slice(&u64::MAX.to_le_bytes());
    for a in addresses {
        d.extend_from_slice(a.as_ref());
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_budget_layouts_round_trip() {
        let l = set_compute_unit_limit(270_000);
        assert_eq!(l.data, [2, 0xb0, 0x1e, 0x04, 0x00]);
        assert_eq!(decode_compute_budget(&l), Some((Some(270_000), None)));
        let p = set_compute_unit_price(123_456);
        assert_eq!(p.data.len(), 9);
        assert_eq!(decode_compute_budget(&p), Some((None, Some(123_456))));
        assert_eq!(priority_fee(200_000, 1_000_000), 200_000);
        assert_eq!(priority_fee(3, 1), 1, "rounded up");
    }

    #[test]
    fn lookup_tables_round_trip() {
        let a = [Address::new_from_array([1; 32]), NATIVE_MINT];
        let d = encode_lookup_table(&a);
        assert_eq!(decode_lookup_table(&d).unwrap(), a);
        assert!(decode_lookup_table(&d[..60]).is_none());
        let mut bad = d.clone();
        bad[0] = 0;
        assert!(decode_lookup_table(&bad).is_none(), "uninitialized");
    }
}
