//! "What usually happens to coins like this":
//! what happened to past graduates that looked like this coin at the same
//! age, with the sample size and the matching rule in words. History, never
//! a forecast; all of it computed here from the chain watch's records.
//!
//! - A coin is matched at its latest look among 15 minutes, 1 hour and 6
//!   hours (as of a time: now, or the moment of a holder's buy for item 8),
//!   against other graduates of the last `community.facts.lookback_days`
//!   that had the same look by then.
//! - Exact on the brain's check (passed or failed, when this coin was
//!   checked), a split supply (most of the coin in look-alike accounts) and
//!   "filled by few" (its 15-minute look); then the
//!   `community.facts.lookalikes` nearest by the pool's SOL against what it
//!   graduated with (ratio, on a log scale: a doubling is one step), the top
//!   holder's share (10 points a step), the trades since graduating (a
//!   doubling a step) and, when the coin has an ownership map at that look,
//!   the largest entity's share (10 points a step; a graduate without a map
//!   counts its top holder's share there, the least its largest entity is
//!   known to hold: the entity holding the top wallet holds at least that),
//!   within [`MAX_DISTANCE`] steps. A figure this coin
//!   lacks is left out of the match (and said so); a graduate lacking one
//!   this coin has isn't a look-alike.
//! - Outcomes at 1 hour, 6 hours, 24 hours and 7 days (the looks after the
//!   one matched on): alive, dying or dead by the share of graduation SOL
//!   kept (`viral`'s definitions: a coin dead at a look and not looked at
//!   again counts as dead), with the median kept, each with its own count
//!   (a graduate too young for a look, or not looked at, isn't counted there).
//! - Fewer than `community.facts.min_sample` coins at a look: counts only,
//!   no percentages, and the answer says so.
//! - Before its first look (the first 15 minutes), there is nothing to match
//!   on: every graduate of the window is the sample, and the words say so.

use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use mb_store::community_facts::{SampleGrad, SampleLook};
use serde_json::{Value, json};

use crate::community::ask::viral::{self, DEAD_PCT, DEFINITIONS, STAGES};
use crate::community::graduations::{FILLED_MAX_TRADES, FILLED_TIMES, pct_words};
use crate::community::mind;

/// The looks a coin is matched at, earliest first.
pub const MATCH_STAGES: [&str; 3] = ["15m", "1h", "6h"];
/// The looks whose outcomes are reported.
pub const OUTCOME_STAGES: [&str; 4] = ["1h", "6h", "24h", "7d"];
/// A look-alike is at most this many steps away.
pub const MAX_DISTANCE: f64 = 3.0;
/// One step: a doubling of the pool's SOL ratio or of the trades, or this
/// many points of the top holder's share.
pub const TOP1_STEP: f64 = 10.0;
/// A split supply: at least this share of the coin in look-alike accounts.
pub const SPLIT_PCT: f64 = viral::SPLIT_PCT;

fn stage_index(stage: &str) -> Option<usize> {
    STAGES.iter().position(|(s, _, _)| *s == stage)
}

fn stage_words(stage: &str) -> &'static str {
    STAGES
        .iter()
        .find(|(s, _, _)| *s == stage)
        .map_or("", |s| s.2)
}

/// "15-minute", "1-hour", "6-hour".
pub fn look_adj(stage: &str) -> &'static str {
    match stage {
        "15m" => "15-minute",
        "1h" => "1-hour",
        "6h" => "6-hour",
        "24h" => "24-hour",
        "3d" => "3-day",
        "7d" => "7-day",
        _ => "",
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// A past graduate: its row and its looks (stage order).
#[derive(Clone, Debug)]
pub struct Sample {
    pub g: SampleGrad,
    pub looks: Vec<SampleLook>,
}

/// What a coin looked like at one look (as of a time).
#[derive(Clone, Debug, PartialEq)]
pub struct Features {
    pub stage: &'static str,
    /// The pool's SOL ÷ its graduation SOL.
    pub ratio: Option<f64>,
    pub top1: Option<f64>,
    /// The largest entity's share (likely view) in the coin's ownership map
    /// at this look, when it has one.
    pub entity_top1: Option<f64>,
    /// Trades since graduating, and whether that is a floor (1,000 read).
    pub trades: Option<(i64, bool)>,
    pub passed: Option<bool>,
    pub split: Option<bool>,
    pub filled: Option<bool>,
}

/// A graduate at one outcome look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    /// Too young for it (as of the time asked), or not looked at.
    NotKnown,
    Alive(f64),
    Dying(f64),
    Dead(f64),
}

