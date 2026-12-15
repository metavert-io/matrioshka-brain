//! PumpSwap: account layouts and events (per the
//! program's public IDL, December 2026), and the instruction builders.

pub mod ix;

use solana_address::Address;

/// Anchor discriminator of the `Pool` account (the same constant as
/// `mb_perceive::solana::pumpswap::POOL_DISCRIMINATOR`; venue-check's tests
/// keep the two equal).
pub const POOL_DISCRIMINATOR: [u8; 8] = [0xf1, 0x9a, 0x6d, 0x04, 0x11, 0xb1, 0x6d, 0xbc];

fn addr(d: &[u8], o: usize) -> Option<Address> {
    Some(Address::new_from_array(d.get(o..o + 32)?.try_into().ok()?))
}

fn u64_at(d: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?))
}

/// Byte offsets in the `Pool` account.
pub mod pool_offsets {
    pub const CREATOR: usize = 11;
    pub const COIN_CREATOR: usize = 211;
    pub const VIRTUAL_QUOTE_RESERVES: usize = 245;
    pub const PROTOCOL_FEES: usize = 271;
    pub const CREATOR_FEES: usize = 279;
}

/// The `Pool` account. Fields appended after an account was written read
/// as zero, as the program reads them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolState {
    pub creator: Address,
    pub base_mint: Address,
    pub quote_mint: Address,
    pub pool_base_token_account: Address,
    pub pool_quote_token_account: Address,
    pub coin_creator: Address,
    pub is_mayhem_mode: bool,
    pub is_cashback_coin: bool,
    pub virtual_quote_reserves: i128,
    pub creator_fee_bps: u64,
    /// Fees v2 trades left in the quote vault, not yet swept.
    pub protocol_fees: u64,
    pub creator_fees: u64,
}

impl PoolState {
    pub fn decode(d: &[u8]) -> Option<Self> {
        if d.get(..8)? != POOL_DISCRIMINATOR {
            return None;
        }
        let b = |o: usize| d.get(o).is_some_and(|x| *x != 0);
        Some(Self {
            creator: addr(d, pool_offsets::CREATOR)?,
            base_mint: addr(d, 43)?,
            quote_mint: addr(d, 75)?,
            pool_base_token_account: addr(d, 139)?,
            pool_quote_token_account: addr(d, 171)?,
            coin_creator: addr(d, pool_offsets::COIN_CREATOR).unwrap_or_default(),
            is_mayhem_mode: b(243),
            is_cashback_coin: b(244),
            virtual_quote_reserves: d
                .get(245..261)
                .map_or(0, |x| i128::from_le_bytes(x.try_into().unwrap())),
            creator_fee_bps: u64_at(d, 261).unwrap_or(0),
            protocol_fees: u64_at(d, pool_offsets::PROTOCOL_FEES).unwrap_or(0),
            creator_fees: u64_at(d, pool_offsets::CREATOR_FEES).unwrap_or(0),
        })
    }

    /// Canonical (migrated) pools get the market-cap fee tiers; others the
    /// flat fees.
    pub fn is_canonical(&self) -> bool {
        ix::pump_pool_authority(&self.base_mint) == self.creator
    }
}

/// The parts of `GlobalConfig` a swap needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalConfig {
    pub lp_fee_bps: u64,
    pub protocol_fee_bps: u64,
    pub protocol_fee_recipients: [Address; 8],
    pub buyback_fee_recipients: [Address; 8],
    pub buyback_bps: u64,
    pub creator_fee_configurable: bool,
}

impl GlobalConfig {
    pub fn decode(d: &[u8]) -> Option<Self> {
        // disc(8) admin(32) lp(8) protocol(8) disable_flags(1)
        // protocol_fee_recipients(8×32) coin_creator_fee_bps(8)
        // admin_set_coin_creator_authority(32) whitelist_pda(32)
        // reserved_fee_recipient(32) mayhem_mode_enabled(1)
        // reserved_fee_recipients(7×32) is_cashback_enabled(1)
        // buyback_fee_recipients(8×32) buyback_basis_points(8)
        // boost_authority(32) boost_enabled(1) creator_fee_configurable(1)
        let list = |o: usize| -> Option<[Address; 8]> {
            let mut a = [Address::default(); 8];
            for (i, k) in a.iter_mut().enumerate() {
                *k = addr(d, o + 32 * i)?;
            }
            Some(a)
        };
        let buyback = 57 + 256 + 8 + 32 + 32 + 32 + 1 + 224 + 1;
        let buyback_bps = buyback + 256;
        Some(Self {
            lp_fee_bps: u64_at(d, 40)?,
            protocol_fee_bps: u64_at(d, 48)?,
            protocol_fee_recipients: list(57)?,
            buyback_fee_recipients: list(buyback)?,
            buyback_bps: u64_at(d, buyback_bps)?,
            creator_fee_configurable: d.get(buyback_bps + 8 + 32 + 1).is_some_and(|x| *x != 0),
        })
    }
}

