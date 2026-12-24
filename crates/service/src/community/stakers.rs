//! `GET /api/community/stakers` (public): every wallet with an open stake in
//! the edition's pools, read live from the chain, so holders can see who
//! holds the vote. Votes themselves stay private: this shows stakes and
//! weight, never what a wallet voted for.
//!
//! One read is one `getProgramAccounts` per verified pool (the snapshot's
//! own read, see `stakes`), reused for [`TTL`] and made by one request at a
//! time. If the chain can't be read, the last good read is served, marked
//! `stale`, for up to [`STALE_OK`]; after that the route answers 503 in
//! plain words.
//!
//! Per wallet: what it has staked in each pool (`staked` counts toward the
//! vote, `unstaking` doesn't), its weight if a round opened now (amount ×
//! the pool's tier weight, the snapshot's rule 2) and its share of the
//! total, and, while a round is open, its weight in that round's snapshot
//! and whether that reaches the minimum stake to vote. Excluded wallets
//! (the treasury, the operator's) are listed with their stakes, labelled,
//! and weigh nothing. `concentration` is the share of the total weight the
//! heaviest [`TOP`] wallets hold.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use chrono::{DateTime, TimeZone, Utc};
use mb_store::community as store;
use serde_json::{Value, json};

use super::stakes::{self, StakeEntry};
use super::{Community, Params};
use crate::{Service, settings};

/// How long one read of the chain is reused.
pub const TTL: Duration = Duration::from_secs(120);
/// How long the last good read is served when the chain can't be read.
pub const STALE_OK: Duration = Duration::from_secs(30 * 60);
/// The heaviest wallets `concentration` sums.
pub const TOP: usize = 5;

/// One read of the chain: each verified pool's open entries.
#[derive(Clone, Debug)]
pub struct Read {
    pub at: DateTime<Utc>,
    pub slot: u64,
    pub decimals: u8,
    pub pools: Vec<PoolRead>,
}

#[derive(Clone, Debug)]
pub struct PoolRead {
    pub days: u32,
    pub address: String,
    pub unstake_period_s: u64,
    pub entries: Vec<StakeEntry>,
}

/// The open round as the table needs it.
pub struct RoundView {
    pub id: i64,
    pub snapshot_at: Option<DateTime<Utc>>,
    pub min_stake: f64,
    pub weights: HashMap<String, f64>,
}

impl Community {
    /// The stakes, from a read at most [`TTL`] old; `true` when the chain
    /// couldn't be read and an older read (within [`STALE_OK`]) is served.
    pub async fn stake_read(&self) -> anyhow::Result<(Read, bool)> {
        if let Some(r) = self.cached_read(TTL) {
            return Ok((r, false));
        }
        let _one = self.stakers_lock.lock().await;
        if let Some(r) = self.cached_read(TTL) {
            return Ok((r, false));
        }
        match self.read_stakes().await {
            Ok(r) => {
                *self.stakers_cache.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some((Instant::now(), r.clone()));
                Ok((r, false))
            }
            Err(e) => {
                tracing::warn!(error = %e, "community: reading the stakers failed");
                match self.cached_read(STALE_OK) {
                    Some(r) => Ok((r, true)),
                    None => Err(e),
                }
            }
        }
    }

    fn cached_read(&self, within: Duration) -> Option<Read> {
        self.stakers_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|(at, _)| at.elapsed() < within)
            .map(|(_, r)| r.clone())
    }

    async fn read_stakes(&self) -> anyhow::Result<Read> {
        let info = self.pools().await?;
        let mut slot = 0u64;
        let mut pools = vec![];
        for p in info.pools.iter().filter(|p| p.ok) {
            let (entries, _, reply) = self.entries(&p.address, None, stakes::QUICK).await?;
            if let Some(s) = reply.result["context"]["slot"].as_u64() {
                slot = if slot == 0 { s } else { slot.min(s) };
            }
            pools.push(PoolRead {
                days: p.days,
                address: p.address.clone(),
                unstake_period_s: p.unstake_period_s.unwrap_or(p.days as u64 * 86_400),
                entries: entries.into_iter().filter(|e| e.closed_ts == 0).collect(),
            });
        }
        Ok(Read {
            at: self.now(),
            slot: if slot == 0 { info.slot } else { slot },
            decimals: info.decimals,
            pools,
        })
    }
}

