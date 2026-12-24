//! The linking job, every `community.wallets.link_every_min` minutes: the
//! tape of the last `community.wallets.link_days` days (`done` windows
//! only), the chain checks it needs (bounded: `checks_per_run` reads, inside
//! the tape's daily credits and the chain watch's share for extras), the
//! analysis (`run::analyse`, off the runtime's workers), the run stored
//! with every link, group and tagged wallet, runs older than
//! [`KEEP_RUNS_H`] hours pruned (the latest is always kept), and an agenda
//! item when the collapse alarm is up.
//!
//! Chain checks, newest needs first:
//! - lookup tables used by two payers or more (below the hub threshold)
//!   whose authority wasn't read in [`RECHECK_DAYS`] days: their accounts'
//!   first 56 bytes (`getMultipleAccounts`, 100 a call): the authority is
//!   bytes 22..54 when byte 21 is 1 (`LookupTableMeta`);
//! - shared third wallets (payers of two traders or more, receivers of two
//!   senders or more, funders of two wallets or more, tables' authorities)
//!   not read in [`RECHECK_DAYS`] days, the most shared first: their latest
//!   1,000 signatures (`getSignaturesForAddress`), the relayer rule.
//!
//! Every answer is kept as evidence and cited by what it shows.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Utc};
use mb_store::community_forensics::{
    self as store, AltRow, GroupRow, LinkRow, RoleRow, ServiceRow,
};
use serde_json::{Value, json};

use super::model::Channel;
use super::run::{self, Analysis};
use super::tape::{self, Alt, Checked, Id, Ref, Tape};
use super::{Cfg, METHOD, short};
use crate::Service;
use crate::community::Community;
use crate::community::live::{ReadError, Reader};
use crate::community::wallets;

/// The most coins a run reads (the newest).
pub const MAX_COINS: i64 = 4000;
/// The most swaps a run reads (newest coins first; the run's memory bound
/// on the 8 GB server). About 7 million is the 14-day span at the tape's
/// default allowance; a swap takes 32 bytes on the tape (measured: 7.4
/// million swaps analysed in under 8 s with a 1.15 GB peak, docs/ownership-2.md
/// §1). Older coins past it are counted in the report (`coins_cut`).
pub const MAX_SWAPS: i64 = 8_000_000;
/// Runs kept (hours); the latest always.
pub const KEEP_RUNS_H: i64 = 72;
/// Runs started early for requested coins keep at least this long after the
/// last run ended.
pub const REQUEST_GAP_S: u64 = 300;
/// Checks read again after this many days.
pub const RECHECK_DAYS: i64 = 7;
/// The lookup-table program, owner of every table.
pub const ALT_PROGRAM: &str = "AddressLookupTab1e1111111111111111111111111";
/// Transactions and evidence kept per stored link.
pub const LINK_TXS: usize = 20;

pub fn start(svc: &Service, c: &Arc<Community>) {
    super::patterns::reads::start(svc, c);
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(StdDuration::from_secs(90)).await;
        loop {
            let every = match Cfg::load(&svc.store.pg).await {
                Ok(cfg) => cfg.every_min,
                Err(_) => 60,
            };
            match pass(&svc, &c, c.now()).await {
                Ok(Some(id)) => tracing::debug!(run = id, "forensics: a run"),
                Ok(None) => {}
                Err(e) => {
                    c.forensics.set("failing", &format!("{e:#}"));
                    tracing::warn!(error = %format!("{e:#}"), "forensics: the run failed");
                }
            }
            wait_for_run(&svc, &c, every).await;
        }
    });
}

/// Until the next run, from when the last one ended: `every` minutes, or
/// sooner once a coin someone asked for has been read and isn't in a run
/// yet, but never within [`REQUEST_GAP_S`] of the last one. Only the job's
/// loop starts runs, one after the other, so they never overlap.
async fn wait_for_run(svc: &Service, c: &Community, every: i64) {
    let ended = tokio::time::Instant::now();
    let every = StdDuration::from_secs(every.max(1) as u64 * 60);
    let mut at = ended + next_run(every, None);
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(at) => {
                if at >= ended + every {
                    return;
                }
                // Woken early: only for a coin still waiting for a run (the
                // one that just ended may have had it).
                let since = c.now() - Duration::days(wallets::REQUEST_DAYS);
                match mb_store::community_wallets::requests_wait_for_run(&svc.store.pg, since).await {
                    Ok(true) => return,
                    Ok(false) => {}
                    Err(e) => {
                        tracing::warn!(error = %format!("{e:#}"), "forensics: reading the requests failed");
                    }
                }
                at = ended + every;
            }
            _ = c.forensics.wake.notified() => {
                at = at.min(ended + next_run(every, Some(ended.elapsed())));
            }
        }
    }
}

