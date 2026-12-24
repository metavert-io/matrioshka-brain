//! The watch's job: every [`TICK`], the alerts for watched coins.
//!
//! 1. The Brain Cam's own: a live alert (a pool losing most of its SOL in
//!    minutes) or a sharp drop of a watched pool is a `drain`; an outflow of
//!    at least [`PULL_SHARE`] of its SOL between two reads is `pulled`. They
//!    cost nothing: the moves watch read them.
//! 2. Its own reads, through the live watch's reader (the brain's Helius key,
//!    every call taken from the chain watch's daily credits first) and
//!    within `community.watch.reads_per_day`:
//!    - every `community.watch.every_s`, the SOL vaults of the watched pools
//!      the Brain Cam doesn't read (one call per 100 pools): drains and
//!      pulls as the moves watch finds them (`moves::Track`);
//!    - every `community.watch.sample_every_s` per coin, its sampled holder
//!      accounts (one call per 100 accounts): the creator's token account,
//!      the 10 largest holders' (the pool's own vault left out) and the
//!      split-supply copies, and the token accounts of the largest entities
//!      of the coin's ownership map (`ownership::hooks`), from a list of
//!      the largest accounts read again every [`LIST_EVERY`]. An entity's
//!      accounts together holding [`SELL_SHARE`] fewer tokens (that many
//!      being at least [`MIN_SUPPLY_PCT`]% of the supply) is an `entity`
//!      alert. A sampled wallet holding at least
//!      [`SELL_SHARE`] fewer tokens than at the last read, that many being
//!      at least [`MIN_SUPPLY_PCT`]% of the supply, is a `creator` or
//!      `holders` alert; the copies together holding [`SELL_SHARE`] fewer,
//!      `split`.
//! 3. The alerts made go to the watchers' inboxes (`super::notify`) and on
//!    to linked Telegram chats (`telegram::deliver`).
//!
//! At most one alert of a kind per pool in [`SAME_KIND`] (whichever source
//! saw it first). The creator is the one in PumpSwap's own record of the
//! pool's creation (the graduation's stored transaction): coins that
//! didn't graduate while the brain watched have no creator sample.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Duration as Span, Utc};
use mb_perceive::solana::rpc::parse_multiple_accounts;
use mb_perceive::solana::token_account_amount;
use mb_store::community as cstore;
use mb_store::community_watch::{self as store, Sample, WatchedCoin};
use serde_json::{Value, json};

use super::{Draft, WatchSettings, notify, staked_map, words};
use crate::Service;
use crate::community::live::{self, ReadError, Reader};
use crate::community::{Community, moves};

pub const TICK: Duration = Duration::from_secs(15);
/// An outflow this share of the pool's SOL between two reads is `pulled`.
pub const PULL_SHARE: f64 = 0.20;
/// A sampled wallet holding this share fewer tokens than at the last read.
pub const SELL_SHARE: f64 = 0.10;
/// ...when what it moved is at least this percent of the supply.
pub const MIN_SUPPLY_PCT: f64 = 0.1;
/// How often a coin's list of largest holders is read again.
pub const LIST_EVERY: Span = Span::hours(6);
/// The largest holders sampled.
pub const TOP: usize = 10;
/// Accounts one getMultipleAccounts reads.
pub const PER_CALL: usize = 100;
/// Lists of largest holders read in one pass, and balance calls.
pub const LISTS_PER_PASS: usize = 3;
pub const CALLS_PER_PASS: usize = 6;
/// One alert of a kind per pool in this long.
pub const SAME_KIND: Span = Span::minutes(30);
/// Alerts sent by DM only while this fresh.
pub const DM_FRESH: Span = Span::hours(1);

/// What one pass did (for the tests and the logs).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub site_alerts: usize,
    pub site_moves: usize,
    pub vault_calls: usize,
    pub lists: usize,
    pub sample_calls: usize,
    pub notified: usize,
    pub dms: usize,
    pub capped: bool,
    pub paused: bool,
}

pub fn start(svc: &Service, c: &Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(45)).await;
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(e) = pass(&svc, &c, c.now()).await {
                tracing::warn!(error = %format!("{e:#}"), "watch: a pass failed");
            }
        }
    });
}

