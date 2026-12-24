//! The brain's take (see `live`): two or three plain sentences about a coin
//! that passed its checks, at each look, written by a small model
//! ([`MODEL`], through the chat's Anthropic key, billed as a `chat_calls` row
//! of the day's takes conversation, so the chat's daily dollar cap covers it;
//! the most a call can cost is held on that cap first, `spend`)
//! from that look's figures only. The coin's name never goes to the model
//! (names are anyone's text on the chain).
//!
//! A take is shown only when every number in it is one of the figures it was
//! given and it gives no advice, makes no prediction and names no price or
//! ticker; otherwise it is kept with why it was held back. At most
//! `takes_per_day` a UTC day, written or held back.

use std::time::Duration;

use chrono::{DateTime, Utc};
use mb_store::chat as db;
use mb_store::community::{self as store, Graduation, NewTake};
use serde_json::{Value, json};

use super::Community;
use super::live::LiveConfig;
use crate::Service;
use crate::chat::{ANTHROPIC_VERSION, Assembler, SseParser};

pub const MODEL: &str = super::screen::SCREEN_MODEL;
const IDLE: Duration = Duration::from_secs(30);

const SYSTEM: &str = "You write the Brain Cam's short take on a coin that graduated from pump.fun to PumpSwap and on which none of the brain's automated checks failed. \
Those checks are not a safety rating: never call the coin safe, never say it passed anything or was checked for safety. \
Readers are casual traders watching a live feed. Write two or three short, plain sentences about what the figures show: whether the SOL in the pool held up, grew or fell since graduating, how busy trading has been, and how concentrated the holders are. \
Use only the figures you are given, written exactly as given; add no other numbers. \
Never give advice or opinions on what anyone should do, never predict what happens next, never mention a price, market cap, profit or gains, never name the coin or any ticker, and never use the words buy, sell or hold as advice. No hype, no emoji, no hashtags. \
Answer with JSON: take, the sentences.";

/// The figures a take may use, as the model sees them (rounded, in words).
pub fn figures(stage: &str, f: &Value) -> Value {
    let n = |k: &str| f[k].as_f64();
    let when = match stage {
        "15m" => "15 minutes",
        "1h" => "1 hour",
        _ => "6 hours",
    };
    let sol = |v: f64| {
        if v >= 100.0 {
            format!("{v:.0}")
        } else {
            format!("{v:.1}")
        }
    };
    let mut out = json!({"time since graduating": when,
        "brain's checks": format!("no failed check among its automated checks ({})", super::claims::NOT_A_RATING)});
    if let Some(s) = n("sol_start") {
        out["SOL in the pool at graduation"] = json!(sol(s));
    }
    if let Some(s) = n("sol") {
        out["SOL in the pool now"] = json!(sol(s));
        if let Some(s0) = n("sol_start").filter(|s0| *s0 > 0.0) {
            let pct = ((s - s0) / s0 * 100.0).round();
            out["change in the pool's SOL"] =
                json!(format!("{}{pct:.0}%", if pct > 0.0 { "+" } else { "" }));
        }
    }
    if let Some(t) = f["trades"].as_i64() {
        out["trades since graduating"] = json!(if f["trades_more"] == true {
            format!("at least {}", thousands(t))
        } else {
            thousands(t)
        });
    }
    if let Some(t) = f["trades_h1"].as_i64() {
        out["trades in the last hour"] = json!(thousands(t));
    }
    if let Some(p) = n("top10_pct") {
        out["share held by the 10 largest wallets"] = json!(format!("{p:.0}%"));
    }
    if let Some(p) = n("top1_pct") {
        out["share held by the largest wallet"] = json!(format!("{p:.1}%"));
    }
    out
}

