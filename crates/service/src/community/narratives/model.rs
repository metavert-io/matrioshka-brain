//! The narratives' model calls: a small model ([`MODEL`]) through the chat's
//! Anthropic key, one request, JSON out with a fixed schema, no tools (the
//! model can't fetch, call or write anything). Outside text (a coin's name,
//! description, links, the tags' labels) goes in as data inside a fence it
//! can't close (`community::fence`), with the instruction to treat it as data.
//!
//! Each call is a `chat_calls` row of the day's narratives conversation (so
//! `chat.daily_usd` covers it) and a `community_narrative_calls` row (so the
//! stream's own `community.narratives.daily_usd` does). Before it starts,
//! the most it can cost is held on the chat's budget (`spend::hold_chat`)
//! and checked against what the narratives have left today.

use std::time::Duration;

use chrono::{DateTime, Utc};
use mb_store::chat as db;
use mb_store::community as cs;
use mb_store::community_narratives as store;
use serde_json::{Value, json};

use super::Cfg;
use crate::Service;
use crate::chat::{ANTHROPIC_VERSION, Assembler, Price, SseParser};
use crate::community::Community;

/// The model that reads coins and reviews tags (the screening model's).
pub const MODEL: &str = crate::community::screen::SCREEN_MODEL;
/// The most a reply may be.
pub const MAX_TOKENS: u64 = 600;
const IDLE: Duration = Duration::from_secs(30);

/// The model's price (the screening model's, per million tokens).
pub fn price() -> Price {
    let p = crate::community::screen::PRICE;
    Price {
        model: MODEL,
        input: p.0,
        output: p.1,
        cache_write: p.2,
        cache_read: p.3,
    }
}

/// The request: `system`, the user's content blocks, the JSON schema.
pub fn body(system: &str, content: Vec<Value>, schema: Value) -> Value {
    json!({
        "model": MODEL,
        "max_tokens": MAX_TOKENS,
        "stream": true,
        "system": [{"type": "text", "text": system}],
        "thinking": {"type": "disabled"},
        "output_config": {
            "effort": "low",
            "format": {"type": "json_schema", "schema": schema},
        },
        "messages": [{"role": "user", "content": content}],
    })
}

/// What a call gave back.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub json: Value,
    pub model: String,
    pub call_id: i64,
    pub cost_usd: f64,
}

/// Why no reply.
#[derive(Debug)]
pub enum CallError {
    /// No key, the stream's or the chat's budget used up: try later, no row.
    NotNow(String),
    /// The call was made and failed (its cost, if any, is recorded).
    Failed(String),
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallError::NotNow(w) | CallError::Failed(w) => write!(f, "{w}"),
        }
    }
}

/// The day's narratives conversation (made once a day; its id kept as a
/// cursor).
async fn conversation(svc: &Service, now: DateTime<Utc>) -> anyhow::Result<i64> {
    let pg = &svc.store.pg;
    let name = format!("narratives:{}", now.date_naive());
    if let Some(id) = cs::cursor(pg, &name)
        .await?
        .and_then(|v| v.parse::<i64>().ok())
    {
        return Ok(id);
    }
    let id = db::create(
        pg,
        &format!("Narratives, {}", now.date_naive()),
        "read",
        MODEL,
    )
    .await?;
    cs::set_cursor(pg, &name, &id.to_string()).await?;
    Ok(id)
}

/// A coin reading's request before its picture is known, at the most it
/// can be: the instructions, the coin, the tags offered and the schema fit
/// in this many bytes.
pub const TEXT_BYTES: usize = 32_000;

/// The most a coin's reading may cost as [`reserve`] holds it (its text at
/// [`TEXT_BYTES`], a reply of [`MAX_TOKENS`]): a budget with less left than
/// this reads nothing more.
pub fn reading_worst() -> f64 {
    crate::community::spend::worst_usd_with(&price(), &Value::Null, TEXT_BYTES, MAX_TOKENS)
}

