//! The tape's job: plans two windows per graduate (its pool's first
//! `pool_minutes`, its curve's last `curve_minutes`), reads them through the
//! scan in priority order within the day's credits, and stores what each
//! answer holds: swaps, fingerprints, first-hop destinations, the answer
//! itself as evidence. A window is read to its end across as many requests
//! (and passes, and days) as it takes, resuming from its stored cursor;
//! windows whose graduate is older than `max_age_h` are given up as
//! `skipped` (their coverage missing, said so on the agenda).

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeZone, Utc};
use mb_perceive::solana::meter::{UsageDelta, UsageMeter};
use mb_store::NewEvidence;
use mb_store::community_wallets::{
    self as store, CURVE_LAST, DestinationRow, FingerprintRow, NewWindow, POOL_FIRST, Page,
    SwapRow, Window,
};
use serde_json::json;

use super::decode::{self, Venue};
use super::scan::{Answer, MAX_REQUEST_CREDITS, Request, ScanSource};
use super::{CREDITS_KIND, Cfg, REQUEST_DAYS, REQUESTED_KIND, fingerprint};
use crate::Service;
use crate::community::Community;
use crate::community::check::PUMP_PROGRAM;
use crate::community::graduations::hex;
use crate::community::live::{PUMPSWAP_PROGRAM, Reader};

/// A window is read this long after it ends (finalized, and indexed).
pub const READY_S: i64 = 120;
/// Answers read per pass at most.
pub const PAGES_PER_PASS: usize = 40;
/// Graduates planned per pass at most.
pub const PLAN_PER_PASS: i64 = 500;
/// Failed reads before a window is given up (`failed`).
pub const GIVE_UP: i32 = 5;
/// How long the tape (swaps, fingerprints, destinations) is kept.
pub const KEEP_DAYS: i64 = 60;
/// An answer's evidence goes this long after its window ended: past the
/// tape's retention by its daily chunks and a day's margin, so no row still
/// cites it.
pub const EVIDENCE_DAYS: i64 = KEEP_DAYS + 2;
/// A day is sealed once this old: no more of its swaps can arrive (a window
/// is read at most 7 days after its graduation).
pub const SEAL_AFTER_DAYS: i64 = 10;
/// A window given up is tried again after this long, while young enough.
pub const FAILED_COOLDOWN_S: i64 = 6 * 3600;
/// Seconds between passes with work left, and when idle.
pub const BUSY_S: u64 = 15;
pub const IDLE_S: u64 = 60;

/// pump.fun's bonding curve for a mint.
pub fn curve_of(mint: &str) -> Option<String> {
    let program: solana_address::Address = PUMP_PROGRAM.parse().ok()?;
    let m: solana_address::Address = mint.parse().ok()?;
    let (a, _) =
        solana_address::Address::find_program_address(&[b"bonding-curve", m.as_ref()], &program);
    Some(a.to_string())
}

/// The windows a graduate gets.
pub fn windows_for(g: &store::Graduate, cfg: &Cfg) -> Vec<NewWindow> {
    let mut out = vec![NewWindow {
        mint: g.mint.clone(),
        kind: POOL_FIRST,
        address: g.pool.clone(),
        pool: g.pool.clone(),
        graduated_at: g.graduated_at,
        from_at: g.graduated_at,
        to_at: g.graduated_at + chrono::Duration::minutes(cfg.pool_minutes),
    }];
    if cfg.curve_minutes > 0
        && let Some(curve) = curve_of(&g.mint)
    {
        // The graduation's own second is in (block times are whole seconds).
        out.push(NewWindow {
            mint: g.mint.clone(),
            kind: CURVE_LAST,
            address: curve,
            pool: g.pool.clone(),
            graduated_at: g.graduated_at,
            from_at: g.graduated_at - chrono::Duration::minutes(cfg.curve_minutes),
            to_at: g.graduated_at + chrono::Duration::seconds(1),
        });
    }
    out
}

/// What a window's scan asks for.
pub fn request(w: &Window) -> Request {
    Request {
        address: w.address.clone(),
        program: if w.kind == CURVE_LAST {
            PUMP_PROGRAM.to_string()
        } else {
            PUMPSWAP_PROGRAM.to_string()
        },
        from: w.from_at.timestamp(),
        to: w.to_at.timestamp(),
        cursor: w.cursor.clone(),
    }
}

