//! Pump vs the market (item 15). CoinGecko's categories every
//! `community.narratives.market_every_min` minutes (one credit, through the
//! governor at backfill priority; the whole answer kept as evidence, the
//! mapped categories stored), a fixed map from big narratives to
//! categories ([`MAP`]), and for each big narrative: its share of Pump's
//! participation this week and the week before, next to its sector's move.
//!
//! The relation ([`relation`]) is a fixed rule on the last 14 days, in code:
//! Pump's rise begins on the first day its 3-day share is at least 20%
//! above the 3 days before (and more than nothing); the sector's on the
//! first day its market cap is at least 3% above 3 days before. Then
//! `leading` (Pump's began first, before its sector's), `pump_only` (Pump's
//! rose and its sector stayed flat: not a lead on anything, TM-70), `following`
//! (the sector's began first), `together` (the same day), `unclear` (Pump
//! didn't rise, or the market's history is under 6 days), `no_sector` (the
//! narrative maps to no category). The words say the dates, never a
//! prediction.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use mb_perceive::Priority;
use mb_perceive::coingecko::FetchError;
use mb_store::community_narratives::{self as store, Sector};
use serde_json::{Value, json};

use super::Cfg;
use crate::Service;

/// Each big narrative's CoinGecko categories (ids as of Dec 2026). Crypto
/// culture, real-world events and other have no sector.
pub const MAP: &[(&str, &[&str])] = &[
    (
        "ai",
        &["artificial-intelligence", "ai-agents", "ai-meme-coins"],
    ),
    ("politics", &["politifi", "trump-affiliated-tokens"]),
    (
        "animals",
        &["dog-themed-coins", "cat-themed-coins", "frog-themed-coins"],
    ),
    (
        "people",
        &["celebrity-themed-coins", "elon-musk-inspired-coins"],
    ),
    ("gaming", &["gaming"]),
    ("crypto", &[]),
    ("events", &[]),
    (
        "internet",
        &[
            "meme-token",
            "tiktok-meme",
            "4chan-themed",
            "parody-meme-coins",
        ],
    ),
    ("sports", &["sports", "fan-token"]),
    ("markets", &["tokenized-stock", "stock-market-themed"]),
    ("tech", &["decentralized-science-desci"]),
    ("other", &[]),
];

/// A big narrative's categories (none for one not in the map).
pub fn categories_of(slug: &str) -> &'static [&'static str] {
    MAP.iter()
        .find(|(s, _)| *s == slug)
        .map(|(_, c)| *c)
        .unwrap_or(&[])
}

/// Every mapped category.
pub fn all_categories() -> Vec<String> {
    MAP.iter()
        .flat_map(|(_, c)| c.iter().map(|x| x.to_string()))
        .collect()
}

/// The mapped categories in a `/coins/categories` answer.
pub fn sectors_in(v: &Value) -> Vec<Sector> {
    let want = all_categories();
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let id = c["id"].as_str()?;
            want.iter().any(|w| w == id).then(|| Sector {
                category: id.to_string(),
                name: crate::community::ask::clean(c["name"].as_str().unwrap_or(id), 60),
                market_cap: c["market_cap"]
                    .as_f64()
                    .filter(|x| x.is_finite() && *x >= 0.0),
                change_24h: c["market_cap_change_24h"]
                    .as_f64()
                    .filter(|x| x.is_finite()),
                volume_24h: c["volume_24h"]
                    .as_f64()
                    .filter(|x| x.is_finite() && *x >= 0.0),
            })
        })
        .collect()
}

/// Reads the categories when due. How many were stored.
pub async fn pass(svc: &Service, cfg: &Cfg, now: DateTime<Utc>) -> anyhow::Result<usize> {
    if cfg.market_every_min <= 0 {
        return Ok(0);
    }
    let pg = &svc.store.pg;
    if store::sectors_read_at(pg)
        .await?
        .is_some_and(|t| now - t < Duration::minutes(cfg.market_every_min) - Duration::seconds(30))
    {
        return Ok(0);
    }
    let f = match svc
        .cg
        .get(
            "/coins/categories",
            "/coins/categories",
            &[],
            Priority::Backfill,
        )
        .await
    {
        Ok(f) => f,
        Err(FetchError::Denied(d)) => {
            tracing::info!(reason = %d, "narratives: the categories wait for CoinGecko's budget");
            return Ok(0);
        }
        Err(e) => return Err(anyhow::anyhow!("CoinGecko categories: {e}")),
    };
    let rows = sectors_in(&f.json);
    store::put_sectors(pg, now, &rows, Some(&f.evidence)).await
}

