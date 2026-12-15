//! The chat's HTTP routes (owner only; `chat.rs` does the work):
//!
//! - `GET /api/chat`: whether it is set up, the model, today's spend
//!   against the cap, the conversations.
//! - `POST /api/chat/conversations` `{scope?, title?}`: a new conversation
//!   (scope read, memo or propose; read by default).
//! - `GET /api/chat/conversations/{id}`: its messages (tool calls and
//!   results included), each model call's usage and cost, and the memos,
//!   claims, proposals and agenda items it wrote or touched.
//! - `POST /api/chat/conversations/{id}/messages` `{text}`: one turn, as
//!   Server-Sent Events named by type (`start`, `text`, `thinking`,
//!   `tool_use`, `tool_result`, `done`, `error`), each with the JSON of a
//!   [`crate::chat::Event`]. Closing the stream cancels the turn and its
//!   request to the model.

use std::convert::Infallible;

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::Value;

use crate::chat::Event;
use crate::{Caller, Service, ServiceError};

fn caller(svc: &Service, h: &HeaderMap) -> Caller {
    svc.caller(
        h.get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer ")),
    )
}

pub fn router(svc: Service) -> Router {
    Router::new()
        .route("/api/chat", get(overview))
        .route("/api/chat/conversations", post(create))
        .route("/api/chat/conversations/{id}", get(show))
        .route("/api/chat/conversations/{id}/messages", post(message))
        .with_state(svc)
}

async fn overview(State(s): State<Service>, h: HeaderMap) -> Result<Json<Value>, ServiceError> {
    Ok(Json(s.chat_overview(caller(&s, &h)).await?))
}

#[derive(Deserialize, Default)]
struct CreateIn {
    scope: Option<String>,
    title: Option<String>,
}

async fn create(
    State(s): State<Service>,
    h: HeaderMap,
    body: Option<Json<CreateIn>>,
) -> Result<Json<Value>, ServiceError> {
    let b = body.map(|b| b.0).unwrap_or_default();
    Ok(Json(
        s.chat_create(caller(&s, &h), b.scope.as_deref(), b.title.as_deref())
            .await?,
    ))
}

async fn show(
    State(s): State<Service>,
    h: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ServiceError> {
    Ok(Json(s.chat_get(caller(&s, &h), id).await?))
}

#[derive(Deserialize)]
struct MessageIn {
    text: String,
}

async fn message(
    State(s): State<Service>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Json(b): Json<MessageIn>,
) -> Result<Response, ServiceError> {
    let c = s.chat_conversation(caller(&s, &h), id).await?;
    let (tx, rx) = tokio::sync::mpsc::channel::<Event>(256);
    let svc = s.clone();
    tokio::spawn(async move {
        let watch = tx.clone();
        tokio::select! {
            // The client went away: dropping the turn drops its request.
            _ = watch.closed() => tracing::info!(conversation = id, "chat turn cancelled: the client left"),
            _ = svc.chat_turn(c, b.text, tx) => {}
        }
    });
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        let e = rx.recv().await?;
        let ev = SseEvent::default()
            .event(e.name())
            .data(serde_json::to_string(&e).unwrap_or_default());
        Some((Ok::<_, Infallible>(ev), rx))
    });
    Ok(Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response())
}
