//! The router: which pool (or pools) an order trades through. Part of the
//! decision core: deterministic, integer where it prices, and replayable.
//!
//! An order says what it's for:
//! - **enter:** least cost: the most tokens for the spend, after the
//!   network cost of the leg and the pool's measured sandwich cost;
//! - **exit:** the most SOL back, the same way; under **stress** (a
//!   stop-loss, a draining pool) the most certain to land: each pool is
//!   valued as if other sellers got in first with a fixed amount, so a
//!   deeper pool wins even at a higher fee;
//! - **hop** (SOL↔USDC) goes through an external quote (see `core`).
//!
//! Only fresh pools count. Ties go to the incumbent (the pool a position
//! was bought in), then to the earlier candidate, so the result never
//! depends on anything but the inputs and their order.
//!
//! Splitting an order across pools is part of the interface (a route is a
//! list of legs), but this returns one leg until a second venue is modelled.

use mb_contracts::exec::Venue;
use mb_types::{InstrumentId, Ts};

use crate::venue::{self, PoolState};

/// One pool the router may use, as the core sees it now.
#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    pub id: InstrumentId,
    pub venue: Venue,
    pub state: PoolState,
    /// When its reserves were read (decision clock).
    pub read_at: Ts,
    /// Marked stale (a gap, dropped events).
    pub stale: bool,
    /// Measured cost of being sandwiched in this pool, in bps of the
    /// order's value (0 until measured).
    pub sandwich_bps: u32,
    /// The network cost of a leg here, in quote lamports.
    pub network: u64,
}

/// A leg the router chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pick {
    pub id: InstrumentId,
    pub venue: Venue,
    pub amount_in: u64,
    /// What the pool returns, fees deducted (before network costs).
    pub out: u64,
    pub fees: u64,
    /// What the router compared: `out` less network and sandwich costs,
    /// in the output's units (stressed exits: after the adverse sale).
    pub score: u64,
}

/// How an exit is valued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitMode {
    /// The most SOL back now.
    Normal,
    /// The most certain to land: valued after other sellers take
    /// `adverse_quote` lamports out of the pool first.
    Stressed { adverse_quote: u64 },
}

fn fresh(c: &Candidate, now: Ts, max_age_us: i64) -> bool {
    !c.stale && now.saturating_sub(c.read_at) <= max_age_us
}

fn haircut(x: u64, bps: u32) -> u64 {
    (x as u128 * (10_000 - bps.min(10_000) as u128) / 10_000) as u64
}

/// The leg for spending `spend` quote lamports on the token. Empty if no
/// fresh pool can fill it.
pub fn enter(cands: &[Candidate], spend: u64, now: Ts, max_age_us: i64) -> Vec<Pick> {
    best(cands, None, |c| {
        if !fresh(c, now, max_age_us) {
            return None;
        }
        let sw = venue::buy(c.venue, &c.state, spend)?;
        // Network cost comes out of the same spend.
        let net = venue::buy(c.venue, &c.state, spend.checked_sub(c.network)?)?;
        Some(Pick {
            id: c.id,
            venue: c.venue,
            // What the program debits (it can take a unit less than offered).
            amount_in: sw.amount_in,
            out: sw.amount_out,
            fees: sw.fees_quote,
            score: haircut(net.amount_out, c.sandwich_bps),
        })
    })
}

/// The leg for selling `base` tokens. Empty if no fresh pool can pay.
pub fn exit(
    cands: &[Candidate],
    base: u64,
    mode: ExitMode,
    incumbent: InstrumentId,
    now: Ts,
    max_age_us: i64,
) -> Vec<Pick> {
    best(cands, Some(incumbent), |c| {
        if !fresh(c, now, max_age_us) {
            return None;
        }
        if !c.venue.modelled() {
            return None;
        }
        // A pool that can't pay is still a place to try: it's worth 0.
        let (out, fees) = venue::sell(c.venue, &c.state, base)
            .map_or((0, 0), |sw| (sw.amount_out, sw.fees_quote));
        let valued = match mode {
            ExitMode::Normal => out,
            ExitMode::Stressed { adverse_quote } => stressed_out(c, base, adverse_quote),
        };
        let score = haircut(valued, c.sandwich_bps).saturating_sub(c.network);
        Some(Pick {
            id: c.id,
            venue: c.venue,
            amount_in: base,
            out,
            fees,
            score,
        })
    })
}

