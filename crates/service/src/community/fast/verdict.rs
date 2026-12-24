//! The brain's first checks of a graduate, seconds after it graduated. Read in
//! parallel through the chain watch's
//! reader (inside its daily credits; each answer kept as evidence):
//!
//! - the coin's largest holders (top 10 and top holder, the pool's vault
//!   left out; the split-supply pattern, `live::split_supply`);
//! - the pool's vaults and LP mint (its SOL and tokens now, LP tokens
//!   outstanding);
//! - the pool's latest [`TRADES_LIMIT`] signatures (trades so far, for
//!   "filled by few");
//! - the creator's record (stored data, `creators`);
//! - the first minute's buyers on its bonding curve (`coin_origins`' cheap
//!   part: no funding reads), in a task of its own, waited for at most
//!   `community.fast.wait_ms` and added to the verdict when it comes later.
//!
//! With the mint's authorities and sale blockers read at graduation, the
//! brain's own screen rules that need only these facts are run (the rest,
//! which need the pool's age, size in dollars or CoinGecko's facts, wait
//! for the 15-minute look), plus the graduates' split-supply check. A
//! check whose facts couldn't be read in time says so rather than failing
//! the coin. Stored with its latency stamps (block time → heard → checked →
//! published) and published to the Brain Cam and the developers' feed.
//! Facts only: never advice, never a word about who anyone is.

use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Utc};
use futures_util::future::join_all;
use mb_perceive::solana::{read_u64, rpc::parse_multiple_accounts, token_account_amount};
use mb_store::community::{self as cs, Graduation};
use mb_store::community_fast::{self as store, NewVerdict, VerdictRow};
use mb_types::MAX_TX_VERSION;
use serde_json::{Value, json};

use super::{Config, Via};
use crate::Service;
use crate::community::ask::origins;
use crate::community::graduations::{self, hex};
use crate::community::live::{self, ReadError, Reader};
use crate::community::{Community, claims, mind, names};
use crate::screen;

/// When each stage of a graduation happened, up to its storing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stamps {
    pub via: Via,
    pub slot: Option<i64>,
    /// The block's time on Solana (whole seconds).
    pub chain_at: DateTime<Utc>,
    pub received_at: DateTime<Utc>,
    pub stored_at: DateTime<Utc>,
}

/// Facts a graduate hasn't got yet (its age, its size in dollars,
/// CoinGecko's): a screen rule that reads any of them waits for the
/// 15-minute look.
pub const LATER: [&str; 5] = [
    "pool_age_h",
    "reserve_usd",
    "honeypot",
    "gt_score",
    "lp_locked_pct",
];
/// The pool's signatures read for its trades so far.
pub const TRADES_LIMIT: usize = 100;
/// A creator's earlier graduates read at most.
pub const CREATOR_LIMIT: i64 = 50;
/// Signatures in a page of the bonding curve's.
const PAGE: usize = 1000;

/// One read's answer and its evidence entry.
type Read = Result<(Value, Option<Value>), ReadError>;

async fn read(
    svc: &Service,
    r: &Reader,
    method: &str,
    params: Value,
    what: &str,
    now: DateTime<Utc>,
) -> Read {
    let res = r.call(method, params.clone(), now).await?;
    let ev = live::keep(svc, method, &params, &res, now)
        .await
        .map(|h| json!({"hash": hex(&h), "what": what}));
    Ok((res.result, ev))
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Milliseconds in words: "0.8 s", "1.4 s", "16 s", "3 minutes".
pub fn seconds_words(ms: i64) -> String {
    let ms = ms.max(0);
    if ms < 10_000 {
        format!("{:.1} s", ms as f64 / 1000.0)
    } else if ms < 120_000 {
        format!("{} s", (ms as f64 / 1000.0).round())
    } else {
        format!("{} minutes", (ms as f64 / 60_000.0).round())
    }
}

/// The coin as the words name it, through the name filter.
pub fn coin_name(symbol: Option<&str>, pool: &str) -> String {
    let shown = symbol.map(|s| names::shown(s).into_owned());
    match shown.as_deref() {
        Some(names::HIDDEN) => format!("A coin ({})", mind::coin(None, Some(pool))),
        s => mind::coin(s, Some(pool)),
    }
}

/// The symbol as public outputs carry it (cleaned, through the name filter).
pub fn shown_symbol(symbol: Option<&str>) -> Option<String> {
    symbol
        .and_then(|s| live::clean(s, 16))
        .map(|s| names::shown(&s).into_owned())
}

/// What the checks found, before it is stored.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub pass: bool,
    pub complete: bool,
    pub failed: Vec<String>,
    pub unread: Vec<String>,
    pub checks: Value,
    pub look: Value,
    pub filled_by_few: Option<bool>,
}

