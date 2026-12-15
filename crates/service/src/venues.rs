//! The venue report (Phase 5, 5.5): which venue to add next. For tokens
//! that pass every screen except the venue rule (the screen only looks at
//! pools on a venue the engine models), it sums per DEX the 24 h volume and
//! depth of the pools that would qualify, and counts the tokens. It also
//! shows the measured credit cost of keeping every pool fresh, and the
//! SOL↔USDC hop quotes (external, not modelled).
//!
//! A pool qualifies when it passes every rule except `canonical` (whether
//! it is its token's deepest or busiest pool depends on the other venues);
//! `canonical_tokens` counts the tokens whose qualifying pool on a DEX is
//! also canonical. PumpSwap pools use their latest screen (it includes the
//! on-chain LP check); other pools are screened on stored facts, spending
//! nothing.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use mb_store::dexes::{self, ReportPool};
use mb_store::mind::ScreenInputs;
use serde::Serialize;
use serde_json::{Value, json};

use crate::screen;
use crate::{Result, Service};

/// The ledger client the pool refresh charges (the brain's `pools` module).
pub const REFRESH_CLIENT: &str = "pools";
/// Rules the report leaves out (see the module notes).
pub const IGNORED: &[&str] = &["canonical"];

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct VenueRow {
    /// CoinGecko's DEX id.
    pub dex: String,
    /// Our venue, when the DEX is one.
    pub venue: Option<String>,
    /// "exact", "external" or "none".
    pub support: String,
    /// Tokens with a qualifying pool here.
    pub tokens: usize,
    /// Tokens whose qualifying pool here is also their deepest or busiest.
    pub canonical_tokens: usize,
    /// Qualifying pools, and every known pool of tracked tokens here.
    pub pools: usize,
    pub pools_known: usize,
    /// Sums over the qualifying pools (CoinGecko, USD).
    pub volume_h24_usd: f64,
    pub depth_usd: f64,
}

fn plain(m: &str) -> bool {
    m == mb_types::known::WSOL.to_string()
        || m == mb_types::known::USDC.to_string()
        || m == "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB"
}

fn traded(p: &ReportPool) -> Option<&str> {
    if !plain(&p.base_mint) {
        Some(&p.base_mint)
    } else if !plain(&p.quote_mint) {
        Some(&p.quote_mint)
    } else {
        None
    }
}

/// A screen's verdicts (stored JSON): (pass ignoring [`IGNORED`], canonical).
fn from_stored(rules: &Value) -> (bool, bool) {
    let mut ok = true;
    let mut canonical = true;
    for v in rules.as_array().into_iter().flatten() {
        let pass = v["pass"].as_bool().unwrap_or(false);
        match v["rule"].as_str() {
            Some(r) if IGNORED.contains(&r) => canonical &= pass,
            _ => ok &= pass,
        }
    }
    (ok, canonical)
}

