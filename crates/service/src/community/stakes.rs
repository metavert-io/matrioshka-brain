//! Streamflow's stake accounts and the chain reads the community feature
//! makes: the pools checked against chain (owner, mint, unstake period),
//! the stake snapshot taken when a round opens (one getProgramAccounts per
//! pool, every raw response kept as evidence), and one wallet's live stakes
//! and holding for `GET /api/community/me`.
//!
//! Layouts (little-endian, checked by decoding live devnet accounts; the
//! recorded ones are in `tests/fixtures/community/streamflow-devnet.json`):
//! - StakeEntry, 224 bytes: discriminator, nonce u32 @8, stake_pool @12,
//!   payer @44, authority @76 (the wallet that owns and votes the stake),
//!   amount u64 @108 (raw), duration u64 @116, effective_amount u128 @124
//!   (ignored), created_ts u64 @140, closed_ts u64 @148 (0 = open),
//!   unstake_ts u64 @172 (0 = no unstake requested).
//! - StakePool, 296 bytes: discriminator, mint @10, creator @42,
//!   max_weight u64 @114, total_stake u64 @203, freeze_stake_mint @227,
//!   unstake_period u64 @228, auto_unstake @253.
//!
//! The RPC is `MB_COMMUNITY_RPC_URL` (the network's public RPC by default):
//! retried with backoff on 429, 5xx and connection errors, its URL never
//! logged or put in an error.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use anyhow::{Context as _, anyhow, bail};
use base64::Engine as _;
use chrono::{DateTime, TimeZone, Utc};
use mb_store::Store;
use mb_store::community::{NewSnapshot, WalletWeight};
use mb_store::evidence::NewEvidence;
use serde::Serialize;
use serde_json::{Value, json};

use super::{Community, Config, Params, STAKE_PROGRAM, TOKEN_2022, TOKEN_CLASSIC, Tier};

pub const ENTRY_LEN: usize = 224;
pub const ENTRY_DISCRIMINATOR: [u8; 8] = [187, 127, 9, 35, 155, 68, 86, 40];
pub const POOL_LEN: usize = 296;
pub const POOL_DISCRIMINATOR: [u8; 8] = [121, 34, 206, 21, 79, 127, 255, 28];

fn u64_at(d: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(d[o..o + 8].try_into().expect("8 bytes"))
}

fn key_at(d: &[u8], o: usize) -> String {
    bs58::encode(&d[o..o + 32]).into_string()
}

/// A decoded StakeEntry (the fields the rules use).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StakeEntry {
    pub address: String,
    pub nonce: u32,
    pub stake_pool: String,
    pub authority: String,
    pub amount: u64,
    pub duration: u64,
    pub created_ts: u64,
    pub closed_ts: u64,
    pub unstake_ts: u64,
}

/// A StakeEntry account's data, or `None` when it isn't one.
pub fn decode_entry(address: &str, data: &[u8]) -> Option<StakeEntry> {
    if data.len() != ENTRY_LEN || data[..8] != ENTRY_DISCRIMINATOR {
        return None;
    }
    Some(StakeEntry {
        address: address.to_string(),
        nonce: u32::from_le_bytes(data[8..12].try_into().ok()?),
        stake_pool: key_at(data, 12),
        authority: key_at(data, 76),
        amount: u64_at(data, 108),
        duration: u64_at(data, 116),
        created_ts: u64_at(data, 140),
        closed_ts: u64_at(data, 148),
        unstake_ts: u64_at(data, 172),
    })
}

/// A decoded StakePool (the fields the checks and the page use).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StakePool {
    pub mint: String,
    pub creator: String,
    pub max_weight: u64,
    pub total_stake: u64,
    pub freeze_stake_mint: bool,
    pub unstake_period: u64,
    pub auto_unstake: bool,
}

/// A StakePool account's data, or `None` when it isn't one.
pub fn decode_pool(data: &[u8]) -> Option<StakePool> {
    if data.len() != POOL_LEN || data[..8] != POOL_DISCRIMINATOR {
        return None;
    }
    Some(StakePool {
        mint: key_at(data, 10),
        creator: key_at(data, 42),
        max_weight: u64_at(data, 114),
        total_stake: u64_at(data, 203),
        freeze_stake_mint: data[227] != 0,
        unstake_period: u64_at(data, 228),
        auto_unstake: data[253] != 0,
    })
}

/// An initialized mint's decimals (either token program), else `None`.
/// A Token-2022 mint with extensions is longer than 165 bytes and marks
/// itself a mint (account type 1) at byte 165.
pub fn mint_decimals(owner: &str, data: &[u8]) -> Option<u8> {
    if owner != TOKEN_2022 && owner != TOKEN_CLASSIC {
        return None;
    }
    let shaped = data.len() == 82 || (owner == TOKEN_2022 && data.len() > 165 && data[165] == 1);
    (shaped && data[45] == 1).then_some(data[44])
}

/// Whether a configured pool is one of ours, from its account on chain:
/// owned by Streamflow's program, a stake pool, the edition's mint, and the
/// tier's unstake period. Config alone is never trusted for these.
pub fn check_pool(
    account: Option<(&str, &[u8])>,
    mint: &str,
    tier: &Tier,
) -> Result<StakePool, String> {
    let Some((owner, data)) = account else {
        return Err("no such account on chain".into());
    };
    if owner != STAKE_PROGRAM {
        return Err("not owned by Streamflow's stake-pool program".into());
    }
    let p = decode_pool(data).ok_or_else(|| "not a Streamflow stake pool".to_string())?;
    if p.mint != mint {
        return Err(format!("its mint is {}, not the edition's", p.mint));
    }
    if p.unstake_period != tier.unstake_period_s {
        return Err(format!(
            "its unstake period is {} s, not {} days ({} s)",
            p.unstake_period, tier.days, tier.unstake_period_s
        ));
    }
    Ok(p)
}

/// Rule 1: a stake counts in a snapshot taken at `t` (unix seconds) when it
/// is open, no unstake has been requested, and it was made before `t`.
pub fn counts(e: &StakeEntry, t: i64) -> bool {
    e.closed_ts == 0 && e.unstake_ts == 0 && (e.created_ts as i128) < t as i128
}

/// Raw units to whole tokens.
pub fn whole(raw: u64, decimals: u8) -> f64 {
    raw as f64 / 10f64.powi(decimals as i32)
}

