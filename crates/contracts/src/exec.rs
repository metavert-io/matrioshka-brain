//! The engine's trading records (written to its journal before anything
//! leaves the process, shipped to Postgres by the brain) and the execution
//! messages between brain and engine.
//!
//! Records are postcard-encoded journal payloads. Every amount is in raw
//! units (lamports for SOL) unless the name says otherwise; every time is µs
//! since the epoch.

use mb_types::{InstrumentId, Pubkey, Ts};
use serde::{Deserialize, Serialize};

use crate::policy::Policy;

/// Fee rates a pool charges, in basis points of the quote amount.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeeBps {
    pub lp: u16,
    pub protocol: u16,
    pub creator: u16,
}

impl FeeBps {
    pub fn total(&self) -> u32 {
        self.lp as u32 + self.protocol as u32 + self.creator as u32
    }
}

/// What the engine needs to price fills in a pool, from the brain's
/// calibration off the hot path (pool account, mint, a recent swap).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PoolParams {
    pub id: InstrumentId,
    pub fees: FeeBps,
    /// Where the fee rates came from: "swap_event" (a recent swap reported
    /// them), "fee_config" (the program's tiers) or "default".
    pub fees_source: String,
    /// Base mint supply (raw), for the market-cap fee tiers.
    pub base_supply: u64,
    pub at: Ts,
    /// Share of other traders' buys that were sandwiched in this pool
    /// recently, in bps (measured by the brain from the pool's swaps).
    /// Absent (0) in the JSON of calibrations journaled before contract 5.
    #[serde(default)]
    pub sandwich_rate_bps: u32,
}

/// The vaults the engine's own feed should watch.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FeedPlan {
    pub pools: Vec<FeedPool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedPool {
    pub id: InstrumentId,
    pub base_vault: Pubkey,
    pub quote_vault: Pubkey,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PolicyCmd {
    Suspend { reason: String },
    Resume,
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyState {
    /// Loaded, not yet valid.
    Pending,
    Active,
    /// Stopped by the owner, an invalidation or stale data; see the reason.
    Suspended,
    Expired,
    Removed,
}

impl PolicyState {
    pub fn as_str(self) -> &'static str {
        match self {
            PolicyState::Pending => "pending",
            PolicyState::Active => "active",
            PolicyState::Suspended => "suspended",
            PolicyState::Expired => "expired",
            PolicyState::Removed => "removed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PolicyStatus {
    pub name: String,
    pub version: u32,
    pub hash: [u8; 32],
    pub state: PolicyState,
    pub reason: String,
    pub since: Ts,
    pub open_positions: u32,
    pub entries_last_hour: u32,
    pub realized_pnl_today: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Buy,
    Sell,
}

/// Which input stream something reached the decision thread from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputStream {
    /// An event forwarded by the brain; `key` is its event-log seq.
    Brain,
    /// An event from the engine's own feed; `key` is [`feed_key`] of it
    /// (the brain records it under its own seq).
    Feed,
    /// The decision thread's timer; `key` 0.
    Tick,
}

/// One consumed input. `at` is the decision clock it was applied at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputRef {
    pub stream: InputStream,
    pub key: u64,
    pub at: Ts,
}

/// Identifies a feed event in the event log by content (the brain records
/// it under its own seq): FNV-1a over the instrument and the reserves
/// reading, or over the time of a feed gap (`event_time`, which the
/// recorder never changes).
pub fn feed_key(ev: &crate::event::Event) -> u64 {
    use crate::event::Body;
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |x: u64| {
        for b in x.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    mix(ev.instrument.map_or(u64::MAX, |i| i.0 as u64));
    match &ev.body {
        Body::PoolReserves(r) => {
            mix(r.slot);
            mix(r.base_raw);
            mix(r.quote_raw);
            mix(r.virtual_quote as u64);
        }
        _ => {
            mix(0x0067_6170);
            mix(ev.event_time as u64);
        }
    }
    h
}

/// The key an `Inputs` entry uses for "the brain dropped events".
pub const DROPPED_KEY: u64 = u64::MAX;

/// When each stage of one decision happened (µs since the epoch; 0 =
/// unknown). Chain time is when the slot was first seen produced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stages {
    pub slot_seen_at: Ts,
    pub received_at: Ts,
    pub enqueued_at: Ts,
    pub decided_at: Ts,
    /// Nanoseconds the decision itself took on the decision thread.
    pub decide_ns: u64,
}

/// A program the engine trades through. Modelled venues are ones whose
/// swaps the engine computes exactly (checked against the real program);
/// an external venue is priced by a recorded quote and never counts toward
/// a backtest's claims.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Venue {
    PumpSwap,
    /// Jupiter's aggregator: a quote, not a model.
    Jupiter,
}

