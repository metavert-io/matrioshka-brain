//! The money paths' reads (hidden ownership items 1–3;
//! spec docs/ownership-2.md §4a–§4c), in the linking job before the
//! analysis, for candidates only: the wallets of the latest run's
//! behavioural and fingerprint groups and links, the strongest first.
//!
//! The cheapest correct source (measured 2026-12-21, docs §4a): Helius's
//! `getTransfersByAddress` (10 credits a request, flat, up to 100 parsed
//! transfers, filtered by direction, mint, amount and top-level
//! instruction), against `getTransactionsForAddress` (10 credits per 100
//! full transactions: a trading wallet's history is mostly swaps, so finding
//! its few sweeps costs pages). Per candidate:
//!
//! 1. its funding chain: each wallet's first incoming SOL (oldest first, 10
//!    rows), back `community.wallets.path_hops` hops; before following a
//!    funder further, the relayer rule on it (`getSignaturesForAddress`,
//!    1,000, 1 credit); stopping at exchanges, services and hubs;
//! 2. its outflows: SOL it sent itself (top-level, ≥ 0.05 SOL) since the
//!    span began;
//!
//! then, for the run: the wallets two candidates or more sent SOL to (their
//! SOL transfers both ways and their latest 1,000 signatures: the relayer
//! rule, memos, Victor's forwarding test), the coin sent to wallets that
//! sold it without buying it in the windows (`consolidated`), every
//! transfer a link would rest on read again (`getTransaction`, 1 credit)
//! and decoded by the brain, and the per-exchange check of one listed
//! exchange whose check is missing or a month old.
//!
//! A read that fails (the node errs) or comes back empty (a transaction it
//! doesn't have yet) is unread, never a contradiction: remembered (a
//! `failed` read, apart from any earlier good one) and read again at the
//! next run, then after a week (`paths::retry_due`); one failure never stops
//! the rest of its stage, only a used-up allowance (or a node failing
//! [`FAIL_STREAK`] times in a row) does.
//!
//! Budget: every call is charged to the money paths' own allowance
//! (`community.wallets.path_credits`, counted as [`PATH_KIND`]), the tape's
//! (`community.wallets.daily_credits`, `wallets.credits`) and the chain
//! watch's day (the extras' reader); any of them running out stops the
//! reads until 00:00 UTC. Every answer is kept as evidence and stored as a
//! read (`community_wallet_reads`), so nothing is read twice (funding
//! never again; the others after [`RECHECK_DAYS`]) and a run stopped part
//! way resumes where it stopped.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{DateTime, Duration, Utc};
use mb_perceive::solana::meter::rpc_credits;
use mb_store::community_forensics_paths::{self as ps, ExchangeCheck, ReadRow};
use serde_json::{Value, json};

use super::Cfg;
use super::confound;
use super::exchanges::{self, Recv};
use super::paths::{self, Flow, SOL_MINT, SWEEP_MIN_LAMPORTS, Stop};
use super::tape::{self, Id, Tape};
use crate::Service;
use crate::community::live::{ReadError, Reader};
use crate::community::wallets::CREDITS_KIND;

/// The money paths' allowance kind (`community_outside_reads`).
pub const PATH_KIND: &str = "wallets.paths.credits";
/// Outflows, receivers and coin reads are read again after this many days.
pub const RECHECK_DAYS: i64 = 7;
/// An exchange is checked again after this many days.
pub const CHECK_EVERY_DAYS: i64 = 30;
/// Reads (funding aside) are kept this many days.
pub const KEEP_DAYS: i64 = 62;
/// Funding rows asked for (oldest first): the first payment is among them.
pub const FUNDING_ROWS: u64 = 10;
/// Shared receivers, coins and transactions read per run at most.
pub const RECEIVER_READS: usize = 20;
pub const COIN_READS: usize = 10;
pub const DECODE_READS: usize = 300;
/// How many candidates the latest run offers at most.
pub const CANDIDATES: i64 = 2_000;
/// Failed calls in a row that stop the run's reads (the node is down).
pub const FAIL_STREAK: usize = 5;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The settings the analysis needs on the tape: hops, and the exchanges
/// whose deposits link (listed and checked per customer).
pub async fn prepare(pg: &sqlx::PgPool, cfg: &Cfg, t: &mut Tape) -> anyhow::Result<()> {
    t.paths.hops = cfg.path_hops;
    let checks = ps::exchange_checks(pg).await?;
    t.paths.enabled = enabled(&cfg.deposit_exchanges, &checks);
    Ok(())
}