/// Room for one coin's reading, taken before anything is fetched or read
/// from the chain for it (TM-50): the narratives' own budget is checked and
/// the most its text can cost is held on the chat's. The hold, or why not.
/// Drop it just before [`call`], which holds the call's own worst (the
/// picture included).
pub async fn reserve(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    now: DateTime<Utc>,
) -> Result<crate::community::spend::Hold, String> {
    if !svc.chat.configured() {
        return Err("no model key".into());
    }
    let worst = reading_worst();
    // The lane's own spend: the reader's today, the look-back's since its
    // run began (each against its own `cfg.daily_usd`), as `call` counts it.
    let spent = cfg
        .lane
        .spent(&svc.store.pg, now)
        .await
        .map_err(|e| format!("{e:#}"))?;
    if !cfg.daily_usd.is_finite() || spent + worst > cfg.daily_usd {
        return Err("the narratives' model budget for today is used".into());
    }
    match crate::community::spend::hold_chat_background(svc, &c.spend, worst).await {
        Ok(Some(h)) => Ok(h),
        Ok(None) => Err("the chat's budget for today is used".into()),
        Err(e) => Err(format!("{e:#}")),
    }
}

/// One call: `kind` (`distill` or `merges`) for `item`, within the stream's
/// and the chat's budgets.
pub async fn call(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    kind: &str,
    item: Option<&str>,
    body: &Value,
    now: DateTime<Utc>,
) -> Result<Reply, CallError> {
    if !svc.chat.configured() {
        return Err(CallError::NotNow("no model key".into()));
    }
    let pg = &svc.store.pg;
    let fail = |e: anyhow::Error| CallError::NotNow(format!("{e:#}"));
    let worst = crate::community::spend::worst_usd(&price(), body, MAX_TOKENS);
    let spent = cfg.lane.spent(pg, now).await.map_err(fail)?;
    if !cfg.daily_usd.is_finite() || spent + worst > cfg.daily_usd {
        return Err(CallError::NotNow(
            "the narratives' model budget for today is used".into(),
        ));
    }
    let Some(_hold) = crate::community::spend::hold_chat_background(svc, &c.spend, worst)
        .await
        .map_err(fail)?
    else {
        return Err(CallError::NotNow(
            "the chat's budget for today is used".into(),
        ));
    };
    let conv = conversation(svc, now).await.map_err(fail)?;
    let call_id = db::call_start(pg, conv, MODEL).await.map_err(fail)?;
    let row = store::add_call(pg, kind, item, Some(call_id), 0.0, now)
        .await
        .map_err(fail)?;
    let r = send(svc, body, call_id).await;
    let cost = match &r {
        Ok((_, _, c)) | Err((_, c)) => *c,
    };
    if let Err(e) = store::set_call_cost(pg, row, cost).await {
        tracing::warn!(error = %e, "narratives: a call's cost wasn't recorded");
    }
    match r {
        Ok((json, model, cost_usd)) => Ok(Reply {
            json,
            model,
            call_id,
            cost_usd,
        }),
        Err((e, _)) => Err(CallError::Failed(e)),
    }
}

/// Sends the request and reads the streamed reply: (the JSON, the model
/// that served it, its cost), or why not (and the cost so far). Also the
/// substance check's (`community::substance::model`) and the culture radar's,
/// each under its own budget.
pub(crate) async fn send(
    svc: &Service,
    body: &Value,
    call_id: i64,
) -> Result<(Value, String, f64), (String, f64)> {
    let cfg = &svc.chat;
    let key = cfg.key.as_deref().ok_or(("no API key".to_string(), 0.0))?;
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
            Ok(r) => return Err((format!("HTTP {}", r.status().as_u16()), 0.0)),
            Err(e) if attempt < 2 && (e.is_connect() || e.is_timeout()) => {}
            Err(_) => return Err(("the model API couldn't be reached".into(), 0.0)),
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
    let p = price();
    let cost = (u.input_tokens as f64 * p.input
        + u.output_tokens as f64 * p.output
        + u.cache_write_tokens as f64 * p.cache_write
        + u.cache_read_tokens as f64 * p.cache_read)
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
    read.map_err(|e| (e, cost))?;
    if !asm.stopped || asm.stop_reason.as_deref() == Some("refusal") {
        return Err(("no answer".into(), cost));
    }
    let text: String = asm
        .content()
        .iter()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
        .collect();
    let v: Value = serde_json::from_str(text.trim())
        .map_err(|_| ("an unreadable answer".to_string(), cost))?;
    if !v.is_object() {
        return Err(("an unreadable answer".into(), cost));
    }
    Ok((v, served, cost))
}

/// Text from outside, as data the model reads: cleaned (`ask::clean`),
/// at most `max` characters, inside a fence of its own.
pub fn data(tag: &str, text: &str, max: usize) -> String {
    crate::community::fence(tag, &crate::community::ask::clean(text, max))
}
