//! The Telegram link's routes (merged into the community router):
//!
//! - `GET /api/community/telegram` (session optional): the bot (on or off,
//!   its username and link) and, signed in, the wallet's own link.
//! - `POST /api/community/telegram/code {}` (session, JSON + Origin): a new
//!   linking code for the wallet (ten minutes, one use) with the command to
//!   send and the bot's link that sends it; at most ten a day.
//! - `POST /api/community/telegram/unlink {}` (session, JSON + Origin).
//!
//! Refusals are JSON `{error, code}`: `signed_out` (401), `origin` (403),
//! `bot_off` (503), `code_limit` (429), `off` (404), `internal` (500).

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use mb_store::community_watch as store;
use serde_json::{Value, json};

use super::{FORMAT, bot_info, link};
use crate::community::{Community, siws};
use crate::{Service, ServiceError};

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    let small = || DefaultBodyLimit::max(1024);
    Router::new()
        .route("/api/community/telegram", get(overview))
        .route("/api/community/telegram/code", post(code).layer(small()))
        .route(
            "/api/community/telegram/unlink",
            post(unlink).layer(small()),
        )
        .with_state(Ctx { svc, c })
}

fn no_store(mut r: Response) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

fn refuse(status: StatusCode, code: &str, words: &str) -> Response {
    no_store((status, Json(json!({"error": words, "code": code}))).into_response())
}

fn off() -> Response {
    refuse(
        StatusCode::NOT_FOUND,
        "off",
        "The Telegram bot is off on this brain.",
    )
}

fn internal(e: impl std::fmt::Display) -> Response {
    tracing::warn!(error = %e, "telegram: a request failed");
    refuse(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "Something went wrong inside the brain.",
    )
}

fn from_service(e: ServiceError) -> Response {
    match e {
        ServiceError::BadToken(_) => refuse(
            StatusCode::UNAUTHORIZED,
            "signed_out",
            "Sign in with your wallet first.",
        ),
        ServiceError::Scope(m) => refuse(StatusCode::FORBIDDEN, "origin", &m),
        e => internal(format!("{e:?}")),
    }
}

fn link_json(l: &store::Link) -> Value {
    json!({"at": l.linked_at.timestamp_millis(), "username": l.username,
           "dm_paused": l.dm_paused_at.is_some()})
}

async fn overview(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let wallet = siws::session(&x.svc, &c, &h).await;
    let linked = match &wallet {
        Some(w) => match store::link_of_wallet(&x.svc.store.pg, w).await {
            Ok(l) => l.as_ref().map(link_json),
            Err(e) => return internal(e),
        },
        None => None,
    };
    no_store(
        Json(json!({
            "format": FORMAT,
            "bot": bot_info(&x.svc, &c).await,
            "signed_in": wallet.is_some(),
            "linked": linked,
        }))
        .into_response(),
    )
}

/// The signed-in wallet for a POST.
async fn wallet_post(x: &Ctx, h: &HeaderMap) -> Result<(Arc<Community>, String), Response> {
    let c = x.c.clone().ok_or_else(off)?;
    siws::check_post(&c, h).map_err(from_service)?;
    let w = siws::require_session(&x.svc, &c, h)
        .await
        .map_err(from_service)?;
    Ok((c, w))
}

async fn code(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let (c, w) = match wallet_post(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let bot = bot_info(&x.svc, &c).await;
    if bot["on"] != true {
        return refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "bot_off",
            "The Telegram bot is off for now, so there's nothing to link to yet.",
        );
    }
    match link::make(&x.svc, &c, &w).await {
        Ok(Some((code, expires))) => {
            let deep = bot["username"]
                .as_str()
                .map(|u| format!("https://t.me/{u}?start={code}"));
            no_store(
                Json(json!({
                    "code": link::shown(&code),
                    "command": format!("/link {code}"),
                    "deep_link": deep,
                    "expires_at": expires.timestamp_millis(),
                    "bot": bot,
                }))
                .into_response(),
            )
        }
        Ok(None) => refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "code_limit",
            &format!(
                "This wallet made {} linking codes today, the most a day. It resets at 00:00 UTC.",
                link::PER_DAY
            ),
        ),
        Err(e) => internal(e),
    }
}

async fn unlink(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let (_, w) = match wallet_post(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    match store::unlink_wallet(&x.svc.store.pg, &w).await {
        Ok(chat) => no_store(Json(json!({"unlinked": chat.is_some()})).into_response()),
        Err(e) => internal(e),
    }
}
