//! The substance check's routes (merged into the community router):
//!
//! Public (GET, cached briefly; database reads only, nothing outside is
//! read for a visitor):
//! - `/api/community/narratives/coins/{mint}/substance`: a coin's class and
//!   evidence (`mb-substance/1`; `class` null until checked; 404 when the
//!   brain hasn't read the coin). A pool works too.
//! - `/api/community/narratives/tags/{slug}/substance?days=30`: per class
//!   for a tag, with Pump overall beside it (`mb-substance-classes/1`).
//! - `/api/community/substance?days=30`: Pump overall per class and per
//!   big narrative.
//!
//! Owner (the owner token as `Authorization: Bearer`; a POST needs JSON
//! and, if it sends an Origin, this site's):
//! - `GET /api/community/owner/substance?class=&limit=`: the latest checks,
//!   today's counts against the caps, whether a GitHub token is set (never
//!   the token).
//! - `POST /api/community/owner/substance/{coin}/check {}`: checks the coin
//!   now, within the same caps.
//!
//! Refusals are JSON `{error, code}`.

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Timelike;
use mb_store::community_substance as store;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{CLASSES, Cfg, views};
use crate::community::{Community, siws};
use crate::{Caller, Service, ServiceError};

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    Router::new()
        .route(
            "/api/community/narratives/coins/{mint}/substance",
            get(coin),
        )
        .route("/api/community/narratives/tags/{slug}/substance", get(tag))
        .route("/api/community/substance", get(overview))
        .route("/api/community/owner/substance", get(owner_list))
        .route(
            "/api/community/owner/substance/{coin}/check",
            post(owner_check).layer(DefaultBodyLimit::max(4 * 1024)),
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
        "The substance check is off on this brain.",
    )
}

fn internal(e: impl std::fmt::Display) -> Response {
    tracing::warn!(error = %e, "substance: a request failed");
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

async fn coin(State(x): State<Ctx>, Path(coin): Path<String>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    if !crate::community::is_address(&coin) {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "That isn't a coin's address.",
        );
    }
    if c.own_addresses().contains(&coin) {
        return refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "own_coin",
            &crate::community::facts::own(),
        );
    }
    let pg = &x.svc.store.pg;
    let mint = match store::mint_of(pg, &coin).await {
        Ok(m) => m.unwrap_or(coin),
        Err(e) => return internal(format!("{e:#}")),
    };
    match views::coin(&x.svc, &mint).await {
        Ok(Some(v)) => public(v),
        Ok(None) => refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "The brain hasn't read this coin (it checks coins with real trading).",
        ),
        Err(e) => internal(format!("{e:#}")),
    }
}

/// A slug as a URL may carry one.
fn slug_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

async fn tag(State(x): State<Ctx>, Path(slug): Path<String>, Query(q): Query<DaysQ>) -> Response {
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
        .get_or(format!("substance:tag:{slug}:{days}"), || async {
            Ok::<_, anyhow::Error>(
                views::classes(&svc, Some(&slug), days, c.now())
                    .await?
                    .unwrap_or(Value::Null),
            )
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

async fn overview(State(x): State<Ctx>, Query(q): Query<DaysQ>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let days = q.days.unwrap_or(30).clamp(1, 90);
    let svc = c.reads.svc(&x.svc);
    let v = c.reads.answers.get_or(format!("substance:{days}"), || {
        views::overview(&svc, days, c.now())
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

#[derive(Deserialize)]
struct ListQ {
    class: Option<String>,
    limit: Option<i64>,
}

async fn owner_list(State(x): State<Ctx>, h: HeaderMap, Query(q): Query<ListQ>) -> Response {
    let c = match owner(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Some(k) = &q.class
        && !CLASSES.contains(&k.as_str())
    {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "class is one of pure, claims_no_code, code, developer.",
        );
    }
    let r: anyhow::Result<Value> = async {
        let pg = &x.svc.store.pg;
        let now = c.now();
        let cfg = Cfg::load(&x.svc).await?;
        let rows = store::recent(pg, q.class.as_deref(), q.limit.unwrap_or(50).clamp(1, 500)).await?;
        let since = crate::community::narratives::day_start(now);
        let day = now.date_naive();
        let count = |k: String| async move {
            mb_store::community_narratives::outside_count(pg, day, &k).await
        };
        let token = c.substance.has_token();
        let counts = store::counts_since(pg, since).await?;
        Ok(json!({
            "format": "mb-substance-owner/1",
            "at": now.timestamp_millis(),
            "github_token": token,
            "today": {
                "coins": count(super::check::COIN_KIND.into()).await?,
                "coins_cap": cfg.per_day,
                "github_this_hour": count(super::github::hour_kind(now)).await?,
                "github_hour_cap": cfg.github_cap(token),
                "hour": now.hour(),
                "raw": count(super::github::RAW_KIND.into()).await?,
                "chain_reads": count(super::chain::READ_KIND.into()).await?,
                "chain_cap": cfg.chain_reads_per_day,
                "websites": count(super::check::SITE_KIND.into()).await?,
                "websites_cap": cfg.website_per_day,
                "model_usd": store::spent_since(pg, since).await?,
                "model_calls": store::calls_since(pg, since).await?,
                "model_usd_cap": cfg.daily_usd,
                "checks": counts.iter().map(|(s, k, n)| json!({"state": s, "class": k, "n": n})).collect::<Vec<_>>(),
            },
            "checks": rows.iter().map(|s| {
                let mut v = views::coin_json(s);
                v["error"] = json!(s.error);
                v["github_calls"] = json!(s.github_calls);
                v["chain_reads"] = json!(s.chain_reads);
                v["fetches"] = json!(s.fetches);
                v
            }).collect::<Vec<_>>(),
        }))
    }
    .await;
    match r {
        Ok(v) => cache(Json(v).into_response(), "no-store"),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn owner_check(State(x): State<Ctx>, h: HeaderMap, Path(coin): Path<String>) -> Response {
    let c = match owner(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let json_body = h
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if !json_body {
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
    if !crate::community::is_address(&coin) {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "That isn't a coin's address.",
        );
    }
    match super::check::check_now(&x.svc, &c, &coin).await {
        Ok(Ok(_)) => {
            let pg = &x.svc.store.pg;
            let mint = store::mint_of(pg, &coin)
                .await
                .ok()
                .flatten()
                .unwrap_or(coin);
            match views::coin(&x.svc, &mint).await {
                Ok(Some(v)) => cache(Json(v).into_response(), "no-store"),
                Ok(None) => refuse(StatusCode::NOT_FOUND, "not_found", "Not found."),
                Err(e) => internal(format!("{e:#}")),
            }
        }
        Ok(Err(why)) => refuse(StatusCode::CONFLICT, "refused", &why),
        Err(e) => internal(format!("{e:#}")),
    }
}
