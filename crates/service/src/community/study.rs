//! The data the holders-vs-liquidity question needs (holders voted for it
//! before the brain could answer it).
//!
//! - Liquidity: every `MB_COMMUNITY_RESERVES_EVERY_S` seconds (default 900;
//!   0 turns it off) each PumpSwap pool the brain has seen in the last 30
//!   days (at most `MB_COMMUNITY_RESERVES_MAX`, default 300, hot and warm
//!   first) is read from Solana through the community RPC (the public one
//!   unless `MB_COMMUNITY_RPC_URL`; never the brain's Helius key): the pool
//!   account and its two vaults, so `pool_reserves` gets a row per pool with
//!   the slot and the stored answer as evidence. A pool's vaults are learned
//!   from its account on first read and stored in CoinGecko's orientation
//!   (base = the long-tail token), as the brain's Solana feed does; a pool
//!   whose on-chain mints disagree with CoinGecko is skipped.
//! - Holder counts: every `MB_COMMUNITY_HOLDERS_EVERY_S` seconds (default
//!   3600; 0 turns it off) up to `MB_COMMUNITY_HOLDERS_BATCH` (default 8) of
//!   those pools' tokens get 30 days of holder counts from CoinGecko's
//!   `holders_chart` at backfill priority (the governor says no before the
//!   rest of the brain's work goes short), stored in `token_extras` as the
//!   brain's tracked job stores them. Missing first, then older than 3 days.
//!
//! MATRIOSHKA's own pools are left out: the brain never researches it.
//!
//! The readings go straight to the database (where the research tools read
//! them), not through the event log, so a replay doesn't see them.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use chrono::{DateTime, Utc};
use mb_perceive::Priority;
use mb_perceive::coingecko::FetchError;
use mb_perceive::solana::{pumpswap, token_account_amount};
use mb_store::NewEvidence;
use mb_store::community as store;
use mb_store::universe as uni;
use mb_types::Pubkey;
use serde_json::{Value, json};

use super::Community;
use crate::Service;

/// Pools seen within this long are followed.
const WINDOW_DAYS: i64 = 30;
/// Keys per getMultipleAccounts (the RPC's limit).
const MAX_KEYS: usize = 100;
/// A token's holder history is fetched again after this long.
const HOLDERS_STALE_DAYS: i64 = 3;

/// The jobs' settings (environment).
#[derive(Clone, Debug, PartialEq)]
pub struct StudyConfig {
    pub reserves_every: Duration,
    pub max_pools: i64,
    pub holders_every: Duration,
    pub holders_batch: i64,
}

impl StudyConfig {
    pub fn from_env() -> StudyConfig {
        let n = |k: &str, d: u64| {
            std::env::var(k)
                .ok()
                .and_then(|v| v.trim().parse::<u64>().ok())
                .unwrap_or(d)
        };
        StudyConfig {
            reserves_every: Duration::from_secs(n("MB_COMMUNITY_RESERVES_EVERY_S", 900)),
            max_pools: n("MB_COMMUNITY_RESERVES_MAX", 300).min(5_000) as i64,
            holders_every: Duration::from_secs(n("MB_COMMUNITY_HOLDERS_EVERY_S", 3600)),
            holders_batch: n("MB_COMMUNITY_HOLDERS_BATCH", 8).min(100) as i64,
        }
    }
}

/// CoinGecko pacing for the community edition: `MB_CG_PACE_HEAD_H` hours of
/// head start over an even spread of the day's budget (default 1; `off`
/// spends as before, everything at midnight UTC if there is work).
pub fn pacing_from_env() -> Option<f64> {
    parse_pacing(std::env::var("MB_CG_PACE_HEAD_H").ok().as_deref())
}

fn parse_pacing(v: Option<&str>) -> Option<f64> {
    match v.map(str::trim) {
        None | Some("") => Some(1.0),
        Some(s) if s.eq_ignore_ascii_case("off") => None,
        Some(s) => match s.parse::<f64>() {
            Ok(h) if h.is_finite() && h >= 0.0 => Some(h.min(24.0)),
            _ => Some(1.0),
        },
    }
}