fn thousands(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// The numbers in `s` ("1,000", "6.1", "85"), commas taken out.
pub fn numbers(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let b: Vec<char> = s.chars().collect();
    for (i, &c) in b.iter().enumerate() {
        let part = c.is_ascii_digit()
            || (!cur.is_empty()
                && (c == ',' || c == '.')
                && b.get(i + 1).is_some_and(|n| n.is_ascii_digit()));
        if part {
            if c != ',' {
                cur.push(c);
            }
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

const BANNED: &[&str] = &[
    "should",
    "recommend",
    "advice",
    "advise",
    "invest",
    "investment",
    "moon",
    "ape",
    "entry",
    "target",
    "profit",
    "profits",
    "gain",
    "gains",
    "price",
    "prices",
    "mcap",
    "guarantee",
    "guaranteed",
    "safe",
    "safety check",
    // A pass is never "passed" in the site's voice (TM-53).
    "passed",
    "passes",
    "dyor",
    "nfa",
    "100x",
    "10x",
    "pump it",
    "market cap",
    "will rise",
    "will fall",
    "going up",
    "going down",
];

/// Why a take can't be shown, or `None` when it can: a number that isn't
/// one of the figures', advice or a prediction, a ticker or a link, or too
/// long.
pub fn held_back(text: &str, figures: &Value) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        return Some("empty".into());
    }
    if t.chars().count() > 420 {
        return Some("too long".into());
    }
    let mut allowed: Vec<String> = vec!["10".into(), "1".into(), "6".into(), "15".into()];
    for v in figures.as_object().into_iter().flatten().map(|(_, v)| v) {
        if let Some(s) = v.as_str() {
            allowed.extend(numbers(s));
        }
    }
    if let Some(n) = numbers(t).into_iter().find(|n| !allowed.contains(n)) {
        return Some(format!("a number not in its figures: {n}"));
    }
    let lower = t.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    for b in BANNED {
        let hit = if b.contains(' ') {
            lower.contains(b)
        } else {
            words.contains(b)
        };
        if hit {
            return Some(format!("advice or price words: {b}"));
        }
    }
    let ticker = t
        .char_indices()
        .any(|(i, c)| c == '$' && t[i + 1..].chars().next().is_some_and(|n| n.is_alphabetic()));
    if ticker || lower.contains("http") || lower.contains("www.") {
        return Some("a ticker or a link".into());
    }
    None
}

/// Writes the take for a look, when today's allowances allow.
pub async fn write(
    svc: &Service,
    c: &Community,
    cfg: &LiveConfig,
    g: &Graduation,
    stage: &str,
    facts: &Value,
    now: DateTime<Utc>,
) {
    if let Err(e) = try_write(svc, c, cfg, g, stage, facts, now).await {
        tracing::warn!(pool = %g.pool, stage, error = %e, "community take failed");
    }
}

async fn try_write(
    svc: &Service,
    c: &Community,
    cfg: &LiveConfig,
    g: &Graduation,
    stage: &str,
    facts: &Value,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    if cfg.takes_per_day <= 0 || !svc.chat.configured() {
        return Ok(());
    }
    let pg = &svc.store.pg;
    let day = now
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc())
        .unwrap_or(now);
    if store::takes_since(pg, day).await? >= cfg.takes_per_day {
        return Ok(());
    }
    let spend = svc
        .chat_spend()
        .await
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    if spend.cap_usd.is_nan() || spend.today_usd >= spend.cap_usd {
        return Ok(());
    }
    let name = format!("takes:{}", now.date_naive());
    let conv = match store::cursor(pg, &name)
        .await?
        .and_then(|v| v.parse::<i64>().ok())
    {
        Some(id) => id,
        None => {
            let id = db::create(
                pg,
                &format!("Brain Cam takes, {}", now.date_naive()),
                "read",
                MODEL,
            )
            .await?;
            store::set_cursor(pg, &name, &id.to_string()).await?;
            id
        }
    };
    let figs = figures(stage, facts);
    let body = body(SYSTEM, &figs);
    // The most it can cost, held on the chat's budget until it is recorded.
    let Some(_hold) = super::spend::hold_chat(svc, &c.spend, worst(&body)).await? else {
        return Ok(());
    };
    let call_id = db::call_start(pg, conv, MODEL).await?;
    let (text, served) = match call_with(svc, &body, call_id).await {
        Ok(x) => x,
        Err(e) => {
            tracing::warn!(pool = %g.pool, error = %e, "community take: the model call failed");
            return Ok(());
        }
    };
    let why = held_back(&text, &figs);
    store::insert_take(
        pg,
        &NewTake {
            pool: g.pool.clone(),
            stage: stage.into(),
            at: now,
            text: text.trim().chars().take(600).collect(),
            model: served,
            call_id: Some(call_id),
            shown: why.is_none(),
            why_hidden: why,
        },
    )
    .await?;
    Ok(())
}

/// The most a take's reply may be.
const MAX_TOKENS: u64 = 300;

/// The price a take is billed at (the screening model's).
pub(crate) fn price() -> crate::chat::Price {
    let p = super::screen::PRICE;
    crate::chat::Price {
        model: MODEL,
        input: p.0,
        output: p.1,
        cache_write: p.2,
        cache_read: p.3,
    }
}

/// The most a take's call (`body`) can cost.
pub(crate) fn worst(body: &Value) -> f64 {
    super::spend::worst_usd(&price(), body, MAX_TOKENS)
}

/// A take's request: `system` (the Brain Cam's, or the coin check's) and
/// the figures.
pub(crate) fn body(system: &str, figs: &Value) -> Value {
    json!({
        "model": MODEL,
        "max_tokens": MAX_TOKENS,
        "stream": true,
        "system": [{"type": "text", "text": system}],
        "thinking": {"type": "disabled"},
        "output_config": {
            "effort": "low",
            "format": {"type": "json_schema", "schema": {
                "type": "object",
                "properties": {"take": {"type": "string"}},
                "required": ["take"],
                "additionalProperties": false,
            }},
        },
        "messages": [{"role": "user", "content": [{"type": "text",
            "text": format!("The figures, as JSON:\n{figs}")}]}],
    })
}

/// One model call (`body`): the take's text and the model that served it.
pub(crate) async fn call_with(
    svc: &Service,
    body: &Value,
    call_id: i64,
) -> Result<(String, String), String> {
    let cfg = &svc.chat;
    let key = cfg.key.as_deref().ok_or("no API key")?;
    let url = format!("{}/v1/messages", cfg.base_url);
    let mut attempt = 0;
    let mut resp = loop {
        attempt += 1;
        let r = cfg
            .http
            .post(&url)
            .header("x-api-key", key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("content-type", "application/json")
            .json(body)
            .send()
            .await;
        match r {
            Ok(r) if r.status().is_success() => break r,
            Ok(r) if matches!(r.status().as_u16(), 429 | 500 | 502 | 503 | 529) && attempt < 2 => {}
            Ok(r) => return Err(format!("HTTP {}", r.status().as_u16())),
            Err(e) if attempt < 2 && (e.is_connect() || e.is_timeout()) => {}
            Err(_) => return Err("the model API couldn't be reached".into()),
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    let mut sse = SseParser::default();
    let mut asm = Assembler::default();
    let read = async {
        loop {
            let chunk = match tokio::time::timeout(IDLE, resp.chunk()).await {
                Err(_) => return Err("the model stopped responding".to_string()),
                Ok(Err(_)) => return Err("the connection dropped".to_string()),
                Ok(Ok(None)) => break,
                Ok(Ok(Some(b))) => b,
            };
            for (name, data) in sse.push(&chunk) {
                asm.on_event(&name, &data)?;
            }
            if asm.stopped {
                break;
            }
        }
        Ok(())
    }
    .await;
    let (u, _) = asm.cost(MODEL);
    let p = super::screen::PRICE;
    let cost = (u.input_tokens as f64 * p.0
        + u.output_tokens as f64 * p.1
        + u.cache_write_tokens as f64 * p.2
        + u.cache_read_tokens as f64 * p.3)
        / 1e6;
    let served = if asm.model.is_empty() {
        MODEL.to_string()
    } else {
        asm.model.clone()
    };
    let _ = db::call_update(
        &svc.store.pg,
        call_id,
        &served,
        &u,
        cost,
        asm.stop_reason.as_deref(),
    )
    .await;
    read?;
    if !asm.stopped || asm.stop_reason.as_deref() == Some("refusal") {
        return Err("no take".into());
    }
    let answer: String = asm
        .content()
        .iter()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
        .collect();
    let v: Value = serde_json::from_str(answer.trim()).map_err(|_| "an unreadable take")?;
    let text = v["take"].as_str().ok_or("an unreadable take")?.to_string();
    Ok((text, served))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> Value {
        json!({"minutes": 15, "sol_start": 85.11, "sol": 92.4, "trades": 412, "trades_more": false,
               "trades_h1": 412, "top10_pct": 31.2, "top1_pct": 6.1})
    }

    #[test]
    fn figures_are_rounded_words() {
        let f = figures("15m", &look());
        assert_eq!(f["time since graduating"], "15 minutes");
        assert_eq!(f["SOL in the pool at graduation"], "85.1");
        assert_eq!(f["SOL in the pool now"], "92.4");
        assert_eq!(f["change in the pool's SOL"], "+9%");
        assert_eq!(f["trades since graduating"], "412");
        assert_eq!(f["share held by the 10 largest wallets"], "31%");
        assert_eq!(f["share held by the largest wallet"], "6.1%");
        let mut more = look();
        more["trades_more"] = json!(true);
        assert_eq!(
            figures("1h", &more)["trades since graduating"],
            "at least 412"
        );
    }

    #[test]
    fn numbers_are_found_with_commas_and_decimals() {
        assert_eq!(
            numbers("From 85.1 to 1,000 SOL, 31%."),
            vec!["85.1", "1000", "31"]
        );
        assert_eq!(numbers("no numbers"), Vec::<String>::new());
    }

    #[test]
    fn only_grounded_plain_takes_are_shown() {
        let f = figures("15m", &look());
        let good = "Fifteen minutes in, the pool's SOL grew from 85.1 to 92.4, up 9%. It saw 412 trades, and the 10 largest wallets hold 31%.";
        assert_eq!(held_back(good, &f), None);
        assert!(
            held_back("The pool grew to 95 SOL.", &f)
                .unwrap()
                .contains("95")
        );
        assert!(
            held_back("It looks safe with 412 trades.", &f)
                .unwrap()
                .contains("safe")
        );
        assert!(
            held_back("Holders should wait.", &f)
                .unwrap()
                .contains("should")
        );
        assert!(held_back("The price rose.", &f).unwrap().contains("price"));
        assert!(
            held_back("It passed the brain's checks.", &f)
                .unwrap()
                .contains("passed")
        );
        assert!(!crate::community::claims::says_passed(
            f["brain's checks"].as_str().unwrap()
        ));
        assert!(
            held_back("Like $ROCK, it held up.", &f)
                .unwrap()
                .contains("ticker")
        );
        assert!(held_back("See https://x.co", &f).is_some());
        assert!(held_back("", &f).is_some());
        assert!(held_back(&"a".repeat(500), &f).unwrap().contains("long"));
    }
}
