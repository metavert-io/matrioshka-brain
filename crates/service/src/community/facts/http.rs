//! The trader facts' routes (format [`super::FORMAT`]), for "Check a coin",
//! the Brain Cam's coin cards and anyone's own tools:
//!
//! - `GET /api/community/facts/base-rates/{coin}`: what happened to past
//!   graduates like the coin (its pool or mint).
//! - `GET /api/community/facts/creator/{coin}`: who created the coin (or, for
//!   a creator's wallet, its coins) and how the creator's other coins did.
//! - `GET /api/community/facts/wallet/{wallet}`: a wallet's public record.
//! - `GET /api/community/facts/exit/{coin}?tokens=N` (or `pct=P` of the
//!   signed-in wallet's own holding, or nothing for a few sizes): what
//!   selling now would return, from the pool's live reserves.
//! - `GET /api/community/facts/me/trades[?coin=]` (session; staked): the
//!   wallet's trades as last read (nothing read now), and
//!   `POST /api/community/facts/me/trades {}` (session, JSON + Origin): read
//!   them now, within the day's reads.
//!
//! Public answers are reused 30 seconds and counted per visitor (a salted
//! hash, in memory only); a fresh live read for exit math has its own,
//! lower count. "Nothing to say" is an answer (`found: false`, `words`), not
//! an error. Refusals: `{error, code}` with `bad_address` (400),
//! `signed_out` (401), `needs_stake` (403), `own_coin` (422), `limit` (429,
//! with `resets_at`), `off` (404, the community feature off) or
//! `unreachable` (503).

use std::sync::Arc;
use std::time::Instant;

use axum::extract::{DefaultBodyLimit, Path, Query, State as AxState};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{FORMAT, FactsError, base_rates, creators, exit, trades};
use crate::Service;
use crate::community::{Community, relay, siws};

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    Router::new()
        .route(
            "/api/community/facts/base-rates/{coin}",
            get(base_rates_get),
        )
        .route("/api/community/facts/creator/{coin}", get(creator_get))
        .route("/api/community/facts/wallet/{wallet}", get(wallet_get))
        .route("/api/community/facts/exit/{coin}", get(exit_get))
        .route(
            "/api/community/facts/me/trades",
            get(trades_get)
                .post(trades_post)
                .layer(DefaultBodyLimit::max(crate::community::http::SMALL_BODY)),
        )
        .with_state(Ctx { svc, c })
}

fn with_cache(mut r: Response, control: &'static str) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(control));
    r
}

fn refuse(status: StatusCode, code: &str, words: &str, resets: Option<i64>) -> Response {
    let mut v = json!({"error": words, "code": code});
    if let Some(t) = resets {
        v["resets_at"] = json!(t);
    }
    with_cache((status, Json(v)).into_response(), "no-store")
}

fn off() -> Response {
    refuse(
        StatusCode::NOT_FOUND,
        "off",
        "The community edition is off on this brain.",
        None,
    )
}

fn error(e: FactsError) -> Response {
    let words = e.words();
    match e {
        FactsError::BadAddress => refuse(StatusCode::BAD_REQUEST, "bad_address", &words, None),
        FactsError::Own => refuse(StatusCode::UNPROCESSABLE_ENTITY, "own_coin", &words, None),
        FactsError::Nothing(_) => with_cache(
            Json(json!({"format": FORMAT, "found": false, "words": words})).into_response(),
            "public, max-age=30",
        ),
        FactsError::Limit(_, at) => refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "limit",
            &words,
            at.map(|t| t.timestamp_millis()),
        ),
        FactsError::SignedOut => refuse(StatusCode::UNAUTHORIZED, "signed_out", &words, None),
        FactsError::Stake(_) => refuse(StatusCode::FORBIDDEN, "needs_stake", &words, None),
        FactsError::Off => refuse(StatusCode::SERVICE_UNAVAILABLE, "unreachable", &words, None),
        FactsError::Failed(e) => {
            tracing::warn!(error = %format!("{e:#}"), "community: a fact failed");
            refuse(StatusCode::SERVICE_UNAVAILABLE, "unreachable", &words, None)
        }
    }
}

fn answer(mut v: Value, control: &'static str) -> Response {
    v["format"] = json!(FORMAT);
    with_cache(Json(v).into_response(), control)
}

/// Counts a public read for the visitor.
fn visitor(c: &Community, h: &HeaderMap) -> Result<(), Response> {
    c.facts
        .allow(&relay::client_ip(h), Instant::now())
        .map_err(|wait| {
            let at = Utc::now() + Duration::from_std(wait).unwrap_or(Duration::minutes(10));
            refuse(
                StatusCode::TOO_MANY_REQUESTS,
                "limit",
                "Too many reads from here in a few minutes. Try again shortly.",
                Some(at.timestamp_millis()),
            )
        })
}

async fn base_rates_get(
    AxState(x): AxState<Ctx>,
    h: HeaderMap,
    Path(coin): Path<String>,
) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    if let Err(r) = visitor(&c, &h) {
        return r;
    }
    match super::base_rate_of(&x.svc, &c, &coin, c.now()).await {
        Ok((b, s)) => {
            let mut v = base_rates::body(&b, &s);
            v["series"] = b.series().unwrap_or(Value::Null);
            v["as_of"] = json!(b.as_of.timestamp_millis());
            answer(v, "public, max-age=30")
        }
        Err(e) => error(e),
    }
}

