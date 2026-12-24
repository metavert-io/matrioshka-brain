//! The public "called it" record, built on the
//! receipts (`ask::receipts`, `mb_store::community_receipts`): every flag the
//! brain recorded on the graduates of a window, with when it was recorded,
//! where it was sealed (on Solana with its transaction, or "not yet sealed"
//! while anchoring is off) and what happened next, hits and misses alike,
//! with totals.
//!
//! The flags: the verdict at graduation (`community:verdict.<id>`), the
//! coin's first check after graduating, made within its first hour (the
//! 15-minute check, `community:screen.<id>`), and the takes shown on the
//! Brain Cam (`community:take.<id>`, never one held back). The brain's later
//! re-checks of a coin are left out (threat model TM-71 (a), SEC-S4): judged
//! against the coin's first day, a re-check made after part of it would get
//! credit for survival already seen, and a coin that lives long would add a
//! hit with every re-check. One coin gives at most one verdict and one check.
//!
//! What counts (the same for every flag, in code):
//! - Each flag is judged over the rest of its coin's first day after the
//!   flag (its own window, which starts at the flag; [`HORIZON_H`]).
//! - A verdict or check that failed the coin matched what happened when the
//!   pool then died within its first day (under 10% of the SOL it graduated
//!   with, at a look or a recorded outflow, more than a minute after the
//!   flag), and didn't when it lived. One with no failed check matched when
//!   the pool lived through its first day, and didn't when it died.
//! - Lived means a reading of the pool after its first day (a look or an
//!   outflow) saw at least 10% left (SEC-S3): with no such reading (a look
//!   skipped for want of credits, a feed down) the outcome is unknown and
//!   left out of the totals, never taken as survival.
//! - A coin already dead when flagged is neither ("late").
//! - A take states facts and calls nothing: listed with what happened, never
//!   counted.
//! - Totals count a flag once its coin is [`SETTLE_H`] hours old (its
//!   first day and the time its day look may take), so deaths, which show
//!   early, can't be counted before survivals can. Younger ones are listed
//!   as they stand, marked not counted yet.
//! - Beside the totals, the base rate (TM-71 (b)): what failing every coin,
//!   or failing none, would have matched over the same flags, so a record
//!   that only ever fails coins can be seen for what it is.
//!
//! Sealed before the outcome (Proof of Foresight, Phase 0): a flag counts
//! only if the batch that holds it landed on Solana, on the brain's anchor
//! network, with a block time before its outcome could be seen
//! ([`seal_check`]): before the brain first saw its pool dead, for a coin
//! that died after the flag; before the end of its first day otherwise
//! ([`outcome_at`]). A flag sealed later (`after_outcome`), or never
//! (`not_sealed`: in no batch before its outcome, given up, or sealed only
//! on another network), is listed with its result `not_counted` and never
//! counted, nor is a flag recorded before the counting began
//! ([`counting`]: the owner's `community.record.counted_since`, else the
//! day the first batch landed: `before_counting`; before any has landed,
//! with anchoring on, flags from earlier days, while today's are judged by
//! their seal, [`before_counting`]). A flag whose seal is on its way is
//! `waiting`, not counted yet: one whose batch was sent waits until the
//! brain has looked it up, whatever the time (it may have landed in time).
//! Only a seal on the anchor network counts: a flag's batch there is the
//! one judged, and one elsewhere is as good as none.

use std::collections::HashMap;
use std::time::Instant;

use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use mb_store::community_lab as store;
use mb_store::community_receipts::{Flag, Seal};
use serde_json::{Value, json};

use crate::Service;
use crate::community::ask::receipts::{
    self, anchoring_words, died_after, outcome_line, receipt, seal_state,
};
use crate::community::ask::viral::{self, Coin, DEAD_PCT};
use crate::community::{Community, mind, names};

pub const FORMAT: &str = "mb-record/1";
/// The day a coin's outcome is judged over (hours after graduating).
pub const HORIZON_H: i64 = 24;
/// A flag counts in the totals from this many hours after its coin
/// graduated: the day, and the 12 hours its day look may take.
pub const SETTLE_H: i64 = 36;
/// Below this many coins, a share is given as a count only (no percentage
/// from a tiny sample).
pub const MIN_FOR_PCT: usize = 20;
/// Flags listed in one answer at most.
pub const MAX_LIMIT: usize = 100;
/// The record of a window is reused this long.
pub const FRESH: std::time::Duration = std::time::Duration::from_secs(60);
/// A take's words, cut to this.
const MAX_WORDS: usize = 280;
/// The graduates a window reads at most (`viral::coins_between`'s cap, the
/// newest first): a window with more says so.
pub const MAX_COINS: usize = 5000;

/// What happened to a coin after a flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Its pool died within its first day, after the flag.
    Died,
    /// Its pool didn't die within its first day.
    Alive,
    /// Its pool was already dead when the flag was recorded.
    DeadBefore,
    /// Its first day isn't over (or its day look may still come) and it
    /// hasn't died.
    TooEarly,
    /// Settled, but no reading after its first day saw it alive: whether
    /// it lived isn't known (SEC-S3).
    Unknown,
}

impl State {
    pub fn key(self) -> &'static str {
        match self {
            State::Died => "died",
            State::Alive => "alive",
            State::DeadBefore => "dead_before",
            State::TooEarly => "too_early",
            State::Unknown => "unknown",
        }
    }
}

/// The coin's state after a flag at `at`, as of `now`: judged over the
/// rest of its first day after the flag.
pub fn state(c: &Coin, at: DateTime<Utc>, now: DateTime<Utc>) -> State {
    let day = c.g.graduated_at + Duration::hours(HORIZON_H);
    let dead = c.first_dead();
    if let Some((t, _)) = dead {
        if died_after(c, at).is_none() {
            return State::DeadBefore;
        }
        if t <= day {
            return State::Died;
        }
    }
    // Lived only when a reading after the day saw it alive, before any
    // reading saw it dead (SEC-S3): silence is not survival.
    if seen_alive_after(c, day, dead.map(|d| d.0)) {
        return State::Alive;
    }
    if now < c.g.graduated_at + Duration::hours(SETTLE_H) {
        State::TooEarly
    } else {
        State::Unknown
    }
}

