//! PumpSwap AMM (program pAMMBay6…): constant-product pools. Most of the
//! long-tail Solana volume the brain tracks trades here.

use mb_types::Pubkey;

/// Anchor discriminator of the `Pool` account.
pub const POOL_DISCRIMINATOR: [u8; 8] = [0xf1, 0x9a, 0x6d, 0x04, 0x11, 0xb1, 0x6d, 0xbc];

#[derive(Debug, Clone, PartialEq)]
pub struct PumpPool {
    pub creator: Pubkey,
    pub base_mint: Pubkey,
    pub quote_mint: Pubkey,
    pub lp_mint: Pubkey,
    pub base_vault: Pubkey,
    pub quote_vault: Pubkey,
    pub lp_supply: u64,
    /// The coin creator who earns creator fees; `None` when unset (zeros).
    pub coin_creator: Option<Pubkey>,
    /// Quote reserves the program prices with beyond the quote vault, raw
    /// units (signed). Non-zero on "boost" pools; 0 on older, shorter
    /// accounts.
    pub virtual_quote: i128,
}

/// Decodes a pool account. `None` if the data is not a PumpSwap pool.
pub fn decode_pool(data: &[u8]) -> Option<PumpPool> {
    if data.len() < 211 || data[0..8] != POOL_DISCRIMINATOR {
        return None;
    }
    // Layout: disc(8) bump(1) index(2) creator base_mint quote_mint lp_mint
    // pool_base_token_account pool_quote_token_account lp_supply(u64)
    // coin_creator(32) is_mayhem_mode(1) is_cashback_coin(1)
    // virtual_quote_reserves(i128) creator_fee_bps(u64) ...
    let coin_creator = Pubkey::read(data, 211).filter(|k| k.0 != [0; 32]);
    let virtual_quote = data
        .get(245..261)
        .map_or(0, |b| i128::from_le_bytes(b.try_into().unwrap()));
    Some(PumpPool {
        creator: Pubkey::read(data, 11)?,
        base_mint: Pubkey::read(data, 43)?,
        quote_mint: Pubkey::read(data, 75)?,
        lp_mint: Pubkey::read(data, 107)?,
        base_vault: Pubkey::read(data, 139)?,
        quote_vault: Pubkey::read(data, 171)?,
        lp_supply: super::read_u64(data, 203)?,
        coin_creator,
        virtual_quote,
    })
}

/// Base price in quote units from raw reserves and decimals. Constant
/// product: the marginal price is (quote vault + virtual quote) / base.
/// Checked against mainnet swaps (Dec 2026): every sell's `quote_amount_out`
/// equals `floor((Q + V)·b / (B + b))` with Q the quote vault before the
/// swap and V the pool's virtual quote reserves.
pub fn spot_price(
    base_raw: u64,
    quote_raw: u64,
    virtual_quote: i64,
    base_decimals: u8,
    quote_decimals: u8,
) -> Option<f64> {
    let q_eff = quote_raw as i128 + virtual_quote as i128;
    if base_raw == 0 || q_eff <= 0 {
        return None;
    }
    let b = base_raw as f64 / 10f64.powi(base_decimals as i32);
    let q = q_eff as f64 / 10f64.powi(quote_decimals as i32);
    Some(q / b)
}

/// Fee rates a pool charges, in basis points of the quote amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Fees {
    pub lp_bps: u64,
    pub protocol_bps: u64,
    pub creator_bps: u64,
}

impl Fees {
    pub fn total_bps(&self) -> u64 {
        self.lp_bps + self.protocol_bps + self.creator_bps
    }
}

/// What one swap reported about itself (the program's `BuyEvent` or
/// `SellEvent`): the fee rates it was actually charged, and the reserves it
/// was priced against.
#[derive(Debug, Clone, PartialEq)]
pub struct SwapEvent {
    pub buy: bool,
    pub pool: Pubkey,
    /// Base amount bought or sold, raw units.
    pub base_amount: u64,
    /// Quote paid in (buy, before fees) or out (sell, before fees).
    pub quote_amount: u64,
    pub base_reserves: u64,
    pub quote_reserves: u64,
    pub fees: Fees,
    pub virtual_quote: Option<i128>,
}

/// Anchor's self-CPI event tag, then the event's discriminator.
const EVENT_TAG: [u8; 8] = [0xe4, 0x45, 0xa5, 0x2e, 0x51, 0xcb, 0x9a, 0x1d];
const BUY_EVENT: [u8; 8] = [103, 244, 82, 31, 44, 245, 119, 119];
const SELL_EVENT: [u8; 8] = [62, 47, 55, 10, 165, 3, 220, 42];

