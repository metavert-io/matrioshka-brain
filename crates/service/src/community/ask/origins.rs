//! `coin_origins {mint}` ("Who's behind this
//! coin?"): for a pump.fun coin, from its bonding curve's first
//! transactions, who bought in the first minute and how much of the coin,
//! the snipers (buys in the first [`SNIPER_SLOTS`] slots), and funding
//! clusters among the [`TOP_BUYERS`] biggest early buyers: each one's
//! oldest incoming SOL transfer, and wallets with the same funder grouped
//! ("12 wallets funded by the same wallet bought 38% in the first minute").
//!
//! - Reads through the chain watch's reader (inside its daily credit cap):
//!   the curve's signatures back to its first ([`MAX_PAGES`] pages at most),
//!   at most [`MAX_FIRST_TX`] of the first minute's transactions, and for
//!   each top buyer one page of its signatures and its oldest transaction
//!   ([`MAX_FUNDER_TX`]): at most 60 transactions read. Every answer is
//!   stored as evidence.
//! - Kept for good per coin (origins don't change); at most
//!   `community.ask.origins_per_day` coins a UTC day site-wide and
//!   `community.ask.origins_per_wallet` per wallet, counted before anything
//!   is read (a lock, so asks at the same time can't pass them).
//! - Wallets only ever shortened in what the model reads (`3ZL7…oTqw`), with
//!   chain links under the answer. A shared funder is a fact about the
//!   chain, never a claim about who someone is (an exchange's wallet funds
//!   many people).

use std::collections::{BTreeMap, HashMap};
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Utc};
use futures_util::future::join_all;
use mb_store::community as cs;
use mb_store::community_viral::{self as store, Take};
use mb_types::MAX_TX_VERSION;
use serde_json::{Value, json};

use super::tools::{self, Ctx, Miss, Out};
use super::viral::short;
use crate::Service;
use crate::community::check::PUMP_PROGRAM;
use crate::community::graduations::{hex, pct_words};
use crate::community::live::{self, ReadError, Reader};

/// Signature pages of the curve read back at most (1,000 each).
pub const MAX_PAGES: usize = 8;
const PAGE: usize = 1000;
/// First-minute transactions read at most.
pub const MAX_FIRST_TX: usize = 45;
/// Early buyers whose funding is read (one transaction each).
pub const TOP_BUYERS: usize = 15;
pub const MAX_FUNDER_TX: usize = 15;
/// The first minute, and the first slots (a buy in them is a sniper's).
pub const FIRST_SECONDS: i64 = 60;
pub const SNIPER_SLOTS: u64 = 3;
/// A pump.fun coin's supply: 1,000,000,000 tokens at 6 decimals.
pub const PUMP_SUPPLY: f64 = 1e15;
/// How long the lookup waits for a read before saying it's under way.
pub const WAIT: StdDuration = StdDuration::from_secs(18);
/// A read still `running` after this long is taken to have failed.
pub const STALE_MIN: i64 = 10;
/// Transactions read at once.
const AT_ONCE: usize = 8;

/// The coin's pump.fun bonding curve: PDA(["bonding-curve", mint]).
pub fn curve_of(mint: &str) -> Option<String> {
    let program: solana_address::Address = PUMP_PROGRAM.parse().ok()?;
    let m: solana_address::Address = mint.parse().ok()?;
    let (a, _) =
        solana_address::Address::find_program_address(&[b"bonding-curve", m.as_ref()], &program);
    Some(a.to_string())
}

/// One transaction as the origins read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tx {
    pub slot: u64,
    pub time: i64,
    pub payer: String,
    /// The coin's tokens each owner gained or lost (raw).
    pub tokens: HashMap<String, i128>,
    /// SOL each account gained or lost (lamports).
    pub lamports: HashMap<String, i128>,
}

