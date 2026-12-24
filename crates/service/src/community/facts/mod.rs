//! Trader facts: history and live
//! figures a pump.fun trader asks about, every one computed here in code
//! from what the brain recorded (or one capped read of Solana), never by a
//! model, never advice or a forecast.
//!
//! - `base_rates` (item 2): what happened to past graduates like a coin at
//!   the same age, with the sample size and the matching rule in words.
//! - `creators` (item 3): who created each coin the brain saw (from its
//!   graduation, its bonding curve, or its traced first buyers), the
//!   creator's other coins and how they did, and a wallet's public record
//!   (coins it created, coins it bought in the first minute of, wallets it
//!   keeps buying alongside).
//! - `exit` (item 5): what selling an amount now would return and how far it
//!   would move the price, from the pool's live reserves (one read, reused 10
//!   seconds) and PumpSwap's fees; the SOL that can come out before the price
//!   halves; the pool's SOL change over the last hour.
//! - `trades` (item 8, staked, private): the signed-in wallet's own PumpSwap
//!   trades in coins the brain recorded, each buy set against the base rate
//!   at the time of the buy.
//! - `http`: `/api/community/facts/*` (format [`FORMAT`]).
//!
//! As Ask lookups: `base_rates`, `creator_record`, `wallet_record`,
//! `exit_math`, `my_trades` (one-line hooks in `ask::tools`, `ask::engine`
//! and `ask::http`). Settings `community.facts.*` (migration 9015). Chain
//! reads go through the chain watch's reader (its daily credit cap) and each
//! kind has its own daily cap besides. Coin names pass the name filter.

pub mod base_rates;
pub mod creators;
pub mod exit;
pub mod http;
pub mod trades;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use mb_store::community_facts as store;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::ask::tools::{self, Ctx, Miss, Out, Tool};
use super::{Community, relay};
use crate::Service;
use crate::settings::Settings;
use base_rates::{BaseRate, Cached, Params, Sample};

pub const FORMAT: &str = "mb-facts/1";
/// The past graduates are read again after this long.
pub const SAMPLES_TTL: Duration = Duration::from_secs(300);
/// Public reads one visitor may make in [`VISITOR_WINDOW`] (each answer is
/// reused for a while, so this only bounds scraping).
pub const PER_VISITOR: usize = 120;
pub const VISITOR_WINDOW: Duration = Duration::from_secs(600);
/// Fresh live-reserve reads for exit math one visitor may start in
/// [`VISITOR_WINDOW`].
pub const EXIT_PER_VISITOR: usize = 30;
/// A signed-in holder's own holding of a coin is read again after this
/// long (kept in memory for that wallet only, never shared or stored).
pub const HOLDING_FRESH: Duration = Duration::from_secs(60);
/// An address whose bonding curve was read and named no creator isn't read
/// again for this long (SEC-G4).
pub const CREATOR_MISS: Duration = Duration::from_secs(20 * 60);
/// Live reads of a coin's creator one visitor may start in
/// [`VISITOR_WINDOW`].
pub const CREATOR_PER_VISITOR: usize = 5;
/// Creators' misses remembered at most.
const CREATOR_MISSES_KEPT: usize = 20_000;

/// The settings the facts run under (`community.facts.*`).
#[derive(Clone, Copy, Debug)]
pub struct FactsSettings {
    pub lookalikes: usize,
    pub min_sample: usize,
    pub lookback_days: i64,
    pub creator_reads_per_day: i64,
    pub exit_reads_per_day: i64,
    /// Reads of signed-in holders' own holdings, for the site and for one
    /// wallet, a UTC day.
    pub holding_reads_per_day: i64,
    pub holding_reads_per_wallet: i64,
    pub trades_reads_per_wallet: i32,
    pub trades_reads_site: i64,
    pub trades_tx_per_read: usize,
    /// `community.min_hold_to_watch`: what a wallet must stake for its own
    /// trades (decision B).
    pub min_stake: f64,
}

