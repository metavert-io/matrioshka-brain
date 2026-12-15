//! Live on-chain state for hot pools: PumpSwap vault balances over Helius
//! account subscriptions, plus Solana network conditions.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use mb_contracts::{Body, Event, EvidenceRef, Gap, NetworkStat, PoolReserves, Source};
use mb_perceive::batch::StreamBatcher;
use mb_perceive::solana::{
    pumpswap,
    rpc::{self, Rpc},
    token_account_amount, ws as sws,
};
use mb_service::Status;
use mb_store::{Store, universe as uni};
use mb_types::{InstrumentId, Pubkey, now_us};
use tokio::sync::{mpsc, watch};

use crate::registry::Shared;
use crate::universe::event;

pub struct SolCtx {
    pub rpc: Rpc,
    pub ws_url: String,
    pub reg: Shared,
    pub store: Store,
    pub emit: mpsc::Sender<Event>,
    pub status: Arc<RwLock<Status>>,
    pub meter: Arc<mb_perceive::solana::meter::UsageMeter>,
    /// Set while the engine's own feed is up: this stream then stands by
    /// (subscribes to nothing) and keeps seeding balances for the engine.
    pub feed_live: Arc<std::sync::atomic::AtomicBool>,
    /// Asks for every balance to be re-read (and sent).
    pub reseed: Arc<tokio::sync::Notify>,
}

#[derive(Clone, Copy)]
struct Side {
    id: InstrumentId,
    base: bool,
}

#[derive(Default, Clone, Copy)]
struct Reserves {
    base: Option<u64>,
    quote: Option<u64>,
    /// Slot each balance was read at; an older reading never replaces a newer one.
    base_slot: u64,
    quote_slot: u64,
    base_dec: u8,
    quote_dec: u8,
    /// The pool's virtual quote reserves, from its account (see
    /// `PoolReserves::virtual_quote`).
    virtual_quote: i64,
}

impl Reserves {
    /// Takes a vault balance read at `slot`; false if it is older than what we hold.
    fn set(&mut self, base: bool, amount: u64, slot: u64) -> bool {
        let (v, s) = if base {
            (&mut self.base, &mut self.base_slot)
        } else {
            (&mut self.quote, &mut self.quote_slot)
        };
        if v.is_some() && slot < *s {
            return false;
        }
        *v = Some(amount);
        *s = slot;
        true
    }

    fn slot(&self) -> u64 {
        self.base_slot.max(self.quote_slot)
    }

    fn body(&self) -> Option<Body> {
        let (b, q) = (self.base?, self.quote?);
        Some(Body::PoolReserves(PoolReserves {
            slot: self.slot(),
            base_raw: b,
            quote_raw: q,
            price_quote: pumpswap::spot_price(
                b,
                q,
                self.virtual_quote,
                self.base_dec,
                self.quote_dec,
            ),
            virtual_quote: self.virtual_quote,
        }))
    }
}

/// A new subscription set from the resolver, with opening balances for the
/// vaults it adds.
struct Plan {
    map: HashMap<Pubkey, Side>,
    decimals: Vec<(InstrumentId, u8, u8)>,
    /// (vault, balance, slot read at, the stored response it came from)
    seeds: Vec<(Pubkey, u64, u64, Option<EvidenceRef>)>,
    /// Pools whose virtual quote reserves changed: (pool, value, the stored
    /// response it came from).
    virtuals: Vec<(InstrumentId, i64, Option<EvidenceRef>)>,
    seed_at: i64,
}

