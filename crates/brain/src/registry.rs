//! Tracked pools by instrument id, shared by every brain task.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use mb_contracts::InstrumentDef;
use mb_types::{InstrumentId, Pubkey};
use tokio::sync::watch;

#[derive(Clone, Debug)]
pub struct PoolInfo {
    pub id: InstrumentId,
    pub address: String,
    pub dex: String,
    pub symbol: String,
    pub base_mint: String,
    pub quote_mint: String,
    pub base_decimals: Option<u8>,
    pub quote_decimals: Option<u8>,
    pub tier: String,
    pub base_vault: Option<Pubkey>,
    pub quote_vault: Option<Pubkey>,
    pub tx_h1: u32,
    pub created_at: Option<i64>,
    /// CoinGecko's depth and 24 h volume (USD), for ranking a token's pools.
    pub reserve_usd: Option<f64>,
    pub volume_h24_usd: Option<f64>,
}

impl PoolInfo {
    /// What the event log records about the pool. Two infos that give the
    /// same value describe the pool the same way to features.
    pub fn info(&self) -> Option<mb_contracts::InstrumentInfo> {
        Some(mb_contracts::InstrumentInfo {
            def: self.def()?,
            created_at: self.created_at,
            tier: self.tier.clone(),
        })
    }

    pub fn def(&self) -> Option<InstrumentDef> {
        Some(InstrumentDef {
            id: self.id,
            pool: self.address.parse().ok()?,
            base_mint: self.base_mint.parse().ok()?,
            quote_mint: self.quote_mint.parse().ok()?,
            base_decimals: self.base_decimals.unwrap_or(0),
            quote_decimals: self.quote_decimals.unwrap_or(0),
            dex: self.dex.clone(),
            symbol: self.symbol.clone(),
        })
    }
}

#[derive(Default)]
pub struct Registry {
    pub by_id: HashMap<InstrumentId, PoolInfo>,
    pub by_addr: HashMap<String, InstrumentId>,
}

/// Shared registry plus a generation counter that bumps on every change.
#[derive(Clone)]
pub struct Shared {
    pub inner: Arc<RwLock<Registry>>,
    pub generation: watch::Sender<u64>,
    /// What the chain feed may watch (see [`crate::feedset`]).
    pub feed_limits: Arc<RwLock<crate::feedset::Limits>>,
}

impl Shared {
    pub fn new() -> Self {
        Shared {
            inner: Arc::new(RwLock::new(Registry::default())),
            generation: watch::channel(0).0,
            feed_limits: Default::default(),
        }
    }

    /// The pools the chain feed watches: the hot PumpSwap pools, plus the
    /// next best PumpSwap pools of each hot token, within the limits.
    pub fn feed_pools(&self) -> Vec<PoolInfo> {
        let limits = *self.feed_limits.read().unwrap();
        let r = self.inner.read().unwrap();
        let mut hot: Vec<&PoolInfo> = r.by_id.values().filter(|p| p.tier == "hot").collect();
        hot.sort_by(|a, b| b.tx_h1.cmp(&a.tx_h1).then_with(|| a.id.0.cmp(&b.id.0)));
        let all: Vec<&PoolInfo> = r.by_id.values().collect();
        crate::feedset::choose(&hot, &all, limits)
            .into_iter()
            .cloned()
            .collect()
    }

    pub fn bump(&self) {
        self.generation.send_modify(|g| *g += 1);
    }

    pub fn pool_of(&self, id: InstrumentId) -> Option<String> {
        self.inner
            .read()
            .unwrap()
            .by_id
            .get(&id)
            .map(|p| p.address.clone())
    }

    pub fn id_of(&self, addr: &str) -> Option<InstrumentId> {
        self.inner.read().unwrap().by_addr.get(addr).copied()
    }

    pub fn tier(&self, tier: &str) -> Vec<PoolInfo> {
        let r = self.inner.read().unwrap();
        let mut v: Vec<PoolInfo> = r
            .by_id
            .values()
            .filter(|p| p.tier == tier)
            .cloned()
            .collect();
        v.sort_by_key(|p| std::cmp::Reverse(p.tx_h1));
        v
    }

    pub fn defs(&self) -> Vec<InstrumentDef> {
        self.inner
            .read()
            .unwrap()
            .by_id
            .values()
            .filter_map(|p| p.def())
            .collect()
    }
}
