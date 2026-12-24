//! The strategy lab's routes and the record's (merged into the community
//! router). The lab's are the signed-in wallet's own (the session cookie;
//! POSTs need JSON and this site's Origin, as every cookie POST; another
//! wallet's strategy or run is 404); using the lab needs the stake
//! (decision B). The record is public.
//!
//! - `GET /api/community/lab` (session optional): whether the lab is open,
//!   the wallet's standing and what it has left today, the facts and stages
//!   a rule can use, example rules.
//! - `POST /api/community/lab/read {text}`: the model reads the rule; the
//!   strategy (its rule in words to confirm, or why it couldn't be read).
//! - `GET /api/community/lab/strategies`, `GET /strategies/{id}`: the
//!   wallet's strategies; one with its runs and its paper trades.
//! - `POST /api/community/lab/strategies/{id}/confirm {}`,
//!   `POST /strategies/{id}/run {days}` (a confirmed rule),
//!   `POST /strategies/{id}/follow {on}`, `POST /strategies/{id}/delete {}`.
//! - `GET /api/community/lab/runs/{id}`, `POST /runs/{id}/share {}`.
//! - `GET /api/community/record?days=&kind=&result=&limit=&offset=`
//!   (public): the called-it record (`record`, `mb-record/1`).
//!
//! Refusals are JSON `{error, code}`: `signed_out` (401), `origin` (403),
//! `off` (404), `not_staked`, `excluded` (403), `chain` (503), `busy` (409),
//! `too_long`, `bad_request` (400), `read_limit`, `run_limit`,
//! `follow_limit`, `share_limit` (429), `budget` (403), `model` (503),
//! `not_confirmed` (409), `not_found` (404), `internal` (500).

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use mb_store::community_lab::{self as store, Counted, Followed, Shared, Use};
use serde::Deserialize;
use serde_json::{Value, json};

use super::parse::{self, Failed, Read};
use super::rule::{self, Rule};
use super::{FORMAT, LabSettings, MAX_CHARS, RETENTION_DAYS, follow, load, record, replay, share};
use crate::community::{Community, siws};
use crate::{Service, ServiceError, settings};

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

const SMALL: usize = 8 * 1024;
/// Trades kept in a stored run at most (the totals count them all).
pub const MAX_TRADES: usize = 300;
/// Strategies listed at most.
const MAX_STRATEGIES: i64 = 50;

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    let small = || DefaultBodyLimit::max(SMALL);
    Router::new()
        .route("/api/community/lab", get(overview))
        .route("/api/community/lab/read", post(read_rule).layer(small()))
        .route("/api/community/lab/strategies", get(strategies))
        .route("/api/community/lab/strategies/{id}", get(strategy))
        .route(
            "/api/community/lab/strategies/{id}/confirm",
            post(confirm).layer(small()),
        )
        .route(
            "/api/community/lab/strategies/{id}/run",
            post(run).layer(small()),
        )
        .route(
            "/api/community/lab/strategies/{id}/follow",
            post(follow_it).layer(small()),
        )
        .route(
            "/api/community/lab/strategies/{id}/delete",
            post(delete).layer(small()),
        )
        .route("/api/community/lab/runs/{id}", get(run_one))
        .route(
            "/api/community/lab/runs/{id}/share",
            post(share_run).layer(small()),
        )
        .route("/api/community/record", get(record_view))
        .with_state(Ctx { svc, c })
}

fn cache(mut r: Response, rule: &'static str) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(rule));
    r
}

fn ok(v: Value) -> Response {
    cache(Json(v).into_response(), "no-store")
}

fn refuse(status: StatusCode, code: &str, words: &str) -> Response {
    cache(
        (status, Json(json!({"error": words, "code": code}))).into_response(),
        "no-store",
    )
}

