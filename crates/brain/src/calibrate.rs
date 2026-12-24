//! Fee calibration, off the hot path: the fee rates a PumpSwap pool charges
//! vary (flat tiers, market-cap tiers, boost pools), so the brain reads them
//! from a recent swap in each hot pool and hands them to the engine, which
//! refuses to trade a pool whose fees it does not know.
//!
//! Per pool: one `getSignaturesForAddress`, then `getTransaction` on recent
//! signatures until one carries a swap event (at most `MAX_TX`). Each hot
//! pool is re-read every 30 minutes; new pools right away.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use mb_contracts::ToEngine;
use mb_contracts::exec::{FeeBps, PoolParams};
use mb_perceive::solana::pumpswap::{SwapEvent, decode_swap_event};
use mb_perceive::solana::rpc::Rpc;
use mb_service::Status;
use mb_store::Store;
use mb_types::{InstrumentId, now_us};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::engine_link::ParamsCache;
use crate::registry::{PoolInfo, Shared};

const EVERY_US: i64 = 30 * 60 * 1_000_000;
const RETRY_US: i64 = 5 * 60 * 1_000_000;
/// Pools calibrated per round (a round every 20 s), to spread RPC calls.
const PER_ROUND: usize = 3;
const MAX_TX: usize = 4;

pub struct Ctx {
    pub rpc: Rpc,
    pub reg: Shared,
    pub store: Store,
    pub status: Arc<RwLock<Status>>,
    pub ctl: mpsc::Sender<ToEngine>,
    pub params: ParamsCache,
}

pub async fn run(c: Ctx) {
    // When each pool is due next.
    let mut due: HashMap<InstrumentId, i64> = HashMap::new();
    let mut tick = tokio::time::interval(Duration::from_secs(20));
    loop {
        tick.tick().await;
        let now = now_us();
        let hot: Vec<PoolInfo> = c
            .reg
            .tier("hot")
            .into_iter()
            .filter(|p| p.dex == "pumpswap")
            .collect();
        let mut todo: Vec<&PoolInfo> = hot
            .iter()
            .filter(|p| due.get(&p.id).is_none_or(|&t| t <= now))
            .collect();
        // Never-calibrated pools first.
        todo.sort_by_key(|p| due.get(&p.id).copied().unwrap_or(i64::MIN));
        let (mut tried, mut failed, mut last_error) = (0, 0, None);
        for p in todo.into_iter().take(PER_ROUND) {
            tried += 1;
            match calibrate(&c, p).await {
                Ok(Some(params)) => {
                    tracing::debug!(pool = %p.symbol, fees = ?params.fees, "fees calibrated");
                    c.params.write().unwrap().insert(p.id, params.clone());
                    // The cache is resent on every new connection, so a full
                    // or idle queue loses nothing that matters.
                    let _ = c.ctl.try_send(ToEngine::PoolParams(params));
                    due.insert(p.id, now + EVERY_US);
                }
                Ok(None) => {
                    due.insert(p.id, now + RETRY_US);
                }
                Err(e) => {
                    tracing::warn!(pool = %p.symbol, error = %e, "fee calibration failed");
                    due.insert(p.id, now + RETRY_US);
                    failed += 1;
                    last_error = Some(e.to_string());
                }
            }
        }
        let n = c.params.read().unwrap().len();
        report(&mut c.status.write().unwrap(), n, tried, failed, last_error);
    }
}

/// The calibration feed after a round: up while calibration works (or has
/// nothing due), down with the reason when every pool tried this round
/// failed. A round runs every 20 s, so the feed is stale only if they stop.
fn report(
    st: &mut mb_service::Status,
    known: usize,
    tried: usize,
    failed: usize,
    last_error: Option<String>,
) {
    let line = format!("{known} pools with known fees");
    match last_error {
        Some(e) if failed == tried => {
            st.set_feed("calibration", "down", format!("{line}; failing: {e}"))
        }
        _ => st.set_feed("calibration", "up", line),
    }
    let f = st.feed("calibration", 120.0);
    f.events += (tried - failed) as u64;
    f.last_event_at = Some(now_us());
}

/// The fee rates of one pool, from its most recent swap that reports them.
async fn calibrate(c: &Ctx, p: &PoolInfo) -> anyhow::Result<Option<PoolParams>> {
    let sigs = c
        .rpc
        .call(
            "getSignaturesForAddress",
            json!([p.address, {"limit": 10, "commitment": "confirmed"}]),
        )
        .await?;
    let sigs = sigs.as_array().cloned().unwrap_or_default();
    for s in sigs
        .iter()
        .filter(|s| s["err"].is_null())
        .filter_map(|s| s["signature"].as_str())
        .take(MAX_TX)
    {
        let params = json!([s, {
            "encoding": "json",
            "maxSupportedTransactionVersion": mb_types::MAX_TX_VERSION,
            "commitment": "confirmed",
        }]);
        let started = std::time::Instant::now();
        let tx = c.rpc.call("getTransaction", params.clone()).await?;
        let Some(ev) = swap_in(&tx, &p.address) else {
            continue;
        };
        let latency_ms = started.elapsed().as_millis() as i32;
        let bytes = serde_json::to_vec(&tx)?;
        let evidence = c
            .store
            .evidence
            .put(mb_store::NewEvidence {
                source: "solana_rpc",
                endpoint: "getTransaction",
                params,
                status: 200,
                fetched_at: chrono::Utc::now(),
                latency_ms: Some(latency_ms),
                items: 1,
                bytes: &bytes,
            })
            .await;
        if let Err(e) = evidence {
            // A number the engine prices with must trace to evidence.
            anyhow::bail!("storing calibration evidence: {e}");
        }
        let bps = |v: u64| u16::try_from(v).unwrap_or(u16::MAX);
        let sandwich_rate_bps = sandwich_rate(c, &p.address).await;
        return Ok(Some(PoolParams {
            id: p.id,
            fees: FeeBps {
                lp: bps(ev.fees.lp_bps),
                protocol: bps(ev.fees.protocol_bps),
                creator: bps(ev.fees.creator_bps),
            },
            fees_source: "swap_event".into(),
            base_supply: 0,
            at: now_us(),
            sandwich_rate_bps,
        }));
    }
    Ok(None)
}

