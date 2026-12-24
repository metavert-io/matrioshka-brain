//! MCP over streamable HTTP at `/mcp`: JSON-RPC 2.0 requests POSTed, one
//! JSON response each (no server-initiated streams). Four tools over the
//! agent interface: find, describe, run, status. Auth is the same bearer
//! token as the API (`Authorization: Bearer mba_…`, or none to read).
//!
//! Add it to Claude Code:
//! `claude mcp add --transport http matrioshka http://127.0.0.1:4361/mcp --header "Authorization: Bearer $MB_AGENT_TOKEN"`

use serde_json::{Value, json};

use crate::agent::{ACTIONS, Actor, KINDS};
use crate::{Service, ServiceError};

/// Protocol versions this server speaks, newest first.
pub const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub const INSTRUCTIONS: &str = "Matrioshka-brain: a two-speed trading brain for Solana long-tail tokens (PAPER trading only). \
The brain discovers and screens pools, keeps an agenda of what deserves a look, stores evidence for every number, and runs paper policies in a fast engine. \
You do the slow thinking: start with `status`, then `find` kind=agenda; `describe` an item and its pool; `run` agenda.claim before working on it. \
Write findings with `run` memo.submit: every number must cite stored evidence (describe evidence shows what a hash holds; cite {evidence, index, path}). \
Propose a policy with `run` policy.propose (template + pool); the brain adds expiry and invalidations, checks the owner's mandate, replays it and loads it on paper if it passes. \
Trained models: `run` model.staged lists the models the owner staged for import, and `run` model.import {\"staged\": hash} imports one (no shell needed; with a shell you can send the artifact's files instead); imports are checked against the feature registry and the model's test vectors. `run` model.enter proposes a paper policy for a pool that enters on the model's score; `find` models and tournament show where each stands; the owner retires. \
Proof of foresight: the brain commits its records (journal, policy versions, models, memos, proposals) to Solana in batches; `find` anchors lists them and `describe` proof <record> gives a record's proof, to cite when you claim something was decided or written before an outcome. \
Four consequential actions wait for the owner's approval: model.promote, calibrate.live (the only way real money trades), kill.off and mandate.change. Asking returns status awaiting_approval with an approval id; nothing happens until the owner approves, and the brain checks the request again then. Follow yours with `run` approval.status. \
Everything you write records your key's name, and your session and model if you give them, so later sessions can build on it.";

pub(crate) fn tools() -> Value {
    let kinds = KINDS
        .iter()
        .map(|(k, d)| format!("- {k}: {d}"))
        .collect::<Vec<_>>()
        .join("\n");
    let actions = ACTIONS
        .iter()
        .map(|a| format!("- {} ({}): {}", a.name, a.scope.as_str(), a.about))
        .collect::<Vec<_>>()
        .join("\n");
    json!([
        {
            "name": "status",
            "description": "The brain at a glance: feeds, engine, CoinGecko budget, agenda counts, generated policies against the mandate, memo usage, and your own scope. Free; call it first.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": {"readOnlyHint": true}
        },
        {
            "name": "find",
            "description": format!("List objects of a kind (stored data; free). Kinds:\n{kinds}\nReturns {{kind, items}}."),
            "inputSchema": {"type": "object", "properties": {
                "kind": {"type": "string", "enum": KINDS.iter().map(|k| k.0).collect::<Vec<_>>()},
                "q": {"type": "string", "description": "Search text (pools: address, mint, name or symbol; proposals: policy name; attention: pool)"},
                "subject": {"type": "string", "description": "claims, memos: pool:<address>, token:<mint> or market"},
                "state": {"type": "string", "description": "agenda: open (default), done, dismissed, expired or all"},
                "stage": {"type": "string", "description": "models: candidate, trial, promoted or retired"},
                "as_of": {"type": "string", "description": "claims: what was known at this RFC 3339 time"},
                "author": {"type": "string"}, "key": {"type": "string"},
                "pass": {"type": "boolean"}, "grounded": {"type": "boolean"},
                "hours": {"type": "integer"}, "limit": {"type": "integer"},
                "days": {"type": "integer", "description": "narratives: the window, 1 to 28 days"},
                "by": {"type": "string", "enum": ["people", "volume", "pool_sol", "graduations"], "description": "narratives: what to rank by"}
            }, "required": ["kind"]},
            "annotations": {"readOnlyHint": true}
        },
        {
            "name": "describe",
            "description": "One object with its evidence and links (free). Kinds: pool (id = address: screen, claims, memos, holders, attention, proposals), screen, memo, claim, agenda, proposal, policy (by name: its proposal, memo, screen and paper journal), template, model (id = hash or a unique 8+ character prefix: manifest, provenance, stage history, its policies, whether the artifact verifies), proof (id = a record: a journal seq like 1234, policy:<hash>, model:<hash>, memo:<id> or proposal:<id>; its inclusion proof in a batch anchored on Solana, state landed|pending|failed|not_batched|not_found, the transaction's slot and time as the brain recorded them (checked against the chain by mb verify) and Explorer link, whether the database still matches what was committed, and what the record is: for a policy version its first intent, so you can show it was committed before it traded), action (its argument schema), evidence (id = hash; index and path narrow a large response).",
            "inputSchema": {"type": "object", "properties": {
                "kind": {"type": "string", "enum": ["pool", "screen", "memo", "claim", "agenda", "proposal", "policy", "template", "model", "proof", "action", "evidence"]},
                "id": {"type": "string"},
                "index": {"type": "integer"}, "path": {"type": "string"}
            }, "required": ["kind", "id"]},
            "annotations": {"readOnlyHint": true}
        },
        {
            "name": "run",
            "description": format!("Run a named action with arguments (describe kind=action id=<name> for its schema). Scope in brackets: read < memo < propose < owner.\n{actions}"),
            "inputSchema": {"type": "object", "properties": {
                "action": {"type": "string", "enum": ACTIONS.iter().map(|a| a.name).collect::<Vec<_>>()},
                "args": {"type": "object"}
            }, "required": ["action"]}
        }
    ])
}

