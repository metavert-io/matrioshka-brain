//! How the narratives moved (`mb-narratives-movement/1`): each narrative
//! with coins over the last `days` (1–28) against the `days` before.
//!
//! - `people` (distinct creators plus organic first-hour buyers, the
//!   ranking's participation) and `graduations`, now and before;
//! - `share`: each as a share of Pump overall in its window (Pump overall
//!   is the sum over the big narratives, as the ranking counts it), and
//!   `momentum`: how that share moved, in percent of the share before
//!   (`+38` = the share is 1.38 times what it was); null when it had
//!   nothing before (`new`);
//! - `rank` by people now (then coins, then slug, as the ranking orders
//!   them), `rank_prev` the same over the window before, `rank_change`
//!   positive when it moved up; for a big narrative (not "Other") also
//!   `big_rank` and `big_rank_prev`, its places among the big narratives
//!   alone, each over every big narrative with coins in that window (the
//!   ones with none in the newer window included, though they aren't
//!   listed): the Brain Cam broadcast's movers;
//! - `spark`: people per UTC day over the last [`SPARK_DAYS`] days (today
//!   so far last), 0 on days without coins;
//! - `survival` of the newer window's coins at 1 hour and 24 hours (alive:
//!   the pool kept at least half the SOL it graduated with), and the
//!   latest `stage`;
//! - `compare`: whether the window before is read enough to compare with,
//!   per measure ([`comparable`]). The look-back reads older coins newest
//!   first, so a window before can be read only in part; and it reads them
//!   after their first hour, so their buyers are never counted and their
//!   people are creators alone: people compare only once the window before
//!   was read live (`people_by`: by when, [`people_by`]), and never while
//!   graduations don't. Until `compare.people` (or `.graduations`) is true,
//!   that measure's `momentum`, `rank_change` and `new` say little, and the
//!   site says it waits instead of showing them.
//!
//! Only active tags (a tag the model made waits for review unseen, TM-68).

use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use mb_store::community_narratives::{self as narr, Tag};
use mb_store::community_narratives_viz::{self as store, DayPeople, PairStats};
use serde_json::{Value, json};

use crate::Service;
use crate::community::narratives::views::PARTICIPATION_WORDS;

pub const FORMAT: &str = "mb-narratives-movement/1";
/// Days of people each narrative carries for its sparkline.
pub const SPARK_DAYS: i64 = 7;

/// What graduations count, said with them.
pub const GRADUATIONS_WORDS: &str =
    "Coins in the narrative that graduated from pump.fun's curve to a pool in the window.";

/// Read coins the window before needs at least to be compared with: under
/// it a narrative's share swings by whole coins.
pub const COMPARE_MIN_COINS: i32 = 50;
/// ... and at least this percent of the newer window's: the look-back reads
/// newest first, so a window before read in part is its latest days, which
/// pull its shares toward the newer window's and hide the moves.
pub const COMPARE_MIN_PCT: i64 = 50;

/// Whether a window before with `prev` read coins compares with a window
/// of `now` ([`COMPARE_MIN_COINS`], [`COMPARE_MIN_PCT`]).
pub fn comparable(now: i32, prev: i32) -> bool {
    prev >= COMPARE_MIN_COINS && prev as i64 * 100 >= now.max(0) as i64 * COMPARE_MIN_PCT
}

/// Whether each measure compares with the window before: graduations once
/// its coins are read, people once its coins' buyers are counted too (never
/// without graduations: counted coins of a window read only in part would
/// still be its latest days, the bias [`COMPARE_MIN_PCT`] keeps out).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Compare {
    pub people: bool,
    pub graduations: bool,
}

pub fn compare(t: &Totals) -> Compare {
    let graduations = comparable(t.coins_now, t.coins_prev);
    Compare {
        people: graduations && comparable(t.counted_now, t.counted_prev),
        graduations,
    }
}