impl Sample {
    pub fn assemble(gs: Vec<SampleGrad>, looks: Vec<SampleLook>) -> Vec<Sample> {
        let mut by: std::collections::HashMap<String, Sample> = gs
            .into_iter()
            .map(|g| (g.pool.clone(), Sample { g, looks: vec![] }))
            .collect();
        for l in looks {
            if stage_index(&l.stage).is_none() {
                continue;
            }
            if let Some(s) = by.get_mut(&l.pool) {
                s.looks.push(l);
            }
        }
        let mut out: Vec<Sample> = by
            .into_values()
            .map(|mut s| {
                s.looks.sort_by_key(|l| stage_index(&l.stage));
                s
            })
            .collect();
        out.sort_by(|a, b| {
            a.g.graduated_at
                .cmp(&b.g.graduated_at)
                .then(a.g.pool.cmp(&b.g.pool))
        });
        out
    }

    /// Its look at `stage` taken by `as_of`.
    pub fn look(&self, stage: &str, as_of: DateTime<Utc>) -> Option<&SampleLook> {
        self.looks
            .iter()
            .find(|l| l.stage == stage && l.at <= as_of)
    }

    fn kept(&self, l: &SampleLook) -> Option<f64> {
        let s = l.sol.filter(|v| v.is_finite() && *v >= 0.0)?;
        (self.g.sol_start > 0.0).then_some(s / self.g.sol_start * 100.0)
    }

    /// The latest look it can be matched at by `as_of`.
    pub fn match_stage(&self, as_of: DateTime<Utc>) -> Option<&'static str> {
        MATCH_STAGES
            .iter()
            .rev()
            .find(|s| self.look(s, as_of).is_some_and(|l| l.sol.is_some()))
            .copied()
    }

    /// Whether its 15-minute look showed a pool filled by few.
    pub fn filled(&self, as_of: DateTime<Utc>) -> Option<bool> {
        let l = self.look("15m", as_of)?;
        let (sol, trades) = (l.sol?, l.trades?);
        if self.g.sol_start <= 0.0 {
            return None;
        }
        Some(
            sol >= FILLED_TIMES * self.g.sol_start
                && trades < FILLED_MAX_TRADES
                && l.trades_more != Some(true),
        )
    }

    /// What it looked like at `stage` (as of `as_of`); `None` without that
    /// look.
    pub fn features(&self, stage: &'static str, as_of: DateTime<Utc>) -> Option<Features> {
        let l = self.look(stage, as_of)?;
        let ratio = l
            .sol
            .filter(|_| self.g.sol_start > 0.0)
            .map(|s| s / self.g.sol_start);
        let split = match (l.split_pct, l.split_checked) {
            (Some(p), _) => Some(p >= SPLIT_PCT),
            (None, Some(true)) => Some(false),
            _ => None,
        };
        let passed = self
            .g
            .passed
            .filter(|_| self.g.checked_at.is_some_and(|t| t <= as_of));
        Some(Features {
            stage,
            ratio,
            top1: l.top1_pct.filter(|v| v.is_finite()),
            entity_top1: l.entity_top1_pct.filter(|v| v.is_finite()),
            trades: l.trades.map(|t| (t.max(0), l.trades_more == Some(true))),
            passed,
            split,
            filled: self.filled(as_of),
        })
    }

    /// It at the outcome look `stage` as of `as_of`.
    pub fn outcome(&self, stage: &str, as_of: DateTime<Utc>) -> Outcome {
        let Some(i) = stage_index(stage) else {
            return Outcome::NotKnown;
        };
        if as_of < self.g.graduated_at + Duration::minutes(STAGES[i].1) {
            return Outcome::NotKnown;
        }
        if let Some(k) = self.look(stage, as_of).and_then(|l| self.kept(l)) {
            return match viral::state_of(k) {
                "alive" => Outcome::Alive(k),
                "dying" => Outcome::Dying(k),
                _ => Outcome::Dead(k),
            };
        }
        // Dead at an earlier look and not looked at again: still dead.
        if let Some(k) = self.looks.iter().rev().find_map(|l| {
            let j = stage_index(&l.stage)?;
            let k = self.kept(l)?;
            (j < i && l.at <= as_of && k < DEAD_PCT).then_some(k)
        }) {
            return Outcome::Dead(k);
        }
        Outcome::NotKnown
    }

    /// Its latest look by `as_of`: (stage, kept %).
    pub fn latest(&self, as_of: DateTime<Utc>) -> Option<(&str, f64)> {
        self.looks
            .iter()
            .filter(|l| l.at <= as_of)
            .filter_map(|l| self.kept(l).map(|k| (l.stage.as_str(), k)))
            .next_back()
    }

    pub fn name(&self) -> String {
        match self
            .g
            .symbol
            .as_deref()
            .map(|s| crate::community::ask::clean(s, 16))
            .filter(|s| !s.is_empty())
        {
            Some(s) => format!(
                "${}",
                crate::community::names::shown(s.trim_start_matches('$'))
            ),
            None => viral::short(&self.g.pool),
        }
    }
}