/// The hot loop only turns account updates into events. Everything that waits
/// on RPC (resolving vaults, seeding balances, network stats) runs in other
/// tasks, so a slow or rate-limited call never delays a streamed update.
pub async fn run(ctx: SolCtx, mut shutdown: watch::Receiver<bool>) {
    let ctx = Arc::new(ctx);
    {
        let mut s = ctx.status.write().unwrap();
        s.feed("solana_ws", 30.0);
        s.feed("solana_rpc", 180.0);
    }
    // Child tasks stop with this one: they hold the event sender, and the
    // recorder only finishes once every sender is gone.
    let mut children = crate::tasks::Children::default();
    children.spawn({
        let ctx = ctx.clone();
        async move {
            let mut t = tokio::time::interval(Duration::from_secs(60));
            let mut cursor = 0usize;
            loop {
                t.tick().await;
                network(&ctx).await;
                pool_fees(&ctx, &mut cursor).await;
            }
        }
    });
    let (wanted_tx, wanted_rx) = watch::channel::<Vec<Pubkey>>(vec![]);
    let (out_tx, mut out_rx) = mpsc::channel(8192);
    children.spawn(sws::run(
        ctx.ws_url.clone(),
        wanted_rx,
        out_tx,
        Some(ctx.meter.clone()),
    ));
    let (plan_tx, mut plan_rx) = mpsc::channel::<Plan>(4);
    let reseed = ctx.reseed.clone();
    children.spawn(resolver(ctx.clone(), wanted_tx, plan_tx, reseed.clone()));

    let mut batcher = StreamBatcher::new(
        ctx.store.evidence.clone(),
        "solana_ws",
        "helius:accountSubscribe",
    );
    let mut vault_map: HashMap<Pubkey, Side> = HashMap::new();
    let mut reserves: HashMap<InstrumentId, Reserves> = HashMap::new();
    let mut close = tokio::time::interval(Duration::from_secs(15));
    loop {
        tokio::select! {
            biased;
            _ = shutdown.changed() => {
                batcher.finish().await;
                return;
            }
            m = out_rx.recv() => {
                let Some(m) = m else { return };
                match m {
                    sws::AccountOut::Connected { accounts } => {
                        ctx.status.write().unwrap().set_feed("solana_ws", "up", format!("{accounts} vault accounts"));
                    }
                    sws::AccountOut::Disconnected { reason, at } => {
                        tracing::warn!(reason, "solana account stream disconnected");
                        ctx.status.write().unwrap().set_feed("solana_ws", "down", reason.clone());
                        let _ = ctx.emit.send(event(Source::Derived, None, at, at, None, Body::Gap(Gap { feed: "solana_ws".into(), missing: None, reason }))).await;
                        for r in reserves.values_mut() { r.base = None; r.quote = None; }
                        reseed.notify_one();
                        batcher.flush();
                    }
                    sws::AccountOut::Update { account, slot, data, raw, received_at } => {
                        let Some(side) = vault_map.get(&account).copied() else { continue };
                        let Some(amount) = token_account_amount(&data) else { continue };
                        let ev = batcher.push(raw.as_bytes(), received_at);
                        let r = reserves.entry(side.id).or_default();
                        if !r.set(side.base, amount, slot) { continue }
                        if let Some(body) = r.body() {
                            let _ = ctx.emit.send(event(Source::SolanaWs, Some(side.id), received_at, received_at, Some(ev), body)).await;
                            ctx.status.write().unwrap().feed_event("solana_ws", received_at);
                        }
                    }
                }
            }
            _ = close.tick() => batcher.close_stale(now_us()),
            p = plan_rx.recv() => {
                let Some(p) = p else { return };
                vault_map = p.map;
                reserves.retain(|id, _| vault_map.values().any(|s| s.id == *id));
                for (id, bd, qd) in p.decimals {
                    let r = reserves.entry(id).or_default();
                    r.base_dec = bd;
                    r.quote_dec = qd;
                }
                // Per pool, the evidence of the last reading taken.
                let mut touched: Vec<(InstrumentId, Option<EvidenceRef>)> = vec![];
                for (id, v, ev) in p.virtuals {
                    let Some(r) = reserves.get_mut(&id) else { continue };
                    if r.virtual_quote != v {
                        r.virtual_quote = v;
                        touched.retain(|(x, _)| *x != id);
                        touched.push((id, ev));
                    }
                }
                for (k, amount, slot, ev) in p.seeds {
                    let Some(side) = vault_map.get(&k).copied() else { continue };
                    let r = reserves.entry(side.id).or_default();
                    // A streamed update may already be newer than this seed.
                    if r.set(side.base, amount, slot) {
                        touched.retain(|(id, _)| *id != side.id);
                        touched.push((side.id, ev));
                    }
                }
                for (id, ev) in touched {
                    if let Some(body) = reserves[&id].body() {
                        let _ = ctx.emit.send(event(Source::SolanaRpc, Some(id), p.seed_at, p.seed_at, ev, body)).await;
                    }
                }
            }
        }
    }
}