/// Decodes an inner-instruction's data as a PumpSwap swap event. Field
/// layout per the program's IDL (Dec 2026).
pub fn decode_swap_event(data: &[u8]) -> Option<SwapEvent> {
    if data.get(0..8)? != EVENT_TAG {
        return None;
    }
    let disc = data.get(8..16)?;
    let buy = if disc == BUY_EVENT {
        true
    } else if disc == SELL_EVENT {
        false
    } else {
        return None;
    };
    let d = &data[16..];
    let u = |i: usize| super::read_u64(d, i * 8);
    // timestamp, base_amount, limit, user_base, user_quote, pool_base,
    // pool_quote, quote_amount, lp_bps, lp_fee, protocol_bps, protocol_fee,
    // quote_with_lp, user_quote_amount, then pool, user, user_base_ata,
    // user_quote_ata, fee_recipient, fee_recipient_ata, coin_creator
    // (7 pubkeys), then coin_creator_fee_bps, coin_creator_fee.
    let pool = Pubkey::read(d, 14 * 8)?;
    let after_keys = 14 * 8 + 7 * 32;
    let creator_bps = super::read_u64(d, after_keys)?;
    let mut o = after_keys + 16;
    // The tail differs: a buy carries track_volume(1) and five u64s and the
    // instruction name before the fields both events share.
    if buy {
        o += 1 + 5 * 8;
        let n = u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize;
        o += 4 + n;
    }
    // cashback_bps, cashback, buyback_bps, buyback_fee, virtual_quote_reserves
    let virtual_quote = d
        .get(o + 32..o + 48)
        .map(|b| i128::from_le_bytes(b.try_into().unwrap()));
    Some(SwapEvent {
        buy,
        pool,
        base_amount: u(1)?,
        quote_amount: u(7)?,
        base_reserves: u(5)?,
        quote_reserves: u(6)?,
        fees: Fees {
            lp_bps: u(8)?,
            protocol_bps: u(10)?,
            creator_bps,
        },
        virtual_quote,
    })
}

/// The fee program's `FeeConfig` for PumpSwap (account
/// 5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx).
#[derive(Debug, Clone, PartialEq)]
pub struct FeeConfig {
    pub flat: Fees,
    /// (market cap threshold in lamports, fees), ascending.
    pub tiers: Vec<(u128, Fees)>,
}

pub const FEE_CONFIG_DISCRIMINATOR: [u8; 8] = [143, 52, 146, 187, 219, 123, 76, 155];

pub fn decode_fee_config(data: &[u8]) -> Option<FeeConfig> {
    if data.get(0..8)? != FEE_CONFIG_DISCRIMINATOR {
        return None;
    }
    // disc(8) bump(1) admin(32) flat_fees(3×u64) fee_tiers: Vec<FeeTier>
    let fees = |o: usize| -> Option<Fees> {
        Some(Fees {
            lp_bps: super::read_u64(data, o)?,
            protocol_bps: super::read_u64(data, o + 8)?,
            creator_bps: super::read_u64(data, o + 16)?,
        })
    };
    let flat = fees(41)?;
    let n = u32::from_le_bytes(data.get(65..69)?.try_into().ok()?) as usize;
    if n > 1000 {
        return None;
    }
    let mut tiers = Vec::with_capacity(n);
    let mut o = 69;
    for _ in 0..n {
        let t = u128::from_le_bytes(data.get(o..o + 16)?.try_into().ok()?);
        tiers.push((t, fees(o + 16)?));
        o += 40;
    }
    Some(FeeConfig { flat, tiers })
}

impl FeeConfig {
    /// The tier for a market cap in lamports (the program's
    /// `calculate_fee_tier`): the first tier below the first threshold,
    /// else the highest threshold reached.
    pub fn tier(&self, market_cap_lamports: u128) -> Option<Fees> {
        let first = self.tiers.first()?;
        if market_cap_lamports < first.0 {
            return Some(first.1);
        }
        self.tiers
            .iter()
            .rev()
            .find(|(t, _)| market_cap_lamports >= *t)
            .map(|x| x.1)
    }
}

