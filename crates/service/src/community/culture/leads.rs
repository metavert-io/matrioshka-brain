//! The order of events (item 16) and which signals lead Pump (item 20).
//! Everything here is computed in code from stored data; the words are
//! written from the numbers, never by a model.
//!
//! - A **signal** for a cultural tag: a trend linked to it (at its
//!   `signal_at`), or the first bucket of a **rise** in one of its series:
//!   a bucket at least [`RISE_MULT`] times the median of the buckets in the
//!   [`RISE_BASE_DAYS`] days before it (at least [`MIN_BASE`] of them) and
//!   at least the source's floor ([`floor`]); the next rise only after the
//!   series fell below that again.
//! - A tag's **rise on Pump**: a coin's start at which the participation of
//!   the tag's coins that started in the `community.culture.lead_window_h`
//!   hours up to it (distinct creators, one per funder when known, plus
//!   organic buyers read) first reaches `community.culture.rise_participation`
//!   after being below it.
//! - The **order of events** of a tag with coins: its first coin with real
//!   trading against its first outside signal: the first signal of the
//!   latest run of signals (no gap over [`EPISODE_GAP_DAYS`] days) that
//!   began at or before that coin; else the first signal after it (Pump
//!   first). `lead_hours` > 0: culture first.
//! - **Tries** per source: the first signal of each run of that source's
//!   signals for a tag (from the window's start). A try is a **hit** when a
//!   rise on Pump followed within the lead window; **pump first** when
//!   there was none after but one in the window before; **no rise**
//!   otherwise; **waiting** while the window hasn't passed. Per source:
//!   tries, hits, the median lead and its middle half, and how the coins of
//!   the hits did at 24 hours. Fewer than [`MIN_TRIES`] tries: too few to
//!   say; counts only, with no rate and no usual lead, below
//!   [`MIN_RATE_TRIES`] (threat model TM-80: a rate from 5 tries is noise
//!   that reads as a trading signal). Once a UTC day (after 02:00) a run is
//!   stored with a research memo, and a ballot suggestion only from
//!   [`MIN_RATE_TRIES`] tries.
//! - Times are when the radar first saw a signal, which is late by up to
//!   its read interval (a day for Wikipedia); a first coin that came before
//!   the radar was reading at all is said as such, never as "Pump first".

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Duration, Utc};
use mb_store::NewEvidence;
use mb_store::community_culture::{self as store, LeadCoin, Order, SeriesPoint};
use serde::Serialize;
use serde_json::{Value, json};

use super::{Cfg, sources};
use crate::Service;
use crate::community::names;

/// A rise: at least this many times its base.
pub const RISE_MULT: f64 = 3.0;
/// The days before a bucket its base is the median of.
pub const RISE_BASE_DAYS: i64 = 7;
/// Buckets a base needs at least.
pub const MIN_BASE: usize = 3;
/// Signals more than this many days apart start a new run.
pub const EPISODE_GAP_DAYS: i64 = 7;
/// Tries a source needs before its numbers are said.
pub const MIN_TRIES: usize = 5;
/// Tries a source needs before a rate, a usual lead or a ballot suggestion
/// is said (TM-80).
pub const MIN_RATE_TRIES: usize = 20;
/// How far back the order of events looks for signals.
pub const ORDER_DAYS: i64 = 120;

/// The smallest bucket a rise may be, by source (a day's Wikipedia views,
/// a bucket's news articles).
pub fn floor(source: &str) -> f64 {
    match source {
        "wikipedia" => 1000.0,
        "gdelt" => 10.0,
        _ => 1.0,
    }
}

/// An outside signal for a tag.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Signal {
    pub source: String,
    pub at: DateTime<Utc>,
    pub title: String,
    pub url: Option<String>,
    /// `trend` or `rise`.
    pub kind: &'static str,
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n == 0 {
        0.0
    } else if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// The first bucket of each rise in a series (oldest first; see the module
/// doc).
pub fn rises(points: &[(DateTime<Utc>, f64)], floor: f64) -> Vec<DateTime<Utc>> {
    let mut out = vec![];
    let mut inside = false;
    for (i, (at, v)) in points.iter().enumerate() {
        let mut base: Vec<f64> = points[..i]
            .iter()
            .filter(|p| p.0 >= *at - Duration::days(RISE_BASE_DAYS))
            .map(|p| p.1)
            .collect();
        if base.len() < MIN_BASE {
            continue;
        }
        let line = (median(&mut base) * RISE_MULT).max(floor);
        let up = *v >= line;
        if up && !inside {
            out.push(*at);
        }
        inside = up;
    }
    out
}