/// Keeps the subscription set in step with the feed set (hot PumpSwap pools
/// and each hot token's next best, see `feedset`): resolves
/// vaults from pool accounts, seeds balances, hands the hot loop a new plan
/// and then updates the stream's subscriptions.
async fn resolver(
    ctx: Arc<SolCtx>,
    wanted_tx: watch::Sender<Vec<Pubkey>>,
    plan_tx: mpsc::Sender<Plan>,
    reseed: Arc<tokio::sync::Notify>,
) {
    let mut gen_rx = ctx.reg.generation.subscribe();
    let mut tick = tokio::time::interval(Duration::from_secs(60));
    let mut current: HashMap<Pubkey, Side> = HashMap::new();
    // Last virtual quote reserves sent per pool; sent again after a reseed.
    let mut virtuals: HashMap<InstrumentId, i64> = HashMap::new();
    loop {
        let mut seed_all = false;
        tokio::select! {
            _ = gen_rx.changed() => {}
            _ = tick.tick() => {}
            _ = reseed.notified() => seed_all = true,
        }
        resolve_vaults(&ctx).await;
        // The feed set: hot PumpSwap pools and each hot token's next best.
        let hot: Vec<_> = ctx.reg.feed_pools();
        let mut map = HashMap::new();
        let mut decimals = vec![];
        for p in &hot {
            if let (Some(b), Some(q)) = (p.base_vault, p.quote_vault) {
                map.insert(
                    b,
                    Side {
                        id: p.id,
                        base: true,
                    },
                );
                map.insert(
                    q,
                    Side {
                        id: p.id,
                        base: false,
                    },
                );
                decimals.push((
                    p.id,
                    p.base_decimals.unwrap_or(6),
                    p.quote_decimals.unwrap_or(9),
                ));
            }
        }
        if seed_all {
            virtuals.clear();
        }
        let changed_v = refresh_virtuals(&ctx, &hot, &mut virtuals).await;
        let mut added: Vec<Pubkey> = if seed_all {
            map.keys().copied().collect()
        } else {
            map.keys()
                .filter(|k| !current.contains_key(*k))
                .copied()
                .collect()
        };
        // On standby the brain's balances stop moving: a pool whose virtual
        // reserves changed is read again, so the reading it sends is current
        // (an old slot would be ignored downstream, virtual change and all).
        if ctx.feed_live.load(std::sync::atomic::Ordering::Relaxed) {
            for (id, _, _) in &changed_v {
                for (k, side) in &map {
                    if side.id == *id && !added.contains(k) {
                        added.push(*k);
                    }
                }
            }
        }
        if added.is_empty() && map.len() == current.len() && changed_v.is_empty() {
            continue;
        }
        let mut seeds = vec![];
        for chunk in added.chunks(100) {
            match ctx.rpc.multiple_accounts_raw(chunk).await {
                Ok(raw) => {
                    bump_rpc(&ctx);
                    let (slot, accts) = rpc::parse_multiple_accounts(&raw.result);
                    let keys: Vec<String> = chunk.iter().map(|k| k.to_string()).collect();
                    let hash = store_rpc(
                        &ctx,
                        "getMultipleAccounts",
                        serde_json::json!({ "keys": keys }),
                        &raw.bytes,
                        chunk.len() as i32,
                        raw.latency_ms,
                    )
                    .await;
                    for (i, (k, a)) in chunk.iter().zip(accts).enumerate() {
                        if let Some(amount) = a.and_then(|a| token_account_amount(&a.data)) {
                            // Index = the account's position in the response's `value` array.
                            seeds.push((
                                *k,
                                amount,
                                slot,
                                hash.map(|hash| EvidenceRef {
                                    hash,
                                    index: i as u32,
                                }),
                            ));
                        }
                    }
                }
                Err(e) => tracing::warn!(error = %e, "seeding vault balances failed"),
            }
        }
        current = map.clone();
        let standby = ctx.feed_live.load(std::sync::atomic::Ordering::Relaxed);
        let mut list: Vec<Pubkey> = if standby {
            vec![]
        } else {
            map.keys().copied().collect()
        };
        list.sort();
        let n = map.len();
        if plan_tx
            .send(Plan {
                map,
                decimals,
                seeds,
                virtuals: changed_v,
                seed_at: now_us(),
            })
            .await
            .is_err()
        {
            return;
        }
        wanted_tx.send_if_modified(|w| {
            let changed = *w != list;
            if changed {
                *w = list;
            }
            changed
        });
        // Read before taking the write lock: std's RwLock is not reentrant.
        let paused = standby && engine_paused(&ctx.status);
        ctx.status.write().unwrap().set_detail(
            "solana_ws",
            if paused {
                "standby: the engine's feed is paused at the Helius daily budget until 00:00 UTC"
                    .to_string()
            } else if standby {
                format!("standby: the engine's feed watches {n} vault accounts")
            } else {
                format!("{n} vault accounts")
            },
        );
    }
}

