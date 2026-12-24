//! The look-back's readings: stored graduates older than the reader's
//! window, then the graduates found on chain, newest first, each read by the
//! narratives' own reader (`distill::read_coin`: the same fetches through the
//! allow-listed fetcher, the same fence, schema and checks, the same tags)
//! in the look-back's lane ([`Lane::Backfill`]):
//!
//! - the run's model budget (`community.narratives.backfill_usd`, what the
//!   look-back spent since the run began), never the reader's daily one; a
//!   reading starts only while what's left holds its most (as
//!   `model::reserve` holds it), and once it doesn't, reading stops for the
//!   run (coins left [`ReadStep::over_budget`]);
//! - a coin whose reading failed is tried again an hour later (a few
//!   times): the run waits for it ([`ReadStep::left`]);
//! - at most `backfill_per_day` readings a UTC day and `backfill_per_step`
//!   a step (default [`DEFAULT_PER_STEP`], at most [`MAX_PER_STEP`]; a step
//!   every [`super::EVERY`]);
//! - its own fetch count (`backfill_fetches_per_day`);
//! - only while the reader has nothing of its own to read (or has reached
//!   its day's cap or budget), and while the chat's day has spent less than
//!   [`super::CHAT_SHARE`] of `chat.daily_usd`: both checked again before
//!   every coin of a step ([`gate`]), so a step of many coins stops as
//!   soon as live coins come in or the chat's day reaches half;
//! - new cultural tags only while fewer than half of the day's
//!   (`community.narratives.new_tags_per_day`) are made, so live coins keep
//!   the rest.
//!
//! Before a coin is read, its participation is set from stored data only:
//! the creator its graduation recorded (`community_coin_creators` for a
//! stored graduate, PumpSwap's event for one found on chain), its funder not
//! looked for, its buyers "not counted" with why. So the participation pass
//! makes no chain reads for these coins.

use chrono::{DateTime, Utc};
use mb_store::community_backfill::{self as store, Run};
use mb_store::community_narratives as nstore;

use super::{BCfg, CHAT_SHARE, Lane, day_words, reader_window};
use crate::Service;
use crate::community::narratives::{Cfg, day_start, distill, model};
use crate::community::spend::Budget;
use crate::community::{Community, kept_out_pools_for};

/// Coins read per step by default (`community.narratives.backfill_per_step`).
pub const DEFAULT_PER_STEP: i64 = 30;
/// The most that setting allows.
pub const MAX_PER_STEP: i64 = 100;

/// Readings this step may make: what is left of the day's
/// (`backfill_per_day`), at most the step's (`backfill_per_step`).
pub fn step_room(per_day: i64, read_today: i64, per_step: i64) -> i64 {
    (per_day - read_today).clamp(0, per_step.clamp(1, MAX_PER_STEP))
}
/// How long readings wait after a coin's model call found no room.
pub const WAIT_MIN: i64 = 30;

/// What the reading part did in a step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReadStep {
    pub read: usize,
    /// Whether coins are left that the budget can still read: now, after a
    /// wait (the reader, the day's readings, the chat's day, a chain read),
    /// or once a failed reading's hour has passed.
    pub left: bool,
    /// Coins are left that the look-back's model budget can't read: reading
    /// is over for the run (raising the budget and starting it again reads
    /// on).
    pub over_budget: bool,
    pub waiting: Vec<String>,
}

/// Whether a reading can start with `spent` of the budget `usd` used: what
/// is left holds a reading's most ([`model::reading_worst`]), which
/// `model::reserve` requires.
pub fn room_for_one(spent: f64, usd: f64) -> bool {
    usd.is_finite() && spent + model::reading_worst() <= usd
}

/// The words for a budget that can't read another coin.
pub fn budget_used(spent: f64, usd: f64) -> String {
    format!(
        "the look-back's model budget is used (${spent:.2} of ${usd:.2}); raise community.narratives.backfill_usd to read more"
    )
}

/// The settings a look-back reading runs with: the reader's, in the
/// look-back's lane, with its budget, fetch count, chain allowance (a
/// classic coin's Metaplex read counts against `backfill_chain_per_day`,
/// under the look-back's ceiling, never the reader's buyer reads) and half
/// the new tags.
pub fn lane_cfg(live: &Cfg, bcfg: &BCfg, run: &Run) -> Cfg {
    Cfg {
        lane: Lane::Backfill {
            since: run.started_at,
        },
        daily_usd: bcfg.usd,
        fetches_per_day: bcfg.fetches_per_day,
        buyer_reads_per_day: bcfg.chain_per_day,
        new_tags_per_day: live.new_tags_per_day / 2,
        ..live.clone()
    }
}

/// The participation note of a coin the look-back read.
pub fn buyers_note(kind: &str, at: DateTime<Utc>) -> String {
    match kind {
        "chain" => format!(
            "buyers not counted: the brain wasn't watching when this coin graduated; it looked back on {}",
            day_words(at)
        ),
        _ => format!(
            "buyers not counted: the brain read this coin later (looked back on {}), after the hours its first buyers are counted in",
            day_words(at)
        ),
    }
}

