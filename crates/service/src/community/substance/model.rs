//! The substance check's model call: the narratives' small model and sender
//! (`narratives::model`: one request, JSON out, no tools), under this
//! stream's own budget. Each call is a `chat_calls` row of the day's
//! substance conversation (so `chat.daily_usd` covers it) and a
//! `community_substance_calls` row (so `community.substance.daily_usd`
//! does). Before it starts, the most it can cost is held on the chat's
//! budget and checked against what the substance check has left today.

use chrono::{DateTime, Utc};
use mb_store::chat as db;
use mb_store::community as cs;
use mb_store::community_substance as store;
use serde_json::Value;

use super::Cfg;
use crate::Service;
use crate::community::Community;
use crate::community::narratives::model::{self as nm, CallError, Reply};

/// The day's substance conversation (made once a day; its id kept as a
/// cursor).
async fn conversation(svc: &Service, now: DateTime<Utc>) -> anyhow::Result<i64> {
    let pg = &svc.store.pg;
    let name = format!("substance:{}", now.date_naive());
    if let Some(id) = cs::cursor(pg, &name)
        .await?
        .and_then(|v| v.parse::<i64>().ok())
    {
        return Ok(id);
    }
    let id = db::create(
        pg,
        &format!("Substance checks, {}", now.date_naive()),
        "read",
        nm::MODEL,
    )
    .await?;
    cs::set_cursor(pg, &name, &id.to_string()).await?;
    Ok(id)
}

/// One call for `mint`, within the substance check's and the chat's budgets.
pub async fn call(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    mint: &str,
    body: &Value,
    now: DateTime<Utc>,
) -> Result<Reply, CallError> {
    if !svc.chat.configured() {
        return Err(CallError::NotNow("no model key".into()));
    }
    let pg = &svc.store.pg;
    let fail = |e: anyhow::Error| CallError::NotNow(format!("{e:#}"));
    let worst = crate::community::spend::worst_usd(&nm::price(), body, nm::MAX_TOKENS);
    let spent = store::spent_since(pg, crate::community::narratives::day_start(now))
        .await
        .map_err(fail)?;
    if !cfg.daily_usd.is_finite() || spent + worst > cfg.daily_usd {
        return Err(CallError::NotNow(
            "the substance check's model budget for today is used".into(),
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
    let call_id = db::call_start(pg, conv, nm::MODEL).await.map_err(fail)?;
    let row = store::add_call(pg, Some(mint), Some(call_id), now)
        .await
        .map_err(fail)?;
    let r = nm::send(svc, body, call_id).await;
    let cost = match &r {
        Ok((_, _, c)) | Err((_, c)) => *c,
    };
    if let Err(e) = store::set_call_cost(pg, row, cost).await {
        tracing::warn!(error = %e, "substance: a call's cost wasn't recorded");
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
