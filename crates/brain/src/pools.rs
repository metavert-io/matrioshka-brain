//! Every pool of each tracked token (Phase 5, 5.5), from CoinGecko: one API
//! across every Solana venue, with each pool's DEX, depth, volume, buyers
//! and sellers, and age. The chain feed is used only for the pools we decide
//! to watch.
//!
//! - A token's pool list (`/tokens/{a}/pools`, one call a token) is
//!   refreshed hourly for hot tokens and every few hours for warm ones.
//! - Between those, one batch call per 30 warm tokens
//!   (`/tokens/multi/{a}?include=top_pools`) keeps each token's top pool
//!   current, on the hot cadence.
//! - CoinGecko's DEX list is read once a day; each DEX maps to one of our
//!   venues or to none (`venue_dexes`).
//!
//! New pools come in cold (attention decides what is hot). Spend is charged
//! at Discovery priority, attributed to ledger client `pools`, and capped per
//! day (MB_POOLS_DAILY_CREDITS, and at most MB_POOLS_BUDGET_SHARE of the
//! day's budget, so discovery keeps the rest of its share): the cadence
//! stretches so a day's plan fits the cap ([`plan`]), and the cap stops a
//! pass that would pass it.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use chrono::{DateTime, Utc};
use mb_perceive::Priority;
use mb_perceive::coingecko::{Fetched, NETWORK, parse};
use mb_store::dexes::{self, PoolQuality};
use mb_store::universe as uni;

use crate::universe::{Ctx, event, evref};

/// The ledger client the refresh's credits are attributed to.
pub const WHO: &str = "pools";
/// Tokens per tokens/multi call.
pub const PER_MULTI: usize = 30;
/// Most calls one pass makes (a pass runs every minute), so a backlog never
/// takes the whole rate limit.
pub const MAX_PER_PASS: usize = 20;
const LIST: &str = "token_pools";
const TOP: &str = "token_top";
const DEX_LIST_EVERY_S: i64 = 24 * 3600;

/// How often each part runs so that a day fits the cap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub hot_every_s: u64,
    pub warm_every_s: u64,
    /// The batch top-pool check for warm tokens.
    pub top_every_s: u64,
    /// Calls a day at these intervals (excluding the daily DEX list).
    pub calls_per_day: f64,
}

/// The day's plan for `hot` and `warm` tokens under `cap` credits (one
/// credit a call): the wanted intervals, stretched by the same factor when
/// they would spend more than the cap (less one call for the DEX list).
pub fn plan(hot: usize, warm: usize, cap: f64, hot_every_s: u64, warm_every_s: u64) -> Plan {
    let day = 86_400.0;
    let batches = warm.div_ceil(PER_MULTI) as f64;
    let calls =
        |h: f64, w: f64, t: f64| hot as f64 * day / h + warm as f64 * day / w + batches * day / t;
    let (h, w, t) = (
        hot_every_s.max(60) as f64,
        warm_every_s.max(60) as f64,
        hot_every_s.max(60) as f64,
    );
    let want = calls(h, w, t);
    let room = (cap - 1.0).max(0.0);
    let k = if want <= room || want == 0.0 {
        1.0
    } else if room == 0.0 {
        f64::INFINITY
    } else {
        want / room
    };
    let stretch = |x: f64| {
        if k.is_finite() {
            (x * k).ceil() as u64
        } else {
            u64::MAX
        }
    };
    let (hs, ws, ts) = (stretch(h), stretch(w), stretch(t));
    Plan {
        hot_every_s: hs,
        warm_every_s: ws,
        top_every_s: ts,
        calls_per_day: if k.is_finite() {
            calls(hs as f64, ws as f64, ts as f64)
        } else {
            0.0
        },
    }
}

/// Whether `t` is at least `every_s` seconds before `now`. An interval too
/// long for an i64 (the plan's "never" when the budget has no room) is
/// never reached; a cast would wrap it to -1 and make everything due.
fn older_than(t: DateTime<Utc>, now: DateTime<Utc>, every_s: u64) -> bool {
    (now - t).num_seconds() >= i64::try_from(every_s).unwrap_or(i64::MAX)
}

