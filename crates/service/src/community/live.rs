//! The Brain Cam's live chain watch: what the brain reads from Solana as it
//! happens, through the brain's Helius key (metered with the rest of its
//! Helius use) under a daily cap of its own (`community_chain_days`).
//!
//! - `graduations`: every coin pump.fun moves to PumpSwap, seconds after it
//!   happens; the brain's looks at each one 15 minutes, 1 hour and 6 hours
//!   later, its checks (the brain's screen rules, on facts read from the
//!   chain instead of CoinGecko), and those that pass moved in to the middle
//!   shell, where the attention pass can pick them for System 1.
//! - `moves`: SOL flowing in and out of the pools System 1 watches, and
//!   sharp drops, from their SOL vaults every few seconds.
//! - `takes`: a few sentences about a coin that passed, by a small model from
//!   a look's facts, shown only when every number in them is one of the facts
//!   and they give no advice.
//!
//! Settings (environment): `MB_COMMUNITY_GRAD_EVERY_S` (default 15; 0 turns
//! graduations off), `MB_COMMUNITY_WATCH_EVERY_S` (15; 0 off),
//! `MB_COMMUNITY_CHAIN_DAILY_CREDITS` (30000: Helius credits a UTC day for
//! all of it; at the cap it pauses until 00:00 UTC and the Brain Cam says
//! so), `MB_COMMUNITY_TAKES_PER_DAY` (200; 0 off; also within the chat's
//! daily dollar cap), `MB_COMMUNITY_CHECK_TAKES_PER_DAY` (100: the coin
//! checks' takes, counted apart and only while the chat has spent less than
//! [`CHECK_TAKES_SHARE`] of its day). Off without a Helius key.
//!
//! Chain credits are shared, but not equally: reads visitors and holders
//! start stop at [`VISITOR_SHARE`] of the day, background extras at
//! [`EXTRAS_SHARE`], so the graduation watch, its looks and moves always
//! have the rest.
//!
//! MATRIOSHKA's own pools are never read, shown or picked.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use mb_perceive::solana::meter::rpc_credits;
use mb_perceive::solana::rpc::{RawResponse, Rpc};
use mb_store::NewEvidence;
use mb_store::community as store;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::Service;

/// The account pump.fun's migration (`migrate`, `migrate_v2`) names in every
/// graduation: its signatures are the graduations, newest first.
pub const MIGRATION_ACCOUNT: &str = "39azUYFWPz3VHgKCf3VChUwbpURdCHRxjWVowf5jUJjg";
pub const PUMPSWAP_PROGRAM: &str = "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA";
pub const WSOL: &str = "So11111111111111111111111111111111111111112";
pub const TOKEN_PROGRAM: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
/// Metaplex's metadata program (classic mints keep their names there).
pub const METADATA_PROGRAM: &str = "metaqbxxUerdq28cj1RbAWkYQm3ybzjb6a8bt518x1s";

/// The live watch's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveConfig {
    pub grad_every: Duration,
    pub watch_every: Duration,
    pub daily_credits: i64,
    pub takes_per_day: i64,
    /// Coin checks' takes a UTC day, counted on their own so anonymous
    /// checks never use up the Brain Cam's (threat model TM-15).
    pub check_takes_per_day: i64,
}

impl LiveConfig {
    pub fn from_env() -> LiveConfig {
        let n = |k: &str, d: u64| {
            std::env::var(k)
                .ok()
                .and_then(|v| v.trim().parse::<u64>().ok())
                .unwrap_or(d)
        };
        LiveConfig {
            grad_every: Duration::from_secs(n("MB_COMMUNITY_GRAD_EVERY_S", 15)),
            watch_every: Duration::from_secs(n("MB_COMMUNITY_WATCH_EVERY_S", 15)),
            daily_credits: n("MB_COMMUNITY_CHAIN_DAILY_CREDITS", 30_000).min(1_000_000) as i64,
            takes_per_day: n("MB_COMMUNITY_TAKES_PER_DAY", 200).min(5_000) as i64,
            check_takes_per_day: n("MB_COMMUNITY_CHECK_TAKES_PER_DAY", 100).min(5_000) as i64,
        }
    }
}

/// Scripted answers for tests: per method, per first parameter (or for any).
#[derive(Default)]
pub struct Script {
    answers: Mutex<HashMap<String, Value>>,
    calls: Mutex<Vec<(String, Value)>>,
    delays: Mutex<HashMap<String, Duration>>,
    failing: Mutex<std::collections::HashSet<String>>,
}