/// The first day in `days` (oldest first) whose 3-day average is at least
/// `rise` times the 3 days before it (and above zero).
pub fn onset(days: &[(NaiveDate, f64)], rise: f64) -> Option<NaiveDate> {
    (6..=days.len()).find_map(|i| {
        let now: f64 = days[i - 3..i].iter().map(|d| d.1).sum::<f64>() / 3.0;
        let before: f64 = days[i - 6..i - 3].iter().map(|d| d.1).sum::<f64>() / 3.0;
        (now > 0.0 && now >= before * rise).then_some(days[i - 3].0)
    })
}

/// Pump's 3-day share rise that counts as a rise.
pub const PUMP_RISE: f64 = 1.2;
/// The sector's 3-day market cap rise that counts.
pub const SECTOR_RISE: f64 = 1.03;
/// Days of the market's history needed before saying anything.
pub const MIN_HISTORY_DAYS: i64 = 6;

/// The relation and its words (see the module doc).
pub fn relation(
    label: &str,
    has_sector: bool,
    pump_days: &[(NaiveDate, f64)],
    sector_days: &[(NaiveDate, f64)],
) -> (&'static str, String) {
    if !has_sector {
        return (
            "no_sector",
            format!("{label} has no matching sector in the wider market."),
        );
    }
    if (sector_days.len() as i64) < MIN_HISTORY_DAYS {
        return (
            "unclear",
            format!(
                "The brain has {} day{} of the market's history for {label}; it needs {MIN_HISTORY_DAYS} to compare.",
                sector_days.len(),
                if sector_days.len() == 1 { "" } else { "s" }
            ),
        );
    }
    let p = onset(pump_days, PUMP_RISE);
    let s = onset(sector_days, SECTOR_RISE);
    let d = |x: NaiveDate| x.format("%b %-d").to_string();
    match (p, s) {
        (None, _) => (
            "unclear",
            format!("{label}'s share of Pump didn't rise in the last two weeks."),
        ),
        // TM-70: Pump rising while its sector stays flat isn't a lead on
        // anything: said as what it is.
        (Some(p), None) => (
            "pump_only",
            format!(
                "{label}'s share of Pump began rising on {}; its sector stayed flat, so Pump moved on its own.",
                d(p)
            ),
        ),
        (Some(p), Some(s)) if p < s => (
            "leading",
            format!(
                "{label}'s share of Pump began rising on {}, {} day{} before its sector ({}).",
                d(p),
                (s - p).num_days(),
                if (s - p).num_days() == 1 { "" } else { "s" },
                d(s)
            ),
        ),
        (Some(p), Some(s)) if s < p => (
            "following",
            format!(
                "Its sector began rising on {}, {} day{} before {label}'s share of Pump ({}).",
                d(s),
                (p - s).num_days(),
                if (p - s).num_days() == 1 { "" } else { "s" },
                d(p)
            ),
        ),
        (Some(p), Some(_)) => (
            "together",
            format!(
                "{label}'s share of Pump and its sector began rising on the same day ({}).",
                d(p)
            ),
        ),
    }
}

