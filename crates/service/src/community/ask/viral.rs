//! Ask the Brain's viral lookups over today's graduates: `graduation_report`,
//! `emptied_pools`, `filled_pools`,
//! `screen_scorecard` and `graduate_movers`, all computed here from the
//! chain watch's own records (graduations, looks, first screens, moves and
//! pool reserves), never by the model. `my_bags` (item 6) is in `bags.rs`,
//! `coin_origins` (item 7) in `origins.rs`. Also here: the series kinds a
//! chart may be drawn `from` (stacked or grouped bars, a time line, one per
//! coin), the chain links an answer shows under it, the Ask panel's
//! suggested questions, and the step words and sources of these lookups.
//!
//! Definitions, used everywhere and named in every result:
//! - kept = the pool's SOL at a look ÷ its SOL at graduation;
//! - alive = kept at least [`ALIVE_PCT`]%, dying [`DEAD_PCT`]–[`ALIVE_PCT`]%,
//!   dead under [`DEAD_PCT`]%; at each look (15m, 1h, 6h; 24h, 3d, 7d for
//!   coins still alive at 6h). A coin dead at an earlier look and not
//!   looked at again counts as dead;
//! - emptied within an hour = under [`DEAD_PCT`]% at the 15-minute or
//!   1-hour look, or a stored outflow or drop that took it there by then.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use mb_store::community_viral::{self as store, GradRow, LookRow, MoveRow, ScreenRow};
use serde_json::{Value, json};

use super::tools::{self, Ctx, Miss, Out};
use crate::community::graduations::{filled_by_few, pct_words, split_words};
use crate::community::mind;

/// Alive: the pool kept at least this share of its graduation SOL.
pub const ALIVE_PCT: f64 = 50.0;
/// Dead: under this share.
pub const DEAD_PCT: f64 = 10.0;
/// A split supply counts from this share of the coin in look-alike accounts.
pub const SPLIT_PCT: f64 = crate::community::graduations::SPLIT_FAIL_PCT;
/// The looks, in order: stage, minutes after graduating, words.
pub const STAGES: [(&str, i64, &str); 6] = [
    ("15m", 15, "15 minutes"),
    ("1h", 60, "1 hour"),
    ("6h", 360, "6 hours"),
    ("24h", 1440, "24 hours"),
    ("3d", 4320, "3 days"),
    ("7d", 10080, "7 days"),
];
/// The definitions every result carries, as the answer must name them.
pub const DEFINITIONS: &str = "kept = the pool's SOL at a look divided by its SOL at graduation; alive = kept at least 50%, dying = 10% to 50%, dead = under 10%; emptied within an hour = under 10% at the 15-minute or 1-hour look (or a recorded outflow that took it there by then). A coin dead at a look and not looked at again counts as dead.";
/// The longest window, in hours, and the scorecard's longest in days.
pub const MAX_HOURS: i64 = 168;
pub const MAX_DAYS: i64 = 7;
/// Graduates read for one result at most.
const MAX_GRADUATES: i64 = 5000;
/// Coins listed by `emptied_pools` and `filled_pools` at most.
pub const MAX_LIST: usize = 10;
/// Coins of each kind listed by `graduate_movers` at most.
pub const MAX_MOVERS: usize = 5;
/// Points in a coin's chart at most.
const MAX_POINTS: usize = 120;
/// Coins (each a group of links) under an answer at most.
pub const MAX_LINKS: usize = 10;

// ---- the model of a graduate ----

/// A graduate with everything the brain recorded about it.
#[derive(Clone, Debug)]
pub struct Coin {
    pub g: GradRow,
    /// Its looks in stage order (one per stage).
    pub looks: Vec<LookRow>,
    pub screen: Option<ScreenRow>,
    pub moves: Vec<MoveRow>,
}

/// A coin at one look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cell {
    /// Not old enough for it yet.
    NotYet,
    /// Old enough, but not looked at (and alive when last seen).
    Unknown,
    Alive(f64),
    Dying(f64),
    /// Dead (kept %), and whether carried from an earlier look.
    Dead(f64, bool),
}

/// "alive", "dying" or "dead" for a kept share (percent).
pub fn state_of(kept: f64) -> &'static str {
    if kept >= ALIVE_PCT {
        "alive"
    } else if kept >= DEAD_PCT {
        "dying"
    } else {
        "dead"
    }
}

