//! A strategy-lab run as a share card (decision E: private until its owner
//! shares it). The snapshot is a share like an answer's (`mb-share/1`, kind
//! `lab`), so `/s/<id>`, its picture, the sharer's list and the owner's
//! take-down all work as for answers. What it holds, all built in code: the
//! rule in words (from the typed rule, never the holder's own words), the
//! window and the results with their sample, and a chart of the trades'
//! outcomes. Never the wallet, never a coin's name.
//!
//! The site's own voice on X and Telegram unfurls (threat model TM-72): the
//! card's line, which the picture and the page's description show, starts
//! with "Paper · N closed trades · D days"; below [`MIN_SAMPLE`] closed
//! trades there is no big number, only the counts and "a small sample"; a
//! rule that buys as a coin graduates says it bought at the opening price
//! (the pool's reserves at graduation, before the first buyers moved it),
//! which reads better than a real buy then could.

use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use super::replay::MIN_SAMPLE;
use super::rule;

/// The card's top line.
pub const KICKER: &str = "Matrioshka · Strategy lab (paper)";
/// The page's title after the rule.
pub const TITLE: &str = "Strategy lab, on paper";
/// The rule's words in the card's question line, at most.
const RULE_MAX: usize = 280;

/// "71.2", "0.05", "3".
fn sol(v: f64) -> String {
    rule::trim(v, if v.abs() >= 100.0 { 1 } else { 2 })
}

/// How many trades came back in each band of SOL (for one SOL put in).
pub fn outcome_chart(trades: &[Value]) -> Option<Value> {
    const BANDS: [(&str, f64, f64); 5] = [
        ("under 0.1", f64::NEG_INFINITY, 0.1),
        ("0.1 to 0.5", 0.1, 0.5),
        ("0.5 to 1", 0.5, 1.0),
        ("1 to 2", 1.0, 2.0),
        ("2 or more", 2.0, f64::INFINITY),
    ];
    let backs: Vec<f64> = trades
        .iter()
        .filter_map(|t| t["sol_back"].as_f64())
        .collect();
    if backs.is_empty() {
        return None;
    }
    let data: Vec<Value> = BANDS
        .iter()
        .map(|(label, lo, hi)| {
            json!({"back": label, "trades": backs.iter().filter(|b| **b >= *lo && **b < *hi).count()})
        })
        .collect();
    Some(json!({
        "type": "bar",
        "title": "SOL back per paper trade of 1 SOL",
        "xKey": "back",
        "series": [{"key": "trades", "label": "Trades"}],
        "data": data,
        "unit": "count",
        "at": null,
    }))
}

/// Whether the rule buys as a coin graduates (at the pool's opening
/// reserves, before the first buyers moved its price).
pub fn at_opening_price(result: &Value) -> bool {
    result["rule"]["enter"]["at"] == "graduation"
}

/// "Paper · 25 closed trades · 7 days" (the sample, always first on the
/// card and in the page's title).
pub fn sample_words(result: &Value) -> String {
    format!("Paper · {}", sample_count(result))
}

/// "25 closed trades · 7 days".
pub fn sample_count(result: &Value) -> String {
    let closed = result["summary"]["closed"].as_u64().unwrap_or(0);
    let days = result["window"]["days"].as_u64();
    let mut s = format!(
        "{closed} closed {}",
        if closed == 1 { "trade" } else { "trades" }
    );
    if let Some(d) = days {
        s.push_str(&format!(" · {d} {}", if d == 1 { "day" } else { "days" }));
    }
    s
}

/// The results in words: (headline number, headline line, the answer).
pub fn words(rule_words: &str, result: &Value) -> (Option<String>, String, String) {
    let s = &result["summary"];
    let n = |k: &str| s[k].as_u64().unwrap_or(0);
    let f = |k: &str| s[k].as_f64();
    let (closed, ahead, trades, considered) =
        (n("closed"), n("ahead"), n("trades"), n("considered"));
    let window = result["window"]["words"].as_str().unwrap_or("the window");
    let small = (closed as usize) < MIN_SAMPLE;
    let opening = at_opening_price(result);
    let mut head = sample_words(result);
    if closed > 0 && small {
        head.push_str(" · a small sample");
    }
    if opening {
        head.push_str(" · bought at the opening price");
    }
    let line = if closed == 0 {
        format!(
            "{head}: the rule bought {trades} of {considered} graduates in {window}, and none closed."
        )
    } else {
        format!(
            "{head}: {ahead} of {closed} came back with more than the 1 SOL each put in, {} SOL back for {closed} in.",
            sol(f("sol_back").unwrap_or(0.0))
        )
    };
    let mut out = vec![
        format!("**The rule:** {rule_words}"),
        format!(
            "Replayed over the {considered} coins that graduated in {window}, each decision made only from what the brain had recorded by then: {trades} paper trades, {closed} closed, {} still open.",
            n("open")
        ),
    ];
    if closed > 0 {
        let rate = match f("hit_rate") {
            Some(r) => format!(" ({}%)", rule::trim(r, 1)),
            None => String::new(),
        };
        out.push(format!(
            "- {ahead} of {closed} came back with more than they put in{rate}."
        ));
        out.push(format!(
            "- One SOL a trade: {closed} SOL in, {} SOL back on paper.",
            sol(f("sol_back").unwrap_or(0.0))
        ));
        if let (Some(m), Some(w), Some(b)) = (f("median"), f("worst"), f("best")) {
            out.push(format!(
                "- The middle trade came back with {} SOL; the worst {}, the best {}.",
                sol(m),
                sol(w),
                sol(b)
            ));
        }
    }
    if s["small_sample"] == true || small {
        out.push(format!(
            "A small sample: with fewer than {MIN_SAMPLE} closed trades, luck explains a lot, so no rates are given."
        ));
    }
    if opening {
        out.push("Bought at the opening price: each buy used the pool's reserves at graduation, before the first buyers moved its price, so a real buy then would most likely have paid more.".into());
    }
    out.push("Paper only: no real trades. Bought and sold at the prices the brain read, with PumpSwap's 0.30% fee and each trade's own price move. Not advice.".into());
    // No big number from a small sample (TM-72).
    let number = (!small).then(|| format!("{ahead} of {closed}"));
    (number, line, out.join("\n"))
}