/// One pass of the job at `now`.
pub async fn pass(svc: &Service, c: &Community, now: DateTime<Utc>) -> anyhow::Result<Report> {
    let pg = &svc.store.pg;
    let st = WatchSettings::load(svc).await?;
    let mut r = Report::default();
    prune(svc, c, now).await;
    let ours: Vec<String> = crate::community::kept_out_pools_for(pg, Some(&c.cfg.mint))
        .await?
        .into_iter()
        .chain(c.own_addresses())
        .collect();
    let mut coins = store::watched_coins(pg, &ours).await?;
    // The stakes are read (shared, cached) only when someone watches.
    let stakes = match coins.is_empty() {
        true => None,
        false => match staked_map(c).await {
            Ok(m) => Some(m),
            Err(e) => {
                tracing::warn!(error = %format!("{e:#}"), "watch: reading the stakes failed; alerts go to every watcher for now");
                None
            }
        },
    };
    coins.retain(|w| {
        w.watchers
            .iter()
            .any(|x| super::may_watch(c, &st, stakes.as_ref(), x))
    });
    let x = Ctx {
        svc,
        c,
        st: &st,
        stakes: stakes.as_ref(),
        now,
    };
    from_site(&x, &coins, &mut r).await?;
    if !coins.is_empty()
        && let Some(reader) = c.check.reader()
    {
        let paused = c
            .watch
            .paused_until
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some_and(|t| now < t);
        if paused {
            r.paused = true;
        } else {
            let out = async {
                vaults(&x, reader, &coins, &mut r).await?;
                samples(&x, reader, &coins, &mut r).await
            }
            .await;
            match out {
                Ok(()) => {}
                Err(ReadError::Paused) => {
                    r.paused = true;
                    *c.watch
                        .paused_until
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) =
                        Some(crate::community::mind::next_utc_midnight(now));
                }
                Err(ReadError::Failed(e)) => {
                    tracing::warn!(error = %format!("{e:#}"), "watch: a read failed")
                }
            }
        }
    }
    r.dms = crate::community::telegram::deliver(svc, c, now).await;
    Ok(r)
}

struct Ctx<'a> {
    svc: &'a Service,
    c: &'a Community,
    st: &'a WatchSettings,
    stakes: Option<&'a HashMap<String, f64>>,
    now: DateTime<Utc>,
}

impl Ctx<'_> {
    /// Sends `d` to its pool's watchers, unless an alert of its kind for the
    /// pool went out in the last [`SAME_KIND`].
    async fn send(&self, d: Draft, r: &mut Report) -> anyhow::Result<()> {
        let pg = &self.svc.store.pg;
        if store::recent_kind(pg, &d.pool, d.kind, d.at - SAME_KIND, &d.source).await? {
            return Ok(());
        }
        r.notified += notify(self.svc, self.c, self.st, self.stakes, &d).await?;
        Ok(())
    }
}

fn symbol_of<'a>(coins: &'a [WatchedCoin], pool: &str) -> Option<&'a str> {
    coins
        .iter()
        .find(|w| w.pool == pool)
        .and_then(|w| w.symbol.as_deref())
}

/// The Brain Cam's live alerts and moves of watched pools since the last
/// pass (a fresh watch starts from now).
async fn from_site(x: &Ctx<'_>, coins: &[WatchedCoin], r: &mut Report) -> anyhow::Result<()> {
    let pg = &x.svc.store.pg;
    let (a_cur, m_cur) = (
        cstore::cursor(pg, "watch.alerts").await?,
        cstore::cursor(pg, "watch.moves").await?,
    );
    let (Some(a_cur), Some(m_cur)) = (
        a_cur.and_then(|v| v.parse::<i64>().ok()),
        m_cur.and_then(|v| v.parse::<i64>().ok()),
    ) else {
        let (a, m) = store::site_tops(pg).await?;
        cstore::set_cursor(pg, "watch.alerts", &a.to_string()).await?;
        cstore::set_cursor(pg, "watch.moves", &m.to_string()).await?;
        return Ok(());
    };
    let pools: Vec<String> = coins.iter().map(|w| w.pool.clone()).collect();
    let (alerts, next) = store::site_alerts_after(pg, a_cur, &pools).await?;
    for a in alerts {
        r.site_alerts += 1;
        let sym = symbol_of(coins, &a.pool);
        x.send(
            Draft {
                pool: a.pool.clone(),
                kind: "drain",
                source: format!("alert:{}", a.id),
                at: a.at,
                words: words::drain(sym, &a.pool, a.from_sol, a.to_sol, a.window_s as i64),
                facts: json!({"from_sol": a.from_sol, "to_sol": a.to_sol, "lost_pct": a.lost_pct,
                              "window_s": a.window_s, "seen_by": "the Brain Cam's live alerts"}),
                evidence: a.evidence,
            },
            r,
        )
        .await?;
    }
    cstore::set_cursor(pg, "watch.alerts", &next.to_string()).await?;
    let (moves, next) = store::site_moves_after(pg, m_cur, &pools).await?;
    // A read that showed a drop and an outflow is one event: the drain.
    let drops: HashSet<(String, DateTime<Utc>)> = moves
        .iter()
        .filter(|m| m.kind == "drop")
        .map(|m| (m.pool.clone(), m.at))
        .collect();
    for m in moves {
        if m.kind == "outflow" && drops.contains(&(m.pool.clone(), m.at)) {
            continue;
        }
        let sym = symbol_of(coins, &m.pool);
        let d = match m.kind.as_str() {
            "drop" => Draft {
                pool: m.pool.clone(),
                kind: "drain",
                source: format!("move:{}", m.id),
                at: m.at,
                words: words::drain(sym, &m.pool, m.before_sol, m.after_sol, m.window_s as i64),
                facts: json!({"from_sol": m.before_sol, "to_sol": m.after_sol, "share": m.share,
                              "window_s": m.window_s, "seen_by": "the Brain Cam's pool watch"}),
                evidence: m.evidence,
            },
            "outflow" if m.share >= PULL_SHARE => Draft {
                pool: m.pool.clone(),
                kind: "pulled",
                source: format!("move:{}", m.id),
                at: m.at,
                words: words::pulled(sym, &m.pool, m.before_sol, m.after_sol, m.window_s as i64),
                facts: json!({"before_sol": m.before_sol, "after_sol": m.after_sol, "sol": m.sol,
                              "share": m.share, "window_s": m.window_s,
                              "seen_by": "the Brain Cam's pool watch"}),
                evidence: m.evidence,
            },
            _ => continue,
        };
        r.site_moves += 1;
        x.send(d, r).await?;
    }
    cstore::set_cursor(pg, "watch.moves", &next.to_string()).await?;
    Ok(())
}