/// Whether a reading of the coin's pool at or after `from` (and before
/// `before`, when given) saw at least the dead line left: a look, or what
/// an outflow left.
pub fn seen_alive_after(c: &Coin, from: DateTime<Utc>, before: Option<DateTime<Utc>>) -> bool {
    let floor = c.g.sol_start * DEAD_PCT / 100.0;
    let within = |t: DateTime<Utc>| t >= from && before.is_none_or(|b| t < b);
    c.looks
        .iter()
        .any(|l| within(l.at) && Coin::sol_of(l).is_some_and(|s| s >= floor))
        || c.moves.iter().any(|m| within(m.at) && m.after_sol >= floor)
}

/// A flag's result: `hit` (matched what happened), `miss`, `late`, `open`,
/// `unknown` or `none` (a take).
pub fn result(kind: &str, pass: Option<bool>, s: State) -> &'static str {
    if kind == "take" {
        return "none";
    }
    match (pass, s) {
        (_, State::DeadBefore) => "late",
        (_, State::TooEarly) => "open",
        (_, State::Unknown) => "unknown",
        (Some(false), State::Died) | (Some(true), State::Alive) => "hit",
        _ => "miss",
    }
}

/// Whether a flag counts in the totals yet.
pub fn counted(c: &Coin, now: DateTime<Utc>) -> bool {
    now >= c.g.graduated_at + Duration::hours(SETTLE_H)
}

/// When a flag's outcome could first be seen: when the brain first saw the
/// pool dead (a look or an outflow under the dead line), if it died within
/// its first day after the flag or was already dead when flagged; else the
/// end of its first day (when "lived" is decided).
pub fn outcome_at(c: &Coin, at: DateTime<Utc>) -> DateTime<Utc> {
    let day = c.g.graduated_at + Duration::hours(HORIZON_H);
    match c.first_dead() {
        Some((t, _)) if t <= day || died_after(c, at).is_none() => t.min(day),
        _ => day,
    }
}

/// Where a flag's seal stands against its outcome (PoF Phase 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealCheck {
    /// Landed on the anchor network with a block time before the outcome.
    InTime,
    /// Landed, but its block time is at or after the outcome.
    AfterOutcome,
    /// Not landed yet (or its block time not known yet), and it still may
    /// be in time: its batch's transaction was sent (it may have landed
    /// already; its block time decides once the brain looks it up), or the
    /// outcome hasn't come yet.
    Waiting,
    /// Not sealed before its outcome and never will be: on the anchor
    /// network, in no batch, or in one not sent yet, when the outcome came,
    /// or in a batch given up (a seal on another network never counts).
    NotSealed,
    /// Recorded before the counting began: listed, never counted.
    BeforeCounting,
}

impl SealCheck {
    pub fn key(self) -> &'static str {
        match self {
            SealCheck::InTime => "in_time",
            SealCheck::AfterOutcome => "after_outcome",
            SealCheck::Waiting => "waiting",
            SealCheck::NotSealed => "not_sealed",
            SealCheck::BeforeCounting => "before_counting",
        }
    }

    /// In words, for the flag's line.
    pub fn words(self) -> &'static str {
        match self {
            SealCheck::InTime => "sealed before the outcome",
            SealCheck::AfterOutcome => "sealed after the outcome",
            SealCheck::Waiting => "being sealed",
            SealCheck::NotSealed => "not sealed",
            SealCheck::BeforeCounting => "recorded before sealing began",
        }
    }
}

/// A flag's seal against its outcome at `outcome`, as of `now`, on the
/// brain's anchor `network`. Only a seal on that network counts; one
/// elsewhere is as good as none (the flag may still be sealed in time
/// there while anchoring is on). A batch whose transaction was sent is
/// never judged before the brain has looked it up: it may already have
/// landed in time.
pub fn seal_check(
    seal: Option<&Seal>,
    network: &str,
    outcome: DateTime<Utc>,
    anchoring_on: bool,
    now: DateTime<Utc>,
) -> SealCheck {
    match seal.filter(|s| s.network == network) {
        Some(s) if s.state == "landed" => match s.block_time {
            Some(t) if t < outcome => SealCheck::InTime,
            Some(_) => SealCheck::AfterOutcome,
            // Landed; its block time is filled in by a later run.
            None => SealCheck::Waiting,
        },
        Some(s) if s.state == "pending" && (s.sent || now < outcome) => SealCheck::Waiting,
        Some(_) => SealCheck::NotSealed,
        None if anchoring_on && now < outcome => SealCheck::Waiting,
        None => SealCheck::NotSealed,
    }
}

/// From when the record counts flags, and why: the owner's setting
/// (`setting`), else the day the first batch landed (`first_anchor`), else
/// nothing yet (`none`).
#[derive(Clone, Debug, PartialEq)]
pub struct Counting {
    pub since: Option<DateTime<Utc>>,
    pub source: &'static str,
}

impl Counting {
    /// "Counted from Dec 21, when sealing on Solana began: …".
    pub fn words(&self) -> String {
        match (self.since, self.source) {
            (None, _) => "Nothing is counted yet: counting starts on the day the brain's flags are first sealed on Solana. Until then every flag is listed, never counted.".into(),
            (Some(t), "first_anchor") => format!(
                "Counted from {}, when sealing on Solana began: flags recorded before then are listed, never counted.",
                t.format("%b %-d, %Y")
            ),
            (Some(t), _) => format!(
                "Counted from {}: flags recorded before then are listed, never counted.",
                t.format("%b %-d, %Y")
            ),
        }
    }