/// Reads a getTransaction answer (json encoding).
pub fn tx_of(v: &Value, mint: &str) -> Option<Tx> {
    if v.is_null() || !v["meta"]["err"].is_null() {
        return None;
    }
    let keys = live::account_keys(v);
    let mut tokens: HashMap<String, i128> = HashMap::new();
    for (side, sign) in [("preTokenBalances", -1i128), ("postTokenBalances", 1)] {
        for b in v["meta"][side].as_array().into_iter().flatten() {
            if b["mint"].as_str() != Some(mint) {
                continue;
            }
            let (Some(owner), Some(amount)) = (
                b["owner"].as_str(),
                b["uiTokenAmount"]["amount"]
                    .as_str()
                    .and_then(|a| a.parse::<i128>().ok()),
            ) else {
                continue;
            };
            *tokens.entry(owner.to_string()).or_default() += sign * amount;
        }
    }
    let pre = v["meta"]["preBalances"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let post = v["meta"]["postBalances"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut lamports = HashMap::new();
    for (i, k) in keys.iter().enumerate() {
        let (Some(a), Some(b)) = (
            pre.get(i).and_then(Value::as_i64),
            post.get(i).and_then(Value::as_i64),
        ) else {
            continue;
        };
        lamports.insert(k.clone(), (b - a) as i128);
    }
    Some(Tx {
        slot: v["slot"].as_u64().unwrap_or(0),
        time: v["blockTime"].as_i64().unwrap_or(0),
        payer: keys.first().cloned().unwrap_or_default(),
        tokens,
        lamports,
    })
}

/// Who sent `wallet` SOL in a transaction where it gained SOL: the account
/// that lost the most, other than it.
pub fn funder_in(t: &Tx, wallet: &str) -> Option<String> {
    if t.lamports.get(wallet).copied().unwrap_or(0) <= 0 {
        return None;
    }
    t.lamports
        .iter()
        .filter(|(k, d)| k.as_str() != wallet && **d < 0)
        .min_by_key(|(k, d)| (**d, (*k).clone()))
        .map(|(k, _)| k.clone())
}

/// An early buyer: what it bought in the first minute (raw) and its first
/// buy's slot.
#[derive(Clone, Debug, PartialEq)]
pub struct Buyer {
    pub wallet: String,
    pub bought: i128,
    pub slot: u64,
}

/// The first minute's buyers, biggest first: owners whose tokens grew, the
/// curve itself left out.
pub fn buyers(txs: &[Tx], curve: &str) -> Vec<Buyer> {
    let mut by: BTreeMap<String, Buyer> = BTreeMap::new();
    for t in txs {
        for (owner, d) in &t.tokens {
            if owner == curve || *d <= 0 {
                continue;
            }
            let b = by.entry(owner.clone()).or_insert(Buyer {
                wallet: owner.clone(),
                bought: 0,
                slot: t.slot,
            });
            b.bought += d;
            b.slot = b.slot.min(t.slot);
        }
    }
    let mut v: Vec<Buyer> = by.into_values().collect();
    v.sort_by(|a, b| b.bought.cmp(&a.bought).then(a.wallet.cmp(&b.wallet)));
    v
}

fn share(raw: i128) -> f64 {
    ((raw as f64 / PUMP_SUPPLY * 100.0) * 10.0).round() / 10.0
}

/// What the reads found, kept for good (full addresses; the lookup shortens
/// them).
pub fn summarize(
    mint: &str,
    first: &[Tx],
    first_total: usize,
    created: (u64, i64),
    curve: &str,
    funders: &HashMap<String, Option<String>>,
) -> Value {
    let creator = first.first().map(|t| t.payer.clone()).unwrap_or_default();
    let all = buyers(first, curve);
    let bought: i128 = all.iter().map(|b| b.bought).sum();
    let snipers: Vec<&Buyer> = all
        .iter()
        .filter(|b| b.wallet != creator && b.slot < created.0 + SNIPER_SLOTS)
        .collect();
    let creator_bought = all
        .iter()
        .find(|b| b.wallet == creator)
        .map_or(0, |b| b.bought);
    let top: Vec<&Buyer> = all.iter().take(TOP_BUYERS).collect();
    let mut groups: BTreeMap<String, Vec<&Buyer>> = BTreeMap::new();
    for b in &top {
        if let Some(Some(f)) = funders.get(&b.wallet) {
            groups.entry(f.clone()).or_default().push(b);
        }
    }
    let mut clusters: Vec<Value> = groups
        .into_iter()
        .filter(|(_, v)| v.len() >= 2)
        .map(|(f, v)| {
            let raw: i128 = v.iter().map(|b| b.bought).sum();
            json!({"funder": f, "wallets": v.iter().map(|b| b.wallet.clone()).collect::<Vec<_>>(),
                   "n": v.len(), "bought_pct": share(raw), "funder_is_creator": f == creator})
        })
        .collect();
    clusters.sort_by(|a, b| {
        b["bought_pct"]
            .as_f64()
            .unwrap_or(0.0)
            .total_cmp(&a["bought_pct"].as_f64().unwrap_or(0.0))
    });
    json!({
        "mint": mint, "curve": curve, "creator": creator,
        "created_slot": created.0, "created_time": created.1,
        "first_minute": {"transactions": first_total, "read": first.len(), "buyers": all.len(), "bought_pct": share(bought)},
        "creator_bought_pct": share(creator_bought),
        "snipers": {"wallets": snipers.len(), "bought_pct": share(snipers.iter().map(|b| b.bought).sum())},
        "top_buyers": top.iter().map(|b| json!({"wallet": b.wallet, "bought_pct": share(b.bought),
            "slots_after_creation": b.slot.saturating_sub(created.0),
            "funded_by": funders.get(&b.wallet).cloned().flatten(),
            "funding_known": funders.get(&b.wallet).is_some_and(|f| f.is_some())})).collect::<Vec<_>>(),
        "clusters": clusters,
    })
}

/// A read's state: the answers' evidence and how many calls it made.
struct Reading<'a> {
    svc: &'a Service,
    r: &'a Reader,
    now: DateTime<Utc>,
    evidence: Vec<Value>,
    reads: i32,
}

impl Reading<'_> {
    async fn call(&mut self, method: &str, params: Value, what: &str) -> Result<Value, ReadError> {
        self.reads += 1;
        let res = self.r.call(method, params.clone(), self.now).await?;
        if let Some(h) = live::keep(self.svc, method, &params, &res, self.now).await {
            self.evidence.push(json!({"hash": hex(&h), "what": what}));
        }
        Ok(res.result)
    }

    /// Several getTransaction reads at once (in order).
    async fn txs(&mut self, sigs: &[String], what: &str) -> Result<Vec<Value>, ReadError> {
        let mut out = vec![];
        for chunk in sigs.chunks(AT_ONCE) {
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
                self.reads += 1;
                let (v, h) = res?;
                if let Some(h) = h {
                    self.evidence.push(json!({"hash": hex(&h), "what": what}));
                }
                out.push(v);
            }
        }
        Ok(out)
    }
}