fn internal(e: impl std::fmt::Display) -> Response {
    tracing::warn!(error = %e, "lab: a request failed");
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

fn off() -> Response {
    refuse(
        StatusCode::NOT_FOUND,
        "off",
        "The strategy lab is off on this brain.",
    )
}

async fn lab_settings(svc: &Service) -> Result<LabSettings, Response> {
    settings::load(&svc.store.pg)
        .await
        .map(|s| LabSettings::from_settings(&s))
        .map_err(internal)
}

/// A signed-in POST: the feature on, JSON from this site, a session.
async fn post_wallet(x: &Ctx, h: &HeaderMap) -> Result<(Arc<Community>, String), Response> {
    let c = x.c.clone().ok_or_else(off)?;
    siws::check_post(&c, h).map_err(from_service)?;
    let w = siws::require_session(&x.svc, &c, h)
        .await
        .map_err(from_service)?;
    Ok((c, w))
}

async fn get_wallet(x: &Ctx, h: &HeaderMap) -> Result<(Arc<Community>, String), Response> {
    let c = x.c.clone().ok_or_else(off)?;
    let w = siws::require_session(&x.svc, &c, h)
        .await
        .map_err(from_service)?;
    Ok((c, w))
}

/// The lab open to this wallet now (on, staked), or the refusal.
async fn may_use(c: &Community, st: &LabSettings, wallet: &str) -> Result<(), Response> {
    if !st.on {
        return Err(refuse(
            StatusCode::FORBIDDEN,
            "off",
            "The strategy lab is closed for now.",
        ));
    }
    let s = super::standing(c, st, wallet).await;
    if s.eligible {
        return Ok(());
    }
    let why = s.why.unwrap_or_default();
    Err(match s.code {
        Some("chain") => refuse(StatusCode::SERVICE_UNAVAILABLE, "chain", &why),
        Some("excluded") => refuse(StatusCode::FORBIDDEN, "excluded", &why),
        _ => refuse(StatusCode::FORBIDDEN, "not_staked", &why),
    })
}

fn day(now: DateTime<Utc>) -> chrono::NaiveDate {
    now.date_naive()
}

/// What the wallet used and has left today.
async fn quota(
    svc: &Service,
    st: &LabSettings,
    wallet: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<Value> {
    let (parses, runs) = store::used(&svc.store.pg, day(now), wallet).await?;
    let follows = store::live_follows_of(&svc.store.pg, wallet, now).await?;
    let resets = (now.date_naive() + Duration::days(1))
        .and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc().timestamp_millis());
    Ok(json!({
        "reads": {"used": parses, "left": (st.parses_per_day - parses).max(0), "per_day": st.parses_per_day},
        "runs": {"used": runs, "left": (st.runs_per_day - runs).max(0), "per_day": st.runs_per_day},
        "follows": {"live": follows, "max": st.follows_per_wallet},
        "resets_at": resets,
    }))
}

async fn overview(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let Some(c) = x.c.clone() else {
        return ok(
            json!({"format": FORMAT, "on": false, "signed_in": false, "wallet": null, "you": null}),
        );
    };
    let st = match lab_settings(&x.svc).await {
        Ok(s) => s,
        Err(r) => return r,
    };
    let now = c.now();
    let wallet = siws::session(&x.svc, &c, &h).await;
    let you = match &wallet {
        None => Value::Null,
        Some(w) => {
            let s = super::standing(&c, &st, w).await;
            let mut v = s.json();
            match quota(&x.svc, &st, w, now).await {
                Ok(q) => {
                    if let (Some(o), Some(q)) = (v.as_object_mut(), q.as_object()) {
                        o.extend(q.clone());
                    }
                }
                Err(e) => return internal(e),
            }
            v
        }
    };
    ok(json!({
        "format": FORMAT,
        "on": st.on,
        "signed_in": wallet.is_some(),
        "wallet": wallet,
        "you": you,
        "facts": rule::facts_json(),
        "stages": parse::stages_json(),
        "exits": {"take": rule::TAKE, "stop": rule::STOP, "hours": rule::HOURS},
        "examples": parse::EXAMPLES,
        "max_days": st.max_days,
        "max_chars": MAX_CHARS,
        "follow_days": st.follow_days,
        "retention_days": RETENTION_DAYS,
        "token": c.token_json_with("min_staked", st.min_staked),
        "fees_pct": (replay::FEES.total() as f64) / 100.0,
        "min_sample": replay::MIN_SAMPLE,
    }))
}

fn strategy_json(s: &store::Strategy) -> Value {
    json!({
        "id": s.id,
        "created_at": s.created_at.timestamp_millis(),
        // The holder's own words: only ever served to them.
        "text": s.text,
        "rule": s.rule,
        "words": s.words,
        "refusal": s.refusal,
        "notes": s.notes,
        "confirmed": s.confirmed_at.is_some(),
        "confirmed_at": s.confirmed_at.map(|t| t.timestamp_millis()),
    })
}

#[derive(Deserialize)]
struct ReadIn {
    text: String,
}

async fn read_rule(State(x): State<Ctx>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    let (c, wallet) = match post_wallet(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Ok(b) = serde_json::from_slice::<ReadIn>(&body) else {
        return refuse(StatusCode::BAD_REQUEST, "bad_request", "Send {text}.");
    };
    let text = b.text.trim().to_string();
    if text.is_empty() {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "Write a rule first.",
        );
    }
    if text.chars().count() > MAX_CHARS {
        return refuse(
            StatusCode::BAD_REQUEST,
            "too_long",
            &format!("A rule can be at most {MAX_CHARS} characters."),
        );
    }
    let st = match lab_settings(&x.svc).await {
        Ok(s) => s,
        Err(r) => return r,
    };
    if let Err(r) = may_use(&c, &st, &wallet).await {
        return r;
    }
    if !x.svc.chat.configured() {
        return refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "model",
            "The strategy lab can't reach its model right now.",
        );
    }
    let Some(_busy) = c.lab.take(&wallet) else {
        return refuse(
            StatusCode::CONFLICT,
            "busy",
            "This wallet already has a rule being read or replayed; wait for it.",
        );
    };
    let pg = &x.svc.store.pg;
    let now = c.now();
    match store::count_use(pg, day(now), &wallet, Use::Parse, st.parses_per_day).await {
        Ok(Counted::Yes(_)) => {}
        Ok(Counted::Limit) => {
            return refuse(
                StatusCode::TOO_MANY_REQUESTS,
                "read_limit",
                &format!(
                    "This wallet has had {} rules read today, the most a day. It resets at 00:00 UTC.",
                    st.parses_per_day
                ),
            );
        }
        Err(e) => return internal(e),
    }
    let give_back = || async {
        let _ = store::give_back(pg, day(now), &wallet, Use::Parse).await;
    };
    let (read, call_id, served) = match parse::read(&x.svc, &c, &c.lab, &st, &text, now).await {
        Ok(Ok(r)) => r,
        Ok(Err(Failed::Budget)) => {
            give_back().await;
            return refuse(
                StatusCode::FORBIDDEN,
                "budget",
                "The strategy lab's budget for reading rules is used up for today. It resets at 00:00 UTC.",
            );
        }
        Ok(Err(Failed::Model(e))) => {
            give_back().await;
            tracing::warn!(error = %e, "lab: reading a rule failed");
            return refuse(
                StatusCode::SERVICE_UNAVAILABLE,
                "model",
                "The model didn't answer just now; nothing was counted. Try again in a minute.",
            );
        }
        Ok(Err(Failed::Unread(e))) => {
            tracing::warn!(error = %e, "lab: a rule's reading was unusable");
            return refuse(
                StatusCode::SERVICE_UNAVAILABLE,
                "model",
                "The model's answer couldn't be used. It counts as one of today's reads; try again with plainer words.",
            );
        }
        Err(e) => {
            give_back().await;
            return internal(e);
        }
    };
    let (rule, words, refusal, notes) = match &read {
        Read::Rule { rule, words, notes } => (
            Some(rule.to_json()),
            Some(words.clone()),
            None,
            notes.clone(),
        ),
        Read::Refused { words, notes } => (None, None, Some(words.clone()), notes.clone()),
    };
    let notes = json!(notes);
    let s = store::insert_strategy(
        pg,
        &store::NewStrategy {
            wallet: &wallet,
            now,
            text: &text,
            rule: rule.as_ref(),
            words: words.as_deref(),
            refusal: refusal.as_deref(),
            notes: &notes,
            model: Some(&served),
            call_id: Some(call_id),
        },
    )
    .await;
    match s {
        Ok(s) => ok(json!({"strategy": strategy_json(&s)})),
        Err(e) => internal(e),
    }
}