    pub fn json(&self) -> Value {
        json!({"since": self.since.map(|t| t.timestamp_millis()), "source": self.source,
               "words": self.words()})
    }
}

/// The start of a UTC day.
fn day_start(d: NaiveDate) -> DateTime<Utc> {
    Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).expect("midnight"))
}

/// [`Counting`] from the setting `community.record.counted_since` and the
/// first landed batch on `network`.
pub async fn counting(
    pg: &sqlx::PgPool,
    setting: &Value,
    network: &str,
) -> anyhow::Result<Counting> {
    if let Some(d) = setting
        .as_str()
        .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
    {
        return Ok(Counting {
            since: Some(day_start(d)),
            source: "setting",
        });
    }
    Ok(match store::first_landed_anchor(pg, network).await? {
        Some(t) => Counting {
            since: Some(day_start(t.date_naive())),
            source: "first_anchor",
        },
        None => Counting {
            since: None,
            source: "none",
        },
    })
}

/// A flag's kind as the record names it.
fn kind_of(what: &str) -> &'static str {
    match what {
        "screen" => "check",
        "verdict" => "verdict",
        _ => "take",
    }
}

fn flag_of(f: &store::FlagRow) -> Flag {
    match f.what.as_str() {
        "screen" => Flag::Screen(f.id),
        "verdict" => Flag::Verdict(f.id),
        _ => Flag::Take(f.id),
    }
}

/// The coin as the record names it (through the name filter).
fn coin_json(c: &Coin) -> Value {
    let symbol = c.symbol().map(|s| names::ticker(&s).into_owned());
    json!({
        "name": match &symbol {
            Some(s) if s == names::HIDDEN => format!("A coin ({})", viral::short(&c.g.pool)),
            Some(s) => format!("${}", s.trim_start_matches('$')),
            None => viral::short(&c.g.pool),
        },
        "symbol": symbol,
        "pool": c.g.pool,
        "mint": c.g.mint,
        "graduated_at": c.g.graduated_at.timestamp_millis(),
        "sol_at_graduation": (c.g.sol_start * 100.0).round() / 100.0,
    })
}

/// Why a check or verdict failed, in words.
fn reasons(f: &store::FlagRow) -> Vec<String> {
    let rules = f.rules.as_ref().and_then(Value::as_array);
    match f.what.as_str() {
        "screen" => rules
            .into_iter()
            .flatten()
            .filter(|r| r["pass"] == false)
            .map(mind::failed_words)
            .map(|w| names::scrub(&w).into_owned())
            .collect(),
        "verdict" => rules
            .into_iter()
            .flatten()
            .filter(|r| r["pass"] == false)
            .filter_map(|r| r["why"].as_str().or(r["label"].as_str()))
            .map(|w| names::scrub(&crate::community::ask::clean(w, 160)).into_owned())
            .collect(),
        _ => vec![],
    }
}

/// Whether a flag recorded at `at` is before the counting began. Before
/// any batch has landed (no `since`) while anchoring is on, counting will
/// begin on the day the first one lands, today at the earliest: a flag
/// from an earlier day never counts, and today's are judged by their seal
/// (waiting), so none flips from "before counting" to counted when the
/// first batch lands. Anchoring off: nothing counts.
pub fn before_counting(
    counting: &Counting,
    at: DateTime<Utc>,
    anchoring_on: bool,
    now: DateTime<Utc>,
) -> bool {
    match counting.since {
        Some(t) => at < t,
        None if anchoring_on => at < day_start(now.date_naive()),
        None => true,
    }
}

/// What the record needs to judge each flag's seal.
pub struct Judge<'a> {
    pub network: &'a str,
    pub anchoring_on: bool,
    pub counting: &'a Counting,
    pub now: DateTime<Utc>,
}

/// One flag in the record.
fn flag_json(f: &store::FlagRow, c: &Coin, seal: Option<&Seal>, j: &Judge<'_>) -> Value {
    let (anchoring_on, now) = (j.anchoring_on, j.now);
    let kind = kind_of(&f.what);
    let s = state(c, f.at, now);
    let pass = (kind != "take").then_some(f.pass).flatten();
    let died = died_after(c, f.at);
    let outcome = outcome_at(c, f.at);
    let before = before_counting(j.counting, f.at, anchoring_on, now);
    let check = if before {
        SealCheck::BeforeCounting
    } else {
        seal_check(seal, j.network, outcome, anchoring_on, now)
    };
    let judged = result(kind, pass, s);
    // Decided (or never to be counted), but not sealed before its outcome:
    // listed, never counted.
    let res = match (judged, check) {
        ("none" | "late", _) => judged,
        (_, SealCheck::BeforeCounting | SealCheck::AfterOutcome) => "not_counted",
        // Not sealed and its outcome has come: it can't be sealed in time.
        (_, SealCheck::NotSealed) if now >= outcome => "not_counted",
        _ => judged,
    };
    let is_counted = kind != "take"
        && check == SealCheck::InTime
        && matches!(res, "hit" | "miss" | "unknown")
        && counted(c, now);
    let mut v = json!({
        "record": flag_of(f).record().to_string(),
        "kind": kind,
        "at": f.at.timestamp_millis(),
        "minutes_after_graduation": (f.at - c.g.graduated_at).num_minutes().max(0),
        "coin": coin_json(c),
        // Never "passed" (TM-53): no check failed is what it was.
        "verdict": pass.map(|p| if p { "none_failed" } else { "failed" }),
        "reasons": reasons(f),
        "receipt": receipt(f.at, seal, anchoring_on, now),
        "sealed": seal_state(seal),
        "outcome": {
            "state": s.key(),
            "line": names::scrub(&outcome_line(c, f.at, now)).into_owned(),
            "died_at": died.map(|d| d.0.timestamp_millis()),
            "minutes_to_dead": died.map(|d| (d.0 - f.at).num_minutes().max(1)),
            "at": outcome.timestamp_millis(),
        },
        "seal_check": check.key(),
        "seal_words": check.words(),
        "result": res,
        // What happened against what it said, counted or not.
        "judged": judged,
        "counted": is_counted,
        "settled": kind != "take" && counted(c, now),
    });
    match kind {
        "take" => {
            v["look"] = json!(f.stage);
            v["words"] = json!(
                names::scrub(&crate::community::ask::clean(
                    f.text.as_deref().unwrap_or(""),
                    MAX_WORDS
                ))
                .into_owned()
            );
        }
        "verdict" => {
            v["words"] = json!(
                names::scrub(&crate::community::ask::clean(
                    f.text.as_deref().unwrap_or(""),
                    MAX_WORDS
                ))
                .into_owned()
            );
        }
        _ => {}
    }
    if let Some(sl) = seal.filter(|s| s.state == "landed") {
        v["seal"] = json!({"batch": sl.batch, "network": sl.network, "transaction": sl.signature,
                           "slot": sl.slot, "sealed_at": sl.block_time.map(|t| t.timestamp_millis())});
        if let Some(b) = receipts::sealed_before(seal, died.map(|d| d.0)) {
            v["sealed_before_it_died"] = json!(b);
        }
    }
    v
}

