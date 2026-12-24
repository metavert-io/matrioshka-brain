//! The targeted reads (items 4–9 on the current Helius
//! plan, targeted reads only), through the tape's Parsed Events scan and
//! its decoder, inside a sub-allowance of the tape's daily credits
//! (`community.wallets.targeted_credits`, counted as [`CREDITS_KIND`] and
//! in the tape's own allowance and the chain watch's day):
//!
//! - **longer windows** for coins that already have a candidate group or
//!   pair (a link of any strength or a group in the latest run): the pool
//!   from the end of its tape window to `community.wallets.ext_minutes`
//!   after graduation, the PumpSwap program, oldest first;
//! - **trade histories** for candidate wallets (groups' members, links'
//!   ends, the best scored pairs; never hubs, services or bots the filters
//!   leave out), ranked: the wallet's PumpSwap and pump.fun transactions of
//!   the last `community.wallets.history_days` (measured cheapest correct
//!   source: about 11 credits per 100 matched transactions, against 10 per
//!   100 of *every* transaction for `getTransactionsForAddress`, so the scan
//!   is cheaper wherever a wallet does anything else), oldest first, at most
//!   `community.wallets.history_requests` requests; a busy wallet's read
//!   stops there (`partial`, its coverage kept) and its newest page is read
//!   backwards once (`history_newest`). Read again after
//!   [`RECHECK_DAYS`], from where the last one ended.
//!
//! Every answer is kept as evidence (source `helius`, endpoint
//! `parsed-events/scan`) and every swap cites it; coverage per read is
//! explicit (`covered_from`, `covered_to`). Billing as the tape's: charged
//! the most a request costs before it is made, settled to what Helius says
//! it charged.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, TimeZone, Utc};
use mb_store::NewEvidence;
use mb_store::community_forensics_patterns::{
    self as store, HISTORY, HISTORY_NEWEST, NewRead, Page, Read, TradeRow, WINDOW,
};
use serde_json::{Value, json};

use super::super::confound::Confounds;
use super::super::model::Channel;
use super::super::run::Analysis;
use super::super::tape::{Id, Tape};
use super::Cfg;
use super::score::points;
use crate::Service;
use crate::community::Community;
use crate::community::check::PUMP_PROGRAM;
use crate::community::live::{PUMPSWAP_PROGRAM, Reader};
use crate::community::wallets::decode::{self, Venue};
use crate::community::wallets::fingerprint;
use crate::community::wallets::scan::{
    Answer, MAX_REQUEST_CREDITS, SCAN_BUDGET, SCAN_LIMIT, ScanSource,
};

/// The sub-allowance's kind (`community_outside_reads`).
pub const CREDITS_KIND: &str = "wallets.targeted";
/// Windows and wallets planned per run at most.
pub const PLAN_WINDOWS: usize = 100;
pub const PLAN_WALLETS: usize = 100;
/// A wallet's history is read again after this many days.
pub const RECHECK_DAYS: i64 = 7;
/// Reads still waiting after this many days are given up (`skipped`).
pub const STALE_DAYS: i64 = 3;
/// A read is read this long after it ends (finalized and indexed): a
/// window waits for it; a history ends this long before it is planned
/// (review F7).
pub const READY_S: i64 = 120;
/// Answers read per pass.
pub const PAGES_PER_PASS: usize = 20;
pub const GIVE_UP: i32 = 5;
pub const FAILED_COOLDOWN_S: i64 = 6 * 3600;
/// Evidence is pruned this long after a read's end.
pub const EVIDENCE_DAYS: i64 = 62;

/// A read's scan request (successful transactions, finalized, raw
/// transactions in `json`; newest first for `history_newest`).
pub fn body(r: &Read) -> Value {
    let mut b = json!({
        "address": r.address,
        "match": {"programs": r.programs.iter().map(|p| json!({"programId": p})).collect::<Vec<_>>()},
        "time": {"gte": r.from_at.timestamp(), "lt": r.to_at.timestamp()},
        "sortOrder": if r.kind == HISTORY_NEWEST { "desc" } else { "asc" },
        "status": "succeeded",
        "commitment": "finalized",
        "limit": SCAN_LIMIT,
        "rawTransaction": "json",
        "budget": {"maxScannedTransactions": SCAN_BUDGET},
    });
    if let Some(c) = &r.cursor {
        b["paginationToken"] = json!(c);
    }
    b
}

