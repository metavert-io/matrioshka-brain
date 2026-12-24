//! HTTP + WebSocket adapter over the service.

use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use mb_contracts::Event;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

use crate::{Caller, Service, ServiceError};

impl IntoResponse for ServiceError {
    fn into_response(self) -> Response {
        let (code, msg) = match self {
            ServiceError::Forbidden => (StatusCode::FORBIDDEN, "owner token required".to_string()),
            ServiceError::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                "a client token is required (Authorization: Bearer mbc_…)".to_string(),
            ),
            ServiceError::NotFound(m) => (StatusCode::NOT_FOUND, m),
            ServiceError::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            ServiceError::OverBudget(m) => (StatusCode::TOO_MANY_REQUESTS, m),
            ServiceError::BadToken(m) => (StatusCode::UNAUTHORIZED, m),
            ServiceError::Scope(m) => (StatusCode::FORBIDDEN, m),
            ServiceError::Conflict(m) => (StatusCode::CONFLICT, m),
            ServiceError::Internal(e) => {
                tracing::error!(error = %e, "request failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal error".to_string(),
                )
            }
        };
        (code, Json(json!({ "error": msg }))).into_response()
    }
}

fn bearer(h: &HeaderMap) -> Option<&str> {
    h.get("authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

fn caller(svc: &Service, h: &HeaderMap) -> Caller {
    svc.caller(bearer(h))
}

/// Agent calls may carry a model artifact (`model.import`).
const AGENT_BODY_LIMIT: usize = 16 << 20;
/// `mb model import` sends the artifact's files (model.bin as base64).
const IMPORT_BODY_LIMIT: usize = 64 << 20;

pub fn router(svc: Service, web_dir: Option<std::path::PathBuf>) -> Router {
    let api = Router::new()
        .route("/health", get(|| async { Json(json!({ "ok": true })) }))
        .route("/status", get(status))
        .route("/universe", get(universe))
        .route("/evidence", get(recent_evidence))
        .route("/evidence/{hash}", get(evidence))
        .route("/telemetry", get(telemetry))
        .route("/latency", get(latency))
        .route("/jobs", get(jobs))
        .route("/jobs/probe", post(probe))
        .route("/jobs/{id}", get(job))
        .route("/jobs/{id}/cancel", post(cancel))
        .route("/events", get(events_ws))
        .route("/clients", get(client_list).post(client_add))
        .route("/replay/verify", post(replay_verify))
        .route("/clients/{name}/revoke", post(client_revoke))
        .route("/policies", get(policies).post(policy_load))
        .route("/policies/{name}/{action}", post(policy_action))
        .route("/kill", post(kill))
        .route("/execution", get(execution))
        .route("/venues", get(venues))
        .route("/settings", get(settings_show))
        .route("/agent/status", get(agent_status))
        .route("/agent/find", post(agent_find))
        .route("/agent/describe", post(agent_describe))
        .route("/agent/describe/{kind}/{id}", get(agent_describe_get))
        .route(
            "/agent/run",
            post(agent_run)
                .layer(DefaultBodyLimit::max(AGENT_BODY_LIMIT))
                .layer(axum::middleware::from_fn_with_state(
                    svc.clone(),
                    crate::community::web::auth_first,
                )),
        )
        .route("/models", get(models_list))
        .route(
            "/models/import",
            post(model_import)
                .layer(DefaultBodyLimit::max(IMPORT_BODY_LIMIT))
                .layer(axum::middleware::from_fn_with_state(
                    svc.clone(),
                    crate::community::web::auth_first,
                )),
        )
        .route(
            "/models/staged",
            get(models_staged)
                .post(model_stage_artifact)
                .layer(DefaultBodyLimit::max(IMPORT_BODY_LIMIT))
                .layer(axum::middleware::from_fn_with_state(
                    svc.clone(),
                    crate::community::web::auth_first,
                )),
        )
        .route("/models/{id}", get(model_show))
        .route("/models/{id}/{action}", post(model_action))
        .route("/tournament", get(tournament))
        .route("/shadow", get(shadow))
        .route("/measure", get(measure_latest).post(measure_now))
        .route("/mandate", get(mandate_view))
        .route("/mandate/tx", post(mandate_tx))
        .route("/mandate/sent", post(mandate_sent))
        .route("/calibrate", post(calibrate))
        .route("/calibration", get(calibration))
        .route("/calibration/gates", get(calibration_gates))
        .route("/devnet/run", get(devnet_last).post(devnet_run))
        .route("/anchors", get(anchors))
        .route("/proofs/{record}", get(proof))
        .route("/approvals", get(approvals_list))
        .route("/approvals/{id}", get(approval_show))
        .route("/approvals/{id}/{decision}", post(approval_decide))
        .with_state(svc.clone());
    let mcp = Router::new()
        .route(
            "/mcp",
            post(mcp_post)
                .get(mcp_get)
                .delete(mcp_get)
                .layer(DefaultBodyLimit::max(AGENT_BODY_LIMIT))
                .layer(axum::middleware::from_fn(
                    crate::community::forensics::mcp::with_request_headers,
                ))
                .layer(axum::middleware::from_fn_with_state(
                    svc.clone(),
                    crate::community::web::auth_first,
                )),
        )
        .with_state(svc.clone());
    let mut app = Router::new()
        .merge(mcp)
        .merge(crate::chat_http::router(svc.clone()))
        .merge(crate::community::http::router(svc.clone()))
        .nest("/api/v1", crate::http_v1::router(svc.clone()))
        .nest("/api", api);
    if let Some(dir) = web_dir {
        app = crate::community::web::serve(app, dir);
    }
    let app = app
        .layer(axum::middleware::from_fn_with_state(
            svc.clone(),
            crate::community::access::visitor_layer,
        ))
        .layer(axum::middleware::from_fn_with_state(
            svc,
            crate::community::web::to_main_name,
        ));
    crate::community::web::edge(app)
}

async fn status(State(s): State<Service>) -> Json<serde_json::Value> {
    Json(s.status())
}

async fn universe(State(s): State<Service>) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.universe().await?))
}