/// Market cap in quote lamports: price × supply, from reserves.
pub fn market_cap(base_reserve: u64, quote_effective: i128, base_supply: u64) -> u128 {
    if base_reserve == 0 || quote_effective <= 0 {
        return 0;
    }
    (quote_effective as u128).saturating_mul(base_supply as u128) / base_reserve as u128
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    #[test]
    fn decodes_a_mainnet_pool() {
        let b64 = std::fs::read_to_string(format!(
            "{}/tests/fixtures/pumpswap_pool.b64",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let data = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .unwrap();
        let p = decode_pool(&data).unwrap();
        assert_eq!(
            p.base_mint.to_string(),
            "As3rxG4S3zAfWiKfxdJmZNP2YERkif94yio9MZ7Jpump"
        );
        assert_eq!(
            p.quote_mint.to_string(),
            "So11111111111111111111111111111111111111112"
        );
        assert_eq!(
            p.base_vault.to_string(),
            "FXrwfaB8npGWmqSjoyKdEJ3A8GpVDmcmHCssjyDJRYiw"
        );
        assert_eq!(
            p.quote_vault.to_string(),
            "FJ1UkfF8S5nfhqG8E9gG9pZ3eXmKqx3y81AyVVvgTn7Q"
        );
    }

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    fn hex(s: &str) -> Vec<u8> {
        let s = s.trim();
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn decodes_the_boost_pools_virtual_reserves() {
        let data = base64::engine::general_purpose::STANDARD
            .decode(fixture("pumpswap_pool.b64").trim())
            .unwrap();
        let p = decode_pool(&data).unwrap();
        assert_eq!(p.virtual_quote, 18_494_286_432);
        assert!(p.coin_creator.is_some());
    }

    /// Mainnet swaps on a boost pool (uGJxym…), checked field by field
    /// against an IDL-driven decoder. The amounts follow constant product
    /// over (quote vault + virtual quote) exactly.
    #[test]
    fn decodes_swap_events_and_their_pricing_holds() {
        let s = decode_swap_event(&hex(&fixture("pumpswap_sell_event.hex"))).unwrap();
        assert!(!s.buy);
        assert_eq!(
            s.pool.to_string(),
            "uGJxymSRLaYrFMk2PKM4x9Q2oCFmYt3cKaQDvtcjwBU"
        );
        assert_eq!(
            (s.base_amount, s.quote_amount),
            (945_602_416_676, 2_190_154_069)
        );
        assert_eq!(
            (s.base_reserves, s.quote_reserves),
            (114_436_195_123_864, 248_580_372_792)
        );
        assert_eq!(
            s.fees,
            Fees {
                lp_bps: 20,
                protocol_bps: 5,
                creator_bps: 90
            }
        );
        assert_eq!(s.virtual_quote, Some(18_660_815_493));
        let q = s.quote_reserves as u128 + s.virtual_quote.unwrap() as u128;
        let out = q * s.base_amount as u128 / (s.base_reserves + s.base_amount) as u128;
        assert_eq!(out, s.quote_amount as u128);

        let b = decode_swap_event(&hex(&fixture("pumpswap_buy_event.hex"))).unwrap();
        assert!(b.buy);
        assert_eq!(b.fees.total_bps(), 115);
        assert_eq!(b.virtual_quote, Some(18_637_448_353));
        assert_eq!(
            (b.base_amount, b.quote_amount),
            (30_386_632_421, 70_000_000)
        );
        // A buy's quote in is the ceiling of the same curve.
        let q = b.quote_reserves as u128 + b.virtual_quote.unwrap() as u128;
        let num = q * b.base_amount as u128;
        let den = (b.base_reserves - b.base_amount) as u128;
        let quote_in = num.div_ceil(den);
        assert!(quote_in.abs_diff(b.quote_amount as u128) <= 1, "{quote_in}");

        assert!(decode_swap_event(&[0u8; 64]).is_none());
    }

    #[test]
    fn decodes_the_fee_config_and_picks_tiers() {
        let data = base64::engine::general_purpose::STANDARD
            .decode(fixture("pumpswap_fee_config.b64").trim())
            .unwrap();
        let c = decode_fee_config(&data).unwrap();
        assert_eq!(
            c.flat,
            Fees {
                lp_bps: 25,
                protocol_bps: 5,
                creator_bps: 0
            }
        );
        assert_eq!(c.tiers.len(), 25);
        let sol = 1_000_000_000u128;
        assert_eq!(c.tier(0).unwrap().total_bps(), 125);
        assert_eq!(c.tier(419 * sol).unwrap().total_bps(), 125);
        assert_eq!(c.tier(420 * sol).unwrap().total_bps(), 120);
        assert_eq!(c.tier(10_000 * sol).unwrap().total_bps(), 95);
        assert_eq!(c.tier(1_000_000 * sol).unwrap().total_bps(), 30);
        // Market cap: 100 SOL against half the supply in the pool = 200 SOL.
        assert_eq!(market_cap(500, 100 * sol as i128, 1000), 200 * sol);
        assert_eq!(market_cap(0, 1, 1), 0);
    }

    #[test]
    fn rejects_other_accounts() {
        assert!(decode_pool(&[0u8; 300]).is_none());
        assert!(decode_pool(&POOL_DISCRIMINATOR).is_none());
    }

    #[test]
    fn spot_price_applies_decimals() {
        // 1,000,000 tokens (6 dp) against 10 SOL (9 dp) → 0.00001 SOL each.
        let p = spot_price(1_000_000_000_000, 10_000_000_000, 0, 6, 9).unwrap();
        assert!((p - 0.00001).abs() < 1e-15);
        assert!(spot_price(0, 1, 0, 6, 9).is_none());
        // Virtual reserves count: 10 SOL in the vault + 10 virtual = 20.
        let p = spot_price(1_000_000_000_000, 10_000_000_000, 10_000_000_000, 6, 9).unwrap();
        assert!((p - 0.00002).abs() < 1e-15);
        assert!(spot_price(1, 5, -5, 6, 9).is_none());
    }
}
