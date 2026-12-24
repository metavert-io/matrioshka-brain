//! The extra measures on the movement (`mb-narratives-movement/1`) and the
//! ranking (`mb-narratives/1`): volume and SOL still in pools next to people
//! and graduations, each with its share of Pump overall, how that share
//! moved, ranks, whether the window before compares by it, and SOL traded
//! per person.
//!
//! On the movement, every narrative gains `volume`, `volume_prev`,
//! `pool_sol`, `pool_sol_prev`, `per_person`, `per_person_x`,
//! `per_person_high` and `measures`: for each of people, graduations, volume
//! and pool_sol `{value, prev, share, share_prev, momentum, rank, rank_prev,
//! rank_change}`; `compare` gains `volume`, `pool_sol` and their words;
//! `pump` gains the totals. A narrative whose coins traded in the window
//! without any starting in either window is added (no people, rank after
//! the others). On the ranking, each narrative gains the window's
//! `volume`, `pool_sol` and SOL per person, the list is sorted by `by`, and
//! by volume the narratives that only traded are added.
//!
//! Pump overall is the sum over the big narratives (every coin has one).

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use mb_store::community_narr_views::{self as store, TagPoolSol, TagVolume};
use mb_store::community_narratives::{self as narr, Tag, WindowStats};
use mb_store::community_narratives_viz::PairStats;
use serde_json::{Value, json};

use super::volume::{self, Coverage, Points};
use super::{By, PER_PERSON_HIGH_X, PER_PERSON_MIN_PEOPLE, sol};
use crate::Service;
use crate::community::narratives::views::window_json;
use crate::community::narratives_viz::movement::comparable;

/// The volume and pool SOL of every tag over a window and the window before.
#[derive(Clone, Debug, Default)]
pub struct Measured {
    pub volume: HashMap<String, TagVolume>,
    pub pool_sol: HashMap<String, TagPoolSol>,
    pub points: Option<Points>,
    pub coverage: Coverage,
    pub first_read: Option<DateTime<Utc>>,
    pub every_h: i64,
    /// Any reading in the window (GeckoTerminal's data shows).
    pub read: bool,
}

/// Measures volume and pool SOL over `days` to `at` (and the window
/// before).
pub async fn measure(svc: &Service, days: i64, at: DateTime<Utc>) -> anyhow::Result<Measured> {
    let pg = &svc.store.pg;
    let days = days.clamp(1, 28);
    let cfg = super::Cfg::load(svc).await?;
    let p = volume::points(days, at, cfg.every_h);
    let (pools, coverage) = volume::window(pg, &p, cfg.every_h, true).await?;
    let oldest = p.prev.iter().chain(&p.now).min().copied().unwrap_or(at);
    let since = oldest - Duration::days(volume::REACH_DAYS + 1);
    let vol = store::tag_volume(pg, &pools, since).await?;
    let mid = at - Duration::days(days);
    let ps = store::tag_pool_sol(pg, mid - Duration::days(days), mid, at).await?;
    Ok(Measured {
        read: pools.iter().any(|x| x.now > 0.0),
        volume: vol.into_iter().map(|v| (v.slug.clone(), v)).collect(),
        pool_sol: ps.into_iter().map(|v| (v.slug.clone(), v)).collect(),
        coverage,
        first_read: store::first_done(pg).await?,
        every_h: cfg.every_h,
        points: Some(p),
    })
}

/// A measure's totals over the big narratives.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    pub volume: f64,
    pub volume_prev: f64,
    pub pool_sol: f64,
    pub pool_sol_prev: f64,
    pub looked: i32,
    pub looked_prev: i32,
}

pub fn totals(m: &Measured, bigs: &[&Tag]) -> Totals {
    let mut t = Totals::default();
    for b in bigs {
        if let Some(v) = m.volume.get(&b.slug) {
            t.volume += v.now;
            t.volume_prev += v.prev;
        }
        if let Some(p) = m.pool_sol.get(&b.slug) {
            t.pool_sol += p.now;
            t.pool_sol_prev += p.prev;
            t.looked += p.looked_now;
            t.looked_prev += p.looked_prev;
        }
    }
    t
}

/// A part of a whole in percent, one decimal; null without a whole.
pub fn share(part: f64, whole: f64) -> Option<f64> {
    (whole > 0.0 && part.is_finite()).then(|| ((part / whole) * 1000.0).round() / 10.0)
}

/// How a share moved, in percent of the share before (one decimal); null
/// when there was no share before or none now.
pub fn momentum(now: f64, whole_now: f64, prev: f64, whole_prev: f64) -> Option<f64> {
    if now <= 0.0 || prev <= 0.0 || whole_now <= 0.0 || whole_prev <= 0.0 {
        return None;
    }
    Some((((now / whole_now) / (prev / whole_prev) - 1.0) * 1000.0).round() / 10.0)
}

/// One narrative's place-giving numbers in a window: its value by the
/// measure (raw, never rounded), its people (participation) and coins.
#[derive(Clone, Debug, PartialEq)]
pub struct RankRow {
    pub slug: String,
    pub value: f64,
    pub people: i64,
    pub coins: i64,
}