fn engine_paused(status: &std::sync::RwLock<mb_service::Status>) -> bool {
    status
        .read()
        .unwrap()
        .engine
        .stats
        .as_ref()
        .is_some_and(|s| s.feed.state == "budget")
}

/// Reads the hot pools' accounts for their virtual quote reserves, which
/// drift slowly as boost pools trade (~17.6 SOL on about one busy pool in
/// six, Dec 2026). One call per 100 pools a minute. Returns the pools whose
/// value changed since last sent; the response is stored as evidence only
/// then.
async fn refresh_virtuals(
    ctx: &SolCtx,
    hot: &[crate::registry::PoolInfo],
    last: &mut HashMap<InstrumentId, i64>,
) -> Vec<(InstrumentId, i64, Option<EvidenceRef>)> {
    last.retain(|id, _| hot.iter().any(|p| p.id == *id));
    let pools: Vec<(&crate::registry::PoolInfo, Pubkey)> = hot
        .iter()
        .filter(|p| p.base_vault.is_some())
        .filter_map(|p| Some((p, p.address.parse().ok()?)))
        .collect();
    let mut out = vec![];
    for chunk in pools.chunks(100) {
        let keys: Vec<Pubkey> = chunk.iter().map(|(_, k)| *k).collect();
        let raw = match ctx.rpc.multiple_accounts_raw(&keys).await {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(error = %e, "reading pool accounts failed");
                return out;
            }
        };
        bump_rpc(ctx);
        let (_, accts) = rpc::parse_multiple_accounts(&raw.result);
        let mut changed = vec![];
        for (i, ((p, _), a)) in chunk.iter().zip(accts).enumerate() {
            let Some(pool) = a.and_then(|a| pumpswap::decode_pool(&a.data)) else {
                continue;
            };
            // The value is in on-chain quote units; it applies as is only
            // when the chain's quote is ours (always so far for PumpSwap).
            let v = if pool.quote_mint.to_string() == p.quote_mint {
                i64::try_from(pool.virtual_quote).unwrap_or(0)
            } else {
                if pool.virtual_quote != 0 {
                    tracing::warn!(
                        pool = p.address,
                        "virtual reserves on a reversed pool; ignored"
                    );
                }
                0
            };
            if last.get(&p.id) != Some(&v) {
                last.insert(p.id, v);
                changed.push((p.id, v, i as u32));
            }
        }
        if changed.is_empty() {
            continue;
        }
        let names: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
        let hash = store_rpc(
            ctx,
            "getMultipleAccounts",
            serde_json::json!({ "keys": names, "purpose": "virtual_quote" }),
            &raw.bytes,
            chunk.len() as i32,
            raw.latency_ms,
        )
        .await;
        out.extend(
            changed
                .into_iter()
                .map(|(id, v, index)| (id, v, hash.map(|hash| EvidenceRef { hash, index }))),
        );
    }
    out
}

