//! Point-in-time features. The same code runs live (fed by the recorder),
//! in replay (fed by the event log) and in dataset exports, so a feature
//! vector can be recomputed byte for byte from the log.
//!
//! Rules that make that true:
//! - Events are applied in the recorder's order (`seq`, which is also
//!   `available_at` order). Nothing else feeds the state: no clocks, no
//!   registry, no database. Instruments are learned from `Instrument` events.
//! - Snapshots fall on fixed 10-second boundaries `B` of `available_at`. The
//!   snapshot at `B` is taken when the first event with `available_at > B`
//!   arrives, before that event is applied, so it sees exactly the events with
//!   `available_at <= B`. A feature can never see the future.
//! - Windows are measured in `event_time` (when things happened in the
//!   market), clamped to `available_at`. A trade that arrives late lands in
//!   the bucket of when it happened, but only from the moment we knew it.
//! - A `Gap` from feed `brain` (a restart) clears all state, as the restart
//!   itself did live. Any other `Gap`, except CoinGecko's, forgets the last
//!   vault reading, so the next one starts trade flow afresh instead of
//!   showing the whole outage as one giant swap.
//! - On-chain vault readings are ordered by slot: a reading from an older
//!   slot than the last one taken (the confirmed stream lagging the processed
//!   one, say) changes nothing but the reading's age.
//!
//! Per-instrument state lives in a fixed ring of 10-second buckets allocated
//! once per instrument; applying an event does not allocate, except the first
//! time a trader address is seen in a pool. Computing a vector
//! ([`Features::snapshot`], [`Features::vector_at`]) allocates nothing beyond
//! the vectors pushed to the caller's `Vec`.

pub mod regime;
pub mod registry;
pub mod replay;

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use mb_contracts::{Body, Event, Regime, Side};
use mb_types::{InstrumentId, Pubkey, Ts, known};
use serde::{Deserialize, Serialize};

pub use registry::{FEATURES, N};

/// Bucket width and snapshot spacing.
pub const BUCKET_US: i64 = 10_000_000;
/// Buckets kept per instrument: 85 minutes, enough for the 60-minute features
/// plus look-back to find the price at the start of the window.
const RING: usize = 512;
/// Instruments with no input for this long stop producing vectors.
const QUIET_US: i64 = 3_600_000_000;
/// How much newer CoinGecko's price must be to override the on-chain one
/// (see `compute`). Revision 3.
pub const CHAIN_GRACE_US: Ts = 600_000_000;
const MIN_PER_BUCKET: f64 = BUCKET_US as f64 / 60e6;

/// One instrument's features at one boundary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FeatureVector {
    /// The boundary (µs). The vector reflects every event with `available_at <= at`.
    pub at: Ts,
    pub instrument: InstrumentId,
    /// In [`FEATURES`] order. NaN where the inputs are missing.
    #[serde(with = "values_serde")]
    pub values: [f64; N],
}

/// serde implements arrays only up to 32 elements; this writes and reads
/// `[f64; N]` the same way it does them (a tuple of N numbers).
mod values_serde {
    use super::N;
    use serde::de::{Error, SeqAccess, Visitor};
    use serde::ser::SerializeTuple;
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[f64; N], s: S) -> Result<S::Ok, S::Error> {
        let mut t = s.serialize_tuple(N)?;
        for x in v {
            t.serialize_element(x)?;
        }
        t.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f64; N], D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = [f64; N];
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                write!(f, "an array of {N} numbers")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<[f64; N], A::Error> {
                let mut out = [0.0; N];
                for (i, x) in out.iter_mut().enumerate() {
                    *x = a
                        .next_element()?
                        .ok_or_else(|| A::Error::invalid_length(i, &self))?;
                }
                Ok(out)
            }
        }
        d.deserialize_tuple(N, V)
    }
}

impl FeatureVector {
    /// Canonical bytes: `at`, instrument, then each value's bits (little endian).
    pub fn canonical_bytes(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.at.to_le_bytes());
        out.extend_from_slice(&self.instrument.0.to_le_bytes());
        for v in self.values {
            out.extend_from_slice(&v.to_bits().to_le_bytes());
        }
    }
}

/// blake3 over the canonical bytes of a sequence of vectors.
pub fn digest<'a>(vs: impl IntoIterator<Item = &'a FeatureVector>) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    let mut buf = Vec::with_capacity(8 + 4 + 8 * N);
    for v in vs {
        buf.clear();
        v.canonical_bytes(&mut buf);
        h.update(&buf);
    }
    *h.finalize().as_bytes()
}

