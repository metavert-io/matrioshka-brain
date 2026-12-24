//! The narratives' look-back (owner-run backfill; migration 9022). The
//! narratives reader (`distill::pass`) reads coins from the last
//! [`distill::WINDOW_DAYS`] days. So the narratives don't start from nothing,
//! the owner can start a look-back over the days before (`mb narratives
//! backfill plan|start|status|stop`, owner-only routes in [`http`]). Nothing
//! runs until the owner starts it; it is paced, every part within its own
//! allowance, and resumable (all progress is in the database, so a restart
//! picks it up where it was):
//!
//! 1. [`read`]: stored graduates older than the reader's window, read by the
//!    same reader (`distill::read_coin`: the same fetches, fence, checks and
//!    tags) in the look-back's lane ([`Lane::Backfill`]): its own model
//!    budget for the run (`community.narratives.backfill_usd`), readings a
//!    UTC day (`backfill_per_day`) and a step (`backfill_per_step`, a step
//!    every [`EVERY`]), fetches a day (`backfill_fetches_per_day`,
//!    counted apart from the reader's), its readings' chain reads (a classic
//!    coin's Metaplex account) inside its own chain limits as in 2, never
//!    the reader's buyer reads; room for each reading held on its own budget
//!    before anything is fetched; only while the reader has nothing due, the
//!    chat's day under [`CHAT_SHARE`], and new cultural tags (pending, as
//!    every tag the model makes) only while under half of the day's. Their
//!    participation comes from stored data only (the creator recorded at
//!    graduation; buyers "not counted"), so they never show a pending tag by
//!    themselves.
//! 2. [`chain`]: graduates before the oldest stored one, from pump.fun's
//!    migration account paged back (PumpSwap's `CreatePoolEvent`, decoded as
//!    the graduation watch does) for the days asked for, into a table of
//!    their own (never `community_graduations`: the viral numbers, base
//!    rates, the Track record, screens and the lab never see them);
//!    their mints' names in batches of 100; one later read of their pools
//!    (alive, dying or dead as read on that day), in batches of 100. Every
//!    read counts against the chain watch's daily credits and the look-back's
//!    own allowance (`backfill_chain_per_day`), and stops once the day's
//!    credits reach [`chain::CEILING`] of the cap, so the graduation watch is
//!    never starved; it resumes the next UTC day. Then they are read as in 1.
//! 3. [`culture`]: Wikipedia's daily most-viewed list for each past day of the
//!    window (one read a day), and for the followed tags (now including the
//!    look-back's coins) their Wikipedia views and GDELT volume (one read
//!    each), through the radar's own adapters and caps, using at most half of
//!    each source's day.
//! 4. The substance check covers the coins the look-back read
//!    ([`substance_due`], its pass's hook) while `backfill_substance` is on:
//!    its own window would leave them out.
//!
//! Wherever these coins show ([`views`]: the narrative pages, their numbers,
//! Ask), they say plainly that the brain read them later ("looked back on Dec
//! 20"), and for a coin found on chain that its survival is that later read.

pub mod chain;
pub mod culture;
pub mod http;
pub mod read;
pub mod views;

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use chrono::{DateTime, Duration as Span, Utc};
use mb_store::community_backfill::{self as store, Run};
use serde_json::{Value, json};

use super::{Cfg, distill};
use crate::Service;
use crate::community::Community;
use crate::settings::Settings;

/// Whose reading a narratives model call is: the reader's own, or the
/// owner's look-back, which has its own fetch count, call kind and budget.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Lane {
    #[default]
    Live,
    /// The look-back: its budget is what it spent since `since` (its run's
    /// start).
    Backfill { since: DateTime<Utc> },
}

/// The fetch kind the look-back's fetches count under.
pub const FETCH_KIND: &str = "narratives.backfill_fetch";

