//! The look-back's chain part: graduates before the oldest stored one,
//! found the way the graduation watch finds them, kept apart.
//!
//! - The page-back: pump.fun's migration account's signatures, a page of
//!   [`PAGE`] at a time, from just before the run's anchor (the oldest stored
//!   graduation) back to the window's start; each successful one's
//!   transaction read (at most [`TX_PER_STEP`] a step, [`AT_ONCE`] at a
//!   time) and PumpSwap's `CreatePoolEvent` in it decoded
//!   (`live::graduation_in`: from PumpSwap itself, against SOL, created by
//!   pump.fun's pool authority for the coin). A graduation is stored in
//!   `community_backfill_graduates` with its transaction as evidence; never
//!   in `community_graduations`, and never MATRIOSHKA's own. The oldest
//!   signature looked at is kept (`chain_cursor`), so a stop, a pause or a
//!   restart goes on from there; a transaction that can't be read yet is
//!   tried again a few times, then counted as unreadable and passed.
//! - Names: the graduates' mints, [`PER_BATCH`] in one `getMultipleAccounts`
//!   (Token-2022's metadata gives the name and ticker; a classic mint's come
//!   from Metaplex's accounts, read the same way, and a classic mint stays
//!   due until that read is made, behind the others once it failed, and is
//!   kept without names after [`NAME_TRIES`] failed reads, so a batch that
//!   keeps failing can't hold the run up). Each mint's part of the answer is kept as
//!   its own evidence, naming the batch it came from, so the reader finds
//!   the coin's metadata link without reading again.
//! - The later read: the graduates' SOL vaults, [`PER_BATCH`] at a time; the
//!   pool alive (at least half its starting SOL), dying (a tenth to a half)
//!   or dead (less, or its SOL account gone), as read then.
//!
//! Every read goes through the background extras' reader (the chain watch's
//! daily credits, within `live::EXTRAS_SHARE` of them), counts against
//! `community.narratives.backfill_chain_per_day`
//! ([`CHAIN_KIND`]), and isn't made once the day's credits would pass
//! [`CEILING`] of the cap, nor while the other reads' pace so far, projected
//! over the whole day, leaves less than [`SPARE`] of the cap for it
//! ([`Limits`]): the graduation watch, its looks, moves and visitors' reads
//! keep the rest. Paused reads go on when there is room, at the latest the
//! next UTC day.

use base64::Engine;
use chrono::{DateTime, TimeZone, Utc};
use futures_util::future::join_all;
use mb_perceive::solana::meter::rpc_credits;
use mb_perceive::solana::rpc::{RawResponse, parse_multiple_accounts};
use mb_perceive::solana::token_account_amount;
use mb_store::NewEvidence;
use mb_store::community as cs;
use mb_store::community_backfill::{self as store, NewGraduate, Run};
use mb_store::community_narratives as nstore;
use mb_types::MAX_TX_VERSION;
use serde_json::{Value, json};

use crate::Service;
use crate::community::Community;
use crate::community::graduations::hex;
use crate::community::live::{self, ReadError, Reader};

/// Signatures per page (the RPC's most).
pub const PAGE: usize = 1000;
/// Transactions read per step at most.
pub const TX_PER_STEP: usize = 200;
/// Transactions read at once.
pub const AT_ONCE: usize = 5;
/// Accounts per `getMultipleAccounts`.
pub const PER_BATCH: usize = 100;
/// The outside-read kind the look-back's chain credits count under.
pub const CHAIN_KIND: &str = "narratives.backfill_chain";
/// The share of the chain watch's daily credits past which the look-back
/// reads nothing more that day.
pub const CEILING: f64 = 0.5;
/// A transaction that can't be read is tried this many times.
pub const TRIES: u32 = 3;
/// A classic mint's Metaplex names are read this many times at most (a read
/// that failed or answered short); then it is kept without names.
pub const NAME_TRIES: i32 = 3;

/// Reads for the look-back: each call checked against the ceiling, taken
/// from the look-back's own allowance, then from the day's credits.
pub struct Reads<'a> {
    svc: &'a Service,
    r: &'a Reader,
    allowance: i64,
    now: DateTime<Utc>,
}

impl<'a> Reads<'a> {
    pub fn new(svc: &'a Service, r: &'a Reader, allowance: i64, now: DateTime<Utc>) -> Self {
        Reads {
            svc,
            r,
            allowance,
            now,
        }
    }

