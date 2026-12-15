//! The grounding checker: every number in a memo must be found in what its
//! statement cites, or computed from cited values with the computation
//! written down. A memo that fails comes back with the exact failures; only
//! a memo that passes is stored as grounded.
//!
//! A statement cites any of:
//! - `{"evidence": "<64 hex>", "index": n, "path": "/json/pointer"}`: a stored
//!   response (index selects a row of `data` or of a JSONL batch; path
//!   narrows further). Its numeric values (numbers and numeric strings) count.
//! - `{"claim": id}`: a claim's value.
//! - `{"screen": id, "fact": "reserve_usd"}`: a fact the brain's screen
//!   computed (one value).
//! - `{"calc": "a / b * 100", "inputs": {"a": <cite>, "b": <cite>}}`: a
//!   computation over cited values (rules-language arithmetic); each input
//!   must resolve to exactly one value.
//!
//! Numbers in the text: `1,234.5`, `$80k`, `1.2M`, `12%`, `-3.4`. Shown
//! precision is honoured: `$1.2M` matches anything that rounds to 1.2
//! million, `12%` matches 12 or 0.12. Not counted as data: integers from 0
//! to 10 with no unit or decimals ("top 10", "3 rules"), dates and times
//! (`2026-12-03`, `11:06:30`), and anything in backticks (names such as
//! `ret_5m`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MemoIn {
    /// "pool:<address>", "token:<mint>" or "market".
    pub subject: String,
    pub title: String,
    pub sections: Vec<Section>,
    #[serde(default)]
    pub agenda_id: Option<i64>,
    /// The memo this one replaces, if any.
    #[serde(default)]
    pub supersedes: Option<i64>,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Section {
    pub heading: String,
    pub statements: Vec<Statement>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Statement {
    pub text: String,
    #[serde(default)]
    pub cites: Vec<Value>,
}

/// A number found in text.
#[derive(Clone, Debug, PartialEq)]
pub struct Num {
    pub raw: String,
    /// Where `raw` sits in the text, in characters: `[start, end)`.
    pub start: usize,
    pub end: usize,
    /// The value as shown, before scale (e.g. 1.2 for "$1.2M").
    pub shown: f64,
    pub decimals: u32,
    pub scale: f64,
    pub percent: bool,
}

impl Num {
    /// Whether `v` rounds to this number at its shown precision (sign
    /// ignored: "fell 12%" may cite -12).
    pub fn matches(&self, v: f64) -> bool {
        if !v.is_finite() {
            return false;
        }
        let tol = 0.5 * 10f64.powi(-(self.decimals as i32)) * (1.0 + 1e-9) + 1e-12;
        let try_one = |x: f64| ((x.abs() / self.scale) - self.shown.abs()).abs() <= tol;
        if self.percent {
            try_one(v) || try_one(v * 100.0)
        } else {
            try_one(v)
        }
    }
}

/// Finds the data numbers in a statement's text.
pub fn numbers(text: &str) -> Vec<Num> {
    let mut out = vec![];
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut i = 0;
    let mut in_code = false;
    while i < n {
        let c = chars[i];
        if c == '`' {
            in_code = !in_code;
            i += 1;
            continue;
        }
        if in_code || !c.is_ascii_digit() {
            i += 1;
            continue;
        }
        // Part of a word or identifier ("h1", "top10", "p99", "0x1f")?
        let prev = if i > 0 { chars[i - 1] } else { ' ' };
        if prev.is_alphanumeric() || prev == '_' {
            while i < n && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '.') {
                i += 1;
            }
            continue;
        }
        let start = i;
        let mut digits = String::new();
        let mut decimals = 0u32;
        let mut seen_dot = false;
        while i < n {
            let c = chars[i];
            if c.is_ascii_digit() {
                digits.push(c);
                if seen_dot {
                    decimals += 1;
                }
                i += 1;
            } else if c == ','
                && !seen_dot
                && i + 3 < n + 1
                && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit())
                && chars.get(i + 3).is_some_and(|d| d.is_ascii_digit())
                && !chars.get(i + 4).is_some_and(|d| d.is_ascii_digit())
            {
                i += 1; // thousands separator
            } else if c == '.' && !seen_dot && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit())
            {
                seen_dot = true;
                digits.push('.');
                i += 1;
            } else {
                break;
            }
        }
        let next = chars.get(i).copied().unwrap_or(' ');
        // Dates and times: 2026-12-03, 11:06:30, 476948065? (a long id is
        // still a number). A hyphen or colon joining digits marks them.
        let joined = |c: char| c == ':' || c == '-' || c == '/';
        if (joined(next) && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit()))
            || (joined(prev) && start >= 2 && chars[start - 2].is_ascii_digit())
        {
            while i < n && (chars[i].is_ascii_digit() || joined(chars[i]) || chars[i] == '.') {
                i += 1;
            }
            continue;
        }
        let mut scale = 1.0;
        let mut percent = false;
        let mut unit = false;
        match next {
            'k' | 'K' | 'M' | 'B' if !chars.get(i + 1).is_some_and(|d| d.is_alphanumeric()) => {
                scale = match next {
                    'k' | 'K' => 1e3,
                    'M' => 1e6,
                    _ => 1e9,
                };
                unit = true;
                i += 1;
            }
            '%' => {
                percent = true;
                unit = true;
                i += 1;
            }
            _ => {}
        }
        // Letters glued on ("5m", "24h", "3x") make it a label, not data.
        if !unit && chars.get(i).is_some_and(|c| c.is_alphabetic()) {
            while i < n && chars[i].is_alphanumeric() {
                i += 1;
            }
            continue;
        }
        let dollar = start > 0 && chars[start - 1] == '$';
        let neg = start > 0
            && chars[start - 1] == '-'
            && !(start >= 2 && chars[start - 2].is_alphanumeric());
        let Ok(mut shown) = digits.parse::<f64>() else {
            continue;
        };
        if neg {
            shown = -shown;
        }
        if !unit && !dollar && decimals == 0 && (0.0..=10.0).contains(&shown) {
            continue; // structural ("top 10", "3 of 8 rules")
        }
        let from = if dollar || neg { start - 1 } else { start };
        let raw: String = chars[from..i].iter().collect();
        out.push(Num {
            raw,
            start: from,
            end: i,
            shown,
            decimals,
            scale,
            percent,
        });
    }
    out
}

