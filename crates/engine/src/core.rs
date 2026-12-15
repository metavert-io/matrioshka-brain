//! The decision core: features → policy conditions (and models) → risk →
//! paper execution, as a deterministic state machine. The engine process
//! drives it on the decision thread; `mb sim` drives the same code over the
//! event log with a simulated clock.
//!
//! Determinism: the core's clock is the `at` of each input (an event's
//! `available_at`, or a tick's time); it reads no wall clock except to time
//! itself (`Stages::decide_ns`, which decision digests leave out). Policies,
//! pools and positions live in vectors in a fixed order.
//!
//! Hot path: an event costs one feature update; an event for a pool an
//! active policy trades also costs a feature vector (`vector_at`, ~2 µs), a
//! bytecode evaluation per condition and a few comparisons. No allocation,
//! I/O or locking, except to build a record when there is something to
//! record.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use mb_contracts::exec::{
    CostModel, Currency, FeeBps, Fill, InputRef, Intent, LandingModel, Leg, LegFill, LiveBalance,
    LiveFill, LiveStatus, NetworkCost, Outcome, PolicyCmd, PolicyState, PolicyStatus, PoolParams,
    Purpose, Record, Refusal, Route, Side, Stages, Venue,
};
use mb_contracts::legacy::exec_v4::UNKNOWN_ASSET;
use mb_contracts::policy::{Policy, Selector};
use mb_contracts::{Body, Event, ExternalQuote, InstrumentDef};
use mb_features::{Features, registry};
use mb_models::expr::{self, Program};
use mb_types::{InstrumentId, Pubkey, Ts};

use crate::amm;
use crate::router::{self, Candidate, ExitMode};
use crate::venue::{self, PoolState};

/// Width of a condition's input: the features, then the core's variables.
pub const X_WIDTH: usize = registry::N + 3;
/// `score`: the policy's model output (NaN without a model).
pub const X_SCORE: usize = registry::N;
/// `pnl_pct`: the open position's mark-to-market return, percent (exits).
pub const X_PNL_PCT: usize = registry::N + 1;
/// `held_s`: seconds the position has been open (exits).
pub const X_HELD_S: usize = registry::N + 2;

const SOL: f64 = 1e9;
const WSOL: &str = "So11111111111111111111111111111111111111112";
/// Micro-USDC per USDC.
const MICRO: f64 = 1e6;
/// With no quote at all for a USDC-mode exit's hop, SOL converts at the
/// reference price less this (a pessimistic stand-in for the hop's cost).
const HOP_FALLBACK_BPS: f64 = 30.0;
const US_PER_S: i64 = 1_000_000;
const DAY_US: i64 = 86_400 * US_PER_S;
/// One refusal record per (policy, pool, check) per this long.
const REFUSAL_EVERY_US: i64 = 60 * US_PER_S;
/// A position its pool can no longer buy back is written off (a total
/// paper loss) this long after its policy's maximum hold.
const WRITE_OFF_AFTER_S: f64 = 3600.0;
/// A stressed exit is valued as if other sellers first took this many
/// times the position's cost out of the pool.
const STRESS_ADVERSE_X: u64 = 5;
/// The feed name of gaps in the engine's own Solana feed.
pub const ENGINE_FEED: &str = "engine_feed";

/// Where records go: the journal in the engine, memory in the simulator.
pub trait Sink {
    /// Records one record. `false` if it could not be (journal full): the
    /// core then refuses new entries.
    fn put(&mut self, r: &Record) -> bool;
}

impl Sink for Vec<Record> {
    fn put(&mut self, r: &Record) -> bool {
        self.push(r.clone());
        true
    }
}

#[derive(Clone, Debug)]
pub struct CoreConfig {
    /// S6: the simulated delay from decision to fill, from measured
    /// latencies (decision → landed). One slot by default.
    pub fill_latency_us: i64,
    /// Across all policies.
    pub max_open_positions: u32,
    pub max_exposure_quote: f64,
    pub daily_loss_quote: f64,
    /// Where model artifacts live (`<dir>/<hash>/`).
    pub models_dir: Option<std::path::PathBuf>,
    /// What each transaction pays the network.
    pub costs: CostModel,
    /// The venues' swap math version (`RiskConfig::venue_math`).
    pub venue_math: u8,
    /// How paper transactions land. The default is the old fixed delay
    /// (`fill_latency_us`); the engine and the simulator run
    /// `LandingModel::PESSIMISTIC` unless told otherwise.
    pub landing: LandingModel,
}

impl CoreConfig {
    pub fn risk(&self) -> mb_contracts::exec::RiskConfig {
        mb_contracts::exec::RiskConfig {
            fill_latency_us: self.fill_latency_us,
            max_open_positions: self.max_open_positions,
            max_exposure_quote: self.max_exposure_quote,
            daily_loss_quote: self.daily_loss_quote,
            costs: self.costs,
            venue_math: self.venue_math,
            landing: self.landing,
        }
    }

    pub fn with_risk(mut self, r: &mb_contracts::exec::RiskConfig) -> Self {
        self.fill_latency_us = r.fill_latency_us;
        self.max_open_positions = r.max_open_positions;
        self.max_exposure_quote = r.max_exposure_quote;
        self.daily_loss_quote = r.daily_loss_quote;
        self.costs = r.costs;
        self.venue_math = r.venue_math;
        self.landing = r.landing;
        self
    }
}

impl Default for CoreConfig {
    fn default() -> Self {
        CoreConfig {
            fill_latency_us: 400_000,
            max_open_positions: 10,
            max_exposure_quote: 5.0,
            daily_loss_quote: 3.0,
            models_dir: None,
            costs: CostModel::PESSIMISTIC,
            venue_math: mb_contracts::exec::VENUE_MATH,
            landing: LandingModel::fixed(400_000),
        }
    }
}

/// Lamports' worth in micro-USDC at `sol_usd` (0 if unknown).
fn lamports_usdc(lamports: i64, sol_usd: f64) -> i64 {
    if sol_usd.is_finite() {
        (lamports as f64 / SOL * sol_usd * MICRO).round() as i64
    } else {
        0
    }
}

fn wsol() -> Pubkey {
    *mb_types::known::WSOL
}

fn usdc() -> Pubkey {
    *mb_types::known::USDC
}

/// A take-profit must be at least this many times the round trip's cost.
pub const COST_GUARD_X: f64 = 3.0;
/// Pool fees the cost guard assumes each way, in bps: PumpSwap's highest
/// standard tier (LP, protocol and creator fees together).
pub const GUARD_POOL_FEE_BPS: u32 = 125;

/// What a round trip at the policy's trade size costs, as a percentage of
/// the trade: pool fees both ways, and two transactions' base fee,
/// default priority fee and tip (token-account rent comes back).
pub fn round_trip_cost_pct(p: &Policy, costs: &CostModel) -> f64 {
    let size = p.size.quote_per_trade * SOL;
    let prio = venue::compute_units(Venue::PumpSwap) as f64 * costs.priority_default as f64 / 1e6;
    let per_tx = costs.base_fee as f64 + prio + costs.tip as f64;
    2.0 * GUARD_POOL_FEE_BPS as f64 / 100.0 + 100.0 * 2.0 * per_tx / size
}

/// Refuses a policy whose take-profit is below [`COST_GUARD_X`] times the
/// round trip's cost at its size: after costs it could barely win.
pub fn cost_guard(p: &Policy, costs: &CostModel) -> Result<(), String> {
    let rt = round_trip_cost_pct(p, costs);
    if p.exit.take_profit_pct < COST_GUARD_X * rt {
        return Err(format!(
            "exit.take_profit_pct {}% is below {COST_GUARD_X}x the round-trip cost of {rt:.2}% \
             at {} SOL a trade (pool fees both ways and two transactions' network fees): \
             raise the take-profit or the size",
            p.exit.take_profit_pct, p.size.quote_per_trade
        ));
    }
    Ok(())
}

/// A policy with its conditions compiled; built off the decision thread.
pub struct Loaded {
    pub hash: [u8; 32],
    pub policy: Policy,
    entry: Program,
    exit_rule: Option<Program>,
    invalidations: Vec<Program>,
    model: Option<mb_models::artifact::Artifact>,
}

impl std::fmt::Debug for Loaded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Loaded")
            .field("name", &self.policy.name)
            .finish()
    }
}

fn resolve(name: &str) -> Option<usize> {
    match name {
        "score" => Some(X_SCORE),
        "pnl_pct" => Some(X_PNL_PCT),
        "held_s" => Some(X_HELD_S),
        _ => registry::index_of(name),
    }
}

/// Checks and compiles a policy: structure, hash, every condition, and the
/// model artifact if it names one. Reads files (the model), so it never runs
/// on the decision thread.
pub fn compile(
    policy: Policy,
    hash: [u8; 32],
    models_dir: Option<&Path>,
) -> Result<Loaded, String> {
    policy.validate()?;
    let want = *blake3::hash(&policy.canonical_bytes()).as_bytes();
    if want != hash {
        return Err("policy hash does not match its content".into());
    }
    let c = |what: &str, src: &str| {
        expr::compile_with_width(src, X_WIDTH, &resolve)
            .map_err(|e| format!("{what}: {}", e.render(src)))
    };
    let entry = c("entry", &policy.entry)?;
    let exit_rule = if policy.exit.rule.trim().is_empty() {
        None
    } else {
        Some(c("exit.rule", &policy.exit.rule)?)
    };
    let invalidations = policy
        .invalidations
        .rules
        .iter()
        .enumerate()
        .map(|(i, r)| c(&format!("invalidations.rules[{i}]"), r))
        .collect::<Result<Vec<_>, _>>()?;
    let model = match &policy.model {
        None => None,
        Some(h) => {
            let dir = models_dir.ok_or("a model is named but no models directory is set")?;
            let a = mb_models::artifact::load(&dir.join(h), &|n| registry::index_of(n))
                .map_err(|e| format!("model {h}: {e}"))?;
            let got: String = a.hash().iter().map(|b| format!("{b:02x}")).collect();
            if &got != h {
                return Err(format!("model {h}: artifact hash is {got}"));
            }
            Some(a)
        }
    };
    Ok(Loaded {
        hash,
        policy,
        entry,
        exit_rule,
        invalidations,
        model,
    })
}

struct Slot {
    loaded: Loaded,
    state: PolicyState,
    reason: String,
    since: Ts,
    /// Entry times in the last hour (turnover limit).
    entries: Vec<Ts>,
    realized_today: f64,
    /// Tokens (asset index, or a pool id with the top bit set) a failed
    /// entry blocks until the entry condition is false once (no chasing).
    chase: Vec<u32>,
}

#[derive(Clone, Debug, Default)]
struct Pool {
    def: Option<InstrumentDef>,
    /// Index into `Core::assets`, once the pool's description is known.
    asset: Option<u32>,
    tier: String,
    base_raw: u64,
    quote_raw: u64,
    virtual_quote: i64,
    slot: u64,
    has_reserves: bool,
    /// Decision clock when the reserves were last read.
    reserves_at: Ts,
    stale: bool,
    fees: Option<FeeBps>,
    /// (time, quote vault) readings, oldest first, for the drained-pool
    /// check; bounded.
    history: Vec<(Ts, u64)>,
    /// Recent priority fees on this pool's accounts (p50, p90),
    /// micro-lamports per CU.
    prio: Option<(u64, u64)>,
    /// Share of buys sandwiched here recently, bps.
    sandwich_rate_bps: u32,
    /// Our own fills' effect on the reserves (base, quote) and when it was
    /// last at full strength: added to later readings, fading.
    impact: Option<(i128, i128, Ts)>,
}

const HISTORY_CAP: usize = 256;

#[derive(Clone, Debug, PartialEq)]
enum PosState {
    /// Entry intent sent; fill pending.
    Opening,
    Open,
    /// Exit intent sent; fill pending.
    Closing,
    /// A live transaction whose result we couldn't confirm: entries in its
    /// token are blocked until reconciliation says what happened.
    Unknown,
}

/// A token and the pools it trades in, in the order they were registered.
#[derive(Clone, Debug)]
struct Asset {
    mint: Pubkey,
    pools: Vec<InstrumentId>,
}

#[derive(Clone, Debug)]
struct Position {
    id: u64,
    policy: usize,
    /// The token held (None if its pool was never described).
    asset: Option<u32>,
    /// The pool it was opened in.
    pool: InstrumentId,
    state: PosState,
    opened_at: Ts,
    quote_in: u64,
    base: u64,
    entry_price: f64,
    /// Set when an exit failed and must be retried.
    exit_reason: String,
    /// The pool and reading a failed exit was filled against: the retry
    /// waits for a newer reading (or another pool), so a drained pool
    /// doesn't get an exit every tick.
    retry_slot: Option<(InstrumentId, u64)>,
    /// Network costs paid so far (entry, failed exits, rent), lamports.
    network: i64,
    /// The currency it's judged in (the setting when it was opened).
    currency: Currency,
    /// USDC spent on it through the entry's hop, micro-USDC (USDC mode).
    usdc_in: u64,
    /// SOL's USD price when it was opened.
    sol_usd_open: f64,
}

