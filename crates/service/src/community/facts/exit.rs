//! Exit math: what selling an amount of a coin
//! into its PumpSwap pool now would return and how far it would move the
//! price, from the pool's live reserves and PumpSwap's fees, with the
//! program's own integer math (`mb_engine::amm::sell`, checked against the
//! real program in venue-check).
//!
//! - One read: a getMultipleAccounts of the pool, its two vaults, the coin's
//!   mint and PumpSwap's fee and global configs (a pool the brain hasn't
//!   recorded is read first for its vaults). Reused [`FRESH`]; counted
//!   against the chain watch's daily credits and
//!   `community.facts.exit_reads_per_day`; every answer kept as evidence.
//! - Fees as the brain derives them for its own trades: the fee config's
//!   market-cap tier for pump.fun's own (canonical) pools, the flat fees for
//!   others, the pool's own creator rate where the program allows one, no
//!   creator fee without a creator.
//! - "SOL that can come out before the price halves": the largest sale whose
//!   price after is still at least half the price before (searched with the
//!   same math).
//! - The pool's SOL change over the last hour: from the reserves the brain
//!   recorded, else a look, near an hour ago (else its graduation, for a
//!   coin less than an hour and a quarter old).
//! - `pct` of a holding: the signed-in holder's own balance of the coin,
//!   read once (getTokenAccountsByOwner with the mint), never stored or
//!   shown to anyone else.
//!
//! Wording: "selling 10M tokens now would return about 3.1 SOL and move the
//! price down 18%". Facts, never "you should".

use std::time::Instant;

use chrono::{DateTime, Duration, Utc};
use mb_chain::pumpswap::{GlobalConfig, PoolState};
use mb_contracts::exec::FeeBps;
use mb_engine::amm;
use mb_perceive::solana::pumpswap::{decode_fee_config, market_cap};
use mb_perceive::solana::rpc::parse_multiple_accounts;
use mb_perceive::solana::{read_u64, token_account_amount};
use mb_store::community_facts as store;
use serde_json::{Value, json};

use super::{FactsError, FactsSettings, coin_name};
use crate::Service;
use crate::community::ask::tools::{self, Ctx, Miss, Out};
use crate::community::ask::viral::short;
use crate::community::graduations::{hex, pct_words};
use crate::community::live::{self, ReadError};
use crate::community::{Community, check, mind};

/// A read of a pool is reused this long.
pub const FRESH: std::time::Duration = std::time::Duration::from_secs(10);
/// Pools' live reads kept before the stale ones are dropped.
pub const RESERVES_KEPT: usize = 1024;
/// The fees used when PumpSwap's fee config can't be read (0.30% in all).
pub const DEFAULT_FEES: FeeBps = FeeBps {
    lp: 20,
    protocol: 5,
    creator: 5,
};
/// The sizes shown without an amount: shares of the supply (percent).
pub const SIZES_PCT: [f64; 3] = [0.1, 1.0, 5.0];

/// A pool as read just now.
#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    pub pool: String,
    pub mint: String,
    pub decimals: u8,
    pub base: u64,
    pub quote: u64,
    pub virtual_quote: i64,
    pub supply: u64,
    pub fees: FeeBps,
    /// "tier" (the fee config's market-cap tier), "flat" or "default".
    pub fees_from: &'static str,
    pub slot: u64,
    pub at: DateTime<Utc>,
    pub evidence: Vec<String>,
}

/// One sale's result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sale {
    pub tokens_raw: u64,
    pub sol_out: f64,
    pub fees_sol: f64,
    /// The price after against before (percent, negative: down).
    pub price_move_pct: f64,
}

impl Live {
    fn q_eff(&self) -> f64 {
        self.quote as f64 + self.virtual_quote as f64
    }

    /// The price, SOL per whole token.
    pub fn price(&self) -> Option<f64> {
        (self.base > 0 && self.q_eff() > 0.0)
            .then(|| self.q_eff() / 1e9 / (self.base as f64 / 10f64.powi(self.decimals as i32)))
    }

    pub fn sol(&self) -> f64 {
        self.quote as f64 / 1e9
    }