/// The rows one answer gives a window: its swaps (only the window's own
/// pool or coin; each keeps its ordinal among all the transaction's swap
/// events, so another window reading the same transaction keeps its own),
/// and for each transaction with one, its fingerprint and first-hop
/// destinations. Pure.
pub fn rows(w: &Window, a: &Answer) -> Page {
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
            // A scan for successful transactions only shouldn't list one;
            // nothing in it happened.
            continue;
        }
        if found.cut {
            // Its logs were cut short and it has no other copy of its
            // events: swaps after the cut can't be seen.
            p.unread += 1;
            continue;
        }
        p.transactions += 1;
        let slot = tx["slot"].as_i64().unwrap_or(0);
        let ours: Vec<(usize, &decode::Swap, &decode::Emitted)> = found
            .swaps
            .iter()
            .enumerate()
            .filter(|(_, (s, _))| match s.venue {
                Venue::PumpSwap => w.kind == POOL_FIRST && s.pool.as_deref() == Some(&w.pool),
                Venue::Curve => w.kind == CURVE_LAST && s.mint.as_deref() == Some(&w.mint),
            })
            .map(|(i, (s, e))| (i, s, e))
            .collect();
        if ours.is_empty() {
            continue;
        }
        let at = tx["blockTime"]
            .as_i64()
            .or(Some(ours[0].1.ts))
            .and_then(|t| Utc.timestamp_opt(t, 0).single())
            .unwrap_or(w.from_at);
        let traders: Vec<String> = ours.iter().map(|(_, s, _)| s.wallet.clone()).collect();
        let (f, dests) = fingerprint::read(tx, &traders);
        for (i, s, e) in &ours {
            let n = |v: u64| i64::try_from(v).ok();
            let (
                Some(token),
                Some(sol),
                Some(wallet_sol),
                Some(fee),
                Some(psol),
                Some(ptok),
                Ok(ix),
            ) = (
                n(s.token),
                n(s.sol),
                n(s.wallet_sol),
                n(s.fees),
                n(s.pool_sol),
                n(s.pool_token),
                i16::try_from(*i),
            )
            else {
                // An amount past what the tape holds: never stored wrong,
                // and counted.
                p.dropped += 1;
                continue;
            };
            p.swaps.push(SwapRow {
                at,
                slot,
                signature: sig.to_string(),
                ix,
                venue: s.venue.name(),
                mint: w.mint.clone(),
                pool: s.pool.clone(),
                wallet: s.wallet.clone(),
                buy: s.buy,
                token_raw: token,
                sol_raw: sol,
                wallet_sol_raw: wallet_sol,
                fee_raw: fee,
                bound_raw: s.limit,
                min_token_raw: s.min_token,
                slippage_bps: s.slippage_bps().map(|b| b as i16),
                pool_sol_raw: psol,
                pool_token_raw: ptok,
                ix_name: s.ix_name.clone(),
                fee_payer: f.fee_payer.clone(),
                depth: e.depth.map(i16::from),
                caller: e.caller.clone(),
            });
        }
        p.fingerprints.push(FingerprintRow {
            at,
            slot,
            signature: sig.to_string(),
            fee_payer: f.fee_payer.clone(),
            signers: f.signers,
            version: f.version.clone(),
            cu_limit: f.cu_limit,
            cu_price_micro: f.cu_price_micro,
            v1_priority_fee: f.v1_priority_fee,
            tip_account: f.tip_account.clone(),
            tip_lamports: f.tip_lamports,
            programs: f.programs.clone(),
            alts: f.alts.clone(),
            opens: f.opens.clone(),
            closes: f.closes,
            transfers: f.transfers,
            instructions: f.instructions,
            sol_round: ours
                .first()
                .map(|(_, s, _)| fingerprint::roundness(s.wallet_sol)),
        });
        for d in dests {
            p.destinations.push(DestinationRow {
                at,
                slot,
                signature: sig.to_string(),
                wallet: d.wallet,
                dest: d.dest,
                kind: d.kind,
                lamports: d.lamports,
            });
        }
    }
    p.done = a.finished();
    p.cursor = if p.done { None } else { a.cursor.clone() };
    p
}

/// Why a pass stopped reading.
#[derive(Debug)]
pub enum Stop {
    /// The tape's own credits for the day are used.
    OwnCap,
    /// What is left of them is kept for coins someone asks for.
    Reserve,
    /// The automatic part so far is used: more comes as the day goes on.
    Pace,
    /// The chain watch's credits (its share for extras) are used.
    ChainCap,
    /// A read failed (the window counts it if it was about the window; it
    /// backs off; the next pass goes on).
    Failed(String),
    Db(anyhow::Error),
}

impl From<anyhow::Error> for Stop {
    fn from(e: anyhow::Error) -> Self {
        Stop::Db(e)
    }
}