/// An external quote as last received, and where it came from.
#[derive(Clone, Debug)]
struct Quote {
    q: ExternalQuote,
    /// When the venue answered (the event's time).
    at: Ts,
    evidence: Option<[u8; 32]>,
}

#[derive(Clone, Debug)]
struct Pending {
    intent: Intent,
    due: Ts,
    max_slippage_bps: f64,
    /// What the transaction pays the network if it lands.
    network: NetworkCost,
    /// A live policy's: filled by what the executor finds on chain
    /// (`on_live_fill`), never by pool math.
    live: bool,
}

/// A live position as the executor's reconciliation sees it
/// ([`Core::live_positions`]).
#[derive(Clone, Debug, PartialEq)]
pub struct LivePosition {
    pub position: u64,
    /// The token held.
    pub asset: Pubkey,
    /// Raw units held (0 before the entry fills).
    pub base: u64,
    pub state: LiveState,
    /// The live intent waiting for its result, if any.
    pub pending: Option<Intent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveState {
    /// Entry sent, result pending.
    Opening,
    Open,
    /// Exit sent, result pending.
    Closing,
    /// A result or a balance we couldn't confirm: entries in its token are
    /// blocked until reconciliation resolves it.
    Unknown,
}

/// What the executor needs, beyond the intent, to build its transaction
/// ([`Core::live_order`]).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveOrderCtx {
    /// Each leg's pool: id, pool address, fee rates.
    pub pools: Vec<(InstrumentId, Pubkey, FeeBps)>,
    /// The policy's slippage limit for entries.
    pub max_slippage_bps: u32,
    /// The priority bid, micro-lamports per compute unit.
    pub priority_micro_lamports: u64,
}

/// Why a live policy is suspended on an engine without a live executor.
pub const LIVE_OFF: &str = "live trading is off on this engine (MB_LIVE=1, with a signer)";

/// How long a live transaction may go without a result before its position
/// is unknown (the executor normally answers well within it).
const LIVE_DEADLINE_US: i64 = 90 * US_PER_S;

pub struct Core {
    pub cfg: CoreConfig,
    features: Features,
    fv_out: Vec<mb_features::FeatureVector>,
    pools: Vec<Pool>,
    assets: Vec<Asset>,
    /// Asset index by mint; used when a pool is described, not per event.
    asset_ix: HashMap<Pubkey, u32>,
    slots: Vec<Slot>,
    positions: Vec<Position>,
    pending: Vec<Pending>,
    refusals: Vec<(usize, u32, &'static str, Ts)>,
    kill: bool,
    /// Who last turned the kill switch on or off.
    kill_by: String,
    clock: Ts,
    day: i64,
    realized_today: f64,
    next_intent: u64,
    next_position: u64,
    sol_usd: f64,
    /// Recent priority fees network-wide (p50, p90), micro-lamports per CU.
    prio_global: Option<(u64, u64)>,
    /// The accounting currency (owner setting).
    currency: Currency,
    /// The latest external quote per direction and size.
    quotes: Vec<Quote>,
    /// Live intents for the executor (`take_live`).
    live_out: Vec<Intent>,
    /// Tokens whose wallet balance reconciliation found changed from
    /// outside (`on_live_balance`): no entries until it agrees again.
    blocked: Vec<Pubkey>,
    /// Whether this engine can trade live policies (an executor is
    /// running). Off: they are suspended on restore, can't be resumed and
    /// make no intents.
    live_allowed: bool,
    /// Decision timings since the last `take_timings`, ns.
    pub timings: Vec<u64>,
}

impl Core {
    pub fn new(cfg: CoreConfig) -> Self {
        Core {
            cfg,
            features: Features::decide_only(),
            fv_out: Vec::with_capacity(4096),
            pools: Vec::with_capacity(1024),
            assets: Vec::with_capacity(1024),
            asset_ix: HashMap::new(),
            slots: vec![],
            positions: vec![],
            pending: vec![],
            refusals: vec![],
            kill: false,
            kill_by: String::new(),
            clock: i64::MIN,
            day: i64::MIN,
            realized_today: 0.0,
            next_intent: 1,
            next_position: 1,
            sol_usd: f64::NAN,
            prio_global: None,
            currency: Currency::Sol,
            quotes: vec![],
            live_out: vec![],
            blocked: vec![],
            live_allowed: true,
            timings: Vec::with_capacity(1024),
        }
    }

    pub fn clock(&self) -> Ts {
        self.clock
    }

    /// Whether live policies can trade here (the engine: whether its live
    /// executor started). Set before `restore`.
    pub fn set_live_allowed(&mut self, on: bool) {
        self.live_allowed = on;
    }

    /// True while any policy is loaded (not removed): inputs are journaled
    /// only then.
    pub fn has_policies(&self) -> bool {
        self.slots.iter().any(|s| s.state != PolicyState::Removed)
    }

    pub fn kill_engaged(&self) -> bool {
        self.kill
    }

    /// Who last turned the kill switch on or off ("owner", "kill file", …).
    pub fn kill_by(&self) -> &str {
        &self.kill_by
    }

    pub fn open_positions(&self) -> u32 {
        self.positions.len() as u32
    }

    /// Open positions of live policies (including unknown ones).
    pub fn live_open_positions(&self) -> u32 {
        self.positions
            .iter()
            .filter(|p| self.is_live(p.policy))
            .count() as u32
    }

    pub fn active_policies(&self) -> u32 {
        self.slots
            .iter()
            .filter(|s| s.state == PolicyState::Active)
            .count() as u32
    }

    fn pool(&mut self, id: InstrumentId) -> &mut Pool {
        let i = id.0 as usize;
        if i >= self.pools.len() {
            self.pools.resize_with(i + 1, Pool::default);
        }
        &mut self.pools[i]
    }

    fn advance(&mut self, at: Ts, sink: &mut dyn Sink) {
        if at > self.clock {
            self.clock = at;
        }
        let day = self.clock.div_euclid(DAY_US);
        if day != self.day {
            self.day = day;
            self.realized_today = 0.0;
            for s in &mut self.slots {
                s.realized_today = 0.0;
            }
        }
        self.run_due_fills(sink);
        // Policies start and expire as the clock passes their times, on
        // any input, so no decision ever runs on a stale state.
        let now = self.clock;
        for i in 0..self.slots.len() {
            let s = &self.slots[i];
            let p = &s.loaded.policy;
            // Expiry first: a clock that jumps past both times never makes
            // an expired policy active.
            let next = match s.state {
                PolicyState::Active | PolicyState::Pending | PolicyState::Suspended
                    if now >= p.expires_at =>
                {
                    Some(PolicyState::Expired)
                }
                PolicyState::Pending if now >= p.valid_from => Some(PolicyState::Active),
                _ => None,
            };
            if let Some(st) = next {
                let reason = if st == PolicyState::Expired {
                    "expires_at reached"
                } else {
                    "valid_from reached"
                };
                self.set_state(i, st, reason, sink);
            }
        }
    }

    // ----- inputs ---------------------------------------------------------

    /// Registers a pool's description.
    pub fn on_instrument(&mut self, def: &InstrumentDef) {
        self.describe(def);
    }

    /// Records a pool's description and files it under its token.
    fn describe(&mut self, def: &InstrumentDef) {
        self.file_under(def.id, def.base_mint);
        self.pool(def.id).def = Some(def.clone());
    }

    /// Files pool `id` under the token `mint` (moving it if it was filed
    /// under another).
    fn file_under(&mut self, id: InstrumentId, mint: Pubkey) -> u32 {
        let a = match self.asset_ix.get(&mint) {
            Some(a) => *a,
            None => {
                let a = self.assets.len() as u32;
                self.assets.push(Asset {
                    mint,
                    pools: vec![],
                });
                self.asset_ix.insert(mint, a);
                a
            }
        };
        let old = self.pool(id).asset.replace(a);
        if let Some(o) = old.filter(|o| *o != a) {
            self.assets[o as usize].pools.retain(|x| *x != id);
        }
        let pools = &mut self.assets[a as usize].pools;
        if !pools.contains(&id) {
            pools.push(id);
        }
        a
    }

    fn asset_of(&self, id: InstrumentId) -> Option<u32> {
        self.pools.get(id.0 as usize).and_then(|p| p.asset)
    }

    /// Whether `pos` holds the token pool `id` trades.
    fn holds_in(&self, pos: &Position, id: InstrumentId) -> bool {
        match pos.asset {
            Some(a) => self.asset_of(id) == Some(a),
            None => pos.pool == id,
        }
    }

    fn is_live(&self, i: usize) -> bool {
        self.slots[i].loaded.policy.mode == mb_contracts::policy::Mode::Live
    }

    /// The pools of `id`'s token quoted in the same mint as `id`, with fee
    /// rates known (and `id` itself): where an order in it may route.
    fn sibling_pools(&self, id: InstrumentId) -> Vec<InstrumentId> {
        let Some(a) = self.asset_of(id) else {
            return vec![id];
        };
        let quote = self.pools[id.0 as usize].def.as_ref().map(|d| d.quote_mint);
        self.assets[a as usize]
            .pools
            .iter()
            .copied()
            .filter(|x| {
                let d = self.pools[x.0 as usize].def.as_ref();
                *x == id
                    || (d.map(|d| d.quote_mint) == quote
                        && d.is_some_and(|d| Venue::of_dex(&d.dex).is_some())
                        && self.pools[x.0 as usize].fees.is_some())
            })
            .collect()
    }

    /// A uniform draw in [0, 1) for intent `id`, from the landing model's
    /// seed: the same every replay.
    fn draw(&self, id: u64, salt: u64) -> f64 {
        let mut z = self.cfg.landing.seed
            ^ id.wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ salt.wrapping_mul(0xd1b5_4a32_d192_ed03);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }

    /// When intent `id` lands after its decision: a draw from the landing
    /// model's delay distribution.
    fn landing_delay(&self, id: u64) -> i64 {
        let q = self.cfg.landing.delay_us;
        if q.iter().all(|x| *x == q[0]) {
            return q[0];
        }
        let pts = [
            (0.0, q[0] / 2),
            (0.1, q[0]),
            (0.5, q[1]),
            (0.9, q[2]),
            (0.99, q[3]),
            (1.0, q[3] * 3 / 2),
        ];
        let u = self.draw(id, 1);
        let k = pts
            .windows(2)
            .position(|w| u < w[1].0)
            .unwrap_or(pts.len() - 2);
        let ((u0, d0), (u1, d1)) = (pts[k], pts[k + 1]);
        d0 + ((u - u0) / (u1 - u0) * (d1 - d0) as f64) as i64
    }

    /// The chance, 0 to 1, that a transaction in pool `id` doesn't land
    /// now: more when the pool's price moved more over the last minute.
    fn fail_chance(&self, id: InstrumentId) -> f64 {
        let m = &self.cfg.landing;
        if m.fail_bps == 0 && m.fail_per_move_bps == 0 {
            return 0.0;
        }
        let p = &self.pools[id.0 as usize];
        let since = self.clock.saturating_sub(60 * US_PER_S);
        let then = p.history.iter().find(|(t, _)| *t >= since).map(|(_, q)| *q);
        let moved = match then {
            Some(q0) if q0 > 0 => 100.0 * (p.quote_raw as f64 / q0 as f64 - 1.0).abs(),
            _ => 0.0,
        };
        ((m.fail_bps as f64 + m.fail_per_move_bps as f64 * moved) / 1e4).min(0.5)
    }

    /// The key a failed entry blocks re-entry under: the token, or the pool
    /// when the token isn't known.
    fn chase_key(&self, id: InstrumentId) -> u32 {
        self.asset_of(id).unwrap_or(id.0 | 1 << 31)
    }

    /// What a venue needs to price a swap in pool `id` now.
    fn pool_state(&self, id: InstrumentId) -> PoolState {
        let p = &self.pools[id.0 as usize];
        PoolState {
            base_raw: p.base_raw,
            quote_raw: p.quote_raw,
            virtual_quote: p.virtual_quote,
            fees: p.fees.unwrap_or_default(),
            math: self.cfg.venue_math,
        }
    }

    /// What the router sees of `ids`: pools without a reading count as stale.
    fn candidates(&self, ids: &[InstrumentId]) -> Vec<Candidate> {
        ids.iter()
            .map(|id| {
                let p = &self.pools[id.0 as usize];
                Candidate {
                    id: *id,
                    venue: self.venue(*id),
                    state: self.pool_state(*id),
                    read_at: p.reserves_at,
                    stale: p.stale || !p.has_reserves,
                    // The expected cost: how often, times what it takes.
                    sandwich_bps: (p.sandwich_rate_bps as u64
                        * self.cfg.landing.exit_sandwich_bps as u64
                        / 10_000) as u32,
                    network: self.leg_cost(*id).total().max(0) as u64,
                }
            })
            .collect()
    }