/// Every numeric value inside a JSON value: numbers, and strings that parse
/// as numbers (CoinGecko sends many numbers as strings). Capped.
pub fn values(v: &Value, out: &mut Vec<f64>) {
    if out.len() > 50_000 {
        return;
    }
    match v {
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                out.push(f);
            }
        }
        Value::String(s) => {
            if let Ok(f) = s.trim().parse::<f64>()
                && f.is_finite()
            {
                out.push(f);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| values(x, out)),
        Value::Object(o) => o.values().for_each(|x| values(x, out)),
        _ => {}
    }
}

/// Narrows a stored response to a cited row and path.
pub fn scope<'a>(body: &'a Value, index: Option<u64>, path: Option<&str>) -> Option<&'a Value> {
    let mut v = body;
    if let Some(i) = index {
        v = if let Some(d) = v.get("data").and_then(|d| d.as_array()) {
            d.get(i as usize)?
        } else if let Some(a) = v.as_array() {
            a.get(i as usize)?
        } else {
            v
        };
    }
    match path {
        Some(p) if !p.is_empty() => v.pointer(p),
        _ => Some(v),
    }
}

/// One failure, located.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Failure {
    pub section: usize,
    pub statement: usize,
    pub number: Option<String>,
    pub why: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Report {
    pub grounded: bool,
    pub numbers: usize,
    pub failures: Vec<Failure>,
    /// Each grounded number and the cite (its index in the statement's
    /// cites) whose data it was found in, for showing numbers as links.
    pub links: Vec<Link>,
}