/// The reads' results, as the checks take them (`None`: not read).
#[derive(Clone, Debug, Default)]
pub struct Answers {
    /// getTokenLargestAccounts' `value`.
    pub holders: Option<Value>,
    /// The pool's base and quote vaults' amounts and the LP mint's supply.
    pub accounts: Option<[Option<u64>; 3]>,
    /// Successful trades so far, and whether the page was full.
    pub trades: Option<(i64, bool)>,
}

/// Runs the checks on a graduate's answers.
pub fn check(
    g: &Graduation,
    a: &Answers,
    evidence: &[Value],
    screen_cfg: &screen::Config,
    now: DateTime<Utc>,
) -> anyhow::Result<Found> {
    let supply = g.mint_facts["supply"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok());
    let vault = [g.base_vault.as_str()];
    let shares = a
        .holders
        .as_ref()
        .zip(supply)
        .and_then(|(h, s)| live::holder_shares(h, s, &vault));
    let split = a
        .holders
        .as_ref()
        .zip(supply)
        .and_then(|(h, s)| live::split_supply(h, s, &vault));
    let [base, quote, lp] = a.accounts.unwrap_or([None; 3]);
    let (trades, more) = match a.trades {
        Some((n, full)) => (Some(n), full),
        None => (None, false),
    };
    let mut look = json!({
        "minutes": 0,
        "sol_start": round2(g.quote_raw / 1e9),
        "sol": quote.map(|q| round2(live::sol(q))),
        "base_raw": base.map(|b| b.to_string()),
        "top10_pct": shares.map(|s| s.0),
        "top1_pct": shares.map(|s| s.1),
        "trades": trades,
        "trades_more": more,
        "lp_outstanding": lp.map(|v| v.to_string()),
        "supply": supply.map(|v| v.to_string()),
        "reserve_usd": Value::Null,
    });
    if shares.is_some() {
        graduations::split_facts(&mut look, split);
    }
    let mut facts = graduations::chain_facts(g, &look, evidence, now);
    let mut unread = vec![];
    if shares.is_none() {
        unread.push("the holders".to_string());
        if let Some(f) = facts.get_mut("top10_ex_pool_pct") {
            f.missing = Some("the holders couldn't be read in time".into());
        }
    }
    if lp.is_none() {
        unread.push("the pool's accounts".to_string());
        if let Some(f) = facts.get_mut("lp_outstanding") {
            f.missing = Some("the pool's LP mint couldn't be read in time".into());
        }
    }
    if a.trades.is_none() {
        unread.push("the pool's trades".to_string());
    }
    let (_, all) = screen::evaluate(screen_cfg, &facts)?;
    let mut verdicts: Vec<screen::Verdict> = all
        .into_iter()
        .filter(|v| !v.read.keys().any(|k| LATER.contains(&k.as_str())))
        .collect();
    graduations::graduate_checks(&look, evidence, &mut facts, &mut verdicts);
    let not_read = |v: &screen::Verdict| {
        v.reason
            .as_deref()
            .is_some_and(|r| r.starts_with("not checked"))
    };
    let failed: Vec<String> = verdicts
        .iter()
        .filter(|v| !v.pass && !not_read(v))
        .map(|v| v.rule.clone())
        .collect();
    Ok(Found {
        pass: failed.is_empty(),
        complete: unread.is_empty(),
        failed,
        unread,
        checks: json!(mind::rules_view(&serde_json::to_value(&verdicts)?)),
        filled_by_few: graduations::filled_by_few(&look).filter(|_| a.trades.is_some()),
        look,
    })
}

