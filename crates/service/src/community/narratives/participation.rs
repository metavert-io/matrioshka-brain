//! Who took part (item 14): people, not launches. Per coin that was read:
//!
//! - Its creator: the creator field of its pump.fun bonding curve (the
//!   curve outlives the graduation), read for up to 100 coins in one
//!   `getMultipleAccounts`. A coin that isn't a pump.fun coin has none.
//! - Who funded the creator: the sender of the creator's first incoming SOL
//!   (one page of its signatures, then its oldest transaction; a busier
//!   wallet's first funding is too far back to say). Creators funded by the
//!   same wallet count once in a narrative (`narrative_stats.creators`).
//! - Its organic buyers in the first hour after graduating (the shared
//!   definition): the pool's first-hour transactions come from the lists
//!   the 15-minute and 1-hour looks stored (no new read); every transaction
//!   in the first [`SNIPER_SLOTS`] slots and an even sample of the rest are
//!   read ([`MAX_TX`] at most); a buyer is a wallet whose tokens grew (the
//!   pool left out). Taken out: snipers (a first buy in the first 3 slots),
//!   wallets in a same-funder group of 3 or more (funding read for the
//!   [`FUNDER_READS`] biggest buyers; the coin's traced origins add their
//!   groups; 3 or more buyers in one transaction count as a group too, and
//!   so do 3 or more paid for by one fee payer, unless that payer acts for
//!   many people: see below), and split-supply wallets (a token account in,
//!   or a balance matching, the near-identical accounts the looks' holder
//!   lists showed). Wallets one entity holds in the coin's ownership map
//!   (`ownership::hooks::as_entities`, likely view) count once; the others
//!   count as grouped. When not every first-hour trade was read, the organic
//!   buyers found are scaled to all of them (`organic_est`, `exact` false,
//!   the sample said in `note`).
//! - Fee payers: many buys are paid for by a service that pays the fees for
//!   many people (a gasless relayer or an aggregator: in an ownership study
//!   of 20 graduates, one relayer paid for up to 17 of 20 traced holders'
//!   buys in 9 of them), so a payer of 3 or more buyers is a group only
//!   when it is a plain wallet (a bundler). Each such payer (other than the
//!   buyer; with a buyer past the sniper slots that no one-transaction
//!   group holds already) is checked at most once per graduate, with the
//!   ownership model's rule: its latest [`SERVICE_TXS`] signatures (one
//!   `getSignaturesForAddress`) spanning under [`SERVICE_SPAN_S`] seconds
//!   make it a service, never a group. The verdict is kept for
//!   [`PAYER_TTL_H`] hours across graduates ([`Payers`], in memory), so a
//!   busy relayer costs one read every few hours, not one per coin; a
//!   program's account (off the curve, or the pool, its vault, the mint,
//!   the curve or pump.fun's and PumpSwap's programs) is never a group and
//!   needs no read. A check whose read fails leaves its buyers not taken out
//!   as a group (counted as people) and says so in `note`; the coin isn't
//!   failed.
//!
//! Every read goes through the chain watch's reader (its daily credits) and
//! counts against `community.narratives.buyer_reads_per_day`
//! (`community_outside_reads`, kind `narratives.buyers`); reading stops while
//! less than [`HEADROOM`] of the chain watch's day is left, so graduations
//! and looks always come first. A coin whose buyers weren't read within
//! [`WINDOW_H`] hours says so ("buyers not counted"), never a guess. A
//! graduate's reads: up to [`MAX_TX`] trades, up to [`FUNDER_READS`] funders
//! (two each), and one per fee payer not judged in the last [`PAYER_TTL_H`]
//! hours (at most [`MAX_TX`] / [`GROUP_MIN`], usually none or one).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;

use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use futures_util::future::join_all;
use mb_store::community as cs;
use mb_store::community_narratives::{self as store, BuyersDue, BuyersRead};
use mb_types::MAX_TX_VERSION;
use serde_json::{Value, json};

use super::Cfg;
use crate::Service;
use crate::community::Community;
use crate::community::ask::origins::{funder_in, tx_of};
use crate::community::check::bonding_curve;
use crate::community::graduations::hex;
use crate::community::live::{self, ReadError, Reader};

/// The outside-read kind every participation read counts under.
pub const READ_KIND: &str = "narratives.buyers";
/// Snipers: a first buy within this many slots of the graduation.
pub const SNIPER_SLOTS: i64 = 3;
/// First-hour transactions read per coin at most.
pub const MAX_TX: usize = 24;
/// Of them, at most this many from the sniper slots.
pub const MAX_SNIPER_TX: usize = 8;
/// The biggest buyers whose funding is read.
pub const FUNDER_READS: usize = 6;
/// A same-funder (or same-payer) group this big is taken out.
pub const GROUP_MIN: usize = 3;
/// A fee payer whose latest [`SERVICE_TXS`] transactions came within this
/// many seconds acts for many people (a relayer paying fees for its users,
/// an aggregator): the buyers it paid for are never a group. The ownership
/// map's rule: its model's constants, so the two never drift apart.
pub const SERVICE_SPAN_S: i64 = crate::community::ownership::model::SERVICE_SPAN_S;
/// The signatures read to judge a fee payer (one page, the most a
/// `getSignaturesForAddress` returns): the ownership model's.
pub const SERVICE_TXS: usize = crate::community::ownership::model::SERVICE_TXS;
/// Hours a fee payer's verdict is reused across graduates.
pub const PAYER_TTL_H: i64 = 6;
/// Coins whose buyers are read per pass.
pub const BUYERS_PER_PASS: i64 = 4;
/// Hours after starting within which a coin's buyers may be read.
pub const WINDOW_H: i64 = 48;
/// The share of the chain watch's daily credits that must be left.
pub const HEADROOM: f64 = 0.3;
/// Transactions read at once.
const AT_ONCE: usize = 8;
const PAGE: usize = 1000;