/// One verified pool's entries, with its tier weight.
pub struct PoolEntries<'a> {
    pub days: u32,
    pub weight: f64,
    pub entries: &'a [StakeEntry],
}

/// Rule 2: weight = amount (whole tokens) × the pool's tier weight, summed
/// per wallet (the entry's authority) over every counted entry in every
/// pool. The wallets in `exclude` (the treasury, the operator's) count for
/// nothing; wallets with no weight are left out; heaviest first.
pub fn weigh(
    pools: &[PoolEntries<'_>],
    decimals: u8,
    t: i64,
    exclude: &[String],
) -> Vec<WalletWeight> {
    let mut by: BTreeMap<String, (f64, Vec<Value>)> = BTreeMap::new();
    for p in pools {
        if p.weight.is_nan() || p.weight <= 0.0 {
            continue;
        }
        for e in p
            .entries
            .iter()
            .filter(|e| counts(e, t) && !exclude.contains(&e.authority))
        {
            let amount = whole(e.amount, decimals);
            let w = amount * p.weight;
            if w <= 0.0 {
                continue;
            }
            let slot = by.entry(e.authority.clone()).or_default();
            slot.0 += w;
            slot.1.push(json!({
                "pool_days": p.days, "entry": e.address, "amount": amount, "weight": w,
            }));
        }
    }
    let mut out: Vec<WalletWeight> = by
        .into_iter()
        .map(|(wallet, (weight, stakes))| WalletWeight {
            wallet,
            weight,
            stakes: Value::Array(stakes),
        })
        .collect();
    out.sort_by(|a, b| b.weight.total_cmp(&a.weight).then(a.wallet.cmp(&b.wallet)));
    out
}

// ---- JSON-RPC ----

/// The longest wait between retries (a Retry-After above it is capped).
const MAX_WAIT: Duration = Duration::from_secs(10);
const TREASURY_TTL: Duration = Duration::from_secs(600);
const TREASURY_RETRY: Duration = Duration::from_secs(60);
/// Attempts for the snapshot (patient) and for a page's reads (quick).
pub const ATTEMPTS: u32 = 6;
pub const QUICK: u32 = 3;
/// After a failed read of the pools, pages don't ask again for this long.
const POOLS_RETRY: Duration = Duration::from_secs(30);

/// Relayed reads (the page's, `relay`) in flight at once, and how long one
/// waits for a free place before it is turned away.
pub const RELAY_SLOTS: usize = 16;
pub const RELAY_WAIT: Duration = Duration::from_secs(5);

/// Fresh wallet reads (a wallet's holding and stakes not in the cache) the
/// pages may cause in a minute, in all, and how many run at once.
pub const WALLET_READS_PER_MIN: u32 = 120;
pub const WALLET_READS_AT_ONCE: usize = 4;

/// Wallets with a read in flight at most; past it, a read for another
/// wallet is refused until one ends (each is also bounded by the reads'
/// budget, so this only holds if askers keep leaving mid-read).
pub const WALLETS_IN_FLIGHT: usize = 1_000;

/// One wallet read shared by everyone asking for that wallet meanwhile.
type WalletRead = std::sync::Arc<tokio::sync::OnceCell<Result<WalletView, String>>>;

/// The wallet reads in flight (one per wallet) and the shared budget.
#[derive(Default)]
struct WalletReads {
    inflight: std::sync::Mutex<std::collections::HashMap<String, WalletRead>>,
    window: std::sync::Mutex<(Option<Instant>, u32)>,
}

/// One asker's place in a wallet's shared read: given back when it drops,
/// however the asker leaves (the read finished, or the request was
/// cancelled mid-read). The read is forgotten once it has finished, or
/// when its last asker leaves without it finishing.
struct Joined<'a> {
    reads: &'a WalletReads,
    wallet: &'a str,
    read: Option<WalletRead>,
}

impl Drop for Joined<'_> {
    fn drop(&mut self) {
        let mut m = self
            .reads
            .inflight
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        // Taken (and dropped) under the lock, so two askers leaving at once
        // can't each see the other still holding it.
        let Some(read) = self.read.take() else { return };
        let ours = m
            .get(self.wallet)
            .is_some_and(|r| std::sync::Arc::ptr_eq(r, &read));
        // The map's and this one: no other asker holds it.
        let last = std::sync::Arc::strong_count(&read) <= 2;
        if ours && (read.initialized() || last) {
            m.remove(self.wallet);
        }
        drop(read);
    }
}

impl WalletReads {
    /// A place in the read in flight for `wallet`, or a new one; `None`
    /// when [`WALLETS_IN_FLIGHT`] other wallets are being read.
    fn join<'a>(&'a self, wallet: &'a str) -> Option<Joined<'a>> {
        let mut m = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
        if !m.contains_key(wallet) && m.len() >= WALLETS_IN_FLIGHT {
            return None;
        }
        let read = m.entry(wallet.to_string()).or_default().clone();
        Some(Joined {
            reads: self,
            wallet,
            read: Some(read),
        })
    }

    /// `wallet`'s read, shared with everyone asking for it meanwhile: run by
    /// the first asker (`read`), or by the next if that one leaves.
    async fn shared<F, Fut>(&self, wallet: &str, read: F) -> Result<WalletView, String>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<WalletView, String>>,
    {
        let Some(place) = self.join(wallet) else {
            return Err("too many wallet reads just now; try again in a minute".into());
        };
        let r = place
            .read
            .as_ref()
            .expect("joined")
            .get_or_init(read)
            .await
            .clone();
        drop(place);
        r
    }

    /// Wallets with a read in flight now (tests).
    #[cfg(test)]
    fn in_flight(&self) -> usize {
        self.inflight
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }

    /// Counts one fresh read; false past [`WALLET_READS_PER_MIN`].
    fn allow(&self, now: Instant) -> bool {
        let mut w = self.window.lock().unwrap_or_else(|e| e.into_inner());
        if w.0
            .is_none_or(|s| now.duration_since(s) >= Duration::from_secs(60))
        {
            *w = (Some(now), 0);
        }
        if w.1 >= WALLET_READS_PER_MIN {
            return false;
        }
        w.1 += 1;
        true
    }
}

/// A JSON-RPC client for the community reads, with retries.
#[derive(Clone)]
pub struct Rpc {
    url: String,
    http: reqwest::Client,
    backoff: Duration,
    relay_slots: std::sync::Arc<tokio::sync::Semaphore>,
    relay_wait: Duration,
    wallets: std::sync::Arc<WalletReads>,
    wallet_slots: std::sync::Arc<tokio::sync::Semaphore>,
}

