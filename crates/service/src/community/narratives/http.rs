//! The narratives' routes (merged into the community router):
//!
//! Public (GET, cached briefly):
//! - `/api/community/narratives?days=7`: the ranking (`mb-narratives/1`;
//!   each narrative's coins by substance class, `substance::views::ranking`;
//!   its culture match, `cvp::ranking`).
//! - `/api/community/narratives/tags`: the active tags (`mb-tags/1`).
//! - `/api/community/narratives/tags/{slug}`: a tag's page (`mb-narrative/1`;
//!   a merged tag answers with `merged_into`; its coins carry their
//!   substance class, `substance::views::tag_coins`).
//! - `/api/community/narratives/coins/{mint}`: a coin's narrative
//!   (`mb-coin-narrative/1`; 404 until it has been read).
//! - `/api/community/narratives/market`: Pump against the market's sectors
//!   (`mb-narratives-market/1`).
//!
//! Owner (the owner token as `Authorization: Bearer`, never a cookie; a POST
//! needs JSON and, if it sends an Origin, this site's):
//! - `GET /api/community/owner/tags` (`mb-tags-owner/1`).
//! - `POST /api/community/owner/tags {label, description, parent | color}`:
//!   a new tag.
//! - `POST /api/community/owner/tags/{slug} {label?, description?, aliases?,
//!   parent?, color?}`: an edit (a rename keeps the slug).
//! - `POST …/tags/{slug}/merge {into}`, `…/retire {}`, `…/restore {}`,
//!   `…/accept {}` (a tag the model made, waiting for review: it shows),
//!   `…/lock {}`, `…/unlock {}` (a locked tag gets nothing more from the
//!   model).
//! - `POST …/tags/proposals/{id}/accept {}`, `…/dismiss {}`.
//!
//! Refusals are JSON `{error, code}`.

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use mb_store::community_narratives as store;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{market, tags, views};
use crate::community::{Community, siws};
use crate::{Caller, Service, ServiceError};

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

