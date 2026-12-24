//! What the five questions need from Solana (docs/ownership-2.md §7e),
//! about 200 to 350 credits a coin: the pool's latest trades, the mint and
//! its fee split, the coin's creation and first buyers with the payments
//! before them, the pool's liquidity shares, and who may change the programs
//! of its locks. A read that fails leaves its answer "not read".

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::model::{Inputs, Named};
use super::read::{Ask, Coin, busy, classify};
use super::signals::{self, Creation, Liquidity, Lock, Look, PAID_WITHIN_S, Trade};
use crate::community::forensics::exchanges;
use crate::community::forensics::paths::{self, Flow, SOL_MINT, off_curve};
use crate::community::substance::chain as fees;
use crate::community::{check, live};

/// Pages of the pool's latest trades (100 each).
pub const LATEST_PAGES: usize = 10;
const FIRST_PAGES: usize = 3;
const PAID_PAGES: usize = 3;
/// First buyers whose own payments are read.
pub const BUYERS: usize = 8;
/// Wallets whose round trips are checked against the transactions.
const CHECKED: usize = 3;
const LP_PAGE: usize = 1_000;
const LP_TXS: usize = 20;
const LOCKS: usize = 5;

fn data(v: &Value) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(v["data"][0].as_str()?)
        .ok()
}

async fn tx<A: Ask>(a: &mut A, sig: &str) -> Option<Value> {
    a.ask(
        "getTransaction",
        json!([sig, {"encoding": "json", "commitment": "confirmed",
                     "maxSupportedTransactionVersion": mb_types::MAX_TX_VERSION}]),
    )
    .await
    .filter(|v| !v.is_null())
}

pub(super) async fn look<A: Ask>(a: &mut A, c: &Coin, x: &mut Inputs, done: &mut BTreeSet<String>) {
    let mut l = Look {
        before: c.before.clone(),
        ..Default::default()
    };
    latest(a, c, x, &mut l, done).await;
    accounts(a, c, x, &mut l).await;
    creation(a, c, &mut l).await;
    payments(a, c, x, &mut l, done).await;
    pool_shares(a, c, &mut l).await;
    locks(a, x, &mut l).await;
    // What the brain itself has seen the creator launch.
    if let Some(w) = creator_of(&l) {
        l.launches = a.launches(&w).await;
        let mut others: BTreeSet<String> = BTreeSet::new();
        for f in l.paid_in.iter().chain(l.paid_out.iter()).flatten() {
            others.extend([f.from.clone(), f.to.clone()]);
        }
        others.remove(&w);
        let others: Vec<String> = others.into_iter().collect();
        l.creators = a.creators(&others).await;
    }
    x.look = Some(l);
}

/// Who made the coin: the wallet PumpSwap names (when it is one: a coin that
/// splits its fees names the split instead), else the one that created it.
pub fn creator_of(l: &Look) -> Option<String> {
    l.coin_creator
        .clone()
        .filter(|w| !off_curve(w))
        .or_else(|| l.creation.as_ref().map(|c| c.by.clone()))
}

async fn latest<A: Ask>(
    a: &mut A,
    c: &Coin,
    x: &mut Inputs,
    l: &mut Look,
    done: &mut BTreeSet<String>,
) {
    let mut token = Value::Null;
    let mut ts: Vec<Trade> = vec![];
    for page in 0..LATEST_PAGES {
        let mut p = json!({"mint": c.mint, "limit": 100, "sortOrder": "desc"});
        if !token.is_null() {
            p["paginationToken"] = token.clone();
        }
        let Some(r) = a.ask("getTransfersByAddress", json!([c.pool, p])).await else {
            x.unread += 1;
            if page == 0 {
                return;
            }
            break;
        };
        for f in Flow::all(&r) {
            let buy = f.from == c.pool;
            let wallet = if buy { f.to } else { f.from };
            if !wallet.is_empty() && f.mint == c.mint {
                ts.push(Trade {
                    wallet,
                    buy,
                    amount: f.amount,
                    at: f.at,
                    sig: f.sig,
                });
            }
        }
        token = r["paginationToken"].clone();
        if token.is_null() {
            break;
        }
    }
    let ls = signals::loops(&ts);
    classify(a, x, &ls.keys().cloned().collect(), done).await;
    let mut by: Vec<_> = ls
        .iter()
        .filter(|(w, _)| !x.named.contains_key(*w) && !off_curve(w))
        .collect();
    by.sort_by(|p, q| q.1.amount.cmp(&p.1.amount).then(p.0.cmp(q.0)));
    for (w, lo) in by.into_iter().take(CHECKED) {
        let Some(sig) = lo.txs.first() else { continue };
        let ok = match tx(a, sig).await {
            Some(v) => {
                let d = paths::decode(&v);
                let moved = d.deltas.contains_key(&(w.clone(), c.mint.clone()));
                d.ok && (moved || d.signers.contains(w))
            }
            None => {
                x.unread += 1;
                continue;
            }
        };
        // The brain's own decode doesn't show this wallet trading there:
        // someone else's trades, never named as its own.
        if !ok {
            l.doubted.insert(w.clone());
        }
    }
    l.latest = Some(ts);
}