impl Lane {
    /// The outside-read kind a coin's fetches count under.
    pub fn fetch_kind(&self) -> &'static str {
        match self {
            Lane::Live => distill::FETCH_KIND,
            Lane::Backfill { .. } => FETCH_KIND,
        }
    }

    /// The kind a reading's model call is recorded under.
    pub fn call_kind(&self) -> &'static str {
        match self {
            Lane::Live => "distill",
            Lane::Backfill { .. } => store::CALL_KIND,
        }
    }

    /// What this lane has spent against its budget (`Cfg::daily_usd`): the
    /// reader's today, the look-back's since its run began.
    pub async fn spent(&self, pg: &sqlx::PgPool, now: DateTime<Utc>) -> anyhow::Result<f64> {
        match self {
            Lane::Live => {
                mb_store::community_narratives::spent_since(pg, super::day_start(now)).await
            }
            Lane::Backfill { since } => store::spent_since(pg, *since).await,
        }
    }
}

/// The look-back's settings in force (`community.narratives.backfill_*`).
#[derive(Clone, Debug, PartialEq)]
pub struct BCfg {
    pub usd: f64,
    pub per_day: i64,
    /// Readings a step (1 to [`read::MAX_PER_STEP`]).
    pub per_step: i64,
    pub fetches_per_day: i64,
    pub chain_per_day: i64,
    pub substance: bool,
}

impl BCfg {
    pub fn from_settings(st: &Settings) -> BCfg {
        let n = |k: &str| st.i64(&format!("community.narratives.backfill_{k}"));
        BCfg {
            usd: st.f64("community.narratives.backfill_usd"),
            per_day: n("per_day"),
            per_step: n("per_step").clamp(1, read::MAX_PER_STEP),
            fetches_per_day: n("fetches_per_day"),
            chain_per_day: n("chain_per_day"),
            substance: st
                .get("community.narratives.backfill_substance")
                .as_bool()
                .unwrap_or(true),
        }
    }

    pub async fn load(svc: &Service) -> anyhow::Result<BCfg> {
        Ok(BCfg::from_settings(
            &crate::settings::load(&svc.store.pg).await?,
        ))
    }
}

/// Days a look-back may cover at most.
pub const MAX_DAYS: i64 = 60;
/// Days by default.
pub const DEFAULT_DAYS: i64 = 14;
/// The share of the chat's daily budget (`chat.daily_usd`) the day's chat
/// spend may have reached for the look-back to still call the model: the
/// rest stays for the Brain Cam, the reader and everything else.
pub const CHAT_SHARE: f64 = 0.5;
/// How often a step runs.
pub const EVERY: Duration = Duration::from_secs(30);

/// The status's `per_hour_at_most`: a ceiling from the settings, not a
/// rate: `backfill_per_step` every [`EVERY`], never more than
/// `backfill_per_day`. A step's readings run one after another, so a step
/// of many coins takes longer than [`EVERY`] (the next waits for it) and
/// fewer are read.
pub fn per_hour_at_most(per_step: i64, per_day: i64) -> i64 {
    (per_step * (3600 / EVERY.as_secs() as i64)).min(per_day.max(0))
}

/// The look-back's state in the community feature: one step at a time, and
/// how often a migration's transaction couldn't be read.
#[derive(Default)]
pub struct State {
    pub(crate) busy: tokio::sync::Mutex<()>,
    pub(crate) retries: Mutex<HashMap<String, u32>>,
    /// After a coin's model call found no room, readings wait until then
    /// (a coin's fetches come before its call, so they aren't repeated
    /// every step).
    pub(crate) read_wait: Mutex<Option<DateTime<Utc>>>,
}

/// The start of the reader's own window at `now`: the look-back reads only
/// what started before it.
pub fn reader_window(now: DateTime<Utc>) -> DateTime<Utc> {
    now - Span::days(distill::WINDOW_DAYS)
}

/// The day a coin was looked back on, in words ("Dec 20").
pub fn day_words(at: DateTime<Utc>) -> String {
    at.format("%b %-d").to_string()
}

/// The brain's hook (from `narratives::start`): a step every [`EVERY`]
/// while a look-back runs; nothing while none does.
pub fn start(svc: &Service, c: &std::sync::Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(70)).await;
        let mut tick = tokio::time::interval(EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(e) = step(&svc, &c).await {
                tracing::warn!(error = %format!("{e:#}"), "narratives look-back: a step failed");
            }
        }
    });
}

