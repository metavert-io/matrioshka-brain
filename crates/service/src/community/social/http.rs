//! The sharing routes (merged into the community router):
//!
//! - `POST /api/community/ask/shares {turn}` (session, JSON + Origin): shares
//!   one of the wallet's finished answers → `{share, existing, made_today,
//!   cap}`; `GET /api/community/ask/shares` (session): the wallet's shares;
//!   `POST /api/community/ask/shares/{id}/delete {}` (session): deletes one.
//! - `GET /api/community/shares/{id}`: a share's snapshot (public, never the
//!   wallet).
//! - `GET /s/{id}`: the app's page with the share's Open Graph and Twitter
//!   card tags; `GET /s/{id}.png`: its 1200×630 card.
//! - `GET /api/community/alerts?hours=24`: the live alerts (public).
//! - `GET /api/community/brief/latest`, `GET /api/community/brief/{day}`:
//!   the Brain Brief's facts and words; `GET /brief/{day}` the page with its
//!   tags, `GET /brief/{day}.png[?size=wide]` the picture.
//! - Owner (the owner token as `Authorization: Bearer`, never a cookie):
//!   `GET /api/community/owner/shares`, `POST …/owner/shares/{id}/delete`;
//!   `GET /api/community/owner/alerts?days=7` (alerts, posts, channels),
//!   `POST …/owner/alerts/{id}/delete` (the alert and its posts taken down),
//!   `POST …/owner/posts/{id}/delete`.
//!
//! Refusals are JSON `{error, code}`.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Duration;
use mb_store::community_share as store;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{alerts, brief, cards, pages, post, share};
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
        .route(
            "/api/community/ask/shares",
            get(mine).post(create).layer(small()),
        )
        .route(
            "/api/community/ask/shares/{id}/delete",
            post(delete_mine).layer(small()),
        )
        .route("/api/community/shares/{id}", get(public))
        .route("/api/community/alerts", get(alerts_list))
        .route("/api/community/brief/latest", get(brief_latest))
        .route("/api/community/brief/{day}", get(brief_day))
        .route("/api/community/owner/shares", get(owner_shares))
        .route(
            "/api/community/owner/shares/{id}/delete",
            post(owner_delete_share).layer(small()),
        )
        .route("/api/community/owner/alerts", get(owner_alerts))
        .route(
            "/api/community/owner/alerts/{id}/delete",
            post(owner_delete_alert).layer(small()),
        )
        .route(
            "/api/community/owner/posts/{id}/delete",
            post(owner_delete_post).layer(small()),
        )
        .route("/s/{id}", get(share_page))
        .route("/brief/{day}", get(brief_page))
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
        "Sharing is off on this brain.",
    )
}

fn internal(e: impl std::fmt::Display) -> Response {
    tracing::warn!(error = %e, "sharing: a request failed");
    refuse(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "Something went wrong inside the brain.",
    )
}

fn from_service(e: ServiceError) -> Response {
    match e {
        ServiceError::BadToken(_) => refuse(
            StatusCode::UNAUTHORIZED,
            "signed_out",
            "Sign in with your wallet first.",
        ),
        ServiceError::Scope(m) => refuse(StatusCode::FORBIDDEN, "origin", &m),
        e => internal(format!("{e:?}")),
    }
}

/// The owner, by the owner token as a bearer token (never a cookie).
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

/// The owner's POST: the token, and this site's Origin if one is sent.
fn owner_post(x: &Ctx, h: &HeaderMap) -> Result<Arc<Community>, Response> {
    let c = owner(x, h)?;
    siws::check_owner_origin(&c, h).map_err(from_service)?;
    Ok(c)
}

#[derive(Deserialize)]
struct CreateIn {
    turn: i64,
}

