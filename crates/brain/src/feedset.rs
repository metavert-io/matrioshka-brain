//! Which pools the chain feed watches (decision C7): every hot PumpSwap pool,
//! as before, plus each hot token's next best PumpSwap pools against SOL, up
//! to `per_token` pools a token, ranked by CoinGecko depth and volume. The
//! extra pools stop where the Helius budget would: each pool is two vault
//! accounts, and an account costs about `credits_per_account_day` a day.
//!
//! The engine's own feed and the brain's stand-by stream both watch this set.

use std::collections::HashMap;

use mb_types::known;

use crate::registry::PoolInfo;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// PumpSwap pools watched per hot token (C7: 2).
    pub per_token: usize,
    /// Most pools the feed may watch for the budget; hot pools are always
    /// watched, so only extra pools are held back. None: no cap.
    pub max_pools: Option<usize>,
}

impl Default for Limits {
    /// One pool a token, no cap: the hot pools only.
    fn default() -> Self {
        Limits {
            per_token: 1,
            max_pools: None,
        }
    }
}

/// Accounts per watched pool (its two vaults).
pub const ACCOUNTS_PER_POOL: f64 = 2.0;

impl Limits {
    /// The limits for a daily Helius budget at a cost per account and day.
    pub fn for_budget(per_token: usize, daily_credits: f64, credits_per_account_day: f64) -> Self {
        let per_pool = ACCOUNTS_PER_POOL * credits_per_account_day.max(f64::MIN_POSITIVE);
        Limits {
            per_token: per_token.max(1),
            max_pools: Some((daily_credits.max(0.0) / per_pool).floor() as usize),
        }
    }
}

/// Estimated Helius credits a day for watching `pools` pools.
pub fn daily_credits(pools: usize, credits_per_account_day: f64) -> f64 {
    pools as f64 * ACCOUNTS_PER_POOL * credits_per_account_day
}

/// How a token's pools rank for the feed: depth and 24 h volume (USD), on
/// log scales so neither swamps the other.
pub fn rank_score(p: &PoolInfo) -> f64 {
    (1.0 + p.reserve_usd.unwrap_or(0.0).max(0.0)).ln()
        + (1.0 + p.volume_h24_usd.unwrap_or(0.0).max(0.0)).ln()
}

fn tradeable(p: &PoolInfo) -> bool {
    p.dex == "pumpswap" && p.quote_mint == known::WSOL.to_string()
}

fn token(p: &PoolInfo) -> &str {
    if p.base_mint == known::WSOL.to_string() {
        &p.quote_mint
    } else {
        &p.base_mint
    }
}