impl Script {
    /// Answers `method` for `key` ("" for any) only after `wait` (a slow
    /// RPC, for tests of what waits for what).
    pub fn slow(&self, method: &str, key: &str, wait: Duration) {
        self.delays
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(format!("{method} {key}"), wait);
    }

    fn delay(&self, method: &str, params: &Value) -> Option<Duration> {
        let first = match &params[0] {
            Value::String(s) => s.clone(),
            v => v.to_string(),
        };
        let d = self.delays.lock().unwrap_or_else(|e| e.into_inner());
        d.get(&format!("{method} {first}"))
            .or_else(|| d.get(&format!("{method} ")))
            .copied()
    }

    /// `method` fails when its first parameter is `key` ("" for any), as a
    /// node that errors does, even where an answer is scripted.
    pub fn fail(&self, method: &str, key: &str) {
        self.failing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(format!("{method} {key}"));
    }

    /// `result` for `method` when its first parameter is `key` ("" for any).
    pub fn answer(&self, method: &str, key: &str, result: Value) {
        self.answers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(format!("{method} {key}"), result);
    }

    /// The params of every call of `method`, in order.
    pub fn calls(&self, method: &str) -> Vec<Value> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(m, _)| m == method)
            .map(|(_, p)| p.clone())
            .collect()
    }

    fn get(&self, method: &str, params: &Value) -> anyhow::Result<Value> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((method.to_string(), params.clone()));
        let first = match &params[0] {
            Value::String(s) => s.clone(),
            v => v.to_string(),
        };
        {
            let f = self.failing.lock().unwrap_or_else(|e| e.into_inner());
            if f.contains(&format!("{method} {first}")) || f.contains(&format!("{method} ")) {
                anyhow::bail!("{method}: the node answered with an error");
            }
        }
        let a = self.answers.lock().unwrap_or_else(|e| e.into_inner());
        let v = a
            .get(&format!("{method} {first}"))
            .or_else(|| a.get(&format!("{method} ")))
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("{method}: no scripted answer"))?;
        if method == "getTransaction"
            && let Some(e) = version_refusal(&v, &params[1])
        {
            anyhow::bail!("{method}: {e}");
        }
        if method != "getSignaturesForAddress" {
            return Ok(v);
        }
        // Newest first, as the RPC answers: only those after `before` and
        // newer than `until`.
        let sig = |s: &Value| s["signature"].as_str().map(String::from);
        let (until, before) = (params[1]["until"].as_str(), params[1]["before"].as_str());
        let mut out = vec![];
        let mut started = before.is_none();
        for s in v.as_array().into_iter().flatten() {
            if sig(s).as_deref() == until {
                break;
            }
            if started {
                out.push(s.clone());
            }
            if sig(s).as_deref() == before {
                started = true;
            }
        }
        Ok(Value::Array(out))
    }
}

/// The JSON-RPC error a node answers `getTransaction` with for a
/// transaction whose version is newer than the request's
/// `maxSupportedTransactionVersion` (`config`), or versioned when the
/// request names none, so the scripted reader refuses as mainnet does (the
/// real reader fails such a call). `None` when it would return it. The rule
/// and the words are `mb_types::tx_version_refusal`'s, shared with
/// `mb_fakes`' `FakeSolana`.
pub fn version_refusal(tx: &Value, config: &Value) -> Option<Value> {
    let (code, message) = mb_types::tx_version_refusal(
        tx["version"].as_u64(),
        config["maxSupportedTransactionVersion"].as_u64(),
    )?;
    Some(json!({"code": code, "message": message}))
}

#[derive(Clone)]
pub enum Source {
    Rpc(Rpc),
    Script(Arc<Script>),
}

/// Why a read didn't happen.
#[derive(Debug)]
pub enum ReadError {
    /// Today's credits are spent: wait for 00:00 UTC.
    Paused,
    Failed(anyhow::Error),
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReadError::Paused => write!(f, "today's Solana reading allowance is used up"),
            ReadError::Failed(e) => write!(f, "{e}"),
        }
    }
}

/// The share of the chat's daily dollar budget (`chat.daily_usd`) coin
/// checks' takes may be written within: the rest stays for the Brain Cam's
/// takes, ballot screening and the research run (threat model TM-15).
pub const CHECK_TAKES_SHARE: f64 = 0.5;

/// The share of the day's credits that reads visitors and holders start
/// (coin checks, trader facts, origins, my_bags, watchlists) may bring the
/// day's total to: past it they wait for 00:00 UTC, so the rest stays for
/// the graduation watch, its looks and moves (threat model TM-48).
pub const VISITOR_SHARE: f64 = 0.5;
/// The share background extras (coin readings, participation, substance)
/// may bring the day's total to.
pub const EXTRAS_SHARE: f64 = 0.7;