/// Exchanges listed by the owner whose latest check says per customer.
pub fn enabled(listed: &[String], checks: &[ExchangeCheck]) -> BTreeSet<String> {
    listed
        .iter()
        .filter(|e| {
            checks
                .iter()
                .any(|c| &c.exchange == *e && c.result == "per_customer")
        })
        .cloned()
        .collect()
}

/// Calls within the allowances, every answer kept.
struct Calls<'a> {
    svc: &'a Service,
    r: &'a Reader,
    now: DateTime<Utc>,
    path_cap: i64,
    tape: crate::community::wallets::Cfg,
    credits: i64,
    calls: BTreeMap<&'static str, usize>,
    stopped: Option<&'static str>,
    /// Failed calls in a row, and the last one's error (plain, short).
    streak: usize,
    error: String,
    /// Reads remembered as failed or empty this run.
    missed: usize,
}

impl Calls<'_> {
    async fn refund(&self, kinds: &[&str], n: i64) {
        for k in kinds {
            let _ = mb_store::community_narr_views::outside_refund(
                &self.svc.store.pg,
                self.now.date_naive(),
                k,
                n,
            )
            .await;
        }
    }

    /// One call: its result and the stored answer's hash, or `None` (the
    /// allowance ran out: `stopped`; or the node failed).
    async fn call(&mut self, method: &'static str, params: Value) -> Option<(Value, String)> {
        if self.stopped.is_some() {
            return None;
        }
        let n = rpc_credits(method) as i64;
        let pg = &self.svc.store.pg;
        let day = self.now.date_naive();
        let spend = |kind: &'static str, cap: i64| {
            mb_store::community_narratives::outside_spend(pg, day, kind, n, cap)
        };
        match spend(PATH_KIND, self.path_cap).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                self.stopped = Some("the money paths' daily credits are used up");
                return None;
            }
            Err(e) => {
                tracing::warn!(error = %format!("{e:#}"), "forensics: path allowance");
                self.stopped = Some("the allowance couldn't be read");
                return None;
            }
        }
        match crate::community::wallets::spend_automatic(pg, &self.tape, day, n).await {
            Ok(true) => {}
            _ => {
                self.refund(&[PATH_KIND], n).await;
                self.stopped = Some("the tape's daily credits are used up");
                return None;
            }
        }
        let raw = match self.r.call(method, params.clone(), self.now).await {
            Ok(x) => x,
            Err(ReadError::Paused) => {
                self.refund(&[PATH_KIND, CREDITS_KIND], n).await;
                self.stopped = Some("today's Solana reading allowance is used up");
                return None;
            }
            Err(ReadError::Failed(e)) => {
                tracing::debug!(error = %format!("{e:#}"), method, "forensics: a path read failed");
                self.credits += n;
                self.error =
                    crate::community::live::clean(&format!("{e:#}"), 200).unwrap_or_default();
                self.streak += 1;
                if self.streak >= FAIL_STREAK {
                    self.stopped = Some("Solana reads kept failing");
                }
                return None;
            }
        };
        self.streak = 0;
        self.credits += n;
        *self.calls.entry(method).or_default() += 1;
        let ev = crate::community::live::keep(self.svc, method, &params, &raw, self.now)
            .await
            .map(|h| hex(&h))
            .unwrap_or_default();
        Some((raw.result, ev))
    }
}