/// When a whole window before will have been read live (its coins read as
/// they graduated, their first-hour buyers counted): two windows after the
/// first UTC day read live (`live`, `store::live_since`), when that is
/// still ahead of `at`. People compare by then at the latest (earlier once
/// half the window before is counted); the look-back's coins never count
/// their buyers, so reading them doesn't bring it closer.
pub fn people_by(live: Option<NaiveDate>, days: i64, at: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let t = live?.and_hms_opt(0, 0, 0)?.and_utc() + Duration::days(2 * days);
    (t > at).then_some(t)
}

/// "People compare once a whole 7 days before were read live, by Jan 3".
fn live_words(days: i64, by: Option<DateTime<Utc>>) -> String {
    let span = if days == 1 {
        "24 hours".to_string()
    } else {
        format!("{days} days")
    };
    let by = by
        .map(|t| format!(", by {}", t.format("%b %-d")))
        .unwrap_or_default();
    format!("People compare once a whole {span} before were read live{by}")
}

/// Why a measure doesn't compare yet, in plain words (`None` when both do);
/// `by`: when people compare at the latest ([`people_by`]).
pub fn compare_words(days: i64, t: &Totals, by: Option<DateTime<Utc>>) -> Option<String> {
    let c = compare(t);
    let before = if days == 1 {
        "The 24 hours before".to_string()
    } else {
        format!("The {days} days before")
    };
    let these = if days == 1 {
        "these 24 hours".to_string()
    } else {
        format!("these {days} days")
    };
    if !c.graduations {
        return Some(format!(
            "{before} aren't read enough to compare with yet: {} of their coins are read, against {} in {these}. The brain's look-back reads older coins, newest first: graduations compare once at least half as many are read. {}: coins read later never have their first-hour buyers counted.",
            t.coins_prev,
            t.coins_now,
            live_words(days, by)
        ));
    }
    if !c.people {
        return Some(format!(
            "People can't be compared with {}: the brain read {} of those {} coins later, after their first hour, and coins read later never have their first-hour buyers counted. {}. Graduations can be.",
            before.to_lowercase(),
            (t.coins_prev - t.counted_prev).max(0),
            t.coins_prev,
            live_words(days, by)
        ));
    }
    None
}

/// What momentum means, said with it.
pub const MOMENTUM_WORDS: &str = "How a narrative's share of everyone taking part on Pump moved against the window of the same length before it: +50% means its share is one and a half times what it was. Activity, not price: it says nothing about gains or losses.";

/// Ranks (1 first) by a value, then coins, then slug, over the rows that
/// had coins: `(slug, value, coins)`.
pub fn ranks(rows: &[(String, i32, i32)]) -> HashMap<String, usize> {
    let mut v: Vec<&(String, i32, i32)> = rows.iter().filter(|r| r.2 > 0).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then(a.0.cmp(&b.0)));
    v.into_iter()
        .enumerate()
        .map(|(i, r)| (r.0.clone(), i + 1))
        .collect()
}

/// A part of a whole in percent, one decimal; null without a whole.
pub fn share(part: i32, whole: i32) -> Option<f64> {
    (whole > 0).then(|| ((part as f64 / whole as f64) * 1000.0).round() / 10.0)
}

/// How a share moved, in percent of the share before (one decimal): null
/// when there was no share before (nothing, or no whole), or none now.
pub fn momentum(now: i32, whole_now: i32, prev: i32, whole_prev: i32) -> Option<f64> {
    if now <= 0 || prev <= 0 || whole_now <= 0 || whole_prev <= 0 {
        return None;
    }
    let a = now as f64 / whole_now as f64;
    let b = prev as f64 / whole_prev as f64;
    Some(((a / b - 1.0) * 1000.0).round() / 10.0)
}

/// A slug's people per day over the `n` days ending `end`, oldest first,
/// 0 for days without coins.
pub fn spark(days: &[DayPeople], slug: &str, end: NaiveDate, n: i64) -> Vec<i32> {
    let by: HashMap<NaiveDate, i32> = days
        .iter()
        .filter(|d| d.slug == slug)
        .map(|d| (d.day, d.people))
        .collect();
    (0..n)
        .rev()
        .map(|i| by.get(&(end - Duration::days(i))).copied().unwrap_or(0))
        .collect()
}