impl Venue {
    /// The venue a tracked pool's DEX name maps to, if the engine models it.
    pub fn of_dex(dex: &str) -> Option<Venue> {
        match dex {
            "pumpswap" | "pump-swap" | "pump_swap" => Some(Venue::PumpSwap),
            _ => None,
        }
    }

    pub fn modelled(self) -> bool {
        matches!(self, Venue::PumpSwap)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Venue::PumpSwap => "pumpswap",
            Venue::Jupiter => "jupiter",
        }
    }
}

/// The currency results are judged in (the owner's setting): P&L, limits
/// and sizing. In USDC mode each entry and exit converts between USDC and
/// SOL inside its own transaction (a hop leg).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Currency {
    #[default]
    Sol,
    Usdc,
}

impl Currency {
    pub fn as_str(self) -> &'static str {
        match self {
            Currency::Sol => "sol",
            Currency::Usdc => "usdc",
        }
    }
}

/// What an order is for; the router chooses its legs by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    /// Open a position: least cost.
    Enter,
    /// Close a position: most certain to land.
    Exit,
    /// Convert between SOL and USDC.
    Hop,
}

/// One swap of a route.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Leg {
    pub venue: Venue,
    /// The pool, for a modelled venue.
    pub pool: Option<InstrumentId>,
    /// The external quote it was priced on (its evidence hash).
    pub quote: Option<[u8; 32]>,
    pub mint_in: Pubkey,
    pub mint_out: Pubkey,
    pub amount_in: u64,
    /// What the leg is expected to return, fees deducted.
    pub expected_out: u64,
    /// Pool fees expected, in the quote mint of the leg's pool.
    pub expected_fees: u64,
}

/// The legs an intent trades through, in order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Route {
    pub purpose: Purpose,
    pub legs: Vec<Leg>,
}

/// How one leg filled.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LegFill {
    pub venue: Venue,
    pub pool: Option<InstrumentId>,
    pub amount_in: u64,
    pub amount_out: u64,
    /// Pool fees paid, in the leg pool's quote mint.
    pub fees: u64,
    /// The pool reading it filled against (0 for an external leg).
    pub slot: u64,
}

/// What a transaction pays the network, in lamports, apart from pool fees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkCost {
    pub base: u64,
    pub priority: u64,
    pub tip: u64,
    /// Account rent paid (positive) or refunded on close (negative).
    pub rent: i64,
}