/// The share's snapshot of a run.
pub fn snapshot(rule_words: &str, result: &Value, run_at: DateTime<Utc>) -> Value {
    let (number, line, answer) = words(rule_words, result);
    let question = crate::community::ask::clean(rule_words, RULE_MAX);
    let trades: Vec<Value> = result["trades"].as_array().cloned().unwrap_or_default();
    let charts: Vec<Value> = outcome_chart(&trades).into_iter().collect();
    json!({
        "format": crate::community::social::share::FORMAT,
        "kind": "lab",
        "asked_at": run_at.timestamp_millis(),
        "question": question,
        "about": null,
        "answer": answer,
        "headline": {"number": number, "line": line},
        "charts": charts,
        "evidence": [],
        "flagged": [],
        "sources": ["solana"],
        "bags": false,
        "lab": {
            "summary": result["summary"],
            "window": result["window"],
            "rule": result["rule"],
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result() -> Value {
        json!({"summary": {"considered": 412, "trades": 30, "closed": 25, "open": 5, "ahead": 7,
                           "hit_rate": 28.0, "median": 0.62, "worst": 0.01, "best": 3.4, "sol_back": 21.37,
                           "small_sample": false},
               "window": {"days": 7, "words": "the last 7 days"},
               "rule": {"format": "mb-lab-rule/1"},
               "trades": [{"sol_back": 0.05}, {"sol_back": 0.7}, {"sol_back": 2.5}, {"open": true}]})
    }

    #[test]
    fn a_shared_run_says_its_results_with_the_sample_and_never_the_wallet() {
        let s = snapshot(
            "Buy every graduate as it graduates (no conditions).",
            &result(),
            DateTime::from_timestamp(1_797_600_000, 0).unwrap(),
        );
        assert_eq!(s["kind"], "lab");
        assert_eq!(s["headline"]["number"], "7 of 25");
        assert_eq!(
            s["headline"]["line"],
            "Paper · 25 closed trades · 7 days: 7 of 25 came back with more than the 1 SOL each put in, 21.37 SOL back for 25 in."
        );
        let a = s["answer"].as_str().unwrap();
        assert!(a.contains("Replayed over the 412 coins that graduated in the last 7 days"));
        assert!(a.contains("7 of 25 came back with more than they put in (28%)."));
        assert!(a.contains("25 SOL in, 21.37 SOL back on paper"));
        assert!(a.contains("Paper only"));
        let c = &s["charts"][0];
        assert_eq!(c["data"].as_array().unwrap().len(), 5);
        assert_eq!(c["data"][0]["trades"], 1);
        assert_eq!(c["data"][2]["trades"], 1);
        assert_eq!(c["data"][4]["trades"], 1);
        // A small sample gives no rate.
        let mut r = result();
        r["summary"]["small_sample"] = json!(true);
        r["summary"]["hit_rate"] = Value::Null;
        let a = snapshot("x", &r, Utc::now())["answer"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(a.contains("A small sample"));
        assert!(
            !a.contains("(28%)") && a.contains("7 of 25 came back with more than they put in.")
        );
        // TM-72: below 20 closed trades, no big number; the sample leads.
        let mut r = result();
        r["summary"]["closed"] = json!(3);
        r["summary"]["ahead"] = json!(2);
        r["summary"]["small_sample"] = json!(true);
        let s = snapshot("x", &r, Utc::now());
        assert_eq!(s["headline"]["number"], Value::Null);
        assert!(
            s["headline"]["line"]
                .as_str()
                .unwrap()
                .starts_with("Paper · 3 closed trades · 7 days · a small sample: 2 of 3 came back"),
            "{}",
            s["headline"]["line"]
        );
        // A rule that buys as coins graduate says it bought at the opening price.
        let mut r = result();
        r["rule"]["enter"] = json!({"at": "graduation"});
        let s = snapshot("x", &r, Utc::now());
        assert!(
            s["headline"]["line"]
                .as_str()
                .unwrap()
                .starts_with("Paper · 25 closed trades · 7 days · bought at the opening price:")
        );
        assert!(
            s["answer"]
                .as_str()
                .unwrap()
                .contains("Bought at the opening price")
        );
        // Nothing closed: no chart, and it says so.
        let r = json!({"summary": {"considered": 3, "trades": 1, "closed": 0, "open": 1, "small_sample": true},
                       "window": {"words": "the last day"}, "trades": [{"open": true}]});
        let s = snapshot("x", &r, Utc::now());
        assert_eq!(s["charts"], json!([]));
        assert!(
            s["headline"]["line"]
                .as_str()
                .unwrap()
                .ends_with("and none closed.")
        );
        assert_eq!(s["headline"]["number"], Value::Null);
    }
}
