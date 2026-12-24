//! The routes under `/api/community` (always mounted; with the feature off
//! `GET /api/community` answers `{"format": "mb-community/1", "enabled":
//! false}` and the rest 404):
//!
//! - `GET /api/community`: the overview (`rounds::overview`).
//! - `GET /api/community/nonce?wallet=`, `POST /login {wallet, signature,
//!   nonce}`, `POST /logout`: sign in with Solana (`siws`).
//! - `GET /api/community/me` (session): the wallet's view.
//! - `POST /api/community/vote {candidate_id}`, `POST /questions {text}`
//!   (session).
//! - `GET /api/community/rounds?limit=`, `GET /rounds/{id}`: the history.
//! - `GET /api/community/stakers`: every wallet's stakes (`stakers`).
//! - `GET /api/community/check/{mint}`: "Check a coin" (`check`; streamed
//!   with `Accept: text/event-stream`).
//! - `/api/community/ask…`: Ask the Brain (`ask::http`).
//! - `/api/community/chart/{coin}…`: a coin's chart and its markers (`chart`).
//! - `/api/community/dev…` and `GET /api/version`: the Developers program
//!   (`dev::http`).
//! - `/api/community/narratives…` and `/api/community/owner/tags…`: the
//!   narratives and the owner's tags (`narratives::http`).
//! - `/api/community/culture…`, `/api/community/narratives/tags/{slug}/culture`
//!   and `/api/community/owner/culture…`: the culture radar (`culture::http`).
//! - `GET /api/community/ownership/{coin}`: a coin's ownership map
//!   (`ownership::http`).
//! - `/api/community/narratives/breadth…`, `/narratives/rotation` and the
//!   owner's `/api/community/owner/narrative-campaigns…`: narrative breadth
//!   (`breadth::http`).
//! - `GET /api/community/mind`: the Brain Cam's feed (`mind`);
//!   `GET /mind/coins/{pool}`: one coin's card; `GET /mind/today`: today's
//!   coins found and checks run.
//! - `POST /api/community/candidates/{id}/hide` (owner).
//! - `POST /api/community/vision` (owner, the film as the body; `DELETE`
//!   removes one), `GET /vision/link` (session), `GET /vision/file?t=`
//!   (Range); public films: `GET /api/community/films[/{id}[/poster]]`.
//!
//! Cookie-authenticated POSTs need JSON and an allowed Origin, else 403.
//! The owner's POSTs carry the owner token instead (an Origin, if sent,
//! must still be this site's).

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Community, Params, badge, mind, relay, rounds, screen, siws, stakers, vision};
use crate::{Caller, Service, ServiceError, settings};

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
    /// Each visitor's bytes of public film this hour.
    films: Arc<vision::FilmGate>,
}

impl Ctx {
    fn on(&self) -> Result<&Community, ServiceError> {
        self.c
            .as_deref()
            .ok_or_else(|| ServiceError::NotFound("community voting is off".into()))
    }

    /// The feature where there is a token: votes, stakes, sign-in, the
    /// badge and holders' films.
    fn token(&self) -> Result<&Community, ServiceError> {
        let c = self.on()?;
        if c.has_token() {
            return Ok(c);
        }
        Err(ServiceError::NotFound(
            "this copy of the brain has no community token".into(),
        ))
    }
}

fn owner(svc: &Service, h: &HeaderMap) -> Result<(), ServiceError> {
    let bearer = h
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    match svc.caller(bearer) {
        Caller::Owner => Ok(()),
        Caller::Public => Err(ServiceError::Forbidden),
    }
}

/// The routes, with the feature from the environment (`MB_COMMUNITY_*`).
pub fn router(svc: Service) -> Router {
    // A feature attached to the service already (tests build one by hand).
    let c = svc
        .dev
        .community()
        .or_else(|| super::from_env(&svc.data_dir));
    router_with(svc, c)
}