/// Reads a coin's origins from Solana: the result (kept for good), its
/// evidence and how many calls it made.
pub async fn read(
    svc: &Service,
    r: &Reader,
    mint: &str,
    now: DateTime<Utc>,
) -> Result<(Value, Vec<Value>, i32), (ReadError, Vec<Value>, i32)> {
    let mut x = Reading {
        svc,
        r,
        now,
        evidence: vec![],
        reads: 0,
    };
    match go(&mut x, mint).await {
        Ok(v) => Ok((v, x.evidence, x.reads)),
        Err(e) => Err((e, x.evidence, x.reads)),
    }
}

async fn go(x: &mut Reading<'_>, mint: &str) -> Result<Value, ReadError> {
    let Some(curve) = curve_of(mint) else {
        return Ok(json!({"found": false, "mint": mint}));
    };
    let mut sigs: Vec<Value> = vec![];
    let mut before: Option<String> = None;
    let mut end = false;
    for _ in 0..MAX_PAGES {
        let mut opts = json!({"limit": PAGE, "commitment": "confirmed"});
        if let Some(b) = &before {
            opts["before"] = json!(b);
        }
        let page = x
            .call(
                "getSignaturesForAddress",
                json!([curve, opts]),
                "the bonding curve's transactions",
            )
            .await?;
        let page = page.as_array().cloned().unwrap_or_default();
        before = page
            .last()
            .and_then(|s| s["signature"].as_str())
            .map(String::from);
        let n = page.len();
        sigs.extend(page);
        if n < PAGE {
            end = true;
            break;
        }
    }
    if sigs.is_empty() {
        return Ok(json!({"found": false, "mint": mint}));
    }
    if !end {
        return Ok(
            json!({"found": true, "complete": false, "mint": mint, "curve": curve,
                         "too_busy": MAX_PAGES * PAGE}),
        );
    }
    sigs.reverse();
    // The coin's start: the curve's first transaction that went through and
    // has a time (a failed one before it, or one Solana gives no time for,
    // moves nothing). Without one there is nothing to measure from yet: the
    // read fails (tried again later), never kept as an empty answer.
    let Some((t0, s0)) = sigs.iter().find_map(|s| {
        if !s["err"].is_null() {
            return None;
        }
        Some((s["blockTime"].as_i64()?, s["slot"].as_u64()?))
    }) else {
        return Err(ReadError::Failed(anyhow::anyhow!(
            "no transaction on the bonding curve went through with a time yet"
        )));
    };
    let first: Vec<String> = sigs
        .iter()
        .filter(|s| {
            s["err"].is_null()
                && s["blockTime"]
                    .as_i64()
                    .is_some_and(|t| t <= t0 + FIRST_SECONDS)
        })
        .filter_map(|s| s["signature"].as_str().map(String::from))
        .collect();
    let total = first.len();
    let read: Vec<String> = first.into_iter().take(MAX_FIRST_TX).collect();
    let txs: Vec<Tx> = x
        .txs(&read, "a first-minute transaction on the bonding curve")
        .await?
        .iter()
        .filter_map(|v| tx_of(v, mint))
        .collect();
    let top: Vec<String> = buyers(&txs, &curve)
        .into_iter()
        .take(TOP_BUYERS.min(MAX_FUNDER_TX))
        .map(|b| b.wallet)
        .collect();
    // Each top buyer's oldest transaction (one page back; a busier wallet's
    // first funding is too far back to say).
    let mut funders: HashMap<String, Option<String>> = HashMap::new();
    let mut oldest: Vec<(String, String)> = vec![];
    for w in &top {
        let page = x
            .call(
                "getSignaturesForAddress",
                json!([w, {"limit": PAGE, "commitment": "confirmed"}]),
                "an early buyer's transactions",
            )
            .await?;
        let page = page.as_array().cloned().unwrap_or_default();
        match page.last().and_then(|s| s["signature"].as_str()) {
            Some(s) if page.len() < PAGE => oldest.push((w.clone(), s.to_string())),
            _ => {
                funders.insert(w.clone(), None);
            }
        }
    }
    let sigs: Vec<String> = oldest.iter().map(|(_, s)| s.clone()).collect();
    let got = x.txs(&sigs, "an early buyer's first funding").await?;
    for ((w, _), v) in oldest.iter().zip(got) {
        let f = tx_of(&v, mint).and_then(|t| funder_in(&t, w));
        funders.insert(w.clone(), f);
    }
    let mut v = summarize(mint, &txs, total, (s0, t0), &curve, &funders);
    v["found"] = json!(true);
    v["complete"] = json!(total <= MAX_FIRST_TX);
    Ok(v)
}

