//! Swig instructions: create a wallet with the owner as root, add, replace
//! and remove the brain's role, and wrap inner instructions in `SignV2` so
//! they run with the wallet's address as signer. [`decode_sign_v2`] reads a
//! `SignV2` back into its inner instructions, which is how `mb-signer`
//! checks what it is asked to sign.
//!
//! Wire formats (all little-endian, Swig 3.0.0):
//! - every instruction starts with its `u16` discriminator;
//! - `CreateV1` (0): `authority_type u16, authority_len u16, bump u8,
//!   wallet_bump u8, id [32]`, then the root authority, then its actions;
//! - `AddAuthorityV1` (1): `authority_len u16, actions_len u16,
//!   authority_type u16, num_actions u8, pad [3], acting_role u32`, then the
//!   new authority, its actions, and the acting authority's payload;
//! - `RemoveAuthorityV1` (2): `payload_len u16, pad [4], acting_role u32,
//!   role_to_remove u32`, then the acting authority's payload;
//! - `SignV2` (11): `payload_len u16, role_id u32`, then the compact inner
//!   instructions (`count u8`, each `program u8, n u8, accounts [n],
//!   data_len u16, data`, indexes into the instruction's own account list),
//!   then the authority payload.
//!
//! An Ed25519 authority's payload is one byte: the index of its signing
//! account in the instruction's account list.

use std::collections::HashMap;

use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};

use crate::PROGRAM_ID;
use crate::mandate::Mandate;
use crate::programs::SYSTEM;

pub const CREATE_V1: u16 = 0;
pub const ADD_AUTHORITY_V1: u16 = 1;
pub const REMOVE_AUTHORITY_V1: u16 = 2;
pub const SIGN_V2: u16 = 11;

/// `AuthorityType::Ed25519`.
pub const AUTHORITY_ED25519: u16 = 1;

/// Swig's limit on the accounts one `SignV2` may name.
pub const MAX_ACCOUNTS: usize = 254;

/// The root role's id: the authority that created the wallet.
pub const ROOT_ROLE: u32 = 0;

/// Action (permission) kinds, as Swig numbers them.
pub mod action {
    pub const SOL_RECURRING_LIMIT: u16 = 2;
    pub const PROGRAM: u16 = 3;
    pub const TOKEN_RECURRING_LIMIT: u16 = 6;
    pub const ALL: u16 = 7;
}

/// A Swig wallet's two addresses: the config account that holds the roles,
/// and the wallet address that holds the funds and signs inner instructions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwigWallet {
    pub id: [u8; 32],
    pub config: Address,
    pub config_bump: u8,
    pub wallet: Address,
    pub wallet_bump: u8,
}

impl SwigWallet {
    /// The addresses for the wallet created with `id` (any 32 bytes the
    /// creator picks; the web app uses random ones).
    pub fn new(id: [u8; 32]) -> Self {
        let (config, config_bump) = Address::find_program_address(&[b"swig", &id], &PROGRAM_ID);
        let (wallet, wallet_bump) = wallet_address(&config);
        Self {
            id,
            config,
            config_bump,
            wallet,
            wallet_bump,
        }
    }
}

/// The wallet address of a Swig config account.
pub fn wallet_address(config: &Address) -> (Address, u8) {
    Address::find_program_address(&[b"swig-wallet-address", config.as_ref()], &PROGRAM_ID)
}

/// Appends one action (`kind u16, len u16, boundary u32`, then its data) to
/// `out`; the boundary is the end of the action within the action list.
fn push_action(out: &mut Vec<u8>, kind: u16, data: &[u8]) {
    let boundary = (out.len() + 8 + data.len()) as u32;
    out.extend(kind.to_le_bytes());
    out.extend((data.len() as u16).to_le_bytes());
    out.extend(boundary.to_le_bytes());
    out.extend(data);
}