/// What one step did.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Stepped {
    pub ran: bool,
    pub graduates: usize,
    pub mints: usize,
    pub later: usize,
    pub read: usize,
    pub lists: usize,
    pub series: usize,
    pub finished: bool,
    /// Why parts of it waited (plain words).
    pub waiting: Vec<String>,
}

/// One step of the running look-back (nothing when none runs): the chain's
/// page-back, names, later reads, readings, culture, each within its
/// allowance; finished when nothing is left to do.
pub async fn step(svc: &Service, c: &Community) -> anyhow::Result<Stepped> {
    let mut out = Stepped::default();
    let Ok(_one) = c.narratives.backfill.busy.try_lock() else {
        return Ok(out);
    };
    let pg = &svc.store.pg;
    let Some(run) = store::latest_run(pg).await? else {
        return Ok(out);
    };
    if run.state != "running" {
        return Ok(out);
    }
    out.ran = true;
    let now = c.now();
    let bcfg = BCfg::load(svc).await?;
    // The chain is paged back only as far as the model budget can read:
    // graduates found and not read yet stay fewer than what is left to read.
    let n = store::counts(pg, reader_window(now)).await?;
    let spent = store::spent_since(pg, run.started_at).await?;
    let left_usd = (bcfg.usd - spent).max(0.0);
    let can_read = readable(left_usd, per_coin(svc, now).await?);
    let page_more =
        can_read > 0 && n.stored_unread + n.chain_unread < can_read + chain::PER_BATCH as i64;
    if !run.chain_done && !page_more {
        out.waiting.push(
            "the chain's page-back waits: it has found as many graduates as the model budget can read (raise community.narratives.backfill_usd to go further back)"
                .into(),
        );
    }
    let chain_left;
    match c.check.extras() {
        None => {
            chain_left = !run.chain_done && page_more;
            if chain_left {
                out.waiting.push("Solana isn't being read here".into());
            }
        }
        Some(r) => {
            let reads = chain::Reads::new(svc, r, bcfg.chain_per_day, now);
            let ch = chain::step(svc, c, &reads, &run, page_more).await?;
            out.graduates = ch.graduates;
            out.mints = ch.mints;
            out.later = ch.later;
            chain_left = ch.left;
            out.waiting.extend(ch.waiting);
        }
    }
    let rd = read::step(svc, c, &bcfg, &run, now).await?;
    out.read = rd.read;
    out.waiting.extend(rd.waiting.clone());
    // The followed tags' series wait for every coin the look-back will read.
    let cu = culture::step(svc, c, &run, rd.left || chain_left, now).await?;
    out.lists = cu.lists;
    out.series = cu.series;
    out.waiting.extend(cu.waiting.clone());
    let note = (!out.waiting.is_empty()).then(|| out.waiting.join("; "));
    store::set_note(pg, run.id, note.as_deref()).await?;
    // Nothing left it can do: every coin read (or waiting for no one), or
    // the budget can read no more (coins due it can't read, or graduates
    // the page-back can't go on to), said as it ends.
    if !chain_left && !rd.left && !cu.left {
        let at_budget = rd.over_budget || (!run.chain_done && can_read <= 0);
        // What it spent by now: this step's readings may have used the rest.
        let why = if at_budget {
            let spent = store::spent_since(pg, run.started_at).await?;
            Some(ended_at_budget(spent, bcfg.usd))
        } else {
            None
        };
        store::finish_run(pg, run.id, now, why.as_deref()).await?;
        out.finished = true;
        tracing::info!(run = run.id, at_budget, "narratives look-back finished");
    }
    Ok(out)
}

/// Why a run ended with coins left: its model budget.
pub fn ended_at_budget(spent: f64, usd: f64) -> String {
    format!(
        "It stopped at its model budget (${spent:.2} of ${usd:.2} used) with coins left unread; raise community.narratives.backfill_usd and start it again to read them."
    )
}