/// The first boundary at or after `t`.
pub fn boundary_at_or_after(t: Ts) -> Ts {
    t.div_euclid(BUCKET_US) * BUCKET_US
        + if t.rem_euclid(BUCKET_US) == 0 {
            0
        } else {
            BUCKET_US
        }
}

/// Bucket `k` holds event times in `(k·10 s, (k+1)·10 s]`, so the snapshot at
/// boundary `(k+1)·10 s` includes it.
fn bucket_of(t: Ts) -> i64 {
    (t - 1).div_euclid(BUCKET_US)
}

/// Trade flow seen in the vaults, in raw quote-token units. Sums wrap
/// (they are taken back out exactly, see `Inst::flow_applied`); the true
/// values are far below 2^64.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Flow {
    /// Quote that came in with base going out (buys).
    buy: u64,
    /// Quote that went out with base coming in (sells).
    sell: u64,
    /// Quote withdrawn along with base (liquidity removed).
    removed: u64,
    /// Slots that moved like a swap.
    swaps: u32,
}

impl Flow {
    const ZERO: Flow = Flow {
        buy: 0,
        sell: 0,
        removed: 0,
        swaps: 0,
    };

    fn add(&mut self, o: Flow) {
        self.buy = self.buy.wrapping_add(o.buy);
        self.sell = self.sell.wrapping_add(o.sell);
        self.removed = self.removed.wrapping_add(o.removed);
        self.swaps = self.swaps.wrapping_add(o.swaps);
    }

    fn sub(&mut self, o: Flow) {
        self.buy = self.buy.wrapping_sub(o.buy);
        self.sell = self.sell.wrapping_sub(o.sell);
        self.removed = self.removed.wrapping_sub(o.removed);
        self.swaps = self.swaps.wrapping_sub(o.swaps);
    }

    /// What moved between two vault readings. Quote up and base down is a
    /// buy, quote down and base up a sell; both down is liquidity removed;
    /// both up (liquidity added) or one side unchanged is not flow.
    fn between(a: Vault, b: Vault) -> Flow {
        let dq = b.quote as i128 - a.quote as i128;
        let db = b.base as i128 - a.base as i128;
        let mut f = Flow::ZERO;
        match (dq.signum(), db.signum()) {
            (1, -1) => {
                f.buy = dq as u64;
                f.swaps = 1;
            }
            (-1, 1) => {
                f.sell = (-dq) as u64;
                f.swaps = 1;
            }
            (-1, -1) => f.removed = (-dq) as u64,
            _ => {}
        }
        f
    }
}

/// One vault reading: raw balances at a slot.
#[derive(Clone, Copy)]
struct Vault {
    slot: u64,
    base: u64,
    quote: u64,
}

#[derive(Clone, Copy)]
struct Bucket {
    idx: i64,
    trades: u32,
    trades_with_trader: u32,
    new_trader_trades: u32,
    /// Traders whose latest trade in this pool falls in this bucket.
    traders_latest: u32,
    flow: Flow,
    buy_usd: f64,
    sell_usd: f64,
    /// Last CoinGecko-side price in the quote token (trades, pool stats), by event time.
    px_cg: f64,
    px_cg_t: Ts,
    /// Last on-chain spot price in the quote token, by event time.
    px_chain: f64,
    px_chain_t: Ts,
    /// Last quote-side vault balance (quote token units).
    qres: f64,
    qres_t: Ts,
}