async fn creator_get(AxState(x): AxState<Ctx>, h: HeaderMap, Path(coin): Path<String>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    if let Err(r) = visitor(&c, &h) {
        return r;
    }
    // Kept a while, built once at a time (TM-51); a refusal isn't kept.
    let v = c
        .reads
        .answers
        .get_or(format!("facts:creator:{coin}"), || async {
            let a = creators::creator_answer(&x.svc, &c, &coin, c.now()).await?;
            let mut v = a.body;
            v["links"] = a.links;
            Ok::<_, FactsError>(v)
        });
    match v.await {
        Ok(v) => answer(v, "public, max-age=30"),
        Err(e) => error(e),
    }
}

async fn wallet_get(
    AxState(x): AxState<Ctx>,
    h: HeaderMap,
    Path(wallet): Path<String>,
) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    if let Err(r) = visitor(&c, &h) {
        return r;
    }
    let w = match super::checked(&x.svc, &c, &wallet).await {
        Ok(w) => w,
        Err(e) => return error(e),
    };
    let svc = c.reads.svc(&x.svc);
    let v = c
        .reads
        .answers
        .get_or(format!("facts:wallet:{w}"), || async {
            // Public: leaves out the early buyers the wallet funded (TM-58).
            let a = creators::wallet_record(&svc, &c, &w, true).await?;
            let mut v = a.body;
            v["links"] = a.links;
            anyhow::Ok(v)
        });
    match v.await {
        Ok(v) => answer(v, "public, max-age=30"),
        Err(e) => error(FactsError::Failed(e)),
    }
}

#[derive(Deserialize)]
struct ExitQ {
    tokens: Option<f64>,
    pct: Option<f64>,
}

async fn exit_get(
    AxState(x): AxState<Ctx>,
    h: HeaderMap,
    Path(coin): Path<String>,
    Query(q): Query<ExitQ>,
) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    if let Err(r) = visitor(&c, &h) {
        return r;
    }
    // A share of a holding is of the signed-in wallet's own.
    let wallet = match q.pct {
        Some(_) => match siws::session(&x.svc, &c, &h).await {
            Some(w) => Some(w),
            None => return error(FactsError::SignedOut),
        },
        None => None,
    };
    let ip = relay::client_ip(&h);
    match exit::answer(
        &x.svc,
        &c,
        &coin,
        q.tokens,
        q.pct,
        wallet.as_deref(),
        Some(&ip),
        c.now(),
    )
    .await
    {
        Ok((mut v, l)) => {
            v["pool_address"] = json!(l.pool);
            v["mint"] = json!(l.mint);
            answer(
                v,
                if wallet.is_some() {
                    "no-store"
                } else {
                    "public, max-age=10"
                },
            )
        }
        Err(e) => error(e),
    }
}

#[derive(Deserialize)]
struct TradesQ {
    coin: Option<String>,
}

#[derive(Deserialize, Default)]
struct TradesBody {
    coin: Option<String>,
}

/// The signed-in wallet and what it stakes (as Ask reads it: today's
/// allowance, read from Solana the first time in a UTC day).
async fn staker(x: &Ctx, c: &Community, h: &HeaderMap) -> Result<(String, f64), Response> {
    let Some(wallet) = siws::session(&x.svc, c, h).await else {
        return Err(error(FactsError::SignedOut));
    };
    if wallet == crate::community::access::OWNER {
        return Err(error(FactsError::Stake(
            crate::community::access::NO_WALLET.into(),
        )));
    }
    // The site's own wallets never; the stake as it stands now (the shared
    // read, a couple of minutes old at most), not the day's allowance
    // (SEC-G6).
    if c.exclusion(&wallet).is_some() {
        return Err(error(FactsError::Stake(
            "This is one of the site's own wallets, so its trades aren't read here.".into(),
        )));
    }
    match crate::community::watch::staked_map(c).await {
        Ok(m) => {
            let staked = m.get(&wallet).copied().unwrap_or(0.0);
            Ok((wallet, staked))
        }
        Err(e) => {
            tracing::warn!(error = %e, "community: reading a wallet's stake failed");
            Err(refuse(
                StatusCode::SERVICE_UNAVAILABLE,
                "unreachable",
                "The brain couldn't read your stake from Solana just now; try again in a minute.",
                None,
            ))
        }
    }
}

async fn trades_answer(
    x: &Ctx,
    c: &Community,
    h: &HeaderMap,
    coin: Option<&str>,
    read_now: bool,
) -> Response {
    let (wallet, staked) = match staker(x, c, h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let now = c.now();
    let (ts, meta) = match trades::trades_of(&x.svc, c, &wallet, staked, read_now, now).await {
        Ok(v) => v,
        Err(e) => return error(e),
    };
    if meta["read"].is_null() {
        return answer(
            json!({"found": false, "read": false, "reads_left": meta["reads_left"],
                   "words": "Your trades haven't been read yet today."}),
            "no-store",
        );
    }
    match trades::answer(&x.svc, c, &ts, &meta, coin, now).await {
        Ok(mut v) => {
            v["read"] = json!(true);
            v["reads_left"] = meta["reads_left"].clone();
            v["fresh"] = meta["fresh"].clone();
            if meta["capped"] == true {
                v["capped"] = json!(true);
            }
            answer(v, "no-store")
        }
        Err(e) => error(e),
    }
}

async fn trades_get(AxState(x): AxState<Ctx>, h: HeaderMap, Query(q): Query<TradesQ>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    trades_answer(&x, &c, &h, q.coin.as_deref(), false).await
}

async fn trades_post(AxState(x): AxState<Ctx>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    if let Err(e) = siws::check_post(&c, &h) {
        return with_cache(e.into_response(), "no-store");
    }
    let b: TradesBody = if body.is_empty() {
        TradesBody::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(b) => b,
            Err(_) => {
                return refuse(
                    StatusCode::BAD_REQUEST,
                    "bad_request",
                    "Send JSON: {}.",
                    None,
                );
            }
        }
    };
    trades_answer(&x, &c, &h, b.coin.as_deref(), true).await
}