/// Coins the look-back's model budget can still read with `left_usd` left,
/// at about `per_coin` each: each reading starts only while what's left
/// holds its most ([`super::model::reading_worst`], as `model::reserve`
/// requires), so the last of it is never read with.
pub fn readable(left_usd: f64, per_coin: f64) -> i64 {
    let worst = super::model::reading_worst();
    if !left_usd.is_finite() || per_coin <= 0.0 || left_usd < worst {
        return 0;
    }
    ((left_usd - worst) / per_coin).floor() as i64 + 1
}

/// What a coin's reading costs, about: the readings' average over the last
/// 7 days (at least 20 of them), else [`assumed_coin_usd`].
pub async fn per_coin(svc: &Service, now: DateTime<Utc>) -> anyhow::Result<f64> {
    let (calls, avg, _) = store::coin_cost(&svc.store.pg, now - Span::days(7)).await?;
    Ok(if calls >= 20 && avg > 0.0 {
        avg
    } else {
        assumed_coin_usd()
    })
}

/// Tokens a coin's reading takes, about, when too few were made to measure:
/// the instructions, the tags offered, the coin's text and its picture in;
/// the JSON answer out.
pub const ASSUMED_TOKENS_IN: f64 = 5_000.0;
pub const ASSUMED_TOKENS_OUT: f64 = 200.0;

/// A coin's reading at the reading model's price ([`ASSUMED_TOKENS_IN`] and
/// [`ASSUMED_TOKENS_OUT`]).
pub fn assumed_coin_usd() -> f64 {
    let p = super::model::price();
    (ASSUMED_TOKENS_IN * p.input + ASSUMED_TOKENS_OUT * p.output) / 1e6
}

/// Why the owner's request was refused, in plain words.
pub type Refused = String;

/// Starts a look-back over `days` before the oldest stored graduation (or
/// resumes a stopped one, or extends a finished one to more days).
pub async fn start_run(
    svc: &Service,
    c: &Community,
    days: i64,
    by: &str,
) -> anyhow::Result<Result<Run, Refused>> {
    if !(1..=MAX_DAYS).contains(&days) {
        return Ok(Err(format!("days: 1 to {MAX_DAYS}")));
    }
    let pg = &svc.store.pg;
    let now = c.now();
    let bcfg = BCfg::load(svc).await?;
    if let Some(r) = store::latest_run(pg).await? {
        if r.state == "running" {
            return Ok(Err(format!(
                "A look-back is already running (over {} days); stop it first to change it.",
                r.days
            )));
        }
        // The same anchor: resume or extend it.
        let anchor = store::anchor(pg).await?;
        if anchor.as_ref().map(|a| &a.0) == r.anchor_sig.as_ref() || anchor.is_none() {
            return Ok(match store::resume_run(pg, r.id, days as i32, now).await? {
                Some(r) => Ok(r),
                None => Err("A look-back is already running.".into()),
            });
        }
    }
    let (anchor_sig, anchor_at) = match store::anchor(pg).await? {
        Some((s, at)) => (Some(s), at),
        None => (None, now),
    };
    let r = store::start_run(
        pg,
        &store::NewRun {
            days: days as i32,
            anchor_sig,
            anchor_at,
            window_from: anchor_at - Span::days(days),
            budget_usd: bcfg.usd,
            started_at: now,
            started_by: by.to_string(),
        },
    )
    .await?;
    Ok(r.ok_or_else(|| "A look-back is already running.".to_string()))
}

/// Stops the running look-back (its progress stays; start resumes it).
pub async fn stop_run(svc: &Service, c: &Community) -> anyhow::Result<Option<Run>> {
    store::stop_run(&svc.store.pg, c.now()).await
}

