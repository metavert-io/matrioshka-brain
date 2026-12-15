//! A fake Claude Messages API (`POST /v1/messages`, streaming only) for the
//! brain's built-in chat. It plays a script of replies, one per request, as
//! Server-Sent Events of the real API's shape (`message_start`,
//! `content_block_start` / `_delta` / `_stop` with `text_delta`,
//! `thinking_delta`, `signature_delta` and `input_json_delta`, a
//! `fallback` block, `message_delta` with the stop reason and usage,
//! `message_stop`; event shapes from the Claude API reference's streaming
//! section, Dec 2026).
//!
//! It checks what a real server would refuse: the `x-api-key` and
//! `anthropic-version` headers, `stream: true`, no thinking budget, and
//! that every `tool_result` in the last user message answers a `tool_use`
//! of the assistant message before it. Requests are recorded (headers are
//! not). In hang mode a reply starts, then sends only pings until the
//! client goes away, which is counted, so tests can prove a cancelled turn
//! closes its upstream request.

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde_json::{Value, json};

/// One content block of a scripted reply.
#[derive(Clone, Debug)]
pub enum Block {
    Text(String),
    /// A thinking block (summary text) with its signature.
    Thinking(String),
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    /// The server-side refusal fallback switching models part way.
    Fallback {
        from: String,
        to: String,
    },
}

/// One scripted reply.
#[derive(Clone, Debug)]
pub struct Reply {
    pub blocks: Vec<Block>,
    pub stop_reason: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

impl Reply {
    /// A final answer in text.
    pub fn text(t: &str) -> Reply {
        Reply {
            blocks: vec![Block::Text(t.into())],
            stop_reason: "end_turn".into(),
            input_tokens: 1200,
            output_tokens: 80,
        }
    }

    /// A short note, then one tool call.
    pub fn tool(id: &str, name: &str, input: Value) -> Reply {
        Reply {
            blocks: vec![
                Block::Thinking("Looking it up.".into()),
                Block::Text("Let me check.".into()),
                Block::ToolUse {
                    id: id.into(),
                    name: name.into(),
                    input,
                },
            ],
            stop_reason: "tool_use".into(),
            input_tokens: 1000,
            output_tokens: 50,
        }
    }
}

#[derive(Default)]
struct Shared {
    key: String,
    script: Mutex<VecDeque<Reply>>,
    /// Played when the script is empty.
    repeat: Mutex<Option<Reply>>,
    requests: Mutex<Vec<Value>>,
    hang: AtomicBool,
    dropped: AtomicUsize,
    seq: AtomicUsize,
}

pub struct FakeAnthropic {
    /// Stands for https://api.anthropic.com.
    pub url: String,
    sh: Arc<Shared>,
    _server: crate::Server,
}

impl FakeAnthropic {
    /// A fake that accepts only `key`.
    pub fn start(key: &str) -> FakeAnthropic {
        let sh = Arc::new(Shared {
            key: key.into(),
            ..Default::default()
        });
        let router = Router::new()
            .route("/v1/messages", post(messages))
            .with_state(sh.clone());
        let server = crate::serve(router);
        FakeAnthropic {
            url: format!("http://{}", server.addr),
            sh,
            _server: server,
        }
    }

    /// Queues a reply.
    pub fn push(&self, r: Reply) {
        self.sh.script.lock().unwrap().push_back(r);
    }

    /// The reply to play whenever the script is empty.
    pub fn repeat(&self, r: Reply) {
        *self.sh.repeat.lock().unwrap() = Some(r);
    }

    /// From now on, replies start and then only ping until the client leaves.
    pub fn hang(&self, on: bool) {
        self.sh.hang.store(on, Ordering::SeqCst);
    }

    /// Every request body, in order.
    pub fn requests(&self) -> Vec<Value> {
        self.sh.requests.lock().unwrap().clone()
    }

    pub fn calls(&self) -> usize {
        self.sh.requests.lock().unwrap().len()
    }