/// The sentence the Brain Cam shows.
pub fn headline(name: &str, f: &Found, ms: i64) -> String {
    let after = format!("{} after graduating", seconds_words(ms));
    if !f.pass {
        let why = f.checks.as_array().and_then(|a| {
            a.iter()
                .find(|c| c["pass"] == false && f.failed.iter().any(|r| *r == c["rule"]))
                .and_then(|c| c["why"].as_str().map(String::from))
        });
        return match why {
            Some(w) => format!("{name} failed the brain's first checks {after}: {w}."),
            None => format!("{name} failed the brain's first checks {after}."),
        };
    }
    // A pass is never "passed" (TM-53): the checks that ran and didn't fail
    // (a check whose facts weren't read in time isn't counted).
    let ran = f
        .checks
        .as_array()
        .map_or(0, |a| a.iter().filter(|c| c["pass"] == true).count());
    if !f.complete {
        return format!(
            "{name}, {after}: no failed check among the {ran} automated chain {} it could read ({}); {} couldn't be read in time.",
            claims::checks(ran),
            claims::NOT_A_RATING,
            and_list(&f.unread)
        );
    }
    let mut good = vec![];
    if f.checks.as_array().is_some_and(|a| {
        a.iter()
            .any(|c| c["rule"] == "authorities" && c["pass"] == true)
    }) {
        good.push("no mint or freeze authority".to_string());
    }
    if let Some(p) = f.look["top10_pct"].as_f64() {
        good.push(format!(
            "the top 10 wallets hold {}%",
            graduations::pct_words(p)
        ));
    }
    let head = format!(
        "{name}, {after}: {} ({})",
        claims::none_failed(ran, true),
        claims::NOT_A_RATING
    );
    if good.is_empty() {
        format!("{head}.")
    } else {
        format!("{head}: {}.", and_list(&good))
    }
}

/// A stored verdict's sentence, rebuilt from its row with today's words, so
/// a verdict stored before a wording change reads the same as a new one.
pub fn words_of(v: &VerdictRow) -> String {
    let f = Found {
        pass: v.pass,
        complete: v.facts["complete"] != false,
        failed: v
            .failed
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| r.as_str().map(String::from))
            .collect(),
        unread: v.facts["unread"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| r.as_str().map(String::from))
            .collect(),
        checks: v.checks.clone(),
        look: v.facts["look"].clone(),
        filled_by_few: v.facts["filled_by_few"].as_bool(),
    };
    headline(
        &coin_name(v.symbol.as_deref(), &v.pool),
        &f,
        (v.checked_at - v.chain_at).num_milliseconds(),
    )
}

/// "a", "a and b", "a, b and c".
pub fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [a] => a.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The verdict's other sentences: filled by few, the creator, the first
/// minute.
pub fn more_words(found: &Found, creator: &Value, first: Option<&Value>) -> Vec<String> {
    let mut out = vec![];
    if found.filled_by_few == Some(true) {
        out.push(format!(
            "Its pool already holds {} SOL, {}× what it graduated with, on {} trades.",
            mind::sol_words(found.look["sol"].as_f64().unwrap_or(0.0)),
            ((found.look["sol"].as_f64().unwrap_or(0.0)
                / found.look["sol_start"].as_f64().unwrap_or(1.0).max(1e-9))
            .floor()),
            found.look["trades"].as_i64().unwrap_or(0)
        ));
    }
    if let Some(w) = creator["words"].as_str() {
        out.push(w.to_string());
    }
    if let Some(w) = first.and_then(|f| f["words"].as_str()) {
        out.push(w.to_string());
    }
    out
}