/// Takes one call from the watch's own daily allowance.
async fn take_call(x: &Ctx<'_>, r: &mut Report) -> Result<bool, ReadError> {
    let ok = store::take_reads(&x.svc.store.pg, x.now.date_naive(), 1, x.st.reads_per_day)
        .await
        .map_err(ReadError::Failed)?;
    if !ok {
        r.capped = true;
    }
    Ok(ok)
}

/// The watched pools' SOL, for the pools the Brain Cam doesn't read.
async fn vaults(
    x: &Ctx<'_>,
    reader: &Reader,
    coins: &[WatchedCoin],
    r: &mut Report,
) -> Result<(), ReadError> {
    let c = x.c;
    let due = c
        .watch
        .last_vault_read
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_none_or(|t| (x.now - t).num_seconds() >= x.st.every_s);
    if !due {
        return Ok(());
    }
    let pg = &x.svc.store.pg;
    let pools: Vec<String> = coins.iter().map(|w| w.pool.clone()).collect();
    let hot: HashSet<String> = store::hot_of(pg, &pools)
        .await
        .map_err(ReadError::Failed)?
        .into_iter()
        .collect();
    let read: Vec<&WatchedCoin> = coins
        .iter()
        .filter(|w| !hot.contains(&w.pool) && w.quote_vault.is_some())
        .collect();
    {
        let mut t = c.watch.tracks.lock().unwrap_or_else(|e| e.into_inner());
        t.retain(|p, _| read.iter().any(|w| &w.pool == p));
    }
    *c.watch
        .last_vault_read
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(x.now);
    for chunk in read.chunks(PER_CALL) {
        if !take_call(x, r).await? {
            return Ok(());
        }
        let keys: Vec<&str> = chunk
            .iter()
            .filter_map(|w| w.quote_vault.as_deref())
            .collect();
        let params = json!([keys, {"encoding": "base64", "commitment": "confirmed"}]);
        let res = reader
            .call("getMultipleAccounts", params.clone(), x.now)
            .await?;
        r.vault_calls += 1;
        let (_, accts) = parse_multiple_accounts(&res.result);
        let mut found: Vec<(&WatchedCoin, moves::Found)> = vec![];
        {
            let mut t = c.watch.tracks.lock().unwrap_or_else(|e| e.into_inner());
            for (w, a) in chunk.iter().zip(accts) {
                let Some(raw) = a.and_then(|a| token_account_amount(&a.data)) else {
                    continue;
                };
                for f in t
                    .entry(w.pool.clone())
                    .or_default()
                    .read(x.now, live::sol(raw))
                {
                    found.push((w, f));
                }
            }
        }
        // A read that shows a drop and an outflow is one event: the drain.
        let dropped: HashSet<String> = found
            .iter()
            .filter(|(_, f)| f.kind == "drop")
            .map(|(w, _)| w.pool.clone())
            .collect();
        let found: Vec<_> = found
            .into_iter()
            .filter(|(w, f)| {
                f.kind == "drop"
                    || (f.kind == "outflow" && f.share >= PULL_SHARE && !dropped.contains(&w.pool))
            })
            .collect();
        if found.is_empty() {
            continue;
        }
        let evidence = live::keep_private(x.svc, "getMultipleAccounts", &params, &res, x.now).await;
        for (w, f) in found {
            let sym = w.symbol.as_deref();
            let (kind, text) = if f.kind == "drop" {
                (
                    "drain",
                    words::drain(sym, &w.pool, f.before, f.after, f.window_s),
                )
            } else {
                (
                    "pulled",
                    words::pulled(sym, &w.pool, f.before, f.after, f.window_s),
                )
            };
            x.send(
                Draft {
                    pool: w.pool.clone(),
                    kind,
                    source: format!("vault:{}:{kind}:{}", w.pool, x.now.timestamp()),
                    at: x.now,
                    words: text,
                    facts: json!({"before_sol": f.before, "after_sol": f.after, "sol": f.sol,
                                  "share": f.share, "window_s": f.window_s,
                                  "seen_by": "the watch's own read of the pool"}),
                    evidence: evidence.clone(),
                },
                r,
            )
            .await
            .map_err(ReadError::Failed)?;
        }
    }
    Ok(())
}

