//! The routes under `/api/community/ask` (merged into the community router):
//!
//! - `GET /api/community/ask` (session optional): the mode, the site's and
//!   the wallet's asks today, what it can and can't answer, example
//!   questions.
//! - `POST /api/community/ask/ask {text, conversation?, about?}` (session,
//!   JSON + Origin): streams the ask (SSE: `start`, `step`, `delta`,
//!   `reset`, `answer`, `done`, `error`). Refusals before it starts are JSON
//!   `{error, code}`.
//! - `GET /api/community/ask/conversations`, `GET /conversations/{id}`,
//!   `POST /conversations/{id}/delete` (session; only the wallet's own: any
//!   other id is 404).
//! - `GET /api/community/ask/insights?days=7` (owner token as
//!   `Authorization: Bearer`, never a cookie): what holders asked and what
//!   the brain lacked, grouped in code (`learn::insights`).

use std::convert::Infallible;
use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use mb_store::community_ask as store;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::engine::{self, Event, Turn};
use super::{AskSettings, FORMAT, MAX_CHARS, Mode, RETENTION_DAYS, clean, quota, tools};
use crate::community::{Community, is_address, relay, siws};
use crate::{Caller, Service, ServiceError, settings};

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    Router::new()
        .route("/api/community/ask", get(overview))
        .route(
            "/api/community/ask/ask",
            post(ask).layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .route("/api/community/ask/conversations", get(list))
        .route("/api/community/ask/conversations/{id}", get(one))
        .route(
            "/api/community/ask/conversations/{id}/delete",
            post(delete).layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .route("/api/community/ask/insights", get(insights))
        .with_state(Ctx { svc, c })
}

fn no_store(mut r: Response) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

/// A refusal: `{error, code}`.
fn refuse(status: StatusCode, code: &str, words: &str) -> Response {
    no_store((status, Json(json!({"error": words, "code": code}))).into_response())
}

fn from_service(e: ServiceError) -> Response {
    match e {
        ServiceError::BadToken(_) => refuse(
            StatusCode::UNAUTHORIZED,
            "signed_out",
            "Sign in with your wallet first.",
        ),
        ServiceError::Scope(m) => refuse(StatusCode::FORBIDDEN, "origin", &m),
        ServiceError::Conflict(m) => refuse(StatusCode::SERVICE_UNAVAILABLE, "chain", &m),
        ServiceError::NotFound(m) => refuse(StatusCode::NOT_FOUND, "not_found", &m),
        ServiceError::BadRequest(m) => refuse(StatusCode::BAD_REQUEST, "bad_request", &m),
        e => {
            tracing::warn!(error = %mb_perceive::solana::rpc::strip_url(&format!("{e:?}")), "ask: a request failed");
            refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "Something went wrong inside the brain.",
            )
        }
    }
}

async fn ask_settings(svc: &Service) -> Result<AskSettings, Response> {
    settings::load(&svc.store.pg)
        .await
        .map(|s| AskSettings::from_settings(&s))
        .map_err(|e| from_service(ServiceError::Internal(e)))
}

