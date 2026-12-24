//! The radar's routes (merged into the community router):
//!
//! Public (GET, cached briefly):
//! - `/api/community/narratives/tags/{slug}/culture?days=30`: a tag's
//!   outside signals, Pump's participation by day, the order of events and
//!   each source's record (`mb-culture-tag/1`; 404 for no active tag).
//! - `/api/community/culture/trends?hours=48[&source=]`: trends with their
//!   tags (`mb-culture-trends/1`).
//! - `/api/community/culture`: the overview (`mb-culture/1`; built at most
//!   once a minute for every viewer, rebuilt after the owner's read or run).
//! - `/api/community/culture/memos?limit=10` (`mb-culture-memos/1`).
//! - `/api/community/culture/emerging?days=14` (`mb-culture-emerging/1`).
//!
//! Owner (the owner token as `Authorization: Bearer`; a POST needs JSON and,
//! if it sends an Origin, this site's):
//! - `POST /api/community/owner/culture/read {source, tag?}`: one read now,
//!   within its cap (a list; GDELT's and Wikipedia's series for `tag`).
//! - `POST /api/community/owner/culture/run {}`: the order of events and
//!   which signals lead, computed now (a memo when there is anything to
//!   judge).
//!
//! Refusals are JSON `{error, code}`.

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use chrono::Duration;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Cfg, leads, read, sources, views};
use crate::community::{Community, siws};
use crate::{Caller, Service, ServiceError};

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

const SMALL: usize = 4 * 1024;

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    let small = || DefaultBodyLimit::max(SMALL);
    Router::new()
        .route(
            "/api/community/narratives/tags/{slug}/culture",
            get(tag_culture),
        )
        .route("/api/community/culture", get(overview))
        .route("/api/community/culture/trends", get(trends))
        .route("/api/community/culture/memos", get(memos))
        .route("/api/community/culture/emerging", get(emerging))
        .route(
            "/api/community/owner/culture/read",
            post(owner_read).layer(small()),
        )
        .route(
            "/api/community/owner/culture/run",
            post(owner_run).layer(small()),
        )
        .route(
            "/api/community/owner/culture/hide",
            post(owner_hide).layer(small()),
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
        "The culture radar is off on this brain.",
    )
}

fn internal(e: impl std::fmt::Display) -> Response {
    tracing::warn!(error = %e, "culture: a request failed");
    refuse(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "Something went wrong inside the brain.",
    )
}

fn public(v: Value) -> Response {
    cache(Json(v).into_response(), "public, max-age=60")
}

/// A slug as a URL may carry one.
fn slug_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= crate::community::narratives::tags::SLUG_MAX
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

#[derive(Deserialize)]
struct DaysQ {
    days: Option<i64>,
}

async fn tag_culture(
    State(x): State<Ctx>,
    Path(slug): Path<String>,
    Query(q): Query<DaysQ>,
) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    if !slug_ok(&slug) {
        return refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "No tag has that address.",
        );
    }
    let days = q.days.unwrap_or(30).clamp(1, 90);
    let svc = c.reads.svc(&x.svc);
    let v = c
        .reads
        .answers
        .get_or(format!("culture:tag:{slug}:{days}"), || async {
            Ok::<_, anyhow::Error>(
                views::tag_culture(&svc, &slug, days, c.now())
                    .await?
                    .unwrap_or(Value::Null),
            )
        });
    match v.await.map(|v| Some(v).filter(|v| !v.is_null())) {
        Ok(Some(v)) => public(v),
        Ok(None) => refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "No active tag has that address.",
        ),
        Err(e) => internal(format!("{e:#}")),
    }
}

#[derive(Deserialize)]
struct TrendsQ {
    hours: Option<i64>,
    source: Option<String>,
}

