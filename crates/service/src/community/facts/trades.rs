//! Your trades against the base rate (staked,
//! private): the signed-in wallet's own PumpSwap buys and sells of coins the
//! brain saw graduate, each coin's first buy set against item 2's base rate
//! at the time of that buy (only what had happened by then), next to what
//! happened to the coin after.
//!
//! - The signed-in wallet only (never a parameter), and only for a wallet
//!   staking at least `community.min_hold_to_watch` MATRIOSHKA (decision B).
//! - Read from Solana through the chain watch's reader (its daily credits):
//!   one page of the wallet's latest signatures, then at most
//!   `community.facts.trades_tx_per_read` of its successful transactions
//!   since the oldest graduation in the lookback window, newest first. A
//!   transaction is a trade when PumpSwap ran in it, the pool of a graduate
//!   the brain recorded is one of its accounts, and the wallet's balance of
//!   that coin changed: tokens in is a buy (the SOL the wallet spent, fees
//!   included), tokens out a sell (the SOL it got).
//! - At most `community.facts.trades_reads_per_day` reads a wallet a UTC day
//!   and `community.facts.trades_reads_site_per_day` for the site (one
//!   transaction under a lock); a read is reused [`FRESH_MIN`] minutes, and
//!   past a cap the last read is used, with when it was taken.
//! - Private: nothing read here goes to the evidence store (whose list and
//!   bodies are public) or to anyone but the wallet. What a read found is
//!   kept in `community_wallet_trades` for that wallet's own views and
//!   forgotten after [`KEEP_DAYS`]. In Ask the evidence is of kind `wallet`
//!   with no reference, so a shared answer masks its amounts.
//! - No judgement words: what was bought and sold, when, and what happened.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Duration, TimeZone, Utc};
use futures_util::future::join_all;
use mb_store::community_facts::{self as store, TradesTake};
use mb_types::MAX_TX_VERSION;
use serde_json::{Value, json};

use super::base_rates::{self, OUTCOME_STAGES, Outcome, Sample};
use super::{FactsError, FactsSettings, coin_name};
use crate::Service;
use crate::community::ask::tools::{self, Ctx, Miss, Out};
use crate::community::ask::viral::STAGES;
use crate::community::live::{self, ReadError, Reader};
use crate::community::{Community, mind};

/// A read is reused this long (minutes).
pub const FRESH_MIN: i64 = 10;
/// A wallet's trades are forgotten after this long (days).
pub const KEEP_DAYS: i64 = 2;
/// Signatures listed per read (one page).
pub const SIGNATURES: usize = 1000;
/// Transactions read at once.
const AT_ONCE: usize = 8;

/// One trade of the wallet's.
#[derive(Clone, Debug, PartialEq)]
pub struct Trade {
    pub signature: String,
    pub mint: String,
    pub pool: String,
    pub buy: bool,
    pub at: DateTime<Utc>,
    /// Tokens in (buy) or out (sell), raw.
    pub tokens_raw: u128,
    /// SOL the wallet spent (buy) or got (sell); `None` when the
    /// transaction traded more than one coin.
    pub sol: Option<f64>,
}

impl Trade {
    pub fn to_json(&self) -> Value {
        json!({"signature": self.signature, "mint": self.mint, "pool": self.pool,
               "side": if self.buy { "buy" } else { "sell" },
               "at": self.at.timestamp_millis(), "tokens_raw": self.tokens_raw.to_string(),
               "sol": self.sol})
    }

    pub fn from_json(v: &Value) -> Option<Trade> {
        Some(Trade {
            signature: v["signature"].as_str()?.to_string(),
            mint: v["mint"].as_str()?.to_string(),
            pool: v["pool"].as_str()?.to_string(),
            buy: v["side"].as_str()? == "buy",
            at: Utc.timestamp_millis_opt(v["at"].as_i64()?).single()?,
            tokens_raw: v["tokens_raw"].as_str()?.parse().ok()?,
            sol: v["sol"].as_f64(),
        })
    }
}