async fn overview(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let Some(c) = x.c.clone() else {
        return no_store(
            Json(
                json!({"format": FORMAT, "mode": "off", "open": false, "signed_in": false,
                        "wallet": null, "you": null}),
            )
            .into_response(),
        );
    };
    let st = match ask_settings(&x.svc).await {
        Ok(s) => s,
        Err(r) => return r,
    };
    let now = c.now();
    let wallet = siws::session(&x.svc, &c, &h).await;
    let site = match quota::site(&x.svc, &st, now).await {
        Ok(s) => s,
        Err(e) => return from_service(ServiceError::Internal(e)),
    };
    let site_open = site["asks_left"].as_i64().unwrap_or(0) > 0 && site["budget_left"] == true;
    let (you, open) = match &wallet {
        None => (Value::Null, st.mode == Mode::On && site_open),
        Some(w) => match quota::mode_why(&st, w) {
            Some(why) => (quota::closed_you(st.is_tester(w), &why.words), false),
            None => match quota::ensure(&x.svc, &c, &st, w, now).await {
                Ok(a) => match quota::you(&x.svc, &st, &a, now).await {
                    Ok(y) => {
                        let left = y["left"].as_i64().unwrap_or(0);
                        (y, left > 0 && site_open)
                    }
                    Err(e) => return from_service(ServiceError::Internal(e)),
                },
                Err(ServiceError::Conflict(m)) => (quota::closed_you(st.is_tester(w), &m), false),
                Err(e) => return from_service(e),
            },
        },
    };
    let data = if st.mode == Mode::Off {
        vec![]
    } else {
        tools::freshness(&x.svc, &c, now).await.unwrap_or_default()
    };
    let examples = if st.mode == Mode::Off {
        vec![]
    } else {
        tools::examples(&x.svc, &c).await
    };
    let suggested = if st.mode == Mode::Off {
        vec![]
    } else {
        let mut v = super::viral::suggested(&x.svc, &c).await;
        v.extend(crate::community::facts::suggested(&x.svc, &c).await);
        v.extend(crate::community::narratives_ui::ask::suggested(&x.svc, &c).await);
        v.extend(crate::community::substance::ask::suggested(&x.svc).await);
        // Only while the list has a free slot (it is cut at SUGGESTED_MAX).
        v.extend(crate::community::breadth::ask::suggested(&x.svc, &c).await);
        v.truncate(super::SUGGESTED_MAX);
        v
    };
    no_store(
        Json(json!({
            "format": FORMAT,
            "mode": st.mode.name(),
            "open": open,
            "signed_in": wallet.is_some(),
            // The full address: the closed-test state shows it to copy.
            "wallet": wallet,
            "site": site,
            "you": you,
            "capabilities": {"can": tools::can_lines(), "cannot": tools::cannot_lines(), "data": data},
            "examples": examples,
            "suggested": suggested,
            "popular": crate::community::watch::popular::for_ask(&x.svc, &c, st.mode == Mode::Off).await,
            "retention_days": RETENTION_DAYS,
            "max_chars": MAX_CHARS,
            // What it takes to ask, so the panel can say so to anyone without it.
            "token": c.token_json_with("min_hold", st.min_hold),
        }))
        .into_response(),
    )
}

#[derive(Deserialize)]
struct AskIn {
    text: String,
    conversation: Option<i64>,
    about: Option<String>,
}

async fn ask(State(x): State<Ctx>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    let Some(c) = x.c.clone() else {
        return refuse(
            StatusCode::NOT_FOUND,
            "off",
            "Ask the Brain is off on this brain.",
        );
    };
    if let Err(e) = siws::check_post(&c, &h) {
        return from_service(e);
    }
    let wallet = match siws::require_session(&x.svc, &c, &h).await {
        Ok(w) => w,
        Err(e) => return from_service(e),
    };
    let Ok(b) = serde_json::from_slice::<AskIn>(&body) else {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "Send {text, conversation?, about?}.",
        );
    };
    let ip = relay::client_ip(&h);
    let (t, busy) = match begin(
        &x.svc,
        &c,
        wallet,
        &b.text,
        b.conversation,
        b.about.as_deref(),
        ip,
    )
    .await
    {
        Ok(v) => v,
        Err(r) => return refuse(r.status, r.code, &r.words),
    };
    let (tx, rx) = mpsc::channel::<Event>(256);
    tokio::spawn(engine::run(x.svc.clone(), c.clone(), t, tx, busy));
    let s = futures_util::stream::unfold(rx, |mut rx| async move {
        let e = rx.recv().await?;
        let mut data = e.data();
        crate::community::names::scrub_json(&mut data);
        let ev = SseEvent::default()
            .event(e.name())
            .data(serde_json::to_string(&data).unwrap_or_default());
        Some((Ok::<_, Infallible>(ev), rx))
    });
    no_store(Sse::new(s).keep_alive(KeepAlive::default()).into_response())
}

/// Why an ask couldn't start: the HTTP status, the refusal's code and its
/// words (as POST /ask answers them; the Telegram bot says the words).
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub status: StatusCode,
    pub code: &'static str,
    pub words: String,
}