// ---- holder samples ----

/// One sampled account: its address, what it is to the coin (`creator`,
/// `top`, `split`; one account can be several) and its raw amount at the
/// last read (`None`: not read yet).
#[derive(Clone, Debug, PartialEq)]
pub struct Acct {
    pub address: String,
    pub roles: Vec<String>,
    pub amount: Option<u64>,
}

impl Acct {
    fn is(&self, role: &str) -> bool {
        self.roles.iter().any(|r| r == role)
    }
}

pub fn accts_of(v: &Value) -> Vec<Acct> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            Some(Acct {
                address: a["address"].as_str()?.to_string(),
                roles: a["roles"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|r| r.as_str().map(String::from))
                    .collect(),
                amount: a["amount"].as_str().and_then(|s| s.parse().ok()),
            })
        })
        .collect()
}

pub fn accts_json(a: &[Acct]) -> Value {
    Value::Array(
        a.iter()
            .map(|a| json!({"address": a.address, "roles": a.roles, "amount": a.amount.map(|n| n.to_string())}))
            .collect(),
    )
}

/// The accounts to sample from a getTokenLargestAccounts `value`: the 10
/// largest (the pool's vault, `skip`, left out), the split-supply copies
/// (live's rule: at least 10 balances within 0.1% of each other) and the
/// creator's account, each once with its roles and its listed amount.
pub fn accounts_from_list(largest: &Value, skip: &str, creator: Option<&str>) -> Vec<Acct> {
    let mut listed: Vec<(String, u64)> = largest
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            Some((
                a["address"].as_str()?.to_string(),
                a["amount"].as_str()?.parse().ok()?,
            ))
        })
        .filter(|(a, _)| a != skip)
        .collect();
    listed.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut out: Vec<Acct> = vec![];
    let mut put = |address: &str, role: &str, amount: Option<u64>| match out
        .iter_mut()
        .find(|a| a.address == address)
    {
        Some(a) => {
            if !a.is(role) {
                a.roles.push(role.into());
            }
            if a.amount.is_none() {
                a.amount = amount;
            }
        }
        None => out.push(Acct {
            address: address.into(),
            roles: vec![role.into()],
            amount,
        }),
    };
    for (a, n) in listed.iter().take(TOP).filter(|(_, n)| *n > 0) {
        put(a, "top", Some(*n));
    }
    // The longest run of near-identical non-zero balances (sorted, so a run
    // is contiguous).
    let (mut best, mut at) = (0usize, 0usize);
    for i in 0..listed.len() {
        let top = listed[i].1 as f64;
        if top <= 0.0 {
            break;
        }
        let n = listed[i..]
            .iter()
            .take_while(|(_, x)| *x > 0 && top - *x as f64 <= top * live::SPLIT_TOLERANCE)
            .count();
        if n > best {
            (best, at) = (n, i);
        }
    }
    if best >= live::SPLIT_MIN_ACCOUNTS {
        for (a, n) in &listed[at..at + best] {
            put(a, "split", Some(*n));
        }
    }
    if let Some(cr) = creator {
        let amount = listed.iter().find(|(a, _)| a == cr).map(|(_, n)| *n);
        put(cr, "creator", amount);
    }
    out
}

/// What moved between two reads of a coin's sampled accounts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moved {
    /// The creator's account: (before, after), raw.
    pub creator: Option<(u64, u64)>,
    /// Largest holders (not the creator, not split copies) that fell:
    /// (before, after) each, raw.
    pub top: Vec<(u64, u64)>,
    /// The split copies together: (how many, before, after), raw.
    pub split: Option<(usize, u64, u64)>,
}