/// How long after the last run ended the next one starts: `every`, or, when
/// woken `woken` after it ended, at once but at least [`REQUEST_GAP_S`]
/// after it.
pub fn next_run(every: StdDuration, woken: Option<StdDuration>) -> StdDuration {
    match woken {
        None => every,
        Some(w) => w.max(StdDuration::from_secs(REQUEST_GAP_S)).min(every),
    }
}

fn unhex(h: &str) -> Option<Vec<u8>> {
    if !h.len().is_multiple_of(2) {
        return None;
    }
    (0..h.len() / 2)
        .map(|i| u8::from_str_radix(h.get(i * 2..i * 2 + 2)?, 16).ok())
        .collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// One pass at `now`: the run's id, or `None` when there is nothing to
/// read yet.
pub async fn pass(svc: &Service, c: &Community, now: DateTime<Utc>) -> anyhow::Result<Option<i64>> {
    let _turn = c.forensics.running.lock().await;
    let pg = &svc.store.pg;
    let cfg = Cfg::load(pg).await?;
    let from = now - Duration::days(cfg.days);
    c.forensics.set("reading", "reading the tape");
    let mut t = tape::load(pg, from, now + Duration::seconds(1), MAX_COINS, MAX_SWAPS).await?;
    if t.coins.is_empty() {
        c.forensics.set(
            "waiting",
            "no graduate's early window has been read yet (the tape: community.wallets.on)",
        );
        return Ok(None);
    }
    // Items 4–9's data (plays with amounts, longer windows, histories).
    if let Err(e) = super::patterns::load::attach(pg, &mut t, now).await {
        tracing::warn!(error = %format!("{e:#}"), "forensics: the patterns' data failed to load");
        t.patterns = None;
    }
    let checks = match c.check.extras() {
        Some(r) if cfg.checks_per_run > 0 => match checks(svc, r, &cfg, &mut t, now).await {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(error = %format!("{e:#}"), "forensics: chain checks failed");
                json!({"error": crate::community::live::clean(&format!("{e:#}"), 200)})
            }
        },
        _ => json!({"skipped": "no chain reader on this brain, or checks_per_run is 0"}),
    };
    // Hidden ownership: the money paths' reads for candidates (bounded by
    // their own allowance inside the tape's), put on the tape.
    let paths = match c.check.extras() {
        Some(r) if cfg.path_credits > 0 => {
            c.forensics
                .set("reading", "following candidates' money paths");
            match super::trace::trace(svc, r, &cfg, &mut t, now).await {
                Ok(v) => v,
                Err(e) => {
                    tracing::warn!(error = %format!("{e:#}"), "forensics: money paths failed");
                    json!({"error": crate::community::live::clean(&format!("{e:#}"), 200)})
                }
            }
        }
        _ => {
            super::trace::prepare(pg, &cfg, &mut t).await?;
            json!({"skipped": "no chain reader on this brain, or path_credits is 0"})
        }
    };
    c.forensics.set("running", "working out links and groups");
    let p = cfg.params();
    let rank_p = p.clone();
    // The pairwise model orders behavioural links, only once validated.
    let ranker = super::vjob::ranker(svc).await;
    let (t, mut a) = tokio::task::spawn_blocking(move || {
        let a = run::analyse(&t, &p);
        (t, a)
    })
    .await
    .map_err(|e| anyhow::anyhow!("the analysis stopped: {e}"))?;
    // The transactions and answers behind the links found, read back.
    let wanted = refs_of(&t, &a);
    let (lo, hi) = (from - Duration::hours(2), now + Duration::hours(3));
    let mut found = store::resolve(pg, &wanted, lo, hi).await?;
    found.extend(super::patterns::load::resolve(pg, &wanted, lo, hi).await?);
    resolve(&t, &mut a, &found);
    let (rows, t, mut a) = tokio::task::spawn_blocking(move || {
        let mut rows = records(&t, &a);
        if let Some(m) = &ranker
            && !super::vjob::rank(&t, &mut rows.0, m, &rank_p)
        {
            tracing::info!(
                "forensics: the run's tape doesn't cover the pairwise model's window; not ranked"
            );
        }
        (rows, t, a)
    })
    .await
    .map_err(|e| anyhow::anyhow!("the records stopped: {e}"))?;
    a.report["checks"] = checks;
    a.report["paths_reads"] = paths;
    let alarm = a.collapse.values().any(|x| x.alarm);
    let id = store::insert_run(
        pg,
        &store::NewRun {
            method: METHOD,
            built_at: now,
            from_at: from,
            to_at: now,
            coins: a.report["coins"].as_i64().unwrap_or(0) as i32,
            wallets: a.report["wallets"].as_i64().unwrap_or(0) as i32,
            alarm,
            report: &a.report,
            links: &rows.0,
            groups: &rows.1,
            roles: &rows.2,
        },
    )
    .await?;
    // The scanner's coins-together order, counted once for the run.
    if let Err(e) = store_together(pg, id, now).await {
        tracing::warn!(error = %format!("{e:#}"), "forensics: counting the groups' coins together failed");
    }
    // The reports' bubble maps and which coins the run had, once too.
    if let Err(e) = super::reports::store_run(pg, id, &t.coins, &rows.0).await {
        tracing::warn!(error = %format!("{e:#}"), "forensics: storing the run's reports failed");
    }
    if let Err(e) = super::vjob::watch(svc, c, id, &rows.0).await {
        tracing::warn!(error = %format!("{e:#}"), "forensics: the drift watch failed");
    }
    // Items 4–9: the pair rows, and the targeted reads the run calls for.
    match super::patterns::reads::after_run(svc, id, &t, &a, now).await {
        Ok(v) => tracing::debug!(run = id, patterns = %v, "forensics: patterns stored"),
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "forensics: storing the patterns failed")
        }
    }
    drop(t);
    if let Err(e) = store::prune_runs(pg, now - Duration::hours(KEEP_RUNS_H)).await {
        tracing::warn!(error = %format!("{e:#}"), "forensics: pruning runs failed");
    }
    if alarm {
        let r = mb_store::mind::agenda_refresh(
            pg,
            "forensics:collapse",
            "wallets_groups_collapse",
            &format!(
                "{}: the collapse alarm is up in run {id} (links joining most wallets into one component, or a group at its size cap); check the hub thresholds before trusting new groups",
                super::NAME
            ),
            2.0,
            &a.report["collapse"],
            24 * 3600,
        )
        .await;
        if let Err(e) = r {
            tracing::warn!(error = %format!("{e:#}"), "forensics: the agenda item failed");
        }
    }
    c.forensics.set(
        "done",
        &format!(
            "run {id}: {} coins, {} links, {} groups",
            a.report["coins"],
            rows.0.len(),
            rows.1.len()
        ),
    );
    Ok(Some(id))
}