fn refused(status: StatusCode, code: &'static str, words: impl Into<String>) -> Refused {
    Refused {
        status,
        code,
        words: words.into(),
    }
}

fn refused_of(e: ServiceError) -> Refused {
    match e {
        ServiceError::BadToken(_) => refused(
            StatusCode::UNAUTHORIZED,
            "signed_out",
            "Sign in with your wallet first.",
        ),
        ServiceError::Scope(m) => refused(StatusCode::FORBIDDEN, "origin", m),
        ServiceError::Conflict(m) => refused(StatusCode::SERVICE_UNAVAILABLE, "chain", m),
        ServiceError::NotFound(m) => refused(StatusCode::NOT_FOUND, "not_found", m),
        ServiceError::BadRequest(m) => refused(StatusCode::BAD_REQUEST, "bad_request", m),
        e => {
            tracing::warn!(error = %mb_perceive::solana::rpc::strip_url(&format!("{e:?}")), "ask: a request failed");
            refused(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "Something went wrong inside the brain.",
            )
        }
    }
}

/// Everything an ask is checked for before it runs, for `wallet` (signed in
/// on the site, or linked to a Telegram chat) asking `text` from `ip` (the
/// visitor the rate counts): the question, the mode, the model, one ask at a
/// time, the visitor's rate, the wallet's allowance, the site's asks and
/// budget; then the turn is reserved and counted. The turn to run and the
/// wallet's hold on its one ask, or why not.
pub async fn begin(
    svc: &Service,
    c: &Arc<Community>,
    wallet: String,
    text: &str,
    conversation: Option<i64>,
    about: Option<&str>,
    ip: String,
) -> Result<(Turn, super::Busy), Refused> {
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err(refused(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "Write a question first.",
        ));
    }
    if text.chars().count() > MAX_CHARS {
        return Err(refused(
            StatusCode::FORBIDDEN,
            "too_long",
            format!("Questions can be at most {MAX_CHARS} characters."),
        ));
    }
    let about = match about.map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) if is_address(a) => Some(a.to_string()),
        Some(_) => {
            return Err(refused(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "That coin's address isn't a Solana address.",
            ));
        }
        None => None,
    };
    let st = settings::load(&svc.store.pg)
        .await
        .map(|s| AskSettings::from_settings(&s))
        .map_err(|e| refused_of(ServiceError::Internal(e)))?;
    if let Some(why) = quota::mode_why(&st, &wallet) {
        return Err(refused(StatusCode::FORBIDDEN, why.code, why.words));
    }
    if !svc.chat.configured() {
        return Err(refused(
            StatusCode::SERVICE_UNAVAILABLE,
            "off",
            "Ask the Brain can't reach its model right now.",
        ));
    }
    let Some(busy) = c.ask.take(&wallet) else {
        return Err(refused(
            StatusCode::CONFLICT,
            "busy",
            "This wallet already has a question running; wait for its answer.",
        ));
    };
    if c.ask.allow(&ip, std::time::Instant::now()).is_err() {
        return Err(refused(
            StatusCode::TOO_MANY_REQUESTS,
            "rate",
            "That's a lot of questions in a few minutes; try again in a little while.",
        ));
    }
    let now = c.now();
    let a = quota::ensure(svc, c, &st, &wallet, now)
        .await
        .map_err(refused_of)?;
    let allowance = quota::effective(a.allowance, st.is_tester(&wallet), st.tester_asks);
    if allowance <= 0 {
        return Err(refused(
            StatusCode::FORBIDDEN,
            "not_holder",
            a.why.as_deref().unwrap_or("This wallet has no asks today."),
        ));
    }
    let title = clean(&text, 60);
    let pg = &svc.store.pg;
    let conversation_id =
        match store::conversation_for(pg, &wallet, conversation, &title, now).await {
            Ok(Some(id)) => id,
            Ok(None) => {
                return Err(refused(
                    StatusCode::NOT_FOUND,
                    "not_found",
                    "No such conversation.",
                ));
            }
            Err(e) => return Err(refused_of(ServiceError::Internal(e))),
        };
    let reserved = store::reserve(
        pg,
        &store::NewTurn {
            day: super::day_of(now),
            wallet: &wallet,
            conversation: conversation_id,
            question: &text,
            about: about.as_deref(),
            model: &st.model,
            now,
            allowance,
            site_cap: st.daily_asks,
            // What asks under way hold counts as spent.
            usd_cap: st.daily_usd - c.spend.held(crate::community::spend::Budget::Ask),
        },
    )
    .await;
    let resets = "It resets at 00:00 UTC.";
    if !matches!(reserved, Ok(store::Reserved::Turn(_))) && conversation.is_none() {
        // The new conversation never got a turn.
        let _ = store::delete_conversation(pg, conversation_id, &wallet).await;
    }
    let turn = match reserved {
        Ok(store::Reserved::Turn(t)) => t,
        Ok(store::Reserved::WalletLimit) => {
            return Err(refused(
                StatusCode::FORBIDDEN,
                "wallet_limit",
                format!(
                    "This wallet has used today's {allowance} ask{}. {resets}",
                    if allowance == 1 { "" } else { "s" }
                ),
            ));
        }
        Ok(store::Reserved::SiteLimit) => {
            return Err(refused(
                StatusCode::FORBIDDEN,
                "site_limit",
                format!("Ask the Brain has answered all of today's questions site-wide. {resets}"),
            ));
        }
        Ok(store::Reserved::Budget) => {
            return Err(refused(
                StatusCode::FORBIDDEN,
                "budget",
                format!("Ask the Brain's site-wide budget for today is used up. {resets}"),
            ));
        }
        Err(e) => return Err(refused_of(ServiceError::Internal(e))),
    };
    let title = if conversation.is_some() {
        store::conversation(pg, conversation_id, &a.wallet)
            .await
            .ok()
            .flatten()
            .map(|c| c.title)
            .unwrap_or(title)
    } else {
        title
    };
    Ok((
        Turn {
            wallet,
            conversation: conversation_id,
            turn,
            title,
            question: text,
            about,
            ip,
            settings: st,
            held: a.held,
            staked: a.staked,
        },
        busy,
    ))
}