/// The look-back's status (`mb-backfill/1`).
pub async fn status(svc: &Service, c: &Community) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let now = c.now();
    let bcfg = BCfg::load(svc).await?;
    let run = store::latest_run(pg).await?;
    let n = store::counts(pg, reader_window(now)).await?;
    let today = super::day_start(now);
    let chain_today =
        mb_store::community_narratives::outside_count(pg, now.date_naive(), chain::CHAIN_KIND)
            .await?;
    let fetch_today =
        mb_store::community_narratives::outside_count(pg, now.date_naive(), FETCH_KIND).await?;
    let read_today = store::read_since(pg, today).await?;
    let spent = match &run {
        Some(r) => store::spent_since(pg, r.started_at).await?,
        None => 0.0,
    };
    let cap = c.check.extras().map(|r| r.cap);
    let room = match c.check.extras() {
        Some(r) => Some(
            chain::Reads::new(svc, r, bcfg.chain_per_day, now)
                .limits()
                .await?,
        ),
        None => None,
    };
    let lists = match &run {
        Some(r) => Some(culture::list_progress(svc, r, now).await?),
        None => None,
    };
    Ok(json!({
        "format": "mb-backfill/1",
        "at": now.timestamp_millis(),
        "run": run.as_ref().map(|r| json!({
            "id": r.id, "state": r.state, "days": r.days,
            "anchor_at": r.anchor_at.timestamp_millis(),
            "window_from": r.window_from.timestamp_millis(),
            "started_at": r.started_at.timestamp_millis(), "started_by": r.started_by,
            "stopped_at": r.stopped_at.map(|t| t.timestamp_millis()),
            "finished_at": r.finished_at.map(|t| t.timestamp_millis()),
            "waiting": r.note,
        })),
        "chain": run.as_ref().map(|r| json!({
            "done": r.chain_done,
            "reached": r.chain_cursor_at.map(|t| t.timestamp_millis()),
            "signatures": r.signatures, "transactions": r.transactions, "unreadable": r.unreadable,
            "graduates_found": n.chain_found, "names_read": n.chain_mints_read,
            "credits_today": chain_today, "allowance": bcfg.chain_per_day,
            "room_today": room.map(|l| l.room()),
            "others_projected_today": room.and_then(|l| l.others_projected),
            "stops_at_day_total": cap.map(|c| (c as f64 * chain::CEILING).floor() as i64),
        })),
        "later": {
            "read": n.later_read, "alive": n.later_alive, "dying": n.later_dying, "dead": n.later_dead,
        },
        "reading": {
            "stored": {"read": n.stored_read, "left": n.stored_unread},
            "chain": {"read": n.chain_read, "left": n.chain_unread},
            "today": read_today, "per_day": bcfg.per_day, "per_step": bcfg.per_step,
            "per_hour_at_most": per_hour_at_most(bcfg.per_step, bcfg.per_day),
            "fetches_today": fetch_today, "fetches_per_day": bcfg.fetches_per_day,
            "spent_usd": (spent * 10_000.0).round() / 10_000.0,
            "budget_usd": bcfg.usd,
        },
        "culture": lists,
        "substance": {"on": bcfg.substance, "checked": n.substance_checked,
                      "claim_software": n.substance_claims},
        "words": words(run.as_ref(), &n),
    }))
}

/// The status in one plain line.
fn words(run: Option<&Run>, n: &store::Counts) -> String {
    match run {
        None => "No look-back has been started.".into(),
        Some(r) => {
            let state = match r.state.as_str() {
                "running" => "running",
                "stopped" => "stopped (start resumes it)",
                _ if r.note.is_some() => {
                    "stopped at its model budget; raise community.narratives.backfill_usd and start it again to read the rest"
                }
                _ => "finished",
            };
            format!(
                "Look-back over {} days before {} ({state}): {} coins read from stored graduations, {} graduates found on chain and {} of them read.",
                r.days,
                day_words(r.anchor_at),
                n.stored_read,
                n.chain_found,
                n.chain_read
            )
        }
    }
}