/// A tag's series' rises as signals (each source's series on its own).
pub fn series_rises(series: &[SeriesPoint]) -> Vec<Signal> {
    let mut by: BTreeMap<(String, String), Vec<&SeriesPoint>> = BTreeMap::new();
    for p in series {
        by.entry((p.slug.clone(), p.source.clone()))
            .or_default()
            .push(p);
    }
    let mut out = vec![];
    for ((_, source), mut ps) in by {
        ps.sort_by_key(|p| p.at);
        let pts: Vec<(DateTime<Utc>, f64)> = ps.iter().map(|p| (p.at, p.value)).collect();
        for at in rises(&pts, floor(&source)) {
            let p = ps.iter().find(|p| p.at == at).copied();
            out.push(Signal {
                source: source.clone(),
                at,
                title: p.map(|p| p.title.clone()).unwrap_or_default(),
                url: p.and_then(|p| p.url.clone()),
                kind: "rise",
            });
        }
    }
    out.sort_by_key(|s| s.at);
    out
}

/// The moments a tag's participation on Pump rose (see the module doc).
/// `coins` are one tag's, any order.
pub fn pump_rises(coins: &[LeadCoin], window: Duration, threshold: i64) -> Vec<DateTime<Utc>> {
    let mut cs: Vec<&LeadCoin> = coins.iter().collect();
    cs.sort_by(|a, b| a.started_at.cmp(&b.started_at).then(a.mint.cmp(&b.mint)));
    // The participation of the coins `xs` that started in the window up to
    // `at` (distinct creators plus organic buyers read).
    let participation = |xs: &[&LeadCoin], at: DateTime<Utc>| {
        let from = at - window;
        let mut creators: Vec<&str> = vec![];
        let mut buyers: i64 = 0;
        for x in xs.iter().filter(|x| x.started_at > from) {
            if let Some(k) = x.creator_key.as_deref()
                && !creators.contains(&k)
            {
                creators.push(k);
            }
            if matches!(x.buyers_state.as_str(), "done" | "partial") {
                buyers += x.organic_est.unwrap_or(0).max(0) as i64;
            }
        }
        creators.len() as i64 + buyers
    };
    let mut out = vec![];
    for (j, c) in cs.iter().enumerate() {
        // Participation only falls between coins, as older ones leave the
        // window: whether it was still at the threshold just before this
        // coin decides whether this is a new rise (review REV-F13: a rise
        // after the window emptied was missed when `above` was carried).
        let above = participation(&cs[..j], c.started_at) >= threshold;
        let up = participation(&cs[..=j], c.started_at) >= threshold;
        if up && !above {
            out.push(c.started_at);
        }
    }
    out
}

/// Runs of signals (sorted by time) with no gap over [`EPISODE_GAP_DAYS`]:
/// each run's first signal.
pub fn episodes(signals: &[Signal]) -> Vec<&Signal> {
    let mut out: Vec<&Signal> = vec![];
    let mut last: Option<DateTime<Utc>> = None;
    for s in signals {
        if last.is_none_or(|l| s.at - l > Duration::days(EPISODE_GAP_DAYS)) {
            out.push(s);
        }
        last = Some(s.at);
    }
    out
}

/// "54 hours", "under an hour", "9 days".
pub fn span_words(hours: f64) -> String {
    let h = hours.abs();
    if h < 1.0 {
        "under an hour".into()
    } else if h < 1.5 {
        "1 hour".into()
    } else if h <= 72.0 {
        format!("{} hours", h.round() as i64)
    } else {
        format!("{} days", (h / 24.0).round() as i64)
    }
}

fn date(t: DateTime<Utc>) -> String {
    t.format("%b %-d, %H:%M UTC").to_string()
}

fn day(t: DateTime<Utc>) -> String {
    t.format("%b %-d").to_string()
}

/// A signal as words say it: its source, its title (filtered, cut) and when.
fn said(s: &Signal) -> (String, String, String) {
    let title: String = names::scrub(&s.title).chars().take(80).collect();
    let when = if s.source == "wikipedia" {
        format!("{} (Wikipedia counts views by the day)", day(s.at))
    } else {
        date(s.at)
    };
    (sources::label(&s.source).to_string(), title, when)
}