fn stage_index(stage: &str) -> Option<usize> {
    STAGES.iter().position(|(s, _, _)| *s == stage)
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// A share of `of` as a percent with one decimal (0 of 0 is 0).
fn pct(n: usize, of: usize) -> f64 {
    if of == 0 {
        0.0
    } else {
        round1(n as f64 / of as f64 * 100.0)
    }
}

/// "3ZL7…oTqw".
pub fn short(a: &str) -> String {
    if a.chars().count() > 10 {
        let c: Vec<char> = a.chars().collect();
        format!(
            "{}…{}",
            c[..4].iter().collect::<String>(),
            c[c.len() - 4..].iter().collect::<String>()
        )
    } else {
        a.to_string()
    }
}

impl Coin {
    /// Builds the coins from their rows (looks sorted into stage order).
    pub fn assemble(
        gs: Vec<GradRow>,
        looks: Vec<LookRow>,
        screens: Vec<ScreenRow>,
        moves: Vec<MoveRow>,
    ) -> Vec<Coin> {
        let mut by: HashMap<String, Coin> = gs
            .into_iter()
            .map(|g| {
                (
                    g.pool.clone(),
                    Coin {
                        g,
                        looks: vec![],
                        screen: None,
                        moves: vec![],
                    },
                )
            })
            .collect();
        for l in looks {
            if stage_index(&l.stage).is_none() {
                continue;
            }
            if let Some(c) = by.get_mut(&l.pool) {
                c.looks.push(l);
            }
        }
        for s in screens {
            if let Some(c) = by.get_mut(&s.pool) {
                c.screen = Some(s);
            }
        }
        for m in moves {
            if let Some(c) = by.get_mut(&m.pool) {
                c.moves.push(m);
            }
        }
        let mut out: Vec<Coin> = by
            .into_values()
            .map(|mut c| {
                c.looks.sort_by_key(|l| stage_index(&l.stage));
                c.moves.sort_by_key(|m| m.at);
                c
            })
            .collect();
        out.sort_by(|a, b| {
            b.g.graduated_at
                .cmp(&a.g.graduated_at)
                .then(a.g.pool.cmp(&b.g.pool))
        });
        out
    }

    pub fn symbol(&self) -> Option<String> {
        self.g
            .symbol
            .as_deref()
            .map(|s| super::clean(s, 16))
            .filter(|s| !s.is_empty())
    }

    /// "$USQR", or the pool shortened.
    pub fn name(&self) -> String {
        match self.symbol() {
            Some(s) => format!("${}", s.trim_start_matches('$')),
            None => short(&self.g.pool),
        }
    }

    pub fn look(&self, stage: &str) -> Option<&LookRow> {
        self.looks.iter().find(|l| l.stage == stage)
    }

    pub fn sol_of(l: &LookRow) -> Option<f64> {
        l.facts["sol"]
            .as_f64()
            .filter(|v| v.is_finite() && *v >= 0.0)
    }

    /// The share of its graduation SOL a look saw (percent).
    pub fn kept(&self, l: &LookRow) -> Option<f64> {
        let s = Self::sol_of(l)?;
        (self.g.sol_start > 0.0).then_some(s / self.g.sol_start * 100.0)
    }

    /// The coin at the look `i` of [`STAGES`] as of `now`.
    pub fn cell(&self, i: usize, now: DateTime<Utc>) -> Cell {
        let (stage, after, _) = STAGES[i];
        if now < self.g.graduated_at + Duration::minutes(after) {
            return Cell::NotYet;
        }
        if let Some(k) = self.look(stage).and_then(|l| self.kept(l)) {
            return match state_of(k) {
                "alive" => Cell::Alive(k),
                "dying" => Cell::Dying(k),
                _ => Cell::Dead(k, false),
            };
        }
        // Dead at an earlier look and not looked at again: still dead.
        if let Some(k) = self.looks.iter().rev().find_map(|l| {
            let j = stage_index(&l.stage)?;
            let k = self.kept(l)?;
            (j < i && k < DEAD_PCT).then_some(k)
        }) {
            return Cell::Dead(k, true);
        }
        Cell::Unknown
    }

    /// When the pool was first seen under [`DEAD_PCT`]% of its graduation
    /// SOL (a look, or an outflow's after), and its SOL then.
    pub fn first_dead(&self) -> Option<(DateTime<Utc>, f64)> {
        let floor = self.g.sol_start * DEAD_PCT / 100.0;
        let looks = self
            .looks
            .iter()
            .filter_map(|l| Self::sol_of(l).filter(|s| *s < floor).map(|s| (l.at, s)));
        let moves = self
            .moves
            .iter()
            .filter(|m| m.after_sol < floor)
            .map(|m| (m.at, m.after_sol));
        looks.chain(moves).min_by_key(|(t, _)| *t)
    }

    /// Emptied within an hour: under [`DEAD_PCT`]% at the 15-minute or
    /// 1-hour look, or an outflow that took it there by the 1-hour look
    /// (or the hour, before that look).
    pub fn emptied_within_hour(&self) -> Option<(DateTime<Utc>, f64)> {
        let floor = self.g.sol_start * DEAD_PCT / 100.0;
        let by = self
            .look("1h")
            .map(|l| l.at)
            .unwrap_or(self.g.graduated_at + Duration::hours(1));
        let looks = ["15m", "1h"].into_iter().filter_map(|s| {
            let l = self.look(s)?;
            Self::sol_of(l).filter(|v| *v < floor).map(|v| (l.at, v))
        });
        let moves = self
            .moves
            .iter()
            .filter(|m| m.after_sol < floor && m.at <= by)
            .map(|m| (m.at, m.after_sol));
        looks.chain(moves).min_by_key(|(t, _)| *t)
    }

    /// The most SOL its pool was seen with (graduation, looks, before an
    /// outflow), and when.
    pub fn peak(&self) -> (f64, DateTime<Utc>) {
        let mut best = (self.g.sol_start, self.g.graduated_at);
        for l in &self.looks {
            if let Some(s) = Self::sol_of(l).filter(|s| *s > best.0) {
                best = (s, l.at);
            }
        }
        for m in &self.moves {
            if m.before_sol > best.0 {
                best = (m.before_sol, m.at);
            }
        }
        best
    }

    /// The latest look with SOL read.
    pub fn latest(&self) -> Option<&LookRow> {
        self.looks
            .iter()
            .filter(|l| Self::sol_of(l).is_some())
            .max_by_key(|l| l.at)
    }

    /// The pool's price (SOL per raw token; only ratios mean anything).
    fn price(sol: f64, base_raw: f64) -> Option<f64> {
        (base_raw > 0.0).then_some(sol / base_raw)
    }

    /// The price change since graduation at a look (percent).
    pub fn price_change(&self, l: &LookRow) -> Option<f64> {
        let base = l.facts["base_raw"]
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .or_else(|| l.facts["base_raw"].as_f64())?;
        let p = Self::price(Self::sol_of(l)?, base)?;
        let p0 = Self::price(self.g.sol_start, self.g.base_raw)?;
        (p0 > 0.0).then_some((p / p0 - 1.0) * 100.0)
    }

    /// The first look at which most of its supply sat in look-alike
    /// accounts: (stage, accounts, percent).
    pub fn split(&self) -> Option<(&str, i64, f64)> {
        self.looks.iter().find_map(|l| {
            let p = l.facts["split_pct"].as_f64()?;
            let n = l.facts["split_accounts"].as_i64()?;
            (p >= SPLIT_PCT).then_some((l.stage.as_str(), n, p))
        })
    }

    /// Filled by few at its first look.
    pub fn filled(&self) -> bool {
        self.look("15m")
            .and_then(|l| filled_by_few(&l.facts))
            .unwrap_or(false)
    }

    /// The top holder's and the top ten's shares at the first look.
    pub fn holders_15m(&self) -> Option<(f64, f64)> {
        let f = &self.look("15m")?.facts;
        Some((f["top1_pct"].as_f64()?, f["top10_pct"].as_f64()?))
    }

    pub fn passed(&self) -> Option<bool> {
        self.screen.as_ref().map(|s| s.pass)
    }

    /// The rules its first check failed: (rule, words).
    pub fn failed(&self) -> Vec<(String, String)> {
        self.screen
            .iter()
            .flat_map(|s| s.rules.as_array().cloned().unwrap_or_default())
            .filter(|r| r["pass"] == false)
            .map(|r| {
                (
                    r["rule"].as_str().unwrap_or("").to_string(),
                    mind::failed_words(&r),
                )
            })
            .collect()
    }

    /// The minutes from graduating to dead, if it died.
    pub fn minutes_to_dead(&self) -> Option<i64> {
        self.first_dead()
            .map(|(t, _)| (t - self.g.graduated_at).num_minutes().max(0))
    }

    /// Its pool's SOL at graduation and each look, for a chart.
    pub fn sol_points(&self) -> Vec<(DateTime<Utc>, f64)> {
        let mut v = vec![(self.g.graduated_at, round2(self.g.sol_start))];
        v.extend(
            self.looks
                .iter()
                .filter_map(|l| Self::sol_of(l).map(|s| (l.at, round2(s)))),
        );
        v.sort_by_key(|p| p.0);
        v
    }

    /// The chain links for this coin under an answer.
    pub fn links(&self) -> Value {
        json!({"label": self.name(), "pool": self.g.pool, "mint": self.g.mint, "tx": self.g.signature})
    }
}

/// The coin's state at its latest look: (stage words, kept %, state).
fn latest_state(c: &Coin) -> Option<(&'static str, f64, &'static str)> {
    let l = c.latest()?;
    let k = c.kept(l)?;
    let words = STAGES.iter().find(|(s, _, _)| *s == l.stage)?.2;
    Some((words, round1(k), state_of(k)))
}

// ---- reading ----

/// The window a lookup covers: `hours` back from now (1 to `max`, default
/// 24), or one UTC `day` (YYYY-MM-DD, at most 8 days back).
pub struct Window {
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    pub words: String,
}

pub fn window(input: &Value, now: DateTime<Utc>, max: i64) -> Result<Window, Miss> {
    if let Some(d) = input["day"].as_str() {
        let day = NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d")
            .map_err(|_| Miss::from("day: a UTC date like 2026-12-19"))?;
        let from = day
            .and_hms_opt(0, 0, 0)
            .map(|t| t.and_utc())
            .ok_or_else(|| Miss::from("day: a UTC date like 2026-12-19"))?;
        if from > now || from < now - Duration::days(8) {
            return Err("day: today or one of the last 7 days (UTC)".into());
        }
        let to = (from + Duration::days(1)).min(now);
        return Ok(Window {
            from,
            to,
            words: format!("{} (UTC)", day.format("%Y-%m-%d")),
        });
    }
    let hours = match &input["hours"] {
        Value::Null => 24,
        h => h
            .as_i64()
            .filter(|h| (1..=max).contains(h))
            .ok_or(format!("hours: 1 to {max}"))?,
    };
    Ok(Window {
        from: now - Duration::hours(hours),
        to: now,
        words: if hours == 1 {
            "the last hour".into()
        } else {
            format!("the last {hours} hours")
        },
    })
}

/// The graduates of a window with their looks, first checks and outflows.
pub async fn coins(
    cx: &Ctx<'_>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Vec<Coin>, Miss> {
    let pg = &cx.svc.store.pg;
    let ours = cx.ours_vec();
    let gs = store::graduates_between(pg, from, to, &ours, MAX_GRADUATES)
        .await
        .map_err(tools::internal)?;
    with_records(cx, gs).await
}

/// Graduates with their looks, first checks and outflows (MATRIOSHKA's own
/// left out).
pub async fn with_records(cx: &Ctx<'_>, mut gs: Vec<GradRow>) -> Result<Vec<Coin>, Miss> {
    gs.retain(|g| !cx.own(&g.pool) && !cx.own(&g.mint));
    load(&cx.svc.store.pg, gs).await.map_err(tools::internal)
}

/// For the rest of the community edition (the daily brief, cards): the
/// graduates from `from` to `to` with everything recorded about them,
/// MATRIOSHKA's own pools and mint left out. The same records and the same
/// definitions as the lookups ([`Coin`]'s methods, [`graduation_report_body`]).
pub async fn coins_between(
    svc: &crate::Service,
    c: &crate::community::Community,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Vec<Coin>> {
    let pg = &svc.store.pg;
    let mut ours: Vec<String> = crate::community::kept_out_pools_for(pg, Some(&c.cfg.mint))
        .await?
        .into_iter()
        .collect();
    ours.push(c.cfg.mint.clone());
    let mut gs = store::graduates_between(pg, from, to, &ours, MAX_GRADUATES).await?;
    gs.retain(|g| g.mint != c.cfg.mint);
    load(pg, gs).await
}

async fn load(pg: &sqlx::PgPool, mut gs: Vec<GradRow>) -> anyhow::Result<Vec<Coin>> {
    let pools: Vec<String> = gs.iter().map(|g| g.pool.clone()).collect();
    // A graduate without a symbol of its own may have one in the pools table.
    let missing: Vec<String> = gs
        .iter()
        .filter(|g| g.symbol.is_none())
        .map(|g| g.pool.clone())
        .collect();
    if !missing.is_empty() {
        let names = store::pool_symbols(pg, &missing).await?;
        for g in gs.iter_mut() {
            if g.symbol.is_none() {
                g.symbol = names.get(&g.pool).cloned();
            }
        }
    }
    let looks = store::looks_of(pg, &pools).await?;
    let screens = store::first_screens(pg, &pools).await?;
    let moves = store::outflows_of(pg, &pools).await?;
    Ok(Coin::assemble(gs, looks, screens, moves))
}

/// Pops `key`'s list until the body fits the model's preview; notes how
/// many are listed of how many.
fn fit(body: &mut Value, key: &str, of: usize) {
    let fits = |b: &Value| {
        serde_json::to_string(b).map_or(0, |s| s.chars().count()) <= super::engine::PREVIEW - 80
    };
    while !fits(body) {
        match body[key].as_array_mut() {
            Some(a) if !a.is_empty() => {
                a.pop();
            }
            _ => break,
        }
    }
    let n = body[key].as_array().map_or(0, Vec::len);
    body["listed"] = json!(format!("{n} of {of}"));
}

/// A time line series of one coin: `key` per point.
fn line_series(points: &[(DateTime<Utc>, f64)], key: &str, label: &str, unit: &str) -> Value {
    let step = points.len().div_ceil(MAX_POINTS).max(1);
    let rows: Vec<Value> = points
        .iter()
        .step_by(step)
        .map(|(t, v)| json!({"t": t.timestamp_millis(), key: v}))
        .collect();
    json!({"kind": "lines", "series": [{"key": key, "label": label}], "rows": rows, "unit": unit,
           "sources": ["solana"]})
}

/// Series for several coins (a chart picks one by its pool or symbol; the
/// first by default), and the coins' chain links.
fn parts(coins: &[(&Coin, Value)]) -> Option<Value> {
    if coins.is_empty() {
        return None;
    }
    let mut parts = serde_json::Map::new();
    let mut names = serde_json::Map::new();
    for (c, s) in coins {
        parts.insert(c.g.pool.clone(), s.clone());
        if let Some(sym) = c.symbol() {
            names.insert(sym.to_lowercase(), json!(c.g.pool));
        }
    }
    Some(
        json!({"kind": "parts", "first": coins[0].0.g.pool, "parts": parts, "names": names,
                "links": coins.iter().take(MAX_LINKS).map(|(c, _)| c.links()).collect::<Vec<_>>()}),
    )
}

// ---- item 1: graduation_report ----

/// One look's counts across the graduates (stage words, reached, alive,
/// dying, dead, not looked at).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StageCount {
    pub look: &'static str,
    pub reached: usize,
    pub alive: usize,
    pub dying: usize,
    pub dead: usize,
    pub unknown: usize,
}

impl StageCount {
    pub fn looked(&self) -> usize {
        self.alive + self.dying + self.dead
    }
}

/// Each look's counts (only looks some graduate has reached).
pub fn stage_counts(coins: &[Coin], now: DateTime<Utc>) -> Vec<StageCount> {
    let mut out = vec![];
    for (i, (_, _, words)) in STAGES.iter().enumerate() {
        let mut s = StageCount {
            look: words,
            ..Default::default()
        };
        for c in coins {
            match c.cell(i, now) {
                Cell::NotYet => continue,
                Cell::Unknown => s.unknown += 1,
                Cell::Alive(_) => s.alive += 1,
                Cell::Dying(_) => s.dying += 1,
                Cell::Dead(..) => s.dead += 1,
            }
            s.reached += 1;
        }
        if s.reached > 0 {
            out.push(s);
        }
    }
    out
}

/// The middle of some values (the mean of the two middle ones for an even
/// count).
pub fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    })
}

