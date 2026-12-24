//! The Founder Badge's world in LiteSVM, shared by `community_badge_svm`
//! and `community_badge`: the badge mint created as the example creates it,
//! a MATRIOSHKA stand-in (a plain Token-2022 mint with 6 decimals; the real
//! one carries only MetadataPointer and TokenMetadata, no transfer fee or
//! hook, checked 2026-12-16), holders, and claims as the brain builds them.
#![allow(dead_code)]

use litesvm::LiteSVM;
use mb_chain::programs::{TOKEN_2022_PROGRAM_ID, ata, create_ata_idempotent};
use mb_chain::{Address, Instruction, Signature, VersionedTransaction};
use mb_service::community::badge::{self, CREATE_CU_LIMIT, ClaimParts};
use solana_keypair::Keypair;
use solana_message::{VersionedMessage, v0};
use solana_signer::Signer;

pub const DECIMALS: u8 = 6;
pub const UNIT: u64 = 1_000_000;
pub const PRICE_RAW: u64 = 100_000 * UNIT;

/// The live site's badge, as its mint carries it.
pub fn badge_meta() -> badge::BadgeMeta {
    badge::BadgeMeta {
        name: "Matrioshka Founder Badge".into(),
        symbol: "FOUNDER".into(),
        uri: "https://pump-matrioshka.metavert.io/badges/founder.json".into(),
        image: "/badges/founder.png".into(),
    }
}

/// Compiles `ixs` as a v0 message paid by `payer` and signs it with every
/// signer it needs from `keys`.
pub fn tx(
    svm: &LiteSVM,
    payer: &Address,
    ixs: &[Instruction],
    keys: &[&Keypair],
) -> VersionedTransaction {
    let m = v0::Message::try_compile(payer, ixs, &[], svm.latest_blockhash()).unwrap();
    let n = m.header.num_required_signatures as usize;
    let message = VersionedMessage::V0(m);
    let bytes = message.serialize();
    let signatures = message.static_account_keys()[..n]
        .iter()
        .map(|k| {
            keys.iter()
                .find(|kp| kp.pubkey() == *k)
                .unwrap_or_else(|| panic!("no key for signer {k}"))
                .sign_message(&bytes)
        })
        .collect();
    VersionedTransaction {
        signatures,
        message,
    }
}

pub fn amount(svm: &LiteSVM, account: &Address) -> Option<u64> {
    svm.get_account(account)
        .map(|a| u64::from_le_bytes(a.data[64..72].try_into().unwrap()))
}

pub fn supply(svm: &LiteSVM, mint: &Address) -> u64 {
    u64::from_le_bytes(
        svm.get_account(mint).unwrap().data[36..44]
            .try_into()
            .unwrap(),
    )
}

/// A Token-2022 account's extension entries after the account-type byte:
/// (type, value).
pub fn extensions(data: &[u8]) -> Vec<(u16, Vec<u8>)> {
    let mut out = vec![];
    let mut i = 166;
    while i + 4 <= data.len() {
        let t = u16::from_le_bytes([data[i], data[i + 1]]);
        let len = u16::from_le_bytes([data[i + 2], data[i + 3]]) as usize;
        if t == 0 {
            break;
        }
        out.push((t, data[i + 4..i + 4 + len].to_vec()));
        i += 4 + len;
    }
    out
}

pub struct World {
    pub svm: LiteSVM,
    pub treasury: Keypair,
    pub badge_key: Keypair,
    pub badge_mint: Address,
    pub token_mint: Address,
    pub minter: Keypair,
    /// The badge mint's creation, as sent.
    pub created: VersionedTransaction,
}