/// A relayed read's answer.
#[derive(Debug, PartialEq)]
pub enum Relayed {
    /// The RPC's HTTP status and body.
    Answer(u16, Vec<u8>),
    /// The body passed the size limit (reading stopped there).
    TooLarge(u16),
    /// Every place was taken for the whole wait.
    Busy,
}

/// A JSON-RPC answer with its raw bytes (kept as evidence).
#[derive(Debug)]
pub struct Reply {
    pub result: Value,
    pub raw: Vec<u8>,
    pub at: DateTime<Utc>,
    pub latency_ms: i32,
}

fn retry_after(h: &reqwest::header::HeaderMap) -> Option<Duration> {
    let s = h.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?;
    s.trim().parse::<u64>().ok().map(Duration::from_secs)
}

impl Rpc {
    pub fn new(url: &str, backoff: Duration) -> Rpc {
        Rpc {
            url: url.to_string(),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .build()
                .unwrap_or_default(),
            backoff,
            relay_slots: std::sync::Arc::new(tokio::sync::Semaphore::new(RELAY_SLOTS)),
            relay_wait: RELAY_WAIT,
            wallets: Default::default(),
            wallet_slots: std::sync::Arc::new(tokio::sync::Semaphore::new(WALLET_READS_AT_ONCE)),
        }
    }

    /// Calls `method`, retrying on HTTP 429, 5xx, connection errors and the
    /// JSON-RPC errors that mean "try again" (rate limits, a node behind, a
    /// block not available yet). Errors never carry the URL.
    pub async fn call(&self, method: &str, params: Value) -> anyhow::Result<Reply> {
        self.call_with(method, params, ATTEMPTS).await
    }

    /// [`Rpc::call`] with at most `attempts` tries.
    pub async fn call_with(
        &self,
        method: &str,
        params: Value,
        attempts: u32,
    ) -> anyhow::Result<Reply> {
        let attempts = attempts.max(1);
        let body =
            json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
        let mut wait = self.backoff;
        let mut last = String::new();
        for attempt in 0..attempts {
            if attempt > 0 {
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(MAX_WAIT);
            }
            let at = Utc::now();
            let started = Instant::now();
            let resp = match self
                .http
                .post(&self.url)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body.clone())
                .send()
                .await
            {
                Ok(r) => r,
                Err(e) => {
                    last = format!("{method}: {}", e.without_url());
                    continue;
                }
            };
            let status = resp.status();
            if status.as_u16() == 429 || status.is_server_error() {
                if let Some(d) = retry_after(resp.headers()) {
                    wait = d.min(MAX_WAIT);
                }
                last = format!("{method}: HTTP {}", status.as_u16());
                continue;
            }
            let raw = match resp.bytes().await {
                Ok(b) => b.to_vec(),
                Err(e) => {
                    last = format!("{method}: {}", e.without_url());
                    continue;
                }
            };
            if !status.is_success() {
                bail!("{method}: HTTP {}", status.as_u16());
            }
            let v: Value =
                serde_json::from_slice(&raw).with_context(|| format!("{method}: not JSON"))?;
            if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
                let code = err["code"].as_i64().unwrap_or(0);
                let msg = err["message"].as_str().unwrap_or("error").to_string();
                if matches!(code, 429 | -32429 | -32005 | -32004) {
                    last = format!("{method}: {msg} ({code})");
                    continue;
                }
                bail!("{method}: {msg} ({code})");
            }
            return Ok(Reply {
                result: v["result"].clone(),
                raw,
                at,
                latency_ms: started.elapsed().as_millis().min(i32::MAX as u128) as i32,
            });
        }
        Err(anyhow!("{last} (after {attempts} attempts)"))
    }
}

impl Rpc {
    /// One request sent as it is (the page's relayed reads: the page retries
    /// itself), answered with the HTTP status and the body, read only up to
    /// `max` bytes (a longer one is dropped where it passes the limit). At
    /// most [`RELAY_SLOTS`] at once; a read that waits [`RELAY_WAIT`] for a
    /// place is `Busy`. Errors never carry the URL.
    pub async fn relay(&self, body: String, max: usize) -> anyhow::Result<Relayed> {
        let Ok(Ok(_slot)) =
            tokio::time::timeout(self.relay_wait, self.relay_slots.clone().acquire_owned()).await
        else {
            return Ok(Relayed::Busy);
        };
        let mut resp = self
            .http
            .post(&self.url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .timeout(Duration::from_secs(15))
            .body(body)
            .send()
            .await
            .map_err(|e| anyhow!("{}", e.without_url()))?;
        let status = resp.status().as_u16();
        if resp.content_length().is_some_and(|n| n > max as u64) {
            return Ok(Relayed::TooLarge(status));
        }
        let mut raw = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| anyhow!("{}", e.without_url()))?
        {
            if raw.len() + chunk.len() > max {
                return Ok(Relayed::TooLarge(status));
            }
            raw.extend_from_slice(&chunk);
        }
        Ok(Relayed::Answer(status, raw))
    }
}

/// `(owner, data)` of an account in a base64 JSON-RPC answer.
fn account_of(v: &Value) -> Option<(String, Vec<u8>)> {
    let owner = v["owner"].as_str()?.to_string();
    let b64 = v["data"][0].as_str()?;
    let data = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    Some((owner, data))
}

// ---- the pools ----

/// The pools as the chain shows them.
#[derive(Clone, Debug, Serialize)]
pub struct PoolsInfo {
    pub decimals: u8,
    pub slot: u64,
    pub pools: Vec<PoolInfo>,
}

/// One configured pool: whether it is ours (and why not), its unstake
/// period and total stake (whole tokens) on chain.
#[derive(Clone, Debug, Serialize)]
pub struct PoolInfo {
    pub days: u32,
    pub address: String,
    pub ok: bool,
    pub reason: Option<String>,
    pub unstake_period_s: Option<u64>,
    pub total_staked: Option<f64>,
}