    /// The most the day's credits may reach with the look-back's reads.
    pub fn ceiling(&self) -> i64 {
        (self.r.cap as f64 * CEILING).floor() as i64
    }

    /// What each limit leaves today (see [`Limits`]).
    pub async fn limits(&self) -> anyhow::Result<Limits> {
        let pg = &self.svc.store.pg;
        let day = self.now.date_naive();
        let own = nstore::outside_count(pg, day, CHAIN_KIND).await?;
        let total = cs::chain_spent(pg, day).await?;
        Ok(Limits::of(
            self.r.cap,
            self.allowance,
            own,
            total,
            day_fraction(self.now),
        ))
    }

    /// Why the look-back can't read now (`None`: it can, for `credits`).
    pub async fn wait_why(&self, credits: i64) -> anyhow::Result<Option<String>> {
        if self.allowance <= 0 {
            return Ok(Some("its chain allowance is 0 (turned off)".into()));
        }
        Ok(self.limits().await?.why(credits))
    }

    /// The credits the look-back may still use today: what every limit
    /// leaves.
    pub async fn room(&self) -> anyhow::Result<i64> {
        Ok(self.limits().await?.room())
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<RawResponse, ReadError> {
        let credits = rpc_credits(method) as i64;
        let pg = &self.svc.store.pg;
        let day = self.now.date_naive();
        match self.limits().await {
            Ok(l) if l.room() < credits => return Err(ReadError::Paused),
            Ok(_) => {}
            Err(e) => return Err(ReadError::Failed(e)),
        }
        match nstore::outside_spend(pg, day, CHAIN_KIND, credits, self.allowance).await {
            Ok(Some(_)) => {}
            Ok(None) => return Err(ReadError::Paused),
            Err(e) => return Err(ReadError::Failed(e)),
        }
        self.r.call(method, params, self.now).await
    }
}

/// The share of the chain watch's daily credits the day's projected total
/// (every other read at its pace so far, plus the look-back's) must stay
/// within for the look-back to read: the rest is a margin for the
/// graduation watch.
pub const SPARE: f64 = 0.8;

/// The share of the UTC day the other reads' pace needs before it is
/// projected: in the day's first hour the look-back reads nothing (a pace
/// over a few minutes says too little).
pub const FIRST_HOUR: f64 = 1.0 / 24.0;

/// The share of the UTC day gone at `now`.
pub fn day_fraction(now: DateTime<Utc>) -> f64 {
    let secs = (now - crate::community::narratives::day_start(now)).num_seconds() as f64;
    (secs / 86_400.0).clamp(0.0, 1.0)
}

/// What the look-back may still read today, by each limit: its own
/// allowance; the ceiling (the day's total credits under [`CEILING`] of the
/// cap); and the spare (the other reads' total projected over the whole day
/// at their pace so far, plus the look-back's own, under [`SPARE`] of the
/// cap).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub own: i64,
    pub ceiling: i64,
    pub spare: i64,
    /// The other reads' total projected for the day (`None` in the day's
    /// first hour, when nothing is spare yet).
    pub others_projected: Option<i64>,
}

impl Limits {
    pub fn of(cap: i64, allowance: i64, own: i64, total: i64, fraction: f64) -> Limits {
        let others = (total - own).max(0);
        let projected = (fraction >= FIRST_HOUR).then(|| (others as f64 / fraction).ceil() as i64);
        Limits {
            own: allowance - own,
            ceiling: (cap as f64 * CEILING).floor() as i64 - total,
            spare: match projected {
                Some(p) => (cap as f64 * SPARE).floor() as i64 - p - own,
                None => 0,
            },
            others_projected: projected,
        }
    }

    pub fn room(&self) -> i64 {
        self.own.min(self.ceiling).min(self.spare).max(0)
    }

    /// Why `credits` can't be read now, in plain words.
    pub fn why(&self, credits: i64) -> Option<String> {
        if self.own < credits {
            Some("today's chain allowance is used; it goes on after 00:00 UTC".into())
        } else if self.ceiling < credits {
            Some(
                "the chain watch has used half of today's Solana credits; it goes on after 00:00 UTC"
                    .into(),
            )
        } else if self.spare < credits {
            Some(match self.others_projected {
                Some(p) => format!(
                    "the brain's other Solana reads are on course to use about {p} credits today, so the rest stays for the graduation watch; it goes on when there is room or after 00:00 UTC"
                ),
                None => "it waits for the UTC day's first hour to pass, to see the other Solana reads' pace".into(),
            })
        } else {
            None
        }
    }
}

