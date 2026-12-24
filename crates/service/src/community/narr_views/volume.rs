//! Volume: GeckoTerminal's 24-hour pool volume, read through the brain's
//! CoinGecko client and its governor (nothing calls CoinGecko around it),
//! and how a window's volume is made from those reads.
//!
//! The reads ([`pass`]): every `volume_every_h` hours on the UTC clock
//! (00:00, 03:00, … at the default 3, so a read lands on every day's end),
//! the graduates of the last [`REACH_DAYS`] days still alive at their latest
//! look (pool SOL at least `volume_floor_sol`; a graduate under an hour old
//! with no look yet too), newest first, [`BATCH`] pools a `pools/multi` call
//! at backfill priority, inside `volume_calls_per_day` (each read gets an
//! equal part of the day's calls; counted in `community_outside_reads` as
//! [`KIND`]). Each pool's reading keeps its 24-hour volume in USD as
//! reported, the SOL price used to show it in SOL (the brain's own from
//! Jupiter's quotes, else CoinGecko's reference price, else the pool's own
//! quote price in the same answer) and the answer as evidence. Readings are
//! kept [`KEEP_DAYS`] days.
//!
//! The method ([`points`], [`window`], [`METHOD_WORDS`]):
//! - 24 hours: one point, now: each pool's 24-hour volume in the latest
//!   finished read started at or before it, no older than the read interval
//!   and an hour ([`latest_age`], whatever the interval); the 24 hours
//!   before: the same 24 hours earlier. The point is covered when there is
//!   such a read;
//! - N days (2 to 28): the end of each of the N whole UTC days before today
//!   (each day's own 24 hours), each pool's reading nearest it within the
//!   read interval, at most 6 hours ([`tolerance`]; every reading counts, a
//!   partial read's too); today so far isn't counted. The N days before:
//!   the N whole days before those. A day's end is covered when a finished
//!   read started within that tolerance of it.
//!
//! Volume compares with the window before only once every point of both
//! windows is covered ([`Coverage`]).

use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, NaiveDate, Timelike, Utc};
use mb_perceive::Priority;
use mb_perceive::coingecko::{FetchError, NETWORK, parse};
use mb_store::community_narr_views::{self as store, Reading};
use serde_json::{Value, json};

use super::Cfg;
use crate::Service;
use crate::community::Community;
use crate::community::narratives::day_start;

/// Graduates are read this long after graduating (the longest window).
pub const REACH_DAYS: i64 = 28;
/// Pools a `pools/multi` call asks for.
pub const BATCH: usize = 30;
/// Readings are kept this long (the 28-day window and the 28 days before).
pub const KEEP_DAYS: i64 = 60;
/// The day's calls, counted in `community_outside_reads`.
pub const KIND: &str = "narratives.volume";
/// How often the job looks whether a read is due.
pub const TICK: StdDuration = StdDuration::from_secs(60);
/// A read still marked running this long after it started was cut off
/// (a restart): it ends `failed`.
pub const STALE: Duration = Duration::hours(2);

/// The ledger and evidence label of the calls.
pub const ENDPOINT: &str = "/onchain/networks/{n}/pools/multi/{a}";

/// The read interval in force for the window method (a setting of 0, off,
/// still reads what was stored at the default's pace).
pub fn interval_h(every_h: i64) -> i64 {
    if every_h > 0 { every_h } else { 3 }
}

/// How far from a whole day's end a reading may be: the read interval, at
/// most 6 hours (so a day's end never takes the next day's reading).
pub fn tolerance(every_h: i64) -> Duration {
    Duration::hours(interval_h(every_h).clamp(1, 6))
}

/// Room past the read interval for a read still running, or one started
/// late (a restart).
pub const SLACK: Duration = Duration::hours(1);

/// How old the latest finished read may be at a 24-hour point: the read
/// interval and [`SLACK`], whatever the interval (3 to 24 hours).
pub fn latest_age(every_h: i64) -> Duration {
    Duration::hours(interval_h(every_h)) + SLACK
}

