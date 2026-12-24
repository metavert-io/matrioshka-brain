//! The routes under `/api/community` for this part (public, read-only):
//!
//! - `GET /api/community/swap`: the "Open on Jupiter" links' settings
//!   (`mb-swap/1`): whether they show, the base link, the referral (null
//!   unless the owner set one).
//! - `GET /api/community/verdicts/{pool}`: a graduate's verdict with its
//!   latency stamps (404 when the brain has none for it).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};

use super::swap::Swap;
use super::verdict;
use crate::community::Community;
use crate::{Service, ServiceError, settings};

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    Router::new()
        .route("/api/community/swap", get(swap))
        .route("/api/community/verdicts/{pool}", get(one))
        .with_state(Ctx { svc, c })
}

async fn swap(State(x): State<Ctx>) -> Result<Response, ServiceError> {
    let st = settings::load(&x.svc.store.pg).await?;
    let mut r = Json(Swap::from_settings(&st).json()).into_response();
    r.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=60"),
    );
    Ok(r)
}

async fn one(State(x): State<Ctx>, Path(pool): Path<String>) -> Result<Response, ServiceError> {
    let Some(c) = &x.c else {
        return Err(ServiceError::NotFound(
            "the community feature is off".into(),
        ));
    };
    if !crate::community::is_address(&pool) {
        return Err(ServiceError::BadRequest("not a pool address".into()));
    }
    let own = crate::community::kept_out_pools_for(&x.svc.store.pg, Some(&c.cfg.mint)).await?;
    let row = if own.contains(&pool) {
        None
    } else {
        mb_store::community_fast::verdict(&x.svc.store.pg, &pool).await?
    };
    let Some(v) = row else {
        return Err(ServiceError::NotFound(
            "the brain has no graduation verdict for that pool".into(),
        ));
    };
    let mut r = Json(verdict::view(&v)).into_response();
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(r)
}
