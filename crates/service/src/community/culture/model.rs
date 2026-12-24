//! The radar's model calls: the narratives' small model, one request, JSON
//! out with a fixed schema, no tools. Trend titles and the rest of the
//! outside text go in as data inside a fence they can't close
//! (`narratives::model::data`), with the instruction to treat it as data.
//!
//! Each call is a `chat_calls` row of the day's culture conversation (so
//! `chat.daily_usd` covers it) and a `community_culture_calls` row (so
//! `community.culture.daily_usd` does). Before it starts, the most it can
//! cost is held on the chat's budget and checked against what the radar
//! has left today.

use chrono::{DateTime, Utc};
use mb_store::chat as db;
use mb_store::community as cs;
use mb_store::community_culture as store;
use serde_json::{Value, json};

use super::Cfg;
use crate::Service;
use crate::community::Community;
use crate::community::narratives::model::{self as nm, CallError, Reply};

pub use crate::community::narratives::model::MODEL;

/// The request: `system`, the user's content, the JSON schema, the most
/// the reply may be.
pub fn body(system: &str, text: String, schema: Value, max_tokens: u64) -> Value {
    json!({
        "model": MODEL,
        "max_tokens": max_tokens,
        "stream": true,
        "system": [{"type": "text", "text": system}],
        "thinking": {"type": "disabled"},
        "output_config": {
            "effort": "low",
            "format": {"type": "json_schema", "schema": schema},
        },
        "messages": [{"role": "user", "content": [{"type": "text", "text": text}]}],
    })
}

/// The day's culture conversation (made once a day; its id kept as a
/// cursor).
async fn conversation(svc: &Service, now: DateTime<Utc>) -> anyhow::Result<i64> {
    let pg = &svc.store.pg;
    let name = format!("culture:{}", now.date_naive());
    if let Some(id) = cs::cursor(pg, &name)
        .await?
        .and_then(|v| v.parse::<i64>().ok())
    {
        return Ok(id);
    }
    let id = db::create(
        pg,
        &format!("Culture radar, {}", now.date_naive()),
        "read",
        MODEL,
    )
    .await?;
    cs::set_cursor(pg, &name, &id.to_string()).await?;
    Ok(id)
}

/// One call of `kind` (`link` or `phenomenon`) for `item`, within the
/// radar's and the chat's budgets.
#[allow(clippy::too_many_arguments)]
pub async fn call(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    kind: &str,
    item: Option<&str>,
    body: &Value,
    max_tokens: u64,
    now: DateTime<Utc>,
) -> Result<Reply, CallError> {
    if !svc.chat.configured() {
        return Err(CallError::NotNow("no model key".into()));
    }
    let pg = &svc.store.pg;
    let fail = |e: anyhow::Error| CallError::NotNow(format!("{e:#}"));
    let worst = crate::community::spend::worst_usd(&nm::price(), body, max_tokens);
    let spent = store::spent_since(pg, super::day_start(now))
        .await
        .map_err(fail)?;
    if !cfg.daily_usd.is_finite() || spent + worst > cfg.daily_usd {
        return Err(CallError::NotNow(
            "the culture radar's model budget for today is used".into(),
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
    let r = nm::send(svc, body, call_id).await;
    let cost = match &r {
        Ok((_, _, c)) | Err((_, c)) => *c,
    };
    if let Err(e) = store::set_call_cost(pg, row, cost).await {
        tracing::warn!(error = %e, "culture: a call's cost wasn't recorded");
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
