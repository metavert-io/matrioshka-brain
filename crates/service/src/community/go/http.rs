//! The routes of "Ask, share, reach" (merged into the community router):
//!
//! - `POST /api/community/shares/{id}/seen` `{}` (JSON from this site's own
//!   pages; the share page's script after the page showed): counts the
//!   visit (see `reach`). Always 204 with nothing in it, refused or not.
//! - `GET /api/community/go`: the live bounties holders can share toward
//!   (none unless the key is set and the feature on): `{on, bounties:
//!   [{task_id, visitors, link, title, ends_at, needs: {kind, tokens}}]}`.
//! - `GET /api/community/go/mine` (session): the same, and each of the
//!   wallet's shares' progress toward them: `{on, bounties, shares: [{id,
//!   reach: [{task_id, opened, needed, state, why, verified_at}]}]}`; only
//!   ever the signed-in wallet's own.
//! - Owner (the owner token as `Authorization: Bearer`, never a cookie):
//!   `GET /api/community/owner/go` (bounties with their counts,
//!   confirmations, failures, today's calls); `POST
//!   /api/community/owner/go/bounties {task_id, visitors, min_stake?,
//!   since?, link?}` (looked up on pump.fun first when the key is set);
//!   `GET …/bounties/{task}` (one, with its confirmations and their tries);
//!   `POST …/bounties/{task}/pause|resume|delete`; `POST
//!   …/owner/go/attestations/{id}/retry`.
//!
//! Refusals are JSON `{error, code}`.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, NaiveDate, Utc};
use mb_store::community_go::{self as store, Attestation, Bounty};
use serde::Deserialize;
use serde_json::{Value, json};

use super::job::{self, Looked};
use super::{Cfg, api, bounty_link, link_of, live, needs, reach, task_id};
use crate::community::{Community, short_wallet, siws};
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
        .route("/api/community/shares/{id}/seen", post(seen).layer(small()))
        .route("/api/community/go", get(public))
        .route("/api/community/go/mine", get(mine))
        .route("/api/community/owner/go", get(owner_view))
        .route(
            "/api/community/owner/go/bounties",
            post(owner_add).layer(small()),
        )
        .route("/api/community/owner/go/bounties/{task}", get(owner_show))
        .route(
            "/api/community/owner/go/bounties/{task}/{action}",
            post(owner_state).layer(small()),
        )
        .route(
            "/api/community/owner/go/attestations/{id}/retry",
            post(owner_retry).layer(small()),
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
        "This isn't on for this brain.",
    )
}