/// The report from stored rows: every pool of the tracked tokens, the
/// latest token facts, and the latest screens.
pub fn report(
    pools: &[ReportPool],
    facts: &HashMap<
        String,
        (
            Option<mb_store::mind::TokenInfoRow>,
            Option<dexes::HoldersRow>,
        ),
    >,
    screens: &HashMap<String, (i64, bool, Value)>,
    cfg: &screen::Config,
    now: DateTime<Utc>,
) -> anyhow::Result<Vec<VenueRow>> {
    let mut by_token: HashMap<&str, Vec<&ReportPool>> = HashMap::new();
    for p in pools {
        if let Some(t) = traded(p) {
            by_token.entry(t).or_default().push(p);
        }
    }
    let mut rows: BTreeMap<String, VenueRow> = BTreeMap::new();
    let mut tokens: HashMap<String, HashSet<&str>> = HashMap::new();
    let mut canon: HashMap<String, HashSet<&str>> = HashMap::new();
    for (t, ps) in &by_token {
        let siblings: Vec<(String, Option<f64>)> = ps
            .iter()
            .map(|p| (p.address.clone(), p.reserve_usd))
            .collect();
        let volumes: Vec<(String, Option<f64>)> = ps
            .iter()
            .map(|p| (p.address.clone(), p.volume_h24_usd))
            .collect();
        let (info, holders) = facts.get(*t).cloned().unwrap_or((None, None));
        for p in ps {
            let dex = p.dex.clone().unwrap_or_else(|| "unknown".into());
            let row = rows.entry(dex.clone()).or_insert_with(|| VenueRow {
                dex: dex.clone(),
                venue: p.venue.clone(),
                support: p.support.clone(),
                ..Default::default()
            });
            row.pools_known += 1;
            let (ok, canonical) = match screens.get(&p.address) {
                Some((_, _, rules)) => from_stored(rules),
                None => {
                    let i = ScreenInputs {
                        dex: p.dex.clone(),
                        base_mint: Some(p.base_mint.clone()),
                        quote_mint: Some(p.quote_mint.clone()),
                        created_at: p.created_at,
                        pool_reserve_usd: p.reserve_usd,
                        tx_h1: p.tx_h1,
                        info: info.clone(),
                        holders: holders.clone(),
                        siblings: siblings.clone(),
                        sibling_volumes: volumes.clone(),
                        locked_pct: p
                            .locked_liquidity_pct
                            .map(|l| (l, p.locked_evidence.clone(), now)),
                        found_evidence: json!([]),
                        ..Default::default()
                    };
                    let f = screen::facts(&p.address, &i, None, None, now);
                    let (_, verdicts) = screen::evaluate(cfg, &f)?;
                    let v = serde_json::to_value(&verdicts)?;
                    from_stored(&v)
                }
            };
            if !ok {
                continue;
            }
            row.pools += 1;
            row.volume_h24_usd += p.volume_h24_usd.unwrap_or(0.0);
            row.depth_usd += p.reserve_usd.unwrap_or(0.0);
            tokens.entry(dex.clone()).or_default().insert(t);
            if canonical {
                canon.entry(dex).or_default().insert(t);
            }
        }
    }
    let mut out: Vec<VenueRow> = rows
        .into_values()
        .map(|mut r| {
            r.tokens = tokens.get(&r.dex).map_or(0, |s| s.len());
            r.canonical_tokens = canon.get(&r.dex).map_or(0, |s| s.len());
            r
        })
        .collect();
    out.sort_by(|a, b| {
        b.volume_h24_usd
            .total_cmp(&a.volume_h24_usd)
            .then_with(|| a.dex.cmp(&b.dex))
    });
    Ok(out)
}