pub fn graduation_report_body(
    coins: &[Coin],
    w: &Window,
    now: DateTime<Utc>,
) -> (Value, Option<Value>) {
    let stages = stage_counts(coins, now);
    let rows: Vec<Value> = stages
        .iter()
        .map(|s| {
            let n = s.looked();
            json!({"look": s.look, "graduates_old_enough": s.reached, "looked_at": n,
                   "alive": s.alive, "dying": s.dying, "dead": s.dead, "not_looked_at": s.unknown,
                   "alive_pct": pct(s.alive, n), "dying_pct": pct(s.dying, n), "dead_pct": pct(s.dead, n)})
        })
        .collect();
    let mut kept_1h: Vec<f64> = coins
        .iter()
        .filter_map(|c| c.look("1h").and_then(|l| c.kept(l)))
        .collect();
    let looked_1h = kept_1h.len();
    let median_1h = median(&mut kept_1h).map(round1);
    let old: Vec<&Coin> = coins
        .iter()
        .filter(|c| now >= c.g.graduated_at + Duration::hours(1))
        .collect();
    let emptied = old
        .iter()
        .filter(|c| c.emptied_within_hour().is_some())
        .count();
    let body = json!({
        "window": w.words, "since": w.from.timestamp_millis(),
        "graduates": coins.len(),
        "definitions": DEFINITIONS,
        "stages": rows,
        "median_kept_pct_at_1h": median_1h, "looked_at_1h": looked_1h,
        "emptied_within_an_hour": {"n": emptied, "of_graduates_at_least_an_hour_old": old.len(), "pct": pct(emptied, old.len())},
        "note": "Percentages are of the graduates looked at by then. The longer looks (24 hours, 3 days, 7 days) follow only coins alive at 6 hours.",
    });
    let series = (stages.len() >= 2).then(|| {
        json!({"kind": "bars", "xKey": "look", "stacked": true, "unit": "count", "sources": ["solana"],
               "series": [{"key": "alive", "label": "Alive (kept 50%+)"},
                          {"key": "dying", "label": "Dying (10–50%)"},
                          {"key": "dead", "label": "Dead (under 10%)"}],
               "rows": stages.iter().map(|s| json!({"look": s.look, "alive": s.alive, "dying": s.dying, "dead": s.dead})).collect::<Vec<_>>()})
    });
    (body, series)
}

async fn graduation_report(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let w = window(input, cx.now, MAX_HOURS)?;
    let coins = coins(cx, w.from, w.to).await?;
    let (mut body, series) = graduation_report_body(&coins, &w, cx.now);
    tools::humanize(&mut body, cx.now);
    Ok(Out {
        outcome: if coins.is_empty() {
            tools::EMPTY
        } else {
            tools::FOUND
        },
        body,
        kind: "graduates",
        reference: None,
        label: format!("Graduates of {}", w.words),
        series,
        coins: vec![],
    })
}

// ---- item 2: emptied_pools ----

/// The fall from the peak to empty, sharper where the pool's reserves were
/// read minute by minute: (peak SOL, peak time, SOL after, empty time).
pub fn fall(
    c: &Coin,
    minutes: &[(DateTime<Utc>, f64, f64, f64)],
) -> Option<(f64, DateTime<Utc>, f64, DateTime<Utc>)> {
    let (dead_at, after) = c.first_dead()?;
    let (mut peak, mut peak_at) = c.peak();
    // The peak before it emptied.
    if peak_at > dead_at {
        (peak, peak_at) = c
            .sol_points()
            .into_iter()
            .chain(c.moves.iter().map(|m| (m.at, m.before_sol)))
            .filter(|(t, _)| *t <= dead_at)
            .fold((c.g.sol_start, c.g.graduated_at), |b, (t, s)| {
                if s > b.0 { (s, t) } else { b }
            });
    }
    let (mut empty_at, mut after) = (dead_at, after);
    let floor = c.g.sol_start * DEAD_PCT / 100.0;
    for (t, hi, _, _) in minutes.iter().filter(|(t, ..)| *t <= dead_at) {
        if *hi > peak {
            (peak, peak_at) = (*hi, *t);
        }
    }
    if let Some((t, _, lo, _)) = minutes
        .iter()
        .find(|(t, _, lo, _)| *t >= peak_at && *lo < floor)
        && *t < empty_at
    {
        (empty_at, after) = (*t, *lo);
    }
    Some((round2(peak), peak_at, round2(after), empty_at.max(peak_at)))
}