/// Whether `before` → `after` is a holder selling: at least [`SELL_SHARE`]
/// of what it held, and at least [`MIN_SUPPLY_PCT`]% of `supply` (when
/// known).
fn fell(before: u64, after: u64, supply: Option<f64>) -> bool {
    if before == 0 || after >= before {
        return false;
    }
    let d = (before - after) as f64;
    d / before as f64 >= SELL_SHARE - 1e-12
        && supply.is_none_or(|s| s <= 0.0 || d / s * 100.0 >= MIN_SUPPLY_PCT - 1e-12)
}

/// Compares the last read (`old`) with amounts read now (`now`; an account
/// missing from it was closed: zero).
pub fn compare(old: &[Acct], now: &HashMap<String, u64>, supply: Option<f64>) -> Moved {
    let mut m = Moved::default();
    let after = |a: &Acct| now.get(&a.address).copied().unwrap_or(0);
    let split = old.iter().any(|a| a.is("split"));
    for a in old {
        let Some(before) = a.amount else { continue };
        let after = after(a);
        if a.is("creator") {
            if fell(before, after, supply) {
                m.creator = Some((before, after));
            }
            continue;
        }
        if a.is("top") && !(split && a.is("split")) && fell(before, after, supply) {
            m.top.push((before, after));
        }
    }
    if split {
        let copies: Vec<&Acct> = old
            .iter()
            .filter(|a| a.is("split") && a.amount.is_some())
            .collect();
        let before: u64 = copies.iter().filter_map(|a| a.amount).sum();
        let after_sum: u64 = copies.iter().map(|a| after(a)).sum();
        if before > 0 && after_sum < before {
            let d = (before - after_sum) as f64;
            if d / before as f64 >= SELL_SHARE - 1e-12 {
                m.split = Some((copies.len(), before, after_sum));
            }
        }
    }
    m
}

/// The coin's creator from the graduation's stored transaction (PumpSwap's
/// own record), and its token account for the coin.
async fn creator_account(
    x: &Ctx<'_>,
    pool: &str,
    mint: &str,
) -> anyhow::Result<(Option<String>, Option<f64>, Option<i16>)> {
    let Some(g) = store::grad_facts(&x.svc.store.pg, pool).await? else {
        return Ok((None, None, None));
    };
    let supply = g.mint_facts["supply"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok());
    let program = g.mint_facts["token_program"]
        .as_str()
        .unwrap_or(crate::community::TOKEN_2022)
        .to_string();
    let creator = match g
        .evidence
        .as_deref()
        .and_then(|h| <[u8; 32]>::try_from(h).ok())
    {
        Some(h) => match x.svc.store.evidence.read(&h).await {
            Ok(bytes) => serde_json::from_slice::<Value>(&bytes)
                .ok()
                .and_then(|v| live::graduation_in(&v["result"]))
                .filter(|cp| cp.base_mint == mint)
                .and_then(|cp| live::ata(&cp.coin_creator, &program, mint)),
            Err(_) => None,
        },
        None => None,
    };
    Ok((creator, supply, g.decimals))
}