#[derive(Deserialize)]
struct EvQ {
    raw: Option<bool>,
}

async fn evidence(
    State(s): State<Service>,
    Path(hash): Path<String>,
    Query(q): Query<EvQ>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.evidence(&hash, q.raw.unwrap_or(false)).await?))
}

#[derive(Deserialize)]
struct LimitQ {
    limit: Option<i64>,
}

async fn recent_evidence(
    State(s): State<Service>,
    Query(q): Query<LimitQ>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.recent_evidence(q.limit.unwrap_or(25)).await?))
}

#[derive(Deserialize)]
struct TelQ {
    keys: String,
    hours: Option<i64>,
    bucket: Option<i64>,
}

#[derive(Deserialize)]
struct LatQ {
    hours: Option<i64>,
    bucket: Option<i64>,
}

async fn latency(
    State(s): State<Service>,
    Query(q): Query<LatQ>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(
        s.latency(q.hours.unwrap_or(6), q.bucket.unwrap_or(300))
            .await?,
    ))
}

async fn telemetry(
    State(s): State<Service>,
    Query(q): Query<TelQ>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let keys: Vec<String> = q
        .keys
        .split(',')
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(str::to_string)
        .collect();
    Ok(Json(
        s.telemetry(&keys, q.hours.unwrap_or(6), q.bucket.unwrap_or(60))
            .await?,
    ))
}

async fn jobs(State(s): State<Service>) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.jobs().await?))
}

#[derive(Deserialize, Default)]
struct ProbeBody {
    stream_seconds: Option<u64>,
}