/// The pattern in one line, from the facts: what its holders looked like
/// at 15 minutes, then how its pool fell.
pub fn pattern(c: &Coin, f: Option<(f64, DateTime<Utc>, f64, DateTime<Utc>)>) -> String {
    let mut first = vec![];
    if c.filled()
        && let Some(l) = c.look("15m")
    {
        first.push(format!(
            "its pool went from {} to {} SOL in {} minutes on {} trades",
            mind::sol_words(c.g.sol_start),
            mind::sol_words(Coin::sol_of(l).unwrap_or(0.0)),
            l.facts["minutes"].as_i64().unwrap_or(15),
            mind::thousands(l.facts["trades"].as_f64().unwrap_or(0.0))
        ));
    }
    match (c.split(), c.holders_15m()) {
        (Some((stage, n, p)), _) => first.push(format!(
            "at {} about {} wallets held exactly the same amount ({}% of the coin)",
            STAGES
                .iter()
                .find(|(s, _, _)| *s == stage)
                .map_or("a look", |s| s.2),
            mind::thousands(n as f64),
            pct_words(p)
        )),
        (None, Some((top1, _))) if top1 >= 50.0 => first.push(format!(
            "at 15 minutes one wallet held {}%",
            pct_words(top1)
        )),
        _ => {}
    }
    let fell = f.map(|(peak, peak_at, after, at)| {
        format!(
            "the pool's SOL fell from {} to {} within {} minutes",
            mind::sol_words(peak),
            mind::sol_words(after),
            (at - peak_at).num_minutes().max(1)
        )
    });
    let s = match (first.is_empty(), fell) {
        (false, Some(f)) => format!("{}, then {f}", first.join("; ")),
        (false, None) => first.join("; "),
        (true, Some(f)) => f,
        (true, None) => String::new(),
    };
    let mut ch = s.chars();
    ch.next()
        .map(|x| x.to_uppercase().collect::<String>() + ch.as_str())
        .unwrap_or_default()
}

/// One emptied pool as the lookup lists it.
fn emptied_row(c: &Coin, f: Option<(f64, DateTime<Utc>, f64, DateTime<Utc>)>) -> Value {
    let (top1, top10) = c
        .holders_15m()
        .map_or((None, None), |(a, b)| (Some(a), Some(b)));
    let biggest = c
        .moves
        .iter()
        .max_by(|a, b| a.sol.total_cmp(&b.sol))
        .map(|m| json!({"at": m.at.timestamp_millis(), "sol": round2(m.sol)}));
    let mut v = json!({
        "coin": c.name(), "mint": short(&c.g.mint),
        "graduated_at": c.g.graduated_at.timestamp_millis(),
        "sol_at_graduation": round2(c.g.sol_start),
        "pattern": pattern(c, f),
        "top1_pct_15m": top1, "top10_pct_15m": top10,
        "biggest_outflow": biggest,
        "split_supply": c.split().map(|(stage, n, p)| format!("{} ({} look)", split_words(n, p),
            STAGES.iter().find(|(s, _, _)| *s == stage).map_or("a", |s| s.2))),
        "passed_check": c.passed(),
    });
    if let Some((peak, peak_at, after, at)) = f {
        v["sol_peak"] = json!(peak);
        v["peak_at"] = json!(peak_at.timestamp_millis());
        v["sol_after"] = json!(after);
        v["emptied_at"] = json!(at.timestamp_millis());
        v["minutes_peak_to_empty"] = json!((at - peak_at).num_minutes().max(1));
        v["kept_pct"] = json!(round1(after / c.g.sol_start * 100.0));
    }
    v
}

async fn emptied_pools(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let w = window(input, cx.now, MAX_HOURS)?;
    let limit = input["limit"]
        .as_u64()
        .unwrap_or(MAX_LIST as u64)
        .clamp(1, MAX_LIST as u64) as usize;
    let all = coins(cx, w.from, w.to).await?;
    let mut emptied: Vec<&Coin> = all
        .iter()
        .filter(|c| c.emptied_within_hour().is_some())
        .collect();
    // Worst first: the most SOL lost from its peak, then the least kept.
    emptied.sort_by(|a, b| {
        let lost = |c: &Coin| c.peak().0 - c.first_dead().map_or(c.peak().0, |d| d.1);
        lost(b).total_cmp(&lost(a)).then(a.g.pool.cmp(&b.g.pool))
    });
    let n = emptied.len();
    let mut rows = vec![];
    let mut charts = vec![];
    for c in emptied.iter().take(limit) {
        let minutes = match c.first_dead().map(|d| d.0) {
            Some(t) => store::pool_sol_minutes(&cx.svc.store.pg, &c.g.pool, c.g.graduated_at, t)
                .await
                .map_err(tools::internal)?,
            None => vec![],
        };
        let f = fall(c, &minutes);
        rows.push(emptied_row(c, f));
        let mut points = c.sol_points();
        points.extend(minutes.iter().map(|(t, _, _, last)| (*t, round2(*last))));
        points.sort_by_key(|p| p.0);
        charts.push((*c, line_series(&points, "sol", "SOL in the pool", "sol")));
    }
    let old = all
        .iter()
        .filter(|c| cx.now >= c.g.graduated_at + Duration::hours(1))
        .count();
    let mut body = json!({
        "window": w.words, "graduates": all.len(), "emptied_within_an_hour": n,
        "of_graduates_at_least_an_hour_old": old,
        "definitions": DEFINITIONS,
        "pools": rows,
        "order": "the most SOL lost from its peak first",
        "chart": "a chart from this lookup draws one coin's pool SOL over time: name it with \"coin\" (its symbol), else the first",
    });
    tools::humanize(&mut body, cx.now);
    fit(&mut body, "pools", n);
    Ok(Out {
        outcome: if all.is_empty() {
            tools::EMPTY
        } else {
            tools::FOUND
        },
        body,
        kind: "graduates",
        reference: None,
        label: format!("Pools emptied within an hour, {}", w.words),
        series: parts(&charts),
        coins: vec![],
    })
}

// ---- item 3: filled_pools ----

async fn filled_pools(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let w = window(input, cx.now, MAX_HOURS)?;
    let all = coins(cx, w.from, w.to).await?;
    let found: Vec<&Coin> = all
        .iter()
        .filter(|c| c.split().is_some() || c.filled())
        .collect();
    let n = found.len();
    let mut rows = vec![];
    let mut charts = vec![];
    for c in found.iter().take(MAX_LIST) {
        let mut patterns = vec![];
        if c.split().is_some() {
            patterns.push("split supply");
        }
        if c.filled() {
            patterns.push("filled by few");
        }
        let first = c.look("15m");
        let latest = latest_state(c);
        rows.push(json!({
            "coin": c.name(), "mint": short(&c.g.mint),
            "graduated_at": c.g.graduated_at.timestamp_millis(),
            "patterns": patterns,
            "split_supply": c.split().map(|(stage, n, p)| format!("{} ({} look)", split_words(n, p),
                STAGES.iter().find(|(s, _, _)| *s == stage).map_or("a", |s| s.2))),
            "sol_at_graduation": round2(c.g.sol_start),
            "sol_15m": first.and_then(Coin::sol_of).map(round2),
            "trades_15m": first.and_then(|l| l.facts["trades"].as_i64()),
            "sol_latest": c.latest().and_then(Coin::sol_of).map(round2),
            "latest_look": latest.map(|l| l.0), "kept_pct": latest.map(|l| l.1), "now": latest.map(|l| l.2),
            "emptied_within_an_hour": c.emptied_within_hour().is_some(),
            "passed_check": c.passed(),
            "failed": c.failed().into_iter().map(|(_, w)| w).collect::<Vec<_>>(),
        }));
        charts.push((
            *c,
            line_series(&c.sol_points(), "sol", "SOL in the pool", "sol"),
        ));
    }
    let mut body = json!({
        "window": w.words, "graduates": all.len(), "found": n,
        "what": "split supply = at least 50% of the coin in 10 or more accounts holding the same amount (the largest accounts on Solana, the pool's vault left out; the count beyond the 20 listed is estimated from the supply); filled by few = the pool's SOL at least 10 times its graduation SOL at the 15-minute look, on fewer than 100 trades",
        "definitions": DEFINITIONS,
        "pools": rows,
    });
    tools::humanize(&mut body, cx.now);
    fit(&mut body, "pools", n);
    Ok(Out {
        outcome: if all.is_empty() {
            tools::EMPTY
        } else {
            tools::FOUND
        },
        body,
        kind: "graduates",
        reference: None,
        label: format!(
            "Graduates with a split supply or a pool filled by few, {}",
            w.words
        ),
        series: parts(&charts),
        coins: vec![],
    })
}