/// Takes `credits` from the tape's allowance and the chain watch's day,
/// within their caps: a requested window from all that is left of the
/// allowance (counted as the requests' too), any other from what the
/// requests' reserve leaves.
async fn charge(
    svc: &Service,
    r: &Reader,
    cfg: &Cfg,
    requested: bool,
    now: DateTime<Utc>,
    credits: i64,
) -> Result<(), Stop> {
    use mb_store::community_narratives::{outside_count, outside_spend};
    let day = now.date_naive();
    let pg = &svc.store.pg;
    if requested {
        if outside_spend(pg, day, CREDITS_KIND, credits, cfg.daily_credits)
            .await?
            .is_none()
        {
            return Err(Stop::OwnCap);
        }
        outside_spend(pg, day, REQUESTED_KIND, credits, i64::MAX).await?;
    } else if !super::spend_automatic(pg, &cfg.paced(now), day, credits).await? {
        let spent = outside_count(pg, day, CREDITS_KIND).await?;
        let left = cfg.daily_credits - spent;
        let asked = outside_count(pg, day, REQUESTED_KIND).await?;
        if left.min(cfg.daily_credits - cfg.request_credits - (spent - asked)) >= credits {
            return Err(Stop::Pace);
        }
        return Err(if left >= credits {
            Stop::Reserve
        } else {
            Stop::OwnCap
        });
    }
    if mb_store::community::chain_spend(pg, day, credits, r.ceiling())
        .await?
        .is_none()
    {
        // Give the tape's share back: nothing was read.
        settle(svc, requested, now, -credits, false).await?;
        return Err(Stop::ChainCap);
    }
    Ok(())
}

/// Adds `credits` (negative gives back) to the tape's allowance and, with
/// `chain`, the chain watch's day, whatever the caps: what was really
/// spent (or never spent) is always recorded.
async fn settle(
    svc: &Service,
    requested: bool,
    now: DateTime<Utc>,
    credits: i64,
    chain: bool,
) -> anyhow::Result<()> {
    let day = now.date_naive();
    let pg = &svc.store.pg;
    mb_store::community_narratives::outside_spend(pg, day, CREDITS_KIND, credits, i64::MAX).await?;
    if requested {
        mb_store::community_narratives::outside_spend(pg, day, REQUESTED_KIND, credits, i64::MAX)
            .await?;
    }
    if chain {
        mb_store::community::chain_spend(pg, day, credits, i64::MAX).await?;
    }
    Ok(())
}

/// A failed read: counted against the window when it was about the window,
/// backing off either way.
async fn failed(svc: &Service, w: &Window, why: &str, counts: bool, now: DateTime<Utc>) -> Stop {
    match store::failed_read(
        &svc.store.pg,
        &w.mint,
        &w.kind,
        why,
        counts,
        GIVE_UP,
        FAILED_COOLDOWN_S,
        now,
    )
    .await
    {
        Ok(_) => Stop::Failed(why.to_string()),
        Err(e) => Stop::Db(e),
    }
}

/// Reads one answer for `w` and stores it (`requested`: someone asked for
/// its coin).
#[allow(clippy::too_many_arguments)]
pub async fn read_one(
    svc: &Service,
    src: &ScanSource,
    r: &Reader,
    meter: Option<&UsageMeter>,
    cfg: &Cfg,
    w: &Window,
    requested: bool,
    now: DateTime<Utc>,
) -> Result<Page, Stop> {
    charge(svc, r, cfg, requested, now, MAX_REQUEST_CREDITS).await?;
    let body = request(w).body();
    let a = match src.scan(&body).await {
        Ok(a) => a,
        Err(e) => {
            // What Helius didn't bill is given back; what it may have
            // billed (an answer it sent that can't be read, a timeout)
            // stays spent at the most a request costs.
            if e.billed() {
                count_usage(meter, MAX_REQUEST_CREDITS);
            } else {
                settle(svc, requested, now, -MAX_REQUEST_CREDITS, true).await?;
            }
            let counts = e.counts();
            let why = e.to_string();
            return Err(failed(svc, w, &why, counts, now).await);
        }
    };
    let cost = a.credits();
    // The estimate settled to what Helius says it charged: given back when
    // less, recorded even past the caps when more.
    if cost != MAX_REQUEST_CREDITS {
        settle(svc, requested, now, cost - MAX_REQUEST_CREDITS, true).await?;
    }
    count_usage(meter, cost);
    // Storing a paid answer that keeps failing counts against the window,
    // so it isn't bought again pass after pass.
    let stored = async {
        let bytes = a.evidence(&body);
        let hash = svc
            .store
            .evidence
            .put(NewEvidence {
                source: "helius",
                endpoint: "parsed-events/scan",
                params: json!({"window": {"mint": w.mint, "kind": w.kind}, "address": w.address,
                               "cursor": w.cursor}),
                status: 200,
                fetched_at: now,
                latency_ms: Some(a.latency_ms as i32),
                items: a.items.len() as i32,
                bytes: &bytes,
            })
            .await?;
        let mut p = rows(w, &a);
        p.credits = cost.clamp(0, i32::MAX as i64) as i32;
        p.evidence = hash.to_vec();
        store::save_page(&svc.store.pg, &w.mint, &w.kind, &p, now).await?;
        anyhow::Ok(p)
    }
    .await;
    match stored {
        Ok(p) => Ok(p),
        Err(e) => {
            let why = format!("storing a paid answer failed: {e:#}");
            Err(failed(svc, w, &why, true, now).await)
        }
    }
}

