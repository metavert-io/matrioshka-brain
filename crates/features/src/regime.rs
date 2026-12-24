//! The arithmetic behind a market-wide `Regime` reading, kept pure so it can
//! be tested and recomputed from replayed vectors. The brain gathers the
//! inputs (one boundary's pool vectors, SOL reference prices, the count of
//! new pools) and records the result as an event; the feature engine only
//! reads that event (`mkt_*` features), so live, replay and the engine agree.

use mb_contracts::Regime;
use mb_types::InstrumentId;

use crate::FeatureVector;
use crate::registry::index_of;

/// Figures over one boundary's pool vectors: the share of long-tail pools
/// with a positive 60-minute return, and their summed hourly volume.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PoolFigures {
    pub rising_share_1h: Option<f64>,
    pub longtail_volume_usd_1h: Option<f64>,
    /// Long-tail pools in the boundary's vectors.
    pub pools: u32,
}

/// Takes the vectors of one boundary and a test of whether a pool is long
/// tail (the traded token isn't SOL or a stablecoin). A pool counts toward
/// the share only when its 60-minute return is known, and toward the volume
/// only when its volume is: from the trades the brain saw over the hour, or
/// else CoinGecko's own last-hour figure (most hot pools are read from their
/// vaults, not their trades).
pub fn pool_figures(
    vectors: &[FeatureVector],
    is_longtail: impl Fn(InstrumentId) -> bool,
) -> PoolFigures {
    let ret = index_of("ret_60m").expect("ret_60m");
    let vol = index_of("volume_usd_pm_60m").expect("volume_usd_pm_60m");
    let cg_vol = index_of("cg_h1_volume_usd").expect("cg_h1_volume_usd");
    let (mut pools, mut with_ret, mut rising) = (0u32, 0u32, 0u32);
    let (mut with_vol, mut volume) = (0u32, 0.0f64);
    for v in vectors.iter().filter(|v| is_longtail(v.instrument)) {
        pools += 1;
        let r = v.values[ret];
        if r.is_finite() {
            with_ret += 1;
            if r > 0.0 {
                rising += 1;
            }
        }
        // Per minute over the hour → the hour's total.
        let x = v.values[vol] * 60.0;
        let x = if x.is_finite() { x } else { v.values[cg_vol] };
        if x.is_finite() {
            with_vol += 1;
            volume += x;
        }
    }
    PoolFigures {
        rising_share_1h: (with_ret > 0).then_some(rising as f64 / with_ret as f64),
        longtail_volume_usd_1h: (with_vol > 0).then_some(volume),
        pools,
    }
}

/// Log return from `then` to `now`; `None` unless both are positive prices.
pub fn log_return(now: Option<f64>, then: Option<f64>) -> Option<f64> {
    match (now, then) {
        (Some(a), Some(b)) if a.is_finite() && b.is_finite() && a > 0.0 && b > 0.0 => {
            Some((a / b).ln())
        }
        _ => None,
    }
}

/// SOL prices at the boundary, an hour before and a day before (each the
/// latest reference price then, as known at the boundary).
#[derive(Clone, Copy, Debug, Default)]
pub struct SolPrices {
    pub now: Option<f64>,
    pub hour_ago: Option<f64>,
    pub day_ago: Option<f64>,
}

/// The reading the brain records.
pub fn reading(pools: PoolFigures, sol: SolPrices, new_pools_1h: Option<u32>) -> Regime {
    Regime {
        sol_ret_1h: log_return(sol.now, sol.hour_ago),
        sol_ret_24h: log_return(sol.now, sol.day_ago),
        new_pools_1h,
        rising_share_1h: pools.rising_share_1h,
        longtail_volume_usd_1h: pools.longtail_volume_usd_1h,
        pools: pools.pools,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::N;

    fn vec_with(id: u32, ret60: f64, vol_pm: f64) -> FeatureVector {
        let mut values = [f64::NAN; N];
        values[index_of("ret_60m").unwrap()] = ret60;
        values[index_of("volume_usd_pm_60m").unwrap()] = vol_pm;
        values[index_of("cg_h1_volume_usd").unwrap()] = f64::NAN;
        FeatureVector {
            at: 0,
            instrument: InstrumentId(id),
            values,
        }
    }

    #[test]
    fn pool_figures_count_long_tail_pools_only() {
        let vs = vec![
            vec_with(1, 0.05, 100.0),
            vec_with(2, -0.02, 50.0),
            vec_with(3, 0.01, f64::NAN), // no volume at all
            vec_with(4, f64::NAN, 10.0), // no return yet
            vec_with(9, 0.5, 1e6),       // SOL/USDC: not long tail
        ];
        let f = pool_figures(&vs, |id| id.0 != 9);
        assert_eq!(f.pools, 4);
        // Returns known for 1, 2, 3: two of them rose.
        assert_eq!(f.rising_share_1h, Some(2.0 / 3.0));
        // Volume known for 1, 2, 4: (100 + 50 + 10) per minute over an hour.
        assert_eq!(f.longtail_volume_usd_1h, Some(160.0 * 60.0));

        // Without trades, CoinGecko's last-hour volume stands in; trades win
        // when both are known.
        let mut a = vec_with(5, 0.1, f64::NAN);
        a.values[index_of("cg_h1_volume_usd").unwrap()] = 7_000.0;
        let mut b = vec_with(6, 0.1, 10.0);
        b.values[index_of("cg_h1_volume_usd").unwrap()] = 1e9;
        let f = pool_figures(&[a, b], |_| true);
        assert_eq!(f.longtail_volume_usd_1h, Some(7_000.0 + 600.0));
    }

    #[test]
    fn pool_figures_are_none_without_inputs() {
        let f = pool_figures(&[vec_with(1, f64::NAN, f64::NAN)], |_| true);
        assert_eq!(f.pools, 1);
        assert_eq!(f.rising_share_1h, None);
        assert_eq!(f.longtail_volume_usd_1h, None);
        assert_eq!(pool_figures(&[], |_| true), PoolFigures::default());
    }

    #[test]
    fn log_returns_need_two_positive_prices() {
        assert_eq!(log_return(Some(2.0), Some(1.0)), Some(2f64.ln()));
        assert_eq!(log_return(Some(2.0), None), None);
        assert_eq!(log_return(None, Some(2.0)), None);
        assert_eq!(log_return(Some(2.0), Some(0.0)), None);
        assert_eq!(log_return(Some(f64::NAN), Some(1.0)), None);
    }

    #[test]
    fn reading_combines_the_parts() {
        let r = reading(
            PoolFigures {
                rising_share_1h: Some(0.25),
                longtail_volume_usd_1h: Some(5e5),
                pools: 8,
            },
            SolPrices {
                now: Some(110.0),
                hour_ago: Some(100.0),
                day_ago: None,
            },
            Some(12),
        );
        assert_eq!(r.sol_ret_1h, Some((1.1f64).ln()));
        assert_eq!(r.sol_ret_24h, None);
        assert_eq!(r.new_pools_1h, Some(12));
        assert_eq!(r.rising_share_1h, Some(0.25));
        assert_eq!(r.pools, 8);
    }
}