/// The wallet's change of each coin in a transaction (raw), and of SOL
/// (lamports, its wrapped SOL counted in).
pub fn changes(tx: &Value, wallet: &str) -> (HashMap<String, i128>, i128) {
    let mut tokens: HashMap<String, i128> = HashMap::new();
    for (side, sign) in [("preTokenBalances", -1i128), ("postTokenBalances", 1)] {
        for b in tx["meta"][side].as_array().into_iter().flatten() {
            if b["owner"].as_str() != Some(wallet) {
                continue;
            }
            let (Some(mint), Some(amount)) = (
                b["mint"].as_str(),
                b["uiTokenAmount"]["amount"]
                    .as_str()
                    .and_then(|a| a.parse::<i128>().ok()),
            ) else {
                continue;
            };
            *tokens.entry(mint.to_string()).or_default() += sign * amount;
        }
    }
    let wsol = tokens.remove(live::WSOL).unwrap_or(0);
    let keys = live::account_keys(tx);
    let lamports = keys
        .iter()
        .position(|k| k == wallet)
        .and_then(|i| {
            let a = tx["meta"]["preBalances"][i].as_i64()?;
            let b = tx["meta"]["postBalances"][i].as_i64()?;
            Some((b - a) as i128)
        })
        .unwrap_or(0);
    tokens.retain(|_, d| *d != 0);
    (tokens, lamports + wsol)
}

/// The wallet's trades in one transaction, among the graduates `grads`
/// (mint → pool).
pub fn trades_in(
    tx: &Value,
    signature: &str,
    wallet: &str,
    grads: &HashMap<String, String>,
) -> Vec<Trade> {
    if tx.is_null() || !tx["meta"]["err"].is_null() {
        return vec![];
    }
    let keys = live::account_keys(tx);
    if !keys.iter().any(|k| k == live::PUMPSWAP_PROGRAM) {
        return vec![];
    }
    let Some(at) = tx["blockTime"]
        .as_i64()
        .and_then(|t| Utc.timestamp_opt(t, 0).single())
    else {
        return vec![];
    };
    let (tokens, sol) = changes(tx, wallet);
    let hits: Vec<(&String, &i128, &String)> = tokens
        .iter()
        .filter_map(|(m, d)| {
            let pool = grads.get(m)?;
            keys.contains(pool).then_some((m, d, pool))
        })
        .collect();
    let one = hits.len() == 1;
    let mut out: Vec<Trade> = hits
        .into_iter()
        .map(|(m, d, pool)| {
            let buy = *d > 0;
            Trade {
                signature: signature.to_string(),
                mint: m.clone(),
                pool: pool.clone(),
                buy,
                at,
                tokens_raw: d.unsigned_abs(),
                sol: one.then(|| (if buy { -sol } else { sol }).max(0) as f64 / 1e9),
            }
        })
        .collect();
    out.sort_by(|a, b| a.mint.cmp(&b.mint));
    out
}

/// What a read found: the trades and what was read.
pub struct Read {
    pub trades: Vec<Trade>,
    pub listed: usize,
    pub read: usize,
    /// More of the wallet's transactions since the window's start than read.
    pub more: bool,
    /// The oldest transaction read (the trades cover from then).
    pub covers_from: Option<DateTime<Utc>>,
}