fn count_usage(meter: Option<&UsageMeter>, credits: i64) {
    if let Some(m) = meter {
        m.give_back(UsageDelta {
            rpc_calls: 1,
            rpc_credits: credits.max(0) as u64,
            ..UsageDelta::default()
        });
    }
}

/// What one pass did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pass {
    pub planned: u64,
    pub skipped: u64,
    pub pages: usize,
    pub swaps: usize,
    pub finished: usize,
    /// Why it stopped early, in plain words (`None`: nothing left to read).
    pub stopped: Option<String>,
    /// It used the day's credits so far; the rest comes as the day goes on.
    pub paced: bool,
}

/// One pass: plan (and repair), prioritize, give up the too-old, read.
pub async fn pass(
    svc: &Service,
    c: &Community,
    src: &ScanSource,
    r: &Reader,
    meter: Option<&UsageMeter>,
) -> anyhow::Result<Pass> {
    let cfg = Cfg::load(&svc.store.pg).await?;
    let mut out = Pass::default();
    if !cfg.on {
        c.wallets.set("off", "turned off (community.wallets.on)");
        return Ok(out);
    }
    let now = c.now();
    let pg = &svc.store.pg;
    let since = now - chrono::Duration::hours(cfg.max_age_h);
    let grads = store::unplanned(pg, since, cfg.curve_minutes > 0, PLAN_PER_PASS).await?;
    let new: Vec<NewWindow> = grads.iter().flat_map(|g| windows_for(g, &cfg)).collect();
    out.planned = store::plan(pg, &new, now).await?;
    store::prioritize(pg).await?;
    let asked_since = |now: DateTime<Utc>| now - chrono::Duration::days(REQUEST_DAYS);
    out.skipped = store::skip_old(pg, since, asked_since(now), now).await?;
    let mut gave_up = 0;
    while out.pages < PAGES_PER_PASS {
        let now = c.now();
        // Requested windows come first, so an automatic one refused by the
        // reserve means none of them is ready now.
        let Some(store::Next {
            window: w,
            requested,
        }) = store::next(pg, now, READY_S, since, asked_since(now)).await?
        else {
            break;
        };
        match read_one(svc, src, r, meter, &cfg, &w, requested, now).await {
            Ok(p) => {
                if p.done && requested {
                    // A run may be started early for it.
                    c.forensics.wake.notify_one();
                }
                out.pages += 1;
                out.swaps += p.swaps.len();
                out.finished += p.done as usize;
            }
            Err(Stop::OwnCap) => {
                out.stopped = Some("today's credits for the tape are used".into());
                break;
            }
            Err(Stop::Reserve) => {
                out.stopped = Some(
                    "today's credits for automatic reading are used; the rest is kept for coins holders ask for"
                        .into(),
                );
                break;
            }
            Err(Stop::Pace) => {
                out.paced = true;
                break;
            }
            Err(Stop::ChainCap) => {
                out.stopped = Some("today's Solana reading allowance is used".into());
                break;
            }
            Err(Stop::Failed(why)) => {
                if store::window(pg, &w.mint, &w.kind)
                    .await?
                    .is_some_and(|x| x.state == "failed" && w.state != "failed")
                {
                    gave_up += 1;
                }
                out.stopped = Some(format!("a read failed: {why}"));
                break;
            }
            Err(Stop::Db(e)) => return Err(e),
        }
    }
    if out.skipped > 0 || gave_up > 0 {
        super::missed(svc, &cfg, r.ceiling(), now).await;
    }
    match &out.stopped {
        Some(why) if why.starts_with("a read failed") => c.wallets.set("failing", why),
        Some(why) => c.wallets.set("paused", why),
        None if out.paced => c.wallets.set(
            "waiting",
            "the day's credits are spread over it; more windows are read as it goes on",
        ),
        None if out.pages > 0 => c.wallets.set("reading", "reading graduates' windows"),
        None => c.wallets.set("waiting", "every ready window is read"),
    }
    Ok(out)
}

/// Seals each day whose swaps are final (older than [`SEAL_AFTER_DAYS`]):
/// its per-wallet, per-coin figures, computed from the swaps as the
/// aggregate does, kept as evidence with the answers they came from, so
/// the aggregate's figures keep their evidence after the swaps go. How
/// many days.
pub async fn seal(svc: &Service, now: DateTime<Utc>) -> anyhow::Result<usize> {
    let pg = &svc.store.pg;
    let before = (now - chrono::Duration::days(SEAL_AFTER_DAYS)).date_naive();
    let days = store::unsealed_days(pg, before).await?;
    for day in &days {
        let (figures, swaps, cited) = store::day_figures(pg, *day).await?;
        let rows = figures.as_array().map_or(0, Vec::len);
        let bytes = serde_json::to_vec(&json!({
            "day": day.to_string(),
            "computed_from": "community_wallet_swaps",
            "answers": evidence_hex(&cited),
            "figures": figures,
        }))?;
        let hash = svc
            .store
            .evidence
            .put(NewEvidence {
                source: "brain",
                endpoint: "wallets.day_seal",
                params: json!({"day": day.to_string()}),
                status: 200,
                fetched_at: now,
                latency_ms: None,
                items: rows as i32,
                bytes: &bytes,
            })
            .await?;
        store::seal(pg, *day, rows as i32, swaps, &hash, now).await?;
    }
    Ok(days.len())
}

