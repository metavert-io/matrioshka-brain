//! The watchlist routes (merged into the community router). Everything but
//! `asked-today` is the signed-in wallet's own (the session cookie; POSTs
//! need JSON and this site's Origin, as every cookie POST):
//!
//! - `GET /api/community/watch`: the wallet's standing (staked enough or
//!   not, in words), its coins with the pool's SOL at graduation and at the
//!   brain's latest look, unread alerts, today's alerts and the cap, its
//!   Telegram link, whether the watch's reads are paused.
//! - `POST /api/community/watch/add {coin}` (a mint or a pool),
//!   `POST /api/community/watch/remove {coin}`.
//! - `GET /api/community/watch/inbox?limit=&before=`: the wallet's alerts,
//!   newest first, with the unread count; `POST /api/community/watch/read
//!   {upto}` marks them read.
//! - `GET /api/community/asked-today` (public): what staked holders ask about
//!   most today (`popular`), never a wallet or a question.
//!
//! Refusals are JSON `{error, code}`: `signed_out` (401), `origin` (403),
//! `not_eligible`, `own_coin` (403), `unknown_coin`, `bad_coin`,
//! `bad_request` (400), `full` (409), `off` (404), `internal` (500).

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use mb_store::community_watch as store;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{FORMAT, Refusal, WatchSettings, alert_json, list, popular, standing};
use crate::community::{Community, siws};
use crate::{Service, ServiceError};

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

const SMALL: usize = 4 * 1024;

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    let small = || DefaultBodyLimit::max(SMALL);
    Router::new()
        .route("/api/community/watch", get(overview))
        .route("/api/community/watch/add", post(add).layer(small()))
        .route("/api/community/watch/remove", post(remove).layer(small()))
        .route("/api/community/watch/inbox", get(inbox))
        .route("/api/community/watch/read", post(read).layer(small()))
        .route("/api/community/asked-today", get(asked_today))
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
        "Watchlists are off on this brain.",
    )
}

