//! PumpSwap constant-product fills in integer arithmetic, the way the
//! program computes them. Quote reserves are the vault plus the pool's
//! virtual quote reserves; fees are charged on the quote side (the LP fee
//! stays in the pool, the protocol and creator fees leave it).
//!
//! Checked against the real program: mb-venue-check runs PumpSwap in
//! LiteSVM on pools copied from mainnet and requires these functions to
//! match its token movements to the raw unit (amounts, fees, vaults after).
//! A sell's gross quote out is `floor(Q·b / (B + b))`; a buy of `b` base
//! costs `ceil(Q·b / (B − b))` before fees.

use mb_contracts::exec::FeeBps;

const BPS: u128 = 10_000;

/// One fill's result, raw units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Swap {
    pub amount_in: u64,
    pub amount_out: u64,
    /// Fees paid, in quote.
    pub fees_quote: u64,
    /// Reserves after the swap (vault quote, without virtual reserves).
    pub base_after: u64,
    pub quote_after: u64,
}

fn ceil_bps(x: u128, bps: u16) -> u128 {
    (x * bps as u128).div_ceil(BPS)
}

/// Spend `quote_in` (fees included) on base: the program's
/// `buy_exact_quote_in`. `None` if the pool can't fill it. `amount_in` is
/// what the program actually debits: at most `quote_in`.
pub fn buy_exact_quote_in(
    quote_in: u64,
    base_reserve: u64,
    quote_vault: u64,
    virtual_quote: i64,
    fees: FeeBps,
) -> Option<Swap> {
    let q_eff = quote_vault as i128 + virtual_quote as i128;
    if quote_in == 0 || base_reserve == 0 || q_eff <= 0 {
        return None;
    }
    let q_eff = q_eff as u128;
    let spend = quote_in as u128;
    // The net that reaches the pool: the spend less fees on it, each fee
    // rounded up on that first net; if they overshoot the spend, the net
    // gives up the excess (the fees stay as computed).
    let net0 = spend * BPS / (BPS + fees.total() as u128);
    let lp = ceil_bps(net0, fees.lp);
    let fees_quote = lp + ceil_bps(net0, fees.protocol) + ceil_bps(net0, fees.creator);
    let net = (net0 + fees_quote)
        .checked_sub(spend)
        .map_or(net0, |over| net0.saturating_sub(over));
    // The program prices one unit less than the net it takes (so the
    // round trip through its own exact-out quote never exceeds the net).
    let priced = net.checked_sub(1)?;
    let base_out = base_reserve as u128 * priced / (q_eff + priced);
    if base_out == 0 || base_out >= base_reserve as u128 {
        return None;
    }
    // The net and the LP fee land in the pool's quote vault; the protocol
    // and creator fees leave it.
    Some(Swap {
        amount_in: (net + fees_quote) as u64,
        amount_out: base_out as u64,
        fees_quote: fees_quote as u64,
        base_after: base_reserve - base_out as u64,
        quote_after: (quote_vault as u128 + net + lp) as u64,
    })
}

/// Sell `base_in` for quote, fees deducted from the proceeds: the
/// program's `sell`. `None` if the program would refuse it. A sale worth
/// exactly its fees (dust worth nothing, too) fills with nothing out, as
/// the program fills it.
pub fn sell(
    base_in: u64,
    base_reserve: u64,
    quote_vault: u64,
    virtual_quote: i64,
    fees: FeeBps,
) -> Option<Swap> {
    let q_eff = quote_vault as i128 + virtual_quote as i128;
    if base_in == 0 || q_eff <= 0 {
        return None;
    }
    let q_eff = q_eff as u128;
    let gross = q_eff * base_in as u128 / (base_reserve as u128 + base_in as u128);
    let lp = ceil_bps(gross, fees.lp);
    let fee = lp + ceil_bps(gross, fees.protocol) + ceil_bps(gross, fees.creator);
    // A boosted pool prices on more than its vault holds; the program pays
    // out of the vault, which must cover all but the LP fee (which never
    // leaves it). Strictly, the vault less the v2 fee buckets waiting in
    // it, which the engine doesn't track: it can fill a sale the program
    // refuses only when the payout is within those buckets of the whole
    // vault.
    if gross < fee || gross - lp > quote_vault as u128 {
        return None;
    }
    // A sale bigger than any reserve can hold is no sale.
    let base_after = base_reserve.checked_add(base_in)?;
    Some(Swap {
        amount_in: base_in,
        amount_out: (gross - fee) as u64,
        fees_quote: fee as u64,
        base_after,
        quote_after: (quote_vault as u128 + lp - gross) as u64,
    })
}

/// Quote per base with decimals applied.
pub fn price(quote: u64, base: u64, base_decimals: u8, quote_decimals: u8) -> f64 {
    if base == 0 {
        return f64::NAN;
    }
    (quote as f64 / 10f64.powi(quote_decimals as i32))
        / (base as f64 / 10f64.powi(base_decimals as i32))
}