/// Each big narrative this week against its sector (the JSON the page and
/// the API show; `mb-narratives-market/1`).
pub async fn compare(svc: &Service, now: DateTime<Utc>) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let bigs: Vec<_> = store::tags(pg, false)
        .await?
        .into_iter()
        .filter(|t| t.kind == "big")
        .collect();
    let week = store::stats_window(pg, now - Duration::days(7), now).await?;
    let before = store::stats_window(pg, now - Duration::days(14), now - Duration::days(7)).await?;
    let share = |w: &[store::WindowStats]| -> BTreeMap<String, (i32, f64)> {
        let total: i32 = w
            .iter()
            .filter(|x| bigs.iter().any(|b| b.slug == x.slug))
            .map(|x| x.participation)
            .sum();
        w.iter()
            .filter(|x| bigs.iter().any(|b| b.slug == x.slug))
            .map(|x| {
                let s = if total > 0 {
                    x.participation as f64 / total as f64
                } else {
                    0.0
                };
                (x.slug.clone(), (x.participation, s))
            })
            .collect()
    };
    let (now_share, prev_share) = (share(&week), share(&before));
    // Daily shares over 14 days.
    let today = now.date_naive();
    let from = today - Duration::days(13);
    let days = store::stats_all_days(pg, from, today).await?;
    let mut per_day: BTreeMap<NaiveDate, BTreeMap<String, f64>> = BTreeMap::new();
    for d in &days {
        if bigs.iter().any(|b| b.slug == d.slug) {
            *per_day
                .entry(d.day)
                .or_default()
                .entry(d.slug.clone())
                .or_default() += d.participation as f64;
        }
    }
    let all_days: Vec<NaiveDate> = (0..14).map(|i| from + Duration::days(i)).collect();
    // The market: each day's latest reading per category.
    let points = store::sector_points(pg, &all_categories(), now - Duration::days(15)).await?;
    let mut cap_day: BTreeMap<(String, NaiveDate), (DateTime<Utc>, f64)> = BTreeMap::new();
    // Each category's latest reading: (at, market cap, 24-hour change, name).
    type Latest = (DateTime<Utc>, Option<f64>, Option<f64>, String);
    let mut latest: BTreeMap<String, Latest> = BTreeMap::new();
    for (cat, at, cap, ch, name) in &points {
        if let Some(c) = cap {
            let e = cap_day
                .entry((cat.clone(), at.date_naive()))
                .or_insert((*at, *c));
            if *at >= e.0 {
                *e = (*at, *c);
            }
        }
        let l = latest
            .entry(cat.clone())
            .or_insert((*at, *cap, *ch, name.clone()));
        if *at >= l.0 {
            *l = (*at, *cap, *ch, name.clone());
        }
    }
    let first_read = points.first().map(|p| p.1);
    let mut out = vec![];
    for b in &bigs {
        let cats = categories_of(&b.slug);
        let pump_days: Vec<(NaiveDate, f64)> = all_days
            .iter()
            .map(|d| {
                let m = per_day.get(d);
                let total: f64 = m.map(|m| m.values().sum()).unwrap_or(0.0);
                let mine = m.and_then(|m| m.get(&b.slug)).copied().unwrap_or(0.0);
                (*d, if total > 0.0 { mine / total } else { 0.0 })
            })
            .collect();
        // The sector's market cap per day: days where every category was read.
        let sector_days: Vec<(NaiveDate, f64)> = all_days
            .iter()
            .filter_map(|d| {
                let caps: Vec<f64> = cats
                    .iter()
                    .filter_map(|c| cap_day.get(&(c.to_string(), *d)).map(|x| x.1))
                    .collect();
                (!cats.is_empty() && caps.len() == cats.len()).then(|| (*d, caps.iter().sum()))
            })
            .collect();
        let move_7d = match (sector_days.last(), sector_days.iter().rev().nth(7)) {
            (Some(a), Some(b)) if b.1 > 0.0 && (a.0 - b.0).num_days() == 7 => {
                Some(((a.1 / b.1 - 1.0) * 1000.0).round() / 10.0)
            }
            _ => None,
        };
        // CoinGecko's own 24-hour change, weighted by market cap.
        let (mut cap_sum, mut weighted) = (0.0, 0.0);
        let mut names = vec![];
        for c in cats {
            if let Some((_, Some(cap), Some(ch), name)) = latest.get(*c) {
                cap_sum += cap;
                weighted += cap * ch;
                names.push(name.clone());
            }
        }
        let change_24h = (cap_sum > 0.0).then(|| (weighted / cap_sum * 10.0).round() / 10.0);
        let (rel, words) = relation(&b.label, !cats.is_empty(), &pump_days, &sector_days);
        let (p_now, s_now) = now_share.get(&b.slug).copied().unwrap_or((0, 0.0));
        let (p_prev, s_prev) = prev_share.get(&b.slug).copied().unwrap_or((0, 0.0));
        out.push(json!({
            "tag": b.json(),
            "pump": {
                "participation": p_now, "share_pct": (s_now * 1000.0).round() / 10.0,
                "participation_before": p_prev, "share_before_pct": (s_prev * 1000.0).round() / 10.0,
                "days": pump_days.iter().map(|(d, s)| json!({"day": d.to_string(), "share_pct": (s * 1000.0).round() / 10.0})).collect::<Vec<_>>(),
            },
            "sector": if cats.is_empty() { Value::Null } else { json!({
                "categories": cats, "names": names,
                "market_cap_usd": (cap_sum > 0.0).then_some(cap_sum.round()),
                "change_24h_pct": change_24h,
                "move_7d_pct": move_7d,
                "days": sector_days.iter().map(|(d, c)| json!({"day": d.to_string(), "market_cap_usd": c.round()})).collect::<Vec<_>>(),
            })},
            "relation": rel,
            "words": words,
        }));
    }
    Ok(json!({
        "format": "mb-narratives-market/1",
        "at": now.timestamp_millis(),
        "week": {"from": (now - Duration::days(7)).timestamp_millis(), "to": now.timestamp_millis()},
        "market_since": first_read.map(|t| t.timestamp_millis()),
        "rule": {
            "pump_rise": "its 3-day share of Pump's participation at least 20% above the 3 days before",
            "sector_rise": "its market cap at least 3% above 3 days before",
            "history_days": MIN_HISTORY_DAYS,
        },
        "narratives": out,
        "sources": ["coingecko", "solana"],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Value {
        let path = format!(
            "{}/tests/fixtures/community/narratives-cg-categories.json",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str::<Value>(&std::fs::read_to_string(path).unwrap()).unwrap()["response"]
            .clone()
    }

    #[test]
    fn every_mapped_category_is_in_coingeckos_answer() {
        let rows = sectors_in(&fixture());
        for c in all_categories() {
            assert!(
                rows.iter().any(|r| r.category == c),
                "{c} missing from the recording"
            );
        }
        // Unmapped ones aren't kept.
        assert!(
            !rows
                .iter()
                .any(|r| r.category == "decentralized-finance-defi")
        );
        let ai = rows.iter().find(|r| r.category == "ai-agents").unwrap();
        assert_eq!(ai.name, "AI Agents");
        assert!(ai.market_cap.unwrap() > 1e9);
        // Every seeded big narrative is in the map.
        for b in [
            "ai", "politics", "animals", "people", "gaming", "crypto", "events", "internet",
            "sports", "markets", "tech", "other",
        ] {
            assert!(MAP.iter().any(|(s, _)| *s == b), "{b}");
        }
    }

    fn days(vals: &[f64]) -> Vec<(NaiveDate, f64)> {
        let d0 = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        vals.iter()
            .enumerate()
            .map(|(i, v)| (d0 + Duration::days(i as i64), *v))
            .collect()
    }

    #[test]
    fn leading_and_following_come_from_which_rose_first() {
        let flat = days(&[1.0; 14]);
        let pump = days(&[
            0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.2, 0.3, 0.3, 0.3, 0.3, 0.3, 0.3, 0.3,
        ]);
        let sector_later = days(&[
            100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 110.0, 120.0, 120.0,
            120.0, 120.0,
        ]);
        let sector_first = days(&[
            100.0, 100.0, 100.0, 110.0, 120.0, 120.0, 120.0, 120.0, 120.0, 120.0, 120.0, 120.0,
            120.0, 120.0,
        ]);
        assert_eq!(onset(&pump, PUMP_RISE), Some(days(&[0.0; 14])[4].0));
        let (r, w) = relation("AI & agents", true, &pump, &sector_later);
        assert_eq!(r, "leading");
        assert!(w.contains("before its sector"), "{w}");
        let (r, w) = relation("AI & agents", true, &pump, &sector_first);
        assert_eq!(r, "following", "{w}");
        // TM-70: a flat sector is Pump on its own, never "leading".
        let (r, w) = relation("AI & agents", true, &pump, &flat);
        assert_eq!(r, "pump_only");
        assert!(
            w.ends_with("its sector stayed flat, so Pump moved on its own."),
            "{w}"
        );
        assert_eq!(
            relation(
                "AI & agents",
                true,
                &pump,
                &pump
                    .iter()
                    .map(|(d, v)| (*d, v * 100.0))
                    .collect::<Vec<_>>()
            )
            .0,
            "together"
        );
        assert_eq!(
            relation("AI & agents", true, &days(&[0.2; 14]), &sector_later).0,
            "unclear"
        );
        assert_eq!(relation("Other", false, &pump, &flat).0, "no_sector");
        let (r, w) = relation("AI & agents", true, &pump, &days(&[1.0; 3]));
        assert_eq!(r, "unclear");
        assert!(w.contains("3 days"), "{w}");
    }
}