/// A pump.fun bonding curve's creator (bytes 49..81 of a curve account,
/// after its reserves and the `complete` flag), when the account is a curve.
pub fn curve_creator(data: &[u8]) -> Option<String> {
    crate::community::check::decode_curve(data)?;
    let b: [u8; 32] = data.get(49..81)?.try_into().ok()?;
    (b != [0u8; 32]).then(|| bs58::encode(b).into_string())
}

/// What a fee payer of [`GROUP_MIN`] or more buyers is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Payer {
    /// A plain wallet: a bundler, and its buyers one group.
    Wallet,
    /// Acts for many people ([`SERVICE_SPAN_S`]): never a group.
    Service,
    /// A program's account: never a group (no read needed).
    Program,
    /// Its check's read failed: not a group, and the note says so.
    Unknown,
}

/// Fee payers' verdicts (acting for many people or not) with when each was
/// read, reused for [`PAYER_TTL_H`] hours across graduates. In memory: a
/// restart reads each payer again once.
#[derive(Default)]
pub struct Payers(Mutex<HashMap<String, (DateTime<Utc>, bool)>>);

impl Payers {
    /// Entries kept before the stale ones are dropped.
    const MAX: usize = 10_000;

    /// `payer`'s verdict (a service or not) if read in the last
    /// [`PAYER_TTL_H`] hours.
    pub fn get(&self, payer: &str, now: DateTime<Utc>) -> Option<bool> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(payer)
            .filter(|(at, _)| now - *at < Duration::hours(PAYER_TTL_H))
            .map(|(_, service)| *service)
    }

    pub fn put(&self, payer: &str, service: bool, now: DateTime<Utc>) {
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() >= Self::MAX {
            m.retain(|_, (at, _)| now - *at < Duration::hours(PAYER_TTL_H));
        }
        m.insert(payer.to_string(), (now, service));
    }
}

/// Whether a payer's latest signatures (newest first, as
/// `getSignaturesForAddress` answers) show it acting for many people: a
/// full page of [`SERVICE_TXS`] spanning under [`SERVICE_SPAN_S`] seconds.
/// `None` when the answer isn't a list.
pub fn service_of(sigs: &Value) -> Option<bool> {
    let a = sigs.as_array()?;
    if a.len() < SERVICE_TXS {
        return Some(false);
    }
    let time = |s: Option<&Value>| s.and_then(|s| s["blockTime"].as_i64());
    let (Some(newest), Some(oldest)) = (time(a.first()), time(a.last())) else {
        return Some(false);
    };
    Some((newest - oldest).max(0) < SERVICE_SPAN_S)
}

/// Whether an address is a program's (off the ed25519 curve: no key signs
/// for it) or one of `known` (the pool, its vault, the mint, the curve,
/// pump.fun's and PumpSwap's programs).
pub fn programish(a: &str, known: &HashSet<&str>) -> bool {
    known.contains(a)
        || a.parse::<solana_address::Address>()
            .is_ok_and(|x| !x.is_on_curve())
}

/// Reads through the reader, each call counted against the day's
/// participation reads first; the answers' evidence collected.
struct Reads<'a> {
    svc: &'a Service,
    r: &'a Reader,
    cap: i64,
    now: DateTime<Utc>,
    evidence: Vec<Value>,
    n: i32,
}

/// Why a read stopped.
enum Stop {
    /// Today's participation reads (or the chain watch's) are used up.
    Cap,
    Failed(anyhow::Error),
}

impl From<ReadError> for Stop {
    fn from(e: ReadError) -> Self {
        match e {
            ReadError::Paused => Stop::Cap,
            ReadError::Failed(e) => Stop::Failed(e),
        }
    }
}

impl Reads<'_> {
    async fn take(&self, n: i64) -> Result<(), Stop> {
        match store::outside_spend(
            &self.svc.store.pg,
            self.now.date_naive(),
            READ_KIND,
            n,
            self.cap,
        )
        .await
        {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err(Stop::Cap),
            Err(e) => Err(Stop::Failed(e)),
        }
    }

    async fn call(&mut self, method: &str, params: Value, what: &str) -> Result<Value, Stop> {
        self.take(1).await?;
        self.n += 1;
        let res = self.r.call(method, params.clone(), self.now).await?;
        if let Some(h) = live::keep(self.svc, method, &params, &res, self.now).await {
            self.evidence.push(json!({"hash": hex(&h), "what": what}));
        }
        Ok(res.result)
    }

    async fn txs(&mut self, sigs: &[String], what: &str) -> Result<Vec<Value>, Stop> {
        let mut out = vec![];
        for chunk in sigs.chunks(AT_ONCE) {
            self.take(chunk.len() as i64).await?;
            let calls = chunk.iter().map(|s| {
                let params = json!([s, {"encoding": "json", "maxSupportedTransactionVersion": MAX_TX_VERSION, "commitment": "confirmed"}]);
                let (r, svc, now) = (self.r, self.svc, self.now);
                async move {
                    let res = r.call("getTransaction", params.clone(), now).await?;
                    let h = live::keep(svc, "getTransaction", &params, &res, now).await;
                    Ok::<_, ReadError>((res.result, h))
                }
            });
            for res in join_all(calls).await {
                self.n += 1;
                let (v, h) = res?;
                if let Some(h) = h {
                    self.evidence.push(json!({"hash": hex(&h), "what": what}));
                }
                out.push(v);
            }
        }
        Ok(out)
    }

    /// What each of `payers` is ([`Payer`]): a program's account without a
    /// read, a verdict from the last [`PAYER_TTL_H`] hours from `cache`, else
    /// its latest [`SERVICE_TXS`] signatures, one read each, remembered. A
    /// read that fails leaves it [`Payer::Unknown`] (not remembered); only
    /// the day's cap stops the whole read.
    async fn payers(
        &mut self,
        cache: &Payers,
        payers: &[&String],
        known: &HashSet<&str>,
    ) -> Result<HashMap<String, Payer>, Stop> {
        let mut out = HashMap::new();
        for p in payers {
            let verdict = if programish(p, known) {
                Payer::Program
            } else if let Some(service) = cache.get(p, self.now) {
                if service {
                    Payer::Service
                } else {
                    Payer::Wallet
                }
            } else {
                match self
                    .call(
                        "getSignaturesForAddress",
                        json!([p, {"limit": SERVICE_TXS, "commitment": "confirmed"}]),
                        "a fee payer's latest transactions",
                    )
                    .await
                    .map(|l| service_of(&l))
                {
                    Ok(Some(service)) => {
                        cache.put(p, service, self.now);
                        if service {
                            Payer::Service
                        } else {
                            Payer::Wallet
                        }
                    }
                    Ok(None) => Payer::Unknown,
                    Err(Stop::Cap) => return Err(Stop::Cap),
                    Err(Stop::Failed(e)) => {
                        tracing::warn!(error = %format!("{e:#}"), "narratives: a fee payer unchecked");
                        Payer::Unknown
                    }
                }
            };
            out.insert((*p).clone(), verdict);
        }
        Ok(out)
    }

    /// Who first sent `wallet` SOL (its oldest transaction within one page
    /// of signatures), or `None` when its history is longer than a page or
    /// the transaction says nothing.
    async fn funder(&mut self, wallet: &str) -> Result<Option<String>, Stop> {
        let page = self
            .call(
                "getSignaturesForAddress",
                json!([wallet, {"limit": PAGE, "commitment": "confirmed"}]),
                "a wallet's transactions",
            )
            .await?;
        let page = page.as_array().cloned().unwrap_or_default();
        let Some(oldest) = page
            .last()
            .filter(|_| page.len() < PAGE)
            .and_then(|s| s["signature"].as_str())
        else {
            return Ok(None);
        };
        let v = self
            .txs(&[oldest.to_string()], "a wallet's first funding")
            .await?;
        Ok(v.first()
            .and_then(|v| tx_of(v, ""))
            .and_then(|t| funder_in(&t, wallet)))
    }
}

