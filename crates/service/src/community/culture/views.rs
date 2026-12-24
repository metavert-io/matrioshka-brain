//! The radar's JSON (the routes in `http` serve it; `mb culture` prints it):
//!
//! - A tag's culture ([`tag_culture`], `mb-culture-tag/1`, the contract
//!   between the wave-2 streams): `{slug, days, signals: [{source, title,
//!   url, at, value, unit, evidence}], pump: [{day, organic_buyers,
//!   graduations, coins}], order: {culture_at, pump_at, lead_hours, words} |
//!   null, sources: [{source, lead_hours, hits, tries}]}`; additive fields:
//!   the tag, each signal's `kind` (`trend`, `series`) and `rise`, the
//!   order's source and title, each source's label and this tag's own lead,
//!   the run's `min_tries` (fewer signals judged: too few to say), the
//!   phenomenon.
//! - Trends ([`trends`], `mb-culture-trends/1`): `{trends: [{id, title,
//!   source, at, value, tags}]}` plus each one's link, unit and place.
//! - The overview ([`overview`], `mb-culture/1`): every source (on, why
//!   not, its cap and reads today, its last read), today's counts, the
//!   latest run's numbers and memo with its ballot suggestion, the newest
//!   clusters.
//! - Memos ([`memos`]) and new clusters ([`emerging`]).
//!
//! Times are epoch milliseconds (UTC), days `YYYY-MM-DD`. Titles pass the
//! name filter (`names::scrub`; the JSON layer scrubs again). No wallet and
//! no account handle appears, but an outside title (a search term, a
//! headline, a video's or post's title) can name a person in the news, as
//! its source does (TM-81): the owner hides a trend or a phenomenon line
//! with `mb culture hide`, and a hidden one leaves every page and the
//! radar's numbers.

use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use mb_store::community_culture::{self as store, Order, Phenomenon, Run};
use mb_store::community_narratives::{self as tags_store, TagRef};
use serde_json::{Value, json};

use super::leads::{self, Signal};
use super::read::{kind, off_why};
use super::{Cfg, Keys, sources};
use crate::Service;
use crate::community::graduations::hex;
use crate::community::names;

fn ms(t: DateTime<Utc>) -> i64 {
    t.timestamp_millis()
}

fn title(t: &str) -> String {
    names::scrub(t).into_owned()
}

fn order_json(o: &Order) -> Value {
    json!({
        "culture_at": o.culture_at.map(ms),
        "pump_at": o.pump_at.map(ms),
        "lead_hours": o.lead_hours,
        "words": o.words,
        "culture_source": o.culture_source,
        "culture_title": o.culture_title.as_deref().map(title),
        "culture_url": o.culture_url,
    })
}

fn phenomenon_json(p: Option<&Phenomenon>) -> Value {
    match p {
        Some(p) if p.state == "done" => json!({"words": p.words, "at": ms(p.at)}),
        _ => Value::Null,
    }
}

/// The latest run, if any.
async fn latest_run(svc: &Service) -> anyhow::Result<Option<Run>> {
    Ok(store::runs(&svc.store.pg, 1).await?.into_iter().next())
}

