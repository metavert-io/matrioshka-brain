//! "Check a coin" (`GET /api/community/check/{mint}`, format
//! [`FORMAT`]): anyone pastes a Solana token's mint, and the brain checks it
//! on chain with the rules it uses for graduates (its screen settings, as
//! `graduations::check` runs them) and says what it found.
//!
//! - Reads through the live watch's [`Reader`] (the brain's metered Helius
//!   key, under the chain watch's daily cap), about five calls a check: the
//!   mint (jsonParsed: authorities, Token-2022 extensions that can block a
//!   sale, the name), Metaplex's account for a classic mint's name, the
//!   largest holders, one getMultipleAccounts for the coin's canonical
//!   PumpSwap pool (pump.fun's own, derived from the mint), its vaults and LP
//!   mint and its pump.fun bonding curve, and the latest 1,000 transactions
//!   of the pool (or of the curve while the coin is still on it). Every
//!   answer is stored as evidence.
//! - CoinGecko's facts (honeypot, trust score, locked share) aren't read:
//!   those rules show as not checked here. No CoinGecko call is made; a
//!   dollar figure uses the SOL price the brain has stored.
//! - Limits: `MB_COMMUNITY_CHECKS_PER_DAY` fresh checks a UTC day (default
//!   300; 0 turns checks off; every one started counts, found or not, taken
//!   in one statement before Solana is read, so failed lookups and checks at
//!   the same time can't pass it), [`PER_VISITOR`] fresh checks per visitor in
//!   [`VISITOR_WINDOW`] (counted by a salted hash of the client's address,
//!   in memory only, never stored), and a result is reused for [`FRESH_S`]
//!   seconds, so a repeat costs nothing.
//! - The brain's take: two or three sentences by the takes' small model from
//!   the figures only (never the coin's name, which is anyone's text on the
//!   chain), shown only when [`takes::held_back`] finds nothing; counted with
//!   the Brain Cam's takes (`MB_COMMUNITY_TAKES_PER_DAY`) and inside the
//!   chat's daily dollar cap.
//! - MATRIOSHKA's own mint is refused: the brain doesn't judge its own coin.
//! - Stored (`community_checks`, migration 9005): each fresh check's result,
//!   its evidence and the credits it used.
//!
//! With `Accept: text/event-stream` the answer streams: a `step` event as
//! each part finishes (the coin, its holders, its pool, the rules, the
//! take), then `result` or `error`. Otherwise it is one JSON answer.

use std::convert::Infallible;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::Json;
use axum::http::StatusCode;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_perceive::solana::rpc::{RawResponse, parse_multiple_accounts};
use mb_perceive::solana::{meter::rpc_credits, read_u64, token_account_amount};
use mb_store::chat as db;
use mb_store::community as store;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use solana_address::Address;
use tokio::sync::mpsc;

use super::live::{self, LiveConfig, ReadError, Reader};
use super::{Community, mind, takes};
use crate::Service;
use crate::screen::{self, Fact, Facts};

pub const FORMAT: &str = "mb-coin-check/1";
/// pump.fun's bonding-curve program.
pub const PUMP_PROGRAM: &str = "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P";
pub const TOKEN_2022: &str = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb";
/// A check is reused this long (seconds).
pub const FRESH_S: i64 = 600;
/// Fresh checks one visitor may start in [`VISITOR_WINDOW`].
pub const PER_VISITOR: usize = 5;
pub const VISITOR_WINDOW: Duration = Duration::from_secs(600);
/// Signatures read for trades (the RPC's limit).
pub const TRADES_LIMIT: usize = 1000;
/// Tokens a standard pump.fun bonding curve sells before the coin
/// graduates (raw units, 6 decimals): its progress is the share sold.
pub const CURVE_TOKENS: u64 = 793_100_000_000_000;
/// Rules that read CoinGecko's facts, which a check doesn't.
const COINGECKO_RULES: &[&str] = &["honeypot", "gt_score", "lp_locked"];
/// Rules about a pool, for a coin the brain read no PumpSwap pool for.
const POOL_RULES: &[&str] = &["liquidity", "lp_burned", "canonical"];

const SYSTEM: &str = "You write the brain's short take on a Solana coin that a visitor asked it to check against its rules. \
Readers are casual traders. Write two or three short, plain sentences about what the figures show: what the brain's checks found, how much SOL is in its pool (or in its pump.fun bonding curve, if it hasn't graduated), how busy trading has been, and how concentrated the holders are. \
The checks are not a safety rating: never call the coin safe and never say it passed anything. \
Use only the figures you are given, written exactly as given; add no other numbers. \
Never give advice or opinions on what anyone should do, never predict what happens next, never mention a price, market cap, profit or gains, never name the coin or any ticker, and never use the words buy, sell or hold as advice. No hype, no emoji, no hashtags. \
Answer with JSON: take, the sentences.";

/// The check's state in the community feature: the reader (set when the
/// live watch starts), the visitors' recent fresh checks and the daily cap.
pub struct State {
    /// The chain reader for reads visitors and holders start.
    reader: OnceLock<Reader>,
    /// The chain reader for background extras.
    extras: OnceLock<Reader>,
    visitors: Mutex<super::relay::Visitors>,
    salt: [u8; 16],
    per_day: AtomicI64,
}

impl Default for State {
    fn default() -> Self {
        let per_day = std::env::var("MB_COMMUNITY_CHECKS_PER_DAY")
            .ok()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(300)
            .clamp(0, 100_000);
        State {
            reader: OnceLock::new(),
            extras: OnceLock::new(),
            visitors: Mutex::default(),
            salt: rand::random(),
            per_day: AtomicI64::new(per_day),
        }
    }
}

impl State {
    /// The live watch's hook: checks and the other features read through
    /// the same reader and daily credits, within their share of the day.
    pub fn set_reader(&self, r: Reader) {
        let _ = self.reader.set(r.for_visitors());
        let _ = self.extras.set(r.for_extras());
    }

    /// The chain reader for reads visitors and holders start (checks,
    /// facts, origins, my_bags, watchlists), once the live watch has
    /// started: within [`super::live::VISITOR_SHARE`] of the day's credits.
    pub fn reader(&self) -> Option<&Reader> {
        self.reader.get()
    }

    /// The chain reader for background extras (coin readings,
    /// participation, substance): within [`super::live::EXTRAS_SHARE`].
    pub fn extras(&self) -> Option<&Reader> {
        self.extras.get()
    }

