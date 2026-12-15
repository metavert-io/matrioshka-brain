//! `mb chat` (owner): talk to the brain's built-in chat. The reply streams
//! as it is written, each tool call and its result on a line of its own;
//! `--json` prints every event as one JSON line. `mb chat list` and
//! `mb chat show <id>` read conversations back.

use std::io::Write;
use std::time::Duration;

use anyhow::{Context, bail};
use clap::{Args, Subcommand};
use serde_json::{Value, json};

use crate::{Api, print};

#[derive(Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct ChatArgs {
    #[command(subcommand)]
    pub cmd: Option<ChatCmd>,
    /// What to say.
    pub message: Option<String>,
    /// Go on with this conversation (default: start a new one).
    #[arg(long)]
    pub conversation: Option<i64>,
    /// What the model's tools may do in a new conversation: read (default),
    /// memo or propose.
    #[arg(long, value_parser = ["read", "memo", "propose"])]
    pub scope: Option<String>,
}

#[derive(Subcommand)]
pub enum ChatCmd {
    /// Conversations, newest first, and today's spend against the cap.
    List,
    /// One conversation with its tool calls and what it cost.
    Show { id: i64 },
}

pub async fn chat(api: &Api, json: bool, a: ChatArgs) -> anyhow::Result<()> {
    match a.cmd {
        Some(ChatCmd::List) => {
            let v = api.get("/chat").await?;
            print(json, &v, print_list);
            Ok(())
        }
        Some(ChatCmd::Show { id }) => {
            let v = api.get(&format!("/chat/conversations/{id}")).await?;
            print(json, &v, print_show);
            Ok(())
        }
        None => {
            let Some(message) = a.message else {
                bail!("say something (mb chat \"…\"), or use mb chat list");
            };
            if a.conversation.is_some() && a.scope.is_some() {
                bail!(
                    "the scope is set when a conversation starts; leave out --scope with --conversation"
                );
            }
            let id = match a.conversation {
                Some(id) => id,
                None => {
                    let v = api
                        .post(
                            "/chat/conversations",
                            json!({"scope": a.scope.as_deref().unwrap_or("read")}),
                        )
                        .await?;
                    v["conversation"]["id"]
                        .as_i64()
                        .context("no conversation id")?
                }
            };
            send(api, json, id, &message).await
        }
    }
}

/// A short account of a tool result.
pub fn summarize(ok: bool, content: &str) -> String {
    let cut = |s: &str| -> String {
        let s = s.lines().next().unwrap_or("");
        if s.chars().count() > 160 {
            format!("{}…", s.chars().take(160).collect::<String>())
        } else {
            s.to_string()
        }
    };
    if !ok {
        return cut(content);
    }
    match serde_json::from_str::<Value>(content) {
        Ok(Value::Object(o)) => {
            if let Some(items) = o.get("items").and_then(|v| v.as_array()) {
                let kind = o.get("kind").and_then(|v| v.as_str()).unwrap_or("items");
                return format!("{} {kind}", items.len());
            }
            if o.get("status").and_then(|v| v.as_str()) == Some("awaiting_approval") {
                return "waiting for the owner's approval".into();
            }
            let keys: Vec<&str> = o.keys().take(5).map(String::as_str).collect();
            if keys.is_empty() {
                "ok".into()
            } else {
                keys.join(", ")
            }
        }
        Ok(_) => "ok".into(),
        Err(_) => cut(content),
    }
}

/// Server-Sent Events from chunks: `(event, data)` pairs.
#[derive(Default)]
pub struct Sse {
    buf: Vec<u8>,
    event: String,
    data: String,
}

impl Sse {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<(String, String)> {
        self.buf.extend_from_slice(chunk);
        let mut out = vec![];
        while let Some(n) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=n).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                if !self.data.is_empty() {
                    out.push((
                        std::mem::take(&mut self.event),
                        std::mem::take(&mut self.data),
                    ));
                }
            } else if let Some(v) = line.strip_prefix("event:") {
                self.event = v.trim_start().to_string();
            } else if let Some(v) = line.strip_prefix("data:") {
                if !self.data.is_empty() {
                    self.data.push('\n');
                }
                self.data.push_str(v.strip_prefix(' ').unwrap_or(v));
            }
        }
        out
    }
}