/// The mint, the fee split and the pool, in one or two reads.
async fn accounts<A: Ask>(a: &mut A, c: &Coin, x: &mut Inputs, l: &mut Look) {
    match a
        .ask(
            "getMultipleAccounts",
            json!([[c.mint], {"encoding": "jsonParsed", "commitment": "confirmed"}]),
        )
        .await
    {
        Some(r) if !r["value"][0].is_null() => l.mint = Some(r["value"][0].clone()),
        _ => x.unread += 1,
    }
    let config = fees::sharing_config(&c.mint);
    let lp = check::lp_mint(&c.pool);
    let (Some(config), Some(lp)) = (config, lp) else {
        return;
    };
    let Some(r) = a
        .ask(
            "getMultipleAccounts",
            json!([[config, c.pool, lp], {"encoding": "base64", "commitment": "confirmed"}]),
        )
        .await
    else {
        x.unread += 1;
        return;
    };
    let v = &r["value"];
    if let Some(p) = Some(&v[1])
        .filter(|p| p["owner"] == live::PUMPSWAP_PROGRAM)
        .and_then(data)
        .and_then(|d| mb_perceive::solana::pumpswap::decode_pool(&d))
    {
        l.coin_creator = p.coin_creator.map(|k| k.to_string());
        if let Some(left) =
            data(&v[2]).and_then(|d| Some(u64::from_le_bytes(d.get(36..44)?.try_into().ok()?)))
        {
            l.lp = Some((p.lp_supply, left));
        }
    }
    // An answer without the list says nothing about the split.
    if !v.is_array() {
        return;
    }
    let first = fees::fees_of(&c.mint, &config, &json!({"value": v[0]}), None);
    l.fees = match first {
        None if v[0].is_null() => Some(None),
        // There, but not in a form the brain knows.
        None => None,
        Some(f) if f.sharing.shareholders.is_empty() => Some(Some(f)),
        Some(f) => {
            let who: Vec<&String> = f.sharing.shareholders.iter().map(|(k, _)| k).collect();
            let held = a
                .ask(
                    "getMultipleAccounts",
                    json!([who, {"encoding": "base64", "commitment": "confirmed"}]),
                )
                .await;
            let named = held
                .and_then(|h| fees::fees_of(&c.mint, &config, &json!({"value": v[0]}), Some(&h)));
            Some(Some(named.unwrap_or(f)))
        }
    };
}

/// The coin's creation and the first coins out of its bonding curve: the
/// first transfer there is the whole supply being made.
async fn creation<A: Ask>(a: &mut A, c: &Coin, l: &mut Look) {
    let Some(curve) = check::bonding_curve(&c.mint) else {
        return;
    };
    let (mut flows, mut token): (Vec<Flow>, Value) = (vec![], Value::Null);
    for _ in 0..FIRST_PAGES {
        let mut p = json!({"mint": c.mint, "limit": 100, "sortOrder": "asc"});
        if !token.is_null() {
            p["paginationToken"] = token.clone();
        }
        // Part of the first seconds would undercount them.
        let Some(r) = a.ask("getTransfersByAddress", json!([curve, p])).await else {
            return;
        };
        flows.extend(Flow::all(&r));
        token = r["paginationToken"].clone();
        let (Some(first), Some(last)) = (flows.first(), flows.last()) else {
            return;
        };
        if token.is_null() || last.slot > first.slot + signals::FIRST_SLOTS {
            break;
        }
    }
    let Some(made) = flows
        .first()
        .filter(|f| f.from.is_empty() && f.to == curve)
        .cloned()
    else {
        return;
    };
    let Some(v) = tx(a, &made.sig).await else {
        return;
    };
    let d = paths::decode(&v);
    let Some(payer) = d.signers.first().filter(|_| d.ok) else {
        return;
    };
    let by = l
        .coin_creator
        .as_ref()
        .filter(|w| d.signers.contains(w))
        .unwrap_or(payer)
        .clone();
    l.creation = Some(Creation {
        sig: made.sig,
        slot: made.slot,
        at: made.at,
        by,
    });
    l.first = Some(flows);
}

