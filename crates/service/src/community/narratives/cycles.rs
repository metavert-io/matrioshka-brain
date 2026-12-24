//! Life cycles (item 17): each tag's stage per UTC day from its
//! participation (distinct creators plus organic buyers, `narrative_stats`)
//! over the days up to it, by a fixed rule ([`stage`]):
//!
//! - fewer than [`MIN_COINS`] coins in the last 28 days: no stage ("too few
//!   coins to say");
//! - `emerging`: its first coins came within the last 7 days;
//! - `growing`: the last 3 days' participation is at least 30% above the 3
//!   days before (or there was none before);
//! - `peaking`: not growing, and within a quarter of its best 3 days in the
//!   last 28;
//! - `fading`: below that.
//!
//! Hourly: today's stage (provisional until the day ends) and yesterday's
//! are recomputed, and any day of the last 28 without a stage is filled in;
//! kept for [`KEEP_DAYS`] days (tracked for weeks).

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use mb_store::community as cs;
use mb_store::community_narratives::{self as store, StageRow};

use crate::Service;

/// Coins in 28 days below which no stage is said.
pub const MIN_COINS: i32 = 3;
/// The window a peak is looked for in.
pub const PEAK_DAYS: i64 = 28;
/// Days a stage is kept.
pub const KEEP_DAYS: i64 = 90;
/// Growing: the last 3 days at least this much of the 3 before.
pub const GROWING: f64 = 1.3;
/// Peaking: the last 3 days at least this share of the best 3 days.
pub const PEAKING: f64 = 0.75;

/// One day of a tag: participation and coins.
pub type Day = (NaiveDate, f64, i32);

fn sum(series: &BTreeMap<NaiveDate, (f64, i32)>, from: NaiveDate, to: NaiveDate) -> (f64, i32) {
    series
        .range(from..=to)
        .fold((0.0, 0), |a, (_, v)| (a.0 + v.0, a.1 + v.1))
}

/// A tag's stage on `day` from its days (see the module doc).
pub fn stage(slug: &str, days: &[Day], day: NaiveDate) -> StageRow {
    let series: BTreeMap<NaiveDate, (f64, i32)> = days
        .iter()
        .filter(|d| d.0 <= day)
        .map(|d| (d.0, (d.1, d.2)))
        .collect();
    let d = |n: i64| day - Duration::days(n);
    let (last3, _) = sum(&series, d(2), day);
    let (prev3, _) = sum(&series, d(5), d(3));
    let (_, coins_28d) = sum(&series, d(PEAK_DAYS - 1), day);
    let (mut peak3, mut peak_day) = (0.0f64, None);
    for i in 0..PEAK_DAYS {
        let end = d(i);
        let (p, _) = sum(&series, end - Duration::days(2), end);
        if p > peak3 {
            (peak3, peak_day) = (p, Some(end));
        }
    }
    let first_day = series.iter().find(|(_, v)| v.1 > 0).map(|(k, _)| *k);
    let n = |x: f64| format!("{}", x.round() as i64);
    let date = |x: NaiveDate| x.format("%b %-d").to_string();
    let (st, words) = if coins_28d < MIN_COINS {
        (
            None,
            format!("Too few coins to say: {coins_28d} in the last {PEAK_DAYS} days."),
        )
    } else if first_day.is_some_and(|f| f >= d(6)) {
        (
            Some("emerging"),
            format!(
                "Emerging: its first coins came on {}; {} took part in the last 3 days.",
                date(first_day.unwrap_or(day)),
                n(last3)
            ),
        )
    } else if last3 > 0.0 && last3 >= GROWING * prev3 {
        let words = if prev3 > 0.0 {
            format!(
                "Growing: {} took part in the last 3 days, {} the 3 days before (+{}%).",
                n(last3),
                n(prev3),
                ((last3 / prev3 - 1.0) * 100.0).round() as i64
            )
        } else {
            format!(
                "Growing: {} took part in the last 3 days, none the 3 days before.",
                n(last3)
            )
        };
        (Some("growing"), words)
    } else if peak3 > 0.0 && last3 >= PEAKING * peak3 {
        (
            Some("peaking"),
            format!(
                "Peaking: {} took part in the last 3 days, near its best 3 days ({}, to {}).",
                n(last3),
                n(peak3),
                date(peak_day.unwrap_or(day))
            ),
        )
    } else {
        let below = if peak3 > 0.0 {
            ((1.0 - last3 / peak3) * 100.0).round() as i64
        } else {
            100
        };
        (
            Some("fading"),
            format!(
                "Fading: {} took part in the last 3 days, {below}% below its best 3 days ({}, to {}).",
                n(last3),
                n(peak3),
                date(peak_day.unwrap_or(day))
            ),
        )
    };
    StageRow {
        slug: slug.to_string(),
        day,
        stage: st.map(String::from),
        last3,
        prev3,
        peak3,
        peak_day,
        first_day,
        coins_28d,
        words,
    }
}