async fn probe(
    State(s): State<Service>,
    h: HeaderMap,
    body: Option<Json<ProbeBody>>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let b = body.map(|b| b.0).unwrap_or_default();
    let id = s
        .start_probe(caller(&s, &h), b.stream_seconds.unwrap_or(20))
        .await?;
    Ok(Json(json!({ "job": id })))
}

async fn job(
    State(s): State<Service>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.job(id).await?))
}

async fn cancel(
    State(s): State<Service>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.cancel_job(caller(&s, &h), id).await?))
}

#[derive(Deserialize)]
struct EventsQ {
    /// Comma-separated event kinds to include (default: all).
    kinds: Option<String>,
    /// Raw stream (owner only). Public clients get at most `rate` events/s.
    rate: Option<u32>,
}

async fn events_ws(
    State(s): State<Service>,
    h: HeaderMap,
    Query(q): Query<EventsQ>,
    ws: WebSocketUpgrade,
) -> Response {
    let who = caller(&s, &h);
    let kinds: Option<Vec<String>> = q.kinds.map(|k| k.split(',').map(str::to_string).collect());
    let cap = match who {
        Caller::Owner => q.rate.unwrap_or(0),
        Caller::Public => q.rate.unwrap_or(20).clamp(1, 50),
    };
    // Open streams are capped in all, per visitor and per key (community::fast::conns).
    let place = match s.dev.stream_place(&s, &h).await {
        Ok(p) => p,
        Err(why) => return ServiceError::OverBudget(why).into_response(),
    };
    let rx = s.events.subscribe();
    ws.on_upgrade(move |sock| async move {
        stream_events(sock, rx, kinds, cap).await;
        drop(place);
    })
}

/// How often an event stream pings its client, and how long it waits to
/// hear anything back before it ends the stream.
const PING_EVERY: std::time::Duration = std::time::Duration::from_secs(30);
const SILENT_MAX: std::time::Duration = std::time::Duration::from_secs(75);
/// The longest one message may take to send.
const SEND_MAX: std::time::Duration = std::time::Duration::from_secs(10);

async fn stream_events(
    mut sock: WebSocket,
    mut rx: tokio::sync::broadcast::Receiver<Arc<Event>>,
    kinds: Option<Vec<String>>,
    per_sec_cap: u32,
) {
    let mut window_start = tokio::time::Instant::now();
    let mut sent_in_window = 0u32;
    let mut skipped = 0u64;
    let mut ping = tokio::time::interval(PING_EVERY);
    ping.tick().await;
    let mut heard = tokio::time::Instant::now();
    loop {
        let msg = tokio::select! {
            r = rx.recv() => match r {
                Ok(ev) => {
                    if let Some(k) = &kinds
                        && !k.iter().any(|k| k == ev.body.kind())
                    {
                        continue;
                    }
                    if per_sec_cap > 0 {
                        if window_start.elapsed().as_secs_f64() >= 1.0 {
                            window_start = tokio::time::Instant::now();
                            sent_in_window = 0;
                        }
                        if sent_in_window >= per_sec_cap {
                            skipped += 1;
                            continue;
                        }
                        sent_in_window += 1;
                    }
                    let Ok(text) = serde_json::to_string(&crate::community::names::scrubbed(
                        json!({ "kind": ev.body.kind(), "event": &*ev, "skipped": skipped }),
                    )) else {
                        continue;
                    };
                    Message::Text(text.into())
                }
                Err(RecvError::Lagged(n)) => {
                    skipped += n;
                    Message::Text(json!({ "lagged": n }).to_string().into())
                }
                Err(RecvError::Closed) => return,
            },
            // Read what the client sends, so a Close or a dropped connection
            // ends the stream at once (and Pings are answered); a client that
            // stops answering pings is let go.
            r = sock.recv() => match r {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(_)) => {
                    heard = tokio::time::Instant::now();
                    continue;
                }
            },
            _ = ping.tick() => {
                if heard.elapsed() > SILENT_MAX {
                    return;
                }
                Message::Ping(Default::default())
            }
        };
        match tokio::time::timeout(SEND_MAX, sock.send(msg)).await {
            Ok(Ok(())) => {}
            _ => return,
        }
    }
}

