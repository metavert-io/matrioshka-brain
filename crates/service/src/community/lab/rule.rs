//! A strategy's typed rule (`mb-lab-rule/1`), its checks and its words.
//!
//! A rule buys a graduate at one moment (`enter.at`: at graduation, or at
//! the brain's look 15 minutes, 1 hour or 6 hours after it) when every one
//! of its conditions holds over facts the brain recorded by then
//! ([`FACTS`]), and sells at the first moment the brain sees one of its
//! exits: a multiple of the price it bought at (`take`), a fall to a
//! fraction of it (`stop`), a time held (`hours`), or the pool dead
//! (`dead`: under 10% of the SOL it graduated with). With none met, the
//! trade ends at the brain's last look at the coin.
//!
//! The model never writes a rule directly: it fills a fixed JSON form
//! ([`model_schema`]) that [`Rule::from_model`] turns into a rule through
//! the same checks as [`Rule::from_json`] (facts from the list, each at a
//! moment it exists, operators that fit it, values in range). The words a
//! holder confirms ([`Rule::words`]) are built here from the rule, never by
//! the model, so what is shown is exactly what runs.

use serde_json::{Value, json};

use crate::community::mind;

pub const FORMAT: &str = "mb-lab-rule/1";
/// Conditions in a rule at most.
pub const MAX_CONDITIONS: usize = 8;
/// A pool counts as dead under this share (percent) of the SOL it
/// graduated with (the viral definitions').
pub const DEAD_PCT: f64 = 10.0;

/// When a rule buys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Stage {
    Graduation,
    M15,
    H1,
    H6,
}

impl Stage {
    pub const ALL: [Stage; 4] = [Stage::Graduation, Stage::M15, Stage::H1, Stage::H6];

    pub fn name(self) -> &'static str {
        match self {
            Stage::Graduation => "graduation",
            Stage::M15 => "15m",
            Stage::H1 => "1h",
            Stage::H6 => "6h",
        }
    }

    pub fn parse(s: &str) -> Option<Stage> {
        Stage::ALL.into_iter().find(|x| x.name() == s.trim())
    }

    /// "at graduation", "at the 15-minute look".
    pub fn words(self) -> &'static str {
        match self {
            Stage::Graduation => "as it graduates",
            Stage::M15 => "at the brain's look 15 minutes after it graduates",
            Stage::H1 => "at the brain's look 1 hour after it graduates",
            Stage::H6 => "at the brain's look 6 hours after it graduates",
        }
    }

    /// The look this stage reads (none at graduation).
    pub fn look(self) -> Option<&'static str> {
        match self {
            Stage::Graduation => None,
            Stage::M15 => Some("15m"),
            Stage::H1 => Some("1h"),
            Stage::H6 => Some("6h"),
        }
    }
}

/// Where a fact comes from, which says when it exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The look at the stage (at graduation: the verdict's own read, when
    /// the coin has one).
    Look,
    /// The 15-minute check.
    Check,
    /// The verdict at graduation.
    Verdict,
    /// The coin's mint as read at graduation.
    Mint,
    /// The creator's earlier graduates, as recorded by then.
    Creator,
}

/// A fact a condition may read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FactDef {
    pub key: &'static str,
    /// What it is, as a condition names it.
    pub label: &'static str,
    /// For a yes/no fact: the words when true and when false.
    pub yes_no: Option<(&'static str, &'static str)>,
    pub source: Source,
    /// `%`, `SOL` or `` (a count).
    pub unit: &'static str,
    pub lo: f64,
    pub hi: f64,
    /// The stages it can be read at.
    pub stages: &'static [Stage],
}

impl FactDef {
    pub fn is_bool(&self) -> bool {
        self.yes_no.is_some()
    }
}

const ALL: &[Stage] = &Stage::ALL;
const LOOKS: &[Stage] = &[Stage::Graduation, Stage::M15, Stage::H1, Stage::H6];
const AFTER_CHECK: &[Stage] = &[Stage::M15, Stage::H1, Stage::H6];
const FIRST: &[Stage] = &[Stage::Graduation, Stage::M15];
const LATER_LOOKS: &[Stage] = &[Stage::M15, Stage::H1, Stage::H6];