/// One pass: creators, creators' funders, then first-hour buyers, while
/// the day's reads and the chain watch's headroom last.
pub async fn pass(
    svc: &Service,
    c: &Community,
    r: &Reader,
    cfg: &Cfg,
    now: DateTime<Utc>,
) -> anyhow::Result<usize> {
    if cfg.buyer_reads_per_day <= 0 {
        return Ok(0);
    }
    let pg = &svc.store.pg;
    store::skip_stale_buyers(pg, now - Duration::hours(WINDOW_H)).await?;
    let room = || async {
        let spent = cs::chain_spent(pg, now.date_naive()).await?;
        anyhow::Ok((r.cap - spent) as f64 > HEADROOM * r.cap as f64)
    };
    let mut x = Reads {
        svc,
        r,
        cap: cfg.buyer_reads_per_day,
        now,
        evidence: vec![],
        n: 0,
    };
    let mut done = 0;
    // Creators, 100 curves a read.
    if room().await? {
        let due = store::creators_due(pg, 100).await?;
        if !due.is_empty() {
            match creators(&mut x, &due).await {
                Ok(rows) => {
                    store::put_creators(pg, &rows, &Value::Array(std::mem::take(&mut x.evidence)))
                        .await?;
                    done += rows.len();
                }
                Err(Stop::Cap) => return Ok(done),
                Err(Stop::Failed(e)) => return Err(e),
            }
        }
    }
    // Creators' funders.
    for (mint, creator) in store::funders_due(pg, 20).await? {
        if !room().await? {
            return Ok(done);
        }
        x.evidence.clear();
        let before = x.n;
        match x.funder(&creator).await {
            Ok(f) => {
                store::put_funder(
                    pg,
                    &mint,
                    f.as_deref(),
                    &Value::Array(std::mem::take(&mut x.evidence)),
                    x.n - before,
                )
                .await?;
                done += 1;
            }
            Err(Stop::Cap) => return Ok(done),
            Err(Stop::Failed(e)) => {
                tracing::warn!(error = %format!("{e:#}"), mint, "narratives: a creator's funder unread");
            }
        }
    }
    // First-hour buyers.
    for g in store::buyers_due(pg, now - Duration::hours(WINDOW_H), BUYERS_PER_PASS).await? {
        if !room().await? {
            return Ok(done);
        }
        x.evidence.clear();
        x.n = 0;
        match buyers(&mut x, &c.narratives.payers, &g).await {
            Ok(mut b) => {
                b.reads = x.n;
                b.evidence = Value::Array(std::mem::take(&mut x.evidence));
                store::put_buyers(pg, &g.mint, &b).await?;
                done += 1;
            }
            Err(Stop::Cap) => return Ok(done),
            Err(Stop::Failed(e)) => {
                tracing::warn!(error = %format!("{e:#}"), mint = %g.mint, "narratives: buyers unread");
                store::put_buyers(
                    pg,
                    &g.mint,
                    &BuyersRead {
                        state: "failed".into(),
                        note: Some("buyers not counted: a read failed".into()),
                        reads: x.n,
                        evidence: Value::Array(std::mem::take(&mut x.evidence)),
                        ..Default::default()
                    },
                )
                .await?;
            }
        }
    }
    Ok(done)
}

