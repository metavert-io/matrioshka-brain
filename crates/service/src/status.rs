//! Live status shared by every brain task and served by the API.

use std::collections::BTreeMap;

use mb_contracts::EngineStats;
use mb_perceive::GovernorStats;
use mb_types::{Ts, now_us};
use serde::Serialize;

/// Why something that reads Solana is off: the brain has no Solana RPC.
pub const NEEDS_SOLANA: &str = "needs a Solana RPC key: set HELIUS_API_KEY";

/// What a brain without a Solana RPC can't do, for `Status::limits`.
pub const NO_SOLANA_LIMIT: &str = "No Solana RPC key (HELIUS_API_KEY), so these are off: live pool reserves from the chain, the LP and mint checks in screening (PumpSwap pools fail the LP rule as not checked), shadow mode, latency measurement and the mandate panel. Everything from CoinGecko works.";

pub const NEEDS_COINGECKO: &str = "needs a CoinGecko key: set COINGECKO_API_KEY";

/// A key that isn't set, and what setting it turns on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct MissingKey {
    pub key: &'static str,
    /// What it turns on, in plain words.
    pub what: &'static str,
}

/// The keys this brain starts without, and what each would turn on. `has`
/// says whether a setting is there.
pub fn missing_keys(has: &dyn Fn(&str) -> bool) -> Vec<MissingKey> {
    let mut v = vec![];
    if !has("COINGECKO_API_KEY") {
        v.push(MissingKey {
            key: "COINGECKO_API_KEY",
            what: "Market data from CoinGecko: which coins and pools to follow, prices, trades and candles. Nearly everything the brain decides starts here.",
        });
    }
    if !has("HELIUS_API_KEY") && !has("MB_SOLANA_RPC_URL") {
        v.push(MissingKey {
            key: "HELIUS_API_KEY",
            what: "Reading Solana itself: live pool reserves, pump.fun graduations, coin checks, Wallet Forensics and the ownership maps.",
        });
    }
    if !has("ANTHROPIC_API_KEY") {
        v.push(MissingKey {
            key: "ANTHROPIC_API_KEY",
            what: "The parts written by a model: Ask the Brain, the built-in chat, research memos and spoken takes.",
        });
    }
    if !has("MB_OWNER_TOKEN") {
        v.push(MissingKey {
            key: "MB_OWNER_TOKEN",
            what: "The owner's own actions: loading policies, approvals, the settings and the kill switch.",
        });
    }
    v
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Status {
    pub version: String,
    pub contract: u16,
    pub started_at: Ts,
    pub now: Ts,
    pub feeds: BTreeMap<String, FeedState>,
    pub governor: GovernorStats,
    pub helius_calls_today: u64,
    /// This brain's Helius usage (filled once a minute).
    pub helius: Option<ProviderUsage>,
    pub engine: EngineLink,
    pub recorder: Recorder,
    pub universe: Universe,
    pub features: FeaturesStatus,
    /// Shadow mode (Phase 6, 6.9): paper intents simulated on mainnet.
    pub shadow: ShadowStatus,
    /// The latest round trips to the RPC and senders (6.7).
    pub measure: Vec<mb_store::shadow::LatencyRow>,
    /// What's off on this brain because a key isn't set, in plain words.
    pub limits: Vec<String>,
    /// Proof of foresight (Phase 8): the anchoring job.
    pub anchor: AnchorStatus,
}

/// The anchoring job's live state (`crates/brain/src/anchor.rs`).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AnchorStatus {
    /// off (not configured, or no anchor key), waiting (nothing to send or
    /// between runs), running (a batch on its way), paused (the signer
    /// refused, e.g. a daily cap; retried next run) or failing (the chain
    /// or the database erred; retried next run).
    pub state: String,
    /// Why, in plain words.
    pub detail: String,
    /// mainnet, devnet or localnet.
    pub network: String,
    /// The latest batch's id.
    pub last_batch: Option<i64>,
    pub last_landed_at: Option<Ts>,
    /// Records not yet on chain: not in a batch yet, or in one that hasn't
    /// landed.
    pub pending_leaves: u64,
    /// The anchor wallet's balance, read every run.
    pub balance_lamports: Option<u64>,
    /// The anchor key (base58; a public address).
    pub anchor_key: Option<String>,
    pub last_run_at: Option<Ts>,
    /// The only anchor key the job may anchor with
    /// (`MB_ANCHOR_PUBKEY_PINNED`), published outside the brain too.
    pub pinned_key: Option<String>,
    /// The job writes and sends nothing while the wallet holds less
    /// (`MB_ANCHOR_MIN_LAMPORTS`; 0: no floor).
    pub floor_lamports: u64,
}

impl AnchorStatus {
    /// The pin, when it is a Solana address (canonical base58 of 32
    /// bytes): only then is it published as the key every proof is signed
    /// with. A pin that isn't one (a typo) is never published; the job
    /// refuses everything under it, and says so in `detail`.
    pub fn valid_pin(&self) -> Option<&str> {
        self.pinned_key.as_deref().filter(|p| {
            p.parse::<mb_types::Pubkey>()
                .is_ok_and(|k| k.to_string() == *p)
        })
    }
}