/// What the chain part did in a step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChainStep {
    pub graduates: usize,
    pub mints: usize,
    pub later: usize,
    /// Whether anything is left to do (now or after a pause).
    pub left: bool,
    pub waiting: Vec<String>,
}

/// One step: the page-back (until it reaches the window's start, and only
/// while `page_more`: the graduates found and not read yet are fewer than
/// the model budget can still read), then names, then later reads, while
/// the reads last.
pub async fn step(
    svc: &Service,
    c: &Community,
    reads: &Reads<'_>,
    run: &Run,
    page_more: bool,
) -> anyhow::Result<ChainStep> {
    let pg = &svc.store.pg;
    let mut out = ChainStep::default();
    let mut paused = false;
    if !run.chain_done && page_more {
        match page_back(svc, c, reads, run).await? {
            PageBack::Paused(n) => {
                out.graduates = n;
                paused = true;
            }
            PageBack::Read(n) => out.graduates = n,
        }
    }
    if !paused {
        let (n, p) = names(svc, reads).await?;
        out.mints = n;
        paused = p;
    }
    if !paused {
        match later(svc, reads).await? {
            Some(n) => out.later = n,
            None => paused = true,
        }
    }
    if paused && let Some(why) = reads.wait_why(1).await? {
        out.waiting.push(why);
    }
    let run_now = store::latest_run(pg).await?;
    let chain_done = run_now.as_ref().is_some_and(|r| r.chain_done);
    out.left = (!chain_done && page_more)
        || !store::mints_due(pg, 1).await?.is_empty()
        || !store::now_due(pg, 1).await?.is_empty();
    Ok(out)
}

/// What a page-back step did.
#[derive(Debug, PartialEq)]
enum PageBack {
    /// Graduates found; it may go on next step.
    Read(usize),
    /// Graduates found, then the reads ran out for now.
    Paused(usize),
}

/// One migration transaction read: a graduation found (and stored, or
/// known), not a graduation, or not readable yet.
enum Tx {
    Found(bool),
    Not,
    Unreadable,
}

async fn read_tx(
    svc: &Service,
    c: &Community,
    reads: &Reads<'_>,
    run: &Run,
    sig: &str,
) -> Result<Tx, ReadError> {
    let params = json!([sig, {"encoding": "json", "maxSupportedTransactionVersion": MAX_TX_VERSION, "commitment": "confirmed"}]);
    let res = reads.call("getTransaction", params.clone()).await?;
    if res.result.is_null() {
        return Ok(Tx::Unreadable);
    }
    let Some(cp) = live::graduation_in(&res.result) else {
        return Ok(Tx::Not);
    };
    if cp.base_mint == c.cfg.mint {
        return Ok(Tx::Not);
    }
    let Some(quote_vault) = live::ata(&cp.pool, live::TOKEN_PROGRAM, live::WSOL) else {
        return Ok(Tx::Not);
    };
    let pg = &svc.store.pg;
    if cs::graduation(pg, &cp.pool)
        .await
        .map_err(ReadError::Failed)?
        .is_some()
    {
        return Ok(Tx::Found(false));
    }
    let evidence = live::keep(svc, "getTransaction", &params, &res, reads.now).await;
    let at = res.result["blockTime"].as_i64().unwrap_or(cp.timestamp);
    let graduated_at = Utc.timestamp_opt(at, 0).single().unwrap_or(reads.now);
    let creator = (cp.coin_creator != NO_KEY && crate::community::is_address(&cp.coin_creator))
        .then(|| cp.coin_creator.clone());
    let stored = store::insert_graduate(
        pg,
        &NewGraduate {
            pool: cp.pool.clone(),
            mint: cp.base_mint.clone(),
            signature: sig.to_string(),
            slot: res.result["slot"].as_i64().unwrap_or(0),
            graduated_at,
            creator,
            base_raw: cp.pool_base,
            quote_raw: cp.pool_quote,
            quote_vault,
            base_decimals: Some(cp.base_decimals as i16),
            evidence,
            run_id: run.id,
        },
    )
    .await
    .map_err(ReadError::Failed)?;
    Ok(Tx::Found(stored))
}