/// What the program's `BuyEvent` or `SellEvent` reported (the amounts the
/// harness checks balances against).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwapEvent {
    pub buy: bool,
    pub base_amount: u64,
    /// Before fees: the quote that reached the curve (buy) or left it (sell).
    pub quote_amount: u64,
    /// `quote_amount_in_with_lp_fee` (buy) or `quote_amount_out_without_lp_fee` (sell).
    pub quote_with_lp: u64,
    pub pool_base_reserves: u64,
    pub pool_quote_reserves: u64,
    pub lp_fee_bps: u64,
    pub lp_fee: u64,
    pub protocol_fee_bps: u64,
    pub protocol_fee: u64,
    pub user_quote_amount: u64,
    /// The schedule's creator rate; charged only when `coin_creator` is set.
    pub coin_creator_fee_bps: u64,
    pub coin_creator: Address,
    pub coin_creator_fee: u64,
    pub buyback_fee: u64,
    pub virtual_quote_reserves: i128,
    /// The trader's token accounts the swap moved base and quote through.
    pub user_base_token_account: Address,
    pub user_quote_token_account: Address,
}

const EVENT_TAG: [u8; 8] = [0xe4, 0x45, 0xa5, 0x2e, 0x51, 0xcb, 0x9a, 0x1d];
const BUY_EVENT: [u8; 8] = [103, 244, 82, 31, 44, 245, 119, 119];
const SELL_EVENT: [u8; 8] = [62, 47, 55, 10, 165, 3, 220, 42];

impl SwapEvent {
    /// The quote the trader paid (buy, fees included) or received (sell,
    /// fees deducted): the curve amount with the LP fee, plus or minus the
    /// protocol and creator fees paid out.
    pub fn trader_quote(&self) -> u64 {
        let out = self.protocol_fee + self.coin_creator_fee;
        if self.buy {
            self.quote_with_lp + out
        } else {
            self.quote_with_lp.saturating_sub(out)
        }
    }

    /// Pool fees: LP, protocol and creator.
    pub fn fees(&self) -> u64 {
        self.lp_fee + self.protocol_fee + self.coin_creator_fee
    }

    /// Decodes an Anchor self-CPI event (an inner instruction's data).
    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.get(..8)? != EVENT_TAG {
            return None;
        }
        let buy = match data.get(8..16)? {
            x if x == BUY_EVENT => true,
            x if x == SELL_EVENT => false,
            _ => return None,
        };
        let d = &data[16..];
        let u = |i: usize| u64_at(d, i * 8);
        let after_keys = 14 * 8 + 7 * 32;
        let mut o = after_keys + 16;
        if buy {
            // track_volume, four volume fields, min_base_amount_out, ix_name
            o += 1 + 5 * 8;
            let n = u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize;
            o += 4 + n;
        }
        // cashback_bps, cashback, buyback_bps, buyback_fee, virtual reserves
        Some(Self {
            buy,
            base_amount: u(1)?,
            quote_amount: u(7)?,
            quote_with_lp: u(12)?,
            pool_base_reserves: u(5)?,
            pool_quote_reserves: u(6)?,
            lp_fee_bps: u(8)?,
            lp_fee: u(9)?,
            protocol_fee_bps: u(10)?,
            protocol_fee: u(11)?,
            user_quote_amount: u(13)?,
            coin_creator_fee_bps: u64_at(d, after_keys)?,
            coin_creator: addr(d, 14 * 8 + 6 * 32)?,
            coin_creator_fee: u64_at(d, after_keys + 8)?,
            buyback_fee: u64_at(d, o + 24)?,
            virtual_quote_reserves: i128::from_le_bytes(d.get(o + 32..o + 48)?.try_into().ok()?),
            // After the 14 numbers: pool, user, then the user's base and
            // quote token accounts.
            user_base_token_account: addr(d, 14 * 8 + 2 * 32)?,
            user_quote_token_account: addr(d, 14 * 8 + 3 * 32)?,
        })
    }
}

/// The SPL token account `amount` (the same offset in Token and
/// Token-2022 accounts).
pub fn token_amount(data: &[u8]) -> Option<u64> {
    u64_at(data, 64)
}

/// The mint's supply.
pub fn mint_supply(data: &[u8]) -> Option<u64> {
    u64_at(data, 36)
}