/// Why the reader comes first now (`None`: it has nothing it can read).
async fn reader_busy(
    svc: &Service,
    live: &Cfg,
    ours: &[String],
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let pg = &svc.store.pg;
    if live.per_day <= 0 {
        return Ok(false);
    }
    if nstore::read_since(pg, day_start(now)).await? >= live.per_day {
        return Ok(false);
    }
    if Lane::Live.spent(pg, now).await? + 0.01 >= live.daily_usd {
        return Ok(false);
    }
    Ok(
        !nstore::to_read(pg, reader_window(now), now, ours, distill::MAX_ATTEMPTS, 1)
            .await?
            .is_empty(),
    )
}

/// Why the look-back waits for its reader.
pub const READER_FIRST: &str = "the reader has new coins of its own to read first";
/// Why the look-back waits for the chat's day.
pub const CHAT_HALF: &str =
    "the chat's model budget for today is half used; the look-back waits for 00:00 UTC";

/// Why the next coin of a step waits (`None`: it may be read): the reader
/// has coins of its own, or the chat's day is half spent. Asked before
/// every coin, not once a step: a step may read up to [`MAX_PER_STEP`]
/// coins one after another, minutes in all, and its own readings count on
/// the chat's day.
async fn gate(
    svc: &Service,
    c: &Community,
    live: &Cfg,
    ours: &[String],
    now: DateTime<Utc>,
) -> anyhow::Result<Option<&'static str>> {
    if reader_busy(svc, live, ours, now).await? {
        return Ok(Some(READER_FIRST));
    }
    if !chat_room(svc, c).await? {
        return Ok(Some(CHAT_HALF));
    }
    Ok(None)
}

/// Whether the chat's day has room for the look-back.
async fn chat_room(svc: &Service, c: &Community) -> anyhow::Result<bool> {
    let pg = &svc.store.pg;
    let cap = crate::settings::load(pg)
        .await
        .map_err(|e| anyhow::anyhow!("{e:?}"))?
        .f64("chat.daily_usd");
    let spent = mb_store::chat::spent_today(pg).await? + c.spend.held(Budget::Chat);
    Ok(spent < CHAT_SHARE * cap)
}