async fn create(State(x): State<Ctx>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    if let Err(e) = siws::check_post(&c, &h) {
        return from_service(e);
    }
    let wallet = match siws::require_session(&x.svc, &c, &h).await {
        Ok(w) => w,
        Err(e) => return from_service(e),
    };
    let Ok(b) = serde_json::from_slice::<CreateIn>(&body) else {
        return refuse(StatusCode::BAD_REQUEST, "bad_request", "Send {turn}.");
    };
    let pg = &x.svc.store.pg;
    let now = c.now();
    let t = match store::turn_to_share(pg, b.turn, &wallet).await {
        Ok(Some(t)) => t,
        Ok(None) => return refuse(StatusCode::NOT_FOUND, "not_found", "No such answer."),
        Err(e) => return internal(e),
    };
    // For now Wallet Forensics is for holders: an answer that read it (this
    // turn or an earlier one of its conversation) stays with its asker, even
    // one shared before (review F1: before the early return below).
    match read_forensics(pg, t.id).await {
        Ok(false) => {}
        Ok(true) => {
            return refuse(
                StatusCode::CONFLICT,
                "not_shareable",
                &crate::community::site::tok(crate::community::forensics::ask::NOT_SHARED),
            );
        }
        Err(e) => return internal(e),
    }
    // Shared already: the same share, counting nothing.
    match store::share_of_turn(pg, t.id).await {
        Ok(Some(r)) if r.wallet == wallet => return made(&x, &c, &wallet, r, true).await,
        Ok(_) => {}
        Err(e) => return internal(e),
    }
    // This turn or an earlier one of its conversation read the wallet: the
    // redaction applies (SEC-S2).
    let used =
        match store::conversation_read_wallet(pg, t.id, share::WALLET_LOOKUPS, share::WALLET_KINDS)
            .await
        {
            Ok(u) => u,
            Err(e) => return internal(e),
        };
    let bags = share::reads_wallet(&t, used);
    let mut snap = match share::snapshot(&t, &wallet, bags) {
        Ok(s) => s,
        Err(r) => return refuse(StatusCode::CONFLICT, "not_shareable", r.words()),
    };
    crate::community::names::scrub_json(&mut snap);
    // Its public words checked before it is published (threat model TM-5).
    let screen_on = crate::settings::load(pg)
        .await
        .map(|st| st.get("community.ask.share_screen").as_bool() != Some(false))
        .unwrap_or(true);
    if screen_on {
        let q = snap["question"].as_str().unwrap_or("").to_string();
        let line = snap["headline"]["line"].as_str().unwrap_or("").to_string();
        match crate::community::screen::share_screen(&x.svc, &c, &q, &line).await {
            Ok(Ok(())) => {}
            Ok(Err(reason)) => {
                return refuse(StatusCode::CONFLICT, "share_refused", &reason);
            }
            Err(ServiceError::OverBudget(m)) => {
                return refuse(StatusCode::TOO_MANY_REQUESTS, "share_unchecked", &m);
            }
            Err(ServiceError::Conflict(m)) => {
                return refuse(StatusCode::SERVICE_UNAVAILABLE, "share_unchecked", &m);
            }
            Err(e) => return from_service(e),
        }
    }
    let bytes = serde_json::to_vec(&snap)
        .map(|b| b.len())
        .unwrap_or(usize::MAX);
    let id = share::new_id();
    let m = store::make_share(
        pg,
        &store::NewShare {
            id: &id,
            wallet: &wallet,
            turn: t.id,
            now,
            snapshot: &snap,
            bytes: bytes.min(i32::MAX as usize) as i32,
            cap: share::PER_DAY,
        },
    )
    .await;
    match m {
        Ok(store::Made::New(r)) => {
            crate::community::go::reach::shared(&x.svc, &c, &r.id, &h).await;
            made(&x, &c, &wallet, r, false).await
        }
        Ok(store::Made::Existing(r)) => made(&x, &c, &wallet, r, true).await,
        Ok(store::Made::Limit) => refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "share_limit",
            &format!(
                "This wallet has shared {} answers today, the most a day. It resets at 00:00 UTC.",
                share::PER_DAY
            ),
        ),
        Err(e) => internal(e),
    }
}