impl FactsSettings {
    pub fn from_settings(st: &Settings) -> FactsSettings {
        FactsSettings {
            lookalikes: st.i64("community.facts.lookalikes").clamp(1, 1000) as usize,
            min_sample: st.i64("community.facts.min_sample").clamp(1, 1000) as usize,
            lookback_days: st.i64("community.facts.lookback_days").clamp(1, 90),
            creator_reads_per_day: st.i64("community.facts.creator_reads_per_day").max(0),
            exit_reads_per_day: st.i64("community.facts.exit_reads_per_day").max(0),
            holding_reads_per_day: st.i64("community.facts.holding_reads_per_day").max(0),
            holding_reads_per_wallet: st.i64("community.facts.holding_reads_per_wallet").max(0),
            trades_reads_per_wallet: st.i64("community.facts.trades_reads_per_day").clamp(0, 100)
                as i32,
            trades_reads_site: st.i64("community.facts.trades_reads_site_per_day").max(0),
            trades_tx_per_read: st.i64("community.facts.trades_tx_per_read").clamp(1, 500) as usize,
            min_stake: st.f64("community.min_hold_to_watch").max(0.0),
        }
    }

    pub async fn load(pg: &sqlx::PgPool) -> anyhow::Result<FactsSettings> {
        Ok(Self::from_settings(&crate::settings::load(pg).await?))
    }

    pub fn params(&self) -> Params {
        Params {
            lookalikes: self.lookalikes,
            min_sample: self.min_sample,
            lookback_days: self.lookback_days,
        }
    }
}

/// The facts' state in the community feature: the past graduates read for
/// base rates, pools' live reserves (exit math), and visitors' counts.
pub struct State {
    samples: Mutex<Option<Cached>>,
    /// One read of the past graduates at a time.
    loading: tokio::sync::Mutex<()>,
    pub(crate) reserves: Mutex<HashMap<String, (Instant, exit::Live)>>,
    /// Signed-in holders' own holdings read lately, by (wallet, mint), and
    /// each wallet's reads today: in memory only.
    holdings: Mutex<HashMap<(String, String), (Instant, f64)>>,
    holding_reads: Mutex<(chrono::NaiveDate, HashMap<String, i64>)>,
    /// Addresses whose curve named no creator lately, and visitors' live
    /// creator reads.
    creator_misses: Mutex<HashMap<String, Instant>>,
    creator_visitors: Mutex<relay::Visitors>,
    visitors: Mutex<relay::Visitors>,
    exit_visitors: Mutex<relay::Visitors>,
    salt: [u8; 16],
}

impl Default for State {
    fn default() -> Self {
        State {
            samples: Mutex::new(None),
            loading: tokio::sync::Mutex::new(()),
            reserves: Mutex::default(),
            holdings: Mutex::default(),
            holding_reads: Mutex::new((chrono::NaiveDate::MIN, HashMap::new())),
            creator_misses: Mutex::default(),
            creator_visitors: Mutex::default(),
            visitors: Mutex::default(),
            exit_visitors: Mutex::default(),
            salt: rand::random(),
        }
    }
}