/// The swaps the links rest on, as (mint, wallet, slot, buy).
pub fn refs_of(t: &Tape, a: &Analysis) -> Vec<(String, String, i64, bool)> {
    let set: BTreeSet<Ref> = a
        .links
        .iter()
        .flat_map(|l| l.refs.iter().copied())
        .collect();
    set.into_iter()
        .map(|r| {
            (
                t.coins[r.coin as usize].mint.clone(),
                t.name(r.wallet).to_string(),
                r.slot,
                r.buy,
            )
        })
        .collect()
}

/// Puts the transactions and answers read back into the links resting on
/// them.
pub fn resolve(t: &Tape, a: &mut Analysis, found: &[store::Resolved]) {
    let by: HashMap<(&str, &str, i64, bool), (&str, String)> = found
        .iter()
        .map(|r| {
            (
                (r.mint.as_str(), r.wallet.as_str(), r.slot, r.buy),
                (r.signature.as_str(), hex(&r.evidence)),
            )
        })
        .collect();
    for l in a.links.iter_mut() {
        for r in &l.refs {
            let k = (
                t.coins[r.coin as usize].mint.as_str(),
                t.name(r.wallet),
                r.slot,
                r.buy,
            );
            if let Some((sig, ev)) = by.get(&k) {
                l.txs.insert((*sig).to_string());
                l.evs.insert(ev.clone());
            }
        }
    }
}

