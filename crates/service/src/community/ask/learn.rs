//! What the brain learns from holders' asks.
//!
//! - Every lookup an ask makes, seeded ones too, is recorded with what came
//!   of it (`found`, `empty`, `too_little`, `refused`, `error`) and the coin
//!   it was about ([`record`]).
//! - The owner's insights ([`insights`]: `GET /api/community/ask/insights`,
//!   `mb ask insights`) group the last days' asks in code only: by the
//!   lookups used and their outcomes, and by fixed keyword lists. No model
//!   reads holders' questions for them. Questions shown as examples are
//!   cleaned ([`example`]: control and invisible characters out, `<` `>`
//!   defused, addresses shortened, a leading `=` `+` `-` `@` made inert,
//!   at most 120 characters); no wallet appears anywhere in them, only
//!   counts of wallets (a coin address the brain doesn't know as a coin,
//!   which could be a wallet, is shortened too).

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Utc};
use mb_store::community_ask::{self as store, InsightTurn, LookupRow, NewLookup};
use serde_json::{Value, json};

/// The outcomes a lookup can have.
pub const OUTCOMES: &[&str] = &["found", "empty", "too_little", "refused", "error"];
/// The topics a question is grouped under (in this order on a tie).
pub const TOPICS: &[&str] = &[
    "prices",
    "graduates",
    "checks",
    "research",
    "vote",
    "system1",
    "brain",
    "other",
];
/// The gaps the insights count.
pub const GAPS: &[&str] = &["no_data", "too_little", "no_lookup", "refused", "held"];
/// The longest example shown.
pub const EXAMPLE_CHARS: usize = 120;
/// Examples per topic or gap.
pub const EXAMPLES: usize = 5;
/// The most days the insights cover.
pub const MAX_DAYS: i64 = 90;
/// The most turns one insights read looks at.
const MAX_TURNS: i64 = 20_000;

/// Records a lookup: one row per coin it was about (or one without a coin).
pub async fn record(
    pg: &sqlx::PgPool,
    turn: i64,
    at: DateTime<Utc>,
    tool: &str,
    coins: &[String],
    outcome: &str,
    detail: Option<&str>,
) {
    let tool = super::clean(tool, 40);
    let detail = detail.map(|d| super::clean(d, 300));
    let none = [None];
    let coins: Vec<Option<&str>> = if coins.is_empty() {
        none.to_vec()
    } else {
        coins.iter().take(4).map(|c| Some(c.as_str())).collect()
    };
    for coin in coins {
        let coin = coin.filter(|c| crate::community::is_address(c));
        if let Err(e) = store::add_lookup(
            pg,
            &NewLookup {
                turn,
                at,
                tool: &tool,
                coin,
                outcome,
                detail: detail.as_deref(),
            },
        )
        .await
        {
            tracing::warn!(error = %e, "ask: recording a lookup failed");
        }
    }
}

/// The coins a lookup's input names (pool or mint addresses), for a lookup
/// that didn't run.
pub fn coins_in(input: &Value) -> Vec<String> {
    let mut v: Vec<String> = ["pool", "mint", "query", "token"]
        .iter()
        .filter_map(|k| input[*k].as_str())
        .map(str::trim)
        .filter(|s| crate::community::is_address(s))
        .map(String::from)
        .collect();
    for c in input["coins"].as_array().into_iter().flatten() {
        if let Some(s) = c
            .as_str()
            .map(str::trim)
            .filter(|s| crate::community::is_address(s))
        {
            v.push(s.to_string());
        }
    }
    v.truncate(4);
    v
}

/// The lookups that point at a topic.
fn tool_topic(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "sol_price" | "price_history" | "token_price" | "compare_prices" | "trade_flow" => "prices",
        "today" | "coin" => "graduates",
        "check_coin" => "checks",
        "research" | "research_question" => "research",
        "vote" => "vote",
        "capabilities" => "brain",
        _ => return None,
    })
}

