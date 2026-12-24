//! A narrative's coin treemap (`mb-narrative-coins/1`).
//!
//! The narrative's coins that started in the window or whose pools traded
//! in it, each sized by a measure that applies to one coin (`by`):
//! - `people`: its creator (when known) plus its organic first-hour buyers
//!   as counted (a coin read later by the look-back has its creator alone),
//!   for coins that started in the window;
//! - `volume`: SOL traded in its pool in the window (the window method of
//!   `volume`);
//! - `pool_sol`: SOL in its pool at its latest look, for coins that started
//!   in the window.
//!
//! Graduations doesn't size a single coin (people does instead, said in
//! `by_note`). The largest `top` (default [`TOP`], at most [`TOP_MAX`]) and
//! one "other coins" block; coins in the window with nothing for the measure
//! are left out, counted and said (`left_out`, `left_out_words`). Each coin
//! carries how much of its graduation deposit is still in its pool at its
//! latest look (`kept_pct`, and `state`: alive at least half, dying a tenth
//! to a half, dead under a tenth), when it graduated, its people, volume,
//! pool SOL and whether it was alive at 1 hour.
//!
//! Names and tickers pass the name filter (`names::shown`, `names::ticker`):
//! a blocked one never shows.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use mb_store::community_narr_views::{self as store, WindowCoin};
use mb_store::community_narratives as narr;
use serde_json::{Value, json};

use super::volume;
use super::{By, sol};
use crate::Service;
use crate::community::names;

pub const FORMAT: &str = "mb-narrative-coins/1";
/// Coins drawn by default, and at most.
pub const TOP: i64 = 30;
pub const TOP_MAX: i64 = 60;

/// One coin's numbers in the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Sized {
    pub coin: WindowCoin,
    pub in_window: bool,
    pub people: i64,
    pub volume: f64,
    pub pool_sol: f64,
}

impl Sized {
    pub fn value(&self, by: By) -> f64 {
        match by.for_coins() {
            By::Volume => self.volume,
            By::PoolSol => self.pool_sol,
            _ => self.people as f64,
        }
    }

    /// The value as the answer shows it (SOL rounded as `sol` rounds it): a
    /// coin is drawn only when this is above zero (review F11).
    pub fn shown(&self, by: By) -> f64 {
        match by.for_coins() {
            By::Volume | By::PoolSol => super::round_sol(self.value(by)),
            _ => self.value(by),
        }
    }
}

/// How much of its graduation deposit a coin's pool kept at its latest look
/// (percent, one decimal), and its state then.
pub fn kept(c: &WindowCoin) -> (Option<f64>, Option<&'static str>) {
    match (c.sol, c.start_sol) {
        (Some(s), Some(start)) if start > 0.0 && s.is_finite() => {
            let pct = s / start * 100.0;
            let state = if pct < 10.0 {
                "dead"
            } else if pct < 50.0 {
                "dying"
            } else {
                "alive"
            };
            (Some((pct * 10.0).round() / 10.0), Some(state))
        }
        _ => (None, None),
    }
}

/// Each coin's numbers in `[from, to)` (volume by pool from `vol`).
pub fn sized(
    coins: Vec<WindowCoin>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    vol: &HashMap<String, f64>,
) -> Vec<Sized> {
    let mut seen = HashSet::new();
    coins
        .into_iter()
        .filter(|c| seen.insert(c.mint.clone()))
        .map(|c| {
            let in_window = c.started_at >= from && c.started_at < to;
            let people = if in_window {
                c.creator_known as i64 + c.organic_est.unwrap_or(0).max(0) as i64
            } else {
                0
            };
            let volume = c
                .pool
                .as_ref()
                .and_then(|p| vol.get(p))
                .copied()
                .unwrap_or(0.0);
            let pool_sol = if in_window {
                c.sol.unwrap_or(0.0).max(0.0)
            } else {
                0.0
            };
            Sized {
                coin: c,
                in_window,
                people,
                volume,
                pool_sol,
            }
        })
        .collect()
}

