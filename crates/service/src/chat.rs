//! The owner's built-in chat (7.3): the brain calls the Claude Messages API
//! itself (raw HTTP; there is no official Rust SDK), streaming, and offers
//! the model the four agent verbs (status, find, describe, run). Each tool
//! call runs in process through the same path an agent key's call takes
//! ([`crate::mcp::call`]) as an agent-like caller, `agent:chat.<id>`, at the
//! scope the owner picked for the conversation (read, memo or propose;
//! never owner), so the agent path's scope checks, approvals and records
//! apply unchanged. Memos, claims and proposals it writes carry the session
//! `chat:<id>` and the model; agenda items it claims or closes name the
//! caller; [`mb_store::chat::links`] finds them again.
//!
//! The API shapes follow the Claude API reference (cURL / raw HTTP, the
//! streaming events, tool use, adaptive thinking), checked Dec 2026:
//! `anthropic-version: 2026-10-21`; `thinking: {type: "adaptive"}` (no
//! thinking budget: it is a 400 on Sonnet 5.5) with `display: "summarized"`
//! so reasoning and the notes between tool calls arrive as text; effort
//! `medium` (the reference's starting point for multi-step tool use);
//! `eager_input_streaming` on each tool, so the input JSON is parsed
//! strictly here and a bad one goes back as an `INVALID_JSON` error result;
//! top-level `cache_control` (automatic prompt caching); on the models that
//! take it, the server-side refusal fallback (`fallbacks: "default"`, beta
//! `server-side-fallback-2026-07-01`). Assistant content is stored and sent
//! back exactly as received (thinking blocks with their signatures): the
//! history is append-only, which preserved thinking requires.
//!
//! Spend: every model call is a row in `chat_calls` with its tokens and
//! cost from [`PRICES`]. Before each call the day's (UTC) total is checked
//! against the owner setting `chat.daily_usd`; at or over it the turn
//! stops with a plain message and no call is made. A turn runs at most
//! [`MAX_TOOL_CALLS`] tool calls; past that the model's further calls are
//! answered with an error asking it to answer, and it gets one more call
//! to do so. A turn also makes at most [`MAX_MODEL_CALLS`] model calls, so
//! a model that keeps writing calls that can't run (cut off by the length
//! limit, or not valid JSON) stops after a few rounds rather than at the
//! daily cap. One turn runs per conversation at a time: a second one is
//! refused while the first streams. (Turns in different conversations can
//! each start just under the cap, so the day's spend can pass it by at most
//! one call per conversation running at that moment.)
//!
//! The key is `ANTHROPIC_API_KEY` (never logged, never put in an error);
//! `MB_ANTHROPIC_URL` points the chat at a fake (tests only).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mb_store::chat::{self as db, Conversation, Usage};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::agent::{Actor, Scope};
use crate::{Caller, Result, Service, ServiceError, settings};

/// The Messages API version this module speaks.
pub const ANTHROPIC_VERSION: &str = "2026-10-21";
/// The beta header for the server-side refusal fallback.
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
/// Tool calls one turn may make.
pub const MAX_TOOL_CALLS: usize = 12;
/// Model calls one turn may make: room for every tool round, the answer
/// after the limit and a few rounds of calls that couldn't run.
pub const MAX_MODEL_CALLS: usize = MAX_TOOL_CALLS + 4;
/// Output tokens one call may produce (thinking included). A chat answer
/// needs far less; the daily cap bounds the spend.
const MAX_TOKENS: u64 = 16_000;
const EFFORT: &str = "medium";
/// A tool result longer than this is cut (characters), with a note.
const TOOL_RESULT_MAX_CHARS: usize = 24_000;
/// A message the owner sends, at most (characters).
const MESSAGE_MAX_CHARS: usize = 20_000;
/// No bytes from the API for this long ends the call.
const IDLE: Duration = Duration::from_secs(90);

/// A model's prices, USD per million tokens.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Price {
    pub model: &'static str,
    pub input: f64,
    pub output: f64,
    /// 5-minute cache writes (what automatic caching writes).
    pub cache_write: f64,
    pub cache_read: f64,
}

/// Per-token prices of the models the chat may use. From the Claude API
/// reference's model table and migration guide (cached 2026-11-03, read
/// 2026-12-08): Sonnet 5.5 $2 / $10, cache writes $2.50, reads $0.10;
/// Sonnet 5 the same but reads $0.20; Opus 5.5 $4 / $20, writes $5, reads
/// $0.20; Fable 5.2 $8 / $40, writes $10, reads $0.20. `chat.model` must be
/// one of these. A model not listed (a fallback serving the turn) is priced
/// as the dearest, so the cap errs on the safe side.
pub const PRICES: &[Price] = &[
    Price {
        model: "claude-sonnet-5-5",
        input: 2.0,
        output: 10.0,
        cache_write: 2.5,
        cache_read: 0.10,
    },
    Price {
        model: "claude-sonnet-5",
        input: 2.0,
        output: 10.0,
        cache_write: 2.5,
        cache_read: 0.20,
    },
    Price {
        model: "claude-opus-5-5",
        input: 4.0,
        output: 20.0,
        cache_write: 5.0,
        cache_read: 0.20,
    },
    Price {
        model: "claude-fable-5-2",
        input: 8.0,
        output: 40.0,
        cache_write: 10.0,
        cache_read: 0.20,
    },
];

/// The models the refusal fallback is offered on (per the reference).
const FALLBACK_MODELS: &[&str] = &["claude-sonnet-5-5", "claude-opus-5-5", "claude-fable-5-2"];

pub fn price(model: &str) -> Price {
    PRICES
        .iter()
        .copied()
        .find(|p| p.model == model)
        .unwrap_or_else(|| {
            PRICES
                .iter()
                .copied()
                .max_by(|a, b| a.output.total_cmp(&b.output))
                .expect("prices")
        })
}

pub fn cost_usd(model: &str, u: &Usage) -> f64 {
    let p = price(model);
    (u.input_tokens as f64 * p.input
        + u.output_tokens as f64 * p.output
        + u.cache_write_tokens as f64 * p.cache_write
        + u.cache_read_tokens as f64 * p.cache_read)
        / 1e6
}

/// Where the chat sends its calls and with which key. `Debug` never shows
/// the key.
#[derive(Clone)]
pub struct ChatConfig {
    pub(crate) key: Option<Arc<str>>,
    pub(crate) base_url: String,
    pub(crate) http: reqwest::Client,
    /// Conversations with a turn running now.
    busy: Arc<Mutex<HashSet<i64>>>,
    /// Tests only: the tool call with this id waits this long before it
    /// runs (so a test can leave while it is in flight).
    slow_call: Option<(String, Duration)>,
}

