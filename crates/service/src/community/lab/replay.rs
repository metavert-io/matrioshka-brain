//! The replay: a rule over recorded graduates, in code, never seeing the
//! future.
//!
//! For each graduate, the rule's stage gives the moment it could buy: as it
//! graduated (the graduation as recorded, or the verdict at graduation when
//! the rule reads its facts), or at the brain's look 15 minutes, 1 hour or 6
//! hours later. The decision is taken at the moment the last fact it reads
//! was recorded (`decided_at`): a fact recorded later counts as not known,
//! and the coin isn't bought ([`Skip::Unrecorded`]). It buys one SOL's worth
//! at the price the brain had read by then (the stage's own read), through
//! PumpSwap's pool math with its fees (`mb_engine::amm`), so the trade's own
//! price impact counts.
//!
//! It sells at the first later moment the brain saw a price (a later look,
//! or the pool's reserves the brain recorded, a reading a minute at most, by
//! when each was available) where an exit holds: the pool dead, the price
//! at or under the stop, at or over the target, or the time held reached.
//! The sale is at that moment's price, not at the target (a target passed
//! between two readings sells at the next one). With no exit met and no
//! look still to come, the trade ends at the brain's last reading; with a
//! look still to come it is open, valued at its last reading.
//!
//! Everything here is a pure function of the records passed in and the
//! replay's time (`as_of`): every record after `as_of` is ignored, so a
//! decision made by then can't change when later records arrive (tested).

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use mb_contracts::exec::FeeBps;
use mb_engine::amm;
use mb_engine::stats::{TradeSummary, mean_lower_bound};
use serde_json::{Value, json};

use super::rule::{Cond, DEAD_PCT, Op, Rule, Source, Stage};
use crate::community::graduations::filled_by_few;

/// PumpSwap's fees on each side of a paper trade (the trader facts' exit
/// math uses the same: 0.30% in all).
pub const FEES: FeeBps = crate::community::facts::exit::DEFAULT_FEES;
/// One paper trade's size, in lamports (one SOL).
pub const STAKE: u64 = 1_000_000_000;
/// Hit rates and percentages are shown from this many closed trades.
pub const MIN_SAMPLE: usize = 20;

/// Every look the brain takes of a graduate: its stage, minutes after
/// graduating, how late it may still be taken (minutes), the look it needs
/// taken first, and whether that look must have seen the pool alive (the
/// longer looks are only of coins still alive). From the chain watch's own
/// tables, so the two stay in step.
pub fn look_plan() -> Vec<(&'static str, i64, i64, Option<&'static str>, bool)> {
    let mut v: Vec<_> = crate::community::graduations::STAGES
        .iter()
        .map(|(s, after, grace, needs)| (*s, *after, *grace, *needs, false))
        .collect();
    v.extend(
        crate::community::ask::looks::LONG_STAGES
            .iter()
            .map(|(s, after, grace, needs)| (*s, *after, *grace, Some(*needs), true)),
    );
    v
}

/// A look at a graduate.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub stage: String,
    pub at: DateTime<Utc>,
    pub facts: Value,
}

/// A graduate with what the brain recorded about it, each with its time.
#[derive(Clone, Debug, PartialEq)]
pub struct Coin {
    pub pool: String,
    pub mint: String,
    pub symbol: Option<String>,
    pub graduated_at: DateTime<Utc>,
    /// When the graduation (and the mint's facts) was recorded.
    pub seen_at: DateTime<Utc>,
    pub sol_start: f64,
    pub base_start: f64,
    pub mint_facts: Value,
    /// The verdict at graduation: (published, passed, its read).
    pub verdict: Option<(DateTime<Utc>, bool, Value)>,
    /// The 15-minute check: (when, passed).
    pub check: Option<(DateTime<Utc>, bool)>,
    pub looks: Vec<Look>,
    /// The creator and from when the brain knew it.
    pub creator: Option<(String, DateTime<Utc>)>,
    /// The pool's reserves the brain recorded: (available at, SOL, raw tokens).
    pub reserves: Vec<(DateTime<Utc>, f64, f64)>,
}

/// One of a creator's graduates, as [`creator facts`](Source::Creator) read it.
#[derive(Clone, Debug, PartialEq)]
pub struct CreatorGrad {
    pub pool: String,
    pub graduated_at: DateTime<Utc>,
    pub known_at: DateTime<Utc>,
    pub sol_start: f64,
    /// Its hour look: (taken at, SOL).
    pub look_1h: Option<(DateTime<Utc>, f64)>,
}

/// Every creator's graduates.
pub type Creators = HashMap<String, Vec<CreatorGrad>>;

/// Why a graduate wasn't bought.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Skip {
    /// The rule's conditions didn't hold.
    Conditions,
    /// A fact it reads wasn't recorded for this coin by then.
    Unrecorded,
    /// The brain took no look at that stage (or not yet).
    NoLook,
    /// The pool couldn't fill a one-SOL buy.
    Unfilled,
}

impl Skip {
    pub fn key(self) -> &'static str {
        match self {
            Skip::Conditions => "conditions",
            Skip::Unrecorded => "unrecorded",
            Skip::NoLook => "no_look",
            Skip::Unfilled => "unfilled",
        }
    }
}

