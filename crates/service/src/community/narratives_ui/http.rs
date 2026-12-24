//! The narratives' surfaces' routes (merged into the community router):
//!
//! - `GET /api/community/narratives/alerts?hours=48`: the emerging-trend
//!   alerts (`mb-narrative-alerts/1`), newest first, with the rule in words.
//! - `GET /api/community/owner/narrative-alerts` (owner token as Bearer):
//!   every alert, taken-down ones too.
//! - `POST /api/community/owner/narrative-alerts/{id}/remove` (owner; JSON;
//!   this site's Origin if one is sent): takes one down from the site (its
//!   posts are taken down with `mb alerts` like the others).

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use chrono::Duration;
use mb_store::community_narratives_ui as store;
use serde::Deserialize;
use serde_json::json;

use super::{UiCfg, alerts};
use crate::community::{Community, siws};
use crate::{Caller, Service, ServiceError};

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

/// The longest window the public list takes (a week).
pub const MAX_HOURS: i64 = 168;

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    Router::new()
        .route("/api/community/narratives/alerts", get(public_list))
        .route("/api/community/owner/narrative-alerts", get(owner_list))
        .route(
            "/api/community/owner/narrative-alerts/{id}/remove",
            post(owner_remove).layer(DefaultBodyLimit::max(1024)),
        )
        .with_state(Ctx { svc, c })
}

fn cache(mut r: Response, rule: &'static str) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(rule));
    r
}

fn refuse(status: StatusCode, code: &str, words: &str) -> Response {
    cache(
        (status, Json(json!({"error": words, "code": code}))).into_response(),
        "no-store",
    )
}

fn off() -> Response {
    refuse(
        StatusCode::NOT_FOUND,
        "off",
        "Narratives are off on this brain.",
    )
}

fn internal(e: impl std::fmt::Display) -> Response {
    tracing::warn!(error = %e, "narratives: a request failed");
    refuse(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "Something went wrong inside the brain.",
    )
}

#[derive(Deserialize)]
struct HoursQ {
    hours: Option<i64>,
}

async fn public_list(State(x): State<Ctx>, Query(q): Query<HoursQ>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let hours = q.hours.unwrap_or(48).clamp(1, MAX_HOURS);
    let cfg = match UiCfg::load(&x.svc).await {
        Ok(c) => c,
        Err(e) => return internal(format!("{e:#}")),
    };
    match store::alerts_since(&x.svc.store.pg, c.now() - Duration::hours(hours), false, 50).await {
        Ok(v) => cache(
            Json(json!({
                "format": "mb-narrative-alerts/1",
                "hours": hours,
                "on": cfg.alerts,
                "rule": alerts::rule_words(&cfg),
                "alerts": v.iter().map(alerts::alert_json).collect::<Vec<_>>(),
                "sources": ["solana"],
            }))
            .into_response(),
            "public, max-age=30",
        ),
        Err(e) => internal(format!("{e:#}")),
    }
}

fn owner(x: &Ctx, h: &HeaderMap) -> Result<Arc<Community>, Response> {
    let bearer = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    if x.svc.caller(bearer) != Caller::Owner {
        return Err(refuse(
            StatusCode::FORBIDDEN,
            "owner",
            "Only the brain's owner can do this.",
        ));
    }
    x.c.clone().ok_or_else(off)
}

async fn owner_list(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let c = match owner(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match store::alerts_since(&x.svc.store.pg, c.now() - Duration::days(90), true, 500).await {
        Ok(v) => cache(
            Json(json!({"alerts": v.iter().map(alerts::alert_json).collect::<Vec<_>>()}))
                .into_response(),
            "no-store",
        ),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn owner_remove(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    let c = match owner(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let json = h
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if !json {
        return refuse(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "bad_request",
            "Send JSON.",
        );
    }
    if let Err(e) = siws::check_owner_origin(&c, &h) {
        return match e {
            ServiceError::Scope(m) => refuse(StatusCode::FORBIDDEN, "origin", &m),
            e => internal(format!("{e:?}")),
        };
    }
    match store::remove_alert(&x.svc.store.pg, id, c.now()).await {
        Ok(true) => cache(Json(json!({"removed": true})).into_response(), "no-store"),
        Ok(false) => refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "No such alert, or it was taken down already.",
        ),
        Err(e) => internal(format!("{e:#}")),
    }
}