/// The route's answer (`mb-community-stakers/1`).
pub async fn stakers(svc: &Service, c: &Community) -> anyhow::Result<Value> {
    let (read, stale) = c.stake_read().await?;
    let pg = &svc.store.pg;
    let current = Params::from_settings(&settings::load(pg).await?);
    let round = match store::open(pg).await? {
        Some(r) => {
            let snap = store::snapshot(pg, r.id).await?;
            let weights = store::weights(pg, r.id)
                .await?
                .into_iter()
                .map(|w| (w.wallet, w.weight))
                .collect();
            Some(RoundView {
                id: r.id,
                snapshot_at: snap.map(|s| s.at),
                min_stake: Params::from_round(&r.settings).min_stake,
                weights,
            })
        }
        None => None,
    };
    let excluded: Vec<(String, &'static str)> = c
        .cfg
        .exclude
        .iter()
        .map(|e| (e.wallet.clone(), e.reason))
        .collect();
    Ok(summarize(
        &read,
        &current,
        &excluded,
        c.now().timestamp(),
        round.as_ref(),
        stale,
    ))
}

#[derive(Default)]
struct Wallet {
    /// days → (staked, unstaking), whole tokens.
    pools: BTreeMap<u32, (f64, f64)>,
    weight: f64,
    next_unlock: Option<i64>,
}

/// The table from one read (pure, so the rules are tested without a chain).
pub fn summarize(
    read: &Read,
    params: &Params,
    excluded: &[(String, &'static str)],
    now: i64,
    round: Option<&RoundView>,
    stale: bool,
) -> Value {
    let label = |w: &str| excluded.iter().find(|(x, _)| x == w).map(|(_, r)| *r);
    let mut by: BTreeMap<String, Wallet> = BTreeMap::new();
    let mut pool_rows = vec![];
    for p in &read.pools {
        let tier = params.tier_weight(p.days);
        let (mut staked, mut unstaking) = (0.0, 0.0);
        let mut wallets = std::collections::BTreeSet::new();
        for e in &p.entries {
            let amount = stakes::whole(e.amount, read.decimals);
            let w = by.entry(e.authority.clone()).or_default();
            let slot = w.pools.entry(p.days).or_default();
            if e.unstake_ts != 0 {
                slot.1 += amount;
                unstaking += amount;
                let at = e
                    .unstake_ts
                    .saturating_add(p.unstake_period_s)
                    .min(i64::MAX as u64) as i64;
                w.next_unlock = Some(w.next_unlock.map_or(at, |x| x.min(at)));
            } else {
                slot.0 += amount;
                staked += amount;
            }
            if stakes::counts(e, now) && label(&e.authority).is_none() && tier > 0.0 {
                w.weight += amount * tier;
            }
            wallets.insert(e.authority.clone());
        }
        pool_rows.push(json!({
            "days": p.days,
            "address": p.address,
            "weight": tier,
            "staked": staked,
            "unstaking": unstaking,
            "stakers": wallets.len(),
        }));
    }
    let total = super::total(by.values().map(|w| w.weight));
    let mut rows: Vec<(String, Wallet)> = by.into_iter().collect();
    rows.sort_by(|(a, x), (b, y)| {
        let held = |w: &Wallet| w.pools.values().map(|(s, u)| s + u).sum::<f64>();
        y.weight
            .total_cmp(&x.weight)
            .then(held(y).total_cmp(&held(x)))
            .then(a.cmp(b))
    });
    let weights: Vec<f64> = rows
        .iter()
        .map(|(_, w)| w.weight)
        .filter(|w| *w > 0.0)
        .collect();
    let top = weights.len().min(TOP);
    let top_share = if total > 0.0 {
        weights.iter().take(top).sum::<f64>() / total
    } else {
        0.0
    };
    let wallets: Vec<Value> = rows
        .iter()
        .map(|(wallet, w)| {
            let in_round = round.and_then(|r| r.weights.get(wallet).copied());
            json!({
                "wallet": wallet,
                "pools": w.pools.iter().map(|(d, (s, u))| json!({"days": d, "staked": s, "unstaking": u})).collect::<Vec<_>>(),
                "staked": w.pools.values().map(|(s, _)| s).sum::<f64>(),
                "unstaking": w.pools.values().map(|(_, u)| u).sum::<f64>(),
                "next_unlock": w.next_unlock.and_then(|t| Utc.timestamp_opt(t, 0).single()),
                "weight": w.weight,
                "share": if total > 0.0 { w.weight / total } else { 0.0 },
                "excluded": label(wallet),
                "round_weight": in_round,
                "can_vote": round.map(|r| in_round.is_some_and(|x| x > 0.0 && x >= r.min_stake)),
            })
        })
        .collect();
    json!({
        "format": "mb-community-stakers/1",
        "at": read.at,
        "slot": read.slot,
        "stale": stale,
        "pools": pool_rows,
        "totals": {
            "stakers": rows.len(),
            "counted": weights.len(),
            "staked": rows.iter().map(|(_, w)| w.pools.values().map(|(s, _)| s).sum::<f64>()).sum::<f64>(),
            "unstaking": rows.iter().map(|(_, w)| w.pools.values().map(|(_, u)| u).sum::<f64>()).sum::<f64>(),
            "weight": total,
        },
        "concentration": {"top": top, "share": top_share},
        "round": round.map(|r| json!({
            "id": r.id,
            "snapshot_at": r.snapshot_at,
            "min_stake": r.min_stake,
        })),
        "wallets": wallets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    const A: &str = "4xMx2123swHp1j9qHff14rVQBwKQdJ2YsGP47daq4pUv";
    const B: &str = "rGkFyGP1xoq1jLMJCN3NPGHCWCLD9XY5FsbkphQGKhe";
    const C: &str = "HzHAhiwWvmr8S2i5TgcafWDdGs5acntiuw7r2WZnXJFU";
    const T: &str = "EcnybQ2agVFbkcTebjseKespqrNB1zBTSfZMaohZUzr8";
    const NOW: i64 = 1_800_000_000;

    fn e(authority: &str, tokens: u64, created: u64, unstake: u64) -> StakeEntry {
        StakeEntry {
            address: format!("{authority}-{tokens}-{created}"),
            nonce: 0,
            stake_pool: String::new(),
            authority: authority.into(),
            amount: tokens * 1_000_000,
            duration: 1,
            created_ts: created,
            closed_ts: 0,
            unstake_ts: unstake,
        }
    }

    fn read(p7: Vec<StakeEntry>, p90: Vec<StakeEntry>) -> Read {
        let pool = |days: u32, entries| PoolRead {
            days,
            address: format!("pool{days}"),
            unstake_period_s: days as u64 * 86_400,
            entries,
        };
        Read {
            at: Utc.timestamp_opt(NOW, 0).unwrap(),
            slot: 42,
            decimals: 6,
            pools: vec![pool(7, p7), pool(90, p90)],
        }
    }

    #[test]
    fn wallets_weigh_by_tier_and_unstaking_and_the_treasury_count_for_nothing() {
        let p = Params::from_settings(&Settings::defaults());
        let r = read(
            vec![
                e(A, 100_000, 1, 0),
                e(B, 50_000, 1, 0),
                e(B, 30_000, 1, NOW as u64 - 10),
                e(T, 500, 1, 5),
            ],
            vec![e(A, 200_000, 1, 0), e(C, 10_000, NOW as u64 + 5, 0)],
        );
        let ex = vec![(T.to_string(), "treasury")];
        let v = summarize(&r, &p, &ex, NOW, None, false);
        let ws = v["wallets"].as_array().unwrap();
        // A: 100k × 1 + 200k × 2 = 500k; B: 50k × 1 (30k unstaking doesn't
        // count); C staked after now (counts at the next snapshot, not now).
        assert_eq!(ws[0]["wallet"], A);
        assert_eq!(ws[0]["weight"], 500_000.0);
        assert_eq!(ws[1]["wallet"], B);
        assert_eq!(ws[1]["weight"], 50_000.0);
        assert_eq!(ws[1]["staked"], 50_000.0);
        assert_eq!(ws[1]["unstaking"], 30_000.0);
        assert_eq!(
            ws[1]["next_unlock"],
            json!(Utc.timestamp_opt(NOW - 10 + 7 * 86_400, 0).unwrap())
        );
        // C holds more than the treasury, so it sorts first among the
        // weightless; the treasury is labelled and weighs nothing.
        assert_eq!(ws[2]["wallet"], C);
        assert_eq!(ws[2]["weight"], 0.0);
        assert_eq!(ws[3]["wallet"], T);
        assert_eq!(ws[3]["excluded"], "treasury");
        assert_eq!(ws[3]["weight"], 0.0);
        assert_eq!(ws[3]["unstaking"], 500.0);
        assert_eq!(v["totals"]["weight"], 550_000.0);
        assert_eq!(v["totals"]["stakers"], 4);
        assert_eq!(v["totals"]["counted"], 2);
        let share = ws[0]["share"].as_f64().unwrap();
        assert!((share - 500.0 / 550.0).abs() < 1e-12);
        assert_eq!(v["concentration"]["top"], 2);
        assert_eq!(v["concentration"]["share"], 1.0);
        assert_eq!(v["pools"][0]["staked"], 150_000.0);
        assert_eq!(v["pools"][0]["unstaking"], 30_500.0);
        assert_eq!(v["pools"][0]["stakers"], 3);
        assert_eq!(v["pools"][1]["weight"], 2.0);
        // No round open: nothing about voting this round.
        assert_eq!(ws[0]["can_vote"], Value::Null);
        assert_eq!(v["round"], Value::Null);
    }

    #[test]
    fn the_round_snapshot_decides_who_can_vote_now() {
        let p = Params::from_settings(&Settings::defaults());
        let r = read(vec![e(A, 100_000, 1, 0), e(B, 99_999, 1, 0)], vec![]);
        let round = RoundView {
            id: 7,
            snapshot_at: Utc.timestamp_opt(NOW - 60, 0).single(),
            min_stake: 100_000.0,
            weights: [(A.to_string(), 100_000.0), (B.to_string(), 99_999.0)].into(),
        };
        let v = summarize(&r, &p, &[], NOW, Some(&round), true);
        assert_eq!(v["stale"], true);
        assert_eq!(v["round"]["id"], 7);
        let ws = v["wallets"].as_array().unwrap();
        assert_eq!(
            (ws[0]["wallet"].as_str(), ws[0]["can_vote"].as_bool()),
            (Some(A), Some(true))
        );
        assert_eq!(
            (ws[1]["wallet"].as_str(), ws[1]["can_vote"].as_bool()),
            (Some(B), Some(false))
        );
        assert_eq!(ws[1]["round_weight"], 99_999.0);
    }

    #[test]
    fn the_top_five_share_and_an_empty_chain() {
        let p = Params::from_settings(&Settings::defaults());
        let many: Vec<StakeEntry> = (0..7u8)
            .map(|i| {
                let w = bs58::encode([i + 1; 32]).into_string();
                e(&w, 10_000 * (i as u64 + 1), 1, 0)
            })
            .collect();
        let v = summarize(&read(many, vec![]), &p, &[], NOW, None, false);
        // 70k+60k+50k+40k+30k of 280k.
        assert_eq!(v["concentration"]["top"], 5);
        let s = v["concentration"]["share"].as_f64().unwrap();
        assert!((s - 250.0 / 280.0).abs() < 1e-12);

        let v = summarize(&read(vec![], vec![]), &p, &[], NOW, None, false);
        assert_eq!(v["wallets"], json!([]));
        assert_eq!(v["concentration"], json!({"top": 0, "share": 0.0}));
        assert_eq!(v["totals"]["weight"], 0.0);
    }
}