/// A number in a statement and the cite that grounds it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Link {
    pub section: usize,
    pub statement: usize,
    /// Character offsets of the number in the statement's text.
    pub start: usize,
    pub end: usize,
    pub cite: usize,
}

/// Resolves a cite to its values (or why it can't). Implemented by the
/// service over the evidence store, claims and screens.
pub trait Resolver {
    fn resolve(&self, cite: &Value) -> Result<Vec<f64>, String>;
}

/// Whether the result `v` of `f` at `x` really comes from the inputs:
/// changing some input by a share of itself must change the result by at
/// least [`MIN_ELASTICITY`] of that share (so the input carries at least
/// about 1% of the result). Each nonzero input is scaled by 1 ± 1%, ½ and 2,
/// one at a time, so a clamp (`min`, `max`) or a fixed point can't hide a
/// real dependence. The nudges are relative, so a big constant beside a
/// negligible input fails whatever the input's size (`999000000 + a * 1000`
/// with a cited `a` of 1e-9 or of 25,000). Inputs of zero are not nudged:
/// they carry nothing. Results that aren't finite count for nothing, so a
/// division by zero can't fake a dependence.
fn depends_on_inputs(f: &dyn Fn(&[f64]) -> f64, x: &[f64], v: f64) -> bool {
    const SCALES: [f64; 4] = [1.01, 0.99, 2.0, 0.5];
    (0..x.len())
        .filter(|&i| x[i] != 0.0 && x[i].is_finite())
        .any(|i| {
            SCALES.iter().any(|m| {
                let mut y = x.to_vec();
                y[i] *= m;
                let w = f(&y);
                if !w.is_finite() {
                    return false;
                }
                if v == 0.0 {
                    return w != 0.0;
                }
                (w - v).abs() / v.abs() >= MIN_ELASTICITY * (m - 1.0).abs()
            })
        })
}

/// See [`depends_on_inputs`].
const MIN_ELASTICITY: f64 = 0.01;

/// Resolves a cite, evaluating `calc` cites over their resolved inputs.
pub fn resolve_cite(r: &dyn Resolver, cite: &Value) -> Result<Vec<f64>, String> {
    if let Some(src) = cite.get("calc").and_then(|c| c.as_str()) {
        let inputs = cite
            .get("inputs")
            .and_then(|i| i.as_object())
            .ok_or("a calc cite needs \"inputs\"")?;
        if inputs.is_empty() {
            return Err("a calc cite needs at least one input that cites data".into());
        }
        let names: Vec<&String> = inputs.keys().collect();
        let mut x = vec![];
        for n in &names {
            let vals = resolve_cite(r, &inputs[*n])?;
            if vals.len() != 1 {
                return Err(format!(
                    "calc input {n} resolves to {} values; cite it with a path to one number",
                    vals.len()
                ));
            }
            x.push(vals[0]);
        }
        let used = std::cell::RefCell::new(vec![false; names.len()]);
        let resolve = |s: &str| {
            let i = names.iter().position(|n| n.as_str() == s);
            if let Some(i) = i {
                used.borrow_mut()[i] = true;
            }
            i
        };
        let prog = mb_models::expr::compile(src, &resolve)
            .map_err(|e| format!("calc: {}", e.render(src)))?;
        if let Some(i) = used.borrow().iter().position(|u| !u) {
            return Err(format!("calc doesn't use its input {}", names[i]));
        }
        let v = prog.eval(&x);
        if !v.is_finite() {
            return Err("calc result is not a finite number".into());
        }
        // The result has to come from the data: if no input moves it, the
        // number is really a constant in the expression.
        if !depends_on_inputs(&|y: &[f64]| prog.eval(y), &x, v) {
            return Err("calc result doesn't depend on its inputs: some input must carry at least 1% of the result. An input of zero can't be checked this way (a change from or to zero): say so in words, e.g. that the value fell to zero, and cite the input itself".into());
        }
        return Ok(vec![v]);
    }
    r.resolve(cite)
}