/// The all-zero key (no creator).
const NO_KEY: &str = "11111111111111111111111111111111";

/// The page-back's step (see the module doc).
async fn page_back(
    svc: &Service,
    c: &Community,
    reads: &Reads<'_>,
    run: &Run,
) -> anyhow::Result<PageBack> {
    let pg = &svc.store.pg;
    let mut opts = json!({"limit": PAGE, "commitment": "confirmed"});
    if let Some(b) = run.chain_cursor.as_ref().or(run.anchor_sig.as_ref()) {
        opts["before"] = json!(b);
    }
    let params = json!([live::MIGRATION_ACCOUNT, opts]);
    let res = match reads.call("getSignaturesForAddress", params.clone()).await {
        Ok(r) => r,
        Err(ReadError::Paused) => return Ok(PageBack::Paused(0)),
        Err(ReadError::Failed(e)) => {
            tracing::warn!(error = %format!("{e:#}"), "narratives look-back: a page of signatures failed");
            return Ok(PageBack::Read(0));
        }
    };
    let page = res.result.as_array().cloned().unwrap_or_default();
    let full = page.len() >= PAGE;
    let window_from = run.window_from;
    let time_of = |s: &Value| {
        s["blockTime"]
            .as_i64()
            .and_then(|t| Utc.timestamp_opt(t, 0).single())
    };
    let mut cursor: Option<(String, Option<DateTime<Utc>>)> = None;
    let (mut sigs, mut txs, mut unreadable, mut found) = (0i32, 0i32, 0i32, 0usize);
    let mut done = page.is_empty();
    let mut paused = false;
    let mut budget = TX_PER_STEP;
    let mut i = 0;
    'page: while i < page.len() && budget > 0 {
        // The next run of signatures holding as many successful ones as may
        // be read now (at most AT_ONCE), up to the window's start.
        let fit = reads.room().await? as usize;
        if fit == 0 {
            paused = true;
            break;
        }
        let most = AT_ONCE.min(budget).min(fit);
        let mut chunk: Vec<usize> = vec![];
        let mut ok = 0;
        let mut end_here = false;
        while i + chunk.len() < page.len() && ok < most {
            let s = &page[i + chunk.len()];
            if time_of(s).is_some_and(|t| t < window_from) {
                end_here = true;
                break;
            }
            if s["err"].is_null() {
                ok += 1;
            }
            chunk.push(i + chunk.len());
        }
        let jobs = chunk.iter().map(|&k| {
            let s = &page[k];
            let sig = s["signature"].as_str().unwrap_or("").to_string();
            let wanted = s["err"].is_null() && !sig.is_empty();
            async move {
                if wanted {
                    Some(read_tx(svc, c, reads, run, &sig).await)
                } else {
                    None
                }
            }
        });
        let results = join_all(jobs).await;
        for (&k, r) in chunk.iter().zip(results) {
            let s = &page[k];
            let sig = s["signature"].as_str().unwrap_or("").to_string();
            match r {
                None => {}
                Some(Ok(Tx::Found(new))) => {
                    txs += 1;
                    found += new as usize;
                    budget = budget.saturating_sub(1);
                }
                Some(Ok(Tx::Not)) => {
                    txs += 1;
                    budget = budget.saturating_sub(1);
                }
                Some(Ok(Tx::Unreadable)) | Some(Err(ReadError::Failed(_))) => {
                    let again = {
                        let mut t = c
                            .narratives
                            .backfill
                            .retries
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        let n = t.entry(sig.clone()).or_insert(0);
                        *n += 1;
                        let again = *n < TRIES;
                        if !again {
                            t.remove(&sig);
                        }
                        again
                    };
                    if again {
                        break 'page;
                    }
                    unreadable += 1;
                    tracing::warn!(
                        signature = %sig,
                        "narratives look-back: passed an unreadable migration"
                    );
                }
                Some(Err(ReadError::Paused)) => {
                    paused = true;
                    break 'page;
                }
            }
            sigs += 1;
            cursor = Some((sig, time_of(s)));
            i = k + 1;
        }
        // Every signature before the window's start was looked at.
        if end_here {
            done = true;
            break;
        }
        if chunk.is_empty() {
            break;
        }
    }
    // A short page read to its end: nothing older is left.
    if !full && i >= page.len() && !paused {
        done = true;
    }
    let (cur, cur_at) = match &cursor {
        Some((s, t)) => (Some(s.as_str()), *t),
        None => (None, None),
    };
    store::set_chain(
        pg, run.id, cur, cur_at, done, sigs, txs, unreadable, reads.now,
    )
    .await?;
    Ok(if paused {
        PageBack::Paused(found)
    } else {
        PageBack::Read(found)
    })
}

