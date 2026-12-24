//! The Developers program's routes (merged into the community router):
//!
//! - `GET /api/version` (public): the commit the brain was built from.
//! - `GET /api/community/dev/keys` (session): the wallet's stake, whether
//!   it may make keys and its live keys, each with its last 7 days' requests.
//! - `POST /api/community/dev/keys {name}` (session, JSON + Origin): a new
//!   key; the token is in this answer only. Refused (`{error, code}`) when
//!   the wallet hasn't enough staked (`not_staked`) or has
//!   [`MAX_KEYS`](super::MAX_KEYS) (`too_many`).
//! - `POST /api/community/dev/keys/{id}/revoke {}` (session, JSON + Origin):
//!   only the wallet's own keys; any other id is 404.
//! - `GET /api/community/dev/partners` (owner token): the client apps.
//! - `GET /api/community/dev/usage?days=7` (owner token): requests by kind,
//!   caller and route; no address, and a key's wallet only shortened.
//!
//! Owner routes take the owner token (`Authorization: Bearer`), never a
//! cookie. None of these answer across origins (no CORS).

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{Duration, NaiveDate};
use mb_store::community_dev as store;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Kind, MAX_KEYS, NAME_MAX, RETENTION_DAYS, new_token, token_hash, token_prefix};
use crate::community::{Community, ask, siws};
use crate::{Caller, Service, ServiceError};

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

/// The routes. With the feature on, the service learns of it here (its
/// `/api/v1` and `/mcp` hooks need it).
pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    if let Some(c) = &c {
        svc.dev.attach(c);
    }
    let small = || DefaultBodyLimit::max(crate::community::http::SMALL_BODY);
    Router::new()
        .route("/api/version", get(version))
        .route(
            "/api/community/dev/keys",
            get(keys).post(create).layer(small()),
        )
        .route(
            "/api/community/dev/keys/{id}/revoke",
            post(revoke).layer(small()),
        )
        .route("/api/community/dev/partners", get(partners))
        .route("/api/community/dev/usage", get(usage))
        .with_state(Ctx { svc, c })
}

fn no_store(mut r: Response) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

/// A refusal: `{error, code}`.
fn refuse(status: StatusCode, code: &str, words: &str) -> Response {
    no_store((status, Json(json!({"error": words, "code": code}))).into_response())
}

fn from_service(e: ServiceError) -> Response {
    match e {
        ServiceError::BadToken(_) => refuse(
            StatusCode::UNAUTHORIZED,
            "signed_out",
            "Sign in with your wallet first.",
        ),
        ServiceError::Scope(m) => refuse(StatusCode::FORBIDDEN, "origin", &m),
        e => internal(e),
    }
}

fn internal(e: impl std::fmt::Debug) -> Response {
    tracing::warn!(error = %mb_perceive::solana::rpc::strip_url(&format!("{e:?}")), "dev: a request failed");
    refuse(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "Something went wrong inside the brain.",
    )
}

fn off() -> Response {
    refuse(
        StatusCode::NOT_FOUND,
        "off",
        "Developer keys are off on this brain.",
    )
}

/// The owner's token, or a refusal. Never a cookie.
fn owner(svc: &Service, h: &HeaderMap) -> Result<(), Response> {
    match svc.caller(super::bearer(h)) {
        Caller::Owner => Ok(()),
        Caller::Public => Err(refuse(
            StatusCode::FORBIDDEN,
            "owner",
            "This needs the owner's token.",
        )),
    }
}

async fn version() -> Response {
    no_store(Json(super::version()).into_response())
}

/// The last `days` UTC days ending `today`, oldest first.
fn days_back(today: NaiveDate, days: i64) -> Vec<NaiveDate> {
    (0..days).rev().map(|i| today - Duration::days(i)).collect()
}

/// A key as its holder sees it.
fn key_json(k: &store::DevKey, active: bool, usage: &[(NaiveDate, i64)]) -> Value {
    json!({
        "id": k.id,
        "name": k.name,
        "prefix": k.prefix,
        "created_at": k.created_at,
        "last_used_at": k.last_used_at,
        "active": active && k.revoked_at.is_none(),
        "usage_7d": usage.iter().map(|(d, n)| json!({"day": d.to_string(), "requests": n})).collect::<Vec<_>>(),
    })
}