/// Why a trade ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Why {
    Dead,
    Stop,
    Take,
    Time,
    /// No exit held and the brain stopped looking at the coin.
    LastLook,
}

impl Why {
    pub fn key(self) -> &'static str {
        match self {
            Why::Dead => "dead",
            Why::Stop => "stop",
            Why::Take => "take",
            Why::Time => "time",
            Why::LastLook => "last_look",
        }
    }

    pub fn parse(s: &str) -> Option<Why> {
        [Why::Dead, Why::Stop, Why::Take, Why::Time, Why::LastLook]
            .into_iter()
            .find(|w| w.key() == s)
    }

    pub fn words(self) -> &'static str {
        match self {
            Why::Dead => "its pool died",
            Why::Stop => "its price fell to the stop",
            Why::Take => "its price reached the target",
            Why::Time => "the time was up",
            Why::LastLook => "the brain's last look",
        }
    }
}

/// A price the brain saw: when, the pool's SOL and raw tokens, and which look
/// (none for a reserves reading).
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub at: DateTime<Utc>,
    pub sol: f64,
    pub base: f64,
    pub look: Option<String>,
}

impl Point {
    pub fn price(&self) -> f64 {
        self.sol / self.base
    }
}

/// An exit.
#[derive(Clone, Debug, PartialEq)]
pub struct Sale {
    pub at: DateTime<Utc>,
    pub why: Why,
    pub price: f64,
    /// What the one SOL came back as, after fees and the sale's impact.
    pub sol_back: f64,
    pub look: Option<String>,
}

/// A paper trade.
#[derive(Clone, Debug, PartialEq)]
pub struct Trade {
    pub pool: String,
    pub mint: String,
    pub symbol: Option<String>,
    pub stage: Stage,
    pub decided_at: DateTime<Utc>,
    pub entry_sol: f64,
    pub entry_price: f64,
    pub tokens: u64,
    /// The facts the conditions read, as they were.
    pub read: Vec<(&'static str, f64)>,
    /// Closed: how; open: `None`.
    pub sale: Option<Sale>,
    /// Open: what it would sell for at its latest reading.
    pub value_now: Option<f64>,
}

/// A replay's result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Replay {
    pub considered: usize,
    pub trades: Vec<Trade>,
    pub skipped: HashMap<Skip, usize>,
}

fn sol_of(f: &Value) -> Option<f64> {
    f["sol"].as_f64().filter(|v| v.is_finite() && *v >= 0.0)
}

fn base_of(f: &Value) -> Option<f64> {
    f["base_raw"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| f["base_raw"].as_f64())
        .filter(|v| v.is_finite() && *v > 0.0)
}

/// What a fact read: its value (a yes/no as 1 or 0) and whether it is only
/// a floor (trades counted up to the brain's limit).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Read {
    value: f64,
    floor: bool,
    at: DateTime<Utc>,
}

/// The read a stage decides from: its facts, their time and its price.
struct StageRead<'a> {
    facts: Option<&'a Value>,
    at: DateTime<Utc>,
    point: Point,
}

fn stage_read<'a>(
    c: &'a Coin,
    stage: Stage,
    rule: &Rule,
    as_of: DateTime<Utc>,
) -> Result<StageRead<'a>, Skip> {
    match stage.look() {
        Some(name) => {
            let l = c
                .looks
                .iter()
                .find(|l| l.stage == name && l.at <= as_of)
                .ok_or(Skip::NoLook)?;
            let (sol, base) = sol_of(&l.facts)
                .zip(base_of(&l.facts))
                .ok_or(Skip::Unrecorded)?;
            Ok(StageRead {
                facts: Some(&l.facts),
                at: l.at,
                point: Point {
                    at: l.at,
                    sol,
                    base,
                    look: Some(name.into()),
                },
            })
        }
        None => {
            if c.seen_at > as_of {
                return Err(Skip::NoLook);
            }
            let start = Point {
                at: c.seen_at,
                sol: c.sol_start,
                base: c.base_start,
                look: None,
            };
            if !(rule.reads(Source::Look) || rule.reads(Source::Verdict)) {
                return Ok(StageRead {
                    facts: None,
                    at: c.seen_at,
                    point: start,
                });
            }
            // The verdict's own read: the facts and, when it read the pool,
            // the price then.
            let (at, _, look) = c
                .verdict
                .as_ref()
                .filter(|v| v.0 <= as_of)
                .ok_or(Skip::Unrecorded)?;
            let point = match sol_of(look).zip(base_of(look)) {
                Some((sol, base)) => Point {
                    at: *at,
                    sol,
                    base,
                    look: None,
                },
                None => Point { at: *at, ..start },
            };
            Ok(StageRead {
                facts: Some(look),
                at: (*at).max(c.seen_at),
                point,
            })
        }
    }
}