/// The creators of `due` (mint, pool) from their bonding curves.
async fn creators(
    x: &mut Reads<'_>,
    due: &[(String, String)],
) -> Result<Vec<(String, String, Option<String>)>, Stop> {
    let curves: Vec<Option<String>> = due.iter().map(|(m, _)| bonding_curve(m)).collect();
    let keys: Vec<String> = curves.iter().flatten().cloned().collect();
    let got = if keys.is_empty() {
        vec![]
    } else {
        x.call(
            "getMultipleAccounts",
            json!([keys, {"encoding": "base64", "commitment": "confirmed"}]),
            "the coins' pump.fun bonding curves",
        )
        .await?["value"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    };
    let mut by: HashMap<String, Option<String>> = HashMap::new();
    for (k, a) in keys.iter().zip(got.iter()) {
        let creator = a["data"][0]
            .as_str()
            .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
            .filter(|_| a["owner"].as_str() == Some(crate::community::check::PUMP_PROGRAM))
            .and_then(|d| curve_creator(&d));
        by.insert(k.clone(), creator);
    }
    Ok(due
        .iter()
        .zip(curves)
        .map(|((m, p), c)| {
            (
                m.clone(),
                p.clone(),
                c.and_then(|c| by.get(&c).cloned().flatten()),
            )
        })
        .collect())
}

/// A first-hour signature: (signature, slot, block time).
type Sig = (String, i64, i64);

/// The pool's first-hour signatures from the looks' stored lists (each with
/// its stage, `15m` or `1h`): the successful ones from the graduation to an
/// hour after, oldest first, and whether that is all of them: the 1-hour
/// look's list reaches back to the graduation (fewer than 1,000, or the
/// graduation's slot in it). Otherwise (a busy first hour leaves a gap
/// between the two lists) the count is a floor.
pub fn first_hour(lists: &[(&str, Value)], grad_slot: i64, grad_time: i64) -> (Vec<Sig>, bool) {
    let mut seen: BTreeMap<String, Sig> = BTreeMap::new();
    let mut complete = false;
    for (stage, l) in lists {
        let arr = l.as_array().map(Vec::as_slice).unwrap_or(&[]);
        if *stage == "1h"
            && (arr.len() < PAGE
                || arr
                    .iter()
                    .any(|s| s["slot"].as_i64().is_some_and(|x| x <= grad_slot)))
        {
            complete = true;
        }
        for s in arr {
            let (Some(sig), Some(slot)) = (s["signature"].as_str(), s["slot"].as_i64()) else {
                continue;
            };
            let t = s["blockTime"].as_i64().unwrap_or(0);
            if !s["err"].is_null() || slot < grad_slot || t > grad_time + 3600 {
                continue;
            }
            seen.insert(sig.to_string(), (sig.to_string(), slot, t));
        }
    }
    let mut v: Vec<Sig> = seen.into_values().collect();
    v.sort_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
    (v, complete)
}

/// Which of `sigs` to read: every one in the sniper slots (at most
/// [`MAX_SNIPER_TX`]) and an even spread of the rest, [`MAX_TX`] in all.
pub fn sample(sigs: &[Sig], grad_slot: i64) -> (Vec<String>, usize, usize) {
    let (early, rest): (Vec<&Sig>, Vec<&Sig>) =
        sigs.iter().partition(|s| s.1 < grad_slot + SNIPER_SLOTS);
    let mut out: Vec<String> = early
        .iter()
        .take(MAX_SNIPER_TX)
        .map(|s| s.0.clone())
        .collect();
    let room = MAX_TX.saturating_sub(out.len());
    let picked: Vec<&Sig> = if rest.len() <= room {
        rest.clone()
    } else {
        (0..room)
            .map(|i| rest[i * rest.len() / room.max(1)])
            .collect()
    };
    let n_rest = picked.len();
    out.extend(picked.into_iter().map(|s| s.0.clone()));
    (out, early.len(), n_rest)
}

/// The near-identical accounts in a getTokenLargestAccounts `value` (the
/// split-supply pattern, `live::split_supply`'s rule): their addresses and
/// one's balance.
pub fn split_set(largest: &Value, skip: &str) -> Option<(HashSet<String>, u64)> {
    let mut rows: Vec<(String, u64)> = largest
        .as_array()?
        .iter()
        .filter(|a| a["address"].as_str() != Some(skip))
        .filter_map(|a| {
            Some((
                a["address"].as_str()?.to_string(),
                a["amount"].as_str()?.parse().ok()?,
            ))
        })
        .filter(|(_, x): &(String, u64)| *x > 0)
        .collect();
    rows.sort_by_key(|a| std::cmp::Reverse(a.1));
    let mut best: (usize, usize) = (0, 0);
    for i in 0..rows.len() {
        let top = rows[i].1 as f64;
        let n = rows[i..]
            .iter()
            .take_while(|r| top - r.1 as f64 <= top * live::SPLIT_TOLERANCE)
            .count();
        if n > best.0 {
            best = (n, i);
        }
    }
    if best.0 < live::SPLIT_MIN_ACCOUNTS {
        return None;
    }
    let group = &rows[best.1..best.1 + best.0];
    Some((
        group.iter().map(|r| r.0.clone()).collect(),
        group[best.0 / 2].1,
    ))
}

/// A buyer as the sample shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Buyer {
    pub wallet: String,
    pub bought: i128,
    pub first_slot: i64,
    /// Fee payers of its buys other than itself.
    pub payers: HashSet<String>,
    /// Its token accounts and its balance after its last buy read.
    pub accounts: HashSet<String>,
    pub balance: Option<u64>,
}

/// What read transactions show: the buyers, and who bought together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub buyers: BTreeMap<String, Buyer>,
    /// Groups of [`GROUP_MIN`] or more buyers in one transaction.
    pub together: Vec<Vec<String>>,
    /// Fee payers that paid for [`GROUP_MIN`] or more buyers other than
    /// themselves, with those buyers (sorted): a group only if the payer is
    /// a plain wallet ([`payer_groups`]).
    pub by_payer: BTreeMap<String, Vec<String>>,
}