/// The clock slot `at` falls in: the latest UTC hour at or before it that
/// `every_h` divides.
pub fn slot(at: DateTime<Utc>, every_h: i64) -> DateTime<Utc> {
    let h = interval_h(every_h);
    let day = day_start(at);
    day + Duration::hours((at.hour() as i64 / h) * h)
}

/// A window's points and the window before's.
#[derive(Clone, Debug, PartialEq)]
pub struct Points {
    pub days: i64,
    pub now: Vec<DateTime<Utc>>,
    pub prev: Vec<DateTime<Utc>>,
    pub tol: Duration,
    /// The whole UTC days counted (N days), first and last; none for 24 hours.
    pub first_day: Option<NaiveDate>,
    pub last_day: Option<NaiveDate>,
}

/// The points of a `days` window to `at` and of the window before.
pub fn points(days: i64, at: DateTime<Utc>, every_h: i64) -> Points {
    let tol = tolerance(every_h);
    let days = days.clamp(1, 28);
    if days == 1 {
        return Points {
            days,
            now: vec![at],
            prev: vec![at - Duration::hours(24)],
            tol,
            first_day: None,
            last_day: None,
        };
    }
    let today = day_start(at);
    Points {
        days,
        now: (0..days).map(|k| today - Duration::days(k)).collect(),
        prev: (days..2 * days)
            .map(|k| today - Duration::days(k))
            .collect(),
        tol,
        first_day: Some((today - Duration::days(days)).date_naive()),
        last_day: Some((today - Duration::days(1)).date_naive()),
    }
}

/// The window's method in words.
pub fn method_words(p: &Points, every_h: i64) -> String {
    let h = interval_h(every_h);
    match (p.first_day, p.last_day) {
        (Some(a), Some(b)) => format!(
            "Volume over {} days: the {} whole UTC days before today ({} to {}), each day from each pool's 24-hour volume read nearest the day's end (read every {h} hours); today so far isn't counted.",
            p.days,
            p.days,
            a.format("%b %-d"),
            b.format("%b %-d"),
        ),
        _ => format!(
            "Volume over 24 hours: each pool's 24-hour volume in the brain's latest finished read (read every {h} hours); the 24 hours before: its latest finished read 24 hours earlier."
        ),
    }
}

/// The method in general (the OpenAPI document and the reads' status say it).
pub const METHOD_WORDS: &str = "A pool's daily volume is its 24-hour volume read nearest the UTC day's end; 24 hours is each pool's 24-hour volume in the latest finished read; 2 to 28 days are the sum of that many whole UTC days before today (today so far isn't counted). Graduates are read for 28 days after graduating while their pools keep SOL.";

/// Each pool's volume over a window's points and the window before's, and
/// how much of them was read: the 24-hour window from the latest finished
/// read at or before each point (no older than [`latest_age`]), whole days
/// from each pool's reading nearest each day's end (within [`tolerance`]).
pub async fn window(
    pg: &sqlx::PgPool,
    p: &Points,
    every_h: i64,
    with_prev: bool,
) -> anyhow::Result<(Vec<store::PoolVolume>, Coverage)> {
    let prev: &[DateTime<Utc>] = if with_prev { &p.prev } else { &[] };
    if p.days == 1 {
        let age = latest_age(every_h);
        let now_runs = store::latest_done_runs(pg, &p.now, age).await?;
        let prev_runs = store::latest_done_runs(pg, prev, age).await?;
        let ids = |r: &[Option<i64>]| r.iter().flatten().copied().collect::<Vec<i64>>();
        let pools = store::volume_of_runs(pg, &ids(&now_runs), &ids(&prev_runs)).await?;
        let cov = Coverage::from(
            &now_runs.iter().map(Option::is_some).collect::<Vec<_>>(),
            &prev_runs.iter().map(Option::is_some).collect::<Vec<_>>(),
        );
        return Ok((pools, cov));
    }
    let pools = store::volume_by_pool(pg, &p.now, prev, p.tol).await?;
    let cov = Coverage::from(
        &store::covered(pg, &p.now, p.tol).await?,
        &store::covered(pg, prev, p.tol).await?,
    );
    Ok((pools, cov))
}