/// A look fact from a look's (or the verdict's) facts.
fn look_fact(c: &Coin, key: &str, f: &Value) -> Option<(f64, bool)> {
    let num = |k: &str| f[k].as_f64().filter(|v| v.is_finite());
    match key {
        "pool_sol" => sol_of(f).map(|v| (v, false)),
        "kept_pct" => sol_of(f)
            .filter(|_| c.sol_start > 0.0)
            .map(|v| (v / c.sol_start * 100.0, false)),
        "price_change_pct" => {
            let p = sol_of(f)? / base_of(f)?;
            let p0 = c.sol_start / c.base_start;
            (p0 > 0.0).then_some(((p / p0 - 1.0) * 100.0, false))
        }
        "top1_pct" | "top10_pct" | "trades_h1" => num(key).map(|v| (v, false)),
        "trades" => num("trades").map(|v| (v, f["trades_more"] == true)),
        "split_pct" => match (num("split_pct"), f["split_checked"] == true) {
            (Some(v), _) => Some((v, false)),
            (None, true) => Some((0.0, false)),
            (None, false) => None,
        },
        "filled_by_few" => filled_by_few(f).map(|b| (b as u8 as f64, false)),
        _ => None,
    }
}

/// The facts of the creator's earlier graduates known at `t`.
fn creator_fact(
    c: &Coin,
    key: &str,
    creators: &Creators,
    t: DateTime<Utc>,
) -> Option<(f64, DateTime<Utc>)> {
    let (who, known) = c.creator.as_ref().filter(|x| x.1 <= t)?;
    let earlier: Vec<&CreatorGrad> = creators
        .get(who)
        .into_iter()
        .flatten()
        .filter(|g| g.pool != c.pool && g.graduated_at < c.graduated_at && g.known_at <= t)
        .collect();
    let at = earlier
        .iter()
        .map(|g| g.known_at)
        .fold(*known, |a, b| a.max(b));
    match key {
        "creator_graduates" => Some((earlier.len() as f64, at)),
        "creator_dead_1h_pct" => {
            let looked: Vec<(f64, DateTime<Utc>, f64)> = earlier
                .iter()
                .filter_map(|g| {
                    g.look_1h
                        .filter(|l| l.0 <= t && g.sol_start > 0.0)
                        .map(|l| (l.1, l.0, g.sol_start))
                })
                .collect();
            if looked.is_empty() {
                return None;
            }
            let dead = looked
                .iter()
                .filter(|(sol, _, s0)| *sol < s0 * DEAD_PCT / 100.0)
                .count();
            let at = looked.iter().map(|l| l.1).fold(at, |a, b| a.max(b));
            Some((dead as f64 / looked.len() as f64 * 100.0, at))
        }
        _ => None,
    }
}

/// Whether a condition holds on what was read: `None` when it can't be
/// told (a floor that doesn't settle it).
fn holds(cond: &Cond, r: Read) -> Option<bool> {
    if !r.floor {
        return Some(cond.op.holds(r.value, cond.value));
    }
    // The true count is at least `r.value`.
    match cond.op {
        Op::Gt | Op::Gte if cond.op.holds(r.value, cond.value) => Some(true),
        Op::Lt | Op::Lte if !cond.op.holds(r.value, cond.value) => Some(false),
        _ => None,
    }
}

