//! The look-back's culture history, so the order of events and which
//! signals lead Pump (`culture::leads`) can compare culture against the
//! coins the look-back read:
//!
//! - Wikipedia's daily most-viewed list for each past day of the window
//!   that the radar has no good read of: one read a day, one a step, through
//!   the radar's fetcher, rules, parser and daily cap (`culture.wikipedia`),
//!   using at most half of the day's cap. A day whose read failed is tried
//!   again an hour later ([`LIST_RETRY`]), the later days read meanwhile,
//!   and after [`LIST_TRIES`] failed reads in the run it is given up. Each article is a trend whose
//!   signal is its day (not when the brain read it); a trend the radar knew
//!   already keeps when the brain first saw it and takes the earlier signal.
//!   New ones wait for the radar's model to link them to tags, as any trend.
//! - Once the readings are done: the followed tags (`tracked_tags`, now
//!   counting the look-back's coins) get their Wikipedia views by day (60
//!   days) and GDELT's news volume (the radar's 14 days) read once in the
//!   run, through the radar's own `read_wikipedia` and `read_gdelt` (GDELT
//!   at its pace), a tag the radar read since the run began counting as
//!   read; at most half of each source's day.
//!
//! Nothing here runs while a source is off (its cap 0 or a key missing), and
//! it waits while the radar's own pass is reading.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use mb_store::NewEvidence;
use mb_store::community_backfill::{self as store, Run};
use mb_store::community_culture::{self as cstore, NewRead};
use mb_store::community_narratives as nstore;
use serde_json::{Value, json};

use crate::Service;
use crate::community::Community;
use crate::community::culture::read::{self as cread, GDELT_GAP};
use crate::community::culture::sources::{self, Read};
use crate::community::culture::{self as radar};

/// Series reads a step at most, per source.
pub const SERIES_PER_STEP: usize = 1;
/// Reads of a past day's list that failed (in the run) before that day is
/// given up.
pub const LIST_TRIES: i64 = 3;
/// How long a past day whose list couldn't be read waits to be tried again.
pub const LIST_RETRY: Duration = Duration::hours(1);

/// What the culture part did in a step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CultureStep {
    pub lists: usize,
    pub series: usize,
    pub left: bool,
    pub waiting: Vec<String>,
}

/// The past days whose Wikipedia list the look-back reads: the window's
/// first day to the day before yesterday (the radar reads yesterday's).
fn list_days(from: DateTime<Utc>, now: DateTime<Utc>) -> Vec<NaiveDate> {
    let last = cread::wanted_day(now) - Duration::days(1);
    let mut out = vec![];
    let mut d = from.date_naive();
    while d <= last {
        out.push(d);
        d += Duration::days(1);
    }
    out
}

/// The window's days with no good read of Wikipedia's list yet.
#[derive(Clone, Debug, Default, PartialEq)]
struct Lists {
    /// Days to read, oldest first, each with when it may be tried again
    /// (`None`: now; a day whose read failed waits [`LIST_RETRY`]).
    left: Vec<(NaiveDate, Option<DateTime<Utc>>)>,
    /// Days whose read failed [`LIST_TRIES`] times since `since`: given up.
    given_up: Vec<NaiveDate>,
}

/// The window's days with no good read of Wikipedia's list yet, failed
/// reads counted since `since` (the run's start; `None`: not counted).
async fn lists(
    svc: &Service,
    from: DateTime<Utc>,
    now: DateTime<Utc>,
    since: Option<DateTime<Utc>>,
) -> anyhow::Result<Lists> {
    let days = list_days(from, now);
    let (Some(first), Some(last)) = (days.first(), days.last()) else {
        return Ok(Lists::default());
    };
    let pg = &svc.store.pg;
    let read = store::list_days_read(pg, "wikipedia", *first, *last).await?;
    let failed = match since {
        Some(t) => store::list_days_failed(pg, "wikipedia", *first, *last, t).await?,
        None => vec![],
    };
    let mut out = Lists::default();
    for d in days.into_iter().filter(|d| !read.contains(d)) {
        match failed.iter().find(|f| f.0 == d) {
            Some((_, n, _)) if *n >= LIST_TRIES => out.given_up.push(d),
            Some((_, _, last)) => out.left.push((d, Some(*last + LIST_RETRY))),
            None => out.left.push((d, None)),
        }
    }
    Ok(out)
}

