//! The engine's PumpSwap math (`mb_engine::amm`) against the real PumpSwap
//! program in LiteSVM, on pools copied from mainnet (see
//! `fixtures/pumpswap/README.md`). Every fill must match the program's
//! token movements to the raw unit, and every refusal must be a refusal.

use mb_engine::amm::{self, Swap};
use mb_venue_check::harness::{EngineView, Observed, Twin, agree};
use solana_address::Address;

const SOL: u64 = 1_000_000_000;

/// The ordinary pool (tiered fees, coin creator) and the boosted one.
const ORDINARY: usize = 0;
const BOOSTED: usize = 1;

fn twin() -> Twin {
    let mut t = Twin::load().expect("twin");
    for i in 0..t.file.pools.len() {
        let p = t.pool_address(i);
        t.fund(&p, 0, 20_000 * SOL).expect("fund");
    }
    t
}

fn ours_buy(v: &EngineView, spend: u64) -> Option<Swap> {
    amm::buy_exact_quote_in(
        spend,
        v.base_reserve,
        v.quote_vault,
        v.virtual_quote,
        v.fees,
    )
}

fn ours_sell(v: &EngineView, base_in: u64) -> Option<Swap> {
    amm::sell(
        base_in,
        v.base_reserve,
        v.quote_vault,
        v.virtual_quote,
        v.fees,
    )
}

/// Buys with `spend` in the program and requires the engine to agree:
/// the same fill to the raw unit, or a refusal on both sides. Returns
/// whether the program filled it.
fn check_buy(t: &mut Twin, pool: &Address, spend: u64) -> Option<Observed> {
    let v = t.engine_view(pool);
    let ours = ours_buy(&v, spend);
    match t.buy_exact_quote_in(pool, spend) {
        Ok(o) => {
            if let Err(e) = agree(&v, ours, &o) {
                panic!(
                    "buy_exact_quote_in({spend}) on {pool}\n  view {v:?}\n  ours {ours:?}\n  program {:?}\n  event {:?}\n  {e}",
                    o.as_swap(),
                    o.event
                );
            }
            Some(o)
        }
        Err(r) => {
            assert_eq!(
                ours, None,
                "buy_exact_quote_in({spend}) on {pool}: the program refused but the engine filled\n  view {v:?}\n  {r}"
            );
            None
        }
    }
}

fn check_sell(t: &mut Twin, pool: &Address, base_in: u64) -> Option<Observed> {
    let a = t.accounts(pool);
    t.set_token_amount(&a.user_base_token_account, base_in);
    let v = t.engine_view(pool);
    let ours = ours_sell(&v, base_in);
    match t.sell(pool, base_in) {
        Ok(o) => {
            if let Err(e) = agree(&v, ours, &o) {
                panic!(
                    "sell({base_in}) on {pool}\n  view {v:?}\n  ours {ours:?}\n  program {:?}\n  event {:?}\n  {e}",
                    o.as_swap(),
                    o.event
                );
            }
            Some(o)
        }
        Err(r) => {
            assert_eq!(
                ours, None,
                "sell({base_in}) on {pool}: the program refused but the engine filled\n  view {v:?}\n  {r}"
            );
            None
        }
    }
}

fn q_eff(v: &EngineView) -> u64 {
    (v.quote_vault as i64 + v.virtual_quote) as u64
}

#[test]
fn the_fixture_pools_are_what_the_tests_assume() {
    let t = Twin::load().unwrap();
    let ordinary = t.pool(&t.pool_address(ORDINARY));
    let boosted = t.pool(&t.pool_address(BOOSTED));
    for p in [&ordinary, &boosted] {
        assert!(p.is_canonical());
        assert_ne!(p.coin_creator, Address::default());
        assert!(!p.is_mayhem_mode && !p.is_cashback_coin);
    }
    // Fees left by v2 trades sit in the vault, off the price.
    assert!(ordinary.virtual_quote_reserves < 0);
    assert!(boosted.virtual_quote_reserves > 0);
    // The boosted pool's coin is a Token-2022 mint.
    let a = t.accounts(&t.pool_address(BOOSTED));
    assert_eq!(
        a.base_token_program,
        mb_venue_check::pumpswap::ix::TOKEN_2022_PROGRAM_ID
    );
}