/// The buyers in read transactions (json encoding): owners whose tokens of
/// `mint` grew, `pool` left out; the groups of 3 or more buyers that bought
/// in one transaction; and the fee payers of 3 or more buyers.
pub fn buyers_in(txs: &[Value], mint: &str, pool: &str) -> Found {
    let mut by: BTreeMap<String, Buyer> = BTreeMap::new();
    let mut groups: Vec<Vec<String>> = vec![];
    let mut by_payer: HashMap<String, HashSet<String>> = HashMap::new();
    for v in txs {
        let Some(t) = tx_of(v, mint) else { continue };
        let keys = live::account_keys(v);
        let mut here: Vec<String> = vec![];
        for (owner, d) in &t.tokens {
            if owner == pool || *d <= 0 {
                continue;
            }
            here.push(owner.clone());
            let b = by.entry(owner.clone()).or_insert_with(|| Buyer {
                wallet: owner.clone(),
                first_slot: t.slot as i64,
                ..Default::default()
            });
            b.bought += d;
            b.first_slot = b.first_slot.min(t.slot as i64);
            if t.payer != *owner {
                b.payers.insert(t.payer.clone());
                by_payer
                    .entry(t.payer.clone())
                    .or_default()
                    .insert(owner.clone());
            }
            for pb in v["meta"]["postTokenBalances"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if pb["mint"].as_str() == Some(mint) && pb["owner"].as_str() == Some(owner) {
                    if let Some(k) = pb["accountIndex"]
                        .as_u64()
                        .and_then(|i| keys.get(i as usize))
                    {
                        b.accounts.insert(k.clone());
                    }
                    b.balance = pb["uiTokenAmount"]["amount"]
                        .as_str()
                        .and_then(|a| a.parse().ok());
                }
            }
        }
        if here.len() >= GROUP_MIN {
            here.sort();
            groups.push(here);
        }
    }
    let by_payer = by_payer
        .into_iter()
        .filter(|(_, ws)| ws.len() >= GROUP_MIN)
        .map(|(p, ws)| {
            let mut g: Vec<String> = ws.into_iter().collect();
            g.sort();
            (p, g)
        })
        .collect();
    Found {
        buyers: by,
        together: groups,
        by_payer,
    }
}

/// The fee payers in `found` worth checking: those with a buyer that
/// grouping by payer would change: past the sniper slots (snipers are taken
/// out anyway) and in no one-transaction group.
pub fn payers_to_check(found: &Found, grad_slot: i64) -> Vec<&String> {
    let together: HashSet<&String> = found.together.iter().flatten().collect();
    found
        .by_payer
        .iter()
        .filter(|(_, ws)| {
            ws.iter().any(|w| {
                !together.contains(w)
                    && found
                        .buyers
                        .get(w)
                        .is_some_and(|b| b.first_slot >= grad_slot + SNIPER_SLOTS)
            })
        })
        .map(|(p, _)| p)
        .collect()
}

/// The groups fee payers make given what each is: a plain wallet's buyers
/// are one group; a service's or a program's never. Also the payers whose
/// check failed and how many buyers they paid for (counted as people, said
/// in the note). A payer without a verdict makes no group.
pub fn payer_groups(
    by_payer: &BTreeMap<String, Vec<String>>,
    verdicts: &HashMap<String, Payer>,
) -> (Vec<Vec<String>>, usize, usize) {
    let mut groups = vec![];
    let (mut unknown, mut unknown_buyers) = (0, 0);
    for (p, ws) in by_payer {
        match verdicts.get(p) {
            Some(Payer::Wallet) => groups.push(ws.clone()),
            Some(Payer::Unknown) => {
                unknown += 1;
                unknown_buyers += ws.len();
            }
            _ => {}
        }
    }
    (groups, unknown, unknown_buyers)
}

/// What the note says when fee payers couldn't be checked.
pub fn unchecked_note(payers: usize, buyers: usize) -> Option<String> {
    match payers {
        0 => None,
        1 => Some(format!(
            "a fee payer couldn't be checked, so the {buyers} buyers it paid for weren't taken out as a group"
        )),
        n => Some(format!(
            "{n} fee payers couldn't be checked, so the {buyers} buyers they paid for weren't taken out as a group"
        )),
    }
}

/// The organic buyers among `found`: snipers, grouped wallets and split-supply
/// wallets taken out. (organic wallets, snipers, grouped, split).
pub fn organic(
    found: &BTreeMap<String, Buyer>,
    grad_slot: i64,
    grouped: &HashSet<String>,
    split: Option<&(HashSet<String>, u64)>,
) -> (Vec<String>, usize, usize, usize) {
    let mut out = vec![];
    let (mut snipers, mut groups, mut splits) = (0, 0, 0);
    for b in found.values() {
        if b.first_slot < grad_slot + SNIPER_SLOTS {
            snipers += 1;
        } else if grouped.contains(&b.wallet) {
            groups += 1;
        } else if split.is_some_and(|(set, each)| {
            b.accounts.iter().any(|a| set.contains(a))
                || b.balance.is_some_and(|x| {
                    (x as f64 - *each as f64).abs() <= *each as f64 * live::SPLIT_TOLERANCE
                })
        }) {
            splits += 1;
        } else {
            out.push(b.wallet.clone());
        }
    }
    (out, snipers, groups, splits)
}