/// How far a graduate's look is from the coin's, in steps, over the
/// figures the coin has. `None` when the graduate lacks one of them.
pub fn distance(target: &Features, other: &Features) -> Option<f64> {
    let mut d2 = 0.0;
    if let Some(r) = target.ratio {
        let o = other.ratio?;
        let x = (r.max(1e-3).ln() - o.max(1e-3).ln()) / std::f64::consts::LN_2;
        d2 += x * x;
    }
    if let Some(t) = target.top1 {
        let o = other.top1?;
        let x = (t - o) / TOP1_STEP;
        d2 += x * x;
    }
    if let Some((t, _)) = target.trades {
        let (o, _) = other.trades?;
        let x = ((1.0 + t as f64).ln() - (1.0 + o as f64).ln()) / std::f64::consts::LN_2;
        d2 += x * x;
    }
    // Entity concentration: a graduate without an ownership map counts its
    // top holder's share (its largest entity holds at least that).
    if let Some(e) = target.entity_top1 {
        let o = other.entity_top1.or(other.top1)?;
        let x = (e - o) / TOP1_STEP;
        d2 += x * x;
    }
    Some(d2.sqrt())
}

/// Whether a graduate passes the exact parts of the match.
pub fn same_kind(target: &Features, other: &Features) -> bool {
    if let Some(p) = target.passed
        && other.passed != Some(p)
    {
        return false;
    }
    // A split supply is rare: a coin with one is matched only with coins
    // seen with one; a coin without one with coins not seen with one.
    match target.split {
        Some(true) if other.split != Some(true) => return false,
        Some(false) if other.split == Some(true) => return false,
        _ => {}
    }
    match target.filled {
        Some(true) if other.filled != Some(true) => return false,
        Some(false) if other.filled == Some(true) => return false,
        _ => {}
    }
    true
}

/// One outcome look over the look-alikes.
#[derive(Clone, Debug, PartialEq)]
pub struct StageOutcome {
    pub stage: &'static str,
    pub n: usize,
    pub alive: usize,
    pub dying: usize,
    pub dead: usize,
    pub median_kept: Option<f64>,
}

/// A base rate: what it was matched on, how many, and what happened.
#[derive(Clone, Debug)]
pub struct BaseRate {
    pub as_of: DateTime<Utc>,
    /// The look matched at; `None` before the coin's first look.
    pub target: Option<Features>,
    /// Graduates of the window with the same look by then, and those of
    /// the same kind (the exact parts of the match).
    pub had_look: usize,
    pub candidates: usize,
    /// The look-alikes' pools (nearest first).
    pub lookalikes: Vec<String>,
    pub outcomes: Vec<StageOutcome>,
    pub min_sample: usize,
    pub lookback_days: i64,
    /// Minutes from graduation to `as_of`.
    pub minutes: i64,
}

/// The settings a base rate runs under.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub lookalikes: usize,
    pub min_sample: usize,
    pub lookback_days: i64,
}