async fn list(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let Some(c) = x.c.clone() else {
        return refuse(
            StatusCode::NOT_FOUND,
            "off",
            "Ask the Brain is off on this brain.",
        );
    };
    let wallet = match siws::require_session(&x.svc, &c, &h).await {
        Ok(w) => w,
        Err(e) => return from_service(e),
    };
    match store::conversations(&x.svc.store.pg, &wallet, 50).await {
        Ok(v) => {
            let v: Vec<Value> = v
                .iter()
                .map(|r| json!({"id": r.id, "title": r.title, "updated_at": r.updated_at.timestamp_millis(), "turns": r.turns}))
                .collect();
            no_store(Json(json!({"conversations": v})).into_response())
        }
        Err(e) => from_service(ServiceError::Internal(e)),
    }
}

/// A stored turn's charts: an array (one chart stored before there could be
/// two is wrapped), or none.
pub fn charts_of(v: Option<&Value>) -> Value {
    match v {
        Some(Value::Array(a)) => Value::Array(a.clone()),
        Some(o @ Value::Object(_)) => json!([o]),
        _ => json!([]),
    }
}

/// A turn as the holder sees it; one left running for ten minutes (the
/// brain restarted part way) reads as interrupted. Its acquisitions show
/// their state now (`acq`: by id).
fn turn_json(
    t: &store::TurnRow,
    now: chrono::DateTime<Utc>,
    acq: &std::collections::HashMap<i64, Value>,
) -> Value {
    let stale = t.state == "running" && now - t.at > chrono::Duration::minutes(10);
    let acquiring: Vec<Value> = t
        .acquisitions
        .iter()
        .filter_map(|id| acq.get(id).cloned())
        .collect();
    json!({
        "id": t.id, "at": t.at.timestamp_millis(), "question": t.question, "about": t.about,
        "answer": t.answer, "evidence": t.evidence, "flagged": t.flagged, "held_back": t.held_back,
        "charts": charts_of(t.chart.as_ref()),
        "sources": engine::sources_in(&t.evidence),
        "state": if stale { "failed" } else { t.state.as_str() },
        "error": if stale { Some("This answer was interrupted.".to_string()) } else { t.error.clone() },
        "acquiring": acquiring,
        "suggest_ballot": engine::suggest_json(t.suggest_ballot.as_deref()),
        "stake_to_fetch": super::acquire::stake_json(t.stake_note.as_deref()),
    })
}