/// Names for graduates whose mint wasn't read: how many were stored, and
/// whether the reads ran out. A classic mint whose Metaplex account wasn't
/// read (that batch failed, or the reads ran out) isn't stored: it stays
/// due, never kept without its names.
async fn names(svc: &Service, reads: &Reads<'_>) -> anyhow::Result<(usize, bool)> {
    let pg = &svc.store.pg;
    let due = store::mints_due(pg, PER_BATCH as i64).await?;
    if due.is_empty() {
        return Ok((0, false));
    }
    let mints: Vec<&str> = due.iter().map(|(_, m)| m.as_str()).collect();
    let params = json!([mints, {"encoding": "jsonParsed", "commitment": "confirmed"}]);
    let res = match reads.call("getMultipleAccounts", params.clone()).await {
        Ok(r) => r,
        Err(ReadError::Paused) => return Ok((0, true)),
        Err(ReadError::Failed(e)) => {
            tracing::warn!(error = %format!("{e:#}"), "narratives look-back: mints unread");
            return Ok((0, false));
        }
    };
    let batch = live::keep(svc, "getMultipleAccounts", &params, &res, reads.now).await;
    let values = res.result["value"].as_array().cloned().unwrap_or_default();
    struct Got {
        pool: String,
        mint: String,
        symbol: Option<String>,
        name: Option<String>,
        program: Option<String>,
        evidence: Option<Vec<u8>>,
    }
    let mut got: Vec<Got> = vec![];
    for (i, (pool, mint)) in due.iter().enumerate() {
        let v = values.get(i).cloned().unwrap_or(Value::Null);
        let facts = live::mint_facts(&v);
        let evidence = if v.is_null() {
            None
        } else {
            slice(svc, batch.as_deref(), i, mint, &v, reads.now).await
        };
        got.push(Got {
            pool: pool.clone(),
            mint: mint.clone(),
            symbol: facts.as_ref().and_then(|f| f.symbol.clone()),
            name: facts.as_ref().and_then(|f| f.name.clone()),
            program: facts.as_ref().map(|f| f.token_program.clone()),
            evidence,
        });
    }
    // A classic mint keeps its names in Metaplex's account: until it is
    // read, the mint waits.
    let mut waits: Vec<usize> = vec![];
    // Waits because the read failed (counted), not because reads ran out.
    let mut failed = false;
    let mut paused = false;
    let classic: Vec<usize> = got
        .iter()
        .enumerate()
        .filter(|(_, g)| {
            g.program.as_deref() == Some(live::TOKEN_PROGRAM)
                && g.name.is_none()
                && g.symbol.is_none()
        })
        .map(|(i, _)| i)
        .collect();
    if !classic.is_empty() {
        let keys: Vec<String> = classic
            .iter()
            .filter_map(|&i| live::metadata_account(&got[i].mint))
            .collect();
        if keys.len() == classic.len() {
            let p = json!([keys, {"encoding": "base64", "commitment": "confirmed"}]);
            match reads.call("getMultipleAccounts", p.clone()).await {
                Ok(r) => {
                    live::keep(svc, "getMultipleAccounts", &p, &r, reads.now).await;
                    let vals = r.result["value"].as_array().cloned().unwrap_or_default();
                    if vals.len() != classic.len() {
                        // Not an answer for each: read again next step.
                        waits = classic.clone();
                        failed = true;
                    }
                    // An account that isn't there (null) was read: no names.
                    for (j, &i) in classic.iter().enumerate() {
                        let data = vals
                            .get(j)
                            .and_then(|a| a["data"][0].as_str())
                            .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok());
                        if let Some(d) = data {
                            let (name, symbol) = live::metaplex_names(&d);
                            got[i].name = name;
                            got[i].symbol = symbol;
                        }
                    }
                }
                Err(ReadError::Paused) => {
                    waits = classic.clone();
                    paused = true;
                }
                Err(ReadError::Failed(e)) => {
                    tracing::warn!(error = %format!("{e:#}"), "narratives look-back: names unread");
                    waits = classic.clone();
                    failed = true;
                }
            }
        }
    }
    // A failed read is counted for each mint it left waiting: after
    // NAME_TRIES the mint is kept without names.
    if failed && !waits.is_empty() {
        let pools: Vec<String> = waits.iter().map(|&i| got[i].pool.clone()).collect();
        let tries = store::names_failed(pg, &pools).await?;
        waits.retain(|&i| tries.get(&got[i].pool).is_none_or(|n| *n < NAME_TRIES));
    }
    let mut stored = 0;
    for (i, g) in got.iter().enumerate() {
        if waits.contains(&i) {
            continue;
        }
        store::put_mint(
            pg,
            &g.pool,
            g.symbol.as_deref(),
            g.name.as_deref(),
            g.program.as_deref(),
            g.evidence.as_deref(),
            reads.now,
        )
        .await?;
        stored += 1;
    }
    Ok((stored, paused))
}