/// Stores a read and puts it on the tape (forgetting its failures).
async fn keep(
    pg: &sqlx::PgPool,
    t: &mut Tape,
    index: &HashMap<String, u32>,
    row: ReadRow,
) -> anyhow::Result<()> {
    ps::put_read(pg, &row).await?;
    ps::clear_failure(pg, &row.address, &row.kind, &row.key).await?;
    t.paths
        .failed
        .remove(&(row.kind.clone(), row.address.clone(), row.key.clone()));
    tape::put_read(t, index, &row);
    Ok(())
}

/// Remembers a read that failed (the node erred: `error` empty takes the
/// call's) or came back empty, in the store and on the tape: unread, read
/// again once due.
async fn missed(
    calls: &mut Calls<'_>,
    t: &mut Tape,
    kind: &str,
    address: &str,
    key: &str,
    error: &str,
    evidence: &[String],
) -> anyhow::Result<()> {
    let error = if error.is_empty() {
        calls.error.clone()
    } else {
        error.to_string()
    };
    let ev: Vec<String> = evidence.iter().filter(|e| !e.is_empty()).cloned().collect();
    let tries = ps::put_failure(
        &calls.svc.store.pg,
        address,
        kind,
        key,
        &error,
        &ev,
        calls.now,
    )
    .await?;
    t.paths.failed.insert(
        (kind.to_string(), address.to_string(), key.to_string()),
        paths::Failure {
            tries: tries.clamp(1, u32::MAX as i64) as u32,
            at: calls.now.timestamp(),
        },
    );
    calls.missed += 1;
    Ok(())
}