impl NetworkCost {
    /// Lamports out of pocket.
    pub fn total(&self) -> i64 {
        (self.base + self.priority + self.tip) as i64 + self.rent
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Intent {
    /// Idempotency key: unique within the journal, never reused.
    pub id: u64,
    pub policy: String,
    pub policy_hash: [u8; 32],
    /// The pool of the leg that trades the asset.
    pub instrument: InstrumentId,
    /// The token the position holds.
    pub asset: Pubkey,
    pub route: Route,
    pub side: Side,
    /// The position this opens or closes.
    pub position: u64,
    /// Buy: quote to spend, fees included. Sell: base to sell.
    pub amount_in: u64,
    /// What local pool math expects out, fees deducted.
    pub expected_out: u64,
    /// Expected average price, quote per base with decimals applied.
    pub expected_price: f64,
    /// Why: "entry", "take_profit", "stop_loss", "max_hold", "rule",
    /// "kill", "suspended", "expired".
    pub reason: String,
    /// The reserves the decision was priced on.
    pub slot: u64,
    pub stages: Stages,
    /// The feature values the entry condition read, by name.
    pub inputs: Vec<(String, f64)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Refusal {
    pub policy: String,
    pub instrument: Option<InstrumentId>,
    pub side: Side,
    /// The check that refused, e.g. "kill_switch", "stale", "ref_gap",
    /// "reserve_drop", "min_liquidity", "max_positions", "max_notional",
    /// "turnover", "daily_loss", "slippage", "fee_unknown".
    pub check: String,
    pub detail: String,
    pub at: Ts,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fill {
    pub intent: u64,
    pub ok: bool,
    /// Why a fill failed (e.g. "slippage", "no_reserves").
    pub failure: String,
    pub filled_at: Ts,
    pub slot: u64,
    pub amount_in: u64,
    pub amount_out: u64,
    /// Fees paid, in quote.
    pub fees_quote: u64,
    pub price: f64,
    pub expected_price: f64,
    /// Price worse than expected, in bps (negative = better).
    pub slippage_bps: f64,
    /// Simulated delay from decision to fill.
    pub latency_us: i64,
    /// A sandwich took its share of this fill.
    pub sandwiched: bool,
    /// Each leg as it filled (none when the transaction failed).
    pub legs: Vec<LegFill>,
    /// What the transaction paid the network, whether or not it filled.
    pub network: NetworkCost,
    /// SOL's USD price when it filled (NaN if unknown).
    pub sol_usd: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    pub position: u64,
    pub policy: String,
    /// The pool it was opened in.
    pub instrument: InstrumentId,
    pub asset: Pubkey,
    /// The pool it was closed in (the same, or another pool of the asset).
    pub exit_instrument: InstrumentId,
    pub opened_at: Ts,
    pub closed_at: Ts,
    pub quote_in: u64,
    pub quote_out: u64,
    /// Net of pool fees and network costs.
    pub pnl_quote: i64,
    pub pnl_pct: f64,
    pub exit_reason: String,
    /// Network costs over the position's life (entry, exit, failed
    /// attempts), lamports; included in `pnl_quote`.
    pub network_quote: i64,
    /// The currency it was judged in.
    pub currency: Currency,
    /// USDC spent and received through the hop legs, micro-USDC (0 in SOL
    /// mode).
    pub usdc_in: u64,
    pub usdc_out: u64,
    /// Net in USDC mode: `usdc_out - usdc_in` less network costs at the
    /// closing SOL price, micro-USDC (0 in SOL mode).
    pub pnl_usdc: i64,
    /// SOL's USD price when it opened and closed (NaN if unknown).
    pub sol_usd_open: f64,
    pub sol_usd_close: f64,
}

/// What every transaction pays the network, apart from pool fees. Paper
/// results charge it; defaults are pessimistic until Phase 6 measures the
/// real ones.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CostModel {
    /// Lamports per signature.
    pub base_fee: u64,
    /// Priority fee bid when no reading is known, micro-lamports per CU.
    pub priority_default: u64,
    /// Which recent-fee reading to bid: 50 or 90 (the percentile).
    pub priority_percentile: u8,
    /// Tip per landed transaction (Jito), lamports. A failed transaction
    /// pays no tip.
    pub tip: u64,
    /// Rent for a token account opened on entry, refunded when the exit
    /// closes it.
    pub token_account_rent: u64,
}

impl CostModel {
    /// No network costs: how results were computed before contract 5.
    pub const NONE: CostModel = CostModel {
        base_fee: 0,
        priority_default: 0,
        priority_percentile: 90,
        tip: 0,
        token_account_rent: 0,
    };

    /// Pessimistic defaults: a 200k µlamports/CU bid at the 90th
    /// percentile, a 50k-lamport tip, rent for a new token account.
    pub const PESSIMISTIC: CostModel = CostModel {
        base_fee: 5_000,
        priority_default: 200_000,
        priority_percentile: 90,
        tip: 50_000,
        token_account_rent: 2_039_280,
    };
}

impl Default for CostModel {
    fn default() -> Self {
        CostModel::PESSIMISTIC
    }
}

/// How paper transactions land: when, whether, and what the market does to
/// them on the way. Every draw is seeded (by `seed` and the intent's id),
/// so a replay lands them the same way.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LandingModel {
    pub seed: u64,
    /// Decision-to-landed delay at the 10th, 50th, 90th and 99th
    /// percentiles, µs (linear in between; half the 10th at 0, 1.5 times
    /// the 99th at 1). All equal: a fixed delay.
    pub delay_us: [i64; 4],
    /// Chance a transaction never lands, in bps, in a calm pool.
    pub fail_bps: u32,
    /// Added per 1% the pool's price moved over the last minute, in bps.
    pub fail_per_move_bps: u32,
    /// Our own fills stay in the pool's reserves, fading by half every
    /// this long as later readings arrive; 0: they don't (fills don't
    /// move the pool).
    pub impact_half_life_us: i64,
    /// What a sandwich takes from an exit (which has no slippage limit),
    /// in bps; an entry loses up to its slippage limit.
    pub exit_sandwich_bps: u32,
    /// After a failed entry, the policy can't re-enter that token until its
    /// entry condition has been false once.
    pub no_chasing: bool,
}

impl LandingModel {
    /// A fixed delay and nothing else: how fills worked before contract 5.
    pub fn fixed(delay_us: i64) -> Self {
        LandingModel {
            seed: 0,
            delay_us: [delay_us; 4],
            fail_bps: 0,
            fail_per_move_bps: 0,
            impact_half_life_us: 0,
            exit_sandwich_bps: 0,
            no_chasing: false,
        }
    }

    /// Pessimistic defaults until Phase 6 measures real landings: 0.8 s
    /// median, 2.5 s at the 90th percentile, 6 s at the 99th; 3% never
    /// land, plus 1% per 1% move; own impact fades over 20 s; sandwiches
    /// take 3% of an exit.
    pub const PESSIMISTIC: LandingModel = LandingModel {
        seed: 0x6d62_2d6c_616e_6421,
        delay_us: [400_000, 800_000, 2_500_000, 6_000_000],
        fail_bps: 300,
        fail_per_move_bps: 100,
        impact_half_life_us: 20_000_000,
        exit_sandwich_bps: 300,
        no_chasing: true,
    };
}

/// Engine-wide limits, the paper fill delay and the network costs charged.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RiskConfig {
    pub fill_latency_us: i64,
    pub max_open_positions: u32,
    pub max_exposure_quote: f64,
    pub daily_loss_quote: f64,
    pub costs: CostModel,
    /// The version of the venues' swap math: 1 before the PumpSwap program
    /// check (Phase 5, 5.2), [`VENUE_MATH`] since. Replays use the one the
    /// journal was written with.
    pub venue_math: u8,
    /// How paper transactions land (`fill_latency_us` is the old fixed
    /// delay, kept for contract-4 journals).
    pub landing: LandingModel,
}

/// The current venue math version.
pub const VENUE_MATH: u8 = 2;

/// What the live executor found on chain for an intent's transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveStatus {
    /// Landed and succeeded.
    Landed,
    /// Landed and failed (e.g. slippage): fees paid, nothing swapped.
    Failed,
    /// Never landed (dropped, expired blockhash): nothing paid.
    NotLanded,
    /// Couldn't tell (yet): the position is unknown until reconciled.
    Unknown,
}