/// One mint's part of a batch read, kept as its own evidence (as a single
/// account's answer, naming the batch it came from), so the reader finds
/// the coin's metadata link in it.
async fn slice(
    svc: &Service,
    batch: Option<&[u8]>,
    index: usize,
    mint: &str,
    value: &Value,
    at: DateTime<Utc>,
) -> Option<Vec<u8>> {
    let bytes = serde_json::to_vec(&json!({
        "result": {"value": value},
        "from": {"evidence": batch.map(hex), "index": index, "method": "getMultipleAccounts"},
    }))
    .ok()?;
    svc.store
        .evidence
        .put(NewEvidence {
            source: "community_backfill",
            endpoint: "getMultipleAccounts.slice",
            params: json!({"mint": mint, "of": batch.map(hex), "index": index}),
            status: 200,
            fetched_at: at,
            latency_ms: None,
            items: 1,
            bytes: &bytes,
        })
        .await
        .ok()
        .map(|h| h.to_vec())
}

/// A pool's state from its SOL now against its SOL at graduation (the viral
/// definitions): alive at least half, dying a tenth to a half, dead less.
pub fn state_of(sol: f64, start: f64) -> &'static str {
    if sol < 0.1 * start {
        "dead"
    } else if sol < 0.5 * start {
        "dying"
    } else {
        "alive"
    }
}

/// The later read for graduates not read yet: `Some(n)` read, `None` the
/// reads ran out.
async fn later(svc: &Service, reads: &Reads<'_>) -> anyhow::Result<Option<usize>> {
    let pg = &svc.store.pg;
    let due = store::now_due(pg, PER_BATCH as i64).await?;
    if due.is_empty() {
        return Ok(Some(0));
    }
    let vaults: Vec<&str> = due.iter().map(|(_, v, _)| v.as_str()).collect();
    let params = json!([vaults, {"encoding": "base64", "commitment": "confirmed"}]);
    let res = match reads.call("getMultipleAccounts", params.clone()).await {
        Ok(r) => r,
        Err(ReadError::Paused) => return Ok(None),
        Err(ReadError::Failed(e)) => {
            tracing::warn!(error = %format!("{e:#}"), "narratives look-back: pools unread");
            return Ok(Some(0));
        }
    };
    let ev = live::keep(svc, "getMultipleAccounts", &params, &res, reads.now).await;
    let values = res.result["value"].as_array().cloned().unwrap_or_default();
    let (_, accts) = parse_multiple_accounts(&res.result);
    for (i, (pool, _, start)) in due.iter().enumerate() {
        // An account that no longer exists (the RPC's null) was read: the
        // pool's SOL is gone, so it is dead as read; no SOL is recorded.
        let gone = values.get(i).is_some_and(Value::is_null);
        let sol = accts
            .get(i)
            .and_then(|a| a.as_ref())
            .and_then(|a| token_account_amount(&a.data))
            .map(live::sol);
        let state = if gone {
            Some("dead")
        } else {
            sol.filter(|_| *start > 0.0).map(|s| state_of(s, *start))
        };
        store::put_now(pg, pool, sol, state, ev.as_deref(), reads.now).await?;
    }
    Ok(Some(due.len()))
}

/// The chain reads a look-back makes for `graduates` (of which `found` are
/// already stored), estimated with `per_graduation` successful migration
/// transactions a graduation ([`SIGS_PER_GRADUATION`] until a run measures
/// its own): a page of signatures a step, the transactions, names (a batch,
/// and as much again for classic mints at most), later reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Estimate {
    pub pages: i64,
    pub transactions: i64,
    pub names: i64,
    pub later: i64,
    pub total: i64,
}