/// Reads from Solana, each call taken from the day's credits first.
#[derive(Clone)]
pub struct Reader {
    src: Source,
    pg: PgPool,
    /// The day's credits for every reader.
    pub cap: i64,
    /// The most this reader may bring the day's total to: the whole cap for
    /// the chain watch, less for visitors' reads and extras.
    ceiling: i64,
}

impl Reader {
    pub fn new(src: Source, pg: PgPool, cap: i64) -> Reader {
        Reader {
            src,
            pg,
            cap,
            ceiling: cap,
        }
    }

    /// The same reader for reads visitors and holders start: within
    /// [`VISITOR_SHARE`] of the day.
    pub fn for_visitors(&self) -> Reader {
        self.within(VISITOR_SHARE)
    }

    /// The same reader for background extras: within [`EXTRAS_SHARE`].
    pub fn for_extras(&self) -> Reader {
        self.within(EXTRAS_SHARE)
    }

    fn within(&self, share: f64) -> Reader {
        Reader {
            ceiling: ((self.cap as f64) * share).floor() as i64,
            ..self.clone()
        }
    }

    /// The most this reader may bring the day's total to.
    pub fn ceiling(&self) -> i64 {
        self.ceiling
    }

    pub async fn call(
        &self,
        method: &str,
        params: Value,
        now: DateTime<Utc>,
    ) -> Result<RawResponse, ReadError> {
        let credits = rpc_credits(method) as i64;
        match store::chain_spend(&self.pg, now.date_naive(), credits, self.ceiling).await {
            Ok(Some(_)) => {}
            Ok(None) => return Err(ReadError::Paused),
            Err(e) => return Err(ReadError::Failed(e)),
        }
        match &self.src {
            Source::Rpc(r) => r.call_raw(method, params).await.map_err(ReadError::Failed),
            Source::Script(s) => {
                if let Some(d) = s.delay(method, &params) {
                    tokio::time::sleep(d).await;
                }
                let result = s.get(method, &params).map_err(ReadError::Failed)?;
                let bytes =
                    serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 1, "result": result}))
                        .unwrap_or_default();
                Ok(RawResponse {
                    result,
                    bytes,
                    latency_ms: 0,
                })
            }
        }
    }
}

/// Stores a response as evidence; its hash, or `None` if it couldn't be kept.
pub async fn keep(
    svc: &Service,
    endpoint: &str,
    params: &Value,
    r: &RawResponse,
    at: DateTime<Utc>,
) -> Option<Vec<u8>> {
    keep_as(svc, endpoint, json!({ "params": params }), r, at).await
}

/// [`keep`], left out of the public list of recent evidence
/// (`GET /api/evidence`; served by its hash only): reads that would show
/// what holders watch (threat model TM-66).
pub async fn keep_private(
    svc: &Service,
    endpoint: &str,
    params: &Value,
    r: &RawResponse,
    at: DateTime<Utc>,
) -> Option<Vec<u8>> {
    keep_as(
        svc,
        endpoint,
        json!({ "params": params, "private": true }),
        r,
        at,
    )
    .await
}

async fn keep_as(
    svc: &Service,
    endpoint: &str,
    params: Value,
    r: &RawResponse,
    at: DateTime<Utc>,
) -> Option<Vec<u8>> {
    svc.store
        .evidence
        .put(NewEvidence {
            source: "solana_rpc",
            endpoint,
            params,
            status: 200,
            fetched_at: at,
            latency_ms: Some(r.latency_ms as i32),
            items: 1,
            bytes: &r.bytes,
        })
        .await
        .ok()
        .map(|h| h.to_vec())
}

// ---- reading the chain's answers ----

/// What PumpSwap's `CreatePoolEvent` says (pump_amm IDL, Dec 2026).
#[derive(Clone, Debug, PartialEq)]
pub struct CreatePool {
    pub timestamp: i64,
    pub creator: String,
    pub base_mint: String,
    pub quote_mint: String,
    pub base_decimals: u8,
    pub quote_decimals: u8,
    pub pool_base: u64,
    pub pool_quote: u64,
    pub pool: String,
    pub lp_mint: String,
    pub coin_creator: String,
}

const EVENT_TAG: [u8; 8] = [0xe4, 0x45, 0xa5, 0x2e, 0x51, 0xcb, 0x9a, 0x1d];
const CREATE_POOL_EVENT: [u8; 8] = [177, 49, 12, 210, 160, 118, 167, 116];

fn key_at(d: &[u8], o: usize) -> Option<String> {
    Some(bs58::encode(d.get(o..o + 32)?).into_string())
}

fn u64_at(d: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?))
}