/// What a liquidity pass did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Recorded {
    /// Pools whose vaults were learned this pass.
    pub vaults_learned: usize,
    /// Rows written to `pool_reserves`.
    pub rows: usize,
    /// Pools left out this pass (not a PumpSwap pool, mints disagree,
    /// an account missing).
    pub skipped: usize,
}

/// An account's owner and data from a base64 `getMultipleAccounts` entry.
fn account(v: &Value) -> Option<(String, Vec<u8>)> {
    let owner = v["owner"].as_str()?.to_string();
    let data = base64::engine::general_purpose::STANDARD
        .decode(v["data"][0].as_str()?)
        .ok()?;
    Some((owner, data))
}

/// The mint of a token account (its first 32 bytes).
fn token_mint(data: &[u8]) -> Option<String> {
    Some(Pubkey::read(data, 0)?.to_string())
}

/// One liquidity pass: learns missing vaults, then reads every followed
/// pool and its vaults and appends the readings.
pub async fn record_reserves(
    svc: &Service,
    c: &Community,
    max_pools: i64,
) -> anyhow::Result<Recorded> {
    let pg = &svc.store.pg;
    let since = c.now() - chrono::Duration::days(WINDOW_DAYS);
    let mut pools = store::study_pools(pg, since, &c.cfg.mint, max_pools).await?;
    let mut out = Recorded::default();
    let program = mb_types::known::PUMPSWAP_PROGRAM.to_string();

    // Vaults first, for pools that lack them.
    let missing: Vec<usize> = (0..pools.len())
        .filter(|&i| pools[i].base_vault.is_none() || pools[i].quote_vault.is_none())
        .collect();
    let mut unusable = std::collections::HashSet::new();
    for chunk in missing.chunks(MAX_KEYS) {
        let keys: Vec<&str> = chunk.iter().map(|&i| pools[i].address.as_str()).collect();
        let reply = c
            .rpc
            .call(
                "getMultipleAccounts",
                json!([keys, {"encoding": "base64", "commitment": "confirmed"}]),
            )
            .await?;
        let values = reply.result["value"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for (k, &i) in chunk.iter().enumerate() {
            let p = &pools[i];
            let decoded = values
                .get(k)
                .and_then(account)
                .filter(|(owner, _)| *owner == program)
                .and_then(|(_, data)| pumpswap::decode_pool(&data));
            let Some(onchain) = decoded else {
                unusable.insert(i);
                continue;
            };
            let (ob, oq) = (
                onchain.base_mint.to_string(),
                onchain.quote_mint.to_string(),
            );
            let (bv, qv) = if ob == p.base_mint && oq == p.quote_mint {
                (onchain.base_vault, onchain.quote_vault)
            } else if ob == p.quote_mint && oq == p.base_mint {
                (onchain.quote_vault, onchain.base_vault)
            } else {
                tracing::warn!(pool = %p.address, "study: on-chain mints disagree with CoinGecko; skipped");
                unusable.insert(i);
                continue;
            };
            let (bv, qv) = (bv.to_string(), qv.to_string());
            uni::set_vaults(pg, &p.address, &bv, &qv).await?;
            pools[i].base_vault = Some(bv);
            pools[i].quote_vault = Some(qv);
            out.vaults_learned += 1;
        }
    }
    out.skipped += unusable.len();

    // Then every pool with vaults: the pool account (virtual reserves) and
    // its two vaults, three keys a pool.
    let ready: Vec<&store::StudyPool> = pools
        .iter()
        .enumerate()
        .filter(|(i, p)| !unusable.contains(i) && p.base_vault.is_some() && p.quote_vault.is_some())
        .map(|(_, p)| p)
        .collect();
    let mut rows = vec![];
    for chunk in ready.chunks(MAX_KEYS / 3) {
        let mut keys: Vec<&str> = Vec::with_capacity(chunk.len() * 3);
        for p in chunk {
            keys.push(&p.address);
            keys.push(p.base_vault.as_deref().unwrap_or_default());
            keys.push(p.quote_vault.as_deref().unwrap_or_default());
        }
        let params = json!([keys, {"encoding": "base64", "commitment": "confirmed"}]);
        let reply = c.rpc.call("getMultipleAccounts", params.clone()).await?;
        let slot = reply.result["context"]["slot"].as_i64().unwrap_or(0);
        let values = reply.result["value"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let evidence = svc
            .store
            .evidence
            .put(NewEvidence {
                source: "solana",
                endpoint: "getMultipleAccounts",
                params: json!({
                    "network": c.cfg.network.name(),
                    "purpose": "community study: PumpSwap reserves",
                    "params": params,
                }),
                status: 200,
                fetched_at: reply.at,
                latency_ms: Some(reply.latency_ms),
                items: keys.len() as i32,
                bytes: &reply.raw,
            })
            .await?;
        for (k, p) in chunk.iter().enumerate() {
            let at = (&values[..], k, program.as_str(), reply.at, slot, evidence);
            match reading(p, at) {
                Some(r) => rows.push(r),
                None => out.skipped += 1,
            }
        }
    }
    out.rows = store::insert_reserve_readings(pg, &rows).await?;
    Ok(out)
}

/// A pool's reading from its three accounts (pool, base vault, quote vault)
/// at `k * 3` in a getMultipleAccounts answer: `(values, k, the PumpSwap
/// program, received at, slot, evidence)`. `None` when an account is
/// missing, isn't what it should be, or a vault no longer holds the pool's
/// token.
fn reading(
    p: &store::StudyPool,
    (values, k, program, at, slot, evidence): (&[Value], usize, &str, DateTime<Utc>, i64, [u8; 32]),
) -> Option<store::ReserveReading> {
    let get = |j: usize| values.get(k * 3 + j).and_then(account);
    let (owner, data) = get(0)?;
    if owner != program {
        return None;
    }
    let onchain = pumpswap::decode_pool(&data)?;
    let (_, bdata) = get(1)?;
    let (_, qdata) = get(2)?;
    if token_mint(&bdata)? != p.base_mint || token_mint(&qdata)? != p.quote_mint {
        return None;
    }
    let (b, q) = (token_account_amount(&bdata)?, token_account_amount(&qdata)?);
    // Virtual reserves are in on-chain quote units: they apply only when
    // the chain's quote is ours.
    let vq = if onchain.quote_mint.to_string() == p.quote_mint {
        i64::try_from(onchain.virtual_quote).unwrap_or(0)
    } else {
        0
    };
    let dec = |d: Option<i16>| d.and_then(|d| u8::try_from(d).ok());
    let price = match (dec(p.base_decimals), dec(p.quote_decimals)) {
        (Some(bd), Some(qd)) => pumpswap::spot_price(b, q, vq, bd, qd),
        _ => None,
    };
    Some(store::ReserveReading {
        pool: p.address.clone(),
        at,
        slot,
        base_raw: b,
        quote_raw: q,
        price_quote: price,
        virtual_quote: vq,
        evidence,
    })
}

/// `[[unix_s, holders], ...]`, oldest first, from a `holders_chart` answer
/// (the brain's `tracked::holders_chart`, which this crate can't reach).
pub fn holders_chart(doc: &Value) -> Value {
    let mut v: Vec<(i64, i64)> = doc["data"]["attributes"]["token_holders_list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let t = DateTime::parse_from_rfc3339(r.get(0)?.as_str()?).ok()?;
            Some((t.timestamp(), r.get(1)?.as_i64()?))
        })
        .collect();
    v.sort();
    json!(v)
}

/// What a holder-count pass did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Backfilled {
    pub stored: usize,
    pub failed: usize,
    /// The governor said no (the day's backfill share is spent so far).
    pub stopped: bool,
}

