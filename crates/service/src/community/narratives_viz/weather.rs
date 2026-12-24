//! The narrative weather (`mb-narratives-weather/1`): each big narrative's
//! share of the people taking part on Pump, day by day (UTC, the day each
//! coin started trading) over the last `days` (7–56, default 28; today so
//! far last), so a narrative swelling or fading shows as its band widening
//! or narrowing. People per day are the `narrative_stats` view's
//! participation (distinct creators that day plus organic first-hour
//! buyers); Pump overall a day is the sum over the big narratives (every
//! coin has one). A day with nobody counted has no shares (null).

use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use mb_store::community_narratives as narr;
use mb_store::community_narratives_viz::{self as store, DayPeople};
use serde_json::{Value, json};

use crate::Service;
use crate::community::narratives::views::PARTICIPATION_WORDS;

pub const FORMAT: &str = "mb-narratives-weather/1";
pub const DEFAULT_DAYS: i64 = 28;

/// The days from `from` to `to`, oldest first.
pub fn day_list(from: NaiveDate, to: NaiveDate) -> Vec<NaiveDate> {
    let mut out = vec![];
    let mut d = from;
    while d <= to {
        out.push(d);
        d += Duration::days(1);
    }
    out
}

/// Each slug's people per day over `days` (0 on days without coins), and
/// Pump's total per day (the sum over `slugs`).
pub fn grid(rows: &[DayPeople], slugs: &[String], days: &[NaiveDate]) -> (Vec<Vec<i32>>, Vec<i32>) {
    let by: HashMap<(&str, NaiveDate), i32> = rows
        .iter()
        .map(|r| ((r.slug.as_str(), r.day), r.people))
        .collect();
    let people: Vec<Vec<i32>> = slugs
        .iter()
        .map(|s| {
            days.iter()
                .map(|d| by.get(&(s.as_str(), *d)).copied().unwrap_or(0))
                .collect()
        })
        .collect();
    let total = (0..days.len())
        .map(|i| people.iter().map(|p| p[i]).sum())
        .collect();
    (people, total)
}

/// A day's share in percent, one decimal; null on a day with nobody.
pub fn day_share(part: i32, total: i32) -> Option<f64> {
    super::movement::share(part, total)
}

/// The weather over `days` to `at`.
pub async fn weather(svc: &Service, days: i64, at: DateTime<Utc>) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let days = days.clamp(7, 56);
    let to = at.date_naive();
    let from = to - Duration::days(days - 1);
    let list = day_list(from, to);
    let bigs: Vec<narr::Tag> = narr::tags(pg, false)
        .await?
        .into_iter()
        .filter(|t| t.kind == "big")
        .collect();
    let rows = store::big_days(pg, from, to).await?;
    let slugs: Vec<String> = bigs.iter().map(|t| t.slug.clone()).collect();
    let (people, total) = grid(&rows, &slugs, &list);
    let narratives: Vec<Value> = bigs
        .iter()
        .zip(people.iter())
        .filter(|(_, p)| p.iter().any(|x| *x > 0))
        .map(|(t, p)| {
            json!({
                "tag": t.json(),
                "people": p,
                "share": p.iter().zip(total.iter()).map(|(a, b)| day_share(*a, *b)).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({
        "format": FORMAT,
        "at": at.timestamp_millis(),
        "days": days,
        "from": from.to_string(),
        "to": to.to_string(),
        "dates": list.iter().map(|d| d.to_string()).collect::<Vec<_>>(),
        "participation": PARTICIPATION_WORDS,
        "pump": total,
        "narratives": narratives,
        "sources": ["solana"],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_fills_missing_days_and_sums_pump() {
        let d = |day: u32| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        let rows = [
            DayPeople {
                slug: "ai".into(),
                day: d(18),
                people: 30,
                ..Default::default()
            },
            DayPeople {
                slug: "ai".into(),
                day: d(20),
                people: 10,
                ..Default::default()
            },
            DayPeople {
                slug: "animals".into(),
                day: d(18),
                people: 10,
                ..Default::default()
            },
            DayPeople {
                slug: "culture-tag".into(),
                day: d(18),
                people: 99,
                ..Default::default()
            },
        ];
        let days = day_list(d(18), d(20));
        assert_eq!(days.len(), 3);
        let (people, total) = grid(&rows, &["ai".into(), "animals".into()], &days);
        assert_eq!(people, vec![vec![30, 0, 10], vec![10, 0, 0]]);
        assert_eq!(total, vec![40, 0, 10], "only the slugs asked for");
        assert_eq!(day_share(30, 40), Some(75.0));
        assert_eq!(day_share(0, 0), None, "a day with nobody has no shares");
    }
}