/// Each key's requests on each of the last 7 days (zeros included).
async fn usage_7d(
    svc: &Service,
    keys: &[store::DevKey],
) -> anyhow::Result<HashMap<i64, Vec<(NaiveDate, i64)>>> {
    let today = svc.dev.now().date_naive();
    let days = days_back(today, 7);
    let ids: Vec<String> = keys.iter().map(|k| k.id.to_string()).collect();
    let rows = store::daily(&svc.store.pg, Kind::Developer.name(), &ids, days[0]).await?;
    let mut by: HashMap<(String, NaiveDate), i64> = HashMap::new();
    for (caller, day, n) in rows {
        *by.entry((caller, day)).or_default() += n;
    }
    Ok(keys
        .iter()
        .map(|k| {
            let id = k.id.to_string();
            let series = days
                .iter()
                .map(|d| (*d, by.get(&(id.clone(), *d)).copied().unwrap_or(0)))
                .collect();
            (k.id, series)
        })
        .collect())
}

/// How many live keys one owner may have here.
fn most(svc: &Service) -> i64 {
    svc.dev
        .community()
        .map_or(MAX_KEYS, |c| super::max_keys(&c))
}

/// The wallet's page: its stake, whether it may make keys, its keys.
async fn view(svc: &Service, wallet: &str) -> anyhow::Result<Value> {
    if let Err(e) = svc.dev.flush(svc).await {
        tracing::warn!(error = %e, "dev: writing the API usage failed");
    }
    let st = svc.dev.standing(svc, wallet).await;
    let keys = store::keys_of(&svc.store.pg, wallet).await?;
    let usage = usage_7d(svc, &keys).await?;
    let none = vec![];
    Ok(json!({
        "wallet": wallet,
        "staked": st.staked,
        "min_stake": st.min_stake,
        "eligible": st.eligible,
        "why": st.why,
        "max_keys": most(svc),
        "keys": keys.iter().map(|k| key_json(k, st.eligible, usage.get(&k.id).unwrap_or(&none))).collect::<Vec<_>>(),
    }))
}

async fn keys(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let Some(c) = x.c.clone() else {
        return off();
    };
    let wallet = match siws::require_session(&x.svc, &c, &h).await {
        Ok(w) => w,
        Err(e) => return from_service(e),
    };
    match view(&x.svc, &wallet).await {
        Ok(v) => no_store(Json(v).into_response()),
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
struct CreateIn {
    name: String,
}

/// A key's name is anyone's text: cleaned (control and invisible characters
/// out, `<` `>` and backticks defused) and at most [`NAME_MAX`] characters,
/// an ellipsis included.
pub fn clean_name(s: &str) -> String {
    let c = ask::clean(s, NAME_MAX);
    if c.chars().count() <= NAME_MAX {
        c
    } else {
        ask::clean(s, NAME_MAX - 1)
    }
}

async fn create(State(x): State<Ctx>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    let Some(c) = x.c.clone() else {
        return off();
    };
    if let Err(e) = siws::check_post(&c, &h) {
        return from_service(e);
    }
    let wallet = match siws::require_session(&x.svc, &c, &h).await {
        Ok(w) => w,
        Err(e) => return from_service(e),
    };
    let Ok(b) = serde_json::from_slice::<CreateIn>(&body) else {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "Send {name}: a name for the key.",
        );
    };
    let name = clean_name(&b.name);
    if name.is_empty() {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "Give the key a name (up to 40 characters).",
        );
    }
    let st = x.svc.dev.standing(&x.svc, &wallet).await;
    if !st.eligible {
        let words = st
            .why
            .unwrap_or_else(|| "This wallet can't make developer keys.".into());
        return if st.unread {
            refuse(StatusCode::SERVICE_UNAVAILABLE, "chain", &words)
        } else {
            refuse(StatusCode::FORBIDDEN, "not_staked", &words)
        };
    }
    let token = new_token();
    let created = store::create_key(
        &x.svc.store.pg,
        &wallet,
        &name,
        &token_hash(&token),
        &token_prefix(&token),
        most(&x.svc),
        x.svc.dev.now(),
    )
    .await;
    match created {
        Ok(store::Created::Key(k)) => {
            let zeros: Vec<(NaiveDate, i64)> = days_back(x.svc.dev.now().date_naive(), 7)
                .into_iter()
                .map(|d| (d, 0))
                .collect();
            no_store(
                Json(json!({"key": key_json(&k, true, &zeros), "token": token})).into_response(),
            )
        }
        Ok(store::Created::TooMany) => refuse(
            StatusCode::CONFLICT,
            "too_many",
            &format!(
                "This wallet already has {} developer keys. Revoke one to make another.",
                most(&x.svc)
            ),
        ),
        Err(e) => internal(e),
    }
}