/// The fixed keyword lists, matched on the question's words (lower case).
const KEYWORDS: &[(&str, &[&str])] = &[
    (
        "prices",
        &[
            "price",
            "chart",
            "candle",
            "usd",
            "dollar",
            "market cap",
            "mcap",
            "market value",
            "worth",
            "pump",
            "dump",
            "gain",
            "lost",
            "loss",
            "volume",
            "trend",
            "ath",
            "moved",
            "rise",
            "rising",
            "fell",
            "fall",
            "compare",
            "buys",
            "sells",
        ],
    ),
    (
        "graduates",
        &[
            "graduat", "pump.fun", "pumpfun", "launch", "new coin", "today", "kept", "survive",
            "survival", "pool",
        ],
    ),
    (
        "checks",
        &[
            "check",
            "rug",
            "safe",
            "scam",
            "honeypot",
            "ruled out",
            "mint authority",
            "freeze",
            "holder",
            "concentrat",
            "risk",
            "liquidity",
        ],
    ),
    (
        "research",
        &[
            "research", "memo", "finding", "study", "write-up", "writeup", "why do", "why does",
        ],
    ),
    (
        "vote",
        &["vote", "ballot", "quorum", "stake", "staking", "round"],
    ),
    (
        "system1",
        &[
            "system 1",
            "system one",
            "system1",
            "paper",
            "trade",
            "trading",
            "position",
            "hot shell",
            "watching",
        ],
    ),
    (
        "brain",
        &[
            "brain",
            "what can you",
            "how do you",
            "how does",
            "system 2",
            "shell",
            "capabilit",
            "how fresh",
            "what data",
        ],
    ),
];

/// A question's topic: twice each lookup that points at one, plus each
/// keyword found; the highest wins, ties in [`TOPICS`] order; nothing:
/// `other`.
pub fn topic(question: &str, tools: &[&str]) -> &'static str {
    let q = format!(" {} ", question.to_lowercase());
    let mut score: BTreeMap<usize, i64> = BTreeMap::new();
    for t in tools {
        if let Some(tp) = tool_topic(t)
            && let Some(i) = TOPICS.iter().position(|x| *x == tp)
        {
            *score.entry(i).or_default() += 2;
        }
    }
    for (tp, words) in KEYWORDS {
        let i = TOPICS.iter().position(|x| x == tp).unwrap_or(0);
        for w in *words {
            if q.contains(w) {
                *score.entry(i).or_default() += 1;
            }
        }
    }
    let best = score
        .iter()
        .filter(|(_, s)| **s > 0)
        .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)));
    best.map(|(i, _)| TOPICS[*i]).unwrap_or("other")
}

/// Words in an answer that say a lookup for it is missing.
const NO_LOOKUP: &[&str] = &[
    "can't look that up",
    "cannot look that up",
    "can't look up",
    "don't have a lookup",
    "no lookup for",
    "can't answer that",
];

/// The gaps one turn shows, given its lookups' outcomes.
pub fn gaps(t: &InsightTurn, outcomes: &[&str], tools: &[&str]) -> Vec<&'static str> {
    let mut g = vec![];
    if outcomes.contains(&"empty") {
        g.push("no_data");
    }
    if outcomes.contains(&"too_little") {
        g.push("too_little");
    }
    let answer = t.answer.as_deref().unwrap_or("").to_lowercase();
    if tools.contains(&"research_question")
        || t.suggest_ballot.is_some()
        || NO_LOOKUP.iter().any(|p| answer.contains(p))
    {
        g.push("no_lookup");
    }
    if outcomes.contains(&"refused") {
        g.push("refused");
    }
    if t.state == "held" {
        g.push("held");
    }
    g
}

/// A Solana address shortened: `5EiW…W1kw`.
pub fn short(a: &str) -> String {
    let n = a.chars().count();
    if n <= 10 {
        return a.to_string();
    }
    let head: String = a.chars().take(4).collect();
    let tail: String = a.chars().skip(n - 4).collect();
    format!("{head}…{tail}")
}

/// A question as an example: cleaned, every address in it shortened (a
/// wallet never appears whole), cut to [`EXAMPLE_CHARS`], and never read as
/// a spreadsheet formula (a leading `=`, `+`, `-` or `@` gets a `'`).
pub fn example(q: &str) -> String {
    let c = super::clean(q, 4 * super::MAX_CHARS);
    let mut out = String::with_capacity(c.len());
    let mut word = String::new();
    let flush = |w: &mut String, out: &mut String| {
        if (32..=44).contains(&w.len()) && crate::community::is_address(w) {
            out.push_str(&short(w));
        } else {
            out.push_str(w);
        }
        w.clear();
    };
    for ch in c.chars() {
        if ch.is_ascii_alphanumeric() {
            word.push(ch);
        } else {
            flush(&mut word, &mut out);
            out.push(ch);
        }
    }
    flush(&mut word, &mut out);
    let out = super::clean(&out, EXAMPLE_CHARS);
    defuse(&out)
}

