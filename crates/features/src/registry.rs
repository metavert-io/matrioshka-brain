//! The feature registry: what each feature means, what it reads and over what
//! window. Its content hash goes on every feature vector and dataset, so a
//! number can always be matched to the definition that produced it.

use std::sync::LazyLock;

use serde::Serialize;

/// Bumped whenever the computation changes in a way the definitions below do
/// not show (a bug fix, a different rounding), so the hash changes with it.
///
/// 2: a trade seen twice (stream, poll, backfill) counts once; an older
///    observation no longer replaces a newer CoinGecko price.
/// 3: `price_usd` takes whichever of the on-chain and CoinGecko prices is
///    newer by event time (after a vault-stream outage the chain price could
///    be hours stale); vault readings are ordered by slot (an older slot is
///    ignored); trade flow from vault deltas (`vault_*`, appended).
/// 4: market-wide features from the brain's `Regime` readings (`mkt_*`) and
///    the network's transaction rate (`net_tps`), appended.
pub const ENGINE_REVISION: u32 = 4;

/// Name of the feature set the registry describes.
pub const SET_NAME: &str = "core";

#[derive(Clone, Copy, Debug, Serialize)]
pub struct FeatureDef {
    pub name: &'static str,
    pub version: u16,
    /// Event kinds it reads.
    pub inputs: &'static [&'static str],
    /// Look-back window in seconds; 0 for a last value.
    pub window_s: u32,
    pub unit: &'static str,
    pub about: &'static str,
}

macro_rules! f {
    ($name:literal, $inputs:expr, $window:expr, $unit:literal, $about:literal) => {
        FeatureDef {
            name: $name,
            version: 1,
            inputs: $inputs,
            window_s: $window,
            unit: $unit,
            about: $about,
        }
    };
}

const PX: &[&str] = &["pool_reserves", "trade", "pool_stats"];
const TR: &[&str] = &["trade"];
const RS: &[&str] = &["pool_reserves", "price_ref", "pool_stats"];
const ST: &[&str] = &["pool_stats"];
const TK: &[&str] = &["token_info", "holders"];
const VF: &[&str] = &["pool_reserves", "gap"];
const RG: &[&str] = &["regime"];