    /// Tests: the daily cap.
    #[doc(hidden)]
    pub fn set_per_day(&self, n: i64) {
        self.per_day.store(n, Ordering::Relaxed);
    }

    fn visitor(&self, ip: &str) -> u64 {
        let mut h = Sha256::new();
        h.update(self.salt);
        h.update(ip.as_bytes());
        let d = h.finalize();
        u64::from_le_bytes(d[..8].try_into().unwrap_or_default())
    }

    /// Counts a fresh check for `ip`; `Err(when another is allowed)` when it
    /// has had [`PER_VISITOR`] in the window.
    pub fn allow(&self, ip: &str, now: Instant) -> Result<(), Duration> {
        let key = self.visitor(ip);
        self.visitors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .allow(key, now, VISITOR_WINDOW, PER_VISITOR)
    }
}

/// Why a check didn't happen.
#[derive(Debug)]
pub enum CheckError {
    BadMint,
    Own,
    NotFound,
    NotToken,
    Visitor {
        resets_at: DateTime<Utc>,
    },
    DayCap {
        resets_at: DateTime<Utc>,
    },
    Allowance {
        resets_at: DateTime<Utc>,
    },
    Off,
    Failed(anyhow::Error),
    /// The address was a PumpSwap pool: its coin's mint (checked instead).
    Pool(String),
}

impl CheckError {
    pub fn code(&self) -> &'static str {
        match self {
            CheckError::BadMint => "bad_mint",
            CheckError::Own => "own_coin",
            CheckError::NotFound => "not_found",
            CheckError::NotToken => "not_token",
            CheckError::Visitor { .. } => "visitor_limit",
            CheckError::DayCap { .. } => "daily_cap",
            CheckError::Allowance { .. } => "chain_allowance",
            CheckError::Off => "off",
            CheckError::Failed(_) | CheckError::Pool(_) => "unreachable",
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            CheckError::BadMint => StatusCode::BAD_REQUEST,
            CheckError::NotFound => StatusCode::NOT_FOUND,
            CheckError::Own | CheckError::NotToken => StatusCode::UNPROCESSABLE_ENTITY,
            CheckError::Visitor { .. } | CheckError::DayCap { .. } => StatusCode::TOO_MANY_REQUESTS,
            CheckError::Allowance { .. } | CheckError::Off => StatusCode::SERVICE_UNAVAILABLE,
            CheckError::Failed(_) | CheckError::Pool(_) => StatusCode::BAD_GATEWAY,
        }
    }

    pub fn words(&self) -> &'static str {
        match self {
            CheckError::BadMint => {
                "That doesn't look like a Solana address. Paste the coin's mint address: 32 to 44 letters and numbers."
            }
            CheckError::Own => {
                "The brain doesn't judge its own coin. MATRIOSHKA is the community's coin, so the brain leaves it out of everything it checks."
            }
            CheckError::NotFound => "Solana has no account at that address.",
            CheckError::NotToken => {
                "That address isn't a coin's mint. Paste the coin's mint address (on pump.fun it's the last part of the coin's page address)."
            }
            CheckError::Visitor { .. } => "You've run the most checks allowed in 10 minutes.",
            CheckError::DayCap { .. } => "The brain has run all of today's coin checks.",
            CheckError::Allowance { .. } => {
                "Today's Solana reading allowance is used up, so the brain can't check coins for now."
            }
            CheckError::Off => "Coin checks are off on this brain.",
            CheckError::Failed(_) | CheckError::Pool(_) => {
                "The brain couldn't read Solana just now. Try again in a minute."
            }
        }
    }

    pub fn body(&self) -> Value {
        let resets = match self {
            CheckError::Visitor { resets_at }
            | CheckError::DayCap { resets_at }
            | CheckError::Allowance { resets_at } => Some(resets_at.timestamp_millis()),
            _ => None,
        };
        json!({"format": FORMAT, "error": self.code(), "message": self.words(), "resets_at": resets})
    }
}

impl From<ReadError> for CheckError {
    fn from(e: ReadError) -> Self {
        match e {
            ReadError::Paused => CheckError::Allowance {
                resets_at: super::mind::next_utc_midnight(Utc::now()),
            },
            ReadError::Failed(e) => CheckError::Failed(e),
        }
    }
}

// ---- addresses ----

fn pda(seeds: &[&[u8]], program: &Address) -> String {
    Address::find_program_address(seeds, program).0.to_string()
}

/// pump.fun's canonical PumpSwap pool for `mint`: index 0, created by its
/// pool authority, against SOL.
pub fn canonical_pool(mint: &str) -> Option<String> {
    use mb_chain::pumpswap::ix;
    let m: Address = mint.parse().ok()?;
    let wsol: Address = live::WSOL.parse().ok()?;
    let creator = ix::pump_pool_authority(&m);
    Some(pda(
        &[
            b"pool",
            &0u16.to_le_bytes(),
            creator.as_ref(),
            m.as_ref(),
            wsol.as_ref(),
        ],
        &ix::PROGRAM_ID,
    ))
}

/// A PumpSwap pool's LP mint.
pub fn lp_mint(pool: &str) -> Option<String> {
    let p: Address = pool.parse().ok()?;
    Some(pda(
        &[b"pool_lp_mint", p.as_ref()],
        &mb_chain::pumpswap::ix::PROGRAM_ID,
    ))
}

/// The coin's pump.fun bonding curve.
pub fn bonding_curve(mint: &str) -> Option<String> {
    let m: Address = mint.parse().ok()?;
    Some(pda(
        &[b"bonding-curve", m.as_ref()],
        &mb_chain::pumpswap::ix::PUMP_PROGRAM_ID,
    ))
}

/// What a pump.fun bonding curve account holds (its first fields, stable
/// since launch): reserves in raw units and whether it has completed.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub virtual_token: u64,
    pub virtual_sol: u64,
    pub real_token: u64,
    pub real_sol: u64,
    pub supply: u64,
    pub complete: bool,
}

fn curve_discriminator() -> [u8; 8] {
    let d = Sha256::digest(b"account:BondingCurve");
    d[..8].try_into().unwrap_or_default()
}

pub fn decode_curve(data: &[u8]) -> Option<Curve> {
    if data.len() < 49 || data[..8] != curve_discriminator() {
        return None;
    }
    Some(Curve {
        virtual_token: read_u64(data, 8)?,
        virtual_sol: read_u64(data, 16)?,
        real_token: read_u64(data, 24)?,
        real_sol: read_u64(data, 32)?,
        supply: read_u64(data, 40)?,
        complete: data[48] != 0,
    })
}