    /// Where `pos` would sell now and what it would get: the router's exit
    /// leg over its token's pools. None if no pool has a live reading.
    fn best_exit_mode(&self, pos: &Position, mode: ExitMode) -> Option<(InstrumentId, u64)> {
        let cands = self.candidates(&self.sibling_pools(pos.pool));
        router::exit(&cands, pos.base, mode, pos.pool, self.clock, i64::MAX)
            .first()
            .map(|p| (p.id, p.out))
    }

    /// [`Self::best_exit_mode`], valued normally: the mark.
    fn best_exit(&self, pos: &Position) -> Option<(InstrumentId, u64)> {
        self.best_exit_mode(pos, ExitMode::Normal)
    }

    fn mint_of(&self, a: Option<u32>) -> Pubkey {
        a.map_or(UNKNOWN_ASSET, |a| self.assets[a as usize].mint)
    }

    fn quote_mint(&self, id: InstrumentId) -> Pubkey {
        self.pools[id.0 as usize]
            .def
            .as_ref()
            .map_or(UNKNOWN_ASSET, |d| d.quote_mint)
    }

    /// What one swap in pool `id` pays the network if it lands (no rent):
    /// the base fee, a priority fee at the configured percentile of recent
    /// fees on the pool's accounts (or network-wide, or the default), and
    /// the tip.
    fn leg_cost(&self, id: InstrumentId) -> NetworkCost {
        let c = &self.cfg.costs;
        let price = self.priority_price(id);
        let cu = venue::compute_units(self.venue(id)) as u128;
        NetworkCost {
            base: c.base_fee,
            priority: (cu * price as u128 / 1_000_000) as u64,
            tip: c.tip,
            rent: 0,
        }
    }

    /// The priority bid for a swap in pool `id`, micro-lamports per CU: the
    /// configured percentile of recent fees on the pool's accounts, else
    /// network-wide, else the default.
    fn priority_price(&self, id: InstrumentId) -> u64 {
        let c = &self.cfg.costs;
        let pick = |(p50, p90): (u64, u64)| {
            if c.priority_percentile >= 90 {
                p90
            } else {
                p50
            }
        };
        self.pools
            .get(id.0 as usize)
            .and_then(|p| p.prio)
            .or(self.prio_global)
            .map_or(c.priority_default, pick)
    }

    /// The priority fee a hop leg adds to its transaction (its compute
    /// units at the network-wide bid).
    fn hop_priority(&self) -> u64 {
        let c = &self.cfg.costs;
        let price = self.prio_global.map_or(c.priority_default, |(p50, p90)| {
            if c.priority_percentile >= 90 {
                p90
            } else {
                p50
            }
        });
        (venue::compute_units(Venue::Jupiter) as u128 * price as u128 / 1_000_000) as u64
    }

    fn venue(&self, id: InstrumentId) -> Venue {
        self.pools[id.0 as usize]
            .def
            .as_ref()
            .and_then(|d| Venue::of_dex(&d.dex))
            .unwrap_or(Venue::PumpSwap)
    }

    pub fn on_pool_params(&mut self, p: &PoolParams, sink: &mut dyn Sink) {
        self.pool(p.id).fees = Some(p.fees);
        self.pool(p.id).sandwich_rate_bps = p.sandwich_rate_bps;
        sink.put(&Record::PoolParams(p.clone()));
    }

    /// The accounting currency changed (owner setting). Open positions keep
    /// the currency they were opened in.
    pub fn on_currency(&mut self, currency: Currency, sink: &mut dyn Sink) {
        self.currency = currency;
        sink.put(&Record::Currency {
            currency,
            at: self.clock,
        });
    }

    pub fn currency(&self) -> Currency {
        self.currency
    }

    /// Converting `amount` of `mint_in` to `mint_out` through the external
    /// quote nearest in size (scaled to `amount`): what it returns and the
    /// quote's evidence. Only quotes still valid now, unless `stale_ok`.
    fn hop(
        &self,
        mint_in: Pubkey,
        mint_out: Pubkey,
        amount: u64,
        stale_ok: bool,
    ) -> Option<(u64, Option<[u8; 32]>)> {
        let mut best: Option<(&Quote, f64)> = None;
        for x in &self.quotes {
            if x.q.mint_in != mint_in || x.q.mint_out != mint_out || x.q.amount_in == 0 {
                continue;
            }
            if !stale_ok && x.q.is_stale(x.at, self.clock) {
                continue;
            }
            let d = (amount.max(1) as f64 / x.q.amount_in as f64).ln().abs();
            if best.is_none_or(|(_, bd)| d < bd) {
                best = Some((x, d));
            }
        }
        let (x, _) = best?;
        let out = (amount as u128 * x.q.amount_out as u128 / x.q.amount_in as u128) as u64;
        Some((out, x.evidence))
    }

    /// SOL's worth in micro-USDC for a USDC-mode exit: the hop at the last
    /// quote (stale or not: holding is the risk), else the reference price
    /// less [`HOP_FALLBACK_BPS`]; 0 with neither.
    fn sol_to_usdc(&self, lamports: u64) -> (u64, Option<[u8; 32]>) {
        if let Some(x) = self.hop(wsol(), usdc(), lamports, true) {
            return x;
        }
        if self.sol_usd.is_finite() {
            let usd = lamports as f64 / SOL * self.sol_usd * (1.0 - HOP_FALLBACK_BPS / 1e4);
            return ((usd * MICRO) as u64, None);
        }
        (0, None)
    }

    /// Lamports' worth in micro-USDC at the reference price (network costs
    /// in USDC terms).
    fn lamports_usdc(&self, lamports: i64) -> i64 {
        lamports_usdc(lamports, self.sol_usd)
    }

    /// The brain dropped events: every pool is stale until fresh data.
    pub fn on_dropped(&mut self) {
        for p in &mut self.pools {
            p.stale = true;
        }
        self.features.forget_vault_readings();
    }

    /// One event, at decision clock `at` (its `available_at`, or later).
    pub fn on_event(&mut self, ev: &Event, at: Ts, stages: Stages, sink: &mut dyn Sink) {
        self.advance(at, sink);
        self.fv_out.clear();
        self.features.on_event(ev, &mut self.fv_out);
        match &ev.body {
            Body::Instrument(info) => {
                self.describe(&info.def);
                self.pool(info.def.id).tier = info.tier.clone();
            }
            Body::PriceRef(r) if r.asset.to_string() == WSOL => self.sol_usd = r.usd,
            Body::Quote(q) => {
                let at = ev.event_time;
                let evidence = ev.evidence.map(|e| e.hash);
                let same = |x: &Quote| {
                    x.q.mint_in == q.mint_in
                        && x.q.mint_out == q.mint_out
                        && x.q.amount_in == q.amount_in
                };
                match self.quotes.iter_mut().find(|x| same(x)) {
                    Some(x) if x.at <= at => {
                        *x = Quote {
                            q: q.clone(),
                            at,
                            evidence,
                        }
                    }
                    Some(_) => {}
                    None => self.quotes.push(Quote {
                        q: q.clone(),
                        at,
                        evidence,
                    }),
                }
            }
            Body::Network(n) => {
                if let (Some(a), Some(b)) = (n.prio_fee_p50, n.prio_fee_p90) {
                    match ev.instrument {
                        Some(id) => self.pool(id).prio = Some((a, b)),
                        None => self.prio_global = Some((a, b)),
                    }
                }
            }
            Body::Gap(g) => {
                // Any non-CoinGecko gap leaves on-chain state unknown. After
                // a gap in the engine's own feed, a vault update may have
                // been missed, so composing from the other side's last value
                // waits for a full reading (the brain reseeds on reconnect).
                if !g.feed.starts_with("coingecko") {
                    let forget = g.feed == ENGINE_FEED;
                    let mark = |p: &mut Pool| {
                        p.stale = true;
                        if forget {
                            p.has_reserves = false;
                        }
                    };
                    match ev.instrument {
                        Some(id) => mark(self.pool(id)),
                        None => self.pools.iter_mut().for_each(mark),
                    }
                }
            }
            Body::PoolReserves(r) => {
                let Some(id) = ev.instrument else { return };
                let clock = self.clock;
                let half = self.cfg.landing.impact_half_life_us;
                let p = self.pool(id);
                if r.slot < p.slot {
                    return;
                }
                p.slot = r.slot;
                p.base_raw = r.base_raw;
                p.quote_raw = r.quote_raw;
                // Our own fills are still in the pool, fading by half each
                // half-life, until later swaps absorb them.
                if let Some((db, dq, at)) = p.impact {
                    let f = 0.5f64.powf((clock - at).max(0) as f64 / half.max(1) as f64);
                    let (b, q) = ((db as f64 * f) as i128, (dq as f64 * f) as i128);
                    if half <= 0 || f < 0.01 {
                        p.impact = None;
                    } else {
                        p.base_raw = (r.base_raw as i128 + b).max(0) as u64;
                        p.quote_raw = (r.quote_raw as i128 + q).max(0) as u64;
                    }
                }
                p.virtual_quote = r.virtual_quote;
                p.has_reserves = true;
                // How old the reading is: when it was taken (for the
                // engine's feed, when its slot was first seen), not when it
                // reached us.
                p.reserves_at = ev.event_time.min(clock);
                p.stale = false;
                if p.history.len() == HISTORY_CAP {
                    p.history.remove(0);
                }
                p.history.push((clock, r.quote_raw));
                self.decide(id, stages, sink);
            }
            _ => {}
        }
    }

    /// Time passes without an event: due fills, expiries, time exits.
    pub fn on_tick(&mut self, at: Ts, sink: &mut dyn Sink) {
        self.advance(at, sink);
        // Time-based exits, and exits that must be retried.
        let ids: Vec<InstrumentId> = {
            let mut v: Vec<InstrumentId> = self
                .positions
                .iter()
                .filter(|p| p.state == PosState::Open)
                .map(|p| p.pool)
                .collect();
            v.sort_by_key(|i| i.0);
            v.dedup();
            v
        };
        for id in ids {
            self.manage_exits(id, Stages::default(), sink);
        }
    }

    pub fn load_policy(&mut self, loaded: Loaded, sink: &mut dyn Sink) {
        let now = self.clock;
        let name = loaded.policy.name.clone();
        let state = if now >= loaded.policy.expires_at {
            PolicyState::Expired
        } else if now >= loaded.policy.valid_from {
            PolicyState::Active
        } else {
            PolicyState::Pending
        };
        sink.put(&Record::PolicyLoaded {
            hash: loaded.hash,
            policy: Box::new(loaded.policy.clone()),
            at: now,
        });
        let slot = Slot {
            loaded,
            state,
            reason: "loaded".into(),
            since: now,
            entries: vec![],
            realized_today: 0.0,
            chase: vec![],
        };
        // A new version replaces the old in place; open positions carry over.
        if let Some(i) = self.slots.iter().position(|s| s.loaded.policy.name == name) {
            let realized = self.slots[i].realized_today;
            let entries = std::mem::take(&mut self.slots[i].entries);
            self.slots[i] = slot;
            self.slots[i].realized_today = realized;
            self.slots[i].entries = entries;
            self.journal_state(i, sink);
        } else {
            self.slots.push(slot);
            self.journal_state(self.slots.len() - 1, sink);
        }
    }

    pub fn on_policy_cmd(&mut self, name: &str, cmd: &PolicyCmd, sink: &mut dyn Sink) -> bool {
        let Some(i) = self.slots.iter().position(|s| s.loaded.policy.name == name) else {
            return false;
        };
        match cmd {
            PolicyCmd::Suspend { reason } => {
                if matches!(
                    self.slots[i].state,
                    PolicyState::Active | PolicyState::Pending
                ) {
                    self.set_state(i, PolicyState::Suspended, reason, sink);
                }
            }
            PolicyCmd::Resume => {
                if self.slots[i].state == PolicyState::Suspended
                    && (self.live_allowed || !self.is_live(i))
                {
                    let p = &self.slots[i].loaded.policy;
                    let st = if self.clock >= p.expires_at {
                        PolicyState::Expired
                    } else if self.clock >= p.valid_from {
                        PolicyState::Active
                    } else {
                        PolicyState::Pending
                    };
                    self.set_state(i, st, "resumed by the owner", sink);
                }
            }
            PolicyCmd::Remove => {
                self.set_state(i, PolicyState::Removed, "removed by the owner", sink);
            }
        }
        true
    }

    pub fn on_kill(&mut self, engaged: bool, flatten: bool, by: &str, sink: &mut dyn Sink) {
        self.kill = engaged;
        self.kill_by = by.to_string();
        sink.put(&Record::Kill {
            engaged,
            flatten,
            by: by.to_string(),
            at: self.clock,
        });
        if engaged && flatten {
            self.close_all(None, "kill", sink);
        }
    }