/// The order of events of a tag (see the module doc): `None` without coins.
/// `since`: when the radar first read anything (TM-80): a first coin before
/// it is said as such, and the words say the times are the radar's.
pub fn order(
    slug: &str,
    signals: &[Signal],
    first_coin: Option<(&str, DateTime<Utc>)>,
    since: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Option<Order> {
    let (mint, pump_at) = first_coin?;
    if let Some(s) = since.filter(|s| pump_at < *s) {
        return Some(Order {
            slug: slug.into(),
            at: now,
            culture_at: None,
            culture_source: None,
            culture_title: None,
            culture_url: None,
            pump_at: Some(pump_at),
            pump_mint: Some(mint.into()),
            lead_hours: None,
            words: format!(
                "Its first coin with real trading on Pump came on {}, before the radar started reading on {}, so which came first isn't known.",
                date(pump_at),
                day(s)
            ),
        });
    }
    let reading = since
        .map(|s| format!(" (the radar has been reading since {})", day(s)))
        .unwrap_or_default();
    let mut sorted: Vec<Signal> = signals.to_vec();
    sorted.sort_by_key(|s| s.at);
    let eps = episodes(&sorted);
    let culture = eps
        .iter()
        .rev()
        .find(|s| s.at <= pump_at)
        .copied()
        .or_else(|| sorted.iter().find(|s| s.at > pump_at));
    let lead =
        culture.map(|c| ((pump_at - c.at).num_seconds() as f64 / 3600.0 * 10.0).round() / 10.0);
    let words = match (culture, lead) {
        (Some(c), Some(l)) => {
            let (src, title, when) = said(c);
            if l >= 1.0 {
                format!(
                    "Culture first, as the radar saw it: it first saw {src} show “{title}” on {when}, {} before the first coin with real trading on Pump ({}){reading}.",
                    span_words(l),
                    date(pump_at)
                )
            } else if l <= -1.0 {
                format!(
                    "Pump first, as the radar saw it: the first coin with real trading came on {}, {} before the first outside signal the radar saw ({src}: “{title}”, {when}){reading}.",
                    date(pump_at),
                    span_words(l)
                )
            } else {
                format!(
                    "Together: the radar first saw {src} show “{title}” within an hour of the first coin with real trading on Pump ({}){reading}.",
                    date(pump_at)
                )
            }
        }
        _ => format!(
            "No outside signal is linked to it yet; its first coin with real trading on Pump came on {}.",
            date(pump_at)
        ),
    };
    Some(Order {
        slug: slug.into(),
        at: now,
        culture_at: culture.map(|c| c.at),
        culture_source: culture.map(|c| c.source.clone()),
        culture_title: culture.map(|c| c.title.chars().take(200).collect()),
        culture_url: culture.and_then(|c| c.url.clone()),
        pump_at: Some(pump_at),
        pump_mint: Some(mint.into()),
        lead_hours: lead,
        words,
    })
}

/// One try (see the module doc).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Try {
    pub slug: String,
    pub source: String,
    pub at: DateTime<Utc>,
    pub title: String,
    /// `hit`, `pump_first`, `no_rise` or `waiting`.
    pub outcome: &'static str,
    pub rise_at: Option<DateTime<Utc>>,
    pub lead_hours: Option<f64>,
    /// The tag's coins that started within the window after the signal
    /// (hits only), and how they were at 24 hours.
    pub coins: i32,
    pub alive_24h: i32,
    pub dying_24h: i32,
    pub dead_24h: i32,
}

/// Every try from `from` on (see the module doc).
pub fn tries(
    signals: &HashMap<String, Vec<Signal>>,
    coins: &HashMap<String, Vec<LeadCoin>>,
    from: DateTime<Utc>,
    now: DateTime<Utc>,
    window: Duration,
    threshold: i64,
) -> Vec<Try> {
    let none: Vec<LeadCoin> = vec![];
    let mut out = vec![];
    let mut slugs: Vec<&String> = signals.keys().collect();
    slugs.sort();
    for slug in slugs {
        let cs = coins.get(slug).unwrap_or(&none);
        let rs = pump_rises(cs, window, threshold);
        let mut by: BTreeMap<&str, Vec<Signal>> = BTreeMap::new();
        for s in &signals[slug] {
            by.entry(s.source.as_str()).or_default().push(s.clone());
        }
        for (source, mut ss) in by {
            ss.sort_by_key(|s| s.at);
            for s in episodes(&ss) {
                if s.at < from || s.at > now {
                    continue;
                }
                let after = rs
                    .iter()
                    .find(|r| **r >= s.at && **r <= s.at + window)
                    .copied();
                let before = rs
                    .iter()
                    .rev()
                    .find(|r| **r < s.at && **r >= s.at - window)
                    .copied();
                let (outcome, rise_at) = match (after, before) {
                    (Some(r), _) => ("hit", Some(r)),
                    (None, _) if s.at + window > now => ("waiting", None),
                    (None, Some(r)) => ("pump_first", Some(r)),
                    (None, None) => ("no_rise", None),
                };
                let (mut n, mut a, mut d, mut x) = (0, 0, 0, 0);
                if outcome == "hit" {
                    for c in cs
                        .iter()
                        .filter(|c| c.started_at >= s.at && c.started_at <= s.at + window)
                    {
                        n += 1;
                        match c.at_24h.as_deref() {
                            Some("alive") => a += 1,
                            Some("dying") => d += 1,
                            Some("dead") => x += 1,
                            _ => {}
                        }
                    }
                }
                out.push(Try {
                    slug: slug.clone(),
                    source: source.to_string(),
                    at: s.at,
                    title: s.title.chars().take(160).collect(),
                    outcome,
                    rise_at,
                    lead_hours: rise_at
                        .map(|r| ((r - s.at).num_seconds() as f64 / 3600.0 * 10.0).round() / 10.0),
                    coins: n,
                    alive_24h: a,
                    dying_24h: d,
                    dead_24h: x,
                });
            }
        }
    }
    out
}