/// The share of a standard curve's tokens sold (percent, one decimal).
pub fn curve_progress(c: &Curve) -> f64 {
    if c.complete {
        return 100.0;
    }
    let sold = CURVE_TOKENS.saturating_sub(c.real_token) as f64;
    ((sold / CURVE_TOKENS as f64) * 1000.0)
        .round()
        .clamp(0.0, 1000.0)
        / 10.0
}

// ---- the check ----

/// Everything read for one check.
#[derive(Debug, Default)]
struct Read {
    token_program: String,
    supply: u64,
    decimals: u8,
    mint_authority: bool,
    freeze_authority: bool,
    sell_blockers: Option<Vec<String>>,
    name: Option<String>,
    symbol: Option<String>,
    holders: Option<(f64, f64)>,
    pool: Option<String>,
    pool_sol: Option<f64>,
    lp_outstanding: Option<u64>,
    curve_addr: Option<String>,
    curve: Option<Curve>,
    trades: Option<(i64, bool)>,
    trades_h1: Option<i64>,
    oldest: Option<DateTime<Utc>>,
    graduated_at: Option<DateTime<Utc>>,
    sol_usd: Option<(f64, &'static str)>,
    evidence: Vec<Value>,
    credits: i64,
}

impl Read {
    fn kind(&self) -> &'static str {
        match (&self.pool, &self.curve) {
            (Some(_), _) => "pool",
            (None, Some(c)) if !c.complete => "curve",
            (None, Some(_)) => "left_curve",
            (None, None) => "other",
        }
    }

    /// Age in hours, and whether it is only a lower bound.
    fn age(&self, now: DateTime<Utc>) -> Option<(f64, bool)> {
        let h = |t: DateTime<Utc>| (now - t).num_seconds().max(0) as f64 / 3600.0;
        if let Some(g) = self.graduated_at {
            return Some((h(g), false));
        }
        let full = self.trades.is_some_and(|t| t.1);
        self.oldest.map(|t| (h(t), full))
    }

    fn reserve_usd(&self) -> Option<f64> {
        self.pool_sol
            .zip(self.sol_usd.map(|p| p.0))
            .map(|(s, u)| (2.0 * s * u).round())
    }
}

async fn call(
    svc: &Service,
    r: &Reader,
    x: &mut Read,
    method: &str,
    params: Value,
    what: &str,
    now: DateTime<Utc>,
) -> Result<RawResponse, ReadError> {
    let res = r.call(method, params.clone(), now).await?;
    x.credits += rpc_credits(method) as i64;
    if let Some(h) = live::keep(svc, method, &params, &res, now).await {
        x.evidence
            .push(json!({"hash": super::graduations::hex(&h), "what": what}));
    }
    Ok(res)
}

async fn step(tx: Option<&mpsc::Sender<Value>>, step: &str, state: &str, words: impl Into<String>) {
    if let Some(t) = tx {
        let _ = t
            .send(json!({"event": "step", "step": step, "state": state, "words": words.into()}))
            .await;
    }
}

/// A check of `asked` (a coin's mint, or a PumpSwap pool's address, which
/// stands for its coin) from `ip`, from the cache when fresh, else read now
/// (subject to the limits). `progress` gets a `step` event per part.
pub async fn check(
    svc: &Service,
    c: &Community,
    ip: &str,
    asked: &str,
    progress: Option<&mpsc::Sender<Value>>,
) -> Result<Value, CheckError> {
    let asked = asked.trim();
    if !super::is_address(asked) || asked.parse::<Address>().is_err() {
        return Err(CheckError::BadMint);
    }
    let pg = &svc.store.pg;
    // A pool the brain knows stands for its coin, for free.
    let known = store::pool_base_mint(pg, asked)
        .await
        .map_err(CheckError::Failed)?;
    let mut mint = known.unwrap_or_else(|| asked.to_string());
    let mut out = check_mint(svc, c, ip, &mint, progress, Charge::Count).await;
    if let Err(CheckError::Pool(m)) = &out {
        // The visitor's check and the day's attempt were already counted
        // for this address: its coin costs neither again.
        mint = m.clone();
        out = check_mint(svc, c, ip, &mint, progress, Charge::Counted).await;
    }
    let mut v = out?;
    if mint != asked {
        v["asked"] = json!(asked);
    }
    super::narratives_ui::attach::check(svc, &mut v).await;
    super::ownership::hooks::attach_check(svc, &mut v).await;
    Ok(v)
}

/// Whether a fresh check counts against the visitor's and the day's
/// limits, or was already counted (a pool's address read to find its coin).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Charge {
    Count,
    Counted,
}

async fn check_mint(
    svc: &Service,
    c: &Community,
    ip: &str,
    mint: &str,
    progress: Option<&mpsc::Sender<Value>>,
    charge: Charge,
) -> Result<Value, CheckError> {
    if mint == c.cfg.mint {
        return Err(CheckError::Own);
    }
    let pg = &svc.store.pg;
    let now = c.now();
    if let Some((at, mut v)) = store::recent_check(pg, mint, now - Span::seconds(FRESH_S))
        .await
        .map_err(CheckError::Failed)?
    {
        for s in ["coin", "holders", "pool", "rules", "take"] {
            step(progress, s, "done", "").await;
        }
        v["cached"] = json!(true);
        v["at"] = json!(at.timestamp_millis());
        return Ok(v);
    }
    let per_day = c.check.per_day.load(Ordering::Relaxed);
    let Some(reader) = c.check.reader.get() else {
        return Err(CheckError::Off);
    };
    if per_day <= 0 {
        return Err(CheckError::Off);
    }
    let day_cap = || CheckError::DayCap {
        resets_at: super::mind::next_utc_midnight(now),
    };
    if charge == Charge::Count {
        // At the cap already: refused before the visitor's own count.
        let today = now.date_naive();
        if store::check_attempts(pg, today)
            .await
            .map_err(CheckError::Failed)?
            >= per_day
        {
            return Err(day_cap());
        }
        if let Err(wait) = c.check.allow(ip, Instant::now()) {
            return Err(CheckError::Visitor {
                resets_at: now + Span::from_std(wait).unwrap_or(Span::minutes(10)),
            });
        }
        // Every fresh check counts, found or not, taken before Solana is read.
        if !store::take_check_attempt(pg, today, per_day)
            .await
            .map_err(CheckError::Failed)?
        {
            return Err(day_cap());
        }
    }
    fresh(svc, c, reader, mint, now, progress).await
}