const SMALL: usize = 16 * 1024;

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    let small = || DefaultBodyLimit::max(SMALL);
    Router::new()
        .route("/api/community/narratives", get(ranking))
        .route("/api/community/narratives/tags", get(tag_list))
        .route("/api/community/narratives/tags/{slug}", get(tag_page))
        .route("/api/community/narratives/coins/{mint}", get(coin))
        .route("/api/community/narratives/market", get(market_view))
        .route(
            "/api/community/owner/tags",
            get(owner_list).post(owner_create).layer(small()),
        )
        .route(
            "/api/community/owner/tags/{slug}",
            post(owner_edit).layer(small()),
        )
        .route(
            "/api/community/owner/tags/{slug}/{action}",
            post(owner_action).layer(small()),
        )
        .route(
            "/api/community/owner/tags/proposals/{id}/{action}",
            post(owner_proposal).layer(small()),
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

fn public(v: Value) -> Response {
    cache(Json(v).into_response(), "public, max-age=30")
}

#[derive(Deserialize)]
struct DaysQ {
    days: Option<i64>,
    /// the sizes: people (default), volume, pool_sol or graduations.
    by: Option<String>,
}

async fn ranking(State(x): State<Ctx>, Query(q): Query<DaysQ>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    // Kept a while, built once at a time, on the public reads' pool (TM-51).
    let days = q.days.unwrap_or(7).clamp(1, 28);
    let Ok(by) = crate::community::narr_views::By::from_query(q.by.as_deref()) else {
        return crate::community::narr_views::http::bad_by();
    };
    let v = crate::community::narr_views::http::cached_ranking(&x.svc, &c, days, by);
    match v.await {
        Ok(v) => public(v),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn tag_list(State(x): State<Ctx>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let svc = c.reads.svc(&x.svc);
    let v = c
        .reads
        .answers
        .get_or("narratives:tags".into(), || views::tag_list(&svc));
    match v.await {
        Ok(v) => public(v),
        Err(e) => internal(format!("{e:#}")),
    }
}

/// A slug as a URL may carry one (anything else is no tag).
fn slug_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= tags::SLUG_MAX
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

async fn tag_page(State(x): State<Ctx>, Path(slug): Path<String>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    if !slug_ok(&slug) {
        return refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "No tag has that address.",
        );
    }
    let svc = c.reads.svc(&x.svc);
    let v = c
        .reads
        .answers
        .get_or(format!("narratives:tag:{slug}"), || async {
            Ok::<_, anyhow::Error>(match views::tag(&svc, &slug, c.now()).await? {
                Some(mut v) => {
                    crate::community::substance::views::tag_coins(&svc, &mut v).await;
                    v
                }
                None => Value::Null,
            })
        });
    match v.await.map(|v| Some(v).filter(|v| !v.is_null())) {
        Ok(Some(v)) => public(v),
        Ok(None) => refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "No tag has that address.",
        ),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn coin(State(x): State<Ctx>, Path(mint): Path<String>) -> Response {
    if x.c.is_none() {
        return off();
    }
    if !crate::community::is_address(&mint) {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "That isn't a coin's address.",
        );
    }
    match views::coin(&x.svc, &mint).await {
        Ok(Some(v)) => public(v),
        Ok(None) => refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "The brain hasn't read what this coin is about (it reads coins with real trading).",
        ),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn market_view(State(x): State<Ctx>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let svc = c.reads.svc(&x.svc);
    let v = c.reads.answers.get_or("narratives:market".into(), || {
        market::compare(&svc, c.now())
    });
    match v.await {
        Ok(v) => public(v),
        Err(e) => internal(format!("{e:#}")),
    }
}

// ---- owner ----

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

/// The owner's POST: the token, JSON, and this site's Origin if one is sent.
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

/// After an owner's change went through, the public pages' kept answers
/// (`community::reads`, kept 30 s) are forgotten, so a retired, renamed,
/// accepted or locked tag reads as changed at once.
fn fresh(c: &Community, r: Response) -> Response {
    if r.status().is_success() {
        c.reads.answers.clear();
    }
    r
}

fn changed(r: anyhow::Result<Result<store::Tag, String>>) -> Response {
    match r {
        Ok(Ok(t)) => cache(
            Json(
                json!({"tag": t.json(), "status": t.status, "description": t.description,
                        "aliases": t.aliases, "kind": t.kind}),
            )
            .into_response(),
            "no-store",
        ),
        Ok(Err(why)) => refuse(StatusCode::CONFLICT, "refused", &why),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn owner_list(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let c = match owner(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match views::owner(&x.svc, c.now()).await {
        Ok(v) => cache(Json(v).into_response(), "no-store"),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn owner_create(State(x): State<Ctx>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    let c = match owner_post(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let Ok(b) = serde_json::from_slice::<tags::CreateRequest>(&body) else {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "Send {label, description, parent} (a cultural tag) or {label, description, color} (a big narrative).",
        );
    };
    fresh(&c, changed(tags::create(&x.svc, &b).await))
}

async fn owner_edit(
    State(x): State<Ctx>,
    h: HeaderMap,
    Path(slug): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    let c = match owner_post(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let Ok(b) = serde_json::from_slice::<tags::EditRequest>(&body) else {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "Send {label?, description?, aliases?, parent?, color?}.",
        );
    };
    fresh(&c, changed(tags::edit(&x.svc, &slug, &b).await))
}

#[derive(Deserialize)]
struct MergeIn {
    into: String,
}

async fn owner_action(
    State(x): State<Ctx>,
    h: HeaderMap,
    Path((slug, action)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Response {
    let c = match owner_post(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let pg = &x.svc.store.pg;
    let words = |r: anyhow::Result<Result<store::Tag, store::TagRefusal>>| {
        r.map(|r| r.map_err(|e| tags::refusal_words(&e)))
    };
    let r = match action.as_str() {
        "merge" => {
            let Ok(b) = serde_json::from_slice::<MergeIn>(&body) else {
                return refuse(StatusCode::BAD_REQUEST, "bad_request", "Send {into}.");
            };
            changed(words(store::merge_tag(pg, &slug, &b.into, "owner").await))
        }
        "retire" => changed(words(store::retire_tag(pg, &slug, "owner").await)),
        "restore" => changed(words(store::restore_tag(pg, &slug, "owner").await)),
        "accept" => changed(tags::accept_pending(&x.svc, &slug).await),
        // TM-70: a locked tag gets nothing more from the model.
        "lock" | "unlock" => {
            let by = (action == "lock").then_some("owner");
            match store::lock_tag(pg, &slug, by).await {
                Ok(true) => cache(
                    Json(json!({"slug": slug, "locked": by.is_some()})).into_response(),
                    "no-store",
                ),
                Ok(false) => refuse(StatusCode::NOT_FOUND, "not_found", "No tag by that name."),
                Err(e) => internal(format!("{e:#}")),
            }
        }
        _ => refuse(StatusCode::NOT_FOUND, "not_found", "No such action."),
    };
    fresh(&c, r)
}

async fn owner_proposal(
    State(x): State<Ctx>,
    h: HeaderMap,
    Path((id, action)): Path<(i64, String)>,
) -> Response {
    let c = match owner_post(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let r = match action.as_str() {
        "accept" => changed(tags::accept(&x.svc, id).await),
        "dismiss" => match store::dismiss_proposal(&x.svc.store.pg, id, "owner").await {
            Ok(true) => cache(Json(json!({"dismissed": true})).into_response(), "no-store"),
            Ok(false) => refuse(StatusCode::CONFLICT, "refused", "That proposal isn't open."),
            Err(e) => internal(format!("{e:#}")),
        },
        _ => refuse(StatusCode::NOT_FOUND, "not_found", "No such action."),
    };
    fresh(&c, r)
}
