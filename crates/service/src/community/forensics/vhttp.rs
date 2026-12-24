//! The validation report's routes and the owner's (merged into
//! `forensics::http::router`, the `/api/v1` twins routed in `dev::v1`):
//!
//! - `GET /api/community/forensics/validation`: the latest pass's report
//!   (JSON; the owner's token adds the failure examples with wallets);
//! - `GET /api/community/forensics/validation.md`: the same as Markdown;
//! - `GET /api/v1/wallets/validation[.md]`: the same through the
//!   developers' door (`mb wallets validation`);
//! - `POST /api/community/owner/forensics/validate` (owner): a pass now
//!   (202 `started`; 409 while one runs);
//! - `GET /api/community/owner/forensics/pairs` (owner): the latest
//!   training export (`mb-pairs/1`: its sidecar and the CSV in base64);
//! - `GET|POST /api/community/owner/forensics/model` (owner): the installed
//!   pairwise model and whether it is used; install one (its three files:
//!   `manifest` and `test_vectors` as text, `model` in base64, the trainer's
//!   `report` optionally). Its big body ([`MODEL_BODY_MAX`]) is read only
//!   for the owner: `web::auth_first` caps everyone without a key at the
//!   public body size before anything is read, and the handler checks the
//!   owner's token before it reads the body at all (F3).
//!
//! The report sits behind the section's gate, exactly as the method cards
//! do ([`super::http::access`]): on the site a holder's session (or the
//! owner's token), through `/api/v1` a working developer key whose wallet
//! holds the minimum (or a partner key, an agent token, the owner's token).
//! Its answers are `private` and vary by `Authorization` and `Cookie`.

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use mb_store::community_forensics_validation as vstore;
use serde_json::{Value, json};

use super::http::{self as fhttp, Door};
use super::serve::{self, Gate};
use super::vjob;
use crate::community::Community;
use crate::community::ownership::serve::Who;
use crate::{Caller, Service};

/// The largest model install accepted (the three files, base64 included).
pub const MODEL_BODY_MAX: usize = 8 * 1024 * 1024;

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    Router::new()
        .route("/api/community/forensics/validation", get(report))
        .route("/api/community/forensics/validation.md", get(report_md))
        .route(
            "/api/community/owner/forensics/validate",
            post(validate_now),
        )
        .route("/api/community/owner/forensics/pairs", get(pairs))
        .route(
            "/api/community/owner/forensics/model",
            get(model)
                .post(install)
                .layer(DefaultBodyLimit::max(MODEL_BODY_MAX))
                .layer(axum::middleware::from_fn_with_state(
                    svc.clone(),
                    crate::community::web::auth_first,
                )),
        )
        .with_state(Ctx { svc, c })
}

fn cache(mut r: Response, rule: &'static str) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(rule));
    r.headers_mut().insert(
        header::VARY,
        HeaderValue::from_static("Authorization, Cookie"),
    );
    r
}

fn refuse(status: u16, code: &str, words: &str) -> Response {
    let s = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    cache(
        (s, Json(json!({"error": words, "code": code}))).into_response(),
        "no-store",
    )
}

fn failed(e: anyhow::Error) -> Response {
    tracing::warn!(error = %format!("{e:#}"), "forensics: a validation route failed");
    refuse(
        500,
        "failed",
        "Wallet Forensics couldn't read this just now; try again in a minute.",
    )
}

const OFF: &str = "Wallet Forensics is off on this brain.";

fn bearer(h: &HeaderMap) -> Option<&str> {
    h.get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
}

fn owner(x: &Ctx, h: &HeaderMap) -> Result<Arc<Community>, Response> {
    if x.svc.caller(bearer(h)) != Caller::Owner {
        return Err(refuse(403, "owner", "Only the brain's owner can do this."));
    }
    x.c.clone().ok_or_else(|| refuse(404, "off", OFF))
}

/// The latest report as answers show it to `who` (`None`: no pass yet).
async fn latest(
    svc: &Service,
    c: &Community,
    who: &Who,
) -> Result<Option<(Value, String)>, Response> {
    let pg = &c.reads.svc(svc).store.pg;
    let g = Gate::load(pg, who, false).await.map_err(failed)?;
    let r = vstore::latest_report(pg).await.map_err(failed)?;
    Ok(r.map(|r| {
        let mut v = serve::validation_json(&r, &g);
        v["format"] = json!(super::validate::SUITE);
        v["kind"] = json!("validation");
        v["report"] = r.report.clone();
        v["markdown"] = json!(r.markdown);
        (v, r.markdown)
    }))
}

/// Every answer goes to one caller (a holder's session, a key or the
/// owner): never kept by a shared cache.
const PRIVATE: &str = "private, max-age=60";

const NONE_YET: &str =
    "No validation pass has run yet: behavioural links stay \"not yet measured\" and internal.";

/// The report as JSON, once the gate lets `who` in.
async fn json_for(svc: &Service, c: &Community, who: &Who) -> Response {
    match latest(svc, c, who).await {
        Ok(Some((v, _))) => cache(Json(v).into_response(), PRIVATE),
        Ok(None) => cache(
            Json(
                json!({"format": super::validate::SUITE, "kind": "validation", "state": "none",
                        "headline": NONE_YET}),
            )
            .into_response(),
            PRIVATE,
        ),
        Err(r) => r,
    }
}