#[test]
fn buys_across_sizes_match_the_program() {
    let mut t = twin();
    for i in [ORDINARY, BOOSTED] {
        let pool = t.pool_address(i);
        let q = q_eff(&t.engine_view(&pool));
        let sizes = [
            1_000,
            12_345,
            1_000_001,
            SOL / 100,
            SOL / 10 + 7,
            SOL,
            5 * SOL + 3,
            q / 10,
            q / 2,
            q,
            3 * q,
        ];
        let mut filled = 0;
        for s in sizes {
            filled += check_buy(&mut t, &pool, s).is_some() as usize;
        }
        assert_eq!(filled, sizes.len(), "every size fills");
    }
}

#[test]
fn sells_across_sizes_match_the_program() {
    let mut t = twin();
    for i in [ORDINARY, BOOSTED] {
        let pool = t.pool_address(i);
        let b = t.engine_view(&pool).base_reserve;
        let sizes = [
            1_000_000,
            123_456_789,
            b / 10_000,
            b / 1_000 + 11,
            b / 100,
            b / 10,
            b / 2,
            b,
            4 * b,
        ];
        for s in sizes {
            assert!(check_sell(&mut t, &pool, s).is_some(), "sell {s} fills");
        }
    }
}

/// A deterministic random walk of buys and sells, sizes log-uniform from
/// dust to a large share of the pool: 150 trades per pool, each checked.
#[test]
fn a_random_walk_of_trades_matches_the_program() {
    let mut t = twin();
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for i in [ORDINARY, BOOSTED] {
        let pool = t.pool_address(i);
        let mut fills = 0;
        for _ in 0..150 {
            let r = next();
            let v = t.engine_view(&pool);
            // 10^0 .. ~10^0.5 of a third of the reserve, log-uniform.
            let exp = (r % 1_000) as f64 / 1_000.0 * 9.0;
            if r & (1 << 40) == 0 {
                let size = ((q_eff(&v) / 3) as f64 / 10f64.powf(exp)).max(1.0) as u64;
                fills += check_buy(&mut t, &pool, size).is_some() as u32;
            } else {
                let size = ((v.base_reserve / 3) as f64 / 10f64.powf(exp)).max(1.0) as u64;
                fills += check_sell(&mut t, &pool, size).is_some() as u32;
            }
        }
        assert!(fills > 120, "{fills} fills");
    }
}

/// The program's fee rates as the brain derives them: a buy that moves
/// the ordinary pool's market cap across tiers pays the new tier's rates
/// on the next trade, and the engine is given the same.
#[test]
fn fee_tiers_follow_market_cap() {
    let mut t = twin();
    let pool = t.pool_address(ORDINARY);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..12 {
        let v = t.engine_view(&pool);
        seen.insert((v.fees.lp, v.fees.protocol, v.fees.creator));
        check_buy(&mut t, &pool, q_eff(&v) / 4).unwrap();
        check_sell(&mut t, &pool, v.base_reserve / 200).unwrap();
    }
    assert!(seen.len() >= 3, "tiers seen: {seen:?}");
}

/// Other fee settings, written into the fee config: none, odd rates that
/// round differently, high rates, and the flat fees of a non-canonical pool.
#[test]
fn other_fee_rates_match_the_program() {
    for rates in [
        [0, 0, 0],
        [1, 1, 1],
        [7, 13, 29],
        [25, 5, 0],
        [100, 50, 250],
        [0, 95, 0],
    ] {
        let mut t = twin();
        t.set_fee_rates(rates, rates);
        for i in [ORDINARY, BOOSTED] {
            let pool = t.pool_address(i);
            let v = t.engine_view(&pool);
            assert_eq!(
                [
                    v.fees.lp as u64,
                    v.fees.protocol as u64,
                    v.fees.creator as u64
                ],
                rates
            );
            for s in [999, 1_000_003, SOL + 1, q_eff(&v) / 3] {
                check_buy(&mut t, &pool, s).unwrap();
            }
            let b = t.engine_view(&pool).base_reserve;
            for s in [1_000_003, b / 1_000 + 1, b / 7] {
                check_sell(&mut t, &pool, s).unwrap();
            }
        }
    }
}

#[test]
fn a_non_canonical_pool_pays_the_flat_fees() {
    let mut t = twin();
    t.set_fee_rates([30, 7, 11], [20, 5, 95]);
    for i in [ORDINARY, BOOSTED] {
        let canonical = t.pool_address(i);
        let pool = t.non_canonical_copy(&canonical, Address::new_from_array([42; 32]));
        assert!(!t.pool(&pool).is_canonical());
        let v = t.engine_view(&pool);
        assert_eq!((v.fees.lp, v.fees.protocol, v.fees.creator), (30, 7, 11));
        check_buy(&mut t, &pool, 2 * SOL + 1).unwrap();
        check_sell(&mut t, &pool, v.base_reserve / 50).unwrap();
    }
}