const EMPTY: Bucket = Bucket {
    idx: i64::MIN,
    trades: 0,
    trades_with_trader: 0,
    new_trader_trades: 0,
    traders_latest: 0,
    flow: Flow::ZERO,
    buy_usd: 0.0,
    sell_usd: 0.0,
    px_cg: f64::NAN,
    px_cg_t: i64::MIN,
    px_chain: f64::NAN,
    px_chain_t: i64::MIN,
    qres: f64::NAN,
    qres_t: i64::MIN,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quote {
    Sol,
    Usd,
    Other,
}

#[derive(Clone, Copy)]
struct Stats {
    m5_txns: f64,
    m5_buy_share: f64,
    h1_volume_usd: f64,
    quote_usd: f64,
    at: Ts,
}

struct Inst {
    base_mint: Pubkey,
    quote: Quote,
    quote_decimals: u8,
    created_at: Option<Ts>,
    ring: Box<[Bucket]>,
    /// Trader → latest event time seen in this pool.
    traders: HashMap<Pubkey, Ts>,
    /// Trades already counted (hash of the trade id → event time). The same
    /// swap can arrive from the stream, the trades poll and backfill; it
    /// counts once. Pruned to the ring's horizon.
    seen: HashMap<u64, Ts>,
    seen_cap: usize,
    /// Latest event time seen by this instrument (sets the prune horizon).
    newest_et: Ts,
    had_trade: bool,
    /// Latest on-chain spot price (by slot) and its event time.
    chain_px: f64,
    chain_px_t: Ts,
    chain_qres: f64,
    /// `available_at` of the last vault reading of any slot (`chain_age_s`).
    chain_at: Ts,
    /// Last vault reading taken (the newest slot); `None` at first and after
    /// a stream gap.
    vault: Option<Vault>,
    /// The vaults as they stood before `vault`'s slot: flow is measured from
    /// here, so the two notifications of one swap (one per vault) and the
    /// same slot seen again from another stream add up to one net change.
    vault_open: Vault,
    /// Flow already booked for `vault`'s slot, and the bucket it went into:
    /// taken back out and replaced when a later reading of the same slot
    /// arrives.
    flow_applied: Flow,
    flow_idx: i64,
    /// Two readings have been compared: flow features are defined.
    had_flow: bool,
    cg_px_quote: f64,
    cg_px_quote_t: Ts,
    cg_px_usd: f64,
    cg_px_usd_t: Ts,
    stats: Option<Stats>,
    last_input: Ts,
}

const SEEN_MIN_CAP: usize = 4096;

/// FNV-1a: stable across builds and platforms, so dedup decisions replay
/// the same way everywhere.
fn trade_key(id: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in id.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

impl Inst {
    fn slot(&self, idx: i64) -> Option<&Bucket> {
        let b = &self.ring[idx.rem_euclid(RING as i64) as usize];
        (b.idx == idx).then_some(b)
    }

    /// The bucket for event time `t`, or `None` if it is older than the ring.
    fn slot_mut(&mut self, t: Ts) -> Option<&mut Bucket> {
        let idx = bucket_of(t);
        let b = &mut self.ring[idx.rem_euclid(RING as i64) as usize];
        if b.idx > idx {
            return None;
        }
        if b.idx < idx {
            *b = EMPTY;
            b.idx = idx;
        }
        Some(b)
    }

    /// Bucket `idx` if the ring still holds it.
    fn slot_idx_mut(&mut self, idx: i64) -> Option<&mut Bucket> {
        let b = &mut self.ring[idx.rem_euclid(RING as i64) as usize];
        (b.idx == idx).then_some(b)
    }

    /// Forget the last vault reading (a stream gap): the next one is a fresh
    /// start, not a delta across the outage. Flow already booked stays.
    fn forget_vault(&mut self) {
        self.vault = None;
        self.flow_applied = Flow::ZERO;
        self.flow_idx = i64::MIN;
    }

    /// Book the flow from the start of `r`'s slot to `r`, replacing what an
    /// earlier reading of the same slot booked.
    fn take_reading(&mut self, r: Vault, et: Ts) {
        let Some(prev) = self.vault else {
            self.vault = Some(r);
            self.vault_open = r;
            return;
        };
        if r.slot > prev.slot {
            self.vault_open = prev;
            self.flow_applied = Flow::ZERO;
            self.flow_idx = i64::MIN;
        }
        self.vault = Some(r);
        self.had_flow = true;
        let f = Flow::between(self.vault_open, r);
        let (old, old_idx) = (self.flow_applied, self.flow_idx);
        if f == old && (f == Flow::ZERO || bucket_of(et) == old_idx) {
            return;
        }
        if old != Flow::ZERO
            && let Some(b) = self.slot_idx_mut(old_idx)
        {
            b.flow.sub(old);
        }
        self.flow_applied = Flow::ZERO;
        self.flow_idx = i64::MIN;
        if let Some(b) = self.slot_mut(et) {
            b.flow.add(f);
            let idx = b.idx;
            self.flow_applied = f;
            self.flow_idx = idx;
        }
    }

    /// The last value of `field` at or before bucket `k`, searching back
    /// through the ring.
    fn carry(&self, k: i64, field: fn(&Bucket) -> f64) -> f64 {
        for j in 0..RING as i64 {
            if let Some(b) = self.slot(k - j) {
                let v = field(b);
                if v.is_finite() {
                    return v;
                }
            }
        }
        f64::NAN
    }

    /// True the first time a trade id is seen inside the ring's horizon.
    fn first_sighting(&mut self, id: &str, et: Ts) -> bool {
        self.newest_et = self.newest_et.max(et);
        let horizon = bucket_of(self.newest_et) - RING as i64;
        if bucket_of(et) <= horizon {
            // Too old to land in a bucket; counting it is moot.
            return !self.seen.contains_key(&trade_key(id));
        }
        if self.seen.insert(trade_key(id), et).is_some() {
            return false;
        }
        if self.seen.len() > self.seen_cap {
            self.seen.retain(|_, t| bucket_of(*t) > horizon);
            self.seen_cap = SEEN_MIN_CAP.max(2 * self.seen.len());
        }
        true
    }

    /// Replace the latest CoinGecko USD price unless `et` is older than it.
    fn set_cg_usd(&mut self, p: f64, et: Ts) {
        if et >= self.cg_px_usd_t {
            self.cg_px_usd = p;
            self.cg_px_usd_t = et;
        }
    }

    fn set_cg_quote(&mut self, p: f64, et: Ts) {
        if et >= self.cg_px_quote_t {
            self.cg_px_quote = p;
            self.cg_px_quote_t = et;
        }
    }

    fn quote_usd(&self, sol_usd: f64) -> f64 {
        let from_stats = self.stats.map(|s| s.quote_usd).unwrap_or(f64::NAN);
        match self.quote {
            Quote::Usd => 1.0,
            Quote::Sol if sol_usd.is_finite() => sol_usd,
            _ => from_stats,
        }
    }
}

#[derive(Clone, Copy)]
struct Token {
    top10_pct: f64,
    holders_top10_pct: f64,
    holders: f64,
    mint_authority: f64,
    freeze_authority: f64,
    gt_score: f64,
}

impl Default for Token {
    fn default() -> Self {
        Token {
            top10_pct: f64::NAN,
            holders_top10_pct: f64::NAN,
            holders: f64::NAN,
            mint_authority: f64::NAN,
            freeze_authority: f64::NAN,
            gt_score: f64::NAN,
        }
    }
}

fn flag(b: Option<bool>) -> f64 {
    match b {
        Some(true) => 1.0,
        Some(false) => 0.0,
        None => f64::NAN,
    }
}

fn ln_ratio(a: f64, b: f64) -> f64 {
    if a > 0.0 && b > 0.0 && a.is_finite() && b.is_finite() {
        (a / b).ln()
    } else {
        f64::NAN
    }
}

/// The feature engine.
#[derive(Default)]
pub struct Features {
    insts: Vec<Option<Inst>>,
    tokens: HashMap<Pubkey, Token>,
    sol_usd: Option<f64>,
    prio_p90: Option<f64>,
    tps: Option<f64>,
    /// The latest market-wide reading and when it became available.
    regime: Option<(Regime, Ts)>,
    next: Option<Ts>,
    /// `available_at` of the last event applied (events come in that order).
    applied_to: Option<Ts>,
    pub events: u64,
    pub resets: u64,
    /// Skip boundary snapshots (see [`Features::decide_only`]).
    no_snapshots: bool,
}

impl Features {
    /// For a consumer that only decides (the engine): `on_event` produces
    /// no boundary snapshots, which are pure output (a vector for every
    /// instrument every 10 seconds) and cost the decision thread a burst of
    /// work at each boundary. [`vector_at`](Self::vector_at) is unchanged.
    pub fn decide_only() -> Self {
        Features {
            no_snapshots: true,
            ..Features::default()
        }
    }

    pub fn new() -> Self {
        Self::default()
    }

    /// Forget everything (a brain restart).
    pub fn reset(&mut self) {
        let (events, resets, no_snapshots) = (self.events, self.resets + 1, self.no_snapshots);
        *self = Features::default();
        self.events = events;
        self.resets = resets;
        self.no_snapshots = no_snapshots;
    }

    /// Instruments currently known.
    pub fn instruments(&self) -> usize {
        self.insts.iter().filter(|i| i.is_some()).count()
    }

    /// Forget every pool's last vault reading, so the next reading starts
    /// trade flow afresh. `on_event` does this on a stream `Gap`; a consumer
    /// that learns of lost events some other way (the engine's `Dropped`
    /// notice) calls it directly. Such a consumer's vectors then differ from
    /// the brain's, which saw the events that were dropped on the way.
    pub fn forget_vault_readings(&mut self) {
        for inst in self.insts.iter_mut().flatten() {
            inst.forget_vault();
        }
    }

    /// Apply one event in recorder order. Vectors for every boundary the
    /// event's `available_at` has passed are appended to `out` first.
    pub fn on_event(&mut self, ev: &Event, out: &mut Vec<FeatureVector>) {
        if let Body::Gap(g) = &ev.body
            && g.feed == "brain"
        {
            self.reset();
        }
        let at = ev.available_at;
        match self.next {
            _ if self.no_snapshots => {}
            None => self.next = Some(boundary_at_or_after(at)),
            Some(mut b) => {
                while at > b {
                    self.snapshot(b, out);
                    b += BUCKET_US;
                }
                self.next = Some(b);
            }
        }
        self.events += 1;
        self.applied_to = Some(self.applied_to.map_or(at, |t| t.max(at)));
        self.apply(ev);
    }

    fn apply(&mut self, ev: &Event) {
        let et = ev.event_time.min(ev.available_at);
        match &ev.body {
            Body::Instrument(info) => {
                let i = info.def.id.0 as usize;
                if self.insts.len() <= i {
                    self.insts.resize_with(i + 1, || None);
                }
                let quote = if info.def.quote_mint == *known::WSOL {
                    Quote::Sol
                } else if info.def.quote_mint == *known::USDC {
                    Quote::Usd
                } else {
                    Quote::Other
                };
                match &mut self.insts[i] {
                    Some(x) => {
                        x.base_mint = info.def.base_mint;
                        x.quote = quote;
                        x.quote_decimals = info.def.quote_decimals;
                        x.created_at = info.created_at;
                    }
                    slot @ None => {
                        *slot = Some(Inst {
                            base_mint: info.def.base_mint,
                            quote,
                            quote_decimals: info.def.quote_decimals,
                            created_at: info.created_at,
                            ring: vec![EMPTY; RING].into_boxed_slice(),
                            traders: HashMap::new(),
                            seen: HashMap::new(),
                            seen_cap: SEEN_MIN_CAP,
                            newest_et: i64::MIN,
                            had_trade: false,
                            chain_px: f64::NAN,
                            chain_px_t: i64::MIN,
                            chain_qres: f64::NAN,
                            chain_at: i64::MIN,
                            vault: None,
                            vault_open: Vault {
                                slot: 0,
                                base: 0,
                                quote: 0,
                            },
                            flow_applied: Flow::ZERO,
                            flow_idx: i64::MIN,
                            had_flow: false,
                            cg_px_quote: f64::NAN,
                            cg_px_quote_t: i64::MIN,
                            cg_px_usd: f64::NAN,
                            cg_px_usd_t: i64::MIN,
                            stats: None,
                            last_input: i64::MIN,
                        })
                    }
                }
                return;
            }
            Body::Gap(g) => {
                // CoinGecko's gaps say nothing about the vault streams; any
                // other feed's might (Solana streams, the engine link), so the
                // last reading is dropped rather than risk a delta across it.
                if !g.feed.starts_with("coingecko") {
                    match ev.instrument {
                        Some(id) => {
                            if let Some(Some(inst)) = self.insts.get_mut(id.0 as usize) {
                                inst.forget_vault();
                            }
                        }
                        None => self.forget_vault_readings(),
                    }
                }
                return;
            }
            Body::PriceRef(p) => {
                if p.asset == *known::WSOL && p.usd.is_finite() && p.usd > 0.0 {
                    self.sol_usd = Some(p.usd);
                }
                return;
            }
            // Network-wide readings only: one tagged with a pool is that
            // pool's own fees (for pricing its legs), not the market's.
            Body::Network(_) if ev.instrument.is_some() => return,
            Body::Network(n) => {
                if let Some(p) = n.prio_fee_p90 {
                    self.prio_p90 = Some(p as f64);
                }
                if let Some(x) = n.tps.filter(|x| x.is_finite()) {
                    self.tps = Some(x);
                }
                return;
            }
            Body::Regime(r) => {
                self.regime = Some((r.clone(), ev.available_at));
                return;
            }
            Body::TokenInfo(t) => {
                if let Some(m) = t.mint {
                    let tok = self.tokens.entry(m).or_default();
                    if let Some(v) = t.top10_pct {
                        tok.top10_pct = v;
                    }
                    if let Some(v) = t.holders {
                        tok.holders = v as f64;
                    }
                    if t.mint_authority.is_some() {
                        tok.mint_authority = flag(t.mint_authority);
                    }
                    if t.freeze_authority.is_some() {
                        tok.freeze_authority = flag(t.freeze_authority);
                    }
                    if let Some(v) = t.gt_score {
                        tok.gt_score = v;
                    }
                }
                return;
            }
            Body::Holders(h) => {
                if let Some(m) = h.mint
                    && let Some(s) = h.top10_pct()
                {
                    self.tokens.entry(m).or_default().holders_top10_pct = s;
                }
                return;
            }
            _ => {}
        }
        let sol_usd = self.sol_usd.unwrap_or(f64::NAN);
        let Some(inst) = ev
            .instrument
            .and_then(|i| self.insts.get_mut(i.0 as usize))
            .and_then(Option::as_mut)
        else {
            return;
        };
        match &ev.body {
            Body::PoolReserves(r) => {
                inst.chain_at = ev.available_at;
                inst.last_input = ev.available_at;
                if inst.vault.is_some_and(|v| r.slot < v.slot) {
                    return; // an older slot than the reading we hold
                }
                let qres = r.quote_raw as f64 / 10f64.powi(inst.quote_decimals as i32);
                let px = r.price_quote.filter(|p| p.is_finite() && *p > 0.0);
                if let Some(p) = px {
                    inst.chain_px = p;
                    inst.chain_px_t = et;
                }
                inst.chain_qres = qres;
                if let Some(b) = inst.slot_mut(et) {
                    if et >= b.px_chain_t
                        && let Some(p) = px
                    {
                        b.px_chain = p;
                        b.px_chain_t = et;
                    }
                    if et >= b.qres_t {
                        b.qres = qres;
                        b.qres_t = et;
                    }
                }
                inst.take_reading(
                    Vault {
                        slot: r.slot,
                        base: r.base_raw,
                        quote: r.quote_raw,
                    },
                    et,
                );
            }
            Body::Trade(t) => {
                inst.last_input = ev.available_at;
                if !inst.first_sighting(&t.id, et) {
                    return;
                }
                inst.had_trade = true;
                let px = if t.base_amount > 0.0 && t.quote_amount > 0.0 {
                    t.quote_amount / t.base_amount
                } else {
                    f64::NAN
                };
                if let Some(p) = t.price_usd.filter(|p| p.is_finite()) {
                    inst.set_cg_usd(p, et);
                }
                if px.is_finite() {
                    inst.set_cg_quote(px, et);
                }
                let usd = t
                    .volume_usd
                    .unwrap_or(t.quote_amount * inst.quote_usd(sol_usd));
                // (new trader?, the bucket the trader's latest trade leaves).
                let (new_trader, moved_from) = match t.trader {
                    Some(tr) => match inst.traders.entry(tr) {
                        Entry::Vacant(v) => {
                            v.insert(et);
                            (Some(true), None)
                        }
                        Entry::Occupied(mut o) => {
                            let last = o.get_mut();
                            let from = (et > *last).then_some(*last);
                            *last = (*last).max(et);
                            (Some(false), from)
                        }
                    },
                    None => (None, None),
                };
                if let Some(old) = moved_from
                    && let Some(b) = inst.slot_idx_mut(bucket_of(old))
                {
                    b.traders_latest = b.traders_latest.saturating_sub(1);
                }
                if let Some(b) = inst.slot_mut(et) {
                    b.trades += 1;
                    if usd.is_finite() {
                        match t.side {
                            Side::Buy => b.buy_usd += usd,
                            Side::Sell => b.sell_usd += usd,
                        }
                    }
                    if let Some(new) = new_trader {
                        b.trades_with_trader += 1;
                        if new {
                            b.new_trader_trades += 1;
                        }
                        if new || moved_from.is_some() {
                            b.traders_latest += 1;
                        }
                    }
                    if px.is_finite() && et >= b.px_cg_t {
                        b.px_cg = px;
                        b.px_cg_t = et;
                    }
                }
            }
            Body::PoolStats(s) => {
                inst.last_input = ev.available_at;
                if let Some(p) = s.price_usd.filter(|p| p.is_finite()) {
                    inst.set_cg_usd(p, et);
                }
                let n = (s.m5.buys + s.m5.sells) as f64;
                inst.stats = Some(Stats {
                    m5_txns: n,
                    m5_buy_share: if n > 0.0 {
                        s.m5.buys as f64 / n
                    } else {
                        f64::NAN
                    },
                    h1_volume_usd: s.h1.volume_usd,
                    quote_usd: s.quote_price_usd.unwrap_or(f64::NAN),
                    at: ev.available_at,
                });
                if let Some(p) = s.price_quote.filter(|p| p.is_finite() && *p > 0.0) {
                    inst.set_cg_quote(p, et);
                    if let Some(b) = inst.slot_mut(et)
                        && et >= b.px_cg_t
                    {
                        b.px_cg = p;
                        b.px_cg_t = et;
                    }
                }
            }
            _ => {}
        }
    }

    /// Vectors at boundary `b` for every instrument with input in the last hour.
    pub fn snapshot(&self, b: Ts, out: &mut Vec<FeatureVector>) {
        for (i, inst) in self.insts.iter().enumerate() {
            let Some(inst) = inst else { continue };
            let mut v = [f64::NAN; N];
            if self.compute(inst, b, &mut v) {
                out.push(FeatureVector {
                    at: b,
                    instrument: InstrumentId(i as u32),
                    values: v,
                });
            }
        }
    }

    /// One instrument's vector as of `t`, for deciding between boundaries:
    /// what [`snapshot`](Self::snapshot) would produce if `t` were a
    /// boundary, so the current bucket counts as far as it has filled. At a
    /// boundary it equals the snapshot's vector byte for byte.
    ///
    /// Contract: the caller has applied (through [`on_event`](Self::on_event))
    /// every event with `available_at <= t`, and nothing later. The second
    /// half is checked: if an event with `available_at > t` has already been
    /// applied, the state knows things that were not available at `t`, and
    /// this returns `false`. It also returns `false` for an unknown
    /// instrument or one with no input in the last hour (as `snapshot`
    /// skips it); `out` is then left as it was.
    ///
    /// Allocates nothing.
    pub fn vector_at(&self, id: InstrumentId, t: Ts, out: &mut [f64; N]) -> bool {
        if self.applied_to.is_some_and(|a| a > t) {
            return false;
        }
        let Some(Some(inst)) = self.insts.get(id.0 as usize) else {
            return false;
        };
        let mut v = [f64::NAN; N];
        if !self.compute(inst, t, &mut v) {
            return false;
        }
        *out = v;
        true
    }

    /// One instrument's vector as of `t` (a boundary, or any time for
    /// `vector_at`); `false` if the instrument is quiet.
    fn compute(&self, inst: &Inst, t: Ts, v: &mut [f64; N]) -> bool {
        if inst.last_input == i64::MIN || t - inst.last_input > QUIET_US {
            return false;
        }
        // The bucket holding `t` (at a boundary, the one that just closed).
        let k = bucket_of(t);
        let sol_usd = self.sol_usd.unwrap_or(f64::NAN);
        let quote_usd = inst.quote_usd(sol_usd);

        // Prices and returns. The on-chain price wins unless CoinGecko's is
        // more than CHAIN_GRACE_US newer by event time: after a vault-stream
        // outage the last on-chain reading can be hours old, but CoinGecko's
        // pool stats are stamped with the poll time, so plain newer-wins
        // would hand a live pool that hasn't swapped for a minute to the
        // lagging CoinGecko price.
        v[0] = if inst.chain_px.is_finite()
            && quote_usd.is_finite()
            && inst.chain_px_t.saturating_add(CHAIN_GRACE_US) >= inst.cg_px_usd_t
        {
            inst.chain_px * quote_usd
        } else {
            inst.cg_px_usd
        };
        // Returns keep preferring on-chain prices whenever both ends of the
        // window have one, even if CoinGecko's are newer. The newer-wins rule
        // above would make them switch source from one vector to the next in
        // any pool that trades less often than CoinGecko's pool stats are
        // polled (stats are stamped with the poll time), mixing two price
        // series with different lags; within the ring (85 minutes) a carried
        // chain price only understates movement, it does not invent it.
        let chain = |b: &Bucket| b.px_chain;
        let cg = |b: &Bucket| b.px_cg;
        for (slot, n) in [(1usize, 6i64), (2, 30), (3, 90), (4, 360)] {
            let (c0, c1) = (inst.carry(k, chain), inst.carry(k - n, chain));
            v[slot] = if c0.is_finite() && c1.is_finite() {
                ln_ratio(c0, c1)
            } else {
                ln_ratio(inst.carry(k, cg), inst.carry(k - n, cg))
            };
        }
        for (slot, n) in [(5usize, 30i64), (6, 90)] {
            let use_chain = inst.carry(k - n, chain).is_finite();
            let field: fn(&Bucket) -> f64 = if use_chain { chain } else { cg };
            v[slot] = realized_vol(inst, k, n, field);
        }

        // Trading activity, and the flow seen in the vaults.
        let (mut trades, mut buy, mut sell, mut with, mut new) = (0u32, 0.0, 0.0, 0u32, 0u32);
        let mut traders = 0u32;
        let mut vol60 = 0.0;
        let (mut flow1, mut flow5) = (Flow::ZERO, Flow::ZERO);
        for j in 0..360 {
            if let Some(bk) = inst.slot(k - j) {
                vol60 += bk.buy_usd + bk.sell_usd;
                if j < 30 {
                    trades += bk.trades;
                    buy += bk.buy_usd;
                    sell += bk.sell_usd;
                    with += bk.trades_with_trader;
                    new += bk.new_trader_trades;
                    traders += bk.traders_latest;
                    flow5.add(bk.flow);
                    if j < 6 {
                        flow1.add(bk.flow);
                    }
                }
            }
        }
        if inst.had_trade {
            v[7] = trades as f64 / (30.0 * MIN_PER_BUCKET);
            v[8] = (buy + sell) / (30.0 * MIN_PER_BUCKET);
            v[9] = vol60 / (360.0 * MIN_PER_BUCKET);
            if buy + sell > 0.0 {
                v[10] = (buy - sell) / (buy + sell);
            }
            v[11] = traders as f64;
            if with > 0 {
                v[12] = new as f64 / with as f64;
            }
        }

        // Liquidity.
        if inst.chain_qres.is_finite() {
            let depth = inst.chain_qres * quote_usd;
            v[13] = depth;
            v[14] = ln_ratio(inst.carry(k, |b| b.qres), inst.carry(k - 30, |b| b.qres));
            if depth > 0.0 {
                v[15] = 1e4 * 100.0 / depth;
                v[16] = 1e4 * 1000.0 / depth;
            }
            v[17] = 1e4 * ln_ratio(inst.cg_px_quote, inst.chain_px);
            v[18] = (t - inst.chain_at) as f64 / 1e6;
        }

        // CoinGecko's own counts.
        if let Some(s) = inst.stats {
            v[19] = s.m5_txns;
            v[20] = s.m5_buy_share;
            v[21] = s.h1_volume_usd;
            v[22] = (t - s.at) as f64 / 1e6;
        }

        // Token.
        if let Some(tk) = self.tokens.get(&inst.base_mint) {
            v[23] = if tk.top10_pct.is_finite() {
                tk.top10_pct
            } else {
                tk.holders_top10_pct
            };
            v[24] = tk.holders;
            v[26] = tk.mint_authority;
            v[27] = tk.freeze_authority;
            v[28] = tk.gt_score;
        }
        if let Some(c) = inst.created_at {
            v[25] = (t - c) as f64 / 3.6e9;
        }
        v[29] = self.prio_p90.unwrap_or(f64::NAN);
        self.market(t, v);

        // Trade flow from vault deltas.
        if inst.had_flow {
            let scale = 10f64.powi(inst.quote_decimals as i32);
            v[30] = (flow1.buy as i128 - flow1.sell as i128) as f64 / scale;
            let total = flow5.buy as f64 + flow5.sell as f64;
            if total > 0.0 {
                v[31] = flow5.buy as f64 / total;
            }
            v[32] = flow1.swaps as f64 / (6.0 * MIN_PER_BUCKET);
            let removed = flow1.removed as f64 / scale;
            let whole = removed + inst.chain_qres;
            if whole > 0.0 {
                v[33] = removed / whole;
            }
        }

        for x in v.iter_mut() {
            if x.is_nan() {
                *x = f64::NAN; // one canonical NaN, so bytes compare
            }
        }
        true
    }
}

impl Features {
    /// The market-wide features (`mkt_*`, `net_tps`): the same in every
    /// pool's vector at `t`.
    fn market(&self, t: Ts, v: &mut [f64; N]) {
        let x = |o: Option<f64>| o.filter(|x| x.is_finite()).unwrap_or(f64::NAN);
        if let Some((r, at)) = &self.regime {
            v[34] = x(r.sol_ret_1h);
            v[35] = x(r.sol_ret_24h);
            v[36] = x(r.new_pools_1h.map(f64::from));
            v[37] = x(r.rising_share_1h);
            v[38] = x(r.longtail_volume_usd_1h);
            v[39] = (t - at) as f64 / 1e6;
        }
        v[40] = self.tps.unwrap_or(f64::NAN);
    }
}

/// Visits the 10-second log returns over the last `n` buckets; prices carry
/// forward through empty buckets (a zero return).
fn for_each_return(
    inst: &Inst,
    k: i64,
    n: i64,
    p0: f64,
    field: fn(&Bucket) -> f64,
    mut f: impl FnMut(f64),
) {
    let mut p = p0;
    for idx in (k - n + 1)..=k {
        if let Some(b) = inst.slot(idx) {
            let x = field(b);
            if x.is_finite() {
                let r = ln_ratio(x, p);
                if r.is_finite() {
                    f(r);
                }
                p = x;
                continue;
            }
        }
        if p.is_finite() {
            f(0.0);
        }
    }
}

/// Standard deviation of 10-second log returns over the last `n` buckets,
/// scaled to a square-root minute. Two passes over the ring instead of a
/// buffer, so computing a vector allocates nothing.
fn realized_vol(inst: &Inst, k: i64, n: i64, field: fn(&Bucket) -> f64) -> f64 {
    let p0 = inst.carry(k - n, field);
    let (mut count, mut sum) = (0usize, 0.0);
    for_each_return(inst, k, n, p0, field, |r| {
        count += 1;
        sum += r;
    });
    if count < 2 {
        return f64::NAN;
    }
    let m = sum / count as f64;
    let mut ss = 0.0;
    for_each_return(inst, k, n, p0, field, |r| ss += (r - m) * (r - m));
    let var = ss / (count - 1) as f64;
    var.sqrt() * (1.0 / MIN_PER_BUCKET).sqrt()
}

#[cfg(test)]
mod tests;