/// Pump overall: the sum over the big narratives (every coin has one).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    pub people_now: i32,
    pub people_prev: i32,
    pub grads_now: i32,
    pub grads_prev: i32,
    pub coins_now: i32,
    pub coins_prev: i32,
    pub counted_now: i32,
    pub counted_prev: i32,
    pub alive_1h: i32,
    pub known_1h: i32,
}

pub fn totals(rows: &[PairStats], bigs: &[&Tag]) -> Totals {
    let mut t = Totals::default();
    for r in rows
        .iter()
        .filter(|r| bigs.iter().any(|b| b.slug == r.slug))
    {
        t.people_now += r.people_now;
        t.people_prev += r.people_prev;
        t.grads_now += r.grads_now;
        t.grads_prev += r.grads_prev;
        t.coins_now += r.coins_now;
        t.coins_prev += r.coins_prev;
        t.counted_now += r.counted_now;
        t.counted_prev += r.counted_prev;
        t.alive_1h += r.alive_1h;
        t.known_1h += r.known_1h;
    }
    t
}

fn alive(alive: i32, known: i32) -> Value {
    json!({"alive": alive, "known": known, "alive_pct": share(alive, known)})
}

/// The movement over `days` (1–28) to `at`.
pub async fn movement(svc: &Service, days: i64, at: DateTime<Utc>) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let days = days.clamp(1, 28);
    let mid = at - Duration::days(days);
    let from = mid - Duration::days(days);
    let tags = narr::tags(pg, false).await?;
    let by_slug: HashMap<&str, &Tag> = tags.iter().map(|t| (t.slug.as_str(), t)).collect();
    let rows: Vec<PairStats> = store::windows(pg, from, mid, at)
        .await?
        .into_iter()
        .filter(|r| by_slug.contains_key(r.slug.as_str()))
        .collect();
    let bigs: Vec<&Tag> = tags.iter().filter(|t| t.kind == "big").collect();
    let t = totals(&rows, &bigs);
    let now_ranks = ranks(
        &rows
            .iter()
            .map(|r| (r.slug.clone(), r.people_now, r.coins_now))
            .collect::<Vec<_>>(),
    );
    let prev_ranks = ranks(
        &rows
            .iter()
            .map(|r| (r.slug.clone(), r.people_prev, r.coins_prev))
            .collect::<Vec<_>>(),
    );
    // The big narratives' places among themselves ("Other" aside), each
    // window over every big narrative with coins in it.
    let big = |slug: &str| {
        slug != super::brief::OTHER && by_slug.get(slug).is_some_and(|t| t.kind == "big")
    };
    let big_now = ranks(
        &rows
            .iter()
            .filter(|r| big(&r.slug))
            .map(|r| (r.slug.clone(), r.people_now, r.coins_now))
            .collect::<Vec<_>>(),
    );
    let big_prev = ranks(
        &rows
            .iter()
            .filter(|r| big(&r.slug))
            .map(|r| (r.slug.clone(), r.people_prev, r.coins_prev))
            .collect::<Vec<_>>(),
    );
    let today = at.date_naive();
    let spark_from = today - Duration::days(SPARK_DAYS - 1);
    let day_rows = store::days(pg, spark_from, today).await?;
    let stages = narr::latest_stages(pg).await?;
    let mut list: Vec<(usize, Value)> = rows
        .iter()
        .filter(|r| r.coins_now > 0)
        .filter_map(|r| {
            let tag = by_slug.get(r.slug.as_str())?;
            let rank = *now_ranks.get(&r.slug)?;
            let prev = prev_ranks.get(&r.slug).copied();
            Some((
                rank,
                json!({
                    "tag": tag.json(),
                    "kind": tag.kind,
                    "rank": rank,
                    "rank_prev": prev,
                    "rank_change": prev.map(|p| p as i64 - rank as i64),
                    "new": prev.is_none(),
                    "big_rank": big_now.get(&r.slug),
                    "big_rank_prev": big_prev.get(&r.slug),
                    "people": r.people_now,
                    "people_prev": r.people_prev,
                    "graduations": r.grads_now,
                    "graduations_prev": r.grads_prev,
                    "coins": r.coins_now,
                    "coins_prev": r.coins_prev,
                    "share": {"people": share(r.people_now, t.people_now),
                              "graduations": share(r.grads_now, t.grads_now)},
                    "share_prev": {"people": share(r.people_prev, t.people_prev),
                                   "graduations": share(r.grads_prev, t.grads_prev)},
                    "momentum": {"people": momentum(r.people_now, t.people_now, r.people_prev, t.people_prev),
                                 "graduations": momentum(r.grads_now, t.grads_now, r.grads_prev, t.grads_prev)},
                    "survival": {"1h": alive(r.alive_1h, r.known_1h), "24h": alive(r.alive_24h, r.known_24h)},
                    "spark": spark(&day_rows, &r.slug, today, SPARK_DAYS),
                    "stage": stages.get(&r.slug).and_then(|s| s.stage.clone()),
                }),
            ))
        })
        .collect();
    list.sort_by_key(|x| x.0);
    let ms = |d: DateTime<Utc>| d.timestamp_millis();
    let cmp = compare(&t);
    let by = if cmp.people {
        None
    } else {
        people_by(store::live_since(pg, from).await?, days, at)
    };
    Ok(json!({
        "format": FORMAT,
        "at": ms(at),
        "days": days,
        "compare": {
            "people": cmp.people,
            "graduations": cmp.graduations,
            "coins": t.coins_now, "coins_prev": t.coins_prev,
            "counted": t.counted_now, "counted_prev": t.counted_prev,
            "min_coins": COMPARE_MIN_COINS, "min_pct": COMPARE_MIN_PCT,
            "people_by": by.map(ms),
            "words": compare_words(days, &t, by),
        },
        "windows": {"now": {"from": ms(mid), "to": ms(at)}, "prev": {"from": ms(from), "to": ms(mid)}},
        "spark_days": SPARK_DAYS,
        "spark_from": spark_from.to_string(),
        "participation": PARTICIPATION_WORDS,
        "graduations_words": GRADUATIONS_WORDS,
        "momentum_words": MOMENTUM_WORDS,
        "pump": {
            "people": t.people_now, "people_prev": t.people_prev,
            "graduations": t.grads_now, "graduations_prev": t.grads_prev,
            "coins": t.coins_now, "coins_prev": t.coins_prev,
            "counted": t.counted_now, "counted_prev": t.counted_prev,
            "survival": {"1h": alive(t.alive_1h, t.known_1h)},
        },
        "narratives": list.into_iter().map(|x| x.1).collect::<Vec<_>>(),
        "sources": ["solana"],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn ranks_follow_people_then_coins_then_slug_and_skip_the_coinless() {
        let r = ranks(&[
            ("b".into(), 10, 2),
            ("a".into(), 10, 2),
            ("c".into(), 10, 5),
            ("d".into(), 40, 1),
            ("gone".into(), 0, 0),
        ]);
        assert_eq!(r["d"], 1);
        assert_eq!(r["c"], 2, "more coins first among equal people");
        assert_eq!(r["a"], 3, "then by slug");
        assert_eq!(r["b"], 4);
        assert!(!r.contains_key("gone"));
    }

    #[test]
    fn shares_and_momentum() {
        assert_eq!(share(1, 3), Some(33.3));
        assert_eq!(share(5, 0), None);
        // 30 of 100 now against 20 of 100 before: the share is 1.5 times.
        assert_eq!(momentum(30, 100, 20, 100), Some(50.0));
        // The same people, but Pump doubled: the share halved.
        assert_eq!(momentum(20, 200, 20, 100), Some(-50.0));
        assert_eq!(momentum(5, 100, 0, 100), None, "new: nothing before");
        assert_eq!(momentum(0, 100, 5, 100), None);
        assert_eq!(momentum(5, 100, 5, 0), None);
    }

    #[test]
    fn the_window_before_compares_once_half_its_coins_are_read() {
        // Nothing read before: nothing compares.
        assert!(!comparable(700, 0));
        // Under the floor, whatever the share.
        assert!(!comparable(60, 49));
        assert!(comparable(60, 50));
        // Under half the newer window's read coins.
        assert!(!comparable(3472, 1735));
        assert!(comparable(3472, 1736));
        assert!(comparable(703, 773), "more before than now");
        assert!(comparable(0, 50));
        // People need the buyers counted; graduations the coins read (the
        // live 24-hour window of Dec 20: the look-back read the day before).
        let t = Totals {
            coins_now: 703,
            coins_prev: 773,
            counted_now: 690,
            counted_prev: 4,
            ..Default::default()
        };
        assert_eq!(
            compare(&t),
            Compare {
                people: false,
                graduations: true
            }
        );
        // Look-back coins never have their buyers counted: never "yet", and
        // when it compares instead (live reading began Dec 20: Dec 22).
        let at = Utc.with_ymd_and_hms(2026, 12, 20, 18, 0, 0).unwrap();
        let live = NaiveDate::from_ymd_opt(2026, 12, 20);
        let by = people_by(live, 1, at);
        assert_eq!(
            by,
            Some(Utc.with_ymd_and_hms(2026, 12, 22, 0, 0, 0).unwrap())
        );
        let w = compare_words(1, &t, by).unwrap();
        assert_eq!(
            w,
            "People can't be compared with the 24 hours before: the brain read 769 of those 773 coins later, after their first hour, and coins read later never have their first-hour buyers counted. People compare once a whole 24 hours before were read live, by Dec 22. Graduations can be."
        );
        assert!(!w.contains("yet") && !w.contains("will be counted"), "{w}");
        // The live 7-day window: the week before not read at all.
        let t = Totals {
            coins_now: 3472,
            counted_now: 2000,
            ..Default::default()
        };
        assert_eq!(
            compare(&t),
            Compare {
                people: false,
                graduations: false
            }
        );
        let w = compare_words(7, &t, people_by(live, 7, at)).unwrap();
        assert!(w.starts_with("The 7 days before aren't read enough to compare with yet: 0 of their coins are read, against 3472 in these 7 days."), "{w}");
        assert!(
            w.ends_with("People compare once a whole 7 days before were read live, by Jan 3: coins read later never have their first-hour buyers counted."),
            "{w}"
        );
        // No live day known, or the day already past: no date.
        assert_eq!(people_by(None, 7, at), None);
        assert_eq!(people_by(live, 7, at + Duration::days(15)), None);
        let w = compare_words(7, &t, None).unwrap();
        assert!(
            w.contains(
                "People compare once a whole 7 days before were read live: coins read later"
            ),
            "{w}"
        );
        // Read and counted: nothing to say.
        let t = Totals {
            coins_now: 100,
            coins_prev: 90,
            counted_now: 100,
            counted_prev: 80,
            ..Default::default()
        };
        assert_eq!(
            compare(&t),
            Compare {
                people: true,
                graduations: true
            }
        );
        assert_eq!(compare_words(7, &t, None), None);
    }

    #[test]
    fn people_never_compare_while_graduations_dont() {
        // Counted coins of the window before are enough on their own, but
        // most of the newer window's coins were read and the window before
        // only in part: people wait with graduations (review F13).
        let t = Totals {
            coins_now: 1000,
            coins_prev: 100,
            counted_now: 100,
            counted_prev: 50,
            ..Default::default()
        };
        assert!(comparable(t.counted_now, t.counted_prev));
        assert!(!comparable(t.coins_now, t.coins_prev));
        assert_eq!(
            compare(&t),
            Compare {
                people: false,
                graduations: false
            }
        );
        let w = compare_words(7, &t, None).unwrap();
        assert!(w.starts_with("The 7 days before aren't read enough"), "{w}");
    }

    #[test]
    fn a_spark_fills_the_days_without_coins() {
        let d = |s: &str, day: u32, people: i32| DayPeople {
            slug: s.into(),
            day: NaiveDate::from_ymd_opt(2026, 12, day).unwrap(),
            people,
            ..Default::default()
        };
        let days = [
            d("ai", 14, 3),
            d("ai", 16, 9),
            d("ai", 20, 4),
            d("pets", 18, 7),
        ];
        let end = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        assert_eq!(spark(&days, "ai", end, 7), vec![3, 0, 9, 0, 0, 0, 4]);
        assert_eq!(spark(&days, "none", end, 3), vec![0, 0, 0]);
    }
}