/// The rows one answer gives a read: a window's swaps on its pool, a
/// history's swaps by its wallet (any venue), with the fee payer; and how
/// far the read now covers. `mints` names the coins of PumpSwap pools the
/// brain knows. Pure.
pub fn rows(r: &Read, a: &Answer, mints: &HashMap<String, String>, cap_reached: bool) -> Page {
    let mut p = Page::default();
    for it in &a.items {
        let tx = &it["rawTransaction"];
        let Some(sig) = tx["transaction"]["signatures"][0]
            .as_str()
            .filter(|_| tx.is_object())
        else {
            p.unread += 1;
            continue;
        };
        let found = decode::swaps_in_tx(tx);
        if found.failed {
            continue;
        }
        if found.cut {
            p.unread += 1;
            continue;
        }
        p.transactions += 1;
        let ours: Vec<(usize, &decode::Swap)> = found
            .swaps
            .iter()
            .enumerate()
            .filter(|(_, (s, _))| match r.kind.as_str() {
                WINDOW => {
                    s.venue == Venue::PumpSwap && s.pool.as_deref() == Some(r.address.as_str())
                }
                _ => s.wallet == r.subject,
            })
            .map(|(i, (s, _))| (i, s))
            .collect();
        if ours.is_empty() {
            continue;
        }
        let slot = tx["slot"].as_i64().unwrap_or(0);
        let at = tx["blockTime"]
            .as_i64()
            .or(Some(ours[0].1.ts))
            .and_then(|t| Utc.timestamp_opt(t, 0).single())
            .unwrap_or(r.from_at);
        let traders: Vec<String> = ours.iter().map(|(_, s)| s.wallet.clone()).collect();
        let (f, _) = fingerprint::read(tx, &traders);
        for (i, s) in ours {
            let n = |v: u64| i64::try_from(v).ok();
            let (Some(token), Some(sol), Some(wsol), Some(psol), Some(ptok), Ok(ix)) = (
                n(s.token),
                n(s.sol),
                n(s.wallet_sol),
                n(s.pool_sol),
                n(s.pool_token),
                i16::try_from(i),
            ) else {
                p.dropped += 1;
                continue;
            };
            let mint = match s.venue {
                Venue::Curve => s.mint.clone(),
                Venue::PumpSwap => r
                    .mint
                    .clone()
                    .filter(|_| r.kind == WINDOW)
                    .or_else(|| s.pool.as_ref().and_then(|x| mints.get(x).cloned())),
            };
            p.trades.push(TradeRow {
                at,
                slot,
                signature: sig.to_string(),
                ix,
                venue: s.venue.name(),
                mint,
                pool: s.pool.clone(),
                wallet: s.wallet.clone(),
                buy: s.buy,
                token_raw: token,
                sol_raw: sol,
                wallet_sol_raw: wsol,
                pool_sol_raw: psol,
                pool_token_raw: ptok,
                ix_name: s.ix_name.clone(),
                fee_payer: f.fee_payer.clone(),
            });
        }
    }
    p.scanned = a.scan["scannedTransactions"]
        .as_i64()
        .unwrap_or(0)
        .clamp(0, i32::MAX as i64) as i32;
    let through = a.scan["scannedThrough"]["blockTime"]
        .as_i64()
        .and_then(|t| Utc.timestamp_opt(t, 0).single());
    let done = a.finished();
    let newest = r.kind == HISTORY_NEWEST;
    // What is read now: the whole window once finished; else up to the
    // second scanned through (that second itself may hold more).
    if newest {
        p.covered_to = Some(r.to_at);
        p.covered_from = Some(if done {
            r.from_at
        } else {
            through.map_or(r.to_at, |t| (t + Duration::seconds(1)).min(r.to_at))
        });
    } else {
        p.covered_from = Some(r.from_at);
        p.covered_to = Some(if done {
            r.to_at
        } else {
            through.map_or(r.from_at, |t| t.clamp(r.from_at, r.to_at))
        });
    }
    // One newest page is all a busy wallet's newest part gets.
    let stop = !done && (cap_reached || newest);
    p.state = if done {
        "done"
    } else if stop {
        "partial"
    } else {
        "reading"
    };
    p.cursor = if done || stop { None } else { a.cursor.clone() };
    p
}