/// Makes, stores and publishes a graduate's verdict (`None`: switched off,
/// over the day's cap, already made, or today's credits are used).
pub async fn run(
    svc: &Service,
    c: &Arc<Community>,
    r: &Reader,
    pool: &str,
    st: Stamps,
) -> anyhow::Result<Option<Value>> {
    let pg = &svc.store.pg;
    // One read of the settings: this part's and the screen's rules.
    let settings = crate::settings::load(pg).await?;
    let cfg = Config::from_settings(&settings);
    if !cfg.verdict {
        return Ok(None);
    }
    let now = c.now();
    let day = now
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc())
        .unwrap_or(now);
    if store::verdicts_since(pg, day).await? >= cfg.verdicts_per_day {
        tracing::info!(
            pool,
            "fast: today's verdicts are used; this graduate waits for its 15-minute look"
        );
        return Ok(None);
    }
    let Some(g) = cs::graduation(pg, pool).await? else {
        return Ok(None);
    };
    if c.own_addresses().contains(&g.mint) {
        return Ok(None);
    }
    let creator = store::creator_of(pg, pool).await?;
    let started = tokio::time::Instant::now();
    let mut first = (cfg.origin_pages > 0 && cfg.first_tx > 0).then(|| {
        let (svc, r, mint) = (svc.clone(), r.clone(), g.mint.clone());
        let (pages, max_tx) = (cfg.origin_pages, cfg.first_tx);
        tokio::spawn(async move { first_minute(&svc, &r, &mint, pages, max_tx, now).await })
    });
    let opts = json!({"commitment": "confirmed"});
    let (holders, accounts, trades, record) = tokio::join!(
        read(
            svc,
            r,
            "getTokenLargestAccounts",
            json!([g.mint, opts]),
            "the largest holders",
            now
        ),
        read(
            svc,
            r,
            "getMultipleAccounts",
            json!([[g.base_vault, g.quote_vault, g.lp_mint], {"encoding": "base64", "commitment": "confirmed"}]),
            "the pool's vaults and LP supply",
            now
        ),
        read(
            svc,
            r,
            "getSignaturesForAddress",
            json!([g.pool, {"limit": TRADES_LIMIT, "commitment": "confirmed"}]),
            "the pool's latest transactions",
            now
        ),
        super::creators::record(pg, creator.as_deref(), g.graduated_at, pool),
    );
    if [&holders, &accounts, &trades]
        .iter()
        .any(|x| matches!(x, Err(ReadError::Paused)))
    {
        if let Some(h) = first.take() {
            h.abort();
        }
        tracing::info!(pool, "fast: today's Solana credits are used; no verdict");
        return Ok(None);
    }
    let mut evidence: Vec<Value> = vec![];
    let mut reads = 0;
    let mut answers = Answers::default();
    let mut ok = |x: Read| -> Option<Value> {
        reads += 1;
        match x {
            Ok((v, ev)) => {
                evidence.extend(ev);
                Some(v)
            }
            Err(e) => {
                tracing::warn!(pool, error = %e, "fast: a verdict read failed");
                None
            }
        }
    };
    answers.holders = ok(holders)
        .map(|v| v["value"].clone())
        .filter(Value::is_array);
    answers.accounts = ok(accounts).map(|v| {
        let (_, accts) = parse_multiple_accounts(&v);
        let data = |i: usize| accts.get(i).cloned().flatten().map(|a| a.data);
        [
            data(0).and_then(|d| token_account_amount(&d)),
            data(1).and_then(|d| token_account_amount(&d)),
            data(2).and_then(|d| read_u64(&d, 36)),
        ]
    });
    answers.trades = ok(trades).map(|v| live::trades_in(&v, TRADES_LIMIT));
    let record = record.unwrap_or_else(|e| {
        tracing::warn!(pool, error = %e, "fast: the creator's record wasn't read");
        json!({"known": false, "words": Value::Null})
    });
    // The first minute, if it comes in time (its evidence is kept apart
    // from the checks', which name the reads their facts came from).
    let mut first_minute_v: Option<Value> = None;
    let mut first_ev: Vec<Value> = vec![];
    let mut first_reads = 0;
    if let Some(h) = first.as_mut() {
        let left = StdDuration::from_millis(cfg.wait_ms).saturating_sub(started.elapsed());
        if let Ok(res) = tokio::time::timeout(left, &mut *h).await {
            first = None;
            match res {
                Ok(Ok((v, ev, n))) => {
                    first_ev = ev;
                    first_reads = n;
                    first_minute_v = Some(v);
                }
                Ok(Err((e, ev, n))) => {
                    first_ev = ev;
                    first_reads = n;
                    first_minute_v = Some(unread_first_minute(&e));
                }
                Err(e) => first_minute_v = Some(json!({"read": false, "why": format!("{e}")})),
            }
        }
    }
    let checked_at = c.now();
    let found = check(&g, &answers, &evidence, &settings.screen(), checked_at)?;
    evidence.extend(first_ev);
    let name = coin_name(g.symbol.as_deref(), pool);
    let words = headline(&name, &found, (checked_at - st.chain_at).num_milliseconds());
    let state = match (&first_minute_v, &first) {
        (Some(_), _) => "done",
        (None, Some(_)) => "pending",
        (None, None) => "off",
    };
    let facts = json!({
        "look": found.look,
        "complete": found.complete,
        "unread": found.unread,
        "filled_by_few": found.filled_by_few,
        "creator": record,
        "first_minute": state,
        "more": more_words(&found, &record, first_minute_v.as_ref()),
    });
    let published_at = c.now();
    let stored = store::insert_verdict(
        pg,
        &NewVerdict {
            pool: pool.to_string(),
            mint: g.mint.clone(),
            via: st.via.name().to_string(),
            slot: st.slot,
            chain_at: st.chain_at,
            received_at: st.received_at,
            stored_at: st.stored_at,
            checked_at,
            published_at,
            pass: found.pass,
            failed: json!(found.failed),
            checks: found.checks.clone(),
            facts,
            words,
            creator: creator.clone(),
            first_minute: first_minute_v,
            evidence: Value::Array(evidence),
            reads: reads + first_reads,
        },
    )
    .await?;
    if !stored {
        if let Some(h) = first {
            h.abort();
        }
        return Ok(None);
    }
    let Some(row) = store::verdict(pg, pool).await? else {
        return Ok(None);
    };
    super::events::verdict(svc, c, &row).await;
    tracing::info!(
        pool,
        pass = row.pass,
        ms = (published_at - st.chain_at).num_milliseconds(),
        via = st.via.name(),
        "fast: verdict"
    );
    if let Some(h) = first {
        let (svc, c, pool) = (svc.clone(), c.clone(), pool.to_string());
        tokio::spawn(async move {
            let (v, ev, n) = match h.await {
                Ok(Ok(x)) => x,
                Ok(Err((e, ev, n))) => (unread_first_minute(&e), ev, n),
                Err(e) => (json!({"read": false, "why": format!("{e}")}), vec![], 0),
            };
            let pg = &svc.store.pg;
            match store::add_first_minute(pg, &pool, &v, &Value::Array(ev), n, c.now()).await {
                Ok(true) => {
                    if let Ok(Some(row)) = store::verdict(pg, &pool).await {
                        super::events::first_minute(&svc, &c, &row).await;
                    }
                }
                Ok(false) => {}
                Err(e) => tracing::warn!(pool, error = %e, "fast: the first minute wasn't added"),
            }
        });
    }
    Ok(Some(view(&row)))
}