/// The base rate for `coin` as of `as_of` among `samples` (the coin itself
/// left out).
pub fn base_rate(samples: &[Sample], coin: &Sample, as_of: DateTime<Utc>, p: Params) -> BaseRate {
    let stage = coin.match_stage(as_of);
    let target = stage.and_then(|s| coin.features(s, as_of));
    let others = samples.iter().filter(|s| {
        s.g.pool != coin.g.pool
            && s.g.graduated_at <= as_of
            && s.g.graduated_at >= as_of - Duration::days(p.lookback_days)
    });
    let (had_look, candidates, chosen): (usize, usize, Vec<&Sample>) = match &target {
        None => {
            let all: Vec<&Sample> = others.collect();
            (all.len(), all.len(), all)
        }
        Some(t) => {
            let with: Vec<(&Sample, Features)> = others
                .filter_map(|s| s.features(t.stage, as_of).map(|f| (s, f)))
                .collect();
            let had = with.len();
            let kind: Vec<&(&Sample, Features)> =
                with.iter().filter(|(_, f)| same_kind(t, f)).collect();
            let mut near: Vec<(f64, &Sample)> = kind
                .iter()
                .filter_map(|(s, f)| distance(t, f).map(|d| (d, *s)))
                .filter(|(d, _)| *d <= MAX_DISTANCE)
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.g.pool.cmp(&b.1.g.pool)));
            near.truncate(p.lookalikes);
            (had, kind.len(), near.into_iter().map(|(_, s)| s).collect())
        }
    };
    let after = target
        .as_ref()
        .and_then(|t| stage_index(t.stage))
        .unwrap_or(0);
    let outcomes = OUTCOME_STAGES
        .iter()
        .filter(|s| stage_index(s).is_some_and(|i| target.is_none() || i > after))
        .map(|stage| {
            let mut o = StageOutcome {
                stage,
                n: 0,
                alive: 0,
                dying: 0,
                dead: 0,
                median_kept: None,
            };
            let mut kept = vec![];
            for s in &chosen {
                match s.outcome(stage, as_of) {
                    Outcome::NotKnown => continue,
                    Outcome::Alive(k) => {
                        o.alive += 1;
                        kept.push(k)
                    }
                    Outcome::Dying(k) => {
                        o.dying += 1;
                        kept.push(k)
                    }
                    Outcome::Dead(k) => {
                        o.dead += 1;
                        kept.push(k)
                    }
                }
                o.n += 1;
            }
            o.median_kept = viral::median(&mut kept).map(round1);
            o
        })
        .collect();
    BaseRate {
        as_of,
        target,
        had_look,
        candidates,
        lookalikes: chosen.iter().map(|s| s.g.pool.clone()).collect(),
        outcomes,
        min_sample: p.min_sample,
        lookback_days: p.lookback_days,
        minutes: (as_of - coin.g.graduated_at).num_minutes().max(0),
    }
}

fn pct(n: usize, of: usize) -> f64 {
    if of == 0 {
        0.0
    } else {
        round1(n as f64 / of as f64 * 100.0)
    }
}

fn ratio_words(r: f64) -> String {
    if r >= 10.0 {
        format!("{}×", mind::thousands(r.round()))
    } else if r >= 0.1 {
        format!("{:.1}×", r)
    } else {
        format!("{:.2}×", r)
    }
}

fn check_words(p: Option<bool>) -> &'static str {
    match p {
        // Never "passed" (TM-53).
        Some(true) => "no failed check",
        Some(false) => "failed",
        None => "not checked",
    }
}

impl BaseRate {
    pub fn n(&self) -> usize {
        self.lookalikes.len()
    }

    /// Too few look-alikes for percentages.
    pub fn too_few(&self) -> bool {
        self.n() < self.min_sample
    }