fn internal(e: impl std::fmt::Display) -> Response {
    tracing::warn!(error = %e, "go: a request failed");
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

fn ok(v: Value) -> Response {
    cache(Json(v).into_response(), "no-store")
}

fn ms(t: Option<DateTime<Utc>>) -> Value {
    json!(t.map(|t| t.timestamp_millis()))
}

// ---- the beacon ----

/// Every answer of the beacon's, whatever happened: it reveals nothing.
fn nothing() -> Response {
    cache(StatusCode::NO_CONTENT.into_response(), "no-store")
}

async fn seen(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(c) = x.c.clone() else {
        return nothing();
    };
    // Not JSON from this site's own page (CSRF): not counted, answered the
    // same as a visit.
    if let Err(e) = siws::check_post(&c, &h) {
        tracing::debug!(error = ?e, "go: a beacon was refused");
        return nothing();
    }
    let s = reach::seen(&x.svc, &c, &id, &h).await;
    tracing::debug!(?s, "go: a share was opened");
    nothing()
}

// ---- holders ----

/// A bounty as holders see it.
pub fn bounty_public(b: &Bounty, cfg: &Cfg) -> Value {
    let (kind, tokens) = needs(b, cfg);
    json!({
        "task_id": b.task_id,
        "visitors": b.visitors,
        "link": link_of(b),
        "title": b.title.as_deref().map(|t| crate::community::names::scrub(t).into_owned()),
        "ends_at": ms(b.ends_at),
        "needs": {"kind": kind, "tokens": tokens},
    })
}

/// The bounties holders can share toward now (none without the key, or
/// with the feature off).
async fn live_bounties(x: &Ctx, c: &Community) -> anyhow::Result<(Cfg, Vec<Bounty>, Vec<Bounty>)> {
    let cfg = Cfg::load(&x.svc).await?;
    let all = store::bounties(&x.svc.store.pg, true).await?;
    let now = c.now();
    let on = cfg.on && c.go.has_key();
    let live_b = all.iter().filter(|b| on && live(b, now)).cloned().collect();
    Ok((cfg, live_b, all))
}

async fn public(State(x): State<Ctx>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    match live_bounties(&x, &c).await {
        Ok((cfg, live_b, _)) => cache(
            Json(json!({"on": !live_b.is_empty(),
                        "bounties": live_b.iter().map(|b| bounty_public(b, &cfg)).collect::<Vec<_>>()}))
            .into_response(),
            "public, max-age=30",
        ),
        Err(e) => internal(format!("{e:#}")),
    }
}

/// A share's progress toward one bounty, for its sharer.
fn progress(share: &str, opened: i64, b: &Bounty, atts: &[Attestation]) -> Value {
    let mine = atts
        .iter()
        .find(|a| a.task_id == b.task_id && a.share == share && a.state != "cancelled");
    let other = atts.iter().find(|a| {
        a.task_id == b.task_id
            && a.share != share
            && matches!(
                a.state.as_str(),
                "waiting" | "pending" | "sending" | "verified"
            )
    });
    let (state, why, verified_at) = match (mine, other) {
        (Some(a), _) => (
            match a.state.as_str() {
                "waiting" => "waiting",
                "pending" | "sending" => "confirming",
                "verified" => "confirmed",
                _ => "failed",
            },
            a.why
                .as_deref()
                .and_then(|w| w.split(':').next())
                .map(String::from),
            a.verified_at,
        ),
        (None, Some(o)) => (
            if o.state == "verified" {
                "other_confirmed"
            } else {
                "other_share"
            },
            None,
            None,
        ),
        (None, None) if opened >= b.visitors as i64 => ("reached", None, None),
        (None, None) => ("counting", None, None),
    };
    json!({"task_id": b.task_id, "opened": opened, "needed": b.visitors, "state": state,
           "why": why, "verified_at": ms(verified_at)})
}

async fn mine(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let wallet = match siws::require_session(&x.svc, &c, &h).await {
        Ok(w) => w,
        Err(e) => return from_service(e),
    };
    let pg = &x.svc.store.pg;
    let (cfg, live_b, all) = match live_bounties(&x, &c).await {
        Ok(v) => v,
        Err(e) => return internal(format!("{e:#}")),
    };
    let atts = match store::attestations_of_wallet(pg, &wallet).await {
        Ok(a) => a,
        Err(e) => return internal(e),
    };
    if live_b.is_empty() && atts.is_empty() {
        return ok(json!({"on": false, "bounties": [], "shares": []}));
    }
    let shares = match mb_store::community_share::shares_of(pg, &wallet, 100).await {
        Ok(s) => s,
        Err(e) => return internal(e),
    };
    let ids: Vec<String> = shares.iter().map(|s| s.id.clone()).collect();
    let counts: HashMap<String, i64> = match store::visitors_of(pg, &ids).await {
        Ok(v) => v.into_iter().collect(),
        Err(e) => return internal(e),
    };
    let mut out = vec![];
    for s in &shares {
        if s.turn.is_none() || s.snapshot["kind"] == "lab" {
            continue;
        }
        let opened = counts.get(&s.id).copied().unwrap_or(0);
        let mut reach: Vec<Value> = live_b
            .iter()
            .filter(|b| s.created_at >= b.since)
            .map(|b| progress(&s.id, opened, b, &atts))
            .collect();
        // Confirmed for a bounty that has ended or was paused: still said.
        for a in atts
            .iter()
            .filter(|a| a.share == s.id && a.state == "verified")
        {
            if !live_b.iter().any(|b| b.task_id == a.task_id)
                && let Some(b) = all.iter().find(|b| b.task_id == a.task_id)
            {
                reach.push(progress(&s.id, opened, b, &atts));
            }
        }
        if !reach.is_empty() {
            out.push(json!({"id": s.id, "reach": reach}));
        }
    }
    ok(json!({"on": !live_b.is_empty(),
              "bounties": live_b.iter().map(|b| bounty_public(b, &cfg)).collect::<Vec<_>>(),
              "shares": out}))
}

// ---- the owner ----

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

fn bounty_owner(b: &Bounty, cfg: &Cfg, now: DateTime<Utc>, counts: &Counts) -> Value {
    let mut v = bounty_public(b, cfg);
    v["min_stake"] = json!(b.min_stake);
    v["since"] = json!(b.since.timestamp_millis());
    v["state"] = json!(b.state);
    v["added_at"] = json!(b.added_at.timestamp_millis());
    v["check"] = json!({"state": b.check_state, "at": ms(b.checked_at), "status": b.check_status});
    v["live"] = json!(live(b, now));
    v["own_link"] = json!(b.link);
    let by = counts.by_state.get(&b.task_id);
    let n = |s: &str| by.and_then(|m| m.get(s)).copied().unwrap_or(0);
    let (shares, reached) = counts.reach.get(&b.task_id).copied().unwrap_or((0, 0));
    v["counts"] = json!({
        "shares_opened": shares, "reached": reached,
        "waiting": n("waiting"), "pending": n("pending") + n("sending"),
        "verified": n("verified"), "failed": n("failed"), "cancelled": n("cancelled"),
    });
    v
}

#[derive(Default)]
struct Counts {
    by_state: HashMap<String, HashMap<String, i64>>,
    reach: HashMap<String, (i64, i64)>,
}

async fn counts(pg: &sqlx::PgPool) -> anyhow::Result<Counts> {
    let mut out = Counts::default();
    for (t, s, n) in store::counts_by_state(pg).await? {
        out.by_state.entry(t).or_default().insert(s, n);
    }
    for (t, s, r) in store::reach_counts(pg).await? {
        out.reach.insert(t, (s, r));
    }
    Ok(out)
}

fn attestation_owner(a: &Attestation) -> Value {
    json!({
        "id": a.id, "task_id": a.task_id, "wallet": short_wallet(&a.wallet), "share": a.share,
        "visitors": a.visitors, "state": a.state, "why": a.why, "tries": a.tries,
        "next_at": ms(a.next_at), "created_at": a.created_at.timestamp_millis(),
        "sent_at": ms(a.sent_at), "verified_at": ms(a.verified_at), "already": a.already,
        "last_status": a.last_status, "last_error": a.last_error,
    })
}

async fn owner_view(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let c = match owner(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let pg = &x.svc.store.pg;
    let now = c.now();
    let read = async {
        let cfg = Cfg::load(&x.svc).await?;
        let bounties = store::bounties(pg, true).await?;
        let counts = counts(pg).await?;
        let atts = store::attestations(pg, None, 200).await?;
        let today =
            mb_store::community_narratives::outside_count(pg, now.date_naive(), api::KIND).await?;
        anyhow::Ok((cfg, bounties, counts, atts, today))
    };
    match read.await {
        Ok((cfg, bounties, counts, atts, today)) => ok(json!({
            "on": cfg.on,
            "key": c.go.has_key(),
            "origin": cfg.origin,
            "calls": {"today": today, "per_day": cfg.calls_per_day, "per_minute": cfg.per_minute},
            "address_shares_per_day": cfg.address_shares_per_day,
            "bounties": bounties.iter().map(|b| bounty_owner(b, &cfg, now, &counts)).collect::<Vec<_>>(),
            "attestations": atts.iter().map(attestation_owner).collect::<Vec<_>>(),
            "settings": {"on": "community.go.on", "origin": "community.go.origin"},
        })),
        Err(e) => internal(format!("{e:#}")),
    }
}

#[derive(Deserialize)]
struct AddIn {
    task_id: String,
    visitors: i64,
    min_stake: Option<f64>,
    /// Milliseconds since 1970, an RFC 3339 time, or a UTC day.
    since: Option<Value>,
    link: Option<String>,
}

/// A time the owner gave: milliseconds, an RFC 3339 time, or a UTC day.
pub fn parse_since(v: &Value) -> Option<DateTime<Utc>> {
    match v {
        Value::Number(n) => n.as_i64().and_then(DateTime::from_timestamp_millis),
        Value::String(s) => {
            let s = s.trim();
            DateTime::parse_from_rfc3339(s)
                .ok()
                .map(|t| t.with_timezone(&Utc))
                .or_else(|| {
                    NaiveDate::parse_from_str(s, "%Y-%m-%d")
                        .ok()
                        .and_then(|d| d.and_hms_opt(0, 0, 0))
                        .map(|t| t.and_utc())
                })
        }
        _ => None,
    }
}

async fn owner_add(State(x): State<Ctx>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    let c = match owner_post(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let Ok(b) = serde_json::from_slice::<AddIn>(&body) else {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "Send {task_id, visitors, min_stake?, since?, link?}.",
        );
    };
    let Some(task) = task_id(&b.task_id) else {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_task",
            "The task id must be a UUID (pump.fun's bounty id).",
        );
    };
    if !(1..=100_000).contains(&b.visitors) {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_visitors",
            "visitors must be a whole number from 1 to 100,000.",
        );
    }
    if b.min_stake
        .is_some_and(|m| !m.is_finite() || !(0.0..1e15).contains(&m))
    {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_min_stake",
            "min_stake must be a number of tokens, 0 or more.",
        );
    }
    let link = match b.link.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
        None => None,
        Some(l) => match bounty_link(l) {
            Some(l) => Some(l),
            None => {
                return refuse(
                    StatusCode::BAD_REQUEST,
                    "bad_link",
                    "The link must be an https address on pump.fun (pump.fun or a name under it), at most 300 characters.",
                );
            }
        },
    };
    let now = c.now();
    let since = match &b.since {
        None | Some(Value::Null) => now,
        Some(v) => match parse_since(v) {
            Some(t) => t,
            None => {
                return refuse(
                    StatusCode::BAD_REQUEST,
                    "bad_since",
                    "since must be a time (2026-12-20T15:00:00Z), a day (2026-12-20) or milliseconds.",
                );
            }
        },
    };
    let pg = &x.svc.store.pg;
    let cfg = match Cfg::load(&x.svc).await {
        Ok(c) => c,
        Err(e) => return internal(format!("{e:#}")),
    };
    // Looked up first when the key is set: one pump.fun doesn't have, or
    // won't show, isn't added.
    let looked = if c.go.has_key() {
        let (looked, checked, found_link) = job::fetch_bounty(&x.svc, &c, &cfg, &task).await;
        match looked {
            Looked::NotFound => {
                return refuse(
                    StatusCode::NOT_FOUND,
                    "no_bounty",
                    &format!("pump.fun has no bounty {task}. Nothing was added."),
                );
            }
            Looked::Refused(s) => {
                return refuse(
                    StatusCode::CONFLICT,
                    "refused",
                    &format!(
                        "pump.fun refused to look the bounty up (HTTP {s}): the key may not be approved yet, or the bounty's creator hasn't allowed this integration. Nothing was added."
                    ),
                );
            }
            l => Some((l, checked, found_link)),
        }
    } else {
        None
    };
    if let Err(e) = store::add_bounty(
        pg,
        &store::NewBounty {
            task_id: &task,
            visitors: b.visitors as i32,
            min_stake: b.min_stake,
            since,
            link: link.as_deref(),
            now,
        },
    )
    .await
    {
        return internal(format!("{e:#}"));
    }
    let note = match looked {
        Some((l, checked, found_link)) => {
            if let Err(e) = job::record_check(&x.svc, &c, &task, &checked, found_link.as_deref()).await {
                return internal(format!("{e:#}"));
            }
            match l {
                Looked::Later(why) => {
                    let found = match store::bounty(pg, &task).await {
                        Ok(b) => b.is_some_and(|b| b.check_state == "found"),
                        Err(e) => return internal(format!("{e:#}")),
                    };
                    Some(if found {
                        format!(
                            "Updated. pump.fun couldn't be asked again just now ({why}); it stays as pump.fun confirmed it before."
                        )
                    } else {
                        format!(
                            "Added, but not looked up yet ({why}); the brain tries again every 10 minutes, and it isn't live until pump.fun confirms it."
                        )
                    })
                }
                _ => None,
            }
        }
        None => Some(
            "Added. Nothing happens until pump.fun's key is set (PUMP_GO_API_KEY): then the brain looks the bounty up, and it goes live once pump.fun confirms it."
                .into(),
        ),
    };
    show(&x, &c, &task, note).await
}

