//! The owner's transactions: what the owner's own wallet signs (in the
//! browser, through the wallet adapter) to set up and steer the mandate.
//! The brain builds them unsigned with the owner as fee payer and never
//! sees the owner's key.
//!
//! Each returns the instructions after a compute-unit limit; every one is
//! signed by the owner alone:
//! - [`create`]: a new Swig wallet with the owner as root and, in the same
//!   transaction, the brain's role with the mandate's limits;
//! - [`set_limits`]: new limits for the brain's key (the role is replaced,
//!   which gives it a new id; or added again after a revoke);
//! - [`revoke`]: removes the brain's role, so its key can do nothing;
//! - [`fund`]: a plain SOL transfer from the owner to the Swig wallet;
//! - [`withdraw`]: SOL back from the Swig wallet to the owner, run through
//!   the root role (the owner's).
//!
//! `tests/owner.rs` runs each against the real Swig program in LiteSVM.

use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};

use crate::ix::{self, ROOT_ROLE, SwigWallet};
use crate::mandate::Mandate;
use crate::programs::{COMPUTE_BUDGET, SYSTEM};

/// The compute-unit limit the owner's transactions ask for (each uses well
/// under it in LiteSVM: `tests/owner.rs`).
pub const COMPUTE_UNITS: u32 = 100_000;

/// Token limits (wSOL and USDC included) that fit in one transaction with
/// C2's seven programs: for [`create`], and for [`set_limits`] replacing a
/// role (`tests/owner.rs` measures both against Solana's 1232 bytes).
pub const MAX_TOKEN_LIMITS_CREATE: usize = 6;
pub const MAX_TOKEN_LIMITS_CHANGE: usize = 7;

/// What a Swig wallet address keeps after a withdrawal: the rent-exempt
/// minimum for an account without data, so the address stays open.
pub const WALLET_RESERVE: u64 = 890_880;

/// `ComputeBudget::SetComputeUnitLimit`.
pub fn compute_limit(units: u32) -> Instruction {
    let mut data = vec![2];
    data.extend(units.to_le_bytes());
    Instruction {
        program_id: COMPUTE_BUDGET,
        accounts: vec![],
        data,
    }
}

/// `System::Transfer`.
pub fn transfer(from: &Address, to: &Address, lamports: u64) -> Instruction {
    let mut data = 2u32.to_le_bytes().to_vec();
    data.extend(lamports.to_le_bytes());
    Instruction {
        program_id: SYSTEM,
        accounts: vec![AccountMeta::new(*from, true), AccountMeta::new(*to, false)],
        data,
    }
}

fn with_limit(mut ixs: Vec<Instruction>) -> Vec<Instruction> {
    ixs.insert(0, compute_limit(COMPUTE_UNITS));
    ixs
}

/// Creates `swig` with `owner` as root and grants `session_key` a role with
/// `mandate`'s limits. The new role's id is 1 (the root's is 0).
pub fn create(
    swig: &SwigWallet,
    owner: &Address,
    session_key: &Address,
    mandate: &Mandate,
) -> Vec<Instruction> {
    with_limit(vec![
        ix::create(swig, owner, owner),
        ix::add_role(swig, owner, owner, ROOT_ROLE, session_key, mandate),
    ])
}

/// Gives `session_key` `mandate`'s limits: replaces `current_role` (the
/// role it holds now) or, after a revoke, adds a role again.
pub fn set_limits(
    swig: &SwigWallet,
    owner: &Address,
    current_role: Option<u32>,
    session_key: &Address,
    mandate: &Mandate,
) -> Vec<Instruction> {
    with_limit(match current_role {
        Some(old) => ix::replace_role(swig, owner, owner, ROOT_ROLE, old, session_key, mandate),
        None => vec![ix::add_role(
            swig,
            owner,
            owner,
            ROOT_ROLE,
            session_key,
            mandate,
        )],
    })
}

/// Removes `role` (the brain's).
pub fn revoke(swig: &SwigWallet, owner: &Address, role: u32) -> Vec<Instruction> {
    with_limit(vec![ix::remove_role(swig, owner, owner, ROOT_ROLE, role)])
}

/// Sends `lamports` from the owner to the Swig wallet.
pub fn fund(swig: &SwigWallet, owner: &Address, lamports: u64) -> Vec<Instruction> {
    with_limit(vec![transfer(owner, &swig.wallet, lamports)])
}

/// Sends `lamports` from the Swig wallet back to the owner, through the
/// root role.
pub fn withdraw(swig: &SwigWallet, owner: &Address, lamports: u64) -> Vec<Instruction> {
    with_limit(ix::wrap(
        swig,
        ROOT_ROLE,
        owner,
        vec![transfer(&swig.wallet, owner, lamports)],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_owner_transaction_is_signed_by_the_owner_alone() {
        let s = SwigWallet::new([4; 32]);
        let owner = Address::new_from_array([1; 32]);
        let session = Address::new_from_array([2; 32]);
        let m = Mandate::c2_default();
        for ixs in [
            create(&s, &owner, &session, &m),
            set_limits(&s, &owner, Some(1), &session, &m),
            set_limits(&s, &owner, None, &session, &m),
            revoke(&s, &owner, 1),
            fund(&s, &owner, 5),
            withdraw(&s, &owner, 5),
        ] {
            assert_eq!(ixs[0], compute_limit(COMPUTE_UNITS));
            let signers: Vec<Address> = ixs
                .iter()
                .flat_map(|i| i.accounts.iter())
                .filter(|a| a.is_signer)
                .map(|a| a.pubkey)
                .collect();
            assert!(!signers.is_empty());
            assert!(signers.iter().all(|k| *k == owner), "{signers:?}");
        }
        assert_eq!(set_limits(&s, &owner, Some(1), &session, &m).len(), 3);
        assert_eq!(set_limits(&s, &owner, None, &session, &m).len(), 2);
    }
}