    /// The matching rule in words.
    pub fn rule_words(&self) -> String {
        let Some(t) = &self.target else {
            return format!(
                "It graduated {} ago, before the brain's first look at 15 minutes, so nothing about it can be matched yet: these are all {} coins that graduated in the last {} days, not ones picked to be like it.",
                super::age_words(self.minutes),
                mind::thousands(self.n() as f64),
                self.lookback_days
            );
        };
        let mut exact = vec![];
        if let Some(p) = t.passed {
            exact.push(if p {
                "no failed check at the brain's check".to_string()
            } else {
                "the brain's check failed".to_string()
            });
        }
        match t.split {
            Some(true) => exact.push("a split supply".into()),
            Some(false) => exact.push("no split supply".into()),
            None => {}
        }
        match t.filled {
            Some(true) => exact.push("a pool filled by few at 15 minutes".into()),
            Some(false) => exact.push("not filled by few".into()),
            None => {}
        }
        let mut near = vec![];
        let mut left_out = vec![];
        match t.ratio {
            Some(r) => near.push(format!(
                "the pool's SOL against graduation ({})",
                ratio_words(r)
            )),
            None => left_out.push("its pool's SOL"),
        }
        match t.top1 {
            Some(v) => near.push(format!("the top holder's share ({}%)", pct_words(v))),
            None => left_out.push("its top holder"),
        }
        if let Some(v) = t.entity_top1 {
            near.push(format!(
                "the largest entity's share in its ownership map ({}%)",
                pct_words(v)
            ));
        }
        match t.trades {
            Some((n, more)) => near.push(format!(
                "trades since graduating ({}{})",
                if more { "at least " } else { "" },
                mind::thousands(n as f64)
            )),
            None => left_out.push("its trades"),
        }
        let mut s = format!(
            "Matched at its {} look against graduates of the last {} days at the same look",
            look_adj(t.stage),
            self.lookback_days
        );
        if !exact.is_empty() {
            s.push_str(&format!(" with {}", join_and(&exact)));
        }
        s.push_str(&format!(
            " ({} coins); then the {} nearest by {}.",
            mind::thousands(self.candidates as f64),
            mind::thousands(self.n() as f64),
            join_and(&near)
        ));
        if !left_out.is_empty() {
            s.push_str(&format!(
                " Not matched on {} (not read).",
                join_and(&left_out)
            ));
        }
        s
    }

    /// The headline in words: the latest look with enough coins.
    pub fn headline(&self) -> String {
        let n = self.n();
        if n == 0 {
            return "The brain has no past graduates like this one to compare it with yet.".into();
        }
        let like = if self.target.is_some() {
            "past graduates like it"
        } else {
            "graduates"
        };
        if self.too_few() {
            let known = self.outcomes.iter().rev().find(|o| o.n > 0);
            return match known {
                Some(o) => format!(
                    "Only {} {like} so far, too few for percentages: {} of the {} looked at {} were dead then.",
                    mind::thousands(n as f64),
                    o.dead,
                    o.n,
                    stage_words(o.stage)
                ),
                None => format!(
                    "Only {} {like} so far, and none old enough to say what happened.",
                    mind::thousands(n as f64)
                ),
            };
        }
        match self.outcomes.iter().rev().find(|o| o.n >= self.min_sample) {
            Some(o) => format!(
                "Of {} {like}, {}% were dead (under 10% of their starting SOL) at {}.",
                mind::thousands(o.n as f64),
                pct_words(pct(o.dead, o.n)),
                stage_words(o.stage)
            ),
            None => format!(
                "{} {like} so far, none old enough yet to say what happened.",
                mind::thousands(n as f64)
            ),
        }
    }

    /// What the coin looked like when matched.
    pub fn target_json(&self) -> Value {
        match &self.target {
            None => Value::Null,
            Some(t) => json!({
                "look": stage_words(t.stage),
                "pool_vs_graduation": t.ratio.map(|r| if r >= 10.0 { r.round() } else { (r * 100.0).round() / 100.0 }),
                "top_holder_pct": t.top1.map(round1),
                "trades": t.trades.map(|x| x.0),
                "trades_at_least": t.trades.map(|x| x.1),
                "check": check_words(t.passed),
                "split_supply": t.split,
                "filled_by_few": t.filled,
            }),
        }
    }

    pub fn outcomes_json(&self) -> Value {
        Value::Array(
            self.outcomes
                .iter()
                .map(|o| {
                    let mut v = json!({"at": stage_words(o.stage), "stage": o.stage, "coins": o.n,
                                       "alive": o.alive, "dying": o.dying, "dead": o.dead,
                                       "median_kept_pct": o.median_kept});
                    if o.n >= self.min_sample {
                        v["alive_pct"] = json!(pct(o.alive, o.n));
                        v["dying_pct"] = json!(pct(o.dying, o.n));
                        v["dead_pct"] = json!(pct(o.dead, o.n));
                    } else {
                        v["too_few"] = json!(true);
                    }
                    v
                })
                .collect(),
        )
    }