/// How many of Wikipedia's lists a look-back from `from` would read (the
/// plan).
pub async fn days_to_read(
    svc: &Service,
    from: DateTime<Utc>,
    now: DateTime<Utc>,
) -> anyhow::Result<usize> {
    Ok(lists(svc, from, now, None).await?.left.len())
}

/// The lists' and series' progress (the status).
pub async fn list_progress(svc: &Service, run: &Run, now: DateTime<Utc>) -> anyhow::Result<Value> {
    let days = list_days(run.window_from, now);
    let l = lists(svc, run.window_from, now, Some(run.started_at)).await?;
    let pg = &svc.store.pg;
    let wiki = store::series_read_since(pg, "wikipedia", run.started_at).await?;
    let gdelt = store::series_read_since(pg, "gdelt", run.started_at).await?;
    Ok(json!({
        "wikipedia_lists": {"days": days.len(), "left": l.left.len(),
                            "given_up": l.given_up.iter().map(|d| d.to_string()).collect::<Vec<_>>()},
        "series": {"wikipedia": wiki.len(), "gdelt": gdelt.len()},
    }))
}

/// Whether `source` has room in today's cap for the look-back (at most half
/// of it).
async fn half_room(
    svc: &Service,
    ccfg: &radar::Cfg,
    source: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let used = nstore::outside_count(&svc.store.pg, now.date_naive(), &cread::kind(source)).await?;
    Ok(used < ccfg.cap(source) / 2)
}

/// Reads Wikipedia's list for a past `day` (see the module doc): the items
/// stored, or why not.
pub async fn read_day(
    svc: &Service,
    c: &Community,
    ccfg: &radar::Cfg,
    day: NaiveDate,
    now: DateTime<Utc>,
) -> anyhow::Result<Result<usize, String>> {
    let pg = &svc.store.pg;
    let url = sources::wikipedia_top_url(day);
    let got = c
        .culture
        .fetcher()
        .get_within(
            pg,
            &cread::kind("wikipedia"),
            ccfg.cap("wikipedia"),
            now,
            &url,
            &sources::rules("wikipedia", Read::List),
        )
        .await;
    // A failed read names its day, so the day's tries can be counted; a
    // refusal made before any request (the day's cap, a URL the rules
    // refuse) is kept without its day: it was never a try of that day.
    let fail = |status: Option<i32>, why: String| NewRead {
        source: "wikipedia".into(),
        what: "list".into(),
        at: now,
        ok: false,
        status,
        url: url.clone(),
        error: Some(why),
        data_day: Some(day),
        ..Default::default()
    };
    let g = match got {
        Ok(g) => g,
        Err(e) => {
            use crate::community::fetch::FetchError;
            let status = match &e {
                FetchError::Status(s) => Some(*s as i32),
                _ => None,
            };
            let mut r = fail(status, e.to_string());
            if matches!(e, FetchError::DailyCap | FetchError::NotAllowed(_)) {
                r.data_day = None;
            }
            cstore::add_read(pg, &r).await?;
            return Ok(Err(e.to_string()));
        }
    };
    let parsed = serde_json::from_slice::<Value>(&g.bytes)
        .ok()
        .map(|v| sources::wikipedia_top(&v));
    let Some((Some(d), items)) = parsed.filter(|(d, _)| *d == Some(day)) else {
        let why = "an unreadable answer".to_string();
        cstore::add_read(pg, &fail(Some(g.status as i32), why.clone())).await?;
        return Ok(Err(why));
    };
    let kept = sources::kept("wikipedia", &url, now, &items, &g.bytes);
    let ev = svc
        .store
        .evidence
        .put(NewEvidence {
            source: "community_culture",
            endpoint: "wikipedia",
            params: json!({"url": url, "what": "list", "day": d.to_string(), "looked_back": true}),
            status: 200,
            fetched_at: now,
            latency_ms: Some(g.ms.min(i32::MAX as u64) as i32),
            items: items.len().min(i32::MAX as usize) as i32,
            bytes: &serde_json::to_vec(&kept)?,
        })
        .await
        .ok()
        .map(|h| h.to_vec());
    let day_at = d.and_hms_opt(0, 0, 0).map(|t| t.and_utc()).unwrap_or(now);
    store::upsert_past_trends(pg, "wikipedia", now, day_at, &items, ev.as_deref()).await?;
    cstore::add_read(
        pg,
        &NewRead {
            source: "wikipedia".into(),
            what: "list".into(),
            at: now,
            ok: true,
            status: Some(g.status as i32),
            items: items.len() as i32,
            url,
            ms: Some(g.ms.min(i32::MAX as u64) as i32),
            raw_bytes: Some(g.bytes.len().min(i32::MAX as usize) as i32),
            raw_hash: Some(sources::sha256(&g.bytes)),
            evidence: ev,
            data_day: Some(d),
            ..Default::default()
        },
    )
    .await?;
    Ok(Ok(items.len()))
}