    /// Selling `tokens_raw` now; `None` if the program would refuse it.
    pub fn sell(&self, tokens_raw: u64) -> Option<Sale> {
        let s = amm::sell(
            tokens_raw,
            self.base,
            self.quote,
            self.virtual_quote,
            self.fees,
        )?;
        let before = self.q_eff() / self.base as f64;
        let after = (s.quote_after as f64 + self.virtual_quote as f64) / s.base_after as f64;
        Some(Sale {
            tokens_raw,
            sol_out: s.amount_out as f64 / 1e9,
            fees_sol: s.fees_quote as f64 / 1e9,
            price_move_pct: (after / before - 1.0) * 100.0,
        })
    }

    /// The largest sale that leaves the price at least half what it is.
    pub fn to_half(&self) -> Option<Sale> {
        let ok = |b: u64| self.sell(b).is_some_and(|s| s.price_move_pct >= -50.0);
        let (mut lo, mut hi) = (0u64, self.base.saturating_mul(2).max(1));
        if !ok(1) {
            return None;
        }
        if ok(hi) {
            return self.sell(hi);
        }
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if ok(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        self.sell(lo)
    }

    /// Whole tokens to raw units.
    pub fn raw(&self, tokens: f64) -> Option<u64> {
        let r = tokens * 10f64.powi(self.decimals as i32);
        (r.is_finite() && r >= 1.0 && r < u64::MAX as f64).then(|| r.round() as u64)
    }

    pub fn whole(&self, raw: u64) -> f64 {
        raw as f64 / 10f64.powi(self.decimals as i32)
    }
}

/// The fees a pool charges, as the brain derives them for its own trades.
pub fn fees_of(
    pool: &PoolState,
    base: u64,
    quote: u64,
    supply: u64,
    fee_config: Option<&[u8]>,
    global: Option<&[u8]>,
) -> (FeeBps, &'static str) {
    let Some(cfg) = fee_config.and_then(decode_fee_config) else {
        return (DEFAULT_FEES, "default");
    };
    let q_eff = quote as i128 + pool.virtual_quote_reserves;
    let (f, from) = if pool.is_canonical() {
        match cfg.tier(market_cap(base, q_eff, supply)) {
            Some(f) => (f, "tier"),
            None => (cfg.flat, "flat"),
        }
    } else {
        (cfg.flat, "flat")
    };
    let mut creator = f.creator_bps;
    if global
        .and_then(GlobalConfig::decode)
        .is_some_and(|g| g.creator_fee_configurable)
        && pool.creator_fee_bps != 0
    {
        creator = pool.creator_fee_bps;
    }
    if pool.coin_creator == solana_address::Address::default() {
        creator = 0;
    }
    let bps = |v: u64| v.min(u16::MAX as u64) as u16;
    (
        FeeBps {
            lp: bps(f.lp_bps),
            protocol: bps(f.protocol_bps),
            creator: bps(creator),
        },
        from,
    )
}

/// 10,000,000 → "10M", 1,500,000 → "1.5M", 250,000 → "250k", 1.2e9 → "1.2B".
pub fn token_words(v: f64) -> String {
    let (n, unit) = if v >= 1e9 {
        (v / 1e9, "B")
    } else if v >= 1e6 {
        (v / 1e6, "M")
    } else if v >= 1e3 {
        (v / 1e3, "k")
    } else {
        (v, "")
    };
    let s = if n >= 100.0 || (n - n.round()).abs() < 0.05 {
        format!("{}", n.round())
    } else if n >= 10.0 {
        format!("{n:.1}")
    } else {
        format!("{:.2}", n)
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    };
    format!("{s}{unit}")
}

/// A price move in words: "down 18%", "down 0.4%".
pub fn move_words(pct: f64) -> String {
    let a = pct.abs();
    let w = if a >= 10.0 {
        format!("{}", a.round())
    } else {
        pct_words(a)
    };
    if pct < 0.0 {
        format!("down {w}%")
    } else {
        format!("up {w}%")
    }
}

/// "selling 10M tokens now would return about 3.1 SOL and move the price
/// down 18%".
pub fn sale_words(tokens: &str, s: &Sale) -> String {
    format!(
        "selling {tokens} tokens now would return about {} SOL and move the price {}",
        mind::sol_words(s.sol_out),
        move_words(s.price_move_pct)
    )
}

fn round_sol(v: f64) -> f64 {
    mind::sol_words(v).replace(',', "").parse().unwrap_or(v)
}

fn sale_json(l: &Live, s: &Sale, label: Option<&str>) -> Value {
    let tokens = l.whole(s.tokens_raw);
    let tw = token_words(tokens);
    let mut v = json!({
        "tokens": tokens.round(),
        "tokens_words": tw,
        "share_of_supply_pct": (l.supply > 0).then(|| ((s.tokens_raw as f64 / l.supply as f64 * 100.0) * 100.0).round() / 100.0),
        "sol_out": round_sol(s.sol_out),
        "fees_sol": (s.fees_sol * 1e4).round() / 1e4,
        "price_move_pct": (s.price_move_pct * 10.0).round() / 10.0,
        "words": sale_words(&tw, s),
    });
    if let Some(x) = label {
        v["what"] = json!(x);
    }
    v
}

/// Reads the pool now (or reuses a read from the last [`FRESH`]).
pub async fn live(
    svc: &Service,
    c: &Community,
    pool: &str,
    now: DateTime<Utc>,
    ip: Option<&str>,
) -> Result<(Live, bool), FactsError> {
    if let Some((at, l)) = c
        .facts
        .reserves
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(pool)
        .cloned()
        && at.elapsed() < FRESH
    {
        return Ok((l, true));
    }
    let pg = &svc.store.pg;
    let Some(r) = c.check.reader() else {
        return Err(FactsError::Off);
    };
    if let Some(ip) = ip
        && let Err(wait) = c.facts.allow_exit(ip, Instant::now())
    {
        return Err(FactsError::Limit(
            "You've asked for many live reads in a few minutes; try again shortly.".into(),
            Some(now + Duration::from_std(wait).unwrap_or(Duration::minutes(10))),
        ));
    }
    let st = FactsSettings::load(pg).await?;
    let resets = Some(mind::next_utc_midnight(now));
    if !store::take_read(pg, now.date_naive(), "exit", st.exit_reads_per_day).await? {
        return Err(FactsError::Limit(
            "The brain has read as many pools live as it may today; it starts again at 00:00 UTC."
                .into(),
            resets,
        ));
    }
    let paused = || {
        FactsError::Limit(
            "Today's allowance for reading Solana is used up; it starts again at 00:00 UTC.".into(),
            resets,
        )
    };
    let mut evidence = vec![];
    let call = async |method: &str, params: Value, evidence: &mut Vec<String>| {
        let res = r
            .call(method, params.clone(), now)
            .await
            .map_err(|e| match e {
                ReadError::Paused => paused(),
                ReadError::Failed(e) => FactsError::Failed(e),
            })?;
        if let Some(h) = live::keep(svc, method, &params, &res, now).await {
            evidence.push(hex(&h));
        }
        Ok::<_, FactsError>(res)
    };
    let (mint, base_vault, quote_vault) = match store::pool_accounts(pg, pool).await? {
        Some((m, b, q, _, _)) => (m, b, q),
        None => {
            let p = json!([pool, {"encoding": "base64", "commitment": "confirmed"}]);
            let res = call("getAccountInfo", p, &mut evidence).await?;
            let state = res.result["value"]["data"][0]
                .as_str()
                .and_then(|b| {
                    use base64::Engine;
                    base64::engine::general_purpose::STANDARD.decode(b).ok()
                })
                .filter(|_| res.result["value"]["owner"] == live::PUMPSWAP_PROGRAM)
                .and_then(|d| PoolState::decode(&d));
            let Some(s) = state.filter(|s| s.quote_mint.to_string() == live::WSOL) else {
                return Err(FactsError::Nothing(
                    "That isn't a PumpSwap pool against SOL, the only kind the brain reads.".into(),
                ));
            };
            (
                s.base_mint.to_string(),
                s.pool_base_token_account.to_string(),
                s.pool_quote_token_account.to_string(),
            )
        }
    };
    if mint == c.cfg.mint {
        return Err(FactsError::Own);
    }
    let keys = vec![
        pool.to_string(),
        base_vault,
        quote_vault,
        mint.clone(),
        mb_chain::pumpswap::ix::fee_config().to_string(),
        mb_chain::pumpswap::ix::global_config().to_string(),
    ];
    let p = json!([keys, {"encoding": "base64", "commitment": "confirmed"}]);
    let res = call("getMultipleAccounts", p, &mut evidence).await?;
    let (slot, accts) = parse_multiple_accounts(&res.result);
    let data = |i: usize| accts.get(i).cloned().flatten().map(|a| a.data);
    let Some(state) = data(0).and_then(|d| PoolState::decode(&d)) else {
        return Err(FactsError::Nothing(
            "Its PumpSwap pool couldn't be read from Solana just now.".into(),
        ));
    };
    let (Some(base), Some(quote), Some(m)) = (
        data(1).and_then(|d| token_account_amount(&d)),
        data(2).and_then(|d| token_account_amount(&d)),
        data(3),
    ) else {
        return Err(FactsError::Nothing(
            "Its pool's reserves couldn't be read from Solana just now.".into(),
        ));
    };
    let supply = read_u64(&m, 36).unwrap_or(0);
    let decimals = m.get(44).copied().unwrap_or(6);
    let (fees, fees_from) = fees_of(
        &state,
        base,
        quote,
        supply,
        data(4).as_deref(),
        data(5).as_deref(),
    );
    let l = Live {
        pool: pool.to_string(),
        mint,
        decimals,
        base,
        quote,
        virtual_quote: state
            .virtual_quote_reserves
            .clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        supply,
        fees,
        fees_from,
        slot,
        at: now,
        evidence,
    };
    let mut kept = c.facts.reserves.lock().unwrap_or_else(|e| e.into_inner());
    // Stale reads go once there are many (TM-51).
    if kept.len() >= RESERVES_KEPT {
        kept.retain(|_, (at, _)| at.elapsed() < FRESH);
    }
    kept.insert(pool.to_string(), (Instant::now(), l.clone()));
    drop(kept);
    Ok((l, false))
}

/// The pool a coin (its pool or mint) trades in, if the brain knows one or
/// pump.fun's own pool for it exists.
pub async fn pool_of(svc: &Service, a: &str) -> anyhow::Result<String> {
    let pg = &svc.store.pg;
    if let Some((pool, _)) = store::graduate_by(pg, a).await? {
        return Ok(pool);
    }
    if let Some(p) = store::pools_of(pg, a).await?.into_iter().next() {
        return Ok(p);
    }
    if store::pool_accounts(pg, a).await?.is_some() {
        return Ok(a.to_string());
    }
    // A mint: pump.fun's own pool for it, else the address as a pool.
    Ok(check::canonical_pool(a).unwrap_or_else(|| a.to_string()))
}

/// The pool's SOL about an hour before `now` (reserves or a look within a
/// quarter hour of it, else its graduation for a young coin).
pub async fn hour_ago(
    svc: &Service,
    l: &Live,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<(DateTime<Utc>, f64, String)>> {
    let pg = &svc.store.pg;
    if let Some(x) =
        store::pool_sol_near(pg, &l.pool, now - Duration::hours(1), Duration::minutes(15)).await?
    {
        return Ok(Some(x));
    }
    if let Some(g) = mb_store::community::graduation(pg, &l.pool).await?
        && now - g.graduated_at <= Duration::minutes(75)
        && g.quote_raw > 0.0
    {
        return Ok(Some((
            g.graduated_at,
            g.quote_raw / 1e9,
            "graduation".into(),
        )));
    }
    Ok(None)
}

/// What the answer says about the last hour.
pub fn hour_json(
    l: &Live,
    then: Option<(DateTime<Utc>, f64, String)>,
    now: DateTime<Utc>,
) -> Value {
    let Some((at, sol, from)) = then else {
        return json!({"words": "The brain has no reading of this pool's SOL from about an hour ago."});
    };
    let change = if sol > 0.0 {
        (l.sol() / sol - 1.0) * 100.0
    } else {
        0.0
    };
    let mins = (now - at).num_minutes().max(1);
    let since = if from == "graduation" {
        format!("since it graduated {} ago", super::age_words(mins))
    } else {
        format!(
            "over the last {}",
            if (50..=70).contains(&mins) {
                "hour".to_string()
            } else {
                super::age_words(mins)
            }
        )
    };
    json!({
        "from_sol": round_sol(sol), "to_sol": round_sol(l.sol()),
        "change_pct": (change * 10.0).round() / 10.0,
        "since": at.timestamp_millis(), "from": from,
        "words": format!("The pool's SOL went from {} to {} {since} ({}{}%).",
            mind::sol_words(sol), mind::sol_words(l.sol()),
            if change < 0.0 { "-" } else { "+" }, pct_words(change.abs())),
    })
}

/// What was asked: an amount of tokens, a share of the holder's own
/// holding, or nothing (a few sizes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Amount {
    Sizes,
    Tokens(f64),
    /// A share (percent) of `held` whole tokens.
    Holding {
        pct: f64,
        held: f64,
    },
}

/// The answer for a pool read just now.
pub fn body(
    l: &Live,
    cached: bool,
    amount: Amount,
    name: &str,
    hour: Value,
) -> Result<Value, FactsError> {
    let mut sales = vec![];
    match amount {
        Amount::Sizes => {
            for p in SIZES_PCT {
                let raw = (l.supply as f64 * p / 100.0).round() as u64;
                if let Some(s) = l.sell(raw) {
                    sales.push(sale_json(
                        l,
                        &s,
                        Some(&format!("{}% of its supply", pct_words(p))),
                    ));
                }
            }
        }
        Amount::Tokens(t) => {
            let raw = l
                .raw(t)
                .ok_or_else(|| FactsError::Nothing("That amount is too small to sell.".into()))?;
            if l.supply > 0 && raw > l.supply {
                return Err(FactsError::Nothing(format!(
                    "That's more than all {} of the coin's tokens.",
                    token_words(l.whole(l.supply))
                )));
            }
            let s = l.sell(raw).ok_or_else(|| {
                FactsError::Nothing(
                    "The pool couldn't take a sale that size: it hasn't enough SOL.".into(),
                )
            })?;
            sales.push(sale_json(l, &s, None));
        }
        Amount::Holding { pct, held } => {
            if held <= 0.0 {
                return Err(FactsError::Nothing(
                    "Your wallet holds none of this coin.".into(),
                ));
            }
            let raw = l.raw(held * pct / 100.0).ok_or_else(|| {
                FactsError::Nothing("That share of your holding is too small to sell.".into())
            })?;
            let s = l.sell(raw).ok_or_else(|| {
                FactsError::Nothing(
                    "The pool couldn't take a sale that size: it hasn't enough SOL.".into(),
                )
            })?;
            sales.push(sale_json(
                l,
                &s,
                Some(&format!("{}% of your holding", pct_words(pct))),
            ));
        }
    }
    let half = l.to_half().map(|s| {
        let tw = token_words(l.whole(s.tokens_raw));
        json!({"tokens": l.whole(s.tokens_raw).round(), "tokens_words": tw, "sol_out": round_sol(s.sol_out),
               "words": format!("about {} SOL can come out (selling about {tw} tokens) before the price halves",
                                mind::sol_words(s.sol_out))})
    });
    let total = l.fees.total() as f64 / 100.0;
    Ok(json!({
        "found": true,
        "coin": name,
        "pool": short(&l.pool),
        "read_at": l.at.timestamp_millis(),
        "reused": cached,
        "slot": l.slot,
        "pool_sol": round_sol(l.sol()),
        "fees_pct": total,
        "fees_from": match l.fees_from {
            "tier" => "PumpSwap's fee for a pool this size",
            "flat" => "PumpSwap's flat fee",
            _ => "PumpSwap's usual fees (its fee settings couldn't be read)",
        },
        "sales": sales,
        "before_price_halves": half,
        "last_hour": hour,
        "note": "From the pool's reserves on Solana just now and PumpSwap's fees, before network fees; other trades move the price all the time. Quote the words as they are. Facts, not advice: never say anyone should sell.",
    }))
}

/// The holder's own balance of `mint` (whole tokens), read now; with the
/// answer's evidence hash.
pub async fn holding(
    svc: &Service,
    c: &Community,
    wallet: &str,
    mint: &str,
    decimals: u8,
    now: DateTime<Utc>,
) -> Result<f64, FactsError> {
    let pg = &svc.store.pg;
    if let Some(v) = c.facts.recent_holding(wallet, mint) {
        return Ok(v);
    }
    let Some(r) = c.check.reader() else {
        return Err(FactsError::Off);
    };
    // The visitor's live reads, then the wallet's, then the site's, before
    // anything is read (SEC-G3).
    if let Some(ip) = crate::community::relay::visit(|v| v.client.clone())
        && let Err(wait) = c.facts.allow_exit(&ip, Instant::now())
    {
        return Err(FactsError::Limit(
            "You've asked for many live reads in a few minutes; try again shortly.".into(),
            Some(now + Duration::from_std(wait).unwrap_or(Duration::minutes(10))),
        ));
    }
    let st = FactsSettings::load(pg).await?;
    let resets = Some(mind::next_utc_midnight(now));
    if !c
        .facts
        .take_holding_read(wallet, now.date_naive(), st.holding_reads_per_wallet)
    {
        return Err(FactsError::Limit(
            "You've had your holding read as many times as one wallet may today; it starts again at 00:00 UTC."
                .into(),
            resets,
        ));
    }
    if !store::take_read(pg, now.date_naive(), "holding", st.holding_reads_per_day).await? {
        return Err(FactsError::Limit(
            "The brain has read as many holdings as it may today; it starts again at 00:00 UTC."
                .into(),
            resets,
        ));
    }
    let params =
        json!([wallet, {"mint": mint}, {"encoding": "jsonParsed", "commitment": "confirmed"}]);
    let res = r
        .call("getTokenAccountsByOwner", params, now)
        .await
        .map_err(|e| match e {
            ReadError::Paused => FactsError::Limit(
                "Today's allowance for reading Solana is used up; it starts again at 00:00 UTC."
                    .into(),
                resets,
            ),
            ReadError::Failed(e) => FactsError::Failed(e),
        })?;
    let raw: u128 = res.result["value"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["account"]["data"]["parsed"]["info"]["mint"] == mint)
        .filter_map(|a| {
            a["account"]["data"]["parsed"]["info"]["tokenAmount"]["amount"]
                .as_str()?
                .parse::<u128>()
                .ok()
        })
        .sum();
    let v = raw as f64 / 10f64.powi(decimals as i32);
    c.facts.keep_holding(wallet, mint, v);
    Ok(v)
}

/// The whole answer for a coin and an amount.
#[allow(clippy::too_many_arguments)]
pub async fn answer(
    svc: &Service,
    c: &Community,
    a: &str,
    tokens: Option<f64>,
    pct: Option<f64>,
    wallet: Option<&str>,
    ip: Option<&str>,
    now: DateTime<Utc>,
) -> Result<(Value, Live), FactsError> {
    let a = super::checked(svc, c, a).await?;
    let pool = pool_of(svc, &a).await?;
    if super::ours(svc, c).await?.contains(&pool) {
        return Err(FactsError::Own);
    }
    let (l, cached) = live(svc, c, &pool, now, ip).await?;
    let amount = match (tokens, pct) {
        (Some(t), _) if t.is_finite() && t > 0.0 => Amount::Tokens(t),
        (Some(_), _) => return Err(FactsError::Nothing("tokens: a positive amount".into())),
        (None, Some(p)) if p.is_finite() && p > 0.0 && p <= 100.0 => {
            let Some(w) = wallet else {
                return Err(FactsError::SignedOut);
            };
            Amount::Holding {
                pct: p,
                held: holding(svc, c, w, &l.mint, l.decimals, now).await?,
            }
        }
        (None, Some(_)) => return Err(FactsError::Nothing("pct: 1 to 100".into())),
        (None, None) => Amount::Sizes,
    };
    let g = mb_store::community::graduation(&svc.store.pg, &pool).await?;
    let name = coin_name(g.as_ref().and_then(|g| g.symbol.as_deref()), &l.mint);
    let hour = hour_json(&l, hour_ago(svc, &l, now).await?, now);
    let mut b = body(&l, cached, amount, &name, hour)?;
    if matches!(amount, Amount::Holding { .. }) {
        b["your_holding"] = json!(true);
    }
    Ok((b, l))
}

pub async fn lookup(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let asked = input["coin"]
        .as_str()
        .or(input["pool"].as_str())
        .or(input["mint"].as_str())
        .unwrap_or("");
    let wallet = crate::community::access::real_wallet(cx.wallet).then_some(cx.wallet);
    let (mut body, l) = answer(
        cx.svc,
        cx.c,
        asked,
        input["tokens"].as_f64(),
        input["pct"].as_f64(),
        wallet,
        None,
        cx.now,
    )
    .await
    .map_err(super::FactsError::miss)?;
    let holding = body["your_holding"] == true;
    let name = body["coin"].as_str().unwrap_or("the coin").to_string();
    tools::humanize(&mut body, cx.now);
    Ok(Out {
        outcome: tools::FOUND,
        body,
        // A share of the holder's own holding is about their wallet: a
        // shared answer masks its amounts.
        kind: if holding { "wallet" } else { "coin" },
        reference: (!holding).then(|| l.pool.clone()),
        label: format!("Selling {name} now"),
        series: Some(json!({"links": [{"label": name, "pool": l.pool, "mint": l.mint}]})),
        coins: vec![l.pool.clone()],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool(base: u64, quote: u64) -> Live {
        Live {
            pool: "P".into(),
            mint: "M".into(),
            decimals: 6,
            base,
            quote,
            virtual_quote: 0,
            supply: 1_000_000_000_000_000,
            fees: FeeBps {
                lp: 20,
                protocol: 5,
                creator: 5,
            },
            fees_from: "default",
            slot: 1,
            at: chrono::Utc::now(),
            evidence: vec![],
        }
    }

    #[test]
    fn a_sale_returns_sol_and_moves_the_price_down() {
        // 200M tokens and 100 SOL in the pool; selling 10M.
        let l = pool(200_000_000_000_000, 100_000_000_000);
        let s = l.sell(l.raw(10_000_000.0).unwrap()).unwrap();
        // Constant product: 100 × 10 / 210 = 4.76 SOL before fees, 0.3% off.
        assert!((s.sol_out - 4.7476).abs() < 0.001, "{}", s.sol_out);
        // Price (100 − 4.76 + LP fee) / 210 against 100 / 200: down about 9.3%.
        assert!((s.price_move_pct + 9.3).abs() < 0.1, "{}", s.price_move_pct);
        assert_eq!(
            sale_words("10M", &s),
            "selling 10M tokens now would return about 4.7 SOL and move the price down 9.3%"
        );
    }

    #[test]
    fn the_price_halves_after_about_four_tenths_of_the_pool() {
        let l = pool(200_000_000_000_000, 100_000_000_000);
        let h = l.to_half().unwrap();
        // b = B(√2 − 1) ≈ 82.8M tokens, SOL out ≈ Q(1 − 1/√2) ≈ 29.3 less fees.
        let tokens = l.whole(h.tokens_raw);
        assert!((tokens - 82_840_000.0).abs() < 200_000.0, "{tokens}");
        assert!((h.sol_out - 29.2).abs() < 0.2, "{}", h.sol_out);
        assert!(h.price_move_pct >= -50.0);
        assert!(l.sell(h.tokens_raw + 1_000_000).unwrap().price_move_pct < -50.0);
    }

    #[test]
    fn amounts_read_plainly_and_the_body_has_no_advice() {
        assert_eq!(token_words(10_000_000.0), "10M");
        assert_eq!(token_words(1_500_000.0), "1.5M");
        assert_eq!(token_words(250_000.0), "250k");
        assert_eq!(token_words(1_200_000_000.0), "1.2B");
        assert_eq!(token_words(12_345_678.0), "12.3M");
        assert_eq!(move_words(-18.24), "down 18%");
        assert_eq!(move_words(-0.42), "down 0.4%");
        let l = pool(200_000_000_000_000, 100_000_000_000);
        let b = body(&l, false, Amount::Sizes, "$ABC", json!(null)).unwrap();
        assert_eq!(b["sales"].as_array().unwrap().len(), 3);
        assert_eq!(b["sales"][1]["tokens_words"], "10M");
        let s = b.to_string().to_lowercase();
        assert!(
            !s.contains("you should") && !s.contains("would fall"),
            "{s}"
        );
        assert!(
            b["before_price_halves"]["words"]
                .as_str()
                .unwrap()
                .ends_with("before the price halves")
        );
        // Too much: more than the supply.
        assert!(body(&l, false, Amount::Tokens(2e9), "$ABC", json!(null)).is_err());
        let held = body(
            &l,
            false,
            Amount::Holding {
                pct: 50.0,
                held: 20_000_000.0,
            },
            "$ABC",
            json!(null),
        )
        .unwrap();
        assert_eq!(held["sales"][0]["what"], "50% of your holding");
        assert_eq!(held["sales"][0]["tokens_words"], "10M");
    }

    #[test]
    fn the_last_hour_in_words() {
        let now = chrono::Utc::now();
        let l = pool(200_000_000_000_000, 95_000_000_000);
        let h = hour_json(
            &l,
            Some((now - Duration::minutes(61), 120.0, "reserves".into())),
            now,
        );
        assert_eq!(
            h["words"],
            "The pool's SOL went from 120 to 95 over the last hour (-20.8%)."
        );
        let g = hour_json(
            &l,
            Some((now - Duration::minutes(20), 85.0, "graduation".into())),
            now,
        );
        assert!(
            g["words"]
                .as_str()
                .unwrap()
                .contains("since it graduated 20 minutes ago")
        );
        assert!(
            hour_json(&l, None, now)["words"]
                .as_str()
                .unwrap()
                .contains("no reading")
        );
    }
}