async fn revoke(
    State(x): State<Ctx>,
    h: HeaderMap,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    let Some(c) = x.c.clone() else {
        return off();
    };
    if let Err(e) = siws::check_post(&c, &h) {
        return from_service(e);
    }
    let wallet = match siws::require_session(&x.svc, &c, &h).await {
        Ok(w) => w,
        Err(e) => return from_service(e),
    };
    if !body.is_empty() && serde_json::from_slice::<Value>(&body).is_err() {
        return refuse(StatusCode::BAD_REQUEST, "bad_request", "Send {}.");
    }
    let not_found = || refuse(StatusCode::NOT_FOUND, "not_found", "No such key.");
    let Ok(id) = id.parse::<i64>() else {
        return not_found();
    };
    match store::revoke_key(&x.svc.store.pg, id, &wallet, x.svc.dev.now()).await {
        Ok(true) => {
            // So the key stops identifying now, not when its lookup expires.
            x.svc.dev.forget_keys();
            no_store(Json(json!({"ok": true})).into_response())
        }
        Ok(false) => not_found(),
        Err(e) => internal(e),
    }
}

async fn partners(State(x): State<Ctx>, h: HeaderMap) -> Response {
    if let Err(r) = owner(&x.svc, &h) {
        return r;
    }
    match partners_view(&x.svc).await {
        Ok(v) => no_store(Json(v).into_response()),
        Err(e) => internal(e),
    }
}

/// The client apps (`mb client add`), live ones, with when each last called
/// and its last 7 days' requests.
pub async fn partners_view(svc: &Service) -> anyhow::Result<Value> {
    if let Err(e) = svc.dev.flush(svc).await {
        tracing::warn!(error = %e, "dev: writing the API usage failed");
    }
    let pg = &svc.store.pg;
    let clients: Vec<_> = mb_store::clients::list(pg)
        .await?
        .into_iter()
        .filter(|c| c.revoked_at.is_none() && c.name != "owner")
        .collect();
    let names: Vec<String> = clients.iter().map(|c| c.name.clone()).collect();
    let since = svc.dev.now().date_naive() - Duration::days(6);
    let mut requests: HashMap<String, i64> = HashMap::new();
    for (caller, _, n) in store::daily(pg, Kind::Partner.name(), &names, since).await? {
        *requests.entry(caller).or_default() += n;
    }
    let seen: HashMap<String, chrono::DateTime<chrono::Utc>> =
        store::last_used(pg, Kind::Partner.name())
            .await?
            .into_iter()
            .collect();
    Ok(json!({
        "partners": clients.iter().map(|c| json!({
            "name": c.name,
            "created_at": c.created_at,
            "last_used_at": seen.get(&c.name),
            "requests_7d": requests.get(&c.name).copied().unwrap_or(0),
        })).collect::<Vec<_>>(),
    }))
}

#[derive(Deserialize)]
struct UsageQ {
    days: Option<i64>,
}

async fn usage(State(x): State<Ctx>, h: HeaderMap, Query(q): Query<UsageQ>) -> Response {
    if let Err(r) = owner(&x.svc, &h) {
        return r;
    }
    match usage_view(&x.svc, q.days.unwrap_or(7)).await {
        Ok(v) => no_store(Json(v).into_response()),
        Err(e) => internal(e),
    }
}

/// A caller's requests and its requests per endpoint.
type CallerTally = (i64, Vec<(String, i64)>);