#[derive(Deserialize)]
struct ClientBody {
    name: String,
    daily_credits: Option<f64>,
    max_pools: Option<i32>,
}

async fn client_add(
    State(s): State<Service>,
    h: HeaderMap,
    Json(b): Json<ClientBody>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(
        s.client_add(
            caller(&s, &h),
            &b.name,
            b.daily_credits.unwrap_or(500.0),
            b.max_pools.unwrap_or(50),
        )
        .await?,
    ))
}

async fn client_list(
    State(s): State<Service>,
    h: HeaderMap,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.client_list(caller(&s, &h)).await?))
}

async fn client_revoke(
    State(s): State<Service>,
    h: HeaderMap,
    Path(name): Path<String>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.client_revoke(caller(&s, &h), &name).await?))
}

#[derive(Deserialize)]
struct VerifyBody {
    from: String,
    to: String,
}

async fn replay_verify(
    State(s): State<Service>,
    h: HeaderMap,
    Json(b): Json<VerifyBody>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.replay_verify(caller(&s, &h), &b.from, &b.to).await?))
}

async fn policies(State(s): State<Service>) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.policies().await?))
}

async fn policy_load(
    State(s): State<Service>,
    h: HeaderMap,
    Json(b): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.policy_load(caller(&s, &h), b).await?))
}

#[derive(Deserialize, Default)]
struct ActionBody {
    reason: Option<String>,
}

async fn policy_action(
    State(s): State<Service>,
    h: HeaderMap,
    Path((name, action)): Path<(String, String)>,
    b: Option<Json<ActionBody>>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    use mb_contracts::exec::PolicyCmd;
    let reason = b.and_then(|Json(b)| b.reason);
    let cmd = match action.as_str() {
        "suspend" => PolicyCmd::Suspend {
            reason: reason.unwrap_or_else(|| "suspended by the owner".into()),
        },
        "resume" => PolicyCmd::Resume,
        "remove" => PolicyCmd::Remove,
        _ => {
            return Err(ServiceError::BadRequest(
                "action must be suspend, resume or remove".into(),
            ));
        }
    };
    Ok(Json(s.policy_cmd(caller(&s, &h), &name, cmd).await?))
}

#[derive(Deserialize)]
struct KillBody {
    engaged: bool,
    #[serde(default)]
    flatten: bool,
}

/// The owner sets the kill switch. An agent key with the propose scope may
/// ask for it to be turned off: that waits for the owner's approval.
async fn kill(
    State(s): State<Service>,
    h: HeaderMap,
    Json(b): Json<KillBody>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let who = caller(&s, &h);
    if who != Caller::Owner && !b.engaged && is_agent(&h) {
        let a = actor(&s, &h).await?;
        return Ok(Json(s.run(&a, "kill.off", &json!({})).await?));
    }
    Ok(Json(s.kill(who, b.engaged, b.flatten).await?))
}

/// An agent key (`mba_…`) is presented.
fn is_agent(h: &HeaderMap) -> bool {
    bearer(h).is_some_and(|t| t.starts_with("mba_"))
}

async fn execution(State(s): State<Service>) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.execution().await?))
}

/// The venue report (read-only, like the Execution view).
async fn venues(State(s): State<Service>) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.venue_report().await?))
}

// ---- the agent interface (see agent.rs) ----

async fn actor(s: &Service, h: &HeaderMap) -> Result<crate::agent::Actor, ServiceError> {
    s.actor(bearer(h)).await
}

async fn agent_status(
    State(s): State<Service>,
    h: HeaderMap,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let a = actor(&s, &h).await?;
    Ok(Json(s.agent_status(&a).await?))
}