/// What the model reads: wallets shortened, words built from the facts.
pub fn body_of(r: &Value, symbol: Option<&str>) -> Value {
    if r["found"] == false {
        return json!({"found": false, "note": "No transactions on a pump.fun bonding curve for this coin, so it isn't a pump.fun coin the brain can trace."});
    }
    if r["complete"] == false && r["too_busy"].is_number() {
        return json!({"found": true, "note": format!(
            "Its bonding curve has more than {} transactions, too many to reach its first ones.",
            crate::community::mind::thousands(r["too_busy"].as_f64().unwrap_or(0.0)))});
    }
    let sh = |v: &Value| v.as_str().map(short);
    let fm = &r["first_minute"];
    let clusters: Vec<Value> = r["clusters"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            let n = c["n"].as_u64().unwrap_or(0);
            let p = c["bought_pct"].as_f64().unwrap_or(0.0);
            let by = if c["funder_is_creator"] == true { "the creator's wallet" } else { "the same wallet" };
            json!({"funder": sh(&c["funder"]), "wallets": n, "bought_pct": p,
                   "words": format!("{n} wallets funded by {by} bought {}% in the first minute", pct_words(p))})
        })
        .collect();
    let top: Vec<Value> = r["top_buyers"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| {
            json!({"wallet": sh(&b["wallet"]), "bought_pct": b["bought_pct"],
                   "slots_after_creation": b["slots_after_creation"],
                   "funded_by": if b["funding_known"] == true { json!(sh(&b["funded_by"])) } else { json!("not known (an older, busier wallet, or no SOL came in first)") }})
        })
        .collect();
    json!({
        "found": true, "coin": symbol.map(|s| format!("${s}")), "mint": sh(&r["mint"]),
        "created_at": r["created_time"].as_i64().map(|t| t * 1000),
        "creator": sh(&r["creator"]),
        "creator_bought_pct": r["creator_bought_pct"],
        "first_minute": {"buyers": fm["buyers"], "bought_pct": fm["bought_pct"],
                         "transactions": fm["transactions"], "transactions_read": fm["read"]},
        "snipers": {"what": format!("buys in the first {SNIPER_SLOTS} slots, the creator left out"),
                    "wallets": r["snipers"]["wallets"], "bought_pct": r["snipers"]["bought_pct"]},
        "funding_clusters": clusters,
        "top_buyers": top,
        "note": "Shares are of the coin's 1,000,000,000 tokens. A funder is the wallet that sent each buyer its first SOL. A shared funder is a fact about the chain, not proof of who anyone is: an exchange's wallet funds many people. Never call anyone a scammer or say who they are.",
    })
}