/// Successful migration transactions a graduation, about: a recorded page
/// of 20 Dec 2026 held 9 for 4 graduations (the others are `migrate` calls
/// that create no pool). A run measures its own (`transactions` over
/// graduates found) once it has read enough.
pub const SIGS_PER_GRADUATION: f64 = 2.25;

pub fn estimate(graduates: i64, found: i64, per_graduation: f64) -> Estimate {
    let left = (graduates - found).max(0);
    let sigs = (left as f64 * per_graduation).ceil() as i64;
    let batches = |n: i64| (n + PER_BATCH as i64 - 1) / PER_BATCH as i64;
    // A page of signatures each step (a step reads up to TX_PER_STEP).
    let pages = (sigs + TX_PER_STEP as i64 - 1) / TX_PER_STEP as i64;
    let names = 2 * batches(graduates);
    let later = batches(graduates);
    Estimate {
        pages,
        transactions: sigs,
        names,
        later,
        total: pages + sigs + names + later,
    }
}

impl Estimate {
    pub fn json(&self) -> Value {
        json!({"signature_pages": self.pages, "transactions": self.transactions,
               "names": self.names, "later_reads": self.later})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn the_look_back_reads_only_what_the_day_can_spare() {
        // 30,000 credits a day, 5,000 its own. Noon, the others at 6,000 so
        // far (12,000 projected): the allowance is what limits.
        let l = Limits::of(30_000, 5_000, 0, 6_000, 0.5);
        assert_eq!(l.others_projected, Some(12_000));
        assert_eq!(l.room(), 5_000);
        assert_eq!(l.why(1), None);
        // The others at 11,000 by noon (22,000 projected): 2,000 spare.
        let l = Limits::of(30_000, 5_000, 0, 11_000, 0.5);
        assert_eq!(l.room(), 2_000);
        let l = Limits::of(30_000, 5_000, 2_000, 13_000, 0.5);
        assert_eq!(l.room(), 0);
        assert!(l.why(1).unwrap().contains("about 22000 credits today"));
        // Half the day's credits used: nothing, whatever is spare.
        let l = Limits::of(30_000, 5_000, 0, 15_000, 0.99);
        assert_eq!(l.room(), 0);
        assert!(l.why(1).unwrap().contains("half of today's"));
        // Its own allowance used.
        let l = Limits::of(30_000, 5_000, 5_000, 6_000, 0.5);
        assert!(l.why(1).unwrap().contains("allowance is used"));
        // The day's first hour: nothing, its pace isn't known yet.
        let t = Utc.with_ymd_and_hms(2026, 12, 20, 0, 5, 0).unwrap();
        let l = Limits::of(30_000, 5_000, 0, 10, day_fraction(t));
        assert_eq!((l.others_projected, l.room()), (None, 0));
        assert!(l.why(1).unwrap().contains("first hour"));
        let t = Utc.with_ymd_and_hms(2026, 12, 20, 1, 0, 0).unwrap();
        let l = Limits::of(30_000, 5_000, 0, 1_000, day_fraction(t));
        assert_eq!(l.others_projected, Some(24_000));
        assert_eq!(l.room(), 0);
        let noon = Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap();
        assert_eq!(day_fraction(noon), 0.5);
    }

    #[test]
    fn states_follow_the_viral_definitions() {
        assert_eq!(state_of(50.0, 85.0), "alive");
        assert_eq!(state_of(42.5, 85.0), "alive");
        assert_eq!(state_of(42.4, 85.0), "dying");
        assert_eq!(state_of(8.5, 85.0), "dying");
        assert_eq!(state_of(8.4, 85.0), "dead");
        assert_eq!(state_of(0.0, 85.0), "dead");
    }

    #[test]
    fn the_estimate_counts_every_read() {
        // 14 days at 700 a day.
        let e = estimate(9_800, 0, SIGS_PER_GRADUATION);
        assert_eq!(e.transactions, 22_050);
        assert_eq!(e.names, 196);
        assert_eq!(e.later, 98);
        assert_eq!(e.pages, 111);
        assert_eq!(e.total, e.pages + e.transactions + e.names + e.later);
        // What was already found isn't paged again.
        assert!(estimate(9_800, 9_800, SIGS_PER_GRADUATION).transactions == 0);
    }
}