/// Holds a conversation's turn; the conversation is free again when this
/// drops (the turn ended, or its client left and the turn was cancelled).
struct TurnGuard {
    busy: Arc<Mutex<HashSet<i64>>>,
    id: i64,
}

impl Drop for TurnGuard {
    fn drop(&mut self) {
        self.busy
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.id);
    }
}

impl std::fmt::Debug for ChatConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatConfig")
            .field("configured", &self.key.is_some())
            .finish()
    }
}

impl ChatConfig {
    /// `ANTHROPIC_API_KEY`; `MB_ANTHROPIC_URL` (tests) or the real API.
    pub fn from_env() -> Self {
        let key = std::env::var("ANTHROPIC_API_KEY").ok();
        let url = std::env::var("MB_ANTHROPIC_URL")
            .unwrap_or_else(|_| "https://api.anthropic.com".into());
        Self::new(key.as_deref(), &url)
    }

    pub fn new(key: Option<&str>, base_url: &str) -> Self {
        ChatConfig {
            key: key
                .filter(|k| !k.trim().is_empty())
                .map(|k| k.trim().into()),
            base_url: base_url.trim_end_matches('/').to_string(),
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .build()
                .expect("http client"),
            busy: Arc::default(),
            slow_call: None,
        }
    }

    /// Tests only: the tool call with id `id` waits `d` before it runs.
    #[doc(hidden)]
    pub fn with_slow_call(mut self, id: &str, d: Duration) -> Self {
        self.slow_call = Some((id.to_string(), d));
        self
    }

    /// Takes the conversation for one turn, or `None` if a turn is running.
    fn take_turn(&self, id: i64) -> Option<TurnGuard> {
        let mut busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        busy.insert(id).then(|| TurnGuard {
            busy: self.busy.clone(),
            id,
        })
    }

    pub fn configured(&self) -> bool {
        self.key.is_some()
    }
}

/// What a turn streams to the owner.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Start {
        conversation: i64,
        scope: String,
        model: String,
    },
    Text {
        text: String,
    },
    /// Summarized reasoning or a note between tool calls.
    Thinking {
        text: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    /// `content` is what the model was sent (JSON text, or an error).
    ToolResult {
        id: String,
        name: String,
        ok: bool,
        content: String,
    },
    Done {
        stop_reason: String,
        usage: TurnUsage,
        spend: Spend,
    },
    Error {
        message: String,
        spend: Option<Spend>,
    },
}

