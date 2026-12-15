//! An intent's whole route as one unsigned transaction.
//!
//! Layout, in order:
//! 1. `SetComputeUnitLimit` (the venues' compute units summed over the
//!    legs, plus the token-account work) and `SetComputeUnitPrice` (the
//!    priority bid), paid by the payer;
//! 2. the owner's instructions, passed through [`Authority::wrap`], leg by
//!    leg:
//!    - a PumpSwap buy wraps the SOL it spends into the owner's wrapped-SOL
//!      account (created if needed), opens the asset's token account
//!      (idempotent), swaps with `buy_exact_quote_in` at
//!      `min_out` = the least output within the slippage limit, and closes
//!      the wrapped-SOL account again;
//!    - a PumpSwap sell opens the wrapped-SOL account, sells with `min_out`
//!      from the exit floor (none if unset), closes the wrapped-SOL account
//!      (the proceeds arrive as SOL) and, on a full exit, closes the asset's
//!      token account (its rent comes back);
//!    - a Jupiter hop is Jupiter's setup, swap and cleanup instructions for
//!      the leg's amount, fetched now;
//! 3. the tip, if any: a transfer from the payer, last.
//!
//! A leg after the first spends at most what the leg before it is sure to
//! return (its `min_out`), so a worse-than-expected first leg can't make the
//! second one fail for want of funds; whatever is left over stays with the
//! owner as SOL.

use std::collections::HashMap;

use mb_contracts::exec::{FeeBps, Intent, Side, Venue};
use mb_types::InstrumentId;
use serde_json::Value;
use solana_address::Address;
use solana_instruction::Instruction;
use solana_message::{AddressLookupTableAccount, VersionedMessage, v0};
use solana_signature::Signature;
use solana_transaction::versioned::VersionedTransaction;

use crate::authority::Authority;
use crate::jupiter::{HopRequest, JupiterSwaps};
use crate::programs::{self, NATIVE_MINT};
use crate::pumpswap::ix::{self, SwapAccounts};
use crate::pumpswap::{GlobalConfig, PoolState};
use crate::rpc::Blockhash;
use crate::{addr, encode_tx};

/// The largest transaction the network accepts, bytes.
pub const MAX_TX_BYTES: usize = 1232;

/// Everything a PumpSwap swap instruction names in one pool, besides the
/// trader's own accounts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PumpPool {
    pub pool: Address,
    pub base_mint: Address,
    pub quote_mint: Address,
    pub base_vault: Address,
    pub quote_vault: Address,
    /// The mints' owners: Token or Token-2022.
    pub base_token_program: Address,
    pub quote_token_program: Address,
    /// `Pool.coin_creator`; the default address when there is none.
    pub coin_creator: Address,
    /// From `GlobalConfig`: one of `protocol_fee_recipients` and one of
    /// `buyback_fee_recipients`.
    pub protocol_fee_recipient: Address,
    pub buyback_fee_recipient: Address,
    /// The rates the brain calibrated (whether a creator fee is charged
    /// decides the swap's remaining accounts).
    pub fees: FeeBps,
}

impl PumpPool {
    /// From the pool and global config accounts as the program reads them.
    /// Mayhem-mode and cashback pools are refused (their remaining accounts
    /// differ).
    pub fn from_accounts(
        pool: Address,
        state: &PoolState,
        global: &GlobalConfig,
        base_token_program: Address,
        quote_token_program: Address,
        fees: FeeBps,
    ) -> Option<Self> {
        if state.is_mayhem_mode || state.is_cashback_coin {
            return None;
        }
        Some(Self {
            pool,
            base_mint: state.base_mint,
            quote_mint: state.quote_mint,
            base_vault: state.pool_base_token_account,
            quote_vault: state.pool_quote_token_account,
            base_token_program,
            quote_token_program,
            coin_creator: state.coin_creator,
            protocol_fee_recipient: global.protocol_fee_recipients[0],
            buyback_fee_recipient: global.buyback_fee_recipients[0],
            fees,
        })
    }