/// The math before the program check (Phase 5, 5.2): off by a lamport or
/// so on some buys, and it refused a sale worth exactly its fees. Kept so
/// journals written with it replay exactly (`RiskConfig::venue_math` 1).
pub mod v1 {
    use super::{BPS, FeeBps, Swap};

    fn ceil_bps(x: u128, bps: u16) -> u128 {
        (x * bps as u128).div_ceil(BPS)
    }

    /// Spend `quote_in` (fees included) on base: the program's
    /// `buy_exact_quote_in`. `None` if the pool can't fill it.
    pub fn buy_exact_quote_in(
        quote_in: u64,
        base_reserve: u64,
        quote_vault: u64,
        virtual_quote: i64,
        fees: FeeBps,
    ) -> Option<Swap> {
        let q_eff = quote_vault as i128 + virtual_quote as i128;
        if quote_in == 0 || base_reserve == 0 || q_eff <= 0 {
            return None;
        }
        let q_eff = q_eff as u128;
        // The amount that reaches the curve: the spend less fees on it.
        let spend = quote_in as u128;
        let to_curve = spend * BPS / (BPS + fees.total() as u128);
        let fees_quote = spend - to_curve;
        let base_out = base_reserve as u128 * to_curve / (q_eff + to_curve);
        if base_out == 0 || base_out >= base_reserve as u128 {
            return None;
        }
        // The LP fee stays in the pool's quote vault; the rest leaves it.
        let lp = ceil_bps(to_curve, fees.lp).min(fees_quote);
        Some(Swap {
            amount_in: quote_in,
            amount_out: base_out as u64,
            fees_quote: fees_quote as u64,
            base_after: base_reserve - base_out as u64,
            quote_after: (quote_vault as u128 + to_curve + lp) as u64,
        })
    }