fn internal(e: impl std::fmt::Display) -> Response {
    tracing::warn!(error = %e, "watch: a request failed");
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

fn refusal(r: Refusal) -> Response {
    let status = match r.code {
        "not_eligible" | "own_coin" => StatusCode::FORBIDDEN,
        "full" => StatusCode::CONFLICT,
        "internal" => StatusCode::INTERNAL_SERVER_ERROR,
        _ => StatusCode::BAD_REQUEST,
    };
    refuse(status, r.code, &r.words)
}

fn ok(v: Value) -> Response {
    cache(Json(v).into_response(), "no-store")
}

/// The signed-in wallet (and the feature), or the refusal.
async fn wallet(x: &Ctx, h: &HeaderMap) -> Result<(Arc<Community>, String), Response> {
    let c = x.c.clone().ok_or_else(off)?;
    let w = siws::require_session(&x.svc, &c, h)
        .await
        .map_err(from_service)?;
    Ok((c, w))
}

/// The wallet for a POST: signed in, JSON from this site.
async fn wallet_post(x: &Ctx, h: &HeaderMap) -> Result<(Arc<Community>, String), Response> {
    let c = x.c.clone().ok_or_else(off)?;
    siws::check_post(&c, h).map_err(from_service)?;
    wallet(x, h).await
}

async fn overview(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let (c, w) = match wallet(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let pg = &x.svc.store.pg;
    let st = match WatchSettings::load(&x.svc).await {
        Ok(s) => s,
        Err(e) => return internal(e),
    };
    let now = c.now();
    let s = standing(&c, &st, &w).await;
    let coins = match list(&x.svc, &w).await {
        Ok(v) => v,
        Err(e) => return internal(e),
    };
    let (unread, latest) = store::unread(pg, &w).await.unwrap_or((0, None));
    let (made, dropped) = store::day_counts(pg, &w, now.date_naive())
        .await
        .unwrap_or((0, 0));
    let used = store::reads_used(pg, now.date_naive()).await.unwrap_or(0);
    let link = store::link_of_wallet(pg, &w).await.ok().flatten();
    let bot = crate::community::telegram::bot_info(&x.svc, &c).await;
    let paused = c
        .watch
        .paused_until
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some_and(|t| now < t);
    ok(json!({
        "format": FORMAT,
        "wallet": w,
        "standing": s.json(),
        "max_coins": st.max_coins,
        "coins": coins,
        "unread": unread,
        "latest": latest,
        "today": {"alerts": made, "dropped": dropped, "cap": st.alerts_per_day},
        "reads": {"used": used, "cap": st.reads_per_day,
                  "paused": paused || (st.reads_per_day > 0 && used >= st.reads_per_day),
                  "chain": c.check.reader().is_some()},
        "telegram": {
            "linked": link.as_ref().map(|l| json!({"at": l.linked_at.timestamp_millis(),
                                                     "username": l.username,
                                                     "dm_paused": l.dm_paused_at.is_some()})),
            "bot": bot,
        },
        "push": "Alerts show here while a page of the site is open, and by Telegram once you link it. Phone notifications from the browser aren't offered.",
    }))
}

#[derive(Deserialize)]
struct CoinIn {
    coin: String,
}

async fn add(State(x): State<Ctx>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    let (c, w) = match wallet_post(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Ok(b) = serde_json::from_slice::<CoinIn>(&body) else {
        return refuse(StatusCode::BAD_REQUEST, "bad_request", "Send {coin}.");
    };
    match super::add(&x.svc, &c, &w, &b.coin).await {
        Ok((coin, new)) => ok(json!({
            "added": new,
            "coin": {"mint": coin.mint, "pool": coin.pool,
                     "symbol": super::shown_symbol(coin.symbol.as_deref()),
                     "name": super::coin_name(coin.symbol.as_deref(), &coin.pool)},
        })),
        Err(r) => refusal(r),
    }
}

async fn remove(State(x): State<Ctx>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    let (_, w) = match wallet_post(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Ok(b) = serde_json::from_slice::<CoinIn>(&body) else {
        return refuse(StatusCode::BAD_REQUEST, "bad_request", "Send {coin}.");
    };
    match store::remove_watch(&x.svc.store.pg, &w, b.coin.trim()).await {
        Ok(m) => ok(json!({"removed": m.is_some(), "mint": m})),
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
struct InboxQ {
    limit: Option<i64>,
    before: Option<i64>,
}

async fn inbox(State(x): State<Ctx>, h: HeaderMap, Query(q): Query<InboxQ>) -> Response {
    let (c, w) = match wallet(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let pg = &x.svc.store.pg;
    let limit = q.limit.unwrap_or(30).clamp(0, 100);
    let rows = match store::inbox(pg, &w, limit, q.before).await {
        Ok(r) => r,
        Err(e) => return internal(e),
    };
    let (unread, latest) = match store::unread(pg, &w).await {
        Ok(u) => u,
        Err(e) => return internal(e),
    };
    let cap = WatchSettings::load(&x.svc)
        .await
        .map(|s| s.alerts_per_day)
        .unwrap_or(0);
    let (made, dropped) = store::day_counts(pg, &w, c.now().date_naive())
        .await
        .unwrap_or((0, 0));
    ok(json!({
        "format": FORMAT,
        "alerts": rows.iter().map(alert_json).collect::<Vec<_>>(),
        "unread": unread,
        "latest": latest,
        "more": rows.len() as i64 == limit && limit > 0,
        "today": {"alerts": made, "dropped": dropped, "cap": cap},
    }))
}

#[derive(Deserialize)]
struct ReadIn {
    upto: i64,
}

async fn read(State(x): State<Ctx>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    let (c, w) = match wallet_post(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Ok(b) = serde_json::from_slice::<ReadIn>(&body) else {
        return refuse(StatusCode::BAD_REQUEST, "bad_request", "Send {upto}.");
    };
    match store::mark_read(&x.svc.store.pg, &w, b.upto, c.now()).await {
        Ok(n) => ok(json!({"read": n})),
        Err(e) => internal(e),
    }
}

async fn asked_today(State(x): State<Ctx>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    match popular::today(&x.svc, &c).await {
        Some(mut v) => {
            crate::community::narratives_ui::attach::asked(&x.svc, &mut v).await;
            cache(Json(v).into_response(), "public, max-age=60")
        }
        None => refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "The brain couldn't count today's questions just now.",
        ),
    }
}