impl State {
    /// Drops what is cached (tests, and after the owner changes settings).
    pub fn forget(&self) {
        *self.samples.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.reserves
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.holdings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    /// Whether `mint`'s curve named no creator in the last [`CREATOR_MISS`].
    pub(crate) fn creator_missed(&self, mint: &str) -> bool {
        let m = self
            .creator_misses
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        m.get(mint).is_some_and(|t| t.elapsed() < CREATOR_MISS)
    }

    pub(crate) fn creator_miss(&self, mint: &str) {
        let mut m = self
            .creator_misses
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if m.len() >= CREATOR_MISSES_KEPT {
            m.retain(|_, t| t.elapsed() < CREATOR_MISS);
        }
        if m.len() < CREATOR_MISSES_KEPT {
            m.insert(mint.to_string(), Instant::now());
        }
    }

    /// Counts a live creator read for the request's visitor (none outside
    /// a request: Ask and the jobs have their own caps).
    pub(crate) fn allow_creator_read(&self, now: Instant) -> Result<(), Duration> {
        let Some(client) = relay::visit(|v| v.client.clone()) else {
            return Ok(());
        };
        let key = self.visitor(&client);
        self.creator_visitors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .allow(key, now, VISITOR_WINDOW, CREATOR_PER_VISITOR)
    }

    /// `wallet`'s holding of `mint` read in the last [`HOLDING_FRESH`].
    pub(crate) fn recent_holding(&self, wallet: &str, mint: &str) -> Option<f64> {
        let mut h = self.holdings.lock().unwrap_or_else(|e| e.into_inner());
        h.retain(|_, (at, _)| at.elapsed() < HOLDING_FRESH);
        h.get(&(wallet.to_string(), mint.to_string()))
            .map(|(_, v)| *v)
    }

    pub(crate) fn keep_holding(&self, wallet: &str, mint: &str, v: f64) {
        self.holdings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((wallet.to_string(), mint.to_string()), (Instant::now(), v));
    }

    /// Counts one read of `wallet`'s own holdings on `day` if it made fewer
    /// than `cap`.
    pub(crate) fn take_holding_read(&self, wallet: &str, day: chrono::NaiveDate, cap: i64) -> bool {
        let mut g = self.holding_reads.lock().unwrap_or_else(|e| e.into_inner());
        if g.0 != day {
            *g = (day, HashMap::new());
        }
        let n = g.1.entry(wallet.to_string()).or_insert(0);
        if *n >= cap {
            return false;
        }
        *n += 1;
        true
    }

    fn visitor(&self, ip: &str) -> u64 {
        let mut h = Sha256::new();
        h.update(self.salt);
        h.update(ip.as_bytes());
        let d = h.finalize();
        u64::from_le_bytes(d[..8].try_into().unwrap_or_default())
    }

    /// Counts a public read for `ip`.
    pub fn allow(&self, ip: &str, now: Instant) -> Result<(), Duration> {
        let key = self.visitor(ip);
        self.visitors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .allow(key, now, VISITOR_WINDOW, PER_VISITOR)
    }

    /// Counts a fresh live read for exit math for `ip`.
    pub fn allow_exit(&self, ip: &str, now: Instant) -> Result<(), Duration> {
        let key = self.visitor(ip);
        self.exit_visitors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .allow(key, now, VISITOR_WINDOW, EXIT_PER_VISITOR)
    }
}

/// Why a fact couldn't be given.
#[derive(Debug)]
pub enum FactsError {
    /// Not a Solana address.
    BadAddress,
    /// MATRIOSHKA: the brain leaves its own coin out.
    Own,
    /// Plain words: nothing to say about it (not an error).
    Nothing(String),
    /// A cap or allowance was reached: words, and when it resets.
    Limit(String, Option<DateTime<Utc>>),
    /// Needs a signed-in wallet.
    SignedOut,
    /// Needs staked MATRIOSHKA.
    Stake(String),
    /// Solana isn't being read here.
    Off,
    Failed(anyhow::Error),
}

impl From<anyhow::Error> for FactsError {
    fn from(e: anyhow::Error) -> Self {
        FactsError::Failed(e)
    }
}

pub fn own() -> String {
    crate::community::site::tok(
        "The brain leaves MATRIOSHKA, the community's own coin, out of everything it looks at, so there's nothing to say about it here.",
    )
}

impl FactsError {
    pub fn words(&self) -> String {
        match self {
            FactsError::BadAddress => "That isn't a Solana address.".into(),
            FactsError::Own => own(),
            FactsError::Nothing(w) | FactsError::Limit(w, _) | FactsError::Stake(w) => w.clone(),
            FactsError::SignedOut => "Sign in with your wallet first.".into(),
            FactsError::Off => "The brain isn't reading Solana right now.".into(),
            FactsError::Failed(_) => {
                "The brain couldn't read its records just now. Try again in a minute.".into()
            }
        }
    }