/// The brain's own count of the wallets `f` first funded (the ownership
/// maps'), onto the tape and into `fan` (the larger of it and the reads').
async fn stored_count(
    pg: &sqlx::PgPool,
    t: &mut Tape,
    fan: &mut HashMap<Id, usize>,
    f: Id,
) -> anyhow::Result<()> {
    if !t.funded.contains_key(&f) {
        let name = t.name(f).to_string();
        for (_, n) in mb_store::community_breadth::funded_counts(pg, &[name]).await? {
            t.funded.insert(f, n);
        }
    }
    if let Some(n) = t.funded.get(&f) {
        let e = fan.entry(f).or_default();
        *e = (*e).max((*n).max(0) as usize);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn row(
    address: &str,
    kind: &str,
    key: &str,
    state: &str,
    flows: &[Flow],
    facts: Value,
    ev: &str,
    credits: i64,
    now: DateTime<Utc>,
) -> ReadRow {
    ReadRow {
        address: address.to_string(),
        kind: kind.to_string(),
        key: key.to_string(),
        state: state.to_string(),
        rows: Value::Array(flows.iter().map(Flow::compact).collect()),
        facts,
        evidence: if ev.is_empty() {
            vec![]
        } else {
            vec![ev.to_string()]
        },
        credits: credits as i32,
        read_at: now,
    }
}

/// The reads a run makes, then the settings put on the tape; a summary.
pub async fn trace(
    svc: &Service,
    r: &Reader,
    cfg: &Cfg,
    t: &mut Tape,
    now: DateTime<Utc>,
) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    prepare(pg, cfg, t).await?;
    let tape = crate::community::wallets::Cfg::load(pg).await?;
    let mut calls = Calls {
        svc,
        r,
        now,
        path_cap: cfg.path_credits,
        tape,
        credits: 0,
        calls: BTreeMap::new(),
        stopped: None,
        streak: 0,
        error: String::new(),
        missed: 0,
    };
    let now_s = now.timestamp();
    if let Err(e) = ps::prune_reads(pg, now - Duration::days(KEEP_DAYS)).await {
        tracing::warn!(error = %format!("{e:#}"), "forensics: pruning reads failed");
    }
    let index: HashMap<String, u32> = t
        .coins
        .iter()
        .enumerate()
        .map(|(i, c)| (c.mint.clone(), i as u32))
        .collect();
    let p = cfg.params();
    // Candidates: the latest run's behavioural and fingerprint wallets.
    let mut cands: Vec<String> = vec![];
    if let Some(run) = mb_store::community_forensics::latest_run(pg).await? {
        cands = ps::candidates(pg, run.id, CANDIDATES).await?;
    }
    let since = now - Duration::days(RECHECK_DAYS);
    let fresh_out: BTreeSet<String> = ps::read_keys_since(pg, "outflow", &cands, since)
        .await?
        .into_iter()
        .map(|(a, _)| a)
        .collect();
    let conf = confound::classify(t, &p);
    let mut fan = paths::fans(t);
    let (mut new, mut done, mut decoded) = (0usize, 0usize, 0usize);
    for w in &cands {
        if calls.stopped.is_some() || new >= cfg.path_wallets {
            break;
        }
        let id = t.names.id(w);
        if conf.excluded(id) {
            continue;
        }
        let mut read_any = false;
        // 1. The funding chain, completed hop by hop.
        for _ in 0..(cfg.path_hops * 2 + 2) {
            let (ch, why) = paths::chain(t, &conf, &p, &fan, id);
            if why != Stop::Unread {
                break;
            }
            let node = ch.last().map(|s| s.funder).unwrap_or(id);
            let name = t.name(node).to_string();
            // A read of it that failed waits until it is due again.
            if !t.paths.due("funding", &name, "", now_s) {
                break;
            }
            if node != id && !t.checked.contains_key(&node) {
                // The relayer rule before following a funder further.
                let params =
                    json!([name, {"limit": crate::community::ownership::model::SERVICE_TXS}]);
                let Some((res, ev)) = calls.call("getSignaturesForAddress", params).await else {
                    if calls.stopped.is_none() {
                        read_any = true;
                        missed(&mut calls, t, "funding", &name, "", "", &[]).await?;
                    }
                    break;
                };
                read_any = true;
                relayer(svc, t, &name, &res, &ev, now).await?;
                continue;
            }
            let params = json!([name, {"direction": "in", "mint": SOL_MINT, "sortOrder": "asc",
                                       "limit": FUNDING_ROWS}]);
            let Some((res, ev)) = calls.call("getTransfersByAddress", params).await else {
                if calls.stopped.is_none() {
                    read_any = true;
                    missed(&mut calls, t, "funding", &name, "", "", &[]).await?;
                }
                break;
            };
            read_any = true;
            let flows = Flow::all(&res);
            let first = paths::first_funding(&name, &flows).cloned();
            let state = if first.is_some() { "ok" } else { "none" };
            let facts = json!({"more": !res["paginationToken"].is_null()});
            keep(
                pg,
                t,
                &index,
                row(&name, "funding", "", state, &flows, facts, &ev, 10, now),
            )
            .await?;
            if let Some(f) = first {
                let fid = t.names.id(&f.from);
                *fan.entry(fid).or_default() += 1;
                // A funder the brain already counted as funding many is a
                // hub here too.
                stored_count(pg, t, &mut fan, fid).await?;
                // The brain's own decode of the funding, before following
                // it further (a hop it doesn't show stops the chain); none
                // for a funder the chain stops at anyway.
                let stops = paths::stop_at(t, &conf, &p, &fan, fid).is_some();
                if !stops
                    && !t.paths.txs.contains_key(&f.sig)
                    && t.paths.due("tx", &f.sig, "", now_s)
                    && decode_tx(&mut calls, t, &index, &f.sig).await?
                {
                    decoded += 1;
                }
            }
        }
        // 2. Its outflows since the span began.
        if !fresh_out.contains(w) && calls.stopped.is_none() {
            let params = json!([w, {"direction": "out", "mint": SOL_MINT, "topLevelInstruction": true,
                                    "sortOrder": "desc", "limit": 100,
                                    "filters": {"amount": {"gte": SWEEP_MIN_LAMPORTS},
                                                "blockTime": {"gte": t.from - 86_400}}}]);
            if let Some((res, ev)) = calls.call("getTransfersByAddress", params).await {
                read_any = true;
                let flows = Flow::all(&res);
                let facts = json!({"more": !res["paginationToken"].is_null()});
                keep(
                    pg,
                    t,
                    &index,
                    row(w, "outflow", "", "ok", &flows, facts, &ev, 10, now),
                )
                .await?;
            }
        }
        if read_any {
            new += 1;
        } else {
            done += 1;
        }
    }
    // 3. Shared receivers: two candidates or more sent them SOL.
    let mut senders: BTreeMap<Id, BTreeSet<Id>> = BTreeMap::new();
    for (w, fs) in &t.paths.outflows {
        for (f, _) in fs {
            if let Some(x) = t.names.get(&f.to) {
                senders.entry(x).or_default().insert(*w);
            }
        }
    }
    let recv_names: Vec<String> = senders.keys().map(|x| t.name(*x).to_string()).collect();
    let fresh_recv: BTreeSet<String> = ps::read_keys_since(pg, "receiver", &recv_names, since)
        .await?
        .into_iter()
        .map(|(a, _)| a)
        .collect();
    let mut shared: Vec<(usize, String)> = senders
        .iter()
        .filter(|(x, s)| {
            let n = t.name(**x);
            s.len() >= 2
                && !t.tips.contains(x)
                && !t.is_service(**x)
                && exchanges::hot_wallet(n).is_none()
                && !fresh_recv.contains(n)
                && t.paths.due("receiver", n, "", now_s)
        })
        .map(|(x, s)| (s.len(), t.name(*x).to_string()))
        .collect();
    shared.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut receivers = 0usize;
    for (_, x) in shared.into_iter().take(RECEIVER_READS) {
        // One failure never stops the others; only a stop does.
        let p1 = json!([x, {"mint": SOL_MINT, "limit": 100}]);
        let Some((tr, ev1)) = calls.call("getTransfersByAddress", p1).await else {
            if calls.stopped.is_some() {
                break;
            }
            missed(&mut calls, t, "receiver", &x, "", "", &[]).await?;
            continue;
        };
        let p2 = json!([x, {"limit": crate::community::ownership::model::SERVICE_TXS}]);
        let Some((sigs, ev2)) = calls.call("getSignaturesForAddress", p2).await else {
            if calls.stopped.is_some() {
                break;
            }
            missed(&mut calls, t, "receiver", &x, "", "", &[ev1]).await?;
            continue;
        };
        let rec = Recv::read(&x, &tr, &sigs);
        let mut rw = row(
            &x,
            "receiver",
            "",
            "ok",
            &rec.flows,
            json!({"signatures": rec.sigs, "span_s": rec.span_s, "memos": rec.memos,
                   "more": !tr["paginationToken"].is_null()}),
            &ev1,
            11,
            now,
        );
        rw.evidence.push(ev2);
        keep(pg, t, &index, rw).await?;
        receivers += 1;
    }
    // 4. Coins sent to a wallet that sold them without buying them in the
    // windows: candidates' sales first, then the ownership maps' transfers.
    let cand_ids: BTreeSet<Id> = cands.iter().filter_map(|w| t.names.get(w)).collect();
    let mut bought: BTreeSet<(Id, u32)> = BTreeSet::new();
    let mut sold: BTreeSet<(Id, u32)> = BTreeSet::new();
    for s in &t.swaps {
        if s.buy {
            bought.insert((s.wallet, s.coin));
        } else {
            sold.insert((s.wallet, s.coin));
        }
    }
    let sent_to: BTreeSet<(Id, u32)> = t
        .own1
        .iter()
        .filter(|o| o.kind == "token_transfer")
        .map(|o| (o.b, o.coin))
        .collect();
    let mut sellers: Vec<(u8, String, u32)> = sold
        .iter()
        .filter(|k| {
            !bought.contains(k)
                && !t.paths.coin_in.contains_key(k)
                && t.paths
                    .due("coin_in", t.name(k.0), &t.coins[k.1 as usize].mint, now_s)
        })
        .filter_map(|(w, c)| {
            let rank = if sent_to.contains(&(*w, *c)) {
                0
            } else if cand_ids.contains(w) {
                1
            } else {
                return None;
            };
            Some((rank, t.name(*w).to_string(), *c))
        })
        .collect();
    sellers.sort();
    let mut coin_reads = 0usize;
    for (_, w, c) in sellers.into_iter().take(COIN_READS) {
        let mint = t.coins[c as usize].mint.clone();
        let params = json!([w, {"direction": "in", "mint": mint, "limit": 100}]);
        let Some((res, ev)) = calls.call("getTransfersByAddress", params).await else {
            if calls.stopped.is_some() {
                break;
            }
            missed(&mut calls, t, "coin_in", &w, &mint, "", &[]).await?;
            continue;
        };
        let flows = Flow::all(&res);
        keep(
            pg,
            t,
            &index,
            row(&w, "coin_in", &mint, "ok", &flows, json!({}), &ev, 10, now),
        )
        .await?;
        coin_reads += 1;
    }
    // 5. One listed exchange's check, when missing or a month old.
    let checked = exchange_check(&mut calls, cfg, now).await?;
    prepare(pg, cfg, t).await?;
    // 6. Every transfer a link would rest on (an exchange just enabled
    // included), read again and decoded.
    // One that fails or isn't found yet waits until due; it never stops
    // the others (only a stop does), and only real decodes count.
    let found = paths::links(t, &conf, &p);
    let todo: Vec<String> = found
        .pending
        .iter()
        .filter(|s| !t.paths.txs.contains_key(*s) && t.paths.due("tx", s, "", now_s))
        .take(DECODE_READS)
        .cloned()
        .collect();
    for sig in todo {
        if calls.stopped.is_some() {
            break;
        }
        if decode_tx(&mut calls, t, &index, &sig).await? {
            decoded += 1;
        }
    }
    Ok(json!({
        "credits": calls.credits,
        "calls": calls.calls,
        "candidates": cands.len(),
        "wallets_read": new,
        "wallets_already_read": done,
        "receivers_read": receivers,
        "coin_reads": coin_reads,
        "transactions_decoded": decoded,
        "reads_failed": calls.missed,
        "exchange_check": checked,
        "stopped": calls.stopped,
        "allowance": cfg.path_credits,
    }))
}

/// A decoded transaction as stored (`community_wallet_reads.facts`).
pub fn decoded_facts(x: &paths::Checked) -> Value {
    let deltas: Vec<Value> = x
        .deltas
        .iter()
        .map(|((w, m), d)| json!([w, m, d.to_string()]))
        .collect();
    json!({"ok": x.ok, "deltas": deltas, "signers": x.signers, "decimals": x.decimals})
}

/// Reads a transaction again, decodes it, stores it and puts it on the
/// tape. True only for a transaction read and decoded: one the node
/// failed on, or doesn't have (yet: a null answer), is remembered as
/// unread, never as contradicting the transfer.
async fn decode_tx(
    calls: &mut Calls<'_>,
    t: &mut Tape,
    index: &HashMap<String, u32>,
    sig: &str,
) -> anyhow::Result<bool> {
    let params = json!([sig, {"encoding": "json",
                              "maxSupportedTransactionVersion": mb_types::MAX_TX_VERSION,
                              "commitment": "finalized"}]);
    let Some((res, ev)) = calls.call("getTransaction", params).await else {
        if calls.stopped.is_none() {
            missed(calls, t, "tx", sig, "", "", &[]).await?;
        }
        return Ok(false);
    };
    if res.is_null() {
        let why = "the node didn't have the transaction (not found, or not yet)";
        missed(calls, t, "tx", sig, "", why, &[ev]).await?;
        return Ok(false);
    }
    let x = paths::decode(&res);
    let pg = &calls.svc.store.pg;
    let now = calls.now;
    keep(
        pg,
        t,
        index,
        row(sig, "tx", "", "ok", &[], decoded_facts(&x), &ev, 1, now),
    )
    .await?;
    Ok(true)
}

/// The relayer rule on a funder, stored and put on the tape.
async fn relayer(
    svc: &Service,
    t: &mut Tape,
    w: &str,
    sigs: &Value,
    ev: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    let n = sigs.as_array().map_or(0, Vec::len);
    let found = crate::community::ownership::read::service_of(w, sigs);
    let span = match (
        sigs[0]["blockTime"].as_i64(),
        sigs.as_array()
            .and_then(|a| a.last())
            .and_then(|x| x["blockTime"].as_i64()),
    ) {
        (Some(a), Some(b)) => Some((a - b).max(0)),
        _ => None,
    };
    let bytes = super::job::evidence_bytes(ev);
    mb_store::community_forensics::put_service(
        &svc.store.pg,
        &mb_store::community_forensics::ServiceRow {
            wallet: w.to_string(),
            service: found.is_some(),
            transactions: n as i32,
            span_s: span,
            evidence: bytes,
            read_at: now,
        },
    )
    .await?;
    let id = t.names.id(w);
    t.checked.insert(
        id,
        tape::Checked {
            service: found.is_some(),
            transactions: n as i64,
            span_s: span,
            ev: (!ev.is_empty()).then(|| ev.to_string()),
        },
    );
    Ok(())
}

/// The check of the first listed exchange whose latest check is missing or
/// older than [`CHECK_EVERY_DAYS`]: its labelled hot wallets' incoming SOL,
/// [`exchanges::CHECK_SAMPLE`] senders sampled, each read (its SOL
/// transfers and latest 100 signatures), the result stored with every
/// answer. `None` when none was due (or the allowance stopped it).
async fn exchange_check(
    calls: &mut Calls<'_>,
    cfg: &Cfg,
    now: DateTime<Utc>,
) -> anyhow::Result<Value> {
    let pg = &calls.svc.store.pg;
    let latest = ps::exchange_checks(pg).await?;
    let due = cfg.deposit_exchanges.iter().find(|e| {
        !latest
            .iter()
            .any(|c| &c.exchange == *e && c.checked_at > now - Duration::days(CHECK_EVERY_DAYS))
    });
    let Some(id) = due else {
        return Ok(Value::Null);
    };
    let Some(ex) = exchanges::exchange(id) else {
        return Ok(Value::Null);
    };
    let start = calls.credits;
    let mut evs: Vec<String> = vec![];
    let mut inbound: Vec<Flow> = vec![];
    for h in ex.sample {
        let params = json!([h, {"direction": "in", "mint": SOL_MINT, "topLevelInstruction": true,
                                "limit": 100}]);
        let Some((res, ev)) = calls.call("getTransfersByAddress", params).await else {
            return Ok(json!({"exchange": id, "stopped": calls.stopped}));
        };
        evs.push(ev);
        inbound.extend(Flow::all(&res));
    }
    let mut samples = vec![];
    for s in exchanges::sample(&inbound, exchanges::CHECK_SAMPLE) {
        let p1 = json!([s, {"mint": SOL_MINT, "limit": 100}]);
        let Some((tr, ev1)) = calls.call("getTransfersByAddress", p1).await else {
            return Ok(json!({"exchange": id, "stopped": calls.stopped}));
        };
        let p2 = json!([s, {"limit": 100}]);
        let Some((sigs, ev2)) = calls.call("getSignaturesForAddress", p2).await else {
            return Ok(json!({"exchange": id, "stopped": calls.stopped}));
        };
        evs.push(ev1);
        evs.push(ev2);
        samples.push(Recv::read(&s, &tr, &sigs));
    }
    let c = exchanges::check(id, &samples, cfg.hub_fan_in);
    let row = ExchangeCheck {
        exchange: id.to_string(),
        result: c.result.to_string(),
        method: exchanges::CHECK_METHOD.to_string(),
        facts: c.facts.clone(),
        evidence: evs.into_iter().filter(|e| !e.is_empty()).collect(),
        credits: (calls.credits - start) as i32,
        checked_at: now,
    };
    let n = ps::put_exchange_check(pg, &row).await?;
    Ok(json!({"exchange": id, "result": c.result, "check": n, "credits": row.credits}))
}