/// Removes the answers' evidence of windows that ended more than
/// [`EVIDENCE_DAYS`] ago (every row citing them is gone with the tape's
/// retention by then; days are sealed long before): how many answers.
pub async fn prune(svc: &Service, now: DateTime<Utc>) -> anyhow::Result<usize> {
    let hashes = store::prune(
        &svc.store.pg,
        now - chrono::Duration::days(EVIDENCE_DAYS),
        now,
    )
    .await?;
    let dir = svc.store.evidence.dir().to_path_buf();
    for h in &hashes {
        if let Ok(h) = <[u8; 32]>::try_from(h.as_slice()) {
            let _ =
                tokio::fs::remove_file(mb_store::evidence::EvidenceStore::path_for(&dir, &h)).await;
        }
    }
    Ok(hashes.len())
}

/// How many transactions of a kept answer are not read in full, or `None`
/// when one now shows a swap (the tape doesn't have it, so only a new read
/// may close that gap). Pure.
fn unread_in(answer: &serde_json::Value) -> Option<i32> {
    let mut n = 0;
    for tx in answer["transactions"].as_array()? {
        // As the scan's matches name it, or as kept.
        if !tx["transaction"].is_object() {
            n += 1;
            continue;
        }
        // Counted unread when it was read: its logs were cut.
        let cut = tx["meta"]["logMessages"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|l| l.as_str().is_some_and(|l| l.starts_with("Log truncated")));
        let found = decode::swaps_in_tx(tx);
        if found.cut {
            n += 1;
        } else if cut && !found.swaps.is_empty() {
            return None;
        }
    }
    Some(n)
}

/// Looks again at the kept answers of windows with transactions counted as
/// not read in full, with the reading as it is now, and closes the gaps
/// that aren't any (a graduation's cut logs, `decode::swaps_in_tx`):
/// nothing is read from Solana. How many windows are complete by it.
pub async fn recheck(svc: &Service) -> anyhow::Result<usize> {
    let mut closed = 0;
    for g in store::gaps(&svc.store.pg).await? {
        let mut unread = Some(0);
        for h in &g.evidence {
            let Ok(h) = <[u8; 32]>::try_from(h.as_slice()) else {
                unread = None;
                break;
            };
            // An answer that can't be read back leaves the window as it is.
            let Ok(bytes) = svc.store.evidence.read(&h).await else {
                unread = None;
                break;
            };
            let n = tokio::task::spawn_blocking(move || {
                serde_json::from_slice(&bytes)
                    .ok()
                    .and_then(|v| unread_in(&v))
            })
            .await?;
            unread = unread.zip(n).map(|(a, b)| a + b);
            if unread.is_none() {
                break;
            }
        }
        if let Some(n) = unread.filter(|n| *n < g.unread)
            && store::close_gap(&svc.store.pg, &g, g.unread - n).await?
        {
            closed += (n == 0) as usize;
        }
    }
    Ok(closed)
}

/// The brain's hook (through `live::start`): runs passes while the brain
/// runs, faster while there is work; seals and prunes every 6 hours.
pub fn start(svc: &Service, c: &Arc<Community>, r: &Reader, meter: Option<Arc<UsageMeter>>) {
    let Some(src) = ScanSource::from_env() else {
        c.wallets.set("off", "needs Helius's scan (HELIUS_API_KEY)");
        tracing::info!("wallets: the tape is off: no Helius scan");
        return;
    };
    let (svc, c, r) = (svc.clone(), c.clone(), r.for_extras());
    c.wallets.set("off", "turned off (community.wallets.on)");
    let again = svc.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(60)).await;
        match recheck(&again).await {
            Ok(n) if n > 0 => {
                tracing::info!(
                    windows = n,
                    "wallets: windows found complete on a second look"
                )
            }
            Ok(_) => {}
            Err(e) => {
                tracing::warn!(error = %format!("{e:#}"), "wallets: looking again failed")
            }
        }
    });
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(45)).await;
        let mut last_upkeep: Option<std::time::Instant> = None;
        loop {
            let wait = match pass(&svc, &c, &src, &r, meter.as_deref()).await {
                Ok(p) => {
                    if p.pages > 0 || p.planned > 0 || p.skipped > 0 {
                        tracing::info!(planned = p.planned, skipped = p.skipped, pages = p.pages,
                            swaps = p.swaps, finished = p.finished, stopped = ?p.stopped, "wallets: tape pass");
                    }
                    if p.pages >= PAGES_PER_PASS {
                        BUSY_S
                    } else {
                        IDLE_S
                    }
                }
                Err(e) => {
                    c.wallets.set("failing", &format!("{e:#}"));
                    tracing::warn!(error = %format!("{e:#}"), "wallets: the tape's pass failed");
                    IDLE_S
                }
            };
            if last_upkeep.is_none_or(|t| t.elapsed() > Duration::from_secs(6 * 3600)) {
                match seal(&svc, c.now()).await {
                    Ok(n) if n > 0 => tracing::info!(days = n, "wallets: days sealed"),
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %format!("{e:#}"), "wallets: sealing failed"),
                }
                match prune(&svc, c.now()).await {
                    Ok(n) if n > 0 => tracing::info!(answers = n, "wallets: old evidence pruned"),
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %format!("{e:#}"), "wallets: pruning failed"),
                }
                let old = (c.now() - chrono::Duration::days(KEEP_DAYS)).date_naive();
                if let Err(e) = store::prune_requests(&svc.store.pg, old).await {
                    tracing::warn!(error = %format!("{e:#}"), "wallets: pruning requests failed");
                }
                last_upkeep = Some(std::time::Instant::now());
            }
            // A coin asked for is read at once.
            let _ =
                tokio::time::timeout(Duration::from_secs(wait), c.wallets.wake.notified()).await;
        }
    });
}