/// Reads the wallet's latest transactions from Solana (nothing kept as
/// evidence: the wallet's reads are private).
pub async fn read(
    svc: &Service,
    r: &Reader,
    wallet: &str,
    st: &FactsSettings,
    now: DateTime<Utc>,
) -> Result<Read, FactsError> {
    let pg = &svc.store.pg;
    let resets = Some(mind::next_utc_midnight(now));
    let paused = || {
        FactsError::Limit(
            "Today's allowance for reading Solana is used up, so your wallet can't be read until 00:00 UTC.".into(),
            resets,
        )
    };
    let since = store::oldest_graduation(pg, now - Duration::days(st.lookback_days))
        .await?
        .unwrap_or(now);
    let page = r
        .call(
            "getSignaturesForAddress",
            json!([wallet, {"limit": SIGNATURES, "commitment": "confirmed"}]),
            now,
        )
        .await
        .map_err(|e| match e {
            ReadError::Paused => paused(),
            ReadError::Failed(e) => FactsError::Failed(e),
        })?;
    let listed = page.result.as_array().map_or(0, Vec::len);
    let wanted: Vec<String> = page
        .result
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| {
            s["err"].is_null()
                && s["blockTime"]
                    .as_i64()
                    .is_some_and(|t| t >= since.timestamp())
        })
        .filter_map(|s| s["signature"].as_str().map(String::from))
        .collect();
    let more = wanted.len() > st.trades_tx_per_read;
    let sigs: Vec<String> = wanted.into_iter().take(st.trades_tx_per_read).collect();
    let mut txs: Vec<(String, Value)> = vec![];
    for chunk in sigs.chunks(AT_ONCE) {
        let calls = chunk.iter().map(|s| {
            let params = json!([s, {"encoding": "json", "maxSupportedTransactionVersion": MAX_TX_VERSION, "commitment": "confirmed"}]);
            async move { r.call("getTransaction", params, now).await.map(|x| (s.clone(), x.result)) }
        });
        for res in join_all(calls).await {
            match res {
                Ok(x) => txs.push(x),
                Err(ReadError::Paused) => return Err(paused()),
                Err(ReadError::Failed(e)) => return Err(FactsError::Failed(e)),
            }
        }
    }
    let mut mints: HashSet<String> = HashSet::new();
    for (_, tx) in &txs {
        mints.extend(changes(tx, wallet).0.into_keys());
    }
    let mints: Vec<String> = mints.into_iter().collect();
    let grads: HashMap<String, String> = store::graduates_among(pg, &mints)
        .await?
        .into_iter()
        .map(|(m, p, _, _)| (m, p))
        .collect();
    let mut trades: Vec<Trade> = txs
        .iter()
        .flat_map(|(s, tx)| trades_in(tx, s, wallet, &grads))
        .collect();
    trades.sort_by_key(|t| t.at);
    let covers_from = txs
        .iter()
        .filter_map(|(_, tx)| tx["blockTime"].as_i64())
        .min()
        .and_then(|t| Utc.timestamp_opt(t, 0).single());
    Ok(Read {
        trades,
        listed,
        read: txs.len(),
        more,
        covers_from,
    })
}

/// What happened to the coin after the buy: its state at each later look.
fn after_buy(coin: &Sample, buy: DateTime<Utc>, now: DateTime<Utc>) -> Vec<Value> {
    OUTCOME_STAGES
        .iter()
        .filter(|s| {
            STAGES
                .iter()
                .find(|x| x.0 == **s)
                .is_some_and(|x| coin.g.graduated_at + Duration::minutes(x.1) > buy)
        })
        .filter_map(|s| {
            let words = STAGES.iter().find(|x| x.0 == *s)?.2;
            let (state, k) = match coin.outcome(s, now) {
                Outcome::Alive(k) => ("alive", k),
                Outcome::Dying(k) => ("dying", k),
                Outcome::Dead(k) => ("dead", k),
                Outcome::NotKnown => return None,
            };
            Some(json!({"at": words, "state": state, "kept_pct": (k * 10.0).round() / 10.0}))
        })
        .collect()
}