/// The facts a rule can use. Each is one the brain records for every
/// graduate it sees (the creator's only once its creator is known, the
/// verdict's only for graduates it checked at graduation).
pub const FACTS: &[FactDef] = &[
    FactDef {
        key: "pool_sol",
        label: "the SOL in its pool",
        yes_no: None,
        source: Source::Look,
        unit: "SOL",
        lo: 0.0,
        hi: 10_000_000.0,
        stages: LOOKS,
    },
    FactDef {
        key: "kept_pct",
        label: "its pool's SOL as a share of what it graduated with",
        yes_no: None,
        source: Source::Look,
        unit: "%",
        lo: 0.0,
        hi: 1_000_000.0,
        stages: LOOKS,
    },
    FactDef {
        key: "price_change_pct",
        label: "its price's change since graduating",
        yes_no: None,
        source: Source::Look,
        unit: "%",
        lo: -100.0,
        hi: 10_000_000.0,
        stages: LOOKS,
    },
    FactDef {
        key: "top1_pct",
        label: "the largest holder's share (the pool left out)",
        yes_no: None,
        source: Source::Look,
        unit: "%",
        lo: 0.0,
        hi: 100.0,
        stages: LOOKS,
    },
    FactDef {
        key: "top10_pct",
        label: "the 10 largest holders' share (the pool left out)",
        yes_no: None,
        source: Source::Look,
        unit: "%",
        lo: 0.0,
        hi: 100.0,
        stages: LOOKS,
    },
    FactDef {
        key: "trades",
        label: "its trades since graduating",
        yes_no: None,
        source: Source::Look,
        unit: "",
        lo: 0.0,
        hi: 1_000_000_000.0,
        stages: LOOKS,
    },
    FactDef {
        key: "trades_h1",
        label: "its trades in the hour before the look",
        yes_no: None,
        source: Source::Look,
        unit: "",
        lo: 0.0,
        hi: 1_000_000_000.0,
        stages: LATER_LOOKS,
    },
    FactDef {
        key: "split_pct",
        label: "the share of the coin in look-alike wallets (10 or more holding the same amount)",
        yes_no: None,
        source: Source::Look,
        unit: "%",
        lo: 0.0,
        hi: 100.0,
        stages: LOOKS,
    },
    FactDef {
        key: "filled_by_few",
        label: "its pool was filled by few",
        yes_no: Some((
            "its pool was filled by few (10× its SOL on under 100 trades)",
            "its pool wasn't filled by few",
        )),
        source: Source::Look,
        unit: "",
        lo: 0.0,
        hi: 1.0,
        stages: FIRST,
    },
    FactDef {
        key: "check_passed",
        // Never "passed" (TM-53): what the rule's words say on a share card.
        label: "none of the brain's 15-minute checks failed",
        yes_no: Some((
            "none of the brain's 15-minute checks failed",
            "it failed the brain's 15-minute check",
        )),
        source: Source::Check,
        unit: "",
        lo: 0.0,
        hi: 1.0,
        stages: AFTER_CHECK,
    },
    FactDef {
        key: "verdict_passed",
        label: "none of the brain's first checks at graduation failed",
        yes_no: Some((
            "none of the brain's first checks at graduation failed",
            "it failed the brain's first checks at graduation",
        )),
        source: Source::Verdict,
        unit: "",
        lo: 0.0,
        hi: 1.0,
        stages: ALL,
    },
    FactDef {
        key: "mint_authority",
        label: "someone can still make more of the coin",
        yes_no: Some((
            "someone can still make more of the coin",
            "no one can make more of the coin",
        )),
        source: Source::Mint,
        unit: "",
        lo: 0.0,
        hi: 1.0,
        stages: ALL,
    },
    FactDef {
        key: "freeze_authority",
        label: "someone can freeze holders' coins",
        yes_no: Some((
            "someone can freeze holders' coins",
            "no one can freeze holders' coins",
        )),
        source: Source::Mint,
        unit: "",
        lo: 0.0,
        hi: 1.0,
        stages: ALL,
    },
    FactDef {
        key: "sell_blocked",
        label: "the coin can block or skim a sale",
        yes_no: Some((
            "the coin can block or skim a sale",
            "nothing in the coin can block a sale",
        )),
        source: Source::Mint,
        unit: "",
        lo: 0.0,
        hi: 1.0,
        stages: ALL,
    },
    FactDef {
        key: "creator_graduates",
        label: "the creator's earlier graduates the brain saw",
        yes_no: None,
        source: Source::Creator,
        unit: "",
        lo: 0.0,
        hi: 1_000_000.0,
        stages: ALL,
    },
    FactDef {
        key: "creator_dead_1h_pct",
        label: "the share of the creator's earlier graduates dead at their 1-hour look",
        yes_no: None,
        source: Source::Creator,
        unit: "%",
        lo: 0.0,
        hi: 100.0,
        stages: ALL,
    },
];