/// One source's numbers.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SourceStat {
    pub source: String,
    pub label: String,
    pub tries: usize,
    pub hits: usize,
    pub pump_first: usize,
    pub no_rise: usize,
    pub waiting: usize,
    /// The median lead of the hits (hours), and the middle half.
    pub lead_hours: Option<f64>,
    pub lead_low: Option<f64>,
    pub lead_high: Option<f64>,
    pub coins: i32,
    pub alive_24h: i32,
    pub dying_24h: i32,
    pub dead_24h: i32,
    pub known_24h: i32,
    pub words: String,
}

fn quantile(sorted: &[f64], q: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let pos = q * (sorted.len() - 1) as f64;
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    let v = sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo as f64);
    Some((v * 10.0).round() / 10.0)
}

/// Each source's numbers from its tries (sources with none left out), in
/// the sources' order.
pub fn stats(tries: &[Try], window_h: i64) -> Vec<SourceStat> {
    let mut out = vec![];
    for s in sources::SOURCES {
        let ts: Vec<&Try> = tries.iter().filter(|t| t.source == s.name).collect();
        if ts.is_empty() {
            continue;
        }
        let count = |o: &str| ts.iter().filter(|t| t.outcome == o).count();
        let (hits, pump_first, no_rise, waiting) = (
            count("hit"),
            count("pump_first"),
            count("no_rise"),
            count("waiting"),
        );
        let tries_n = hits + pump_first + no_rise;
        let mut leads: Vec<f64> = ts
            .iter()
            .filter(|t| t.outcome == "hit")
            .filter_map(|t| t.lead_hours)
            .collect();
        leads.sort_by(|a, b| a.total_cmp(b));
        let sum = |f: fn(&Try) -> i32| {
            ts.iter()
                .filter(|t| t.outcome == "hit")
                .map(|t| f(t))
                .sum::<i32>()
        };
        let (coins, alive, dying, dead) = (
            sum(|t| t.coins),
            sum(|t| t.alive_24h),
            sum(|t| t.dying_24h),
            sum(|t| t.dead_24h),
        );
        let mut st = SourceStat {
            source: s.name.into(),
            label: s.label.into(),
            tries: tries_n,
            hits,
            pump_first,
            no_rise,
            waiting,
            lead_hours: quantile(&leads, 0.5),
            lead_low: quantile(&leads, 0.25),
            lead_high: quantile(&leads, 0.75),
            coins,
            alive_24h: alive,
            dying_24h: dying,
            dead_24h: dead,
            known_24h: alive + dying + dead,
            words: String::new(),
        };
        st.words = source_words(&st, window_h);
        out.push(st);
    }
    out
}

fn times(n: usize) -> String {
    if n == 1 {
        "once".into()
    } else {
        format!("{n} times")
    }
}

/// A source's line of the memo.
pub fn source_words(s: &SourceStat, window_h: i64) -> String {
    let l = &s.label;
    if s.tries == 0 {
        return format!(
            "{l}: {} signal{} too recent to judge.",
            s.waiting,
            if s.waiting == 1 { "" } else { "s" }
        );
    }
    if s.tries < MIN_TRIES {
        return format!("{l}: too few signals to say yet ({} judged).", s.tries);
    }
    let first = if s.pump_first > 0 {
        format!("; Pump rose first {}", times(s.pump_first))
    } else {
        String::new()
    };
    let mut w = if s.hits == 0 {
        format!(
            "{l}: none of its {} signals was followed by a rise on Pump within {window_h} hours{first}.",
            s.tries
        )
    } else if s.tries < MIN_RATE_TRIES {
        // Counts only: no rate and no usual lead from so few (TM-80).
        format!(
            "{l}: came first {} of {} times{first}; too few signals for a rate (from {MIN_RATE_TRIES}).",
            s.hits, s.tries
        )
    } else {
        let mid = match (s.lead_low, s.lead_high) {
            (Some(a), Some(b)) if s.hits >= 4 && b - a >= 1.0 => {
                format!(" (middle half {}–{})", span_words(a), span_words(b))
            }
            _ => String::new(),
        };
        format!(
            "{l}: came first {} of {} times ({}%), usually {} ahead{mid}{first}.",
            s.hits,
            s.tries,
            ((s.hits as f64 / s.tries as f64) * 100.0).round() as i64,
            span_words(s.lead_hours.unwrap_or(0.0))
        )
    };
    if s.hits > 0 && s.known_24h > 0 {
        w.push_str(&format!(
            " Coins in those narratives: {} of {} alive at 24 hours (kept at least half their pool's starting SOL).",
            s.alive_24h, s.known_24h
        ));
    }
    w
}