/// SOL a wallet got or sent up to `to`, newest first; `None`: not read.
async fn sol_moves<A: Ask>(
    a: &mut A,
    w: &str,
    way: &str,
    to: i64,
    pages: usize,
) -> Option<(Vec<Flow>, bool)> {
    let (mut out, mut token): (Vec<Flow>, Value) = (vec![], Value::Null);
    for page in 0..pages {
        let mut p = json!({"direction": way, "mint": SOL_MINT, "sortOrder": "desc", "limit": 100,
                           "filters": {"blockTime": {"lte": to}}});
        if !token.is_null() {
            p["paginationToken"] = token.clone();
        }
        let Some(r) = a.ask("getTransfersByAddress", json!([w, p])).await else {
            return (page > 0).then_some((out, true));
        };
        out.extend(Flow::all(&r));
        token = r["paginationToken"].clone();
        if token.is_null() || out.last().is_some_and(|f| f.at < to - PAID_WITHIN_S) {
            return Some((out, false));
        }
    }
    Some((out, true))
}

async fn payments<A: Ask>(
    a: &mut A,
    c: &Coin,
    x: &mut Inputs,
    l: &mut Look,
    done: &mut BTreeSet<String>,
) {
    let (Some(made), Some(first)) = (l.creation.clone(), l.first.clone()) else {
        return;
    };
    let Some(curve) = check::bonding_curve(&c.mint) else {
        return;
    };
    let near: BTreeSet<String> = first
        .iter()
        .filter(|f| f.slot <= made.slot + signals::FIRST_SLOTS)
        .map(|f| f.to.clone())
        .chain([made.by.clone()])
        .collect();
    classify(a, x, &near, done).await;
    // The payments made up to the last of the first buys.
    let until = first
        .iter()
        .filter(|f| f.slot <= made.slot + signals::FIRST_SLOTS)
        .map(|f| f.at)
        .max()
        .unwrap_or(made.at);
    match sol_moves(a, &made.by, "out", until, PAID_PAGES).await {
        Some((v, more)) => (l.paid_out, l.paid_more) = (Some(v), more),
        None => x.unread += 1,
    }
    match sol_moves(a, &made.by, "in", made.at, 1).await {
        Some((v, _)) => l.paid_in = Some(v),
        None => x.unread += 1,
    }
    let person = |x: &Inputs, w: &str| x.person(w);
    let buyers = signals::first_buyers(&made, &first, &curve, |w| person(x, w));
    let paid: BTreeSet<String> = signals::paid_first(l, &buyers, |w| person(x, w))
        .into_iter()
        .map(|p| p.wallet)
        .collect();
    let ask: Vec<(String, i64)> = buyers
        .iter()
        .filter(|b| b.wallet != made.by && !paid.contains(&b.wallet))
        .take(BUYERS)
        .map(|b| (b.wallet.clone(), b.at))
        .collect();
    for (w, at) in ask {
        if a.stopped() {
            break;
        }
        match sol_moves(a, &w, "in", at, 1).await {
            Some((v, _)) => {
                l.buyers_in.insert(w, v);
            }
            None => x.unread += 1,
        }
    }
    // Whoever paid the creator and a buyer (or is a creator too) must be
    // someone's wallet, not a service.
    let mut from: BTreeSet<String> = BTreeSet::new();
    for f in l.paid_in.iter().flatten() {
        let also = l.buyers_in.values().flatten().any(|g| g.from == f.from);
        if also && f.amount >= signals::PAID_LAMPORTS && !off_curve(&f.from) {
            from.insert(f.from.clone());
        }
    }
    classify(a, x, &from, done).await;
    for w in from {
        if exchanges::hot_wallet(&w).is_none() && busy(a, x, &w).await {
            l.services.insert(w);
        }
    }
}

/// Every transaction that touched the pool's liquidity shares, but the one
/// that made the pool.
async fn pool_shares<A: Ask>(a: &mut A, c: &Coin, l: &mut Look) {
    let Some(lp) = check::lp_mint(&c.pool) else {
        return;
    };
    let Some(r) = a
        .ask("getSignaturesForAddress", json!([lp, {"limit": LP_PAGE}]))
        .await
    else {
        return;
    };
    let mut sigs: Vec<String> = r
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["err"].is_null())
        .filter_map(|s| s["signature"].as_str().map(String::from))
        .collect();
    let full = r.as_array().is_some_and(|v| v.len() == LP_PAGE);
    if !full {
        sigs.pop();
    }
    l.lp_more = full || sigs.len() > LP_TXS;
    let mut out = vec![];
    for s in sigs.iter().take(LP_TXS) {
        let Some(v) = tx(a, s).await else {
            l.lp_more = true;
            continue;
        };
        if let Some(m) = moved(&v, s, &c.pool, &c.mint) {
            out.push(m);
        }
    }
    out.sort_by(|p, q| p.at.cmp(&q.at).then(p.sig.cmp(&q.sig)));
    l.lp_moves = Some(out);
}