/// The start of `now`'s UTC day.
fn day_start(now: DateTime<Utc>) -> DateTime<Utc> {
    now.date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc())
        .unwrap_or(now)
}

/// Reads and checks `mint` now, stores the check and returns it.
pub async fn fresh(
    svc: &Service,
    c: &Community,
    r: &Reader,
    mint: &str,
    now: DateTime<Utc>,
    progress: Option<&mpsc::Sender<Value>>,
) -> Result<Value, CheckError> {
    let pg = &svc.store.pg;
    let mut x = Read::default();

    // The coin: its mint.
    let mp = json!([mint, {"encoding": "jsonParsed", "commitment": "confirmed"}]);
    let m = call(svc, r, &mut x, "getAccountInfo", mp, "the coin's mint", now).await?;
    let value = &m.result["value"];
    if value.is_null() {
        return Err(CheckError::NotFound);
    }
    // A PumpSwap pool's address: check its coin instead (once).
    if value["owner"] == live::PUMPSWAP_PROGRAM
        && let Some(pp) = value["data"][0]
            .as_str()
            .and_then(|b| {
                use base64::Engine;
                base64::engine::general_purpose::STANDARD.decode(b).ok()
            })
            .and_then(|d| mb_perceive::solana::pumpswap::decode_pool(&d))
        && pp.quote_mint.to_string() == live::WSOL
        && pp.base_mint.to_string() != mint
    {
        return Err(CheckError::Pool(pp.base_mint.to_string()));
    }
    let is_mint = value["data"]["parsed"]["type"] == "mint";
    let Some(mf) = live::mint_facts(value).filter(|f| {
        is_mint && (f.token_program == live::TOKEN_PROGRAM || f.token_program == TOKEN_2022)
    }) else {
        return Err(CheckError::NotToken);
    };
    x.token_program = mf.token_program.clone();
    x.supply = mf.supply;
    x.decimals = mf.decimals;
    x.mint_authority = mf.mint_authority;
    x.freeze_authority = mf.freeze_authority;
    x.sell_blockers = mf.sell_blockers.clone();
    (x.name, x.symbol) = (mf.name.clone(), mf.symbol.clone());
    if x.name.is_none()
        && x.symbol.is_none()
        && x.token_program == live::TOKEN_PROGRAM
        && let Some(md) = live::metadata_account(mint)
    {
        let p = json!([md, {"encoding": "base64", "commitment": "confirmed"}]);
        match call(
            svc,
            r,
            &mut x,
            "getAccountInfo",
            p,
            "the coin's name (Metaplex)",
            now,
        )
        .await
        {
            Ok(a) => {
                let data = a.result["value"]["data"][0]
                    .as_str()
                    .and_then(|b| {
                        use base64::Engine;
                        base64::engine::general_purpose::STANDARD.decode(b).ok()
                    })
                    .unwrap_or_default();
                (x.name, x.symbol) = live::metaplex_names(&data);
            }
            Err(ReadError::Paused) => return Err(ReadError::Paused.into()),
            Err(ReadError::Failed(_)) => {}
        }
    }
    let label = x
        .symbol
        .as_deref()
        .map(|s| format!("${s}"))
        .unwrap_or_else(|| short(mint));
    step(progress, "coin", "done", format!("Read {label}'s mint")).await;

    // Its holders, the pool's vault and the curve's account left out.
    let pool = canonical_pool(mint);
    let curve_addr = bonding_curve(mint);
    let base_vault = pool
        .as_deref()
        .and_then(|p| live::ata(p, &x.token_program, mint));
    let quote_vault = pool
        .as_deref()
        .and_then(|p| live::ata(p, live::TOKEN_PROGRAM, live::WSOL));
    let curve_tokens = curve_addr
        .as_deref()
        .and_then(|cv| live::ata(cv, &x.token_program, mint));
    let lp = pool.as_deref().and_then(lp_mint);
    let hp = json!([mint, {"commitment": "confirmed"}]);
    match call(
        svc,
        r,
        &mut x,
        "getTokenLargestAccounts",
        hp,
        "the largest holders",
        now,
    )
    .await
    {
        Ok(l) => {
            let skip: Vec<&str> = [base_vault.as_deref(), curve_tokens.as_deref()]
                .into_iter()
                .flatten()
                .collect();
            x.holders = live::holder_shares(&l.result["value"], x.supply, &skip);
        }
        Err(ReadError::Paused) => return Err(ReadError::Paused.into()),
        Err(ReadError::Failed(e)) => {
            tracing::info!(mint, error = %e, "coin check: holders unread");
        }
    }
    step(
        progress,
        "holders",
        if x.holders.is_some() {
            "done"
        } else {
            "skipped"
        },
        match x.holders {
            Some((t, _)) => format!("The 10 largest wallets hold {t:.0}%"),
            None => "Its holders couldn't be read".into(),
        },
    )
    .await;

    // Its pool (or its bonding curve), in one read.
    let keys: Vec<String> = [&pool, &lp, &base_vault, &quote_vault, &curve_addr]
        .iter()
        .map(|k| (*k).clone().unwrap_or_else(|| live::WSOL.to_string()))
        .collect();
    let ap = json!([keys, {"encoding": "base64", "commitment": "confirmed"}]);
    let a = call(
        svc,
        r,
        &mut x,
        "getMultipleAccounts",
        ap,
        "the pool, its vaults and LP mint, and the bonding curve",
        now,
    )
    .await?;
    let (_, accts) = parse_multiple_accounts(&a.result);
    let acct = |i: usize| accts.get(i).cloned().flatten();
    if let (Some(addr), Some(pa)) = (&pool, acct(0))
        && pa.owner.to_string() == live::PUMPSWAP_PROGRAM
        && let Some(pp) = mb_perceive::solana::pumpswap::decode_pool(&pa.data)
        && pp.base_mint.to_string() == mint
        && pp.quote_mint.to_string() == live::WSOL
    {
        x.pool = Some(addr.clone());
        // The canonical pool's vaults and LP mint are the derived ones; if
        // a pool ever says otherwise, its balances aren't read.
        let derived = Some(pp.base_vault.to_string()) == base_vault
            && Some(pp.quote_vault.to_string()) == quote_vault
            && Some(pp.lp_mint.to_string()) == lp;
        if derived {
            x.pool_sol = acct(3)
                .and_then(|q| token_account_amount(&q.data))
                .map(live::sol);
            x.lp_outstanding = acct(1).and_then(|l| read_u64(&l.data, 36));
        }
        x.graduated_at = store::graduation(pg, addr)
            .await
            .map_err(CheckError::Failed)?
            .map(|g| g.graduated_at);
    }
    if let (Some(addr), Some(ca)) = (&curve_addr, acct(4))
        && ca.owner.to_string() == PUMP_PROGRAM
        && let Some(cv) = decode_curve(&ca.data)
    {
        x.curve_addr = Some(addr.clone());
        x.curve = Some(cv);
        super::facts::creators::from_curve(pg, mint, &ca.data, now).await;
    }
    let trade_at = match x.kind() {
        "pool" => x.pool.clone(),
        "curve" => x.curve_addr.clone(),
        _ => None,
    };
    if let Some(addr) = &trade_at {
        let sp = json!([addr, {"limit": TRADES_LIMIT, "commitment": "confirmed"}]);
        match call(
            svc,
            r,
            &mut x,
            "getSignaturesForAddress",
            sp,
            "the latest transactions",
            now,
        )
        .await
        {
            Ok(s) => {
                x.trades = Some(live::trades_in(&s.result, TRADES_LIMIT));
                let hour_ago = (now - Span::hours(1)).timestamp();
                let arr = s.result.as_array().cloned().unwrap_or_default();
                x.trades_h1 = Some(
                    arr.iter()
                        .filter(|s| {
                            s["err"].is_null()
                                && s["blockTime"].as_i64().is_some_and(|t| t > hour_ago)
                        })
                        .count() as i64,
                );
                x.oldest = arr
                    .iter()
                    .filter_map(|s| s["blockTime"].as_i64())
                    .min()
                    .and_then(|t| Utc.timestamp_opt(t, 0).single());
            }
            Err(ReadError::Paused) => return Err(ReadError::Paused.into()),
            Err(ReadError::Failed(e)) => {
                tracing::info!(mint, error = %e, "coin check: trades unread");
            }
        }
    }
    x.sol_usd = store::sol_usd(pg, now, Span::hours(2))
        .await
        .map_err(CheckError::Failed)?
        .map(|p| (p.0, p.2));
    step(progress, "pool", "done", pool_words(&x)).await;

    // The rules.
    let settings = crate::settings::load(pg)
        .await
        .map_err(CheckError::Failed)?;
    let facts = facts_of(&x, now);
    let (_, verdicts) = screen::evaluate(&settings.screen(), &facts).map_err(CheckError::Failed)?;
    let kind = x.kind();
    let rules = rule_views(&verdicts, kind);
    let verdict = verdict_of(&rules, &x);
    step(
        progress,
        "rules",
        "done",
        verdict["words"].as_str().unwrap_or(""),
    )
    .await;

    // What the brain already knows about the pool.
    let known = match &x.pool {
        Some(p) => mind::coin_card(svc, c, p, now)
            .await
            .map_err(|e| CheckError::Failed(anyhow::anyhow!("{e:?}")))?,
        None => None,
    };

    let mut result = json!({
        "format": FORMAT,
        "mint": mint,
        "at": now.timestamp_millis(),
        "cached": false,
        "coin": {
            "symbol": x.symbol, "name": x.name, "decimals": x.decimals,
            "supply": x.supply.to_string(),
            "token_program": if x.token_program == TOKEN_2022 { "token-2022" } else { "token" },
            "mint_authority": x.mint_authority, "freeze_authority": x.freeze_authority,
            "sell_blockers": x.sell_blockers,
        },
        "kind": kind,
        "pool": x.pool.as_ref().map(|p| json!({
            "address": p,
            "sol": x.pool_sol,
            "reserve_usd": x.reserve_usd(),
            "lp_outstanding": x.lp_outstanding.map(|v| v.to_string()),
        })),
        "curve": x.curve.as_ref().map(|cv| json!({
            "address": x.curve_addr,
            "sol": live::sol(cv.real_sol),
            "progress_pct": curve_progress(cv),
            "complete": cv.complete,
        })),
        "trades": x.trades.map(|(n, more)| json!({"count": n, "more": more, "last_hour": x.trades_h1})),
        "age": x.age(now).map(|(h, at_least)| json!({"hours": (h * 100.0).round() / 100.0, "at_least": at_least,
                                                    "graduated": x.graduated_at.is_some()})),
        "holders": x.holders.map(|(t10, t1)| json!({"top10_pct": t10, "top1_pct": t1})),
        "sol_usd": x.sol_usd.map(|(u, s)| json!({"usd": (u * 100.0).round() / 100.0, "source": s})),
        "verdict": verdict,
        "rules": rules,
        "known": known,
        "links": {
            "solscan": format!("https://solscan.io/token/{mint}"),
            "pumpfun": format!("https://pump.fun/coin/{mint}"),
            "dexscreener": format!("https://dexscreener.com/solana/{mint}"),
        },
        "credits": x.credits,
        "take": Value::Null,
    });

    // The brain's take.
    let (take, took) = take(svc, c, &result, now).await;
    result["take"] = take;
    step(
        progress,
        "take",
        if result["take"]["text"].is_string() {
            "done"
        } else {
            "skipped"
        },
        if result["take"]["text"].is_string() {
            "Wrote its take".to_string()
        } else {
            result["take"]["note"]
                .as_str()
                .unwrap_or("No take")
                .to_string()
        },
    )
    .await;

    store::insert_check(
        pg,
        mint,
        now,
        &result,
        &Value::Array(x.evidence.clone()),
        x.credits.min(i32::MAX as i64) as i32,
        took,
    )
    .await
    .map_err(CheckError::Failed)?;
    tracing::info!(mint, kind, credits = x.credits, state = %result["verdict"]["state"], "community: coin checked");
    Ok(result)
}