/// The organic buyers of one graduate's first hour (see the module doc).
async fn buyers(x: &mut Reads<'_>, payers: &Payers, g: &BuyersDue) -> Result<BuyersRead, Stop> {
    let pg = &x.svc.store.pg;
    let looks = store::looks_of(pg, &g.pool).await.map_err(Stop::Failed)?;
    let mut lists: Vec<(&str, Value)> = vec![];
    let mut holders: Vec<Value> = vec![];
    for (stage, _, ev) in &looks {
        for e in ev.as_array().into_iter().flatten() {
            let (Some(h), Some(what)) = (e["hash"].as_str(), e["what"].as_str()) else {
                continue;
            };
            let Some(h) = unhex(h) else { continue };
            let Ok(bytes) = x.svc.store.evidence.read(&h).await else {
                continue;
            };
            let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
                continue;
            };
            if what == "the pool's latest transactions" && (stage == "15m" || stage == "1h") {
                lists.push((
                    if stage == "1h" { "1h" } else { "15m" },
                    v["result"].clone(),
                ));
            } else if what == "the largest holders" {
                holders.push(v["result"]["value"].clone());
            }
        }
    }
    if lists.is_empty() {
        return Ok(BuyersRead {
            state: "failed".into(),
            note: Some("buyers not counted: the looks kept no trade list".into()),
            ..Default::default()
        });
    }
    let (sigs, complete) = first_hour(&lists, g.slot, g.graduated_at.timestamp());
    let sigs: Vec<Sig> = sigs.into_iter().filter(|s| s.0 != g.signature).collect();
    let (pick, early, n_rest) = sample(&sigs, g.slot);
    let txs = x.txs(&pick, "a first-hour trade").await?;
    let found = buyers_in(&txs, &g.mint, &g.pool);
    let mut groups = found.together.clone();
    // Fee payers of 3 or more: a bundler's buyers are a group, a service's
    // (or a program's account's) never.
    let curve = bonding_curve(&g.mint);
    let known: HashSet<&str> = [
        g.pool.as_str(),
        g.base_vault.as_str(),
        g.mint.as_str(),
        live::PUMPSWAP_PROGRAM,
        crate::community::check::PUMP_PROGRAM,
    ]
    .into_iter()
    .chain(curve.as_deref())
    .collect();
    let verdicts = x
        .payers(payers, &payers_to_check(&found, g.slot), &known)
        .await?;
    let (paid, unchecked, unchecked_buyers) = payer_groups(&found.by_payer, &verdicts);
    groups.extend(paid);
    let found = found.buyers;
    // The coin's traced origins: their same-funder groups.
    if let Ok(Some(o)) = mb_store::community_viral::origin(pg, &g.mint).await
        && let Some(r) = o.result
    {
        for cl in r["clusters"].as_array().into_iter().flatten() {
            let ws: Vec<String> = cl["wallets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|w| w.as_str().map(String::from))
                .collect();
            if ws.len() >= GROUP_MIN {
                groups.push(ws);
            }
        }
    }
    // The biggest buyers' funding.
    let mut top: Vec<&Buyer> = found
        .values()
        .filter(|b| b.first_slot >= g.slot + SNIPER_SLOTS)
        .collect();
    top.sort_by(|a, b| b.bought.cmp(&a.bought).then(a.wallet.cmp(&b.wallet)));
    let mut by_funder: HashMap<String, Vec<String>> = HashMap::new();
    for b in top.into_iter().take(FUNDER_READS) {
        if let Some(f) = x.funder(&b.wallet).await? {
            by_funder.entry(f).or_default().push(b.wallet.clone());
        }
    }
    groups.extend(by_funder.into_values().filter(|v| v.len() >= GROUP_MIN));
    let grouped: HashSet<String> = groups.into_iter().flatten().collect();
    let split = holders.iter().find_map(|h| split_set(h, &g.base_vault));
    let (wallets, snipers, clustered, splits) = organic(&found, g.slot, &grouped, split.as_ref());
    // People, not wallets: wallets one entity holds in the coin's ownership
    // map count once (the others as grouped).
    let (wallets, folded) =
        crate::community::ownership::hooks::as_entities(pg, &g.mint, wallets).await;
    let clustered = clustered + folded;
    let trades = sigs.len();
    let rest_total = trades - early;
    let exact = complete && pick.len() == trades;
    let organic_n = wallets.len();
    let est = if exact || n_rest == 0 {
        organic_n
    } else {
        ((organic_n as f64 * rest_total as f64 / n_rest as f64).round() as usize).min(rest_total)
    };
    let sampled = (!exact).then(|| {
        format!(
            "{} of {}{} first-hour trades read; organic buyers scaled from that sample",
            pick.len(),
            if complete { "" } else { "at least " },
            trades
        )
    });
    let note = [sampled, unchecked_note(unchecked, unchecked_buyers)]
        .into_iter()
        .flatten()
        .reduce(|a, b| format!("{a}; {b}"));
    Ok(BuyersRead {
        state: if exact { "done" } else { "partial" }.into(),
        trades_1h: trades as i32,
        tx_read: pick.len() as i32,
        buyers: found.len() as i32,
        snipers: snipers as i32,
        clustered: clustered as i32,
        split: splits as i32,
        organic: organic_n as i32,
        organic_est: est as i32,
        exact,
        organic_wallets: wallets,
        note,
        reads: 0,
        evidence: json!([]),
    })
}

