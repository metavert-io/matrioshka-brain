//! The breadth's routes (merged into the community router; the `/api/v1`
//! ones routed in `dev::v1`).
//!
//! Public (GET; kept 30 s and built once at a time, the tags read on the
//! public reads' pool, `community::reads`, threat model TM-51; the world
//! itself is built in memory by the job, never by a request: before its
//! first pass they answer 503 `not_ready`):
//! - `/api/community/narratives/breadth?days=7` and
//!   `/api/v1/narratives/breadth?days=7` (1–28): every narrative's breadth
//!   (`mb-narratives-breadth/1`) and the last 7 days' coordinated-buying
//!   alerts.
//! - `/api/community/narratives/tags/{slug}/breadth?days=7` and
//!   `/api/v1/narratives/{slug}/breadth?days=7`: one narrative
//!   (`mb-narrative-breadth/1`); a merged tag answers where it went.
//! - `/api/community/narratives/rotation?level=big` and
//!   `/api/v1/narratives/rotation?level=big|culture`: the flows between
//!   narratives week to week (`mb-narratives-rotation/1`).
//!
//! Owner (Bearer owner token):
//! - `GET /api/community/owner/narrative-campaigns`: every coordinated-buying
//!   alert of the last 90 days, taken-down ones too.
//! - `POST /api/community/owner/narrative-campaigns/{id}/remove` (JSON, the
//!   site's Origin): takes one down.
//!
//! Refusals are JSON `{error, code}`.

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{DefaultBodyLimit, Path, Query as Q, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use chrono::Duration;
use mb_store::community_breadth as store;
use mb_store::community_narratives as nstore;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Cfg, alerts, model, views};
use crate::community::{Community, siws};
use crate::{Caller, Service, ServiceError};

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    Router::new()
        .route("/api/community/narratives/breadth", get(site_list))
        .route(
            "/api/community/narratives/tags/{slug}/breadth",
            get(site_one),
        )
        .route("/api/community/narratives/rotation", get(site_rotation))
        .route("/api/community/owner/narrative-campaigns", get(owner_list))
        .route(
            "/api/community/owner/narrative-campaigns/{id}/remove",
            post(owner_remove).layer(DefaultBodyLimit::max(1024)),
        )
        .with_state(Ctx { svc, c })
}

/// A request's window and level.
#[derive(Deserialize, Default, Clone)]
pub struct Query {
    pub days: Option<i64>,
    pub level: Option<String>,
}

fn cache(mut r: Response, rule: &'static str) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(rule));
    r
}

fn refuse(status: u16, code: &str, words: &str) -> Response {
    let s = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    cache(
        (s, Json(json!({"error": words, "code": code}))).into_response(),
        "no-store",
    )
}

const OFF: &str = "Narrative breadth is off on this brain.";

fn answer(r: Result<Value, (u16, String)>) -> Response {
    match r {
        Ok(v) => cache(Json(v).into_response(), "public, max-age=30"),
        Err((s, w)) => {
            let code = match s {
                400 => "bad_request",
                404 if w == OFF => "off",
                404 => "not_found",
                503 => "not_ready",
                _ => "internal",
            };
            refuse(s, code, &w)
        }
    }
}

fn internal(e: anyhow::Error) -> (u16, String) {
    tracing::warn!(error = %format!("{e:#}"), "breadth: a read failed");
    (500, "Something went wrong inside the brain.".into())
}

/// The job's latest world (a request never builds one).
fn latest(c: &Community) -> Result<std::sync::Arc<model::World>, (u16, String)> {
    super::world(c).ok_or((503, super::NOT_READY.into()))
}

fn days_of(q: &Query) -> i64 {
    q.days.unwrap_or(7).clamp(1, 28)
}

fn level_of(q: &Query) -> Result<&'static str, (u16, String)> {
    match q.level.as_deref().map(str::trim) {
        None | Some("") | Some("big") => Ok("big"),
        Some("culture") => Ok("culture"),
        Some(_) => Err((400, "level is big or culture".into())),
    }
}

async fn ready(svc: &Service, c: &Community) -> Result<Cfg, (u16, String)> {
    let cfg = Cfg::load(&c.reads.svc(svc).store.pg)
        .await
        .map_err(internal)?;
    if !cfg.on {
        return Err((404, OFF.into()));
    }
    Ok(cfg)
}

/// Every narrative's breadth.
pub async fn list_in(svc: &Service, c: &Community, q: &Query) -> Result<Value, (u16, String)> {
    let cfg = ready(svc, c).await?;
    let days = days_of(q);
    c.reads
        .answers
        .get_or(format!("breadth:list:{days}"), || async {
            let w = latest(c)?;
            let rsvc = c.reads.svc(svc);
            let tags = nstore::tags(&rsvc.store.pg, false)
                .await
                .map_err(internal)?;
            let recent = alerts::recent(&rsvc, c.now()).await.map_err(internal)?;
            Ok(views::list(&w, &tags, days, &cfg, recent))
        })
        .await
}