/// The features, in vector order. Append only: a feature's position is its id.
pub static FEATURES: &[FeatureDef] = &[
    f!(
        "price_usd",
        &["pool_reserves", "price_ref", "trade", "pool_stats"],
        0,
        "usd",
        "Latest price: the on-chain spot from the vaults, unless CoinGecko's is more than 10 minutes newer by event time"
    ),
    f!(
        "ret_1m",
        PX,
        60,
        "log",
        "Log return over 1 minute, in the quote token (on-chain prices when both ends have one)"
    ),
    f!("ret_5m", PX, 300, "log", "Log return over 5 minutes"),
    f!("ret_15m", PX, 900, "log", "Log return over 15 minutes"),
    f!("ret_60m", PX, 3600, "log", "Log return over 60 minutes"),
    f!(
        "rvol_5m",
        PX,
        300,
        "log/sqrt(min)",
        "Realized volatility of 10-second returns over 5 minutes, per square-root minute"
    ),
    f!(
        "rvol_15m",
        PX,
        900,
        "log/sqrt(min)",
        "Realized volatility over 15 minutes"
    ),
    f!(
        "trades_pm_5m",
        TR,
        300,
        "1/min",
        "Trades per minute over 5 minutes (NaN until the pool has had a trade event)"
    ),
    f!(
        "volume_usd_pm_5m",
        TR,
        300,
        "usd/min",
        "Traded volume per minute over 5 minutes"
    ),
    f!(
        "volume_usd_pm_60m",
        TR,
        3600,
        "usd/min",
        "Traded volume per minute over 60 minutes"
    ),
    f!(
        "flow_imbalance_5m",
        TR,
        300,
        "ratio",
        "(buy - sell) / (buy + sell) volume over 5 minutes"
    ),
    f!(
        "unique_traders_5m",
        TR,
        300,
        "count",
        "Distinct trader addresses over 5 minutes"
    ),
    f!(
        "new_trader_share_5m",
        TR,
        300,
        "ratio",
        "Share of trades over 5 minutes by traders the brain had not seen in this pool before"
    ),
    f!(
        "quote_reserve_usd",
        RS,
        0,
        "usd",
        "Quote-side vault balance in USD (pool depth on one side)"
    ),
    f!(
        "reserve_change_5m",
        &["pool_reserves"],
        300,
        "log",
        "Log change in the quote-side vault over 5 minutes"
    ),
    f!(
        "impact_100_bps",
        RS,
        0,
        "bps",
        "Price impact of a $100 buy against the vaults (constant product, before fees)"
    ),
    f!(
        "impact_1k_bps",
        RS,
        0,
        "bps",
        "Price impact of a $1,000 buy"
    ),
    f!(
        "cg_vs_chain_bps",
        &["pool_reserves", "pool_stats"],
        0,
        "bps",
        "CoinGecko's price minus the on-chain spot price, as a log difference (lag and staleness)"
    ),
    f!(
        "chain_age_s",
        &["pool_reserves"],
        0,
        "s",
        "Seconds since the last on-chain vault reading"
    ),
    f!(
        "cg_m5_txns",
        ST,
        300,
        "count",
        "Transactions in the last 5 minutes, as CoinGecko reports"
    ),
    f!(
        "cg_m5_buy_share",
        ST,
        300,
        "ratio",
        "Buys / (buys + sells) in the last 5 minutes, as CoinGecko reports"
    ),
    f!(
        "cg_h1_volume_usd",
        ST,
        3600,
        "usd",
        "Volume in the last hour, as CoinGecko reports"
    ),
    f!(
        "cg_stats_age_s",
        ST,
        0,
        "s",
        "Seconds since the last CoinGecko pool statistics"
    ),
    f!(
        "top10_pct",
        TK,
        0,
        "pct",
        "Share of supply held by the top 10 holders"
    ),
    f!("holders", &["token_info"], 0, "count", "Holder count"),
    f!(
        "pool_age_h",
        &["instrument"],
        0,
        "h",
        "Hours since the pool was created"
    ),
    f!(
        "mint_authority",
        &["token_info"],
        0,
        "flag",
        "1 when the mint authority is still live"
    ),
    f!(
        "freeze_authority",
        &["token_info"],
        0,
        "flag",
        "1 when the freeze authority is still live"
    ),
    f!(
        "gt_score",
        &["token_info"],
        0,
        "score",
        "GeckoTerminal trust score"
    ),
    f!(
        "net_prio_fee_p90",
        &["network"],
        0,
        "micro-lamports/CU",
        "Solana priority fee, 90th percentile"
    ),
    // Trade flow read from consecutive vault readings (free with the vault
    // stream). Per slot, the change from the balances before the slot: quote
    // up with base down is a buy, quote down with base up a sell, both down
    // is liquidity removed, both up (liquidity added) is not flow. Swaps in
    // one slot net out. The first reading, and the first after a stream gap,
    // starts afresh; a reading from an older slot is ignored. NaN until two
    // readings of the pool have been compared.
    f!(
        "vault_net_flow_1m",
        VF,
        60,
        "quote",
        "Buys minus sells over 1 minute, in quote tokens, from the vault balances"
    ),
    f!(
        "vault_buy_share_5m",
        VF,
        300,
        "ratio",
        "Buys' share of the quote tokens swapped through the vaults over 5 minutes (NaN when none were)"
    ),
    f!(
        "vault_swaps_pm_1m",
        VF,
        60,
        "1/min",
        "Slots per minute over 1 minute in which the vaults moved like a swap (several swaps in one slot count once)"
    ),
    f!(
        "vault_liq_removed_1m",
        VF,
        60,
        "ratio",
        "Quote tokens withdrawn as liquidity (both vaults fell) over 1 minute, as a share of that plus the quote reserve now; near 1 is a drained pool"
    ),
    // The market as a whole: the same value in every pool's vector, from the
    // brain's latest `Regime` reading (about once a minute). NaN until the
    // first reading, and where the reading lacked the input.
    f!(
        "mkt_sol_ret_1h",
        RG,
        3600,
        "log",
        "Log return of SOL's USD reference price over the last hour"
    ),
    f!(
        "mkt_sol_ret_24h",
        RG,
        86400,
        "log",
        "Log return of SOL's USD reference price over the last 24 hours"
    ),
    f!(
        "mkt_new_pools_1h",
        RG,
        3600,
        "count",
        "Pools created in the last hour among those the brain has discovered"
    ),
    f!(
        "mkt_rising_share_1h",
        RG,
        3600,
        "ratio",
        "Share of tracked long-tail pools (the traded token is not SOL or a stablecoin) with a positive 60-minute return"
    ),
    f!(
        "mkt_longtail_volume_usd_1h",
        RG,
        3600,
        "usd",
        "Traded volume over the last hour summed over tracked long-tail pools (from the trades the brain saw, else CoinGecko's last-hour figure)"
    ),
    f!(
        "mkt_regime_age_s",
        RG,
        0,
        "s",
        "Seconds since the latest market-wide reading became available"
    ),
    f!(
        "net_tps",
        &["network"],
        0,
        "tx/s",
        "Solana transactions per second, recent average"
    ),
];

pub const N: usize = 41;
const _: () = assert!(N == 41);

/// Index of a feature by name.
pub fn index_of(name: &str) -> Option<usize> {
    FEATURES.iter().position(|f| f.name == name)
}

#[derive(Serialize)]
struct Hashed<'a> {
    set: &'a str,
    revision: u32,
    bucket_s: i64,
    features: &'a [FeatureDef],
}

/// blake3 of the registry's canonical JSON.
pub static HASH: LazyLock<[u8; 32]> = LazyLock::new(|| {
    let j = serde_json::to_vec(&Hashed {
        set: SET_NAME,
        revision: ENGINE_REVISION,
        bucket_s: crate::BUCKET_US / 1_000_000,
        features: FEATURES,
    })
    .expect("registry serializes");
    *blake3::hash(&j).as_bytes()
});

pub fn hash_hex() -> String {
    mb_contracts::hex32::encode(&HASH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_consistent() {
        assert_eq!(FEATURES.len(), N);
        let mut names: Vec<_> = FEATURES.iter().map(|f| f.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), N, "feature names must be unique");
        assert_eq!(index_of("ret_5m"), Some(2));
        assert_eq!(index_of("net_prio_fee_p90"), Some(29));
        assert_eq!(index_of("vault_net_flow_1m"), Some(30));
        assert_eq!(index_of("vault_liq_removed_1m"), Some(33));
        assert_eq!(index_of("mkt_sol_ret_1h"), Some(34));
        assert_eq!(index_of("net_tps"), Some(40));
        assert_eq!(hash_hex().len(), 64);
    }
}
