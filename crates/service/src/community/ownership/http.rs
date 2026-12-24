//! The ownership map's routes.
//!
//! - `GET /api/community/ownership/{coin}?depth=&at=&view=&stored=` (the
//!   site's panels; `stored=1` answers only from stored maps, so opening a
//!   coin card never starts a build). Visitors' rules as for `/api/v1`.
//! - `GET /api/v1/ownership/{mint}?at=&depth=&view=`: one token's map
//!   (`ownership/1`), public and cached; deeper than
//!   `community.ownership.public_depth` needs a developer key (decision C).
//!   `202` with `{"state": "building", "retry_after"}` while it is built.
//! - `GET /api/v1/ownership?mints=a,b,…&at=&view=` (bulk, at most
//!   [`BULK_MAX`]): stored maps only; a developer, partner or owner key.
//! - `GET /api/v1/ownership/schema.json`: the JSON Schema.
//!
//! Visitors' answers are `Cache-Control: public`; answers to a key, an
//! agent's or the owner's token (deeper maps, bulk) are `private`, and every
//! answer varies by `Authorization`, so a shared cache never hands a keyed
//! map to a visitor. Agent tokens (`mba_`) count as keys, as for MCP.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::serve::{self, Answer, Ask, At, OwnError, Who};
use crate::Service;
use crate::agent::Actor;
use crate::community::fast::conns::{self, Holder};
use crate::community::{Community, relay};

/// Mints one bulk request may name.
pub const BULK_MAX: usize = 20;

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    Router::new()
        .route("/api/community/ownership/{coin}", get(site))
        .with_state(Ctx { svc, c })
}

fn cache(mut r: Response, rule: &'static str) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(rule));
    r.headers_mut()
        .insert(header::VARY, HeaderValue::from_static("Authorization"));
    r
}

/// How a map's answer may be cached: shared caches only for visitors.
fn rule_for(who: &Who) -> &'static str {
    match who {
        Who::Visitor(_) => "public, max-age=60",
        Who::Key(_) | Who::Owner => "private, max-age=60",
    }
}

fn error(e: &OwnError) -> Response {
    let s = StatusCode::from_u16(e.status()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut b = e.body();
    b["code"] = b["error"].clone();
    b["error"] = json!(e.words());
    cache((s, Json(b)).into_response(), "no-store")
}

fn off() -> Response {
    error(&OwnError::Off)
}

#[derive(Deserialize, Default)]
pub struct OneQ {
    at: Option<String>,
    depth: Option<String>,
    view: Option<String>,
    stored: Option<String>,
}

fn bad(words: &str) -> Response {
    cache(
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": words, "code": "bad_request"})),
        )
            .into_response(),
        "no-store",
    )
}

fn view_of(v: Option<&str>) -> Result<Option<&str>, Response> {
    match v.map(str::trim).filter(|v| !v.is_empty()) {
        None | Some("both") => Ok(None),
        Some(v @ ("strict" | "likely")) => Ok(Some(v)),
        Some(_) => Err(bad("view is strict, likely or both")),
    }
}

fn depth_of(d: Option<&str>) -> Result<Option<usize>, Response> {
    match d.map(str::trim).filter(|d| !d.is_empty()) {
        None => Ok(None),
        Some(d) => d
            .parse::<usize>()
            .map(Some)
            .map_err(|_| bad("depth is a whole number of holders")),
    }
}

/// Who asks, from the request: an agent's token (`mba_`) as a key (as the
/// CLI and MCP use it), else as the developers' platform sees it.
pub(crate) async fn who_of(svc: &Service, h: &HeaderMap) -> Who {
    if let Some(t) = crate::community::dev::bearer(h).filter(|t| t.starts_with("mba_"))
        && let Ok(Actor::Agent { name, .. }) = svc.actor(Some(t)).await
    {
        return Who::Key(format!("agent.{name}"));
    }
    match conns::holder(svc, h).await {
        Holder::Owner => Who::Owner,
        Holder::Partner(name) => Who::Key(format!("partner.{name}")),
        Holder::Developer(id, _) => Who::Key(format!("dev.{id}")),
        Holder::Visitor(ip) => Who::Visitor(ip),
    }
}

/// [`who_of`], and an own copy's owner as the owner with no token too
/// (`access::is_owner`): their maps have no visitor's depth or caps.
async fn asker(svc: &Service, c: &Community, h: &HeaderMap) -> Who {
    match who_of(svc, h).await {
        Who::Visitor(_) if crate::community::access::is_owner(svc, c, h) => Who::Owner,
        w => w,
    }
}

/// A map being built (`202`).
fn answer(a: Answer) -> Response {
    let retry_s = match a {
        Answer::Building { retry_s } => retry_s,
        Answer::Ready(_) => 5,
    };
    let mut r = (
        StatusCode::ACCEPTED,
        Json(json!({"format": super::model::FORMAT, "state": "building", "retry_after": retry_s,
                    "message": "The brain is reading Solana for this map now; ask again in a few seconds."})),
    )
        .into_response();
    r.headers_mut().insert(
        header::RETRY_AFTER,
        HeaderValue::from_str(&retry_s.to_string()).unwrap_or(HeaderValue::from_static("5")),
    );
    cache(r, "no-store")
}