/// Why a pass stopped.
#[derive(Debug)]
enum Stop {
    Caps(&'static str),
    Failed(String),
    Db(anyhow::Error),
}

impl From<anyhow::Error> for Stop {
    fn from(e: anyhow::Error) -> Self {
        Stop::Db(e)
    }
}

/// Takes `credits` from the sub-allowance, the tape's allowance and the
/// chain watch's day (each within its cap; what was taken is given back
/// when a later one refuses).
async fn charge(
    svc: &Service,
    r: &Reader,
    own: i64,
    tape: &crate::community::wallets::Cfg,
    now: DateTime<Utc>,
    credits: i64,
) -> Result<(), Stop> {
    let pg = &svc.store.pg;
    let day = now.date_naive();
    let spend = mb_store::community_narratives::outside_spend;
    // Spread over the day like the graduates' windows, or a morning's
    // targeted reads would take their turn.
    let own = tape.so_far(own, now);
    if spend(pg, day, CREDITS_KIND, credits, own).await?.is_none() {
        return Err(Stop::Caps(
            "today's credits for the targeted reads are used",
        ));
    }
    if !crate::community::wallets::spend_automatic(pg, tape, day, credits).await? {
        spend(pg, day, CREDITS_KIND, -credits, i64::MAX).await?;
        return Err(Stop::Caps("today's credits for the tape are used"));
    }
    if mb_store::community::chain_spend(pg, day, credits, r.ceiling())
        .await?
        .is_none()
    {
        spend(pg, day, CREDITS_KIND, -credits, i64::MAX).await?;
        spend(
            pg,
            day,
            crate::community::wallets::CREDITS_KIND,
            -credits,
            i64::MAX,
        )
        .await?;
        return Err(Stop::Caps("today's Solana reading allowance is used"));
    }
    Ok(())
}

/// Records `credits` (negative gives back) on all three, past the caps.
async fn settle(svc: &Service, now: DateTime<Utc>, credits: i64) -> anyhow::Result<()> {
    let pg = &svc.store.pg;
    let day = now.date_naive();
    let spend = mb_store::community_narratives::outside_spend;
    spend(pg, day, CREDITS_KIND, credits, i64::MAX).await?;
    spend(
        pg,
        day,
        crate::community::wallets::CREDITS_KIND,
        credits,
        i64::MAX,
    )
    .await?;
    mb_store::community::chain_spend(pg, day, credits, i64::MAX).await?;
    Ok(())
}

/// Reads one answer for `r` and stores it.
async fn read_one(
    svc: &Service,
    src: &ScanSource,
    chain: &Reader,
    cfg: &Cfg,
    tape: &crate::community::wallets::Cfg,
    r: &Read,
    now: DateTime<Utc>,
) -> Result<Page, Stop> {
    let pg = &svc.store.pg;
    charge(
        svc,
        chain,
        cfg.targeted_credits,
        tape,
        now,
        MAX_REQUEST_CREDITS,
    )
    .await?;
    let b = body(r);
    let a = match src.scan(&b).await {
        Ok(a) => a,
        Err(e) => {
            if !e.billed() {
                settle(svc, now, -MAX_REQUEST_CREDITS).await?;
            }
            let why = e.to_string();
            store::failed(pg, r.id, &why, e.counts(), GIVE_UP, FAILED_COOLDOWN_S, now).await?;
            return Err(Stop::Failed(why));
        }
    };
    let cost = a.credits();
    if cost != MAX_REQUEST_CREDITS {
        settle(svc, now, cost - MAX_REQUEST_CREDITS).await?;
    }
    let stored = async {
        let bytes = a.evidence(&b);
        let hash = svc
            .store
            .evidence
            .put(NewEvidence {
                source: "helius",
                endpoint: "parsed-events/scan",
                params: json!({"targeted_read": r.id, "kind": r.kind, "subject": r.subject,
                               "address": r.address, "cursor": r.cursor}),
                status: 200,
                fetched_at: now,
                latency_ms: Some(a.latency_ms as i32),
                items: a.items.len() as i32,
                bytes: &bytes,
            })
            .await?;
        let pools: Vec<String> = a
            .items
            .iter()
            .flat_map(|it| decode::swaps_in_tx(&it["rawTransaction"]).swaps)
            .filter_map(|(s, _)| s.pool)
            .collect::<BTreeSet<String>>()
            .into_iter()
            .collect();
        let mints: HashMap<String, String> =
            store::pool_mints(pg, &pools).await?.into_iter().collect();
        let cap = r.kind == HISTORY && i64::from(r.requests) + 1 >= cfg.history_requests;
        let mut p = rows(r, &a, &mints, cap);
        p.credits = cost.clamp(0, i32::MAX as i64) as i32;
        p.evidence = hash.to_vec();
        let source = if r.kind == WINDOW {
            "window"
        } else {
            "history"
        };
        store::save_page(pg, r, source, &p, now).await?;
        if r.kind == HISTORY
            && p.state == "partial"
            && let Some(to) = p.covered_to
        {
            plan_newest(pg, r, to, now).await?;
        }
        anyhow::Ok(p)
    }
    .await;
    match stored {
        Ok(p) => Ok(p),
        Err(e) => {
            let why = format!("storing a paid answer failed: {e:#}");
            store::failed(pg, r.id, &why, true, GIVE_UP, FAILED_COOLDOWN_S, now).await?;
            Err(Stop::Failed(why))
        }
    }
}

/// A busy wallet's history stopped at its request cap: its newest page,
/// read backwards once, from where the oldest part got to (`from`).
async fn plan_newest(
    pg: &sqlx::PgPool,
    r: &Read,
    from: DateTime<Utc>,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    if from >= r.to_at {
        return Ok(());
    }
    store::plan(
        pg,
        &[NewRead {
            kind: HISTORY_NEWEST,
            subject: r.subject.clone(),
            address: r.address.clone(),
            programs: r.programs.clone(),
            mint: None,
            from_at: from,
            to_at: r.to_at,
            rank: r.rank,
            reason: json!({"after": r.id, "why": "the oldest part reached the request cap"}),
            run_id: r.run_id,
        }],
        now,
    )
    .await?;
    Ok(())
}

/// One pass of the reader: the highest ranked reads that are ready, within
/// the day's credits. What it did.
pub async fn pass(
    svc: &Service,
    c: &Community,
    src: &ScanSource,
    chain: &Reader,
) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let cfg = Cfg::load(pg).await?;
    let tape = crate::community::wallets::Cfg::load(pg).await?;
    if !cfg.on || !tape.on || cfg.targeted_credits == 0 {
        return Ok(json!({"state": "off"}));
    }
    let now = c.now();
    let skipped = store::skip_stale(pg, now - Duration::days(STALE_DAYS), now).await?;
    let (mut pages, mut swaps, mut finished) = (0usize, 0usize, 0usize);
    let mut stopped: Option<String> = None;
    while pages < PAGES_PER_PASS {
        let now = c.now();
        // Only reads that are ready: one that isn't never holds up the
        // rest (review F4).
        let Some(r) = store::next(pg, now, READY_S).await? else {
            break;
        };
        if r.kind == HISTORY && i64::from(r.requests) >= cfg.history_requests {
            // The cap was lowered while it was read: partial, and its
            // newest page planned as when a read reaches it (review F8).
            store::stop_partial(pg, r.id, now).await?;
            plan_newest(pg, &r, r.covered_to.unwrap_or(r.from_at), now).await?;
            continue;
        }
        match read_one(svc, src, chain, &cfg, &tape, &r, now).await {
            Ok(p) => {
                pages += 1;
                swaps += p.trades.len();
                finished += usize::from(p.state != "reading");
            }
            Err(Stop::Caps(why)) => {
                stopped = Some(why.to_string());
                break;
            }
            Err(Stop::Failed(why)) => {
                stopped = Some(format!("a read failed: {why}"));
                break;
            }
            Err(Stop::Db(e)) => return Err(e),
        }
    }
    Ok(
        json!({"pages": pages, "swaps": swaps, "finished": finished, "skipped": skipped, "stopped": stopped}),
    )
}