pub fn fact(key: &str) -> Option<&'static FactDef> {
    FACTS.iter().find(|f| f.key == key)
}

/// A comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Lt,
    Lte,
    Gt,
    Gte,
    Eq,
}

impl Op {
    pub fn name(self) -> &'static str {
        match self {
            Op::Lt => "lt",
            Op::Lte => "lte",
            Op::Gt => "gt",
            Op::Gte => "gte",
            Op::Eq => "eq",
        }
    }

    pub fn parse(s: &str) -> Option<Op> {
        match s.trim() {
            "lt" | "<" => Some(Op::Lt),
            "lte" | "<=" => Some(Op::Lte),
            "gt" | ">" => Some(Op::Gt),
            "gte" | ">=" => Some(Op::Gte),
            "eq" | "=" | "==" => Some(Op::Eq),
            _ => None,
        }
    }

    fn words(self) -> &'static str {
        match self {
            Op::Lt => "under",
            Op::Lte => "at most",
            Op::Gt => "over",
            Op::Gte => "at least",
            Op::Eq => "exactly",
        }
    }

    pub fn holds(self, a: f64, b: f64) -> bool {
        match self {
            Op::Lt => a < b,
            Op::Lte => a <= b,
            Op::Gt => a > b,
            Op::Gte => a >= b,
            Op::Eq => (a - b).abs() < 1e-9,
        }
    }
}

/// One condition: a fact compared with a value (a yes/no fact is 1 or 0).
#[derive(Clone, Debug, PartialEq)]
pub struct Cond {
    pub fact: &'static FactDef,
    pub op: Op,
    pub value: f64,
}

/// How a rule sells.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Exit {
    /// At this multiple of the price it bought at, or more.
    pub take: Option<f64>,
    /// At this fraction of it, or less.
    pub stop: Option<f64>,
    /// This many hours after buying, or later.
    pub hours: Option<f64>,
    /// When the pool is dead.
    pub dead: bool,
}

/// A typed, checked rule.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub at: Stage,
    pub when: Vec<Cond>,
    pub exit: Exit,
}

/// The ranges an exit may take.
pub const TAKE: (f64, f64) = (1.05, 1000.0);
pub const STOP: (f64, f64) = (0.01, 0.95);
pub const HOURS: (f64, f64) = (0.25, 168.0);

fn num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

fn in_range(what: &str, v: f64, (lo, hi): (f64, f64)) -> Result<f64, String> {
    if v >= lo && v <= hi {
        Ok(v)
    } else {
        Err(format!("{what} must be from {lo} to {hi}"))
    }
}

impl Rule {
    /// A rule from its JSON (`mb-lab-rule/1`), every part checked.
    pub fn from_json(v: &Value) -> Result<Rule, String> {
        if !v.is_object() {
            return Err("a rule is a JSON object".into());
        }
        if v.get("format").is_some_and(|f| f != FORMAT) {
            return Err(format!("format must be {FORMAT}"));
        }
        let at = v["enter"]["at"]
            .as_str()
            .and_then(Stage::parse)
            .ok_or("enter.at must be graduation, 15m, 1h or 6h")?;
        let list = match &v["enter"]["when"] {
            Value::Null => vec![],
            Value::Array(a) => a.clone(),
            _ => return Err("enter.when must be a list".into()),
        };
        let mut when = vec![];
        for c in &list {
            let key = c["fact"].as_str().unwrap_or("");
            let op = c["op"].as_str().unwrap_or("");
            let value = match &c["value"] {
                Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
                v => num(v),
            };
            when.push(cond(at, key, op, value, c["value"].is_boolean())?);
        }
        let x = &v["exit"];
        let opt = |k: &str, range: (f64, f64)| -> Result<Option<f64>, String> {
            match &x[k] {
                Value::Null => Ok(None),
                v => num(v)
                    .ok_or(format!("exit.{k} must be a number or null"))
                    .and_then(|n| in_range(&format!("exit.{k}"), n, range).map(Some)),
            }
        };
        let exit = Exit {
            take: opt("take", TAKE)?,
            stop: opt("stop", STOP)?,
            hours: opt("hours", HOURS)?,
            dead: match &x["dead"] {
                Value::Null => false,
                Value::Bool(b) => *b,
                _ => return Err("exit.dead must be true or false".into()),
            },
        };
        Rule::checked(at, when, exit)
    }