/// A share in words-ready form: the count always, the percentage only from
/// [`MIN_FOR_PCT`] on.
fn share(n: usize, of: usize) -> Value {
    json!({"n": n, "of": of,
           "pct": (of >= MIN_FOR_PCT).then(|| (n as f64 / of as f64 * 1000.0).round() / 10.0)})
}

/// A verdict or check that may still count: not counted yet, and neither
/// never to be (`not_counted`) nor late.
fn not_yet(f: &Value) -> bool {
    f["kind"] != "take"
        && f["counted"] != true
        && f["result"] != "not_counted"
        && f["result"] != "late"
}

/// Totals over a list of flags (each `counted` one only, but the seals of
/// all).
pub fn totals(flags: &[Value]) -> Value {
    let mut kinds = serde_json::Map::new();
    for k in ["verdict", "check"] {
        let of = |verdict: &str, state: &str| {
            flags
                .iter()
                .filter(|f| {
                    f["kind"] == k
                        && f["counted"] == true
                        && f["verdict"] == verdict
                        && f["outcome"]["state"] == state
                })
                .count()
        };
        let all = |verdict: &str| {
            flags
                .iter()
                .filter(|f| f["kind"] == k && f["counted"] == true && f["verdict"] == verdict)
                .count()
        };
        // The flags of this kind that were scored (matched or not), and
        // what calling every coin one way would have matched over them.
        let scored = |state: &str| {
            flags
                .iter()
                .filter(|f| {
                    f["kind"] == k
                        && f["counted"] == true
                        && (f["result"] == "hit" || f["result"] == "miss")
                        && (state.is_empty() || f["outcome"]["state"] == state)
                })
                .count()
        };
        let matched = flags
            .iter()
            .filter(|f| f["kind"] == k && f["counted"] == true && f["result"] == "hit")
            .count();
        let n = scored("");
        kinds.insert(
            k.into(),
            json!({
                "flags": flags.iter().filter(|f| f["kind"] == k).count(),
                "counted": flags.iter().filter(|f| f["kind"] == k && f["counted"] == true).count(),
                "failed": {"n": all("failed"), "died": of("failed", "died"), "alive": of("failed", "alive"),
                           "dead_before": of("failed", "dead_before"), "unknown": of("failed", "unknown")},
                "none_failed": {"n": all("none_failed"), "alive": of("none_failed", "alive"),
                                "died": of("none_failed", "died"), "dead_before": of("none_failed", "dead_before"),
                                "unknown": of("none_failed", "unknown")},
                "matched": share(matched, n),
                "if_all_failed": share(scored("died"), n),
                "if_none_failed": share(scored("alive"), n),
            }),
        );
    }
    let counted = |r: &str| {
        flags
            .iter()
            .filter(|f| f["counted"] == true && f["result"] == r)
            .count()
    };
    let sealed = |s: &str| flags.iter().filter(|f| f["sealed"] == s).count();
    // Flags that will never count, by why (PoF Phase 0).
    let not_counted = |c: &str| {
        flags
            .iter()
            .filter(|f| f["result"] == "not_counted" && f["seal_check"] == c)
            .count()
    };
    let mut pools: Vec<&str> = flags
        .iter()
        .filter_map(|f| f["coin"]["pool"].as_str())
        .collect();
    pools.sort();
    pools.dedup();
    // The base rate: of the coins with a scored flag, how many died within
    // their first day (each coin once, by its earliest scored flag).
    let mut fate: HashMap<&str, &str> = HashMap::new();
    for f in flags
        .iter()
        .rev()
        .filter(|f| f["counted"] == true && (f["result"] == "hit" || f["result"] == "miss"))
    {
        if let (Some(p), Some(s)) = (f["coin"]["pool"].as_str(), f["outcome"]["state"].as_str()) {
            fate.entry(p).or_insert(s);
        }
    }
    let died = fate.values().filter(|s| **s == "died").count();
    json!({
        "flags": flags.len(),
        "coins": pools.len(),
        "hits": counted("hit"),
        "misses": counted("miss"),
        // Settled flags in the counted period whose coin was already dead:
        // listed, never scored.
        "late": flags
            .iter()
            .filter(|f| {
                f["result"] == "late" && f["settled"] == true && f["seal_check"] != "before_counting"
            })
            .count(),
        "unknown": counted("unknown"),
        "not_counted": {
            "after_outcome": not_counted("after_outcome"),
            "not_sealed": not_counted("not_sealed"),
            "before_counting": not_counted("before_counting"),
        },
        "base_rate": {"coins": fate.len(), "died": share(died, fate.len()), "lived": share(fate.len() - died, fate.len())},
        "not_counted_yet": flags.iter().filter(|f| not_yet(f)).count(),
        // Why, apart: the coin is under SETTLE_H hours old, or (settled)
        // its seal is still on its way.
        "not_counted_yet_why": {
            "too_early": flags.iter().filter(|f| not_yet(f) && f["settled"] != true).count(),
            "sealing": flags.iter().filter(|f| not_yet(f) && f["settled"] == true).count(),
        },
        "takes": flags.iter().filter(|f| f["kind"] == "take").count(),
        "verdict": kinds["verdict"],
        "check": kinds["check"],
        "sealed": {"sealed": sealed("sealed"), "sealing": sealed("sealing"), "not_sealed": sealed("not_sealed"),
                   "given_up": sealed("given_up")},
    })
}