async fn agent_find(
    State(s): State<Service>,
    h: HeaderMap,
    Json(b): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let a = actor(&s, &h).await?;
    let kind = b["kind"].as_str().unwrap_or("").to_string();
    Ok(Json(s.find(&a, &kind, &b).await?))
}

async fn agent_describe(
    State(s): State<Service>,
    h: HeaderMap,
    Json(b): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let a = actor(&s, &h).await?;
    let kind = b["kind"].as_str().unwrap_or("").to_string();
    let id = match &b["id"] {
        serde_json::Value::String(x) => x.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    Ok(Json(s.describe(&a, &kind, &id, &b).await?))
}

async fn agent_run(
    State(s): State<Service>,
    h: HeaderMap,
    Json(b): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let a = actor(&s, &h).await?;
    let action = b["action"].as_str().unwrap_or("").to_string();
    let args = b.get("args").cloned().unwrap_or(json!({}));
    Ok(Json(s.run(&a, &action, &args).await?))
}

// ---- the model registry (see models.rs) ----

#[derive(Deserialize)]
struct ModelsQuery {
    stage: Option<String>,
    limit: Option<i64>,
}

/// The registry (public, like the other reads).
async fn models_list(
    State(s): State<Service>,
    Query(q): Query<ModelsQuery>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let items = s
        .models_list(q.stage.as_deref(), q.limit.unwrap_or(100))
        .await?;
    Ok(Json(json!({ "mode": "paper", "models": items })))
}

/// Imports an artifact: the owner, or an agent key with the propose scope.
/// The body is `model.import`'s arguments: the files, or `{"staged": hash}`.
async fn model_import(
    State(s): State<Service>,
    h: HeaderMap,
    Json(b): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let a = actor(&s, &h).await?;
    Ok(Json(s.model_import_args(&a, &b).await?))
}

/// What the owner staged for import (public, like the other reads).
async fn models_staged(
    State(s): State<Service>,
    h: HeaderMap,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let a = actor(&s, &h).await?;
    Ok(Json(s.models_staged(&a).await?))
}

/// Owner only: stages an artifact (the files, as for an import) for agents
/// to import by hash (`mb model stage <dir>`).
async fn model_stage_artifact(
    State(s): State<Service>,
    h: HeaderMap,
    Json(b): Json<crate::models::ImportIn>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let a = actor(&s, &h).await?;
    Ok(Json(s.model_stage_artifact(&a, b).await?))
}

async fn model_show(
    State(s): State<Service>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.model_show(&id).await?))
}

#[derive(Deserialize)]
struct StageBody {
    reason: String,
}

/// Owner only: `promote` or `retire`, with a reason.
async fn model_action(
    State(s): State<Service>,
    h: HeaderMap,
    Path((id, action)): Path<(String, String)>,
    Json(b): Json<StageBody>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let a = actor(&s, &h).await?;
    if action == "promote" && a != crate::agent::Actor::Owner {
        // An agent's promotion waits for the owner's approval.
        return Ok(Json(
            s.run(
                &a,
                "model.promote",
                &json!({"hash": id, "reason": b.reason}),
            )
            .await?,
        ));
    }
    let to = match action.as_str() {
        "promote" => "promoted",
        "retire" => "retired",
        _ => {
            return Err(ServiceError::BadRequest(
                "action must be promote or retire".into(),
            ));
        }
    };
    Ok(Json(s.model_stage(&a, &id, to, &b.reason).await?))
}

/// The paper tournament: entrants with their standings, the incumbent,
/// promoted models, the rules (`Service::tournament_overview`).
async fn tournament(State(s): State<Service>) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.tournament_overview().await?))
}

/// Proof of foresight: recent anchor batches and the job's state (public).
async fn anchors(
    State(s): State<Service>,
    Query(q): Query<LimitQ>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.anchors(q.limit.unwrap_or(50)).await?))
}