    fn checked(at: Stage, when: Vec<Cond>, exit: Exit) -> Result<Rule, String> {
        if when.len() > MAX_CONDITIONS {
            return Err(format!("at most {MAX_CONDITIONS} conditions"));
        }
        for (i, a) in when.iter().enumerate() {
            if when[..i]
                .iter()
                .any(|b| b.fact.key == a.fact.key && b.op == a.op)
            {
                return Err(format!("{} is compared the same way twice", a.fact.key));
            }
        }
        Ok(Rule { at, when, exit })
    }

    /// The rule from the model's form ([`model_schema`]): exits of 0 are
    /// none; each condition takes `yes` for a yes/no fact and `number`
    /// otherwise. Checked as [`Rule::from_json`] checks.
    pub fn from_model(v: &Value) -> Result<Rule, String> {
        let at = v["at"]
            .as_str()
            .and_then(Stage::parse)
            .ok_or("at must be graduation, 15m, 1h or 6h")?;
        let mut when = vec![];
        for c in v["when"].as_array().into_iter().flatten() {
            let key = c["fact"].as_str().unwrap_or("");
            let def = fact(key).ok_or(format!("{key:?} isn't a fact the brain records"))?;
            let value = if def.is_bool() {
                c["yes"].as_bool().map(|b| if b { 1.0 } else { 0.0 })
            } else {
                num(&c["number"])
            };
            when.push(cond(
                at,
                key,
                c["op"].as_str().unwrap_or(""),
                value,
                def.is_bool(),
            )?);
        }
        let zero_none = |k: &str, range: (f64, f64)| -> Result<Option<f64>, String> {
            match num(&v[k]) {
                None => Ok(None),
                Some(0.0) => Ok(None),
                Some(n) => in_range(k, n, range).map(Some),
            }
        };
        let exit = Exit {
            take: zero_none("take", TAKE)?,
            stop: zero_none("stop", STOP)?,
            hours: zero_none("hours", HOURS)?,
            dead: v["dead"].as_bool().unwrap_or(false),
        };
        Rule::checked(at, when, exit)
    }

    /// The rule as JSON (`mb-lab-rule/1`).
    pub fn to_json(&self) -> Value {
        json!({
            "format": FORMAT,
            "enter": {
                "at": self.at.name(),
                "when": self.when.iter().map(|c| json!({
                    "fact": c.fact.key,
                    "op": c.op.name(),
                    "value": if c.fact.is_bool() { json!(c.value >= 0.5) } else { json!(c.value) },
                })).collect::<Vec<_>>(),
            },
            "exit": {
                "take": self.exit.take,
                "stop": self.exit.stop,
                "hours": self.exit.hours,
                "dead": self.exit.dead,
            },
        })
    }

    /// Which sources the rule reads (what the loader must fetch).
    pub fn reads(&self, s: Source) -> bool {
        self.when.iter().any(|c| c.fact.source == s)
    }