impl Service {
    /// The venue report, with the refresh's measured credit cost and the
    /// latest hop quotes. Read-only; spends nothing.
    pub async fn venue_report(&self) -> Result<Value> {
        let pg = &self.store.pg;
        let cfg = crate::settings::load(pg).await?.screen();
        let pools = dexes::report_pools(pg).await?;
        let mut mints: Vec<String> = pools.iter().filter_map(traded).map(String::from).collect();
        mints.sort();
        mints.dedup();
        let facts = dexes::token_facts(pg, &mints).await?;
        let addrs: Vec<String> = pools.iter().map(|p| p.address.clone()).collect();
        let screens = dexes::latest_screens(pg, &addrs).await?;
        let now = Utc::now();
        let rows = report(&pools, &facts, &screens, &cfg, now)?;
        let (c24, n24) = dexes::client_spend(pg, REFRESH_CLIENT, now - Duration::hours(24)).await?;
        let midnight = now.date_naive().and_hms_opt(0, 0, 0).unwrap().and_utc();
        let (ct, nt) = dexes::client_spend(pg, REFRESH_CLIENT, midnight).await?;
        let quotes = dexes::latest_quotes(pg).await?;
        Ok(json!({
            "venues": rows,
            "tokens": mints.len(),
            "pools": pools.len(),
            "screen": cfg.hash(),
            "rules_left_out": IGNORED,
            "refresh_cost": {
                "credits_24h": c24, "calls_24h": n24,
                "credits_today": ct, "calls_today": nt,
                "client": REFRESH_CLIENT,
            },
            "dexes": dexes::list(pg).await?,
            "hop_quotes": quotes,
            "hop_note": "Jupiter quotes for the SOL/USDC hop: an external route, not modelled.",
            "source": "Pool, DEX and market data: CoinGecko. Hop quotes: Jupiter.",
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_store::mind::TokenInfoRow;

    const SOL: &str = "So11111111111111111111111111111111111111112";

    fn pool(
        addr: &str,
        token: &str,
        dex: &str,
        venue: Option<&str>,
        reserve: f64,
        vol: f64,
    ) -> ReportPool {
        ReportPool {
            address: addr.into(),
            dex: Some(dex.into()),
            venue: venue.map(String::from),
            support: if venue.is_some() { "exact" } else { "none" }.into(),
            base_mint: token.into(),
            quote_mint: SOL.into(),
            tier: "cold".into(),
            reserve_usd: Some(reserve),
            volume_h24_usd: Some(vol),
            tx_h1: Some(50),
            created_at: Some(Utc::now() - Duration::days(3)),
            locked_liquidity_pct: None,
            locked_evidence: None,
            listed_evidence: None,
        }
    }

    fn clean() -> (Option<TokenInfoRow>, Option<dexes::HoldersRow>) {
        (
            Some(TokenInfoRow {
                gt_score: Some(50.0),
                top10_pct: Some(20.0),
                mint_authority: Some(false),
                freeze_authority: Some(false),
                honeypot: None,
                evidence: Some(vec![1; 32]),
                event_time: Utc::now(),
            }),
            Some((
                json!([{"address": "w", "pct": 5.0}]),
                Some(vec![2; 32]),
                Utc::now(),
            )),
        )
    }

    #[test]
    fn qualifying_tokens_are_counted_per_venue() {
        let pools = vec![
            // Token A: clean; deepest on Raydium, busiest on Meteora.
            pool("a1", "A", "raydium", None, 300_000.0, 50_000.0),
            pool("a2", "A", "meteora-damm-v2", None, 40_000.0, 900_000.0),
            pool("a3", "A", "pumpswap", Some("pumpswap"), 30_000.0, 10_000.0),
            // Token B: clean, Raydium only; one pool too shallow.
            pool("b1", "B", "raydium", None, 50_000.0, 20_000.0),
            pool("b2", "B", "raydium", None, 500.0, 100.0),
            // Token C: a live mint authority fails it everywhere.
            pool("c1", "C", "raydium", None, 900_000.0, 900_000.0),
            // Token D: Raydium reports most liquidity unlocked.
            pool("d1", "D", "raydium", None, 80_000.0, 30_000.0),
        ];
        let mut pools = pools;
        pools[6].locked_liquidity_pct = Some(10.0);
        let mut facts = HashMap::new();
        for t in ["A", "B", "D"] {
            facts.insert(t.to_string(), clean());
        }
        let mut bad = clean();
        bad.0.as_mut().unwrap().mint_authority = Some(true);
        facts.insert("C".to_string(), bad);
        // A's PumpSwap pool has a screen that failed only `canonical`.
        let mut screens = HashMap::new();
        screens.insert(
            "a3".to_string(),
            (
                9,
                false,
                json!([{"rule": "lp_burned", "pass": true}, {"rule": "canonical", "pass": false}]),
            ),
        );
        let r = report(
            &pools,
            &facts,
            &screens,
            &screen::Config::default(),
            Utc::now(),
        )
        .unwrap();
        let get = |d: &str| r.iter().find(|x| x.dex == d).unwrap().clone();
        let ray = get("raydium");
        assert_eq!((ray.tokens, ray.pools, ray.pools_known), (2, 2, 5));
        assert_eq!(ray.canonical_tokens, 2, "A's and B's deepest pools");
        assert_eq!(ray.volume_h24_usd, 70_000.0);
        assert_eq!(ray.depth_usd, 350_000.0);
        assert_eq!(ray.support, "none");
        let met = get("meteora-damm-v2");
        assert_eq!(
            (met.tokens, met.canonical_tokens),
            (1, 1),
            "A's busiest pool"
        );
        let ps = get("pumpswap");
        assert_eq!((ps.tokens, ps.canonical_tokens), (1, 0));
        assert_eq!(ps.venue.as_deref(), Some("pumpswap"));
        // Busiest venue first.
        assert_eq!(r[0].dex, "meteora-damm-v2");
    }
}