/// One narrative's breadth (a merged tag: where it went).
pub async fn one_in(
    svc: &Service,
    c: &Community,
    slug: &str,
    q: &Query,
) -> Result<Value, (u16, String)> {
    let cfg = ready(svc, c).await?;
    let days = days_of(q);
    let slug = slug.trim().to_lowercase();
    if slug.is_empty() || slug.len() > 40 {
        return Err((404, "No such narrative.".into()));
    }
    c.reads
        .answers
        .get_or(format!("breadth:one:{slug}:{days}"), || async {
            let rsvc = c.reads.svc(svc);
            let pg = &rsvc.store.pg;
            let Some(t) = nstore::tag(pg, &slug).await.map_err(internal)? else {
                return Err((404, "No such narrative.".into()));
            };
            match t.status.as_str() {
                "active" => {}
                "merged" => {
                    return Ok(json!({"format": views::ONE_FORMAT, "slug": t.slug,
                                     "status": "merged", "merged_into": t.merged_into}));
                }
                _ => return Err((404, "No such narrative.".into())),
            }
            let tags = nstore::tags(pg, false).await.map_err(internal)?;
            let w = latest(c)?;
            let salt = store::salt(pg, model::week_of(c.now()), rand::random())
                .await
                .map_err(internal)?;
            Ok(views::one(&w, &t, &tags, days, &cfg, &salt))
        })
        .await
}

/// The flows between narratives.
pub async fn rotation_in(svc: &Service, c: &Community, q: &Query) -> Result<Value, (u16, String)> {
    let cfg = ready(svc, c).await?;
    let level = level_of(q)?;
    c.reads
        .answers
        .get_or(format!("breadth:rotation:{level}"), || async {
            let w = latest(c)?;
            let tags = nstore::tags(&c.reads.svc(svc).store.pg, false)
                .await
                .map_err(internal)?;
            Ok(views::rotation(&w, &tags, level, &cfg))
        })
        .await
}

fn community(svc: &Service) -> Result<Arc<Community>, (u16, String)> {
    svc.dev.community().ok_or((404, OFF.into()))
}

/// The list for MCP and the CLI's route.
pub async fn list_answer(svc: &Service, q: &Query) -> Result<Value, (u16, String)> {
    let c = community(svc)?;
    list_in(svc, &c, q).await
}

pub async fn one_answer(svc: &Service, slug: &str, q: &Query) -> Result<Value, (u16, String)> {
    let c = community(svc)?;
    one_in(svc, &c, slug, q).await
}

pub async fn rotation_answer(svc: &Service, q: &Query) -> Result<Value, (u16, String)> {
    let c = community(svc)?;
    rotation_in(svc, &c, q).await
}

async fn site_list(State(x): State<Ctx>, Q(q): Q<Query>) -> Response {
    let Some(c) = x.c.clone() else {
        return refuse(404, "off", OFF);
    };
    answer(list_in(&x.svc, &c, &q).await)
}

async fn site_one(State(x): State<Ctx>, Path(slug): Path<String>, Q(q): Q<Query>) -> Response {
    let Some(c) = x.c.clone() else {
        return refuse(404, "off", OFF);
    };
    answer(one_in(&x.svc, &c, &slug, &q).await)
}

async fn site_rotation(State(x): State<Ctx>, Q(q): Q<Query>) -> Response {
    let Some(c) = x.c.clone() else {
        return refuse(404, "off", OFF);
    };
    answer(rotation_in(&x.svc, &c, &q).await)
}

/// `GET /api/v1/narratives/breadth` (routed in `dev::v1`).
pub async fn v1_list(State(svc): State<Service>, Q(q): Q<Query>) -> Response {
    answer(list_answer(&svc, &q).await)
}

/// `GET /api/v1/narratives/{slug}/breadth`.
pub async fn v1_one(
    State(svc): State<Service>,
    Path(slug): Path<String>,
    Q(q): Q<Query>,
) -> Response {
    answer(one_answer(&svc, &slug, &q).await)
}

/// `GET /api/v1/narratives/rotation`.
pub async fn v1_rotation(State(svc): State<Service>, Q(q): Q<Query>) -> Response {
    answer(rotation_answer(&svc, &q).await)
}

fn owner(x: &Ctx, h: &HeaderMap) -> Result<Arc<Community>, Response> {
    let bearer = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    if x.svc.caller(bearer) != Caller::Owner {
        return Err(refuse(403, "owner", "Only the brain's owner can do this."));
    }
    x.c.clone().ok_or_else(|| refuse(404, "off", OFF))
}

async fn owner_list(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let c = match owner(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match store::campaigns(
        &x.svc.store.pg,
        None,
        c.now() - Duration::days(90),
        true,
        500,
    )
    .await
    {
        Ok(v) => cache(
            Json(json!({"campaigns": v.iter().map(alerts::alert_json).collect::<Vec<_>>()}))
                .into_response(),
            "no-store",
        ),
        Err(e) => answer(Err(internal(e))),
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
        return refuse(415, "bad_request", "Send JSON.");
    }
    if let Err(e) = siws::check_owner_origin(&c, &h) {
        return match e {
            ServiceError::Scope(m) => refuse(403, "origin", &m),
            e => answer(Err(internal(anyhow::anyhow!("{e:?}")))),
        };
    }
    match store::remove_campaign(&x.svc.store.pg, id, c.now()).await {
        Ok(true) => {
            c.reads.answers.clear();
            cache(Json(json!({"removed": true})).into_response(), "no-store")
        }
        Ok(false) => refuse(
            404,
            "not_found",
            "No such alert, or it was taken down already.",
        ),
        Err(e) => answer(Err(internal(e))),
    }
}
