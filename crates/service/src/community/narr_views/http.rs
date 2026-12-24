//! The routes (merged into the community router). Public GETs, kept 30 s
//! and built once at a time on the public reads' own pool
//! (`community::reads`, TM-51):
//!
//! - `/api/community/narratives/tags/{slug}/coins?days=7&by=people&top=30`:
//!   a narrative's coin treemap (`mb-narrative-coins/1`, `coins`);
//! - `/api/community/narratives/volume`: the volume reads' status
//!   (`mb-narratives-volume/1`: settings, today's calls, the latest reads,
//!   the method, the monthly credits at the latest pace).
//!
//! The ranking (`/api/community/narratives?by=`) and the movement carry
//! the measures through `measures` (hooks in their own routes).
//!
//! Refusals are JSON `{error, code}`.

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{By, coins, volume};
use crate::Service;
use crate::community::Community;

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    Router::new()
        .route(
            "/api/community/narratives/tags/{slug}/coins",
            get(coin_list),
        )
        .route("/api/community/narratives/volume", get(volume_status))
        .with_state(Ctx { svc, c })
}

fn cache(mut r: Response, rule: &'static str) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(rule));
    r
}

/// A refusal in JSON.
pub fn refuse(status: StatusCode, code: &str, words: &str) -> Response {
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
    tracing::warn!(error = %e, "narratives: a sized read failed");
    refuse(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "Something went wrong inside the brain.",
    )
}

/// The ranking's kept answer's key: by people as before (`narratives:7`),
/// another measure apart (`narratives:7:volume`).
pub fn ranking_key(days: i64, by: By) -> String {
    match by {
        By::People => format!("narratives:{days}"),
        b => format!("narratives:{days}:{}", b.as_str()),
    }
}

/// The ranking over `days` by `by` as every surface reads it (the route,
/// agents' `find narratives`): kept 30 s under [`ranking_key`] and built once
/// at a time on the public reads' own pool (TM-51), with each narrative's
/// measures, coins by substance class and culture match.
pub async fn cached_ranking(
    svc: &Service,
    c: &Arc<Community>,
    days: i64,
    by: By,
) -> anyhow::Result<Value> {
    let rsvc = c.reads.svc(svc);
    c.reads
        .answers
        .get_or(ranking_key(days, by), || async {
            let at = c.now();
            let mut v = crate::community::narratives::views::now(&rsvc, days, at).await?;
            super::measures::ranking(&rsvc, &mut v, by, days, at).await?;
            crate::community::substance::views::ranking(&rsvc, &mut v, at).await;
            crate::community::cvp::ranking(&rsvc, &mut v, at).await;
            anyhow::Ok(v)
        })
        .await
}

/// A `by` refused in a query.
pub fn bad_by() -> Response {
    refuse(StatusCode::BAD_REQUEST, "bad_request", super::BY_ERROR)
}

#[derive(Deserialize)]
struct CoinsQ {
    days: Option<i64>,
    by: Option<String>,
    top: Option<i64>,
}

fn slug_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= crate::community::narratives::tags::SLUG_MAX
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

async fn coin_list(
    State(x): State<Ctx>,
    Path(slug): Path<String>,
    Query(q): Query<CoinsQ>,
) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let Ok(by) = By::from_query(q.by.as_deref()) else {
        return bad_by();
    };
    if !slug_ok(&slug) {
        return refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "No narrative has that address.",
        );
    }
    let days = q.days.unwrap_or(7).clamp(1, 28);
    let top = q.top.unwrap_or(coins::TOP).clamp(1, coins::TOP_MAX);
    let svc = c.reads.svc(&x.svc);
    let v = c.reads.answers.get_or(
        format!("narratives:coins:{slug}:{days}:{}:{top}", by.as_str()),
        || async {
            Ok::<_, anyhow::Error>(
                coins::coins(&svc, &slug, days, by, top, c.now())
                    .await?
                    .unwrap_or(Value::Null),
            )
        },
    );
    match v.await {
        Ok(v) if v.is_null() => refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "No narrative has that address.",
        ),
        Ok(v) => cache(Json(v).into_response(), "public, max-age=30"),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn volume_status(State(x): State<Ctx>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let svc = c.reads.svc(&x.svc);
    let v = c
        .reads
        .answers
        .get_or("narratives:volume".into(), || volume::status(&svc, c.now()));
    match v.await {
        Ok(v) => cache(Json(v).into_response(), "public, max-age=30"),
        Err(e) => internal(format!("{e:#}")),
    }
}