// ---- item 4: screen_scorecard ----

/// Alive at a look among some coins: (alive, of: looked at or dead before).
fn alive_at(coins: &[&Coin], i: usize, now: DateTime<Utc>) -> (usize, usize) {
    let mut alive = 0;
    let mut of = 0;
    for c in coins {
        match c.cell(i, now) {
            Cell::NotYet | Cell::Unknown => {}
            Cell::Alive(_) => {
                alive += 1;
                of += 1;
            }
            _ => of += 1,
        }
    }
    (alive, of)
}

/// The looks the scorecard follows: 1 hour, 6 hours, 24 hours.
const SCORE_STAGES: [usize; 3] = [1, 2, 3];

fn group_json(coins: &[&Coin], now: DateTime<Utc>) -> Value {
    let mut v = json!({"n": coins.len()});
    for i in SCORE_STAGES {
        let (a, of) = alive_at(coins, i, now);
        v[format!("alive_at_{}", STAGES[i].0)] = json!({"alive": a, "of": of, "pct": pct(a, of)});
    }
    v
}

pub fn scorecard_body(coins: &[Coin], days: i64, now: DateTime<Utc>) -> (Value, Option<Value>) {
    let screened: Vec<&Coin> = coins.iter().filter(|c| c.screen.is_some()).collect();
    let passed: Vec<&Coin> = screened
        .iter()
        .copied()
        .filter(|c| c.passed() == Some(true))
        .collect();
    let failed: Vec<&Coin> = screened
        .iter()
        .copied()
        .filter(|c| c.passed() == Some(false))
        .collect();
    let mut reasons: BTreeMap<String, (String, Vec<&Coin>)> = BTreeMap::new();
    for c in &failed {
        for (rule, words) in c.failed() {
            reasons
                .entry(rule)
                .or_insert_with(|| (words, vec![]))
                .1
                .push(c);
        }
    }
    let mut by: Vec<(String, (String, Vec<&Coin>))> = reasons.into_iter().collect();
    by.sort_by(|a, b| b.1.1.len().cmp(&a.1.1.len()).then(a.0.cmp(&b.0)));
    let by_reason: Vec<Value> = by
        .iter()
        .take(8)
        .map(|(rule, (words, cs))| {
            let mut g = group_json(cs, now);
            g["rule"] = json!(mind::rule_label(rule));
            g["failed_because"] = json!(words);
            g
        })
        .collect();
    let body = json!({
        "covers_days": days,
        "graduates": coins.len(), "checked": screened.len(),
        "definitions": DEFINITIONS,
        "passed": group_json(&passed, now),
        "failed": group_json(&failed, now),
        "by_failed_reason": by_reason,
        "note": "The check runs 15 minutes after a coin graduates. \"of\" counts the coins old enough and looked at by then (dead at an earlier look counts as dead). A coin can fail for more than one reason. Report it whichever way it comes out.",
    });
    let rows: Vec<Value> = SCORE_STAGES
        .iter()
        .filter_map(|&i| {
            let (a, n) = alive_at(&passed, i, now);
            let (b, m) = alive_at(&failed, i, now);
            (n + m > 0)
                .then(|| json!({"look": STAGES[i].2, "passed": pct(a, n), "failed": pct(b, m)}))
        })
        .collect();
    let series = (rows.len() >= 2).then(|| {
        json!({"kind": "bars", "xKey": "look", "stacked": false, "unit": "pct", "sources": ["solana"],
               "series": [{"key": "passed", "label": "No check failed: alive"}, {"key": "failed", "label": "Failed: alive"}],
               "rows": rows})
    });
    (body, series)
}

async fn screen_scorecard(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let days = match &input["days"] {
        Value::Null => 7,
        d => d
            .as_i64()
            .filter(|d| (1..=MAX_DAYS).contains(d))
            .ok_or(format!("days: 1 to {MAX_DAYS}"))?,
    };
    let coins = coins(cx, cx.now - Duration::days(days), cx.now).await?;
    let (mut body, series) = scorecard_body(&coins, days, cx.now);
    if coins.len() as i64 >= MAX_GRADUATES {
        body["covers"] = json!(format!(
            "the newest {} graduates only",
            mind::thousands(MAX_GRADUATES as f64)
        ));
    }
    tools::humanize(&mut body, cx.now);
    Ok(Out {
        outcome: if coins.iter().any(|c| c.screen.is_some()) {
            tools::FOUND
        } else {
            tools::EMPTY
        },
        body,
        kind: "graduates",
        reference: None,
        label: format!("The check's record, last {days} days"),
        series,
        coins: vec![],
    })
}

// ---- item 5: graduate_movers ----

/// The biggest gains (coin, price change %, its latest look) and the fastest
/// collapses (coin, minutes to dead).
pub type Movers<'a> = (Vec<(&'a Coin, f64, &'a LookRow)>, Vec<(&'a Coin, i64)>);

pub fn movers(coins: &[Coin], limit: usize) -> Movers<'_> {
    let mut up: Vec<(&Coin, f64, &LookRow)> = coins
        .iter()
        .filter_map(|c| {
            let l = c.latest()?;
            c.price_change(l)
                .filter(|p| p.is_finite())
                .map(|p| (c, p, l))
        })
        .filter(|(_, p, _)| *p > 0.0)
        .collect();
    up.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.g.pool.cmp(&b.0.g.pool)));
    up.truncate(limit);
    let mut down: Vec<(&Coin, i64)> = coins
        .iter()
        .filter_map(|c| c.minutes_to_dead().map(|m| (c, m)))
        .collect();
    down.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.g.pool.cmp(&b.0.g.pool)));
    down.truncate(limit);
    (up, down)
}

async fn graduate_movers(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let w = window(input, cx.now, MAX_HOURS)?;
    let limit = input["limit"]
        .as_u64()
        .unwrap_or(MAX_MOVERS as u64)
        .clamp(1, MAX_MOVERS as u64) as usize;
    let all = coins(cx, w.from, w.to).await?;
    let (up, down) = movers(&all, limit);
    let mut charts = vec![];
    let gainers: Vec<Value> = up
        .iter()
        .map(|(c, p, l)| {
            let points: Vec<(DateTime<Utc>, f64)> = std::iter::once((c.g.graduated_at, 0.0))
                .chain(c.looks.iter().filter_map(|l| c.price_change(l).map(|p| (l.at, round1(p)))))
                .collect();
            charts.push((*c, line_series(&points, "change", "Price since graduation", "pct")));
            json!({"coin": c.name(), "mint": short(&c.g.mint), "graduated_at": c.g.graduated_at.timestamp_millis(),
                   "price_change_pct": round1(*p), "times": round2(1.0 + p / 100.0),
                   "look": STAGES.iter().find(|(s, _, _)| *s == l.stage).map(|s| s.2),
                   "sol_at_graduation": round2(c.g.sol_start), "sol_now": Coin::sol_of(l).map(round2)})
        })
        .collect();
    let collapses: Vec<Value> = down
        .iter()
        .map(|(c, m)| {
            charts.push((*c, line_series(&c.sol_points(), "sol", "SOL in the pool", "sol")));
            json!({"coin": c.name(), "mint": short(&c.g.mint), "graduated_at": c.g.graduated_at.timestamp_millis(),
                   "minutes_to_dead": m, "sol_at_graduation": round2(c.g.sol_start), "sol_peak": round2(c.peak().0),
                   "sol_after": c.first_dead().map(|d| round2(d.1))})
        })
        .collect();
    let mut body = json!({
        "window": w.words, "graduates": all.len(),
        "biggest_gains": gainers,
        "fastest_collapses": collapses,
        "what": "price = the pool's SOL divided by its tokens; the change is at its latest look against graduation. Minutes to dead: from graduating to the first look (or recorded outflow) that saw its pool under 10% of its graduation SOL, so the fall happened by then.",
        "chart": "a chart from this lookup draws one coin over time (gains: price change; collapses: pool SOL): name it with \"coin\" (its symbol), else the first gainer",
    });
    tools::humanize(&mut body, cx.now);
    fit(&mut body, "fastest_collapses", down.len());
    Ok(Out {
        outcome: if all.is_empty() {
            tools::EMPTY
        } else {
            tools::FOUND
        },
        body,
        kind: "graduates",
        reference: None,
        label: format!("Biggest moves since graduation, {}", w.words),
        series: parts(&charts),
        coins: vec![],
    })
}