/// A record's inclusion proof and where it stands (public).
async fn proof(
    State(s): State<Service>,
    Path(record): Path<String>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.proof_view(&record).await?))
}

#[derive(Deserialize)]
struct ShadowQuery {
    hours: Option<i64>,
}

/// Shadow mode's agreement report (paper vs simulated; read-only).
async fn shadow(
    State(s): State<Service>,
    Query(q): Query<ShadowQuery>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.shadow_report(q.hours).await?))
}

/// Calibration trades (owner): the gates; with `confirm`, the live policy
/// and its paper twin loaded.
async fn calibrate(
    State(s): State<Service>,
    h: HeaderMap,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let who = caller(&s, &h);
    if who != Caller::Owner && is_agent(&h) {
        // An agent's request waits for the owner's approval.
        let a = actor(&s, &h).await?;
        return Ok(Json(s.run(&a, "calibrate.live", &body).await?));
    }
    Ok(Json(s.calibrate_live(who, body).await?))
}

/// The calibration gates as they stand (read-only; loads nothing).
async fn calibration_gates(
    State(s): State<Service>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.calibration_gates().await?))
}

/// The calibration ledger: live trades beside their paper twins, and the fit.
async fn calibration(
    State(s): State<Service>,
    Query(q): Query<ShadowQuery>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.calibration_ledger(q.hours).await?))
}

/// The latest round-trip measurement (read-only).
async fn measure_latest(State(s): State<Service>) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.measure(Caller::Public, false).await?))
}

/// Measures now (owner).
async fn measure_now(
    State(s): State<Service>,
    h: HeaderMap,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.measure(caller(&s, &h), true).await?))
}

/// The signer's key and mandate and the Swig wallet on chain (read-only).
async fn mandate_view(State(s): State<Service>) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.mandate_view().await?))
}

/// An unsigned transaction for the owner's wallet to sign (owner).
async fn mandate_tx(
    State(s): State<Service>,
    h: HeaderMap,
    Json(b): Json<crate::mandate::TxRequest>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.mandate_tx(caller(&s, &h), b).await?))
}

/// The owner's wallet sent it: confirm and refresh (owner).
/// The devnet run (owner): the live path on devnet, recorded on success.
async fn devnet_run(
    State(s): State<Service>,
    h: HeaderMap,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.devnet_run(caller(&s, &h)).await?))
}

/// The last devnet run's report.
async fn devnet_last(State(s): State<Service>) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.devnet_last().await?))
}

async fn mandate_sent(
    State(s): State<Service>,
    h: HeaderMap,
    Json(b): Json<crate::mandate::SentRequest>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    Ok(Json(s.mandate_sent(caller(&s, &h), b).await?))
}

/// The MCP spec asks servers to check Origin (DNS rebinding): a browser
/// page may only call /mcp from the brain's own configured address, never
/// one taken from the request (see `community::dev::mcp_origin_ok`).
fn origin_ok(s: &Service, h: &HeaderMap) -> bool {
    crate::community::dev::mcp_origin_ok(s, h)
}