/// A decision to buy: when, at which price read, and the facts it read.
type Decision = (DateTime<Utc>, Point, Vec<(&'static str, f64)>);

/// The decision for one coin: the trade's entry, or why not.
fn decide(
    c: &Coin,
    rule: &Rule,
    creators: &Creators,
    as_of: DateTime<Utc>,
) -> Result<Decision, Skip> {
    let s = stage_read(c, rule.at, rule, as_of)?;
    let mut t = s.at;
    let mut reads: Vec<(Option<Read>, &Cond)> = vec![];
    // Every fact but the creator's: each with when it was recorded.
    for cond in &rule.when {
        let r = match cond.fact.source {
            Source::Look => {
                s.facts
                    .and_then(|f| look_fact(c, cond.fact.key, f))
                    .map(|(value, floor)| Read {
                        value,
                        floor,
                        at: s.at,
                    })
            }
            Source::Check => c.check.filter(|x| x.0 <= as_of).map(|(at, pass)| Read {
                value: pass as u8 as f64,
                floor: false,
                at,
            }),
            Source::Verdict => c
                .verdict
                .as_ref()
                .filter(|v| v.0 <= as_of)
                .map(|(at, pass, _)| Read {
                    value: *pass as u8 as f64,
                    floor: false,
                    at: *at,
                }),
            Source::Mint => {
                let m = &c.mint_facts;
                let v = match cond.fact.key {
                    "sell_blocked" => m["sell_blockers"].as_array().map(|a| !a.is_empty()),
                    k => m[k].as_bool(),
                };
                v.map(|b| Read {
                    value: b as u8 as f64,
                    floor: false,
                    at: c.seen_at,
                })
            }
            Source::Creator => continue,
        };
        if let Some(r) = r {
            t = t.max(r.at);
        }
        reads.push((r, cond));
    }
    // The creator's record as known when the rest was in.
    for cond in rule
        .when
        .iter()
        .filter(|c| c.fact.source == Source::Creator)
    {
        let r = creator_fact(c, cond.fact.key, creators, t).map(|(value, at)| Read {
            value,
            floor: false,
            at,
        });
        reads.push((r, cond));
    }
    if t > as_of {
        return Err(Skip::NoLook);
    }
    let mut read = vec![];
    let mut unknown = false;
    for (r, cond) in &reads {
        match r.and_then(|r| holds(cond, r).map(|h| (h, r))) {
            Some((true, r)) => read.push((cond.fact.key, r.value)),
            Some((false, _)) => return Err(Skip::Conditions),
            None => unknown = true,
        }
    }
    if unknown {
        return Err(Skip::Unrecorded);
    }
    Ok((t, s.point, read))
}

/// One SOL in at `p`: the tokens it buys (`None`: the pool can't fill it).
pub fn buy(p: &Point) -> Option<u64> {
    let quote = (p.sol * 1e9).round();
    if !(quote > 0.0 && quote < u64::MAX as f64 && p.base >= 1.0 && p.base < u64::MAX as f64) {
        return None;
    }
    amm::buy_exact_quote_in(STAKE, p.base as u64, quote as u64, 0, FEES).map(|s| s.amount_out)
}

/// `tokens` sold at `p`: the SOL out after fees (0 when the pool can't pay).
pub fn sell(tokens: u64, p: &Point) -> f64 {
    let quote = (p.sol * 1e9).round();
    if !(quote >= 0.0 && quote < u64::MAX as f64 && p.base >= 0.0 && p.base < u64::MAX as f64) {
        return 0.0;
    }
    amm::sell(tokens, p.base as u64, quote as u64, 0, FEES)
        .map_or(0.0, |s| s.amount_out as f64 / 1e9)
}

/// The prices the brain saw for a coin after `t` and by `as_of`, in time
/// order: its later looks and its recorded reserves.
pub fn points_after(c: &Coin, t: DateTime<Utc>, as_of: DateTime<Utc>) -> Vec<Point> {
    let mut v: Vec<Point> = c
        .looks
        .iter()
        .filter(|l| l.at > t && l.at <= as_of)
        .filter_map(|l| {
            Some(Point {
                at: l.at,
                sol: sol_of(&l.facts)?,
                base: base_of(&l.facts)?,
                look: Some(l.stage.clone()),
            })
        })
        .collect();
    v.extend(
        c.reserves
            .iter()
            .filter(|r| r.0 > t && r.0 <= as_of && r.2 > 0.0)
            .map(|r| Point {
                at: r.0,
                sol: r.1,
                base: r.2,
                look: None,
            }),
    );
    v.sort_by_key(|p| p.at);
    v
}

/// When the brain stopped looking at the coin, as of `as_of`: `None` while
/// a look may still come; else the moment the last one became impossible
/// (its window closed, the look it needed never came, or that look saw the
/// pool dead) or the last look taken. Fixed once it is known: later records
/// never move it.
pub fn looking_ended(c: &Coin, as_of: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let plan = look_plan();
    let alive = c.sol_start * crate::community::ask::looks::ALIVE_SHARE;
    let taken = |s: &str| c.looks.iter().find(|l| l.stage == s && l.at <= as_of);
    // When each stage was taken or became impossible (`None`: still open).
    let mut settled: HashMap<&str, DateTime<Utc>> = HashMap::new();
    let mut end = c.graduated_at;
    for (stage, after, grace, needs, needs_alive) in plan {
        let at = match taken(stage) {
            Some(l) => l.at,
            None => {
                let window = c.graduated_at + Duration::minutes(after + grace);
                let need = match needs {
                    None => None,
                    Some(n) => match taken(n) {
                        Some(l) if needs_alive && sol_of(&l.facts).is_none_or(|s| s < alive) => {
                            Some(l.at)
                        }
                        Some(_) => None,
                        // The look it needs became impossible: so did this.
                        None => settled.get(n).copied(),
                    },
                };
                let gone = match need {
                    Some(t) => t.min(window),
                    None => window,
                };
                if gone > as_of {
                    return None;
                }
                gone
            }
        };
        settled.insert(stage, at);
        end = end.max(at);
    }
    Some(end)
}

/// Whether the brain may still look at the coin after `as_of`.
pub fn more_looks(c: &Coin, as_of: DateTime<Utc>) -> bool {
    looking_ended(c, as_of).is_none()
}

/// The exit of a trade bought at `t` (`tokens` for one SOL at `entry`), as
/// of `as_of`: a sale, or open with its value now.
pub fn exit(
    c: &Coin,
    rule: &Rule,
    t: DateTime<Utc>,
    entry: &Point,
    tokens: u64,
    as_of: DateTime<Utc>,
) -> (Option<Sale>, Option<f64>) {
    let p0 = entry.price();
    let x = &rule.exit;
    let floor = c.sol_start * DEAD_PCT / 100.0;
    // Once the brain stopped looking, only what it saw until then counts, so
    // an ended trade's exit never moves.
    let ended = looking_ended(c, as_of);
    let points = points_after(c, t, ended.map_or(as_of, |e| e.min(as_of)));
    for p in &points {
        let m = p.price() / p0;
        let why = if x.dead && p.sol < floor {
            Some(Why::Dead)
        } else if x.stop.is_some_and(|s| m <= s) {
            Some(Why::Stop)
        } else if x.take.is_some_and(|k| m >= k) {
            Some(Why::Take)
        } else if x
            .hours
            .is_some_and(|h| p.at >= t + Duration::seconds((h * 3600.0).round() as i64))
        {
            Some(Why::Time)
        } else {
            None
        };
        if let Some(why) = why {
            return (
                Some(Sale {
                    at: p.at,
                    why,
                    price: p.price(),
                    sol_back: sell(tokens, p),
                    look: p.look.clone(),
                }),
                None,
            );
        }
    }
    let last = points.last().unwrap_or(entry);
    if ended.is_none() {
        (None, Some(sell(tokens, last)))
    } else {
        (
            Some(Sale {
                at: last.at.max(t),
                why: Why::LastLook,
                price: last.price(),
                sol_back: sell(tokens, last),
                look: last.look.clone(),
            }),
            None,
        )
    }
}

/// The entries alone (what a follow records first, and what decides which
/// pools' reserves to read): each bought coin's decision.
pub fn entries(
    rule: &Rule,
    coins: &[Coin],
    creators: &Creators,
    as_of: DateTime<Utc>,
) -> (Vec<Trade>, HashMap<Skip, usize>) {
    let mut trades = vec![];
    let mut skipped: HashMap<Skip, usize> = HashMap::new();
    for c in coins.iter().filter(|c| c.graduated_at <= as_of) {
        match decide(c, rule, creators, as_of) {
            Ok((t, point, read)) => match buy(&point) {
                Some(tokens) => trades.push(Trade {
                    pool: c.pool.clone(),
                    mint: c.mint.clone(),
                    symbol: c.symbol.clone(),
                    stage: rule.at,
                    decided_at: t,
                    entry_sol: point.sol,
                    entry_price: point.price(),
                    tokens,
                    read,
                    sale: None,
                    value_now: None,
                }),
                None => *skipped.entry(Skip::Unfilled).or_default() += 1,
            },
            Err(s) => *skipped.entry(s).or_default() += 1,
        }
    }
    (trades, skipped)
}

/// The whole replay: every coin graduated by `as_of`, each decided and,
/// when bought, followed to its exit.
pub fn replay(rule: &Rule, coins: &[Coin], creators: &Creators, as_of: DateTime<Utc>) -> Replay {
    let (mut trades, skipped) = entries(rule, coins, creators, as_of);
    let by: HashMap<&str, &Coin> = coins.iter().map(|c| (c.pool.as_str(), c)).collect();
    for tr in trades.iter_mut() {
        let Some(c) = by.get(tr.pool.as_str()) else {
            continue;
        };
        let entry = Point {
            at: tr.decided_at,
            sol: tr.entry_sol,
            base: tr.entry_sol / tr.entry_price,
            look: None,
        };
        let (sale, value) = exit(c, rule, tr.decided_at, &entry, tr.tokens, as_of);
        tr.sale = sale;
        tr.value_now = value;
    }
    Replay {
        considered: coins.iter().filter(|c| c.graduated_at <= as_of).count(),
        trades,
        skipped,
    }
}

/// A replay in a few numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub considered: usize,
    pub trades: usize,
    pub closed: usize,
    pub open: usize,
    /// Closed trades that came back with more than the SOL put in.
    pub ahead: usize,
    /// `ahead` over `closed`, from [`MIN_SAMPLE`] closed trades.
    pub hit_rate: Option<f64>,
    pub median: Option<f64>,
    pub worst: Option<f64>,
    pub best: Option<f64>,
    /// SOL in (one a closed trade) and back.
    pub sol_in: f64,
    pub sol_back: f64,
    /// The average trade's SOL back, and its lower bound at 90% confidence
    /// (from [`MIN_SAMPLE`] closed trades).
    pub mean: Option<f64>,
    pub mean_low: Option<f64>,
    pub open_value: f64,
    pub by_reason: Vec<(Why, usize)>,
    pub median_hold_minutes: Option<i64>,
}

fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    })
}