async fn made(
    x: &Ctx,
    c: &Community,
    wallet: &str,
    r: store::ShareRow,
    existing: bool,
) -> Response {
    let n = store::shares_made(&x.svc.store.pg, c.now().date_naive(), wallet)
        .await
        .unwrap_or(0);
    let mut s = share::summary_json(&r, false);
    s["link"] = json!(format!("{}/s/{}", super::site_url(c), r.id));
    cache(
        Json(json!({"share": s, "existing": existing, "made_today": n, "cap": share::PER_DAY}))
            .into_response(),
        "no-store",
    )
}

async fn mine(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let wallet = match siws::require_session(&x.svc, &c, &h).await {
        Ok(w) => w,
        Err(e) => return from_service(e),
    };
    let pg = &x.svc.store.pg;
    let rows = match store::shares_of(pg, &wallet, 100).await {
        Ok(r) => r,
        Err(e) => return internal(e),
    };
    let n = store::shares_made(pg, c.now().date_naive(), &wallet)
        .await
        .unwrap_or(0);
    let site = super::site_url(&c);
    let list: Vec<Value> = rows
        .iter()
        .map(|r| {
            let mut s = share::summary_json(r, false);
            s["link"] = json!(format!("{site}/s/{}", r.id));
            s
        })
        .collect();
    cache(
        Json(json!({"shares": list, "made_today": n, "cap": share::PER_DAY})).into_response(),
        "no-store",
    )
}

async fn delete_mine(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    if let Err(e) = siws::check_post(&c, &h) {
        return from_service(e);
    }
    let wallet = match siws::require_session(&x.svc, &c, &h).await {
        Ok(w) => w,
        Err(e) => return from_service(e),
    };
    if !share::valid_id(&id) {
        return refuse(StatusCode::NOT_FOUND, "not_found", "No such share.");
    }
    match store::delete_share(&x.svc.store.pg, &id, Some(&wallet)).await {
        Ok(true) => {
            c.social.forget_image(&format!("share:{id}"));
            cache(Json(json!({"deleted": true})).into_response(), "no-store")
        }
        Ok(false) => refuse(StatusCode::NOT_FOUND, "not_found", "No such share."),
        Err(e) => internal(e),
    }
}

/// Whether `turn`, or an earlier turn of its conversation, read Wallet
/// Forensics (kept its evidence): for now the section is for holders, so
/// such an answer is never a public card.
async fn read_forensics(pg: &sqlx::PgPool, turn: i64) -> anyhow::Result<bool> {
    store::conversation_read_wallet(pg, turn, &[], crate::community::forensics::ask::KINDS).await
}

/// A share as the public sees it (its JSON, page and card): not there when
/// its answer read Wallet Forensics, however it came to be shared.
async fn find_share(x: &Ctx, id: &str) -> Result<Option<store::ShareRow>, Response> {
    if !share::valid_id(id) {
        return Ok(None);
    }
    let mut r = store::share(&x.svc.store.pg, id).await.map_err(internal)?;
    if let Some(t) = r.as_ref().and_then(|r| r.turn)
        && read_forensics(&x.svc.store.pg, t).await.map_err(internal)?
    {
        return Ok(None);
    }
    // Cards and pages draw only what the name filter shows (decision H).
    if let Some(r) = r.as_mut() {
        crate::community::names::scrub_json(&mut r.snapshot);
    }
    Ok(r)
}

async fn public(State(x): State<Ctx>, Path(id): Path<String>) -> Response {
    if x.c.is_none() {
        return off();
    }
    match find_share(&x, &id).await {
        Ok(Some(r)) => cache(
            Json(share::public_json(&r)).into_response(),
            "public, max-age=60",
        ),
        Ok(None) => refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "This share isn't here: its owner may have deleted it.",
        ),
        Err(r) => r,
    }
}