    /// The rule in words, built from the rule alone (what the holder
    /// confirms and what a share shows).
    pub fn words(&self) -> String {
        let buy = if self.when.is_empty() {
            format!("Buy every graduate {} (no conditions).", self.at.words())
        } else {
            let conds: Vec<String> = self.when.iter().map(cond_words).collect();
            format!(
                "Buy a graduate {} when {}.",
                self.at.words(),
                join_and(&conds)
            )
        };
        let mut sells = vec![];
        if let Some(t) = self.exit.take {
            sells.push(format!(
                "its price reaches {} the price it was bought at",
                times(t)
            ));
        }
        if let Some(s) = self.exit.stop {
            sells.push(format!(
                "its price falls to {} the price it was bought at",
                times(s)
            ));
        }
        if let Some(h) = self.exit.hours {
            sells.push(format!("{} have passed since buying", hours_words(h)));
        }
        if self.exit.dead {
            sells.push(format!(
                "its pool is dead (under {DEAD_PCT:.0}% of the SOL it graduated with)"
            ));
        }
        let sell = if sells.is_empty() {
            "No exit was given: each trade ends at the brain's last look at the coin.".to_string()
        } else {
            format!(
                "Sell at the first moment the brain sees that {}. If none happens, the trade ends at the brain's last look at the coin.",
                join_or(&sells)
            )
        };
        format!("{buy} {sell}")
    }
}

fn cond(
    at: Stage,
    key: &str,
    op: &str,
    value: Option<f64>,
    given_bool: bool,
) -> Result<Cond, String> {
    let def = fact(key).ok_or(format!("{key:?} isn't a fact the brain records"))?;
    if !def.stages.contains(&at) {
        return Err(format!(
            "{} can't be read {}",
            def.key,
            match at {
                Stage::Graduation => "at graduation",
                _ => "at that look",
            }
        ));
    }
    let op = Op::parse(op).ok_or(format!("{key}: op must be lt, lte, gt, gte or eq"))?;
    let value = value.ok_or(format!("{key}: a value is needed"))?;
    if def.is_bool() {
        if op != Op::Eq {
            return Err(format!("{key} is yes or no: compare it with eq"));
        }
        if !(value == 0.0 || value == 1.0) {
            return Err(format!("{key} is yes or no"));
        }
    } else {
        if given_bool {
            return Err(format!("{key} is a number"));
        }
        in_range(key, value, (def.lo, def.hi))?;
    }
    Ok(Cond {
        fact: def,
        op,
        value,
    })
}

/// 2 → "2×", 0.5 → "half", 1.25 → "1.25×".
pub fn times(v: f64) -> String {
    if (v - 0.5).abs() < 1e-9 {
        return "half".into();
    }
    format!("{}×", trim(v, 2))
}

/// 6 → "6 hours", 1 → "1 hour", 0.5 → "30 minutes", 1.5 → "1.5 hours".
pub fn hours_words(h: f64) -> String {
    if h < 1.0 {
        let m = (h * 60.0).round() as i64;
        return format!("{m} minute{}", if m == 1 { "" } else { "s" });
    }
    if (h - 1.0).abs() < 1e-9 {
        return "1 hour".into();
    }
    format!("{} hours", trim(h, 2))
}