/// What the look-back would read and cost for `days` (`mb-backfill-plan/1`),
/// from stored numbers; nothing is read or written.
pub async fn plan(svc: &Service, c: &Community, days: i64) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let now = c.now();
    let days = days.clamp(1, MAX_DAYS);
    let bcfg = BCfg::load(svc).await?;
    let cfg = Cfg::load(svc).await?;
    let n = store::counts(pg, reader_window(now)).await?;
    let (stored, first, last) = store::stored_rate(pg).await?;
    let anchor = store::anchor(pg).await?;
    let anchor_at = anchor.as_ref().map(|a| a.1).unwrap_or(now);
    let from = anchor_at - Span::days(days);
    // Graduations a day: from what was stored (over at least a day), else
    // the rate pump.fun has had lately.
    let span_days = match (first, last) {
        (Some(a), Some(b)) => (b - a).num_seconds() as f64 / 86_400.0,
        _ => 0.0,
    };
    let (rate, rate_from) = if stored >= 100 && span_days >= 1.0 {
        (stored as f64 / span_days, "the graduations stored so far")
    } else {
        (
            ASSUMED_PER_DAY,
            "an assumed 700 a day (too few stored to measure)",
        )
    };
    let rate = rate.round();
    let est_found = (rate * days as f64).round() as i64;
    // Graduates on chain not found yet (a run part way found some already).
    let est_more = (est_found - n.chain_found).max(0);
    let run = store::latest_run(pg).await?;
    let per_graduation = match &run {
        Some(r) if r.transactions >= 200 && n.chain_found > 0 => {
            r.transactions as f64 / n.chain_found as f64
        }
        _ => chain::SIGS_PER_GRADUATION,
    };
    // The model: the reader's own cost per coin lately, else an assumption.
    let (calls, avg, claims) = store::coin_cost(pg, now - Span::days(7)).await?;
    let (per_coin, cost_from) = if calls >= 20 && avg > 0.0 {
        (
            avg,
            "the readings' average over the last 7 days".to_string(),
        )
    } else {
        (
            assumed_coin_usd(),
            format!(
                "assumed: about {ASSUMED_TOKENS_IN} tokens in and {ASSUMED_TOKENS_OUT} out at the reading model's price (too few readings to measure)"
            ),
        )
    };
    let spent = match &run {
        Some(r) => store::spent_since(pg, r.started_at).await?,
        None => 0.0,
    };
    let coins = n.stored_unread + n.chain_unread + est_more;
    let cost = coins as f64 * per_coin;
    let affordable = readable((bcfg.usd - spent).max(0.0), per_coin);
    let will_read = coins.min(affordable);
    // The page-back goes only as far back as the budget reads (newest
    // first): the stored graduates and those already found come first.
    let to_page = (will_read - n.stored_unread - n.chain_unread).clamp(0, est_more);
    let chain = chain::estimate(n.chain_found + to_page, n.chain_found, per_graduation);
    let whole = chain::estimate(est_found, n.chain_found, per_graduation);
    let days_covered = if rate > 0.0 {
        ((n.chain_found + to_page) as f64 / rate * 10.0).round() / 10.0
    } else {
        0.0
    };
    // Credits a day: the allowance, at most what a day can spare at the
    // other reads' pace so far today.
    let cap = c.check.extras().map(|r| r.cap);
    let today = match cap {
        Some(cap) => {
            let own = mb_store::community_narratives::outside_count(
                pg,
                now.date_naive(),
                chain::CHAIN_KIND,
            )
            .await?;
            let total = mb_store::community::chain_spent(pg, now.date_naive()).await?;
            Some(chain::Limits::of(
                cap,
                bcfg.chain_per_day,
                0,
                (total - own).max(0),
                chain::day_fraction(now),
            ))
        }
        None => None,
    };
    let per_day_credits = match &today {
        // In the day's first hour the pace isn't known yet: the allowance.
        Some(l) if l.others_projected.is_none() => l.own.max(0),
        Some(l) => l.own.min(l.spare).max(0),
        None => bcfg.chain_per_day,
    };
    let days_for = |credits: i64| {
        if per_day_credits > 0 {
            (credits as f64 / per_day_credits as f64).ceil() as i64
        } else {
            0
        }
    };
    let chain_days = days_for(chain.total);
    let read_days = if bcfg.per_day > 0 {
        (will_read as f64 / bcfg.per_day as f64).ceil() as i64
    } else {
        0
    };
    let fetches = will_read * FETCHES_PER_COIN;
    let list_days = culture::days_to_read(svc, from, now).await?;
    let culture_cfg = crate::community::culture::Cfg::load(svc).await?;
    let series = culture_cfg.tracked_tags.max(0) * 2;
    let r2 = |x: f64| (x * 100.0).round() / 100.0;
    Ok(json!({
        "format": "mb-backfill-plan/1",
        "at": now.timestamp_millis(),
        "days": days,
        "window": {"from": from.timestamp_millis(), "to": anchor_at.timestamp_millis(),
                   "anchor": if anchor.is_some() { "the oldest stored graduation" } else { "now (no graduation stored yet)" }},
        "stored": {"graduations": stored, "older_than_reader": n.stored_unread + n.stored_read,
                   "to_read": n.stored_unread},
        "chain": {
            "graduations_a_day": rate, "rate_from": rate_from,
            "transactions_a_graduation": r2(per_graduation),
            "graduates_estimated": est_found, "found_so_far": n.chain_found,
            "graduates_to_find": to_page, "days_covered": days_covered,
            "reads": chain.json(),
            "credits": chain.total,
            "days": chain_days,
            "whole_window": {"credits": whole.total, "days": days_for(whole.total)},
            "credits_a_day": per_day_credits,
            "others_projected_today": today.and_then(|l| l.others_projected),
            "allowance": bcfg.chain_per_day,
            "stops_at_day_total": cap.map(|c| (c as f64 * chain::CEILING).floor() as i64),
            "daily_cap": cap,
        },
        "model": {
            "coins": coins, "per_coin_usd": (per_coin * 100_000.0).round() / 100_000.0, "cost_from": cost_from,
            "cost_usd": r2(cost), "budget_usd": bcfg.usd, "spent_usd": r2(spent),
            "affordable_coins": affordable, "will_read": will_read, "per_day": bcfg.per_day,
            "days": read_days, "left_unread": (coins - will_read).max(0),
            "budget_for_all_usd": r2(spent + cost),
            "reader": {"per_day": cfg.per_day, "daily_usd": cfg.daily_usd},
        },
        "fetches": {"estimated": fetches, "per_day": bcfg.fetches_per_day},
        "culture": {"wikipedia_lists": list_days, "series_reads": series},
        "substance": {"on": bcfg.substance,
                      "claims_estimated": (will_read as f64 * claims).round() as i64},
        "words": plan_words(days, coins, will_read, cost, bcfg.usd, chain.total, chain_days, days_covered),
        "writes": false,
    }))
}