/// The research memo: (title, text).
pub fn memo(
    stats: &[SourceStat],
    window_days: i64,
    window_h: i64,
    threshold: i64,
    at: DateTime<Utc>,
) -> (String, String) {
    let title = format!(
        "Which outside signals came before Pump's narratives ({window_days} days to {})",
        day(at)
    );
    let mut parts = vec![format!(
        "How it's counted: for each narrative, each source's first signal (a trend that named it, or a rise in its news count or Wikipedia views) is set against the first time that narrative's participation on Pump reached {threshold} within {window_h} hours (distinct creators plus organic buyers in each coin's first hour). A signal came first when that rise followed within {window_h} hours."
    )];
    let mut ranked: Vec<&SourceStat> = stats.iter().collect();
    ranked.sort_by(|a, b| b.tries.cmp(&a.tries).then(b.hits.cmp(&a.hits)));
    let lines: Vec<String> = ranked.iter().map(|s| s.words.clone()).collect();
    if lines.is_empty() {
        parts.push("No signal has been judged yet.".into());
    } else {
        parts.push(lines.join("\n"));
    }
    parts.push("Past results from what the brain stored; not a forecast and not advice.".into());
    (title, parts.join("\n\n"))
}

/// A ballot suggestion from the numbers: the source with the most judged
/// signals (at least [`MIN_RATE_TRIES`]: TM-80), as a research question.
pub fn ballot(stats: &[SourceStat], window_days: i64) -> Option<String> {
    let best = stats
        .iter()
        .filter(|s| s.tries >= MIN_RATE_TRIES)
        .max_by(|a, b| a.tries.cmp(&b.tries).then(a.hits.cmp(&b.hits)))?;
    let text = format!(
        "Research: which outside signals come before Pump narratives with real buyers? In the last {window_days} days {} came first {} of {} times. What kinds of trends were they, and how did those coins do?",
        best.label, best.hits, best.tries
    );
    (text.chars().count() <= 280).then_some(text)
}

/// Every active cultural tag's signals from `since` on: its trends and its
/// series' rises, oldest first.
pub async fn signals_by_tag(
    svc: &Service,
    since: DateTime<Utc>,
) -> anyhow::Result<HashMap<String, Vec<Signal>>> {
    let pg = &svc.store.pg;
    let mut out: HashMap<String, Vec<Signal>> = HashMap::new();
    for t in store::culture_signals(pg, since).await? {
        out.entry(t.slug.clone()).or_default().push(Signal {
            source: t.source,
            at: t.signal_at,
            title: t.title,
            url: t.url,
            kind: "trend",
        });
    }
    let series = store::all_series(pg, since - Duration::days(RISE_BASE_DAYS)).await?;
    let mut by: BTreeMap<String, Vec<SeriesPoint>> = BTreeMap::new();
    for p in series {
        by.entry(p.slug.clone()).or_default().push(p);
    }
    for (slug, ps) in by {
        for s in series_rises(&ps).into_iter().filter(|s| s.at >= since) {
            out.entry(slug.clone()).or_default().push(s);
        }
    }
    for v in out.values_mut() {
        v.sort_by_key(|s| s.at);
    }
    Ok(out)
}