/// A number with at most `d` decimals, trailing zeros dropped.
pub fn trim(v: f64, d: usize) -> String {
    let s = format!("{v:.d$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

fn value_words(def: &FactDef, v: f64) -> String {
    match def.unit {
        "%" => format!("{}%", trim(v, 1)),
        "SOL" => format!("{} SOL", mind::sol_words(v)),
        _ => mind::thousands(v),
    }
}

/// A condition in words.
pub fn cond_words(c: &Cond) -> String {
    match c.fact.yes_no {
        Some((yes, no)) => (if c.value >= 0.5 { yes } else { no }).to_string(),
        None => format!(
            "{} is {} {}",
            c.fact.label,
            c.op.words(),
            value_words(c.fact, c.value)
        ),
    }
}

fn join_with(parts: &[String], word: &str) -> String {
    match parts.len() {
        0 => String::new(),
        1 => parts[0].clone(),
        n => format!("{} {word} {}", parts[..n - 1].join(", "), parts[n - 1]),
    }
}

fn join_and(parts: &[String]) -> String {
    join_with(parts, "and")
}

fn join_or(parts: &[String]) -> String {
    join_with(parts, "or")
}

/// The JSON form the model fills (structured output): nothing nullable,
/// exits of 0 meaning none, facts and operators from fixed lists.
pub fn model_schema() -> Value {
    let facts: Vec<&str> = FACTS.iter().map(|f| f.key).collect();
    json!({
        "type": "object",
        "properties": {
            "readable": {"type": "boolean"},
            "why_not": {"type": "string", "enum": WHY_NOT.iter().map(|w| w.0).collect::<Vec<_>>()},
            "missing": {"type": "string"},
            "at": {"type": "string", "enum": ["graduation", "15m", "1h", "6h"]},
            "when": {"type": "array", "items": {
                "type": "object",
                "properties": {
                    "fact": {"type": "string", "enum": facts},
                    "op": {"type": "string", "enum": ["lt", "lte", "gt", "gte", "eq"]},
                    "number": {"type": "number"},
                    "yes": {"type": "boolean"},
                },
                "required": ["fact", "op", "number", "yes"],
                "additionalProperties": false,
            }},
            "take": {"type": "number"},
            "stop": {"type": "number"},
            "hours": {"type": "number"},
            "dead": {"type": "boolean"},
            "notes": {"type": "array", "items": {"type": "string"}},
        },
        "required": ["readable", "why_not", "missing", "at", "when", "take", "stop", "hours", "dead", "notes"],
        "additionalProperties": false,
    })
}

/// Why a rule couldn't be read: the model's code and the holder's words.
pub const WHY_NOT: &[(&str, &str)] = &[
    ("none", ""),
    (
        "needs_data",
        "The brain doesn't record what this rule needs, so it can't test it.",
    ),
    (
        "not_a_rule",
        "That doesn't read as a rule for when to buy and sell. Try: \"buy graduates none of whose 15-minute checks failed, sell at 2× or after 6 hours\".",
    ),
    (
        "advice",
        "The lab tests rules on the brain's records; it doesn't pick coins or say what to do.",
    ),
    (
        "unclear",
        "The brain couldn't tell exactly when to buy or sell from that. Say when to buy (as it graduates, or at 15 minutes, 1 hour or 6 hours) and when to sell.",
    ),
];

/// The holder's words for a `why_not` code.
pub fn why_not_words(code: &str) -> &'static str {
    WHY_NOT
        .iter()
        .find(|w| w.0 == code && w.0 != "none")
        .map_or(WHY_NOT[4].1, |w| w.1)
}

/// The facts as the page and the model's instructions list them.
pub fn facts_json() -> Value {
    Value::Array(
        FACTS
            .iter()
            .map(|f| {
                json!({
                    "key": f.key,
                    "label": f.yes_no.map_or(f.label, |y| y.0),
                    "yes_no": f.is_bool(),
                    "unit": f.unit,
                    "stages": f.stages.iter().map(|s| s.name()).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule() -> Value {
        json!({"format": FORMAT,
               "enter": {"at": "15m", "when": [
                   {"fact": "check_passed", "op": "eq", "value": true},
                   {"fact": "top1_pct", "op": "lt", "value": 20}]},
               "exit": {"take": 2, "stop": null, "hours": 6, "dead": true}})
    }

    #[test]
    fn a_rule_reads_back_as_itself_and_in_words() {
        let r = Rule::from_json(&rule()).unwrap();
        assert_eq!(r.at, Stage::M15);
        assert_eq!(r.when.len(), 2);
        assert_eq!(Rule::from_json(&r.to_json()).unwrap(), r);
        assert_eq!(
            r.words(),
            "Buy a graduate at the brain's look 15 minutes after it graduates when none of the brain's 15-minute checks failed and the largest holder's share (the pool left out) is under 20%. \
Sell at the first moment the brain sees that its price reaches 2× the price it was bought at, 6 hours have passed since buying or its pool is dead (under 10% of the SOL it graduated with). \
If none happens, the trade ends at the brain's last look at the coin."
        );
        let none = Rule::from_json(&json!({"enter": {"at": "graduation"}, "exit": {}})).unwrap();
        assert_eq!(
            none.words(),
            "Buy every graduate as it graduates (no conditions). No exit was given: each trade ends at the brain's last look at the coin."
        );
        let stop = Rule::from_json(
            &json!({"enter": {"at": "1h", "when": [{"fact": "mint_authority", "op": "eq", "value": false}]},
                    "exit": {"stop": 0.5, "hours": 0.5}}),
        )
        .unwrap();
        assert!(stop.words().contains("no one can make more of the coin"));
        assert!(stop.words().contains("falls to half the price"));
        assert!(stop.words().contains("30 minutes have passed"));
    }

    #[test]
    fn a_rule_is_refused_unless_every_part_fits() {
        let bad = |v: Value, why: &str| {
            let e = Rule::from_json(&v).unwrap_err();
            assert!(e.contains(why), "{e} !~ {why}");
        };
        let mut v = rule();
        v["enter"]["at"] = json!("2h");
        bad(v, "enter.at");
        let mut v = rule();
        v["enter"]["when"][0]["fact"] = json!("tweets");
        bad(v, "isn't a fact the brain records");
        // The check is made 15 minutes in: it can't be read at graduation.
        let mut v = rule();
        v["enter"]["at"] = json!("graduation");
        bad(v, "check_passed can't be read at graduation");
        let mut v = rule();
        v["enter"]["when"][1]["value"] = json!(250);
        bad(v, "top1_pct must be from 0 to 100");
        let mut v = rule();
        v["enter"]["when"][0]["op"] = json!("lt");
        bad(v, "compare it with eq");
        let mut v = rule();
        v["enter"]["when"][1]["value"] = json!(true);
        bad(v, "top1_pct is a number");
        let mut v = rule();
        v["exit"]["take"] = json!(1.0);
        bad(v, "exit.take must be from 1.05");
        let mut v = rule();
        v["exit"]["stop"] = json!(2);
        bad(v, "exit.stop");
        let mut v = rule();
        v["exit"]["hours"] = json!(1000);
        bad(v, "exit.hours");
        let mut v = rule();
        v["enter"]["when"] = json!([{"fact": "top1_pct", "op": "lt", "value": 20}, {"fact": "top1_pct", "op": "lt", "value": 30}]);
        bad(v, "compared the same way twice");
        let mut v = rule();
        let many: Vec<Value> = (0..9)
            .map(|i| {
                let op = if i < 5 { "lt" } else { "gt" };
                json!({"fact": FACTS[i % 5].key, "op": op, "value": 1})
            })
            .collect();
        v["enter"]["when"] = json!(many);
        bad(v, "at most 8 conditions");
        bad(json!([]), "a JSON object");
        bad(json!({"format": "x"}), "format must be");
    }

    #[test]
    fn the_models_form_becomes_the_same_rule() {
        let form = json!({"readable": true, "why_not": "none", "missing": "", "at": "15m",
            "when": [{"fact": "check_passed", "op": "eq", "number": 0, "yes": true},
                     {"fact": "top1_pct", "op": "lt", "number": 20, "yes": false}],
            "take": 2, "stop": 0, "hours": 6, "dead": true, "notes": []});
        assert_eq!(
            Rule::from_model(&form).unwrap(),
            Rule::from_json(&rule()).unwrap()
        );
        let mut f = form.clone();
        f["when"][0]["fact"] = json!("sentiment");
        assert!(Rule::from_model(&f).is_err());
        let mut f = form.clone();
        f["take"] = json!(0.5);
        assert!(Rule::from_model(&f).unwrap_err().contains("take"));
        // The schema lists every fact, and nothing in it is nullable.
        let s = model_schema();
        assert_eq!(
            s["properties"]["when"]["items"]["properties"]["fact"]["enum"]
                .as_array()
                .unwrap()
                .len(),
            FACTS.len()
        );
        assert!(!s.to_string().contains("null"));
    }

    #[test]
    fn every_fact_names_its_stages_and_range() {
        for f in FACTS {
            assert!(!f.stages.is_empty(), "{}", f.key);
            assert!(f.lo < f.hi, "{}", f.key);
            if f.is_bool() {
                assert_eq!((f.lo, f.hi), (0.0, 1.0), "{}", f.key);
            }
        }
        assert_eq!(why_not_words("needs_data"), WHY_NOT[1].1);
        assert_eq!(why_not_words("none"), WHY_NOT[4].1);
        assert_eq!(times(0.5), "half");
        assert_eq!(times(1.25), "1.25×");
        assert_eq!(hours_words(1.0), "1 hour");
        assert_eq!(hours_words(36.0), "36 hours");
    }
}