    /// A stacked bar chart's series of the shares at each look with enough
    /// coins (`None` under two such looks).
    pub fn series(&self) -> Option<Value> {
        let rows: Vec<Value> = self
            .outcomes
            .iter()
            .filter(|o| o.n >= self.min_sample)
            .map(|o| {
                json!({"look": stage_words(o.stage), "alive": pct(o.alive, o.n),
                       "dying": pct(o.dying, o.n), "dead": pct(o.dead, o.n)})
            })
            .collect();
        (rows.len() >= 2).then(|| {
            json!({"kind": "bars", "stacked": true, "xKey": "look", "unit": "pct",
                   "series": [{"key": "alive", "label": "Alive"}, {"key": "dying", "label": "Dying"},
                              {"key": "dead", "label": "Dead"}],
                   "rows": rows, "sources": ["solana"]})
        })
    }
}

fn join_and(v: &[impl AsRef<str>]) -> String {
    let v: Vec<&str> = v.iter().map(|s| s.as_ref()).collect();
    match v.len() {
        0 => String::new(),
        1 => v[0].to_string(),
        2 => format!("{} and {}", v[0], v[1]),
        _ => format!("{} and {}", v[..v.len() - 1].join(", "), v[v.len() - 1]),
    }
}

/// The answer for a coin (the lookup's body, the API's answer): the
/// headline, the rule, the coin as matched, the outcomes and the
/// definitions. `name` is the coin's name as shown.
pub fn body(b: &BaseRate, coin: &Sample) -> Value {
    let now_state = coin.latest(b.as_of).map(|(stage, k)| {
        json!({"look": stage_words(stage), "kept_pct": round1(k), "state": viral::state_of(k)})
    });
    json!({
        "found": true,
        "coin": coin.name(),
        "pool": coin.g.pool,
        "mint": coin.g.mint,
        "graduated_minutes_ago": b.minutes,
        "words": b.headline(),
        "rule": b.rule_words(),
        "this_coin_when_matched": b.target_json(),
        "this_coin_latest_look": now_state,
        "lookalikes": b.n(),
        "same_kind": b.candidates,
        "outcomes": b.outcomes_json(),
        "too_few": b.too_few(),
        "min_sample": b.min_sample,
        "lookback_days": b.lookback_days,
        "definitions": DEFINITIONS,
        "note": "History, not a forecast: what happened to past graduates like this one, with how many. Say it that way (\"of 100 past graduates like it, 61% were dead at 24 hours\"); never say what this coin will do. With too_few, give counts only, no percentages.",
    })
}