// ---- the lookups' table ----

/// The lookups in this module and the two beside it.
pub const NAMES: &[&str] = &[
    "graduation_report",
    "emptied_pools",
    "filled_pools",
    "screen_scorecard",
    "graduate_movers",
    "my_bags",
    "coin_origins",
    "receipts",
];

pub fn has(name: &str) -> bool {
    NAMES.contains(&name)
}

/// Runs one of them.
pub async fn run(cx: &mut Ctx<'_>, name: &str, input: &Value) -> Result<Out, Miss> {
    match name {
        "graduation_report" => graduation_report(cx, input).await,
        "emptied_pools" => emptied_pools(cx, input).await,
        "filled_pools" => filled_pools(cx, input).await,
        "screen_scorecard" => screen_scorecard(cx, input).await,
        "graduate_movers" => graduate_movers(cx, input).await,
        "my_bags" => super::bags::lookup(cx).await,
        "coin_origins" => super::origins::lookup(cx, input).await,
        "receipts" => super::receipts::lookup(cx, input).await,
        other => Err(format!("There is no lookup called {}.", super::clean(other, 30)).into()),
    }
}

/// Plain words for one of them about to run.
pub fn step_words(name: &str) -> Option<&'static str> {
    Some(match name {
        "graduation_report" => "Counting today's graduates by how much of their pool they kept",
        "emptied_pools" => "Finding pools emptied within an hour",
        "filled_pools" => "Looking for split supplies and pools filled by few",
        "screen_scorecard" => "Scoring the brain's check against what happened",
        "graduate_movers" => "Finding the biggest moves since graduation",
        "my_bags" => "Reading the coins in your wallet",
        "coin_origins" => "Reading the coin's first transactions on Solana",
        "receipts" => "Finding the brain's flags and where each was sealed",
        _ => return None,
    })
}

/// Who their data comes from.
pub fn sources(name: &str) -> Vec<String> {
    if has(name) {
        vec!["solana".into()]
    } else {
        vec![]
    }
}

// ---- charts drawn from these lookups ----

/// A chart drawn `from` one of these lookups' series (`bars`, `lines`, or
/// `parts`, one per coin): the rows are the lookup's own, never retyped.
/// `None` when the series is another kind.
pub fn chart_from(v: &Value, kind: &str, s: &Value, out: &Value) -> Option<Result<Value, String>> {
    match s["kind"].as_str()? {
        "parts" => {
            // A pool's address as written (base58 is case-sensitive), else
            // a symbol in any case.
            let want = v["coin"].as_str().map(|c| {
                super::clean(c, 60)
                    .trim()
                    .trim_start_matches('$')
                    .to_string()
            });
            let key = want
                .and_then(|w| {
                    s["parts"].get(w.as_str()).map(|_| w.clone()).or_else(|| {
                        s["names"][w.to_lowercase().as_str()]
                            .as_str()
                            .map(String::from)
                    })
                })
                .or_else(|| s["first"].as_str().map(String::from))?;
            let part = s["parts"].get(key.as_str())?;
            chart_from(v, kind, part, out)
        }
        "bars" => Some(bars(kind, s, out.clone())),
        "lines" => Some(lines(kind, s, out.clone())),
        _ => None,
    }
}

fn take_series(s: &Value) -> Vec<Value> {
    s["series"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| {
            Some(json!({"key": x["key"].as_str()?, "label": super::clean(x["label"].as_str().unwrap_or(""), 30)}))
        })
        .take(4)
        .collect()
}

fn with_unit(mut out: Value, s: &Value) -> Value {
    match s["unit"].as_str() {
        Some(u @ ("usd" | "sol" | "pct" | "count")) => out["unit"] = json!(u),
        _ => {
            if let Some(o) = out.as_object_mut() {
                o.remove("unit");
            }
        }
    }
    if let Some(src) = s["sources"].as_array() {
        out["sources"] = json!(src);
    }
    out
}

fn bars(kind: &str, s: &Value, out: Value) -> Result<Value, String> {
    if kind != "bar" {
        return Err("only a bar chart can be drawn from this lookup's counts".into());
    }
    let rows = s["rows"]
        .as_array()
        .filter(|r| (2..=24).contains(&r.len()))
        .ok_or("a chart without 2 to 24 bars was left out")?;
    let mut out = with_unit(out, s);
    out["type"] = json!("bar");
    out["xKey"] = s["xKey"].clone();
    out["series"] = json!(take_series(s));
    if s["stacked"] == true {
        out["stacked"] = json!(true);
    }
    out["data"] = json!(rows);
    Ok(out)
}

fn lines(kind: &str, s: &Value, out: Value) -> Result<Value, String> {
    if !matches!(kind, "line" | "area" | "candle") {
        return Err("only a line chart can be drawn from a coin's looks".into());
    }
    let rows = s["rows"]
        .as_array()
        .filter(|r| r.len() >= 2)
        .ok_or("a chart without enough points was left out")?;
    let mut out = with_unit(out, s);
    out["type"] = json!(if kind == "area" { "area" } else { "line" });
    out["xKey"] = json!("t");
    out["time"] = json!(true);
    out["series"] = json!(take_series(s));
    out["data"] = json!(rows);
    Ok(out)
}

// ---- chain links under an answer ----

fn signature_like(s: &str) -> bool {
    (64..=88).contains(&s.len()) && bs58::decode(s).into_vec().is_ok_and(|b| b.len() == 64)
}

/// The chain links a lookup's series carries, checked: each a coin's (or a
/// wallet's) label with its pool, mint, graduation transaction or wallet,
/// only real addresses and signatures, at most [`MAX_LINKS`].
pub fn links_of(series: Option<&Value>) -> Value {
    let Some(a) = series.and_then(|s| s["links"].as_array()) else {
        return json!([]);
    };
    let addr = |v: &Value| {
        v.as_str()
            .filter(|s| crate::community::is_address(s))
            .map(|s| json!(s))
    };
    Value::Array(
        a.iter()
            .take(MAX_LINKS)
            .filter_map(|l| {
                let mut o = serde_json::Map::new();
                o.insert(
                    "label".into(),
                    json!(super::clean(l["label"].as_str().unwrap_or(""), 20)),
                );
                for k in ["pool", "mint", "wallet"] {
                    if let Some(x) = addr(&l[k]) {
                        o.insert(k.into(), x);
                    }
                }
                if let Some(t) = l["tx"].as_str().filter(|t| signature_like(t)) {
                    o.insert("tx".into(), json!(t));
                }
                // receipts: the flag's proof page and the transaction that sealed it.
                if let Some(p) = l["proof"].as_str().and_then(super::receipts::proof_record) {
                    o.insert("proof".into(), json!(p));
                }
                if let Some(t) = l["seal"].as_str().filter(|t| signature_like(t)) {
                    o.insert("seal".into(), json!(t));
                }
                (o.len() > 1).then_some(Value::Object(o))
            })
            .collect(),
    )
}

// ---- suggested questions ----

/// The first suggested question, word for word.
pub const ITEM1: &str = "How many of today's PumpSwap graduates are already dead?";