/// The definitions every answer carries.
pub fn definitions() -> Value {
    json!({
        "dead": format!("a pool is dead when it holds under {DEAD_PCT:.0}% of the SOL it graduated with, at one of the brain's looks or after a recorded outflow"),
        "lived": format!("a reading of the pool after its first day (a look, or what an outflow left) saw at least {DEAD_PCT:.0}% of its graduation SOL; with no such reading the outcome is unknown, never taken as lived"),
        "hit": "matched what happened: a verdict or check that failed the coin, and its pool then died within its first day; or one with no failed check, and the pool lived through its first day",
        "miss": "didn't match: a verdict or check that failed the coin, and its pool lived through its first day; or one with no failed check, and the pool died within it",
        "late": "the coin's pool was already dead when the brain recorded the flag",
        "unknown": "no reading of the pool after its first day: whether it lived isn't known, so it isn't counted",
        "which": "each coin's verdict at graduation and its first check, made within its first hour (the 15-minute check); the brain's later re-checks of the same coin are left out, so a coin that lives long can't add matches",
        "window": format!("each flag is judged over the rest of its coin's first {HORIZON_H} hours after the flag"),
        "counted": format!("a flag counts in the totals once its coin is {SETTLE_H} hours old, so deaths, which show early, aren't counted before survivals can be"),
        "sealed": "a flag counts only if the Solana transaction that sealed it landed (its block time) before its outcome could be seen: before the brain first saw its pool dead, or before the end of its first day for a coin that lived; one sealed after that, or never, is listed but not counted",
        "since": "counted totals start on the day sealing on Solana began (or a day the owner sets); flags recorded before then are listed, never counted",
        "base_rate": format!("beside the totals: how many of the same coins died within their first day, and what failing every coin (or none) would have matched; percentages only from {MIN_FOR_PCT} coins"),
        "no_failed_check": "no check failed among the automated checks run; not a safety rating",
        "take": "a take states facts; it calls nothing, so it is listed with what happened but never counted",
    })
}

/// The record's flags and totals for the last `days` days (the whole list,
/// before filters), reused for [`FRESH`].
async fn window(svc: &Service, c: &Community, days: i64) -> anyhow::Result<Value> {
    let key = format!("days:{days}");
    if let Some((at, v)) = c
        .lab
        .record_cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        && at.elapsed() < FRESH
    {
        return Ok(v.clone());
    }
    let now = c.now();
    let from = now - Duration::days(days);
    let coins = viral::coins_between(svc, c, from, now).await?;
    let pools: Vec<String> = coins.iter().map(|x| x.g.pool.clone()).collect();
    let by: HashMap<&str, &Coin> = coins.iter().map(|x| (x.g.pool.as_str(), x)).collect();
    let pg = &svc.store.pg;
    let rows = if pools.is_empty() {
        vec![]
    } else {
        store::flags_of(pg, &pools).await?
    };
    let anchor = svc
        .status
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .anchor
        .clone();
    let refs: Vec<String> = rows.iter().map(|f| flag_of(f).reference()).collect();
    let seals = store::seals_of(pg, &refs, &anchor.network).await?;
    let on = anchor.state != "off";
    let settings = crate::settings::load(pg).await?;
    let counting = counting(
        pg,
        settings.get("community.record.counted_since"),
        &anchor.network,
    )
    .await?;
    let judge = Judge {
        network: &anchor.network,
        anchoring_on: on,
        counting: &counting,
        now,
    };
    let mut flags: Vec<Value> = rows
        .iter()
        .filter_map(|f| {
            let coin = by.get(f.pool.as_str())?;
            Some(flag_json(
                f,
                coin,
                seals.get(&flag_of(f).reference()),
                &judge,
            ))
        })
        .collect();
    // Newest first.
    flags.reverse();
    let every = settings.i64("anchor.every_min");
    // The anchor key: the pinned one (MB_ANCHOR_PUBKEY_PINNED) when set
    // and an address, else the one the job anchors with.
    let pin = anchor.valid_pin().map(str::to_string);
    let anchor_key = pin.clone().or(anchor.anchor_key.clone());
    let v = json!({
        "window": {"days": days, "from": from.timestamp_millis(), "to": now.timestamp_millis(),
                   "words": if days == 1 { "the last day".to_string() } else { format!("the last {days} days") }},
        "anchoring": {"on": on, "network": anchor.network, "words": anchoring_words(&anchor, every),
                      "anchor_key": anchor_key, "pinned": pin.is_some()},
        "counting": counting.json(),
        "capped": coins.len() >= MAX_COINS,
        "totals": totals(&flags),
        "flags": flags,
    });
    c.lab
        .record_cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, (Instant::now(), v.clone()));
    Ok(v)
}