impl Default for AnchorStatus {
    fn default() -> Self {
        AnchorStatus {
            state: "off".into(),
            detail: "not started".into(),
            network: "mainnet".into(),
            last_batch: None,
            last_landed_at: None,
            pending_leaves: 0,
            balance_lamports: None,
            anchor_key: None,
            last_run_at: None,
            pinned_key: None,
            floor_lamports: 0,
        }
    }
}

/// Shadow mode's live state (paper; nothing is signed or sent).
#[derive(Clone, Debug, Default, Serialize)]
pub struct ShadowStatus {
    pub enabled: bool,
    /// Why it's off, when it is.
    pub off_reason: String,
    /// The simulation payer (a public address; no key).
    pub payer: String,
    /// The budget: simulations in any rolling hour.
    pub per_hour: u32,
    /// Shadows that spent RPC calls in the last hour.
    pub last_hour: u32,
    /// Since the brain started: shadows recorded, by outcome.
    pub by_outcome: BTreeMap<String, u64>,
    /// Records the shadow's queue couldn't take (it was full).
    pub dropped: u64,
    /// RPC calls the shadows made since start (metered as Helius usage).
    pub rpc_calls: u64,
    pub last_at: Option<Ts>,
    pub last_error: Option<String>,
}

/// This brain's own use of a metered provider (Helius), at the provider's
/// published rates. The account may serve other apps; each reports its own.
#[derive(Clone, Debug, Default, Serialize)]
pub struct ProviderUsage {
    pub plan: String,
    pub plan_credits_month: f64,
    pub brain: BrainUsage,
    pub checked_at: Ts,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct BrainUsage {
    /// False when this brain has no key for the provider.
    pub enabled: bool,
    /// When counting began (the first stored minute).
    pub measured_since: Option<Ts>,
    /// Since 00:00 UTC, per product ("rpc", "websocket").
    pub today: Vec<mb_store::usage::ProductTotal>,
    /// The last 24 hours, or since counting began if shorter (`window_s`).
    pub last_24h: Vec<mb_store::usage::ProductTotal>,
    pub last_24h_credits: f64,
    pub window_s: f64,
    pub month_to_date_credits: f64,
    pub projected_month: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct FeaturesStatus {
    /// Content hash of the feature registry.
    pub registry: String,
    pub events: u64,
    pub vectors: u64,
    pub instruments: usize,
    /// Latest boundary snapshotted.
    pub last_at: Option<Ts>,
    /// Vectors not stored because the database writer was behind (they can be
    /// recomputed from the log).
    pub db_dropped: u64,
    pub resets: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct FeedState {
    /// "up", "down", "idle" (nothing to watch) or "budget" (paused by budget).
    pub state: String,
    pub detail: String,
    pub since: Ts,
    pub last_event_at: Option<Ts>,
    pub events: u64,
    /// Seconds since the last event (derived when served).
    pub age_s: Option<f64>,
    /// Expected maximum gap between events before the feed counts as stale.
    pub stale_after_s: f64,
    pub stale: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct EngineLink {
    pub connected: bool,
    pub since: Ts,
    pub sent: u64,
    pub dropped: u64,
    pub queue_len: usize,
    pub queue_capacity: usize,
    pub stats: Option<EngineStats>,
    /// Every policy's state as the engine last reported it.
    pub policies: Vec<mb_contracts::exec::PolicyStatus>,
    /// Engine feed events the brain could not record (its queue was full).
    pub forwards_dropped: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Recorder {
    pub last_seq: u64,
    pub events: u64,
    pub clamped: u64,
    pub db_rows: u64,
    pub db_errors: u64,
    pub db_queue: usize,
    pub by_kind: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Universe {
    pub tracked: usize,
    pub hot: usize,
    pub warm: usize,
    pub refreshed_at: Option<Ts>,
    pub last_error: Option<String>,
}

impl Status {
    pub fn feed(&mut self, name: &str, stale_after_s: f64) -> &mut FeedState {
        self.feeds
            .entry(name.to_string())
            .or_insert_with(|| FeedState {
                state: "down".into(),
                detail: "starting".into(),
                since: now_us(),
                stale_after_s,
                ..Default::default()
            })
    }

    pub fn set_feed(&mut self, name: &str, state: &str, detail: impl Into<String>) {
        let f = self.feed(name, 120.0);
        if f.state != state {
            f.since = now_us();
        }
        f.state = state.to_string();
        f.detail = detail.into();
    }

    /// Changes a feed's detail line without touching its state.
    pub fn set_detail(&mut self, name: &str, detail: impl Into<String>) {
        self.feed(name, 120.0).detail = detail.into();
    }

    pub fn feed_event(&mut self, name: &str, at: Ts) {
        let f = self.feed(name, 120.0);
        f.events += 1;
        f.last_event_at = Some(at);
    }

    pub fn refresh_derived(&mut self) {
        let now = now_us();
        self.now = now;
        for f in self.feeds.values_mut() {
            f.age_s = f.last_event_at.map(|t| (now - t) as f64 / 1e6);
            f.stale = f.state == "up" && f.age_s.is_none_or(|a| a > f.stale_after_s);
        }
    }
}