async fn send(api: &Api, json: bool, id: i64, message: &str) -> anyhow::Result<()> {
    // A turn can take minutes: no overall timeout, only for connecting.
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .build()?;
    let mut req = http
        .post(format!("{}/api/chat/conversations/{id}/messages", api.base))
        .json(&json!({"text": message}));
    if let Some(t) = &api.token {
        req = req.bearer_auth(t);
    }
    let mut r = req
        .send()
        .await
        .with_context(|| format!("is the brain running at {}?", api.base))?;
    if !r.status().is_success() {
        let status = r.status();
        let v: Value = r.json().await.unwrap_or(Value::Null);
        bail!(
            "{status}: {}",
            v["error"].as_str().unwrap_or("request failed")
        );
    }
    let mut sse = Sse::default();
    let mut turn = Turn::new(json);
    let (out, err) = (&mut std::io::stdout(), &mut std::io::stderr());
    loop {
        let chunk = match r.chunk().await {
            Ok(Some(c)) => c,
            Ok(None) => break,
            Err(e) => {
                turn.finish_line(out);
                return Err(anyhow::Error::new(e).context("the stream dropped"));
            }
        };
        for (_, data) in sse.push(&chunk) {
            turn.event(&data, out, err);
        }
    }
    turn.end(out)
}

/// One streamed reply as `mb chat` prints it: text as it is written,
/// tool calls and results on lines of their own, usage on stderr.
struct Turn {
    json: bool,
    mid_line: bool,
    failed: Option<String>,
    done: bool,
}

impl Turn {
    fn new(json: bool) -> Self {
        Turn {
            json,
            mid_line: false,
            failed: None,
            done: false,
        }
    }

    fn finish_line(&mut self, out: &mut dyn Write) {
        if self.mid_line {
            let _ = writeln!(out);
            self.mid_line = false;
        }
    }

    /// One event's data (JSON); anything else is skipped.
    fn event(&mut self, data: &str, out: &mut dyn Write, err: &mut dyn Write) {
        let Ok(e) = serde_json::from_str::<Value>(data) else {
            return;
        };
        let kind = e["type"].as_str().unwrap_or("");
        match kind {
            "done" => self.done = true,
            "error" => {
                self.failed = Some(
                    e["message"]
                        .as_str()
                        .unwrap_or("the chat failed")
                        .to_string(),
                )
            }
            _ => {}
        }
        if self.json {
            let _ = writeln!(out, "{e}");
            return;
        }
        match kind {
            "start" => {
                let _ = writeln!(
                    err,
                    "conversation {} · scope {} · {}",
                    e["conversation"],
                    e["scope"].as_str().unwrap_or("?"),
                    e["model"].as_str().unwrap_or("?")
                );
            }
            "text" => {
                let t = e["text"].as_str().unwrap_or("");
                let _ = write!(out, "{t}");
                if !t.is_empty() {
                    self.mid_line = !t.ends_with('\n');
                }
                let _ = out.flush();
            }
            "tool_use" => {
                self.finish_line(out);
                let args = e["input"].to_string();
                let args = if args.chars().count() > 140 {
                    format!("{}…", args.chars().take(140).collect::<String>())
                } else {
                    args
                };
                let _ = writeln!(out, "  → {} {args}", e["name"].as_str().unwrap_or("?"));
            }
            "tool_result" => {
                self.finish_line(out);
                let ok = e["ok"] == true;
                let _ = writeln!(
                    out,
                    "  {} {}",
                    if ok { "←" } else { "✗" },
                    summarize(ok, e["content"].as_str().unwrap_or(""))
                );
            }
            "done" => {
                self.finish_line(out);
                let u = &e["usage"];
                let s = &e["spend"];
                let note = match e["stop_reason"].as_str() {
                    Some("tool_limit") => " · stopped at the tool-call limit",
                    Some("call_limit") => " · stopped at the model-call limit",
                    Some("max_tokens") => " · cut off at the length limit",
                    _ => "",
                };
                let _ = writeln!(
                    err,
                    "({} model calls, {} tool calls, ${:.4}; today ${:.2} of ${:.2}{note})",
                    u["calls"],
                    u["tool_calls"],
                    u["cost_usd"].as_f64().unwrap_or(0.0),
                    s["today_usd"].as_f64().unwrap_or(0.0),
                    s["cap_usd"].as_f64().unwrap_or(0.0)
                );
            }
            "error" => self.finish_line(out),
            _ => {}
        }
    }

    /// The stream ended: an error event, or no `done` (the brain closed the
    /// reply part way), is an error.
    fn end(mut self, out: &mut dyn Write) -> anyhow::Result<()> {
        self.finish_line(out);
        if let Some(m) = self.failed {
            bail!("{m}");
        }
        if !self.done {
            bail!("the brain closed the reply before it finished");
        }
        Ok(())
    }
}

fn print_list(v: &Value) {
    let s = &v["spend"];
    println!(
        "CHAT · {} · today ${:.2} of ${:.2}{}",
        v["model"].as_str().unwrap_or("?"),
        s["today_usd"].as_f64().unwrap_or(0.0),
        s["cap_usd"].as_f64().unwrap_or(0.0),
        if v["configured"] == true {
            ""
        } else {
            " · not set up (no ANTHROPIC_API_KEY)"
        }
    );
    let rows = v["conversations"].as_array().cloned().unwrap_or_default();
    if rows.is_empty() {
        println!("  no conversations yet");
    }
    for c in rows {
        println!(
            "  {:>5}  {:<8} ${:>7.4}  {}",
            c["id"],
            c["scope"].as_str().unwrap_or(""),
            c["cost_usd"].as_f64().unwrap_or(0.0),
            c["title"]
                .as_str()
                .filter(|t| !t.is_empty())
                .unwrap_or("(untitled)")
        );
    }
}