/// Reads the mint and every configured pool in one getMultipleAccounts.
async fn read_pools(
    rpc: &Rpc,
    cfg: &Config,
    attempts: u32,
) -> anyhow::Result<(PoolsInfo, Value, Reply)> {
    let mut keys = vec![cfg.mint.clone()];
    keys.extend(cfg.tiers.iter().map(|t| t.address.clone()));
    let params = json!([keys, {"encoding": "base64", "commitment": "finalized"}]);
    let reply = rpc
        .call_with("getMultipleAccounts", params.clone(), attempts)
        .await?;
    let slot = reply.result["context"]["slot"].as_u64().unwrap_or(0);
    let values = reply.result["value"]
        .as_array()
        .cloned()
        .ok_or_else(|| anyhow!("getMultipleAccounts: no value"))?;
    let decimals = values
        .first()
        .and_then(account_of)
        .and_then(|(o, d)| mint_decimals(&o, &d))
        .ok_or_else(|| {
            anyhow!(
                "the edition's mint isn't a token mint on {}",
                cfg.network.name()
            )
        })?;
    let pools = cfg
        .tiers
        .iter()
        .enumerate()
        .map(|(i, tier)| {
            let acct = values.get(i + 1).and_then(account_of);
            let checked = check_pool(
                acct.as_ref().map(|(o, d)| (o.as_str(), d.as_slice())),
                &cfg.mint,
                tier,
            );
            let raw = acct.as_ref().and_then(|(_, d)| decode_pool(d));
            PoolInfo {
                days: tier.days,
                address: tier.address.clone(),
                ok: checked.is_ok(),
                reason: checked.err(),
                unstake_period_s: raw.as_ref().map(|p| p.unstake_period),
                total_staked: raw.as_ref().map(|p| whole(p.total_stake, decimals)),
            }
        })
        .collect();
    Ok((
        PoolsInfo {
            decimals,
            slot,
            pools,
        },
        params,
        reply,
    ))
}

// ---- a wallet's live view ----

/// One of a wallet's stakes, read live.
#[derive(Clone, Debug, Serialize)]
pub struct WalletStake {
    /// The StakeEntry account (matched against the round's snapshot).
    #[serde(skip)]
    pub entry: String,
    pub pool_days: u32,
    pub amount: f64,
    pub unstaking: bool,
    pub unlock_at: Option<DateTime<Utc>>,
    /// Whether it would count in the next round's snapshot, as it stands
    /// now (rule 1: open, no unstake requested, the wallet not excluded).
    pub counts_next_round: bool,
}

/// A wallet's holding and stakes in our verified pools, read live.
#[derive(Clone, Debug, Serialize)]
pub struct WalletView {
    /// Tokens in the wallet's own token accounts (whole tokens).
    pub holding: f64,
    pub stakes: Vec<WalletStake>,
    /// Every open stake, unstaking or not (whole tokens).
    pub staked: f64,
    /// The weight these stakes would have if a round opened now.
    pub weight_next: f64,
}

fn unix(t: i64) -> Option<DateTime<Utc>> {
    Utc.timestamp_opt(t, 0).single()
}

impl Community {
    /// The pools as the chain shows them, reused for `pools_ttl`.
    pub async fn pools(&self) -> anyhow::Result<PoolsInfo> {
        if let Some((at, p)) = self
            .pools_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            && at.elapsed() < self.cfg.pools_ttl
        {
            return Ok(p);
        }
        if let Some(at) = *self.pools_failed.lock().unwrap_or_else(|e| e.into_inner())
            && at.elapsed() < POOLS_RETRY
        {
            bail!("the chain couldn't be read a moment ago");
        }
        let (p, _, _) = match read_pools(&self.rpc, &self.cfg, QUICK).await {
            Ok(x) => x,
            Err(e) => {
                *self.pools_failed.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                return Err(e);
            }
        };
        *self.pools_failed.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.pools_cache.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((Instant::now(), p.clone()));
        Ok(p)
    }

    /// The entries of one pool (`wallet` narrows them to one authority).
    pub(super) async fn entries(
        &self,
        pool: &str,
        wallet: Option<&str>,
        attempts: u32,
    ) -> anyhow::Result<(Vec<StakeEntry>, Value, Reply)> {
        let mut filters = vec![
            json!({"dataSize": ENTRY_LEN}),
            json!({"memcmp": {"offset": 0, "bytes": bs58::encode(ENTRY_DISCRIMINATOR).into_string()}}),
            json!({"memcmp": {"offset": 12, "bytes": pool}}),
        ];
        if let Some(w) = wallet {
            filters.push(json!({"memcmp": {"offset": 76, "bytes": w}}));
        }
        let params = json!([STAKE_PROGRAM, {
            "encoding": "base64", "commitment": "finalized", "withContext": true, "filters": filters,
        }]);
        let reply = self
            .rpc
            .call_with("getProgramAccounts", params.clone(), attempts)
            .await?;
        let list = reply.result["value"]
            .as_array()
            .ok_or_else(|| anyhow!("getProgramAccounts: no value"))?;
        let mut out = vec![];
        for item in list {
            let Some(addr) = item["pubkey"].as_str() else {
                continue;
            };
            let Some((owner, data)) = account_of(&item["account"]) else {
                continue;
            };
            if owner != STAKE_PROGRAM {
                continue;
            }
            if let Some(e) = decode_entry(addr, &data).filter(|e| e.stake_pool == pool) {
                out.push(e);
            }
        }
        Ok((out, params, reply))
    }

    /// Keeps a raw answer as evidence; its hash in hex.
    async fn keep(
        &self,
        store: &Store,
        method: &str,
        params: &Value,
        reply: &Reply,
        items: usize,
    ) -> anyhow::Result<String> {
        let hash = store
            .evidence
            .put(NewEvidence {
                source: "solana",
                endpoint: method,
                params: json!({
                    "network": self.cfg.network.name(),
                    "purpose": "community snapshot",
                    "params": params,
                }),
                status: 200,
                fetched_at: reply.at,
                latency_ms: Some(reply.latency_ms),
                items: items.min(i32::MAX as usize) as i32,
                bytes: &reply.raw,
            })
            .await?;
        Ok(mb_contracts::hex32::encode(&hash))
    }