/// A tag's culture (see the module doc), `None` for no such active tag.
pub async fn tag_culture(
    svc: &Service,
    slug: &str,
    days: i64,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<Value>> {
    let pg = &svc.store.pg;
    let Some(tag) = tags_store::tag(pg, slug).await? else {
        return Ok(None);
    };
    if tag.status != "active" {
        return Ok(None);
    }
    let days = days.clamp(1, 90);
    let since = now - Duration::days(days);
    let mut signals: Vec<(DateTime<Utc>, Value)> = vec![];
    for t in store::tag_trends(pg, slug, since, 300).await? {
        signals.push((
            t.signal_at,
            json!({
                "source": t.source, "label": sources::label(&t.source), "kind": "trend",
                "title": title(&t.title), "url": t.url, "at": ms(t.signal_at),
                "value": t.peak_value, "unit": t.unit, "rank": t.best_rank, "rise": false,
                "evidence": t.evidence.as_deref().map(hex),
            }),
        ));
    }
    // Series by day (a news count summed, Wikipedia's views as they are),
    // each day marked when a rise began in it.
    let series = store::series(pg, slug, since - Duration::days(leads::RISE_BASE_DAYS)).await?;
    let rises = leads::series_rises(&series);
    let mut by_day: HashMap<(String, NaiveDate), (f64, &store::SeriesPoint)> = HashMap::new();
    for p in series.iter().filter(|p| p.at >= since) {
        let e = by_day
            .entry((p.source.clone(), p.at.date_naive()))
            .or_insert((0.0, p));
        e.0 += p.value;
    }
    let mut days_list: Vec<_> = by_day.into_iter().collect();
    days_list.sort_by(|a, b| a.0.cmp(&b.0));
    for ((source, d), (value, p)) in days_list {
        let at = d.and_hms_opt(0, 0, 0).map(|x| x.and_utc()).unwrap_or(p.at);
        let rise = rises
            .iter()
            .any(|r| r.source == source && r.at.date_naive() == d);
        signals.push((
            at,
            json!({
                "source": source, "label": sources::label(&source), "kind": "series",
                "title": title(&p.title), "url": p.url, "at": ms(at), "value": value,
                "unit": format!("{}_per_day", p.unit), "rise": rise,
                "evidence": p.evidence.as_deref().map(hex),
            }),
        ));
    }
    signals.sort_by_key(|s| s.0);
    let today = now.date_naive();
    let pump: Vec<Value> = tags_store::stats_days(
        pg,
        slug,
        today - Duration::days(days - 1),
        today,
    )
    .await?
    .iter()
    .map(|d| {
        json!({"day": d.day.to_string(), "organic_buyers": d.buyers, "graduations": d.graduations,
                   "coins": d.coins, "creators": d.creators, "participation": d.participation})
    })
    .collect();
    // The order of events, from everything stored about the tag.
    let order = if tag.kind == "culture" {
        let sigs = leads::tag_signals(svc, slug, now - Duration::days(leads::ORDER_DAYS)).await?;
        let first = store::first_coin(pg, slug).await?;
        leads::order(
            slug,
            &sigs,
            first.as_ref().map(|f| (f.1.as_str(), f.2)),
            store::radar_since(pg).await?,
            now,
        )
    } else {
        None
    };
    // Each source that signalled this tag, with its record in the latest run.
    let run = latest_run(svc).await?;
    let mut srcs: Vec<String> = signals
        .iter()
        .filter_map(|s| s.1["source"].as_str().map(String::from))
        .collect();
    srcs.sort_by_key(|s| sources::SOURCES.iter().position(|x| x.name == s));
    srcs.dedup();
    let stat = |s: &str| -> Option<&Value> {
        run.as_ref()?.results["sources"]
            .as_array()?
            .iter()
            .find(|x| x["source"] == s)
    };
    let mine = |s: &str| -> Option<f64> {
        run.as_ref()?.results["tries"]
            .as_array()?
            .iter()
            .find(|t| t["slug"] == slug && t["source"] == s && t["outcome"] == "hit")?["lead_hours"]
            .as_f64()
    };
    let sources_json: Vec<Value> = srcs
        .iter()
        .map(|s| {
            let st = stat(s);
            json!({
                "source": s, "label": sources::label(s),
                "lead_hours": st.and_then(|x| x["lead_hours"].as_f64()),
                "hits": st.and_then(|x| x["hits"].as_u64()).unwrap_or(0),
                "tries": st.and_then(|x| x["tries"].as_u64()).unwrap_or(0),
                "this_lead_hours": mine(s),
            })
        })
        .collect();
    let ph = store::phenomena(pg, &[slug.to_string()]).await?;
    Ok(Some(json!({
        "format": "mb-culture-tag/1",
        "slug": slug,
        "days": days,
        "tag": tag.json(),
        "signals": signals.into_iter().map(|s| s.1).collect::<Vec<_>>(),
        "pump": pump,
        "order": order.as_ref().map(order_json),
        "sources": sources_json,
        // Below this many signals judged a source's record is too few to say.
        "min_tries": run.as_ref().and_then(|r| r.results["min_tries"].as_u64()),
        // Below this many, no usual lead or rate is said (TM-80).
        "min_rate_tries": super::leads::MIN_RATE_TRIES,
        "phenomenon": phenomenon_json(ph.get(slug)),
        "notes": "Outside signals are what the brain read from each source while it watched; Wikipedia counts views by the day. Pump's side counts organic buyers in each coin's first hour after graduating.",
    })))
}

fn tags_json(v: Option<&Vec<TagRef>>) -> Vec<Value> {
    let mut v: Vec<TagRef> = v.cloned().unwrap_or_default();
    v.sort_by_key(|t| (t.layer != "big") as u8);
    v.iter().map(TagRef::json).collect()
}

/// Trends seen in the last `hours` (1–168), the newest signal first.
pub async fn trends(
    svc: &Service,
    hours: i64,
    source: Option<&str>,
    now: DateTime<Utc>,
) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let hours = hours.clamp(1, 168);
    let rows = store::trends_since(pg, now - Duration::hours(hours), source, 300).await?;
    let ids: Vec<String> = rows.iter().map(|t| t.id.to_string()).collect();
    let tags = tags_store::tag_refs(pg, "trend", &ids).await?;
    Ok(json!({
        "format": "mb-culture-trends/1",
        "hours": hours,
        "trends": rows.iter().map(|t| json!({
            "id": t.id,
            "title": title(&t.title),
            "source": t.source,
            "label": sources::label(&t.source),
            "at": ms(t.signal_at),
            "value": t.last_value,
            "peak": t.peak_value,
            "unit": t.unit,
            "rank": t.best_rank,
            "url": t.url,
            "first_seen": ms(t.first_seen),
            "last_seen": ms(t.last_seen),
            "tags": tags_json(tags.get(&t.id.to_string())),
        })).collect::<Vec<_>>(),
    }))
}