/// The action list for `mandate`'s role: one `Program` per allowed program,
/// a `SolRecurringLimit` for lamports leaving the wallet, and a
/// `TokenRecurringLimit` per quote asset. Returns the bytes and the count.
pub fn mandate_actions(mandate: &Mandate) -> (Vec<u8>, u8) {
    let mut out = Vec::new();
    let mut n = 0u8;
    for p in &mandate.programs {
        push_action(&mut out, action::PROGRAM, p.id.as_ref());
        n += 1;
    }
    // recurring_amount, window, last_reset (0), current (= amount)
    let mut sol = Vec::with_capacity(32);
    sol.extend(mandate.sol_out_per_window.to_le_bytes());
    sol.extend(mandate.window_slots.to_le_bytes());
    sol.extend(0u64.to_le_bytes());
    sol.extend(mandate.sol_out_per_window.to_le_bytes());
    push_action(&mut out, action::SOL_RECURRING_LIMIT, &sol);
    n += 1;
    for q in &mandate.quote_assets {
        // mint, window, limit, current (= limit), last_reset (0)
        let mut t = Vec::with_capacity(64);
        t.extend(q.mint.as_ref());
        t.extend(mandate.window_slots.to_le_bytes());
        t.extend(q.per_window.to_le_bytes());
        t.extend(q.per_window.to_le_bytes());
        t.extend(0u64.to_le_bytes());
        push_action(&mut out, action::TOKEN_RECURRING_LIMIT, &t);
        n += 1;
    }
    (out, n)
}

/// Creates a Swig wallet whose root authority is `owner` (Ed25519, every
/// permission). `payer` pays the rent; it may be the owner. Signed by
/// `payer` only: the owner's key is recorded, not checked, at creation.
pub fn create(swig: &SwigWallet, owner: &Address, payer: &Address) -> Instruction {
    let mut data = Vec::with_capacity(40 + 32 + 8);
    data.extend(CREATE_V1.to_le_bytes());
    data.extend(AUTHORITY_ED25519.to_le_bytes());
    data.extend(32u16.to_le_bytes());
    data.push(swig.config_bump);
    data.push(swig.wallet_bump);
    data.extend(swig.id);
    data.extend(owner.as_ref());
    let mut actions = Vec::new();
    push_action(&mut actions, action::ALL, &[]);
    data.extend(actions);
    Instruction {
        program_id: PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(swig.config, false),
            AccountMeta::new(*payer, true),
            AccountMeta::new(swig.wallet, false),
            AccountMeta::new_readonly(SYSTEM, false),
        ],
        data,
    }
}

/// Adds a role for `session_key` carrying `mandate`'s limits, signed by
/// the owner as `acting_role` (the root role, [`ROOT_ROLE`], for a wallet
/// created by [`create`]). The new role's id is the config's role counter
/// before the call (see [`crate::state::ConfigView::role_for`]).
pub fn add_role(
    swig: &SwigWallet,
    owner: &Address,
    payer: &Address,
    acting_role: u32,
    session_key: &Address,
    mandate: &Mandate,
) -> Instruction {
    let (actions, n) = mandate_actions(mandate);
    let mut data = Vec::with_capacity(16 + 32 + actions.len() + 1);
    data.extend(ADD_AUTHORITY_V1.to_le_bytes());
    data.extend(32u16.to_le_bytes());
    data.extend((actions.len() as u16).to_le_bytes());
    data.extend(AUTHORITY_ED25519.to_le_bytes());
    data.push(n);
    data.extend([0u8; 3]);
    data.extend(acting_role.to_le_bytes());
    data.extend(session_key.as_ref());
    data.extend(&actions);
    data.push(3); // the owner's account index below
    Instruction {
        program_id: PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(swig.config, false),
            AccountMeta::new(*payer, true),
            AccountMeta::new_readonly(SYSTEM, false),
            AccountMeta::new_readonly(*owner, true),
        ],
        data,
    }
}

/// Removes role `role_id` (revokes the brain's key), signed by the owner as
/// `acting_role`. The rent the role held goes back to `payer`.
pub fn remove_role(
    swig: &SwigWallet,
    owner: &Address,
    payer: &Address,
    acting_role: u32,
    role_id: u32,
) -> Instruction {
    let mut data = Vec::with_capacity(17);
    data.extend(REMOVE_AUTHORITY_V1.to_le_bytes());
    data.extend(1u16.to_le_bytes());
    data.extend([0u8; 4]);
    data.extend(acting_role.to_le_bytes());
    data.extend(role_id.to_le_bytes());
    data.push(3);
    Instruction {
        program_id: PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(swig.config, false),
            AccountMeta::new(*payer, true),
            AccountMeta::new_readonly(SYSTEM, false),
            AccountMeta::new_readonly(*owner, true),
        ],
        data,
    }
}

