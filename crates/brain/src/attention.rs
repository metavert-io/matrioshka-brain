//! The attention allocator: which pools are hot, meaning they get System 1's
//! own Solana vault stream (two accounts each, under the Helius budget) and
//! the CoinGecko trade stream. It replaces Phase 1's fixed rule ("the
//! busiest PumpSwap/SOL pools").
//!
//! - Pools an active policy trades are always hot, cap or not: a policy
//!   must never trade blind.
//! - Other pools compete for the remaining slots on a score: activity and
//!   depth, a bonus for passing the screen, for an agent researching the pool
//!   (a live agenda lease), for being new, and for being hot already
//!   (hysteresis, so pools don't flap between refreshes).
//! - A pool that failed its latest screen is never hot unless a policy holds
//!   it; one not screened yet may be, without the bonus.

use std::collections::{HashMap, HashSet};

/// Score bonus for a pool already hot, so a challenger must clearly beat it.
pub const HYSTERESIS: f64 = 0.5;

#[derive(Clone, Debug, Default)]
pub struct Cand {
    pub address: String,
    /// PumpSwap against SOL, so System 1 can trade it.
    pub tradeable: bool,
    pub reserve_usd: f64,
    pub tx_h1: f64,
    pub age_h: f64,
    /// The latest screen verdict, if screened.
    pub screen: Option<bool>,
    /// An active policy trades it.
    pub policy: bool,
    /// An agent holds a live agenda lease on it.
    pub claimed: bool,
    pub hot_now: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub address: String,
    pub score: f64,
    pub reason: String,
}

pub fn score(c: &Cand) -> f64 {
    let mut s = (1.0 + c.tx_h1.max(0.0)).ln() + 0.5 * (1.0 + c.reserve_usd.max(0.0) / 1000.0).ln();
    if c.screen == Some(true) {
        s += 1.0;
    }
    if c.claimed {
        s += 2.0;
    }
    if c.age_h.is_finite() && c.age_h < 6.0 {
        s += 0.5;
    }
    if c.hot_now {
        s += HYSTERESIS;
    }
    s
}

fn why(c: &Cand) -> String {
    let mut parts = vec![format!(
        "PumpSwap/SOL, {:.0} tx in 1 h, ${:.0} reserve",
        c.tx_h1, c.reserve_usd
    )];
    match c.screen {
        Some(true) => parts.push("passed screening".into()),
        None => parts.push("not screened yet".into()),
        Some(false) => {}
    }
    if c.claimed {
        parts.push("an agent is researching it".into());
    }
    parts.join(", ")
}

/// Chooses the hot set: policy pools first (always), then the best-scoring
/// eligible pools up to `cap` in total. Deterministic: ties go to the lower
/// address.
pub fn allocate(cands: &[Cand], cap: usize, min_reserve_usd: f64) -> Vec<Pick> {
    let mut seen = HashSet::new();
    let mut out: Vec<Pick> = vec![];
    let mut policy: Vec<&Cand> = cands.iter().filter(|c| c.policy).collect();
    policy.sort_by(|a, b| a.address.cmp(&b.address));
    for c in policy {
        if seen.insert(c.address.as_str()) {
            out.push(Pick {
                address: c.address.clone(),
                score: score(c),
                reason: "an active policy trades it".into(),
            });
        }
    }
    let mut rest: Vec<(&Cand, f64)> = cands
        .iter()
        .filter(|c| {
            !c.policy && c.tradeable && c.reserve_usd >= min_reserve_usd && c.screen != Some(false)
        })
        .map(|c| (c, score(c)))
        .collect();
    rest.sort_by(|a, b| {
        b.1.total_cmp(&a.1)
            .then_with(|| a.0.address.cmp(&b.0.address))
    });
    for (c, s) in rest {
        if out.len() >= cap {
            break;
        }
        if seen.insert(c.address.as_str()) {
            out.push(Pick {
                address: c.address.clone(),
                score: s,
                reason: why(c),
            });
        }
    }
    out
}

/// Changes between the old hot set and the new one, for the attention log:
/// (pool, from, to, score, reason).
pub fn changes(
    old_hot: &HashSet<String>,
    picks: &[Pick],
    scores: &HashMap<String, f64>,
) -> Vec<(String, String, String, f64, String)> {
    let new: HashSet<&str> = picks.iter().map(|p| p.address.as_str()).collect();
    let mut out: Vec<(String, String, String, f64, String)> = picks
        .iter()
        .filter(|p| !old_hot.contains(&p.address))
        .map(|p| {
            (
                p.address.clone(),
                "other".into(),
                "hot".into(),
                p.score,
                p.reason.clone(),
            )
        })
        .collect();
    let mut left: Vec<&String> = old_hot
        .iter()
        .filter(|a| !new.contains(a.as_str()))
        .collect();
    left.sort();
    for a in left {
        out.push((
            a.clone(),
            "hot".into(),
            "warm".into(),
            scores.get(a).copied().unwrap_or(f64::NAN),
            "outscored, failed its screen, or no longer discovered".into(),
        ));
    }
    out
}