async fn one(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    let Some(c) = x.c.clone() else {
        return refuse(
            StatusCode::NOT_FOUND,
            "off",
            "Ask the Brain is off on this brain.",
        );
    };
    let wallet = match siws::require_session(&x.svc, &c, &h).await {
        Ok(w) => w,
        Err(e) => return from_service(e),
    };
    let pg = &x.svc.store.pg;
    let conv = match store::conversation(pg, id, &wallet).await {
        Ok(Some(c)) => c,
        Ok(None) => return refuse(StatusCode::NOT_FOUND, "not_found", "No such conversation."),
        Err(e) => return from_service(ServiceError::Internal(e)),
    };
    let turns = match store::turns(pg, conv.id, &wallet).await {
        Ok(t) => t,
        Err(e) => return from_service(ServiceError::Internal(e)),
    };
    let ids: Vec<i64> = turns
        .iter()
        .flat_map(|t| t.acquisitions.iter().copied())
        .collect();
    let acq: std::collections::HashMap<i64, Value> = match store::acquisitions_by_id(pg, &ids).await
    {
        Ok(v) => v.iter().map(|a| (a.id, super::acquire::item(a))).collect(),
        Err(e) => return from_service(ServiceError::Internal(e)),
    };
    no_store(
        Json(json!({"id": conv.id, "title": conv.title, "updated_at": conv.updated_at.timestamp_millis(),
                    "turns": turns.iter().map(|t| turn_json(t, c.now(), &acq)).collect::<Vec<_>>()}))
        .into_response(),
    )
}

#[derive(Deserialize)]
struct InsightsQ {
    days: Option<i64>,
}

/// The owner's insights: the owner token as a bearer token only (a session
/// cookie never opens it).
async fn insights(State(x): State<Ctx>, h: HeaderMap, q: Query<InsightsQ>) -> Response {
    let bearer = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    if x.svc.caller(bearer) != Caller::Owner {
        return refuse(
            StatusCode::FORBIDDEN,
            "owner",
            "Only the brain's owner can read Ask's insights.",
        );
    }
    let Some(c) = x.c.clone() else {
        return refuse(
            StatusCode::NOT_FOUND,
            "off",
            "Ask the Brain is off on this brain.",
        );
    };
    let days = q.days.unwrap_or(7);
    if !(1..=super::learn::MAX_DAYS).contains(&days) {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            &format!("days: 1 to {}", super::learn::MAX_DAYS),
        );
    }
    match super::learn::insights(&x.svc.store.pg, days, c.now()).await {
        Ok(v) => no_store(Json(v).into_response()),
        Err(e) => from_service(ServiceError::Internal(e)),
    }
}

async fn delete(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    let Some(c) = x.c.clone() else {
        return refuse(
            StatusCode::NOT_FOUND,
            "off",
            "Ask the Brain is off on this brain.",
        );
    };
    if let Err(e) = siws::check_post(&c, &h) {
        return from_service(e);
    }
    let wallet = match siws::require_session(&x.svc, &c, &h).await {
        Ok(w) => w,
        Err(e) => return from_service(e),
    };
    match store::delete_own_conversation(&x.svc.store.pg, id, &wallet, c.now()).await {
        Ok(store::Deleted::Yes) => no_store(Json(json!({"deleted": true})).into_response()),
        Ok(store::Deleted::NotFound) => {
            refuse(StatusCode::NOT_FOUND, "not_found", "No such conversation.")
        }
        Ok(store::Deleted::Answering) => refuse(
            StatusCode::CONFLICT,
            "busy",
            "The brain is still answering a question in this conversation; delete it once the answer is in.",
        ),
        Err(e) => from_service(ServiceError::Internal(e)),
    }
}