/// Finds and stores vaults for the feed set's pools that lack them.
async fn resolve_vaults(ctx: &SolCtx) {
    let hot: Vec<_> = ctx.reg.feed_pools();
    let missing: Vec<_> = hot
        .iter()
        .filter(|p| p.base_vault.is_none() || p.quote_vault.is_none())
        .collect();
    if missing.is_empty() {
        return;
    }
    let keys: Vec<Pubkey> = missing
        .iter()
        .filter_map(|p| p.address.parse().ok())
        .collect();
    match ctx.rpc.multiple_accounts(&keys).await {
        Ok((_, accts)) => {
            bump_rpc(ctx);
            let mut resolved = 0;
            for (p, a) in missing.iter().zip(accts) {
                let Some(a) = a else { continue };
                let Some(pool) = pumpswap::decode_pool(&a.data) else {
                    tracing::warn!(pool = p.address, "not a PumpSwap pool account");
                    continue;
                };
                // The chain must agree with CoinGecko about what this pool
                // is. CoinGecko always names the long-tail token as base;
                // on-chain the pair may be stored either way round.
                let (ob, oq) = (pool.base_mint.to_string(), pool.quote_mint.to_string());
                let (bv, qv) = if ob == p.base_mint && oq == p.quote_mint {
                    (pool.base_vault, pool.quote_vault)
                } else if ob == p.quote_mint && oq == p.base_mint {
                    (pool.quote_vault, pool.base_vault)
                } else {
                    tracing::warn!(
                        pool = p.address,
                        "on-chain mints disagree with CoinGecko; skipping"
                    );
                    continue;
                };
                let _ =
                    uni::set_vaults(&ctx.store.pg, &p.address, &bv.to_string(), &qv.to_string())
                        .await;
                if let Some(info) = ctx.reg.inner.write().unwrap().by_id.get_mut(&p.id) {
                    info.base_vault = Some(bv);
                    info.quote_vault = Some(qv);
                    resolved += 1;
                }
            }
            // The engine link sends the engine's feed a new plan on a new
            // generation; without it, a newly hot pool's vaults waited for
            // the next universe reload (up to 30 minutes) to be watched.
            if resolved > 0 {
                ctx.reg.bump();
            }
        }
        Err(e) => {
            tracing::warn!(error = %e, "resolving pool vaults failed");
            ctx.status
                .write()
                .unwrap()
                .set_feed("solana_rpc", "down", e.to_string());
        }
    }
}

fn bump_rpc(ctx: &SolCtx) {
    let mut s = ctx.status.write().unwrap();
    s.helius_calls_today += 1;
    s.set_feed("solana_rpc", "up", "");
    s.feed_event("solana_rpc", now_us());
}

async fn network(ctx: &SolCtx) {
    let slot = ctx
        .rpc
        .call_raw(
            "getSlot",
            serde_json::json!([{ "commitment": "confirmed" }]),
        )
        .await;
    let fees = ctx
        .rpc
        .call_raw("getRecentPrioritizationFees", serde_json::json!([]))
        .await;
    let tps = ctx
        .rpc
        .call_raw("getRecentPerformanceSamples", serde_json::json!([1]))
        .await;
    ctx.status.write().unwrap().helius_calls_today += 3;
    let slot = match slot.and_then(|r| Ok((rpc::parse_slot(&r.result)?, r))) {
        Ok(x) => x,
        Err(e) => {
            ctx.status
                .write()
                .unwrap()
                .set_feed("solana_rpc", "down", e.to_string());
            return;
        }
    };
    // The three responses are stored together, one per line; the event cites
    // the bundle (index 0 is getSlot).
    let mut bytes = slot.1.bytes.clone();
    let mut methods = vec!["getSlot"];
    let (mut p50, mut p90, mut tps_v) = (None, None, None);
    if let Ok(f) = &fees {
        (p50, p90) = rpc::parse_priority_fees(&f.result);
        bytes.push(b'\n');
        bytes.extend_from_slice(&f.bytes);
        methods.push("getRecentPrioritizationFees");
    }
    if let Ok(t) = &tps {
        tps_v = rpc::parse_tps(&t.result);
        bytes.push(b'\n');
        bytes.extend_from_slice(&t.bytes);
        methods.push("getRecentPerformanceSamples");
    }
    let evidence = store_rpc(
        ctx,
        &methods.join("+"),
        serde_json::json!({ "methods": methods }),
        &bytes,
        methods.len() as i32,
        slot.1.latency_ms,
    )
    .await;
    let now = now_us();
    let body = Body::Network(NetworkStat {
        slot: slot.0,
        tps: tps_v,
        prio_fee_p50: p50,
        prio_fee_p90: p90,
    });
    let _ = ctx
        .emit
        .send(event(
            Source::SolanaRpc,
            None,
            now,
            now,
            evidence.map(|hash| EvidenceRef { hash, index: 0 }),
            body,
        ))
        .await;
    let mut s = ctx.status.write().unwrap();
    s.set_feed("solana_rpc", "up", format!("slot {}", slot.0));
    s.feed_event("solana_rpc", now);
}