    pub fn swap_accounts(&self, user: Address) -> SwapAccounts {
        SwapAccounts {
            pool: self.pool,
            user,
            base_mint: self.base_mint,
            quote_mint: self.quote_mint,
            user_base_token_account: ix::ata(&user, &self.base_token_program, &self.base_mint),
            user_quote_token_account: ix::ata(&user, &self.quote_token_program, &self.quote_mint),
            pool_base_token_account: self.base_vault,
            pool_quote_token_account: self.quote_vault,
            base_token_program: self.base_token_program,
            quote_token_program: self.quote_token_program,
            protocol_fee_recipient: self.protocol_fee_recipient,
            buyback_fee_recipient: self.buyback_fee_recipient,
            coin_creator: self.coin_creator,
        }
    }

    /// Whether a trade on `quote` (the amount the fee is charged on)
    /// charges a creator fee.
    fn charges_creator_fee(&self, quote: u128) -> bool {
        self.fees.creator > 0 && self.coin_creator != Address::default() && quote > 0
    }
}

/// A tip: a transfer from the payer, the transaction's last instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tip {
    pub account: Address,
    pub lamports: u64,
}

/// Compute units the limit is summed from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComputeUnits {
    /// Per swap leg (the engine's `venue::compute_units`).
    pub pumpswap: u32,
    pub jupiter: u32,
    /// The token-account work around one PumpSwap leg (wrap, open, close).
    pub accounts: u32,
    /// The compute budget instructions and the tip.
    pub base: u32,
}

impl Default for ComputeUnits {
    /// The swap legs from the engine's `venue::compute_units`; the account
    /// work with room over LiteSVM's measure (a whole PumpSwap buy with a
    /// new asset account, the wrap and a first volume accumulator used
    /// 113–116k CU on the fixtures, a full sell 84–90k; venue-check's
    /// `live_adapter` tests require a built transaction to fit its limit).
    fn default() -> Self {
        Self {
            pumpswap: 120_000,
            jupiter: 400_000,
            accounts: 40_000,
            base: 1_000,
        }
    }
}

impl ComputeUnits {
    pub fn of(&self, v: Venue) -> u32 {
        match v {
            Venue::PumpSwap => self.pumpswap + self.accounts,
            Venue::Jupiter => self.jupiter,
        }
    }
}

pub struct BuildCtx<'a> {
    pub authority: &'a dyn Authority,
    pub blockhash: Blockhash,
    /// The priority bid, micro-lamports per compute unit.
    pub priority_micro_lamports: u64,
    pub tip: Option<Tip>,
    /// The pools the engine trades, by instrument.
    pub pools: &'a HashMap<InstrumentId, PumpPool>,
    /// Needed only for routes with a hop leg.
    pub jupiter: Option<&'a dyn JupiterSwaps>,
    /// A buy's slippage limit (the policy's `max_slippage_bps`): `min_out`
    /// is the least output whose price is within it.
    pub entry_slippage_bps: u32,
    /// The floor for exits, the same way; None: no floor (an exit must
    /// land). A hop after an exit's sell needs one: it spends the sell's
    /// `min_out`.
    pub exit_slippage_bps: Option<u32>,
    /// The sell closes the position: close the asset's token account after
    /// it (it must be left empty, or the transaction fails).
    pub close_after_sell: bool,
    pub compute: ComputeUnits,
}