/// How much of a window's points (and the window before's) were read.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Coverage {
    pub now: usize,
    pub now_covered: usize,
    pub prev: usize,
    pub prev_covered: usize,
}

impl Coverage {
    pub fn from(now: &[bool], prev: &[bool]) -> Coverage {
        Coverage {
            now: now.len(),
            now_covered: now.iter().filter(|x| **x).count(),
            prev: prev.len(),
            prev_covered: prev.iter().filter(|x| **x).count(),
        }
    }

    /// Volume compares with the window before: every point of both read.
    pub fn comparable(&self) -> bool {
        self.now > 0 && self.now_covered == self.now && self.prev_covered == self.prev
    }

    /// This window's volume is whole: every point read.
    pub fn whole(&self) -> bool {
        self.now > 0 && self.now_covered == self.now
    }
}

/// When the window before will be covered at the earliest, from the first
/// finished read (`first`): `None` when that's not ahead of `at`.
pub fn compares_by(
    days: i64,
    first: Option<DateTime<Utc>>,
    tol: Duration,
    at: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let first = first?;
    let t = if days <= 1 {
        // The point 24 hours back needs a finished read at or before it.
        first + Duration::hours(24)
    } else {
        // The first day's end a read covers, then the oldest point of the
        // window before reaching it.
        let f = first - tol;
        let mut end = day_start(f);
        if end < f {
            end += Duration::days(1);
        }
        end + Duration::days(2 * days - 1)
    };
    (t > at).then_some(t)
}

/// Why volume doesn't compare (or isn't whole), in plain words; `None` when
/// it compares. `first`: when the reads began.
pub fn coverage_words(
    days: i64,
    c: &Coverage,
    first: Option<DateTime<Utc>>,
    by: Option<DateTime<Utc>>,
) -> Option<String> {
    if c.comparable() {
        return None;
    }
    let span = |n: usize| {
        if days == 1 {
            "24 hours".to_string()
        } else {
            format!("{n} {}", if n == 1 { "day" } else { "days" })
        }
    };
    let began = first
        .map(|t| {
            format!(
                " The brain began reading pools' volume on {}.",
                t.format("%b %-d")
            )
        })
        .unwrap_or_else(|| " The brain hasn't read pools' volume yet.".to_string());
    let by = by
        .map(|t| format!(", by {}", t.format("%b %-d")))
        .unwrap_or_default();
    let before = if days == 1 {
        "the 24 hours before".to_string()
    } else {
        format!("the {days} days before")
    };
    if !c.whole() {
        let read = if days == 1 {
            "Volume isn't read for these 24 hours yet.".to_string()
        } else {
            format!(
                "Volume is read for {} of these {} so far.",
                c.now_covered,
                span(c.now)
            )
        };
        return Some(format!(
            "{read}{began} Volume compares once {before} are read too{by}."
        ));
    }
    if days == 1 {
        return Some(format!(
            "Volume can't be compared with {before} yet: the brain's reads don't reach that far back.{began} It compares once they do{by}."
        ));
    }
    Some(format!(
        "Volume can't be compared with {before} yet: {} of those {} were read.{began} It compares once they all are{by}.",
        c.prev_covered,
        span(c.prev)
    ))
}