/// Decodes an Anchor self-CPI event's data as a `CreatePoolEvent`.
pub fn decode_create_pool(data: &[u8]) -> Option<CreatePool> {
    if data.get(..8)? != EVENT_TAG || data.get(8..16)? != CREATE_POOL_EVENT {
        return None;
    }
    let e = data.get(16..)?;
    if e.len() < 325 {
        return None;
    }
    Some(CreatePool {
        timestamp: i64::from_le_bytes(e.get(0..8)?.try_into().ok()?),
        creator: key_at(e, 10)?,
        base_mint: key_at(e, 42)?,
        quote_mint: key_at(e, 74)?,
        base_decimals: *e.get(106)?,
        quote_decimals: *e.get(107)?,
        pool_base: u64_at(e, 124)?,
        pool_quote: u64_at(e, 132)?,
        pool: key_at(e, 165)?,
        lp_mint: key_at(e, 197)?,
        coin_creator: key_at(e, 293)?,
    })
}

/// A transaction's account keys in index order: the message's, then the
/// lookup tables' writable and read-only ones.
pub fn account_keys(tx: &Value) -> Vec<String> {
    let mut keys: Vec<String> = tx["transaction"]["message"]["accountKeys"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|k| k.as_str().or_else(|| k["pubkey"].as_str()))
        .map(String::from)
        .collect();
    for part in ["writable", "readonly"] {
        keys.extend(
            tx["meta"]["loadedAddresses"][part]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|k| k.as_str().map(String::from)),
        );
    }
    keys
}

/// The canonical pool a migration transaction created: PumpSwap's event,
/// from PumpSwap itself, for a coin against SOL whose pool creator is
/// pump.fun's pool authority for that coin. `None` for anything else (a
/// failed or empty migration, another pool).
pub fn graduation_in(tx: &Value) -> Option<CreatePool> {
    if !tx["meta"]["err"].is_null() {
        return None;
    }
    let keys = account_keys(tx);
    for group in tx["meta"]["innerInstructions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        for ix in group["instructions"].as_array().into_iter().flatten() {
            let program = ix["programIdIndex"]
                .as_u64()
                .and_then(|i| keys.get(i as usize));
            if program.map(String::as_str) != Some(PUMPSWAP_PROGRAM) {
                continue;
            }
            let Some(data) = ix["data"]
                .as_str()
                .and_then(|d| bs58::decode(d).into_vec().ok())
            else {
                continue;
            };
            if let Some(c) = decode_create_pool(&data)
                && c.quote_mint == WSOL
                && canonical(&c)
            {
                return Some(c);
            }
        }
    }
    None
}

/// Whether the pool's creator is pump.fun's pool authority for its coin.
pub fn canonical(c: &CreatePool) -> bool {
    let Ok(mint) = c.base_mint.parse() else {
        return false;
    };
    mb_chain::pumpswap::ix::pump_pool_authority(&mint).to_string() == c.creator
}

/// A token account of `owner` for `mint` under `token_program`.
pub fn ata(owner: &str, token_program: &str, mint: &str) -> Option<String> {
    let (o, p, m) = (
        owner.parse().ok()?,
        token_program.parse().ok()?,
        mint.parse().ok()?,
    );
    Some(mb_chain::pumpswap::ix::ata(&o, &p, &m).to_string())
}

/// Metaplex's metadata account for a classic mint.
pub fn metadata_account(mint: &str) -> Option<String> {
    let program: solana_address::Address = METADATA_PROGRAM.parse().ok()?;
    let m: solana_address::Address = mint.parse().ok()?;
    let (a, _) = solana_address::Address::find_program_address(
        &[b"metadata", program.as_ref(), m.as_ref()],
        &program,
    );
    Some(a.to_string())
}

/// What a mint account (getAccountInfo, jsonParsed `value`) says.
#[derive(Clone, Debug, PartialEq)]
pub struct MintFacts {
    pub token_program: String,
    pub decimals: u8,
    pub supply: u64,
    pub mint_authority: bool,
    pub freeze_authority: bool,
    /// From Token-2022's metadata extension, cleaned.
    pub name: Option<String>,
    pub symbol: Option<String>,
    /// What can stop a sale (`screen::sell_blockers`); `None`: unreadable.
    pub sell_blockers: Option<Vec<String>>,
}