/// A picture: from the kept ones, else drawn (one drawing for requests at
/// the same time, at most [`super::DRAWING_AT_ONCE`] at a time, off the
/// async threads, a bounded queue; see [`super::State`]) and kept.
async fn picture(
    c: &Community,
    key: String,
    version: String,
    draw: impl FnOnce() -> anyhow::Result<Vec<u8>> + Send + 'static,
    rule: &'static str,
) -> Response {
    let png = match c.social.picture(&key, &version, draw).await {
        Ok(p) => p,
        Err(super::Refused::Busy) => {
            return refuse(
                StatusCode::SERVICE_UNAVAILABLE,
                "busy",
                "The brain is drawing many pictures right now; try again in a minute.",
            );
        }
        Err(super::Refused::Visitor(_)) => {
            return refuse(
                StatusCode::TOO_MANY_REQUESTS,
                "visitor_limit",
                "You've asked for many new pictures in a few minutes; try again shortly.",
            );
        }
        Err(super::Refused::Failed(e)) => return internal(e),
    };
    let mut r = Response::new(Body::from(png.as_ref().clone()));
    r.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    cache(r, rule)
}

fn html(status: StatusCode, body: String) -> Response {
    let mut r = (status, body).into_response();
    r.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    cache(r, "no-cache")
}

/// The app's page untouched (404 for a share or brief that isn't there: no
/// card to unfurl, the app says so).
fn missing_page(site: &str) -> Response {
    match super::index_html() {
        Some(i) => html(StatusCode::NOT_FOUND, i),
        None => html(
            StatusCode::NOT_FOUND,
            format!(
                "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"UTF-8\" /><title>Not here</title></head><body><p>This isn't here. <a href=\"{}/#/braincam\">Open the Brain Cam</a></p></body></html>\n",
                super::render::esc(site)
            ),
        ),
    }
}

async fn share_page(State(x): State<Ctx>, Path(id): Path<String>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let site = super::site_url(&c);
    let (id, png) = match id.strip_suffix(".png") {
        Some(i) => (i.to_string(), true),
        None => (id, false),
    };
    let r = match find_share(&x, &id).await {
        Ok(Some(r)) => r,
        Ok(None) if png => {
            return refuse(StatusCode::NOT_FOUND, "not_found", "No such share.");
        }
        Ok(None) => return missing_page(&site),
        Err(r) => return r,
    };
    if png {
        let card = share::card_of(&r, &super::site_host(&c));
        return picture(
            &c,
            format!("share:{}", r.id),
            super::version_of(&card),
            move || cards::share_png(&card),
            "public, max-age=600",
        )
        .await;
    }
    let (title, description) = share::og_words(&r);
    let og = pages::Og {
        title,
        description,
        url: format!("{site}/s/{}", r.id),
        image: format!("{site}/s/{}.png", r.id),
        image_w: cards::SHARE_W,
        image_h: cards::SHARE_H,
        image_alt: "The answer's card: the question, its headline and its chart.".into(),
    };
    html(
        StatusCode::OK,
        pages::page(super::index_html().as_deref(), &og, &site),
    )
}

#[derive(Deserialize)]
struct SizeQ {
    size: Option<String>,
}