impl World {
    /// The badge mint created the way `examples/create_badge_mint.rs` does,
    /// and a MATRIOSHKA stand-in with the treasury's token account.
    pub fn new() -> World {
        let mut svm = LiteSVM::new();
        let (treasury, badge_key, mint_kp, minter) = (
            Keypair::new(),
            Keypair::new(),
            Keypair::new(),
            Keypair::new(),
        );
        svm.airdrop(&treasury.pubkey(), 1_000_000_000).unwrap();
        svm.airdrop(&minter.pubkey(), 1_000_000_000).unwrap();
        let lamports =
            svm.minimum_balance_for_rent_exemption(badge::badge_mint_total_space(&badge_meta()));
        let mut ixs = vec![mb_chain::programs::set_compute_unit_limit(CREATE_CU_LIMIT)];
        ixs.extend(badge::create_mint_ixs(
            &treasury.pubkey(),
            &mint_kp.pubkey(),
            &badge_key.pubkey(),
            &treasury.pubkey(),
            lamports,
            &badge_meta(),
        ));
        let t = tx(
            &svm,
            &treasury.pubkey(),
            &ixs,
            &[&treasury, &mint_kp, &badge_key],
        );
        let created = t.clone();
        let r = svm
            .send_transaction(t)
            .unwrap_or_else(|e| panic!("{:?}\n{:#?}", e.err, e.meta.logs));
        assert!(
            r.compute_units_consumed < CREATE_CU_LIMIT as u64,
            "{}",
            r.compute_units_consumed
        );

        // The MATRIOSHKA stand-in: a Token-2022 mint with 6 decimals.
        let token = Keypair::new();
        let ixs = [
            badge::create_account(
                &minter.pubkey(),
                &token.pubkey(),
                svm.minimum_balance_for_rent_exemption(82),
                82,
                &TOKEN_2022_PROGRAM_ID,
            ),
            badge::initialize_mint2(&token.pubkey(), DECIMALS, &minter.pubkey(), None),
            create_ata_idempotent(
                &minter.pubkey(),
                &treasury.pubkey(),
                &token.pubkey(),
                &TOKEN_2022_PROGRAM_ID,
            ),
        ];
        let t = tx(&svm, &minter.pubkey(), &ixs, &[&minter, &token]);
        svm.send_transaction(t).unwrap();
        World {
            svm,
            treasury,
            badge_key,
            badge_mint: mint_kp.pubkey(),
            token_mint: token.pubkey(),
            minter,
            created,
        }
    }

    /// A holder with SOL for fees and `raw` MATRIOSHKA in its token account.
    pub fn holder(&mut self, raw: u64) -> Keypair {
        let h = Keypair::new();
        self.svm.airdrop(&h.pubkey(), 100_000_000).unwrap();
        let ixs = [
            create_ata_idempotent(
                &self.minter.pubkey(),
                &h.pubkey(),
                &self.token_mint,
                &TOKEN_2022_PROGRAM_ID,
            ),
            badge::mint_to_checked(
                &self.token_mint,
                &self.tokens_of(&h.pubkey()),
                &self.minter.pubkey(),
                raw,
                DECIMALS,
            ),
        ];
        let t = tx(&self.svm, &self.minter.pubkey(), &ixs, &[&self.minter]);
        self.svm.send_transaction(t).unwrap();
        h
    }

    pub fn tokens_of(&self, owner: &Address) -> Address {
        ata(owner, &TOKEN_2022_PROGRAM_ID, &self.token_mint)
    }

    pub fn badge_of(&self, owner: &Address) -> Address {
        ata(owner, &TOKEN_2022_PROGRAM_ID, &self.badge_mint)
    }

    pub fn parts(&self, holder: &Address) -> ClaimParts {
        ClaimParts {
            holder: *holder,
            treasury: self.treasury.pubkey(),
            token_mint: self.token_mint,
            token_decimals: DECIMALS,
            price_raw: PRICE_RAW,
            badge_mint: self.badge_mint,
            badge_authority: self.badge_key.pubkey(),
            badge_account_exists: self.svm.get_account(&self.badge_of(holder)).is_some(),
        }
    }

    /// The claim as the brain returns it (signed by the badge key), then
    /// signed by the holder's wallet.
    pub fn claim(&self, holder: &Keypair) -> VersionedTransaction {
        let mut t = badge::claim_tx(
            &self.parts(&holder.pubkey()),
            self.svm.latest_blockhash(),
            &self.badge_key,
        )
        .unwrap();
        assert_eq!(
            t.message.static_account_keys()[0],
            holder.pubkey(),
            "the holder pays"
        );
        assert_eq!(
            t.signatures[0],
            Signature::default(),
            "the holder's signature is left empty"
        );
        t.signatures[0] = holder.sign_message(&t.message.serialize());
        t
    }

    /// (holder's MATRIOSHKA, treasury's MATRIOSHKA, holder's badges, supply).
    pub fn balances(&self, holder: &Address) -> (u64, u64, Option<u64>, u64) {
        (
            amount(&self.svm, &self.tokens_of(holder)).unwrap(),
            amount(&self.svm, &self.tokens_of(&self.treasury.pubkey())).unwrap(),
            amount(&self.svm, &self.badge_of(holder)),
            supply(&self.svm, &self.badge_mint),
        )
    }
}