/// A pool without a coin creator charges no creator fee, whatever the
/// tier says.
#[test]
fn a_pool_without_a_coin_creator_pays_no_creator_fee() {
    let mut t = twin();
    for i in [ORDINARY, BOOSTED] {
        let pool = t.pool_address(i);
        t.set_coin_creator(&pool, Address::default());
        let v = t.engine_view(&pool);
        assert_eq!(v.fees.creator, 0);
        let o = check_buy(&mut t, &pool, SOL).unwrap();
        assert_eq!(o.creator_paid, 0);
        check_sell(&mut t, &pool, v.base_reserve / 100).unwrap();
    }
}

/// Fees v2 trades keep in the vault are off the price: with the buckets
/// moved, the effective reserves (and every fill) stay the same.
#[test]
fn fee_buckets_in_the_vault_do_not_move_the_price() {
    let mut a = twin();
    let mut b = twin();
    let pool = a.pool_address(ORDINARY);
    // b: no fees waiting. a: 7 SOL of fees waiting in a vault 7 SOL fuller,
    // as v2 trades leave it.
    b.set_fee_buckets(&pool, 0, 0);
    a.set_fee_buckets(&pool, 5 * SOL, 2 * SOL);
    let vault = a.accounts(&pool).pool_quote_token_account;
    let before = a.token_amount(&vault);
    a.set_token_amount(&vault, before + 7 * SOL);
    let (va, vb) = (a.engine_view(&pool), b.engine_view(&pool));
    assert_eq!(vb.virtual_quote, 0);
    assert_eq!(va.virtual_quote, -7 * SOL as i64);
    assert_eq!(q_eff(&va), q_eff(&vb));
    for (buy, size) in [(true, SOL), (false, vb.base_reserve / 20), (true, 40 * SOL)] {
        let (x, y) = if buy {
            (
                check_buy(&mut a, &pool, size),
                check_buy(&mut b, &pool, size),
            )
        } else {
            (
                check_sell(&mut a, &pool, size),
                check_sell(&mut b, &pool, size),
            )
        };
        let (x, y) = (x.unwrap().as_swap(), y.unwrap().as_swap());
        assert_eq!((x.amount_out, x.fees_quote), (y.amount_out, y.fees_quote));
        assert_eq!(x.quote_after, y.quote_after + 7 * SOL);
    }
}

/// Dust: spends and sells so small their result rounds to nothing are
/// refused by both, and the smallest that fill agree.
#[test]
fn tiny_amounts_round_the_same_way() {
    let mut t = twin();
    for i in [ORDINARY, BOOSTED] {
        let pool = t.pool_address(i);
        let mut first_buy = None;
        for s in 0..=40u64 {
            if check_buy(&mut t, &pool, s).is_some() && first_buy.is_none() {
                first_buy = Some(s);
            }
        }
        assert!(first_buy.is_some(), "some dust buy fills");
        assert!(check_buy(&mut t, &pool, 0).is_none());
        assert!(check_buy(&mut t, &pool, 1).is_none());
        // Sells worth 0, 1, 2, ... lamports before fees, in half-lamport
        // steps: the program gives a seller nothing for dust worth nothing,
        // refuses a sale whose fees (each rounded up) exceed what it's
        // worth, and pays the rest.
        let v = t.engine_view(&pool);
        let per_lamport = v.base_reserve / q_eff(&v);
        let (mut nothing, mut refused, mut paid) = (0, 0, 0);
        for k in 0..=80u64 {
            let s = 1 + k * per_lamport / 2;
            match check_sell(&mut t, &pool, s) {
                Some(o) if o.as_swap().amount_out == 0 => nothing += 1,
                Some(_) => paid += 1,
                None => refused += 1,
            }
        }
        assert!(
            nothing > 0 && refused > 0 && paid > 0,
            "{nothing} {refused} {paid}"
        );
        assert!(check_sell(&mut t, &pool, 0).is_none());
    }
}

/// A nearly drained pool: almost no base left to buy, or almost no quote
/// left to pay a seller. Fills near the edge agree; what can't be filled
/// is refused by both.
#[test]
fn nearly_drained_pools() {
    let mut t = twin();
    for i in [ORDINARY, BOOSTED] {
        let pool = t.pool_address(i);
        let a = t.accounts(&pool);
        // Base nearly gone: each buy takes most of what's left.
        t.set_token_amount(&a.pool_base_token_account, 1_000_000);
        for s in [SOL, 100 * SOL, 10_000 * SOL, 10, 1_000_000] {
            check_buy(&mut t, &pool, s);
        }
        // Quote nearly gone, no virtual reserves: sells get little, and a
        // sell worth more than the vault is refused.
        let mut t = twin();
        t.set_fee_buckets(&pool, 0, 0);
        t.set_virtual_quote(&pool, 0);
        t.set_token_amount(&a.pool_quote_token_account, 50_000);
        let b = t.engine_view(&pool).base_reserve;
        for s in [b / 1_000, b / 10, b, 100 * b] {
            check_sell(&mut t, &pool, s).unwrap();
        }
        check_buy(&mut t, &pool, 1_000).unwrap();
        check_buy(&mut t, &pool, SOL).unwrap();
    }
}