    pub fn miss(self) -> Miss {
        match self {
            FactsError::Nothing(w) => Miss::empty(w),
            FactsError::Failed(e) => tools::internal(e),
            FactsError::Off => Miss::error(self.words()),
            e => Miss::from(e.words()),
        }
    }
}

/// Wallets' own trades are kept [`trades::KEEP_DAYS`] days: pruned every
/// hour whether or not anyone reads trades (threat model TM-59).
pub const PRUNE_EVERY: Duration = Duration::from_secs(3600);

/// Forgets wallets' own trades older than [`trades::KEEP_DAYS`] days: how
/// many wallets' rows went.
pub async fn prune(svc: &Service, now: DateTime<Utc>) -> anyhow::Result<u64> {
    store::prune_trades(
        &svc.store.pg,
        now - chrono::Duration::days(trades::KEEP_DAYS),
    )
    .await
}

/// The brain's hook (`community::spawn_jobs`): the hourly prune.
pub fn start(svc: &Service, c: &Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(PRUNE_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match prune(&svc, c.now()).await {
                Ok(n) if n > 0 => tracing::info!(wallets = n, "facts: old trades pruned"),
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "facts: pruning trades failed"),
            }
        }
    });
}

/// MATRIOSHKA's own pools and mint.
pub async fn ours(svc: &Service, c: &Community) -> anyhow::Result<Vec<String>> {
    let mut v: Vec<String> = crate::community::kept_out_pools_for(&svc.store.pg, Some(&c.cfg.mint))
        .await?
        .into_iter()
        .collect();
    v.extend(c.own_addresses());
    v.sort();
    v.dedup();
    Ok(v)
}

/// The past graduates of the last `days` with their looks (cached for
/// [`SAMPLES_TTL`]).
pub async fn samples(svc: &Service, c: &Community, days: i64) -> anyhow::Result<Arc<Vec<Sample>>> {
    let fresh = |c: &Community| {
        c.facts
            .samples
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|x| x.lookback_days == days && x.at.elapsed() < SAMPLES_TTL)
            .map(|x| x.samples.clone())
    };
    if let Some(s) = fresh(c) {
        return Ok(s);
    }
    let _one = c.facts.loading.lock().await;
    if let Some(s) = fresh(c) {
        return Ok(s);
    }
    let pg = &svc.store.pg;
    let since = c.now() - chrono::Duration::days(days);
    let ours = ours(svc, c).await?;
    let gs = store::sample_grads(pg, since, &ours).await?;
    let looks = store::sample_looks(pg, since, &ours).await?;
    let s = Arc::new(Sample::assemble(gs, looks));
    *c.facts.samples.lock().unwrap_or_else(|e| e.into_inner()) = Some(Cached {
        at: Instant::now(),
        since,
        lookback_days: days,
        samples: s.clone(),
    });
    Ok(s)
}

/// Checks an address: a Solana address, and not MATRIOSHKA's.
pub async fn checked(svc: &Service, c: &Community, a: &str) -> Result<String, FactsError> {
    let a = a.trim();
    if !crate::community::is_address(a) {
        return Err(FactsError::BadAddress);
    }
    if ours(svc, c).await?.iter().any(|o| o == a) {
        return Err(FactsError::Own);
    }
    Ok(a.to_string())
}

/// A graduate the brain recorded, by its pool or mint, as a sample.
pub async fn graduate(svc: &Service, c: &Community, a: &str) -> Result<Option<Sample>, FactsError> {
    let pg = &svc.store.pg;
    let Some((pool, mint)) = store::graduate_by(pg, a).await? else {
        return Ok(None);
    };
    if mint == c.cfg.mint {
        return Err(FactsError::Own);
    }
    Ok(store::sample_of(pg, &pool)
        .await?
        .map(|(g, looks)| Sample::assemble(vec![g], looks).remove(0)))
}