/// The rows to store for a run.
pub fn records(t: &Tape, a: &Analysis) -> (Vec<LinkRow>, Vec<GroupRow>, Vec<RoleRow>) {
    let name = |i: Id| t.name(i).to_string();
    let sh = |i: Id| short(t.name(i));
    let mint = |c: &u32| t.coins[*c as usize].mint.clone();
    let coins_read = t.coins.len();
    let links: Vec<LinkRow> = a
        .links
        .iter()
        .map(|l| {
            let ty = l.ty();
            let stat = l.stat.as_ref().map(|s| {
                json!({"shared_coins": s.shared, "support": s.support,
                       "expected": (s.expected * 100.0).round() / 100.0, "p": s.p, "q": s.q,
                       "stratum": s.stratum, "same_slot": s.same_slot, "a_first": s.from_first,
                       "b_first": s.to_first, "delta_slots": s.delta, "survives_any_coin": s.robust})
            });
            // Undirected links' ends in address order (stable across runs),
            // their lead counts with them.
            let swap = !l.directed() && t.name(l.from) > t.name(l.to);
            let (a, b) = if swap {
                (name(l.to), name(l.from))
            } else {
                (name(l.from), name(l.to))
            };
            let stat = if swap {
                stat.map(|mut v| {
                    let x = v["a_first"].take();
                    v["a_first"] = v["b_first"].take();
                    v["b_first"] = x;
                    v
                })
            } else {
                stat
            };
            // The method's own facts follow the ends too (review F16).
            let pattern = if swap {
                l.facts.clone().map(swap_ends)
            } else {
                l.facts.clone()
            };
            LinkRow {
                a,
                b,
                kind: l.kind.to_string(),
                channel: ty.channel.word().to_string(),
                family: ty.family.to_string(),
                strength: l.strength.word().to_string(),
                via: l.via.map(name).unwrap_or_default(),
                coins: l.coins.iter().map(mint).collect(),
                txs: l.txs.iter().take(LINK_TXS).cloned().collect(),
                evidence: l.evs.iter().take(LINK_TXS).cloned().collect(),
                facts: json!({
                    "words": super::model::words(l, &sh, coins_read),
                    "method": ty.method,
                    "tier": super::model::tier_word(l.kind),
                    "base_rate": l.base,
                    "via_checked": l.via_checked,
                    "statistic": stat,
                    "transactions": l.txs.len(),
                    "pattern": pattern,
                    "path": if l.path.is_empty() { Value::Null } else {
                        json!(l.path.iter().map(|h| json!({
                            "from": name(h.from), "to": name(h.to), "tx": h.sig, "at": h.at,
                            "amount": h.amount.to_string(), "mint": h.mint,
                            "decimals": h.decimals, "symbol": h.symbol,
                        })).collect::<Vec<_>>())
                    },
                    "found": l.extra,
                }),
            }
        })
        .collect();
    let groups: Vec<GroupRow> = a
        .groups
        .iter()
        .map(|g| {
            let members: Vec<String> = g
                .group
                .core
                .iter()
                .chain(&g.group.support)
                .map(|m| name(*m))
                .collect();
            let n = members.len();
            let coins: Vec<String> = g.coins.iter().map(mint).collect();
            let fams: Vec<&str> = g.families.iter().copied().collect();
            let words = group_words(g.kind, n, &fams, coins.len());
            GroupRow {
                gid: g.gid.clone(),
                kind: g.kind.word().to_string(),
                strength: g.group.strength.word().to_string(),
                size: n as i32,
                core: g.group.core.iter().map(|m| name(*m)).collect(),
                members,
                coins,
                types: g.types.iter().map(|s| s.to_string()).collect(),
                families: fams.iter().map(|s| s.to_string()).collect(),
                robustness: g.group.robustness,
                capped: g.group.capped,
                facts: json!({"words": words, "links": g.links.len(),
                              "support_members": g.group.support.len()}),
            }
        })
        .collect();
    let mut roles: Vec<RoleRow> = a
        .confounds
        .tags
        .iter()
        .map(|(w, tags)| {
            let facts: serde_json::Map<String, Value> = tags
                .iter()
                .map(|x| {
                    (
                        x.class.word().to_string(),
                        json!({"about": x.class.about(), "facts": x.facts,
                               "left_out_of_behaviour": x.class.excludes()}),
                    )
                })
                .collect();
            RoleRow {
                wallet: name(*w),
                classes: tags.iter().map(|x| x.class.word().to_string()).collect(),
                facts: Value::Object(facts),
            }
        })
        .collect();
    roles.sort_by(|x, y| x.wallet.cmp(&y.wallet));
    (links, groups, roles)
}