/// One step of readings (see the module doc).
pub async fn step(
    svc: &Service,
    c: &Community,
    bcfg: &BCfg,
    run: &Run,
    now: DateTime<Utc>,
) -> anyhow::Result<ReadStep> {
    let pg = &svc.store.pg;
    let mut out = ReadStep::default();
    let ours: Vec<String> = kept_out_pools_for(pg, Some(&c.cfg.mint))
        .await?
        .into_iter()
        .collect();
    let any_due = !store::to_read(pg, reader_window(now), now, &ours, distill::MAX_ATTEMPTS, 1)
        .await?
        .is_empty();
    let (retrying, next_try) =
        store::retrying(pg, reader_window(now), now, &ours, distill::MAX_ATTEMPTS).await?;
    // The budget: nothing more once what's left can't hold a reading's most
    // (`model::reserve` would refuse every coin): reading is over.
    let spent = store::spent_since(pg, run.started_at).await?;
    if !room_for_one(spent, bcfg.usd) {
        if any_due || retrying > 0 {
            out.over_budget = true;
            out.waiting.push(budget_used(spent, bcfg.usd));
        }
        return Ok(out);
    }
    if !any_due {
        // Coins whose reading failed wait out their hour: the run waits too.
        if retrying > 0 {
            out.left = true;
            out.waiting.push(format!(
                "{retrying} {} tried again an hour after {} failed{}",
                if retrying == 1 {
                    "coin is"
                } else {
                    "coins are"
                },
                if retrying == 1 {
                    "its reading"
                } else {
                    "their readings"
                },
                next_try
                    .map(|t| format!(", the next at {} UTC", t.format("%H:%M")))
                    .unwrap_or_default()
            ));
        }
        return Ok(out);
    }
    out.left = true;
    if bcfg.per_day <= 0 {
        out.waiting
            .push("reading is turned off (community.narratives.backfill_per_day is 0)".into());
        return Ok(out);
    }
    if !svc.chat.configured() {
        out.waiting.push("no model key".into());
        return Ok(out);
    }
    let wait = *c
        .narratives
        .backfill
        .read_wait
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(t) = wait.filter(|t| *t > now) {
        out.waiting.push(format!(
            "the model budget (the look-back's or the chat's) had no room for the next coin; it tries again at {} UTC",
            t.format("%H:%M")
        ));
        return Ok(out);
    }
    let today = store::read_since(pg, day_start(now)).await?;
    let room = step_room(bcfg.per_day, today, bcfg.per_step);
    if room == 0 {
        out.waiting
            .push("today's look-back readings are done; more after 00:00 UTC".into());
        return Ok(out);
    }
    let live = Cfg::load(svc).await?;
    let cfg = lane_cfg(&live, bcfg, run);
    let due = store::to_read(
        pg,
        reader_window(now),
        now,
        &ours,
        distill::MAX_ATTEMPTS,
        room,
    )
    .await?;
    for x in &due {
        if x.mint == c.cfg.mint {
            continue;
        }
        // Before every coin: the reader's own coins first, and the chat's
        // day under half (the step stops; the next step asks again).
        if let Some(why) = gate(svc, c, &live, &ours, now).await? {
            out.waiting.push(why.into());
            break;
        }
        let kind = if x.source == "backfill" {
            "chain"
        } else {
            "stored"
        };
        let creator = match kind {
            "chain" => store::graduate(pg, &x.mint).await?.and_then(|g| g.creator),
            _ => store::stored_creator(pg, &x.mint).await?,
        };
        store::participation_from_stored(
            pg,
            &x.mint,
            &x.pool,
            creator.as_deref(),
            &buyers_note(kind, now),
        )
        .await?;
        match distill::read_coin(svc, c, &cfg, x, now).await? {
            distill::Step::Read => {}
            distill::Step::Stop => {
                // The look-back's own budget used up within this step:
                // reading is over, not waiting.
                let spent = store::spent_since(pg, run.started_at).await?;
                if !room_for_one(spent, bcfg.usd) {
                    out.left = false;
                    out.over_budget = true;
                    out.waiting.push(budget_used(spent, bcfg.usd));
                    break;
                }
                let until = now + chrono::Duration::minutes(WAIT_MIN);
                *c.narratives
                    .backfill
                    .read_wait
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some(until);
                out.waiting.push(format!(
                    "the model budget (the look-back's or the chat's) had no room for the next coin; it tries again at {} UTC",
                    until.format("%H:%M")
                ));
                break;
            }
            // A chain read it needs can't be made now: nothing stored, the
            // coin is read in a later step.
            distill::Step::Later => {
                let why = "some coins wait for room in the look-back's chain reads".to_string();
                if !out.waiting.contains(&why) {
                    out.waiting.push(why);
                }
                continue;
            }
        }
        // Only a reading that was made counts as read: one that failed is
        // tried again later, one with nothing to read is skipped.
        if nstore::coin(pg, &x.mint)
            .await?
            .is_some_and(|n| n.state == "done")
        {
            store::mark_read(pg, &x.mint, kind, run.id, now).await?;
            out.read += 1;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn a_step_reads_its_setting_inside_the_days() {
        assert_eq!(step_room(1500, 0, 30), 30);
        assert_eq!(step_room(1500, 0, 100), 100);
        assert_eq!(step_room(1500, 1490, 30), 10, "the day's cap first");
        assert_eq!(step_room(1500, 1500, 30), 0);
        assert_eq!(step_room(1500, 1600, 30), 0, "never negative");
        assert_eq!(step_room(0, 0, 30), 0, "0 a day pauses it");
        assert_eq!(step_room(1500, 0, 1000), MAX_PER_STEP);
        assert_eq!(step_room(1500, 0, 0), 1);
        let d = crate::settings::Settings::defaults();
        assert_eq!(BCfg::from_settings(&d).per_step, DEFAULT_PER_STEP);
    }

    #[test]
    fn notes_say_the_coin_was_read_later() {
        let at = Utc.with_ymd_and_hms(2026, 12, 20, 9, 0, 0).unwrap();
        assert_eq!(
            buyers_note("chain", at),
            "buyers not counted: the brain wasn't watching when this coin graduated; it looked back on Dec 20"
        );
        assert!(buyers_note("stored", at).contains("looked back on Dec 20"));
    }

    #[test]
    fn the_lane_takes_its_own_budget_and_half_the_new_tags() {
        let live = Cfg::from_settings(&crate::settings::Settings::defaults());
        let bcfg = BCfg::from_settings(&crate::settings::Settings::defaults());
        let at = Utc.with_ymd_and_hms(2026, 12, 20, 9, 0, 0).unwrap();
        let run = Run {
            id: 1,
            days: 14,
            anchor_sig: None,
            anchor_at: at,
            window_from: at,
            state: "running".into(),
            budget_usd: 8.0,
            chain_cursor: None,
            chain_cursor_at: None,
            chain_done: false,
            signatures: 0,
            transactions: 0,
            unreadable: 0,
            note: None,
            started_at: at,
            started_by: "owner".into(),
            stopped_at: None,
            finished_at: None,
            updated_at: at,
        };
        let c = lane_cfg(&live, &bcfg, &run);
        assert_eq!(c.lane, Lane::Backfill { since: at });
        assert_eq!(c.daily_usd, 8.0);
        assert_eq!(c.fetches_per_day, 4000);
        assert_eq!(c.buyer_reads_per_day, bcfg.chain_per_day);
        assert_eq!(c.new_tags_per_day, 30);
        assert_eq!(c.per_day, live.per_day);
        assert_eq!(c.fetch_hosts, live.fetch_hosts);
    }
}