/// A liquidity change in a transaction: the pool's coins and SOL moved the
/// same way (in a swap they move opposite ways).
pub fn moved(v: &Value, sig: &str, pool: &str, mint: &str) -> Option<Liquidity> {
    let d = paths::decode(v);
    let of = |m: &str| {
        d.deltas
            .get(&(pool.to_string(), m.to_string()))
            .copied()
            .unwrap_or(0)
    };
    // The pool account's own rent never moves in a swap or a withdrawal, so
    // its SOL is its wrapped SOL.
    let (coins, lamports) = (of(mint), of(SOL_MINT));
    if !d.ok || coins.signum() * lamports.signum() != 1 {
        return None;
    }
    let before = v["meta"]["preTokenBalances"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["owner"] == pool && b["mint"] == live::WSOL)
        .filter_map(|b| b["uiTokenAmount"]["amount"].as_str()?.parse::<u64>().ok())
        .sum();
    Some(Liquidity {
        sig: sig.to_string(),
        at: v["blockTime"].as_i64().unwrap_or(0),
        lamports,
        before,
        by: d.signers.first().cloned().unwrap_or_default(),
    })
}

/// Stakes and locks among the largest accounts, and who may replace the
/// programs that run them.
async fn locks<A: Ask>(a: &mut A, x: &Inputs, l: &mut Look) {
    let mut found: Vec<(String, u64)> = x
        .holders
        .iter()
        .filter(|(w, _)| x.named.get(w).is_some_and(|n: &Named| n.kind == "locker"))
        .take(LOCKS)
        .cloned()
        .collect();
    found.sort_by_key(|p| std::cmp::Reverse(p.1));
    if found.is_empty() {
        return;
    }
    let programs: Vec<String> = found
        .iter()
        .filter_map(|(w, _)| x.programs.get(w).cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut who: std::collections::BTreeMap<String, Option<String>> = Default::default();
    if let Some(r) = a
        .ask(
            "getMultipleAccounts",
            json!([programs, {"encoding": "base64", "commitment": "confirmed"}]),
        )
        .await
    {
        // An upgradeable program's account names its data account; any
        // other loader's program can't be replaced.
        let mut at: Vec<(String, String)> = vec![];
        for (i, p) in programs.iter().enumerate() {
            let v = &r["value"][i];
            if v["owner"] == UPGRADEABLE {
                if let Some(k) =
                    data(v).and_then(|d| Some(bs58::encode(d.get(4..36)?).into_string()))
                {
                    at.push((p.clone(), k));
                }
            } else if v["owner"] == FIXED {
                who.insert(p.clone(), None);
            }
        }
        let keys: Vec<&String> = at.iter().map(|(_, k)| k).collect();
        if !keys.is_empty()
            && let Some(r) = a
                .ask(
                    "getMultipleAccounts",
                    json!([keys, {"encoding": "base64", "commitment": "confirmed",
                                  "dataSlice": {"offset": 0, "length": 45}}]),
                )
                .await
        {
            for (i, (p, _)) in at.iter().enumerate() {
                if let Some(d) = data(&r["value"][i]).filter(|d| d.len() >= 45) {
                    who.insert(
                        p.clone(),
                        (d[12] == 1).then(|| bs58::encode(&d[13..45]).into_string()),
                    );
                }
            }
        }
    }
    l.locks = found
        .into_iter()
        .map(|(w, n)| Lock {
            name: x
                .project
                .get(&w)
                .cloned()
                .unwrap_or_else(|| x.named[&w].name.clone()),
            pct: n as f64 / x.supply.max(1) as f64 * 100.0,
            authority: x.programs.get(&w).and_then(|p| who.get(p).cloned()),
            address: w,
        })
        .collect();
}

/// Solana's loaders: the one whose programs can be replaced, and the one
/// whose programs never can.
const UPGRADEABLE: &str = "BPFLoaderUpgradeab1e11111111111111111111111";
const FIXED: &str = "BPFLoader2111111111111111111111111111111111";