/// One step (see the module doc); `reading_left`: the look-back still has
/// coins to read (the series wait for them).
pub async fn step(
    svc: &Service,
    c: &Community,
    run: &Run,
    reading_left: bool,
    now: DateTime<Utc>,
) -> anyhow::Result<CultureStep> {
    let mut out = CultureStep::default();
    let ccfg = radar::Cfg::load(svc).await?;
    let keys = c.culture.keys();
    let Ok(_radar) = c.culture.busy.try_lock() else {
        out.left = true;
        return Ok(out);
    };
    // Wikipedia's past lists: the oldest day that may be tried now (one
    // that failed waits its hour while the later ones are read).
    let wiki_on = cread::off_why(&ccfg, &keys, "wikipedia").is_none();
    let l = if wiki_on {
        lists(svc, run.window_from, now, Some(run.started_at)).await?
    } else {
        Lists::default()
    };
    if !l.left.is_empty() {
        out.left = true;
        let ready = l.left.iter().find(|(_, at)| at.is_none_or(|t| t <= now));
        if let Some((day, _)) = ready {
            if half_room(svc, &ccfg, "wikipedia", now).await? {
                match read_day(svc, c, &ccfg, *day, now).await? {
                    Ok(_) => out.lists += 1,
                    Err(why) => out
                        .waiting
                        .push(format!("Wikipedia's list for {day} wasn't read: {why}")),
                }
            } else {
                out.waiting
                    .push("Wikipedia's reads for today are half used; more after 00:00 UTC".into());
            }
        } else if let Some((day, at)) = l
            .left
            .iter()
            .filter_map(|(d, t)| t.map(|t| (d, t)))
            .min_by_key(|x| x.1)
        {
            out.waiting.push(format!(
                "Wikipedia's list for {day} couldn't be read; it is tried again at {} UTC",
                at.format("%H:%M")
            ));
        }
    }
    // The followed tags' series, once the coins are read.
    if reading_left || ccfg.tracked_tags <= 0 {
        out.left |= reading_left;
        return Ok(out);
    }
    let pg = &svc.store.pg;
    let tags = cstore::tracked_tags(
        pg,
        run.window_from,
        now - Duration::days(3),
        ccfg.tracked_tags,
    )
    .await?;
    for (source, pace) in [("wikipedia", false), ("gdelt", true)] {
        if cread::off_why(&ccfg, &keys, source).is_some() {
            continue;
        }
        let done = store::series_read_since(pg, source, run.started_at).await?;
        let due: Vec<_> = tags.iter().filter(|t| !done.contains(&t.slug)).collect();
        if due.is_empty() {
            continue;
        }
        out.left = true;
        if !half_room(svc, &ccfg, source, now).await? {
            out.waiting.push(format!(
                "{}'s reads for today are half used; more after 00:00 UTC",
                if source == "gdelt" {
                    "GDELT"
                } else {
                    "Wikipedia"
                }
            ));
            continue;
        }
        for t in due.into_iter().take(SERIES_PER_STEP) {
            if pace && !c.culture.gdelt_slot(GDELT_GAP) {
                break;
            }
            let r = if source == "gdelt" {
                cread::read_gdelt(svc, c, &ccfg, t, now).await?
            } else {
                cread::read_wikipedia(svc, c, &ccfg, t, now).await?
            };
            out.series += 1;
            let _ = r;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn the_past_days_stop_before_the_radars_own() {
        let now = Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap();
        let from = Utc.with_ymd_and_hms(2026, 12, 4, 15, 22, 0).unwrap();
        let d = list_days(from, now);
        assert_eq!(d.first().unwrap().to_string(), "2026-12-04");
        // The radar reads yesterday's (Dec 19); the look-back up to Dec 18.
        assert_eq!(d.last().unwrap().to_string(), "2026-12-18");
        assert_eq!(d.len(), 15);
        assert!(list_days(now, now).is_empty());
    }
}
