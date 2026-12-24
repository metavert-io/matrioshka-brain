//! The look-back's owner routes (merged into the community router; the
//! owner token as `Authorization: Bearer`, never a cookie; a POST needs JSON
//! and, if it sends an Origin, this site's). Refusals are JSON `{error, code}`.
//!
//! - `GET /api/community/owner/narratives/backfill`: the status
//!   (`mb-backfill/1`).
//! - `GET /api/community/owner/narratives/backfill/plan?days=14`: what a
//!   look-back over `days` would read and cost (`mb-backfill-plan/1`); a dry
//!   run, nothing written.
//! - `POST /api/community/owner/narratives/backfill/start {days}`: starts it
//!   (or resumes a stopped one, or extends a finished one); the status.
//! - `POST /api/community/owner/narratives/backfill/stop {}`: stops it (its
//!   progress stays); the status.

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::community::{Community, siws};
use crate::{Caller, Service, ServiceError};

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

const BASE: &str = "/api/community/owner/narratives/backfill";

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    let small = || DefaultBodyLimit::max(4 * 1024);
    Router::new()
        .route(BASE, get(status))
        .route(&format!("{BASE}/plan"), get(plan))
        .route(&format!("{BASE}/start"), post(start).layer(small()))
        .route(&format!("{BASE}/stop"), post(stop).layer(small()))
        .with_state(Ctx { svc, c })
}

fn refuse(status: StatusCode, code: &str, words: &str) -> Response {
    no_store((status, Json(json!({"error": words, "code": code}))).into_response())
}

fn no_store(mut r: Response) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

fn internal(e: impl std::fmt::Display) -> Response {
    tracing::warn!(error = %e, "narratives look-back: a request failed");
    refuse(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "Something went wrong inside the brain.",
    )
}

fn ok(v: Value) -> Response {
    no_store(Json(v).into_response())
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
    x.c.clone().ok_or_else(|| {
        refuse(
            StatusCode::NOT_FOUND,
            "off",
            "Narratives are off on this brain.",
        )
    })
}

fn owner_post(x: &Ctx, h: &HeaderMap) -> Result<Arc<Community>, Response> {
    let c = owner(x, h)?;
    let json = h
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if !json {
        return Err(refuse(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "bad_request",
            "Send JSON.",
        ));
    }
    siws::check_owner_origin(&c, h).map_err(|e| match e {
        ServiceError::Scope(m) => refuse(StatusCode::FORBIDDEN, "origin", &m),
        e => internal(format!("{e:?}")),
    })?;
    Ok(c)
}

#[derive(Deserialize)]
struct DaysQ {
    days: Option<i64>,
}

fn days_ok(d: Option<i64>) -> Result<i64, Response> {
    let d = d.unwrap_or(super::DEFAULT_DAYS);
    if (1..=super::MAX_DAYS).contains(&d) {
        Ok(d)
    } else {
        Err(refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            &format!("days: 1 to {}", super::MAX_DAYS),
        ))
    }
}

async fn status(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let c = match owner(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match super::status(&x.svc, &c).await {
        Ok(v) => ok(v),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn plan(State(x): State<Ctx>, h: HeaderMap, Query(q): Query<DaysQ>) -> Response {
    let c = match owner(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let days = match days_ok(q.days) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match super::plan(&x.svc, &c, days).await {
        Ok(v) => ok(v),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn start(State(x): State<Ctx>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    let c = match owner_post(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let Ok(b) = serde_json::from_slice::<DaysQ>(&body) else {
        return refuse(StatusCode::BAD_REQUEST, "bad_request", "Send {days}.");
    };
    let days = match days_ok(b.days) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match super::start_run(&x.svc, &c, days, "owner").await {
        Ok(Ok(_)) => match super::status(&x.svc, &c).await {
            Ok(v) => ok(v),
            Err(e) => internal(format!("{e:#}")),
        },
        Ok(Err(why)) => refuse(StatusCode::CONFLICT, "refused", &why),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn stop(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let c = match owner_post(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match super::stop_run(&x.svc, &c).await {
        Ok(Some(_)) => match super::status(&x.svc, &c).await {
            Ok(v) => ok(v),
            Err(e) => internal(format!("{e:#}")),
        },
        Ok(None) => refuse(StatusCode::CONFLICT, "refused", "No look-back is running."),
        Err(e) => internal(format!("{e:#}")),
    }
}
