//! The drawn narratives' routes (merged into the community router):
//!
//! Public (GET; kept 30 s and built once at a time on the public reads'
//! own pool, `community::reads`, threat model TM-51):
//! - `/api/community/narratives/movement?days=7` (1–28): each narrative
//!   against the window before (`mb-narratives-movement/1`, `movement`).
//! - `/api/community/narratives/weather?days=28` (7–56): each big
//!   narrative's share of Pump's people by the day (`mb-narratives-weather/1`).
//!
//! Anyone (POST, JSON from this site's Origin, no session needed):
//! - `/api/community/narratives/tags/{slug}/share {}`: today's card for the
//!   narrative (`card`), made the first time it is asked for →
//!   `{share: {id, url, image, link}, existing, title, line}`. A card to
//!   make counts against the visitor (`CARDS_PER_VISITOR` in 10 minutes,
//!   429 `visitor_limit`); one the owner took down today answers 410
//!   `taken_down`; one being made by another request 429 `share_busy`.
//!
//! Refusals are JSON `{error, code}`.

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{card, movement, weather};
use crate::Service;
use crate::community::{Community, relay, siws};

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

const SMALL: usize = 4 * 1024;

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    Router::new()
        .route("/api/community/narratives/movement", get(movement_view))
        .route("/api/community/narratives/weather", get(weather_view))
        .route(
            "/api/community/narratives/tags/{slug}/share",
            post(share).layer(DefaultBodyLimit::max(SMALL)),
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
    tracing::warn!(error = %e, "narratives: a drawing's request failed");
    refuse(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "Something went wrong inside the brain.",
    )
}

fn public(v: Value) -> Response {
    cache(Json(v).into_response(), "public, max-age=30")
}

#[derive(Deserialize)]
struct DaysQ {
    days: Option<i64>,
}

async fn movement_view(State(x): State<Ctx>, Query(q): Query<DaysQ>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let days = q.days.unwrap_or(7).clamp(1, 28);
    let svc = c.reads.svc(&x.svc);
    let v = c
        .reads
        .answers
        .get_or(format!("narratives:movement:{days}"), || async {
            let mut v = movement::movement(&svc, days, c.now()).await?;
            crate::community::narr_views::measures::movement(&svc, &mut v, days, c.now()).await?;
            anyhow::Ok(v)
        });
    match v.await {
        Ok(v) => public(v),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn weather_view(State(x): State<Ctx>, Query(q): Query<DaysQ>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let days = q.days.unwrap_or(weather::DEFAULT_DAYS).clamp(7, 56);
    let svc = c.reads.svc(&x.svc);
    let v = c
        .reads
        .answers
        .get_or(format!("narratives:weather:{days}"), || {
            weather::weather(&svc, days, c.now())
        });
    match v.await {
        Ok(v) => public(v),
        Err(e) => internal(format!("{e:#}")),
    }
}

/// A wait in words: "a minute", "4 minutes".
fn minutes(wait: std::time::Duration) -> String {
    match wait.as_secs().div_ceil(60).max(1) {
        1 => "a minute".to_string(),
        n => format!("{n} minutes"),
    }
}

/// A slug as a URL may carry one.
fn slug_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= crate::community::narratives::tags::SLUG_MAX
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

async fn share(State(x): State<Ctx>, h: HeaderMap, Path(slug): Path<String>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    if let Err(e) = siws::check_post(&c, &h) {
        let why = match e {
            crate::ServiceError::Scope(m) => m,
            _ => "Send JSON from this site.".to_string(),
        };
        return refuse(StatusCode::FORBIDDEN, "origin", &why);
    }
    if !slug_ok(&slug) {
        return refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "No narrative has that address.",
        );
    }
    let made = match card::make(&x.svc, &c, &slug, &relay::client_ip(&h)).await {
        Ok(m) => m,
        Err(e) => return internal(format!("{e:#}")),
    };
    match made {
        Ok((r, existing)) => {
            let site = crate::community::social::site_url(&c);
            let mut s = crate::community::social::share::summary_json(&r, false);
            s["link"] = json!(format!("{site}/s/{}", r.id));
            cache(
                Json(json!({
                    "share": s,
                    "existing": existing,
                    "title": r.snapshot["title"],
                    "line": r.snapshot["headline"]["line"],
                }))
                .into_response(),
                "no-store",
            )
        }
        Err(card::Refusal::NotFound) => refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "No narrative has that address.",
        ),
        Err(card::Refusal::Quiet) => refuse(
            StatusCode::CONFLICT,
            "quiet",
            "Nobody took part in this narrative this week, so there's no card to share yet.",
        ),
        Err(card::Refusal::Limit) => refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "share_limit",
            "Today's narrative cards are all made. Try again after 00:00 UTC.",
        ),
        Err(card::Refusal::TakenDown) => refuse(
            StatusCode::GONE,
            "taken_down",
            "The site's owner took down today's card for this narrative, so it can't be shared again today. A new card can be made after 00:00 UTC.",
        ),
        Err(card::Refusal::Visitor(wait)) => refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "visitor_limit",
            &format!(
                "You've asked for several narrative cards in a few minutes. Try again in {}.",
                minutes(wait)
            ),
        ),
        Err(card::Refusal::Making) => refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "share_busy",
            "This card is being made right now. Try again in a few seconds.",
        ),
        Err(card::Refusal::Screened(why)) => refuse(StatusCode::CONFLICT, "share_refused", &why),
        Err(card::Refusal::Unchecked { busy, why }) => refuse(
            if busy {
                StatusCode::TOO_MANY_REQUESTS
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            },
            "share_unchecked",
            &why,
        ),
    }
}
