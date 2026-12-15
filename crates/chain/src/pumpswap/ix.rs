//! PumpSwap (`pump_amm`) swap instructions, built by hand from the
//! program's public IDL (pump-fun/pump-public-docs `idl/pump_amm.json`,
//! December 2026): Anchor discriminators, the account order, and the
//! remaining accounts the program reads after them.
//!
//! These are the v1 trades (`buy`, `buy_exact_quote_in`, `sell`), which pay
//! the protocol and creator fees out on every trade: the behaviour the
//! engine's `amm` module models. Phase 6 builds real transactions from here.

use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};

pub const PROGRAM_ID: Address =
    Address::from_str_const("pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA");
pub const FEE_PROGRAM_ID: Address =
    Address::from_str_const("pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ");
/// The Pump bonding-curve program, whose `pool-authority` PDA creates the
/// canonical pool of each migrated coin.
pub const PUMP_PROGRAM_ID: Address =
    Address::from_str_const("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P");
pub const TOKEN_PROGRAM_ID: Address =
    Address::from_str_const("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
pub const TOKEN_2022_PROGRAM_ID: Address =
    Address::from_str_const("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
pub const ATA_PROGRAM_ID: Address =
    Address::from_str_const("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");
pub const SYSTEM_PROGRAM_ID: Address = Address::from_str_const("11111111111111111111111111111111");
pub const NATIVE_MINT: Address =
    Address::from_str_const("So11111111111111111111111111111111111111112");

pub const BUY_DISCRIMINATOR: [u8; 8] = [102, 6, 61, 18, 1, 218, 235, 234];
pub const BUY_EXACT_QUOTE_IN_DISCRIMINATOR: [u8; 8] = [198, 46, 21, 82, 180, 217, 232, 112];
pub const SELL_DISCRIMINATOR: [u8; 8] = [51, 230, 133, 164, 1, 127, 131, 173];

fn pda(seeds: &[&[u8]], program: &Address) -> Address {
    Address::find_program_address(seeds, program).0
}

pub fn global_config() -> Address {
    pda(&[b"global_config"], &PROGRAM_ID)
}

pub fn event_authority() -> Address {
    pda(&[b"__event_authority"], &PROGRAM_ID)
}

pub fn global_volume_accumulator() -> Address {
    pda(&[b"global_volume_accumulator"], &PROGRAM_ID)
}

pub fn user_volume_accumulator(user: &Address) -> Address {
    pda(&[b"user_volume_accumulator", user.as_ref()], &PROGRAM_ID)
}

pub fn coin_creator_vault_authority(coin_creator: &Address) -> Address {
    pda(&[b"creator_vault", coin_creator.as_ref()], &PROGRAM_ID)
}

pub fn pool_v2(base_mint: &Address) -> Address {
    pda(&[b"pool-v2", base_mint.as_ref()], &PROGRAM_ID)
}

/// The Pump Fees program's `FeeConfig` for PumpSwap.
pub fn fee_config() -> Address {
    pda(&[b"fee_config", PROGRAM_ID.as_ref()], &FEE_PROGRAM_ID)
}

/// The creator of every canonical (migrated) pool for `base_mint`.
pub fn pump_pool_authority(base_mint: &Address) -> Address {
    pda(&[b"pool-authority", base_mint.as_ref()], &PUMP_PROGRAM_ID)
}

/// The associated token account of `owner` for `mint`.
pub fn ata(owner: &Address, token_program: &Address, mint: &Address) -> Address {
    pda(
        &[owner.as_ref(), token_program.as_ref(), mint.as_ref()],
        &ATA_PROGRAM_ID,
    )
}

/// Everything a v1 swap needs to name, besides the amounts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwapAccounts {
    pub pool: Address,
    pub user: Address,
    pub base_mint: Address,
    pub quote_mint: Address,
    pub user_base_token_account: Address,
    pub user_quote_token_account: Address,
    pub pool_base_token_account: Address,
    pub pool_quote_token_account: Address,
    pub base_token_program: Address,
    pub quote_token_program: Address,
    /// One of `GlobalConfig.protocol_fee_recipients`.
    pub protocol_fee_recipient: Address,
    /// One of `GlobalConfig.buyback_fee_recipients` (a wallet; its quote
    /// token account is derived).
    pub buyback_fee_recipient: Address,
    /// `Pool.coin_creator`; the default address when the pool has none.
    pub coin_creator: Address,
}

impl SwapAccounts {
    /// The accounts for `user` trading in a pool, with the user's
    /// associated token accounts.
    #[allow(clippy::too_many_arguments)]
    pub fn for_pool(
        pool: Address,
        state: &super::PoolState,
        user: Address,
        base_token_program: Address,
        quote_token_program: Address,
        protocol_fee_recipient: Address,
        buyback_fee_recipient: Address,
    ) -> Self {
        Self {
            pool,
            user,
            base_mint: state.base_mint,
            quote_mint: state.quote_mint,
            user_base_token_account: ata(&user, &base_token_program, &state.base_mint),
            user_quote_token_account: ata(&user, &quote_token_program, &state.quote_mint),
            pool_base_token_account: state.pool_base_token_account,
            pool_quote_token_account: state.pool_quote_token_account,
            base_token_program,
            quote_token_program,
            protocol_fee_recipient,
            buyback_fee_recipient,
            coin_creator: state.coin_creator,
        }
    }

    pub fn coin_creator_vault_authority(&self) -> Address {
        coin_creator_vault_authority(&self.coin_creator)
    }

    pub fn coin_creator_vault_ata(&self) -> Address {
        ata(
            &self.coin_creator_vault_authority(),
            &self.quote_token_program,
            &self.quote_mint,
        )
    }

    pub fn protocol_fee_recipient_token_account(&self) -> Address {
        ata(
            &self.protocol_fee_recipient,
            &self.quote_token_program,
            &self.quote_mint,
        )
    }

    pub fn buyback_fee_recipient_token_account(&self) -> Address {
        ata(
            &self.buyback_fee_recipient,
            &self.quote_token_program,
            &self.quote_mint,
        )
    }

    /// The 17 accounts `buy`, `buy_exact_quote_in` and `sell` share, in IDL
    /// order.
    fn shared(&self) -> Vec<AccountMeta> {
        vec![
            AccountMeta::new(self.pool, false),
            AccountMeta::new(self.user, true),
            AccountMeta::new_readonly(global_config(), false),
            AccountMeta::new_readonly(self.base_mint, false),
            AccountMeta::new_readonly(self.quote_mint, false),
            AccountMeta::new(self.user_base_token_account, false),
            AccountMeta::new(self.user_quote_token_account, false),
            AccountMeta::new(self.pool_base_token_account, false),
            AccountMeta::new(self.pool_quote_token_account, false),
            AccountMeta::new_readonly(self.protocol_fee_recipient, false),
            AccountMeta::new(self.protocol_fee_recipient_token_account(), false),
            AccountMeta::new_readonly(self.base_token_program, false),
            AccountMeta::new_readonly(self.quote_token_program, false),
            AccountMeta::new_readonly(SYSTEM_PROGRAM_ID, false),
            AccountMeta::new_readonly(ATA_PROGRAM_ID, false),
            AccountMeta::new_readonly(event_authority(), false),
            AccountMeta::new_readonly(PROGRAM_ID, false),
            AccountMeta::new(self.coin_creator_vault_ata(), false),
            AccountMeta::new_readonly(self.coin_creator_vault_authority(), false),
        ]
    }

    /// Remaining accounts. The program reads `pool_v2` only while the
    /// trade charges a creator fee; otherwise it expects the buyback
    /// recipient first. `charges_creator_fee` is true when the pool has a
    /// coin creator, its creator rate is non-zero and the trade is large
    /// enough for the fee not to round to zero.
    fn remaining(&self, charges_creator_fee: bool, buyback_writable: bool) -> Vec<AccountMeta> {
        let mut v = Vec::new();
        if charges_creator_fee {
            v.push(AccountMeta::new_readonly(pool_v2(&self.base_mint), false));
        }
        v.push(if buyback_writable {
            AccountMeta::new(self.buyback_fee_recipient, false)
        } else {
            AccountMeta::new_readonly(self.buyback_fee_recipient, false)
        });
        v.push(AccountMeta::new(
            self.buyback_fee_recipient_token_account(),
            false,
        ));
        v
    }

    fn buy_accounts(&self, charges_creator_fee: bool) -> Vec<AccountMeta> {
        let mut a = self.shared();
        a.extend([
            AccountMeta::new_readonly(global_volume_accumulator(), false),
            AccountMeta::new(user_volume_accumulator(&self.user), false),
            AccountMeta::new_readonly(fee_config(), false),
            AccountMeta::new_readonly(FEE_PROGRAM_ID, false),
        ]);
        a.extend(self.remaining(charges_creator_fee, true));
        a
    }
}

fn data(disc: [u8; 8], a: u64, b: u64, track_volume: Option<bool>) -> Vec<u8> {
    let mut d = Vec::with_capacity(25);
    d.extend(disc);
    d.extend(a.to_le_bytes());
    d.extend(b.to_le_bytes());
    if let Some(t) = track_volume {
        d.push(t as u8); // OptionBool is a struct of one bool
    }
    d
}

/// `buy`: exactly `base_amount_out` for at most `max_quote_amount_in`
/// (fees included).
pub fn buy(
    a: &SwapAccounts,
    base_amount_out: u64,
    max_quote_amount_in: u64,
    track_volume: bool,
    charges_creator_fee: bool,
) -> Instruction {
    Instruction {
        program_id: PROGRAM_ID,
        accounts: a.buy_accounts(charges_creator_fee),
        data: data(
            BUY_DISCRIMINATOR,
            base_amount_out,
            max_quote_amount_in,
            Some(track_volume),
        ),
    }
}

/// `buy_exact_quote_in`: spend `spendable_quote_in` (fees included) for at
/// least `min_base_amount_out`.
pub fn buy_exact_quote_in(
    a: &SwapAccounts,
    spendable_quote_in: u64,
    min_base_amount_out: u64,
    track_volume: bool,
    charges_creator_fee: bool,
) -> Instruction {
    Instruction {
        program_id: PROGRAM_ID,
        accounts: a.buy_accounts(charges_creator_fee),
        data: data(
            BUY_EXACT_QUOTE_IN_DISCRIMINATOR,
            spendable_quote_in,
            min_base_amount_out,
            Some(track_volume),
        ),
    }
}

/// `sell`: exactly `base_amount_in` for at least `min_quote_amount_out`
/// (after fees).
pub fn sell(
    a: &SwapAccounts,
    base_amount_in: u64,
    min_quote_amount_out: u64,
    charges_creator_fee: bool,
) -> Instruction {
    let mut accounts = a.shared();
    accounts.extend([
        AccountMeta::new_readonly(fee_config(), false),
        AccountMeta::new_readonly(FEE_PROGRAM_ID, false),
    ]);
    accounts.extend(a.remaining(charges_creator_fee, false));
    Instruction {
        program_id: PROGRAM_ID,
        accounts,
        data: data(
            SELL_DISCRIMINATOR,
            base_amount_in,
            min_quote_amount_out,
            None,
        ),
    }
}

/// The associated token program's `CreateIdempotent`.
pub fn create_ata_idempotent(
    payer: &Address,
    owner: &Address,
    mint: &Address,
    token_program: &Address,
) -> Instruction {
    Instruction {
        program_id: ATA_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(*payer, true),
            AccountMeta::new(ata(owner, token_program, mint), false),
            AccountMeta::new_readonly(*owner, false),
            AccountMeta::new_readonly(*mint, false),
            AccountMeta::new_readonly(SYSTEM_PROGRAM_ID, false),
            AccountMeta::new_readonly(*token_program, false),
        ],
        data: vec![1],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The PDAs the docs list by address.
    #[test]
    fn known_addresses() {
        assert_eq!(
            global_config().to_string(),
            "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
        );
        assert_eq!(
            fee_config().to_string(),
            "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
        );
    }

    #[test]
    fn instruction_layouts() {
        let k = |i: u8| Address::new_from_array([i; 32]);
        let a = SwapAccounts {
            pool: k(1),
            user: k(2),
            base_mint: k(3),
            quote_mint: NATIVE_MINT,
            user_base_token_account: k(4),
            user_quote_token_account: k(5),
            pool_base_token_account: k(6),
            pool_quote_token_account: k(7),
            base_token_program: TOKEN_PROGRAM_ID,
            quote_token_program: TOKEN_PROGRAM_ID,
            protocol_fee_recipient: k(8),
            buyback_fee_recipient: k(9),
            coin_creator: k(10),
        };
        let b = buy_exact_quote_in(&a, 5, 7, true, true);
        assert_eq!(b.data.len(), 25);
        assert_eq!(&b.data[..8], &BUY_EXACT_QUOTE_IN_DISCRIMINATOR);
        assert_eq!(b.data[8..16], 5u64.to_le_bytes());
        assert_eq!(b.data[24], 1);
        // 23 named accounts, then pool_v2, buyback wallet, buyback ATA.
        assert_eq!(b.accounts.len(), 26);
        assert_eq!(b.accounts[1].pubkey, k(2));
        assert!(b.accounts[1].is_signer);
        assert_eq!(b.accounts[22].pubkey, FEE_PROGRAM_ID);
        assert_eq!(b.accounts[23].pubkey, pool_v2(&k(3)));
        assert_eq!(buy(&a, 1, 2, false, false).accounts.len(), 25);
        let s = sell(&a, 5, 7, true);
        assert_eq!(s.data.len(), 24);
        // 21 named accounts and the same three remaining ones.
        assert_eq!(s.accounts.len(), 24);
        assert_eq!(s.accounts[20].pubkey, FEE_PROGRAM_ID);
        assert!(!s.accounts[22].is_writable);
    }
}