    /// Rule 3: the snapshot a round opens with. The pools are re-read (not
    /// cached) and checked; one getProgramAccounts per verified pool; the
    /// snapshot's slot is the earliest of the reads and its time that slot's
    /// block time (never the server clock). Every raw answer is evidence.
    pub async fn take_snapshot(
        &self,
        store: &Store,
        params: &Params,
    ) -> anyhow::Result<(NewSnapshot, Vec<WalletWeight>)> {
        let (info, acc_params, acc_reply) = read_pools(&self.rpc, &self.cfg, ATTEMPTS).await?;
        let accounts_evidence = self
            .keep(
                store,
                "getMultipleAccounts",
                &acc_params,
                &acc_reply,
                info.pools.len() + 1,
            )
            .await?;
        *self.pools_cache.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((Instant::now(), info.clone()));

        let mut slot = info.slot;
        let mut read: Vec<(PoolInfo, Vec<StakeEntry>, Option<String>)> = vec![];
        for p in &info.pools {
            if !p.ok {
                read.push((p.clone(), vec![], None));
                continue;
            }
            let (entries, gpa_params, reply) = self.entries(&p.address, None, ATTEMPTS).await?;
            let ev = self
                .keep(
                    store,
                    "getProgramAccounts",
                    &gpa_params,
                    &reply,
                    entries.len(),
                )
                .await?;
            if let Some(s) = reply.result["context"]["slot"].as_u64() {
                slot = if slot == 0 { s } else { slot.min(s) };
            }
            read.push((p.clone(), entries, Some(ev)));
        }
        if slot == 0 {
            bail!("the RPC gave no slot");
        }

        // The block time of the earliest slot read; a just-made block may
        // not have one yet, so ask a few times.
        let bt_params = json!([slot]);
        let mut block_time = None;
        let mut wait = self.cfg.rpc_backoff;
        for attempt in 0..4 {
            if attempt > 0 {
                tokio::time::sleep(wait).await;
                wait *= 2;
            }
            let reply = self.rpc.call("getBlockTime", bt_params.clone()).await?;
            if let Some(t) = reply.result.as_i64() {
                block_time = Some((t, reply));
                break;
            }
        }
        let (t, bt_reply) =
            block_time.ok_or_else(|| anyhow!("getBlockTime: no time for slot {slot}"))?;
        let block_time_evidence = self
            .keep(store, "getBlockTime", &bt_params, &bt_reply, 1)
            .await?;
        let at = unix(t).ok_or_else(|| anyhow!("getBlockTime: {t} is not a time"))?;

        let pool_entries: Vec<PoolEntries<'_>> = read
            .iter()
            .filter(|(p, _, _)| p.ok)
            .map(|(p, e, _)| PoolEntries {
                days: p.days,
                weight: params.tier_weight(p.days),
                entries: e,
            })
            .collect();
        let exclude = self.excluded_wallets();
        let weights = weigh(&pool_entries, info.decimals, t, &exclude);
        let total_weight = super::total(weights.iter().map(|w| w.weight));
        let pools: Vec<Value> = read
            .iter()
            .map(|(p, e, ev)| {
                json!({
                    "days": p.days,
                    "address": p.address,
                    "weight": params.tier_weight(p.days),
                    "ok": p.ok,
                    "reason": p.reason,
                    "unstake_period_s": p.unstake_period_s,
                    "total_staked": p.total_staked,
                    "entries": e.len(),
                    "counted": e
                        .iter()
                        .filter(|x| counts(x, t) && !exclude.contains(&x.authority))
                        .count(),
                    "excluded": e
                        .iter()
                        .filter(|x| counts(x, t) && exclude.contains(&x.authority))
                        .count(),
                    "evidence": ev,
                    "accounts_evidence": accounts_evidence,
                    "block_time_evidence": block_time_evidence,
                })
            })
            .collect();
        Ok((
            NewSnapshot {
                network: self.cfg.network.name().into(),
                mint: self.cfg.mint.clone(),
                decimals: info.decimals as i32,
                slot: slot.min(i64::MAX as u64) as i64,
                at,
                total_weight,
                stakers: weights.len().min(i32::MAX as usize) as i32,
                pools: Value::Array(pools),
            },
            weights,
        ))
    }

    /// A wallet's tokens in its own token accounts (raw units), from
    /// getTokenAccountsByOwner on the mint.
    pub(crate) async fn raw_holding(&self, wallet: &str) -> anyhow::Result<u64> {
        let reply = self
            .rpc
            .call_with(
                "getTokenAccountsByOwner",
                json!([wallet, {"mint": self.cfg.mint}, {"encoding": "base64", "commitment": "confirmed"}]),
                QUICK,
            )
            .await?;
        let mut raw: u64 = 0;
        for item in reply.result["value"].as_array().into_iter().flatten() {
            if let Some((owner, data)) = account_of(&item["account"])
                && (owner == TOKEN_2022 || owner == TOKEN_CLASSIC)
                && data.len() >= 72
                && key_at(&data, 0) == self.cfg.mint
                && key_at(&data, 32) == wallet
            {
                raw = raw.saturating_add(u64_at(&data, 64));
            }
        }
        Ok(raw)
    }