/// A live transaction's result, read from the chain by the executor: an
/// input to the decision core, journaled as received.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiveFill {
    pub intent: u64,
    pub status: LiveStatus,
    pub signature: String,
    pub slot: u64,
    pub amount_in: u64,
    pub amount_out: u64,
    /// Pool fees paid, in quote.
    pub fees_quote: u64,
    pub legs: Vec<LegFill>,
    pub network: NetworkCost,
    /// Why it failed, when it did.
    pub failure: String,
    /// When the executor saw it confirmed (or gave up), µs.
    pub at: Ts,
}

/// What the executor's reconciliation found for a token the live policies
/// trade: the wallet holds `found` (raw units) where the core's live
/// positions hold `expected`. Sent when they differ with no transaction in
/// flight to explain it (a balance changed from outside: the token is
/// blocked and its positions unknown), and again when they agree after
/// differing (unblocked). An input to the decision core, journaled as
/// received.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveBalance {
    pub asset: Pubkey,
    pub expected: u64,
    pub found: u64,
    /// When the executor read the balance, µs.
    pub at: Ts,
}

/// First byte of a versioned record. Unversioned (contract 4) records start
/// with their variant index, a single byte below 0x80, so they never begin
/// with it.
pub const RECORD_MARKER: u8 = 0xFF;
/// The record format: 5 = routes, legs and network costs (contract 5).
pub const RECORD_VERSION: u8 = 5;