/// The largest body the small JSON POSTs accept (login, logout, vote,
/// questions, hide); the film upload has its own.
pub const SMALL_BODY: usize = 16 * 1024;

/// The routes with a given feature state (tests).
pub fn router_with(svc: Service, c: Option<Arc<Community>>) -> Router {
    let small = || DefaultBodyLimit::max(SMALL_BODY);
    Router::new()
        .route("/site.js", get(site_js))
        .route("/developers/openapi.json", get(openapi))
        .route("/api/community", get(overview))
        .route("/api/community/nonce", get(nonce))
        .route("/api/community/login", post(login).layer(small()))
        .route("/api/community/logout", post(logout).layer(small()))
        .route("/api/community/me", get(me))
        .route("/api/community/vote", post(vote).layer(small()))
        .route("/api/community/badge", get(badge_view))
        .route(
            "/api/community/badge/claim",
            post(badge_claim).layer(small()),
        )
        .route("/api/community/badge/sent", post(badge_sent).layer(small()))
        .route("/api/community/questions", post(question).layer(small()))
        .route("/api/community/rounds", get(rounds_list))
        .route("/api/community/stakers", get(stakers_list))
        .route("/api/community/check/{mint}", get(check_coin))
        .route("/api/community/mind", get(mind_feed))
        .route("/api/community/mind/coins/{pool}", get(mind_coin))
        .route("/api/community/mind/today", get(mind_today))
        .route("/api/community/rounds/{id}", get(round_one))
        .route(
            "/api/community/candidates/{id}/hide",
            post(hide).layer(small()),
        )
        .route(
            "/api/community/vision",
            post(upload)
                .delete(remove_film)
                .layer(DefaultBodyLimit::disable()),
        )
        .route("/api/community/rpc", post(rpc_relay).layer(small()))
        .route("/api/community/vision/link", get(link))
        .route("/api/community/vision/file", get(film))
        .route("/api/community/films", get(films_public))
        .route("/api/community/films/{id}", get(film_public))
        .route("/api/community/films/{id}/poster", get(poster_public))
        .with_state(Ctx {
            svc: svc.clone(),
            c: c.clone(),
            films: Arc::default(),
        })
        .merge(super::dev::http::router(svc.clone(), c.clone()))
        .merge(super::chart::router(svc.clone(), c.clone()))
        .merge(super::social::http::router(svc.clone(), c.clone()))
        .merge(super::fast::http::router(svc.clone(), c.clone()))
        .merge(super::facts::http::router(svc.clone(), c.clone()))
        .merge(super::watch::http::router(svc.clone(), c.clone()))
        .merge(super::telegram::http::router(svc.clone(), c.clone()))
        .merge(super::narratives::http::router(svc.clone(), c.clone()))
        .merge(super::narratives::backfill::http::router(
            svc.clone(),
            c.clone(),
        ))
        .merge(super::lab::http::router(svc.clone(), c.clone()))
        .merge(super::substance::http::router(svc.clone(), c.clone()))
        .merge(super::culture::http::router(svc.clone(), c.clone()))
        .merge(super::cvp::http::router(svc.clone(), c.clone()))
        .merge(super::narratives_ui::http::router(svc.clone(), c.clone()))
        .merge(super::narratives_viz::http::router(svc.clone(), c.clone()))
        .merge(super::ownership::http::router(svc.clone(), c.clone()))
        .merge(super::breadth::http::router(svc.clone(), c.clone()))
        .merge(super::forensics::http::router(svc.clone(), c.clone()))
        .merge(super::narr_views::http::router(svc.clone(), c.clone()))
        .merge(super::go::http::router(svc.clone(), c.clone()))
        .merge(super::pof::router(svc.clone(), c.clone()))
        .merge(super::ask::http::router(svc, c))
}

fn no_store(mut r: Response) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