fn run_json(r: &Run) -> Value {
    json!({
        "id": r.id, "at": ms(r.at), "day": r.day.to_string(), "title": r.memo_title,
        "text": r.memo, "ballot": r.ballot, "evidence": r.evidence.as_deref().map(hex),
    })
}

/// The overview (see the module doc).
pub async fn overview(
    svc: &Service,
    cfg: &Cfg,
    keys: &Keys,
    now: DateTime<Utc>,
) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let reads = store::source_reads(pg, super::day_start(now)).await?;
    let mut list = vec![];
    for s in sources::SOURCES {
        let why = off_why(cfg, keys, s.name);
        let used =
            mb_store::community_narratives::outside_count(pg, now.date_naive(), &kind(s.name))
                .await?;
        let r = reads.iter().find(|r| r.source == s.name);
        list.push(json!({
            "source": s.name, "label": s.label, "what": s.what,
            "kind": if s.kind == sources::Kind::List { "list" } else { "series" },
            "on": why.is_none(), "why": why, "cap": cfg.cap(s.name), "reads_today": used,
            "last_at": r.and_then(|r| r.last_at).map(ms),
            "last_ok_at": r.and_then(|r| r.last_ok_at).map(ms),
            "last_items": r.and_then(|r| r.last_items),
            "last_error": r.and_then(|r| r.last_error.clone()),
        }));
    }
    let today = super::day_start(now);
    let new_today: i64 = sqlx::query_scalar(
        "SELECT count(*)::int8 FROM community_culture_trends WHERE first_seen >= $1",
    )
    .bind(today)
    .fetch_one(pg)
    .await?;
    let linked_today = store::links_since(pg, today).await?;
    let run = latest_run(svc).await?;
    let leads_json = run.as_ref().map(|r| {
        json!({
            "at": ms(r.at), "day": r.day.to_string(), "window_days": r.window_days,
            "lead_window_h": r.results["lead_window_h"], "rise_participation": r.results["rise_participation"],
            "min_tries": r.results["min_tries"], "min_rate_tries": super::leads::MIN_RATE_TRIES,
            "sources": r.results["sources"],
        })
    });
    let em = emerging(svc, 14, now).await?;
    Ok(json!({
        "format": "mb-culture/1",
        "at": ms(now),
        "sources": list,
        "today": {"new_trends": new_today, "linked": linked_today},
        "leads": leads_json,
        "memo": run.as_ref().map(run_json),
        "emerging": em["clusters"].as_array().map(|a| a.iter().take(5).cloned().collect::<Vec<_>>()).unwrap_or_default(),
        "not_built": "A list of what is trending in culture with no coins with real buyers yet isn't shown: it would read close to a tip.",
    }))
}

/// The memos, newest first.
pub async fn memos(svc: &Service, limit: i64) -> anyhow::Result<Value> {
    let rs = store::memo_runs(&svc.store.pg, limit.clamp(1, 60)).await?;
    Ok(
        json!({"format": "mb-culture-memos/1", "memos": rs.iter().map(run_json).collect::<Vec<_>>()}),
    )
}

/// New clusters of coins (cultural tags whose first coin came in the last
/// `days`), with their phenomenon and order of events.
pub async fn emerging(svc: &Service, days: i64, now: DateTime<Utc>) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let days = days.clamp(1, 28);
    let cl = store::new_clusters(pg, now - Duration::days(days), 1, 30).await?;
    let slugs: Vec<String> = cl.iter().map(|c| c.slug.clone()).collect();
    let ph = store::phenomena(pg, &slugs).await?;
    let orders = store::orders(pg, &slugs).await?;
    let tags = tags_store::tags(pg, false).await?;
    Ok(json!({
        "format": "mb-culture-emerging/1",
        "days": days,
        "clusters": cl.iter().filter_map(|c| {
            let t = tags.iter().find(|t| t.slug == c.slug)?;
            Some(json!({
                "tag": t.json(),
                "first_at": ms(c.first_at),
                "coins": c.coins, "creators": c.creators, "organic_buyers": c.buyers,
                "phenomenon": phenomenon_json(ph.get(&c.slug)),
                "order": orders.get(&c.slug).map(order_json),
            }))
        }).collect::<Vec<_>>(),
    }))
}

/// A tag's signals as the CLI prints them (and tests read): the same as
/// `tag_culture`'s order input.
pub fn signal_json(s: &Signal) -> Value {
    json!({"source": s.source, "at": ms(s.at), "title": title(&s.title), "url": s.url, "kind": s.kind})
}