    /// The treasury's holding in whole tokens, reused for ten minutes;
    /// `None` when there is no treasury or the read failed (a failure is
    /// asked again after a minute).
    pub async fn treasury_holding(&self) -> Option<f64> {
        let treasury = self.cfg.treasury.clone()?;
        if let Some((at, v)) = *self
            .treasury_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
        {
            let ttl = if v.is_some() {
                TREASURY_TTL
            } else {
                TREASURY_RETRY
            };
            if at.elapsed() < ttl {
                return v;
            }
        }
        let read = async {
            let decimals = self.pools().await?.decimals;
            anyhow::Ok(whole(self.raw_holding(&treasury).await?, decimals))
        };
        let v = match read.await {
            Ok(h) => Some(h),
            Err(e) => {
                tracing::warn!(error = %e, "community: reading the treasury's holding failed");
                None
            }
        };
        *self
            .treasury_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), v));
        v
    }

    /// A wallet's holding and stakes in our verified pools, read live (one
    /// getProgramAccounts per pool with the authority filter, and
    /// getTokenAccountsByOwner on the mint), reused for `wallet_ttl`.
    /// Everyone asking for a wallet while it is read shares that one read,
    /// and fresh reads share a budget ([`WALLET_READS_PER_MIN`] in all,
    /// [`WALLET_READS_AT_ONCE`] at once): past it, an error until the
    /// minute turns (the cached wallets are still served).
    pub async fn wallet_view(&self, wallet: &str, params: &Params) -> anyhow::Result<WalletView> {
        if let Some(v) = self.cached_wallet(wallet) {
            return Ok(v);
        }
        self.rpc
            .wallets
            .shared(wallet, || async {
                self.read_wallet(wallet, params)
                    .await
                    .map_err(|e| format!("{e:#}"))
            })
            .await
            .map_err(|e| anyhow!(e))
    }

    fn cached_wallet(&self, wallet: &str) -> Option<WalletView> {
        self.wallet_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(wallet)
            .filter(|(at, _)| at.elapsed() < self.cfg.wallet_ttl)
            .map(|(_, v)| v.clone())
    }

    async fn read_wallet(&self, wallet: &str, params: &Params) -> anyhow::Result<WalletView> {
        if let Some(v) = self.cached_wallet(wallet) {
            return Ok(v);
        }
        if !self.rpc.wallets.allow(Instant::now()) {
            bail!("too many wallet reads just now; try again in a minute");
        }
        let _slot = self.rpc.wallet_slots.acquire().await?;
        let info = self.pools().await?;
        let excluded = self.exclusion(wallet).is_some();
        let mut stakes = vec![];
        let mut staked = 0.0;
        let mut weight_next = 0.0;
        for p in info.pools.iter().filter(|p| p.ok) {
            let (entries, _, _) = self.entries(&p.address, Some(wallet), QUICK).await?;
            for e in entries
                .iter()
                .filter(|e| e.authority == wallet && e.closed_ts == 0)
            {
                let amount = whole(e.amount, info.decimals);
                let unstaking = e.unstake_ts != 0;
                let period = p.unstake_period_s.unwrap_or(0);
                let unlock_at = unstaking
                    .then(|| unix(e.unstake_ts.saturating_add(period).min(i64::MAX as u64) as i64))
                    .flatten();
                let counts_next_round = !unstaking && !excluded;
                staked += amount;
                if counts_next_round {
                    weight_next += amount * params.tier_weight(p.days);
                }
                stakes.push(WalletStake {
                    entry: e.address.clone(),
                    pool_days: p.days,
                    amount,
                    unstaking,
                    unlock_at,
                    counts_next_round,
                });
            }
        }
        stakes.sort_by_key(|s| s.pool_days);
        let raw_holding = self.raw_holding(wallet).await?;
        let v = WalletView {
            holding: whole(raw_holding, info.decimals),
            stakes,
            staked,
            weight_next,
        };
        cache_put(
            &mut self.wallet_cache.lock().unwrap_or_else(|e| e.into_inner()),
            wallet.to_string(),
            v.clone(),
            self.cfg.wallet_ttl,
            WALLET_CACHE_MAX,
        );
        Ok(v)
    }
}

/// The most wallets the /me cache keeps.
pub const WALLET_CACHE_MAX: usize = 10_000;