/// The one order every ranking here uses (the ranking's list and the
/// movement's places now and before, review F9): the value, then people,
/// then coins, then slug.
pub fn order(a: &RankRow, b: &RankRow) -> std::cmp::Ordering {
    b.value
        .total_cmp(&a.value)
        .then(b.people.cmp(&a.people))
        .then(b.coins.cmp(&a.coins))
        .then(a.slug.cmp(&b.slug))
}

/// Ranks (1 first) in [`order`], over the rows with a value above zero.
pub fn ranks(rows: &[RankRow]) -> HashMap<String, usize> {
    let mut v: Vec<&RankRow> = rows.iter().filter(|r| r.value > 0.0).collect();
    v.sort_by(|a, b| order(a, b));
    v.into_iter()
        .enumerate()
        .map(|(i, r)| (r.slug.clone(), i + 1))
        .collect()
}

/// SOL traded per person, its ratio to Pump overall's, and whether that is
/// high enough to say ([`PER_PERSON_HIGH_X`], from
/// [`PER_PERSON_MIN_PEOPLE`] people).
pub fn per_person(volume: f64, people: i64, pump: Option<f64>) -> (Option<f64>, Option<f64>, bool) {
    if people <= 0 || volume <= 0.0 {
        return (None, None, false);
    }
    let pp = volume / people as f64;
    let x = pump.filter(|p| *p > 0.0).map(|p| pp / p);
    let high = people >= PER_PERSON_MIN_PEOPLE && x.is_some_and(|x| x >= PER_PERSON_HIGH_X);
    (Some(pp), x.map(|x| (x * 10.0).round() / 10.0), high)
}

/// "Much SOL per person: 4.2 SOL traded per person taking part, 3.5 times
/// Pump overall's (1.2)."
pub fn per_person_words(pp: f64, x: f64, pump: f64) -> String {
    format!(
        "Much SOL per person: {} SOL traded per person taking part, {} times Pump overall's ({} SOL).",
        sol_words(pp),
        (x * 10.0).round() / 10.0,
        sol_words(pump)
    )
}