/// A `pools/multi` answer's readings for the pools asked (`asked`), at
/// `at`, in SOL at `sol_usd` (else the pool's own quote price): pools
/// GeckoTerminal didn't answer for, or without a 24-hour volume, are left
/// out.
pub fn readings(
    doc: &Value,
    asked: &[String],
    at: DateTime<Utc>,
    sol_usd: Option<(f64, &'static str)>,
    evidence: &[u8],
) -> Vec<Reading> {
    let rows = parse::pools(doc);
    // The pool's own quote price: the median of the SOL-quoted pools in the answer.
    let mut quotes: Vec<f64> = rows
        .iter()
        .filter(|r| r.quote_mint == crate::community::live::WSOL)
        .filter_map(|r| r.stats.quote_price_usd)
        .filter(|p| p.is_finite() && *p > 0.0)
        .collect();
    quotes.sort_by(|a, b| a.total_cmp(b));
    let price = sol_usd
        .filter(|p| p.0.is_finite() && p.0 > 0.0)
        .or_else(|| quotes.get(quotes.len() / 2).map(|p| (*p, "pool")));
    let Some((sol_usd, source)) = price else {
        return vec![];
    };
    let data = doc["data"].as_array();
    rows.iter()
        .filter(|r| asked.iter().any(|a| a == &r.address))
        .filter_map(|r| {
            let item = data.and_then(|d| d.get(r.index as usize))?;
            let h24 = parse::num(&item["attributes"]["volume_usd"]["h24"])
                .filter(|x| x.is_finite() && *x >= 0.0)?;
            Some(Reading {
                pool: r.address.clone(),
                at,
                h24_usd: h24,
                sol_usd,
                sol_usd_source: source,
                reserve_usd: r.stats.reserve_usd.filter(|x| x.is_finite() && *x >= 0.0),
                evidence: evidence.to_vec(),
                evidence_index: r.index as i32,
            })
        })
        .collect()
}

/// Calls a read may make: an equal part of the day's (at least one when
/// there are any), within what's left of the day.
pub fn allowance(cfg: &Cfg, used_today: i64) -> i64 {
    if cfg.calls_per_day <= 0 {
        return 0;
    }
    let reads = (24 / interval_h(cfg.every_h)).max(1);
    let part = (cfg.calls_per_day / reads).max(1);
    part.min((cfg.calls_per_day - used_today).max(0))
}

/// Credits a month at `pools` due each read (30.4 days).
pub fn monthly_credits(pools: usize, every_h: i64) -> i64 {
    if every_h <= 0 {
        return 0;
    }
    let calls = pools.div_ceil(BATCH) as f64;
    (calls * (24 / every_h) as f64 * 30.4).round() as i64
}

/// What one read did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub run: i64,
    pub due: usize,
    pub planned: usize,
    pub read: usize,
    pub calls: usize,
    pub state: &'static str,
    pub note: Option<String>,
}