/// Recent priority fees on one hot PumpSwap pool's accounts (the pool and
/// its vaults, which a swap write-locks), a pool per call in turn: what a
/// transaction there must bid. Sent as a network reading tagged with the
/// pool; the engine prices that pool's legs with it.
pub(crate) async fn pool_fees(ctx: &SolCtx, cursor: &mut usize) {
    let pools: Vec<_> = ctx
        .reg
        .tier("hot")
        .into_iter()
        .filter(|p| p.dex == "pumpswap" && p.base_vault.is_some() && p.quote_vault.is_some())
        .collect();
    let Some(p) = pick_next(&pools, cursor) else {
        return;
    };
    let accounts = [
        p.address.clone(),
        p.base_vault.expect("filtered").to_string(),
        p.quote_vault.expect("filtered").to_string(),
    ];
    let r = ctx
        .rpc
        .call_raw("getRecentPrioritizationFees", serde_json::json!([accounts]))
        .await;
    ctx.status.write().unwrap().helius_calls_today += 1;
    let Ok(r) = r else { return };
    let (p50, p90) = rpc::parse_priority_fees(&r.result);
    if p50.is_none() {
        return;
    }
    let slot = r
        .result
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x["slot"].as_u64())
        .max();
    let evidence = store_rpc(
        ctx,
        "getRecentPrioritizationFees",
        serde_json::json!({ "accounts": accounts }),
        &r.bytes,
        1,
        r.latency_ms,
    )
    .await;
    let now = now_us();
    let body = Body::Network(NetworkStat {
        slot: slot.unwrap_or(0),
        tps: None,
        prio_fee_p50: p50,
        prio_fee_p90: p90,
    });
    let _ = ctx
        .emit
        .send(event(
            Source::SolanaRpc,
            Some(p.id),
            now,
            now,
            evidence.map(|hash| EvidenceRef { hash, index: 0 }),
            body,
        ))
        .await;
}

/// The next item in turn, wrapping; `None` when there are none.
fn pick_next<'a, T>(items: &'a [T], cursor: &mut usize) -> Option<&'a T> {
    if items.is_empty() {
        return None;
    }
    let i = *cursor % items.len();
    *cursor = i + 1;
    items.get(i)
}

/// Stores an RPC response (or bundle) as evidence; returns its hash.
async fn store_rpc(
    ctx: &SolCtx,
    endpoint: &str,
    params: serde_json::Value,
    bytes: &[u8],
    items: i32,
    latency_ms: u32,
) -> Option<[u8; 32]> {
    let r = ctx
        .store
        .evidence
        .put(mb_store::NewEvidence {
            source: "solana_rpc",
            endpoint,
            params,
            status: 200,
            fetched_at: chrono::Utc::now(),
            latency_ms: Some(latency_ms as i32),
            items,
            bytes,
        })
        .await;
    match r {
        Ok(h) => Some(h),
        Err(e) => {
            tracing::warn!(endpoint, error = %e, "storing RPC evidence failed");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Reserves;

    /// A seed read before a streamed update must not overwrite it.
    #[test]
    fn older_readings_never_replace_newer_ones() {
        let mut r = Reserves::default();
        assert!(r.set(true, 100, 50)); // streamed at slot 50
        assert!(!r.set(true, 90, 40)); // seed from slot 40 arrives late
        assert_eq!(r.base, Some(100));
        assert!(r.set(false, 7, 45));
        assert_eq!(r.slot(), 50);
        assert!(r.set(true, 110, 50)); // same slot: take the later message
        // After a disconnect clears the state, any fresh reading is taken.
        r.base = None;
        assert!(r.set(true, 80, 10));
    }
}