/// Graduations a day assumed when too few are stored to measure.
pub const ASSUMED_PER_DAY: f64 = 700.0;
/// Fetches a coin takes, about (its metadata and picture).
pub const FETCHES_PER_COIN: i64 = 2;

#[allow(clippy::too_many_arguments)]
fn plan_words(
    days: i64,
    coins: i64,
    will_read: i64,
    cost: f64,
    budget: f64,
    credits: i64,
    chain_days: i64,
    days_covered: f64,
) -> String {
    let mut s = format!(
        "Looking back {days} days: about {coins} coins, about ${cost:.2} of model time to read them all; the ${budget:.2} budget reads about {will_read}"
    );
    if will_read < coins {
        s.push_str(&format!(
            " (the newest first; {} left unread, and the chain is paged back only about {days_covered} days)",
            coins - will_read
        ));
    }
    s.push_str(&format!(
        ". About {credits} Solana credits for the chain's history, over about {chain_days} {}.",
        if chain_days == 1 { "day" } else { "days" }
    ));
    s
}

/// The look-back's share of the substance check (its pass's hook): coins
/// the look-back read with no check yet, while `backfill_substance` is on;
/// only those older than the check's own window (`window_days`), which
/// covers the rest.
pub async fn substance_due(
    svc: &Service,
    exclude: &[String],
    max_checks: i32,
    limit: i64,
    now: DateTime<Utc>,
) -> anyhow::Result<Vec<mb_store::community_substance::ToCheck>> {
    if limit <= 0 || !BCfg::load(svc).await?.substance {
        return Ok(vec![]);
    }
    let window = crate::community::substance::Cfg::load(svc)
        .await?
        .window_days;
    let before = now - Span::days(window.max(1));
    store::substance_due(&svc.store.pg, before, now, exclude, max_checks, limit).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hourly_ceiling_never_passes_the_days() {
        assert_eq!(per_hour_at_most(1, 1500), 120);
        // The defaults: 30 a step would be 3,600 an hour, but 1,500 a day.
        assert_eq!(per_hour_at_most(30, 1500), 1500);
        assert_eq!(per_hour_at_most(100, 50_000), 12_000);
        assert_eq!(per_hour_at_most(30, 0), 0, "0 a day: paused");
    }

    #[test]
    fn settings_have_their_defaults_and_checks() {
        let b = BCfg::from_settings(&Settings::defaults());
        assert_eq!(
            b,
            BCfg {
                usd: 8.0,
                per_day: 1500,
                per_step: 30,
                fetches_per_day: 4000,
                chain_per_day: 5000,
                substance: true,
            }
        );
        let v = |k: &str, x: Value| {
            crate::settings::validate(&format!("community.narratives.backfill_{k}"), &x)
        };
        assert!(v("usd", json!(-1)).is_err());
        assert!(v("usd", json!(500)).is_err());
        assert!(v("usd", json!(20)).is_ok());
        assert!(v("per_day", json!(100_000)).is_err());
        assert!(v("per_step", json!(0)).is_err());
        assert!(v("per_step", json!(101)).is_err());
        assert!(v("per_step", json!(100)).is_ok());
        assert!(v("per_step", json!(1)).is_ok());
        // A stored value is validated before it is read; out of range reads as the nearest allowed.
        let st = Settings::defaults().with("community.narratives.backfill_per_step", json!(500));
        assert_eq!(BCfg::from_settings(&st).per_step, read::MAX_PER_STEP);
        assert!(v("chain_per_day", json!(-5)).is_err());
        assert!(v("substance", json!("yes")).is_err());
        assert!(v("substance", json!(false)).is_ok());
    }

    #[test]
    fn lanes_count_apart() {
        let b = Lane::Backfill { since: Utc::now() };
        assert_eq!(Lane::Live.fetch_kind(), distill::FETCH_KIND);
        assert_eq!(b.fetch_kind(), FETCH_KIND);
        assert_ne!(Lane::Live.fetch_kind(), b.fetch_kind());
        assert_eq!(Lane::Live.call_kind(), "distill");
        assert_eq!(b.call_kind(), "backfill");
        assert_eq!(Lane::default(), Lane::Live);
    }

    #[test]
    fn the_budget_reads_while_it_holds_a_readings_most() {
        let worst = super::super::model::reading_worst();
        // Haiku 5.5's price, 32 KB of text and a 600-token reply.
        assert!((worst - 0.0045505).abs() < 1e-12, "{worst}");
        assert_eq!(readable(0.0, 0.0006), 0);
        // More than a coin's usual cost, less than its most: none.
        assert_eq!(readable(0.002, 0.0006), 0);
        assert_eq!(readable(worst, 0.0006), 1);
        assert_eq!(readable(worst + 0.0007, 0.0006), 2);
        assert_eq!(readable(8.0, 0.0006), 13_326);
        assert_eq!(readable(8.0, 0.0), 0);
    }

    #[test]
    fn a_reading_is_assumed_at_the_models_price() {
        // Haiku 5.5: $0.10 in, $0.50 out per million tokens.
        assert!((assumed_coin_usd() - 0.0006).abs() < 1e-12);
    }

    #[test]
    fn days_read_plainly() {
        let at = chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 12, 20, 9, 0, 0).unwrap();
        assert_eq!(day_words(at), "Dec 20");
        let w = plan_words(14, 11_000, 2_000, 44.0, 8.0, 10_100, 3, 2.9);
        assert!(
            w.contains("about 11000 coins") && w.contains("9000 left unread"),
            "{w}"
        );
        assert!(w.contains("about 2.9 days"), "{w}");
        assert!(w.contains("3 days"), "{w}");
    }
}