fn short(a: &str) -> String {
    if a.chars().count() <= 10 {
        return a.to_string();
    }
    let head: String = a.chars().take(4).collect();
    let tail: String = a.chars().skip(a.chars().count() - 4).collect();
    format!("{head}…{tail}")
}

fn pool_words(x: &Read) -> String {
    match x.kind() {
        "pool" => match x.pool_sol {
            Some(s) => format!("Read its PumpSwap pool: {} SOL", mind::sol_words(s)),
            None => "Found its PumpSwap pool".into(),
        },
        "curve" => format!(
            "Still on pump.fun's bonding curve, {}% of the way to graduating",
            x.curve.as_ref().map_or(0.0, curve_progress)
        ),
        "left_curve" => "It left pump.fun's curve, but not for a PumpSwap pool".into(),
        _ => "Not on pump.fun or PumpSwap".into(),
    }
}

fn fact(value: f64, evidence: Vec<Value>, note: impl Into<String>, missing: Option<&str>) -> Fact {
    Fact {
        value,
        evidence,
        note: note.into(),
        missing: missing.map(String::from),
    }
}

/// The screen's facts for a check, from what was read.
fn facts_of(x: &Read, now: DateTime<Utc>) -> Facts {
    let mut f = Facts::new();
    let ev = |what: &str| -> Vec<Value> {
        x.evidence
            .iter()
            .filter(|e| e["what"].as_str().is_some_and(|w| w.contains(what)))
            .map(|e| json!({"hash": e["hash"]}))
            .collect()
    };
    let flag = |b: bool| b as u8 as f64;
    let at = now.to_rfc3339();
    let mint_note = format!("the coin's mint on Solana, read {at}");
    f.insert(
        "mint_authority".into(),
        fact(flag(x.mint_authority), ev("mint"), &mint_note, None),
    );
    f.insert(
        "freeze_authority".into(),
        fact(flag(x.freeze_authority), ev("mint"), &mint_note, None),
    );
    for k in ["honeypot", "gt_score", "lp_locked_pct"] {
        f.insert(
            k.into(),
            fact(
                f64::NAN,
                vec![],
                "not read by a coin check (a CoinGecko fact)",
                None,
            ),
        );
    }
    let no_pool = match x.kind() {
        "curve" => Some("it's still on pump.fun's bonding curve, so it has no pool yet"),
        "left_curve" => {
            Some("its pool isn't pump.fun's PumpSwap pool, the only kind the brain reads")
        }
        "other" => Some("it isn't on pump.fun or PumpSwap, the only places the brain reads"),
        _ => None,
    };
    f.insert(
        "top10_ex_pool_pct".into(),
        match x.holders {
            Some((t, _)) => fact(t, ev("holders"), "the 10 largest token accounts' share of the supply, the pool's vault and the curve's account left out (Solana)", None),
            None => fact(f64::NAN, vec![], "the largest holders couldn't be read", Some("its holders couldn't be read")),
        },
    );
    let reserve = x.reserve_usd();
    f.insert(
        "reserve_usd".into(),
        match (no_pool, reserve) {
            (Some(why), _) => fact(f64::NAN, vec![], why, Some(why)),
            (None, Some(v)) => fact(
                v,
                ev("vaults"),
                format!(
                    "twice the pool's SOL (Solana) at the latest SOL price ({})",
                    x.sol_usd.map_or("unknown", |p| p.1)
                ),
                None,
            ),
            (None, None) => fact(
                f64::NAN,
                ev("vaults"),
                "the pool's SOL or the SOL price wasn't known",
                Some("the pool's size in dollars wasn't known (no SOL price yet)"),
            ),
        },
    );
    f.insert(
        "pool_age_h".into(),
        match x.age(now) {
            // Only a lower bound (all of its latest 1,000 transactions are
            // recent): enough to pass, never enough to fail, so a rule that
            // fails on it says it wasn't checked.
            Some((h, true)) => Fact {
                value: h,
                evidence: ev("transactions"),
                note: "at least as old as the earliest of its latest 1,000 transactions (Solana)"
                    .into(),
                missing: Some(format!(
                    "its latest 1,000 transactions all came in the last {}, so its age wasn't read",
                    mind::hours_words(h).trim_end_matches(" old")
                )),
            },
            Some((h, false)) => fact(
                h,
                ev("transactions"),
                if x.graduated_at.is_some() {
                    "when it graduated to PumpSwap, as the brain recorded it (Solana)"
                } else {
                    "since its first transaction (Solana)"
                },
                None,
            ),
            None => fact(
                f64::NAN,
                vec![],
                "no transactions to date it by",
                Some("its age wasn't known"),
            ),
        },
    );
    f.insert(
        "pumpswap".into(),
        fact(
            if x.pool.is_some() { 1.0 } else { 0.0 },
            vec![],
            "dex: pumpswap when its canonical pool exists",
            None,
        ),
    );
    f.insert(
        "lp_outstanding".into(),
        match (no_pool, x.lp_outstanding) {
            (Some(why), _) => fact(f64::NAN, vec![], why, Some(why)),
            (None, Some(v)) => fact(
                v as f64,
                ev("LP mint"),
                "the pool's LP mint supply in raw units (Solana)",
                None,
            ),
            (None, None) => fact(
                f64::NAN,
                vec![],
                "the LP mint wasn't read",
                Some("its LP tokens weren't read"),
            ),
        },
    );
    f.insert(
        "canonical".into(),
        match no_pool {
            Some(why) => fact(f64::NAN, vec![], why, Some(why)),
            None => fact(
                1.0,
                vec![],
                "pump.fun's own pool for the coin (its address comes from the coin's mint)",
                None,
            ),
        },
    );
    let blocked = match &x.sell_blockers {
        Some(a) if a.is_empty() => 0.0,
        Some(_) => 1.0,
        None => f64::NAN,
    };
    f.insert(
        "sell_blocked".into(),
        fact(
            blocked,
            ev("mint"),
            match &x.sell_blockers {
                Some(a) if a.is_empty() => "the mint has nothing that can block a sale".to_string(),
                Some(a) => format!("the mint can block or skim a sale: {}", a.join(", ")),
                None => "the mint couldn't be read".to_string(),
            },
            None,
        ),
    );
    f
}