/// A cell that a spreadsheet would read as a formula, made inert.
pub fn defuse(s: &str) -> String {
    if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    }
}

/// The owner's insights over the last `days` (1 to [`MAX_DAYS`]).
pub async fn insights(pg: &sqlx::PgPool, days: i64, now: DateTime<Utc>) -> anyhow::Result<Value> {
    let days = days.clamp(1, MAX_DAYS);
    let since = now - chrono::Duration::days(days);
    let (asks, wallets, cost) = store::ledger_since(pg, since).await?;
    let turns = store::turns_since(pg, since, MAX_TURNS).await?;
    let lookups = store::lookups_since(pg, since).await?;
    let acquisitions = store::acquisitions_since(pg, since, 50).await?;
    let mut by_turn: HashMap<i64, Vec<&LookupRow>> = HashMap::new();
    for l in &lookups {
        by_turn.entry(l.turn).or_default().push(l);
    }

    // By lookup: how often each ran and what came of it.
    let mut by_tool: BTreeMap<&str, BTreeMap<&str, i64>> = BTreeMap::new();
    for l in &lookups {
        let e = by_tool
            .entry(l.tool.as_str())
            .or_insert_with(|| OUTCOMES.iter().map(|o| (*o, 0)).collect());
        if let Some(n) = e.get_mut(l.outcome.as_str()) {
            *n += 1;
        }
    }
    let mut by_lookup: Vec<Value> = by_tool
        .into_iter()
        .map(|(tool, o)| {
            let n: i64 = o.values().sum();
            json!({"tool": tool, "n": n, "outcomes": o})
        })
        .collect();
    by_lookup.sort_by(|a, b| {
        b["n"]
            .as_i64()
            .cmp(&a["n"].as_i64())
            .then(a["tool"].as_str().cmp(&b["tool"].as_str()))
    });

    // Topics and gaps, turn by turn (newest first, so examples are recent).
    let mut topic_n: HashMap<&str, (i64, Vec<String>)> = HashMap::new();
    let mut gap_n: HashMap<&str, (i64, Vec<String>)> = HashMap::new();
    let (mut answered, mut held, mut failed) = (0, 0, 0);
    for t in &turns {
        match t.state.as_str() {
            "done" => answered += 1,
            "held" => held += 1,
            "failed" => failed += 1,
            _ => {}
        }
        let ls = by_turn.get(&t.id).map(Vec::as_slice).unwrap_or_default();
        let tools: Vec<&str> = ls.iter().map(|l| l.tool.as_str()).collect();
        let outcomes: Vec<&str> = ls.iter().map(|l| l.outcome.as_str()).collect();
        let ex = example(&t.question);
        let tp = topic(&t.question, &tools);
        let e = topic_n.entry(tp).or_default();
        e.0 += 1;
        if e.1.len() < EXAMPLES && !ex.is_empty() && !e.1.contains(&ex) {
            e.1.push(ex.clone());
        }
        for g in gaps(t, &outcomes, &tools) {
            let e = gap_n.entry(g).or_default();
            e.0 += 1;
            if e.1.len() < EXAMPLES && !ex.is_empty() && !e.1.contains(&ex) {
                e.1.push(ex.clone());
            }
        }
    }
    let topics: Vec<Value> = TOPICS
        .iter()
        .filter_map(|tp| {
            topic_n
                .get(tp)
                .map(|(n, ex)| json!({"topic": tp, "n": n, "examples": ex}))
        })
        .collect();
    let gaps: Vec<Value> = GAPS
        .iter()
        .filter_map(|g| {
            gap_n
                .get(g)
                .map(|(n, ex)| json!({"kind": g, "n": n, "examples": ex}))
        })
        .collect();

    // Coins asked about that the brain had nothing or too little on.
    let mut coin_turns: HashMap<&str, HashSet<i64>> = HashMap::new();
    for l in lookups
        .iter()
        .filter(|l| matches!(l.outcome.as_str(), "empty" | "too_little"))
    {
        if let Some(c) = l.coin.as_deref() {
            coin_turns.entry(c).or_default().insert(l.turn);
        }
    }
    let mut coins: Vec<(&str, usize)> = coin_turns.iter().map(|(c, t)| (*c, t.len())).collect();
    coins.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    coins.truncate(20);
    let names: Vec<String> = coins
        .iter()
        .map(|c| c.0.to_string())
        .chain(acquisitions.iter().map(|a| a.coin.clone()))
        .collect();
    let symbols = store::symbols_of(pg, &names).await?;
    // An address the brain doesn't know as a coin may be a wallet: shortened.
    let known = store::known_coins(pg, &names).await?;
    let coin = |c: &str| -> String {
        if known.contains(c) {
            c.to_string()
        } else {
            short(c)
        }
    };
    let sym = |c: &str, own: Option<&str>| -> Value {
        own.map(String::from)
            .or_else(|| symbols.get(c).cloned())
            .map(|s| json!(defuse(&super::clean(&s, 20))))
            .unwrap_or(Value::Null)
    };
    let coins_without_data: Vec<Value> = coins
        .iter()
        .map(|(c, n)| json!({"coin": coin(c), "symbol": sym(c, None), "n": n}))
        .collect();
    let acquisitions: Vec<Value> = acquisitions
        .iter()
        .map(|a| {
            json!({"coin": coin(&a.coin), "symbol": sym(&a.coin, a.symbol.as_deref()), "state": a.state,
                   "requested_at": a.requested_at.timestamp_millis(),
                   "ready_at": a.ready_at.map(|t| t.timestamp_millis())})
        })
        .collect();
    Ok(json!({
        "format": "mb-ask-insights/1",
        "days": days,
        "since": since.timestamp_millis(),
        "asks": asks,
        "wallets": wallets,
        "answered": answered,
        "held": held,
        "failed": failed,
        "cost_usd": (cost * 10_000.0).round() / 10_000.0,
        "by_lookup": by_lookup,
        "topics": topics,
        "gaps": gaps,
        "coins_without_data": coins_without_data,
        "acquisitions": acquisitions,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topics_come_from_lookups_and_fixed_words() {
        assert_eq!(
            topic("How has $RISE's price moved?", &["price_history"]),
            "prices"
        );
        assert_eq!(
            topic("Which of today's graduates kept the most?", &["today"]),
            "graduates"
        );
        assert_eq!(topic("Is this a rug? check it", &[]), "checks");
        assert_eq!(topic("What's on the ballot?", &["vote"]), "vote");
        assert_eq!(topic("What can you answer?", &["capabilities"]), "brain");
        assert_eq!(topic("hello there", &[]), "other");
        // A lookup outweighs a stray word.
        assert_eq!(topic("check the price", &["check_coin"]), "checks");
    }

    #[test]
    fn examples_are_clean_short_and_never_formulas() {
        let w = bs58::encode([7u8; 32]).into_string();
        assert_eq!(
            example(&format!(
                "=HYPERLINK(\"x\") <script>alert(1)</script>\u{200B} my wallet {w}"
            )),
            format!(
                "'=HYPERLINK(\"x\") ‹script›alert(1)‹/script› my wallet {}",
                short(&w)
            )
        );
        assert!(short(&w).contains('…') && short(&w).chars().count() == 9);
        assert_eq!(example("@SUM(A1)"), "'@SUM(A1)");
        assert_eq!(example("-1+1"), "'-1+1");
        assert!(example(&"word ".repeat(100)).chars().count() <= EXAMPLE_CHARS + 1);
        // An address cut by the length limit is shortened first, never leaked half.
        let long = format!("{} {w}", "x".repeat(100));
        assert!(!example(&long).contains(&w[..20]));
    }

    #[test]
    fn gaps_follow_outcomes_and_states() {
        let t = InsightTurn {
            id: 1,
            at: Utc::now(),
            question: "q".into(),
            state: "held".into(),
            answer: Some("I can't look that up yet.".into()),
            suggest_ballot: None,
        };
        assert_eq!(
            gaps(&t, &["empty", "refused"], &["coin"]),
            vec!["no_data", "no_lookup", "refused", "held"]
        );
        let t = InsightTurn {
            state: "done".into(),
            answer: None,
            ..t
        };
        assert_eq!(
            gaps(&t, &["too_little"], &["research_question"]),
            vec!["too_little", "no_lookup"]
        );
    }
}