/// The report as Markdown, once the gate lets `who` in.
async fn md_for(svc: &Service, c: &Community, who: &Who) -> Response {
    let text = match latest(svc, c, who).await {
        Ok(Some((_, md))) => md,
        Ok(None) => format!("# Wallet Forensics: validation report\n\n{NONE_YET}\n"),
        Err(r) => return r,
    };
    let mut r = text.into_response();
    r.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/markdown; charset=utf-8"),
    );
    cache(r, PRIVATE)
}

/// The site's door: [`fhttp::access`] with [`Door::Site`], as the method
/// cards.
async fn site(x: &Ctx, h: &HeaderMap) -> Result<(Arc<Community>, Who), Response> {
    let Some(c) = x.c.clone() else {
        return Err(refuse(404, "off", OFF));
    };
    match fhttp::access(&x.svc, &c, h, Door::Site).await {
        Ok(who) => Ok((c, who)),
        Err(d) => Err(fhttp::denied(&d)),
    }
}

async fn report(State(x): State<Ctx>, h: HeaderMap) -> Response {
    match site(&x, &h).await {
        Ok((c, who)) => json_for(&x.svc, &c, &who).await,
        Err(r) => r,
    }
}

async fn report_md(State(x): State<Ctx>, h: HeaderMap) -> Response {
    match site(&x, &h).await {
        Ok((c, who)) => md_for(&x.svc, &c, &who).await,
        Err(r) => r,
    }
}

/// `GET /api/v1/wallets/validation` (a key, as `/api/v1/wallets/methods`).
pub async fn v1_report(State(svc): State<Service>, h: HeaderMap) -> Response {
    match fhttp::v1_access(&svc, &h).await {
        Ok((c, who)) => json_for(&svc, &c, &who).await,
        Err(r) => r,
    }
}

/// `GET /api/v1/wallets/validation.md` (a key).
pub async fn v1_report_md(State(svc): State<Service>, h: HeaderMap) -> Response {
    match fhttp::v1_access(&svc, &h).await {
        Ok((c, who)) => md_for(&svc, &c, &who).await,
        Err(r) => r,
    }
}

async fn validate_now(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let c = match owner(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if vjob::start_now(&x.svc, &c) {
        cache(
            (
                StatusCode::ACCEPTED,
                Json(json!({"status": "started", "words": "A validation pass started; its report replaces the latest at GET /api/community/forensics/validation when it ends."})),
            )
                .into_response(),
            "no-store",
        )
    } else {
        refuse(409, "busy", "A validation pass is already under way.")
    }
}

async fn pairs(State(x): State<Ctx>, h: HeaderMap) -> Response {
    if let Err(r) = owner(&x, &h) {
        return r;
    }
    match vstore::latest_pairs(&x.svc.store.pg).await {
        Ok(Some((id, rows, meta, csv))) => cache(
            Json(json!({"report": id, "rows": rows, "meta": meta,
                        "csv": base64::engine::general_purpose::STANDARD.encode(csv)}))
            .into_response(),
            "no-store",
        ),
        Ok(None) => refuse(
            404,
            "not_found",
            "No training export yet: a validation pass writes one once the tape's earlier half has enough paper-trail pairs.",
        ),
        Err(e) => failed(e),
    }
}

async fn model(State(x): State<Ctx>, h: HeaderMap) -> Response {
    if let Err(r) = owner(&x, &h) {
        return r;
    }
    match vjob::model_status(&x.svc).await {
        Ok(v) => cache(Json(v).into_response(), "no-store"),
        Err(e) => failed(e),
    }
}

async fn install(State(x): State<Ctx>, h: HeaderMap, body: axum::body::Body) -> Response {
    // The owner first: nobody else's body is read at all.
    let c = match owner(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let Ok(bytes) = axum::body::to_bytes(body, MODEL_BODY_MAX).await else {
        return refuse(
            413,
            "too_large",
            &format!(
                "A model install is at most {} MB.",
                MODEL_BODY_MAX / (1024 * 1024)
            ),
        );
    };
    let Ok(b) = serde_json::from_slice::<Value>(&bytes) else {
        return refuse(
            400,
            "bad_request",
            "Send JSON: {manifest, model (base64), test_vectors, report}.",
        );
    };
    let (Some(manifest), Some(model), Some(vectors)) = (
        b["manifest"].as_str(),
        b["model"]
            .as_str()
            .and_then(|m| base64::engine::general_purpose::STANDARD.decode(m).ok()),
        b["test_vectors"].as_str(),
    ) else {
        return refuse(
            400,
            "bad_request",
            "manifest and test_vectors are text, model is base64 (the artifact's three files).",
        );
    };
    let report = if b["report"].is_object() {
        b["report"].clone()
    } else {
        json!({})
    };
    match vjob::install(
        &x.svc,
        manifest.as_bytes(),
        &model,
        vectors.as_bytes(),
        report,
        "owner",
        c.now(),
    )
    .await
    {
        Ok(v) => cache(Json(v).into_response(), "no-store"),
        Err(e) => refuse(
            422,
            "refused",
            &crate::community::live::clean(&format!("{e:#}"), 400).unwrap_or_default(),
        ),
    }
}