/// After a run: its pair rows stored, and the reads it calls for planned.
pub async fn after_run(
    svc: &Service,
    run_id: i64,
    t: &Tape,
    a: &Analysis,
    now: DateTime<Utc>,
) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let rows: Vec<store::PairRow> = a
        .pairs
        .iter()
        .map(|r| {
            let (x, y) = (t.name(r.a).to_string(), t.name(r.b).to_string());
            let (x, y) = if x <= y { (x, y) } else { (y, x) };
            store::PairRow {
                a: x,
                b: y,
                score: r.score as i32,
                label: r.label.to_string(),
                families: r.families.iter().map(|f| f.to_string()).collect(),
                features: r.features_json(),
            }
        })
        .collect();
    store::insert_pairs(pg, run_id, &rows).await?;
    let cfg = Cfg::load(pg).await?;
    if !cfg.on || cfg.targeted_credits == 0 {
        return Ok(json!({"pairs_stored": rows.len(), "planned": "off"}));
    }
    let (windows, wallets) = candidates(t, a);
    let planned = plan(svc, run_id, t, &cfg, &windows, &wallets, now).await?;
    Ok(json!({"pairs_stored": rows.len(), "planned": planned}))
}

/// Candidates with their rank, the highest first.
pub type Ranked<T> = Vec<(T, f64)>;

