//! What a replay reads, from the database into [`replay::Coin`]s: a window's
//! graduates (MATRIOSHKA's own left out) with the facts recorded at
//! graduation, every look, the first check, the verdict at graduation and
//! the creator (only when the rule reads them), and for the coins bought,
//! the pool's reserves the brain recorded after the buy (a reading a minute
//! at most). Every record keeps its time; [`replay`] uses each only from
//! then.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use mb_store::community_lab as store;

use super::replay::{self, Coin, CreatorGrad, Creators, Look, Trade};
use super::rule::{Rule, Source, Stage};
use crate::Service;
use crate::community::Community;

/// Graduates read for one replay at most.
pub const MAX_GRADUATES: i64 = 12_000;
/// Reserve readings read for one replay at most (a minute each).
pub const MAX_RESERVES: i64 = 400_000;

/// A replay's inputs.
#[derive(Clone, Debug, Default)]
pub struct Loaded {
    pub coins: Vec<Coin>,
    pub creators: Creators,
    /// The window had more graduates than [`MAX_GRADUATES`]: the earliest
    /// that many were read.
    pub capped: bool,
}

/// The pools and mint a replay leaves out: MATRIOSHKA's own.
pub async fn kept_out(svc: &Service, c: &Community) -> anyhow::Result<Vec<String>> {
    let mut v: Vec<String> = crate::community::kept_out_pools_for(&svc.store.pg, Some(&c.cfg.mint))
        .await?
        .into_iter()
        .collect();
    v.extend(c.own_addresses());
    Ok(v)
}