/// The base rate for a coin (its pool or mint) as of `as_of`.
pub async fn base_rate_of(
    svc: &Service,
    c: &Community,
    a: &str,
    as_of: DateTime<Utc>,
) -> Result<(BaseRate, Sample), FactsError> {
    let a = checked(svc, c, a).await?;
    let Some(coin) = graduate(svc, c, &a).await? else {
        return Err(FactsError::Nothing(
            "Base rates are for coins the brain saw graduate from pump.fun to PumpSwap, and it has no graduation for this one.".into(),
        ));
    };
    let st = FactsSettings::load(&svc.store.pg).await?;
    let all = samples(svc, c, st.lookback_days).await?;
    Ok((base_rates::base_rate(&all, &coin, as_of, st.params()), coin))
}

/// "6 minutes", "1 hour", "3 hours", "2 days".
pub fn age_words(minutes: i64) -> String {
    let m = minutes.max(0);
    if m < 60 {
        format!("{m} {}", if m == 1 { "minute" } else { "minutes" })
    } else if m < 48 * 60 {
        let h = (m as f64 / 60.0).round() as i64;
        format!("{h} {}", if h == 1 { "hour" } else { "hours" })
    } else {
        format!("{} days", (m as f64 / 1440.0).round() as i64)
    }
}

/// A coin's name as public screens show it: "$SYM" (cleaned, through the
/// name filter), else its address shortened.
pub fn coin_name(symbol: Option<&str>, address: &str) -> String {
    match symbol
        .map(|s| crate::community::ask::clean(s, 16))
        .filter(|s| !s.is_empty())
    {
        Some(s) => format!(
            "${}",
            crate::community::names::shown(s.trim_start_matches('$'))
        ),
        None => crate::community::ask::viral::short(address),
    }
}

// ---- the Ask lookups ----

fn coin_input() -> Value {
    json!({"type": "object", "properties": {
        "coin": {"type": "string", "description": "The coin's pool or mint address."}},
        "required": ["coin"], "additionalProperties": false})
}

pub const TOOL_BASE_RATES: Tool = Tool {
    name: "base_rates",
    about: "What happened to past graduates like one coin (by its pool or mint), as history: the coins that graduated from pump.fun to PumpSwap in the last 30 days that looked most like it at the same age (matched at its latest look, 15 minutes, 1 hour or 6 hours: the same result of the brain's check, split supply and filled-by-few, then nearest by the pool's SOL against graduation, the top holder's share and trades), and how many of them were alive, dying or dead at 1 hour, 6 hours, 24 hours and 7 days, with the median share of their SOL kept. Always give the sample size; with too_few, counts only. Use it for \"what usually happens to coins like this\", \"what are the odds\" (answer with what happened, never a prediction). A stacked bar chart can be drawn from it.",
    can: "What happened to past graduates like a coin: how many were alive, dying or dead at each look, with the sample size",
    schema: coin_input,
};

pub const TOOL_CREATOR: Tool = Tool {
    name: "creator_record",
    about: "Who created a coin (by its pool or mint; or a wallet address, for the coins it created) and that creator's record as the brain saw it: the other coins it created, how many graduated, and what happened to them (emptied within an hour, alive or dead at their latest look), plus wallets that bought together in the first minute of its coins (from the coins whose first buyers the brain traced). Facts about the chain only: never call anyone a scammer, never say who someone is. Wallets are shortened.",
    can: "Who created a coin, and how the creator's other coins did",
    schema: coin_input,
};