/// Hourly: today's and yesterday's stages, the missing days of the last
/// 28 filled in, old ones pruned. How many stored.
pub async fn pass(svc: &Service, now: DateTime<Utc>) -> anyhow::Result<usize> {
    let pg = &svc.store.pg;
    let cursor = "narratives:cycles";
    let hour = now.format("%Y-%m-%dT%H").to_string();
    if cs::cursor(pg, cursor).await?.as_deref() == Some(hour.as_str()) {
        return Ok(0);
    }
    cs::set_cursor(pg, cursor, &hour).await?;
    let today = now.date_naive();
    let from = today - Duration::days(PEAK_DAYS * 2 + 30);
    let rows = store::stats_all_days(pg, from, today).await?;
    let mut by: HashMap<String, Vec<Day>> = HashMap::new();
    for r in rows {
        by.entry(r.slug.clone())
            .or_default()
            .push((r.day, r.participation as f64, r.coins));
    }
    let tags = store::tags(pg, false).await?;
    let mut n = 0;
    for t in &tags {
        let days = by.get(&t.slug).cloned().unwrap_or_default();
        if days.is_empty() {
            continue;
        }
        let have: Vec<NaiveDate> = store::stages(pg, &t.slug, today - Duration::days(PEAK_DAYS))
            .await?
            .into_iter()
            .map(|s| s.day)
            .collect();
        let first = days.iter().map(|d| d.0).min().unwrap_or(today);
        for i in 0..PEAK_DAYS {
            let day = today - Duration::days(i);
            if day < first {
                break;
            }
            if i < 2 || !have.contains(&day) {
                store::put_stage(pg, &stage(&t.slug, &days, day)).await?;
                n += 1;
            }
        }
    }
    store::prune_stages(pg, today - Duration::days(KEEP_DAYS)).await?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series(vals: &[(f64, i32)]) -> (Vec<Day>, NaiveDate) {
        let d0 = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let v: Vec<Day> = vals
            .iter()
            .enumerate()
            .map(|(i, (p, c))| (d0 + Duration::days(i as i64), *p, *c))
            .collect();
        let last = v.last().unwrap().0;
        (v, last)
    }

    #[test]
    fn stages_follow_participation_over_days() {
        // Few coins: nothing said.
        let (v, d) = series(&[(5.0, 1), (5.0, 1)]);
        let s = stage("x", &v, d);
        assert_eq!(s.stage, None);
        assert!(s.words.contains("Too few coins"), "{}", s.words);
        // New in the last week.
        let mut vals = vec![(0.0, 0); 20];
        vals.extend([(10.0, 2), (20.0, 2), (30.0, 3)]);
        let (v, d) = series(&vals);
        assert_eq!(stage("x", &v, d).stage.as_deref(), Some("emerging"));
        // Rising after its first week.
        let mut vals = vec![(10.0, 1); 10];
        vals.extend([
            (10.0, 1),
            (10.0, 1),
            (10.0, 1),
            (30.0, 3),
            (30.0, 3),
            (30.0, 3),
        ]);
        let (v, d) = series(&vals);
        let s = stage("x", &v, d);
        assert_eq!(s.stage.as_deref(), Some("growing"));
        assert_eq!((s.last3, s.prev3), (90.0, 30.0));
        assert!(s.words.contains("+200%"), "{}", s.words);
        // Flat at its best.
        let (v, d) = series(&[(20.0, 1); 15]);
        assert_eq!(stage("x", &v, d).stage.as_deref(), Some("peaking"));
        // Well below its best.
        let mut vals = vec![(10.0, 1); 5];
        vals.extend([(100.0, 5), (100.0, 5), (100.0, 5)]);
        vals.extend(vec![(10.0, 1); 9]);
        let (v, d) = series(&vals);
        let s = stage("x", &v, d);
        assert_eq!(s.stage.as_deref(), Some("fading"));
        assert_eq!(s.peak3, 300.0);
        assert!(s.words.contains("90% below"), "{}", s.words);
        // A day is judged only on the days up to it.
        let s = stage("x", &v, v[7].0);
        assert_eq!(s.stage.as_deref(), Some("growing"));
    }
}