/// The traded tokens of the hot and warm pools: (hot, warm), each once.
pub async fn tracked_tokens(ctx: &Ctx) -> anyhow::Result<(Vec<String>, Vec<String>)> {
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT tier, base_mint, quote_mint FROM pools WHERE tier IN ('hot', 'warm')
         ORDER BY tier, tx_h1 DESC NULLS LAST, address",
    )
    .fetch_all(&ctx.store.pg)
    .await?;
    let (mut hot, mut warm) = (vec![], vec![]);
    let mut seen = HashSet::new();
    for (tier, b, q) in rows {
        let Some(t) = crate::screener::traded(&b, &q) else {
            continue;
        };
        if seen.insert(t.clone()) {
            if tier == "hot" { &mut hot } else { &mut warm }.push(t);
        }
    }
    Ok((hot, warm))
}

/// What one pass did.
#[derive(Default)]
pub struct Pass {
    pub calls: usize,
    pub new_pools: usize,
    /// Each response and its pool rows, to send as pool stats.
    pub fetched: Vec<(Fetched, Vec<parse::PoolRow>)>,
    /// The cap (or the governor) stopped it.
    pub stopped: bool,
}

/// The refresh's limits and its clock (tests run a day in minutes).
pub struct Budget<'a> {
    /// Ledger client to attribute spend to.
    pub who: &'a str,
    pub cap: f64,
    pub hot_every_s: u64,
    pub warm_every_s: u64,
    pub max_calls: usize,
}

async fn last_refresh(ctx: &Ctx, kind: &str) -> HashMap<String, DateTime<Utc>> {
    sqlx::query_as::<_, (String, DateTime<Utc>)>(
        "SELECT key, at FROM refresh_state WHERE kind = $1",
    )
    .bind(kind)
    .fetch_all(&ctx.store.pg)
    .await
    .unwrap_or_default()
    .into_iter()
    .collect()
}

async fn mark(ctx: &Ctx, kind: &str, keys: &[&str], at: DateTime<Utc>) {
    let r = sqlx::query(
        "INSERT INTO refresh_state (kind, key, at) SELECT $1, k, $3 FROM UNNEST($2::text[]) AS k
         ON CONFLICT (kind, key) DO UPDATE SET at = EXCLUDED.at",
    )
    .bind(kind)
    .bind(keys)
    .bind(at)
    .execute(&ctx.store.pg)
    .await;
    if let Err(e) = r {
        tracing::warn!(error = %e, "recording a pool refresh failed");
    }
}

fn midnight() -> DateTime<Utc> {
    Utc::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
}

impl Budget<'_> {
    async fn room(&self, ctx: &Ctx) -> bool {
        let spent = mb_store::clients::spent(&ctx.store.pg, self.who, midnight())
            .await
            .unwrap_or(f64::MAX);
        spent + 1.0 <= self.cap && ctx.cg.gov.allows(Priority::Discovery, 1.0)
    }
}

/// Upserts a response's tokens and pools (new pools come in cold) and their
/// quality; returns how many pools were new.
pub async fn store_rows(
    ctx: &Ctx,
    f: &Fetched,
    rows: &[parse::PoolRow],
    listed: bool,
) -> anyhow::Result<usize> {
    let pg = &ctx.store.pg;
    let addrs: Vec<String> = rows.iter().map(|r| r.address.clone()).collect();
    let before: HashSet<String> = uni::known(pg, &addrs).await?.into_iter().collect();
    let mut tokens = vec![];
    for r in rows {
        for t in [&r.base, &r.quote].into_iter().flatten() {
            tokens.push(uni::TokenUpsert {
                mint: t.address.clone(),
                symbol: t.symbol.clone(),
                name: t.name.clone(),
                decimals: t.decimals,
                coingecko_id: t.coingecko_id.clone(),
                image_url: t.image_url.clone(),
            });
        }
    }
    uni::upsert_tokens(pg, &tokens).await?;
    let ups: Vec<uni::PoolUpsert> = rows
        .iter()
        .map(|r| uni::PoolUpsert {
            address: r.address.clone(),
            dex: r.dex.clone(),
            name: r.name.clone(),
            base_mint: r.base_mint.clone(),
            quote_mint: r.quote_mint.clone(),
            created_at: r.created_at,
            reserve_usd: r.stats.reserve_usd,
            volume_h24_usd: Some(r.stats.h24.volume_usd),
            tx_h1: Some((r.stats.h1.buys + r.stats.h1.sells) as i32),
        })
        .collect();
    uni::upsert_pools(pg, &ups).await?;
    dexes::set_quality(pg, &quality(rows), &f.evidence, listed).await?;
    uni::add_sources(
        pg,
        &rows
            .iter()
            .map(|r| (r.address.clone(), vec![LIST.to_string()]))
            .collect::<Vec<_>>(),
    )
    .await?;
    Ok(addrs.iter().filter(|a| !before.contains(*a)).count())
}