/// One journal record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Record {
    /// The engine started. Restoring may have written records (cancelled
    /// entries) between `restored_through` and this one.
    Start {
        at: Ts,
        engine_version: String,
        contract: u16,
        registry_hash: String,
        /// The last record restored from (0: the journal was empty).
        restored_through: u64,
        /// The engine-wide limits it runs with, for the simulator.
        risk: RiskConfig,
    },
    /// Inputs consumed by the decision thread, in the order consumed, so the
    /// simulator can reproduce decisions exactly. Written in batches, always
    /// before any record the inputs led to.
    Inputs(Vec<InputRef>),
    PolicyLoaded {
        hash: [u8; 32],
        policy: Box<Policy>,
        at: Ts,
    },
    PolicyState {
        name: String,
        hash: [u8; 32],
        state: PolicyState,
        reason: String,
        at: Ts,
    },
    Intent(Box<Intent>),
    Refusal(Box<Refusal>),
    Fill(Box<Fill>),
    Outcome(Box<Outcome>),
    Kill {
        engaged: bool,
        flatten: bool,
        by: String,
        at: Ts,
    },
    PoolParams(PoolParams),
    /// An owner command on a policy, as received.
    PolicyCmd {
        name: String,
        cmd: PolicyCmd,
        at: Ts,
    },
    /// A pool description from the brain, as received.
    Instrument(crate::InstrumentDef),
    /// A feed event the decision thread consumed but could not hand to the
    /// brain (its queue was full), so the brain's log will not have it:
    /// kept here so `mb sim verify` still can. Added in Phase 3, last, so
    /// older journals decode unchanged.
    FeedEvent(Box<crate::Event>),
    /// The accounting currency changed (owner setting), as received.
    Currency {
        currency: Currency,
        at: Ts,
    },
    /// A live transaction's result from the executor, as received
    /// (Phase 6; appended, so earlier format-5 bytes decode unchanged).
    LiveFill(Box<LiveFill>),
    /// A reconciliation finding from the executor, as received (Phase 6;
    /// appended, so earlier format-5 bytes decode unchanged).
    LiveBalance(LiveBalance),
}

impl Record {
    pub fn kind(&self) -> &'static str {
        match self {
            Record::Start { .. } => "start",
            Record::Inputs(_) => "inputs",
            Record::PolicyLoaded { .. } => "policy_loaded",
            Record::PolicyState { .. } => "policy_state",
            Record::Intent(_) => "intent",
            Record::Refusal(_) => "refusal",
            Record::Fill(_) => "fill",
            Record::Outcome(_) => "outcome",
            Record::Kill { .. } => "kill",
            Record::PoolParams(_) => "pool_params",
            Record::PolicyCmd { .. } => "policy_cmd",
            Record::Instrument(_) => "instrument",
            Record::FeedEvent(_) => "feed_event",
            Record::Currency { .. } => "currency",
            Record::LiveFill(_) => "live_fill",
            Record::LiveBalance(_) => "live_balance",
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut v = Vec::new();
        self.encode_into(&mut v);
        v
    }

    /// Encodes into `buf` (cleared first), reusing its allocation: the
    /// record format's marker and version, then the record.
    pub fn encode_into(&self, buf: &mut Vec<u8>) {
        buf.clear();
        buf.extend_from_slice(&[RECORD_MARKER, RECORD_VERSION]);
        let v = postcard::to_extend(self, std::mem::take(buf)).expect("record encodes");
        *buf = v;
    }

    /// The record format `b` was written in: [`RECORD_VERSION`] or 4.
    pub fn version_of(b: &[u8]) -> u8 {
        match b {
            [RECORD_MARKER, v, ..] => *v,
            _ => 4,
        }
    }

    /// Decodes a record of any format this build knows: the current one
    /// (marked), or the unmarked records of contract 4 and before, read as
    /// single-leg routes.
    pub fn decode(b: &[u8]) -> Result<Self, postcard::Error> {
        match b {
            [RECORD_MARKER, RECORD_VERSION, rest @ ..] => postcard::from_bytes(rest),
            [RECORD_MARKER, ..] => Err(postcard::Error::DeserializeBadEncoding),
            _ => postcard::from_bytes::<crate::legacy::exec_v4::Record>(b).map(Record::from),
        }
    }
}