/// One leg as built.
#[derive(Clone, Debug, PartialEq)]
pub struct BuiltLeg {
    pub venue: Venue,
    pub pool: Option<InstrumentId>,
    pub mint_in: Address,
    pub mint_out: Address,
    pub amount_in: u64,
    pub expected_out: u64,
    pub min_out: u64,
    /// Jupiter's quote for a hop (keep it as evidence).
    pub quote: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct Built {
    /// Unsigned: every signature is the default.
    pub tx: VersionedTransaction,
    pub compute_unit_limit: u32,
    pub compute_unit_price: u64,
    /// What the priority bid costs at the limit, lamports.
    pub priority_fee: u64,
    pub tip: u64,
    pub legs: Vec<BuiltLeg>,
    /// The last block height the transaction can land at.
    pub last_valid_block_height: u64,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum BuildError {
    #[error("the intent has no route")]
    NoRoute,
    #[error("no accounts for pool {0:?}")]
    UnknownPool(InstrumentId),
    #[error("a hop leg needs a Jupiter client")]
    NoJupiter,
    #[error("route: {0}")]
    Route(String),
    #[error("Jupiter: {0}")]
    Jupiter(String),
    #[error("transaction: {0}")]
    Transaction(String),
}

/// The least output whose price is within `limit_bps` of the expected one
/// (a price `limit_bps` worse is `expected / (1 + limit)`), rounded up.
pub fn min_out(expected: u64, limit_bps: u32) -> u64 {
    (expected as u128 * 10_000).div_ceil(10_000 + limit_bps as u128) as u64
}

fn scale(x: u64, num: u64, den: u64) -> u64 {
    if den == 0 {
        return 0;
    }
    (x as u128 * num as u128 / den as u128) as u64
}

/// Builds `intent`'s route as one transaction (see the module doc).
pub async fn build(intent: &Intent, ctx: &BuildCtx<'_>) -> Result<Built, BuildError> {
    let legs = &intent.route.legs;
    if legs.is_empty() {
        return Err(BuildError::NoRoute);
    }
    let owner = ctx.authority.owner();
    let payer = ctx.authority.payer();
    let slip = match intent.side {
        Side::Buy => Some(ctx.entry_slippage_bps),
        Side::Sell => ctx.exit_slippage_bps,
    };
    let mut owner_ixs: Vec<Instruction> = vec![];
    let mut alts: Vec<AddressLookupTableAccount> = vec![];
    let mut built: Vec<BuiltLeg> = vec![];
    let mut units = ctx.compute.base;
    let mut prev_min: Option<u64> = None;
    for leg in legs {
        let amount = match prev_min {
            None => leg.amount_in,
            Some(0) => {
                return Err(BuildError::Route(
                    "a leg follows one with no floor: set an exit floor".into(),
                ));
            }
            Some(m) => leg.amount_in.min(m),
        };
        let expected = scale(leg.expected_out, amount, leg.amount_in);
        let (mint_in, mint_out) = (addr(&leg.mint_in), addr(&leg.mint_out));
        units = units.saturating_add(ctx.compute.of(leg.venue));
        let b = match leg.venue {
            Venue::PumpSwap => {
                let id = leg
                    .pool
                    .ok_or_else(|| BuildError::Route("a PumpSwap leg without a pool".into()))?;
                let p = ctx.pools.get(&id).ok_or(BuildError::UnknownPool(id))?;
                let a = p.swap_accounts(owner);
                let native = p.quote_mint == NATIVE_MINT;
                let wsol = a.user_quote_token_account;
                let floor = slip.map_or(0, |s| min_out(expected, s));
                if mint_in == p.quote_mint && mint_out == p.base_mint {
                    if native {
                        owner_ixs.extend([
                            ix::create_ata_idempotent(
                                &owner,
                                &owner,
                                &NATIVE_MINT,
                                &p.quote_token_program,
                            ),
                            programs::transfer(&owner, &wsol, amount),
                            programs::sync_native(&p.quote_token_program, &wsol),
                        ]);
                    }
                    let net = amount as u128 * 10_000 / (10_000 + p.fees.total() as u128);
                    owner_ixs.extend([
                        ix::create_ata_idempotent(
                            &owner,
                            &owner,
                            &p.base_mint,
                            &p.base_token_program,
                        ),
                        ix::buy_exact_quote_in(
                            &a,
                            amount,
                            floor.max(1),
                            false,
                            p.charges_creator_fee(net),
                        ),
                    ]);
                    if native {
                        owner_ixs.push(programs::close_account(
                            &p.quote_token_program,
                            &wsol,
                            &owner,
                            &owner,
                        ));
                    }
                } else if mint_in == p.base_mint && mint_out == p.quote_mint {
                    if native {
                        owner_ixs.push(ix::create_ata_idempotent(
                            &owner,
                            &owner,
                            &NATIVE_MINT,
                            &p.quote_token_program,
                        ));
                    }
                    owner_ixs.push(ix::sell(
                        &a,
                        amount,
                        floor,
                        p.charges_creator_fee(amount.max(expected) as u128),
                    ));
                    if native {
                        owner_ixs.push(programs::close_account(
                            &p.quote_token_program,
                            &wsol,
                            &owner,
                            &owner,
                        ));
                    }
                    if ctx.close_after_sell && leg.mint_in == intent.asset {
                        owner_ixs.push(programs::close_account(
                            &p.base_token_program,
                            &a.user_base_token_account,
                            &owner,
                            &owner,
                        ));
                    }
                } else {
                    return Err(BuildError::Route(format!(
                        "leg {mint_in} → {mint_out} doesn't trade pool {}",
                        p.pool
                    )));
                }
                BuiltLeg {
                    venue: leg.venue,
                    pool: leg.pool,
                    mint_in,
                    mint_out,
                    amount_in: amount,
                    expected_out: expected,
                    min_out: floor,
                    quote: None,
                }
            }
            Venue::Jupiter => {
                let j = ctx.jupiter.ok_or(BuildError::NoJupiter)?;
                let s = j
                    .swap(HopRequest {
                        mint_in,
                        mint_out,
                        amount_in: amount,
                        slippage_bps: slip.unwrap_or(10_000).min(10_000) as u16,
                        user: owner,
                    })
                    .await
                    .map_err(|e| BuildError::Jupiter(e.to_string()))?;
                owner_ixs.extend(s.instructions());
                for t in &s.lookup_tables {
                    if !alts.iter().any(|x| x.key == t.key) {
                        alts.push(t.clone());
                    }
                }
                BuiltLeg {
                    venue: leg.venue,
                    pool: leg.pool,
                    mint_in,
                    mint_out,
                    amount_in: amount,
                    expected_out: s.out_amount,
                    min_out: s.min_out,
                    quote: Some(s.quote),
                }
            }
        };
        prev_min = Some(b.min_out);
        built.push(b);
    }
    let mut ixs = vec![
        programs::set_compute_unit_limit(units),
        programs::set_compute_unit_price(ctx.priority_micro_lamports),
    ];
    ixs.extend(ctx.authority.wrap(owner_ixs));
    if let Some(t) = ctx.tip {
        ixs.push(programs::transfer(&payer, &t.account, t.lamports));
    }
    let message = v0::Message::try_compile(&payer, &ixs, &alts, ctx.blockhash.hash)
        .map_err(|e| BuildError::Transaction(format!("{e:?}")))?;
    let n = message.header.num_required_signatures as usize;
    let tx = VersionedTransaction {
        signatures: vec![Signature::default(); n],
        message: VersionedMessage::V0(message),
    };
    let size = encode_tx(&tx).len();
    if size > MAX_TX_BYTES {
        return Err(BuildError::Transaction(format!(
            "{size} bytes, over the {MAX_TX_BYTES}-byte limit"
        )));
    }
    Ok(Built {
        tx,
        compute_unit_limit: units,
        compute_unit_price: ctx.priority_micro_lamports,
        priority_fee: programs::priority_fee(units, ctx.priority_micro_lamports),
        tip: ctx.tip.map_or(0, |t| t.lamports),
        legs: built,
        last_valid_block_height: ctx.blockhash.last_valid_block_height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_out_is_the_least_output_within_the_limit() {
        assert_eq!(min_out(10_000, 0), 10_000);
        // 300 bps worse: 10_000 / 1.03 = 9708.7…, up to 9709.
        assert_eq!(min_out(10_000, 300), 9_709);
        let m = min_out(1_000_000, 300);
        // The price at `m` is within the limit; one unit less is not.
        let slip = |out: u64| (1_000_000f64 / out as f64 - 1.0) * 1e4;
        assert!(slip(m) <= 300.0 && slip(m - 1) > 300.0);
    }
}