/// A boosted pool prices on more quote than its vault holds. The largest
/// sell the program will pay, found by bisection against the program, is
/// the engine's largest too; one base unit more is refused by both.
#[test]
fn a_boosted_pool_pays_out_up_to_its_vault_and_no_more() {
    let mut t = twin();
    let pool = t.pool_address(BOOSTED);
    let a = t.accounts(&pool);
    t.set_fee_buckets(&pool, 0, 0);
    t.set_virtual_quote(&pool, 100 * SOL as i128);
    t.set_token_amount(&a.pool_quote_token_account, SOL);
    let v = t.engine_view(&pool);
    let probe = |t: &mut Twin, s: u64| -> bool {
        t.set_token_amount(&a.user_base_token_account, s);
        let filled = t.sell(&pool, s).is_ok();
        t.set_token_amount(&a.pool_quote_token_account, SOL);
        t.set_token_amount(&a.pool_base_token_account, v.base_reserve);
        filled
    };
    let (mut lo, mut hi) = (1u64, 10 * v.base_reserve);
    assert!(probe(&mut t, lo) && !probe(&mut t, hi));
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if probe(&mut t, mid) {
            lo = mid
        } else {
            hi = mid
        }
    }
    assert!(
        ours_sell(&v, lo).is_some(),
        "the engine refuses {lo}, the program's largest"
    );
    assert_eq!(ours_sell(&v, lo + 1), None, "the engine fills {}", lo + 1);
    // And both fills agree in full.
    check_sell(&mut t, &pool, lo).unwrap();
}

/// The program's `buy` (exact base out): the cost the engine's formula
/// gives, `ceil(Q·b / (B − b))` plus each fee rounded up.
#[test]
fn buy_exact_base_out_costs_what_the_formula_says() {
    let mut t = twin();
    for i in [ORDINARY, BOOSTED] {
        let pool = t.pool_address(i);
        for frac in [1_000_000u64, 10_000, 100, 7] {
            let v = t.engine_view(&pool);
            let base_out = v.base_reserve / frac;
            let o = t.buy(&pool, base_out, u64::MAX).unwrap();
            o.balances_agree().unwrap();
            let q = q_eff(&v) as u128;
            let raw = (q * base_out as u128).div_ceil(v.base_reserve as u128 - base_out as u128);
            let fee = |bps: u16| (raw * bps as u128).div_ceil(10_000);
            let (lp, pr, cr) = (fee(v.fees.lp), fee(v.fees.protocol), fee(v.fees.creator));
            assert_eq!(o.user_base_delta, base_out as i128);
            assert_eq!(o.event.quote_amount as u128, raw);
            assert_eq!(-o.user_quote_delta, (raw + lp + pr + cr) as i128);
            assert_eq!(o.quote_vault_delta, (raw + lp) as i128);
        }
    }
}

/// The check has no tolerance: the engine's result off by one unit in any
/// field fails against a real fill.
#[test]
fn a_planted_one_unit_difference_fails() {
    let mut t = twin();
    let pool = t.pool_address(BOOSTED);
    let v = t.engine_view(&pool);
    let ours = ours_buy(&v, SOL).unwrap();
    let o = check_buy(&mut t, &pool, SOL).unwrap();
    assert!(agree(&v, Some(ours), &o).is_ok());
    let plants: [fn(&mut Swap); 5] = [
        |s| s.amount_in -= 1,
        |s| s.amount_out += 1,
        |s| s.fees_quote -= 1,
        |s| s.base_after += 1,
        |s| s.quote_after -= 1,
    ];
    for plant in plants {
        let mut bad = ours;
        plant(&mut bad);
        assert!(agree(&v, Some(bad), &o).is_err(), "{bad:?} passed");
    }
    // So do wrong rates, and an engine that refuses a real fill.
    let mut wrong = v;
    wrong.fees.creator += 1;
    assert!(agree(&wrong, Some(ours), &o).is_err());
    assert!(agree(&v, None, &o).is_err());
}