/// The rules for the page: each rule's words, `pass`, `fail` or
/// `unchecked`, what it read and, failed or unchecked, why.
fn rule_views(verdicts: &[screen::Verdict], kind: &str) -> Vec<Value> {
    verdicts
        .iter()
        .map(|v| {
            let j = serde_json::to_value(v).unwrap_or(Value::Null);
            let name = v.rule.as_str();
            let reason = v.reason.as_deref().unwrap_or("");
            let (status, why) = if COINGECKO_RULES.contains(&name) {
                (
                    "unchecked",
                    Some("it uses CoinGecko's data, which a coin check doesn't read".to_string()),
                )
            } else if kind != "pool" && POOL_RULES.contains(&name) {
                let why = match kind {
                    "curve" => "it's still on pump.fun's bonding curve, so it has no pool yet",
                    "left_curve" => {
                        "its pool isn't pump.fun's PumpSwap pool, the only kind the brain reads"
                    }
                    _ => "it isn't on pump.fun or PumpSwap, the only places the brain reads",
                };
                ("unchecked", Some(why.to_string()))
            } else if v.pass {
                ("pass", None)
            } else if let Some(rest) = reason.strip_prefix("not checked: ") {
                ("unchecked", Some(rest.to_string()))
            } else {
                ("fail", Some(mind::failed_words(&j)))
            };
            json!({
                "rule": name,
                "label": mind::rule_label(name),
                "status": status,
                "read": mind::read_words(&j),
                "why": why,
            })
        })
        .collect()
}