/// Puts `v` in a time-limited cache: entries older than `ttl` are dropped
/// first, then the oldest until there is room for `max`.
pub(crate) fn cache_put<V>(
    map: &mut std::collections::HashMap<String, (Instant, V)>,
    key: String,
    v: V,
    ttl: std::time::Duration,
    max: usize,
) {
    map.retain(|_, (at, _)| at.elapsed() < ttl);
    if !map.contains_key(&key) && map.len() >= max {
        let mut by_age: Vec<(Instant, String)> =
            map.iter().map(|(k, (at, _))| (*at, k.clone())).collect();
        by_age.sort();
        for (_, k) in by_age.into_iter().take(map.len() + 1 - max.max(1)) {
            map.remove(&k);
        }
    }
    map.insert(key, (Instant::now(), v));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A local RPC whose every answer is `body` (`None`: an endless one),
    /// after `delay`.
    async fn serve(body: Option<usize>, delay: Duration) -> String {
        use axum::routing::post;
        let app = axum::Router::new().route(
            "/",
            post(move || async move {
                tokio::time::sleep(delay).await;
                match body {
                    Some(n) => axum::body::Body::from(vec![b'x'; n]),
                    None => {
                        axum::body::Body::from_stream(futures_util::stream::repeat_with(|| {
                            Ok::<_, std::io::Error>(axum::body::Bytes::from(vec![b'x'; 64 * 1024]))
                        }))
                    }
                }
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        url
    }

    #[tokio::test]
    async fn relayed_answers_stop_at_the_limit_and_wait_their_turn() {
        let max = 2 * 1024 * 1024;
        // An endless answer: stopped just past the limit, not read forever.
        let rpc = Rpc::new(&serve(None, Duration::ZERO).await, Duration::ZERO);
        let r = tokio::time::timeout(Duration::from_secs(10), rpc.relay("{}".into(), max))
            .await
            .expect("stops at the limit")
            .unwrap();
        assert_eq!(r, Relayed::TooLarge(200));
        // One declared too long: refused before reading it.
        let rpc = Rpc::new(&serve(Some(max + 1), Duration::ZERO).await, Duration::ZERO);
        assert_eq!(
            rpc.relay("{}".into(), max).await.unwrap(),
            Relayed::TooLarge(200)
        );
        let rpc = Rpc::new(&serve(Some(10), Duration::ZERO).await, Duration::ZERO);
        assert_eq!(
            rpc.relay("{}".into(), max).await.unwrap(),
            Relayed::Answer(200, vec![b'x'; 10])
        );
        // Every place taken: the next read waits, then is turned away.
        let mut rpc = Rpc::new(
            &serve(Some(10), Duration::from_secs(3)).await,
            Duration::ZERO,
        );
        rpc.relay_wait = Duration::from_millis(200);
        let mut running = vec![];
        for _ in 0..RELAY_SLOTS {
            let r = rpc.clone();
            running.push(tokio::spawn(async move { r.relay("{}".into(), 64).await }));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(rpc.relay("{}".into(), 64).await.unwrap(), Relayed::Busy);
        for t in running {
            assert_eq!(
                t.await.unwrap().unwrap(),
                Relayed::Answer(200, vec![b'x'; 10])
            );
        }
    }

    fn view(holding: f64) -> WalletView {
        WalletView {
            holding,
            stakes: vec![],
            staked: 0.0,
            weight_next: 0.0,
        }
    }

    /// A wallet read whose askers all leave before it ends (their requests
    /// cancelled) leaves nothing behind; one asker leaving doesn't stop the
    /// others sharing the read; and at most `WALLETS_IN_FLIGHT` wallets are
    /// read at once (review F3 of the re-review).
    #[tokio::test]
    async fn a_cancelled_wallet_read_leaves_no_entry_behind() {
        let reads = WalletReads::default();
        let never = || std::future::pending::<Result<WalletView, String>>();
        // Cancelled mid-read: the entry goes with it.
        let r = tokio::time::timeout(Duration::from_millis(20), reads.shared("W1", never)).await;
        assert!(r.is_err(), "still reading when cancelled");
        assert_eq!(reads.in_flight(), 0, "nothing left in flight");
        // Two askers: the first leaves, the second runs the read itself.
        let first = tokio::time::timeout(Duration::from_millis(20), reads.shared("W2", never));
        let second = async {
            tokio::time::sleep(Duration::from_millis(5)).await;
            reads
                .shared("W2", || async {
                    tokio::time::sleep(Duration::from_millis(40)).await;
                    Ok(view(7.0))
                })
                .await
        };
        let (a, b) = tokio::join!(first, second);
        assert!(a.is_err());
        assert_eq!(b.unwrap().holding, 7.0);
        assert_eq!(reads.in_flight(), 0);
        // A finished read is forgotten too (later askers use the cache).
        assert_eq!(
            reads
                .shared("W3", || async { Ok(view(1.0)) })
                .await
                .unwrap()
                .holding,
            1.0
        );
        assert_eq!(reads.in_flight(), 0);
        // Bounded: with WALLETS_IN_FLIGHT wallets being read, another wallet
        // is refused at once, while one already being read can still be
        // joined.
        let reads = std::sync::Arc::new(reads);
        let (go, wait) = tokio::sync::watch::channel(false);
        let mut running = vec![];
        for i in 0..WALLETS_IN_FLIGHT {
            let (reads, mut wait) = (reads.clone(), wait.clone());
            running.push(tokio::spawn(async move {
                let w = format!("busy{i}");
                reads
                    .shared(&w, || async move {
                        let _ = wait.wait_for(|g| *g).await;
                        Ok(view(i as f64))
                    })
                    .await
            }));
        }
        while reads.in_flight() < WALLETS_IN_FLIGHT {
            tokio::task::yield_now().await;
        }
        let refused = reads.shared("fresh", || async { Ok(view(0.0)) }).await;
        assert!(refused.unwrap_err().contains("too many wallet reads"));
        let joined = reads.shared("busy3", never);
        tokio::pin!(joined);
        assert!(futures_util::poll!(&mut joined).is_pending(), "joined");
        go.send(true).unwrap();
        for t in running {
            t.await.unwrap().unwrap();
        }
        assert_eq!(joined.await.unwrap().holding, 3.0, "shared");
        assert_eq!(reads.in_flight(), 0);
        drop(wait);
    }

    #[test]
    fn the_wallet_cache_drops_expired_then_oldest() {
        use std::collections::HashMap;
        use std::time::Duration;
        let ttl = Duration::from_secs(30);
        let mut m: HashMap<String, (Instant, u32)> = HashMap::new();
        // Expired entries go on the next insert.
        m.insert("old".into(), (Instant::now() - Duration::from_secs(31), 0));
        cache_put(&mut m, "a".into(), 1, ttl, 3);
        assert!(!m.contains_key("old"));
        // At the cap, the oldest goes.
        m.insert("b".into(), (Instant::now() - Duration::from_secs(5), 2));
        m.insert("c".into(), (Instant::now() - Duration::from_secs(1), 3));
        cache_put(&mut m, "d".into(), 4, ttl, 3);
        assert_eq!(m.len(), 3);
        assert!(!m.contains_key("b"), "the oldest");
        assert!(m.contains_key("a") && m.contains_key("c") && m.contains_key("d"));
        // Refreshing a key already there removes nothing.
        cache_put(&mut m, "c".into(), 5, ttl, 3);
        assert_eq!(m.len(), 3);
        assert_eq!(m["c"].1, 5);
        // Never above the cap, however many wallets ask.
        for i in 0..50 {
            cache_put(&mut m, format!("w{i}"), i, ttl, 3);
            assert!(m.len() <= 3);
        }
    }

    fn fixture() -> Value {
        serde_json::from_str(include_str!(
            "../../tests/fixtures/community/streamflow-devnet.json"
        ))
        .unwrap()
    }

    fn b64(s: &str) -> Vec<u8> {
        base64::engine::general_purpose::STANDARD.decode(s).unwrap()
    }

    /// A synthetic entry with the recorded layout.
    pub(crate) fn entry_bytes(
        pool: &[u8; 32],
        authority: &[u8; 32],
        amount: u64,
        created: u64,
        closed: u64,
        unstake: u64,
    ) -> Vec<u8> {
        let mut d = vec![0u8; ENTRY_LEN];
        d[..8].copy_from_slice(&ENTRY_DISCRIMINATOR);
        d[12..44].copy_from_slice(pool);
        d[44..76].copy_from_slice(authority);
        d[76..108].copy_from_slice(authority);
        d[108..116].copy_from_slice(&amount.to_le_bytes());
        d[116..124].copy_from_slice(&1u64.to_le_bytes());
        d[140..148].copy_from_slice(&created.to_le_bytes());
        d[148..156].copy_from_slice(&closed.to_le_bytes());
        d[172..180].copy_from_slice(&unstake.to_le_bytes());
        d
    }

    #[test]
    fn decodes_the_recorded_devnet_accounts() {
        let f = fixture();
        let mint = &f["mint"];
        assert_eq!(
            mint_decimals(
                mint["owner"].as_str().unwrap(),
                &b64(mint["data"].as_str().unwrap())
            ),
            Some(6)
        );
        let pool = decode_pool(&b64(f["tier_pool"]["data"].as_str().unwrap())).unwrap();
        assert_eq!(pool.mint, mint["address"].as_str().unwrap());
        assert_eq!(pool.unstake_period, 90);
        assert_eq!(pool.total_stake, 500_000_000_000);
        assert_eq!(pool.max_weight, 1_000_000_000);
        assert!(pool.freeze_stake_mint);
        assert!(!pool.auto_unstake);
        let term = decode_pool(&b64(f["term_pool"]["data"].as_str().unwrap())).unwrap();
        assert_eq!(term.unstake_period, 60);
        assert_eq!(term.total_stake, 0);

        let item = &f["tier_pool_entries"]["value"][0];
        let e = decode_entry(
            item["pubkey"].as_str().unwrap(),
            &b64(item["data"].as_str().unwrap()),
        )
        .unwrap();
        let x = &f["expected"]["entry"];
        assert_eq!(e.address, x["address"].as_str().unwrap());
        assert_eq!(e.authority, x["authority"].as_str().unwrap());
        assert_eq!(e.stake_pool, f["tier_pool"]["address"].as_str().unwrap());
        assert_eq!(e.amount, x["amount"].as_u64().unwrap());
        assert_eq!(e.duration, x["duration"].as_u64().unwrap());
        assert_eq!(e.created_ts, x["created_ts"].as_u64().unwrap());
        assert_eq!((e.closed_ts, e.unstake_ts), (0, 0));
        // Neither a pool nor a mint decodes as an entry, nor the reverse.
        assert!(decode_entry("x", &b64(f["tier_pool"]["data"].as_str().unwrap())).is_none());
        assert!(decode_pool(&b64(item["data"].as_str().unwrap())).is_none());
        assert!(mint_decimals(STAKE_PROGRAM, &b64(mint["data"].as_str().unwrap())).is_none());

        // In a snapshot taken after it was made, it counts with its tier weight.
        let t = f["expected"]["snapshot_after_stakes"]["block_time"]
            .as_i64()
            .unwrap();
        assert!(counts(&e, t));
        let w = weigh(
            &[PoolEntries {
                days: 90,
                weight: 2.0,
                entries: std::slice::from_ref(&e),
            }],
            6,
            t,
            &[],
        );
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].wallet, e.authority);
        assert_eq!(w[0].weight, 1_000_000.0);
    }

    #[test]
    fn a_pool_with_the_wrong_mint_or_period_is_not_ours() {
        let f = fixture();
        let mint = f["mint"]["address"].as_str().unwrap();
        let tier_data = b64(f["tier_pool"]["data"].as_str().unwrap());
        let term_data = b64(f["term_pool"]["data"].as_str().unwrap());
        let tier = Tier {
            days: 90,
            address: f["tier_pool"]["address"].as_str().unwrap().into(),
            unstake_period_s: 90,
        };
        assert!(check_pool(Some((STAKE_PROGRAM, &tier_data)), mint, &tier).is_ok());
        // The 60-second pool configured as the 90-second tier.
        let wrong = Tier {
            address: f["term_pool"]["address"].as_str().unwrap().into(),
            ..tier.clone()
        };
        let e = check_pool(Some((STAKE_PROGRAM, &term_data)), mint, &wrong).unwrap_err();
        assert!(e.contains("unstake period is 60 s"), "{e}");
        // Another mint.
        let other = "So11111111111111111111111111111111111111112";
        let e = check_pool(Some((STAKE_PROGRAM, &tier_data)), other, &tier).unwrap_err();
        assert!(e.contains("mint"), "{e}");
        // Not owned by the stake program, absent, or not a pool.
        assert!(check_pool(Some((TOKEN_2022, &tier_data)), mint, &tier).is_err());
        assert!(check_pool(None, mint, &tier).is_err());
        assert!(check_pool(Some((STAKE_PROGRAM, &tier_data[..200])), mint, &tier).is_err());
    }

    #[test]
    fn rule_one_and_tier_weights() {
        let pool = [7u8; 32];
        let (a, b) = ([1u8; 32], [2u8; 32]);
        let t = 1_800_000_000i64;
        let e = |who: &[u8; 32], amount, created, closed, unstake| {
            decode_entry(
                "e",
                &entry_bytes(&pool, who, amount, created, closed, unstake),
            )
            .unwrap()
        };
        let open = e(&a, 1_000_000, (t - 10) as u64, 0, 0);
        assert!(counts(&open, t));
        assert!(
            !counts(&e(&a, 1, (t - 10) as u64, 0, (t - 5) as u64), t),
            "unstake requested"
        );
        assert!(
            !counts(&e(&a, 1, (t - 10) as u64, (t - 5) as u64, 0), t),
            "closed"
        );
        assert!(!counts(&e(&a, 1, t as u64, 0, 0), t), "made at t");
        assert!(!counts(&e(&a, 1, (t + 1) as u64, 0, 0), t), "made after t");

        // 1× / 1.5× / 2×, summed per wallet across pools and entries.
        let p7 = vec![
            e(&a, 100_000_000_000, 1, 0, 0),
            e(&b, 10_000_000, 1, 0, 0),
            e(&b, 5_000_000, 1, 0, 9),
        ];
        let p30 = vec![e(&a, 20_000_000_000, 1, 0, 0)];
        let p90 = vec![e(&a, 1_000_000, 1, 0, 0), e(&b, 1_000_000, 1, 0, 0)];
        let w = weigh(
            &[
                PoolEntries {
                    days: 7,
                    weight: 1.0,
                    entries: &p7,
                },
                PoolEntries {
                    days: 30,
                    weight: 1.5,
                    entries: &p30,
                },
                PoolEntries {
                    days: 90,
                    weight: 2.0,
                    entries: &p90,
                },
            ],
            6,
            t,
            &[],
        );
        let wa = bs58::encode(a).into_string();
        let wb = bs58::encode(b).into_string();
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].wallet, wa);
        assert_eq!(w[0].weight, 100_000.0 + 30_000.0 + 2.0);
        assert_eq!(w[0].stakes.as_array().unwrap().len(), 3);
        assert_eq!(w[1].wallet, wb);
        assert_eq!(w[1].weight, 10.0 + 2.0, "the unstaking entry is left out");
        // A tier the settings give no weight adds nothing.
        let none = weigh(
            &[PoolEntries {
                days: 14,
                weight: 0.0,
                entries: &p7,
            }],
            6,
            t,
            &[],
        );
        assert!(none.is_empty());
        // An excluded wallet's stakes count for nothing.
        let without_a = weigh(
            &[PoolEntries {
                days: 7,
                weight: 1.0,
                entries: &p7,
            }],
            6,
            t,
            std::slice::from_ref(&wa),
        );
        assert_eq!(without_a.len(), 1);
        assert_eq!(without_a[0].wallet, wb);
    }

    #[test]
    fn mints_are_recognised() {
        let mut classic = vec![0u8; 82];
        classic[44] = 9;
        classic[45] = 1;
        assert_eq!(mint_decimals(TOKEN_CLASSIC, &classic), Some(9));
        classic[45] = 0;
        assert_eq!(
            mint_decimals(TOKEN_CLASSIC, &classic),
            None,
            "uninitialized"
        );
        // A token account (165 bytes) is not a mint.
        assert_eq!(mint_decimals(TOKEN_2022, &[1u8; 165]), None);
    }
}