/// One holder-count pass: up to `batch` tokens due, at backfill priority.
pub async fn backfill_holders(
    svc: &Service,
    c: &Community,
    batch: i64,
) -> anyhow::Result<Backfilled> {
    let pg = &svc.store.pg;
    let now = c.now();
    let due = store::holders_due(
        pg,
        now - chrono::Duration::days(WINDOW_DAYS),
        &c.cfg.mint,
        now - chrono::Duration::days(HOLDERS_STALE_DAYS),
        batch,
    )
    .await?;
    let mut out = Backfilled::default();
    for mint in due {
        let path = format!("/onchain/networks/solana/tokens/{mint}/holders_chart");
        let q = [("days", "30".to_string())];
        match svc
            .cg
            .get(
                "/onchain/networks/{n}/tokens/{a}/holders_chart",
                &path,
                &q,
                Priority::Backfill,
            )
            .await
        {
            Ok(f) => {
                let at = mb_store::ts(f.received_at);
                store::put_holders_chart(pg, &mint, at, &holders_chart(&f.json), Some(&f.evidence))
                    .await?;
                out.stored += 1;
            }
            Err(FetchError::Denied(d)) => {
                tracing::debug!(reason = %d, "study: holder counts wait for credits");
                out.stopped = true;
                break;
            }
            Err(e) => {
                tracing::debug!(mint = %mint, error = %e, "study: holder counts not fetched");
                // Tried: it waits its turn again rather than going first
                // every pass; earlier data is kept.
                store::put_holders_chart(pg, &mint, now, &json!([]), None).await?;
                out.failed += 1;
            }
        }
    }
    Ok(out)
}