/// The answer in a line: passes, ruled out (with the first reason),
/// couldn't check everything, or still on the bonding curve.
fn verdict_of(rules: &[Value], x: &Read) -> Value {
    let failed: Vec<&Value> = rules.iter().filter(|r| r["status"] == "fail").collect();
    let unchecked = rules
        .iter()
        .filter(|r| {
            r["status"] == "unchecked"
                && !COINGECKO_RULES.contains(&r["rule"].as_str().unwrap_or(""))
        })
        .count();
    let first = failed
        .first()
        .and_then(|r| r["why"].as_str())
        .map(String::from);
    let (state, words) = match x.kind() {
        "curve" => (
            "curve",
            format!(
                "Still on pump.fun's bonding curve, {}% of the way to graduating",
                x.curve.as_ref().map_or(0.0, curve_progress)
            ),
        ),
        _ if !failed.is_empty() => (
            "ruled_out",
            format!("Ruled out: {}", first.clone().unwrap_or_default()),
        ),
        // Never "passes" (TM-53): what ran, and that it isn't a rating.
        "pool" if unchecked == 0 => {
            let ran = rules.iter().filter(|r| r["status"] == "pass").count();
            (
                "passes",
                format!(
                    "{} ({})",
                    super::claims::none_failed_cap(ran, false),
                    super::claims::NOT_A_RATING
                ),
            )
        }
        _ => ("incomplete", "Couldn't check everything".to_string()),
    };
    json!({"state": state, "words": words, "failed": failed.len(), "first_failed": first,
           "unchecked": unchecked, "passed": rules.iter().filter(|r| r["status"] == "pass").count()})
}

/// The figures a take may use, from a check's result.
pub fn take_figures(r: &Value) -> Value {
    let v = &r["verdict"];
    let checks = match v["state"].as_str() {
        Some("passes") => format!(
            "{} ({})",
            super::claims::none_failed(v["passed"].as_u64().unwrap_or(0) as usize, false),
            super::claims::NOT_A_RATING
        ),
        Some("ruled_out") => format!(
            "ruled out: {}",
            v["first_failed"].as_str().unwrap_or("it failed a check")
        ),
        Some("curve") => "still on pump.fun's bonding curve, so the pool checks wait".into(),
        _ => "not everything could be checked".into(),
    };
    let mut out = json!({"brain's checks": checks});
    if let Some(s) = r["pool"]["sol"].as_f64() {
        out["SOL in the pool now"] = json!(mind::sol_words(s));
    }
    if let Some(s) = r["curve"]["sol"].as_f64()
        && r["kind"] == "curve"
    {
        out["SOL in the bonding curve"] = json!(mind::sol_words(s));
        if let Some(p) = r["curve"]["progress_pct"].as_f64() {
            out["share of the way to graduating"] = json!(format!("{p:.0}%"));
        }
    }
    if let Some(t) = r["trades"]["last_hour"].as_f64() {
        // A full page of transactions all from the last hour: a floor.
        let floor =
            r["trades"]["more"] == true && r["trades"]["count"].as_f64().is_some_and(|n| t >= n);
        out["trades in the last hour"] = json!(if floor {
            format!("at least {}", mind::thousands(t))
        } else {
            mind::thousands(t)
        });
    }
    if let Some(p) = r["holders"]["top10_pct"].as_f64() {
        out["share held by the 10 largest wallets"] = json!(format!("{p:.0}%"));
    }
    if let Some(p) = r["holders"]["top1_pct"].as_f64() {
        out["share held by the largest wallet"] = json!(format!("{p:.1}%"));
    }
    if let Some(h) = r["age"]["hours"].as_f64() {
        let words = mind::hours_words(h);
        let words = words.trim_end_matches(" old");
        let k = if r["age"]["graduated"] == true {
            "time since graduating"
        } else {
            "age"
        };
        out[k] = json!(if r["age"]["at_least"] == true {
            format!("at least {words}")
        } else {
            words.to_string()
        });
    }
    out
}

/// The take for a check: `{text}` when shown, else `{note}`; and whether
/// the model was asked (counted with the day's takes).
async fn take(svc: &Service, c: &Community, result: &Value, now: DateTime<Utc>) -> (Value, bool) {
    let note = |s: &str| json!({"text": null, "note": s});
    let cfg = LiveConfig::from_env();
    if cfg.takes_per_day <= 0 || !svc.chat.configured() {
        return (note("The brain's takes are off on this brain."), false);
    }
    let pg = &svc.store.pg;
    let day = day_start(now);
    let (brain_cam, checks) = match (
        store::takes_since(pg, day).await,
        store::checks_since(pg, day).await,
    ) {
        (Ok(a), Ok((_, b))) => (a, b),
        _ => return (note("The brain couldn't write a take just now."), false),
    };
    // Checks' takes are counted on their own, so anonymous checks never use
    // up the Brain Cam's.
    if checks >= cfg.check_takes_per_day || brain_cam + checks >= cfg.takes_per_day {
        return (note("The brain has written all of today's takes."), false);
    }
    match svc.chat_spend().await {
        Ok(s)
            if !s.cap_usd.is_nan() && s.today_usd < s.cap_usd * super::live::CHECK_TAKES_SHARE => {}
        _ => {
            return (
                note("Today's budget for the brain's writing is used up."),
                false,
            );
        }
    }
    let name = format!("checks:{}", now.date_naive());
    let conv = match store::cursor(pg, &name).await {
        Ok(Some(v)) if v.parse::<i64>().is_ok() => v.parse::<i64>().unwrap_or_default(),
        Ok(_) => {
            let made = db::create(
                pg,
                &format!("Coin checks' takes, {}", now.date_naive()),
                "read",
                takes::MODEL,
            )
            .await;
            match made {
                Ok(id) => {
                    let _ = store::set_cursor(pg, &name, &id.to_string()).await;
                    id
                }
                Err(_) => return (note("The brain couldn't write a take just now."), false),
            }
        }
        Err(_) => return (note("The brain couldn't write a take just now."), false),
    };
    let figs = take_figures(result);
    let body = takes::body(SYSTEM, &figs);
    // The most it can cost, held on the chat's budget until it is recorded.
    let hold = match super::spend::hold_chat(svc, &c.spend, takes::worst(&body)).await {
        Ok(Some(h)) => h,
        Ok(None) => {
            return (
                note("Today's budget for the brain's writing is used up."),
                false,
            );
        }
        Err(_) => return (note("The brain couldn't write a take just now."), false),
    };
    let Ok(call_id) = db::call_start(pg, conv, takes::MODEL).await else {
        return (note("The brain couldn't write a take just now."), false);
    };
    let reply = takes::call_with(svc, &body, call_id).await;
    drop(hold);
    match reply {
        Ok((text, _)) => match takes::held_back(&text, &figs) {
            None => (json!({"text": text.trim(), "note": null}), true),
            Some(why) => {
                tracing::info!(why, "coin check: take held back");
                (
                    note(
                        "The brain held its take back: it didn't pass the brain's own rules for what a take may say.",
                    ),
                    true,
                )
            }
        },
        Err(e) => {
            tracing::warn!(error = %e, "coin check: the take's model call failed");
            (note("The brain couldn't write a take just now."), true)
        }
    }
}