pub fn summary(r: &Replay) -> Summary {
    let closed: Vec<(&Trade, &Sale)> = r
        .trades
        .iter()
        .filter_map(|t| t.sale.as_ref().map(|s| (t, s)))
        .collect();
    let backs: Vec<f64> = closed.iter().map(|(_, s)| s.sol_back).collect();
    // The engine's honest statistics, on each trade's gain or loss.
    let pnls: Vec<f64> = backs.iter().map(|b| b - 1.0).collect();
    let ts = TradeSummary::of(&pnls);
    let n = closed.len();
    let mut sorted = backs.clone();
    let med = median(&mut sorted);
    let mut holds: Vec<f64> = closed
        .iter()
        .map(|(t, s)| (s.at - t.decided_at).num_minutes() as f64)
        .collect();
    let mut by: Vec<(Why, usize)> = vec![];
    for w in [Why::Take, Why::Stop, Why::Time, Why::Dead, Why::LastLook] {
        let k = closed.iter().filter(|(_, s)| s.why == w).count();
        if k > 0 {
            by.push((w, k));
        }
    }
    let low = (n >= MIN_SAMPLE).then(|| mean_lower_bound(&pnls, 0.9).lower + 1.0);
    Summary {
        considered: r.considered,
        trades: r.trades.len(),
        closed: n,
        open: r.trades.len() - n,
        ahead: ts.wins,
        hit_rate: (n >= MIN_SAMPLE).then_some(ts.win_rate),
        median: med,
        worst: sorted.first().copied(),
        best: sorted.last().copied(),
        sol_in: n as f64,
        sol_back: backs.iter().sum(),
        mean: (n > 0).then_some(ts.mean_pnl + 1.0),
        mean_low: low.filter(|v| v.is_finite()),
        open_value: r.trades.iter().filter_map(|t| t.value_now).sum(),
        by_reason: by,
        median_hold_minutes: median(&mut holds).map(|m| m.round() as i64),
    }
}