/// The answer from a read's trades: per coin, its buys and sells, the base
/// rate when it was first bought, and what happened to it after.
pub async fn answer(
    svc: &Service,
    c: &Community,
    trades: &[Trade],
    meta: &Value,
    coin: Option<&str>,
    now: DateTime<Utc>,
) -> Result<Value, FactsError> {
    let pg = &svc.store.pg;
    let st = FactsSettings::load(pg).await?;
    let all = super::samples(svc, c, st.lookback_days).await?;
    let ours = super::ours(svc, c).await?;
    let mut by: BTreeMap<String, Vec<&Trade>> = BTreeMap::new();
    for t in trades
        .iter()
        .filter(|t| !ours.contains(&t.mint) && !ours.contains(&t.pool))
    {
        if coin.is_some_and(|c| c != t.mint && c != t.pool) {
            continue;
        }
        by.entry(t.mint.clone()).or_default().push(t);
    }
    let mut coins = vec![];
    let (mut sol_in, mut sol_out, mut more_back) = (0.0, 0.0, 0usize);
    for (mint, ts) in &by {
        let pool = &ts[0].pool;
        let sample = match all.iter().find(|s| &s.g.pool == pool) {
            Some(s) => Some(s.clone()),
            None => super::graduate(svc, c, pool).await.ok().flatten(),
        };
        let Some(sample) = sample else { continue };
        let buys: Vec<&&Trade> = ts.iter().filter(|t| t.buy).collect();
        let sells: Vec<&&Trade> = ts.iter().filter(|t| !t.buy).collect();
        let s_in: f64 = buys.iter().filter_map(|t| t.sol).sum();
        let s_out: f64 = sells.iter().filter_map(|t| t.sol).sum();
        sol_in += s_in;
        sol_out += s_out;
        if s_out > s_in && !buys.is_empty() {
            more_back += 1;
        }
        let first_buy = buys.first().map(|t| t.at);
        let rate = first_buy.map(|t| base_rates::base_rate(&all, &sample, t, st.params()));
        let bought: u128 = buys.iter().map(|t| t.tokens_raw).sum();
        let sold: u128 = sells.iter().map(|t| t.tokens_raw).sum();
        let name = coin_name(sample.g.symbol.as_deref(), pool);
        coins.push(json!({
            "coin": name,
            "pool": pool,
            "mint": mint,
            "buys": buys.len(), "sells": sells.len(),
            "sol_in": (s_in * 1e4).round() / 1e4, "sol_out": (s_out * 1e4).round() / 1e4,
            "sold_all_bought_here": (!buys.is_empty()).then_some(sold >= bought),
            "first_buy_at": first_buy.map(|t| t.timestamp_millis()),
            "first_buy_minutes_after_graduation": first_buy.map(|t| (t - sample.g.graduated_at).num_minutes().max(0)),
            "base_rate_when_bought": rate.as_ref().map(|b| json!({
                "words": b.headline(),
                "matched_at": b.target.as_ref().map(|t| base_rates::look_adj(t.stage)),
                "lookalikes": b.n(),
                "too_few": b.too_few(),
                "outcomes": b.outcomes_json(),
            })),
            "after_the_buy": first_buy.map(|t| after_buy(&sample, t, now)),
            "trades": ts.iter().map(|t| json!({"side": if t.buy { "buy" } else { "sell" }, "at": t.at.timestamp_millis(), "sol": t.sol.map(|s| (s * 1e4).round() / 1e4)})).collect::<Vec<_>>(),
        }));
    }
    let n_trades: usize = by.values().map(Vec::len).sum();
    let words = if coins.is_empty() {
        format!(
            "In the {} latest transactions read from your wallet, the brain found no PumpSwap trades in coins it saw graduate.",
            meta["read"].as_u64().unwrap_or(0)
        )
    } else {
        format!(
            "The brain found {} PumpSwap {} in {} {} it saw graduate, in your wallet's latest {} transactions: {} SOL in and {} SOL out across them; in {} of them more SOL came back than went in.",
            n_trades,
            if n_trades == 1 { "trade" } else { "trades" },
            coins.len(),
            if coins.len() == 1 { "coin" } else { "coins" },
            meta["read"].as_u64().unwrap_or(0),
            mind::sol_words(sol_in),
            mind::sol_words(sol_out),
            more_back
        )
    };
    Ok(json!({
        "found": !coins.is_empty(),
        "words": words,
        "coins": coins,
        "transactions_read": meta["read"],
        "transactions_listed": meta["listed"],
        "more_not_read": meta["more"],
        "covers_from": meta["covers_from"],
        "read_at": meta["read_at"],
        "definitions": crate::community::ask::viral::DEFINITIONS,
        "note": "The holder's own trades, private to them. SOL in includes fees; only the transactions read are counted. Each coin's base rate is what had happened to past graduates like it by the time of the first buy, never a forecast. Facts only: never judge the trades, never advise.",
    }))
}

/// An own copy has no signed-in wallet whose trades these would be.
const NO_WALLET: &str =
    "This copy of the brain has no wallet signed in, so there are no trades of yours to read.";