/// A pattern method's facts with its two ends' fields swapped: `a_x` and
/// `b_x` trade places, and the per-end pairs (`[a's, b's]`) turn round, so
/// they read in the stored row's address order (review F16).
pub fn swap_ends(mut v: Value) -> Value {
    /// Facts that hold one value per end, as `[a's, b's]`.
    const PER_END: [&str; 1] = ["activity"];
    let Some(o) = v.as_object_mut() else {
        return v;
    };
    let pairs: Vec<(String, String)> = o
        .keys()
        .filter_map(|k| {
            let rest = k.strip_prefix("a_")?;
            let b = format!("b_{rest}");
            o.contains_key(&b).then(|| (k.clone(), b))
        })
        .collect();
    for (a, b) in pairs {
        let x = o.remove(&a).unwrap_or(Value::Null);
        let y = o.remove(&b).unwrap_or(Value::Null);
        o.insert(a, y);
        o.insert(b, x);
    }
    for k in PER_END {
        if let Some(Value::Array(xs)) = o.get_mut(k)
            && xs.len() == 2
        {
            xs.swap(0, 1);
        }
    }
    v
}

/// A group in words (coordination never reads as one owner).
pub fn group_words(kind: Channel, n: usize, families: &[&str], coins: usize) -> String {
    let fam = |f: &str| match f {
        "funding" => "funding (first SOL)",
        "transfer" => "transfers",
        "co_signed" => "transactions signed together",
        "consolidated" => "the coin sent to one wallet that sold it",
        "deposit" => "payments into the same exchange deposit address",
        "alt_authority" => "a lookup table one of them controls",
        "timing" => "entering or selling the same coins within moments",
        "settings" => "the same uncommon trade settings",
        "holdings" => "identical holdings",
        // Items 4–8 (review F17).
        "overlap" => "trading the same uncommon coins",
        "playbook" => "playing coins the same way",
        "price" => "selling at the same price levels",
        "lifecycle" => "starting or stopping within hours of each other",
        "rhythm" => "the same trading hours and pauses",
        _ => "links",
    };
    let list: Vec<&str> = families.iter().map(|f| fam(f)).collect();
    let joined = match list.len() {
        0 => String::new(),
        1 => list[0].to_string(),
        k => format!("{} and {}", list[..k - 1].join(", "), list[k - 1]),
    };
    let across = if coins > 0 {
        format!(", across {coins} coin{}", if coins == 1 { "" } else { "s" })
    } else {
        String::new()
    };
    match kind {
        Channel::Ownership => format!("{n} wallets joined by a paper trail: {joined}{across}"),
        Channel::Coordination => {
            format!("{n} wallets moving together: {joined}{across} (coordination, not ownership)")
        }
    }
}

/// Takes `credits` from the tape's allowance; false when it is used up.
async fn charge(
    svc: &Service,
    tape: &wallets::Cfg,
    now: DateTime<Utc>,
    credits: i64,
) -> anyhow::Result<bool> {
    wallets::spend_automatic(&svc.store.pg, tape, now.date_naive(), credits).await
}