async fn brief_page(
    State(x): State<Ctx>,
    Path(day): Path<String>,
    Query(q): Query<SizeQ>,
) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let site = super::site_url(&c);
    let (day, png) = match day.strip_suffix(".png") {
        Some(d) => (d.to_string(), true),
        None => (day, false),
    };
    let found = match brief::parse_day(&day) {
        Some(d) => store::brief(&x.svc.store.pg, d).await,
        None => Ok(None),
    };
    let b = match found {
        Ok(Some(b)) => b,
        Ok(None) if png => {
            return refuse(
                StatusCode::NOT_FOUND,
                "not_found",
                "No Brain Brief for that day.",
            );
        }
        Ok(None) => return missing_page(&site),
        Err(e) => return internal(e),
    };
    let wide = q.size.as_deref() == Some("wide");
    if png {
        let card = brief::card(&b.facts, &super::site_host(&c));
        return picture(
            &c,
            format!("brief:{}:{}", b.day, if wide { "wide" } else { "square" }),
            super::version_of(&card),
            move || cards::brief_png(&card, wide),
            "public, max-age=3600",
        )
        .await;
    }
    let og = pages::Og {
        title: brief::title(b.day),
        description: brief::summary(&b.facts),
        url: format!("{site}/brief/{}", b.day),
        image: format!("{site}/brief/{}.png?size=wide", b.day),
        image_w: cards::BRIEF_WIDE.0,
        image_h: cards::BRIEF_WIDE.1,
        image_alt: "The day's Brain Brief: graduates, how many died, the worst and the best."
            .into(),
    };
    html(
        StatusCode::OK,
        pages::page(super::index_html().as_deref(), &og, &site),
    )
}

#[derive(Deserialize)]
struct HoursQ {
    hours: Option<i64>,
}

/// The most hours of alerts the public list goes back.
pub const ALERT_HOURS_MAX: i64 = 72;

async fn alerts_list(State(x): State<Ctx>, Query(q): Query<HoursQ>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let hours = q.hours.unwrap_or(24).clamp(1, ALERT_HOURS_MAX);
    match store::alerts_since(&x.svc.store.pg, c.now() - Duration::hours(hours), false, 50).await {
        Ok(v) => {
            let mut v = json!({"hours": hours, "alerts": v.iter().map(alerts::alert_json).collect::<Vec<_>>(),
                        "rule": {"lost_pct": alerts::LOSS_SHARE * 100.0, "within_s": alerts::WINDOW_S, "from_sol": alerts::MIN_SOL}});
            crate::community::narratives_ui::attach::alerts(&x.svc, &mut v).await;
            cache(Json(v).into_response(), "public, max-age=10")
        }
        Err(e) => internal(e),
    }
}

async fn brief_latest(State(x): State<Ctx>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    match store::latest_brief(&x.svc.store.pg).await {
        Ok(Some(b)) => cache(
            Json(brief::brief_json(&b, &super::site_host(&c))).into_response(),
            "public, max-age=60",
        ),
        Ok(None) => refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "No Brain Brief yet: the first is made at 00:05 UTC.",
        ),
        Err(e) => internal(e),
    }
}

async fn brief_day(State(x): State<Ctx>, Path(day): Path<String>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let Some(d) = brief::parse_day(&day) else {
        return refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "No Brain Brief for that day.",
        );
    };
    match store::brief(&x.svc.store.pg, d).await {
        Ok(Some(b)) => cache(
            Json(brief::brief_json(&b, &super::site_host(&c))).into_response(),
            "public, max-age=300",
        ),
        Ok(None) => refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "No Brain Brief for that day.",
        ),
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
struct LimitQ {
    limit: Option<i64>,
}

async fn owner_shares(State(x): State<Ctx>, h: HeaderMap, Query(q): Query<LimitQ>) -> Response {
    if let Err(r) = owner(&x, &h) {
        return r;
    }
    match store::recent_shares(&x.svc.store.pg, q.limit.unwrap_or(100).clamp(1, 500)).await {
        Ok(v) => cache(
            Json(json!({"shares": v.iter().map(|r| share::summary_json(r, true)).collect::<Vec<_>>()}))
                .into_response(),
            "no-store",
        ),
        Err(e) => internal(e),
    }
}