async fn serve_one(svc: &Service, c: &Community, coin: &str, q: &OneQ, who: Who) -> Response {
    let view = match view_of(q.view.as_deref()) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let depth = match depth_of(q.depth.as_deref()) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let at = match At::parse(q.at.as_deref()) {
        Ok(a) => a,
        Err(w) => return bad(&w),
    };
    let stored = matches!(q.stored.as_deref(), Some("1" | "true"));
    // Public reads on their own small pool, a map's answer reused for a
    // while and built once at a time per request (threat model SEC-G5); the
    // asker's class is in the key, so a keyed answer never serves a visitor.
    let class = match &who {
        Who::Visitor(_) => "visitor",
        Who::Key(_) => "key",
        Who::Owner => "owner",
    };
    let rule = rule_for(&who);
    let key = format!(
        "ownership {coin} {:?} {depth:?} {view:?} {stored} {class}",
        q.at.as_deref().unwrap_or("")
    );
    let rsvc = c.reads.svc(svc);
    let ask = Ask {
        at,
        depth,
        build: !stored,
        who,
    };
    let got = c
        .reads
        .answers
        .get_or(key, || async {
            // Stored maps on the public reads' pool; a build on the main one.
            match serve::get_with(&rsvc, svc, c, coin, ask).await {
                Ok(Answer::Ready(d)) => {
                    let pct = super::Cfg::load(&rsvc.store.pg)
                        .await
                        .map(|c| c.entity_check_pct)
                        .unwrap_or(30.0);
                    let mut v = serve::shaped(&d, view);
                    // The coin check's rule on this map ("one entity holds X%").
                    v["check"] = super::hooks::check_rule(&d.doc, pct).unwrap_or(Value::Null);
                    Ok(v)
                }
                Ok(a @ Answer::Building { .. }) => Err(answer(a)),
                Err(e) => Err(error(&e)),
            }
        })
        .await;
    match got {
        Ok(v) => cache(Json(v).into_response(), rule),
        Err(r) => r,
    }
}

async fn site(
    State(x): State<Ctx>,
    h: HeaderMap,
    Path(coin): Path<String>,
    Query(q): Query<OneQ>,
) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    // The site's panels ask as visitors (the public depth); a key still counts.
    let who = match asker(&x.svc, &c, &h).await {
        Who::Visitor(_) => Who::Visitor(relay::client_ip(&h)),
        w => w,
    };
    serve_one(&x.svc, &c, &coin, &q, who).await
}

/// `GET /api/v1/ownership/{mint}` (routed in `dev::v1`).
pub async fn one(
    State(svc): State<Service>,
    h: HeaderMap,
    Path(mint): Path<String>,
    Query(q): Query<OneQ>,
) -> Response {
    let Some(c) = svc.dev.community() else {
        return off();
    };
    let who = asker(&svc, &c, &h).await;
    serve_one(&svc, &c, &mint, &q, who).await
}

#[derive(Deserialize)]
pub struct BulkQ {
    mints: Option<String>,
    at: Option<String>,
    view: Option<String>,
}

/// `GET /api/v1/ownership?mints=` (routed in `dev::v1`).
pub async fn bulk(State(svc): State<Service>, h: HeaderMap, Query(q): Query<BulkQ>) -> Response {
    let Some(c) = svc.dev.community() else {
        return off();
    };
    let who = asker(&svc, &c, &h).await;
    if matches!(who, Who::Visitor(_)) {
        return error(&OwnError::BulkNeedsKey);
    }
    let view = match view_of(q.view.as_deref()) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let at = match At::parse(q.at.as_deref()) {
        Ok(a) => a,
        Err(w) => return bad(&w),
    };
    let mints: Vec<String> = q
        .mints
        .as_deref()
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(String::from)
        .collect();
    if mints.is_empty() || mints.len() > BULK_MAX {
        return bad(&format!(
            "mints is 1 to {BULK_MAX} addresses, comma-separated"
        ));
    }
    let mut maps = vec![];
    let mut missing = vec![];
    for m in &mints {
        let ask = Ask {
            at: at.clone(),
            depth: Some(0),
            build: false,
            who: who.clone(),
        };
        match serve::get(&svc, &c, m, ask).await {
            Ok(Answer::Ready(d)) => maps.push(serve::shaped(&d, view)),
            Ok(Answer::Building { .. }) => missing.push(json!({"mint": m, "error": "building"})),
            Err(e) => missing.push(json!({"mint": m, "error": e.code(), "message": e.words()})),
        }
    }
    cache(
        Json(json!({"format": super::model::FORMAT, "count": maps.len(), "maps": maps, "missing": missing,
                    "sources": ["solana"]}))
        .into_response(),
        // Only keys read in bulk: never a shared cache's.
        "private, max-age=60",
    )
}

/// `GET /api/v1/ownership/schema.json` (routed in `dev::v1`).
pub async fn schema() -> Response {
    let v: Value = super::schema::schema();
    cache(Json(v).into_response(), "public, max-age=3600")
}