pub const TOOL_WALLET: Tool = Tool {
    name: "wallet_record",
    about: "One wallet's public record as the brain saw it (by its address): the coins it created, the coins whose first buyers the brain traced where it bought in the first minute (how much, how soon, as a sniper or not), the wallets it keeps buying alongside, and what happened to those coins. Chain facts only; never say who owns a wallet or call anyone a scammer.",
    can: "A wallet's record: coins it created or bought first, and wallets it buys alongside",
    schema: || {
        json!({"type": "object", "properties": {
            "wallet": {"type": "string", "description": "The wallet's address."}},
            "required": ["wallet"], "additionalProperties": false})
    },
};

pub const TOOL_EXIT: Tool = Tool {
    name: "exit_math",
    about: "What selling an amount of a coin into its PumpSwap pool now would return, from the pool's live reserves on Solana and PumpSwap's fees: SOL out and how far the price would move, for `tokens` (an amount of the coin, e.g. 10000000) or `pct` (a share, 1 to 100, of the signed-in holder's own holding of it); without either, a few sizes. Also the SOL that can come out before the price halves, and the pool's SOL change over the last hour. Quote its words as they are (\"selling 10M tokens now would return about 3.1 SOL and move the price down 18%\"); never say anyone should sell.",
    can: "What selling an amount of a coin now would return, and how far it would move the price",
    schema: || {
        json!({"type": "object", "properties": {
            "coin": {"type": "string", "description": "The coin's pool or mint address."},
            "tokens": {"type": "number", "exclusiveMinimum": 0, "description": "Tokens to sell (whole tokens, not raw units)."},
            "pct": {"type": "number", "exclusiveMinimum": 0, "maximum": 100, "description": "A share of the holder's own holding of the coin."}},
            "required": ["coin"], "additionalProperties": false})
    },
};

pub const TOOL_TRADES: Tool = Tool {
    name: "my_trades",
    about: "The signed-in holder's own PumpSwap trades (never another wallet's: it takes no wallet) in coins the brain saw graduate, read from their wallet's latest transactions on Solana (a few reads a day, for holders who stake MATRIOSHKA): per coin, when they first bought (minutes after graduation), the SOL in and out of these trades, and the base rate at the time of that buy (what had happened to past graduates like it by then) next to what happened to the coin. Facts only: no judgement of the trades, no advice.",
    can: "Your own trades in graduates, set against the base rate at the time of each buy (for holders who stake)",
    schema: || json!({"type": "object", "properties": {}, "additionalProperties": false}),
};

/// The lookups in this module.
pub const NAMES: &[&str] = &[
    "base_rates",
    "creator_record",
    "wallet_record",
    "exit_math",
    "my_trades",
];

pub fn has(name: &str) -> bool {
    NAMES.contains(&name)
}

/// Runs one of them.
pub async fn run(cx: &mut Ctx<'_>, name: &str, input: &Value) -> Result<Out, Miss> {
    match name {
        "base_rates" => base_rates_lookup(cx, input).await,
        "creator_record" => creators::creator_lookup(cx, input).await,
        "wallet_record" => creators::wallet_lookup(cx, input).await,
        "exit_math" => exit::lookup(cx, input).await,
        "my_trades" => trades::lookup(cx).await,
        other => Err(format!(
            "There is no lookup called {}.",
            crate::community::ask::clean(other, 30)
        )
        .into()),
    }
}

/// Plain words for one of them about to run.
pub fn step_words(name: &str) -> Option<&'static str> {
    Some(match name {
        "base_rates" => "Finding past graduates like this coin",
        "creator_record" => "Reading the creator's other coins",
        "wallet_record" => "Reading what the wallet did",
        "exit_math" => "Reading the pool's reserves on Solana",
        "my_trades" => "Reading your trades on Solana",
        _ => return None,
    })
}

/// Who their data comes from.
pub fn sources(name: &str) -> Vec<String> {
    if has(name) {
        vec!["solana".into()]
    } else {
        vec![]
    }
}