    /// Exits every position (of policy `only`, if given). Entries still
    /// filling are marked, and sold the moment they fill.
    fn close_all(&mut self, only: Option<usize>, why: &str, sink: &mut dyn Sink) {
        let mut ids = vec![];
        for p in &mut self.positions {
            if only.is_some_and(|i| p.policy != i) {
                continue;
            }
            match p.state {
                PosState::Open => ids.push(p.id),
                PosState::Opening if p.exit_reason.is_empty() => p.exit_reason = why.to_string(),
                _ => {}
            }
        }
        for id in ids {
            self.exit(id, why, Stages::default(), sink);
        }
    }

    // ----- policy state -----------------------------------------------------

    fn set_state(&mut self, i: usize, st: PolicyState, reason: &str, sink: &mut dyn Sink) {
        let s = &mut self.slots[i];
        if s.state == st && s.reason == reason {
            return;
        }
        s.state = st;
        s.reason = reason.to_string();
        s.since = self.clock;
        self.journal_state(i, sink);
        // Expired or removed: close what it holds.
        if matches!(st, PolicyState::Expired | PolicyState::Removed) {
            let why = if st == PolicyState::Expired {
                "expired"
            } else {
                "removed"
            };
            self.close_all(Some(i), why, sink);
        }
    }

    fn journal_state(&self, i: usize, sink: &mut dyn Sink) {
        let s = &self.slots[i];
        sink.put(&Record::PolicyState {
            name: s.loaded.policy.name.clone(),
            hash: s.loaded.hash,
            state: s.state,
            reason: s.reason.clone(),
            at: s.since,
        });
    }

    pub fn statuses(&self) -> Vec<PolicyStatus> {
        let hour_ago = self.clock.saturating_sub(3600 * US_PER_S);
        self.slots
            .iter()
            .enumerate()
            .map(|(i, s)| PolicyStatus {
                name: s.loaded.policy.name.clone(),
                version: s.loaded.policy.version,
                hash: s.loaded.hash,
                state: s.state,
                reason: s.reason.clone(),
                since: s.since,
                open_positions: self.positions.iter().filter(|p| p.policy == i).count() as u32,
                entries_last_hour: s.entries.iter().filter(|t| **t > hour_ago).count() as u32,
                realized_pnl_today: s.realized_today,
            })
            .collect()
    }

    // ----- deciding -----------------------------------------------------------

    fn selects(&self, i: usize, id: InstrumentId) -> bool {
        match &self.slots[i].loaded.policy.instruments {
            Selector::Ids(v) => v.contains(&id),
            Selector::Tier(t) => self.pools.get(id.0 as usize).is_some_and(|p| &p.tier == t),
        }
    }

    /// Fills `x` with the features of `id` as of now. False if the pool is
    /// unknown or quiet.
    fn vector(&self, id: InstrumentId, x: &mut [f64; X_WIDTH]) -> bool {
        let mut f = [f64::NAN; registry::N];
        if !self.features.vector_at(id, self.clock, &mut f) {
            return false;
        }
        x[..registry::N].copy_from_slice(&f);
        x[X_SCORE] = f64::NAN;
        x[X_PNL_PCT] = f64::NAN;
        x[X_HELD_S] = f64::NAN;
        true
    }

    fn decide(&mut self, id: InstrumentId, stages: Stages, sink: &mut dyn Sink) {
        let interested = (0..self.slots.len()).any(|i| {
            self.selects(i, id)
                && (self.slots[i].state == PolicyState::Active
                    || self
                        .positions
                        .iter()
                        .any(|p| p.policy == i && self.holds_in(p, id)))
        });
        if !interested {
            return;
        }
        let t0 = Instant::now();
        self.manage_exits(id, stages, sink);
        self.entries(id, stages, t0, sink);
        self.timings.push(t0.elapsed().as_nanos() as u64);
    }

    fn entries(&mut self, id: InstrumentId, stages: Stages, t0: Instant, sink: &mut dyn Sink) {
        let mut x = [f64::NAN; X_WIDTH];
        let mut have_x = false;
        // Models scored in this decision (no allocation on the hot path;
        // past eight distinct models, the rest are scored each time).
        let mut scored = [([0u8; 32], 0.0f64); 8];
        let mut n_scored = 0usize;
        for i in 0..self.slots.len() {
            if self.slots[i].state != PolicyState::Active || !self.selects(i, id) {
                continue;
            }
            let holding = self
                .positions
                .iter()
                .any(|p| p.policy == i && self.holds_in(p, id));
            let rules = !self.slots[i].loaded.invalidations.is_empty();
            if holding && !rules {
                continue;
            }
            if !have_x {
                if !self.vector(id, &mut x) {
                    return;
                }
                have_x = true;
            }
            let s = &self.slots[i];
            // A model is scored once per decision, however many policies use
            // it (the tournament enters one model in several pools).
            x[X_SCORE] = match s.loaded.model.as_ref() {
                None => f64::NAN,
                Some(m) => match scored[..n_scored].iter().find(|(h, _)| *h == m.hash()) {
                    Some((_, v)) => *v,
                    None => {
                        let v = m.score(&x[..registry::N]);
                        if n_scored < scored.len() {
                            scored[n_scored] = (m.hash(), v);
                            n_scored += 1;
                        }
                        v
                    }
                },
            };
            // Invalidation rules suspend the whole policy, on any reading of
            // any pool it trades, whether or not it would enter. Its open
            // positions still exit; the owner resumes it.
            if let Some(k) = s
                .loaded
                .invalidations
                .iter()
                .position(|r| r.eval(&x) == 1.0)
            {
                let why = format!(
                    "invalidation rule {k} on {}: {}",
                    id.0, s.loaded.policy.invalidations.rules[k]
                );
                self.set_state(i, PolicyState::Suspended, &why, sink);
                continue;
            }
            let fires = s.loaded.entry.eval(&x) == 1.0;
            // No chasing: after a failed entry in this token, the signal
            // must reset (go false) before the policy enters it again.
            let key = self.chase_key(id);
            if let Some(k) = self.slots[i].chase.iter().position(|c| *c == key) {
                if !fires {
                    self.slots[i].chase.swap_remove(k);
                }
                continue;
            }
            if holding || !fires {
                continue;
            }
            if let Some(check) = self.risk(i, id, &x) {
                self.refuse(i, id, check.0, check.1, sink);
                continue;
            }
            let mut st = stages;
            st.decided_at = self.clock;
            st.decide_ns = t0.elapsed().as_nanos() as u64;
            self.enter(i, id, &x, st, sink);
        }
    }

    /// The first check that refuses an entry, with detail; `None` = clear.
    fn risk(
        &self,
        i: usize,
        id: InstrumentId,
        x: &[f64; X_WIDTH],
    ) -> Option<(&'static str, String)> {
        let s = &self.slots[i];
        let p = &s.loaded.policy;
        let pool = &self.pools[id.0 as usize];
        let now = self.clock;
        if self.kill {
            return Some(("kill_switch", "the kill switch is engaged".into()));
        }
        // A live transaction in this token we couldn't confirm, or a wallet
        // balance that changed from outside: no live entries until
        // reconciliation says what happened. Paper policies trade on (the
        // wallet isn't theirs), the calibration's paper twin included.
        let live = self.is_live(i);
        if live
            && self
                .positions
                .iter()
                .any(|q| q.state == PosState::Unknown && self.holds_in(q, id))
        {
            return Some((
                "unknown_position",
                "a live transaction in this token is unconfirmed".into(),
            ));
        }
        if live
            && !self.blocked.is_empty()
            && self.blocked.contains(&self.mint_of(self.asset_of(id)))
        {
            return Some((
                "unknown_position",
                "the wallet's balance of this token changed from outside".into(),
            ));
        }
        let Some(fees) = pool.fees else {
            return Some((
                "fee_unknown",
                "no calibrated fee rates for this pool yet".into(),
            ));
        };
        let _ = fees;
        let budget = p.latency_budget_ms as i64 * 1000;
        if !pool.has_reserves || pool.stale {
            return Some(("stale", "no live reserves".into()));
        }
        let age = now.saturating_sub(pool.reserves_at);
        if age > budget {
            return Some((
                "stale",
                format!(
                    "reserves {} ms old, budget {} ms",
                    age / 1000,
                    p.latency_budget_ms
                ),
            ));
        }
        let gap_idx = registry::index_of("cg_vs_chain_bps").expect("feature");
        let gap = x[gap_idx];
        if p.invalidations.max_ref_gap_pct > 0.0
            && gap.is_finite()
            && gap.abs() > p.invalidations.max_ref_gap_pct * 100.0
        {
            return Some(("ref_gap", format!("CoinGecko vs chain {:.0} bps", gap)));
        }
        if p.invalidations.reserve_drop_pct > 0.0 {
            let since = now.saturating_sub(p.invalidations.reserve_drop_window_s as i64 * US_PER_S);
            let peak = pool
                .history
                .iter()
                .filter(|(t, _)| *t >= since)
                .map(|(_, q)| *q)
                .max()
                .unwrap_or(pool.quote_raw);
            if peak > 0 {
                let drop = 100.0 * (1.0 - pool.quote_raw as f64 / peak as f64);
                if drop > p.invalidations.reserve_drop_pct {
                    return Some((
                        "reserve_drop",
                        format!(
                            "quote reserve down {drop:.0}% in {} s",
                            p.invalidations.reserve_drop_window_s
                        ),
                    ));
                }
            }
        }
        let liq = pool.quote_raw as f64 / SOL;
        if liq < p.limits.min_liquidity_quote {
            return Some((
                "min_liquidity",
                format!(
                    "{liq:.2} SOL in the pool, floor {}",
                    p.limits.min_liquidity_quote
                ),
            ));
        }
        let mine: Vec<&Position> = self.positions.iter().filter(|q| q.policy == i).collect();
        if mine.len() as u32 >= p.limits.max_positions {
            return Some(("max_positions", format!("{} open", mine.len())));
        }
        let at_risk: f64 = mine.iter().map(|q| q.quote_in as f64 / SOL).sum();
        if at_risk + p.size.quote_per_trade > p.limits.max_notional_quote + 1e-12 {
            return Some((
                "max_notional",
                format!(
                    "{at_risk:.2} SOL open, limit {}",
                    p.limits.max_notional_quote
                ),
            ));
        }
        let hour_ago = now.saturating_sub(3600 * US_PER_S);
        let recent = s.entries.iter().filter(|t| **t > hour_ago).count() as u32;
        if recent >= p.limits.max_entries_per_hour {
            return Some(("turnover", format!("{recent} entries in the last hour")));
        }
        if -s.realized_today >= p.limits.daily_loss_quote {
            return Some((
                "daily_loss",
                format!("{:.3} SOL lost today", -s.realized_today),
            ));
        }
        // Global limits.
        if self.positions.len() as u32 >= self.cfg.max_open_positions {
            return Some(("global_positions", format!("{} open", self.positions.len())));
        }
        let exposure: f64 = self.positions.iter().map(|q| q.quote_in as f64 / SOL).sum();
        if exposure + p.size.quote_per_trade > self.cfg.max_exposure_quote + 1e-12 {
            return Some(("global_exposure", format!("{exposure:.2} SOL open")));
        }
        if -self.realized_today >= self.cfg.daily_loss_quote {
            return Some((
                "global_daily_loss",
                format!("{:.3} SOL lost today", -self.realized_today),
            ));
        }
        None
    }

    fn refuse(
        &mut self,
        i: usize,
        id: InstrumentId,
        check: &'static str,
        detail: String,
        sink: &mut dyn Sink,
    ) {
        let now = self.clock;
        if let Some(r) = self
            .refusals
            .iter_mut()
            .find(|r| r.0 == i && r.1 == id.0 && r.2 == check)
        {
            if now.saturating_sub(r.3) < REFUSAL_EVERY_US {
                return;
            }
            r.3 = now;
        } else {
            self.refusals.push((i, id.0, check, now));
        }
        sink.put(&Record::Refusal(Box::new(Refusal {
            policy: self.slots[i].loaded.policy.name.clone(),
            instrument: Some(id),
            side: Side::Buy,
            check: check.to_string(),
            detail,
            at: now,
        })));
    }

    fn decimals(&self, id: InstrumentId) -> (u8, u8) {
        self.pools[id.0 as usize]
            .def
            .as_ref()
            .map_or((6, 9), |d| (d.base_decimals, d.quote_decimals))
    }