async fn mcp_post(State(s): State<Service>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    if !origin_ok(&s, &h) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error": "origin not allowed"})),
        )
            .into_response();
    }
    let msg: serde_json::Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return Json(json!({"jsonrpc": "2.0", "id": null,
                "error": {"code": -32700, "message": "parse error"}}))
            .into_response();
        }
    };
    let a = match actor(&s, &h).await {
        Ok(a) => a,
        Err(e) => return e.into_response(),
    };
    crate::community::dev::mcp_seen(&s, &h, &a, &msg).await;
    let out = match &msg {
        serde_json::Value::Array(batch) => {
            let mut out = vec![];
            // Batches: 50 messages, 10 without a key (threat model TM-10).
            let most = if matches!(a, crate::agent::Actor::Public) {
                10
            } else {
                50
            };
            for m in batch.iter().take(most) {
                if let Some(r) = crate::mcp::handle(&s, &a, m).await {
                    out.push(r);
                }
            }
            (!out.is_empty()).then_some(serde_json::Value::Array(out))
        }
        m => crate::mcp::handle(&s, &a, m).await,
    };
    match out {
        Some(v) => Json(v).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

/// No server-initiated stream and no sessions to end.
async fn mcp_get() -> StatusCode {
    StatusCode::METHOD_NOT_ALLOWED
}

/// Every setting's value, with what it does and its default (public, like
/// the rest of the reads; changing one is the owner's `settings.set`).
async fn settings_show(
    State(s): State<Service>,
    h: HeaderMap,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let st = crate::settings::load(&s.store.pg).await?;
    let keys: Vec<serde_json::Value> = crate::settings::KEYS
        .iter()
        .map(|k| json!({"key": k.key, "about": k.about, "default": (k.default)()}))
        .collect();
    let mut values = st.values;
    if caller(&s, &h) != Caller::Owner {
        // Wallet lists are the owner's to see (threat model TM-39).
        values.retain(|k, _| !crate::settings::PRIVATE.contains(&k.as_str()));
    }
    Ok(Json(json!({"values": values, "keys": keys})))
}

/// The same as POST /agent/describe, as a link (index and path in the
/// query), so the web app can link a memo's numbers to their evidence.
async fn agent_describe_get(
    State(s): State<Service>,
    h: HeaderMap,
    Path((kind, id)): Path<(String, String)>,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let a = actor(&s, &h).await?;
    let mut args = json!({});
    if let Some(i) = q.get("index").and_then(|i| i.parse::<u64>().ok()) {
        args["index"] = json!(i);
    }
    if let Some(p) = q.get("path") {
        args["path"] = json!(p);
    }
    Ok(Json(s.describe(&a, &kind, &id, &args).await?))
}

// ---- approvals (see approvals.rs) ----

#[derive(Deserialize)]
struct ApprovalsQuery {
    all: Option<bool>,
    limit: Option<i64>,
}

/// Requests waiting for the owner (owner; `?all=true` for every request).
async fn approvals_list(
    State(s): State<Service>,
    h: HeaderMap,
    Query(q): Query<ApprovalsQuery>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let a = owner_actor(&s, &h)?;
    Ok(Json(
        s.approvals_list(&a, q.all.unwrap_or(false), q.limit.unwrap_or(100))
            .await?,
    ))
}

async fn approval_show(
    State(s): State<Service>,
    h: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let a = owner_actor(&s, &h)?;
    Ok(Json(s.approval_show(&a, id).await?))
}

#[derive(Deserialize, Default)]
struct DecideBody {
    reason: Option<String>,
}

/// `approve` or `decline` (owner), with an optional reason.
async fn approval_decide(
    State(s): State<Service>,
    h: HeaderMap,
    Path((id, decision)): Path<(i64, String)>,
    b: Option<Json<DecideBody>>,
) -> Result<Json<serde_json::Value>, ServiceError> {
    let a = owner_actor(&s, &h)?;
    let approve = match decision.as_str() {
        "approve" => true,
        "decline" => false,
        _ => {
            return Err(ServiceError::BadRequest("approve or decline".into()));
        }
    };
    let reason = b.and_then(|Json(b)| b.reason);
    Ok(Json(
        s.approval_decide(&a, id, approve, reason.as_deref())
            .await?,
    ))
}

/// The owner, or Forbidden: approvals are the owner's over HTTP (an agent
/// follows its own with `approval.status`).
fn owner_actor(s: &Service, h: &HeaderMap) -> Result<crate::agent::Actor, ServiceError> {
    match caller(s, h) {
        Caller::Owner => Ok(crate::agent::Actor::Owner),
        Caller::Public => Err(ServiceError::Forbidden),
    }
}