fn r4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

/// A trade as the API shows it (coin names through the name filter).
pub fn trade_json(t: &Trade) -> Value {
    let symbol = t
        .symbol
        .as_deref()
        .map(|s| crate::community::names::ticker(s).into_owned());
    let mut v = json!({
        "pool": t.pool,
        "mint": t.mint,
        "symbol": symbol,
        "stage": t.stage.name(),
        "bought_at": t.decided_at.timestamp_millis(),
        "pool_sol": r4(t.entry_sol),
        "read": t.read.iter().map(|(k, v)| json!({"fact": k, "value": r4(*v)})).collect::<Vec<_>>(),
    });
    match &t.sale {
        Some(s) => {
            v["sold_at"] = json!(s.at.timestamp_millis());
            v["why"] = json!(s.why.key());
            v["look"] = json!(s.look);
            v["multiple"] = json!(r4(s.price / t.entry_price));
            v["sol_back"] = json!(r4(s.sol_back));
            v["held_minutes"] = json!((s.at - t.decided_at).num_minutes());
        }
        None => {
            v["open"] = json!(true);
            v["value_now"] = json!(t.value_now.map(r4));
        }
    }
    v
}

/// The summary as the API shows it.
pub fn summary_json(s: &Summary) -> Value {
    json!({
        "considered": s.considered,
        "trades": s.trades,
        "closed": s.closed,
        "open": s.open,
        "ahead": s.ahead,
        "hit_rate": s.hit_rate.map(|v| r4(v * 100.0)),
        "median": s.median.map(r4),
        "worst": s.worst.map(r4),
        "best": s.best.map(r4),
        "sol_in": r4(s.sol_in),
        "sol_back": r4(s.sol_back),
        "mean": s.mean.map(r4),
        "mean_low_90": s.mean_low.map(r4),
        "open_value": r4(s.open_value),
        "by_reason": s.by_reason.iter().map(|(w, n)| json!({"why": w.key(), "n": n})).collect::<Vec<_>>(),
        "median_hold_minutes": s.median_hold_minutes,
        "small_sample": s.closed < MIN_SAMPLE,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn t(m: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 19, 0, 0, 0).unwrap() + Duration::minutes(m)
    }

    const BASE0: f64 = 206_900_000_000_000.0;

    /// A pool whose price is `mult`× its start: its SOL × √mult and its
    /// tokens ÷ √mult (a constant product).
    fn look(stage: &str, m: i64, mult: f64, extra: Value) -> Look {
        let k = mult.sqrt();
        let mut facts = json!({"sol": 85.0 * k, "base_raw": format!("{:.0}", BASE0 / k),
                               "top1_pct": 5.0, "top10_pct": 20.0, "trades": 300, "trades_more": false,
                               "split_checked": true, "split_pct": null, "sol_start": 85.0});
        if let (Some(o), Some(e)) = (facts.as_object_mut(), extra.as_object()) {
            for (a, b) in e {
                o.insert(a.clone(), b.clone());
            }
        }
        Look {
            stage: stage.into(),
            at: t(m),
            facts,
        }
    }

    fn coin(pool: &str, looks: Vec<Look>, pass: bool) -> Coin {
        Coin {
            pool: pool.into(),
            mint: format!("{pool}-mint"),
            symbol: Some("TEST".into()),
            graduated_at: t(0),
            seen_at: t(0) + Duration::seconds(2),
            sol_start: 85.0,
            base_start: BASE0,
            mint_facts: json!({"mint_authority": false, "freeze_authority": false, "sell_blockers": []}),
            verdict: None,
            check: Some((t(15) + Duration::seconds(1), pass)),
            looks,
            creator: None,
            reserves: vec![],
        }
    }

    fn rule(v: Value) -> Rule {
        Rule::from_json(&v).unwrap()
    }

    fn passed_2x_6h() -> Rule {
        rule(json!({"enter": {"at": "15m", "when": [
                {"fact": "check_passed", "op": "eq", "value": true},
                {"fact": "top1_pct", "op": "lt", "value": 20}]},
             "exit": {"take": 2, "hours": 6, "dead": true}}))
    }

    #[test]
    fn a_trade_buys_at_its_look_and_sells_at_the_first_look_past_its_target() {
        let c = coin(
            "a",
            vec![
                look("15m", 15, 1.2, json!({})),
                look("1h", 60, 3.0, json!({})),
                look("6h", 360, 0.5, json!({})),
            ],
            true,
        );
        let r = replay(&passed_2x_6h(), &[c], &Creators::new(), t(600));
        assert_eq!(r.trades.len(), 1);
        let tr = &r.trades[0];
        // Decided when the check (a second after the look) was recorded.
        assert_eq!(tr.decided_at, t(15) + Duration::seconds(1));
        let s = tr.sale.as_ref().unwrap();
        assert_eq!((s.why, s.at), (Why::Take, t(60)));
        // Sold at the look's price (2.5× the entry's), not at the target,
        // less the fees and its own impact both ways.
        assert!((s.price / tr.entry_price - 2.5).abs() < 1e-9);
        assert!(
            s.sol_back > 2.3 && s.sol_back < 2.5,
            "{} after fees and impact",
            s.sol_back
        );
        assert_eq!(tr.read, vec![("check_passed", 1.0), ("top1_pct", 5.0)]);
    }

    #[test]
    fn a_decision_never_reads_a_fact_recorded_after_it() {
        // At 15 minutes and one second the check existed; asked as of the
        // look's own time (before the check was stored), it didn't.
        let c = coin("a", vec![look("15m", 15, 1.0, json!({}))], true);
        let rule = passed_2x_6h();
        let early = entries(&rule, std::slice::from_ref(&c), &Creators::new(), t(15));
        assert!(early.0.is_empty());
        assert_eq!(early.1.get(&Skip::Unrecorded), Some(&1));
        let later = entries(&rule, std::slice::from_ref(&c), &Creators::new(), t(16));
        assert_eq!(later.0.len(), 1);
        // A creator known only after the look doesn't count for it.
        let mut c2 = coin("b", vec![look("15m", 15, 1.0, json!({}))], true);
        c2.creator = Some(("creator".into(), t(500)));
        let r = rule_with_creator();
        let creators: Creators = [(
            "creator".to_string(),
            vec![CreatorGrad {
                pool: "old".into(),
                graduated_at: t(-1000),
                known_at: t(-999),
                sol_start: 85.0,
                look_1h: Some((t(-940), 1.0)),
            }],
        )]
        .into_iter()
        .collect();
        let (tr, sk) = entries(&r, std::slice::from_ref(&c2), &creators, t(600));
        assert!(tr.is_empty());
        assert_eq!(sk.get(&Skip::Unrecorded), Some(&1));
        // Known at graduation: its earlier graduate died within the hour, so
        // the rule (no creator with a dead graduate) leaves it out.
        c2.creator = Some(("creator".into(), t(0)));
        let (tr, sk) = entries(&r, std::slice::from_ref(&c2), &creators, t(600));
        assert!(tr.is_empty());
        assert_eq!(sk.get(&Skip::Conditions), Some(&1));
    }

    fn rule_with_creator() -> Rule {
        rule(json!({"enter": {"at": "15m", "when": [
                {"fact": "creator_dead_1h_pct", "op": "lt", "value": 50}]},
             "exit": {"hours": 1}}))
    }

    #[test]
    fn later_records_never_change_an_earlier_decision_or_exit() {
        // Every coin, replayed as of each moment: whatever was decided by
        // then (entries, and exits made by then) stays the same as of later.
        let coins = vec![
            coin(
                "a",
                vec![
                    look("15m", 15, 1.2, json!({})),
                    look("1h", 60, 3.0, json!({})),
                    look("6h", 360, 0.5, json!({})),
                ],
                true,
            ),
            coin(
                "b",
                vec![
                    look("15m", 15, 0.9, json!({})),
                    // A price at 0.1% of its start: its SOL 3% of what it graduated with.
                    look("1h", 60, 0.001, json!({})),
                ],
                true,
            ),
            coin(
                "c",
                vec![look("15m", 15, 1.0, json!({"top1_pct": 60.0}))],
                true,
            ),
            coin("d", vec![look("15m", 15, 1.0, json!({}))], false),
        ];
        let rule = passed_2x_6h();
        let full = replay(&rule, &coins, &Creators::new(), t(20_000));
        for m in (0..20_000).step_by(7) {
            let part = replay(&rule, &coins, &Creators::new(), t(m));
            for tr in &part.trades {
                let f = full.trades.iter().find(|x| x.pool == tr.pool).unwrap();
                assert_eq!(
                    (tr.decided_at, tr.entry_price),
                    (f.decided_at, f.entry_price)
                );
                if let Some(s) = &tr.sale {
                    assert_eq!(Some(s), f.sale.as_ref(), "as of {m}");
                }
            }
        }
        // b died by its hour look: sold as dead, for almost nothing.
        let b = full.trades.iter().find(|x| x.pool == "b").unwrap();
        assert_eq!(b.sale.as_ref().unwrap().why, Why::Dead);
        assert!(b.sale.as_ref().unwrap().sol_back < 0.3);
        // c's largest holder had 60%: not bought; d failed its check.
        assert_eq!(full.skipped.get(&Skip::Conditions), Some(&2));
    }

    #[test]
    fn with_no_exit_met_a_trade_stays_open_until_the_brain_stops_looking() {
        let c = coin(
            "a",
            vec![
                look("15m", 15, 1.0, json!({})),
                look("1h", 60, 1.1, json!({})),
            ],
            true,
        );
        let r = rule(json!({"enter": {"at": "15m"}, "exit": {"take": 10}}));
        // The 6-hour look is still to come: open, valued at its hour look.
        let open = replay(&r, std::slice::from_ref(&c), &Creators::new(), t(120));
        let tr = &open.trades[0];
        assert!(tr.sale.is_none());
        assert!(tr.value_now.unwrap() > 1.0);
        // Long past when its 6-hour look was due, and none came: it ends at
        // the last look the brain took.
        let ended = replay(&r, std::slice::from_ref(&c), &Creators::new(), t(2000));
        let s = ended.trades[0].sale.as_ref().unwrap();
        assert_eq!((s.why, s.at), (Why::LastLook, t(60)));
        // Dead at its 6-hour look: no longer look follows.
        let mut d = c.clone();
        d.looks.push(look("6h", 360, 0.001, json!({})));
        assert!(!more_looks(&d, t(400)));
        assert!(more_looks(&c, t(300)));
    }

    #[test]
    fn reserves_the_brain_recorded_sell_between_looks() {
        let mut c = coin(
            "a",
            vec![
                look("15m", 15, 1.0, json!({})),
                look("1h", 60, 1.1, json!({})),
            ],
            true,
        );
        // At 30 minutes the pool's price was 4× (SOL ×2, tokens ÷2).
        c.reserves = vec![(t(30), 170.0, BASE0 / 2.0), (t(31), 85.0, BASE0)];
        let r = rule(json!({"enter": {"at": "15m"}, "exit": {"take": 2}}));
        let tr = &replay(&r, &[c], &Creators::new(), t(100)).trades[0];
        let s = tr.sale.as_ref().unwrap();
        assert_eq!((s.why, s.at, s.look.clone()), (Why::Take, t(30), None));
    }

    #[test]
    fn a_floor_count_decides_only_when_it_settles_the_condition() {
        let c = coin(
            "a",
            vec![look(
                "15m",
                15,
                1.0,
                json!({"trades": 1000, "trades_more": true}),
            )],
            true,
        );
        let over = rule(
            json!({"enter": {"at": "15m", "when": [{"fact": "trades", "op": "gt", "value": 500}]}, "exit": {}}),
        );
        assert_eq!(
            entries(&over, std::slice::from_ref(&c), &Creators::new(), t(20))
                .0
                .len(),
            1
        );
        let under = rule(
            json!({"enter": {"at": "15m", "when": [{"fact": "trades", "op": "lt", "value": 500}]}, "exit": {}}),
        );
        assert_eq!(
            entries(&under, std::slice::from_ref(&c), &Creators::new(), t(20))
                .1
                .get(&Skip::Conditions),
            Some(&1)
        );
        let past = rule(
            json!({"enter": {"at": "15m", "when": [{"fact": "trades", "op": "gt", "value": 5000}]}, "exit": {}}),
        );
        assert_eq!(
            entries(&past, &[c], &Creators::new(), t(20))
                .1
                .get(&Skip::Unrecorded),
            Some(&1)
        );
    }

    #[test]
    fn at_graduation_it_buys_at_the_graduation_price_unless_it_reads_the_verdict() {
        let mut c = coin("a", vec![look("15m", 15, 2.0, json!({}))], true);
        let mint = rule(
            json!({"enter": {"at": "graduation", "when": [{"fact": "mint_authority", "op": "eq", "value": false}]},
                   "exit": {"take": 1.5}}),
        );
        let tr = &replay(&mint, std::slice::from_ref(&c), &Creators::new(), t(100)).trades[0];
        assert_eq!(tr.decided_at, c.seen_at);
        assert!((tr.entry_sol - 85.0).abs() < 1e-9);
        assert_eq!(tr.sale.as_ref().unwrap().why, Why::Take);
        // Reading the verdict: no verdict, not bought; with one, bought at
        // the price it read.
        let v = rule(
            json!({"enter": {"at": "graduation", "when": [{"fact": "verdict_passed", "op": "eq", "value": true}]},
                   "exit": {}}),
        );
        assert_eq!(
            entries(&v, std::slice::from_ref(&c), &Creators::new(), t(100))
                .1
                .get(&Skip::Unrecorded),
            Some(&1)
        );
        c.verdict = Some((
            t(0) + Duration::seconds(3),
            true,
            json!({"sol": 90.0, "base_raw": "200000000000000", "top1_pct": 3.0}),
        ));
        let tr = &entries(&v, &[c], &Creators::new(), t(100)).0[0];
        assert_eq!(tr.decided_at, t(0) + Duration::seconds(3));
        assert!((tr.entry_sol - 90.0).abs() < 1e-9);
    }

    #[test]
    fn the_summary_counts_closed_trades_and_hides_rates_on_a_small_sample() {
        let coins: Vec<Coin> = (0..25)
            .map(|i| {
                coin(
                    &format!("p{i:02}"),
                    vec![
                        look("15m", 15, 1.0, json!({})),
                        look("1h", 60, if i % 5 == 0 { 3.0 } else { 0.5 }, json!({})),
                    ],
                    true,
                )
            })
            .collect();
        let r = rule(json!({"enter": {"at": "15m"}, "exit": {"take": 2, "stop": 0.6}}));
        let s = summary(&replay(&r, &coins, &Creators::new(), t(2000)));
        assert_eq!((s.trades, s.closed, s.open, s.ahead), (25, 25, 0, 5));
        assert!((s.hit_rate.unwrap() - 0.2).abs() < 1e-9);
        assert!(s.median.unwrap() < 0.6 && s.worst.unwrap() < 0.6);
        assert!(s.best.unwrap() > 2.5);
        assert_eq!(s.by_reason, vec![(Why::Take, 5), (Why::Stop, 20)]);
        assert!(s.mean_low.unwrap() <= s.mean.unwrap());
        let few = summary(&replay(&r, &coins[..5], &Creators::new(), t(2000)));
        assert_eq!(few.hit_rate, None);
        assert_eq!(few.mean_low, None);
        let j = summary_json(&few);
        assert_eq!(j["small_sample"], true);
        assert_eq!(j["hit_rate"], Value::Null);
    }
}