    fn enter(
        &mut self,
        i: usize,
        id: InstrumentId,
        x: &[f64; X_WIDTH],
        stages: Stages,
        sink: &mut dyn Sink,
    ) {
        let p = &self.slots[i].loaded.policy;
        let budget = p.latency_budget_ms as i64 * 1000;
        // Sizes are in SOL. In USDC mode the same size is bought with USDC
        // at SOL's price, converted to SOL by a hop leg in the same
        // transaction (pools are quoted in SOL).
        let currency = self.currency;
        if currency == Currency::Usdc && self.is_live(i) {
            // A hop leg goes through Jupiter, whose transactions use
            // address lookup tables, which the signer can't check (it has
            // no RPC), so it refuses them: a live USDC-mode position could
            // be opened but never closed. Live trades are SOL-only until
            // the signer can check lookup tables.
            self.refuse(
                i,
                id,
                "live_sol_only",
                "live trading runs in SOL mode only (the signer can't check a USDC hop yet)".into(),
                sink,
            );
            return;
        }
        let (spend, hop) = match currency {
            Currency::Sol => ((p.size.quote_per_trade * SOL).round() as u64, None),
            Currency::Usdc => {
                if !self.sol_usd.is_finite() {
                    self.refuse(
                        i,
                        id,
                        "no_sol_price",
                        "USDC mode needs SOL's price".into(),
                        sink,
                    );
                    return;
                }
                let usdc_in = (p.size.quote_per_trade * self.sol_usd * MICRO).round() as u64;
                let Some((sol, evidence)) = self.hop(usdc(), wsol(), usdc_in, false) else {
                    self.refuse(
                        i,
                        id,
                        "hop_quote_stale",
                        "no valid USDC→SOL quote".into(),
                        sink,
                    );
                    return;
                };
                (sol, Some((usdc_in, evidence)))
            }
        };
        let p = &self.slots[i].loaded.policy;
        // The signal came from `id`; the order goes to the token's cheapest
        // fresh pool (`id` itself when it's the only one).
        let signal = id;
        let cands = self.candidates(&self.sibling_pools(signal));
        let Some(pick) = router::enter(&cands, spend, self.clock, budget)
            .first()
            .copied()
        else {
            self.refuse(
                i,
                id,
                "no_liquidity",
                "the pool cannot fill this size".into(),
                sink,
            );
            return;
        };
        let id = pick.id;
        let (bd, qd) = self.decimals(id);
        let asset = self.asset_of(id);
        let leg = Leg {
            venue: self.venue(id),
            pool: Some(id),
            quote: None,
            mint_in: self.quote_mint(id),
            mint_out: self.mint_of(asset),
            amount_in: spend,
            expected_out: pick.out,
            expected_fees: pick.fees,
        };
        let inputs = self.slots[i]
            .loaded
            .entry
            .names()
            .iter()
            .zip(self.slots[i].loaded.entry.offsets())
            .map(|(n, o)| (n.clone(), x[*o]))
            .collect();
        let mut legs = vec![leg];
        if let Some((usdc_in, evidence)) = hop {
            legs.insert(
                0,
                Leg {
                    venue: Venue::Jupiter,
                    pool: None,
                    quote: evidence,
                    mint_in: usdc(),
                    mint_out: wsol(),
                    amount_in: usdc_in,
                    expected_out: spend,
                    expected_fees: 0,
                },
            );
        }
        let intent = Intent {
            id: self.next_intent,
            policy: p.name.clone(),
            policy_hash: self.slots[i].loaded.hash,
            instrument: id,
            asset: self.mint_of(asset),
            route: Route {
                purpose: Purpose::Enter,
                legs,
            },
            side: Side::Buy,
            position: self.next_position,
            amount_in: spend,
            expected_out: pick.out,
            expected_price: amm::price(pick.amount_in, pick.out, bd, qd),
            reason: "entry".into(),
            slot: self.pools[id.0 as usize].slot,
            stages,
            inputs,
        };
        if !sink.put(&Record::Intent(Box::new(intent.clone()))) {
            // Nothing leaves without its record: refuse instead.
            self.refuse(
                i,
                id,
                "journal_full",
                "the journal queue is full".into(),
                sink,
            );
            return;
        }
        let max_slip = p.limits.max_slippage_bps as f64;
        self.next_intent += 1;
        self.positions.push(Position {
            id: self.next_position,
            policy: i,
            asset,
            pool: id,
            state: PosState::Opening,
            opened_at: self.clock,
            quote_in: spend,
            base: 0,
            entry_price: f64::NAN,
            exit_reason: String::new(),
            retry_slot: None,
            network: 0,
            currency,
            usdc_in: hop.map_or(0, |h| h.0),
            sol_usd_open: self.sol_usd,
        });
        self.next_position += 1;
        self.slots[i]
            .entries
            .retain(|t| *t > self.clock.saturating_sub(3600 * US_PER_S));
        self.slots[i].entries.push(self.clock);
        // A new token account for the position: rent, refunded on exit.
        let mut network = self.leg_cost(id);
        network.rent = self.cfg.costs.token_account_rent as i64;
        if hop.is_some() {
            network.priority += self.hop_priority();
        }
        let due = self.clock + self.landing_delay(intent.id);
        let live = self.is_live(i);
        if live {
            self.live_out.push(intent.clone());
        }
        self.pending.push(Pending {
            intent,
            due,
            max_slippage_bps: max_slip,
            network,
            live,
        });
    }

    /// Exits for the open positions in the token pool `id` trades, valued
    /// in whichever of the token's pools pays most.
    fn manage_exits(&mut self, id: InstrumentId, stages: Stages, sink: &mut dyn Sink) {
        let now = self.clock;
        let mut x = [f64::NAN; X_WIDTH];
        // The pool `x` holds features for.
        let mut x_of: Option<InstrumentId> = None;
        let mut k = 0;
        while k < self.positions.len() {
            let pos = &self.positions[k];
            if pos.state != PosState::Open || !self.holds_in(pos, id) {
                k += 1;
                continue;
            }
            let pid = pos.id;
            let Some((xp, mark)) = self.best_exit(pos) else {
                // Nothing live to value it on (after a restart, before the
                // first reading; after a gap): wait, unless its pools never
                // come back.
                let held_s = now.saturating_sub(pos.opened_at) as f64 / 1e6;
                let max_hold = self.slots[pos.policy].loaded.policy.exit.max_hold_s as f64;
                if held_s >= max_hold + WRITE_OFF_AFTER_S {
                    self.write_off(k, sink);
                } else {
                    k += 1;
                }
                continue;
            };
            // Net of what it has paid the network and what selling would, in
            // the currency it's judged in.
            let exit_cost = self.leg_cost(xp).total() - self.cfg.costs.token_account_rent as i64;
            let pnl_pct = match pos.currency {
                Currency::Sol => {
                    let net = mark as i64 - pos.network - exit_cost;
                    100.0 * (net as f64 / pos.quote_in as f64 - 1.0)
                }
                Currency::Usdc => {
                    let costs = pos.network + exit_cost + self.hop_priority() as i64;
                    let net = self.sol_to_usdc(mark).0 as i64 - self.lamports_usdc(costs);
                    100.0 * (net as f64 / pos.usdc_in.max(1) as f64 - 1.0)
                }
            };
            let held_s = now.saturating_sub(pos.opened_at) as f64 / 1e6;
            let p = &self.slots[pos.policy].loaded.policy;
            if mark == 0 && held_s >= p.exit.max_hold_s as f64 + WRITE_OFF_AFTER_S {
                self.write_off(k, sink);
                continue;
            }
            let mut why: Option<&'static str> = None;
            if !pos.exit_reason.is_empty() {
                let slot = self.pools[xp.0 as usize].slot;
                if pos.retry_slot.is_some_and(|(rp, s)| rp == xp && slot <= s) {
                    k += 1;
                    continue;
                }
                why = Some("retry");
            } else if pnl_pct >= p.exit.take_profit_pct {
                why = Some("take_profit");
            } else if pnl_pct <= -p.exit.stop_loss_pct {
                why = Some("stop_loss");
            } else if held_s >= p.exit.max_hold_s as f64 {
                why = Some("max_hold");
            } else if self.slots[pos.policy].loaded.exit_rule.is_some() {
                // Exit rules read the features of the pool it was bought in.
                let at = pos.pool;
                if x_of != Some(at) {
                    x_of = self.vector(at, &mut x).then_some(at);
                }
                if x_of.is_some() {
                    x[X_PNL_PCT] = pnl_pct;
                    x[X_HELD_S] = held_s;
                    let rule = self.slots[pos.policy].loaded.exit_rule.as_ref();
                    if rule.is_some_and(|r| r.eval(&x) == 1.0) {
                        why = Some("rule");
                    }
                }
            }
            if let Some(why) = why {
                let why = if why == "retry" {
                    self.positions[k].exit_reason.clone()
                } else {
                    why.to_string()
                };
                self.exit(pid, &why, stages, sink);
            }
            k += 1;
        }
    }

    fn exit(&mut self, position: u64, why: &str, mut stages: Stages, sink: &mut dyn Sink) {
        let Some(k) = self.positions.iter().position(|p| p.id == position) else {
            return;
        };
        let pos = self.positions[k].clone();
        if !self.live_allowed && self.is_live(pos.policy) {
            // No executor to send it: the position is held as it is (an
            // intent here would only wait, then turn unknown).
            return;
        }
        // The router's pool now: under stress (a stop-loss, a retried exit)
        // the one most certain to land. The one it was bought in, on its
        // last reading, if none has a live one (a flatten during a gap).
        let mode = if why == "stop_loss" || !pos.exit_reason.is_empty() {
            ExitMode::Stressed {
                adverse_quote: pos.quote_in.saturating_mul(STRESS_ADVERSE_X),
            }
        } else {
            ExitMode::Normal
        };
        let xp = self
            .best_exit_mode(&pos, mode)
            .map_or(pos.pool, |(id, _)| id);
        let (bd, qd) = self.decimals(xp);
        let (expected, fees_quote) = venue::sell(self.venue(xp), &self.pool_state(xp), pos.base)
            .map_or((0, 0), |s| (s.amount_out, s.fees_quote));
        stages.decided_at = self.clock;
        let leg = Leg {
            venue: self.venue(xp),
            pool: Some(xp),
            quote: None,
            mint_in: self.mint_of(pos.asset),
            mint_out: self.quote_mint(xp),
            amount_in: pos.base,
            expected_out: expected,
            expected_fees: fees_quote,
        };
        let mut legs = vec![leg];
        if pos.currency == Currency::Usdc {
            let (usdc_out, evidence) = self.sol_to_usdc(expected);
            legs.push(Leg {
                venue: Venue::Jupiter,
                pool: None,
                quote: evidence,
                mint_in: wsol(),
                mint_out: usdc(),
                amount_in: expected,
                expected_out: usdc_out,
                expected_fees: 0,
            });
        }
        let intent = Intent {
            id: self.next_intent,
            policy: self.slots[pos.policy].loaded.policy.name.clone(),
            policy_hash: self.slots[pos.policy].loaded.hash,
            instrument: xp,
            asset: self.mint_of(pos.asset),
            route: Route {
                purpose: Purpose::Exit,
                legs,
            },
            side: Side::Sell,
            position,
            amount_in: pos.base,
            expected_out: expected,
            expected_price: amm::price(expected, pos.base, bd, qd),
            reason: why.to_string(),
            slot: self.pools[xp.0 as usize].slot,
            stages,
            inputs: vec![],
        };
        // Exits go out even when the journal is full: holding is the risk.
        sink.put(&Record::Intent(Box::new(intent.clone())));
        self.next_intent += 1;
        self.positions[k].state = PosState::Closing;
        self.positions[k].exit_reason = why.to_string();
        // Selling everything closes the token account: rent back.
        let mut network = self.leg_cost(xp);
        network.rent = -(self.cfg.costs.token_account_rent as i64);
        if pos.currency == Currency::Usdc {
            network.priority += self.hop_priority();
        }
        let due = self.clock + self.landing_delay(intent.id);
        let live = self.is_live(pos.policy);
        if live {
            self.live_out.push(intent.clone());
        }
        self.pending.push(Pending {
            intent,
            due,
            // Paper exits accept any price the pool gives.
            max_slippage_bps: f64::INFINITY,
            network,
            live,
        });
    }