/// The samples cache: every graduate of the window with its looks.
pub struct Cached {
    pub at: std::time::Instant,
    pub since: DateTime<Utc>,
    pub lookback_days: i64,
    pub samples: Arc<Vec<Sample>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn t(m: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 19, 0, 0, 0).unwrap() + Duration::minutes(m)
    }

    fn grad(pool: &str, at: DateTime<Utc>, passed: Option<bool>) -> SampleGrad {
        SampleGrad {
            pool: pool.into(),
            mint: format!("{pool}-mint"),
            symbol: Some(pool.to_uppercase()),
            graduated_at: at,
            sol_start: 85.0,
            passed,
            checked_at: passed.map(|_| at + Duration::minutes(15)),
        }
    }

    fn look(
        pool: &str,
        stage: &str,
        at: DateTime<Utc>,
        sol: f64,
        top1: f64,
        trades: i64,
    ) -> SampleLook {
        SampleLook {
            pool: pool.into(),
            stage: stage.into(),
            at,
            sol: Some(sol),
            top1_pct: Some(top1),
            trades: Some(trades),
            trades_more: Some(false),
            split_pct: None,
            split_checked: Some(true),
            entity_top1_pct: None,
        }
    }

    /// A graduate at `m` minutes with its 15-minute look (`sol`, `top1`,
    /// `trades`) and the SOL at its later looks.
    fn coin(
        pool: &str,
        m: i64,
        passed: bool,
        f: (f64, f64, i64),
        later: &[(&str, f64)],
    ) -> (SampleGrad, Vec<SampleLook>) {
        let g = grad(pool, t(m), Some(passed));
        let mut ls = vec![look(pool, "15m", t(m + 15), f.0, f.1, f.2)];
        for (stage, sol) in later {
            let after = STAGES.iter().find(|s| s.0 == *stage).unwrap().1;
            let mut l = look(pool, stage, t(m + after), *sol, f.1, f.2);
            if ["24h", "3d", "7d"].contains(stage) {
                l.top1_pct = None;
                l.trades = None;
            }
            ls.push(l);
        }
        (g, ls)
    }

    fn samples(v: Vec<(SampleGrad, Vec<SampleLook>)>) -> Vec<Sample> {
        let (gs, ls): (Vec<_>, Vec<_>) = v.into_iter().unzip();
        Sample::assemble(gs, ls.into_iter().flatten().collect())
    }

    const P: Params = Params {
        lookalikes: 3,
        min_sample: 3,
        lookback_days: 30,
    };

    #[test]
    fn look_alikes_match_the_check_exactly_then_the_nearest_figures() {
        let all = samples(vec![
            // Like the target: failed, 2× pool, top holder 10%, 200 trades.
            coin(
                "a",
                0,
                false,
                (170.0, 10.0, 200),
                &[("1h", 5.0), ("6h", 1.0)],
            ),
            coin(
                "b",
                10,
                false,
                (180.0, 12.0, 220),
                &[("1h", 30.0), ("6h", 2.0)],
            ),
            coin(
                "c",
                20,
                false,
                (160.0, 9.0, 190),
                &[("1h", 100.0), ("6h", 90.0)],
            ),
            // Further: a much bigger pool.
            coin(
                "d",
                30,
                false,
                (1700.0, 10.0, 200),
                &[("1h", 1600.0), ("6h", 1500.0)],
            ),
            // Passed: never a look-alike of a coin that failed.
            coin(
                "e",
                40,
                true,
                (170.0, 10.0, 200),
                &[("1h", 170.0), ("6h", 170.0)],
            ),
            // The target.
            coin("x", 600, false, (170.0, 11.0, 210), &[]),
        ]);
        let x = all.iter().find(|s| s.g.pool == "x").unwrap();
        let b = base_rate(&all, x, t(700), P);
        assert_eq!(b.target.as_ref().unwrap().stage, "15m");
        assert_eq!(b.had_look, 5);
        assert_eq!(b.candidates, 4, "e passed its check");
        assert_eq!(b.lookalikes, vec!["a", "b", "c"]);
        let o1 = &b.outcomes[0];
        assert_eq!(
            (o1.stage, o1.n, o1.alive, o1.dying, o1.dead),
            ("1h", 3, 1, 1, 1)
        );
        let o6 = &b.outcomes[1];
        assert_eq!((o6.stage, o6.n, o6.alive, o6.dead), ("6h", 3, 1, 2));
        // 24 hours: none of them that old by then.
        assert_eq!(b.outcomes[2].n, 0);
        assert!(!b.too_few());
        assert_eq!(
            b.headline(),
            "Of 3 past graduates like it, 66.7% were dead (under 10% of their starting SOL) at 6 hours."
        );
        let rule = b.rule_words();
        assert!(rule.contains("Matched at its 15-minute look"), "{rule}");
        assert!(rule.contains("the brain's check failed"), "{rule}");
        assert!(rule.contains("(4 coins); then the 3 nearest"), "{rule}");
        assert!(rule.contains("(2.0×)"), "{rule}");
        let s = b.series().unwrap();
        assert_eq!(s["rows"].as_array().unwrap().len(), 2);
        assert_eq!(s["rows"][1]["dead"], 66.7);
    }

    #[test]
    fn as_of_a_time_it_never_sees_what_came_after() {
        let all = samples(vec![
            coin(
                "a",
                0,
                false,
                (170.0, 10.0, 200),
                &[("1h", 5.0), ("6h", 1.0)],
            ),
            coin(
                "b",
                10,
                false,
                (170.0, 10.0, 200),
                &[("1h", 60.0), ("6h", 90.0)],
            ),
            // Graduated after the moment asked about: not a look-alike then.
            coin("c", 100, false, (170.0, 10.0, 200), &[("1h", 1.0)]),
            coin("x", 50, false, (170.0, 10.0, 200), &[("1h", 1.0)]),
        ]);
        let x = all.iter().find(|s| s.g.pool == "x").unwrap();
        // 70 minutes in: x's 15-minute look is known, a's and b's 1-hour
        // looks too, their 6-hour looks not yet.
        let b = base_rate(&all, x, t(70), P);
        assert_eq!(b.lookalikes, vec!["a", "b"]);
        assert_eq!((b.outcomes[0].n, b.outcomes[0].dead), (2, 1));
        assert_eq!(b.outcomes[1].n, 0, "the 6-hour looks hadn't happened");
        assert!(b.too_few());
        assert!(b.outcomes_json()[0]["dead_pct"].is_null());
        assert!(b.headline().starts_with("Only 2 past graduates like it so far, too few for percentages: 1 of the 2 looked at 1 hour were dead then."), "{}", b.headline());
        assert!(b.series().is_none());
        // Before x's first look: nothing to match on.
        let early = base_rate(&all, x, t(60), P);
        assert!(early.target.is_none());
        assert_eq!(early.lookalikes, vec!["a", "b"]);
        assert!(early.rule_words().contains("before the brain's first look"));
    }

    #[test]
    fn a_coin_dead_at_a_look_stays_dead_and_a_split_matches_only_splits() {
        let mut v = vec![
            coin("a", 0, false, (170.0, 0.0, 50), &[("1h", 2.0)]),
            coin("b", 10, false, (170.0, 0.0, 50), &[("1h", 2.0)]),
            coin("x", 20, false, (170.0, 0.0, 50), &[]),
        ];
        for (_, ls) in v.iter_mut() {
            ls[0].split_pct = Some(99.0);
        }
        v.push(coin("n", 30, false, (170.0, 0.0, 50), &[("1h", 170.0)]));
        let all = samples(v);
        let x = all.iter().find(|s| s.g.pool == "x").unwrap();
        let b = base_rate(&all, x, t(60 * 24 * 3), P);
        assert_eq!(b.lookalikes, vec!["a", "b"], "only the split ones");
        // Dead at 1 hour, never looked at again: dead at 6 hours and 24 hours.
        let o24 = b.outcomes.iter().find(|o| o.stage == "24h").unwrap();
        assert_eq!((o24.n, o24.dead), (2, 2));
        assert!(b.rule_words().contains("a split supply"));
        // Filled by few: 10× its graduation SOL at 15 minutes on few trades.
        assert_eq!(x.filled(t(60)), Some(false));
        let f = samples(vec![coin("f", 0, false, (900.0, 1.0, 40), &[])]);
        assert_eq!(f[0].filled(t(60)), Some(true));
    }

    #[test]
    fn distance_counts_doublings_and_points() {
        let f = |r: f64, t1: f64, tr: i64| Features {
            stage: "15m",
            ratio: Some(r),
            top1: Some(t1),
            entity_top1: None,
            trades: Some((tr, false)),
            passed: None,
            split: None,
            filled: None,
        };
        let d = distance(&f(2.0, 10.0, 100), &f(4.0, 10.0, 100)).unwrap();
        assert!((d - 1.0).abs() < 1e-9);
        let d = distance(&f(2.0, 10.0, 100), &f(2.0, 30.0, 100)).unwrap();
        assert!((d - 2.0).abs() < 1e-9);
        let mut no_top = f(2.0, 10.0, 100);
        no_top.top1 = None;
        assert!(distance(&f(2.0, 10.0, 100), &no_top).is_none());
        assert!(distance(&no_top, &f(2.0, 50.0, 100)).unwrap() < 1e-9);
    }

    #[test]
    fn entity_concentration_is_a_look_alike_feature() {
        let f = |t1: f64, e: Option<f64>| Features {
            stage: "15m",
            ratio: Some(2.0),
            top1: Some(t1),
            entity_top1: e,
            trades: Some((100, false)),
            passed: None,
            split: None,
            filled: None,
        };
        // Same top holder, entities 20 points apart: two steps.
        let d = distance(&f(10.0, Some(40.0)), &f(10.0, Some(20.0))).unwrap();
        assert!((d - 2.0).abs() < 1e-9);
        // A graduate without a map: its top holder stands in.
        let d = distance(&f(10.0, Some(30.0)), &f(10.0, None)).unwrap();
        assert!((d - 2.0).abs() < 1e-9);
        // A coin without a map is matched as before.
        assert!(distance(&f(10.0, None), &f(10.0, Some(90.0))).unwrap() < 1e-9);
    }

    /// The module doc says what the stand-in is (F9): the top holder's
    /// share is the least its largest entity is known to hold (the entity
    /// holding the top wallet holds at least that), never the most.
    #[test]
    fn the_doc_says_a_top_holder_is_the_least_its_entity_holds() {
        let doc: String = include_str!("base_rates.rs")
            .lines()
            .take_while(|l| l.starts_with("//!"))
            .map(|l| l.trim_start_matches("//!").trim())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            doc.contains("the least its largest entity is known to hold"),
            "{doc}"
        );
        assert!(!doc.contains("the most its largest entity"));
    }
}