fn print_show(v: &Value) {
    let c = &v["conversation"];
    println!(
        "CONVERSATION {} · {} · scope {} · ${:.4}",
        c["id"],
        c["model"].as_str().unwrap_or("?"),
        c["scope"].as_str().unwrap_or("?"),
        c["cost_usd"].as_f64().unwrap_or(0.0)
    );
    let mut names = std::collections::HashMap::new();
    for m in v["messages"].as_array().into_iter().flatten() {
        let you = m["role"] == "user";
        for b in m["content"].as_array().into_iter().flatten() {
            match b["type"].as_str().unwrap_or("") {
                "text" => println!(
                    "{} {}",
                    if you { "you:" } else { "brain:" },
                    b["text"].as_str().unwrap_or("")
                ),
                "tool_use" => {
                    names.insert(
                        b["id"].as_str().unwrap_or("").to_string(),
                        b["name"].as_str().unwrap_or("").to_string(),
                    );
                    println!("  → {} {}", b["name"].as_str().unwrap_or("?"), b["input"]);
                }
                "tool_result" => {
                    let ok = b["is_error"] != true;
                    println!(
                        "  {} {}",
                        if ok { "←" } else { "✗" },
                        summarize(ok, b["content"].as_str().unwrap_or(""))
                    );
                }
                _ => {}
            }
        }
    }
    let l = &v["links"];
    let n = |k: &str| l[k].as_array().map(|a| a.len()).unwrap_or(0);
    println!(
        "wrote: {} memos, {} claims, {} proposals; agenda items: {}",
        n("memos"),
        n("claims"),
        n("proposals"),
        n("agenda")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summaries_are_short_and_plain() {
        assert_eq!(
            summarize(true, r#"{"kind":"agenda","items":[1,2,3]}"#),
            "3 agenda"
        );
        assert_eq!(
            summarize(false, "find needs the memo scope; this caller has read"),
            "find needs the memo scope; this caller has read"
        );
        assert_eq!(
            summarize(true, r#"{"status":"awaiting_approval","approval":4}"#),
            "waiting for the owner's approval"
        );
        assert_eq!(
            summarize(true, r#"{"claimed":true,"item":{}}"#),
            "claimed, item"
        );
        assert!(summarize(false, &"x".repeat(400)).ends_with('…'));
    }

    fn play(json: bool, events: &[Value]) -> (anyhow::Result<()>, String, String) {
        let mut t = Turn::new(json);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        for e in events {
            t.event(&e.to_string(), &mut out, &mut err);
        }
        let r = t.end(&mut out);
        (
            r,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    /// Review 20261208-114631 (F16): a stream that ends without `done` or
    /// `error` is a failure (non-zero exit), with the line finished.
    #[test]
    fn a_reply_closed_before_done_is_an_error() {
        let start = json!({"type": "start", "conversation": 3, "scope": "read", "model": "m"});
        let text = json!({"type": "text", "text": "Half an ans"});
        for json in [false, true] {
            let (r, out, _) = play(json, &[start.clone(), text.clone()]);
            let e = r.unwrap_err().to_string();
            assert_eq!(e, "the brain closed the reply before it finished");
            assert!(out.ends_with('\n'), "{out:?}");
        }
        // With done it succeeds; an error event fails with its message.
        let done = json!({"type": "done", "stop_reason": "end_turn",
            "usage": {"calls": 1, "tool_calls": 0, "cost_usd": 0.01},
            "spend": {"today_usd": 0.5, "cap_usd": 5.0}});
        let (r, out, err) = play(false, &[start.clone(), text.clone(), done]);
        r.unwrap();
        assert_eq!(out, "Half an ans\n");
        assert!(err.contains("1 model calls"), "{err}");
        let fail = json!({"type": "error", "message": "The model is overloaded"});
        let (r, _, _) = play(false, &[start, fail]);
        assert_eq!(r.unwrap_err().to_string(), "The model is overloaded");
    }

    #[test]
    fn sse_splits_events_across_chunks() {
        let mut s = Sse::default();
        let mut got = s.push(b"event: text\ndata: {\"type\":\"te");
        got.extend(
            s.push(b"xt\",\"text\":\"hi\"}\n\n: keep-alive\n\nevent: done\r\ndata: {}\r\n\r\n"),
        );
        assert_eq!(
            got,
            vec![
                (
                    "text".to_string(),
                    "{\"type\":\"text\",\"text\":\"hi\"}".to_string()
                ),
                ("done".to_string(), "{}".to_string()),
            ]
        );
    }
}