async fn trends(State(x): State<Ctx>, Query(q): Query<TrendsQ>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let source = q.source.filter(|s| !s.is_empty());
    if let Some(s) = &source
        && sources::source(s).is_none()
    {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "No source has that name.",
        );
    }
    match views::trends(&x.svc, q.hours.unwrap_or(48), source.as_deref(), c.now()).await {
        Ok(v) => public(v),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn overview(State(x): State<Ctx>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    if let Some(v) = c.culture.overview() {
        return public(v);
    }
    let cfg = match Cfg::load(&x.svc).await {
        Ok(cfg) => cfg,
        Err(e) => return internal(format!("{e:#}")),
    };
    match views::overview(&x.svc, &cfg, &c.culture.keys(), c.now()).await {
        Ok(v) => {
            c.culture.set_overview(Some(v.clone()));
            public(v)
        }
        Err(e) => internal(format!("{e:#}")),
    }
}

#[derive(Deserialize)]
struct LimitQ {
    limit: Option<i64>,
}

async fn memos(State(x): State<Ctx>, Query(q): Query<LimitQ>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let limit = q.limit.unwrap_or(10).clamp(1, 60);
    let svc = c.reads.svc(&x.svc);
    let v = c
        .reads
        .answers
        .get_or(format!("culture:memos:{limit}"), || {
            views::memos(&svc, limit)
        });
    match v.await {
        Ok(v) => public(v),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn emerging(State(x): State<Ctx>, Query(q): Query<DaysQ>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let days = q.days.unwrap_or(14).clamp(1, 28);
    let svc = c.reads.svc(&x.svc);
    let v = c
        .reads
        .answers
        .get_or(format!("culture:emerging:{days}"), || {
            views::emerging(&svc, days, c.now())
        });
    match v.await {
        Ok(v) => public(v),
        Err(e) => internal(format!("{e:#}")),
    }
}

// ---- owner ----

/// The owner's POST: the token, JSON, and this site's Origin if one is sent.
fn owner_post(x: &Ctx, h: &HeaderMap) -> Result<Arc<Community>, Response> {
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
    let c = x.c.clone().ok_or_else(off)?;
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
struct ReadIn {
    source: String,
    tag: Option<String>,
}

async fn owner_read(State(x): State<Ctx>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    let c = match owner_post(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let Ok(b) = serde_json::from_slice::<ReadIn>(&body) else {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "Send {source, tag?}.",
        );
    };
    let Some(src) = sources::source(&b.source) else {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "No source has that name.",
        );
    };
    let cfg = match Cfg::load(&x.svc).await {
        Ok(cfg) => cfg,
        Err(e) => return internal(format!("{e:#}")),
    };
    let now = c.now();
    let _one = c.culture.busy.lock().await;
    c.culture.set_overview(None);
    let r: anyhow::Result<Value> = async {
        match (src.kind, b.tag.as_deref()) {
            (sources::Kind::List, None) => Ok(serde_json::to_value(
                read::read_list(&x.svc, &c, &cfg, src.name, now).await?,
            )?),
            (_, Some(slug)) => {
                let tags = mb_store::community_culture::tracked_tags(
                    &x.svc.store.pg,
                    now - Duration::days(3650),
                    now - Duration::days(3650),
                    10_000,
                )
                .await?;
                let Some(t) = tags.into_iter().find(|t| t.slug == slug) else {
                    return Ok(
                        json!({"ok": false, "why": "that tag has no coins or trends to follow"}),
                    );
                };
                if let Some(why) = read::off_why(&cfg, &c.culture.keys(), src.name) {
                    return Ok(json!({"ok": false, "why": why}));
                }
                Ok(match src.name {
                    // GDELT's pacing and its pause after a 429 hold for the
                    // owner too (TM-82: a reset risked GDELT throttling us).
                    "gdelt" if !c.culture.gdelt_slot(read::GDELT_GAP) => json!({"ok": false,
                        "why": "GDELT is paced (and paused for an hour after it asks the brain to slow down): try again in a few minutes"}),
                    "gdelt" => {
                        serde_json::to_value(read::read_gdelt(&x.svc, &c, &cfg, &t, now).await?)?
                    }
                    "wikipedia" => serde_json::to_value(
                        read::read_wikipedia(&x.svc, &c, &cfg, &t, now).await?,
                    )?,
                    _ => json!({"ok": false, "why": "that source has no series"}),
                })
            }
            (sources::Kind::Series, None) => {
                Ok(json!({"ok": false, "why": "that source is read per narrative: name a tag"}))
            }
        }
    }
    .await;
    match r {
        Ok(v) => cache(Json(v).into_response(), "no-store"),
        Err(e) => internal(format!("{e:#}")),
    }
}

#[derive(Deserialize)]
struct HideIn {
    trend: Option<i64>,
    phenomenon: Option<String>,
    /// Show it again.
    #[serde(default)]
    show: bool,
}

/// Hides (or shows again) a trend or a narrative's phenomenon line (TM-81).
async fn owner_hide(State(x): State<Ctx>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    let c = match owner_post(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let Ok(b) = serde_json::from_slice::<HideIn>(&body) else {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "Send {trend} or {phenomenon}, and show: true to show it again.",
        );
    };
    let pg = &x.svc.store.pg;
    let by = (!b.show).then_some("owner");
    let r = match (b.trend, b.phenomenon.as_deref()) {
        (Some(id), None) => mb_store::community_culture::hide_trend(pg, id, by).await,
        (None, Some(slug)) => mb_store::community_culture::hide_phenomenon(pg, slug, by).await,
        _ => {
            return refuse(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "Name one trend or one phenomenon.",
            );
        }
    };
    match r {
        Ok(true) => {
            // Gone from every page at once: the overview and the public
            // pages' kept answers (`community::reads`) are forgotten.
            c.culture.set_overview(None);
            c.reads.answers.clear();
            cache(
                Json(json!({"ok": true, "hidden": !b.show})).into_response(),
                "no-store",
            )
        }
        Ok(false) => refuse(StatusCode::NOT_FOUND, "not_found", "Nothing by that name."),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn owner_run(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let c = match owner_post(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let cfg = match Cfg::load(&x.svc).await {
        Ok(cfg) => cfg,
        Err(e) => return internal(format!("{e:#}")),
    };
    let now = c.now();
    c.culture.set_overview(None);
    let r: anyhow::Result<Value> = async {
        let orders = leads::orders_pass(&x.svc, &cfg, now, true).await?;
        let run = leads::run_pass(&x.svc, &cfg, now, true).await?;
        let memo = views::memos(&x.svc, 1).await?;
        Ok(json!({"orders": orders, "run": run, "memo": memo["memos"][0]}))
    }
    .await;
    match r {
        Ok(v) => cache(Json(v).into_response(), "no-store"),
        Err(e) => internal(format!("{e:#}")),
    }
}
