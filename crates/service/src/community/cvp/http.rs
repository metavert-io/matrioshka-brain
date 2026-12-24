//! Culture vs Pump's route (merged into the community router):
//!
//! - `GET /api/community/narratives/culture?days=7` (public): the page
//!   (`mb-culture-vs-pump/1`): every trend the radar saw in the window
//!   beside the narrative it links to, the linked narratives with their
//!   culture match and quadrant, each source's record, the formula in words.
//!   Kept 30 s, built once at a time, on the public reads' pool (TM-51,
//!   `community::reads`). 404 when the community edition is off.

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::Deserialize;
use serde_json::json;

use crate::Service;
use crate::community::Community;

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    Router::new()
        .route("/api/community/narratives/culture", get(page))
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

#[derive(Deserialize)]
struct DaysQ {
    days: Option<i64>,
}

async fn page(State(x): State<Ctx>, Query(q): Query<DaysQ>) -> Response {
    let Some(c) = x.c.clone() else {
        return refuse(
            StatusCode::NOT_FOUND,
            "off",
            "Narratives are off on this brain.",
        );
    };
    let days = q.days.unwrap_or(7).clamp(1, 28);
    let svc = c.reads.svc(&x.svc);
    let v = c
        .reads
        .answers
        .get_or(format!("narratives:culture:{days}"), || {
            super::page(&svc, days, c.now())
        });
    match v.await {
        Ok(v) => cache(Json(v).into_response(), "public, max-age=30"),
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "culture vs pump: a request failed");
            refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "Something went wrong inside the brain.",
            )
        }
    }
}