impl Event {
    pub fn name(&self) -> &'static str {
        match self {
            Event::Start { .. } => "start",
            Event::Text { .. } => "text",
            Event::Thinking { .. } => "thinking",
            Event::ToolUse { .. } => "tool_use",
            Event::ToolResult { .. } => "tool_result",
            Event::Done { .. } => "done",
            Event::Error { .. } => "error",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct TurnUsage {
    pub calls: u32,
    pub tool_calls: u32,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_write_tokens: i64,
    pub cache_read_tokens: i64,
    pub cost_usd: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Spend {
    pub today_usd: f64,
    pub cap_usd: f64,
}

// ---- the upstream stream ----

/// Server-Sent Events, split from arbitrary chunks: `(event, data)` pairs.
#[derive(Default)]
pub(crate) struct SseParser {
    buf: Vec<u8>,
    event: Option<String>,
    data: String,
}

impl SseParser {
    pub(crate) fn push(&mut self, chunk: &[u8]) -> Vec<(String, String)> {
        self.buf.extend_from_slice(chunk);
        let mut out = vec![];
        while let Some(n) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=n).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                if !self.data.is_empty() || self.event.is_some() {
                    out.push((
                        self.event.take().unwrap_or_else(|| "message".into()),
                        std::mem::take(&mut self.data),
                    ));
                }
            } else if line.starts_with(':') {
                // a comment
            } else {
                let (field, value) = line.split_once(':').unwrap_or((line, ""));
                let value = value.strip_prefix(' ').unwrap_or(value);
                match field {
                    "event" => self.event = Some(value.to_string()),
                    "data" => {
                        if !self.data.is_empty() {
                            self.data.push('\n');
                        }
                        self.data.push_str(value);
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

/// What a stream event changed.
#[derive(Debug, PartialEq)]
pub(crate) enum Out {
    Started,
    Text(String),
    Thinking(String),
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
}

/// Builds one assistant message from its stream.
#[derive(Default)]
pub(crate) struct Assembler {
    blocks: Vec<Value>,
    json: HashMap<usize, String>,
    /// Tool calls whose input wasn't valid JSON: id → what arrived.
    pub(crate) invalid: HashMap<String, String>,
    /// Tool calls streamed to the owner as they ended: (id, name).
    pub(crate) streamed: Vec<(String, String)>,
    pub(crate) model: String,
    pub(crate) usage: Usage,
    pub(crate) iterations: Option<Value>,
    pub(crate) stop_reason: Option<String>,
    pub(crate) stopped: bool,
}

fn read_usage(u: &Value, into: &mut Usage) {
    let n = |k: &str| u.get(k).and_then(|v| v.as_i64());
    if let Some(x) = n("input_tokens") {
        into.input_tokens = x;
    }
    if let Some(x) = n("output_tokens") {
        into.output_tokens = x;
    }
    if let Some(x) = n("cache_creation_input_tokens") {
        into.cache_write_tokens = x;
    }
    if let Some(x) = n("cache_read_input_tokens") {
        into.cache_read_tokens = x;
    }
}

impl Assembler {
    pub(crate) fn on_event(
        &mut self,
        name: &str,
        data: &str,
    ) -> std::result::Result<Vec<Out>, String> {
        if name == "ping" {
            return Ok(vec![]);
        }
        let d: Value =
            serde_json::from_str(data).map_err(|_| "the model's stream was garbled".to_string())?;
        let kind = d["type"].as_str().unwrap_or(name);
        let idx = d["index"].as_u64().unwrap_or(0) as usize;
        let mut out = vec![];
        match kind {
            "message_start" => {
                self.model = d["message"]["model"].as_str().unwrap_or("").to_string();
                read_usage(&d["message"]["usage"], &mut self.usage);
                out.push(Out::Started);
            }
            "content_block_start" => {
                if self.blocks.len() <= idx {
                    self.blocks.resize(idx + 1, Value::Null);
                }
                let b = d["content_block"].clone();
                if b["type"] == "tool_use" {
                    self.json.insert(idx, String::new());
                }
                self.blocks[idx] = b;
            }
            "content_block_delta" => {
                let delta = &d["delta"];
                let Some(b) = self.blocks.get_mut(idx).filter(|b| b.is_object()) else {
                    return Ok(out);
                };
                match delta["type"].as_str().unwrap_or("") {
                    "text_delta" => {
                        let t = delta["text"].as_str().unwrap_or("");
                        let cur = b["text"].as_str().unwrap_or("").to_string();
                        b["text"] = json!(cur + t);
                        if !t.is_empty() {
                            out.push(Out::Text(t.to_string()));
                        }
                    }
                    "thinking_delta" => {
                        let t = delta["thinking"].as_str().unwrap_or("");
                        let cur = b["thinking"].as_str().unwrap_or("").to_string();
                        b["thinking"] = json!(cur + t);
                        if !t.is_empty() {
                            out.push(Out::Thinking(t.to_string()));
                        }
                    }
                    "signature_delta" => {
                        b["signature"] = delta["signature"].clone();
                    }
                    "input_json_delta" => {
                        self.json
                            .entry(idx)
                            .or_default()
                            .push_str(delta["partial_json"].as_str().unwrap_or(""));
                    }
                    "citations_delta" => {
                        if !b["citations"].is_array() {
                            b["citations"] = json!([]);
                        }
                        if let Some(a) = b["citations"].as_array_mut() {
                            a.push(delta["citation"].clone());
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                if let Some(raw) = self.json.remove(&idx)
                    && let Some(b) = self.blocks.get_mut(idx)
                {
                    let id = b["id"].as_str().unwrap_or("").to_string();
                    let name = b["name"].as_str().unwrap_or("").to_string();
                    let parsed = if raw.trim().is_empty() {
                        Ok(json!({}))
                    } else {
                        serde_json::from_str::<Value>(&raw)
                    };
                    let input = match parsed {
                        Ok(v) if v.is_object() => v,
                        _ => {
                            self.invalid.insert(id.clone(), raw);
                            json!({})
                        }
                    };
                    b["input"] = input.clone();
                    self.streamed.push((id.clone(), name.clone()));
                    out.push(Out::ToolUse { id, name, input });
                }
            }
            "message_delta" => {
                if let Some(s) = d["delta"]["stop_reason"].as_str() {
                    self.stop_reason = Some(s.to_string());
                }
                read_usage(&d["usage"], &mut self.usage);
                if let Some(it) = d["usage"].get("iterations").filter(|v| v.is_array()) {
                    self.iterations = Some(it.clone());
                }
            }
            "message_stop" => self.stopped = true,
            "error" => {
                let e = &d["error"];
                return Err(match e["type"].as_str().unwrap_or("") {
                    "overloaded_error" => {
                        "The model is overloaded right now; try again in a minute.".into()
                    }
                    _ => format!(
                        "The model's stream stopped with an error: {}",
                        e["message"].as_str().unwrap_or("unknown")
                    ),
                });
            }
            _ => {}
        }
        Ok(out)
    }

    /// Usage and cost: per attempt when the API reports attempts (a
    /// fallback ran), else the message's.
    pub(crate) fn cost(&self, requested: &str) -> (Usage, f64) {
        let served = if self.model.is_empty() {
            requested
        } else {
            &self.model
        };
        if let Some(its) = self
            .iterations
            .as_ref()
            .and_then(|v| v.as_array())
            .filter(|a| !a.is_empty())
        {
            let mut total = Usage::default();
            let mut cost = 0.0;
            for it in its {
                let mut u = Usage::default();
                read_usage(it, &mut u);
                cost += cost_usd(it["model"].as_str().unwrap_or(served), &u);
                total.input_tokens += u.input_tokens;
                total.output_tokens += u.output_tokens;
                total.cache_write_tokens += u.cache_write_tokens;
                total.cache_read_tokens += u.cache_read_tokens;
            }
            return (total, cost);
        }
        (self.usage, cost_usd(served, &self.usage))
    }

    /// The message's content as it goes back to the API. After a fallback
    /// block, the thinking and tool calls before the last one are left out
    /// (the reference's echo rule); the fallback block stays where it was.
    pub(crate) fn content(&self) -> Vec<Value> {
        let blocks: Vec<Value> = self
            .blocks
            .iter()
            .filter(|b| b.is_object())
            .cloned()
            .collect();
        let Some(last_fb) = blocks.iter().rposition(|b| b["type"] == "fallback") else {
            return blocks;
        };
        blocks
            .into_iter()
            .enumerate()
            .filter(|(i, b)| {
                *i >= last_fb
                    || !matches!(
                        b["type"].as_str().unwrap_or(""),
                        "thinking" | "redacted_thinking" | "tool_use" | "server_tool_use"
                    )
            })
            .map(|(_, b)| b)
            .collect()
    }
}

// ---- requests ----

/// The tools the model is offered: the agent interface's four verbs.
pub(crate) fn tools() -> Vec<Value> {
    crate::mcp::tools()
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| {
            json!({
                "name": t["name"],
                "description": t["description"],
                "input_schema": t["inputSchema"],
                "eager_input_streaming": true,
            })
        })
        .collect()
}

fn scope_words(s: Scope) -> &'static str {
    match s {
        Scope::Read => "read: look things up only",
        Scope::Memo => "memo: look things up, claim agenda items, write memos and claims",
        Scope::Propose => {
            "propose: also propose paper policies, import models and enter them in the paper tournament"
        }
        Scope::Owner => "owner",
    }
}

/// The system prompt: fixed for a conversation (its scope is fixed), so
/// the history replays unchanged.
pub(crate) fn system_prompt(scope: Scope) -> String {
    format!(
        "You are the assistant built into Matrioshka-brain, talking with its owner in the brain's own web app or command line.\n\n\
         {}\n\n\
         In this conversation your tools act with the {} scope. An action above that scope is refused: say so plainly and name the scope that would allow it (the owner picks the scope when starting a conversation). \
         Some consequential actions wait for the owner's approval instead of running; when a tool says so, tell the owner what is waiting. \
         Everything is paper trading unless a tool says otherwise. \
         Answer briefly and concretely, in plain words. When you give a number, say where it comes from (evidence, a claim, a screen). \
         Before a task of several steps, say in a line what you are about to do.",
        crate::mcp::INSTRUCTIONS,
        scope_words(scope)
    )
}

/// The messages to send: consecutive messages of one role merged (a turn
/// stopped after tool results leaves a user message the next one joins).
pub(crate) fn request_messages(stored: &[(String, Value)], strip_thinking: bool) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    for (role, content) in stored {
        let mut blocks: Vec<Value> = content.as_array().cloned().unwrap_or_default();
        if strip_thinking {
            blocks
                .retain(|b| !matches!(b["type"].as_str(), Some("thinking" | "redacted_thinking")));
        }
        if blocks.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some(last) if last["role"] == role.as_str() => {
                if let Some(a) = last["content"].as_array_mut() {
                    a.extend(blocks);
                }
            }
            _ => out.push(json!({"role": role, "content": blocks})),
        }
    }
    out
}

/// What a tool call that has no result says: the turn was cut off before
/// the call returned (it may not have run, or may have run part way).
pub(crate) const INTERRUPTED: &str = "Not finished: the turn was interrupted before this call returned, so it may not have run. Check before calling it again.";

/// Tool results for the last assistant message's tool calls that have none
/// yet (the turn was cut off before they returned): they keep the history
/// valid. Results already stored (each is stored as its call returns) are
/// kept, so a call that finished is never reported as not run.
pub(crate) fn interrupted_results(stored: &[(String, Value)]) -> Option<Value> {
    let last = stored.iter().rposition(|(role, _)| role == "assistant")?;
    let answered: HashSet<&str> = stored[last + 1..]
        .iter()
        .flat_map(|(_, c)| c.as_array().into_iter().flatten())
        .filter(|b| b["type"] == "tool_result")
        .filter_map(|b| b["tool_use_id"].as_str())
        .collect();
    let r: Vec<Value> = stored[last]
        .1
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "tool_use")
        .filter(|b| !b["id"].as_str().is_some_and(|id| answered.contains(id)))
        .map(|b| {
            json!({"type": "tool_result", "tool_use_id": b["id"], "is_error": true,
                   "content": INTERRUPTED})
        })
        .collect();
    (!r.is_empty()).then_some(Value::Array(r))
}

/// The streamed tool calls that won't run because the final message left
/// them out (a fallback's echo rule, a refusal): (id, name).
pub(crate) fn dropped_calls<'a>(
    streamed: &'a [(String, String)],
    content: &[Value],
) -> Vec<&'a (String, String)> {
    let kept: HashSet<&str> = content
        .iter()
        .filter(|b| b["type"] == "tool_use")
        .filter_map(|b| b["id"].as_str())
        .collect();
    streamed
        .iter()
        .filter(|(id, _)| !kept.contains(id.as_str()))
        .collect()
}

/// The session and model a write records, set on the actions that take
/// them (whatever the model put there).
pub(crate) fn with_provenance(tool: &str, args: &Value, session: &str, model: &str) -> Value {
    let mut args = args.clone();
    if tool != "run" || !args.is_object() {
        return args;
    }
    let action = args["action"].as_str().unwrap_or("").to_string();
    if !args["args"].is_object() {
        args["args"] = json!({});
    }
    let a = &mut args["args"];
    match action.as_str() {
        "memo.check" | "memo.submit" => {
            if a["memo"].is_object() {
                a["memo"]["session"] = json!(session);
                a["memo"]["model"] = json!(model);
            }
        }
        "claim.add" | "sim.run" | "policy.propose" | "model.enter" => {
            a["session"] = json!(session);
            a["model"] = json!(model);
        }
        _ => {}
    }
    args
}

fn truncate(s: String) -> String {
    let n = s.chars().count();
    if n <= TOOL_RESULT_MAX_CHARS {
        return s;
    }
    let cut: String = s.chars().take(TOOL_RESULT_MAX_CHARS).collect();
    format!("{cut}\n[cut: the result was {n} characters; ask for less, e.g. a smaller limit]")
}

struct CallError {
    message: String,
    /// The API refused the history's thinking blocks (retry without them).
    thinking_rejected: bool,
}

impl CallError {
    fn plain(m: impl Into<String>) -> Self {
        CallError {
            message: m.into(),
            thinking_rejected: false,
        }
    }
}

fn retryable(code: u16) -> bool {
    matches!(code, 429 | 500 | 502 | 503 | 504 | 529)
}

// ---- the service ----

impl Service {
    fn chat_owner(&self, caller: Caller) -> Result<()> {
        if caller == Caller::Owner {
            Ok(())
        } else {
            Err(ServiceError::Forbidden)
        }
    }

    pub async fn chat_spend(&self) -> Result<Spend> {
        let st = settings::load(&self.store.pg).await?;
        Ok(Spend {
            today_usd: db::spent_today(&self.store.pg).await?,
            cap_usd: st.f64("chat.daily_usd"),
        })
    }

    /// The conversation list, today's spend and whether the chat can run.
    pub async fn chat_overview(&self, caller: Caller) -> Result<Value> {
        self.chat_owner(caller)?;
        let st = settings::load(&self.store.pg).await?;
        Ok(json!({
            "configured": self.chat.configured(),
            "model": st.get("chat.model"),
            "max_tool_calls": MAX_TOOL_CALLS,
            "spend": self.chat_spend().await?,
            "conversations": db::list(&self.store.pg, 100).await?,
        }))
    }

    pub async fn chat_create(
        &self,
        caller: Caller,
        scope: Option<&str>,
        title: Option<&str>,
    ) -> Result<Value> {
        self.chat_owner(caller)?;
        let scope = match scope.unwrap_or("read") {
            "read" => Scope::Read,
            "memo" => Scope::Memo,
            "propose" => Scope::Propose,
            _ => {
                return Err(ServiceError::BadRequest(
                    "scope: read, memo or propose".into(),
                ));
            }
        };
        let st = settings::load(&self.store.pg).await?;
        let model = st
            .get("chat.model")
            .as_str()
            .unwrap_or("claude-sonnet-5-5")
            .to_string();
        let title: String = title.unwrap_or("").trim().chars().take(80).collect();
        let id = db::create(&self.store.pg, &title, scope.as_str(), &model).await?;
        let c = db::get(&self.store.pg, id)
            .await?
            .ok_or_else(|| ServiceError::Internal(anyhow::anyhow!("conversation vanished")))?;
        Ok(json!({"conversation": c}))
    }

    pub async fn chat_conversation(&self, caller: Caller, id: i64) -> Result<Conversation> {
        self.chat_owner(caller)?;
        db::get(&self.store.pg, id)
            .await?
            .ok_or_else(|| ServiceError::NotFound(format!("no conversation {id}")))
    }

    /// One conversation: its messages (tool calls and results included),
    /// each call's usage, and what it wrote into the brain's memory.
    pub async fn chat_get(&self, caller: Caller, id: i64) -> Result<Value> {
        let c = self.chat_conversation(caller, id).await?;
        let pg = &self.store.pg;
        Ok(json!({
            "conversation": c,
            "messages": db::messages(pg, id).await?,
            "calls": db::calls(pg, id).await?,
            "links": db::links(pg, &format!("chat:{id}"), &format!("agent:chat.{id}")).await?,
            "spend": self.chat_spend().await?,
            "configured": self.chat.configured(),
        }))
    }

    /// Runs one turn: stores the owner's message, then calls the model and
    /// runs its tool calls until it answers, streaming [`Event`]s to `tx`.
    /// Dropping the future (the client went away) drops the upstream
    /// request with it. The caller has checked the owner and loaded `c`.
    pub async fn chat_turn(&self, c: Conversation, text: String, tx: mpsc::Sender<Event>) {
        let send = |e: Event| {
            let tx = tx.clone();
            async move {
                let _ = tx.send(e).await;
            }
        };
        let fail = |m: String, spend: Option<Spend>| send(Event::Error { message: m, spend });
        send(Event::Start {
            conversation: c.id,
            scope: c.scope.clone(),
            model: c.model.clone(),
        })
        .await;
        let text = text.trim().to_string();
        if text.is_empty() || text.chars().count() > MESSAGE_MAX_CHARS {
            return fail(
                format!("A message needs 1 to {MESSAGE_MAX_CHARS} characters."),
                None,
            )
            .await;
        }
        if !self.chat.configured() {
            return fail(
                "The chat isn't set up: the brain has no Anthropic API key (ANTHROPIC_API_KEY)."
                    .into(),
                None,
            )
            .await;
        }
        let Some(_turn) = self.chat.take_turn(c.id) else {
            return fail(
                "This conversation already has a reply in progress. Wait for it to finish, or stop it, then send again.".into(),
                None,
            )
            .await;
        };
        match self.chat_run(&c, text, &send).await {
            Ok(()) => {}
            Err(e) => {
                let spend = self.chat_spend().await.ok();
                fail(e, spend).await
            }
        }
    }

    async fn chat_run<F, Fut>(
        &self,
        c: &Conversation,
        text: String,
        send: &F,
    ) -> std::result::Result<(), String>
    where
        F: Fn(Event) -> Fut,
        Fut: std::future::Future<Output = ()>,
    {
        let pg = &self.store.pg;
        let internal = |e: anyhow::Error| {
            tracing::error!(error = %e, "chat turn failed");
            "The brain couldn't store the conversation (internal error).".to_string()
        };
        let scope = Scope::parse(&c.scope).unwrap_or(Scope::Read);
        let actor = Actor::Agent {
            name: crate::community::runner::chat_actor_name(c.id),
            scope,
        };
        let session = format!("chat:{}", c.id);

        // A turn cut off after the model asked for tools leaves calls with
        // no results: answer them first, so the history stays valid.
        let stored: Vec<(String, Value)> = db::messages(pg, c.id)
            .await
            .map_err(internal)?
            .into_iter()
            .map(|m| (m.role, m.content))
            .collect();
        if let Some(r) = interrupted_results(&stored) {
            db::append(pg, c.id, "user", &r, None)
                .await
                .map_err(internal)?;
        }
        db::append(
            pg,
            c.id,
            "user",
            &json!([{"type": "text", "text": text}]),
            None,
        )
        .await
        .map_err(internal)?;
        if c.title.is_empty() {
            let t: String = text.chars().take(60).collect();
            db::set_title(pg, c.id, t.trim()).await.map_err(internal)?;
        }

        let (system, tools) = crate::community::runner::chat_setup(system_prompt(scope), tools());
        let mut usage = TurnUsage::default();
        let mut tool_calls = 0usize;
        let mut grace_used = false;
        loop {
            if usage.calls as usize >= MAX_MODEL_CALLS {
                send(Event::Done {
                    stop_reason: "call_limit".into(),
                    usage,
                    spend: self
                        .chat_spend()
                        .await
                        .map_err(|_| "spend unreadable".to_string())?,
                })
                .await;
                return Ok(());
            }
            let st = settings::load(pg).await.map_err(internal)?;
            let cap = st.f64("chat.daily_usd");
            let spent = db::spent_today(pg).await.map_err(internal)?;
            if cap.is_nan() || spent >= cap {
                return Err(format!(
                    "Today's chat spend (${spent:.2}) has reached the daily cap (${cap:.2}), so the brain won't call the model again until 00:00 UTC. The owner can raise the cap with the setting chat.daily_usd."
                ));
            }
            let history: Vec<(String, Value)> = db::messages(pg, c.id)
                .await
                .map_err(internal)?
                .into_iter()
                .map(|m| (m.role, m.content))
                .collect();
            let hold = crate::community::runner::chat_hold(
                self, &c.model, &system, &tools, &history, MAX_TOKENS,
            )
            .await?;
            let mut asm = Assembler::default();
            let call_id = db::call_start(pg, c.id, &c.model).await.map_err(internal)?;
            let mut r = self
                .chat_call(c, call_id, &system, &tools, &history, false, &mut asm, send)
                .await;
            if let Err(e) = &r
                && e.thinking_rejected
            {
                asm = Assembler::default();
                r = self
                    .chat_call(c, call_id, &system, &tools, &history, true, &mut asm, send)
                    .await;
            }
            let (u, cost) = asm.cost(&c.model);
            let served = if asm.model.is_empty() {
                c.model.clone()
            } else {
                asm.model.clone()
            };
            db::call_update(pg, call_id, &served, &u, cost, asm.stop_reason.as_deref())
                .await
                .map_err(internal)?;
            // Its real cost is recorded: the hold goes (not kept through the
            // tool calls, counted twice).
            drop(hold);
            usage.calls += 1;
            usage.input_tokens += u.input_tokens;
            usage.output_tokens += u.output_tokens;
            usage.cache_write_tokens += u.cache_write_tokens;
            usage.cache_read_tokens += u.cache_read_tokens;
            usage.cost_usd += cost;
            if let Err(e) = r {
                // Calls already shown won't run: say so beside each.
                for (id, name) in &asm.streamed {
                    send(Event::ToolResult {
                        id: id.clone(),
                        name: name.clone(),
                        ok: false,
                        content: "Not run: the reply was cut off before this call could run."
                            .into(),
                    })
                    .await;
                }
                return Err(e.message);
            }

            let stop = asm.stop_reason.clone().unwrap_or_else(|| "end_turn".into());
            let mut content = asm.content();
            if stop == "refusal" {
                // A refusal can cut a tool call off part way: never run it.
                content.retain(|b| b["type"] != "tool_use");
            }
            // Calls shown as they streamed that the final message left out
            // never run: close each with a plain reason.
            for (id, name) in dropped_calls(&asm.streamed, &content) {
                send(Event::ToolResult {
                    id: id.clone(),
                    name: name.clone(),
                    ok: false,
                    content: if stop == "refusal" {
                        "Not run: the model stopped this reply (a safety refusal)."
                    } else {
                        "Not run: the reply switched to another model part way, which dropped this call."
                    }
                    .into(),
                })
                .await;
            }
            if !content.is_empty() {
                db::append(
                    pg,
                    c.id,
                    "assistant",
                    &Value::Array(content.clone()),
                    Some(call_id),
                )
                .await
                .map_err(internal)?;
            }
            if stop == "refusal" {
                return Err("The model declined to continue with this (a safety refusal). Try rephrasing, or start a new conversation.".into());
            }
            let calls: Vec<&Value> = content.iter().filter(|b| b["type"] == "tool_use").collect();
            if calls.is_empty() {
                send(Event::Done {
                    stop_reason: stop,
                    usage,
                    spend: self.chat_spend().await.map_err(|e| match e {
                        ServiceError::Internal(e) => internal(e),
                        _ => "spend unreadable".into(),
                    })?,
                })
                .await;
                return Ok(());
            }
            let mut over = false;
            for b in calls {
                let id = b["id"].as_str().unwrap_or("").to_string();
                let name = b["name"].as_str().unwrap_or("").to_string();
                let (ok, content) = if stop == "max_tokens" {
                    (false, "Not run: the reply hit its length limit while writing this call. Make the call again, shorter.".to_string())
                } else if let Some(raw) = asm.invalid.get(&id) {
                    (false, json!({"INVALID_JSON": raw}).to_string())
                } else if tool_calls >= MAX_TOOL_CALLS {
                    over = true;
                    (
                        false,
                        format!(
                            "Not run: this turn has used its {MAX_TOOL_CALLS} tool calls. Answer the owner now with what you have."
                        ),
                    )
                } else {
                    tool_calls += 1;
                    usage.tool_calls += 1;
                    if let Some((slow, d)) = &self.chat.slow_call
                        && *slow == id
                    {
                        tokio::time::sleep(*d).await;
                    }
                    let args = with_provenance(&name, &b["input"], &session, &c.model);
                    match crate::community::runner::chat_call(self, &actor, &name, &args).await {
                        Ok(v) => (true, truncate(v.to_string())),
                        Err(e) => (false, crate::mcp::error_text(e)),
                    }
                };
                // Stored as soon as the call returns: if the turn is cut
                // off during a later call, this one still reads as done
                // (the results merge into one user message when sent).
                let mut r = json!({"type": "tool_result", "tool_use_id": id, "content": content});
                if !ok {
                    r["is_error"] = json!(true);
                }
                db::append(pg, c.id, "user", &json!([r]), None)
                    .await
                    .map_err(internal)?;
                send(Event::ToolResult {
                    id: id.clone(),
                    name,
                    ok,
                    content,
                })
                .await;
            }
            if over {
                if grace_used {
                    send(Event::Done {
                        stop_reason: "tool_limit".into(),
                        usage,
                        spend: self
                            .chat_spend()
                            .await
                            .map_err(|_| "spend unreadable".to_string())?,
                    })
                    .await;
                    return Ok(());
                }
                grace_used = true;
            }
        }
    }

    /// One streamed model call. Events go to `send` as they arrive; the
    /// message builds in `asm`.
    #[allow(clippy::too_many_arguments)]
    async fn chat_call<F, Fut>(
        &self,
        c: &Conversation,
        call_id: i64,
        system: &str,
        tools: &[Value],
        history: &[(String, Value)],
        strip_thinking: bool,
        asm: &mut Assembler,
        send: &F,
    ) -> std::result::Result<(), CallError>
    where
        F: Fn(Event) -> Fut,
        Fut: std::future::Future<Output = ()>,
    {
        let cfg = &self.chat;
        let key = cfg
            .key
            .as_deref()
            .ok_or_else(|| CallError::plain("no API key"))?;
        let mut body = json!({
            "model": c.model,
            "max_tokens": MAX_TOKENS,
            "stream": true,
            "system": [{"type": "text", "text": system}],
            "tools": tools,
            "thinking": {"type": "adaptive", "display": "summarized"},
            "output_config": {"effort": EFFORT},
            "cache_control": {"type": "ephemeral"},
            "messages": request_messages(history, strip_thinking),
        });
        let fallback = FALLBACK_MODELS.contains(&c.model.as_str());
        if fallback {
            body["fallbacks"] = json!("default");
        }
        let url = format!("{}/v1/messages", cfg.base_url);
        let mut attempt = 0;
        let resp = loop {
            attempt += 1;
            let mut req = cfg
                .http
                .post(&url)
                .header("x-api-key", key)
                .header("anthropic-version", ANTHROPIC_VERSION)
                .header("content-type", "application/json")
                .json(&body);
            if fallback {
                req = req.header("anthropic-beta", FALLBACK_BETA);
            }
            let wait = match req.send().await {
                Ok(r) if r.status().is_success() => break r,
                Ok(r) if retryable(r.status().as_u16()) && attempt < 3 => r
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok())
                    .map(|s| Duration::from_secs(s.min(10)))
                    .unwrap_or(Duration::from_secs(if attempt == 1 { 1 } else { 3 })),
                Ok(r) => {
                    let code = r.status().as_u16();
                    let text = r.text().await.unwrap_or_default();
                    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                    let msg = v["error"]["message"]
                        .as_str()
                        .unwrap_or("")
                        .chars()
                        .take(300)
                        .collect::<String>();
                    return Err(match code {
                        401 => CallError::plain("The Anthropic API key was refused."),
                        403 => CallError::plain(format!(
                            "The Anthropic API refused this request: {msg}"
                        )),
                        429 => CallError::plain(
                            "The Anthropic API is rate-limiting this key; try again shortly.",
                        ),
                        400 if msg.to_lowercase().contains("thinking") && !strip_thinking => {
                            CallError {
                                message: format!("The model call was refused: {msg}"),
                                thinking_rejected: true,
                            }
                        }
                        _ => {
                            CallError::plain(format!("The model call failed (HTTP {code}): {msg}"))
                        }
                    });
                }
                Err(e) if attempt < 3 && (e.is_connect() || e.is_timeout()) => {
                    Duration::from_secs(1)
                }
                Err(e) => {
                    // reqwest's errors name the URL (the API's, no key).
                    tracing::warn!(error = %e, "chat: model call failed");
                    return Err(CallError::plain(
                        "The brain couldn't reach the Anthropic API.",
                    ));
                }
            };
            tokio::time::sleep(wait).await;
        };
        let mut resp = resp;
        let mut sse = SseParser::default();
        let pg = &self.store.pg;
        loop {
            let chunk = match tokio::time::timeout(IDLE, resp.chunk()).await {
                Err(_) => return Err(CallError::plain("The model stopped responding part way.")),
                Ok(Err(_)) => {
                    return Err(CallError::plain(
                        "The connection to the model dropped part way.",
                    ));
                }
                Ok(Ok(None)) => break,
                Ok(Ok(Some(b))) => b,
            };
            for (name, data) in sse.push(&chunk) {
                for o in asm.on_event(&name, &data).map_err(CallError::plain)? {
                    match o {
                        Out::Started => {
                            // Count the input at once: a call cut off part
                            // way still costs it.
                            let (u, cost) = asm.cost(&c.model);
                            let _ = db::call_update(pg, call_id, &c.model, &u, cost, None).await;
                        }
                        Out::Text(t) => send(Event::Text { text: t }).await,
                        Out::Thinking(t) => send(Event::Thinking { text: t }).await,
                        Out::ToolUse { id, name, input } => {
                            send(Event::ToolUse { id, name, input }).await
                        }
                    }
                }
            }
            if asm.stopped {
                break;
            }
        }
        if !asm.stopped {
            return Err(CallError::plain("The model's reply ended part way."));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_parses_across_chunk_boundaries() {
        let mut p = SseParser::default();
        let s = "event: message_start\ndata: {\"a\":1}\n\n: comment\nevent: ping\r\ndata: {}\r\n\r\nevent: x\ndata: é";
        let bytes = s.as_bytes();
        let mut got = vec![];
        for c in bytes.chunks(3) {
            got.extend(p.push(c));
        }
        got.extend(p.push(b"\n\n"));
        assert_eq!(
            got,
            vec![
                ("message_start".into(), "{\"a\":1}".into()),
                ("ping".into(), "{}".into()),
                ("x".into(), "é".into())
            ]
        );
    }

    fn feed(a: &mut Assembler, events: &[(&str, Value)]) -> Vec<Out> {
        events
            .iter()
            .flat_map(|(n, d)| a.on_event(n, &d.to_string()).unwrap())
            .collect()
    }

    #[test]
    fn assembles_text_thinking_and_tool_calls() {
        let mut a = Assembler::default();
        let out = feed(
            &mut a,
            &[
                (
                    "message_start",
                    json!({"type": "message_start", "message": {"model": "claude-sonnet-5-5", "usage": {"input_tokens": 100, "output_tokens": 1, "cache_read_input_tokens": 50}}}),
                ),
                (
                    "content_block_start",
                    json!({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": "", "signature": ""}}),
                ),
                (
                    "content_block_delta",
                    json!({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "Hmm."}}),
                ),
                (
                    "content_block_delta",
                    json!({"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": "SIG"}}),
                ),
                (
                    "content_block_stop",
                    json!({"type": "content_block_stop", "index": 0}),
                ),
                (
                    "content_block_start",
                    json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}}),
                ),
                (
                    "content_block_delta",
                    json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "Let me "}}),
                ),
                (
                    "content_block_delta",
                    json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "look."}}),
                ),
                (
                    "content_block_stop",
                    json!({"type": "content_block_stop", "index": 1}),
                ),
                (
                    "content_block_start",
                    json!({"type": "content_block_start", "index": 2, "content_block": {"type": "tool_use", "id": "t1", "name": "find", "input": {}}}),
                ),
                (
                    "content_block_delta",
                    json!({"type": "content_block_delta", "index": 2, "delta": {"type": "input_json_delta", "partial_json": "{\"kind\": \"ag"}}),
                ),
                (
                    "content_block_delta",
                    json!({"type": "content_block_delta", "index": 2, "delta": {"type": "input_json_delta", "partial_json": "enda\"}"}}),
                ),
                (
                    "content_block_stop",
                    json!({"type": "content_block_stop", "index": 2}),
                ),
                (
                    "message_delta",
                    json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 40}}),
                ),
                ("message_stop", json!({"type": "message_stop"})),
            ],
        );
        assert_eq!(
            out,
            vec![
                Out::Started,
                Out::Thinking("Hmm.".into()),
                Out::Text("Let me ".into()),
                Out::Text("look.".into()),
                Out::ToolUse {
                    id: "t1".into(),
                    name: "find".into(),
                    input: json!({"kind": "agenda"})
                },
            ]
        );
        assert!(a.stopped);
        assert_eq!(a.stop_reason.as_deref(), Some("tool_use"));
        assert_eq!(
            a.content(),
            vec![
                json!({"type": "thinking", "thinking": "Hmm.", "signature": "SIG"}),
                json!({"type": "text", "text": "Let me look."}),
                json!({"type": "tool_use", "id": "t1", "name": "find", "input": {"kind": "agenda"}}),
            ]
        );
        let (u, cost) = a.cost("claude-sonnet-5-5");
        assert_eq!(
            u,
            Usage {
                input_tokens: 100,
                output_tokens: 40,
                cache_write_tokens: 0,
                cache_read_tokens: 50
            }
        );
        assert!((cost - (100.0 * 2.0 + 40.0 * 10.0 + 50.0 * 0.10) / 1e6).abs() < 1e-12);
    }

    #[test]
    fn a_bad_tool_input_is_flagged_not_run() {
        let mut a = Assembler::default();
        feed(
            &mut a,
            &[
                (
                    "content_block_start",
                    json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "t9", "name": "run", "input": {}}}),
                ),
                (
                    "content_block_delta",
                    json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": "{\"action\": \"memo"}}),
                ),
                (
                    "content_block_stop",
                    json!({"type": "content_block_stop", "index": 0}),
                ),
            ],
        );
        assert_eq!(
            a.invalid.get("t9").map(String::as_str),
            Some("{\"action\": \"memo")
        );
        assert_eq!(a.content()[0]["input"], json!({}));
    }

    #[test]
    fn stream_errors_are_plain() {
        let mut a = Assembler::default();
        let e = a
            .on_event("error", &json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}).to_string())
            .unwrap_err();
        assert!(e.contains("overloaded"));
    }

    #[test]
    fn fallback_echo_rule_drops_thinking_and_calls_before_the_last_switch() {
        let a = Assembler {
            blocks: vec![
                json!({"type": "thinking", "thinking": "", "signature": "a"}),
                json!({"type": "text", "text": "Partial"}),
                json!({"type": "tool_use", "id": "x", "name": "find", "input": {}}),
                json!({"type": "fallback", "from": {"model": "claude-sonnet-5-5"}, "to": {"model": "claude-sonnet-5"}}),
                json!({"type": "thinking", "thinking": "", "signature": "b"}),
                json!({"type": "text", "text": "Answer"}),
            ],
            ..Default::default()
        };
        let kinds: Vec<String> = a
            .content()
            .iter()
            .map(|b| b["type"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(kinds, ["text", "fallback", "thinking", "text"]);
    }

    #[test]
    fn prices_and_iterations() {
        let u = Usage {
            input_tokens: 1_000_000,
            output_tokens: 1_000_000,
            cache_write_tokens: 0,
            cache_read_tokens: 0,
        };
        assert!((cost_usd("claude-sonnet-5-5", &u) - 12.0).abs() < 1e-9);
        assert!((cost_usd("claude-opus-5-5", &u) - 24.0).abs() < 1e-9);
        // An unknown model is priced as the dearest.
        assert!((cost_usd("claude-something-new", &u) - 48.0).abs() < 1e-9);
        let a = Assembler {
            model: "claude-sonnet-5-5".into(),
            iterations: Some(json!([
                {"type": "message", "input_tokens": 1000, "output_tokens": 0},
                {"type": "fallback_message", "model": "claude-opus-5-5", "input_tokens": 1000, "output_tokens": 100}
            ])),
            ..Default::default()
        };
        let (u, cost) = a.cost("claude-sonnet-5-5");
        assert_eq!(u.input_tokens, 2000);
        assert!((cost - (1000.0 * 2.0 + 1000.0 * 4.0 + 100.0 * 20.0) / 1e6).abs() < 1e-12);
    }

    #[test]
    fn messages_merge_and_strip() {
        let h = vec![
            ("user".to_string(), json!([{"type": "text", "text": "hi"}])),
            (
                "assistant".to_string(),
                json!([{"type": "thinking", "thinking": "", "signature": "s"}, {"type": "tool_use", "id": "a", "name": "status", "input": {}}]),
            ),
            (
                "user".to_string(),
                json!([{"type": "tool_result", "tool_use_id": "a", "content": "{}"}]),
            ),
            (
                "user".to_string(),
                json!([{"type": "text", "text": "and?"}]),
            ),
        ];
        let m = request_messages(&h, false);
        assert_eq!(m.len(), 3);
        assert_eq!(m[2]["content"].as_array().unwrap().len(), 2);
        assert_eq!(m[2]["content"][0]["type"], "tool_result");
        let s = request_messages(&h, true);
        assert_eq!(s[1]["content"].as_array().unwrap().len(), 1);
        // Every call answered: nothing to add.
        assert!(interrupted_results(&h).is_none());
        assert!(interrupted_results(&h[..1]).is_none());
        assert_eq!(interrupted_results(&h[..2]).unwrap()[0]["tool_use_id"], "a");
    }

    /// Review 20261208-114631 (F3): a call whose result was stored before
    /// the turn was cut off keeps it; only the unfinished one is marked.
    #[test]
    fn only_unfinished_calls_are_marked_interrupted() {
        let h = vec![
            ("user".to_string(), json!([{"type": "text", "text": "go"}])),
            (
                "assistant".to_string(),
                json!([{"type": "tool_use", "id": "a", "name": "run", "input": {}},
                       {"type": "tool_use", "id": "b", "name": "find", "input": {}}]),
            ),
            (
                "user".to_string(),
                json!([{"type": "tool_result", "tool_use_id": "a", "content": "{}"}]),
            ),
        ];
        let r = interrupted_results(&h).unwrap();
        let r = r.as_array().unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0]["tool_use_id"], "b");
        assert_eq!(r[0]["is_error"], true);
        assert_eq!(r[0]["content"], INTERRUPTED);
    }

    /// Review 20261208-114631 (F8): calls streamed but left out of the
    /// final message are the dropped ones.
    #[test]
    fn dropped_calls_are_the_streamed_ones_not_kept() {
        let streamed = vec![
            ("x".to_string(), "find".to_string()),
            ("y".to_string(), "status".to_string()),
        ];
        let content = vec![json!({"type": "tool_use", "id": "y", "name": "status", "input": {}})];
        let d = dropped_calls(&streamed, &content);
        assert_eq!(d, vec![&("x".to_string(), "find".to_string())]);
        assert_eq!(dropped_calls(&streamed, &[]).len(), 2);
    }

    #[test]
    fn provenance_is_set_on_writes_only() {
        let m = with_provenance(
            "run",
            &json!({"action": "memo.submit", "args": {"memo": {"subject": "market", "session": "mine"}}}),
            "chat:7",
            "claude-sonnet-5-5",
        );
        assert_eq!(m["args"]["memo"]["session"], "chat:7");
        assert_eq!(m["args"]["memo"]["model"], "claude-sonnet-5-5");
        let p = with_provenance(
            "run",
            &json!({"action": "policy.propose", "args": {"template": "momentum"}}),
            "chat:7",
            "m",
        );
        assert_eq!(p["args"]["session"], "chat:7");
        let k = with_provenance(
            "run",
            &json!({"action": "agenda.claim", "args": {"id": 3}}),
            "chat:7",
            "m",
        );
        assert_eq!(k["args"], json!({"id": 3}));
        let f = with_provenance("find", &json!({"kind": "memos"}), "chat:7", "m");
        assert_eq!(f, json!({"kind": "memos"}));
    }

    #[test]
    fn tools_are_the_four_verbs_in_api_shape() {
        let t = tools();
        let names: Vec<&str> = t.iter().map(|x| x["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["status", "find", "describe", "run"]);
        for x in &t {
            assert_eq!(x["input_schema"]["type"], "object");
            assert_eq!(x["eager_input_streaming"], true);
            assert!(x.get("inputSchema").is_none());
        }
        assert!(system_prompt(Scope::Read).contains("read: look things up only"));
        assert_eq!(system_prompt(Scope::Memo), system_prompt(Scope::Memo));
    }

    #[test]
    fn config_never_shows_the_key() {
        let c = ChatConfig::new(Some("sk-secret-value"), "http://x/");
        assert!(!format!("{c:?}").contains("secret"));
        assert!(c.configured());
        assert!(!ChatConfig::new(Some("  "), "http://x").configured());
        assert_eq!(c.base_url, "http://x");
    }

    #[test]
    fn long_results_are_cut_with_a_note() {
        let s = "x".repeat(TOOL_RESULT_MAX_CHARS + 10);
        let t = truncate(s);
        assert!(t.contains("[cut: the result was"));
        assert_eq!(truncate("short".into()), "short");
    }
}