    /// Sell `base_in` for quote, fees deducted from the proceeds.
    pub fn sell(
        base_in: u64,
        base_reserve: u64,
        quote_vault: u64,
        virtual_quote: i64,
        fees: FeeBps,
    ) -> Option<Swap> {
        let q_eff = quote_vault as i128 + virtual_quote as i128;
        if base_in == 0 || q_eff <= 0 {
            return None;
        }
        let q_eff = q_eff as u128;
        let gross = q_eff * base_in as u128 / (base_reserve as u128 + base_in as u128);
        let lp = ceil_bps(gross, fees.lp);
        let fee = lp + ceil_bps(gross, fees.protocol) + ceil_bps(gross, fees.creator);
        if gross <= fee || gross > quote_vault as u128 {
            return None;
        }
        Some(Swap {
            amount_in: base_in,
            amount_out: (gross - fee) as u64,
            fees_quote: fee as u64,
            base_after: base_reserve + base_in,
            quote_after: (quote_vault as u128 - gross + lp) as u64,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLAT: FeeBps = FeeBps {
        lp: 25,
        protocol: 5,
        creator: 0,
    };

    /// The mainnet sell in mb-perceive's fixture: quote out before fees
    /// matches the program to the lamport.
    #[test]
    fn sell_matches_a_mainnet_swap() {
        let fees = FeeBps {
            lp: 20,
            protocol: 5,
            creator: 90,
        };
        let s = sell(
            945_602_416_676,
            114_436_195_123_864,
            248_580_372_792,
            18_660_815_493,
            fees,
        )
        .unwrap();
        assert_eq!(s.amount_out + s.fees_quote, 2_190_154_069);
        // The event's lp, protocol and creator fees, each rounded up, and
        // what the seller received.
        assert_eq!(s.fees_quote, 4_380_309 + 1_095_078 + 19_711_387);
        assert_eq!(s.amount_out, 2_164_967_295);
    }

    #[test]
    fn buy_then_sell_loses_about_the_fees_twice() {
        let (b, q) = (1_000_000_000_000_000u64, 100_000_000_000u64); // 1e9 tokens (6 dp), 100 SOL
        let buy = buy_exact_quote_in(500_000_000, b, q, 0, FLAT).unwrap();
        let back = sell(buy.amount_out, buy.base_after, buy.quote_after, 0, FLAT).unwrap();
        let loss = 1.0 - back.amount_out as f64 / 500_000_000.0;
        // ~30 bps in, ~30 bps out, plus a hair of LP fee left in the pool.
        assert!((0.0055..0.0065).contains(&loss), "{loss}");
    }

    #[test]
    fn virtual_reserves_raise_the_price() {
        let (b, q) = (1_000_000_000_000_000u64, 50_000_000_000u64);
        let plain = buy_exact_quote_in(1_000_000_000, b, q, 0, FLAT).unwrap();
        let boosted = buy_exact_quote_in(1_000_000_000, b, q, 17_600_000_000, FLAT).unwrap();
        assert!(boosted.amount_out < plain.amount_out);
        let ratio = plain.amount_out as f64 / boosted.amount_out as f64;
        assert!((1.33..1.37).contains(&ratio), "{ratio}");
    }

    #[test]
    fn a_sale_past_the_reserves_capacity_is_refused_not_wrapped() {
        assert!(sell(u64::MAX, u64::MAX, 1_000_000_000, 0, FLAT).is_none());
    }

    #[test]
    fn refuses_what_the_pool_cannot_fill() {
        assert!(buy_exact_quote_in(0, 1, 1, 0, FLAT).is_none());
        assert!(buy_exact_quote_in(1, 0, 1, 0, FLAT).is_none());
        assert!(sell(1, 1, 0, 0, FLAT).is_none());
        // A drained pool: virtual reserves alone can't pay a seller.
        assert!(sell(1_000_000, 1_000, 10, 17_600_000_000, FLAT).is_none());
    }

    /// Buys the PumpSwap program ran in mb-venue-check's LiteSVM harness
    /// (pools copied from mainnet at slot 478587872), where the old math
    /// was off: it priced the whole net (the program prices net − 1), took
    /// fees as the spend less the net (the program rounds each fee up on
    /// the net, then shaves any overshoot off the net) and so put a unit
    /// too many in the vault.
    #[test]
    fn buys_match_the_program() {
        // Pool GseMAn…: tier fees 2/93/30, fee buckets in the vault.
        let fees = FeeBps {
            lp: 2,
            protocol: 93,
            creator: 30,
        };
        let s = buy_exact_quote_in(
            1_000_000_000,
            675_224_307_162_690,
            122_669_378_965,
            -955_563,
            fees,
        )
        .unwrap();
        assert_eq!(
            s,
            Swap {
                amount_in: 1_000_000_000,
                amount_out: 5_393_088_763_236, // was 5_393_088_768_653
                fees_quote: 12_345_680,
                base_after: 669_831_218_399_454,
                quote_after: 123_657_230_816,
            }
        );
        // Pool uGJxym…: boosted, fees 20/5/95; the fees overshoot the
        // spend by one, so the net gives it up.
        let fees = FeeBps {
            lp: 20,
            protocol: 5,
            creator: 95,
        };
        let s = buy_exact_quote_in(
            1_000_000_000,
            172_254_570_477_439,
            151_946_974_273,
            17_552_238_433,
            fees,
        )
        .unwrap();
        assert_eq!(
            s,
            Swap {
                amount_in: 1_000_000_000,
                amount_out: 998_385_045_850, // was 998_385_047_859
                fees_quote: 11_857_709,      // was 11_857_708
                base_after: 171_256_185_431_589,
                quote_after: 152_937_092_849, // was 152_937_092_850
            }
        );
    }

    /// The program can take a unit less than the spend: the fees round up
    /// less than the net rounds down.
    #[test]
    fn a_buy_may_debit_less_than_its_spend() {
        let (b, q) = (1_000_000_000_000_000u64, 100_000_000_000u64);
        let fees = FeeBps {
            lp: 20,
            protocol: 5,
            creator: 95,
        };
        let short = (1_000..200_000u64)
            .filter_map(|x| buy_exact_quote_in(x, b, q, 0, fees).map(|s| (x, s)))
            .filter(|(x, s)| s.amount_in < *x)
            .inspect(|(x, s)| assert_eq!(s.amount_in, x - 1))
            .count();
        assert!(short > 0);
    }

    /// Dust: a sale worth exactly its fees (or nothing) fills for nothing,
    /// one worth less than its fees is refused; a spend that leaves no net
    /// to price buys nothing and is refused.
    #[test]
    fn dust_rounds_as_the_program_does() {
        let (b, q) = (1_000_000_000_000_000u64, 100_000_000_000u64); // 10⁴ base units a lamport
        let s = sell(5_000, b, q, 0, FLAT).unwrap(); // worth 0
        assert_eq!((s.amount_out, s.fees_quote), (0, 0));
        assert!(sell(10_001, b, q, 0, FLAT).is_none()); // worth 1, fees 2
        let s = sell(20_001, b, q, 0, FLAT).unwrap(); // worth 2, fees 2
        assert_eq!((s.amount_out, s.fees_quote), (0, 2));
        assert!(buy_exact_quote_in(1, b, q, 0, FLAT).is_none());
    }

    /// A boosted pool pays a seller out of its vault, which must cover the
    /// payout less the LP fee (the LP fee stays in it).
    #[test]
    fn a_boosted_pool_pays_out_of_its_vault() {
        let fees = FeeBps {
            lp: 100,
            protocol: 0,
            creator: 0,
        };
        // Priced on 100_000 quote: 111_112 base is worth 10_000, LP fee
        // 100, so 9_900 leaves the vault.
        let b = 1_000_000u64;
        let s = sell(111_112, b, 9_900, 90_100, fees).unwrap();
        assert_eq!((s.amount_out, s.quote_after), (9_900, 0));
        assert!(sell(111_112, b, 9_899, 90_101, fees).is_none());
        // The vault need not hold the LP fee itself.
        assert!(sell(111_112, b, 9_950, 90_050, fees).is_some());
    }
}