/// One tag's signals from `since` on (its page).
pub async fn tag_signals(
    svc: &Service,
    slug: &str,
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<Signal>> {
    let pg = &svc.store.pg;
    let mut out: Vec<Signal> = store::tag_trends(pg, slug, since, 500)
        .await?
        .into_iter()
        .map(|t| Signal {
            source: t.source,
            at: t.signal_at,
            title: t.title,
            url: t.url,
            kind: "trend",
        })
        .collect();
    let series = store::series(pg, slug, since - Duration::days(RISE_BASE_DAYS)).await?;
    out.extend(series_rises(&series).into_iter().filter(|s| s.at >= since));
    out.sort_by_key(|s| s.at);
    Ok(out)
}

/// Hourly (or `force`): every cultural tag with coins gets its order of
/// events stored.
pub async fn orders_pass(
    svc: &Service,
    _cfg: &Cfg,
    now: DateTime<Utc>,
    force: bool,
) -> anyhow::Result<usize> {
    let pg = &svc.store.pg;
    let cursor = "culture:orders";
    let hour = now.format("%Y-%m-%dT%H").to_string();
    if !force && mb_store::community::cursor(pg, cursor).await?.as_deref() == Some(hour.as_str()) {
        return Ok(0);
    }
    mb_store::community::set_cursor(pg, cursor, &hour).await?;
    let firsts = store::first_coins(pg).await?;
    let signals = signals_by_tag(svc, now - Duration::days(ORDER_DAYS)).await?;
    let since = store::radar_since(pg).await?;
    let none = vec![];
    let mut n = 0;
    for (slug, mint, at) in &firsts {
        if let Some(o) = order(
            slug,
            signals.get(slug).unwrap_or(&none),
            Some((mint, *at)),
            since,
            now,
        ) {
            store::put_order(pg, &o).await?;
            n += 1;
        }
    }
    Ok(n)
}

/// The run's JSON: its settings, each source's numbers, every try.
pub fn results_json(
    cfg: &Cfg,
    stats: &[SourceStat],
    tries: &[Try],
    from: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Value {
    json!({
        "format": "mb-culture-leads/1",
        "from": from.timestamp_millis(),
        "to": now.timestamp_millis(),
        "window_days": cfg.lead_days,
        "lead_window_h": cfg.lead_window_h,
        "rise_participation": cfg.rise_participation,
        "min_tries": MIN_TRIES,
        "min_rate_tries": MIN_RATE_TRIES,
        "sources": stats,
        "tries": tries.iter().take(1000).map(|t| json!({
            "slug": t.slug, "source": t.source, "at": t.at.timestamp_millis(), "title": t.title,
            "outcome": t.outcome, "rise_at": t.rise_at.map(|r| r.timestamp_millis()),
            "lead_hours": t.lead_hours, "coins": t.coins, "alive_24h": t.alive_24h,
            "dying_24h": t.dying_24h, "dead_24h": t.dead_24h,
        })).collect::<Vec<_>>(),
    })
}

/// Once a UTC day after 02:00 (or `force`): which signals lead, stored with
/// its memo and ballot suggestion. The run's id, or `None` when nothing
/// was due or there was nothing to judge.
pub async fn run_pass(
    svc: &Service,
    cfg: &Cfg,
    now: DateTime<Utc>,
    force: bool,
) -> anyhow::Result<Option<i64>> {
    let pg = &svc.store.pg;
    let cursor = "culture:run";
    let today = now.date_naive().to_string();
    if !force
        && (now - super::day_start(now) < Duration::hours(2)
            || mb_store::community::cursor(pg, cursor).await?.as_deref() == Some(today.as_str()))
    {
        return Ok(None);
    }
    mb_store::community::set_cursor(pg, cursor, &today).await?;
    let window = Duration::hours(cfg.lead_window_h.max(1));
    let from = now - Duration::days(cfg.lead_days.max(1));
    let signals = signals_by_tag(svc, from - window).await?;
    if signals.is_empty() {
        return Ok(None);
    }
    let mut coins: HashMap<String, Vec<LeadCoin>> = HashMap::new();
    for c in store::lead_coins(pg, from - window * 2, now).await? {
        coins.entry(c.slug.clone()).or_default().push(c);
    }
    let ts = tries(&signals, &coins, from, now, window, cfg.rise_participation);
    if ts.is_empty() {
        return Ok(None);
    }
    let st = stats(&ts, cfg.lead_window_h);
    let results = results_json(cfg, &st, &ts, from, now);
    let (title, text) = memo(
        &st,
        cfg.lead_days,
        cfg.lead_window_h,
        cfg.rise_participation,
        now,
    );
    let ballot = ballot(&st, cfg.lead_days);
    let ev = svc
        .store
        .evidence
        .put(NewEvidence {
            source: "community_culture",
            endpoint: "leads",
            params: json!({"day": today}),
            status: 200,
            fetched_at: now,
            latency_ms: None,
            items: ts.len().min(i32::MAX as usize) as i32,
            bytes: &serde_json::to_vec(&results)?,
        })
        .await
        .ok()
        .map(|h| h.to_vec());
    let id = store::put_run(
        pg,
        now,
        cfg.lead_days as i32,
        &results,
        &title,
        &text,
        ballot.as_deref(),
        ev.as_deref(),
    )
    .await?;
    Ok(Some(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn t(d: u32, h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, d, h, 0, 0).unwrap()
    }

    fn sig(source: &str, at: DateTime<Utc>) -> Signal {
        Signal {
            source: source.into(),
            at,
            title: format!("{source} title"),
            url: None,
            kind: "trend",
        }
    }

    fn coin(
        slug: &str,
        mint: &str,
        at: DateTime<Utc>,
        creator: &str,
        organic: i32,
        at_24h: Option<&str>,
    ) -> LeadCoin {
        LeadCoin {
            slug: slug.into(),
            mint: mint.into(),
            started_at: at,
            creator_key: Some(creator.into()),
            organic_est: Some(organic),
            buyers_state: "done".into(),
            at_1h: None,
            at_24h: at_24h.map(String::from),
        }
    }

    #[test]
    fn rises_are_found_against_their_base() {
        let path = format!(
            "{}/tests/fixtures/community/culture/wikipedia-article-avengers.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let pts = sources::wikipedia_daily(&v);
        // The real views: a first rise on Nov 23 (116,097 against 38,467),
        // then the release week from Dec 15 (595,017 against 115,046).
        assert_eq!(
            rises(&pts, floor("wikipedia")),
            vec![
                Utc.with_ymd_and_hms(2026, 11, 23, 0, 0, 0).unwrap(),
                Utc.with_ymd_and_hms(2026, 12, 15, 0, 0, 0).unwrap()
            ]
        );
        let path = format!(
            "{}/tests/fixtures/community/culture/gdelt-timeline.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(rises(&sources::gdelt(&v), floor("gdelt")), vec![t(16, 22)]);
        // Too little history, or under the floor: nothing.
        assert!(rises(&[(t(1, 0), 1.0), (t(2, 0), 50.0)], 1.0).is_empty());
        assert!(
            rises(
                &[
                    (t(1, 0), 1.0),
                    (t(2, 0), 1.0),
                    (t(3, 0), 1.0),
                    (t(4, 0), 5.0)
                ],
                10.0
            )
            .is_empty()
        );
    }

    #[test]
    fn pump_rises_count_people_not_launches() {
        let w = Duration::hours(72);
        // One creator launching five coins with no buyers never rises.
        let spam: Vec<LeadCoin> = (0..5)
            .map(|i| coin("x", &format!("m{i}"), t(10, i), "same", 0, None))
            .collect();
        assert!(pump_rises(&spam, w, 20).is_empty());
        // Distinct creators and organic buyers within 72 hours reach 20.
        let cs = vec![
            coin("x", "a", t(17, 6), "c1", 5, Some("alive")),
            coin("x", "b", t(17, 12), "c2", 6, Some("dead")),
            coin("x", "c", t(18, 0), "c3", 7, Some("alive")),
        ];
        assert_eq!(pump_rises(&cs, w, 20), vec![t(18, 0)]);
        // Buyers not read yet don't count.
        let mut unread = cs.clone();
        unread[2].buyers_state = "pending".into();
        assert!(pump_rises(&unread, w, 20).is_empty());
        // REV-F13: once the window has emptied, a later rise is a new one,
        // even when its first coin alone crosses the line.
        let again = vec![
            coin("x", "x1", t(1, 0), "k1", 25, None),
            coin("x", "x2", t(10, 0), "k2", 25, None),
        ];
        assert_eq!(pump_rises(&again, w, 20), vec![t(1, 0), t(10, 0)]);
        // Still inside the window: one rise, not two.
        let held = vec![
            coin("x", "x1", t(1, 0), "k1", 25, None),
            coin("x", "x2", t(2, 0), "k2", 25, None),
        ];
        assert_eq!(pump_rises(&held, w, 20), vec![t(1, 0)]);
    }

    #[test]
    fn the_order_says_which_came_first_and_by_how_much() {
        let signals = vec![
            sig(
                "wikipedia",
                Utc.with_ymd_and_hms(2026, 11, 23, 0, 0, 0).unwrap(),
            ),
            sig("wikipedia", t(15, 0)),
            sig("bluesky", t(16, 22)),
        ];
        let since = Some(Utc.with_ymd_and_hms(2026, 11, 1, 0, 0, 0).unwrap());
        let o = order(
            "avengers-doomsday",
            &signals,
            Some(("mint1", t(17, 6))),
            since,
            t(20, 12),
        )
        .unwrap();
        // The run that led into the first coin began Dec 15 (Nov 23's is
        // a run of its own, 22 days earlier).
        assert_eq!(o.culture_at, Some(t(15, 0)));
        assert_eq!(o.lead_hours, Some(54.0));
        assert!(o.words.starts_with("Culture first, as the radar saw it: it first saw Wikipedia show “wikipedia title” on Dec 15 (Wikipedia counts views by the day), 54 hours before"), "{}", o.words);
        assert!(
            o.words
                .ends_with("(the radar has been reading since Nov 1)."),
            "{}",
            o.words
        );
        // Pump first.
        let o = order(
            "x",
            &[sig("bluesky", t(18, 6))],
            Some(("m", t(17, 6))),
            since,
            t(20, 12),
        )
        .unwrap();
        assert_eq!(o.lead_hours, Some(-24.0));
        assert!(o.words.starts_with("Pump first, as the radar saw it: the first coin with real trading came on Dec 17, 06:00 UTC, 24 hours before"), "{}", o.words);
        // TM-80: a first coin from before the radar read anything is never
        // "Pump first".
        let o = order(
            "x",
            &[sig("bluesky", t(18, 6))],
            Some(("m", t(17, 6))),
            Some(t(18, 0)),
            t(20, 12),
        )
        .unwrap();
        assert_eq!((o.lead_hours, o.culture_at), (None, None));
        assert_eq!(
            o.words,
            "Its first coin with real trading on Pump came on Dec 17, 06:00 UTC, before the radar started reading on Dec 18, so which came first isn't known."
        );
        // Together; no signal; no coin.
        let o = order(
            "x",
            &[sig("bluesky", t(17, 6))],
            Some(("m", t(17, 6))),
            since,
            t(20, 12),
        )
        .unwrap();
        assert!(o.words.starts_with("Together:"));
        let o = order("x", &[], Some(("m", t(17, 6))), since, t(20, 12)).unwrap();
        assert_eq!(o.culture_at, None);
        assert!(o.words.starts_with("No outside signal"));
        assert!(order("x", &signals, None, since, t(20, 12)).is_none());
        assert_eq!(span_words(0.4), "under an hour");
        assert_eq!(span_words(-30.2), "30 hours");
        assert_eq!(span_words(100.0), "4 days");
    }

    #[test]
    fn tries_hits_and_the_memo() {
        let now = t(20, 12);
        let w = Duration::hours(72);
        let mut signals: HashMap<String, Vec<Signal>> = HashMap::new();
        let mut coins: HashMap<String, Vec<LeadCoin>> = HashMap::new();
        // Five tags Google showed first, four followed by a rise.
        for (i, slug) in ["a", "b", "c", "d", "e"].iter().enumerate() {
            let at = t(1 + i as u32 * 2, 0);
            signals.insert(slug.to_string(), vec![sig("google_trends", at)]);
            if i < 4 {
                coins.insert(
                    slug.to_string(),
                    vec![
                        coin(
                            slug,
                            &format!("{slug}1"),
                            at + Duration::hours(10 + i as i64),
                            "k1",
                            10,
                            Some("alive"),
                        ),
                        coin(
                            slug,
                            &format!("{slug}2"),
                            at + Duration::hours(12 + i as i64),
                            "k2",
                            10,
                            Some("dead"),
                        ),
                    ],
                );
            }
        }
        // Pump rose before Bluesky's signal for "f"; a recent one waits.
        signals.insert(
            "f".into(),
            vec![sig("bluesky", t(12, 0)), sig("bluesky", t(19, 6))],
        );
        coins.insert(
            "f".into(),
            vec![coin("f", "f1", t(11, 0), "k", 30, Some("alive"))],
        );
        let ts = tries(&signals, &coins, t(1, 0), now, w, 20);
        let g: Vec<&Try> = ts.iter().filter(|x| x.source == "google_trends").collect();
        assert_eq!(g.len(), 5);
        assert_eq!(g.iter().filter(|x| x.outcome == "hit").count(), 4);
        assert_eq!(g[0].lead_hours, Some(12.0));
        assert_eq!(g[0].coins, 2);
        let b: Vec<&str> = ts
            .iter()
            .filter(|x| x.source == "bluesky")
            .map(|x| x.outcome)
            .collect();
        assert_eq!(b, vec!["pump_first", "waiting"]);
        let st = stats(&ts, 72);
        let gs = st.iter().find(|s| s.source == "google_trends").unwrap();
        assert_eq!((gs.tries, gs.hits, gs.no_rise), (5, 4, 1));
        assert_eq!(gs.lead_hours, Some(13.5));
        assert_eq!((gs.alive_24h, gs.known_24h), (4, 8));
        // TM-80: from 5 tries, counts only: no rate, no usual lead.
        assert_eq!(
            gs.words,
            "Google Trends: came first 4 of 5 times; too few signals for a rate (from 20). Coins in those narratives: 4 of 8 alive at 24 hours (kept at least half their pool's starting SOL)."
        );
        assert!(!gs.words.contains('%') && !gs.words.contains("usually"));
        // From 20 tries: the rate and the usual lead.
        let mut many = gs.clone();
        many.tries = 20;
        many.hits = 9;
        many.no_rise = 11;
        assert_eq!(
            source_words(&many, 72),
            "Google Trends: came first 9 of 20 times (45%), usually 14 hours ahead (middle half 13 hours–14 hours). Coins in those narratives: 4 of 8 alive at 24 hours (kept at least half their pool's starting SOL)."
        );
        let bs = st.iter().find(|s| s.source == "bluesky").unwrap();
        assert_eq!((bs.tries, bs.pump_first, bs.waiting), (1, 1, 1));
        assert_eq!(bs.words, "Bluesky: too few signals to say yet (1 judged).");
        let (title, text) = memo(&st, 30, 72, 20, now);
        assert_eq!(
            title,
            "Which outside signals came before Pump's narratives (30 days to Dec 20)"
        );
        assert!(text.contains("Google Trends: came first 4 of 5"));
        assert!(text.ends_with("not a forecast and not advice."));
        for w in [" buy ", " sell ", "should", "will rise", "guarantee"] {
            assert!(!text.to_lowercase().contains(w), "{w}");
        }
        // TM-80: no ballot suggestion from 5 tries; from 20, one.
        assert!(ballot(&st, 30).is_none());
        let mut st20 = st.clone();
        st20[0].tries = 20;
        st20[0].hits = 9;
        let b = ballot(&st20, 30).unwrap();
        assert!(b.contains("Google Trends came first 9 of 20 times"));
        assert!(b.chars().count() <= 280 && !b.contains("http"));
        // Too few anywhere: no ballot.
        assert_eq!(st[1].source, "bluesky");
        assert!(ballot(&st[1..], 30).is_none());
    }
}