/// Replaces the brain's role: removes `old_role` and adds a new role for
/// `session_key` with `mandate`'s limits, in one transaction (a new key, or
/// new limits). The new role gets a new id; the old one stops at once.
pub fn replace_role(
    swig: &SwigWallet,
    owner: &Address,
    payer: &Address,
    acting_role: u32,
    old_role: u32,
    session_key: &Address,
    mandate: &Mandate,
) -> Vec<Instruction> {
    vec![
        remove_role(swig, owner, payer, acting_role, old_role),
        add_role(swig, owner, payer, acting_role, session_key, mandate),
    ]
}

/// Wraps `inner` in one `SignV2` so it runs through role `role_id`, with the
/// wallet's address as signer wherever an inner instruction names it as
/// one. `session_key` must sign the transaction (it is also its fee payer
/// in the brain's transactions). Inner instructions run in order; Swig
/// checks each one's program against the role's allowlist if it uses the
/// wallet as signer, and charges the role's limits by the balances that
/// fell. Compute-budget instructions belong outside, in the transaction.
///
/// # Panics
/// If the inner instructions name more than [`MAX_ACCOUNTS`] accounts in all,
/// more than 255 instructions, or one carries more than 64 KiB of data:
/// none of which fits in a transaction anyway.
pub fn wrap(
    swig: &SwigWallet,
    role_id: u32,
    session_key: &Address,
    inner: Vec<Instruction>,
) -> Vec<Instruction> {
    let mut accounts = vec![
        AccountMeta::new(swig.config, false),
        AccountMeta::new(swig.wallet, false),
        AccountMeta::new_readonly(*session_key, true),
    ];
    let mut index: HashMap<Address, u8> = accounts
        .iter()
        .enumerate()
        .map(|(i, a)| (a.pubkey, i as u8))
        .collect();
    let mut slot = |accounts: &mut Vec<AccountMeta>, meta: AccountMeta| -> u8 {
        if let Some(&i) = index.get(&meta.pubkey) {
            let a = &mut accounts[i as usize];
            a.is_signer |= meta.is_signer;
            a.is_writable |= meta.is_writable;
            i
        } else {
            let i = accounts.len();
            assert!(i < MAX_ACCOUNTS, "SignV2: too many accounts");
            index.insert(meta.pubkey, i as u8);
            accounts.push(meta);
            i as u8
        }
    };
    let count = u8::try_from(inner.len()).expect("SignV2: too many instructions");
    let mut payload = vec![count];
    for ix in inner {
        let p = slot(
            &mut accounts,
            AccountMeta::new_readonly(ix.program_id, false),
        );
        let mut idx = Vec::with_capacity(ix.accounts.len());
        for mut m in ix.accounts {
            // The wallet signs by seeds inside the program, not in the
            // transaction.
            if m.pubkey == swig.wallet {
                m.is_signer = false;
            }
            idx.push(slot(&mut accounts, m));
        }
        payload.push(p);
        payload.push(u8::try_from(idx.len()).expect("SignV2: too many accounts"));
        payload.extend(idx);
        payload.extend(
            u16::try_from(ix.data.len())
                .expect("SignV2: instruction data too long")
                .to_le_bytes(),
        );
        payload.extend(ix.data);
    }
    let mut data = Vec::with_capacity(8 + payload.len() + 1);
    data.extend(SIGN_V2.to_le_bytes());
    data.extend(
        u16::try_from(payload.len())
            .expect("SignV2: payload too long")
            .to_le_bytes(),
    );
    data.extend(role_id.to_le_bytes());
    data.extend(payload);
    data.push(2); // the session key's account index
    vec![Instruction {
        program_id: PROGRAM_ID,
        accounts,
        data,
    }]
}