/// The watched coins' holder samples that are due.
async fn samples(
    x: &Ctx<'_>,
    reader: &Reader,
    coins: &[WatchedCoin],
    r: &mut Report,
) -> Result<(), ReadError> {
    let pg = &x.svc.store.pg;
    let fail = ReadError::Failed;
    let pools: Vec<String> = coins.iter().map(|w| w.pool.clone()).collect();
    let mut have: HashMap<String, Sample> = store::samples(pg, &pools)
        .await
        .map_err(fail)?
        .into_iter()
        .map(|s| (s.pool.clone(), s))
        .collect();
    let due_cut = x.now - Span::seconds(x.st.sample_every_s);
    let due = |s: Option<&Sample>| s.and_then(|s| s.sampled_at).is_none_or(|t| t <= due_cut);
    // Lists first, for coins with none or an old one.
    let mut lists = 0;
    for w in coins {
        let s = have.get(&w.pool);
        let stale = s
            .and_then(|s| s.listed_at)
            .is_none_or(|t| x.now - t >= LIST_EVERY);
        if !(due(s) && stale) || lists >= LISTS_PER_PASS {
            continue;
        }
        if !take_call(x, r).await? {
            return Ok(());
        }
        lists += 1;
        let params = json!([w.mint, {"commitment": "confirmed"}]);
        let res = reader
            .call("getTokenLargestAccounts", params.clone(), x.now)
            .await?;
        r.lists += 1;
        let (creator, supply, decimals) =
            creator_account(x, &w.pool, &w.mint).await.map_err(fail)?;
        let list = &res.result["value"];
        let decimals = decimals.or_else(|| {
            list.as_array()
                .and_then(|a| a.first())
                .and_then(|a| a["decimals"].as_i64())
                .map(|d| d as i16)
        });
        let supply = supply.or_else(|| s.and_then(|s| s.supply));
        let mut accts = accounts_from_list(
            list,
            w.base_vault.as_deref().unwrap_or(""),
            creator.as_deref(),
        );
        crate::community::ownership::hooks::add_entity_accounts(pg, &w.mint, &mut accts).await;
        let old = s.map(|s| accts_of(&s.accounts)).unwrap_or_default();
        let listed: HashMap<String, u64> = accts
            .iter()
            .filter_map(|a| a.amount.map(|n| (a.address.clone(), n)))
            .collect();
        // Accounts of the old list that left the new one (sold out, or no
        // longer among the largest) are read now, so they are compared too
        // and a sale out of the list isn't missed (review REV-F6).
        let mut seen = listed.clone();
        let departed: Vec<String> = old
            .iter()
            .filter(|a| a.amount.is_some_and(|n| n > 0) && !listed.contains_key(&a.address))
            .map(|a| a.address.clone())
            .take(PER_CALL)
            .collect();
        if !departed.is_empty() && s.and_then(|s| s.sampled_at).is_some() && take_call(x, r).await?
        {
            let p = json!([departed, {"encoding": "base64", "commitment": "confirmed"}]);
            let res = reader.call("getMultipleAccounts", p.clone(), x.now).await?;
            r.sample_calls += 1;
            let (_, accts) = parse_multiple_accounts(&res.result);
            for (k, a) in departed.iter().zip(accts) {
                // Closed or unreadable: nothing left.
                let n = a.and_then(|a| token_account_amount(&a.data)).unwrap_or(0);
                seen.insert(k.clone(), n);
            }
            let _ = live::keep_private(x.svc, "getMultipleAccounts", &p, &res, x.now).await;
        }
        // The accounts in both reads, compared (a new list's own accounts
        // start fresh).
        let carried: Vec<Acct> = old
            .iter()
            .filter(|a| seen.contains_key(&a.address))
            .cloned()
            .collect();
        let evidence =
            live::keep_private(x.svc, "getTokenLargestAccounts", &params, &res, x.now).await;
        let split_n = match store::latest_split(pg, &w.pool).await.map_err(fail)? {
            Some((n, _)) => Some(n.round() as i64),
            None => supply.and_then(|sp| {
                live::split_supply(list, sp as u64, &[w.base_vault.as_deref().unwrap_or("")])
                    .map(|s| s.accounts)
            }),
        };
        if let Some(prev) = s.and_then(|s| s.sampled_at) {
            alerts_for(
                x,
                w,
                &carried,
                &seen,
                supply,
                decimals,
                split_n,
                prev,
                evidence.clone(),
                r,
            )
            .await
            .map_err(fail)?;
        }
        // The creator keeps its last amount when the list doesn't show it.
        let accts: Vec<Acct> = accts
            .into_iter()
            .map(|mut a| {
                if a.amount.is_none() {
                    a.amount = old
                        .iter()
                        .find(|o| o.address == a.address)
                        .and_then(|o| o.amount);
                }
                a
            })
            .collect();
        let sample = Sample {
            pool: w.pool.clone(),
            mint: w.mint.clone(),
            supply,
            decimals,
            listed_at: Some(x.now),
            sampled_at: Some(x.now),
            accounts: accts_json(&accts),
            split_accounts: split_n,
            evidence,
        };
        store::put_sample(pg, &sample).await.map_err(fail)?;
        have.insert(w.pool.clone(), sample);
    }
    // Then the balances of the coins due, packed up to PER_CALL a call.
    let mut batch: Vec<(&WatchedCoin, Vec<Acct>)> = vec![];
    let mut size = 0;
    let mut calls = 0;
    for w in coins {
        let Some(s) = have.get(&w.pool) else { continue };
        if !due(Some(s)) || s.listed_at.is_none() {
            continue;
        }
        let accts = accts_of(&s.accounts);
        if accts.is_empty() {
            continue;
        }
        if size + accts.len() > PER_CALL && !batch.is_empty() {
            if calls >= CALLS_PER_PASS || !take_call(x, r).await? {
                return Ok(());
            }
            calls += 1;
            read_balances(x, reader, &have, std::mem::take(&mut batch), r).await?;
            size = 0;
        }
        size += accts.len().min(PER_CALL);
        batch.push((w, accts));
    }
    if !batch.is_empty() && calls < CALLS_PER_PASS && take_call(x, r).await? {
        read_balances(x, reader, &have, batch, r).await?;
    }
    Ok(())
}