/// SOL in words: "1,234", "12.3", "0.42".
pub fn sol_words(x: f64) -> String {
    if x >= 1000.0 {
        let n = x.round() as i64;
        let s = n.to_string();
        let mut out = String::new();
        for (i, ch) in s.chars().enumerate() {
            if i > 0 && (s.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(ch);
        }
        out
    } else if x >= 10.0 {
        format!("{:.1}", x)
    } else {
        format!("{:.2}", x)
    }
}

fn i(v: &Value) -> i64 {
    v.as_i64().unwrap_or(0)
}

/// Why SOL in pools doesn't compare, in words (`None` when it does).
pub fn pool_sol_words(days: i64, grads: bool, t: &Totals) -> Option<String> {
    let before = if days == 1 {
        "the 24 hours before".to_string()
    } else {
        format!("the {days} days before")
    };
    if !grads {
        return Some(format!(
            "SOL in pools compares with {before} once those coins are read, as graduations do."
        ));
    }
    if !comparable(t.looked, t.looked_prev) {
        return Some(format!(
            "SOL in pools can't be compared with {before} yet: {} of their coins' pools were looked at, against {} in these {}.",
            t.looked_prev,
            t.looked,
            if days == 1 {
                "24 hours".to_string()
            } else {
                format!("{days} days")
            }
        ));
    }
    None
}

/// Adds the extra measures to a movement answer (`movement`).
pub async fn movement(
    svc: &Service,
    v: &mut Value,
    days: i64,
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    let pg = &svc.store.pg;
    let tags = narr::tags(pg, false).await?;
    let m = measure(svc, days, at).await?;
    // Every active narrative's two windows (the movement lists only those
    // with coins now; places before count them all, review F8).
    let mid = at - Duration::days(days.clamp(1, 28));
    let pairs = mb_store::community_narratives_viz::windows(pg, mid - (at - mid), mid, at).await?;
    add_to_movement(v, &tags, &m, &pairs, days, at);
    Ok(())
}

/// [`movement`] on what was measured (no database). `pairs`: every
/// narrative's people, graduations and coins in both windows.
pub fn add_to_movement(
    v: &mut Value,
    tags: &[Tag],
    m: &Measured,
    pairs: &[PairStats],
    days: i64,
    at: DateTime<Utc>,
) {
    let bigs: Vec<&Tag> = tags.iter().filter(|t| t.kind == "big").collect();
    let active: HashSet<&str> = tags.iter().map(|t| t.slug.as_str()).collect();
    let pair: HashMap<&str, &PairStats> = pairs
        .iter()
        .filter(|p| active.contains(p.slug.as_str()))
        .map(|p| (p.slug.as_str(), p))
        .collect();
    let t = totals(m, &bigs);
    let pump_people = i(&v["pump"]["people"]);
    let pump_pp = (pump_people > 0 && t.volume > 0.0).then_some(t.volume / pump_people as f64);
    let (pump_people_prev, pump_grads_prev) = (
        i(&v["pump"]["people_prev"]) as i32,
        i(&v["pump"]["graduations_prev"]) as i32,
    );
    // Narratives whose coins traded in the window though none started in it
    // (the movement lists only narratives with coins started now): added
    // after the others, with their figures from the window before kept
    // (review F7).
    let listed: HashSet<String> = v["narratives"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n["tag"]["slug"].as_str().map(String::from))
        .collect();
    let mut extra: Vec<Value> = vec![];
    let mut next = listed.len() + 1;
    let mut only: Vec<&TagVolume> = m
        .volume
        .values()
        .filter(|x| x.now > 0.0 && !listed.contains(&x.slug))
        .collect();
    only.sort_by(|a, b| b.now.total_cmp(&a.now).then(a.slug.cmp(&b.slug)));
    for x in only {
        let Some(tag) = tags.iter().find(|t| t.slug == x.slug) else {
            continue;
        };
        let before = pair.get(x.slug.as_str());
        let (pp, gp, cp) =
            before.map_or((0, 0, 0), |p| (p.people_prev, p.grads_prev, p.coins_prev));
        let share_prev =
            |part: i32, whole: i32| crate::community::narratives_viz::movement::share(part, whole);
        extra.push(json!({
            "tag": tag.json(), "kind": tag.kind, "rank": next, "rank_prev": null,
            "rank_change": null, "new": false, "big_rank": null, "big_rank_prev": null,
            "people": 0, "people_prev": pp, "graduations": 0, "graduations_prev": gp,
            "coins": 0, "coins_prev": cp,
            "share": {"people": null, "graduations": null},
            "share_prev": {"people": share_prev(pp, pump_people_prev), "graduations": share_prev(gp, pump_grads_prev)},
            "momentum": {"people": null, "graduations": null},
            "survival": {"1h": {"alive": 0, "known": 0, "alive_pct": null}, "24h": {"alive": 0, "known": 0, "alive_pct": null}},
            "spark": [], "stage": null, "only_traded": true,
        }));
        next += 1;
    }
    if let Some(a) = v["narratives"].as_array_mut() {
        a.extend(extra);
    }
    let list: Vec<Value> = v["narratives"].as_array().cloned().unwrap_or_default();
    // Each measure's values now and before, per slug.
    let val = |n: &Value, k: By| -> (f64, f64) {
        let slug = n["tag"]["slug"].as_str().unwrap_or("");
        match k {
            By::People => (i(&n["people"]) as f64, i(&n["people_prev"]) as f64),
            By::Graduations => (
                i(&n["graduations"]) as f64,
                i(&n["graduations_prev"]) as f64,
            ),
            By::Volume => m.volume.get(slug).map_or((0.0, 0.0), |x| (x.now, x.prev)),
            By::PoolSol => m.pool_sol.get(slug).map_or((0.0, 0.0), |x| (x.now, x.prev)),
        }
    };
    let (people_prev, grads, grads_prev) = (
        i(&v["pump"]["people_prev"]) as f64,
        i(&v["pump"]["graduations"]) as f64,
        i(&v["pump"]["graduations_prev"]) as f64,
    );
    let whole = |k: By| -> (f64, f64) {
        match k {
            By::People => (pump_people as f64, people_prev),
            By::Graduations => (grads, grads_prev),
            By::Volume => (t.volume, t.volume_prev),
            By::PoolSol => (t.pool_sol, t.pool_sol_prev),
        }
    };
    // Places now over the narratives listed (every one with something now);
    // places before over every active narrative with something before,
    // listed or not (review F8).
    let mut before_slugs: Vec<&str> = pair.keys().copied().collect();
    for s in m.volume.keys().chain(m.pool_sol.keys()) {
        if active.contains(s.as_str()) && !before_slugs.contains(&s.as_str()) {
            before_slugs.push(s.as_str());
        }
    }
    let prev_value = |slug: &str, k: By| -> f64 {
        match k {
            By::People => pair.get(slug).map_or(0.0, |p| p.people_prev as f64),
            By::Graduations => pair.get(slug).map_or(0.0, |p| p.grads_prev as f64),
            By::Volume => m.volume.get(slug).map_or(0.0, |x| x.prev),
            By::PoolSol => m.pool_sol.get(slug).map_or(0.0, |x| x.prev),
        }
    };
    let mut rank_now: HashMap<By, HashMap<String, usize>> = HashMap::new();
    let mut rank_prev: HashMap<By, HashMap<String, usize>> = HashMap::new();
    for k in By::ALL {
        let now: Vec<RankRow> = list
            .iter()
            .map(|n| RankRow {
                slug: n["tag"]["slug"].as_str().unwrap_or("").to_string(),
                value: val(n, k).0,
                people: i(&n["people"]),
                coins: i(&n["coins"]),
            })
            .collect();
        let prev: Vec<RankRow> = before_slugs
            .iter()
            .map(|s| RankRow {
                slug: s.to_string(),
                value: prev_value(s, k),
                people: pair.get(s).map_or(0, |p| p.people_prev as i64),
                coins: pair.get(s).map_or(0, |p| p.coins_prev as i64),
            })
            .collect();
        rank_now.insert(k, ranks(&now));
        rank_prev.insert(k, ranks(&prev));
    }
    if let Some(a) = v["narratives"].as_array_mut() {
        for n in a.iter_mut() {
            let slug = n["tag"]["slug"].as_str().unwrap_or("").to_string();
            let mut measures = serde_json::Map::new();
            for k in By::ALL {
                let (now, prev) = val(n, k);
                let (wn, wp) = whole(k);
                let r = rank_now[&k].get(&slug).copied();
                let rp = rank_prev[&k].get(&slug).copied();
                let fmt = |x: f64| match k {
                    By::Volume | By::PoolSol => sol(x),
                    _ => json!(x as i64),
                };
                measures.insert(
                    k.as_str().into(),
                    json!({
                        "value": fmt(now), "prev": fmt(prev),
                        "share": share(now, wn), "share_prev": share(prev, wp),
                        "momentum": momentum(now, wn, prev, wp),
                        "rank": r, "rank_prev": rp,
                        "rank_change": r.zip(rp).map(|(r, p)| p as i64 - r as i64),
                    }),
                );
            }
            let (vn, vp) = val(n, By::Volume);
            let (pn, pp) = val(n, By::PoolSol);
            let (per, x, high) = per_person(vn, i(&n["people"]), pump_pp);
            n["volume"] = sol(vn);
            n["volume_prev"] = sol(vp);
            n["pool_sol"] = sol(pn);
            n["pool_sol_prev"] = sol(pp);
            n["per_person"] = per.map(sol).unwrap_or(Value::Null);
            n["per_person_x"] = json!(x);
            n["per_person_high"] = json!(high);
            if high && let (Some(per), Some(x), Some(p)) = (per, x, pump_pp) {
                n["per_person_words"] = json!(per_person_words(per, x, p));
            }
            n["measures"] = Value::Object(measures);
        }
    }
    // Whether each new measure compares with the window before.
    let grads = v["compare"]["graduations"].as_bool().unwrap_or(false);
    let tol = m.points.as_ref().map_or(Duration::hours(3), |p| p.tol);
    let by = volume::compares_by(days, m.first_read, tol, at);
    let vwords = volume::coverage_words(days, &m.coverage, m.first_read, by);
    let pwords = pool_sol_words(days, grads, &t);
    let c = &mut v["compare"];
    c["volume"] = json!(m.coverage.comparable());
    c["volume_whole"] = json!(m.coverage.whole());
    c["volume_by"] = json!(by.map(|t| t.timestamp_millis()));
    c["volume_words"] = json!(vwords);
    c["volume_days_read"] = json!(m.coverage.now_covered);
    c["pool_sol"] = json!(pwords.is_none());
    c["pool_sol_words"] = json!(pwords);
    c["looked"] = json!(t.looked);
    c["looked_prev"] = json!(t.looked_prev);
    let p = &mut v["pump"];
    p["volume"] = sol(t.volume);
    p["volume_prev"] = sol(t.volume_prev);
    p["pool_sol"] = sol(t.pool_sol);
    p["pool_sol_prev"] = sol(t.pool_sol_prev);
    p["per_person"] = pump_pp.map(sol).unwrap_or(Value::Null);
    v["measures_words"] = json!(
        By::ALL
            .iter()
            .map(|k| (
                k.as_str().to_string(),
                json!({"label": k.words(), "means": k.means()})
            ))
            .collect::<serde_json::Map<_, _>>()
    );
    v["volume_method"] = json!(
        m.points
            .as_ref()
            .map(|p| volume::method_words(p, m.every_h))
    );
    v["volume_note"] = json!(super::VOLUME_NOTE);
    v["per_person_words"] = json!(super::PER_PERSON_WORDS);
    v["per_person_high_x"] = json!(PER_PERSON_HIGH_X);
    if m.read {
        credit(v);
    }
}

/// Adds CoinGecko (GeckoTerminal's pool volume) to an answer's sources.
pub fn credit(v: &mut Value) {
    let mut s: Vec<Value> = v["sources"].as_array().cloned().unwrap_or_default();
    if !s.iter().any(|x| x == "coingecko") {
        s.push(json!("coingecko"));
    }
    v["sources"] = Value::Array(s);
}

/// Adds the window's volume, pool SOL and SOL per person to a ranking
/// answer (`views::now`) and sorts it by `by`.
pub async fn ranking(
    svc: &Service,
    v: &mut Value,
    by: By,
    days: i64,
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    let pg = &svc.store.pg;
    let tags = narr::tags(pg, false).await?;
    let stages = narr::latest_stages(pg).await?;
    let m = measure(svc, days, at).await?;
    add_to_ranking(v, &tags, &m, by, days, at);
    // Narratives added by volume have their stage too.
    if let Some(a) = v["narratives"].as_array_mut() {
        for n in a.iter_mut().filter(|n| n["only_traded"] == true) {
            if let Some(s) = n["tag"]["slug"].as_str().and_then(|s| stages.get(s)) {
                n["stage"] = json!({"stage": s.stage, "day": s.day.to_string(), "words": s.words,
                                   "first_day": s.first_day.map(|d| d.to_string())});
            }
        }
    }
    Ok(())
}

/// [`ranking`] on what was measured (no database).
pub fn add_to_ranking(
    v: &mut Value,
    tags: &[Tag],
    m: &Measured,
    by: By,
    days: i64,
    at: DateTime<Utc>,
) {
    let bigs: Vec<&Tag> = tags.iter().filter(|t| t.kind == "big").collect();
    let t = totals(m, &bigs);
    let pump_people = i(&v["pump"]["participation"]);
    let pump_pp = (pump_people > 0 && t.volume > 0.0).then_some(t.volume / pump_people as f64);
    if by == By::Volume {
        let listed: HashSet<String> = v["narratives"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| n["tag"]["slug"].as_str().map(String::from))
            .collect();
        let add: Vec<Value> = m
            .volume
            .values()
            .filter(|x| x.now > 0.0 && !listed.contains(&x.slug))
            .filter_map(|x| {
                let tag = tags.iter().find(|t| t.slug == x.slug)?;
                let mut w = window_json(&WindowStats {
                    slug: tag.slug.clone(),
                    ..Default::default()
                });
                w["tag"] = tag.json();
                w["kind"] = json!(tag.kind);
                w["description"] = json!(tag.description);
                w["stage"] = Value::Null;
                w["only_traded"] = json!(true);
                Some(w)
            })
            .collect();
        if let Some(a) = v["narratives"].as_array_mut() {
            a.extend(add);
        }
    }
    if let Some(a) = v["narratives"].as_array_mut() {
        for n in a.iter_mut() {
            let slug = n["tag"]["slug"].as_str().unwrap_or("").to_string();
            let vol = m.volume.get(&slug).map_or(0.0, |x| x.now);
            let ps = m.pool_sol.get(&slug).map_or(0.0, |x| x.now);
            let (per, x, high) = per_person(vol, i(&n["participation"]), pump_pp);
            n["volume"] = sol(vol);
            n["volume_coins"] = json!(m.volume.get(&slug).map_or(0, |x| x.coins_now));
            n["pool_sol"] = sol(ps);
            n["per_person"] = per.map(sol).unwrap_or(Value::Null);
            n["per_person_x"] = json!(x);
            n["per_person_high"] = json!(high);
            if high && let (Some(per), Some(x), Some(p)) = (per, x, pump_pp) {
                n["per_person_words"] = json!(per_person_words(per, x, p));
            }
        }
        // The raw values (never the rounded ones shown), in the one order.
        let row = |n: &Value| -> RankRow {
            let slug = n["tag"]["slug"].as_str().unwrap_or("").to_string();
            let value = match by {
                By::People => i(&n["participation"]) as f64,
                By::Graduations => i(&n["graduations"]) as f64,
                By::Volume => m.volume.get(&slug).map_or(0.0, |x| x.now),
                By::PoolSol => m.pool_sol.get(&slug).map_or(0.0, |x| x.now),
            };
            RankRow {
                value,
                people: i(&n["participation"]),
                coins: i(&n["coins"]),
                slug,
            }
        };
        a.sort_by(|x, y| order(&row(x), &row(y)));
    }
    let p = &mut v["pump"];
    p["volume"] = sol(t.volume);
    p["pool_sol"] = sol(t.pool_sol);
    p["per_person"] = pump_pp.map(sol).unwrap_or(Value::Null);
    let tol = m.points.as_ref().map_or(Duration::hours(3), |p| p.tol);
    let when = volume::compares_by(days, m.first_read, tol, at);
    v["by"] = json!(by.as_str());
    v["by_words"] = json!(by.words());
    v["by_means"] = json!(by.means());
    v["volume_method"] = json!(
        m.points
            .as_ref()
            .map(|p| volume::method_words(p, m.every_h))
    );
    v["volume_note"] = json!(super::VOLUME_NOTE);
    v["volume_whole"] = json!(m.coverage.whole());
    v["volume_days_read"] = json!(m.coverage.now_covered);
    v["volume_words"] = json!(
        (!m.coverage.whole())
            .then(|| volume::coverage_words(days, &m.coverage, m.first_read, when))
            .flatten()
    );
    v["pool_sol_means"] = json!(super::POOL_SOL_WORDS);
    v["per_person_words"] = json!(super::PER_PERSON_WORDS);
    if m.read {
        credit(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn tag(slug: &str, kind: &str, parent: Option<&str>) -> Tag {
        Tag {
            slug: slug.into(),
            kind: kind.into(),
            label: slug.to_uppercase(),
            parent: parent.map(String::from),
            color: (kind == "big").then(|| "#8b5cf6".to_string()),
            status: "active".into(),
            description: String::new(),
            aliases: vec![],
            merged_into: None,
            sort: 0,
            proposed_by: "seed".into(),
            created_at: at(),
            updated_at: at(),
        }
    }

    fn tv(slug: &str, now: f64, prev: f64) -> (String, TagVolume) {
        (
            slug.into(),
            TagVolume {
                slug: slug.into(),
                now,
                prev,
                coins_now: (now > 0.0) as i32,
                coins_prev: (prev > 0.0) as i32,
            },
        )
    }

    fn tp(slug: &str, now: f64, prev: f64, looked: i32, looked_prev: i32) -> (String, TagPoolSol) {
        (
            slug.into(),
            TagPoolSol {
                slug: slug.into(),
                now,
                prev,
                looked_now: looked,
                looked_prev,
            },
        )
    }

    fn at() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 20, 15, 0, 0).unwrap()
    }

    fn measured() -> Measured {
        Measured {
            volume: [
                tv("ai", 900.0, 300.0),
                tv("animals", 100.0, 300.0),
                tv("hat-cat", 60.0, 0.0),
                tv("politics", 40.0, 0.0),
            ]
            .into_iter()
            .collect(),
            pool_sol: [
                tp("ai", 400.0, 100.0, 60, 55),
                tp("animals", 100.0, 100.0, 40, 50),
            ]
            .into_iter()
            .collect(),
            points: Some(volume::points(7, at(), 3)),
            coverage: Coverage::from(&[true; 7], &[true; 7]),
            first_read: None,
            every_h: 3,
            read: true,
        }
    }

    fn tags() -> Vec<Tag> {
        vec![
            tag("ai", "big", None),
            tag("animals", "big", None),
            tag("politics", "big", None),
            tag("gaming", "big", None),
            tag("hat-cat", "culture", Some("animals")),
        ]
    }

    #[test]
    fn shares_momentum_and_ranks_of_sol() {
        assert_eq!(share(1.0, 3.0), Some(33.3));
        assert_eq!(share(1.0, 0.0), None);
        assert_eq!(momentum(30.0, 100.0, 20.0, 100.0), Some(50.0));
        assert_eq!(momentum(5.0, 100.0, 0.0, 100.0), None);
        let row = |slug: &str, value: f64, people: i64, coins: i64| RankRow {
            slug: slug.into(),
            value,
            people,
            coins,
        };
        let r = ranks(&[
            row("b", 10.5, 3, 2),
            row("a", 10.5, 3, 2),
            row("c", 10.5, 3, 5),
            row("d", 40.0, 1, 1),
            row("none", 0.0, 99, 9),
        ]);
        assert_eq!((r["d"], r["c"], r["a"], r["b"]), (1, 2, 3, 4));
        assert!(!r.contains_key("none"));
        // People before coins on a tie of the value (review F9).
        let r = ranks(&[
            row("few-coins", 100.0, 50, 1),
            row("many-coins", 100.0, 10, 5),
        ]);
        assert_eq!((r["few-coins"], r["many-coins"]), (1, 2));
    }

    #[test]
    fn the_ranking_and_the_movement_order_ties_alike() {
        // Graduations tied at 4: the one with more people first, in the ranking's list and in the movement's places,
        // whatever their coins (review F9).
        let n = |slug: &str, people: i64, coins: i64| {
            json!({"tag": {"slug": slug, "label": slug, "parent": null, "color": "#8b5cf6"}, "kind": "big",
                   "participation": people, "people": people, "people_prev": 0, "graduations": 4,
                   "graduations_prev": 0, "coins": coins, "coins_prev": 0})
        };
        let mut r = json!({"pump": {"participation": 60}, "narratives": [n("ai", 10, 9), n("animals", 50, 4)], "sources": []});
        add_to_ranking(
            &mut r,
            &tags(),
            &Measured::default(),
            By::Graduations,
            7,
            at(),
        );
        let mut m = json!({"compare": {"people": true, "graduations": true},
                           "pump": {"people": 60, "people_prev": 0, "graduations": 8, "graduations_prev": 0},
                           "narratives": [n("ai", 10, 9), n("animals", 50, 4)], "sources": []});
        add_to_movement(&mut m, &tags(), &Measured::default(), &[], 7, at());
        let place = |slug: &str| find(&m, slug)["measures"]["graduations"]["rank"].clone();
        assert_eq!(r["narratives"][0]["tag"]["slug"], "animals");
        assert_eq!((place("animals"), place("ai")), (json!(1), json!(2)));
        // Volume: the raw values order them, never the rounded ones shown (99.96 and 99.99 both show 100.0).
        let vol = Measured {
            volume: [tv("ai", 99.96, 0.0), tv("animals", 99.99, 0.0)]
                .into_iter()
                .collect(),
            ..Default::default()
        };
        let mut r = json!({"pump": {"participation": 60}, "narratives": [n("ai", 50, 9), n("animals", 10, 4)], "sources": []});
        add_to_ranking(&mut r, &tags(), &vol, By::Volume, 7, at());
        assert_eq!(r["narratives"][0]["tag"]["slug"], "animals");
        assert_eq!(r["narratives"][0]["volume"], r["narratives"][1]["volume"]);
    }

    fn find<'a>(v: &'a Value, slug: &str) -> &'a Value {
        v["narratives"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["tag"]["slug"] == slug)
            .unwrap()
    }

    fn pair(slug: &str, people: (i32, i32), coins: (i32, i32)) -> PairStats {
        PairStats {
            slug: slug.into(),
            people_now: people.0,
            people_prev: people.1,
            grads_now: coins.0,
            grads_prev: coins.1,
            coins_now: coins.0,
            coins_prev: coins.1,
            ..Default::default()
        }
    }

    /// The pair stats behind `movement_answer`.
    fn pairs() -> Vec<PairStats> {
        vec![
            pair("ai", (200, 100), (10, 10)),
            pair("animals", (100, 100), (10, 10)),
        ]
    }

    #[test]
    fn sol_per_person_against_pump_is_said_only_when_high() {
        // 600 SOL by 50 people = 12 per person; Pump at 3: four times.
        let (pp, x, high) = per_person(600.0, 50, Some(3.0));
        assert_eq!((pp, x, high), (Some(12.0), Some(4.0), true));
        // Under the people floor: not said.
        assert!(!per_person(600.0, 5, Some(3.0)).2);
        // Under three times: not said.
        assert!(!per_person(250.0, 50, Some(3.0)).2);
        assert_eq!(per_person(0.0, 50, Some(3.0)), (None, None, false));
        let w = per_person_words(12.0, 4.0, 3.0);
        assert_eq!(
            w,
            "Much SOL per person: 12.0 SOL traded per person taking part, 4 times Pump overall's (3.00 SOL)."
        );
        for bad in ["whale", "$", "made", "lost", "profit", "manipulat"] {
            assert!(!w.to_lowercase().contains(bad), "{bad}");
        }
        assert_eq!(sol_words(1234567.0), "1,234,567");
        assert_eq!(sol_words(0.4239), "0.42");
    }

    fn movement_answer() -> Value {
        let n = |slug: &str, kind: &str, people: i64, people_prev: i64, coins: i64| {
            json!({"tag": {"slug": slug, "label": slug, "parent": null, "color": "#8b5cf6"}, "kind": kind,
                   "rank": 0, "people": people, "people_prev": people_prev, "graduations": coins,
                   "graduations_prev": coins, "coins": coins, "coins_prev": coins})
        };
        json!({
            "compare": {"people": true, "graduations": true},
            "pump": {"people": 300, "people_prev": 200, "graduations": 20, "graduations_prev": 20},
            "narratives": [n("ai", "big", 200, 100, 10), n("animals", "big", 100, 100, 10)],
            "sources": ["solana"],
        })
    }

    #[test]
    fn the_movement_gains_volume_pool_sol_and_their_moves() {
        let mut v = movement_answer();
        add_to_movement(&mut v, &tags(), &measured(), &pairs(), 7, at());
        let ai = &v["narratives"][0];
        assert_eq!(ai["volume"], json!(900.0));
        assert_eq!(ai["volume_prev"], json!(300.0));
        // Pump: 900 + 100 + 40 = 1040 now, 600 before.
        assert_eq!(v["pump"]["volume"], json!(1040.0));
        assert_eq!(ai["measures"]["volume"]["share"], json!(86.5));
        assert_eq!(ai["measures"]["volume"]["share_prev"], json!(50.0));
        assert_eq!(ai["measures"]["volume"]["momentum"], json!(73.1));
        assert_eq!(ai["measures"]["volume"]["rank"], json!(1));
        assert_eq!(ai["measures"]["people"]["rank_change"], json!(0));
        assert_eq!(ai["measures"]["pool_sol"]["value"], json!(400.0));
        assert_eq!(ai["measures"]["pool_sol"]["share"], json!(80.0));
        // 900 SOL by 200 people: 4.5 a person; Pump 1040 / 300 = 3.47.
        assert_eq!(ai["per_person"], json!(4.5));
        assert_eq!(ai["per_person_x"], json!(1.3));
        assert_eq!(ai["per_person_high"], json!(false));
        // Politics and Hat Cat only traded: added after, no people.
        let slugs: Vec<&str> = v["narratives"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["tag"]["slug"].as_str().unwrap())
            .collect();
        assert_eq!(slugs, vec!["ai", "animals", "hat-cat", "politics"]);
        assert_eq!(v["narratives"][2]["only_traded"], json!(true));
        assert_eq!(v["narratives"][2]["rank"], json!(3));
        assert_eq!(v["narratives"][2]["new"], json!(false));
        assert_eq!(v["narratives"][2]["measures"]["volume"]["rank"], json!(3));
        // Everything compares: volume read for both windows, pools looked at.
        assert_eq!(v["compare"]["volume"], json!(true));
        assert_eq!(v["compare"]["pool_sol"], json!(true));
        assert_eq!(v["compare"]["volume_words"], Value::Null);
        assert_eq!(v["sources"], json!(["solana", "coingecko"]));
        assert!(
            v["volume_note"]
                .as_str()
                .unwrap()
                .contains("bots and wash trading")
        );
        assert!(
            v["volume_method"]
                .as_str()
                .unwrap()
                .contains("7 whole UTC days")
        );
    }

    #[test]
    fn places_before_count_every_narrative_and_only_traded_ones_keep_their_week_before() {
        // Politics had 500 people the week before and none this week (its coins only traded now): it is listed with
        // its week before kept (review F7), and it takes the first place before, which moves AI and Animals down a
        // place before (review F8).
        let mut v = movement_answer();
        v["pump"]["people_prev"] = json!(700);
        let mut ps = pairs();
        ps.push(pair("politics", (0, 500), (0, 20)));
        // A narrative active only before, neither listed nor trading now, still counts in the places before.
        ps.push(pair("gaming", (0, 150), (0, 3)));
        add_to_movement(&mut v, &tags(), &measured(), &ps, 7, at());
        let p = find(&v, "politics");
        assert_eq!(p["only_traded"], json!(true));
        assert_eq!(
            (
                p["people_prev"].clone(),
                p["coins_prev"].clone(),
                p["graduations_prev"].clone()
            ),
            (json!(500), json!(20), json!(20))
        );
        assert_eq!(p["share_prev"]["people"], json!(71.4));
        assert_eq!(p["measures"]["people"]["rank_prev"], json!(1));
        assert_eq!(p["measures"]["people"]["rank"], Value::Null, "nobody now");
        let ai = find(&v, "ai");
        // Before: politics 500, gaming 150, ai 100, animals 100 (ai first on the slug).
        assert_eq!(ai["measures"]["people"]["rank_prev"], json!(3));
        assert_eq!(ai["measures"]["people"]["rank_change"], json!(2));
        assert_eq!(
            find(&v, "animals")["measures"]["people"]["rank_prev"],
            json!(4)
        );
        assert!(
            v["narratives"]
                .as_array()
                .unwrap()
                .iter()
                .all(|n| n["tag"]["slug"] != "gaming"),
            "not listed: nothing now"
        );
    }

    #[test]
    fn new_measures_wait_while_their_window_before_isnt_read() {
        let mut v = movement_answer();
        let mut m = measured();
        m.coverage = Coverage::from(
            &[true, true, false, false, false, false, false],
            &[false; 7],
        );
        m.first_read = Some(Utc.with_ymd_and_hms(2026, 12, 18, 15, 0, 0).unwrap());
        m.pool_sol
            .insert("ai".into(), tp("ai", 400.0, 100.0, 60, 10).1);
        m.read = false;
        add_to_movement(&mut v, &tags(), &m, &pairs(), 7, at());
        assert_eq!(v["compare"]["volume"], json!(false));
        assert_eq!(v["compare"]["volume_whole"], json!(false));
        assert!(
            v["compare"]["volume_words"]
                .as_str()
                .unwrap()
                .starts_with("Volume is read for 2 of these 7 days so far.")
        );
        assert_eq!(v["compare"]["volume_by"], json!(1_798_761_600_000_i64));
        // 60 pools now against 10 + 50 = 60 looked before: compares; graduations not: it waits.
        assert_eq!(v["compare"]["pool_sol"], json!(true));
        let mut v2 = movement_answer();
        v2["compare"]["graduations"] = json!(false);
        add_to_movement(&mut v2, &tags(), &m, &pairs(), 7, at());
        assert_eq!(v2["compare"]["pool_sol"], json!(false));
        assert!(
            v2["compare"]["pool_sol_words"]
                .as_str()
                .unwrap()
                .contains("once those coins are read")
        );
        // No reading at all: GeckoTerminal isn't credited.
        assert_eq!(v["sources"], json!(["solana"]));
    }

    #[test]
    fn the_ranking_sorts_by_the_measure_and_adds_narratives_that_only_traded() {
        let n = |slug: &str, kind: &str, people: i64, grads: i64| {
            json!({"tag": {"slug": slug, "label": slug, "parent": null, "color": "#8b5cf6"}, "kind": kind,
                   "participation": people, "graduations": grads, "coins": grads})
        };
        let base = json!({
            "pump": {"participation": 300},
            "narratives": [n("animals", "big", 200, 9), n("ai", "big", 100, 3)],
            "sources": ["solana"],
        });
        let mut v = base.clone();
        add_to_ranking(&mut v, &tags(), &measured(), By::People, 7, at());
        let order = |v: &Value| -> Vec<String> {
            v["narratives"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n["tag"]["slug"].as_str().unwrap().to_string())
                .collect()
        };
        assert_eq!(order(&v), vec!["animals", "ai"], "people: as before");
        assert_eq!(v["by"], "people");
        assert_eq!(v["narratives"][1]["volume"], json!(900.0));
        let mut v = base.clone();
        add_to_ranking(&mut v, &tags(), &measured(), By::Volume, 7, at());
        assert_eq!(order(&v), vec!["ai", "animals", "hat-cat", "politics"]);
        assert_eq!(v["narratives"][2]["only_traded"], json!(true));
        assert_eq!(v["narratives"][2]["participation"], json!(0));
        assert_eq!(v["by_words"], "Volume (SOL traded)");
        assert_eq!(v["sources"], json!(["solana", "coingecko"]));
        let mut v = base.clone();
        add_to_ranking(&mut v, &tags(), &measured(), By::PoolSol, 7, at());
        assert_eq!(order(&v), vec!["ai", "animals"]);
        assert_eq!(v["pump"]["pool_sol"], json!(500.0));
        let mut v = base;
        add_to_ranking(&mut v, &tags(), &measured(), By::Graduations, 7, at());
        assert_eq!(order(&v), vec!["animals", "ai"]);
    }
}