/// Evidence hashes in hex.
pub fn evidence_hex(hashes: &[Vec<u8>]) -> Vec<String> {
    hashes.iter().map(|h| hex(h)).collect()
}

/// A stored window's answers (evidence hashes in hex).
pub async fn window_evidence(svc: &Service, mint: &str, kind: &str) -> anyhow::Result<Vec<String>> {
    let v: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT unnest(evidence) FROM community_wallet_windows WHERE mint = $1 AND kind = $2",
    )
    .bind(mint)
    .bind(kind)
    .fetch_all(&svc.store.pg)
    .await?;
    Ok(evidence_hex(&v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const MINT: &str = "CUBD9WPRQNaE9jisdnWSBcMutxk3Mu69fCSktZJY2dg5";
    const POOL: &str = "4WcPhjb71PhbqTJBS5y2Gzbo2RDY9rhCG41BMt8X56Hn";
    const CURVE: &str = "7PeKyxNsZFgF3bStZ8rmcStiv6b4C2mkvuYt6hNTB5ZP";
    const JUPITER: &str = "JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4";

    fn answer(name: &str) -> Answer {
        let path = format!(
            "{}/tests/fixtures/community/wallets/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        Answer::parse(&v["answer"], 0, 0).unwrap()
    }

    fn window(kind: &str, address: &str) -> Window {
        let t = Utc.timestamp_opt(1_797_782_191, 0).unwrap();
        Window {
            mint: MINT.into(),
            kind: kind.into(),
            address: address.into(),
            pool: POOL.into(),
            graduated_at: t,
            from_at: t,
            to_at: t + chrono::Duration::minutes(15),
            state: "pending".into(),
            tier: 2,
            estimate: None,
            cursor: None,
            requests: 0,
            transactions: 0,
            swaps: 0,
            unread: 0,
            dropped: 0,
            credits: 0,
            errors: 0,
            outages: 0,
            fails: 0,
            retry_at: None,
            last_error: None,
            started_at: None,
            done_at: None,
            complete: false,
        }
    }

    /// Six recorded swaps on pool 4WcPhj… (Parsed Events scan, 21 Dec
    /// 2026): direct and through Jupiter, legacy and version 0, one with a
    /// lookup table and compute budget, one tipping Jito with its fee paid
    /// by another wallet.
    #[test]
    fn a_pool_answer_gives_swaps_fingerprints_and_destinations() {
        let a = answer("scan-pool-4Wc.json");
        let p = rows(&window(POOL_FIRST, POOL), &a);
        assert_eq!((p.transactions, p.unread), (6, 0));
        assert_eq!((p.swaps.len(), p.fingerprints.len()), (6, 6));
        assert!(!p.done);
        assert_eq!(p.cursor.as_deref(), Some("483859867:197"));

        let s = &p.swaps[0];
        assert_eq!(
            s.signature,
            "3Xv3E3UzX3vRLNQ7v8wBniX3NUPJpDA1fGsFjh9jrnyLfbjEvizeun26wyYQSNq6ivBj9RpwbuczpuxqnaCZ1ZuT"
        );
        assert_eq!((s.slot, s.at.timestamp()), (483_859_798, 1_797_782_311));
        assert_eq!(
            (s.venue, s.mint.as_str(), s.pool.as_deref()),
            ("pumpswap", MINT, Some(POOL))
        );
        assert_eq!(s.wallet, "357YwikVggrFNTC5HYHvTUpKWCpkqDCXyEXaZKjwqDgV");
        assert_eq!(s.fee_payer, s.wallet);
        assert!(!s.buy);
        assert_eq!((s.token_raw, s.sol_raw), (6_530_054_364, 3_783_125));
        assert_eq!((s.depth, s.caller.as_deref(), s.ix), (Some(1), None, 0));

        // Through Jupiter, version 0 with a lookup table.
        let s = &p.swaps[4];
        assert!(s.buy);
        assert_eq!(s.token_raw, 85_183_349_530);
        assert_eq!((s.depth, s.caller.as_deref()), (Some(2), Some(JUPITER)));
        let f = &p.fingerprints[4];
        assert_eq!(f.version, "0");
        assert_eq!(
            f.alts,
            vec!["FMX7ZKiCdpYWiShg62h8fpFR1gV1Dwuja42qzNZRBeH7".to_string()]
        );
        assert_eq!(
            (f.cu_limit, f.cu_price_micro),
            (Some(127_505), Some(1_511_274))
        );
        assert_eq!(f.sol_round, Some(7));
        assert!(f.programs.contains(&JUPITER.to_string()));
        // Its wrap into its own token account is no destination.
        assert!(!p.destinations.iter().any(|d| d.signature == f.signature));

        // A Jito tip, the fee paid by a wallet other than the trader.
        let s = &p.swaps[5];
        assert_eq!(s.wallet, "8oUsdWuvXJGeL7Fm7qnq2zWNXn7RfDwGPeA7wfKWv6z2");
        assert_eq!(s.fee_payer, "HTVZVEQMBsNanubDPTs3CxDAEGNFQHJY8c1441iy2S5r");
        let f = &p.fingerprints[5];
        assert_eq!(
            f.tip_account.as_deref(),
            Some("DfXygSm4jCyNCybVYYK6DwvWqjKee8pbDmJGcLWNDXjh")
        );
        assert_eq!(f.tip_lamports, Some(100_000));
        assert!(p.destinations.iter().any(|d| d.signature == f.signature
            && d.wallet == "HTVZVEQMBsNanubDPTs3CxDAEGNFQHJY8c1441iy2S5r"
            && d.kind == "tip"
            && d.lamports == Some(100_000)));
        // The curve's window keeps none of the pool's swaps.
        assert!(rows(&window(CURVE_LAST, CURVE), &a).swaps.is_empty());
    }

    #[test]
    fn a_curve_answer_keeps_its_coins_trades() {
        let a = answer("scan-curve-7Pe.json");
        let p = rows(&window(CURVE_LAST, CURVE), &a);
        assert_eq!(p.swaps.len(), 4);
        assert!(
            p.swaps
                .iter()
                .all(|s| s.venue == "curve" && s.mint == MINT && s.pool.is_none())
        );
        assert!(!p.swaps[0].buy && p.swaps[1..].iter().all(|s| s.buy));
        assert!(p.swaps[0].wallet.starts_with("8aahm9Ed"));
        assert_eq!(p.fingerprints[0].version, "0");
        assert_eq!(p.fingerprints[0].alts.len(), 1);
        assert_eq!(p.fingerprints[1].cu_price_micro, Some(2_000_000));
        // Curve trades carry no bound in their events.
        assert!(
            p.swaps
                .iter()
                .all(|s| s.bound_raw.is_none() && s.slippage_bps.is_none())
        );
        assert!(rows(&window(POOL_FIRST, POOL), &a).swaps.is_empty());
    }

    /// The recorded transaction `i` of the pool answer with a second swap
    /// event, a copy of its own with the pool set to `pool` and the coin
    /// amount to `token` (a transaction swapping on two pools).
    pub fn with_second_swap(i: usize, pool: &str, token: u64) -> Value {
        let a = answer("scan-pool-4Wc.json");
        let mut tx = a.items[i]["rawTransaction"].clone();
        let groups = tx["meta"]["innerInstructions"].as_array_mut().unwrap();
        for g in groups.iter_mut() {
            let ixs = g["instructions"].as_array_mut().unwrap();
            let Some(at) = ixs.iter().position(|ix| {
                ix["data"]
                    .as_str()
                    .and_then(|d| bs58::decode(d).into_vec().ok())
                    .is_some_and(|d| d.get(..8) == Some(&decode::EVENT_TAG[..]))
            }) else {
                continue;
            };
            let mut data = bs58::decode(ixs[at]["data"].as_str().unwrap())
                .into_vec()
                .unwrap();
            let key: solana_address::Address = pool.parse().unwrap();
            data[16 + 112..16 + 144].copy_from_slice(key.as_ref());
            data[16 + 8..16 + 16].copy_from_slice(&token.to_le_bytes());
            let mut copy = ixs[at].clone();
            copy["data"] = json!(bs58::encode(data).into_string());
            ixs.insert(at + 1, copy);
            return tx;
        }
        panic!("no self-CPI event in item {i}");
    }

    const POOL2: &str = "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu";

    /// Review F1: a swap keeps its ordinal among all its transaction's swap
    /// events, so two windows reading one transaction get different keys.
    #[test]
    fn a_swaps_ordinal_counts_every_swap_in_its_transaction() {
        let mut a = answer("scan-pool-4Wc.json");
        a.items = vec![json!({"rawTransaction": with_second_swap(0, POOL2, 7)})];
        let first = rows(&window(POOL_FIRST, POOL), &a);
        assert_eq!(first.swaps.len(), 1);
        assert_eq!(first.swaps[0].ix, 0);
        let mut other = window(POOL_FIRST, POOL2);
        other.pool = POOL2.into();
        other.mint = "OtherMint".into();
        let second = rows(&other, &a);
        assert_eq!(second.swaps.len(), 1);
        assert_eq!((second.swaps[0].ix, second.swaps[0].token_raw), (1, 7));
        assert_eq!(second.fingerprints.len(), 1);
    }

    /// Review F11: a swap whose amount the tape can't hold is counted as
    /// dropped; its transaction was still read.
    #[test]
    fn swaps_too_large_to_store_are_dropped_and_counted_apart() {
        let mut a = answer("scan-pool-4Wc.json");
        a.items = vec![json!({"rawTransaction": with_second_swap(0, POOL, u64::MAX)})];
        let p = rows(&window(POOL_FIRST, POOL), &a);
        assert_eq!(
            (p.transactions, p.unread, p.dropped, p.swaps.len()),
            (1, 0, 1, 1)
        );
    }

    /// Review F5: a transaction whose logs were cut, with no other copy of
    /// its events, is unread, and the window can't be complete.
    #[test]
    fn cut_transactions_are_unread() {
        let mut a = answer("scan-pool-4Wc.json");
        let tx = &mut a.items[0]["rawTransaction"];
        tx["meta"]["innerInstructions"] = json!([]);
        tx["meta"]["logMessages"] = json!(["Program X invoke [1]", "Log truncated"]);
        let p = rows(&window(POOL_FIRST, POOL), &a);
        assert_eq!((p.transactions, p.unread, p.swaps.len()), (5, 1, 5));
    }

    /// Review F8: a maximum age too short to read a pool window is taken as
    /// the shortest that can.
    #[test]
    fn max_age_is_never_shorter_than_a_pool_window_needs() {
        let st = crate::settings::Settings::defaults()
            .with("community.wallets.pool_minutes", json!(120))
            .with("community.wallets.max_age_h", json!(1));
        let cfg = Cfg::from_settings(&st);
        assert_eq!(cfg.max_age_h, super::super::min_age_h(120));
        assert_eq!(super::super::min_age_h(120), 4);
        assert_eq!(super::super::min_age_h(15), 2);
        let st = crate::settings::Settings::defaults();
        assert_eq!(Cfg::from_settings(&st).max_age_h, 48);
    }

    #[test]
    fn a_window_without_raw_transactions_counts_them_unread() {
        let mut a = answer("scan-pool-4Wc.json");
        a.items[1]["rawTransaction"] = Value::Null;
        a.scan["stoppedOn"] = json!("windowEnd");
        let p = rows(&window(POOL_FIRST, POOL), &a);
        assert_eq!((p.transactions, p.unread, p.swaps.len()), (5, 1, 5));
        assert!(p.done && p.cursor.is_none());
    }

    #[test]
    fn a_graduates_curve_is_the_one_its_migration_names() {
        // The graduation recorded for the live watch names its curve
        // (decode's test reads it from pump.fun's migration event).
        assert_eq!(
            curve_of("8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD").as_deref(),
            Some("8BmDrwFMRyEBvt57igc6tCqrhJgKjCqFnoQRxxBQAs6C")
        );
        assert_eq!(curve_of("not a key"), None);
    }

    #[test]
    fn a_graduate_gets_its_pools_first_and_its_curves_last_minutes() {
        let g = store::Graduate {
            mint: "8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD".into(),
            pool: "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu".into(),
            graduated_at: Utc.timestamp_opt(1_797_782_191, 0).unwrap(),
        };
        let cfg = Cfg::from_settings(&crate::settings::Settings::defaults());
        let w = windows_for(&g, &cfg);
        assert_eq!(w.len(), 2);
        assert_eq!(
            (w[0].kind, w[0].address.as_str()),
            (POOL_FIRST, g.pool.as_str())
        );
        assert_eq!((w[0].to_at - w[0].from_at).num_minutes(), 15);
        assert_eq!(w[1].kind, CURVE_LAST);
        assert_eq!(w[1].address, "8BmDrwFMRyEBvt57igc6tCqrhJgKjCqFnoQRxxBQAs6C");
        assert_eq!(w[1].from_at.timestamp(), 1_797_782_191 - 300);
        assert_eq!(w[1].to_at.timestamp(), 1_797_782_192);
        let off = Cfg {
            curve_minutes: 0,
            ..cfg
        };
        assert_eq!(windows_for(&g, &off).len(), 1);
    }
}