fn unread_first_minute(e: &ReadError) -> Value {
    match e {
        ReadError::Paused => {
            json!({"read": false, "why": "today's Solana reading allowance is used up"})
        }
        ReadError::Failed(_) => json!({"read": false, "why": "its bonding curve couldn't be read"}),
    }
}

/// The first minute's buyers on a coin's bonding curve, from at most
/// `pages` pages of its signatures and `max_tx` first-minute transactions
/// (no funding reads): `(the summary, its evidence, calls made)`.
pub async fn first_minute(
    svc: &Service,
    r: &Reader,
    mint: &str,
    pages: usize,
    max_tx: usize,
    now: DateTime<Utc>,
) -> Result<(Value, Vec<Value>, i32), (ReadError, Vec<Value>, i32)> {
    let mut ev: Vec<Value> = vec![];
    let mut n = 0;
    let Some(curve) = origins::curve_of(mint) else {
        return Ok((json!({"read": false, "why": "not a pump.fun coin"}), ev, n));
    };
    let mut sigs: Vec<Value> = vec![];
    let mut before: Option<String> = None;
    let mut end = false;
    for _ in 0..pages {
        let mut opts = json!({"limit": PAGE, "commitment": "confirmed"});
        if let Some(b) = &before {
            opts["before"] = json!(b);
        }
        n += 1;
        let page = match read(
            svc,
            r,
            "getSignaturesForAddress",
            json!([curve, opts]),
            "the bonding curve's transactions",
            now,
        )
        .await
        {
            Ok((v, e)) => {
                ev.extend(e);
                v.as_array().cloned().unwrap_or_default()
            }
            Err(e) => return Err((e, ev, n)),
        };
        before = page
            .last()
            .and_then(|s| s["signature"].as_str())
            .map(String::from);
        let len = page.len();
        sigs.extend(page);
        if len < PAGE {
            end = true;
            break;
        }
    }
    if !end {
        let too = pages * PAGE;
        return Ok((
            json!({"read": false, "too_busy": too, "why": format!(
                "its bonding curve has more than {} transactions, too many to reach its first minute this fast",
                mind::thousands(too as f64))}),
            ev,
            n,
        ));
    }
    sigs.reverse();
    let Some((t0, s0)) = sigs.iter().find_map(|s| {
        if !s["err"].is_null() {
            return None;
        }
        Some((s["blockTime"].as_i64()?, s["slot"].as_u64()?))
    }) else {
        return Ok((
            json!({"read": false, "why": "no transaction on its bonding curve went through with a time"}),
            ev,
            n,
        ));
    };
    let first: Vec<String> = sigs
        .iter()
        .filter(|s| {
            s["err"].is_null()
                && s["blockTime"]
                    .as_i64()
                    .is_some_and(|t| t <= t0 + origins::FIRST_SECONDS)
        })
        .filter_map(|s| s["signature"].as_str().map(String::from))
        .collect();
    let total = first.len();
    let wanted: Vec<String> = first.into_iter().take(max_tx).collect();
    let calls = wanted.iter().map(|s| {
        read(
            svc,
            r,
            "getTransaction",
            json!([s, {"encoding": "json", "maxSupportedTransactionVersion": MAX_TX_VERSION, "commitment": "confirmed"}]),
            "a first-minute transaction on the bonding curve",
            now,
        )
    });
    let mut txs = vec![];
    for res in join_all(calls).await {
        n += 1;
        match res {
            Ok((v, e)) => {
                ev.extend(e);
                txs.extend(origins::tx_of(&v, mint));
            }
            Err(e) => return Err((e, ev, n)),
        }
    }
    let s = origins::summarize(mint, &txs, total, (s0, t0), &curve, &HashMap::new());
    let creator = s["creator"].as_str().unwrap_or("");
    let same: Vec<origins::Buyer> = origins::buyers(&txs, &curve)
        .into_iter()
        .filter(|b| b.wallet != creator && b.slot == s0)
        .collect();
    let pct = |raw: i128| ((raw as f64 / origins::PUMP_SUPPLY * 100.0) * 10.0).round() / 10.0;
    let same_pct = pct(same.iter().map(|b| b.bought).sum());
    let fm = &s["first_minute"];
    let mut v = json!({
        "read": true,
        "complete": total <= max_tx,
        "transactions": total,
        "transactions_read": txs.len(),
        "buyers": fm["buyers"],
        "bought_pct": fm["bought_pct"],
        "creator_bought_pct": s["creator_bought_pct"],
        "snipers": {"slots": origins::SNIPER_SLOTS, "wallets": s["snipers"]["wallets"], "bought_pct": s["snipers"]["bought_pct"]},
        "same_slot": {"wallets": same.len(), "bought_pct": same_pct},
        "created_at": t0 * 1000,
    });
    v["words"] = json!(first_minute_words(&v));
    Ok((v, ev, n))
}