/// The wallet's trades: the last read if fresh (or past a cap), else read
/// now within the caps. `read_now: false` never reads (the page's first
/// view). The answer's `meta` (`read_at`, `reads_left`, `fresh`).
pub async fn trades_of(
    svc: &Service,
    c: &Community,
    wallet: &str,
    staked: f64,
    read_now: bool,
    now: DateTime<Utc>,
) -> Result<(Vec<Trade>, Value), FactsError> {
    let pg = &svc.store.pg;
    let st = FactsSettings::load(pg).await?;
    if !c.has_token() {
        return Err(FactsError::Stake(NO_WALLET.into()));
    }
    if !crate::community::access::weigh(c, wallet, Some(staked), st.min_stake, true).ok() {
        return Err(FactsError::Stake(crate::community::site::tformat!(
            "Your trades against the base rate are for holders who stake at least {} MATRIOSHKA.",
            mind::thousands(st.min_stake)
        )));
    }
    let _ = store::prune_trades(pg, now - Duration::days(KEEP_DAYS)).await;
    let known = store::trades(pg, wallet).await?;
    let reads_today = known
        .as_ref()
        .filter(|k| k.day == now.date_naive())
        .map_or(0, |k| k.reads);
    let last = known
        .as_ref()
        .and_then(|k| k.at.map(|t| (t, k.result.clone())));
    let parse = |r: &Value| -> Vec<Trade> {
        r["trades"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Trade::from_json)
            .collect()
    };
    let meta_of = |r: &Value, at: DateTime<Utc>, reads: i32, fresh: bool| {
        json!({"read": r["read"], "listed": r["listed"], "more": r["more"], "covers_from": r["covers_from"],
               "read_at": at.timestamp_millis(), "fresh": fresh,
               "reads_left": (st.trades_reads_per_wallet - reads).max(0)})
    };
    if let Some((t, r)) = &last
        && (now - *t < Duration::minutes(FRESH_MIN) || !read_now)
    {
        return Ok((
            parse(r),
            meta_of(r, *t, reads_today, now - *t < Duration::minutes(FRESH_MIN)),
        ));
    }
    if !read_now {
        return Ok((
            vec![],
            json!({"read": null, "reads_left": (st.trades_reads_per_wallet - reads_today).max(0)}),
        ));
    }
    let Some(r) = c.check.reader() else {
        return Err(FactsError::Off);
    };
    let resets = Some(mind::next_utc_midnight(now));
    match store::take_trades_read(
        pg,
        wallet,
        now.date_naive(),
        st.trades_reads_per_wallet,
        st.trades_reads_site,
    )
    .await?
    {
        TradesTake::Taken(n) => {
            let x = read(svc, r, wallet, &st, now).await?;
            let result = json!({
                "trades": x.trades.iter().map(Trade::to_json).collect::<Vec<_>>(),
                "read": x.read, "listed": x.listed, "more": x.more,
                "covers_from": x.covers_from.map(|t| t.timestamp_millis()),
            });
            store::put_trades(pg, wallet, now, &result, &json!([])).await?;
            Ok((x.trades, meta_of(&result, now, n, true)))
        }
        cap => match last {
            Some((t, r)) => {
                let mut m = meta_of(&r, t, reads_today, false);
                m["capped"] = json!(true);
                Ok((parse(&r), m))
            }
            None => Err(FactsError::Limit(
                if cap == TradesTake::WalletFull {
                    format!(
                        "A wallet's trades are read from Solana at most {} times a UTC day; it starts again at 00:00 UTC.",
                        st.trades_reads_per_wallet
                    )
                } else {
                    "Today's reads of wallets' trades for the whole site are used; it starts again at 00:00 UTC.".into()
                },
                resets,
            )),
        },
    }
}