/// The coins (by tape index) and wallets a run calls for reading, each with
/// its rank: coins of links (their strength's points) and groups (three
/// each); wallets of groups (core 3, support 2), links (their strength's
/// points) and pair rows (their score). Hubs, services and wallets the
/// filters leave out are never read.
pub fn candidates(t: &Tape, a: &Analysis) -> (Ranked<u32>, Ranked<Id>) {
    let c: &Confounds = &a.confounds;
    let mut coins: BTreeMap<u32, f64> = BTreeMap::new();
    let mut wallets: BTreeMap<Id, f64> = BTreeMap::new();
    let ok = |w: Id| !c.is_hub(w) && !c.excluded(w) && !t.is_service(w);
    for l in &a.links {
        let pts = f64::from(points(l.strength));
        for coin in &l.coins {
            *coins.entry(*coin).or_default() += pts;
        }
        for w in [l.from, l.to] {
            if ok(w) {
                let e = wallets.entry(w).or_default();
                *e = e.max(pts);
            }
        }
    }
    for g in &a.groups {
        for coin in &g.coins {
            *coins.entry(*coin).or_default() += 3.0;
        }
        for (ms, pts) in [(&g.group.core, 3.0), (&g.group.support, 2.0)] {
            for w in ms.iter().copied().filter(|w| ok(*w)) {
                let e = wallets.entry(w).or_default();
                *e = (*e).max(pts)
                    + if g.kind == Channel::Coordination {
                        0.5
                    } else {
                        0.0
                    };
            }
        }
    }
    for r in &a.pairs {
        for w in [r.a, r.b] {
            if ok(w) {
                *wallets.entry(w).or_default() += f64::from(r.score) / 4.0;
            }
        }
    }
    let mut cs: Vec<(u32, f64)> = coins.into_iter().collect();
    cs.sort_by(|x, y| y.1.total_cmp(&x.1).then(x.0.cmp(&y.0)));
    let mut ws: Vec<(Id, f64)> = wallets.into_iter().collect();
    ws.sort_by(|x, y| y.1.total_cmp(&x.1).then(t.name(x.0).cmp(t.name(y.0))));
    (cs, ws)
}