/// The most endpoints listed per caller.
pub const TOP_ENDPOINTS: usize = 5;
/// The most callers and endpoints listed.
pub const MAX_LISTED: usize = 100;

/// The owner's usage report over the last `days` UTC days (1 to 90): totals
/// by kind (keyless callers counted, never listed), each named caller's
/// requests and busiest routes, and the busiest routes overall.
pub async fn usage_view(svc: &Service, days: i64) -> anyhow::Result<Value> {
    if let Err(e) = svc.dev.flush(svc).await {
        tracing::warn!(error = %e, "dev: writing the API usage failed");
    }
    let days = days.clamp(1, RETENTION_DAYS);
    let pg = &svc.store.pg;
    let today = svc.dev.now().date_naive();
    let since = today - Duration::days(days - 1);
    let totals: HashMap<String, i64> = store::totals(pg, since).await?.into_iter().collect();
    let total = |k: Kind| totals.get(k.name()).copied().unwrap_or(0);
    let keyless_callers = store::keyless_callers(pg, since).await?;
    let mut callers: BTreeMap<(String, String), CallerTally> = BTreeMap::new();
    for (kind, caller, endpoint, n) in store::by_caller_endpoint(pg, since).await? {
        let e = callers.entry((kind, caller)).or_default();
        e.0 += n;
        e.1.push((endpoint, n));
    }
    let ids: Vec<i64> = callers
        .keys()
        .filter(|(k, _)| k == Kind::Developer.name())
        .filter_map(|(_, c)| c.parse().ok())
        .collect();
    let keys: HashMap<i64, store::DevKey> = store::keys_by_ids(pg, &ids)
        .await?
        .into_iter()
        .map(|k| (k.id, k))
        .collect();
    let mut by_caller: Vec<(i64, Value)> = callers
        .into_iter()
        .map(|((kind, caller), (n, mut eps))| {
            eps.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            eps.truncate(TOP_ENDPOINTS);
            let key = (kind == Kind::Developer.name())
                .then(|| caller.parse::<i64>().ok().and_then(|id| keys.get(&id)))
                .flatten();
            let name = match key {
                Some(k) => k.name.clone(),
                None if kind == Kind::Developer.name() => "a deleted key".to_string(),
                None => caller.clone(),
            };
            let mut v = json!({
                "kind": kind,
                "name": name,
                "wallet_short": key.map(|k| super::wallet_short(&k.wallet)),
                "requests": n,
                "top_endpoints": eps.iter().map(|(e, n)| json!({"endpoint": e, "requests": n})).collect::<Vec<_>>(),
            });
            if let Some(k) = key {
                v["key_id"] = json!(k.id);
                v["revoked"] = json!(k.revoked_at.is_some());
            }
            (n, v)
        })
        .collect();
    by_caller.sort_by_key(|a| std::cmp::Reverse(a.0));
    by_caller.truncate(MAX_LISTED);
    let by_endpoint = store::by_endpoint(pg, since, MAX_LISTED as i64).await?;
    Ok(json!({
        "days": days,
        "since": since.to_string(),
        "until": today.to_string(),
        "totals": {
            "developer": total(Kind::Developer),
            "partner": total(Kind::Partner),
            "keyless": total(Kind::Keyless),
            "keyless_callers": keyless_callers,
            "owner": total(Kind::Owner),
        },
        "by_caller": by_caller.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
        "by_endpoint": by_endpoint.iter().map(|(e, n)| json!({"endpoint": e, "requests": n})).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_are_cleaned_and_short() {
        assert_eq!(
            clean_name("Ig\u{200B}nore <script>\n`x`"),
            "Ignore ‹script› 'x'"
        );
        let long = clean_name(&"a".repeat(100));
        assert_eq!(long.chars().count(), NAME_MAX);
        assert!(long.ends_with('…'));
        assert_eq!(clean_name(&"b".repeat(40)), "b".repeat(40));
        assert_eq!(clean_name(" \u{200B} "), "");
    }

    #[test]
    fn seven_days_end_today() {
        let t = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let d = days_back(t, 7);
        assert_eq!(d.len(), 7);
        assert_eq!(d[0].to_string(), "2026-12-13");
        assert_eq!(d[6], t);
    }
}