/// How often other traders' buys in `pool` were sandwiched over the last
/// 24 hours, in bps, from its recorded trades (0 with too few to tell).
async fn sandwich_rate(c: &Ctx, pool: &str) -> u32 {
    let rows: Vec<(i64, String, i16)> = sqlx::query_as(
        "SELECT block, trader, side FROM trades
         WHERE pool = $1 AND event_time > now() - interval '24 hours'
           AND block IS NOT NULL AND trader IS NOT NULL",
    )
    .bind(pool)
    .fetch_all(&c.store.pg)
    .await
    .unwrap_or_default();
    let (victims, buys) = sandwiches(&rows);
    if buys < MIN_BUYS_FOR_SANDWICH_RATE {
        return 0;
    }
    (victims * 10_000 / buys) as u32
}

/// Buys needed before a pool's sandwich rate is believed.
const MIN_BUYS_FOR_SANDWICH_RATE: u64 = 50;

/// (sandwiched buys, all buys) among trades given as (block, trader, side:
/// 1 buy, -1 sell). A sandwich: in one block, a trader both buys and sells,
/// and other traders buy; each of their buys is a victim. Trades in a block
/// carry no order here, so this counts the pattern, not proven front-runs.
pub(crate) fn sandwiches(rows: &[(i64, String, i16)]) -> (u64, u64) {
    use std::collections::{HashMap, HashSet};
    let mut by_block: HashMap<i64, Vec<(&str, i16)>> = HashMap::new();
    for (b, t, s) in rows {
        by_block.entry(*b).or_default().push((t, *s));
    }
    let (mut victims, mut buys) = (0, 0);
    for trades in by_block.values() {
        let attackers: HashSet<&str> = trades
            .iter()
            .filter(|(t, s)| *s == 1 && trades.iter().any(|(u, v)| u == t && *v == -1))
            .map(|(t, _)| *t)
            .collect();
        for (t, s) in trades {
            if *s != 1 {
                continue;
            }
            buys += 1;
            if !attackers.is_empty() && !attackers.contains(t) {
                victims += 1;
            }
        }
    }
    (victims, buys)
}

/// The swap event for `pool` among a transaction's inner instructions.
fn swap_in(tx: &Value, pool: &str) -> Option<SwapEvent> {
    tx["meta"]["innerInstructions"]
        .as_array()?
        .iter()
        .filter_map(|i| i["instructions"].as_array())
        .flatten()
        .filter_map(|ix| ix["data"].as_str())
        .filter_map(|d| bs58::decode(d).into_vec().ok())
        .filter_map(|d| decode_swap_event(&d))
        .find(|e| e.pool.to_string() == pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_swap_event_for_its_pool() {
        let hex = include_str!("../../perceive/tests/fixtures/pumpswap_sell_event.hex");
        let data: Vec<u8> = (0..hex.trim().len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex.trim()[i..i + 2], 16).unwrap())
            .collect();
        let ev = decode_swap_event(&data).unwrap();
        let tx = json!({"meta": {"innerInstructions": [
            {"index": 0, "instructions": [
                {"data": "3Bxs4h24hBtQy9rw"},
                {"data": bs58::encode(&data).into_string()},
            ]},
        ]}});
        let got = swap_in(&tx, &ev.pool.to_string()).unwrap();
        assert_eq!(got.fees.lp_bps, ev.fees.lp_bps);
        assert!(swap_in(&tx, "11111111111111111111111111111111").is_none());
    }
}

#[cfg(test)]
mod sandwich_tests {
    use super::sandwiches;

    fn t(block: i64, trader: &str, side: i16) -> (i64, String, i16) {
        (block, trader.to_string(), side)
    }

    #[test]
    fn a_planted_sandwich_is_found_and_ordinary_trading_is_not() {
        let rows = vec![
            // Block 1: the bot buys, two traders buy, the bot sells.
            t(1, "bot", 1),
            t(1, "alice", 1),
            t(1, "bob", 1),
            t(1, "bot", -1),
            // Block 2: ordinary buys and a sale by someone else.
            t(2, "carol", 1),
            t(2, "dave", -1),
            // Block 3: a trader who buys and sells alone victimises nobody.
            t(3, "erin", 1),
            t(3, "erin", -1),
        ];
        // Buys: bot, alice, bob, carol, erin = 5; victims: alice and bob.
        assert_eq!(sandwiches(&rows), (2, 5));
        assert_eq!(sandwiches(&rows[4..]), (0, 2));
    }
}