impl crate::universe::Ctx {
    /// Gathers what the allocator needs (this refresh's pools, the current
    /// hot set, policy pools, screens, agenda leases), picks the hot set
    /// and logs every change. Returns (pool, reason) pairs.
    pub(crate) async fn allocate_hot(
        &self,
        discovered: &[mb_store::universe::PoolUpsert],
    ) -> anyhow::Result<Vec<(String, String)>> {
        use mb_store::mind;
        let pg = &self.store.pg;
        let wsol = mb_types::known::WSOL.to_string();
        let old_hot: HashSet<String> = self
            .reg
            .tier("hot")
            .into_iter()
            .map(|p| p.address)
            .collect();
        let policy_pools: HashSet<String> = mind::active_policy_instruments(pg, mb_types::now_us())
            .await?
            .into_iter()
            .filter_map(|id| self.reg.pool_of(mb_types::InstrumentId(id as u32)))
            .collect();
        let claimed: HashSet<String> = mind::agenda_claimed_subjects(pg)
            .await?
            .into_iter()
            .filter_map(|s| s.strip_prefix("pool:").map(String::from))
            .collect();
        let now = chrono::Utc::now();
        let mut cands: HashMap<String, Cand> = HashMap::new();
        for u in discovered {
            cands.insert(
                u.address.clone(),
                Cand {
                    address: u.address.clone(),
                    tradeable: u.dex.as_deref() == Some("pumpswap") && u.quote_mint == wsol,
                    reserve_usd: u.reserve_usd.unwrap_or(0.0),
                    tx_h1: u.tx_h1.unwrap_or(0) as f64,
                    age_h: u
                        .created_at
                        .map(|c| (now - c).num_seconds() as f64 / 3600.0)
                        .unwrap_or(f64::NAN),
                    ..Default::default()
                },
            );
        }
        // Pools the refresh didn't return but that matter: the current hot
        // set (so it can defend its place) and every policy pool.
        let graduates = mb_service::community::attention_extras(pg).await?;
        let extra: Vec<String> = old_hot
            .iter()
            .chain(policy_pools.iter())
            .chain(claimed.iter())
            .chain(graduates.iter())
            .filter(|a| !cands.contains_key(*a))
            .cloned()
            .collect();
        for (addr, dex, quote, reserve, tx, created, _) in mind::pool_briefs(pg, &extra).await? {
            cands.insert(
                addr.clone(),
                Cand {
                    address: addr,
                    tradeable: dex.as_deref() == Some("pumpswap") && quote == wsol,
                    reserve_usd: reserve.unwrap_or(0.0),
                    tx_h1: tx.unwrap_or(0) as f64,
                    age_h: created
                        .map(|c| (now - c).num_seconds() as f64 / 3600.0)
                        .unwrap_or(f64::NAN),
                    ..Default::default()
                },
            );
        }
        let addrs: Vec<String> = cands.keys().cloned().collect();
        let verdicts = mind::latest_verdicts(pg, &addrs).await?;
        for c in cands.values_mut() {
            c.screen = verdicts.get(&c.address).copied();
            c.policy = policy_pools.contains(&c.address);
            c.claimed = claimed.contains(&c.address);
            c.hot_now = old_hot.contains(&c.address);
        }
        let mut list: Vec<Cand> = cands.into_values().collect();
        // The community edition never lets its own token's pools in.
        let kept_out = mb_service::community::kept_out_pools(pg).await?;
        list.retain(|c| !kept_out.contains(&c.address));
        list.sort_by(|a, b| a.address.cmp(&b.address));
        let picks = mb_service::community::boosted(
            &graduates,
            allocate(&list, usize::MAX, self.cfg.hot_min_reserve_usd),
            list.iter().filter(|c| c.policy).count(),
            self.cfg.hot,
            |p: &mut Pick| (p.address.as_str(), &mut p.score, &mut p.reason),
        );
        let scores: HashMap<String, f64> =
            list.iter().map(|c| (c.address.clone(), score(c))).collect();
        let ch = changes(&old_hot, &picks, &scores);
        if !ch.is_empty() {
            mind::log_attention(pg, &ch).await?;
        }
        Ok(picks.into_iter().map(|p| (p.address, p.reason)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(addr: &str, tx: f64, reserve: f64) -> Cand {
        Cand {
            address: addr.into(),
            tradeable: true,
            reserve_usd: reserve,
            tx_h1: tx,
            age_h: 24.0,
            ..Default::default()
        }
    }

    fn addrs(p: &[Pick]) -> Vec<&str> {
        p.iter().map(|p| p.address.as_str()).collect()
    }

    #[test]
    fn policy_pools_are_always_hot_even_past_the_cap() {
        let mut a = c("a", 0.0, 0.0);
        a.policy = true;
        a.tradeable = false;
        a.screen = Some(false);
        let mut b = c("b", 0.0, 0.0);
        b.policy = true;
        let picks = allocate(&[c("x", 9000.0, 1e6), a, b], 1, 10_000.0);
        assert_eq!(addrs(&picks), vec!["a", "b"]);
    }

    #[test]
    fn failed_screens_untradeable_and_shallow_pools_stay_out() {
        let mut failed = c("f", 9000.0, 1e6);
        failed.screen = Some(false);
        let mut ray = c("r", 9000.0, 1e6);
        ray.tradeable = false;
        let shallow = c("s", 9000.0, 100.0);
        let ok = c("o", 10.0, 20_000.0);
        let picks = allocate(&[failed, ray, shallow, ok], 10, 10_000.0);
        assert_eq!(addrs(&picks), vec!["o"]);
    }

    #[test]
    fn screen_passes_and_agent_leases_raise_a_pool() {
        let base = c("a", 100.0, 50_000.0);
        let mut passed = c("b", 100.0, 50_000.0);
        passed.screen = Some(true);
        let mut claimed = c("c", 100.0, 50_000.0);
        claimed.claimed = true;
        let picks = allocate(&[base, passed, claimed], 3, 0.0);
        assert_eq!(addrs(&picks), vec!["c", "b", "a"]);
    }

    #[test]
    fn hysteresis_keeps_an_incumbent_against_a_slightly_busier_pool() {
        let mut inc = c("inc", 100.0, 50_000.0);
        inc.hot_now = true;
        let challenger = c("new", 120.0, 50_000.0);
        assert_eq!(
            addrs(&allocate(&[inc.clone(), challenger], 1, 0.0)),
            vec!["inc"]
        );
        let strong = c("new", 400.0, 50_000.0);
        assert_eq!(addrs(&allocate(&[inc, strong], 1, 0.0)), vec!["new"]);
    }

    #[test]
    fn ties_go_to_the_lower_address_and_the_cap_holds() {
        let picks = allocate(
            &[c("b", 50.0, 1e5), c("a", 50.0, 1e5), c("c", 50.0, 1e5)],
            2,
            0.0,
        );
        assert_eq!(addrs(&picks), vec!["a", "b"]);
    }

    /// Property: whatever the inputs, the hot set never exceeds the cap
    /// except by policy pools, never holds a failed or untradeable pool
    /// that no policy needs, and lists each pool once.
    #[test]
    fn the_cap_holds_for_any_inputs() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..500 {
            let n = (rnd() % 40) as usize;
            let cap = (rnd() % 25) as usize;
            let cands: Vec<Cand> = (0..n)
                .map(|i| Cand {
                    address: format!("p{}", rnd() % 30),
                    tradeable: rnd() % 4 != 0,
                    reserve_usd: (rnd() % 200_000) as f64,
                    tx_h1: (rnd() % 5000) as f64,
                    age_h: (rnd() % 48) as f64,
                    screen: [None, Some(true), Some(false)][(rnd() % 3) as usize],
                    policy: rnd() % 10 == 0,
                    claimed: rnd() % 8 == 0,
                    hot_now: i % 3 == 0,
                })
                .collect();
            let picks = allocate(&cands, cap, 10_000.0);
            let policies: HashSet<&str> = cands
                .iter()
                .filter(|c| c.policy)
                .map(|c| c.address.as_str())
                .collect();
            assert!(picks.len() <= cap.max(policies.len()));
            let uniq: HashSet<&str> = picks.iter().map(|p| p.address.as_str()).collect();
            assert_eq!(uniq.len(), picks.len());
            for p in &picks {
                if policies.contains(p.address.as_str()) {
                    continue;
                }
                assert!(cands.iter().any(|c| c.address == p.address
                    && c.tradeable
                    && c.screen != Some(false)
                    && c.reserve_usd >= 10_000.0));
            }
            for a in &policies {
                assert!(uniq.contains(a), "policy pool {a} left out");
            }
        }
    }

    #[test]
    fn changes_list_entries_and_exits() {
        let old: HashSet<String> = ["a".to_string(), "b".to_string()].into();
        let picks = vec![
            Pick {
                address: "c".into(),
                score: 3.0,
                reason: "r".into(),
            },
            Pick {
                address: "a".into(),
                score: 2.0,
                reason: "r".into(),
            },
        ];
        let ch = changes(&old, &picks, &HashMap::from([("b".to_string(), 1.0)]));
        let got: Vec<(&str, &str, &str)> = ch
            .iter()
            .map(|c| (c.0.as_str(), c.1.as_str(), c.2.as_str()))
            .collect();
        assert_eq!(got, vec![("c", "other", "hot"), ("b", "hot", "warm")]);
    }
}

/// The attention pass against the test database (`MB_TEST_DATABASE_URL`).
#[cfg(test)]
mod db_tests {
    use serde_json::json;

    use crate::test_env::env;

    async fn tier(pg: &sqlx::PgPool, pool: &str) -> String {
        sqlx::query_scalar("SELECT tier FROM pools WHERE address = $1")
            .bind(pool)
            .fetch_one(pg)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_policy_pool_turns_hot_at_once_and_cools_when_the_policy_expires() {
        let Some(e) = env(None).await else { return };
        let pg = &e.ctx.store.pg;
        let n = chrono::Utc::now().timestamp_nanos_opt().unwrap();
        let (pool, mint, name) = (
            format!("AttnPool{n}"),
            format!("AttnMint{n}"),
            format!("momentum-attn{n}"),
        );
        let iid: i32 = sqlx::query_scalar(
            "INSERT INTO pools (address, dex, base_mint, quote_mint, reserve_usd, tx_h1, tier)
             VALUES ($1, 'pumpswap', $2, $3, 50000, 30, 'warm') RETURNING instrument_id",
        )
        .bind(&pool)
        .bind(&mint)
        .bind(mb_types::known::WSOL.to_string())
        .fetch_one(pg)
        .await
        .unwrap();
        let hash: [u8; 32] = rand_hash(n);
        let body = json!({"expires_at": mb_types::now_us() + 3_600_000_000, "instruments": {"ids": [iid]}});
        sqlx::query("INSERT INTO policies (name, version, hash, body) VALUES ($1, 1, $2, $3)")
            .bind(&name)
            .bind(&hash[..])
            .bind(&body)
            .execute(pg)
            .await
            .unwrap();
        sqlx::query("INSERT INTO policy_intent (name, hash, state) VALUES ($1, $2, 'active')")
            .bind(&name)
            .bind(&hash[..])
            .execute(pg)
            .await
            .unwrap();
        e.ctx.reload().await.unwrap();
        e.ctx.attention_pass().await.unwrap();
        assert_eq!(tier(pg, &pool).await, "hot", "the policy's pool");
        assert_eq!(
            e.ctx
                .reg
                .tier("hot")
                .iter()
                .filter(|p| p.address == pool)
                .count(),
            1,
            "the registry follows"
        );
        // The status counts follow the registry, not only a discovery run.
        {
            let (hot, warm) = (e.ctx.reg.tier("hot").len(), e.ctx.reg.tier("warm").len());
            let s = e.ctx.status.read().unwrap();
            assert!(hot >= 1);
            assert_eq!(
                (s.universe.hot, s.universe.warm, s.universe.tracked),
                (hot, warm, hot + warm)
            );
        }

        sqlx::query(
            "UPDATE policies SET body = jsonb_set(body, '{expires_at}', '1') WHERE name = $1",
        )
        .bind(&name)
        .execute(pg)
        .await
        .unwrap();
        e.ctx.attention_pass().await.unwrap();
        // Expired, no position: it competes like any pool again. With a
        // $50k reserve it may still win a place, so ask why it is hot.
        let why: Option<String> =
            sqlx::query_scalar("SELECT tier_reason FROM pools WHERE address = $1")
                .bind(&pool)
                .fetch_one(pg)
                .await
                .unwrap();
        assert_ne!(
            why.as_deref(),
            Some("an active policy trades it"),
            "an expired policy still holds its pool"
        );
    }

    fn rand_hash(seed: i64) -> [u8; 32] {
        *blake3::hash(&seed.to_le_bytes()).as_bytes()
    }
}