    /// Hanging replies whose client went away.
    pub fn streams_dropped(&self) -> usize {
        self.sh.dropped.load(Ordering::SeqCst)
    }
}

fn api_error(code: StatusCode, kind: &str, msg: &str) -> Response {
    (
        code,
        axum::Json(json!({"type": "error", "error": {"type": kind, "message": msg}})),
    )
        .into_response()
}

/// Refuses what the real API would: a `tool_result` that answers no
/// `tool_use` of the assistant message just before it.
fn check_pairs(body: &Value) -> Result<(), String> {
    let msgs = body["messages"]
        .as_array()
        .ok_or("messages: expected an array")?;
    for (i, m) in msgs.iter().enumerate() {
        let results: Vec<&str> = m["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| b["type"] == "tool_result")
            .filter_map(|b| b["tool_use_id"].as_str())
            .collect();
        if results.is_empty() {
            continue;
        }
        let asked: HashSet<&str> = i
            .checked_sub(1)
            .and_then(|j| msgs[j]["content"].as_array())
            .into_iter()
            .flatten()
            .filter(|b| b["type"] == "tool_use")
            .filter_map(|b| b["id"].as_str())
            .collect();
        for r in &results {
            if !asked.contains(r) {
                return Err(format!(
                    "messages.{i}: tool_result {r} has no matching tool_use"
                ));
            }
        }
        if asked.len() != results.len() {
            return Err(format!("messages.{i}: every tool_use needs a tool_result"));
        }
        if m["role"] != "user" {
            return Err(format!(
                "messages.{i}: tool results must be in a user message"
            ));
        }
    }
    // Consecutive messages of one role are allowed; a trailing tool_use
    // without results is not.
    if let Some(last) = msgs.last()
        && last["role"] == "assistant"
    {
        return Err("the last message must be the user's".into());
    }
    Ok(())
}

fn ev(name: &str, data: Value) -> String {
    format!("event: {name}\ndata: {data}\n\n")
}

fn split2(s: &str) -> (String, String) {
    let mid = s
        .char_indices()
        .nth(s.chars().count() / 2)
        .map(|(i, _)| i)
        .unwrap_or(0);
    (s[..mid].to_string(), s[mid..].to_string())
}

fn start_event(sh: &Shared, model: &str, input_tokens: u64) -> String {
    let n = sh.seq.fetch_add(1, Ordering::SeqCst);
    ev(
        "message_start",
        json!({"type": "message_start", "message": {
            "id": format!("msg_fake{n:04}"), "type": "message", "role": "assistant",
            "model": model, "content": [], "stop_reason": null, "stop_sequence": null,
            "usage": {"input_tokens": input_tokens, "output_tokens": 1,
                      "cache_creation_input_tokens": 0, "cache_read_input_tokens": 0}}}),
    )
}

fn play(sh: &Shared, model: &str, r: &Reply) -> String {
    let mut out = start_event(sh, model, r.input_tokens);
    for (i, b) in r.blocks.iter().enumerate() {
        match b {
            Block::Text(t) => {
                out += &ev(
                    "content_block_start",
                    json!({"type": "content_block_start", "index": i,
                    "content_block": {"type": "text", "text": ""}}),
                );
                let (a, z) = split2(t);
                for part in [a, z] {
                    out += &ev(
                        "content_block_delta",
                        json!({"type": "content_block_delta", "index": i,
                        "delta": {"type": "text_delta", "text": part}}),
                    );
                }
            }
            Block::Thinking(t) => {
                out += &ev(
                    "content_block_start",
                    json!({"type": "content_block_start", "index": i,
                    "content_block": {"type": "thinking", "thinking": "", "signature": ""}}),
                );
                out += &ev(
                    "content_block_delta",
                    json!({"type": "content_block_delta", "index": i,
                    "delta": {"type": "thinking_delta", "thinking": t}}),
                );
                out += &ev(
                    "content_block_delta",
                    json!({"type": "content_block_delta", "index": i,
                    "delta": {"type": "signature_delta", "signature": format!("sig-{i}-fake")}}),
                );
            }
            Block::ToolUse { id, name, input } => {
                out += &ev(
                    "content_block_start",
                    json!({"type": "content_block_start", "index": i,
                    "content_block": {"type": "tool_use", "id": id, "name": name, "input": {}}}),
                );
                let (a, z) = split2(&input.to_string());
                for part in [a, z] {
                    out += &ev(
                        "content_block_delta",
                        json!({"type": "content_block_delta", "index": i,
                        "delta": {"type": "input_json_delta", "partial_json": part}}),
                    );
                }
            }
            Block::Fallback { from, to } => {
                out += &ev(
                    "content_block_start",
                    json!({"type": "content_block_start", "index": i,
                    "content_block": {"type": "fallback", "from": {"model": from}, "to": {"model": to}}}),
                );
            }
        }
        out += &ev(
            "content_block_stop",
            json!({"type": "content_block_stop", "index": i}),
        );
        if i == 0 {
            out += &ev("ping", json!({"type": "ping"}));
        }
    }
    out += &ev(
        "message_delta",
        json!({"type": "message_delta",
        "delta": {"stop_reason": r.stop_reason, "stop_sequence": null},
        "usage": {"output_tokens": r.output_tokens}}),
    );
    out += &ev("message_stop", json!({"type": "message_stop"}));
    out
}

/// Counts the client leaving a hanging reply.
struct DropCount(Arc<Shared>);

impl Drop for DropCount {
    fn drop(&mut self) {
        self.0.dropped.fetch_add(1, Ordering::SeqCst);
    }
}

async fn messages(State(sh): State<Arc<Shared>>, h: HeaderMap, body: Bytes) -> Response {
    if h.get("x-api-key").and_then(|v| v.to_str().ok()) != Some(sh.key.as_str()) {
        return api_error(
            StatusCode::UNAUTHORIZED,
            "authentication_error",
            "invalid x-api-key",
        );
    }
    if h.get("anthropic-version").is_none() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "anthropic-version: header is required",
        );
    }
    let Ok(body) = serde_json::from_slice::<Value>(&body) else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "the body is not JSON",
        );
    };
    sh.requests.lock().unwrap().push(body.clone());
    if body["stream"] != json!(true) {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "this fake only streams",
        );
    }
    if body["thinking"].get("budget_tokens").is_some() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "thinking.budget_tokens is not supported on this model",
        );
    }
    if let Err(e) = check_pairs(&body) {
        return api_error(StatusCode::BAD_REQUEST, "invalid_request_error", &e);
    }
    let model = body["model"].as_str().unwrap_or("").to_string();
    let sse = |b: Body| {
        Response::builder()
            .header(header::CONTENT_TYPE, "text/event-stream")
            .header(header::CACHE_CONTROL, "no-cache")
            .body(b)
            .unwrap()
    };
    if sh.hang.load(Ordering::SeqCst) {
        let first = start_event(&sh, &model, 900)
            + &ev(
                "content_block_start",
                json!({"type": "content_block_start", "index": 0,
                "content_block": {"type": "text", "text": ""}}),
            )
            + &ev(
                "content_block_delta",
                json!({"type": "content_block_delta", "index": 0,
                "delta": {"type": "text_delta", "text": "Thinking about it"}}),
            );
        let guard = DropCount(sh.clone());
        let stream = futures_util::stream::unfold((Some(first), guard), |(first, g)| async move {
            let chunk = match first {
                Some(f) => f,
                None => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    ev("ping", json!({"type": "ping"}))
                }
            };
            Some((
                Ok::<_, std::convert::Infallible>(Bytes::from(chunk)),
                (None, g),
            ))
        });
        return sse(Body::from_stream(stream));
    }
    let reply = sh
        .script
        .lock()
        .unwrap()
        .pop_front()
        .or_else(|| sh.repeat.lock().unwrap().clone());
    let Some(reply) = reply else {
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "api_error",
            "the fake's script is empty",
        );
    };
    sse(Body::from(play(&sh, &model, &reply)))
}