/// The graduates from `from` to `to` with what `rule` reads.
pub async fn coins(
    svc: &Service,
    c: &Community,
    rule: &Rule,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Loaded> {
    let out = kept_out(svc, c).await?;
    let grads = store::graduates(&svc.store.pg, from, to, &out, MAX_GRADUATES).await?;
    let capped = grads.len() as i64 >= MAX_GRADUATES;
    let verdicts =
        rule.reads(Source::Verdict) || (rule.at == Stage::Graduation && rule.reads(Source::Look));
    let mut l = assemble(svc, grads, verdicts, rule.reads(Source::Creator)).await?;
    l.capped = capped;
    Ok(l)
}

/// The graduates from `from` to `to` with everything any rule reads (the
/// follow job reads them once for every strategy it follows).
pub async fn coins_all(
    svc: &Service,
    c: &Community,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Loaded> {
    let out = kept_out(svc, c).await?;
    let grads = store::graduates(&svc.store.pg, from, to, &out, MAX_GRADUATES).await?;
    let capped = grads.len() as i64 >= MAX_GRADUATES;
    let mut l = assemble(svc, grads, true, true).await?;
    l.capped = capped;
    Ok(l)
}

/// The graduates of `pools` (MATRIOSHKA's own left out) with their looks
/// and checks: what an exit reads.
pub async fn coins_of_pools(
    svc: &Service,
    c: &Community,
    pools: &[String],
) -> anyhow::Result<Vec<Coin>> {
    let out = kept_out(svc, c).await?;
    let mut grads = store::graduates_of_pools(&svc.store.pg, pools).await?;
    grads.retain(|g| !out.contains(&g.pool) && !out.contains(&g.mint));
    Ok(assemble(svc, grads, false, false).await?.coins)
}

async fn assemble(
    svc: &Service,
    grads: Vec<store::Grad>,
    want_verdicts: bool,
    want_creators: bool,
) -> anyhow::Result<Loaded> {
    let pg = &svc.store.pg;
    let pools: Vec<String> = grads.iter().map(|g| g.pool.clone()).collect();
    let mut looks: HashMap<String, Vec<Look>> = HashMap::new();
    for l in mb_store::community_viral::looks_of(pg, &pools).await? {
        looks.entry(l.pool).or_default().push(Look {
            stage: l.stage,
            at: l.at,
            facts: l.facts,
        });
    }
    let checks: HashMap<String, (DateTime<Utc>, bool)> =
        mb_store::community_viral::first_screens(pg, &pools)
            .await?
            .into_iter()
            .map(|s| (s.pool, (s.at, s.pass)))
            .collect();
    let verdicts: HashMap<String, (DateTime<Utc>, bool, serde_json::Value)> = if want_verdicts {
        store::verdicts_of(pg, &pools)
            .await?
            .into_iter()
            .map(|v| (v.pool, (v.published_at, v.pass, v.look)))
            .collect()
    } else {
        HashMap::new()
    };
    let mut creator_of: HashMap<String, (String, DateTime<Utc>)> = HashMap::new();
    let mut creators = Creators::new();
    if want_creators {
        for x in store::creators_of(pg, &pools).await? {
            creator_of.insert(x.pool, (x.creator, x.known_at));
        }
        let mut who: Vec<String> = creator_of.values().map(|v| v.0.clone()).collect();
        who.sort();
        who.dedup();
        for g in store::creator_graduates(pg, &who).await? {
            creators
                .entry(g.creator.clone())
                .or_default()
                .push(CreatorGrad {
                    pool: g.pool,
                    graduated_at: g.graduated_at,
                    known_at: g.known_at,
                    sol_start: g.sol_start,
                    look_1h: g.at_1h.zip(g.sol_1h),
                });
        }
    }
    let coins = grads
        .into_iter()
        .map(|g| Coin {
            looks: looks.remove(&g.pool).unwrap_or_default(),
            check: checks.get(&g.pool).copied(),
            verdict: verdicts.get(&g.pool).cloned(),
            creator: creator_of.get(&g.pool).cloned(),
            pool: g.pool,
            mint: g.mint,
            symbol: g.symbol,
            graduated_at: g.graduated_at,
            seen_at: g.seen_at,
            sol_start: g.sol_start,
            base_start: g.base_start,
            mint_facts: g.mint_facts,
            reserves: vec![],
        })
        .collect();
    Ok(Loaded {
        coins,
        creators,
        capped: false,
    })
}

/// Adds the reserves recorded after each trade's buy, by `as_of`, to the
/// coins bought.
pub async fn add_reserves(
    svc: &Service,
    coins: &mut [Coin],
    trades: &[Trade],
    as_of: DateTime<Utc>,
) -> anyhow::Result<()> {
    // Each pool from its own earliest buy (threat model TM-52).
    let mut since: HashMap<&str, DateTime<Utc>> = HashMap::new();
    for t in trades {
        let e = since.entry(t.pool.as_str()).or_insert(t.decided_at);
        *e = (*e).min(t.decided_at);
    }
    if since.is_empty() {
        return Ok(());
    }
    let (pools, froms): (Vec<String>, Vec<DateTime<Utc>>) =
        since.into_iter().map(|(p, t)| (p.to_string(), t)).unzip();
    let mut by: HashMap<String, Vec<(DateTime<Utc>, f64, f64)>> = HashMap::new();
    let rows = store::reserves_since(&svc.store.pg, &pools, &froms, as_of, MAX_RESERVES).await?;
    if rows.len() as i64 >= MAX_RESERVES {
        tracing::warn!(
            pools = pools.len(),
            "lab: the reserves read reached its cap; later pools are left out this time"
        );
    }
    for r in rows {
        by.entry(r.pool)
            .or_default()
            .push((r.at, r.quote_raw / 1e9, r.base_raw));
    }
    for c in coins.iter_mut() {
        if let Some(v) = by.remove(&c.pool) {
            c.reserves = v;
        }
    }
    Ok(())
}

/// The whole replay of `rule` over the graduates from `from` to `to`, as of
/// `as_of`.
pub async fn replay(
    svc: &Service,
    c: &Community,
    rule: &Rule,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    as_of: DateTime<Utc>,
) -> anyhow::Result<(replay::Replay, bool)> {
    let mut l = coins(svc, c, rule, from, to.min(as_of)).await?;
    let (trades, _) = replay::entries(rule, &l.coins, &l.creators, as_of);
    add_reserves(svc, &mut l.coins, &trades, as_of).await?;
    Ok((replay::replay(rule, &l.coins, &l.creators, as_of), l.capped))
}