/// The chain checks a run needs (bounded), stored and put on the tape.
async fn checks(
    svc: &Service,
    r: &Reader,
    cfg: &Cfg,
    t: &mut Tape,
    now: DateTime<Utc>,
) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let tape = wallets::Cfg::load(pg).await?;
    let mut budget = cfg.checks_per_run;
    let since = now - Duration::days(RECHECK_DAYS);
    let hub = cfg.hub_fan_in;
    // Tables used by two payers or more.
    let mut users: BTreeMap<Id, BTreeSet<Id>> = BTreeMap::new();
    for u in &t.alt_uses {
        users.entry(u.alt).or_default().insert(u.payer);
    }
    let mut tables: Vec<(usize, String)> = users
        .iter()
        .filter(|(_, u)| u.len() >= 2 && u.len() < hub)
        .map(|(a, u)| (u.len(), t.name(*a).to_string()))
        .collect();
    tables.sort_by(|x, y| y.0.cmp(&x.0).then(x.1.cmp(&y.1)));
    let names: Vec<String> = tables.iter().map(|x| x.1.clone()).collect();
    let fresh: BTreeSet<String> = store::read_since(pg, "alts", &names, since)
        .await?
        .into_iter()
        .collect();
    let todo: Vec<String> = names.into_iter().filter(|a| !fresh.contains(a)).collect();
    let (mut alts_read, mut services_read, mut services_found) = (0usize, 0usize, 0usize);
    let mut stopped = None;
    for chunk in todo.chunks(100) {
        if budget == 0 {
            break;
        }
        if !charge(svc, &tape, now, 1).await? {
            stopped = Some("the tape's daily credits are used up");
            break;
        }
        budget -= 1;
        let params = json!([chunk, {"encoding": "base64", "dataSlice": {"offset": 0, "length": 56}, "commitment": "confirmed"}]);
        let raw = match r.call("getMultipleAccounts", params.clone(), now).await {
            Ok(x) => x,
            Err(ReadError::Paused) => {
                stopped = Some("today's Solana reading allowance is used up");
                break;
            }
            Err(ReadError::Failed(e)) => return Err(e),
        };
        let ev = crate::community::live::keep(svc, "getMultipleAccounts", &params, &raw, now).await;
        let list = raw.result["value"].as_array().cloned().unwrap_or_default();
        for (k, acc) in chunk
            .iter()
            .zip(list.iter().chain(std::iter::repeat(&Value::Null)))
        {
            let (state, authority) = alt_authority(acc);
            let row = AltRow {
                alt: k.clone(),
                state: state.to_string(),
                authority: authority.clone(),
                evidence: ev.clone(),
                read_at: now,
            };
            store::put_alt(pg, &row).await?;
            alts_read += 1;
            let id = t.names.id(k);
            let auth = authority.as_deref().map(|w| t.names.id(w));
            t.alts.insert(
                id,
                Alt {
                    authority: auth,
                    ev: ev.as_deref().map(hex),
                },
            );
        }
    }
    // Shared third wallets, the most shared first.
    let mut shared: HashMap<Id, usize> = HashMap::new();
    let mut paid: HashMap<Id, BTreeSet<Id>> = HashMap::new();
    for s in t.swaps.iter().filter(|s| s.payer != s.wallet) {
        paid.entry(s.payer).or_default().insert(s.wallet);
    }
    for (p, ws) in paid {
        shared.insert(p, ws.len());
    }
    let mut recv: HashMap<Id, BTreeSet<Id>> = HashMap::new();
    for d in &t.dests {
        recv.entry(d.dest).or_default().insert(d.wallet);
    }
    for (d, ws) in recv {
        let e = shared.entry(d).or_default();
        *e = (*e).max(ws.len());
    }
    let mut funded: HashMap<Id, usize> = HashMap::new();
    for f in t.funders.values() {
        *funded.entry(f.funder).or_default() += 1;
    }
    for (f, n) in funded {
        let e = shared.entry(f).or_default();
        *e = (*e).max(n);
    }
    let mut by_auth: HashMap<Id, usize> = HashMap::new();
    for (a, us) in &users {
        if let Some(auth) = t.alts.get(a).and_then(|x| x.authority) {
            *by_auth.entry(auth).or_default() += us.len();
        }
    }
    for (a, n) in by_auth {
        let e = shared.entry(a).or_default();
        *e = (*e).max(n);
    }
    let mut cands: Vec<(usize, String)> = shared
        .into_iter()
        .filter(|(_, n)| *n >= 2 && *n < hub)
        .map(|(w, n)| (n, t.name(w).to_string()))
        .collect();
    cands.sort_by(|x, y| y.0.cmp(&x.0).then(x.1.cmp(&y.1)));
    let names: Vec<String> = cands.iter().map(|x| x.1.clone()).collect();
    // Read again once a check is older than RECHECK_DAYS (F16): whatever was
    // read before that is refreshed, the most shared first.
    let fresh: BTreeSet<String> = store::read_since(pg, "services", &names, since)
        .await?
        .into_iter()
        .collect();
    for w in names.into_iter().filter(|w| !fresh.contains(w)) {
        if budget == 0 || stopped.is_some() {
            break;
        }
        if !charge(svc, &tape, now, 1).await? {
            stopped = Some("the tape's daily credits are used up");
            break;
        }
        budget -= 1;
        let params = json!([w, {"limit": crate::community::ownership::model::SERVICE_TXS}]);
        let raw = match r.call("getSignaturesForAddress", params.clone(), now).await {
            Ok(x) => x,
            Err(ReadError::Paused) => {
                stopped = Some("today's Solana reading allowance is used up");
                break;
            }
            Err(ReadError::Failed(e)) => {
                tracing::debug!(error = %format!("{e:#}"), "forensics: a service check failed");
                continue;
            }
        };
        let ev =
            crate::community::live::keep(svc, "getSignaturesForAddress", &params, &raw, now).await;
        let sigs = &raw.result;
        let n = sigs.as_array().map_or(0, Vec::len);
        let found = crate::community::ownership::read::service_of(&w, sigs);
        let span = match (
            sigs[0]["blockTime"].as_i64(),
            sigs.as_array()
                .and_then(|a| a.last())
                .and_then(|x| x["blockTime"].as_i64()),
        ) {
            (Some(a), Some(b)) => Some((a - b).max(0)),
            _ => None,
        };
        let row = ServiceRow {
            wallet: w.clone(),
            service: found.is_some(),
            transactions: n as i32,
            span_s: span,
            evidence: ev.clone(),
            read_at: now,
        };
        store::put_service(pg, &row).await?;
        services_read += 1;
        services_found += usize::from(found.is_some());
        let id = t.names.id(&w);
        t.checked.insert(
            id,
            Checked {
                service: found.is_some(),
                transactions: n as i64,
                span_s: span,
                ev: ev.as_deref().map(hex),
            },
        );
    }
    Ok(
        json!({"tables_read": alts_read, "wallets_checked": services_read,
              "services_found": services_found, "left": budget, "stopped": stopped}),
    )
}