async fn owner_delete_share(
    State(x): State<Ctx>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let c = match owner_post(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if !share::valid_id(&id) {
        return refuse(StatusCode::NOT_FOUND, "not_found", "No such share.");
    }
    match store::delete_share(&x.svc.store.pg, &id, None).await {
        Ok(true) => {
            c.social.forget_image(&format!("share:{id}"));
            cache(Json(json!({"deleted": true})).into_response(), "no-store")
        }
        Ok(false) => refuse(StatusCode::NOT_FOUND, "not_found", "No such share."),
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
struct DaysQ {
    days: Option<i64>,
}

async fn owner_alerts(State(x): State<Ctx>, h: HeaderMap, Query(q): Query<DaysQ>) -> Response {
    let c = match owner(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let pg = &x.svc.store.pg;
    let now = c.now();
    let days = q.days.unwrap_or(7).clamp(1, 90);
    let since = now - Duration::days(days);
    let (alerts_v, posts_v) = match (
        store::alerts_since(pg, since, true, 500).await,
        store::posts_since(pg, since, 1000).await,
    ) {
        (Ok(a), Ok(p)) => (a, p),
        (Err(e), _) | (_, Err(e)) => return internal(e),
    };
    let ch = c.social.channels();
    // A channel with its keys posts only while the owner has posting on.
    let on = post::posting_on(&x.svc).await;
    let mut channels = vec![];
    for (name, state) in ch.describe() {
        let state = if state == "on" && !on {
            post::POSTING_OFF.to_string()
        } else {
            state
        };
        let (hour, day) = store::channel_counts(pg, &name, now)
            .await
            .unwrap_or((0, 0));
        channels.push(
            json!({"name": name, "state": state, "last_hour": hour, "today": day,
                             "per_hour": post::PER_HOUR, "per_day": post::PER_DAY}),
        );
    }
    let list: Vec<Value> = alerts_v
        .iter()
        .map(|a| {
            let mut v = alerts::alert_json(a);
            v["removed_at"] = json!(a.removed_at.map(|t| t.timestamp_millis()));
            v["posts"] = json!(
                posts_v
                    .iter()
                    .filter(|p| p.kind == "alert" && p.reference == a.id.to_string())
                    .map(post::post_json)
                    .collect::<Vec<_>>()
            );
            v
        })
        .collect();
    cache(
        Json(json!({"days": days, "alerts": list,
                    "posts": posts_v.iter().map(post::post_json).collect::<Vec<_>>(),
                    "channels": channels,
                    "bot": c.telegram.status(),
                    "posting": {"on": on, "setting": "community.social.post",
                                "turn_on": "mb settings set community.social.post true"}}))
        .into_response(),
        "no-store",
    )
}

async fn owner_delete_alert(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    let c = match owner_post(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let pg = &x.svc.store.pg;
    let now = c.now();
    match store::remove_alert(pg, id, now).await {
        Ok(true) => {}
        Ok(false) => return refuse(StatusCode::NOT_FOUND, "not_found", "No such alert."),
        Err(e) => return internal(e),
    }
    let posts = match store::posts_of(pg, "alert", &id.to_string()).await {
        Ok(p) => p,
        Err(e) => return internal(e),
    };
    let ch = c.social.channels();
    let mut out = vec![];
    for p in &posts {
        let r = post::take_down(&x.svc, &ch, p, now).await;
        out.push(json!({"id": p.id, "channel": p.channel, "removed": r.is_ok(), "why": r.err()}));
    }
    cache(
        Json(json!({"removed": true, "posts": out})).into_response(),
        "no-store",
    )
}

async fn owner_delete_post(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    let c = match owner_post(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let pg = &x.svc.store.pg;
    let p = match store::post(pg, id).await {
        Ok(Some(p)) => p,
        Ok(None) => return refuse(StatusCode::NOT_FOUND, "not_found", "No such post."),
        Err(e) => return internal(e),
    };
    let r = post::take_down(&x.svc, &c.social.channels(), &p, c.now()).await;
    // A demo post's share card goes with it, whether or not the chat's copy
    // could be deleted (TM-62).
    let share = crate::community::telegram::demo::take_down_share(&x.svc, &c, &p).await;
    cache(
        Json(
            json!({"id": p.id, "channel": p.channel, "removed": r.is_ok(), "why": r.err(),
                    "share_removed": share}),
        )
        .into_response(),
        "no-store",
    )
}