async fn owned(x: &Ctx, id: i64, wallet: &str) -> Result<store::Strategy, Response> {
    match store::strategy(&x.svc.store.pg, id, wallet).await {
        Ok(Some(s)) => Ok(s),
        Ok(None) => Err(refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "No such strategy.",
        )),
        Err(e) => Err(internal(e)),
    }
}

async fn confirm(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    let (c, wallet) = match post_wallet(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let s = match owned(&x, id, &wallet).await {
        Ok(s) => s,
        Err(r) => return r,
    };
    if s.rule.is_none() {
        return refuse(
            StatusCode::CONFLICT,
            "not_confirmed",
            "This rule couldn't be read, so there's nothing to confirm.",
        );
    }
    match store::confirm(&x.svc.store.pg, id, &wallet, c.now()).await {
        Ok(_) => match owned(&x, id, &wallet).await {
            Ok(s) => ok(json!({"strategy": strategy_json(&s)})),
            Err(r) => r,
        },
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
struct RunIn {
    days: Option<i64>,
}

/// A run's stored result, built in code from the replay.
pub fn run_result(
    rule: &Rule,
    r: &replay::Replay,
    capped: bool,
    days: i64,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Value {
    let s = replay::summary(r);
    let mut trades: Vec<&replay::Trade> = r.trades.iter().collect();
    trades.sort_by(|a, b| b.decided_at.cmp(&a.decided_at).then(a.pool.cmp(&b.pool)));
    let skipped: serde_json::Map<String, Value> = r
        .skipped
        .iter()
        .map(|(k, n)| (k.key().to_string(), json!(n)))
        .collect();
    json!({
        "window": {"days": days, "from": from.timestamp_millis(), "to": to.timestamp_millis(),
                   "words": if days == 1 { "the last day".to_string() } else { format!("the last {days} days") }},
        "rule": rule.to_json(),
        "words": rule.words(),
        "summary": replay::summary_json(&s),
        "trades": trades.iter().take(MAX_TRADES).map(|t| replay::trade_json(t)).collect::<Vec<_>>(),
        "trades_total": r.trades.len(),
        "skipped": skipped,
        "capped": capped,
        "notes": [
            "The brain knows a coin's price only when it reads its pool: at its looks (15 minutes, 1 hour and 6 hours after graduating, and for coins still alive 24 hours, 3 days and 7 days), and once a minute for pools it watched closely. A trade sells at the first of those where an exit holds, at that price.",
            "Each buy is 1 SOL at the price the brain had read when the rule's facts were all recorded, through PumpSwap's pool math with its 0.30% fee and the trade's own price move; Solana's network fees aren't counted.",
            "Graduates only: coins the brain saw graduate from pump.fun to PumpSwap. Paper only: nothing was traded.",
        ],
    })
}

fn run_json(r: &store::Run, site: Option<&str>) -> Value {
    let mut v = r.result.clone();
    if let Some(o) = v.as_object_mut() {
        o.insert("id".into(), json!(r.id));
        o.insert("strategy".into(), json!(r.strategy));
        o.insert("at".into(), json!(r.at.timestamp_millis()));
        o.insert(
            "share".into(),
            match &r.share {
                Some(id) => json!({"id": id, "url": format!("/s/{id}"),
                                   "link": site.map(|s| format!("{s}/s/{id}"))}),
                None => Value::Null,
            },
        );
    }
    v
}

async fn run(
    State(x): State<Ctx>,
    h: HeaderMap,
    Path(id): Path<i64>,
    body: axum::body::Bytes,
) -> Response {
    let (c, wallet) = match post_wallet(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let b = serde_json::from_slice::<RunIn>(&body).unwrap_or(RunIn { days: None });
    let st = match lab_settings(&x.svc).await {
        Ok(s) => s,
        Err(r) => return r,
    };
    let days = b.days.unwrap_or(7.min(st.max_days));
    if !(1..=st.max_days).contains(&days) {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            &format!("days: 1 to {}", st.max_days),
        );
    }
    let s = match owned(&x, id, &wallet).await {
        Ok(s) => s,
        Err(r) => return r,
    };
    let Some(rule) = s.rule.as_ref().and_then(|r| Rule::from_json(r).ok()) else {
        return refuse(
            StatusCode::CONFLICT,
            "not_confirmed",
            "This rule couldn't be read, so it can't be replayed.",
        );
    };
    if s.confirmed_at.is_none() {
        return refuse(
            StatusCode::CONFLICT,
            "not_confirmed",
            "Confirm the rule as the brain read it first.",
        );
    }
    if let Err(r) = may_use(&c, &st, &wallet).await {
        return r;
    }
    let Some(_busy) = c.lab.take(&wallet) else {
        return refuse(
            StatusCode::CONFLICT,
            "busy",
            "This wallet already has a rule being read or replayed; wait for it.",
        );
    };
    // At most a couple of replays at once on the whole site, each on the
    // lab's own pool with a statement timeout (threat model TM-52).
    let turn = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        c.reads.replays.acquire(),
    )
    .await;
    let Ok(Ok(_turn)) = turn else {
        return refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "site_busy",
            "The brain is replaying other rules right now; try again in a minute.",
        );
    };
    let pg = &x.svc.store.pg;
    let now = c.now();
    match store::count_use(pg, day(now), &wallet, Use::Run, st.runs_per_day).await {
        Ok(Counted::Yes(_)) => {}
        Ok(Counted::Limit) => {
            return refuse(
                StatusCode::TOO_MANY_REQUESTS,
                "run_limit",
                &format!(
                    "This wallet has run {} replays today, the most a day. It resets at 00:00 UTC.",
                    st.runs_per_day
                ),
            );
        }
        Err(e) => return internal(e),
    }
    let from = now - Duration::days(days);
    let rsvc = c.reads.replay_svc(&x.svc);
    let (r, capped) = match load::replay(&rsvc, &c, &rule, from, now, now).await {
        Ok(v) => v,
        Err(e) => {
            let _ = store::give_back(pg, day(now), &wallet, Use::Run).await;
            return internal(e);
        }
    };
    let result = run_result(&rule, &r, capped, days, from, now);
    let _ = store::touch(pg, id, now).await;
    match store::insert_run(pg, id, &wallet, now, from, now, &result).await {
        Ok(run) => {
            ok(json!({"run": run_json(&run, Some(&crate::community::social::site_url(&c)))}))
        }
        Err(e) => internal(e),
    }
}

async fn strategies(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let (c, wallet) = match get_wallet(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let pg = &x.svc.store.pg;
    let now = c.now();
    let list = match store::strategies_of(pg, &wallet, MAX_STRATEGIES).await {
        Ok(l) => l,
        Err(e) => return internal(e),
    };
    let mut out = vec![];
    for s in &list {
        let mut v = strategy_json(s);
        let last = store::runs_of(pg, s.id, 1).await.unwrap_or_default();
        v["last_run"] = match last.first() {
            Some(r) => {
                json!({"id": r.id, "at": r.at.timestamp_millis(), "window": r.result["window"],
                              "summary": r.result["summary"], "shared": r.share.is_some()})
            }
            None => Value::Null,
        };
        let f = store::follow_of(pg, s.id).await.unwrap_or(None);
        v["following"] = json!(f.as_ref().is_some_and(|f| f.live(now)));
        out.push(v);
    }
    ok(json!({"strategies": out}))
}

async fn strategy(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    let (c, wallet) = match get_wallet(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let s = match owned(&x, id, &wallet).await {
        Ok(s) => s,
        Err(r) => return r,
    };
    let pg = &x.svc.store.pg;
    let site = crate::community::social::site_url(&c);
    let runs = match store::runs_of(pg, id, 20).await {
        Ok(r) => r,
        Err(e) => return internal(e),
    };
    let f = store::follow_of(pg, id).await.unwrap_or(None);
    let trades = store::trades_of(pg, id, 500).await.unwrap_or_default();
    let mut v = strategy_json(&s);
    v["runs"] = json!(
        runs.iter()
            .map(|r| run_json(r, Some(&site)))
            .collect::<Vec<_>>()
    );
    v["paper"] = follow::trades_json(&trades, f.as_ref(), c.now());
    ok(json!({"strategy": v}))
}

#[derive(Deserialize)]
struct FollowIn {
    on: bool,
}

async fn follow_it(
    State(x): State<Ctx>,
    h: HeaderMap,
    Path(id): Path<i64>,
    body: axum::body::Bytes,
) -> Response {
    let (c, wallet) = match post_wallet(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Ok(b) = serde_json::from_slice::<FollowIn>(&body) else {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "Send {on: true|false}.",
        );
    };
    let s = match owned(&x, id, &wallet).await {
        Ok(s) => s,
        Err(r) => return r,
    };
    let pg = &x.svc.store.pg;
    let now = c.now();
    if !b.on {
        return match store::stop_follow(pg, id, &wallet, now).await {
            Ok(_) => ok(json!({"following": false})),
            Err(e) => internal(e),
        };
    }
    if s.rule.is_none() || s.confirmed_at.is_none() {
        return refuse(
            StatusCode::CONFLICT,
            "not_confirmed",
            "Confirm the rule as the brain read it first.",
        );
    }
    let st = match lab_settings(&x.svc).await {
        Ok(s) => s,
        Err(r) => return r,
    };
    if let Err(r) = may_use(&c, &st, &wallet).await {
        return r;
    }
    let ends = now + Duration::days(st.follow_days);
    match store::start_follow(pg, id, &wallet, now, ends, st.follows_per_wallet).await {
        Ok(Followed::Started(f)) | Ok(Followed::Already(f)) => {
            let _ = store::touch(pg, id, now).await;
            ok(
                json!({"following": true, "started_at": f.started_at.timestamp_millis(),
                      "ends_at": f.ends_at.timestamp_millis()}),
            )
        }
        Ok(Followed::Limit) => refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "follow_limit",
            &format!(
                "This wallet follows {} strategies on paper already, the most at once. Stop one first.",
                st.follows_per_wallet
            ),
        ),
        Err(e) => internal(e),
    }
}

async fn delete(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    let (_c, wallet) = match post_wallet(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    match store::delete_strategy(&x.svc.store.pg, id, &wallet).await {
        Ok(true) => ok(json!({"deleted": true})),
        Ok(false) => refuse(StatusCode::NOT_FOUND, "not_found", "No such strategy."),
        Err(e) => internal(e),
    }
}

async fn run_one(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    let (c, wallet) = match get_wallet(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    match store::run(&x.svc.store.pg, id, &wallet).await {
        Ok(Some(r)) => {
            ok(json!({"run": run_json(&r, Some(&crate::community::social::site_url(&c)))}))
        }
        Ok(None) => refuse(StatusCode::NOT_FOUND, "not_found", "No such run."),
        Err(e) => internal(e),
    }
}

async fn share_run(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    let (c, wallet) = match post_wallet(&x, &h).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let pg = &x.svc.store.pg;
    let run = match store::run(pg, id, &wallet).await {
        Ok(Some(r)) => r,
        Ok(None) => return refuse(StatusCode::NOT_FOUND, "not_found", "No such run."),
        Err(e) => return internal(e),
    };
    let words = run.result["words"].as_str().unwrap_or("").to_string();
    let snap = share::snapshot(&words, &run.result, run.at);
    let bytes = serde_json::to_vec(&snap)
        .map(|b| b.len())
        .unwrap_or(usize::MAX);
    if bytes > crate::community::social::share::MAX_SNAPSHOT {
        return refuse(
            StatusCode::CONFLICT,
            "not_shareable",
            "This run is too long to share.",
        );
    }
    let sid = crate::community::social::share::new_id();
    let now = c.now();
    let site = crate::community::social::site_url(&c);
    let made = store::share_run(
        pg,
        id,
        &wallet,
        &sid,
        &snap,
        bytes as i32,
        now,
        crate::community::social::share::PER_DAY,
    )
    .await;
    let made_today = mb_store::community_share::shares_made(pg, now.date_naive(), &wallet)
        .await
        .unwrap_or(0);
    let answer = |id: &str, existing: bool| {
        ok(
            json!({"share": {"id": id, "url": format!("/s/{id}"), "image": format!("/s/{id}.png"),
                            "link": format!("{site}/s/{id}")},
                  "existing": existing, "made_today": made_today,
                  "cap": crate::community::social::share::PER_DAY}),
        )
    };
    match made {
        Ok(Shared::New(s)) => answer(&s, false),
        Ok(Shared::Existing(s)) => answer(&s, true),
        Ok(Shared::Limit) => refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "share_limit",
            &format!(
                "This wallet has shared {} times today, the most a day. It resets at 00:00 UTC.",
                crate::community::social::share::PER_DAY
            ),
        ),
        Ok(Shared::NotFound) => refuse(StatusCode::NOT_FOUND, "not_found", "No such run."),
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
struct RecordQ {
    days: Option<i64>,
    kind: Option<String>,
    result: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
}

async fn record_view(State(x): State<Ctx>, Query(q): Query<RecordQ>) -> Response {
    let Some(c) = x.c.clone() else {
        return refuse(
            StatusCode::NOT_FOUND,
            "off",
            "The record is off on this brain.",
        );
    };
    let st = match lab_settings(&x.svc).await {
        Ok(s) => s,
        Err(r) => return r,
    };
    let q = record::Query {
        days: q.days,
        kind: q.kind,
        result: q.result,
        limit: q.limit,
        offset: q.offset,
    };
    match record::view(&x.svc, &c, &q, st.record_days).await {
        Ok(Ok(v)) => cache(Json(v).into_response(), "public, max-age=60"),
        Ok(Err(m)) => refuse(StatusCode::BAD_REQUEST, "bad_request", &m),
        Err(e) => internal(e),
    }
}