    /// The outcome of closing `pos` for `quote_out` lamports (and, in USDC
    /// mode, `usdc_out` from the exit's hop), with `exit_cost` lamports more
    /// paid to the network; and its P&L in SOL terms for the day's limits
    /// (USDC P&L at the closing price in USDC mode, so limits apply to the
    /// currency it was judged in).
    #[allow(clippy::too_many_arguments)]
    fn settle(
        &self,
        pos: &Position,
        exit_pool: InstrumentId,
        closed_at: Ts,
        quote_out: u64,
        usdc_out: u64,
        exit_cost: i64,
        why: String,
        sol_usd_close: f64,
    ) -> (Outcome, f64) {
        let network = pos.network + exit_cost;
        let pnl = quote_out as i64 - pos.quote_in as i64 - network;
        let (pnl_usdc, pnl_pct, day) = match pos.currency {
            Currency::Sol => (
                0,
                100.0 * pnl as f64 / pos.quote_in as f64,
                pnl as f64 / SOL,
            ),
            Currency::Usdc => {
                let u =
                    usdc_out as i64 - pos.usdc_in as i64 - lamports_usdc(network, sol_usd_close);
                let day = if sol_usd_close.is_finite() {
                    u as f64 / MICRO / sol_usd_close
                } else {
                    pnl as f64 / SOL
                };
                (u, 100.0 * u as f64 / pos.usdc_in.max(1) as f64, day)
            }
        };
        let o = Outcome {
            position: pos.id,
            policy: self.slots[pos.policy].loaded.policy.name.clone(),
            instrument: pos.pool,
            asset: self.mint_of(pos.asset),
            exit_instrument: exit_pool,
            opened_at: pos.opened_at,
            closed_at,
            quote_in: pos.quote_in,
            quote_out,
            pnl_quote: pnl,
            pnl_pct,
            exit_reason: why,
            network_quote: network,
            currency: pos.currency,
            usdc_in: pos.usdc_in,
            usdc_out,
            pnl_usdc,
            sol_usd_open: pos.sol_usd_open,
            sol_usd_close,
        };
        (o, day)
    }

    /// Closes a position at a total loss: its pool gives nothing for it.
    fn write_off(&mut self, k: usize, sink: &mut dyn Sink) {
        let pos = self.positions.remove(k);
        let (o, day) = self.settle(
            &pos,
            pos.pool,
            self.clock,
            0,
            0,
            0,
            "written_off".into(),
            self.sol_usd,
        );
        self.realized_today += day;
        self.slots[pos.policy].realized_today += day;
        sink.put(&Record::Outcome(Box::new(o)));
    }

    // ----- fills -------------------------------------------------------------

    fn run_due_fills(&mut self, sink: &mut dyn Sink) {
        if self.pending.is_empty() {
            return;
        }
        let now = self.clock;
        let mut k = 0;
        while k < self.pending.len() {
            let p = &self.pending[k];
            if p.live {
                // No result in time: unknown until reconciled.
                let (due, pos_id) = (p.due, p.intent.position);
                if now > due + LIVE_DEADLINE_US
                    && let Some(pos) = self.positions.iter_mut().find(|q| q.id == pos_id)
                {
                    pos.state = PosState::Unknown;
                }
                k += 1;
                continue;
            }
            if p.due > now {
                k += 1;
                continue;
            }
            let p = self.pending.remove(k);
            self.fill(p, sink);
        }
    }

    /// Whether live intents are waiting for `take_live`.
    pub fn has_live_out(&self) -> bool {
        !self.live_out.is_empty()
    }

    /// Live intents waiting for the executor, oldest first; the engine
    /// takes them after each input and sends them off the decision thread.
    pub fn take_live(&mut self) -> Vec<Intent> {
        std::mem::take(&mut self.live_out)
    }

    /// What the executor needs, beyond `it`, to build its transaction: each
    /// leg's pool (address and fee rates), the policy's slippage limit and
    /// the priority bid. Read-only; called off the hot path, when an intent
    /// is handed over.
    pub fn live_order(&self, it: &Intent) -> LiveOrderCtx {
        let mut pools: Vec<(InstrumentId, Pubkey, FeeBps)> = vec![];
        for id in it.route.legs.iter().filter_map(|l| l.pool) {
            let Some(p) = self.pools.get(id.0 as usize) else {
                continue;
            };
            if let Some(d) = &p.def
                && !pools.iter().any(|x| x.0 == id)
            {
                pools.push((id, d.pool, p.fees.unwrap_or_default()));
            }
        }
        // The limit the intent was decided under (its pending record),
        // else its policy's: that version, else the current one by name (a
        // reload replaces the hash; its open positions carry over).
        let max_slippage_bps = self
            .pending
            .iter()
            .find(|p| p.intent.id == it.id && p.max_slippage_bps.is_finite())
            .map(|p| p.max_slippage_bps.round() as u32)
            .or_else(|| {
                self.slots
                    .iter()
                    .find(|s| s.loaded.hash == it.policy_hash)
                    .or_else(|| {
                        self.slots
                            .iter()
                            .find(|s| s.loaded.policy.name == it.policy)
                    })
                    .map(|s| s.loaded.policy.limits.max_slippage_bps)
            })
            .unwrap_or(0);
        LiveOrderCtx {
            pools,
            max_slippage_bps,
            priority_micro_lamports: self.priority_price(it.instrument),
        }
    }

    /// The live policies' positions as reconciliation compares them with
    /// the wallet: what each holds, its state, and the live intent waiting
    /// for a result, if any. Read-only.
    pub fn live_positions(&self) -> Vec<LivePosition> {
        self.positions
            .iter()
            .filter(|p| self.is_live(p.policy))
            .map(|p| {
                let pending = self
                    .pending
                    .iter()
                    .find(|q| q.live && q.intent.position == p.id)
                    .map(|q| q.intent.clone());
                let asset = match (p.asset, &pending) {
                    (Some(a), _) => self.assets[a as usize].mint,
                    (None, Some(it)) => it.asset,
                    (None, None) => UNKNOWN_ASSET,
                };
                LivePosition {
                    position: p.id,
                    asset,
                    base: p.base,
                    state: match p.state {
                        PosState::Opening => LiveState::Opening,
                        PosState::Open => LiveState::Open,
                        PosState::Closing => LiveState::Closing,
                        PosState::Unknown => LiveState::Unknown,
                    },
                    pending,
                }
            })
            .collect()
    }

    /// Tokens blocked by reconciliation (`on_live_balance`).
    pub fn blocked_assets(&self) -> &[Pubkey] {
        &self.blocked
    }

    /// A reconciliation finding from the executor: journaled, then applied.
    /// A balance that differs from the positions' blocks entries in the
    /// token and makes its settled live positions unknown (no exits either:
    /// the wallet doesn't hold what they say); one that agrees again
    /// unblocks it and makes them open. Positions with a transaction in
    /// flight are left to its result.
    pub fn on_live_balance(&mut self, b: &LiveBalance, sink: &mut dyn Sink) {
        sink.put(&Record::LiveBalance(b.clone()));
        let differs = b.expected != b.found;
        if differs {
            if !self.blocked.contains(&b.asset) {
                self.blocked.push(b.asset);
            }
        } else {
            self.blocked.retain(|a| *a != b.asset);
        }
        for k in 0..self.positions.len() {
            let p = &self.positions[k];
            if !self.is_live(p.policy) || self.mint_of(p.asset) != b.asset {
                continue;
            }
            let id = p.id;
            if self
                .pending
                .iter()
                .any(|q| q.live && q.intent.position == id)
            {
                continue;
            }
            let p = &mut self.positions[k];
            match (differs, &p.state) {
                (true, PosState::Open) => p.state = PosState::Unknown,
                (false, PosState::Unknown) => p.state = PosState::Open,
                _ => {}
            }
        }
    }

    /// A live transaction's result, as the executor read it from the chain:
    /// journaled, then applied like a paper fill. An unknown result leaves
    /// the position unknown (entries in its token blocked) until a later
    /// result for the same intent resolves it.
    pub fn on_live_fill(&mut self, lf: &LiveFill, sink: &mut dyn Sink) {
        sink.put(&Record::LiveFill(Box::new(lf.clone())));
        let at = lf.at.max(self.clock);
        self.advance(at, sink);
        let Some(k) = self
            .pending
            .iter()
            .position(|p| p.live && p.intent.id == lf.intent)
        else {
            return;
        };
        if lf.status == LiveStatus::Unknown {
            let pos = self.pending[k].intent.position;
            if let Some(p) = self.positions.iter_mut().find(|q| q.id == pos) {
                p.state = PosState::Unknown;
            }
            return;
        }
        let p = self.pending.remove(k);
        let it = &p.intent;
        let id = it.instrument;
        let (bd, qd) = self.decimals(id);
        let ok = lf.status == LiveStatus::Landed && lf.amount_out > 0;
        let price = match it.side {
            Side::Buy => amm::price(lf.amount_in, lf.amount_out, bd, qd),
            Side::Sell => amm::price(lf.amount_out, lf.amount_in, bd, qd),
        };
        let slip = if ok {
            match it.side {
                Side::Buy => (price / it.expected_price - 1.0) * 1e4,
                Side::Sell => (it.expected_price / price - 1.0) * 1e4,
            }
        } else {
            f64::NAN
        };
        // A position we lost track of is back to what it was before the
        // transaction: opening for an entry, closing for an exit.
        if let Some(pos) = self.positions.iter_mut().find(|q| q.id == it.position)
            && pos.state == PosState::Unknown
        {
            pos.state = match it.side {
                Side::Buy => PosState::Opening,
                Side::Sell => PosState::Closing,
            };
        }
        let f = Fill {
            intent: it.id,
            ok,
            failure: match lf.status {
                LiveStatus::Landed if ok => String::new(),
                // Sent and expired, or never sent at all (no signature:
                // the signer refused, the build failed, reconciliation
                // found it never signed). Only the first says anything
                // about landing.
                LiveStatus::NotLanded if lf.signature.is_empty() => "not_sent".into(),
                LiveStatus::NotLanded => "not_landed".into(),
                _ if lf.failure.is_empty() => "failed".into(),
                _ => lf.failure.clone(),
            },
            filled_at: at,
            slot: lf.slot,
            amount_in: lf.amount_in,
            amount_out: if ok { lf.amount_out } else { 0 },
            fees_quote: lf.fees_quote,
            price: if ok { price } else { f64::NAN },
            expected_price: it.expected_price,
            slippage_bps: slip,
            latency_us: at - it.stages.decided_at,
            sandwiched: false,
            legs: if ok { lf.legs.clone() } else { vec![] },
            network: lf.network,
            sol_usd: self.sol_usd,
        };
        self.apply_fill(&p.intent, f, at, sink);
    }