/// The chain links under the answer: the coin, the creator, the top buyers.
fn links_of(r: &Value, pool: Option<&str>, symbol: Option<&str>) -> Value {
    let mut v = vec![
        json!({"label": symbol.map_or("The coin".to_string(), |s| format!("${s}")),
                            "pool": pool, "mint": r["mint"]}),
    ];
    if let Some(c) = r["creator"].as_str() {
        v.push(json!({"label": format!("Creator {}", short(c)), "wallet": c}));
    }
    for b in r["top_buyers"].as_array().into_iter().flatten().take(6) {
        if let Some(w) = b["wallet"].as_str() {
            v.push(json!({"label": short(w), "wallet": w}));
        }
    }
    json!(v)
}

pub async fn lookup(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let pg = &cx.svc.store.pg;
    let now = cx.now;
    let asked = input["mint"].as_str().unwrap_or("").trim().to_string();
    if !crate::community::is_address(&asked) {
        return Err("That isn't a Solana address; use find_coin with the symbol first.".into());
    }
    if cx.own(&asked) {
        return Err(crate::community::facts::own().into());
    }
    if let Some(t) = super::majors::find(&asked) {
        return Err(Miss::from(format!(
            "That's {}, one of the major tokens: it didn't start on pump.fun.",
            t.symbol
        )));
    }
    // A graduate's pool stands for its coin.
    let (mint, pool, symbol) = match cs::graduation(pg, &asked).await.map_err(tools::internal)? {
        Some(g) => (g.mint.clone(), Some(g.pool.clone()), g.symbol.clone()),
        None => match store::graduate_of_mint(pg, &asked)
            .await
            .map_err(tools::internal)?
        {
            Some(g) => (g.mint.clone(), Some(g.pool.clone()), g.symbol.clone()),
            None => (asked.clone(), None, None),
        },
    };
    if cx.own(&mint) {
        return Err(crate::community::facts::own().into());
    }
    let symbol = symbol
        .map(|s| super::clean(&s, 16))
        .filter(|s| !s.is_empty());
    let settings = crate::settings::load(pg).await.map_err(tools::internal)?;
    let per_day = settings.i64("community.ask.origins_per_day").max(0);
    let per_wallet = settings.i64("community.ask.origins_per_wallet").max(0);
    let out = |body: Value, outcome: &'static str, series: Option<Value>| Out {
        body,
        kind: "coin",
        reference: pool.clone(),
        label: match &symbol {
            Some(s) => format!("${s}'s first buyers"),
            None => "The coin's first buyers".into(),
        },
        series,
        outcome,
        coins: pool.iter().cloned().collect(),
    };
    let take = store::take_origin(
        pg,
        &mint,
        cx.wallet,
        now,
        per_day,
        per_wallet,
        Duration::minutes(STALE_MIN),
    )
    .await
    .map_err(tools::internal)?;
    let done = |r: &Value, cached: bool| {
        let mut b = body_of(r, symbol.as_deref());
        b["cached"] = json!(cached);
        tools::humanize(&mut b, now);
        b
    };
    match take {
        Take::Known(o) if o.state == "done" => {
            let r = o.result.unwrap_or(Value::Null);
            let links = links_of(&r, pool.as_deref(), symbol.as_deref());
            return Ok(out(
                done(&r, true),
                tools::FOUND,
                Some(json!({"links": links})),
            ));
        }
        Take::Known(o) if o.state == "running" => {
            return Ok(out(
                json!({"note": "The brain is reading this coin's first transactions now; ask again in a minute."}),
                tools::TOO_LITTLE,
                None,
            ));
        }
        Take::Known(_) => {
            return Err(Miss::from(
                "The brain couldn't read this coin's first transactions today; it can try again tomorrow (UTC).",
            ));
        }
        Take::SiteFull => {
            return Err(Miss::from(format!(
                "The brain traces at most {per_day} new coins' first buyers a UTC day for the whole site, and today's are used; coins it already traced still answer. It resets at 00:00 UTC."
            )));
        }
        Take::WalletFull => {
            return Err(Miss::from(format!(
                "A wallet can have at most {per_wallet} new coins traced a UTC day, and yours are used; coins already traced still answer. It resets at 00:00 UTC."
            )));
        }
        Take::Taken => {}
    }
    let Some(r) = cx.c.check.reader().cloned() else {
        let _ = store::finish_origin(pg, &mint, "failed", None, &json!([]), 0, now).await;
        return Err(Miss::error(
            "The brain isn't reading Solana right now, so it can't trace this coin.",
        ));
    };
    // Read in its own task: kept even when the answer can't wait for it.
    let (svc, m) = (cx.svc.clone(), mint.clone());
    let task = tokio::spawn(async move {
        let res = read(&svc, &r, &m, now).await;
        let pg = &svc.store.pg;
        match &res {
            Ok((v, ev, n)) => {
                let _ = store::finish_origin(pg, &m, "done", Some(v), &json!(ev), *n, now).await;
            }
            Err((e, ev, n)) => {
                tracing::warn!(error = %e, "ask: a coin's origins couldn't be read");
                let _ = store::finish_origin(pg, &m, "failed", None, &json!(ev), *n, now).await;
            }
        }
        res.map(|(v, _, _)| v).map_err(|(e, _, _)| e)
    });
    match tokio::time::timeout(WAIT, task).await {
        Ok(Ok(Ok(v))) => {
            let links = links_of(&v, pool.as_deref(), symbol.as_deref());
            Ok(out(
                done(&v, false),
                tools::FOUND,
                Some(json!({"links": links})),
            ))
        }
        Ok(Ok(Err(ReadError::Paused))) => Err(Miss::from(
            "Today's allowance for reading Solana is used up, so the coin can't be traced until 00:00 UTC.",
        )),
        Ok(Ok(Err(ReadError::Failed(e)))) => Err(tools::internal(e)),
        Ok(Err(e)) => Err(tools::internal(e)),
        Err(_) => Ok(out(
            json!({"note": "The brain is still reading this coin's first transactions; ask again in a minute."}),
            tools::TOO_LITTLE,
            None,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tx(
        slot: u64,
        payer: &str,
        tokens: &[(&str, i64, i64)],
        sol: &[(&str, i64, i64)],
        mint: &str,
    ) -> Value {
        let mut keys: Vec<&str> = vec![payer];
        for (k, _, _) in sol {
            if !keys.contains(k) {
                keys.push(k);
            }
        }
        let pre: Vec<i64> = keys
            .iter()
            .map(|k| sol.iter().find(|(x, _, _)| x == k).map_or(1_000, |s| s.1))
            .collect();
        let post: Vec<i64> = keys
            .iter()
            .map(|k| sol.iter().find(|(x, _, _)| x == k).map_or(1_000, |s| s.2))
            .collect();
        let bal = |i: usize, o: &str, a: i64| json!({"accountIndex": i, "mint": mint, "owner": o, "uiTokenAmount": {"amount": a.to_string()}});
        json!({"slot": slot, "blockTime": 100 + slot as i64, "meta": {"err": null,
               "preBalances": pre, "postBalances": post,
               "preTokenBalances": tokens.iter().enumerate().map(|(i, (o, a, _))| bal(i, o, *a)).collect::<Vec<_>>(),
               "postTokenBalances": tokens.iter().enumerate().map(|(i, (o, _, b))| bal(i, o, *b)).collect::<Vec<_>>()},
               "transaction": {"message": {"accountKeys": keys}}})
    }

    #[test]
    fn buyers_snipers_and_clusters_come_from_the_first_transactions() {
        let mint = "M";
        let curve = "CURVE";
        let t = |slot, w: &str, n: i64| {
            tx(
                slot,
                w,
                &[
                    (curve, 10_000_000_000_000_000, 10_000_000_000_000_000 - n),
                    (w, 0, n),
                ],
                &[],
                mint,
            )
        };
        let txs: Vec<Tx> = [
            t(100, "creator", 30_000_000_000_000),
            t(100, "a", 50_000_000_000_000),
            t(101, "b", 40_000_000_000_000),
            t(102, "c", 20_000_000_000_000),
            t(110, "d", 10_000_000_000_000),
        ]
        .iter()
        .filter_map(|v| tx_of(v, mint))
        .collect();
        let b = buyers(&txs, curve);
        assert_eq!(b[0].wallet, "a");
        assert_eq!(b.len(), 5);
        let funders: HashMap<String, Option<String>> = [
            ("a", Some("F")),
            ("b", Some("F")),
            ("c", Some("creator")),
            ("d", None),
            ("creator", Some("creator-funder")),
        ]
        .iter()
        .map(|(w, f)| (w.to_string(), f.map(String::from)))
        .collect();
        let r = summarize(mint, &txs, 5, (100, 200), curve, &funders);
        assert_eq!(r["creator"], "creator");
        assert_eq!(r["creator_bought_pct"], 3.0);
        assert_eq!(r["first_minute"]["buyers"], 5);
        assert_eq!(r["first_minute"]["bought_pct"], 15.0);
        // Slots 100–102: a, b and c (the creator left out).
        assert_eq!(r["snipers"]["wallets"], 3);
        assert_eq!(r["snipers"]["bought_pct"], 11.0);
        assert_eq!(r["clusters"].as_array().unwrap().len(), 1);
        assert_eq!(r["clusters"][0]["n"], 2);
        assert_eq!(r["clusters"][0]["bought_pct"], 9.0);
        let body = body_of(&r, Some("ABC"));
        assert_eq!(
            body["funding_clusters"][0]["words"],
            "2 wallets funded by the same wallet bought 9% in the first minute"
        );
        assert_eq!(body["top_buyers"][0]["wallet"], "a");
        let s = serde_json::to_string(&body).unwrap();
        assert!(!s.contains("creator-funder"));
    }

    #[test]
    fn a_funder_is_who_sent_the_first_sol() {
        let v = tx(
            5,
            "FUNDER",
            &[],
            &[("FUNDER", 10_000_000, 4_000_000), ("W", 0, 5_995_000)],
            "M",
        );
        let t = tx_of(&v, "M").unwrap();
        assert_eq!(funder_in(&t, "W").as_deref(), Some("FUNDER"));
        // Its first transaction sent SOL out: no funder known.
        let v = tx(
            5,
            "W",
            &[],
            &[("W", 10_000_000, 4_000_000), ("X", 0, 5_995_000)],
            "M",
        );
        assert_eq!(funder_in(&tx_of(&v, "M").unwrap(), "W"), None);
        assert!(curve_of("31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump").is_some());
        assert_eq!(
            short("31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump"),
            "31Y7…pump"
        );
    }
}