fn rpc_error(id: &Value, code: i64, msg: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": msg}})
}

pub(crate) fn error_text(e: ServiceError) -> String {
    match e {
        ServiceError::Forbidden => "owner token required".into(),
        ServiceError::Unauthorized => "a token is required".into(),
        ServiceError::Internal(e) => {
            tracing::error!(error = %e, "mcp tool failed");
            "internal error".into()
        }
        ServiceError::NotFound(m)
        | ServiceError::BadRequest(m)
        | ServiceError::OverBudget(m)
        | ServiceError::BadToken(m)
        | ServiceError::Scope(m)
        | ServiceError::Conflict(m) => m,
    }
}

/// Runs one tool call.
pub async fn call(
    svc: &Service,
    actor: &Actor,
    name: &str,
    args: &Value,
) -> Result<Value, ServiceError> {
    let s = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("");
    match name {
        "status" => svc.agent_status(actor).await,
        "find" => svc.find(actor, s("kind"), args).await,
        "describe" => svc.describe(actor, s("kind"), s("id"), args).await,
        "run" => {
            let a = args.get("args").cloned().unwrap_or(json!({}));
            svc.run(actor, s("action"), &a).await
        }
        crate::community::ownership::mcp::NAME => {
            crate::community::ownership::mcp::call(svc, actor, args).await
        }
        crate::community::breadth::mcp::NAME => {
            crate::community::breadth::mcp::call(svc, actor, args).await
        }
        crate::community::forensics::mcp::NAME => {
            crate::community::forensics::mcp::call(svc, actor, args).await
        }
        _ => Err(ServiceError::BadRequest(format!("unknown tool {name}"))),
    }
}

/// Handles one JSON-RPC message. `None` for notifications (no reply).
pub async fn handle(svc: &Service, actor: &Actor, msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let Some(id) = id else {
        return None; // a notification (initialized, cancelled, …)
    };
    if msg.get("jsonrpc") != Some(&json!("2.0")) {
        return Some(rpc_error(&id, -32600, "jsonrpc must be \"2.0\""));
    }
    let params = msg.get("params").cloned().unwrap_or(json!({}));
    let result = match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or("");
            let v = VERSIONS
                .iter()
                .find(|v| **v == asked)
                .unwrap_or(&VERSIONS[0]);
            json!({
                "protocolVersion": v,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "matrioshka-brain", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            })
        }
        "ping" => json!({}),
        "tools/list" => {
            json!({"tools": crate::community::forensics::mcp::with(svc, crate::community::breadth::mcp::with(svc, crate::community::ownership::mcp::with(svc, tools())))})
        }
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call(svc, actor, name, &args).await {
                Ok(v) => json!({
                    "content": [{"type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default()}],
                    "structuredContent": v,
                    "isError": false,
                }),
                Err(e) => json!({
                    "content": [{"type": "text", "text": error_text(e)}],
                    "isError": true,
                }),
            }
        }
        "resources/list" => json!({"resources": []}),
        "prompts/list" => json!({"prompts": []}),
        _ => {
            return Some(rpc_error(
                &id,
                -32601,
                &format!("method not found: {method}"),
            ));
        }
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tool_list_is_four_tools_with_object_schemas() {
        let t = tools();
        let names: Vec<&str> = t
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["status", "find", "describe", "run"]);
        for x in t.as_array().unwrap() {
            assert_eq!(x["inputSchema"]["type"], "object");
            assert!(x["description"].as_str().unwrap().len() > 40);
        }
        // Every action is named in run's description and enum.
        let run = &t[3];
        for a in ACTIONS {
            assert!(run["description"].as_str().unwrap().contains(a.name));
        }
        assert_eq!(
            run["inputSchema"]["properties"]["action"]["enum"]
                .as_array()
                .unwrap()
                .len(),
            ACTIONS.len()
        );
    }

    #[test]
    fn error_text_never_leaks_internal_errors() {
        assert_eq!(
            error_text(ServiceError::Internal(anyhow::anyhow!("password=hunter2"))),
            "internal error"
        );
        assert_eq!(
            error_text(ServiceError::Scope("needs propose".into())),
            "needs propose"
        );
    }
}