/// The feed set: `hot` (in priority order) PumpSwap pools first, then, round
/// by round, each hot token's best remaining PumpSwap/SOL pool from `all`
/// until it has `per_token` or the cap is reached. Deterministic.
pub fn choose<'a>(hot: &[&'a PoolInfo], all: &[&'a PoolInfo], limits: Limits) -> Vec<&'a PoolInfo> {
    let mut out: Vec<&PoolInfo> = hot
        .iter()
        .copied()
        .filter(|p| p.dex == "pumpswap")
        .collect();
    let mut per: HashMap<&str, usize> = HashMap::new();
    let mut tokens: Vec<&str> = vec![];
    for p in &out {
        let t = token(p);
        if !per.contains_key(t) {
            tokens.push(t);
        }
        *per.entry(t).or_default() += 1;
    }
    // Each hot token's other tradeable pools, best first.
    let mut others: HashMap<&str, Vec<&PoolInfo>> = HashMap::new();
    for p in all {
        if tradeable(p) && per.contains_key(token(p)) && !out.iter().any(|o| o.id == p.id) {
            others.entry(token(p)).or_default().push(p);
        }
    }
    for v in others.values_mut() {
        v.sort_by(|a, b| {
            rank_score(b)
                .total_cmp(&rank_score(a))
                .then_with(|| a.address.cmp(&b.address))
        });
        v.reverse(); // pop() takes the best
    }
    let room = |n: usize| limits.max_pools.is_none_or(|m| n < m);
    for _round in 1..limits.per_token {
        let mut added = false;
        for t in &tokens {
            if !room(out.len()) {
                return out;
            }
            if per[t] >= limits.per_token {
                continue;
            }
            if let Some(p) = others.get_mut(t).and_then(|v| v.pop()) {
                out.push(p);
                *per.get_mut(t).unwrap() += 1;
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_types::InstrumentId;

    fn pool(
        id: u32,
        token: &str,
        dex: &str,
        quote: &str,
        reserve: f64,
        vol: f64,
        hot: bool,
    ) -> PoolInfo {
        PoolInfo {
            id: InstrumentId(id),
            address: format!("pool{id}"),
            dex: dex.into(),
            symbol: token.into(),
            base_mint: token.into(),
            quote_mint: quote.into(),
            base_decimals: Some(6),
            quote_decimals: Some(9),
            tier: if hot { "hot" } else { "cold" }.into(),
            base_vault: None,
            quote_vault: None,
            tx_h1: 0,
            created_at: None,
            reserve_usd: Some(reserve),
            volume_h24_usd: Some(vol),
        }
    }

    fn sol() -> String {
        known::WSOL.to_string()
    }

    fn ids(v: &[&PoolInfo]) -> Vec<u32> {
        v.iter().map(|p| p.id.0).collect()
    }

    /// Token A: hot pool 1, PumpSwap/SOL pools 2 (deep) and 3 (shallow), a
    /// Raydium pool 4 and a PumpSwap/USDC pool 5. Token B: hot pool 10 and
    /// PumpSwap/SOL pool 11. Token C has no hot pool: pool 20.
    fn market() -> Vec<PoolInfo> {
        let s = sol();
        let usdc = known::USDC.to_string();
        vec![
            pool(1, "A", "pumpswap", &s, 50_000.0, 100_000.0, true),
            pool(2, "A", "pumpswap", &s, 80_000.0, 300_000.0, false),
            pool(3, "A", "pumpswap", &s, 5_000.0, 1_000.0, false),
            pool(4, "A", "raydium", &s, 900_000.0, 900_000.0, false),
            pool(5, "A", "pumpswap", &usdc, 900_000.0, 900_000.0, false),
            pool(10, "B", "pumpswap", &s, 20_000.0, 10_000.0, true),
            pool(11, "B", "pumpswap", &s, 1_000.0, 500.0, false),
            pool(20, "C", "pumpswap", &s, 1e6, 1e6, false),
        ]
    }

    fn plan(m: &[PoolInfo], limits: Limits) -> Vec<u32> {
        let hot: Vec<&PoolInfo> = m.iter().filter(|p| p.tier == "hot").collect();
        let all: Vec<&PoolInfo> = m.iter().collect();
        ids(&choose(&hot, &all, limits))
    }

    #[test]
    fn one_pool_a_token_is_the_hot_set() {
        assert_eq!(plan(&market(), Limits::default()), vec![1, 10]);
    }

    #[test]
    fn two_pools_a_token_adds_each_tokens_best_pumpswap_sol_pool() {
        let l = Limits {
            per_token: 2,
            max_pools: None,
        };
        // A gets its deepest, busiest PumpSwap/SOL pool (2, not Raydium's 4
        // or the USDC pool 5); B gets 11; C, not hot, gets nothing.
        assert_eq!(plan(&market(), l), vec![1, 10, 2, 11]);
        let l3 = Limits {
            per_token: 3,
            max_pools: None,
        };
        assert_eq!(plan(&market(), l3), vec![1, 10, 2, 11, 3]);
    }

    #[test]
    fn the_cap_holds_back_extra_pools_but_never_hot_ones() {
        let l = Limits {
            per_token: 3,
            max_pools: Some(3),
        };
        assert_eq!(plan(&market(), l), vec![1, 10, 2]);
        let l = Limits {
            per_token: 3,
            max_pools: Some(1),
        };
        assert_eq!(plan(&market(), l), vec![1, 10], "hot pools stay watched");
    }

    /// The feed plan stays inside the Helius budget as K (pools per hot
    /// token) changes, for a market of many tokens with many pools each.
    #[test]
    fn the_feed_stays_inside_the_helius_budget_as_k_changes() {
        let s = sol();
        let mut m = vec![];
        let mut id = 0;
        for t in 0..30 {
            for j in 0..6 {
                id += 1;
                m.push(pool(
                    id,
                    &format!("T{t}"),
                    "pumpswap",
                    &s,
                    1_000.0 * (j + 1) as f64,
                    500.0 * (6 - j) as f64,
                    j == 0 && t < 20,
                ));
            }
        }
        let (budget, per_account) = (80_000.0, 2_000.0);
        for k in 1..=6 {
            let l = Limits::for_budget(k, budget, per_account);
            let p = plan(&m, l);
            assert!(p.len() >= 20, "every hot pool is watched (K={k})");
            assert!(
                daily_credits(p.len(), per_account) <= budget,
                "K={k}: {} pools cost {} > {budget}",
                p.len(),
                daily_credits(p.len(), per_account)
            );
            // A larger budget lets more of them in, up to 20 tokens × K.
            let roomy = plan(&m, Limits::for_budget(k, 1e9, per_account));
            assert_eq!(roomy.len(), 20 * k);
        }
        // At the default budget (80k credits, 2k an account a day) the feed
        // holds 20 pools: the 20 hot ones, whatever K is.
        assert_eq!(
            Limits::for_budget(2, budget, per_account).max_pools,
            Some(20)
        );
    }
}