/// The Ask panel's suggested questions, turned
/// every ten minutes so the first ones change. Item 8 only once its lookup
/// (`receipts`) is one of the tools.
pub async fn suggested(svc: &crate::Service, c: &crate::community::Community) -> Vec<String> {
    let mut v: Vec<String> = vec![
        ITEM1.into(),
        "Show me today's rugs.".into(),
        "Which graduates faked their pool?".into(),
        "Does the brain's safety check actually work?".into(),
        "Biggest moves since graduation today.".into(),
        "Roast my bags.".into(),
    ];
    // "Who really owns this coin?" (the ownership map, which answers what
    // "Who's behind this coin?" asked with the whole map) with a recent
    // graduate's symbol.
    let sym = match mind::today(svc, c).await {
        Ok(t) => t["graduated"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|x| x["symbol"].as_str().and_then(super::plain_symbol))
            .filter(|s| !crate::community::names::blocked(s)),
        Err(_) => None,
    };
    v.push(crate::community::ownership::ask::suggested(sym.as_deref()));
    if tools::TOOLS.iter().any(|t| t.name == "receipts") {
        v.push("Prove the brain called it.".into());
    }
    let turn = (c.now().timestamp() / 600) as usize % v.len();
    v.rotate_left(turn);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(h: u32, m: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 19, h, m, 0).unwrap()
    }

    fn grad(pool: &str, t: DateTime<Utc>, sol: f64) -> GradRow {
        GradRow {
            pool: pool.into(),
            mint: format!("{pool}-mint"),
            symbol: Some(pool.to_uppercase()),
            name: None,
            graduated_at: t,
            signature: format!("{pool}-sig"),
            sol_start: sol,
            base_raw: 206_900_000_000_000.0,
        }
    }

    fn look(pool: &str, stage: &str, t: DateTime<Utc>, f: Value) -> LookRow {
        LookRow {
            pool: pool.into(),
            stage: stage.into(),
            at: t,
            facts: f,
        }
    }

    /// The three graduates of 19 Dec 2026 as the brain stored them
    /// (production rows), with the split facts their holders show.
    fn usqr() -> Vec<Coin> {
        let path = format!(
            "{}/tests/fixtures/community/viral-looks.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut gs: Vec<GradRow> = vec![];
        let mut looks = vec![];
        let ts = |s: &str| {
            DateTime::parse_from_str(&format!("{s}00"), "%Y-%m-%d %H:%M:%S%.f%#z")
                .or_else(|_| DateTime::parse_from_str(&format!("{s}00"), "%Y-%m-%d %H:%M:%S%#z"))
                .unwrap()
                .with_timezone(&Utc)
        };
        for r in v["rows"].as_array().unwrap() {
            let pool = r["pool"].as_str().unwrap();
            if !gs.iter().any(|g| g.pool == pool) {
                gs.push(GradRow {
                    pool: pool.into(),
                    mint: r["mint"].as_str().unwrap().into(),
                    symbol: Some("USQR".into()),
                    name: None,
                    graduated_at: ts(r["graduated_at"].as_str().unwrap()),
                    signature: "s".into(),
                    sol_start: r["quote_raw"].as_str().unwrap().parse::<f64>().unwrap() / 1e9,
                    base_raw: r["base_raw"].as_str().unwrap().parse().unwrap(),
                });
            }
            let mut f = r["facts"].clone();
            // What `live::split_supply` finds in each look's holders
            // (tested in `live`): 51BDEh… split at 15m, 2X6Eqg… at 6h.
            let split = match (&pool[..6], r["stage"].as_str().unwrap()) {
                ("51BDEh", "15m") | ("2X6Eqg", "6h") => Some((2000, 99.7)),
                _ => None,
            };
            f["split_checked"] = json!(true);
            f["split_accounts"] = json!(split.map(|s| s.0));
            f["split_pct"] = json!(split.map(|s| s.1));
            looks.push(look(
                pool,
                r["stage"].as_str().unwrap(),
                ts(r["at"].as_str().unwrap()),
                f,
            ));
        }
        if let Some(g) = gs.iter_mut().find(|g| g.pool.starts_with("3cEeny")) {
            g.symbol = Some("BXX".into());
        }
        if let Some(g) = gs.iter_mut().find(|g| g.pool.starts_with("2X6Eqg")) {
            g.symbol = Some("USQR2".into());
        }
        Coin::assemble(gs, looks, vec![], vec![])
    }

    fn by<'a>(cs: &'a [Coin], p: &str) -> &'a Coin {
        cs.iter().find(|c| c.g.pool.starts_with(p)).unwrap()
    }

    #[test]
    fn the_real_graduates_read_as_emptied_split_and_filled() {
        let cs = usqr();
        let now = at(14, 0);
        let u = by(&cs, "51BDEh");
        // 85 SOL at graduation, 5,068 at 15 minutes on 49 trades, 0.46 at an hour.
        assert!(u.filled());
        assert_eq!(u.split(), Some(("15m", 2000, 99.7)));
        let (t, sol) = u.emptied_within_hour().unwrap();
        assert_eq!(sol, 0.46);
        assert_eq!(t, u.look("1h").unwrap().at);
        assert_eq!(u.peak().0, 5068.04);
        assert_eq!(u.cell(0, now), Cell::Alive(5068.04 / 84.990359056 * 100.0));
        assert!(matches!(u.cell(1, now), Cell::Dead(_, false)));
        // No 24-hour look (it was dead at 6h): still dead, carried.
        assert!(matches!(u.cell(3, at(23, 59)), Cell::NotYet));
        assert!(matches!(
            u.cell(3, at(23, 59) + Duration::hours(3)),
            Cell::Dead(_, true)
        ));
        let f = fall(u, &[]).unwrap();
        assert_eq!((f.0, f.2), (5068.04, 0.46));
        assert_eq!((f.3 - f.1).num_minutes(), 45);
        assert_eq!(
            pattern(u, Some(f)),
            "Its pool went from 85 to 5,068 SOL in 15 minutes on 49 trades; at 15 minutes about 2,000 wallets held exactly the same amount (99.7% of the coin), then the pool's SOL fell from 5,068 to 0.46 within 45 minutes"
        );
        // 2X6Eqg…: one wallet 99.7% at 15m; split by 6h; its pool still full.
        let x = by(&cs, "2X6Eqg");
        assert!(x.filled());
        assert_eq!(x.split(), Some(("6h", 2000, 99.7)));
        assert_eq!(x.emptied_within_hour(), None);
        assert!(matches!(x.cell(2, now), Cell::Alive(_)));
        assert_eq!(x.holders_15m(), Some((99.7, 99.7)));
        // 3cEeny…: 79.9% in one wallet, 85 → 200 SOL: neither pattern.
        let y = by(&cs, "3cEeny");
        assert!(!y.filled());
        assert_eq!(y.split(), None);
        assert!(y.price_change(y.latest().unwrap()).unwrap() > 0.0);
    }

    #[test]
    fn the_report_counts_each_look_with_carried_deaths() {
        let cs = usqr();
        let now = at(14, 0);
        let w = Window {
            from: at(0, 0),
            to: now,
            words: "the last 24 hours".into(),
        };
        let (b, s) = graduation_report_body(&cs, &w, now);
        assert_eq!(b["graduates"], 3);
        assert_eq!(b["stages"][0]["look"], "15 minutes");
        assert_eq!(b["stages"][0]["alive"], 3);
        assert_eq!(b["stages"][1]["dead"], 1);
        assert_eq!(b["stages"][1]["alive"], 2);
        assert_eq!(b["stages"][1]["dead_pct"], 33.3);
        assert_eq!(b["emptied_within_an_hour"]["n"], 1);
        assert_eq!(
            b["emptied_within_an_hour"]["of_graduates_at_least_an_hour_old"],
            3
        );
        // The median kept share at an hour: 0.5%, 235.3%, 5,961%: 235.3.
        assert_eq!(b["median_kept_pct_at_1h"], 235.3);
        assert!(b["definitions"].as_str().unwrap().contains("under 10%"));
        let s = s.unwrap();
        assert_eq!(s["kind"], "bars");
        assert_eq!(s["stacked"], true);
        assert_eq!(s["rows"].as_array().unwrap().len(), 3);
        // A look not taken, coin alive before it: not looked at.
        let g = grad("p", at(10, 0), 85.0);
        let c = Coin::assemble(
            vec![g],
            vec![look("p", "15m", at(10, 15), json!({"sol": 80.0}))],
            vec![],
            vec![],
        );
        assert_eq!(c[0].cell(1, at(12, 0)), Cell::Unknown);
        assert_eq!(stage_counts(&c, at(12, 0))[1].unknown, 1);
    }

    #[test]
    fn an_outflow_within_the_hour_empties_a_pool_and_sets_its_fall() {
        let g = grad("p", at(10, 0), 85.0);
        let mv = MoveRow {
            pool: "p".into(),
            kind: "drop".into(),
            at: at(10, 38),
            sol: 4000.0,
            before_sol: 4100.0,
            after_sol: 2.0,
        };
        let c = &Coin::assemble(
            vec![g],
            vec![look("p", "15m", at(10, 15), json!({"sol": 4000.0}))],
            vec![],
            vec![mv],
        )[0];
        assert_eq!(c.emptied_within_hour(), Some((at(10, 38), 2.0)));
        assert_eq!(c.minutes_to_dead(), Some(38));
        // Minute readings sharpen the peak and the time it emptied.
        let minutes = vec![
            (at(10, 20), 4200.0, 4150.0, 4190.0),
            (at(10, 31), 4100.0, 3.0, 3.0),
        ];
        let f = fall(c, &minutes).unwrap();
        assert_eq!((f.0, f.1, f.2, f.3), (4200.0, at(10, 20), 3.0, at(10, 31)));
        assert!(pattern(c, Some(f)).contains("within 11 minutes"));
    }

    #[test]
    fn the_scorecard_counts_passed_and_failed_and_each_reason() {
        let now = at(23, 0);
        let mk = |p: &str, pass: bool, rules: Value, sol1h: f64| {
            (
                grad(p, at(10, 0), 85.0),
                look(p, "1h", at(11, 0), json!({"sol": sol1h})),
                ScreenRow {
                    pool: p.into(),
                    at: at(10, 15),
                    pass,
                    rules,
                },
            )
        };
        let fail_split = json!([{"rule": "split_supply", "pass": false, "reason": "about 2,000 wallets hold exactly the same amount: 99.7% of the coin", "read": {"split_pct": 99.7}}]);
        let fail_holders = json!([{"rule": "holders", "pass": false, "reason": "the top 10 holders (not counting the pool) hold over 50% (or unknown)", "read": {"top10_ex_pool_pct": 91.0}}]);
        let rows = [
            mk("a", true, json!([]), 80.0),
            mk("b", true, json!([]), 1.0),
            mk("c", false, fail_split, 0.4),
            mk("d", false, fail_holders.clone(), 60.0),
            mk("e", false, fail_holders, 2.0),
        ];
        let cs = Coin::assemble(
            rows.iter().map(|r| r.0.clone()).collect(),
            rows.iter().map(|r| r.1.clone()).collect(),
            rows.iter().map(|r| r.2.clone()).collect(),
            vec![],
        );
        let (b, s) = scorecard_body(&cs, 7, now);
        assert_eq!(b["checked"], 5);
        assert_eq!(b["passed"]["n"], 2);
        assert_eq!(b["passed"]["alive_at_1h"]["alive"], 1);
        assert_eq!(b["passed"]["alive_at_1h"]["pct"], 50.0);
        assert_eq!(b["failed"]["alive_at_1h"]["pct"], 33.3);
        let r = b["by_failed_reason"].as_array().unwrap();
        assert_eq!(r[0]["rule"], "Its top holders don't own most of it");
        assert_eq!(r[0]["n"], 2);
        assert_eq!(
            r[1]["failed_because"],
            "about 2,000 wallets hold exactly the same amount: 99.7% of the coin"
        );
        // No 6h or 24h looks: those coins aren't counted there.
        assert_eq!(
            b["passed"]["alive_at_6h"]["of"], 1,
            "b was dead at 1h, carried"
        );
        let s = s.unwrap();
        assert_eq!(s["stacked"], false);
        assert_eq!(s["rows"][0]["passed"], 50.0);
        // TM-53: the chart's labels never say "passed".
        for l in s["series"].as_array().unwrap() {
            assert!(
                !crate::community::claims::says_passed(l["label"].as_str().unwrap()),
                "{l}"
            );
        }
    }

    #[test]
    fn movers_rank_gains_by_price_and_collapses_by_minutes() {
        let cs = usqr();
        let (up, down) = movers(&cs, 5);
        assert_eq!(up[0].0.g.pool[..6].to_string(), "2X6Eqg");
        assert_eq!(down.len(), 1);
        assert_eq!(down[0].0.g.pool[..6].to_string(), "51BDEh");
        assert_eq!(down[0].1, 60);
    }

    #[test]
    fn charts_come_only_from_the_lookups_rows() {
        let cs = usqr();
        let w = Window {
            from: at(0, 0),
            to: at(14, 0),
            words: "x".into(),
        };
        let (_, s) = graduation_report_body(&cs, &w, at(14, 0));
        let s = s.unwrap();
        let out = json!({"type": "bar", "title": "Today"});
        let c = chart_from(&json!({"type": "bar", "from": "e1"}), "bar", &s, &out)
            .unwrap()
            .unwrap();
        assert_eq!(c["stacked"], true);
        assert_eq!(c["xKey"], "look");
        assert_eq!(c["unit"], "count");
        assert_eq!(c["data"], s["rows"]);
        assert!(chart_from(&json!({}), "line", &s, &out).unwrap().is_err());
        // One coin of several, by symbol; the first by default.
        let a = &cs[0];
        let b = &cs[1];
        let p = parts(&[
            (
                a,
                line_series(&a.sol_points(), "sol", "SOL in the pool", "sol"),
            ),
            (
                b,
                line_series(&b.sol_points(), "sol", "SOL in the pool", "sol"),
            ),
        ])
        .unwrap();
        let want = b.symbol().unwrap();
        let c = chart_from(&json!({"coin": format!("${want}")}), "line", &p, &out)
            .unwrap()
            .unwrap();
        assert_eq!(c["time"], true);
        assert_eq!(c["data"].as_array().unwrap().len(), b.sol_points().len());
        // By its pool's address, as written (base58 has capitals), and by its
        // symbol in any case (review F7).
        assert!(b.g.pool.chars().any(|ch| ch.is_ascii_uppercase()));
        let want_rows =
            line_series(&b.sol_points(), "sol", "SOL in the pool", "sol")["rows"].clone();
        assert_ne!(
            want_rows,
            line_series(&a.sol_points(), "sol", "SOL in the pool", "sol")["rows"]
        );
        for coin in [
            b.g.pool.clone(),
            want.to_lowercase(),
            format!("${}", want.to_uppercase()),
        ] {
            let c = chart_from(&json!({"coin": coin}), "line", &p, &out)
                .unwrap()
                .unwrap();
            assert_eq!(c["data"], want_rows, "{coin}");
        }
        let first = chart_from(&json!({}), "candle", &p, &out).unwrap().unwrap();
        assert_eq!(first["type"], "line");
        assert_eq!(
            first["data"].as_array().unwrap().len(),
            a.sol_points().len()
        );
        // Another kind of series isn't these lookups'.
        assert!(chart_from(&json!({}), "line", &json!({"rows": []}), &out).is_none());
    }

    #[test]
    fn links_are_only_real_addresses_and_signatures() {
        let pool = "51BDEhaTxfvqtQRyT3cVrJfRyDLZQgNEQqEggD8o4eXp";
        let sig = bs58::encode([7u8; 64]).into_string();
        let l = links_of(Some(&json!({"links": [
            {"label": "$USQR <b>", "pool": pool, "mint": "javascript:alert(1)", "tx": sig},
            {"label": "nothing", "pool": "not an address"},
        ]})));
        assert_eq!(l, json!([{"label": "$USQR ‹b›", "pool": pool, "tx": sig}]));
        assert_eq!(links_of(None), json!([]));
    }

    #[test]
    fn a_look_with_a_split_supply_says_so_on_the_brain_cam() {
        let f = json!({"sol_start": 84.99, "sol": 5068.04, "trades": 49, "top10_pct": 0.5,
                       "split_accounts": 2000, "split_pct": 99.7});
        assert_eq!(
            mind::look_words("$USQR", "15m", &f),
            "First look at $USQR, 15 minutes after graduating: its pool grew from 85 to 5,068 SOL, 49 trades, about 2,000 wallets hold exactly the same amount: 99.7% of the coin."
        );
        let f = json!({"sol": 80.0, "top10_pct": 31.4, "split_accounts": null, "split_pct": null});
        assert!(mind::look_words("$X", "1h", &f).contains("the 10 largest wallets hold 31%"));
    }

    #[test]
    fn windows_take_hours_or_a_day() {
        let now = at(14, 0);
        let w = window(&json!({}), now, MAX_HOURS).unwrap();
        assert_eq!(w.from, now - Duration::hours(24));
        let w = window(&json!({"day": "2026-12-18"}), now, MAX_HOURS).unwrap();
        assert_eq!((w.from, w.to), (at(0, 0) - Duration::days(1), at(0, 0)));
        let w = window(&json!({"day": "2026-12-19"}), now, MAX_HOURS).unwrap();
        assert_eq!(w.to, now);
        assert!(window(&json!({"day": "2026-11-01"}), now, MAX_HOURS).is_err());
        assert!(window(&json!({"hours": 0}), now, MAX_HOURS).is_err());
        assert_eq!(short("3ZL7abcdefghijkoTqw"), "3ZL7…oTqw");
    }
}