/// The Ask panel's suggested questions for these lookups, with a recent
/// graduate's symbol where one fits.
pub async fn suggested(svc: &Service, c: &Community) -> Vec<String> {
    let sym = match super::mind::today(svc, c).await {
        Ok(t) => t["graduated"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|x| {
                x["symbol"]
                    .as_str()
                    .and_then(crate::community::ask::plain_symbol)
            })
            .filter(|s| !crate::community::names::blocked(s)),
        Err(_) => None,
    };
    let coin = sym.map_or("this coin".to_string(), |s| format!("${s}"));
    vec![
        format!("What usually happens to coins like {coin}?"),
        format!("Who created {coin}, and how did their other coins do?"),
        format!("What would selling 10M {coin} return right now?"),
        "How did my trades do against the base rate?".into(),
    ]
}

async fn base_rates_lookup(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let asked = input["coin"]
        .as_str()
        .or(input["pool"].as_str())
        .or(input["mint"].as_str())
        .unwrap_or("");
    let (b, coin) = base_rate_of(cx.svc, cx.c, asked, cx.now)
        .await
        .map_err(FactsError::miss)?;
    let mut body = base_rates::body(&b, &coin);
    tools::humanize(&mut body, cx.now);
    let mut series = b.series();
    let links = json!([{"label": coin.name(), "pool": coin.g.pool, "mint": coin.g.mint}]);
    match series.as_mut() {
        Some(s) => s["links"] = links,
        None => series = Some(json!({"links": links})),
    }
    Ok(Out {
        outcome: if b.n() == 0 {
            tools::EMPTY
        } else if b.too_few() {
            tools::TOO_LITTLE
        } else {
            tools::FOUND
        },
        body,
        kind: "coin",
        reference: Some(coin.g.pool.clone()),
        label: format!("Past graduates like {}", coin.name()),
        series,
        coins: vec![coin.g.pool.clone()],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live creator reads are limited per visitor inside a request (not
    /// for Ask or the jobs), and a miss is remembered (SEC-G4).
    #[tokio::test]
    async fn creator_reads_are_limited_per_visitor_and_misses_remembered() {
        let st = State::default();
        let t = Instant::now();
        relay::with_client("198.51.100.5".into(), async {
            for _ in 0..CREATOR_PER_VISITOR {
                assert!(st.allow_creator_read(t).is_ok());
            }
            assert!(st.allow_creator_read(t).is_err());
        })
        .await;
        relay::with_client("198.51.100.6".into(), async {
            assert!(st.allow_creator_read(t).is_ok(), "another visitor");
        })
        .await;
        assert!(st.allow_creator_read(t).is_ok(), "outside a request");
        assert!(!st.creator_missed("m"));
        st.creator_miss("m");
        assert!(st.creator_missed("m") && !st.creator_missed("n"));
    }

    #[test]
    fn ages_and_names_read_plainly() {
        assert_eq!(age_words(1), "1 minute");
        assert_eq!(age_words(45), "45 minutes");
        assert_eq!(age_words(60), "1 hour");
        assert_eq!(age_words(150), "3 hours");
        assert_eq!(age_words(3 * 1440), "3 days");
        assert_eq!(coin_name(Some("$abc"), "x"), "$abc");
        assert_eq!(
            coin_name(None, "31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump"),
            "31Y7…pump"
        );
        assert_eq!(coin_name(Some("  "), "short"), "short");
    }

    #[test]
    fn the_lookups_are_named_and_described() {
        for t in [
            TOOL_BASE_RATES,
            TOOL_CREATOR,
            TOOL_WALLET,
            TOOL_EXIT,
            TOOL_TRADES,
        ] {
            assert!(has(t.name), "{}", t.name);
            assert!(step_words(t.name).is_some());
            assert_eq!(sources(t.name), vec!["solana".to_string()]);
            assert!((t.schema)()["type"] == "object");
            for w in ["you should", "will moon", "scammer is"] {
                assert!(!t.about.to_lowercase().contains(w), "{}: {w}", t.name);
            }
        }
        assert!(!has("my_bags"));
    }
}