/// What selling `base` returns after other sellers first take about
/// `adverse` lamports of quote out of the pool.
fn stressed_out(c: &Candidate, base: u64, adverse: u64) -> u64 {
    let s = &c.state;
    let q_eff = (s.quote_raw as i128 + s.virtual_quote as i128).max(1) as u128;
    // Tokens that sell for about `adverse` at the current price, more as
    // the price falls: solve the constant product for the gross output.
    let adverse = adverse as u128;
    // Other sellers would take all of it (or more): as good as drained.
    if adverse >= q_eff {
        return 0;
    }
    let dumped = s.base_raw as u128 * adverse / (q_eff - adverse);
    let Ok(dumped) = u64::try_from(dumped) else {
        return 0;
    };
    let after = match venue::sell(c.venue, s, dumped) {
        Some(sw) => PoolState {
            base_raw: sw.base_after,
            quote_raw: sw.quote_after,
            ..*s
        },
        // The pool can't even pay them: it's as good as drained.
        None if dumped > 0 => return 0,
        None => *s,
    };
    venue::sell(c.venue, &after, base).map_or(0, |sw| sw.amount_out)
}

/// The candidate with the highest score; ties to the incumbent, then the
/// earlier one.
fn best(
    cands: &[Candidate],
    incumbent: Option<InstrumentId>,
    price: impl Fn(&Candidate) -> Option<Pick>,
) -> Vec<Pick> {
    let mut top: Option<Pick> = None;
    for c in cands {
        let Some(p) = price(c) else { continue };
        let better = match &top {
            None => true,
            Some(t) => {
                p.score > t.score
                    || (p.score == t.score && incumbent == Some(p.id) && incumbent != Some(t.id))
            }
        };
        if better {
            top = Some(p);
        }
    }
    top.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_contracts::exec::FeeBps;

    const NOW: Ts = 1_796_000_000_000_000;
    const SOL: u64 = 1_000_000_000;

    fn pool(id: u32, quote_sol: u64, fee_bps: u16) -> Candidate {
        // Every pool prices the token the same: 1e6 tokens (6 dp) per SOL.
        Candidate {
            id: InstrumentId(id),
            venue: Venue::PumpSwap,
            state: PoolState {
                base_raw: quote_sol * 1_000_000_000_000,
                quote_raw: quote_sol * SOL,
                virtual_quote: 0,
                fees: FeeBps {
                    lp: fee_bps,
                    protocol: 0,
                    creator: 0,
                },
                math: mb_contracts::exec::VENUE_MATH,
            },
            read_at: NOW,
            stale: false,
            sandwich_bps: 0,
            network: 0,
        }
    }

    #[test]
    fn the_cheapest_fresh_pool_wins_an_entry() {
        let pools = [pool(1, 100, 100), pool(2, 100, 25), pool(3, 100, 50)];
        let p = enter(&pools, SOL / 2, NOW, 1_500_000);
        assert_eq!(p.len(), 1, "one leg until splitting");
        assert_eq!(p[0].id, InstrumentId(2), "the lowest fee at equal depth");
        // A pool where sandwiches cost more loses to a slightly dearer one.
        let mut sandwiched = pools;
        sandwiched[1].sandwich_bps = 200;
        assert_eq!(
            enter(&sandwiched, SOL / 2, NOW, 1_500_000)[0].id,
            InstrumentId(3)
        );
        // So does one whose leg costs more to land.
        let mut costly = pools;
        costly[1].network = SOL / 100;
        assert_eq!(
            enter(&costly, SOL / 2, NOW, 1_500_000)[0].id,
            InstrumentId(3)
        );
    }

    #[test]
    fn a_stale_pool_is_never_chosen() {
        let mut pools = [pool(1, 100, 100), pool(2, 100, 25)];
        pools[1].stale = true;
        assert_eq!(
            enter(&pools, SOL / 2, NOW, 1_500_000)[0].id,
            InstrumentId(1)
        );
        pools[1].stale = false;
        pools[1].read_at = NOW - 2_000_000; // older than the budget
        assert_eq!(
            enter(&pools, SOL / 2, NOW, 1_500_000)[0].id,
            InstrumentId(1)
        );
        assert_eq!(
            exit(
                &pools,
                1_000_000_000,
                ExitMode::Normal,
                InstrumentId(2),
                NOW,
                1_500_000
            )[0]
            .id,
            InstrumentId(1)
        );
        pools[0].stale = true;
        assert!(enter(&pools, SOL / 2, NOW, 1_500_000).is_empty());
    }

    #[test]
    fn a_stressed_exit_prefers_the_deeper_pool_even_with_a_higher_fee() {
        // A shallow cheap pool (20 SOL, 0.25%) and a deep dear one (400 SOL,
        // 2%), same price; selling ~0.2 SOL of tokens.
        let pools = [pool(1, 20, 25), pool(2, 400, 200)];
        let base = 200_000_000_000;
        let normal = exit(
            &pools,
            base,
            ExitMode::Normal,
            InstrumentId(1),
            NOW,
            1_500_000,
        );
        let stressed = exit(
            &pools,
            base,
            ExitMode::Stressed {
                adverse_quote: 5 * SOL,
            },
            InstrumentId(1),
            NOW,
            1_500_000,
        );
        assert_eq!(
            normal[0].id,
            InstrumentId(1),
            "calm: the cheap pool pays more"
        );
        assert_eq!(
            stressed[0].id,
            InstrumentId(2),
            "stressed: the deep pool holds up"
        );
        // The pick reports what the pool pays now, not the stressed value.
        assert_eq!(
            stressed[0].out,
            venue::sell(Venue::PumpSwap, &pools[1].state, base)
                .unwrap()
                .amount_out
        );
    }

    #[test]
    fn a_pool_that_cannot_pay_is_still_an_exit_worth_nothing() {
        let mut drained = pool(1, 100, 25);
        drained.state.quote_raw = 0;
        let p = exit(
            &[drained],
            1_000_000,
            ExitMode::Normal,
            InstrumentId(1),
            NOW,
            i64::MAX,
        );
        assert_eq!((p[0].id, p[0].out), (InstrumentId(1), 0));
        // Any pool that pays beats it.
        let p = exit(
            &[drained, pool(2, 1, 100)],
            1_000_000,
            ExitMode::Normal,
            InstrumentId(1),
            NOW,
            i64::MAX,
        );
        assert_eq!(p[0].id, InstrumentId(2));
    }

    /// Review F4: a shallow pool facing a sell-off bigger than its SOL is
    /// worth nothing under stress (no overflow, no panic).
    #[test]
    fn a_sell_off_bigger_than_the_pool_leaves_it_worth_nothing() {
        let shallow = pool(1, 1, 25);
        let deep = pool(2, 400, 200);
        let p = exit(
            &[shallow, deep],
            200_000_000_000,
            ExitMode::Stressed {
                adverse_quote: 50 * SOL,
            },
            InstrumentId(1),
            NOW,
            i64::MAX,
        );
        assert_eq!(p[0].id, InstrumentId(2));
        assert_eq!(stressed_out(&shallow, 200_000_000_000, 50 * SOL), 0);
        assert_eq!(stressed_out(&shallow, 1, u64::MAX), 0);
        // A huge base balance with a near-total sell-off doesn't wrap.
        let mut big = pool(3, 100, 25);
        big.state.base_raw = u64::MAX / 2;
        let _ = stressed_out(&big, u64::MAX / 2, 100 * SOL - 1);
    }

    #[test]
    fn ties_go_to_the_incumbent_and_routing_is_deterministic() {
        let pools = [pool(1, 100, 25), pool(2, 100, 25)];
        let base = 1_000_000_000;
        for inc in [1, 2] {
            let p = exit(
                &pools,
                base,
                ExitMode::Normal,
                InstrumentId(inc),
                NOW,
                1_500_000,
            );
            assert_eq!(p[0].id, InstrumentId(inc));
        }
        // Equal pools, no incumbent: the earlier candidate, every time.
        let a = enter(&pools, SOL / 2, NOW, 1_500_000);
        for _ in 0..100 {
            assert_eq!(enter(&pools, SOL / 2, NOW, 1_500_000), a);
        }
        assert_eq!(a[0].id, InstrumentId(1));
    }
}