/// Plans the longer windows and histories a run calls for, the highest
/// ranked first (at most [`PLAN_WINDOWS`] windows and [`PLAN_WALLETS`]
/// histories; review F5). A read done, partial or being read is handled; one
/// still waiting (pending, or failed and backing off) is planned again in
/// place, so it doesn't go stale while runs keep asking for it, and one
/// given up (`skipped`) is waiting again (review F6). Histories are read
/// again after [`RECHECK_DAYS`], from where the last finished one ended, and
/// end [`READY_S`] before now (review F7).
pub async fn plan(
    svc: &Service,
    run_id: i64,
    t: &Tape,
    cfg: &Cfg,
    coins: &[(u32, f64)],
    wallets: &[(Id, f64)],
    now: DateTime<Utc>,
) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let now = Utc
        .timestamp_opt(now.timestamp(), 0)
        .single()
        .unwrap_or(now);
    let mut coins: Vec<(u32, f64)> = coins.to_vec();
    coins.sort_by(|x, y| {
        y.1.total_cmp(&x.1)
            .then_with(|| t.coins[x.0 as usize].mint.cmp(&t.coins[y.0 as usize].mint))
    });
    let mints: Vec<String> = coins
        .iter()
        .map(|(c, _)| t.coins[*c as usize].mint.clone())
        .collect();
    let handled = |st: &str| matches!(st, "done" | "partial" | "reading");
    let last_w: HashMap<String, store::Latest> = store::latest(pg, WINDOW, &mints)
        .await?
        .into_iter()
        .map(|x| (x.subject.clone(), x))
        .collect();
    let pools: HashMap<String, store::PoolWindow> = store::pool_windows(pg, &mints)
        .await?
        .into_iter()
        .map(|w| (w.mint.clone(), w))
        .collect();
    let mut new = vec![];
    for ((_, rank), mint) in coins.iter().zip(&mints) {
        if new.len() >= PLAN_WINDOWS {
            break;
        }
        if last_w.get(mint).is_some_and(|x| handled(&x.state)) {
            continue;
        }
        let Some(w) = pools.get(mint) else {
            continue;
        };
        let to = w.graduated_at + Duration::minutes(cfg.ext_minutes);
        if to <= w.to_at {
            continue;
        }
        new.push(NewRead {
            kind: WINDOW,
            subject: w.mint.clone(),
            address: w.pool.clone(),
            programs: vec![PUMPSWAP_PROGRAM.to_string()],
            mint: Some(w.mint.clone()),
            from_at: w.to_at,
            to_at: to,
            rank: *rank,
            reason: json!({"run": run_id, "why": "a candidate group or pair traded it"}),
            run_id: Some(run_id),
        });
    }
    let n_windows = new.len();
    let names: Vec<String> = wallets
        .iter()
        .map(|(w, _)| t.name(*w).to_string())
        .collect();
    let last: HashMap<String, store::Latest> = store::latest(pg, HISTORY, &names)
        .await?
        .into_iter()
        .map(|x| (x.subject.clone(), x))
        .collect();
    let (oldest, end) = (
        now - Duration::days(cfg.history_days),
        now - Duration::seconds(READY_S),
    );
    let mut n_wallets = 0;
    for (w, r) in wallets {
        if n_wallets >= PLAN_WALLETS {
            break;
        }
        let name = t.name(*w).to_string();
        let (from, to) = match last.get(&name) {
            Some(x) if x.state == "reading" => continue,
            // Still waiting: planned again in place.
            Some(x) if x.state == "pending" || x.state == "failed" => (x.from_at, x.to_at),
            Some(x) if handled(&x.state) && x.to_at > now - Duration::days(RECHECK_DAYS) => {
                continue;
            }
            // Never read, read over a week ago, or given up: from where
            // the last finished one ended.
            x => (
                x.and_then(|x| x.finished_to)
                    .map_or(oldest, |f| f.max(oldest)),
                end,
            ),
        };
        if from >= to {
            continue;
        }
        new.push(NewRead {
            kind: HISTORY,
            subject: name.clone(),
            address: name,
            programs: vec![PUMPSWAP_PROGRAM.to_string(), PUMP_PROGRAM.to_string()],
            mint: None,
            from_at: from,
            to_at: to,
            rank: *r,
            reason: json!({"run": run_id, "why": "a candidate wallet (a group, a link or a scored pair)"}),
            run_id: Some(run_id),
        });
        n_wallets += 1;
    }
    let added = store::plan(pg, &new, now).await?;
    Ok(json!({"windows": n_windows, "histories": n_wallets, "new": added}))
}

/// The reader's status: reads by kind and state, today's credits.
pub async fn status(svc: &Service, c: &Community) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let cfg = Cfg::load(pg).await?;
    let day = c.now().date_naive();
    let used = mb_store::community_narratives::outside_count(pg, day, CREDITS_KIND).await?;
    Ok(json!({
        "on": cfg.on,
        "today": {"credits": used, "allowance": cfg.targeted_credits},
        "reads": store::counts(pg).await?,
        "settings": {"ext_minutes": cfg.ext_minutes, "history_days": cfg.history_days,
                     "history_requests": cfg.history_requests, "max_lag_s": cfg.max_lag_s},
    }))
}