/// What the pages need to know before they draw (`site::script`).
async fn site_js(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let body = match x.c.as_deref() {
        Some(c) => super::site::script(c, &h),
        None => String::new(),
    };
    no_store(
        (
            [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
            body,
        )
            .into_response(),
    )
}

async fn openapi(State(x): State<Ctx>) -> Response {
    super::dev::v1::openapi_of(x.c.as_deref())
}

async fn overview(State(x): State<Ctx>) -> Result<Json<Value>, ServiceError> {
    match &x.c {
        None => Ok(Json(json!({"format": "mb-community/1", "enabled": false}))),
        Some(c) => Ok(Json(rounds::overview(&x.svc, c).await?)),
    }
}

#[derive(Deserialize)]
struct NonceQ {
    wallet: Option<String>,
}

async fn nonce(
    State(x): State<Ctx>,
    h: HeaderMap,
    Query(q): Query<NonceQ>,
) -> Result<Response, ServiceError> {
    let c = x.on()?;
    let ip = relay::client_ip(&h);
    let (v, cookie) = siws::nonce(&x.svc, c, q.wallet.as_deref().unwrap_or(""), &ip, &h).await?;
    let mut r = no_store(Json(v).into_response());
    if let Ok(v) = HeaderValue::from_str(&cookie) {
        r.headers_mut().insert(header::SET_COOKIE, v);
    }
    Ok(r)
}

#[derive(Deserialize)]
struct LoginIn {
    wallet: String,
    signature: String,
    nonce: String,
}

async fn login(
    State(x): State<Ctx>,
    h: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, ServiceError> {
    let c = x.token()?;
    siws::check_post(c, &h)?;
    let b: LoginIn = serde_json::from_slice(&body)
        .map_err(|_| ServiceError::BadRequest("expected {wallet, signature, nonce}".into()))?;
    let (v, cookie) = siws::login(&x.svc, c, b.wallet.trim(), &b.signature, b.nonce.trim()).await?;
    let mut r = no_store(Json(v).into_response());
    if let Ok(hv) = HeaderValue::from_str(&cookie) {
        r.headers_mut().insert(header::SET_COOKIE, hv);
    }
    Ok(r)
}

async fn logout(State(x): State<Ctx>, h: HeaderMap) -> Result<Response, ServiceError> {
    let c = x.on()?;
    siws::check_post(c, &h)?;
    let cookie = siws::logout(&x.svc, c, &h).await?;
    let mut r = no_store(Json(json!({"signed_out": true})).into_response());
    if let Ok(hv) = HeaderValue::from_str(&cookie) {
        r.headers_mut().insert(header::SET_COOKIE, hv);
    }
    Ok(r)
}

async fn me(State(x): State<Ctx>, h: HeaderMap) -> Result<Response, ServiceError> {
    let c = x.on()?;
    let wallet = siws::require_session(&x.svc, c, &h).await?;
    Ok(no_store(
        Json(rounds::me(&x.svc, c, &wallet).await?).into_response(),
    ))
}

#[derive(Deserialize)]
struct VoteIn {
    candidate_id: i64,
}

async fn vote(
    State(x): State<Ctx>,
    h: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ServiceError> {
    let c = x.token()?;
    siws::check_post(c, &h)?;
    let wallet = siws::require_session(&x.svc, c, &h).await?;
    let b: VoteIn = serde_json::from_slice(&body)
        .map_err(|_| ServiceError::BadRequest("expected {candidate_id}".into()))?;
    Ok(Json(
        rounds::vote(&x.svc, c, &wallet, b.candidate_id).await?,
    ))
}

async fn badge_view(State(x): State<Ctx>) -> Result<Response, ServiceError> {
    let v = match &x.c {
        None => json!({"enabled": false}),
        Some(c) => badge::view(&x.svc, c).await?,
    };
    Ok(no_store(Json(v).into_response()))
}

async fn badge_claim(State(x): State<Ctx>, h: HeaderMap) -> Result<Response, ServiceError> {
    let c = x.token()?;
    c.badge()
        .ok_or_else(|| ServiceError::NotFound("the Founder Badge is off".into()))?;
    siws::check_post(c, &h)?;
    let wallet = siws::require_session(&x.svc, c, &h).await?;
    Ok(no_store(
        Json(badge::claim(&x.svc, c, &wallet).await?).into_response(),
    ))
}

#[derive(Deserialize)]
struct BadgeSentIn {
    signature: String,
}

async fn badge_sent(
    State(x): State<Ctx>,
    h: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, ServiceError> {
    let c = x.token()?;
    c.badge()
        .ok_or_else(|| ServiceError::NotFound("the Founder Badge is off".into()))?;
    siws::check_post(c, &h)?;
    let wallet = siws::require_session(&x.svc, c, &h).await?;
    let b: BadgeSentIn = serde_json::from_slice(&body)
        .map_err(|_| ServiceError::BadRequest("expected {signature}".into()))?;
    Ok(no_store(
        Json(badge::sent(&x.svc, c, &wallet, &b.signature).await?).into_response(),
    ))
}

#[derive(Deserialize)]
struct QuestionIn {
    text: String,
}

async fn question(
    State(x): State<Ctx>,
    h: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ServiceError> {
    let c = x.token()?;
    siws::check_post(c, &h)?;
    let wallet = siws::require_session(&x.svc, c, &h).await?;
    let b: QuestionIn = serde_json::from_slice(&body)
        .map_err(|_| ServiceError::BadRequest("expected {text}".into()))?;
    Ok(Json(screen::submit(&x.svc, c, &wallet, &b.text).await?))
}

#[derive(Deserialize)]
struct LimitQ {
    limit: Option<i64>,
}

async fn rounds_list(
    State(x): State<Ctx>,
    Query(q): Query<LimitQ>,
) -> Result<Json<Value>, ServiceError> {
    let c = x.token()?;
    Ok(Json(
        rounds::rounds(&x.svc, c, q.limit.unwrap_or(10)).await?,
    ))
}

async fn stakers_list(State(x): State<Ctx>) -> Result<Response, ServiceError> {
    let c = x.token()?;
    match stakers::stakers(&x.svc, c).await {
        Ok(v) => Ok(no_store(Json(v).into_response())),
        Err(e) => {
            tracing::warn!(error = %e, "community: the stakers page failed");
            Ok(no_store(
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({"error": "Can't read the stakes from Solana just now; try again in a minute."})),
                )
                    .into_response(),
            ))
        }
    }
}

async fn check_coin(State(x): State<Ctx>, h: HeaderMap, Path(mint): Path<String>) -> Response {
    let Some(c) = x.c.clone() else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "community voting is off"})),
        )
            .into_response();
    };
    let stream = h
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("text/event-stream"));
    super::check::respond(x.svc.clone(), c, relay::client_ip(&h), mint, stream).await
}