/// One read when its slot is due (`None`: not due, already read, or off).
pub async fn pass(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<Report>> {
    let pg = &svc.store.pg;
    // Reads a restart cut off end failed; old readings go.
    sqlx::query(
        "UPDATE community_volume_runs SET state = 'failed', note = 'cut off (the brain restarted)', finished_at = $2
         WHERE state = 'running' AND at < $1",
    )
    .bind(now - STALE)
    .bind(now)
    .execute(pg)
    .await?;
    store::prune(pg, now - Duration::days(KEEP_DAYS)).await?;
    if cfg.every_h <= 0 {
        return Ok(None);
    }
    let slot = slot(now, cfg.every_h);
    if store::run_for(pg, slot).await?.is_some() {
        return Ok(None);
    }
    let today = now.date_naive();
    let used = mb_store::community_narratives::outside_count(pg, today, KIND).await?;
    let calls_left = allowance(cfg, used);
    let own = vec![c.cfg.mint.clone()];
    let due = store::due_pools(
        pg,
        now,
        now - Duration::days(REACH_DAYS),
        cfg.floor_sol.max(0.0),
        &own,
    )
    .await?;
    let planned: Vec<String> = due
        .iter()
        .take(calls_left.max(0) as usize * BATCH)
        .map(|d| d.pool.clone())
        .collect();
    let Some(run) = store::start_run(pg, slot, now, due.len() as i32, planned.len() as i32).await?
    else {
        return Ok(None);
    };
    let sol_usd = mb_store::community::sol_usd(pg, now, Duration::hours(2))
        .await?
        .map(|(u, _, src)| (u, src));
    let mut r = Report {
        run,
        due: due.len(),
        planned: planned.len(),
        state: "done",
        ..Default::default()
    };
    let mut failed = 0usize;
    // Each reading's time: `now` plus the time the read has taken so far.
    let started = std::time::Instant::now();
    let clock =
        |s: std::time::Instant| now + Duration::milliseconds(s.elapsed().as_millis() as i64);
    for chunk in planned.chunks(BATCH) {
        if mb_store::community_narratives::outside_spend(pg, today, KIND, 1, cfg.calls_per_day)
            .await?
            .is_none()
        {
            r.state = "partial";
            r.note = Some("the day's calls are used".into());
            break;
        }
        let path = format!(
            "/onchain/networks/{NETWORK}/pools/multi/{}",
            chunk.join(",")
        );
        match svc.cg.get(ENDPOINT, &path, &[], Priority::Backfill).await {
            Ok(f) => {
                r.calls += 1;
                let rows = readings(&f.json, chunk, clock(started), sol_usd, &f.evidence);
                r.read += store::put_readings(pg, run, &rows).await? as usize;
            }
            Err(FetchError::Denied(d)) => {
                // The call was never made: the day's count gets it back.
                store::outside_refund(pg, today, KIND, 1).await?;
                r.state = "partial";
                r.note = Some(format!("CoinGecko's budget: {d}"));
                break;
            }
            Err(e) => {
                r.calls += 1;
                failed += 1;
                tracing::warn!(error = %e, "narratives: a volume read failed");
                r.note = Some(format!("{failed} of the calls failed"));
            }
        }
    }
    if r.state == "done" && failed > 0 {
        r.state = "partial";
    }
    // Pools due but no call left for them: the read didn't happen.
    if planned.is_empty() && !due.is_empty() {
        r.state = "partial";
        r.note = Some("the day's calls are used".into());
    }
    if !planned.is_empty() && r.read == 0 && r.state != "done" {
        r.state = "failed";
    }
    if planned.len() < due.len() && r.note.is_none() {
        r.note = Some(format!(
            "{} of {} due pools past the day's calls (oldest graduates left out)",
            due.len() - planned.len(),
            due.len()
        ));
    }
    store::finish_run(
        pg,
        run,
        r.read as i32,
        r.calls as i32,
        r.state,
        r.note.as_deref(),
        clock(started),
    )
    .await?;
    Ok(Some(r))
}

/// The reads' status (`mb-narratives-volume/1`): the settings, today's
/// calls, the latest reads, the method and the monthly credits at the
/// latest read's pace.
pub async fn status(svc: &Service, at: DateTime<Utc>) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let cfg = Cfg::load(svc).await?;
    let used = mb_store::community_narratives::outside_count(pg, at.date_naive(), KIND).await?;
    let runs = store::runs(pg, 16).await?;
    let first = store::first_done(pg).await?;
    let pace = runs.iter().find(|r| r.state != "running").map(|r| r.due);
    Ok(json!({
        "format": "mb-narratives-volume/1",
        "at": at.timestamp_millis(),
        "on": cfg.every_h > 0,
        "every_h": cfg.every_h,
        "floor_sol": cfg.floor_sol,
        "calls_per_day": cfg.calls_per_day,
        "calls_today": used,
        "reach_days": REACH_DAYS,
        "batch": BATCH,
        "first_read": first.map(|t| t.timestamp_millis()),
        "monthly_credits_at_pace": pace.map(|p| monthly_credits(p.max(0) as usize, cfg.every_h)),
        "monthly_credits_cap": (cfg.calls_per_day as f64 * 30.4).round() as i64,
        "method": METHOD_WORDS,
        "note": super::VOLUME_NOTE,
        "reads": runs.iter().map(|r| json!({
            "slot": r.slot.timestamp_millis(), "at": r.at.timestamp_millis(),
            "due": r.due, "planned": r.planned, "read": r.read, "calls": r.calls,
            "state": r.state, "note": r.note,
            "finished_at": r.finished_at.map(|t| t.timestamp_millis()),
        })).collect::<Vec<_>>(),
        "sources": ["coingecko"],
    }))
}