/// Quality figures from pool rows.
pub fn quality(rows: &[parse::PoolRow]) -> Vec<PoolQuality> {
    let i = |x: u32| Some(x.min(i32::MAX as u32) as i32);
    rows.iter()
        .map(|r| PoolQuality {
            address: r.address.clone(),
            buyers_h24: i(r.stats.h24.buyers),
            sellers_h24: i(r.stats.h24.sellers),
            tx_h24: i(r.stats.h24.buys.saturating_add(r.stats.h24.sells)),
            locked_liquidity_pct: r.locked_liquidity_pct,
        })
        .collect()
}

/// One refresh pass at `now`: due pool lists (hot first, then warm; stalest
/// first), then the batch top-pool check for warm tokens not listed within
/// its interval. Stops at the cap, the governor or `max_calls`.
pub async fn pass(
    ctx: &Ctx,
    hot: &[String],
    warm: &[String],
    b: &Budget<'_>,
    top_every_s: u64,
    now: DateTime<Utc>,
) -> anyhow::Result<Pass> {
    let mut out = Pass::default();
    let listed = last_refresh(ctx, LIST).await;
    let due = |m: &String, every: u64| listed.get(m).is_none_or(|t| older_than(*t, now, every));
    let mut todo: Vec<(&String, Option<DateTime<Utc>>, bool)> = hot
        .iter()
        .filter(|m| due(m, b.hot_every_s))
        .map(|m| (m, listed.get(m).copied(), true))
        .chain(
            warm.iter()
                .filter(|m| due(m, b.warm_every_s))
                .map(|m| (m, listed.get(m).copied(), false)),
        )
        .collect();
    // Hot first, then the stalest (never refreshed first).
    todo.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.cmp(&b.1)));
    for (mint, _, _) in todo {
        if out.calls >= b.max_calls {
            return Ok(out);
        }
        if !b.room(ctx).await {
            out.stopped = true;
            return Ok(out);
        }
        let path = format!("/onchain/networks/{NETWORK}/tokens/{mint}/pools");
        let q = [("include", "base_token,quote_token,dex".to_string())];
        out.calls += 1;
        let Some(f) = ctx
            .get(
                "/onchain/networks/{n}/tokens/{a}/pools",
                path,
                &q,
                Priority::Discovery,
            )
            .await
        else {
            // Marked anyway: a failing token waits its turn.
            mark(ctx, LIST, &[mint], now).await;
            continue;
        };
        let _ = uni::attribute(&ctx.store.pg, &f.evidence, b.who).await;
        let rows = parse::pools(&f.json);
        out.new_pools += store_rows(ctx, &f, &rows, true).await?;
        mark(ctx, LIST, &[mint], now).await;
        out.fetched.push((f, rows));
    }
    // The batch top-pool check: warm tokens whose list and top pool are
    // both older than its interval.
    let listed = last_refresh(ctx, LIST).await;
    let topped = last_refresh(ctx, TOP).await;
    let stale = |m: &String| {
        let fresh =
            |t: Option<&DateTime<Utc>>| t.is_some_and(|t| !older_than(*t, now, top_every_s));
        !fresh(listed.get(m)) && !fresh(topped.get(m))
    };
    let todo: Vec<&String> = warm.iter().filter(|m| stale(m)).collect();
    for chunk in todo.chunks(PER_MULTI) {
        if out.calls >= b.max_calls {
            return Ok(out);
        }
        if !b.room(ctx).await {
            out.stopped = true;
            return Ok(out);
        }
        let list: Vec<&str> = chunk.iter().map(|m| m.as_str()).collect();
        let path = format!(
            "/onchain/networks/{NETWORK}/tokens/multi/{}",
            list.join(",")
        );
        out.calls += 1;
        let q = [("include", "top_pools".to_string())];
        if let Some(f) = ctx
            .get(
                "/onchain/networks/{n}/tokens/multi/{a}",
                path,
                &q,
                Priority::Discovery,
            )
            .await
        {
            let _ = uni::attribute(&ctx.store.pg, &f.evidence, b.who).await;
            let rows: Vec<parse::PoolRow> = parse::tokens_top_pools(&f.json)
                .into_iter()
                .flat_map(|t| t.top_pools)
                .collect();
            out.new_pools += store_rows(ctx, &f, &rows, false).await?;
            out.fetched.push((f, rows));
        }
        mark(ctx, TOP, &list, now).await;
    }
    Ok(out)
}