/// Reads the balances of a batch of coins' sampled accounts in one call,
/// compares each coin's with its last read, and stores them.
async fn read_balances(
    x: &Ctx<'_>,
    reader: &Reader,
    have: &HashMap<String, Sample>,
    batch: Vec<(&WatchedCoin, Vec<Acct>)>,
    r: &mut Report,
) -> Result<(), ReadError> {
    let fail = ReadError::Failed;
    let keys: Vec<String> = batch
        .iter()
        .flat_map(|(_, a)| a.iter().map(|a| a.address.clone()))
        .take(PER_CALL)
        .collect();
    let params = json!([keys, {"encoding": "base64", "commitment": "confirmed"}]);
    let res = reader
        .call("getMultipleAccounts", params.clone(), x.now)
        .await?;
    r.sample_calls += 1;
    let (_, accts) = parse_multiple_accounts(&res.result);
    let read: HashMap<String, u64> = keys
        .iter()
        .zip(accts)
        .filter_map(|(k, a)| Some((k.clone(), a.and_then(|a| token_account_amount(&a.data))?)))
        .collect();
    let evidence = live::keep_private(x.svc, "getMultipleAccounts", &params, &res, x.now).await;
    for (w, old) in batch {
        let Some(s) = have.get(&w.pool) else { continue };
        // Only accounts this call read count (a batch cut at PER_CALL leaves
        // the rest for the next pass).
        if !old.iter().all(|a| keys.contains(&a.address)) {
            continue;
        }
        if let Some(prev) = s.sampled_at {
            alerts_for(
                x,
                w,
                &old,
                &read,
                s.supply,
                s.decimals,
                s.split_accounts,
                prev,
                evidence.clone(),
                r,
            )
            .await
            .map_err(fail)?;
        }
        let now_accts: Vec<Acct> = old
            .iter()
            .map(|a| Acct {
                amount: Some(read.get(&a.address).copied().unwrap_or(0)),
                ..a.clone()
            })
            .collect();
        store::put_sample(
            &x.svc.store.pg,
            &Sample {
                accounts: accts_json(&now_accts),
                sampled_at: Some(x.now),
                evidence: evidence.clone(),
                ..s.clone()
            },
        )
        .await
        .map_err(fail)?;
    }
    Ok(())
}

/// The alerts one coin's sample shows.
#[allow(clippy::too_many_arguments)]
async fn alerts_for(
    x: &Ctx<'_>,
    w: &WatchedCoin,
    old: &[Acct],
    now: &HashMap<String, u64>,
    supply: Option<f64>,
    decimals: Option<i16>,
    split_n: Option<i64>,
    prev: DateTime<Utc>,
    evidence: Option<Vec<u8>>,
    r: &mut Report,
) -> anyhow::Result<()> {
    let m = compare(old, now, supply);
    let scale = 10f64.powi(decimals.unwrap_or(6).clamp(0, 18) as i32);
    let whole = |raw: u64| raw as f64 / scale;
    let supply_whole = supply.map(|s| s / scale);
    let ago = (x.now - prev).num_seconds().max(1);
    let sym = w.symbol.as_deref();
    let base = |kind: &'static str, words: String, facts: Value| Draft {
        pool: w.pool.clone(),
        kind,
        source: format!("sample:{}:{kind}:{}", w.pool, x.now.timestamp()),
        at: x.now,
        words,
        facts,
        evidence: evidence.clone(),
    };
    if let Some((b, a)) = m.creator {
        x.send(
            base(
                "creator",
                words::creator(sym, &w.pool, whole(b), whole(a), supply_whole, ago),
                json!({"before": whole(b), "after": whole(a), "supply": supply_whole, "since_s": ago}),
            ),
            r,
        )
        .await?;
    }
    if !m.top.is_empty() {
        let moved: u64 = m.top.iter().map(|(b, a)| b - a).sum();
        x.send(
            base(
                "holders",
                words::holders(
                    sym,
                    &w.pool,
                    m.top.len(),
                    TOP,
                    whole(moved),
                    supply_whole,
                    ago,
                ),
                json!({"wallets": m.top.len(), "of": TOP, "moved": whole(moved),
                       "supply": supply_whole, "since_s": ago}),
            ),
            r,
        )
        .await?;
    }
    for s in crate::community::ownership::hooks::entity_sold(old, now, supply) {
        x.send(
            base(
                "entity",
                crate::community::ownership::hooks::sold_words(
                    &super::coin_name(sym, &w.pool),
                    &s,
                    supply,
                    &words::since_words(ago),
                ),
                json!({"entity": s.entity, "accounts": s.accounts, "before": whole(s.before),
                       "after": whole(s.after), "supply": supply_whole, "since_s": ago}),
            ),
            r,
        )
        .await?;
    }
    if let Some((n, b, a)) = m.split {
        x.send(
            base(
                "split",
                words::split(sym, &w.pool, n, split_n, whole(b), whole(a), ago),
                json!({"sampled": n, "about": split_n, "before": whole(b), "after": whole(a),
                       "since_s": ago}),
            ),
            r,
        )
        .await?;
    }
    Ok(())
}