/// What a request asks for.
#[derive(Clone, Debug, Default)]
pub struct Query {
    pub days: Option<i64>,
    pub kind: Option<String>,
    pub result: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

/// The record as `GET /api/community/record` answers: the window's totals
/// and one page of its flags (newest first), filtered.
pub async fn view(
    svc: &Service,
    c: &Community,
    q: &Query,
    max_days: i64,
) -> anyhow::Result<Result<Value, String>> {
    let days = q.days.unwrap_or(7.min(max_days));
    if !(1..=max_days).contains(&days) {
        return Ok(Err(format!("days: 1 to {max_days}")));
    }
    let kind = q.kind.as_deref().unwrap_or("all");
    if !["all", "verdict", "check", "take"].contains(&kind) {
        return Ok(Err("kind: all, verdict, check or take".into()));
    }
    let res = q.result.as_deref().unwrap_or("all");
    if ![
        "all",
        "hit",
        "miss",
        "late",
        "open",
        "unknown",
        "none",
        "not_counted",
    ]
    .contains(&res)
    {
        return Ok(Err(
            "result: all, hit, miss, late, open, unknown, none or not_counted".into(),
        ));
    }
    let limit = q.limit.unwrap_or(50).clamp(1, MAX_LIMIT);
    let offset = q.offset.unwrap_or(0);
    // One build of a window at a time, on the public reads' pool (TM-51).
    let rsvc = c.reads.svc(svc);
    let mut v = (c.reads.answers)
        .get_or(format!("record:{days}"), || window(&rsvc, c, days))
        .await?;
    let all: Vec<Value> = v["flags"].as_array().cloned().unwrap_or_default();
    let kept: Vec<Value> = all
        .into_iter()
        .filter(|f| kind == "all" || f["kind"] == kind)
        .filter(|f| res == "all" || f["result"] == res)
        .collect();
    let total = kept.len();
    let page: Vec<Value> = kept.into_iter().skip(offset).take(limit).collect();
    v["flags"] = Value::Array(page);
    v["page"] =
        json!({"offset": offset, "limit": limit, "total": total, "kind": kind, "result": res});
    v["format"] = json!(FORMAT);
    v["definitions"] = definitions();
    v["horizon_hours"] = json!(HORIZON_H);
    v["settle_hours"] = json!(SETTLE_H);
    Ok(Ok(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use mb_store::community_viral::{GradRow, LookRow};

    fn t(m: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 19, 0, 0, 0).unwrap() + Duration::minutes(m)
    }

    fn coin(sols: &[(&str, i64, f64)]) -> Coin {
        Coin {
            g: GradRow {
                pool: "pool".into(),
                mint: "mint".into(),
                symbol: Some("X".into()),
                name: None,
                graduated_at: t(0),
                signature: "s".into(),
                sol_start: 85.0,
                base_raw: 2e14,
            },
            looks: sols
                .iter()
                .map(|(stage, m, sol)| LookRow {
                    pool: "pool".into(),
                    stage: (*stage).into(),
                    at: t(*m),
                    facts: json!({"sol": sol}),
                })
                .collect(),
            screen: None,
            moves: vec![],
        }
    }

    #[test]
    fn a_flag_is_a_hit_or_a_miss_by_what_its_coin_did_in_its_first_day() {
        let died = coin(&[("15m", 15, 80.0), ("1h", 60, 1.0)]);
        let lived = coin(&[("15m", 15, 80.0), ("1h", 60, 90.0), ("24h", 1440, 70.0)]);
        let late = coin(&[("15m", 15, 0.5)]);
        let now = t(3000);
        // A check at 15 minutes.
        assert_eq!(state(&died, t(15), now), State::Died);
        assert_eq!(state(&lived, t(15), now), State::Alive);
        // Dead at the look the check read: already dead when flagged.
        assert_eq!(state(&late, t(15), now), State::DeadBefore);
        assert_eq!(result("check", Some(false), State::Died), "hit");
        assert_eq!(result("check", Some(false), State::Alive), "miss");
        assert_eq!(result("verdict", Some(true), State::Alive), "hit");
        assert_eq!(result("verdict", Some(true), State::Died), "miss");
        assert_eq!(result("check", Some(false), State::DeadBefore), "late");
        assert_eq!(result("take", None, State::Died), "none");
        // Not a day old and alive: too early; dying early is known at once
        // but counted only from 36 hours.
        let young = coin(&[("15m", 15, 80.0)]);
        assert_eq!(state(&young, t(15), t(120)), State::TooEarly);
        assert_eq!(result("check", Some(false), State::TooEarly), "open");
        assert_eq!(state(&died, t(15), t(120)), State::Died);
        assert!(!counted(&died, t(120)));
        assert!(counted(&died, t(36 * 60)));
        // Dying after its first day is surviving the day.
        let slow = coin(&[("15m", 15, 80.0), ("24h", 1440, 60.0), ("3d", 4320, 1.0)]);
        assert_eq!(state(&slow, t(15), t(5000)), State::Alive);
    }

    /// SEC-S3: no reading after its first day is no proof it lived.
    #[test]
    fn silence_after_the_day_is_unknown_never_lived() {
        // Alive at 6 hours, then no look (credits used up, a feed down).
        let silent = coin(&[("15m", 15, 80.0), ("1h", 60, 85.0), ("6h", 360, 70.0)]);
        // Its day look may still come: too early.
        assert_eq!(state(&silent, t(15), t(1500)), State::TooEarly);
        // Settled with no reading after the day: unknown, not counted.
        assert_eq!(state(&silent, t(15), t(3000)), State::Unknown);
        assert_eq!(result("check", Some(true), State::Unknown), "unknown");
        assert_eq!(result("check", Some(false), State::Unknown), "unknown");
        // Found dead at a day look taken late: it may have died within the
        // day, so it didn't live as far as anyone knows.
        let found_dead = coin(&[("15m", 15, 80.0), ("6h", 360, 70.0), ("24h", 1800, 1.0)]);
        assert_eq!(state(&found_dead, t(15), t(3000)), State::Unknown);
        // An outflow after the day that left it most of its SOL is a reading.
        let mut moved = silent.clone();
        moved.moves.push(mb_store::community_viral::MoveRow {
            pool: "pool".into(),
            kind: "outflow".into(),
            at: t(1500),
            sol: 10.0,
            before_sol: 70.0,
            after_sol: 60.0,
        });
        assert_eq!(state(&moved, t(15), t(3000)), State::Alive);
    }

    #[test]
    fn totals_count_settled_flags_both_ways() {
        let f = |kind: &str, verdict: &str, state: &str, result: &str, counted: bool| {
            json!({"kind": kind, "verdict": verdict, "outcome": {"state": state}, "result": result,
                   "counted": counted && result != "late", "settled": counted, "seal_check": "in_time",
                   "sealed": "not_sealed", "coin": {"pool": format!("{kind}{verdict}{state}")}})
        };
        let flags = vec![
            f("check", "failed", "died", "hit", true),
            f("check", "failed", "alive", "miss", true),
            f("check", "none_failed", "died", "miss", true),
            f("check", "none_failed", "alive", "hit", true),
            f("check", "failed", "died", "hit", false),
            f("verdict", "failed", "dead_before", "late", true),
            f("check", "none_failed", "unknown", "unknown", true),
            json!({"kind": "take", "result": "none", "counted": false, "sealed": "sealed", "outcome": {"state": "alive"}, "coin": {"pool": "t"}}),
            // PoF Phase 0: decided, but sealed after the outcome, never
            // sealed, or recorded before counting began: listed, never
            // counted, and not "not counted yet" either.
            json!({"kind": "check", "verdict": "failed", "outcome": {"state": "died"}, "result": "not_counted",
                   "judged": "hit", "counted": false, "settled": true, "seal_check": "after_outcome",
                   "sealed": "sealed", "coin": {"pool": "late-seal"}}),
            json!({"kind": "verdict", "verdict": "none_failed", "outcome": {"state": "died"}, "result": "not_counted",
                   "judged": "miss", "counted": false, "settled": true, "seal_check": "not_sealed",
                   "sealed": "not_sealed", "coin": {"pool": "never"}}),
            json!({"kind": "verdict", "verdict": "failed", "outcome": {"state": "too_early"}, "result": "not_counted",
                   "judged": "open", "counted": false, "settled": false, "seal_check": "before_counting",
                   "sealed": "not_sealed", "coin": {"pool": "before"}}),
        ];
        let t = totals(&flags);
        assert_eq!(
            (t["hits"].as_u64(), t["misses"].as_u64(), t["late"].as_u64()),
            (Some(2), Some(2), Some(1))
        );
        assert_eq!(t["not_counted_yet"], 1);
        assert_eq!(t["takes"], 1);
        assert_eq!(t["check"]["failed"]["n"], 2);
        assert_eq!(t["check"]["failed"]["died"], 1);
        assert_eq!(t["check"]["none_failed"]["died"], 1);
        assert_eq!(t["check"]["none_failed"]["unknown"], 1);
        assert_eq!(
            t["unknown"], 1,
            "an unknown outcome is never a hit or a miss"
        );
        // A flag on a coin already dead is tallied as late, never scored.
        assert_eq!(t["verdict"]["failed"]["dead_before"], 0);
        assert_eq!(t["sealed"]["sealed"], 2);
        assert_eq!(t["sealed"]["not_sealed"], 9);
        assert_eq!(
            t["not_counted"],
            json!({"after_outcome": 1, "not_sealed": 1, "before_counting": 1})
        );
        // TM-71 (b): the base rate beside the totals, counts only below 20.
        assert_eq!(t["check"]["matched"], json!({"n": 2, "of": 4, "pct": null}));
        assert_eq!(t["check"]["if_all_failed"]["n"], 2);
        assert_eq!(t["check"]["if_none_failed"]["n"], 2);
        assert_eq!(t["base_rate"]["coins"], 4);
        assert_eq!(t["base_rate"]["died"]["n"], 2);
        assert!(t["base_rate"]["died"]["pct"].is_null());
    }

    /// TM-71 (b): failing every coin scores high when most die; the record
    /// shows that beside its own count, as a percentage only from 20 coins.
    #[test]
    fn the_base_rate_shows_what_failing_everything_would_match() {
        let f = |i: usize, verdict: &str, state: &str, result: &str| {
            json!({"kind": "check", "verdict": verdict, "outcome": {"state": state}, "result": result,
                   "counted": true, "sealed": "not_sealed", "coin": {"pool": format!("p{i}")}})
        };
        // 25 coins: 22 died, 3 lived; the check failed all 25.
        let flags: Vec<Value> = (0..25)
            .map(|i| {
                if i < 22 {
                    f(i, "failed", "died", "hit")
                } else {
                    f(i, "failed", "alive", "miss")
                }
            })
            .collect();
        let t = totals(&flags);
        assert_eq!(
            t["check"]["matched"],
            json!({"n": 22, "of": 25, "pct": 88.0})
        );
        assert_eq!(
            t["check"]["if_all_failed"],
            json!({"n": 22, "of": 25, "pct": 88.0}),
            "failing everything matches just as often"
        );
        assert_eq!(
            t["base_rate"]["died"],
            json!({"n": 22, "of": 25, "pct": 88.0})
        );
        assert!(!crate::community::claims::says_passed(
            &definitions().to_string()
        ));
    }

    fn landed(network: &str, at: Option<DateTime<Utc>>) -> Seal {
        Seal {
            batch: 1,
            state: "landed".into(),
            network: network.into(),
            sent: true,
            signature: Some("sig".into()),
            slot: Some(1),
            block_time: at,
            landed_at: Some(at.unwrap_or(t(0))),
        }
    }

    /// PoF Phase 0: the outcome is when the brain first saw the pool dead,
    /// if it died within its first day (or before the flag); else the end
    /// of its first day.
    #[test]
    fn the_outcome_is_the_death_or_the_end_of_the_first_day() {
        let died = coin(&[("15m", 15, 80.0), ("1h", 60, 1.0)]);
        assert_eq!(outcome_at(&died, t(15)), t(60));
        let lived = coin(&[("15m", 15, 80.0), ("24h", 1440, 70.0)]);
        assert_eq!(outcome_at(&lived, t(15)), t(1440));
        // Dead at the look the check read: its outcome came first.
        let late = coin(&[("15m", 15, 0.5)]);
        assert_eq!(outcome_at(&late, t(15)), t(15));
        // Died after its first day: the day's end decides it lived.
        let slow = coin(&[("15m", 15, 80.0), ("24h", 1440, 60.0), ("3d", 4320, 1.0)]);
        assert_eq!(outcome_at(&slow, t(15)), t(1440));
    }

    /// A flag counts only if its seal's block time came before its outcome,
    /// on the anchor network; one on its way is waiting until the outcome
    /// comes, then it is not sealed in time.
    #[test]
    fn only_a_seal_before_the_outcome_is_in_time() {
        let outcome = t(60);
        let now = t(3000);
        let check = |s: Option<&Seal>, on: bool, now| seal_check(s, "mainnet", outcome, on, now);
        assert_eq!(
            check(Some(&landed("mainnet", Some(t(16)))), true, now),
            SealCheck::InTime
        );
        assert_eq!(
            check(Some(&landed("mainnet", Some(t(60)))), true, now),
            SealCheck::AfterOutcome,
            "at the outcome is not before it"
        );
        assert_eq!(
            check(Some(&landed("mainnet", Some(t(61)))), false, now),
            SealCheck::AfterOutcome
        );
        // Sealed only on devnet: not sealed on the network that counts.
        assert_eq!(
            check(Some(&landed("devnet", Some(t(16)))), true, now),
            SealCheck::NotSealed
        );
        // Review F6: a seal elsewhere is as good as none: before the
        // outcome, with anchoring on, the flag may still be sealed here.
        assert_eq!(
            check(Some(&landed("devnet", Some(t(16)))), true, t(30)),
            SealCheck::Waiting
        );
        assert_eq!(
            check(Some(&landed("devnet", Some(t(16)))), false, t(30)),
            SealCheck::NotSealed
        );
        // Landed, its block time not known yet: waiting.
        assert_eq!(
            check(Some(&landed("mainnet", None)), true, now),
            SealCheck::Waiting
        );
        // In a batch on its way, or in none: waiting before the outcome,
        // not sealed (in time) after it.
        let pending = Seal {
            state: "pending".into(),
            block_time: None,
            landed_at: None,
            signature: None,
            sent: false,
            ..landed("mainnet", None)
        };
        assert_eq!(check(Some(&pending), true, t(30)), SealCheck::Waiting);
        assert_eq!(check(Some(&pending), true, t(61)), SealCheck::NotSealed);
        // Review F6: sent, not looked up yet: it may have landed in time, so
        // it waits until the brain knows, outcome or not, anchoring paused
        // or not.
        let sent = Seal {
            sent: true,
            ..pending.clone()
        };
        assert_eq!(check(Some(&sent), true, t(61)), SealCheck::Waiting);
        assert_eq!(check(Some(&sent), false, t(3000)), SealCheck::Waiting);
        // Pending on another network: as none.
        let elsewhere = Seal {
            network: "devnet".into(),
            ..sent.clone()
        };
        assert_eq!(check(Some(&elsewhere), true, t(61)), SealCheck::NotSealed);
        assert_eq!(check(Some(&elsewhere), true, t(30)), SealCheck::Waiting);
        assert_eq!(check(None, true, t(30)), SealCheck::Waiting);
        assert_eq!(
            check(None, false, t(30)),
            SealCheck::NotSealed,
            "anchoring off"
        );
        assert_eq!(check(None, true, t(61)), SealCheck::NotSealed);
        let given_up = Seal {
            state: "failed".into(),
            ..pending
        };
        assert_eq!(check(Some(&given_up), true, t(30)), SealCheck::NotSealed);
        assert_eq!(SealCheck::AfterOutcome.words(), "sealed after the outcome");
        assert_eq!(SealCheck::NotSealed.words(), "not sealed");
    }

    /// Review F7: before any batch has landed, with anchoring on, today's
    /// flags are judged by their seal (waiting), never "before counting",
    /// and earlier days' never count; with anchoring off nothing counts.
    #[test]
    fn before_the_first_landing_todays_flags_wait_and_earlier_ones_never_count() {
        let none = Counting {
            since: None,
            source: "none",
        };
        let now = Utc.with_ymd_and_hms(2026, 12, 21, 12, 0, 0).unwrap();
        let today = Utc.with_ymd_and_hms(2026, 12, 21, 0, 30, 0).unwrap();
        let yesterday = Utc.with_ymd_and_hms(2026, 12, 20, 23, 30, 0).unwrap();
        assert!(!before_counting(&none, today, true, now));
        assert!(before_counting(&none, yesterday, true, now));
        assert!(before_counting(&none, today, false, now), "anchoring off");
        let since = Counting {
            since: Some(Utc.with_ymd_and_hms(2026, 12, 20, 0, 0, 0).unwrap()),
            source: "first_anchor",
        };
        assert!(!before_counting(&since, yesterday, false, now));
        assert!(before_counting(
            &since,
            Utc.with_ymd_and_hms(2026, 12, 19, 23, 0, 0).unwrap(),
            true,
            now
        ));
    }

    #[test]
    fn counting_says_from_when_in_words() {
        let none = Counting {
            since: None,
            source: "none",
        };
        assert!(none.words().starts_with("Nothing is counted yet"));
        let first = Counting {
            since: Some(Utc.with_ymd_and_hms(2026, 12, 21, 0, 0, 0).unwrap()),
            source: "first_anchor",
        };
        assert_eq!(
            first.words(),
            "Counted from Dec 21, 2026, when sealing on Solana began: flags recorded before then are listed, never counted."
        );
        assert_eq!(first.json()["since"], 1_797_811_200_000_i64);
        let owner = Counting {
            source: "setting",
            ..first
        };
        assert!(owner.words().starts_with("Counted from Dec 21, 2026: "));
    }
}