async fn show(x: &Ctx, c: &Community, task: &str, note: Option<String>) -> Response {
    let pg = &x.svc.store.pg;
    let read = async {
        let cfg = Cfg::load(&x.svc).await?;
        let b = store::bounty(pg, task).await?;
        let counts = counts(pg).await?;
        let atts = store::attestations(pg, Some(task), 500).await?;
        let ids: Vec<i64> = atts.iter().map(|a| a.id).collect();
        let tries = store::attempts(pg, &ids).await?;
        anyhow::Ok((cfg, b, counts, atts, tries))
    };
    match read.await {
        Ok((cfg, Some(b), counts, atts, tries)) => {
            let mut v = bounty_owner(&b, &cfg, c.now(), &counts);
            v["details"] = b.details.clone().unwrap_or(Value::Null);
            v["attestations"] = json!(
                atts.iter()
                    .map(|a| {
                        let mut j = attestation_owner(a);
                        j["tries_made"] = json!(
                            tries
                                .iter()
                                .filter(|t| t.attestation == a.id)
                                .take(20)
                                .map(|t| json!({"at": t.at.timestamp_millis(), "status": t.status,
                                                "outcome": t.outcome, "detail": t.detail, "ms": t.ms}))
                                .collect::<Vec<_>>()
                        );
                        j
                    })
                    .collect::<Vec<_>>()
            );
            v["note"] = json!(note);
            ok(v)
        }
        Ok((_, None, ..)) => refuse(StatusCode::NOT_FOUND, "not_found", "No such bounty here."),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn owner_show(State(x): State<Ctx>, h: HeaderMap, Path(task): Path<String>) -> Response {
    let c = match owner(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let Some(task) = task_id(&task) else {
        return refuse(StatusCode::NOT_FOUND, "not_found", "No such bounty here.");
    };
    show(&x, &c, &task, None).await
}

async fn owner_state(
    State(x): State<Ctx>,
    h: HeaderMap,
    Path((task, action)): Path<(String, String)>,
) -> Response {
    let c = match owner_post(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let Some(task) = task_id(&task) else {
        return refuse(StatusCode::NOT_FOUND, "not_found", "No such bounty here.");
    };
    let state = match action.as_str() {
        "pause" => "paused",
        "resume" => "live",
        "delete" => "removed",
        _ => {
            return refuse(
                StatusCode::NOT_FOUND,
                "not_found",
                "pause, resume or delete.",
            );
        }
    };
    match store::set_bounty_state(&x.svc.store.pg, &task, state, c.now()).await {
        Ok(true) => show(&x, &c, &task, None).await,
        Ok(false) => refuse(StatusCode::NOT_FOUND, "not_found", "No such bounty here."),
        Err(e) => internal(format!("{e:#}")),
    }
}

async fn owner_retry(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    let c = match owner_post(&x, &h) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match store::retry(&x.svc.store.pg, id, c.now()).await {
        Ok(true) => ok(json!({"retried": true})),
        Ok(false) => refuse(
            StatusCode::CONFLICT,
            "not_failed",
            "Only a confirmation that failed can be tried again, and only while its wallet has no other one for the bounty.",
        ),
        Err(e) => internal(format!("{e:#}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owners_times_are_read_three_ways() {
        let want = DateTime::parse_from_rfc3339("2026-12-20T15:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(parse_since(&json!("2026-12-20T15:00:00Z")), Some(want));
        assert_eq!(parse_since(&json!(want.timestamp_millis())), Some(want));
        assert_eq!(
            parse_since(&json!("2026-12-20")).map(|t| t.timestamp()),
            Some(want.timestamp() - 15 * 3600)
        );
        assert_eq!(parse_since(&json!("tomorrow")), None);
        assert_eq!(parse_since(&json!(true)), None);
    }
}