/// A `SignV2` instruction read back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignV2View {
    pub config: Address,
    pub wallet: Address,
    pub role_id: u32,
    /// The account the Ed25519 authority payload points at: the key that
    /// must sign for the role.
    pub authority: Address,
    /// The inner instructions, with the wallet marked as signer wherever
    /// it is named.
    pub inner: Vec<Instruction>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DecodeError {
    #[error("not a Swig instruction")]
    NotSwig,
    #[error("not SignV2 (discriminator {0})")]
    NotSignV2(u16),
    #[error("SignV2 data malformed: {0}")]
    Malformed(&'static str),
}

/// Reads a `SignV2` instruction: its config, wallet, role, authority and
/// inner instructions. Anything that doesn't parse exactly is an error.
pub fn decode_sign_v2(ix: &Instruction) -> Result<SignV2View, DecodeError> {
    use DecodeError::Malformed as M;
    if ix.program_id != PROGRAM_ID {
        return Err(DecodeError::NotSwig);
    }
    let d = &ix.data;
    if d.len() < 8 {
        return Err(M("too short"));
    }
    let disc = u16::from_le_bytes([d[0], d[1]]);
    if disc != SIGN_V2 {
        return Err(DecodeError::NotSignV2(disc));
    }
    let len = u16::from_le_bytes([d[2], d[3]]) as usize;
    let role_id = u32::from_le_bytes(d[4..8].try_into().unwrap());
    let payload = d.get(8..8 + len).ok_or(M("payload past the end"))?;
    let auth = &d[8 + len..];
    if auth.len() != 1 {
        return Err(M("authority payload is not one Ed25519 index"));
    }
    let acc = |i: usize| ix.accounts.get(i).ok_or(M("account index out of range"));
    let config = acc(0)?.pubkey;
    let wallet = acc(1)?.pubkey;
    let authority = acc(auth[0] as usize)?.pubkey;
    let (&count, mut rest) = payload.split_first().ok_or(M("empty payload"))?;
    let mut inner = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let take = |rest: &mut &[u8], n: usize| -> Result<Vec<u8>, DecodeError> {
            if rest.len() < n {
                return Err(M("inner instruction past the end"));
            }
            let (a, b) = rest.split_at(n);
            *rest = b;
            Ok(a.to_vec())
        };
        let head = take(&mut rest, 2)?;
        let program_id = acc(head[0] as usize)?.pubkey;
        let idx = take(&mut rest, head[1] as usize)?;
        let dl = take(&mut rest, 2)?;
        let data = take(&mut rest, u16::from_le_bytes([dl[0], dl[1]]) as usize)?;
        let accounts = idx
            .iter()
            .map(|&i| {
                let m = acc(i as usize)?;
                Ok(AccountMeta {
                    pubkey: m.pubkey,
                    is_signer: m.is_signer || m.pubkey == wallet,
                    is_writable: m.is_writable,
                })
            })
            .collect::<Result<Vec<_>, DecodeError>>()?;
        inner.push(Instruction {
            program_id,
            accounts,
            data,
        });
    }
    if !rest.is_empty() {
        return Err(M("bytes after the last inner instruction"));
    }
    Ok(SignV2View {
        config,
        wallet,
        role_id,
        authority,
        inner,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programs::{self, TOKEN, WSOL_MINT};

    fn wallet() -> SwigWallet {
        SwigWallet::new([9; 32])
    }

    #[test]
    fn create_layout() {
        let s = wallet();
        let owner = Address::new_from_array([1; 32]);
        let ix = create(&s, &owner, &owner);
        assert_eq!(&ix.data[..2], &[0, 0]);
        assert_eq!(u16::from_le_bytes([ix.data[2], ix.data[3]]), 1);
        assert_eq!(u16::from_le_bytes([ix.data[4], ix.data[5]]), 32);
        assert_eq!(ix.data[6], s.config_bump);
        assert_eq!(ix.data[7], s.wallet_bump);
        assert_eq!(&ix.data[8..40], &[9; 32]);
        assert_eq!(&ix.data[40..72], owner.as_ref());
        // One `All` action: kind 7, length 0, boundary 8.
        assert_eq!(&ix.data[72..], &[7, 0, 0, 0, 8, 0, 0, 0]);
        assert!(ix.accounts[1].is_signer);
    }

    #[test]
    fn mandate_actions_layout() {
        let m = Mandate::c2_default();
        let (bytes, n) = mandate_actions(&m);
        assert_eq!(n as usize, m.programs.len() + 1 + m.quote_assets.len());
        // Walk the list by boundaries.
        let mut at = 0usize;
        let mut kinds = Vec::new();
        while at < bytes.len() {
            let kind = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
            let len = u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]) as usize;
            let boundary = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
            assert_eq!(boundary, at + 8 + len);
            kinds.push((kind, len));
            at = boundary;
        }
        assert_eq!(at, bytes.len());
        assert!(kinds.contains(&(action::SOL_RECURRING_LIMIT, 32)));
        assert_eq!(
            kinds
                .iter()
                .filter(|k| **k == (action::TOKEN_RECURRING_LIMIT, 64))
                .count(),
            2
        );
        assert_eq!(
            kinds
                .iter()
                .filter(|k| **k == (action::PROGRAM, 32))
                .count(),
            7
        );
    }

    #[test]
    fn wrap_round_trips() {
        let s = wallet();
        let session = Address::new_from_array([5; 32]);
        let other = Address::new_from_array([6; 32]);
        let ata = programs::ata(&s.wallet, &TOKEN, &WSOL_MINT);
        let inner = vec![
            Instruction {
                program_id: SYSTEM,
                accounts: vec![
                    AccountMeta::new(s.wallet, true),
                    AccountMeta::new(ata, false),
                ],
                data: vec![2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0],
            },
            Instruction {
                program_id: TOKEN,
                accounts: vec![AccountMeta::new(ata, false)],
                data: vec![17],
            },
            Instruction {
                program_id: other,
                accounts: vec![
                    AccountMeta::new_readonly(s.wallet, true),
                    AccountMeta::new_readonly(SYSTEM, false),
                ],
                data: vec![],
            },
        ];
        let out = wrap(&s, 4, &session, inner.clone());
        assert_eq!(out.len(), 1);
        let w = &out[0];
        // The wallet is never a transaction signer.
        assert!(
            w.accounts
                .iter()
                .all(|a| a.pubkey != s.wallet || !a.is_signer)
        );
        assert!(
            w.accounts
                .iter()
                .any(|a| a.pubkey == session && a.is_signer)
        );
        let v = decode_sign_v2(w).unwrap();
        assert_eq!(v.config, s.config);
        assert_eq!(v.wallet, s.wallet);
        assert_eq!(v.role_id, 4);
        assert_eq!(v.authority, session);
        assert_eq!(v.inner.len(), 3);
        for (a, b) in v.inner.iter().zip(&inner) {
            assert_eq!(a.program_id, b.program_id);
            assert_eq!(a.data, b.data);
            let keys: Vec<_> = a.accounts.iter().map(|m| m.pubkey).collect();
            let want: Vec<_> = b.accounts.iter().map(|m| m.pubkey).collect();
            assert_eq!(keys, want);
            for m in &a.accounts {
                if m.pubkey == s.wallet {
                    assert!(m.is_signer);
                }
            }
        }
    }

    #[test]
    fn decode_refuses_garbage() {
        let s = wallet();
        let session = Address::new_from_array([5; 32]);
        let mut w = wrap(&s, 1, &session, vec![]).remove(0);
        assert!(decode_sign_v2(&w).unwrap().inner.is_empty());
        w.data.push(0);
        assert!(decode_sign_v2(&w).is_err());
        let mut c = create(&s, &session, &session);
        assert_eq!(decode_sign_v2(&c), Err(DecodeError::NotSignV2(0)));
        c.program_id = SYSTEM;
        assert_eq!(decode_sign_v2(&c), Err(DecodeError::NotSwig));
        // A payload that claims more inner instructions than it holds.
        let mut w = wrap(&s, 1, &session, vec![]).remove(0);
        w.data[8] = 2;
        assert!(decode_sign_v2(&w).is_err());
    }

    #[test]
    fn remove_layout() {
        let s = wallet();
        let owner = Address::new_from_array([1; 32]);
        let ix = remove_role(&s, &owner, &owner, 0, 3);
        assert_eq!(
            ix.data,
            vec![2, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 3]
        );
    }
}
