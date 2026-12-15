//! Venues: the programs the engine trades through, behind one interface.
//!
//! A venue the engine models gives the exact output and fees of a swap, in
//! integers, the way its program computes them (PumpSwap: [`crate::amm`],
//! checked against the real program by the LiteSVM harness in
//! `crates/venue-check`), and says what a swap costs to land: the accounts
//! it touches (priority fees are bid per account) and its compute units.
//! Decoding pool state from account data lives with the feed
//! (`mb_perceive::solana`), and building the swap instruction with the
//! live adapter (Phase 6). An external venue (Jupiter) has no model: its
//! legs are priced by a recorded quote.
//!
//! Dispatch is a `match` on [`Venue`], not a trait object: the hot path
//! calls it per pool per decision.

use mb_contracts::exec::{FeeBps, Venue};

use crate::amm::{self, Swap};

/// What a modelled venue needs to price a swap in one pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolState {
    pub base_raw: u64,
    pub quote_raw: u64,
    /// PumpSwap's virtual quote reserves (0 elsewhere).
    pub virtual_quote: i64,
    pub fees: FeeBps,
    /// Which version of the swap math (`RiskConfig::venue_math`).
    pub math: u8,
}

/// Spend `quote_in` (fees included) on the base token. `None` if the venue
/// isn't modelled or the pool can't fill it.
pub fn buy(v: Venue, s: &PoolState, quote_in: u64) -> Option<Swap> {
    match v {
        Venue::PumpSwap if s.math == 1 => {
            amm::v1::buy_exact_quote_in(quote_in, s.base_raw, s.quote_raw, s.virtual_quote, s.fees)
        }
        Venue::PumpSwap => {
            amm::buy_exact_quote_in(quote_in, s.base_raw, s.quote_raw, s.virtual_quote, s.fees)
        }
        Venue::Jupiter => None,
    }
}

/// Sell `base_in` for quote, fees deducted. `None` if the venue isn't
/// modelled or the pool can't pay.
pub fn sell(v: Venue, s: &PoolState, base_in: u64) -> Option<Swap> {
    match v {
        Venue::PumpSwap if s.math == 1 => {
            amm::v1::sell(base_in, s.base_raw, s.quote_raw, s.virtual_quote, s.fees)
        }
        Venue::PumpSwap => amm::sell(base_in, s.base_raw, s.quote_raw, s.virtual_quote, s.fees),
        Venue::Jupiter => None,
    }
}

/// Accounts one swap instruction writes: priority fees are bid on them.
pub fn writable_accounts(v: Venue) -> u32 {
    match v {
        // Pool, two pool vaults, two user token accounts, protocol and
        // creator fee vaults.
        Venue::PumpSwap => 7,
        // A route through an unknown number of pools: a pessimistic guess.
        Venue::Jupiter => 16,
    }
}

/// Compute units one swap uses (a measured ceiling; the live adapter sets
/// its limit from it).
pub fn compute_units(v: Venue) -> u32 {
    match v {
        Venue::PumpSwap => 120_000,
        Venue::Jupiter => 400_000,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: PoolState = PoolState {
        base_raw: 1_000_000_000_000_000,
        quote_raw: 100_000_000_000,
        virtual_quote: 0,
        fees: FeeBps {
            lp: 25,
            protocol: 5,
            creator: 0,
        },
        math: mb_contracts::exec::VENUE_MATH,
    };

    /// Journals written before the program check replay with the math
    /// they were written with; new ones use the program-exact math.
    #[test]
    fn the_math_version_picks_the_math() {
        // Pool GseMAn… on mainnet, where the old math was off.
        let s = PoolState {
            base_raw: 675_224_307_162_690,
            quote_raw: 122_669_378_965,
            virtual_quote: -955_563,
            fees: FeeBps {
                lp: 2,
                protocol: 93,
                creator: 30,
            },
            math: 2,
        };
        let now = buy(Venue::PumpSwap, &s, 1_000_000_000).unwrap();
        let then = buy(Venue::PumpSwap, &PoolState { math: 1, ..s }, 1_000_000_000).unwrap();
        assert_eq!(now.amount_out, 5_393_088_763_236, "the program's answer");
        assert_eq!(
            then.amount_out, 5_393_088_768_653,
            "what old journals recorded"
        );
    }

    #[test]
    fn pumpswap_goes_through_its_math_and_jupiter_has_none() {
        assert_eq!(
            buy(Venue::PumpSwap, &S, 500_000_000),
            amm::buy_exact_quote_in(500_000_000, S.base_raw, S.quote_raw, 0, S.fees)
        );
        assert_eq!(
            sell(Venue::PumpSwap, &S, 1_000_000),
            amm::sell(1_000_000, S.base_raw, S.quote_raw, 0, S.fees)
        );
        assert!(buy(Venue::Jupiter, &S, 500_000_000).is_none());
        assert!(sell(Venue::Jupiter, &S, 1).is_none());
        assert!(compute_units(Venue::Jupiter) > compute_units(Venue::PumpSwap));
    }
}