    /// Executes a fill as of its due time. It runs at the first input past
    /// that time, before the input is applied, so the pool state it sees is
    /// the state at the due time.
    fn fill(&mut self, p: Pending, sink: &mut dyn Sink) {
        let it = &p.intent;
        let at = p.due;
        let id = it.instrument;
        let pool = &self.pools[id.0 as usize];
        let (bd, qd) = self.decimals(id);
        let latency_us = at - it.stages.decided_at;
        let (v, state) = (self.venue(id), self.pool_state(id));
        // A hop leg (USDC mode): an entry's USDC converts to SOL at the quote
        // valid when it lands; an exit's SOL converts back after the sale.
        let hop = it.route.legs.iter().any(|l| l.venue == Venue::Jupiter);
        // Some transactions never land (more when the pool is moving):
        // nothing happens, and nothing is paid.
        let not_landed = self.draw(it.id, 2) < self.fail_chance(id);
        let mut hop_failed = false;
        let mut hop_in: Option<(u64, u64)> = None;
        let swap = match it.side {
            _ if not_landed => None,
            Side::Buy if hop => {
                let usdc_in = it.route.legs[0].amount_in;
                match self.hop(usdc(), wsol(), usdc_in, false) {
                    Some((sol, _)) => {
                        hop_in = Some((usdc_in, sol));
                        venue::buy(v, &state, sol)
                    }
                    None => {
                        hop_failed = true;
                        None
                    }
                }
            }
            Side::Buy => venue::buy(v, &state, it.amount_in),
            Side::Sell => venue::sell(v, &state, it.amount_in),
        };
        let mut f = Fill {
            intent: it.id,
            ok: false,
            failure: String::new(),
            filled_at: at,
            slot: pool.slot,
            amount_in: it.amount_in,
            amount_out: 0,
            fees_quote: 0,
            price: f64::NAN,
            expected_price: it.expected_price,
            slippage_bps: f64::NAN,
            latency_us,
            legs: vec![],
            network: NetworkCost::default(),
            sol_usd: self.sol_usd,
            sandwiched: false,
        };
        // A sandwich takes an entry down to its slippage limit, or a fixed
        // share of an exit, as often as the pool's measured rate.
        let sandwiched =
            self.draw(it.id, 3) < self.pools[id.0 as usize].sandwich_rate_bps as f64 / 1e4;
        let mut moved: Option<(u64, u64)> = None;
        match swap {
            None if not_landed => f.failure = "not_landed".into(),
            None if hop_failed => f.failure = "hop_stale".into(),
            // The program would fill a dust sale for nothing; the engine
            // keeps the position and retries instead.
            None => f.failure = "no_liquidity".into(),
            Some(sw) if sw.amount_out == 0 => f.failure = "no_liquidity".into(),
            Some(mut sw) => {
                if sandwiched {
                    let cut = match it.side {
                        Side::Buy if p.max_slippage_bps.is_finite() => {
                            let l = p.max_slippage_bps.max(0.0);
                            // What the decision expected for what this fill
                            // actually spends (a USDC hop re-quoted at fill
                            // time can give more or less SOL than decided).
                            let expected = it.expected_out as f64 * sw.amount_in as f64
                                / it.amount_in.max(1) as f64;
                            (expected * 1e4 / (1e4 + l)).floor() as u64 + 1
                        }
                        Side::Buy => sw.amount_out,
                        Side::Sell => {
                            let l = self.cfg.landing.exit_sandwich_bps.min(10_000) as u128;
                            (sw.amount_out as u128 * (10_000 - l) / 10_000) as u64
                        }
                    };
                    sw.amount_out = sw.amount_out.min(cut);
                    f.sandwiched = true;
                }
                // A buy can debit a unit less than it may spend (the
                // program's rounding); the fill records what it took.
                f.amount_in = sw.amount_in;
                let price = match it.side {
                    Side::Buy => amm::price(sw.amount_in, sw.amount_out, bd, qd),
                    Side::Sell => amm::price(sw.amount_out, it.amount_in, bd, qd),
                };
                // Worse is positive: paying more to buy, receiving less to sell.
                let slip = match it.side {
                    Side::Buy => (price / it.expected_price - 1.0) * 1e4,
                    Side::Sell => (it.expected_price / price - 1.0) * 1e4,
                };
                f.price = price;
                f.slippage_bps = slip;
                f.amount_out = sw.amount_out;
                f.fees_quote = sw.fees_quote;
                if slip > p.max_slippage_bps {
                    f.failure = "slippage".into();
                    f.amount_out = 0;
                } else {
                    f.ok = true;
                    moved = Some((sw.base_after, sw.quote_after));
                    if let Some((usdc_in, sol)) = hop_in {
                        f.legs.push(LegFill {
                            venue: Venue::Jupiter,
                            pool: None,
                            amount_in: usdc_in,
                            amount_out: sol,
                            fees: 0,
                            slot: 0,
                        });
                    }
                    f.legs.push(LegFill {
                        venue: self.venue(id),
                        pool: Some(id),
                        amount_in: sw.amount_in,
                        amount_out: sw.amount_out,
                        fees: sw.fees_quote,
                        slot: f.slot,
                    });
                    if hop && it.side == Side::Sell {
                        let (usdc_out, _) = self.sol_to_usdc(sw.amount_out);
                        f.legs.push(LegFill {
                            venue: Venue::Jupiter,
                            pool: None,
                            amount_in: sw.amount_out,
                            amount_out: usdc_out,
                            fees: 0,
                            slot: 0,
                        });
                    }
                }
            }
        }
        // Our fill moves the pool for whoever fills next, and stays in its
        // later readings until they absorb it (`impact_half_life_us`).
        let half = self.cfg.landing.impact_half_life_us;
        if let (Some((b, q)), true) = (moved, half > 0) {
            let clock = self.clock;
            let pool = &mut self.pools[id.0 as usize];
            let (db, dq) = (
                b as i128 - pool.base_raw as i128,
                q as i128 - pool.quote_raw as i128,
            );
            let (pb, pq) = match pool.impact {
                Some((pb, pq, t)) => {
                    let f = 0.5f64.powf((clock - t).max(0) as f64 / half as f64);
                    ((pb as f64 * f) as i128, (pq as f64 * f) as i128)
                }
                None => (0, 0),
            };
            pool.impact = Some((pb + db, pq + dq, clock));
            pool.base_raw = b;
            pool.quote_raw = q;
        }
        // A landed transaction pays everything; a failed one its base and
        // priority fees (no tip, no account opened or closed); one that
        // never landed, nothing.
        f.network = if f.ok {
            p.network
        } else if not_landed {
            NetworkCost::default()
        } else {
            NetworkCost {
                base: p.network.base,
                priority: p.network.priority,
                tip: 0,
                rent: 0,
            }
        };
        self.apply_fill(&p.intent, f, at, sink);
    }

    /// Records a fill (paper or live) and applies it to its position:
    /// opens it, closes it with its outcome, or leaves it to retry.
    fn apply_fill(&mut self, it: &Intent, f: Fill, at: Ts, sink: &mut dyn Sink) {
        let pk = self.positions.iter().position(|q| q.id == it.position);
        let cost = f.network.total();
        sink.put(&Record::Fill(Box::new(f.clone())));
        let Some(pk) = pk else { return };
        match it.side {
            Side::Buy => {
                if f.ok {
                    let pos = &mut self.positions[pk];
                    pos.state = PosState::Open;
                    pos.quote_in = f.amount_in;
                    pos.base = f.amount_out;
                    pos.entry_price = f.price;
                    pos.opened_at = at;
                    pos.network = cost;
                    pos.sol_usd_open = f.sol_usd;
                    // Flattened, expired or removed while it was filling.
                    if !pos.exit_reason.is_empty() {
                        let (id, why) = (pos.id, pos.exit_reason.clone());
                        self.exit(id, &why, Stages::default(), sink);
                    }
                } else {
                    // The entry never happened, but its fees were paid.
                    let pos = self.positions.remove(pk);
                    let lost = cost as f64 / SOL;
                    self.realized_today -= lost;
                    self.slots[pos.policy].realized_today -= lost;
                    // No chasing the price it missed.
                    if self.cfg.landing.no_chasing {
                        let key = self.chase_key(pos.pool);
                        let c = &mut self.slots[pos.policy].chase;
                        if !c.contains(&key) {
                            c.push(key);
                        }
                    }
                }
            }
            Side::Sell => {
                if f.ok {
                    let pos = self.positions.remove(pk);
                    let usdc_out = f
                        .legs
                        .iter()
                        .find(|l| l.venue == Venue::Jupiter)
                        .map_or(0, |l| l.amount_out);
                    let (o, day) = self.settle(
                        &pos,
                        it.instrument,
                        at,
                        f.amount_out,
                        usdc_out,
                        cost,
                        pos.exit_reason.clone(),
                        f.sol_usd,
                    );
                    self.realized_today += day;
                    self.slots[pos.policy].realized_today += day;
                    sink.put(&Record::Outcome(Box::new(o)));
                } else {
                    // Retry once the pool has a newer reading.
                    let slot = self.pools[it.instrument.0 as usize].slot;
                    let pos = &mut self.positions[pk];
                    pos.state = PosState::Open;
                    pos.retry_slot = Some((it.instrument, slot));
                    pos.network += cost;
                }
            }
        }
    }

    /// Turns one vault update from the engine's feed into a reserves event,
    /// using the pool's other side as last known. `None` until the pool has
    /// a full reading (the brain seeds one) or for an older slot.
    pub fn compose_feed(&self, u: &crate::feed::VaultUpdate) -> Option<Event> {
        let p = self.pools.get(u.id.0 as usize)?;
        if !p.has_reserves || u.slot < p.slot {
            return None;
        }
        let (base, quote) = if u.base {
            (u.amount, p.quote_raw)
        } else {
            (p.base_raw, u.amount)
        };
        let (bd, qd) = p
            .def
            .as_ref()
            .map_or((6, 9), |d| (d.base_decimals, d.quote_decimals));
        let q_eff = quote as i128 + p.virtual_quote as i128;
        let price_quote = (base > 0 && q_eff > 0).then(|| {
            (q_eff as f64 / 10f64.powi(qd as i32)) / (base as f64 / 10f64.powi(bd as i32))
        });
        // Chain time: when the slot was first seen produced, if known.
        let event_time = if u.slot_seen_at > 0 {
            u.received_at.min(u.slot_seen_at)
        } else {
            u.received_at
        };
        Some(Event {
            seq: 0,
            event_time,
            available_at: u.received_at,
            source: mb_contracts::Source::SolanaProcessed,
            instrument: Some(u.id),
            evidence: None,
            body: Body::PoolReserves(mb_contracts::PoolReserves {
                slot: u.slot,
                base_raw: base,
                quote_raw: quote,
                price_quote,
                virtual_quote: p.virtual_quote,
            }),
        })
    }