/// Why coins in the window aren't drawn by `by`, in words (`None`: all are).
pub fn left_out_words(by: By, all: &[Sized]) -> Option<String> {
    let out: Vec<&Sized> = all.iter().filter(|s| s.shown(by) <= 0.0).collect();
    if out.is_empty() {
        return None;
    }
    // Some, but under what shows as 0.01 SOL; else nothing because it
    // started before the window; else nothing read or counted.
    let tiny = out.iter().filter(|s| s.value(by) > 0.0).count();
    let before = out
        .iter()
        .filter(|s| s.value(by) <= 0.0 && !s.in_window)
        .count();
    let rest = out.len() - before - tiny;
    let coins = |n: usize| format!("{n} {}", if n == 1 { "coin" } else { "coins" });
    let mut parts = vec![];
    if before > 0 {
        parts.push(format!(
            "{} started before the window and only traded in it",
            coins(before)
        ));
    }
    if tiny > 0 {
        parts.push(format!(
            "{} had under 0.005 SOL {}",
            coins(tiny),
            if by.for_coins() == By::Volume {
                "traded"
            } else {
                "in their pool"
            }
        ));
    }
    if rest > 0 {
        parts.push(match by.for_coins() {
            By::Volume => format!(
                "{} had no volume read (pools are read only while they keep SOL, up to 28 days after graduating)",
                coins(rest)
            ),
            By::PoolSol => format!(
                "{} had no look at their pool yet or never graduated",
                coins(rest)
            ),
            _ => format!("{} had nobody counted yet", coins(rest)),
        });
    }
    Some(format!(
        "{} of its {} in this window {} left out by {}: {}.",
        out.len(),
        coins(all.len()),
        if out.len() == 1 { "is" } else { "are" },
        by.for_coins().phrase(),
        parts.join("; ")
    ))
}

fn coin_json(s: &Sized, by: By) -> Value {
    let c = &s.coin;
    let (pct, state) = kept(c);
    json!({
        "mint": c.mint,
        "pool": c.pool,
        "symbol": c.symbol.as_deref().map(|x| names::ticker(x).into_owned()),
        "name": c.name.as_deref().map(|x| names::shown(x).into_owned()),
        "started_at": c.started_at.timestamp_millis(),
        "graduated": c.graduated,
        "graduated_at": c.graduated_at.map(|t| t.timestamp_millis()),
        "in_window": s.in_window,
        "value": match by.for_coins() { By::Volume | By::PoolSol => sol(s.value(by)), _ => json!(s.people) },
        "people": s.people,
        "creator_known": c.creator_known,
        "buyers": c.organic_est,
        "buyers_state": c.buyers_state,
        "volume": sol(s.volume),
        "pool_sol": c.sol.map(sol),
        "start_sol": c.start_sol.map(sol),
        "kept_pct": pct,
        "state": state,
        "look_at": c.look_at.map(|t| t.timestamp_millis()),
        "at_1h": c.at_1h,
    })
}

/// The coin list over `days` (1–28) to `at`, sized `by`, the largest `top`;
/// `None` for no such active tag.
pub async fn coins(
    svc: &Service,
    slug: &str,
    days: i64,
    by: By,
    top: i64,
    at: DateTime<Utc>,
) -> anyhow::Result<Option<Value>> {
    let pg = &svc.store.pg;
    let Some(tag) = narr::tag(pg, slug).await?.filter(|t| t.status == "active") else {
        return Ok(None);
    };
    let days = days.clamp(1, 28);
    let top = top.clamp(1, TOP_MAX);
    let cfg = super::Cfg::load(svc).await?;
    let p = volume::points(days, at, cfg.every_h);
    let (pools, cov) = volume::window(pg, &p, cfg.every_h, false).await?;
    let vol: HashMap<String, f64> = pools
        .into_iter()
        .filter(|x| x.now > 0.0)
        .map(|x| (x.pool, x.now))
        .collect();
    let traded: Vec<String> = vol.keys().cloned().collect();
    let from = at - Duration::days(days);
    let oldest = p.now.iter().min().copied().unwrap_or(at);
    let since = (oldest - Duration::days(volume::REACH_DAYS + 1)).min(from);
    let rows = store::tag_coins(pg, slug, from, at, &traded, since).await?;
    let all = sized(rows, from, at, &vol);
    let first = store::first_done(pg).await?;
    let mut v = answer(&tag.json(), &all, by, days, top, at);
    v["volume_method"] = json!(volume::method_words(&p, cfg.every_h));
    v["volume_whole"] = json!(cov.whole());
    v["volume_words"] = json!(
        (!cov.whole())
            .then(|| volume::coverage_words(days, &cov, first, None))
            .flatten()
            .map(|w| w.split(" Volume compares").next().unwrap_or(&w).to_string())
    );
    Ok(Some(v))
}