/// Starts both jobs and turns on pacing (the brain's hook calls it).
pub fn start(svc: &Service, c: &Arc<Community>) {
    let cfg = StudyConfig::from_env();
    let pace = pacing_from_env();
    svc.cg.gov.set_pacing(pace);
    tracing::info!(
        reserves_every_s = cfg.reserves_every.as_secs(),
        holders_every_s = cfg.holders_every.as_secs(),
        pace_head_h = ?pace,
        "community study jobs"
    );
    if !cfg.reserves_every.is_zero() {
        let (svc, c, every, max) = (svc.clone(), c.clone(), cfg.reserves_every, cfg.max_pools);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let mut tick = tokio::time::interval(every);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                match record_reserves(&svc, &c, max).await {
                    Ok(r) => tracing::info!(
                        rows = r.rows,
                        vaults_learned = r.vaults_learned,
                        skipped = r.skipped,
                        "study: PumpSwap reserves recorded"
                    ),
                    Err(e) => tracing::warn!(error = %e, "study: recording reserves failed"),
                }
            }
        });
    }
    if !cfg.holders_every.is_zero() && cfg.holders_batch > 0 {
        let (svc, c, every, batch) = (svc.clone(), c.clone(), cfg.holders_every, cfg.holders_batch);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(90)).await;
            let mut tick = tokio::time::interval(every);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                match backfill_holders(&svc, &c, batch).await {
                    Ok(b) => tracing::info!(
                        stored = b.stored,
                        failed = b.failed,
                        stopped = b.stopped,
                        "study: holder counts"
                    ),
                    Err(e) => tracing::warn!(error = %e, "study: holder counts failed"),
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pacing_is_on_by_default_and_can_be_turned_off() {
        assert_eq!(parse_pacing(None), Some(1.0));
        assert_eq!(parse_pacing(Some("")), Some(1.0));
        assert_eq!(parse_pacing(Some("off")), None);
        assert_eq!(parse_pacing(Some("OFF")), None);
        assert_eq!(parse_pacing(Some("2.5")), Some(2.5));
        assert_eq!(parse_pacing(Some("0")), Some(0.0));
        assert_eq!(parse_pacing(Some("99")), Some(24.0));
        assert_eq!(parse_pacing(Some("-3")), Some(1.0));
        assert_eq!(parse_pacing(Some("soon")), Some(1.0));
    }

    #[test]
    fn holders_chart_reads_rows_oldest_first() {
        let doc = json!({"data": {"attributes": {"token_holders_list": [
            ["2026-12-16T00:00:00Z", 120],
            ["2026-12-15T00:00:00Z", 100],
            ["not a time", 5],
            ["2026-12-17T00:00:00Z", "x"],
        ]}}});
        assert_eq!(
            holders_chart(&doc),
            json!([[1_797_292_800, 100], [1_797_379_200, 120]])
        );
        assert_eq!(holders_chart(&json!({})), json!([]));
    }
}