/// The first minute in a sentence.
pub fn first_minute_words(v: &Value) -> String {
    if v["read"] != true {
        return match v["why"].as_str() {
            Some(w) => format!("Its first minute on pump.fun wasn't read: {w}."),
            None => "Its first minute on pump.fun wasn't read.".into(),
        };
    }
    let buyers = v["buyers"].as_i64().unwrap_or(0);
    let pct = graduations::pct_words(v["bought_pct"].as_f64().unwrap_or(0.0));
    let sn = v["snipers"]["wallets"].as_i64().unwrap_or(0);
    let sn_pct = graduations::pct_words(v["snipers"]["bought_pct"].as_f64().unwrap_or(0.0));
    let wallets = |n: i64| if n == 1 { "wallet" } else { "wallets" };
    let mut s = format!(
        "In its first minute on pump.fun, {buyers} {} bought {pct}% of the coin; {sn} {} other than the creator's bought in its first {} slots ({sn_pct}%).",
        wallets(buyers),
        wallets(sn),
        origins::SNIPER_SLOTS
    );
    if v["complete"] == false {
        s.pop();
        s.push_str(&format!(
            " (from the first {} of its {} first-minute transactions).",
            v["transactions_read"].as_i64().unwrap_or(0),
            v["transactions"].as_i64().unwrap_or(0)
        ));
    }
    s
}

/// A stored verdict's latency stamps: the times (UNIX ms) and each stage
/// in milliseconds.
pub fn latency(v: &VerdictRow) -> Value {
    let ms = |a: DateTime<Utc>, b: DateTime<Utc>| (b - a).num_milliseconds();
    json!({
        "via": v.via,
        "slot": v.slot,
        "chain_at": v.chain_at.timestamp_millis(),
        "received_at": v.received_at.timestamp_millis(),
        "stored_at": v.stored_at.timestamp_millis(),
        "checked_at": v.checked_at.timestamp_millis(),
        "published_at": v.published_at.timestamp_millis(),
        "ms": {
            "heard": ms(v.chain_at, v.received_at),
            "checked": ms(v.received_at, v.checked_at),
            "published": ms(v.checked_at, v.published_at),
            "total": ms(v.chain_at, v.published_at),
        },
    })
}