/// The brain's hook: looks every minute whether a read is due.
pub fn start(svc: &Service, c: &Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(StdDuration::from_secs(70)).await;
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let cfg = match Cfg::load(&svc).await {
                Ok(cfg) => cfg,
                Err(e) => {
                    tracing::warn!(error = %format!("{e:#}"), "narratives: volume settings unread");
                    continue;
                }
            };
            match pass(&svc, &c, &cfg, c.now()).await {
                Ok(Some(r)) => tracing::info!(
                    due = r.due,
                    read = r.read,
                    calls = r.calls,
                    state = r.state,
                    "narratives: pools' volume read"
                ),
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!(error = %format!("{e:#}"), "narratives: the volume read failed")
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn t(d: u32, h: u32, m: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap()
    }

    #[test]
    fn slots_follow_the_utc_clock() {
        assert_eq!(slot(t(20, 14, 37), 3), t(20, 12, 0));
        assert_eq!(slot(t(20, 0, 1), 3), t(20, 0, 0));
        assert_eq!(slot(t(20, 23, 59), 6), t(20, 18, 0));
        assert_eq!(slot(t(20, 23, 59), 24), t(20, 0, 0));
        assert_eq!(slot(t(20, 5, 0), 0), t(20, 3, 0), "off: the default pace");
        assert_eq!(tolerance(3), Duration::hours(3));
        assert_eq!(tolerance(12), Duration::hours(6), "never past 6 hours");
        // The 24-hour point takes the latest finished read within the interval and an hour, uncapped.
        for (h, age) in [(3, 4), (4, 5), (6, 7), (8, 9), (12, 13), (24, 25), (0, 4)] {
            assert_eq!(latest_age(h), Duration::hours(age), "{h}");
        }
    }

    #[test]
    fn a_day_window_is_its_latest_readings_and_n_days_are_whole_days() {
        let at = t(20, 15, 0);
        let p = points(1, at, 3);
        assert_eq!(p.now, vec![at]);
        assert_eq!(p.prev, vec![at - Duration::hours(24)]);
        assert_eq!(p.first_day, None);
        let p = points(7, at, 3);
        // The ends of Dec 13 … Dec 19: Dec 14 00:00 … Dec 20 00:00.
        assert_eq!(p.now.len(), 7);
        assert_eq!(p.now[0], t(20, 0, 0));
        assert_eq!(p.now[6], t(14, 0, 0));
        assert_eq!(p.prev[0], t(13, 0, 0));
        assert_eq!(p.prev[6], t(7, 0, 0));
        assert_eq!(p.first_day, NaiveDate::from_ymd_opt(2026, 12, 13));
        assert_eq!(p.last_day, NaiveDate::from_ymd_opt(2026, 12, 19));
        let w = method_words(&p, 3);
        assert!(
            w.contains("the 7 whole UTC days before today (Dec 13 to Dec 19)"),
            "{w}"
        );
        assert!(w.contains("today so far isn't counted"), "{w}");
        assert!(
            method_words(&points(1, at, 3), 3)
                .contains("24-hour volume in the brain's latest finished read")
        );
        // 28 days at most.
        assert_eq!(points(90, at, 3).now.len(), 28);
    }

    #[test]
    fn volume_compares_once_both_windows_are_read() {
        let c = Coverage::from(&[true; 7], &[true; 7]);
        assert!(c.comparable() && c.whole());
        assert_eq!(coverage_words(7, &c, None, None), None);
        // Reads began Dec 18 at 15:00: Dec 18's end (Dec 19 00:00) is the first covered.
        let first = Some(t(18, 15, 0));
        let at = t(20, 15, 0);
        let c = Coverage::from(
            &[true, true, false, false, false, false, false],
            &[false; 7],
        );
        assert!(!c.comparable() && !c.whole());
        let by = compares_by(7, first, Duration::hours(3), at);
        // The oldest point of the 7 days before (today − 13 days) reaches Dec 19: Jan 1.
        assert_eq!(by, Some(Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap()));
        let w = coverage_words(7, &c, first, by).unwrap();
        assert_eq!(
            w,
            "Volume is read for 2 of these 7 days so far. The brain began reading pools' volume on Dec 18. Volume compares once the 7 days before are read too, by Jan 1."
        );
        // 24 hours: the window before is a day after the first read.
        let by = compares_by(1, first, Duration::hours(3), at);
        assert_eq!(by, None, "already past");
        let by = compares_by(1, Some(t(20, 12, 0)), Duration::hours(3), at);
        assert_eq!(by, Some(t(21, 12, 0)));
        let c = Coverage::from(&[true], &[false]);
        let w = coverage_words(1, &c, Some(t(20, 12, 0)), by).unwrap();
        assert!(w.starts_with("Volume can't be compared with the 24 hours before yet: the brain's reads don't reach that far back."), "{w}");
        assert!(w.ends_with("It compares once they do, by Dec 21."), "{w}");
        let c = Coverage::from(&[true; 7], &[true, true, false, false, false, false, false]);
        let w = coverage_words(7, &c, first, None).unwrap();
        assert!(
            w.starts_with(
                "Volume can't be compared with the 7 days before yet: 2 of those 7 days were read."
            ),
            "{w}"
        );
        assert!(w.ends_with("It compares once they all are."), "{w}");
        let none = coverage_words(1, &Coverage::from(&[false], &[false]), None, None).unwrap();
        assert!(
            none.contains("The brain hasn't read pools' volume yet."),
            "{none}"
        );
    }

    fn pool(addr: &str, h24: &str, quote: &str) -> Value {
        json!({
            "id": format!("solana_{addr}"), "type": "pool",
            "attributes": {"address": addr, "quote_token_price_usd": quote, "reserve_in_usd": "25000",
                           "volume_usd": {"m5": "1", "h1": "10", "h24": h24}},
            "relationships": {"base_token": {"data": {"id": "solana_Mint1"}},
                              "quote_token": {"data": {"id": format!("solana_{}", crate::community::live::WSOL)}},
                              "dex": {"data": {"id": "pumpswap"}}}
        })
    }

    #[test]
    fn readings_are_the_pools_asked_in_sol() {
        let doc = json!({"data": [pool("P1", "15000", "150"), pool("P2", "300", "150"),
                                  pool("Other", "9", "150"), pool("P3", "", "150")]});
        let asked = vec!["P1".to_string(), "P2".to_string(), "P3".to_string()];
        let at = t(20, 12, 0);
        let r = readings(&doc, &asked, at, Some((125.0, "jupiter")), &[7; 32]);
        assert_eq!(r.len(), 2, "P3 has no 24-hour volume, Other wasn't asked");
        assert_eq!(r[0].pool, "P1");
        assert_eq!(r[0].h24_usd, 15000.0);
        assert_eq!((r[0].sol_usd, r[0].sol_usd_source), (125.0, "jupiter"));
        assert_eq!(r[0].evidence_index, 0);
        assert_eq!(r[1].evidence_index, 1);
        assert_eq!(r[0].reserve_usd, Some(25000.0));
        // Without the brain's price: the pools' own quote price.
        let r = readings(&doc, &asked, at, None, &[7; 32]);
        assert_eq!((r[0].sol_usd, r[0].sol_usd_source), (150.0, "pool"));
        // No price at all: nothing.
        let bare = json!({"data": [pool("P1", "15000", "")]});
        assert!(readings(&bare, &asked, at, None, &[7; 32]).is_empty());
    }

    #[test]
    fn calls_are_shared_out_over_the_day() {
        let cfg = Cfg {
            every_h: 3,
            floor_sol: 20.0,
            calls_per_day: 300,
        };
        assert_eq!(allowance(&cfg, 0), 37);
        assert_eq!(allowance(&cfg, 290), 10, "what's left of the day");
        assert_eq!(allowance(&cfg, 300), 0);
        assert_eq!(
            allowance(
                &Cfg {
                    calls_per_day: 0,
                    ..cfg.clone()
                },
                0
            ),
            0
        );
        assert_eq!(
            allowance(
                &Cfg {
                    calls_per_day: 5,
                    ..cfg.clone()
                },
                0
            ),
            1,
            "at least one a read"
        );
        // ~1,000 pools every 3 hours: 34 calls a read, 8 reads a day.
        assert_eq!(monthly_credits(1000, 3), 8269);
        assert_eq!(monthly_credits(1000, 0), 0);
    }
}