async fn mind_feed(State(x): State<Ctx>) -> Result<Response, ServiceError> {
    let c = x.on()?;
    Ok(no_store(Json(mind::mind(&x.svc, c).await?).into_response()))
}

/// One coin's card: 404 for anything but a pool address the brain knows
/// (MATRIOSHKA's own included).
async fn mind_coin(
    State(x): State<Ctx>,
    Path(pool): Path<String>,
) -> Result<Response, ServiceError> {
    let c = x.on()?;
    let address =
        (32..=44).contains(&pool.len()) && pool.bytes().all(|b| b.is_ascii_alphanumeric());
    let card = if address {
        mind::coin_card(&x.svc, c, &pool, c.now()).await?
    } else {
        None
    };
    let card =
        card.ok_or_else(|| ServiceError::NotFound("the brain doesn't know that coin".into()))?;
    Ok(no_store(Json(card).into_response()))
}

async fn mind_today(State(x): State<Ctx>) -> Result<Response, ServiceError> {
    let c = x.on()?;
    Ok(no_store(
        Json(mind::today(&x.svc, c).await?).into_response(),
    ))
}

async fn round_one(State(x): State<Ctx>, Path(id): Path<i64>) -> Result<Json<Value>, ServiceError> {
    let c = x.token()?;
    Ok(Json(rounds::round(&x.svc, c, id).await?))
}