/// Forgets what is past keeping, at most once an hour.
async fn prune(svc: &Service, c: &Community, now: DateTime<Utc>) {
    {
        let mut last = c.watch.last_prune.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| now - t < Span::hours(1)) {
            return;
        }
        *last = Some(now);
    }
    let pg = &svc.store.pg;
    if let Err(e) = store::prune(pg, now).await {
        tracing::warn!(error = %format!("{e:#}"), "watch: pruning failed");
    }
    if let Err(e) = store::dm_expire(pg, now - DM_FRESH).await {
        tracing::warn!(error = %format!("{e:#}"), "watch: expiring DMs failed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acct(a: &str, n: u64) -> Value {
        json!({"address": a, "amount": n.to_string(), "decimals": 6})
    }

    #[test]
    fn the_sample_takes_the_largest_the_copies_and_the_creator() {
        let mut l = vec![acct("vault", 500_000), acct("whale", 90_000)];
        l.extend((0..12).map(|i| acct(&format!("c{i:02}"), 20_000 + i % 2)));
        l.push(acct("small", 5));
        let a = accounts_from_list(&json!(l), "vault", Some("creator-ata"));
        assert!(!a.iter().any(|x| x.address == "vault"));
        let tops: Vec<&Acct> = a.iter().filter(|x| x.is("top")).collect();
        assert_eq!(tops.len(), TOP);
        assert_eq!(tops[0].address, "whale");
        let split: Vec<&Acct> = a.iter().filter(|x| x.is("split")).collect();
        assert_eq!(split.len(), 12);
        let cr = a.iter().find(|x| x.is("creator")).unwrap();
        assert_eq!((cr.address.as_str(), cr.amount), ("creator-ata", None));
        // The JSON round trip keeps everything.
        assert_eq!(accts_of(&accts_json(&a)), a);
        // Too few copies: no split role.
        let l = vec![acct("a", 10), acct("b", 10), acct("c", 9)];
        assert!(
            accounts_from_list(&json!(l), "x", None)
                .iter()
                .all(|x| !x.is("split"))
        );
    }

    fn old(addr: &str, roles: &[&str], n: u64) -> Acct {
        Acct {
            address: addr.into(),
            roles: roles.iter().map(|r| r.to_string()).collect(),
            amount: Some(n),
        }
    }

    #[test]
    fn selling_needs_a_tenth_of_the_holding_and_of_the_supply() {
        let supply = Some(1_000_000_000.0);
        let before = vec![
            old("cr", &["creator", "top"], 50_000_000),
            old("t1", &["top"], 40_000_000),
            old("t2", &["top"], 30_000_000),
            old("t3", &["top"], 2_000_000),
        ];
        let now: HashMap<String, u64> = [
            ("cr".to_string(), 10_000_000),
            ("t1".to_string(), 39_000_000), // 2.5% less: not selling
            // t2 closed its account: zero.
            ("t3".to_string(), 1_000_000), // half, but only 0.1% of supply
        ]
        .into_iter()
        .collect();
        let m = compare(&before, &now, supply);
        assert_eq!(m.creator, Some((50_000_000, 10_000_000)));
        assert_eq!(m.top, vec![(30_000_000, 0), (2_000_000, 1_000_000)]);
        assert_eq!(m.split, None);
        // A rising or unread account is never a sale.
        let m = compare(
            &[old("a", &["top"], 10)],
            &[("a".into(), 20)].into_iter().collect(),
            supply,
        );
        assert_eq!(m, Moved::default());
        let unread = Acct {
            address: "a".into(),
            roles: vec!["creator".into()],
            amount: None,
        };
        assert_eq!(
            compare(&[unread], &HashMap::new(), supply),
            Moved::default()
        );
    }

    #[test]
    fn copies_moving_together_are_one_split_alert_not_top_ones() {
        let supply = Some(1_000_000_000.0);
        let mut before: Vec<Acct> = (0..12)
            .map(|i| old(&format!("c{i}"), &["split", "top"], 498_261))
            .collect();
        before.push(old("whale", &["top"], 100_000_000));
        // Eight copies emptied: 8/12 of their sum.
        let now: HashMap<String, u64> = (8..12)
            .map(|i| (format!("c{i}"), 498_261))
            .chain([("whale".to_string(), 100_000_000)])
            .collect();
        let m = compare(&before, &now, supply);
        assert_eq!(m.split, Some((12, 12 * 498_261, 4 * 498_261)));
        assert!(m.top.is_empty(), "{:?}", m.top);
        // Under a tenth less: nothing.
        let now: HashMap<String, u64> = (1..12)
            .map(|i| (format!("c{i}"), 498_261))
            .chain([("whale".to_string(), 100_000_000)])
            .collect();
        assert_eq!(compare(&before, &now, supply).split, None);
    }
}