pub fn mint_facts(value: &Value) -> Option<MintFacts> {
    let info = &value["data"]["parsed"]["info"];
    let token_program = value["owner"].as_str()?.to_string();
    let decimals = info["decimals"].as_u64()? as u8;
    let supply = info["supply"].as_str()?.parse().ok()?;
    let meta = info["extensions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|x| x["extension"] == "tokenMetadata")
        .map(|x| &x["state"]);
    Some(MintFacts {
        token_program,
        decimals,
        supply,
        mint_authority: !info["mintAuthority"].is_null(),
        freeze_authority: !info["freezeAuthority"].is_null(),
        name: meta.and_then(|m| clean(m["name"].as_str()?, 40)),
        symbol: meta.and_then(|m| clean(m["symbol"].as_str()?, 16)),
        sell_blockers: crate::screen::sell_blockers(value),
    })
}

/// Name and symbol from a Metaplex metadata account (base64 data): key(1)
/// update_authority(32) mint(32) name(u32 + bytes) symbol(u32 + bytes).
pub fn metaplex_names(data: &[u8]) -> (Option<String>, Option<String>) {
    let s = |o: usize| -> Option<(String, usize)> {
        let n = u32::from_le_bytes(data.get(o..o + 4)?.try_into().ok()?) as usize;
        let b = data.get(o + 4..o + 4 + n.min(200))?;
        Some((String::from_utf8_lossy(b).into_owned(), o + 4 + n))
    };
    let Some((name, next)) = s(65) else {
        return (None, None);
    };
    let symbol = s(next).and_then(|(x, _)| clean(&x, 16));
    (clean(&name, 40), symbol)
}

/// Text from the chain made safe to show: control and NUL characters out,
/// whitespace collapsed, " / " (the pool name's separator) and `$` taken
/// out, at most `max` characters. `None` when nothing is left.
pub fn clean(s: &str, max: usize) -> Option<String> {
    let s: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let s = s.replace(" / ", " ").replace('$', "");
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s: String = s.chars().take(max).collect();
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// The top-10 and top holder's shares of `supply` (percent) from
/// getTokenLargestAccounts' `value`, the accounts in `skip` (the pool's
/// vault) left out. `None` when the list or the supply is unusable.
pub fn holder_shares(largest: &Value, supply: u64, skip: &[&str]) -> Option<(f64, f64)> {
    let arr = largest.as_array()?;
    if supply == 0 || arr.is_empty() {
        return None;
    }
    let mut amounts: Vec<u64> = arr
        .iter()
        .filter(|a| !skip.contains(&a["address"].as_str().unwrap_or("")))
        .filter_map(|a| a["amount"].as_str()?.parse().ok())
        .collect();
    amounts.sort_unstable_by(|a, b| b.cmp(a));
    let top10: u64 = amounts.iter().take(10).sum();
    let top1 = amounts.first().copied().unwrap_or(0);
    let pct = |x: u64| (x as f64 / supply as f64 * 1000.0).round() / 10.0;
    Some((pct(top10), pct(top1)))
}

/// Near-identical accounts that make a split supply: at least this many...
pub const SPLIT_MIN_ACCOUNTS: usize = 10;
/// ...whose balances are within this share of each other (0.1%).
pub const SPLIT_TOLERANCE: f64 = 0.001;
/// getTokenLargestAccounts lists at most this many accounts.
pub const LARGEST_LISTED: usize = 20;

/// The coin's supply split into many accounts holding the same amount: how
/// many such accounts there are (estimated) and their share of the supply.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Split {
    /// About how many accounts hold that amount.
    pub accounts: i64,
    /// Their estimated share of the supply (percent, one decimal).
    pub pct: f64,
    /// One account's share of the supply (percent, four decimals).
    pub each_pct: f64,
    /// How many of them the largest-accounts list showed.
    pub listed: usize,
}

/// The split-supply pattern in a getTokenLargestAccounts `value` (the
/// "holder-check blind spot", 2026-12-19): the largest accounts, `skip` (the
/// pool's vault) left out, include at least [`SPLIT_MIN_ACCOUNTS`] holding
/// the same amount (within [`SPLIT_TOLERANCE`]). The list shows only 20, so
/// the top holder looks tiny while the supply sits in thousands of copies.
///
/// When the copies run to the end of a full list (anything not listed holds
/// no more than they do), the rest of the supply, after the pool's vault and
/// the other listed accounts, is taken to be in copies too: about (supply −
/// vault − other listed) ÷ one copy's balance accounts. Otherwise (a short
/// list, zero balances listed, or smaller accounts after the copies) only
/// the copies listed are counted. `None`: no such group, or no supply.
pub fn split_supply(largest: &Value, supply: u64, skip: &[&str]) -> Option<Split> {
    let arr = largest.as_array()?;
    if supply == 0 || arr.is_empty() {
        return None;
    }
    let mut amounts: Vec<u64> = arr
        .iter()
        .filter(|a| !skip.contains(&a["address"].as_str().unwrap_or("")))
        .filter_map(|a| a["amount"].as_str()?.parse().ok())
        .collect();
    amounts.sort_unstable_by(|a, b| b.cmp(a));
    let skipped: u64 = arr
        .iter()
        .filter(|a| skip.contains(&a["address"].as_str().unwrap_or("")))
        .filter_map(|a| a["amount"].as_str()?.parse::<u64>().ok())
        .sum();
    // The longest run of near-identical non-zero balances (sorted, so a run
    // is contiguous); the larger balance wins a tie.
    let (mut best, mut at) = (0usize, 0usize);
    for i in 0..amounts.len() {
        if amounts[i] == 0 {
            break;
        }
        let top = amounts[i] as f64;
        let n = amounts[i..]
            .iter()
            .take_while(|&&x| x > 0 && top - x as f64 <= top * SPLIT_TOLERANCE)
            .count();
        if n > best {
            (best, at) = (n, i);
        }
    }
    if best < SPLIT_MIN_ACCOUNTS {
        return None;
    }
    let group = &amounts[at..at + best];
    let each = group[best / 2];
    let listed_sum: u64 = group.iter().sum();
    let others: u64 = amounts[..at].iter().sum::<u64>() + amounts[at + best..].iter().sum::<u64>();
    let full = arr.len() >= LARGEST_LISTED;
    let to_end = at + best == amounts.len();
    let (accounts, held) = if full && to_end {
        let rest = supply.saturating_sub(skipped).saturating_sub(others);
        let n = ((rest as f64 / each as f64).round() as i64).max(best as i64);
        (n, rest.max(listed_sum))
    } else {
        (best as i64, listed_sum)
    };
    let pct = |x: u64, d: f64| ((x as f64 / supply as f64 * 100.0) * d).round() / d;
    Some(Split {
        accounts,
        pct: pct(held, 10.0).min(100.0),
        each_pct: pct(each, 10_000.0),
        listed: best,
    })
}

/// Successful transactions in a getSignaturesForAddress answer, and
/// whether the answer was full (so there may be more).
pub fn trades_in(sigs: &Value, limit: usize) -> (i64, bool) {
    let arr = sigs.as_array().map(Vec::as_slice).unwrap_or(&[]);
    let ok = arr.iter().filter(|s| s["err"].is_null()).count() as i64;
    (ok, arr.len() >= limit)
}

/// The SOL in a pool from its vault's raw amount (WSOL has 9 decimals).
pub fn sol(raw: u64) -> f64 {
    raw as f64 / 1e9
}

static RUNNING: AtomicBool = AtomicBool::new(false);

/// Whether the live watch runs in this process (the Brain Cam says so).
pub fn running() -> bool {
    RUNNING.load(Ordering::Relaxed)
}

/// The brain's hook: starts the live watch when the feature is on and a
/// Helius RPC is given.
pub fn start(
    svc: &Service,
    c: &Arc<super::Community>,
    rpc: Option<Rpc>,
    ws: Option<String>,
    meter: Option<Arc<mb_perceive::solana::meter::UsageMeter>>,
) {
    let cfg = LiveConfig::from_env();
    let Some(rpc) = rpc else {
        tracing::info!("community live watch off: no Helius key");
        return;
    };
    let reader = Reader::new(Source::Rpc(rpc), svc.store.pg.clone(), cfg.daily_credits);
    c.check.set_reader(reader.clone());
    tracing::info!(
        grad_every_s = cfg.grad_every.as_secs(),
        watch_every_s = cfg.watch_every.as_secs(),
        daily_credits = cfg.daily_credits,
        takes_per_day = cfg.takes_per_day,
        "community live watch on"
    );
    RUNNING.store(
        !cfg.grad_every.is_zero() || !cfg.watch_every.is_zero(),
        Ordering::Relaxed,
    );
    super::graduations::start(svc, c, &reader, &cfg);
    super::moves::start(svc, c, &reader, &cfg);
    super::wallets::job::start(svc, c, &reader, meter.clone());
    let ws = ws.filter(|_| !cfg.grad_every.is_zero());
    super::fast::start(svc, c, &reader, ws, meter);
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
    fn a_real_graduation_reads_as_one() {
        let tx = fixture("graduation-tx.json")["result"].clone();
        let g = graduation_in(&tx).expect("a graduation");
        assert_eq!(g.pool, "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu");
        assert_eq!(g.base_mint, "8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD");
        assert_eq!(g.quote_mint, WSOL);
        assert_eq!((g.base_decimals, g.quote_decimals), (6, 9));
        assert_eq!(g.pool_quote, 85_108_295_252);
        assert!(canonical(&g));
        // The pool's vaults, derived, are accounts the transaction touched.
        let keys = account_keys(&tx);
        let base = ata(
            &g.pool,
            "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb",
            &g.base_mint,
        )
        .unwrap();
        let quote = ata(&g.pool, TOKEN_PROGRAM, WSOL).unwrap();
        assert!(keys.contains(&base), "base vault {base}");
        assert!(keys.contains(&quote), "quote vault {quote}");
    }

    #[test]
    fn failed_or_foreign_transactions_are_not_graduations() {
        let mut tx = fixture("graduation-tx.json")["result"].clone();
        tx["meta"]["err"] = json!({"InstructionError": [0, "Custom"]});
        assert_eq!(graduation_in(&tx), None);
        let mut tx = fixture("graduation-tx.json")["result"].clone();
        // The event attributed to another program doesn't count.
        let keys = account_keys(&tx);
        let other = keys.iter().position(|k| k == WSOL).unwrap();
        for g in tx["meta"]["innerInstructions"].as_array_mut().unwrap() {
            for ix in g["instructions"].as_array_mut().unwrap() {
                if keys
                    .get(ix["programIdIndex"].as_u64().unwrap() as usize)
                    .map(String::as_str)
                    == Some(PUMPSWAP_PROGRAM)
                {
                    ix["programIdIndex"] = json!(other);
                }
            }
        }
        assert_eq!(graduation_in(&tx), None);
        // A pool not created by pump.fun's authority isn't canonical.
        let mut g = graduation_in(&fixture("graduation-tx.json")["result"]).unwrap();
        g.creator = WSOL.into();
        assert!(!canonical(&g));
    }

    #[test]
    fn a_mint_read_gives_names_authorities_and_sale_blockers() {
        let v = fixture("graduation-mint.json")["result"]["value"].clone();
        let m = mint_facts(&v).unwrap();
        assert_eq!(
            m.token_program,
            "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb"
        );
        assert_eq!(m.decimals, 6);
        assert_eq!(m.supply, 970_385_779_389_486);
        assert!(!m.mint_authority && !m.freeze_authority);
        assert_eq!(m.name.as_deref(), Some("TikTok | Official Team"));
        assert_eq!(m.symbol.as_deref(), Some("TikTok US"));
        assert_eq!(m.sell_blockers, Some(vec![]));
        let mut live = v.clone();
        live["data"]["parsed"]["info"]["mintAuthority"] =
            json!("So11111111111111111111111111111111111111112");
        assert!(mint_facts(&live).unwrap().mint_authority);
    }

    #[test]
    fn chain_text_is_cleaned() {
        assert_eq!(
            clean("  $ROCK\u{0} / SOL\n", 16).as_deref(),
            Some("ROCK SOL")
        );
        assert_eq!(clean("\u{7}\u{0}", 16), None);
        assert_eq!(clean("abcdefghijklmnopqrst", 5).as_deref(), Some("abcde"));
    }

    #[test]
    fn metaplex_names_read_from_the_account() {
        let mut d = vec![4u8];
        d.extend([1u8; 64]);
        let push = |d: &mut Vec<u8>, s: &[u8]| {
            d.extend((s.len() as u32).to_le_bytes());
            d.extend(s);
        };
        let mut name = b"Rock Coin".to_vec();
        name.resize(32, 0);
        push(&mut d, &name);
        push(&mut d, b"ROCK\0\0\0\0\0\0");
        assert_eq!(
            metaplex_names(&d),
            (Some("Rock Coin".into()), Some("ROCK".into()))
        );
        assert_eq!(metaplex_names(&[0; 10]), (None, None));
        assert!(metadata_account("8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD").is_some());
    }

    #[test]
    fn holder_shares_leave_the_pool_out() {
        let largest = json!([
            {"address": "vault", "amount": "500"},
            {"address": "a", "amount": "100"},
            {"address": "b", "amount": "50"},
        ]);
        assert_eq!(
            holder_shares(&largest, 1000, &["vault"]),
            Some((15.0, 10.0))
        );
        assert_eq!(holder_shares(&json!([]), 1000, &[]), None);
        assert_eq!(holder_shares(&largest, 0, &[]), None);
    }

    /// A look's largest holders and its mint's supply, from the real
    /// answers of 19 Dec 2026 (pools 51BDEh…, 2X6Eqg… and 3cEeny…).
    fn look_fixture(pool: &str, stage: &str) -> (Value, u64, String) {
        let holders =
            fixture(&format!("viral-{pool}-{stage}-holders.json"))["result"]["value"].clone();
        let vaults = fixture(&format!("viral-{pool}-{stage}-vaults.json"))["result"].clone();
        let (_, accts) = mb_perceive::solana::rpc::parse_multiple_accounts(&vaults);
        let supply = accts[2]
            .as_ref()
            .and_then(|a| mb_perceive::solana::read_u64(&a.data, 36))
            .unwrap();
        // The pool's base vault is the first key read.
        let what = fixture(&format!("viral-{pool}-{stage}-vaults.json"))["what"]
            .as_str()
            .unwrap()
            .to_string();
        let vault = what
            .split("[[\"")
            .nth(1)
            .and_then(|s| s.split('"').next())
            .unwrap()
            .to_string();
        (holders, supply, vault)
    }

    #[test]
    fn a_supply_split_into_two_thousand_copies_is_seen() {
        // USQR's pool 51BDEh… at 15 minutes: 19 accounts of 498,261.136834
        // tokens each, beside the pool's vault. Top holder 0.0%, yet about
        // 2,000 copies held 99.7% of the coin.
        let (h, supply, vault) = look_fixture("51BDEh", "15m");
        assert_eq!(supply, 999_987_973_680_689);
        assert_eq!(holder_shares(&h, supply, &[&vault]), Some((0.5, 0.0)));
        let s = split_supply(&h, supply, &[&vault]).expect("split");
        assert_eq!(s.accounts, 2000);
        assert_eq!(s.pct, 99.7);
        assert_eq!(s.each_pct, 0.0498);
        assert_eq!(s.listed, 19);
        // 2X6Eqg… showed one account with 99.7% at 15 minutes and an hour:
        // not a split; by six hours it was split the same way.
        for stage in ["15m", "1h"] {
            let (h, supply, vault) = look_fixture("2X6Eqg", stage);
            assert_eq!(holder_shares(&h, supply, &[&vault]).unwrap().1, 99.7);
            assert_eq!(split_supply(&h, supply, &[&vault]), None, "{stage}");
        }
        let (h, supply, vault) = look_fixture("2X6Eqg", "6h");
        let s = split_supply(&h, supply, &[&vault]).expect("split at 6h");
        assert_eq!((s.accounts, s.pct), (2000, 99.7));
        // After the copies were sold back in (51BDEh… at an hour), and a coin
        // whose top holder simply holds 79.9% (3cEeny…): no split.
        for (pool, stage) in [
            ("51BDEh", "1h"),
            ("51BDEh", "6h"),
            ("3cEeny", "15m"),
            ("3cEeny", "1h"),
            ("3cEeny", "6h"),
        ] {
            let (h, supply, vault) = look_fixture(pool, stage);
            assert_eq!(split_supply(&h, supply, &[&vault]), None, "{pool} {stage}");
        }
        let (h, supply, vault) = look_fixture("3cEeny", "15m");
        assert_eq!(holder_shares(&h, supply, &[&vault]).unwrap().1, 79.9);
    }

    #[test]
    fn a_split_counts_only_what_it_can_see_unless_the_copies_fill_the_list() {
        let acct = |a: &str, n: u64| json!({"address": a, "amount": n.to_string()});
        // 12 copies, then smaller accounts: only the 12 listed are counted.
        let mut l: Vec<Value> = (0..12).map(|i| acct(&format!("c{i}"), 1_000)).collect();
        l.extend((0..8).map(|i| acct(&format!("s{i}"), 10 + i)));
        let s = split_supply(&json!(l), 100_000, &[]).unwrap();
        assert_eq!((s.accounts, s.pct, s.listed), (12, 12.0, 12));
        // Nine copies are too few; zero balances never count as copies.
        let l: Vec<Value> = (0..9)
            .map(|i| acct(&format!("c{i}"), 1_000))
            .chain((0..11).map(|i| acct(&format!("z{i}"), 0)))
            .collect();
        assert_eq!(split_supply(&json!(l), 100_000, &[]), None);
        // Copies to the end of a full list: the rest of the supply.
        let mut l = vec![acct("vault", 40_000), acct("big", 10_000)];
        l.extend((0..18).map(|i| acct(&format!("c{i}"), 1_000 + i % 2)));
        let s = split_supply(&json!(l), 100_000, &["vault"]).unwrap();
        assert_eq!((s.accounts, s.pct), (50, 50.0));
        assert_eq!(split_supply(&json!([]), 100, &[]), None);
        assert_eq!(split_supply(&json!(l), 0, &[]), None);
    }

    #[test]
    fn trades_count_successes_and_say_when_full() {
        let sigs = json!([{"err": null}, {"err": {"x": 1}}, {"err": null}]);
        assert_eq!(trades_in(&sigs, 3), (2, true));
        assert_eq!(trades_in(&sigs, 1000), (2, false));
    }
}