async fn hide(
    State(x): State<Ctx>,
    h: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ServiceError> {
    let c = x.token()?;
    owner(&x.svc, &h)?;
    siws::check_owner_origin(c, &h)?;
    Ok(Json(rounds::hide(&x.svc, c, id).await?))
}

async fn upload(
    State(x): State<Ctx>,
    h: HeaderMap,
    Query(q): Query<FilmQ>,
    body: Body,
) -> Result<Json<Value>, ServiceError> {
    let c = x.on()?;
    owner(&x.svc, &h)?;
    siws::check_owner_origin(c, &h)?;
    Ok(Json(
        vision::upload(c, q.film.as_deref(), q.kind.as_deref(), body).await?,
    ))
}

async fn remove_film(
    State(x): State<Ctx>,
    h: HeaderMap,
    Query(q): Query<FilmQ>,
) -> Result<Json<Value>, ServiceError> {
    let c = x.on()?;
    owner(&x.svc, &h)?;
    siws::check_owner_origin(c, &h)?;
    Ok(Json(
        vision::remove(c, q.film.as_deref(), q.kind.as_deref()).await?,
    ))
}

/// The public films (no session, no link): what the Proof of Foresight pages play.
async fn films_public(State(x): State<Ctx>) -> Response {
    let Some(c) = x.c.as_deref() else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "community voting is off"})),
        )
            .into_response();
    };
    let mut r = Json(vision::public_films(c)).into_response();
    r.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("public, max-age=60"),
    );
    r
}

async fn film_public(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<String>) -> Response {
    public_kind(x, h, id, vision::Kind::Film).await
}

async fn poster_public(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<String>) -> Response {
    public_kind(x, h, id, vision::Kind::Poster).await
}

async fn public_kind(x: Ctx, h: HeaderMap, id: String, kind: vision::Kind) -> Response {
    let Some(c) = x.c.as_deref() else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "community voting is off"})),
        )
            .into_response();
    };
    let ip = relay::client_ip(&h);
    vision::public_file(c, &x.films, &ip, &id, kind, &h).await
}

async fn link(State(x): State<Ctx>, h: HeaderMap) -> Result<Response, ServiceError> {
    let c = x.token()?;
    let wallet = siws::require_session(&x.svc, c, &h).await?;
    let st = settings::load(&x.svc.store.pg).await?;
    let p = Params::from_settings(&st);
    let have = siws::held_and_staked(&x.svc, c, &wallet).await?;
    if !super::access::enough(Some(have), p.min_hold_to_watch, false).ok() {
        return Err(ServiceError::Scope(format!(
            "The holder preview needs at least {} tokens held or staked in this wallet; it has {}.",
            p.min_hold_to_watch, have
        )));
    }
    Ok(no_store(Json(vision::link(c, &wallet)?).into_response()))
}

#[derive(Deserialize)]
struct FilmQ {
    t: Option<String>,
    film: Option<String>,
    kind: Option<String>,
}

async fn rpc_relay(State(x): State<Ctx>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    let Some(c) = x.c.as_deref() else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "community voting is off"})),
        )
            .into_response();
    };
    relay::relay(c, &h, &body).await
}

async fn film(State(x): State<Ctx>, h: HeaderMap, Query(q): Query<FilmQ>) -> Response {
    let Some(c) = x.c.as_deref() else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "community voting is off"})),
        )
            .into_response();
    };
    vision::file(c, q.film.as_deref(), q.kind.as_deref(), q.t.as_deref(), &h).await
}