/// Removes old answers' evidence (no swap cites them any more).
pub async fn prune(svc: &Service, now: DateTime<Utc>) -> anyhow::Result<usize> {
    let hashes = store::prune(&svc.store.pg, now - Duration::days(EVIDENCE_DAYS), now).await?;
    let dir = svc.store.evidence.dir().to_path_buf();
    for h in &hashes {
        if let Ok(h) = <[u8; 32]>::try_from(h.as_slice()) {
            let _ =
                tokio::fs::remove_file(mb_store::evidence::EvidenceStore::path_for(&dir, &h)).await;
        }
    }
    Ok(hashes.len())
}

/// The brain's hook (through `forensics::job::start`): the reader, every
/// 30 seconds while there is work and credit, pruning every 6 hours.
pub fn start(svc: &Service, c: &Arc<Community>) {
    let Some(src) = ScanSource::from_env() else {
        tracing::info!("forensics: the targeted reads are off: no Helius scan");
        return;
    };
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(StdDuration::from_secs(120)).await;
        let mut last_prune: Option<std::time::Instant> = None;
        loop {
            let mut wait = 120;
            if let Some(r) = c.check.extras() {
                let r = r.for_extras();
                match pass(&svc, &c, &src, &r).await {
                    Ok(v) => {
                        if v["pages"].as_u64().unwrap_or(0) > 0 {
                            tracing::info!(pass = %v, "forensics: targeted reads");
                        }
                        if v["pages"].as_u64().unwrap_or(0) as usize >= PAGES_PER_PASS {
                            wait = 30;
                        }
                    }
                    Err(e) => {
                        tracing::warn!(error = %format!("{e:#}"), "forensics: the targeted reads failed")
                    }
                }
            }
            if last_prune.is_none_or(|t| t.elapsed() > StdDuration::from_secs(6 * 3600)) {
                match prune(&svc, c.now()).await {
                    Ok(n) if n > 0 => {
                        tracing::info!(answers = n, "forensics: old targeted evidence pruned")
                    }
                    Ok(_) => {}
                    Err(e) => {
                        tracing::warn!(error = %format!("{e:#}"), "forensics: pruning targeted evidence failed")
                    }
                }
                last_prune = Some(std::time::Instant::now());
            }
            tokio::time::sleep(StdDuration::from_secs(wait)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let path = format!(
            "{}/tests/fixtures/community/forensics/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn read(kind: &str, subject: &str, address: &str, v: &Value) -> Read {
        let t = |k: &str| {
            Utc.timestamp_opt(v["request"]["time"][k].as_i64().unwrap(), 0)
                .single()
                .unwrap()
        };
        Read {
            id: 1,
            kind: kind.into(),
            subject: subject.into(),
            address: address.into(),
            programs: vec![PUMPSWAP_PROGRAM.into(), PUMP_PROGRAM.into()],
            mint: None,
            from_at: t("gte"),
            to_at: t("lt"),
            state: "pending".into(),
            rank: 1.0,
            reason: json!({}),
            run_id: None,
            cursor: None,
            requests: 0,
            transactions: 0,
            swaps: 0,
            unread: 0,
            dropped: 0,
            credits: 0,
            scanned: 0,
            errors: 0,
            outages: 0,
            fails: 0,
            retry_at: None,
            last_error: None,
            covered_from: None,
            covered_to: None,
            planned_at: t("gte"),
            started_at: None,
            done_at: None,
            complete: false,
        }
    }

    /// A real wallet's history page (recorded 2026-12-21): its swaps are
    /// decoded by the tape's decoder, only the wallet's own, with coins and
    /// fee payers; the read is finished and covers its whole span.
    #[test]
    fn a_recorded_history_page_gives_the_wallets_own_swaps() {
        let v = fixture("history-3Mp.json");
        let w = v["request"]["address"].as_str().unwrap();
        let r = read(HISTORY, w, w, &v);
        let a = Answer::parse(&v["answer"], 0, 0).unwrap();
        assert!(a.finished());
        let p = rows(&r, &a, &HashMap::new(), false);
        assert!(!p.trades.is_empty(), "{p:?}");
        assert!(p.trades.iter().all(|x| x.wallet == w));
        assert!(
            p.trades
                .iter()
                .all(|x| x.mint.is_some() || x.pool.is_some())
        );
        assert_eq!(p.state, "done");
        assert_eq!(
            (p.covered_from, p.covered_to),
            (Some(r.from_at), Some(r.to_at))
        );
        assert_eq!(p.scanned, 13);
        assert_eq!(a.credits(), 12);
        // The same body the read asks for: both programs, oldest first.
        let b = body(&r);
        assert_eq!(b["match"]["programs"].as_array().unwrap().len(), 2);
        assert_eq!(b["sortOrder"], "asc");
    }

    /// A real longer window (15 to 120 minutes after a graduation): the
    /// pool's swaps, each with the window's coin.
    #[test]
    fn a_recorded_longer_window_gives_its_pools_swaps() {
        let v = fixture("window-4Wc-ext.json");
        let pool = v["request"]["address"].as_str().unwrap();
        let mut r = read(WINDOW, "MINT4Wc", pool, &v);
        r.mint = Some("MINT4Wc".into());
        r.programs = vec![PUMPSWAP_PROGRAM.into()];
        let a = Answer::parse(&v["answer"], 0, 0).unwrap();
        let p = rows(&r, &a, &HashMap::new(), false);
        assert!(!p.trades.is_empty());
        assert!(
            p.trades
                .iter()
                .all(|x| x.pool.as_deref() == Some(pool) && x.mint.as_deref() == Some("MINT4Wc"))
        );
        assert_eq!(p.state, "done");
    }

    /// An unfinished page: reading on with its cursor, covering up to the
    /// second scanned through; at the request cap, partial with no cursor;
    /// a newest page is partial after one answer, covering from the second
    /// after the one scanned through.
    #[test]
    fn unfinished_pages_cover_what_was_scanned() {
        let v = fixture("history-3Mp.json");
        let w = v["request"]["address"].as_str().unwrap();
        let r = read(HISTORY, w, w, &v);
        let mut ans = v["answer"].clone();
        ans["scan"]["stoppedOn"] = json!("limit");
        ans["paginationToken"] = json!("9:9");
        let through = ans["scan"]["scannedThrough"]["blockTime"].as_i64().unwrap();
        let a = Answer::parse(&ans, 0, 0).unwrap();
        let p = rows(&r, &a, &HashMap::new(), false);
        assert_eq!(p.state, "reading");
        assert_eq!(p.cursor.as_deref(), Some("9:9"));
        assert_eq!(p.covered_to.unwrap().timestamp(), through);
        let p = rows(&r, &a, &HashMap::new(), true);
        assert_eq!((p.state, p.cursor.is_none()), ("partial", true));
        let mut n = r.clone();
        n.kind = HISTORY_NEWEST.into();
        let p = rows(&n, &a, &HashMap::new(), false);
        assert_eq!(p.state, "partial");
        assert_eq!(p.covered_from.unwrap().timestamp(), through + 1);
        assert_eq!(body(&n)["sortOrder"], "desc");
    }

    /// The recorded measurement's answers (outside the repo:
    /// `PATTERNS_REAL_DIR`, each file `{request, answer}`) decoded as the
    /// reader does: per answer, transactions, the subject's swaps, credits.
    #[test]
    #[ignore]
    fn recorded_answers_decode() {
        let Ok(dir) = std::env::var("PATTERNS_REAL_DIR") else {
            return;
        };
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "json") && !p.ends_with("summary.json"))
            .collect();
        files.sort();
        let (mut credits, mut txs, mut swaps) = (0i64, 0i64, 0usize);
        for f in files {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
            if !v["request"].is_object() || !v["answer"]["data"].is_array() {
                continue;
            }
            let a = Answer::parse(&v["answer"], 0, 0).unwrap();
            let addr = v["request"]["address"].as_str().unwrap_or("");
            let name = f.file_name().unwrap().to_string_lossy().to_string();
            let kind = if name.starts_with("x-") {
                WINDOW
            } else {
                HISTORY
            };
            let mut r = read(kind, addr, addr, &v);
            r.mint = Some("M".into());
            let p = rows(&r, &a, &HashMap::new(), false);
            credits += a.credits();
            txs += i64::from(p.transactions);
            swaps += p.trades.len();
            eprintln!(
                "{name}: {} items, {} transactions read, {} swaps of the subject, {} unread, {} credits",
                a.items.len(),
                p.transactions,
                p.trades.len(),
                p.unread,
                a.credits()
            );
        }
        eprintln!(
            "in all: {credits} credits, {txs} transactions, {swaps} swaps: {:.3} credits a swap",
            credits as f64 / swaps.max(1) as f64
        );
    }
}