fn unhex(h: &str) -> Option<[u8; 32]> {
    if h.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(h.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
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
    fn a_real_curve_names_its_creator() {
        let v = fixture("check-curve-curve.json");
        let v = v.get("result").unwrap_or(&v);
        let data = base64::engine::general_purpose::STANDARD
            .decode(v["value"]["data"][0].as_str().unwrap())
            .unwrap();
        assert_eq!(
            curve_creator(&data).as_deref(),
            Some("72xrwt9zRyvmo2Kwf4snMRSQjDgW5gHqgFFKsrhcbkvd")
        );
        assert_eq!(curve_creator(&data[..60]), None);
        assert_eq!(curve_creator(&[0u8; 100]), None);
    }

    /// USQR's pool (19 Dec 2026), its real lists: 49 successful trades in
    /// the 15-minute list (120 entries, back to the graduation), and 1,000
    /// in the 1-hour list, all from its last seven minutes: a busy hour with
    /// a gap between the two, so the count is a floor.
    #[test]
    fn the_first_hour_comes_from_the_stored_lists() {
        let l15 = fixture("viral-51BDEh-15m-sigs.json")["result"].clone();
        let l1h = fixture("viral-51BDEh-1h-sigs.json")["result"].clone();
        let arr = l15.as_array().unwrap();
        let grad_slot = arr
            .iter()
            .map(|s| s["slot"].as_i64().unwrap())
            .min()
            .unwrap();
        let t0 = arr
            .iter()
            .map(|s| s["blockTime"].as_i64().unwrap())
            .min()
            .unwrap();
        assert_eq!((grad_slot, t0), (483_233_011, 1_797_646_638));
        let (v, complete) = first_hour(&[("15m", l15.clone()), ("1h", l1h)], grad_slot, t0);
        assert!(!complete, "the 1-hour list doesn't reach back");
        assert_eq!(v.len(), 49 + 999);
        assert!(v.windows(2).all(|w| w[0].1 <= w[1].1), "oldest first");
        // The 15-minute list alone never makes the hour complete.
        let (v, complete) = first_hour(&[("15m", l15.clone())], grad_slot, t0);
        assert!(!complete);
        assert_eq!(v.len(), 49);
        // A short 1-hour list does.
        let (_, complete) = first_hour(&[("1h", l15.clone())], grad_slot, t0);
        assert!(complete);
        // Past the hour, or before the graduation, is left out.
        let (v, _) = first_hour(&[("1h", l15.clone())], grad_slot + 1_000_000_000, t0);
        assert!(v.is_empty());
        let (v, _) = first_hour(&[("1h", l15)], grad_slot, t0 - 4000);
        assert!(v.is_empty());
    }

    #[test]
    fn the_sample_keeps_the_sniper_slots_and_spreads_the_rest() {
        let sigs: Vec<Sig> = (0..100)
            .map(|i| (format!("s{i}"), 1000 + i / 4, 0))
            .collect();
        // Slots 1000..1002 hold the first 12.
        let (pick, early, n_rest) = sample(&sigs, 1000);
        assert_eq!(early, 12);
        assert_eq!(pick.len(), MAX_TX);
        assert_eq!(
            &pick[..MAX_SNIPER_TX],
            &["s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7"]
        );
        assert_eq!(n_rest, MAX_TX - MAX_SNIPER_TX);
        assert_eq!(pick[MAX_SNIPER_TX], "s12");
        // Few trades: every one.
        let (pick, early, n_rest) = sample(&sigs[40..50], 1000);
        assert_eq!((pick.len(), early, n_rest), (10, 0, 10));
        // More than 8 in the sniper slots: 8 read (snipers are left out anyway).
        let (pick, early, n_rest) = sample(&sigs[..10], 1000);
        assert_eq!((pick.len(), early, n_rest), (8, 10, 0));
    }

    /// USQR's real holder list at 15 minutes: 20 accounts of exactly
    /// 498,261.136834 tokens (the split).
    #[test]
    fn split_accounts_come_from_the_holder_lists() {
        let h = fixture("viral-51BDEh-15m-holders.json");
        let v = h
            .get("result")
            .map(|r| r["value"].clone())
            .unwrap_or(h["value"].clone());
        let (set, each) = split_set(&v, "VguWa8tojvXF1JaPfKEUzDQ9JEpoxewLW3U5b2waHLo").unwrap();
        assert!(set.len() >= 10, "{}", set.len());
        assert_eq!(each, 498_261_136_834);
        assert!(split_set(&json!([{"address": "a", "amount": "5"}]), "x").is_none());
    }

    fn tx(slot: u64, payer: &str, gains: &[(&str, &str, i64)], mint: &str) -> Value {
        // gains: (owner, token account, raw amount bought)
        let mut keys = vec![payer.to_string()];
        let mut pre = vec![];
        let mut post = vec![];
        for (o, acct, amt) in gains {
            keys.push(acct.to_string());
            let i = keys.len() - 1;
            pre.push(json!({"accountIndex": i, "mint": mint, "owner": o, "uiTokenAmount": {"amount": "0"}}));
            post.push(json!({"accountIndex": i, "mint": mint, "owner": o, "uiTokenAmount": {"amount": amt.to_string()}}));
        }
        let n = keys.len();
        json!({"slot": slot, "blockTime": 100, "meta": {"err": null,
            "preTokenBalances": pre, "postTokenBalances": post,
            "preBalances": vec![0; n], "postBalances": vec![0; n]},
            "transaction": {"message": {"accountKeys": keys}}})
    }

    #[test]
    fn organic_buyers_leave_out_snipers_groups_and_split_wallets() {
        let mint = "M";
        let txs = vec![
            tx(100, "sniper", &[("sniper", "a-sniper", 50)], mint),
            tx(110, "alice", &[("alice", "a-alice", 10)], mint),
            tx(111, "bot", &[("b1", "a-b1", 5)], mint),
            tx(112, "bot", &[("b2", "a-b2", 5)], mint),
            tx(113, "bot", &[("b3", "a-b3", 5)], mint),
            tx(114, "carol", &[("carol", "a-split", 7)], mint),
            tx(115, "dave", &[("dave", "a-dave", 498_261_136_834)], mint),
            tx(
                116,
                "erin",
                &[("erin", "a-erin", 3), ("pool", "vault", 9)],
                mint,
            ),
            tx(
                117,
                "x",
                &[("w1", "a1", 1), ("w2", "a2", 1), ("w3", "a3", 1)],
                mint,
            ),
        ];
        let f = buyers_in(&txs, mint, "pool");
        let found = &f.buyers;
        assert!(!found.contains_key("pool"));
        assert_eq!(found.len(), 11);
        // w1..w3 in one transaction (and paid by one); one payer for b1..b3,
        // a plain wallet.
        assert_eq!(f.together, vec![vec!["w1", "w2", "w3"]]);
        assert_eq!(f.by_payer.keys().collect::<Vec<_>>(), ["bot", "x"]);
        let verdicts = HashMap::from([("bot".to_string(), Payer::Wallet)]);
        let (paid, unchecked, _) = payer_groups(&f.by_payer, &verdicts);
        assert_eq!(
            (paid.clone(), unchecked),
            (vec![vec!["b1".to_string(), "b2".into(), "b3".into()]], 0)
        );
        // x's buyers are a one-transaction group already: no read for x.
        assert_eq!(payers_to_check(&f, 99), ["bot"]);
        let grouped: HashSet<String> = f.together.into_iter().chain(paid).flatten().collect();
        assert_eq!(grouped.len(), 6);
        let split = (HashSet::from(["a-split".to_string()]), 498_261_136_834u64);
        let (wallets, snipers, clustered, splits) = organic(found, 99, &grouped, Some(&split));
        assert_eq!(snipers, 1);
        assert_eq!(clustered, 6);
        assert_eq!(
            splits, 2,
            "carol's account is in the set; dave's balance matches"
        );
        assert_eq!(wallets, vec!["alice", "erin"]);
    }

    /// The recorded version-1 buy (DFlow-routed: the relayer `AgmLJB…`
    /// pays the fee, the buyer signs second) as another buyer's, of `mint`.
    fn relayed(buyer: &str, mint: &str, slot: u64, sig: &str) -> Value {
        use mb_fakes::fixtures as fx;
        let text = fx::v1_transaction()
            .to_string()
            .replace(fx::V1_BUYER, buyer)
            .replace(fx::V1_MINT, mint);
        let mut v: Value = serde_json::from_str(&text).unwrap();
        v["slot"] = json!(slot);
        v["transaction"]["signatures"][0] = json!(sig);
        v
    }

    /// A page of `n` signatures, newest first, `span` seconds from the
    /// newest to the oldest.
    fn page(n: usize, span: i64) -> Value {
        let step = |i: usize| i as i64 * span / (n.max(2) - 1) as i64;
        Value::Array(
            (0..n)
                .map(|i| {
                    json!({"signature": format!("s{i}"), "slot": 1_000_000 - i,
                    "blockTime": 10_000 - step(i), "err": null})
                })
                .collect(),
        )
    }

    /// Five unrelated wallets buying through the relayer of the recorded
    /// v1 transaction: one fee payer for all five, but it acts for many
    /// people, so none of them is taken out as a group.
    #[test]
    fn a_relayer_paying_for_many_buyers_is_never_a_group() {
        use mb_fakes::fixtures::V1_FEE_PAYER;
        let mint = "RelayedMint";
        let txs: Vec<Value> = (0..5)
            .map(|i| relayed(&format!("buyer-{i}"), mint, 110 + i, &format!("sig-{i}")))
            .chain([tx(120, "solo", &[("solo", "a-solo", 4)], mint)])
            .collect();
        let f = buyers_in(&txs, mint, "pool");
        assert_eq!(f.buyers.len(), 6);
        assert!(f.together.is_empty());
        assert_eq!(
            f.by_payer[V1_FEE_PAYER],
            (0..5).map(|i| format!("buyer-{i}")).collect::<Vec<_>>()
        );
        assert_eq!(payers_to_check(&f, 100), vec![V1_FEE_PAYER]);
        assert!(payers_to_check(&f, 200).is_empty(), "all snipers: no read");
        // (what the payer is, organic buyers, payers unchecked and their buyers)
        for (verdict, organic_n, unchecked) in [
            (Payer::Service, 6, (0, 0)),
            (Payer::Program, 6, (0, 0)),
            (Payer::Unknown, 6, (1, 5)),
            (Payer::Wallet, 1, (0, 0)),
        ] {
            let verdicts = HashMap::from([(V1_FEE_PAYER.to_string(), verdict)]);
            let (paid, n_unknown, unknown_buyers) = payer_groups(&f.by_payer, &verdicts);
            let grouped: HashSet<String> = paid.into_iter().flatten().collect();
            let (wallets, _, clustered, _) = organic(&f.buyers, 100, &grouped, None);
            assert_eq!(wallets.len(), organic_n, "{verdict:?}");
            assert_eq!(clustered, 6 - organic_n, "{verdict:?}");
            assert_eq!((n_unknown, unknown_buyers), unchecked, "{verdict:?}");
        }
        // No verdict (never checked): no group.
        let (paid, n, _) = payer_groups(&f.by_payer, &HashMap::new());
        assert!(paid.is_empty() && n == 0);
    }

    #[test]
    fn a_full_page_within_an_hour_is_a_service() {
        assert_eq!(service_of(&page(SERVICE_TXS, 700)), Some(true));
        assert_eq!(service_of(&page(SERVICE_TXS, 3599)), Some(true));
        assert_eq!(service_of(&page(SERVICE_TXS, 7200)), Some(false));
        assert_eq!(
            service_of(&page(999, 10)),
            Some(false),
            "a short history is a wallet's"
        );
        assert_eq!(service_of(&json!([])), Some(false));
        assert_eq!(service_of(&json!({"error": "x"})), None);
    }

    #[test]
    fn programs_accounts_are_never_payers_of_a_group() {
        use mb_fakes::fixtures::{V1_BUYER, V1_CURVE, V1_FEE_PAYER};
        let known = HashSet::from(["the-pool"]);
        assert!(
            programish(V1_CURVE, &known),
            "a bonding curve is off the curve"
        );
        assert!(programish("the-pool", &known));
        assert!(!programish(V1_FEE_PAYER, &known));
        assert!(!programish(V1_BUYER, &known));
        assert!(
            !programish("bot", &known),
            "not an address: judged by its reads"
        );
    }

    #[test]
    fn payers_verdicts_last_a_few_hours() {
        let c = Payers::default();
        let t = Utc::now();
        assert_eq!(c.get("p", t), None);
        c.put("p", true, t);
        c.put("q", false, t);
        assert_eq!(c.get("p", t + Duration::hours(PAYER_TTL_H - 1)), Some(true));
        assert_eq!(c.get("q", t + Duration::minutes(5)), Some(false));
        assert_eq!(c.get("p", t + Duration::hours(PAYER_TTL_H)), None);
        assert_eq!(unchecked_note(0, 0), None);
        assert_eq!(
            unchecked_note(1, 3).unwrap(),
            "a fee payer couldn't be checked, so the 3 buyers it paid for weren't taken out as a group"
        );
        assert!(
            unchecked_note(2, 7)
                .unwrap()
                .starts_with("2 fee payers couldn't be checked, so the 7 buyers they")
        );
    }
}