/// CoinGecko's DEX list, read when the stored one is a day old.
pub async fn refresh_dexes(ctx: &Ctx, b: &Budget<'_>) -> anyhow::Result<Option<u64>> {
    let last: Option<DateTime<Utc>> = sqlx::query_scalar("SELECT max(last_seen) FROM dexes")
        .fetch_one(&ctx.store.pg)
        .await?;
    if last.is_some_and(|t| (Utc::now() - t).num_seconds() < DEX_LIST_EVERY_S) || !b.room(ctx).await
    {
        return Ok(None);
    }
    let path = format!("/onchain/networks/{NETWORK}/dexes");
    let Some(f) = ctx
        .get(
            "/onchain/networks/{n}/dexes",
            path,
            &[],
            Priority::Discovery,
        )
        .await
    else {
        return Ok(None);
    };
    let _ = uni::attribute(&ctx.store.pg, &f.evidence, b.who).await;
    let list: Vec<(String, String)> = parse::dexes(&f.json)
        .into_iter()
        .map(|d| (d.id, d.name))
        .collect();
    Ok(Some(
        dexes::upsert(&ctx.store.pg, &list, &f.evidence).await?,
    ))
}

/// The refresh loop: a pass every minute, the DEX list daily.
pub async fn run(ctx: Ctx) {
    tokio::time::sleep(Duration::from_secs(100)).await;
    loop {
        if let Err(e) = once(&ctx).await {
            tracing::warn!(error = %e, "pool refresh failed");
        }
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
}

async fn once(ctx: &Ctx) -> anyhow::Result<()> {
    let (hot, warm) = tracked_tokens(ctx).await?;
    let cap = ctx.cfg.pools_cap(Utc::now().date_naive());
    let p = plan(
        hot.len(),
        warm.len(),
        cap,
        ctx.cfg.pools_hot_every_s,
        ctx.cfg.pools_warm_every_s,
    );
    let b = Budget {
        who: WHO,
        cap,
        hot_every_s: p.hot_every_s,
        warm_every_s: p.warm_every_s,
        max_calls: MAX_PER_PASS,
    };
    if let Some(n) = refresh_dexes(ctx, &b).await?
        && n > 0
    {
        tracing::info!(new = n, "CoinGecko DEX list refreshed");
    }
    let done = pass(ctx, &hot, &warm, &b, p.top_every_s, Utc::now()).await?;
    if done.calls == 0 {
        return Ok(());
    }
    if done.new_pools > 0 {
        ctx.reload().await?;
    }
    // Pool stats came with the lists: record them (each cites its row).
    for (f, rows) in &done.fetched {
        for r in rows {
            let Some(id) = ctx.reg.id_of(&r.address) else {
                continue;
            };
            ctx.send(event(
                mb_contracts::Source::CoinGeckoRest,
                Some(id),
                f.received_at,
                f.received_at,
                evref(f, r.index as usize),
                mb_contracts::Body::PoolStats(r.stats.clone()),
            ))
            .await;
        }
    }
    tracing::info!(
        calls = done.calls,
        new_pools = done.new_pools,
        stopped_at_cap = done.stopped,
        hot_every_min = p.hot_every_s / 60,
        warm_every_min = p.warm_every_s / 60,
        "token pools refreshed"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    /// Review F14: with no room in the budget the plan's intervals are
    /// u64::MAX: nothing is ever due (a cast used to wrap it to -1).
    #[test]
    fn an_interval_of_never_is_never_reached() {
        let now = chrono::Utc::now();
        let long_ago = now - chrono::Duration::days(3650);
        assert!(!super::older_than(long_ago, now, u64::MAX));
        assert!(super::older_than(long_ago, now, 3600));
        assert!(!super::older_than(now, now, 1));
    }

    use super::*;

    #[test]
    fn the_plan_keeps_the_wanted_cadence_when_it_fits() {
        let p = plan(20, 30, 10_000.0, 3600, 4 * 3600);
        assert_eq!(
            (p.hot_every_s, p.warm_every_s, p.top_every_s),
            (3600, 14_400, 3600)
        );
        // 20 × 24 + 30 × 6 + 1 batch × 24.
        assert_eq!(p.calls_per_day, 480.0 + 180.0 + 24.0);
    }

    #[test]
    fn the_plan_stretches_to_fit_the_cap() {
        for (hot, warm, cap) in [
            (20, 180, 1200.0),
            (50, 500, 1000.0),
            (1, 0, 5.0),
            (0, 0, 0.0),
        ] {
            let p = plan(hot, warm, cap, 3600, 4 * 3600);
            assert!(
                p.calls_per_day <= (cap - 1.0).max(0.0) + 1e-9,
                "{hot}/{warm} at {cap}: {p:?}"
            );
            assert!(p.hot_every_s >= 3600 && p.warm_every_s >= 4 * 3600);
        }
        // No budget: nothing runs.
        assert_eq!(plan(5, 5, 0.0, 3600, 3600).calls_per_day, 0.0);
    }
}

/// The refresh against the fake CoinGecko and the test database
/// (`MB_TEST_DATABASE_URL`; skipped without one).
#[cfg(test)]
mod db_tests {
    use chrono::Utc;
    use mb_fakes::fixtures as fx;

    use super::*;
    use crate::test_env::env;

    fn fresh(tag: &str, i: usize) -> String {
        fx::address(&format!(
            "{tag}{}/{i}",
            Utc::now().timestamp_nanos_opt().unwrap()
        ))
    }

    /// An asset's pools are stored with their DEX and venue mapping, cold,
    /// with their quality; the DEX list maps to venues.
    #[tokio::test]
    async fn a_tokens_pools_are_stored_with_their_venue() {
        let Some(e) = env(None).await else { return };
        let pg = &e.ctx.store.pg;
        let mint = fresh("asset", 0);
        let who = format!("pools-test-{mint}");
        let b = Budget {
            who: &who,
            cap: 100.0,
            hot_every_s: 3600,
            warm_every_s: 3600,
            max_calls: 10,
        };
        let done = pass(
            &e.ctx,
            std::slice::from_ref(&mint),
            &[],
            &b,
            3600,
            Utc::now(),
        )
        .await
        .unwrap();
        assert_eq!(done.calls, 1);
        assert_eq!(done.new_pools, 4);
        let pools = mb_store::venues::pools_of(pg, &mint).await.unwrap();
        assert_eq!(
            pools.len(),
            4,
            "three pools against SOL and one against USDC"
        );
        assert_eq!(pools[0].dex.as_deref(), Some("raydium"), "deepest first");
        let all: Vec<(String, Option<String>, Option<String>, String)> = sqlx::query_as(
            "SELECT p.address, p.dex, vd.venue, p.tier FROM pools p LEFT JOIN venue_dexes vd ON vd.dex = p.dex
             WHERE p.base_mint = $1 ORDER BY p.reserve_usd DESC",
        )
        .bind(&mint)
        .fetch_all(pg)
        .await
        .unwrap();
        assert_eq!(all.len(), 4);
        assert!(all.iter().all(|p| p.3 == "cold"), "new pools come in cold");
        let by_dex: HashMap<&str, Option<&str>> = all
            .iter()
            .map(|p| (p.1.as_deref().unwrap(), p.2.as_deref()))
            .collect();
        assert_eq!(by_dex["pumpswap"], Some("pumpswap"));
        assert_eq!(by_dex["raydium"], None);
        assert_eq!(by_dex["meteora-damm-v2"], None);
        let (buyers, listed): (Option<i32>, Option<Vec<u8>>) =
            sqlx::query_as("SELECT buyers_h24, listed_evidence FROM pools WHERE address = $1")
                .bind(fx::address(&format!("{mint}/0")))
                .fetch_one(pg)
                .await
                .unwrap();
        assert_eq!(buyers, Some(900));
        assert_eq!(listed.unwrap(), done.fetched[0].0.evidence.to_vec());
        // Charged to the refresh's ledger client: one credit.
        assert_eq!(
            mb_store::dexes::client_spend(pg, &who, midnight())
                .await
                .unwrap(),
            (1.0, 1)
        );

        // The DEX list, each DEX with its venue (or none).
        let dex_b = Budget { who: &who, ..b };
        refresh_dexes(&e.ctx, &dex_b).await.unwrap();
        let d = mb_store::dexes::list(pg).await.unwrap();
        let ps = d.iter().find(|x| x.id == "pumpswap").unwrap();
        assert_eq!(
            (ps.venue.as_deref(), ps.support.as_str()),
            (Some("pumpswap"), "exact")
        );
        let ray = d.iter().find(|x| x.id == "raydium").unwrap();
        assert_eq!((ray.venue.as_deref(), ray.support.as_str()), (None, "none"));
    }

    /// The refresh's spend for a given universe stays inside its budget
    /// over a simulated day, and every hot token is still refreshed.
    #[tokio::test]
    async fn a_days_refresh_stays_inside_the_budget() {
        let Some(e) = env(None).await else { return };
        let hot: Vec<String> = (0..10).map(|i| fresh("hot", i)).collect();
        let warm: Vec<String> = (0..50).map(|i| fresh("warm", i)).collect();
        let cap = 300.0;
        let p = plan(hot.len(), warm.len(), cap, 3600, 4 * 3600);
        assert!(p.calls_per_day <= cap, "{p:?}");
        let who = format!("pools-day-{}", hot[0]);
        let b = Budget {
            who: &who,
            cap,
            hot_every_s: p.hot_every_s,
            warm_every_s: p.warm_every_s,
            max_calls: 1000,
        };
        let start = Utc::now();
        let mut calls = 0;
        let mut step = 0;
        while step * 600 < 86_400 {
            let now = start + chrono::Duration::seconds(step * 600);
            calls += pass(&e.ctx, &hot, &warm, &b, p.top_every_s, now)
                .await
                .unwrap()
                .calls;
            step += 1;
        }
        let fake = e.fake_calls();
        let ours = |m: &String| fake.iter().filter(|c| c.contains(m.as_str())).count();
        let (spent, n) = mb_store::dexes::client_spend(&e.ctx.store.pg, &who, midnight())
            .await
            .unwrap();
        assert!(spent <= cap, "spent {spent} > {cap}");
        assert_eq!(n as usize, calls, "every call is in the ledger");
        assert!(
            calls as f64 >= 0.8 * p.calls_per_day,
            "{calls} of {}",
            p.calls_per_day
        );
        for m in &hot {
            let per_day = 86_400 / p.hot_every_s as usize;
            assert!(ours(m) >= per_day, "{m}: {} < {per_day}", ours(m));
        }
        for m in &warm {
            assert!(ours(m) >= 2, "every warm token is listed or checked");
        }
    }
}
