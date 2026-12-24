//! Longer looks (`survival`): graduates still alive
//! at their 6-hour look (their pool holding at least [`ALIVE_SHARE`] of the
//! SOL it started with) are looked at again 24 hours, 3 days and 7 days
//! after graduating, each only while the look before it saw them alive.
//!
//! A longer look reads only the pool's vaults and the coin's supply (one
//! `getMultipleAccounts` for up to 25 pools: about one Helius credit per 25
//! coins), through the chain watch's reader, so it counts against the chain
//! watch's daily credit cap; it runs only while the day has at least
//! [`HEADROOM`] of the cap left, so graduations and the first looks always
//! come first. No holders, no trades, no takes (no model calls). Stored in
//! `community_long_looks`; the `price_paths` and `survival` query views
//! read them.

use chrono::{DateTime, Duration, Utc};
use mb_store::community as cs;
use mb_store::community_ask as store;
use serde_json::{Value, json};

use crate::Service;
use crate::community::graduations::{self, PER_CALL};
use crate::community::live::{self, ReadError, Reader};
use crate::community::{Community, kept_out_pools_for};

/// The longer looks: stage, minutes after graduating, how late it may still
/// be taken, and the look that must have seen the coin alive.
pub const LONG_STAGES: [(&str, i64, i64, &str); 3] = [
    ("24h", 24 * 60, 12 * 60, "6h"),
    ("3d", 3 * 24 * 60, 24 * 60, "24h"),
    ("7d", 7 * 24 * 60, 2 * 24 * 60, "3d"),
];
/// Alive: at least this share of the SOL the pool started with.
pub const ALIVE_SHARE: f64 = 0.1;
/// The share of the chain watch's daily credits that must be left for a
/// longer look to run.
pub const HEADROOM: f64 = 0.2;
/// Longer looks per stage per pass.
const BATCH: i64 = 50;

/// One pass: the longer looks due now. How many were stored.
pub async fn pass(svc: &Service, c: &Community, r: &Reader) -> Result<usize, ReadError> {
    let pg = &svc.store.pg;
    let now = c.now();
    let fail = ReadError::Failed;
    let ours: Vec<String> = kept_out_pools_for(pg, Some(&c.cfg.mint))
        .await
        .map_err(fail)?
        .into_iter()
        .collect();
    let mut n = 0;
    for (stage, after, grace, needs) in LONG_STAGES {
        let due = store::long_looks_due(
            pg,
            stage,
            needs,
            now,
            Duration::minutes(after),
            Duration::minutes(grace),
            ALIVE_SHARE,
            &ours,
            BATCH,
        )
        .await
        .map_err(fail)?;
        for chunk in due.chunks(PER_CALL) {
            let spent = cs::chain_spent(pg, now.date_naive()).await.map_err(fail)?;
            if (r.cap - spent) as f64 <= HEADROOM * r.cap as f64 {
                return Ok(n);
            }
            let read = graduations::read_pools(svc, r, chunk, now).await?;
            let sol_usd = cs::sol_usd(pg, now, Duration::hours(2))
                .await
                .map_err(fail)?;
            for (g, acc) in chunk.iter().zip(read.accounts) {
                let facts = facts(g, acc, sol_usd.map(|p| (p.0, p.2)), now);
                let ev = read.evidence.as_ref().map_or(
                    json!([]),
                    |h| json!([{"hash": h, "what": "the pool's vaults and supplies"}]),
                );
                if store::insert_long_look(pg, &g.pool, stage, now, &facts, &ev)
                    .await
                    .map_err(fail)?
                {
                    n += 1;
                }
            }
        }
    }
    Ok(n)
}

/// A longer look's facts: the same names as the first looks' (`sol`,
/// `sol_start`, `base_raw`, `supply`, `sol_usd`, `reserve_usd`, `minutes`).
pub fn facts(
    g: &cs::Graduation,
    acc: [Option<u64>; 4],
    sol_usd: Option<(f64, &str)>,
    now: DateTime<Utc>,
) -> Value {
    let [base, quote, supply, _lp] = acc;
    let round2 = |v: f64| (v * 100.0).round() / 100.0;
    let sol = quote.map(live::sol);
    json!({
        "minutes": (now - g.graduated_at).num_minutes(),
        "sol_start": round2(live::sol(g.quote_raw as u64)),
        "sol": sol.map(round2),
        "base_raw": base.map(|b| b.to_string()),
        "supply": supply.map(|s| s.to_string()),
        "sol_usd": sol_usd.map(|p| round2(p.0)),
        "sol_usd_source": sol_usd.map(|p| p.1),
        "reserve_usd": sol.zip(sol_usd).map(|(s, p)| (2.0 * s * p.0).round()),
        "light": true,
    })
}