/// Checks a memo. Every statement with a data number needs at least one
/// cite, every cite must resolve, and every number must match a cited value.
pub fn check(m: &MemoIn, r: &dyn Resolver) -> Report {
    let mut failures = vec![];
    let mut links = vec![];
    let mut count = 0;
    if m.title.trim().is_empty() {
        failures.push(Failure {
            section: 0,
            statement: 0,
            number: None,
            why: "the memo needs a title".into(),
        });
    }
    if !numbers(&m.title).is_empty() {
        failures.push(Failure {
            section: 0,
            statement: 0,
            number: None,
            why: "put numbers in statements (which cite), not in the title".into(),
        });
    }
    if m.sections.iter().all(|s| s.statements.is_empty()) {
        failures.push(Failure {
            section: 0,
            statement: 0,
            number: None,
            why: "the memo has no statements".into(),
        });
    }
    for (si, sec) in m.sections.iter().enumerate() {
        if !numbers(&sec.heading).is_empty() {
            failures.push(Failure {
                section: si,
                statement: 0,
                number: None,
                why: "put numbers in statements (which cite), not in headings".into(),
            });
        }
        for (ti, st) in sec.statements.iter().enumerate() {
            let nums = numbers(&st.text);
            count += nums.len();
            let mut pool: Vec<(usize, Vec<f64>)> = vec![];
            for (ci, c) in st.cites.iter().enumerate() {
                match resolve_cite(r, c) {
                    Ok(v) => pool.push((ci, v)),
                    Err(e) => failures.push(Failure {
                        section: si,
                        statement: ti,
                        number: None,
                        why: format!("cite {c}: {e}"),
                    }),
                }
            }
            if !nums.is_empty() && st.cites.is_empty() {
                failures.push(Failure {
                    section: si,
                    statement: ti,
                    number: Some(nums[0].raw.clone()),
                    why: "numbers with no cite".into(),
                });
                continue;
            }
            for num in nums {
                match pool
                    .iter()
                    .find(|(_, vals)| vals.iter().any(|v| num.matches(*v)))
                {
                    Some((ci, _)) => links.push(Link {
                        section: si,
                        statement: ti,
                        start: num.start,
                        end: num.end,
                        cite: *ci,
                    }),
                    None => failures.push(Failure {
                        section: si,
                        statement: ti,
                        number: Some(num.raw.clone()),
                        why: "not found in the cited data at the precision shown".into(),
                    }),
                }
            }
        }
    }
    Report {
        grounded: failures.is_empty(),
        numbers: count,
        failures,
        links,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    fn shown(t: &str) -> Vec<String> {
        numbers(t).into_iter().map(|n| n.raw).collect()
    }

    #[test]
    fn finds_data_numbers_and_skips_the_rest() {
        assert_eq!(
            shown("Reserve $80,500 and 1,234 trades; fell 12.5% to $1.2M (FDV 3.4B)."),
            vec!["$80,500", "1,234", "12.5%", "$1.2M", "3.4B"]
        );
        assert_eq!(
            shown("top 10 holders, 3 of 8 rules, `ret_5m` and h1 and p99 and 24h"),
            Vec::<String>::new()
        );
        assert_eq!(shown("on 2026-12-03 at 11:06:30 UTC"), Vec::<String>::new());
        assert_eq!(shown("slot 476948065"), vec!["476948065"]);
        assert_eq!(shown("down -3.4 today"), vec!["-3.4"]);
        assert_eq!(shown("0.25 h old"), vec!["0.25"]);
        assert_eq!(shown("price 0.00001234 SOL"), vec!["0.00001234"]);
    }

    #[test]
    fn numbers_know_where_they_are() {
        let t = "Fell −12% to $1.2M, then 1,234 trades";
        for n in numbers(t) {
            let got: String = t.chars().skip(n.start).take(n.end - n.start).collect();
            assert_eq!(got, n.raw);
        }
        let n = numbers("down -3.4 today");
        assert_eq!((n[0].start, n[0].end), (5, 9));
    }

    #[test]
    fn each_grounded_number_links_to_the_cite_that_holds_it() {
        let m = memo(vec![st(
            "Cap $1.2M, reserve $80.5k.",
            vec![json!({"evidence": "res"}), json!({"evidence": "mc"})],
        )]);
        let r = check(&m, &fake());
        assert!(r.grounded);
        let cites: Vec<usize> = r.links.iter().map(|l| l.cite).collect();
        assert_eq!(cites, vec![1, 0]);
        assert_eq!((r.links[0].start, r.links[0].end), (4, 9));
    }

    #[test]
    fn precision_and_units() {
        let n = |t: &str| numbers(t).remove(0);
        assert!(n("$1.2M").matches(1_234_567.0));
        assert!(n("$1.2M").matches(1_150_000.0));
        assert!(!n("$1.2M").matches(1_300_000.0));
        assert!(n("12%").matches(0.12));
        assert!(n("12%").matches(12.4));
        assert!(!n("12%").matches(12.6));
        assert!(n("fell 12.5%").matches(-12.5));
        assert!(n("80,500 dollars").matches(80_500.2));
        assert!(!n("80,500 dollars").matches(80_400.0));
        assert!(n("$80k").matches(80_400.0));
        assert!(n("0.00001234").matches(0.000012341));
    }

    struct Fake(HashMap<String, Vec<f64>>);
    impl Resolver for Fake {
        fn resolve(&self, cite: &Value) -> Result<Vec<f64>, String> {
            let k = cite
                .get("evidence")
                .and_then(|e| e.as_str())
                .ok_or("unknown cite")?;
            self.0
                .get(k)
                .cloned()
                .ok_or_else(|| "no such evidence".into())
        }
    }

    fn fake() -> Fake {
        Fake(HashMap::from([
            ("res".into(), vec![80_512.3, 1_234.0]),
            ("mc".into(), vec![1_204_000.0]),
            ("vol".into(), vec![25_000.0]),
        ]))
    }

    fn memo(statements: Vec<Statement>) -> MemoIn {
        MemoIn {
            subject: "pool:x".into(),
            title: "Pool x".into(),
            sections: vec![Section {
                heading: "Liquidity".into(),
                statements,
            }],
            agenda_id: None,
            supersedes: None,
            session: None,
            model: None,
        }
    }

    fn st(text: &str, cites: Vec<Value>) -> Statement {
        Statement {
            text: text.into(),
            cites,
        }
    }

    #[test]
    fn a_grounded_memo_passes() {
        let m = memo(vec![
            st(
                "The pool holds $80.5k with 1,234 trades in the last hour.",
                vec![json!({"evidence": "res"})],
            ),
            st("Market cap is $1.2M.", vec![json!({"evidence": "mc"})]),
            st("No numbers here, so no cite needed.", vec![]),
        ]);
        let r = check(&m, &fake());
        assert!(r.grounded, "{:?}", r.failures);
        assert_eq!(r.numbers, 3);
    }

    #[test]
    fn every_planted_error_is_caught() {
        let cases = vec![
            (
                "wrong number",
                st("Reserve is $95k.", vec![json!({"evidence": "res"})]),
            ),
            ("no cite", st("Reserve is $80.5k.", vec![])),
            (
                "wrong cite",
                st("Reserve is $80.5k.", vec![json!({"evidence": "mc"})]),
            ),
            (
                "unknown cite",
                st("Reserve is $80.5k.", vec![json!({"evidence": "nope"})]),
            ),
            (
                "too precise",
                st("Reserve is $80,600.", vec![json!({"evidence": "res"})]),
            ),
            (
                "calc without its record",
                st(
                    "Volume is 31% of reserve.",
                    vec![json!({"evidence": "vol"})],
                ),
            ),
            (
                "calc input not one value",
                st(
                    "Volume is 31% of reserve.",
                    vec![
                        json!({"calc": "a / b * 100", "inputs": {"a": {"evidence": "vol"}, "b": {"evidence": "res"}}}),
                    ],
                ),
            ),
        ];
        for (what, s) in cases {
            let r = check(&memo(vec![s]), &fake());
            assert!(!r.grounded, "{what} slipped through");
        }
        let mut m = memo(vec![st("ok", vec![])]);
        m.title = "Up 40% today".into();
        assert!(!check(&m, &fake()).grounded, "number in title");
    }

    #[test]
    fn a_recorded_computation_grounds_a_derived_number() {
        let f = Fake(HashMap::from([
            ("vol".into(), vec![25_000.0]),
            ("res".into(), vec![80_512.3]),
        ]));
        let s = st(
            "Hourly volume is 31% of the reserve.",
            vec![
                json!({"calc": "a / b * 100", "inputs": {"a": {"evidence": "vol"}, "b": {"evidence": "res"}}}),
            ],
        );
        let r = check(&memo(vec![s]), &f);
        assert!(r.grounded, "{:?}", r.failures);
    }

    #[test]
    fn a_computation_must_come_from_its_inputs() {
        let f = Fake(HashMap::from([
            ("vol".into(), vec![25_000.0]),
            ("res".into(), vec![80_512.3]),
        ]));
        let refused = |calc: Value| {
            let s = st("Reserve is $999M.", vec![calc]);
            let r = check(&memo(vec![s]), &f);
            assert!(!r.grounded, "a constant passed as a computation");
            r.failures[0].why.clone()
        };
        // No inputs: the expression is the number.
        assert!(refused(json!({"calc": "999000000", "inputs": {}})).contains("at least one input"));
        // Nested the same way.
        assert!(
            !refused(json!({"calc": "a", "inputs": {"a": {"calc": "999000000", "inputs": {}}}}))
                .is_empty()
        );
        // An input that is cited but never used.
        assert!(
            refused(json!({"calc": "999000000", "inputs": {"a": {"evidence": "res"}}}))
                .contains("doesn't use its input a")
        );
        // Used, but the result doesn't depend on it.
        assert!(
            refused(json!({"calc": "a * 0 + 999000000", "inputs": {"a": {"evidence": "res"}}}))
                .contains("doesn't depend on its inputs")
        );
        // A division by zero in a probe doesn't count as dependence.
        let zero = Fake(HashMap::from([("z".into(), vec![0.0])]));
        let s = st(
            "Reserve is $999M.",
            vec![json!({"calc": "999000000 + 0 / (a - 1)", "inputs": {"a": {"evidence": "z"}}})],
        );
        assert!(
            !check(&memo(vec![s]), &zero).grounded,
            "a NaN probe passed a constant"
        );
        // Nor does a negligible input beside a constant.
        assert!(
            refused(
                json!({"calc": "999000000 + a / 1000000000", "inputs": {"a": {"evidence": "vol"}}})
            )
            .contains("doesn't depend")
        );
        // Or a big constant beside a tiny input, however the formula
        // scales it (the nudges are relative to each input).
        let tiny = Fake(HashMap::from([("p".into(), vec![1e-9])]));
        let s = st(
            "Reserve is $999M.",
            vec![json!({"calc": "999000000 + a * 1000", "inputs": {"a": {"evidence": "p"}}})],
        );
        let r = check(&memo(vec![s]), &tiny);
        assert!(!r.grounded, "a tiny input grounded a constant");
        assert!(
            r.failures[0].why.contains("doesn't depend"),
            "{:?}",
            r.failures
        );
        // A real input carrying 1% of the result passes; 0.1% doesn't.
        assert!(
            refused(json!({"calc": "a + 999000000", "inputs": {"a": {"evidence": "res"}}}))
                .contains("doesn't depend")
        );
        let s = st(
            "Reserve is $7.98M.",
            vec![json!({"calc": "a + 7900000", "inputs": {"a": {"evidence": "res"}}})],
        );
        assert!(check(&memo(vec![s]), &f).grounded);
        // A deliberate limit: at an input of zero no probe can tell an
        // honest formula from a constant (the coefficient is invisible), so
        // a change to zero is refused with advice to say it in words.
        let gone = Fake(HashMap::from([
            ("now".into(), vec![0.0]),
            ("before".into(), vec![100.0]),
        ]));
        let s = st(
            "Volume changed by -100%.",
            vec![
                json!({"calc": "(c / p - 1) * 100", "inputs": {"c": {"evidence": "now"}, "p": {"evidence": "before"}}}),
            ],
        );
        let r = check(&memo(vec![s]), &gone);
        assert!(!r.grounded);
        assert!(
            r.failures[0].why.contains("fell to zero"),
            "{:?}",
            r.failures
        );
        // A unit conversion of real data still grounds.
        let s = st(
            "Reserve is 80.5 thousand dollars.",
            vec![json!({"calc": "a / 1000", "inputs": {"a": {"evidence": "res"}}})],
        );
        let r = check(&memo(vec![s]), &f);
        assert!(r.grounded, "{:?}", r.failures);
    }

    #[test]
    fn clamps_and_negative_inputs_still_count_as_dependence() {
        let f = Fake(HashMap::from([
            ("a".into(), vec![100.0]),
            ("b".into(), vec![100.0]),
            ("neg".into(), vec![-100.0]),
            ("tiny".into(), vec![2.5e-6]),
        ]));
        let ok = |text: &str, calc: Value| {
            let r = check(&memo(vec![st(text, vec![calc])]), &f);
            assert!(r.grounded, "{text}: {:?}", r.failures);
        };
        // Equal inputs: raising either alone leaves min() unchanged.
        ok(
            "The smaller side holds 100 tokens.",
            json!({"calc": "min(a, b)", "inputs": {"a": {"evidence": "a"}, "b": {"evidence": "b"}}}),
        );
        // A difference that comes to zero still depends on its inputs.
        ok(
            "The two sides differ by 0 tokens.",
            json!({"calc": "a - b", "inputs": {"a": {"evidence": "a"}, "b": {"evidence": "b"}}}),
        );
        // A tiny price converted to a readable unit.
        ok(
            "The price is 2.5 micro-SOL.",
            json!({"calc": "p * 1000000", "inputs": {"p": {"evidence": "tiny"}}}),
        );
        // -100 is a fixed point of x * 1.01 + 1.
        ok(
            "The change was -100 lamports.",
            json!({"calc": "x * 1", "inputs": {"x": {"evidence": "neg"}}}),
        );
    }

    #[test]
    fn a_fixed_resubmission_passes() {
        let bad = memo(vec![st(
            "Reserve is $95k.",
            vec![json!({"evidence": "res"})],
        )]);
        let r = check(&bad, &fake());
        assert_eq!(r.failures.len(), 1);
        assert_eq!(r.failures[0].number.as_deref(), Some("$95k"));
        let good = memo(vec![st(
            "Reserve is $80.5k.",
            vec![json!({"evidence": "res"})],
        )]);
        assert!(check(&good, &fake()).grounded);
    }

    #[test]
    fn scope_selects_rows_and_paths() {
        let body = json!({"data": [{"a": "1.5", "b": 2}, {"a": 9}]});
        let mut v = vec![];
        values(scope(&body, Some(0), None).unwrap(), &mut v);
        assert_eq!(v, vec![1.5, 2.0]);
        let mut v = vec![];
        values(scope(&body, Some(1), Some("/a")).unwrap(), &mut v);
        assert_eq!(v, vec![9.0]);
        assert!(scope(&body, Some(5), None).is_none());
        let jsonl = json!([{"x": 1}, {"x": 2}]);
        assert_eq!(scope(&jsonl, Some(1), Some("/x")), Some(&json!(2)));
    }
}