// ---- HTTP ----

/// The answer to `GET /api/community/check/{mint}`: streamed when the
/// client asks for `text/event-stream`, else one JSON answer.
pub async fn respond(
    svc: Service,
    c: Arc<Community>,
    ip: String,
    mint: String,
    stream: bool,
) -> Response {
    if !stream {
        return match check(&svc, &c, &ip, &mint, None).await {
            Ok(v) => no_store(Json(v).into_response()),
            Err(e) => error_response(&e),
        };
    }
    let (tx, rx) = mpsc::channel::<Value>(16);
    tokio::spawn(async move {
        let out = match check(&svc, &c, &ip, &mint, Some(&tx)).await {
            Ok(v) => json!({"event": "result", "result": v}),
            Err(e) => {
                if let CheckError::Failed(err) = &e {
                    tracing::warn!(error = %format!("{err:#}"), "coin check failed");
                }
                json!({"event": "error", "error": e.body(), "status": e.status().as_u16()})
            }
        };
        let _ = tx.send(out).await;
    });
    let s = futures_util::stream::unfold(rx, |mut rx| async move {
        let v = rx.recv().await?;
        let name = v["event"].as_str().unwrap_or("step").to_string();
        let mut data = match name.as_str() {
            "result" => v["result"].clone(),
            "error" => v["error"].clone(),
            _ => v,
        };
        super::names::scrub_json(&mut data);
        let ev = SseEvent::default()
            .event(name)
            .data(serde_json::to_string(&data).unwrap_or_default());
        Some((Ok::<_, Infallible>(ev), rx))
    });
    no_store(Sse::new(s).keep_alive(KeepAlive::default()).into_response())
}

pub fn error_response(e: &CheckError) -> Response {
    if let CheckError::Failed(err) = e {
        tracing::warn!(error = %format!("{err:#}"), "coin check failed");
    }
    no_store((e.status(), Json(e.body())).into_response())
}

fn no_store(mut r: Response) -> Response {
    r.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let path = format!(
            "{}/tests/fixtures/community/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn the_canonical_pool_and_its_lp_mint_come_from_the_mint() {
        let tx = fixture("graduation-tx.json")["result"].clone();
        let g = live::graduation_in(&tx).expect("a graduation");
        assert_eq!(
            canonical_pool(&g.base_mint).as_deref(),
            Some(g.pool.as_str())
        );
        assert_eq!(lp_mint(&g.pool).as_deref(), Some(g.lp_mint.as_str()));
    }

    #[test]
    fn a_visitor_gets_five_fresh_checks_in_ten_minutes() {
        let s = State::default();
        let t0 = Instant::now();
        for i in 0..PER_VISITOR {
            assert!(
                s.allow("1.2.3.4", t0 + Duration::from_secs(i as u64))
                    .is_ok()
            );
        }
        let wait = s
            .allow("1.2.3.4", t0 + Duration::from_secs(60))
            .unwrap_err();
        assert_eq!(wait, Duration::from_secs(540));
        assert!(
            s.allow("5.6.7.8", t0 + Duration::from_secs(60)).is_ok(),
            "another visitor"
        );
        assert!(
            s.allow("1.2.3.4", t0 + VISITOR_WINDOW).is_ok(),
            "the window moved on"
        );
    }

    #[test]
    fn progress_is_the_share_of_the_curve_sold() {
        let mut c = Curve {
            virtual_token: 0,
            virtual_sol: 0,
            real_token: CURVE_TOKENS,
            real_sol: 0,
            supply: 1_000_000_000_000_000,
            complete: false,
        };
        assert_eq!(curve_progress(&c), 0.0);
        c.real_token = CURVE_TOKENS / 4;
        assert_eq!(curve_progress(&c), 75.0);
        c.real_token = CURVE_TOKENS * 2;
        assert_eq!(
            curve_progress(&c),
            0.0,
            "a non-standard curve isn't negative"
        );
        c.complete = true;
        assert_eq!(curve_progress(&c), 100.0);
        assert!(decode_curve(&[0; 60]).is_none(), "not a curve account");
    }

    #[test]
    fn a_takes_figures_are_plain_words() {
        let r = json!({
            "kind": "pool",
            "verdict": {"state": "ruled_out", "first_failed": "less than $20k in the pool"},
            "pool": {"sol": 14.37}, "trades": {"last_hour": 1234}, "holders": {"top10_pct": 38.4, "top1_pct": 6.06},
            "age": {"hours": 0.4, "at_least": false, "graduated": true},
        });
        let f = take_figures(&r);
        assert_eq!(f["brain's checks"], "ruled out: less than $20k in the pool");
        assert_eq!(f["SOL in the pool now"], "14");
        assert_eq!(f["trades in the last hour"], "1,234");
        assert_eq!(f["share held by the 10 largest wallets"], "38%");
        assert_eq!(f["time since graduating"], "24 minutes");
        let good = "The brain ruled it out: less than $20k in the pool. Its pool holds 14 SOL after 1,234 trades in the last hour, and the 10 largest wallets hold 38%.";
        assert_eq!(takes::held_back(good, &f), None);
        assert!(takes::held_back("It has 15000 SOL.", &f).is_some());
    }
}