pub async fn lookup(cx: &mut Ctx<'_>) -> Result<Out, Miss> {
    if cx.wallet == crate::community::access::OWNER {
        return Err(crate::community::access::NO_WALLET.into());
    }
    if !crate::community::is_address(cx.wallet) {
        return Err("This needs a signed-in wallet.".into());
    }
    let (trades, meta) = trades_of(cx.svc, cx.c, cx.wallet, cx.staked, true, cx.now)
        .await
        .map_err(FactsError::miss)?;
    let mut body = answer(cx.svc, cx.c, &trades, &meta, None, cx.now)
        .await
        .map_err(FactsError::miss)?;
    if meta["capped"] == true {
        body["capped"] = json!("Today's reads of your wallet are used, so this is the last read.");
    }
    // The model reads coins by name: the full addresses stay out of it.
    for c in body["coins"].as_array_mut().into_iter().flatten() {
        if let Some(o) = c.as_object_mut() {
            o.remove("pool");
            o.remove("mint");
        }
    }
    tools::humanize(&mut body, cx.now);
    let found = body["found"] == true;
    Ok(Out {
        outcome: if found { tools::FOUND } else { tools::EMPTY },
        body,
        // The holder's own wallet: no reference, so a shared answer shows no
        // wallet and masks its amounts.
        kind: "wallet",
        reference: None,
        label: "Your trades".into(),
        series: None,
        coins: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WALLET: &str = "Wa11et1111111111111111111111111111111111111";

    fn tx(keys: &[&str], sol: (i64, i64), tokens: &[(&str, &str, i64, i64)]) -> Value {
        let bal = |i: usize, (o, m, a): (&str, &str, i64)| json!({"accountIndex": i, "mint": m, "owner": o, "uiTokenAmount": {"amount": a.to_string()}});
        json!({"blockTime": 1_797_600_000, "slot": 5, "meta": {"err": null,
            "preBalances": [sol.0], "postBalances": [sol.1],
            "preTokenBalances": tokens.iter().enumerate().map(|(i, t)| bal(i, (t.0, t.1, t.2))).collect::<Vec<_>>(),
            "postTokenBalances": tokens.iter().enumerate().map(|(i, t)| bal(i, (t.0, t.1, t.3))).collect::<Vec<_>>()},
            "transaction": {"message": {"accountKeys": keys}}})
    }

    #[test]
    fn a_buy_and_a_sell_read_from_the_wallets_balances() {
        let grads: HashMap<String, String> = [("MINT".to_string(), "POOL".to_string())].into();
        // A buy: 0.5 SOL (and fees) out, 1,000 tokens in.
        let b = tx(
            &[WALLET, "POOL", live::PUMPSWAP_PROGRAM],
            (2_000_000_000, 1_495_000_000),
            &[
                (WALLET, "MINT", 0, 1_000_000_000),
                ("POOL", "MINT", 5_000_000_000, 4_000_000_000),
            ],
        );
        let t = trades_in(&b, "S1", WALLET, &grads);
        assert_eq!(t.len(), 1);
        assert!(t[0].buy);
        assert_eq!(t[0].tokens_raw, 1_000_000_000);
        assert!((t[0].sol.unwrap() - 0.505).abs() < 1e-9);
        // A sell paid in wrapped SOL to the wallet's own account.
        let s = tx(
            &[WALLET, "POOL", live::PUMPSWAP_PROGRAM],
            (1_000_000_000, 999_995_000),
            &[
                (WALLET, "MINT", 1_000_000_000, 0),
                (WALLET, live::WSOL, 0, 300_000_000),
            ],
        );
        let t = trades_in(&s, "S2", WALLET, &grads);
        assert!(!t[0].buy);
        assert!((t[0].sol.unwrap() - 0.299995).abs() < 1e-9);
        // Round trip through JSON (what is kept).
        assert_eq!(Trade::from_json(&t[0].to_json()).as_ref(), Some(&t[0]));
        // Not PumpSwap, or not a graduate's pool, or failed: no trade.
        let other = tx(&[WALLET, "POOL"], (1, 0), &[(WALLET, "MINT", 0, 5)]);
        assert!(trades_in(&other, "S3", WALLET, &grads).is_empty());
        let unknown = tx(
            &[WALLET, "ELSE", live::PUMPSWAP_PROGRAM],
            (1, 0),
            &[(WALLET, "MINT", 0, 5)],
        );
        assert!(trades_in(&unknown, "S4", WALLET, &grads).is_empty());
        let mut failed = b.clone();
        failed["meta"]["err"] = json!({"InstructionError": [0, "Custom"]});
        assert!(trades_in(&failed, "S5", WALLET, &grads).is_empty());
    }
}