/// A stored verdict as the feed, the API and the coin card show it
/// (wallets shortened, the name through the filter).
pub fn view(v: &VerdictRow) -> Value {
    let first = match (&v.first_minute, v.facts["first_minute"].as_str()) {
        (Some(f), _) => f.clone(),
        (None, Some("pending")) => json!({"pending": true}),
        _ => Value::Null,
    };
    let mut creator = v.facts["creator"].clone();
    if let Some(o) = creator.as_object_mut() {
        o.remove("wallet_full");
    }
    let mut more: Vec<Value> = v.facts["more"].as_array().cloned().unwrap_or_default();
    if let (Some(w), Some(_)) = (first["words"].as_str(), v.first_minute_at)
        && !more.iter().any(|m| m == w)
    {
        more.push(json!(w));
    }
    json!({
        "pool": v.pool,
        "mint": v.mint,
        "symbol": shown_symbol(v.symbol.as_deref()),
        "pass": v.pass,
        "complete": v.facts["complete"],
        "failed": v.failed,
        "unread": v.facts["unread"],
        "words": words_of(v),
        "note": claims::VERDICT_NOTE,
        "more": more,
        "checks": v.checks,
        "facts": v.facts["look"],
        "filled_by_few": v.facts["filled_by_few"],
        "creator": creator,
        "first_minute": first,
        "reads": v.reads,
        "latency": latency(v),
    })
}