/// The answer from each coin's numbers (no database).
pub fn answer(tag: &Value, all: &[Sized], by: By, days: i64, top: i64, at: DateTime<Utc>) -> Value {
    let sizer = by.for_coins();
    let mut drawn: Vec<&Sized> = all.iter().filter(|s| s.shown(sizer) > 0.0).collect();
    drawn.sort_by(|a, b| {
        b.value(sizer)
            .total_cmp(&a.value(sizer))
            .then(b.coin.started_at.cmp(&a.coin.started_at))
            .then(a.coin.mint.cmp(&b.coin.mint))
    });
    let shown: Vec<Value> = drawn
        .iter()
        .take(top as usize)
        .map(|s| coin_json(s, sizer))
        .collect();
    let rest: Vec<&&Sized> = drawn.iter().skip(top as usize).collect();
    let sum = |f: &dyn Fn(&Sized) -> f64, xs: &[&Sized]| xs.iter().map(|s| f(s)).sum::<f64>();
    let all_refs: Vec<&Sized> = all.iter().collect();
    let rest_refs: Vec<&Sized> = rest.iter().map(|s| **s).collect();
    // A block for the rest only when it shows as more than nothing.
    let rest_value = sum(&|s| s.value(sizer), &rest_refs);
    let other = (!rest.is_empty() && super::round_sol(rest_value) > 0.0).then(|| {
        json!({
            "coins": rest.len(),
            "value": match sizer { By::Volume | By::PoolSol => sol(sum(&|s| s.value(sizer), &rest_refs)),
                                   _ => json!(sum(&|s| s.people as f64, &rest_refs) as i64) },
            "people": sum(&|s| s.people as f64, &rest_refs) as i64,
            "volume": sol(sum(&|s| s.volume, &rest_refs)),
            "pool_sol": sol(sum(&|s| s.pool_sol, &rest_refs)),
        })
    });
    let volume_shown = all.iter().any(|s| s.volume > 0.0);
    json!({
        "format": FORMAT,
        "tag": tag,
        "at": at.timestamp_millis(),
        "days": days,
        "by": sizer.as_str(),
        "by_asked": by.as_str(),
        "by_note": (by != sizer).then_some("Graduations doesn't size a single coin: its coins are sized by people instead."),
        "by_words": sizer.words(),
        "by_means": match sizer {
            By::People => "Its creator (when known) plus its organic buyers in its first hour after graduating, as counted, for coins that started in the window; a coin read later by the look-back has its creator alone.",
            By::Volume => "SOL traded in its pool in the window, from GeckoTerminal's 24-hour volume.",
            _ => "SOL in its pool at its latest look, for coins that started in the window.",
        },
        "top": top,
        "window": {"from": (at - Duration::days(days)).timestamp_millis(), "to": at.timestamp_millis()},
        "coins": shown,
        "other": other,
        "in_window": all.len(),
        "drawn": drawn.len(),
        "left_out": all.len() - drawn.len(),
        "left_out_words": left_out_words(sizer, all),
        "totals": {
            "people": sum(&|s| s.people as f64, &all_refs) as i64,
            "volume": sol(sum(&|s| s.volume, &all_refs)),
            "pool_sol": sol(sum(&|s| s.pool_sol, &all_refs)),
        },
        "kept_words": "How much of the SOL it graduated with its pool still had at its latest look: alive at least half, dying a tenth to a half, dead under a tenth.",
        "volume_note": super::VOLUME_NOTE,
        "sources": if volume_shown { json!(["solana", "coingecko"]) } else { json!(["solana"]) },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 20, 15, 0, 0).unwrap()
    }

    fn coin(mint: &str, hours_ago: i64, organic: Option<i32>, sol: Option<f64>) -> WindowCoin {
        WindowCoin {
            mint: mint.into(),
            pool: Some(format!("pool-{mint}")),
            symbol: Some(mint.to_uppercase()),
            name: Some(format!("Coin {mint}")),
            started_at: at() - Duration::hours(hours_ago),
            graduated: true,
            graduated_at: Some(at() - Duration::hours(hours_ago)),
            creator_known: true,
            organic_est: organic,
            buyers_state: if organic.is_some() { "done" } else { "skipped" }.into(),
            at_1h: Some("alive".into()),
            start_sol: Some(85.0),
            sol,
            look_at: Some(at()),
        }
    }

    #[test]
    fn kept_says_how_much_of_the_deposit_is_left() {
        assert_eq!(
            kept(&coin("a", 1, None, Some(85.0))),
            (Some(100.0), Some("alive"))
        );
        assert_eq!(
            kept(&coin("a", 1, None, Some(30.0))),
            (Some(35.3), Some("dying"))
        );
        assert_eq!(
            kept(&coin("a", 1, None, Some(2.0))),
            (Some(2.4), Some("dead"))
        );
        assert_eq!(kept(&coin("a", 1, None, None)), (None, None));
    }

    #[test]
    fn coins_sized_by_each_measure_with_the_rest_in_one_block() {
        let from = at() - Duration::days(7);
        let rows = vec![
            coin("a", 2, Some(40), Some(80.0)),
            coin("b", 30, Some(10), Some(10.0)),
            coin("c", 50, None, Some(4.0)),
            // Started before the window, traded in it.
            coin("old", 24 * 10, Some(99), Some(60.0)),
            // In the window with nobody counted and no look: left out by people? No: its creator counts.
            WindowCoin {
                creator_known: false,
                ..coin("d", 3, None, None)
            },
            coin("a", 2, Some(40), Some(80.0)),
        ];
        let vol: HashMap<String, f64> = [
            ("pool-a".to_string(), 500.0),
            ("pool-old".to_string(), 900.0),
            ("pool-b".to_string(), 20.0),
        ]
        .into_iter()
        .collect();
        let all = sized(rows, from, at(), &vol);
        assert_eq!(all.len(), 5, "a coin listed twice counts once");
        let old = all.iter().find(|s| s.coin.mint == "old").unwrap();
        assert_eq!((old.people, old.pool_sol, old.volume), (0, 0.0, 900.0));
        let tag = json!({"slug": "ai", "label": "AI & agents", "parent": null, "color": "#8b5cf6"});
        // People: a (41), b (11), c (1); d has nobody, old started before.
        let v = answer(&tag, &all, By::People, 7, 2, at());
        let mints: Vec<&str> = v["coins"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["mint"].as_str().unwrap())
            .collect();
        assert_eq!(mints, vec!["a", "b"]);
        assert_eq!(
            v["other"],
            json!({"coins": 1, "value": 1, "people": 1, "volume": 0.0, "pool_sol": 4.0})
        );
        assert_eq!(v["left_out"], json!(2));
        assert_eq!(
            v["left_out_words"],
            json!(
                "2 of its 5 coins in this window are left out by people taking part: 1 coin started before the window and only traded in it; 1 coin had nobody counted yet."
            )
        );
        assert_eq!(v["coins"][0]["value"], json!(41));
        assert_eq!(v["coins"][0]["kept_pct"], json!(94.1));
        assert_eq!(v["coins"][0]["state"], json!("alive"));
        assert_eq!(v["totals"]["people"], json!(53));
        assert_eq!(v["sources"], json!(["solana", "coingecko"]));
        // Volume: old first (it traded in the window), then a, then b.
        let v = answer(&tag, &all, By::Volume, 7, 30, at());
        let mints: Vec<&str> = v["coins"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["mint"].as_str().unwrap())
            .collect();
        assert_eq!(mints, vec!["old", "a", "b"]);
        assert_eq!(v["other"], Value::Null);
        assert!(
            v["left_out_words"]
                .as_str()
                .unwrap()
                .contains("2 coins had no volume read")
        );
        // SOL in pools: only coins that started in the window.
        let v = answer(&tag, &all, By::PoolSol, 7, 30, at());
        let mints: Vec<&str> = v["coins"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["mint"].as_str().unwrap())
            .collect();
        assert_eq!(mints, vec!["a", "b", "c"]);
        assert_eq!(v["totals"]["pool_sol"], json!(94.0));
        // Graduations doesn't size a coin: people does, and it says so.
        let v = answer(&tag, &all, By::Graduations, 7, 30, at());
        assert_eq!(v["by"], "people");
        assert_eq!(v["by_asked"], "graduations");
        assert!(
            v["by_note"]
                .as_str()
                .unwrap()
                .contains("sized by people instead")
        );
    }

    #[test]
    fn a_coin_that_shows_as_0_sol_is_left_out_and_said() {
        // 0.003 SOL traded shows as 0.0: never drawn as a block of nothing, counted with those left out (review F11).
        let rows = vec![
            coin("a", 2, Some(4), Some(80.0)),
            coin("dust", 3, Some(1), Some(0.004)),
        ];
        let vol: HashMap<String, f64> = [
            ("pool-a".to_string(), 50.0),
            ("pool-dust".to_string(), 0.003),
        ]
        .into_iter()
        .collect();
        let all = sized(rows, at() - Duration::days(7), at(), &vol);
        let tag = json!({"slug": "ai"});
        let v = answer(&tag, &all, By::Volume, 7, 30, at());
        let mints: Vec<&str> = v["coins"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["mint"].as_str().unwrap())
            .collect();
        assert_eq!(mints, vec!["a"]);
        assert_eq!(
            (v["drawn"].clone(), v["left_out"].clone()),
            (json!(1), json!(1))
        );
        assert_eq!(
            v["left_out_words"],
            json!(
                "1 of its 2 coins in this window is left out by volume: 1 coin had under 0.005 SOL traded."
            )
        );
        // The same by SOL in its pool (0.004 SOL left).
        let v = answer(&tag, &all, By::PoolSol, 7, 30, at());
        assert_eq!(v["left_out"], json!(1));
        assert!(
            v["left_out_words"]
                .as_str()
                .unwrap()
                .contains("1 coin had under 0.005 SOL in their pool")
        );
        // The rest in one block only when it shows as more than nothing.
        let v = answer(&tag, &all, By::Volume, 7, 1, at());
        assert_eq!(v["other"], Value::Null, "no rest: dust isn't drawn");
        let rows = vec![
            coin("a", 2, Some(4), Some(80.0)),
            coin("b", 3, Some(1), Some(0.008)),
        ];
        let all = sized(rows, at() - Duration::days(7), at(), &HashMap::new());
        let v = answer(&tag, &all, By::PoolSol, 7, 1, at());
        assert_eq!(v["other"]["value"], json!(0.01));
    }

    #[test]
    fn blocked_names_never_show() {
        let mut c = coin("a", 1, Some(3), Some(80.0));
        c.name = Some("visit claim-sol.xyz now".into());
        c.symbol = Some("pump.fun".into());
        let all = sized(vec![c], at() - Duration::days(1), at(), &HashMap::new());
        let tag = json!({"slug": "ai"});
        let v = answer(&tag, &all, By::People, 1, 30, at());
        assert_eq!(v["coins"][0]["name"], json!(names::HIDDEN));
        assert_eq!(v["coins"][0]["symbol"], json!(names::HIDDEN));
        assert_eq!(
            v["sources"],
            json!(["solana"]),
            "no volume shown, no GeckoTerminal credit"
        );
    }
}