/// A lookup table's state and authority from its account (the first 56
/// bytes, base64): `known` with the authority, `none` (frozen), `missing`
/// (no account, or not a table).
pub fn alt_authority(acc: &Value) -> (&'static str, Option<String>) {
    use base64::Engine;
    if acc.is_null() || acc["owner"].as_str() != Some(ALT_PROGRAM) {
        return ("missing", None);
    }
    let Some(b) = acc["data"][0]
        .as_str()
        .and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok())
    else {
        return ("missing", None);
    };
    if b.len() < 54 || u32::from_le_bytes([b[0], b[1], b[2], b[3]]) != 1 {
        return ("missing", None);
    }
    if b[21] != 1 {
        return ("none", None);
    }
    ("known", Some(bs58::encode(&b[22..54]).into_string()))
}

/// A stored hash's hex form back to bytes (tests).
pub fn evidence_bytes(h: &str) -> Option<Vec<u8>> {
    unhex(h)
}

/// Each group of run `run`'s coins bought together, stored with it so the
/// scanner's `coins` and `recent` orders never read every member's trading
/// on a request ([`super::scan::together_summary`]).
async fn store_together(pg: &sqlx::PgPool, run: i64, now: DateTime<Utc>) -> anyhow::Result<()> {
    let groups = store::groups_of_run(pg, run, None).await?;
    let refs: Vec<&store::StoredGroup> = groups.iter().collect();
    let rows = super::scan::together_summary(pg, &refs, now).await?;
    store::insert_group_together(pg, run, &rows).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tables_authority_is_read_from_its_meta() {
        use base64::Engine;
        let mut b = vec![0u8; 56];
        b[0] = 1;
        b[21] = 1;
        for (i, x) in b[22..54].iter_mut().enumerate() {
            *x = i as u8 + 1;
        }
        let enc = base64::engine::general_purpose::STANDARD.encode(&b);
        let acc = json!({"owner": ALT_PROGRAM, "data": [enc, "base64"]});
        let (s, a) = alt_authority(&acc);
        assert_eq!(s, "known");
        assert_eq!(a.unwrap(), bs58::encode(&b[22..54]).into_string());
        b[21] = 0;
        let enc = base64::engine::general_purpose::STANDARD.encode(&b);
        assert_eq!(
            alt_authority(&json!({"owner": ALT_PROGRAM, "data": [enc, "base64"]})),
            ("none", None)
        );
        assert_eq!(alt_authority(&Value::Null), ("missing", None));
        assert_eq!(
            alt_authority(
                &json!({"owner": "11111111111111111111111111111111", "data": ["", "base64"]})
            ),
            ("missing", None)
        );
        assert_eq!(evidence_bytes("0aff"), Some(vec![10, 255]));
    }

    #[test]
    fn a_requested_coin_brings_the_next_run_forward_but_never_within_five_minutes() {
        let m = |n: u64| StdDuration::from_secs(n * 60);
        assert_eq!(next_run(m(60), None), m(60));
        assert_eq!(next_run(m(60), Some(m(0))), m(5));
        assert_eq!(next_run(m(60), Some(m(4))), m(5));
        assert_eq!(next_run(m(60), Some(m(20))), m(20));
        assert_eq!(next_run(m(60), Some(m(61))), m(60), "the schedule stays");
        assert_eq!(next_run(m(5), Some(m(1))), m(5));
    }

    #[test]
    fn groups_are_worded_by_channel() {
        let w = group_words(Channel::Coordination, 3, &["timing", "settings"], 11);
        assert!(w.contains("3 wallets moving together"));
        assert!(w.contains("not ownership"));
        assert!(w.contains("across 11 coins"));
        let o = group_words(Channel::Ownership, 2, &["funding"], 0);
        assert_eq!(o, "2 wallets joined by a paper trail: funding (first SOL)");
    }

    /// Items 4–8's families have words of their own, never the fallback
    /// "links", and stay coordination (review F17).
    #[test]
    fn the_pattern_families_are_worded() {
        let fams = ["overlap", "playbook", "price", "lifecycle", "rhythm"];
        let w = group_words(Channel::Coordination, 3, &fams, 10);
        assert!(!w.contains("links"), "{w}");
        assert!(w.contains("not ownership"), "{w}");
        for f in fams {
            let one = group_words(Channel::Coordination, 2, &[f], 1);
            assert!(!one.contains(": links"), "{f}: {one}");
            assert!(
                !one.contains("owner ") && !one.contains("same person"),
                "{f}: {one}"
            );
        }
    }

    /// An undirected link stored in address order carries its method's
    /// per-end facts in that order too, agreeing with `a`, `b` and the
    /// statistic (review F16).
    #[test]
    fn swapped_ends_swap_the_pattern_facts() {
        use super::super::model::{Link, Stat, Strength};
        let mut t = Tape::default();
        let z = t.names.id("Zzzz1111111111111111111111111111");
        let a = t.names.id("Aaaa1111111111111111111111111111");
        let mut l = Link::new(z, a, "co_excite", Strength::Weak);
        l.facts = Some(json!({"method": "excitation", "a_first": 5, "b_first": 1,
                              "activity": [10, 20], "scale_slots": 75}));
        l.stat = Some(Stat {
            shared: 6,
            support: 6,
            expected: 1.0,
            p: 1e-6,
            q: 1e-4,
            stratum: 0,
            same_slot: 0,
            from_first: 5,
            to_first: 1,
            delta: 75,
            robust: true,
        });
        let an = Analysis {
            confounds: Default::default(),
            links: vec![l],
            groups: vec![],
            collapse: Default::default(),
            report: json!({}),
            pairs: vec![],
        };
        let (rows, _, _) = records(&t, &an);
        let r = &rows[0];
        assert_eq!(r.a, t.name(a));
        let (st, pat) = (&r.facts["statistic"], &r.facts["pattern"]);
        assert_eq!(
            (st["a_first"].clone(), st["b_first"].clone()),
            (json!(1), json!(5))
        );
        assert_eq!(
            (pat["a_first"].clone(), pat["b_first"].clone()),
            (json!(1), json!(5)),
            "{pat}"
        );
        assert_eq!(pat["activity"], json!([20, 10]));
        assert_eq!(pat["scale_slots"], 75);
        // In order already: untouched.
        assert_eq!(
            swap_ends(json!({"a_first": 1, "b_first": 2, "activity": [3, 4], "x": [5, 6]})),
            json!({"a_first": 2, "b_first": 1, "activity": [4, 3], "x": [5, 6]})
        );
    }

    /// Review F16: the hidden-ownership families have words of their own.
    #[test]
    fn hidden_ownership_families_are_worded() {
        let o = group_words(Channel::Ownership, 3, &["consolidated", "deposit"], 2);
        assert!(!o.contains("links"), "{o}");
        assert!(o.contains("sold"), "{o}");
        assert!(o.contains("deposit address"), "{o}");
        for f in super::super::model::TYPES.iter().map(|t| t.family) {
            let w = group_words(Channel::Ownership, 2, &[f], 0);
            assert!(!w.ends_with(": links"), "{f}: {w}");
        }
    }
}