    /// Rebuilds state from the journal after a restart, before deciding
    /// again: policies (recompiled), their owner commands, fee rates, the
    /// kill switch, open positions and today's realized P&L. An order whose
    /// fill never made it to the journal is closed out as failed (written as
    /// such), never assumed to have happened; an exit in flight is retried.
    /// Feature state is not rebuilt: it refills from new data.
    pub fn restore<'a>(
        &mut self,
        records: impl IntoIterator<Item = &'a Record>,
        sink: &mut dyn Sink,
    ) -> Restored {
        let mut r = Restored::default();
        let mut intents: Vec<Intent> = vec![];
        let mut last_at = i64::MIN;
        // Closed positions, for today's P&L once the last day is known
        // (in SOL terms, as the live limits count it).
        let mut closed: Vec<(Ts, String, f64)> = vec![];
        // Exits that filled (their outcomes may be missing).
        let mut sold: Vec<Sold> = vec![];
        for rec in records {
            r.records += 1;
            match rec {
                Record::Inputs(v) => {
                    if let Some(x) = v.last() {
                        last_at = last_at.max(x.at);
                    }
                }
                Record::PolicyLoaded { hash, policy, at } => {
                    last_at = last_at.max(*at);
                    match compile((**policy).clone(), *hash, self.cfg.models_dir.as_deref()) {
                        Ok(l) => {
                            self.clock = self.clock.max(*at);
                            let mut quiet = Vec::<Record>::new();
                            self.load_policy(l, &mut quiet);
                        }
                        Err(e) => r.errors.push(format!("policy {}: {e}", policy.name)),
                    }
                }
                Record::PolicyState {
                    name,
                    state,
                    reason,
                    at,
                    ..
                } => {
                    if let Some(i) = self
                        .slots
                        .iter()
                        .position(|s| &s.loaded.policy.name == name)
                    {
                        let s = &mut self.slots[i];
                        s.state = *state;
                        s.reason = reason.clone();
                        s.since = *at;
                    }
                }
                Record::Kill { engaged, by, .. } => {
                    self.kill = *engaged;
                    self.kill_by = by.clone();
                }
                Record::PoolParams(p) => {
                    self.pool(p.id).fees = Some(p.fees);
                    self.pool(p.id).sandwich_rate_bps = p.sandwich_rate_bps;
                }
                Record::Instrument(d) => self.on_instrument(d),
                Record::Intent(i) => {
                    last_at = last_at.max(i.stages.decided_at);
                    self.next_intent = self.next_intent.max(i.id + 1);
                    self.next_position = self.next_position.max(i.position + 1);
                    intents.push((**i).clone());
                }
                Record::Fill(f) => {
                    last_at = last_at.max(f.filled_at);
                    let Some(k) = intents.iter().position(|i| i.id == f.intent) else {
                        continue;
                    };
                    let it = intents.remove(k);
                    let Some(pi) = self
                        .slots
                        .iter()
                        .position(|s| s.loaded.policy.name == it.policy)
                    else {
                        continue;
                    };
                    match (it.side, f.ok) {
                        (Side::Buy, true) => {
                            // The pool's description may not be in the
                            // journal (it came as an event); the intent
                            // names the token.
                            let asset = match self.asset_of(it.instrument) {
                                None if it.asset != UNKNOWN_ASSET => {
                                    Some(self.file_under(it.instrument, it.asset))
                                }
                                a => a,
                            };
                            // A hop from USDC first: it was opened in USDC mode.
                            let hop = it
                                .route
                                .legs
                                .first()
                                .filter(|l| l.venue == Venue::Jupiter && l.mint_in == usdc());
                            self.positions.push(Position {
                                currency: if hop.is_some() {
                                    Currency::Usdc
                                } else {
                                    Currency::Sol
                                },
                                usdc_in: hop.map_or(0, |l| l.amount_in),
                                sol_usd_open: f.sol_usd,
                                id: it.position,
                                policy: pi,
                                asset,
                                pool: it.instrument,
                                state: PosState::Open,
                                opened_at: f.filled_at,
                                quote_in: f.amount_in,
                                base: f.amount_out,
                                entry_price: f.price,
                                exit_reason: String::new(),
                                retry_slot: None,
                                network: f.network.total(),
                            });
                            self.slots[pi].entries.push(it.stages.decided_at);
                        }
                        (Side::Sell, true) => {
                            sold.push(Sold {
                                position: it.position,
                                why: it.reason.clone(),
                                quote_out: f.amount_out,
                                at: f.filled_at,
                                pool: it.instrument,
                                cost: f.network.total(),
                                usdc_out: f
                                    .legs
                                    .iter()
                                    .find(|l| l.venue == Venue::Jupiter)
                                    .map_or(0, |l| l.amount_out),
                                sol_usd: f.sol_usd,
                            });
                        }
                        (Side::Sell, false) => {
                            if let Some(p) = self.positions.iter_mut().find(|p| p.id == it.position)
                            {
                                p.exit_reason = it.reason.clone();
                                p.network += f.network.total();
                            }
                        }
                        // A failed entry's fees count against the day.
                        (Side::Buy, false) => {
                            closed.push((
                                f.filled_at,
                                it.policy.clone(),
                                -f.network.total() as f64 / SOL,
                            ));
                        }
                    }
                }
                Record::Outcome(o) => {
                    self.positions.retain(|p| p.id != o.position);
                    sold.retain(|x| x.position != o.position);
                    last_at = last_at.max(o.closed_at);
                    let day = if o.currency == Currency::Usdc && o.sol_usd_close.is_finite() {
                        o.pnl_usdc as f64 / MICRO / o.sol_usd_close
                    } else {
                        o.pnl_quote as f64 / SOL
                    };
                    closed.push((o.closed_at, o.policy.clone(), day));
                }
                Record::Currency { currency, .. } => self.currency = *currency,
                // Its result is in the Fill it led to.
                Record::LiveFill(_) => {}
                // Reconciliation checks again when the executor starts.
                Record::LiveBalance(_) => {}
                Record::Start { .. }
                | Record::Refusal(_)
                | Record::PolicyCmd { .. }
                | Record::FeedEvent(_) => {}
            }
        }
        if last_at > self.clock {
            self.clock = last_at;
        }
        self.day = self.clock.div_euclid(DAY_US);
        // A crash between an exit's fill and its outcome: the position was
        // sold. Close it as live would have, once.
        for x in sold {
            let Some(k) = self.positions.iter().position(|p| p.id == x.position) else {
                continue;
            };
            let pos = self.positions.remove(k);
            let policy = self.slots[pos.policy].loaded.policy.name.clone();
            let (o, day) = self.settle(
                &pos,
                x.pool,
                x.at,
                x.quote_out,
                x.usdc_out,
                x.cost,
                x.why,
                x.sol_usd,
            );
            sink.put(&Record::Outcome(Box::new(o)));
            closed.push((x.at, policy, day));
            r.recovered_outcomes += 1;
        }
        // Daily loss limits count today's closes only (UTC).
        for (at, policy, pnl) in closed {
            if at.div_euclid(DAY_US) != self.day {
                continue;
            }
            self.realized_today += pnl;
            if let Some(s) = self
                .slots
                .iter_mut()
                .find(|s| s.loaded.policy.name == policy)
            {
                s.realized_today += pnl;
            }
        }
        // Orders with no fill on record.
        for it in intents {
            // A live transaction may have landed: never assume it didn't.
            // Its position is unknown (entries in its token blocked) until
            // reconciliation sends the result.
            let live = self
                .slots
                .iter()
                .position(|s| s.loaded.policy.name == it.policy)
                .filter(|&i| self.is_live(i));
            if let Some(pi) = live {
                match it.side {
                    Side::Buy => {
                        // As a fill would file it: the intent names the
                        // token when the pool's description isn't in the
                        // journal, and a first hop leg from USDC means it
                        // was opened in USDC mode.
                        let asset = match self.asset_of(it.instrument) {
                            None if it.asset != UNKNOWN_ASSET => {
                                Some(self.file_under(it.instrument, it.asset))
                            }
                            a => a,
                        };
                        let hop = it
                            .route
                            .legs
                            .first()
                            .filter(|l| l.venue == Venue::Jupiter && l.mint_in == usdc());
                        self.positions.push(Position {
                            id: it.position,
                            policy: pi,
                            asset,
                            pool: it.instrument,
                            state: PosState::Unknown,
                            opened_at: it.stages.decided_at,
                            quote_in: it.amount_in,
                            base: 0,
                            entry_price: f64::NAN,
                            exit_reason: String::new(),
                            retry_slot: None,
                            network: 0,
                            currency: if hop.is_some() {
                                Currency::Usdc
                            } else {
                                Currency::Sol
                            },
                            usdc_in: hop.map_or(0, |h| h.amount_in),
                            // SOL's price as the hop quoted it (USD per SOL).
                            sol_usd_open: hop.filter(|_| it.amount_in > 0).map_or(f64::NAN, |h| {
                                (h.amount_in as f64 / 1e6) / (it.amount_in as f64 / SOL)
                            }),
                        })
                    }
                    Side::Sell => {
                        if let Some(p) = self.positions.iter_mut().find(|p| p.id == it.position) {
                            p.state = PosState::Unknown;
                            p.exit_reason = it.reason.clone();
                        }
                    }
                }
                r.unknown_live += 1;
                self.pending.push(Pending {
                    due: self.clock,
                    max_slippage_bps: f64::INFINITY,
                    network: NetworkCost::default(),
                    live: true,
                    intent: it,
                });
                continue;
            }
            match it.side {
                Side::Buy => {
                    r.cancelled_entries += 1;
                    sink.put(&Record::Fill(Box::new(Fill {
                        intent: it.id,
                        ok: false,
                        failure: "engine_restart".into(),
                        filled_at: self.clock,
                        slot: it.slot,
                        amount_in: it.amount_in,
                        amount_out: 0,
                        fees_quote: 0,
                        price: f64::NAN,
                        expected_price: it.expected_price,
                        slippage_bps: f64::NAN,
                        latency_us: 0,
                        legs: vec![],
                        network: NetworkCost::default(),
                        sol_usd: f64::NAN,
                        sandwiched: false,
                    })));
                }
                Side::Sell => {
                    // Still held: mark it so the next decision retries the exit.
                    if let Some(p) = self.positions.iter_mut().find(|p| p.id == it.position) {
                        p.exit_reason = it.reason.clone();
                        r.retried_exits += 1;
                    }
                }
            }
        }
        // Live policies on an engine that can't trade them: suspended (and
        // journaled so), never quietly active.
        if !self.live_allowed {
            for i in 0..self.slots.len() {
                if self.is_live(i)
                    && matches!(
                        self.slots[i].state,
                        PolicyState::Active | PolicyState::Pending
                    )
                {
                    self.set_state(i, PolicyState::Suspended, LIVE_OFF, sink);
                    r.errors.push(format!(
                        "policy {}: suspended: {LIVE_OFF}",
                        self.slots[i].loaded.policy.name
                    ));
                }
            }
        }
        r.open_positions = self.positions.len() as u32;
        r.policies = self.slots.len() as u32;
        r
    }

    /// The SOL price in USD last seen (NaN before any).
    pub fn sol_usd(&self) -> f64 {
        self.sol_usd
    }
}

/// An exit fill found by `restore`.
struct Sold {
    position: u64,
    why: String,
    quote_out: u64,
    at: Ts,
    pool: InstrumentId,
    /// The exit's network cost.
    cost: i64,
    /// USDC out of its hop (USDC mode).
    usdc_out: u64,
    sol_usd: f64,
}

/// What `restore` rebuilt.
#[derive(Clone, Debug, Default)]
pub struct Restored {
    pub records: u64,
    pub policies: u32,
    pub open_positions: u32,
    pub cancelled_entries: u32,
    pub retried_exits: u32,
    /// Exits whose fill was durable but whose outcome was not: closed now.
    pub recovered_outcomes: u32,
    /// Live transactions with no result on record: unknown until
    /// reconciled (never cancelled: they may have landed).
    pub unknown_live: u32,
    pub errors: Vec<String>,
}

/// A digest of the decisions in `records`: intents, refusals, fills and
/// outcomes, with timings left out. The simulator and a live session agree
/// on it when they made the same decisions.
pub fn decisions_digest<'a>(records: impl IntoIterator<Item = &'a Record>) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    let mut buf = Vec::new();
    for r in records {
        let r = match r {
            Record::Intent(i) => {
                let mut i = (**i).clone();
                i.stages = Stages::default();
                Record::Intent(Box::new(i))
            }
            Record::Refusal(_) | Record::Fill(_) | Record::Outcome(_) => r.clone(),
            _ => continue,
        };
        r.encode_into(&mut buf);
        h.update(&(buf.len() as u32).to_le_bytes());
        h.update(&buf);
    }
    *h.finalize().as_bytes()
}

/// [`decisions_digest`] in the contract-4 view (routes, legs, assets and
/// network costs left out): how a replay is compared with a journal written
/// before contract 5.
pub fn decisions_digest_v4<'a>(records: impl IntoIterator<Item = &'a Record>) -> [u8; 32] {
    use mb_contracts::legacy::exec_v4;
    let mut h = blake3::Hasher::new();
    for r in records {
        let Some(mut r) = exec_v4::project(r) else {
            continue;
        };
        if let exec_v4::Record::Intent(i) = &mut r {
            i.stages = Stages::default();
        }
        let buf = r.encode();
        h.update(&(buf.len() as u32).to_le_bytes());
        h.update(&buf);
    }
    *h.finalize().as_bytes()
}

impl Core {
    /// A dry run of the decision path for one pool an active policy trades,
    /// to keep the decision thread's caches, branch predictors and core
    /// clock warm while the feed is quiet (Phase 4, item 4.14). It takes
    /// `&self`, so it cannot change the core: nothing is journaled, no
    /// state moves, and replay and `mb sim verify` are unaffected. It reads
    /// what a real decision reads: the feature vector, the model score,
    /// every invalidation and entry condition, and the risk checks.
    /// `cursor` walks the pools between calls; the return value is a
    /// checksum for `black_box`, so the work is not optimised away.
    pub fn rehearse(&self, cursor: &mut usize) -> f64 {
        let n = self.pools.len();
        if n == 0 {
            return 0.0;
        }
        for step in 0..n {
            let at = (*cursor + step) % n;
            let id = InstrumentId(at as u32);
            let wants =
                |i: usize| self.slots[i].state == PolicyState::Active && self.selects(i, id);
            if !(0..self.slots.len()).any(wants) {
                continue;
            }
            *cursor = at + 1;
            let mut x = [f64::NAN; X_WIDTH];
            if !self.vector(id, &mut x) {
                return 0.0;
            }
            let mut sum = 0.0;
            for i in (0..self.slots.len()).filter(|&i| wants(i)) {
                let s = &self.slots[i];
                x[X_SCORE] = s
                    .loaded
                    .model
                    .as_ref()
                    .map_or(f64::NAN, |m| m.score(&x[..registry::N]));
                for r in &s.loaded.invalidations {
                    sum += r.eval(&x);
                }
                sum += s.loaded.entry.eval(&x);
                if let Some(r) = &s.loaded.exit_rule {
                    sum += r.eval(&x);
                }
                sum += self.risk(i, id, &x).map_or(0.0, |c| c.0.len() as f64);
            }
            return sum;
        }
        0.0
    }
}

/// For the label job (5.9): entering the template's trade at a sampled
/// moment, whatever its entry condition and limits say, through the same
/// router, costs, landing and currency as any paper trade.
impl Core {
    /// The index of the loaded policy named `name`.
    pub fn slot_of(&self, name: &str) -> Option<usize> {
        self.slots.iter().position(|s| s.loaded.policy.name == name)
    }

    /// The pools policy `i` trades that could be entered now: selected by
    /// it, with fee rates known and a reading within its latency budget.
    pub fn enterable(&self, i: usize) -> Vec<InstrumentId> {
        let budget = self.slots[i].loaded.policy.latency_budget_ms as i64 * 1000;
        (0..self.pools.len() as u32)
            .map(InstrumentId)
            .filter(|id| {
                let p = &self.pools[id.0 as usize];
                self.selects(i, *id)
                    && p.fees.is_some()
                    && p.has_reserves
                    && !p.stale
                    && self.clock.saturating_sub(p.reserves_at) <= budget
            })
            .collect()
    }

    /// Pool `id`'s feature vector now (`None` if it has none).
    pub fn features_now(&self, id: InstrumentId) -> Option<[f64; registry::N]> {
        let mut f = [f64::NAN; registry::N];
        self.features.vector_at(id, self.clock, &mut f).then_some(f)
    }

    /// Opens a position for policy `i` on the signal from pool `id`, skipping
    /// its entry condition, its one-position-per-token rule and its risk
    /// checks. Returns the position's id if an entry was sent.
    pub fn force_entry(&mut self, i: usize, id: InstrumentId, sink: &mut dyn Sink) -> Option<u64> {
        let mut x = [f64::NAN; X_WIDTH];
        if !self.vector(id, &mut x) {
            return None;
        }
        let before = self.next_position;
        let st = Stages {
            decided_at: self.clock,
            ..Default::default()
        };
        self.enter(i, id, &x, st, sink);
        (self.next_position > before).then_some(before)
    }

    /// The pool and token a position was opened in (while it's open).
    pub fn position_pool(&self, position: u64) -> Option<(InstrumentId, Pubkey)> {
        let p = self.positions.iter().find(|p| p.id == position)?;
        Some((p.pool, self.mint_of(p.asset)))
    }
}

/// Every input of `rs`, in order.
pub fn inputs(rs: &[Record]) -> impl Iterator<Item = &InputRef> {
    rs.iter().flat_map(|r| match r {
        Record::Inputs(v) => v.as_slice(),
        _ => &[],
    })
}

#[cfg(test)]
#[path = "core_tests.rs"]
mod tests;