/// A verdict as a coin card carries it: the sentences, each check's
/// outcome and the stages' times (the card stays short; Ask reads it too).
pub fn card_view(v: &VerdictRow) -> Value {
    let full = view(v);
    let checks: Vec<Value> = full["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| json!({"rule": c["rule"], "label": c["label"], "pass": c["pass"]}))
        .collect();
    let l = &full["latency"];
    json!({
        "pass": full["pass"],
        "complete": full["complete"],
        "words": full["words"],
        "more": full["more"],
        "checks": checks,
        "latency": {"via": l["via"], "chain_at": l["chain_at"], "published_at": l["published_at"], "ms": l["ms"]},
    })
}

/// A verdict as a Brain Cam event (kind `verdict`).
pub fn mind_event(v: &VerdictRow) -> Value {
    json!({
        "id": format!("verdict:{}", v.pool),
        "at": v.published_at.timestamp_millis(),
        "kind": "verdict",
        "pool": v.pool,
        "symbol": v.symbol.as_deref().and_then(mind::plain),
        "text": words_of(v),
        "pass": v.pass,
        "ms": (v.published_at - v.chain_at).num_milliseconds(),
    })
}

/// The Brain Cam feed's hook: the verdicts published in `since..until`
/// merged into its events (newest first, at most `limit`), MATRIOSHKA's own
/// left out. The feed is never refused for them: a failed read is logged
/// and the events stay as they were.
pub async fn with_verdicts(
    pg: &sqlx::PgPool,
    mut events: Vec<Value>,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
    ours: &HashSet<String>,
    limit: i64,
) -> Vec<Value> {
    let kept: Vec<String> = ours.iter().cloned().collect();
    match store::verdicts_between(pg, since, until, &kept, limit).await {
        Ok(rows) => events.extend(rows.iter().map(mind_event)),
        Err(e) => {
            tracing::warn!(error = %e, "fast: the verdicts weren't read for the Brain Cam");
            return events;
        }
    }
    events.sort_by_key(|e| std::cmp::Reverse(e["at"].as_i64().unwrap_or(0)));
    events.truncate(limit.max(0) as usize);
    events
}

/// The coin card's hook: its mint (for the Jupiter link) and its
/// graduation verdict, when it has them.
pub async fn card_extras(pg: &sqlx::PgPool, pool: &str, card: &mut Value) {
    match sqlx::query_scalar::<_, String>("SELECT base_mint FROM pools WHERE address = $1")
        .bind(pool)
        .fetch_optional(pg)
        .await
    {
        Ok(m) => card["mint"] = json!(m),
        Err(e) => tracing::warn!(error = %e, "fast: the coin card's mint wasn't read"),
    }
    match store::verdict(pg, pool).await {
        Ok(v) => card["verdict"] = v.as_ref().map_or(Value::Null, card_view),
        Err(e) => tracing::warn!(error = %e, "fast: the coin card's verdict wasn't read"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_read_plainly() {
        assert_eq!(seconds_words(1420), "1.4 s");
        assert_eq!(seconds_words(-5), "0.0 s");
        assert_eq!(seconds_words(16_400), "16 s");
        assert_eq!(seconds_words(185_000), "3 minutes");
    }

    #[test]
    fn lists_read_plainly() {
        let s = |v: &[&str]| and_list(&v.iter().map(|x| x.to_string()).collect::<Vec<_>>());
        assert_eq!(s(&[]), "");
        assert_eq!(s(&["a"]), "a");
        assert_eq!(s(&["a", "b"]), "a and b");
        assert_eq!(s(&["a", "b", "c"]), "a, b and c");
    }

    #[test]
    fn the_first_minute_in_words() {
        let v = json!({"read": true, "complete": false, "transactions": 40, "transactions_read": 10,
            "buyers": 14, "bought_pct": 38.04, "snipers": {"wallets": 1, "bought_pct": 12.0}});
        assert_eq!(
            first_minute_words(&v),
            "In its first minute on pump.fun, 14 wallets bought 38% of the coin; 1 wallet other than the creator's bought in its first 3 slots (12%) (from the first 10 of its 40 first-minute transactions)."
        );
        assert_eq!(
            first_minute_words(&json!({"read": false, "why": "not a pump.fun coin"})),
            "Its first minute on pump.fun wasn't read: not a pump.fun coin."
        );
    }

    fn found(complete: bool) -> Found {
        Found {
            pass: true,
            complete,
            failed: vec![],
            unread: if complete {
                vec![]
            } else {
                vec!["the holders".into()]
            },
            checks: json!([
                {"rule": "authorities", "pass": true},
                {"rule": "holders", "pass": complete, "why": "not checked: x"},
                {"rule": "lp_burned", "pass": true},
                {"rule": "sellable", "pass": true}
            ]),
            look: json!({"top10_pct": 22.0}),
            filled_by_few: Some(false),
        }
    }

    /// TM-53: a pass reads as what it is, never "passed".
    #[test]
    fn a_pass_is_no_failed_check_and_not_a_rating() {
        let w = headline("$RISE", &found(true), 1500);
        assert_eq!(
            w,
            "$RISE, 1.5 s after graduating: no failed check among 4 automated chain checks (not a safety rating): no mint or freeze authority and the top 10 wallets hold 22%."
        );
        let w = headline("$RISE", &found(false), 1500);
        assert_eq!(
            w,
            "$RISE, 1.5 s after graduating: no failed check among the 3 automated chain checks it could read (not a safety rating); the holders couldn't be read in time."
        );
        assert!(!claims::says_passed(&w));
    }

    /// A verdict stored with the old words reads with today's.
    #[test]
    fn a_stored_pass_is_reworded() {
        let f = found(true);
        let t = DateTime::from_timestamp(1_797_602_530, 0).unwrap();
        let row = VerdictRow {
            pool: "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu".into(),
            mint: "m".into(),
            symbol: Some("RISE".into()),
            via: "socket".into(),
            slot: None,
            chain_at: t,
            received_at: t,
            stored_at: t,
            checked_at: t + chrono::Duration::milliseconds(1500),
            published_at: t + chrono::Duration::milliseconds(1510),
            pass: true,
            failed: json!([]),
            checks: f.checks.clone(),
            facts: json!({"complete": true, "unread": [], "look": f.look, "filled_by_few": false}),
            words: "$RISE passed the brain's first checks 1.5 s after graduating.".into(),
            creator: None,
            first_minute: None,
            first_minute_at: None,
            reads: 4,
        };
        let v = view(&row);
        assert_eq!(v["words"], headline("$RISE", &f, 1500));
        assert_eq!(v["note"], claims::VERDICT_NOTE);
        assert_eq!(card_view(&row)["words"], v["words"]);
        assert_eq!(mind_event(&row)["text"], v["words"]);
        assert!(!claims::says_passed(v["words"].as_str().unwrap()));
    }

    #[test]
    fn names_go_through_the_filter() {
        assert_eq!(
            coin_name(Some("ROCK"), "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu"),
            "$ROCK"
        );
        assert_eq!(
            coin_name(None, "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu"),
            "DyNS…JUXu"
        );
        assert_eq!(shown_symbol(Some(" RO\u{0}CK ")).as_deref(), Some("RO CK"));
    }
}
