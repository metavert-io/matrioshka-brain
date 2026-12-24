//! The agent interface: four verbs over the brain's memory and actions,
//! shared by MCP (`/mcp`), the HTTP API (`/api/agent/*`) and the CLI.
//!
//! - `find`: list objects of a kind (pools, candidates, the agenda, claims,
//!   memos, policies, proposals, templates, models, tournament, actions,
//!   evidence, attention, anchors).
//! - `describe`: one object with its evidence and links.
//! - `run`: a named action from [`ACTIONS`] with JSON arguments.
//! - `status`: both systems, the agenda, the mandate, memo usage.
//!
//! Who may do what: anyone may read (the web app is public); an agent key
//! carries one scope, `read`, `memo` (also claims the agenda, writes memos
//! and claims) or `propose` (also proposes and suspends generated policies,
//! imports models and enters them in the paper tournament, and asks for
//! the four consequential actions in [`crate::approvals::GATED`], which
//! wait for the owner's approval); the owner token can do everything,
//! including keys, settings, retiring models and deciding approvals. A key
//! never acts on the kill switch, hand-loaded policies or the mandate
//! itself: it can only ask.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use mb_store::mind as m;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::grounding::{self, MemoIn};
use crate::propose::{self, Mandate, ProposeIn};
use crate::{Caller, Result, Service, ServiceError, settings};

/// What a caller may do, in increasing order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Read,
    Memo,
    Propose,
    Owner,
}

impl Scope {
    pub fn parse(s: &str) -> Option<Scope> {
        match s {
            "read" => Some(Scope::Read),
            "memo" => Some(Scope::Memo),
            "propose" => Some(Scope::Propose),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Read => "read",
            Scope::Memo => "memo",
            Scope::Propose => "propose",
            Scope::Owner => "owner",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Actor {
    Owner,
    Agent { name: String, scope: Scope },
    Public,
}

impl Actor {
    pub fn scope(&self) -> Scope {
        match self {
            Actor::Owner => Scope::Owner,
            Actor::Agent { scope, .. } => *scope,
            Actor::Public => Scope::Read,
        }
    }
    /// How records name the author: `owner`, `agent:<name>` or `public`.
    pub fn who(&self) -> String {
        match self {
            Actor::Owner => "owner".into(),
            Actor::Agent { name, .. } => format!("agent:{name}"),
            Actor::Public => "public".into(),
        }
    }
    pub(crate) fn need(&self, s: Scope, what: &str) -> Result<()> {
        if self.scope() >= s {
            Ok(())
        } else {
            Err(ServiceError::Scope(format!(
                "{what} needs the {} scope; this caller has {}",
                s.as_str(),
                self.scope().as_str()
            )))
        }
    }
}

/// Agent tokens look like `mba_<base58 of 32 random bytes>`; only their
/// blake3 hash is stored.
pub fn new_agent_token() -> String {
    let bytes: [u8; 32] = rand::random();
    format!("mba_{}", bs58::encode(bytes).into_string())
}

pub fn token_hash(t: &str) -> [u8; 32] {
    *blake3::hash(t.as_bytes()).as_bytes()
}

/// One action `run` can perform.
pub struct Action {
    pub name: &'static str,
    pub scope: Scope,
    pub about: &'static str,
    /// The arguments, as a JSON Schema object.
    pub args: fn() -> Value,
}

fn obj(props: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": props, "required": required})
}

fn memo_schema() -> Value {
    json!({
        "type": "object",
        "description": "A memo: titled sections of statements. Every number in a statement must be found in what it cites, at the precision shown (or computed from cited values with a calc cite: it must use every input, and the result must come from the inputs, not from constants in the formula). No numbers in the title or headings.",
        "properties": {
            "subject": {"type": "string", "description": "pool:<address>, token:<mint> or market"},
            "title": {"type": "string"},
            "sections": {"type": "array", "items": {"type": "object", "properties": {
                "heading": {"type": "string"},
                "statements": {"type": "array", "items": {"type": "object", "properties": {
                    "text": {"type": "string"},
                    "cites": {"type": "array", "items": {"type": "object", "description":
                        "{\"evidence\": <hash>, \"index\"?: n, \"path\"?: \"/json/pointer\"} | {\"claim\": id} | {\"screen\": id, \"fact\": name} | {\"calc\": \"a / b * 100\", \"inputs\": {\"a\": <cite>, \"b\": <cite>}}"}}
                }, "required": ["text"]}}
            }, "required": ["heading", "statements"]}},
            "agenda_id": {"type": "integer", "description": "The agenda item this memo completes (you must hold its lease or it must be unclaimed)"},
            "supersedes": {"type": "integer", "description": "The memo this one replaces"},
            "session": {"type": "string", "description": "Your session id, for the record"},
            "model": {"type": "string", "description": "The model writing it, for the record"}
        },
        "required": ["subject", "title", "sections"]
    })
}

fn propose_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "template": {"type": "string", "description": "A template name (find templates)"},
            "pool": {"type": "string", "description": "The pool address to trade"},
            "overrides": {"type": "object", "description": "Changes to the template: entry, description, latency_budget_ms, and fields of exit, size, limits, invalidations"},
            "expiry_h": {"type": "number", "description": "Lifetime in hours (the mandate's default when left out)"},
            "memo_id": {"type": "integer", "description": "The grounded memo behind it"},
            "agenda_id": {"type": "integer", "description": "The agenda item it completes"},
            "session": {"type": "string"}, "model": {"type": "string"},
            "dry_run": {"type": "boolean", "description": "Check and replay only"},
            "search_candidate": {"type": "string", "description": "Enter a rule-search candidate in the paper tournament: its 8-hex id from `mb search` (its numbers go in overrides; it trades at the template's size and takes one of the tournament's places)"}
        },
        "required": ["template", "pool"]
    })
}

pub const ACTIONS: &[Action] = &[
    Action {
        name: "agenda.claim",
        scope: Scope::Memo,
        about: "Take the lease on an open agenda item so no other agent works on it (renews your own lease). Free.",
        args: || obj(json!({"id": {"type": "integer"}}), &["id"]),
    },
    Action {
        name: "agenda.dismiss",
        scope: Scope::Memo,
        about: "Close an agenda item without work, with the reason (recorded). Free.",
        args: || {
            obj(
                json!({"id": {"type": "integer"}, "reason": {"type": "string"}}),
                &["id", "reason"],
            )
        },
    },
    Action {
        name: "agenda.complete",
        scope: Scope::Memo,
        about: "Close an agenda item as done with an outcome. memo.submit and policy.propose do this for you when given agenda_id.",
        args: || {
            obj(
                json!({"id": {"type": "integer"}, "outcome": {"type": "object"}}),
                &["id"],
            )
        },
    },
    Action {
        name: "memo.check",
        scope: Scope::Read,
        about: "Check a memo's grounding without storing it. Returns every failure (statement, number, why). Free.",
        args: || obj(json!({"memo": memo_schema()}), &["memo"]),
    },
    Action {
        name: "memo.submit",
        scope: Scope::Memo,
        about: "Check and store a memo. Stored only when every number is grounded; otherwise returns the failures to fix and resubmit. Completes agenda_id when given.",
        args: || obj(json!({"memo": memo_schema()}), &["memo"]),
    },
    Action {
        name: "claim.add",
        scope: Scope::Memo,
        about: "Record a reported or inferred claim about a subject (a value with evidence refs, validity and confidence). Supersedes your earlier claim with the same subject and key.",
        args: || {
            obj(
                json!({
                    "subject": {"type": "string"}, "key": {"type": "string"},
                    "kind": {"type": "string", "enum": ["reported", "inferred"]},
                    "value": {}, "confidence": {"type": "number"},
                    "valid_to": {"type": "string", "description": "RFC 3339; open-ended when left out"},
                    "evidence": {"type": "array", "description": "Non-empty: {\"evidence\": hash} | {\"claim\": id} | {\"screen\": id} | {\"memo\": id}"},
                    "session": {"type": "string"}, "model": {"type": "string"}
                }),
                &["subject", "key", "kind", "value", "evidence"],
            )
        },
    },
    Action {
        name: "screen.request",
        scope: Scope::Memo,
        about: "Queue a known pool for the next screening pass (about 2 minutes; spends a few CoinGecko credits). Then describe the pool for its screen.",
        args: || obj(json!({"pool": {"type": "string"}}), &["pool"]),
    },
    Action {
        name: "sim.run",
        scope: Scope::Memo,
        about: "Build a policy from a template for a pool, check it against the mandate and replay it on recorded data (the mandate's sim_hours). Nothing is stored or loaded. Takes seconds.",
        args: propose_schema,
    },
    Action {
        name: "policy.propose",
        scope: Scope::Propose,
        about: "Propose a paper policy from a template for one pool. The brain adds an expiry and the default invalidations, checks the mandate and the pool's screen, replays it, records the proposal, and loads it on paper if every check passes. This is the way to prepare a paper policy: there is no separate draft step, and a proposal that passes is trading on paper at once. Use dry_run to run the checks without loading.",
        args: propose_schema,
    },
    Action {
        name: "policy.suspend",
        scope: Scope::Propose,
        about: "Suspend an agent-proposed policy (not hand-loaded ones), with the reason.",
        args: || {
            obj(
                json!({"name": {"type": "string"}, "reason": {"type": "string"}}),
                &["name", "reason"],
            )
        },
    },
    Action {
        name: "model.import",
        scope: Scope::Propose,
        about: "Import a trained model artifact (the trainer's OUT/model/ folder: manifest.toml, model.bin, test_vectors.json) into the model registry as a candidate. Two forms. Without a shell, use {\"staged\": \"<hash>\"}: model.staged lists the models the owner has staged for import (if yours isn't there, ask the owner to stage it with `mb model stage <folder>`); the brain reads the staged files again and refuses them if they changed since. With a shell, send the files themselves (their exact bytes, model.bin as base64; the hash is over the bytes). Either way the brain refuses the model unless it was trained against this brain's feature registry (the error names both hashes and what differs), every input is a registry feature, and every test vector passes through the Rust scorer (a failing row is named with its inputs). Importing the same files again changes nothing. Free.",
        args: || {
            let mut s = obj(
                json!({
                    "staged": {"type": "string", "description": "The hash of a model the owner staged (model.staged lists them; a unique prefix of 8+ characters works). Give this alone."},
                    "manifest_toml": {"type": "string", "description": "manifest.toml, verbatim"},
                    "model_bin_base64": {"type": "string", "description": "model.bin, base64 (left out for a rules model)"},
                    "test_vectors_json": {"type": "string", "description": "test_vectors.json, verbatim"}
                }),
                &[],
            );
            s["anyOf"] = json!([
                {"required": ["staged"]},
                {"required": ["manifest_toml", "test_vectors_json"]}
            ]);
            s
        },
    },
    Action {
        name: "model.staged",
        scope: Scope::Read,
        about: "The trained models the owner has staged for import, newest first: each one's hash, name, kind (gbdt, linear or rules), the feature registry it was trained against and whether that matches this brain's, when it was staged and when it expires (staged models are kept 7 days), its size, and whether it is already in the registry. Import one with model.import {\"staged\": \"<hash>\"}. Free.",
        args: || obj(json!({}), &[]),
    },
    Action {
        name: "model.enter",
        scope: Scope::Propose,
        about: "Enter a registered model in the paper tournament: propose a paper policy for one pool that enters when the model's score >= threshold (default: the θ the trainer chose) and exits, sizes and limits by a template (default: the template the model's labels came from). Every policy.propose check applies (mandate, screen, compile, replay), plus the model's stage (not retired) and room among the tournament's entrants. Accepted, the policy loads on paper and the model moves candidate → trial. The policy is named <template>-<pool>-<hash prefix>. dry_run checks only. Promotion and retirement are the owner's.",
        args: || {
            obj(
                json!({
                    "hash": {"type": "string", "description": "The model's hash, or a unique prefix of at least 8 characters (find models)"},
                    "pool": {"type": "string", "description": "The pool address to trade"},
                    "template": {"type": "string", "description": "Template for exits, size and limits (default: the model's own)"},
                    "threshold": {"type": "number", "description": "Enter when score >= this (default: the manifest's θ; 0 < θ < 1 for a probability)"},
                    "overrides": {"type": "object", "description": "As in policy.propose; an entry here is an extra gate ANDed with the score"},
                    "expiry_h": {"type": "number"}, "memo_id": {"type": "integer"},
                    "agenda_id": {"type": "integer"},
                    "session": {"type": "string"}, "model": {"type": "string", "description": "The LLM writing it, for the record"},
                    "dry_run": {"type": "boolean"}
                }),
                &["hash", "pool"],
            )
        },
    },
    Action {
        name: "series",
        scope: Scope::Read,
        about: "OHLCV bars (USD) for a pool: tf 1m, 5m or 1h, over the last `hours`. Free (stored data).",
        args: || {
            obj(
                json!({"pool": {"type": "string"}, "tf": {"type": "string"}, "hours": {"type": "number"}}),
                &["pool"],
            )
        },
    },
    Action {
        name: "venues",
        scope: Scope::Read,
        about: "The venue report: per CoinGecko DEX, how many tracked tokens would pass every screen there (all rules but canonical), with their 24 h volume and depth; each DEX's venue (exact, external or none); the credits the pool refresh spent; the latest SOL/USDC hop quotes (Jupiter, not modelled). Free (stored data).",
        args: || obj(json!({}), &[]),
    },
    Action {
        name: "holders",
        scope: Scope::Read,
        about: "The latest holder summary and top holders for a token mint, with evidence hashes. Free (stored data).",
        args: || obj(json!({"mint": {"type": "string"}}), &["mint"]),
    },
    Action {
        name: "settings.set",
        scope: Scope::Owner,
        about: "Owner only: change a setting or the mandate (validated; takes effect without a restart).",
        args: || {
            obj(
                json!({"key": {"type": "string"}, "value": {}}),
                &["key", "value"],
            )
        },
    },
    Action {
        name: "keys.create",
        scope: Scope::Owner,
        about: "Owner only: create (or re-key) a named agent key with a scope. The token is shown once.",
        args: || {
            obj(
                json!({"name": {"type": "string"}, "scope": {"type": "string", "enum": ["read", "memo", "propose"]}}),
                &["name", "scope"],
            )
        },
    },
    Action {
        name: "keys.list",
        scope: Scope::Owner,
        about: "Owner only: agent keys (names, scopes, last use; never tokens).",
        args: || obj(json!({}), &[]),
    },
    Action {
        name: "keys.revoke",
        scope: Scope::Owner,
        about: "Owner only: revoke an agent key.",
        args: || obj(json!({"name": {"type": "string"}}), &["name"]),
    },
    Action {
        name: "model.promote",
        scope: Scope::Propose,
        about: "Promote a model in trial, with the reason (journaled). Needs the owner's approval: an agent gets back status awaiting_approval and an approval id, and the model's stage is checked again when the owner approves.",
        args: || {
            obj(
                json!({"hash": {"type": "string"}, "reason": {"type": "string"}}),
                &["hash", "reason"],
            )
        },
    },
    Action {
        name: "calibrate.live",
        scope: Scope::Propose,
        about: "Ask to start the calibration trades: tiny real-money round trips on the given pools (instrument ids), each beside a paper twin, to measure execution. This is the only way a live policy loads. Needs the owner's approval: you get back status awaiting_approval and an approval id; when the owner approves, the calibration gates are checked again and nothing loads unless they pass.",
        args: || {
            obj(
                json!({
                    "pools": {"type": "array", "items": {"type": "integer"}, "description": "Instrument ids of the pools to trade"},
                    "trades": {"type": "integer", "description": "Round trips (default 40)"},
                    "size_sol": {"type": "number", "description": "SOL per trade, at most 0.1 (default 0.02)"},
                    "hours": {"type": "number", "description": "Hours to spread them over (default 24)"},
                    "reason": {"type": "string", "description": "Why, for the owner"}
                }),
                &["pools"],
            )
        },
    },
    Action {
        name: "kill.off",
        scope: Scope::Propose,
        about: "Ask to turn the kill switch off, so policies may enter trades again. Needs the owner's approval: you get back status awaiting_approval and an approval id.",
        args: || {
            obj(
                json!({"reason": {"type": "string", "description": "Why, for the owner"}}),
                &[],
            )
        },
    },
    Action {
        name: "mandate.change",
        scope: Scope::Propose,
        about: "Ask to change a mandate limit: a mandate.* or signer.* setting (key and value), or the on-chain mandate's limits (limits: {sol_per_window, window_hours, tokens: [{mint, amount, symbol}]}). Needs the owner's approval: you get back status awaiting_approval and an approval id. A setting is refused at approval if it changed meanwhile; an on-chain change also needs the owner's wallet to sign it.",
        args: || {
            obj(
                json!({
                    "key": {"type": "string", "description": "A mandate.* or signer.* setting (find the settings with status)"},
                    "value": {},
                    "limits": {"type": "object", "description": "The on-chain mandate's new limits (instead of key and value)"},
                    "reason": {"type": "string", "description": "Why, for the owner"}
                }),
                &[],
            )
        },
    },
    Action {
        name: "approval.status",
        scope: Scope::Read,
        about: "Your requests for the owner's approval and what came of each: pending, approved (with what happened), declined (with the owner's reason), expired, or failed (a check refused it when the owner approved). Give id for one. Free.",
        args: || obj(json!({"id": {"type": "integer"}}), &[]),
    },
    Action {
        name: "approval.list",
        scope: Scope::Owner,
        about: "Owner only: requests waiting for your approval (all: true for every request), with who asked and when each expires.",
        args: || {
            obj(
                json!({"all": {"type": "boolean"}, "limit": {"type": "integer"}}),
                &[],
            )
        },
    },
    Action {
        name: "approval.decide",
        scope: Scope::Owner,
        about: "Owner only: approve or decline a request. Approving checks it again against the current state and carries it out only if every check passes.",
        args: || {
            obj(
                json!({"id": {"type": "integer"}, "decision": {"type": "string", "enum": ["approve", "decline"]},
                       "reason": {"type": "string"}}),
                &["id", "decision"],
            )
        },
    },
    Action {
        name: "model.retire",
        scope: Scope::Owner,
        about: "Owner only: retire a model, with the reason (journaled); the active policies that use it are suspended.",
        args: || {
            obj(
                json!({"hash": {"type": "string"}, "reason": {"type": "string"}}),
                &["hash", "reason"],
            )
        },
    },
];

pub const KINDS: &[(&str, &str)] = &[
    (
        "pools",
        "Pools the brain knows (q: address, mint, name or symbol).",
    ),
    (
        "candidates",
        "Screened pools, latest screen each (pass: true|false, hours).",
    ),
    (
        "agenda",
        "What deserves an agent's look, best first (state: open|done|dismissed|expired).",
    ),
    (
        "claims",
        "Claims about a subject (subject; as_of for what was known then; author).",
    ),
    ("memos", "Memos (subject, grounded)."),
    (
        "policies",
        "Loaded policies with the engine's state for each.",
    ),
    (
        "proposals",
        "Policy proposals and their checks (q: policy name).",
    ),
    ("templates", "Templates agents may propose from."),
    (
        "models",
        "The model registry: imported artifacts and their stage (stage: candidate|trial|promoted|retired).",
    ),
    (
        "tournament",
        "The paper tournament's entrants: models in trial with the policies that run them.",
    ),
    (
        "actions",
        "What `run` can do, with each action's arguments.",
    ),
    ("evidence", "Recently stored evidence (hash, source, time)."),
    (
        "anchors",
        "Proof of foresight: batches of records (journal, policy versions, models, memos, proposals) committed on Solana, newest first, each with its root, record ranges, state and Explorer link. describe proof <record> gives one record's proof.",
    ),
    (
        "attention",
        "Recent changes to which pools are hot (q: pool).",
    ),
    (
        "narratives",
        "Community edition: the narratives coins are about, ranked over days (1-28, default 7) by people taking part (default), volume (SOL traded, every trade including bots), pool_sol (SOL still in the pools of their coins that started in the window) or graduations (by).",
    ),
];

fn arg_str<'a>(a: &'a Value, k: &str) -> Result<&'a str> {
    a.get(k)
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ServiceError::BadRequest(format!("`{k}` (a string) is required")))
}

fn arg_i64(a: &Value, k: &str) -> Result<i64> {
    a.get(k)
        .and_then(|v| v.as_i64())
        .ok_or_else(|| ServiceError::BadRequest(format!("`{k}` (an integer) is required")))
}

fn opt_str<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(|v| v.as_str()).filter(|s| !s.is_empty())
}

fn limit(a: &Value, def: i64) -> i64 {
    a.get("limit")
        .and_then(|v| v.as_i64())
        .unwrap_or(def)
        .clamp(1, 500)
}

fn to_json<T: Serialize>(x: T) -> Result<Value> {
    serde_json::to_value(x).map_err(|e| ServiceError::Internal(e.into()))
}

/// The failed rules of a screen, from its stored verdicts.
fn failed_rules(rules: &Value) -> Vec<Value> {
    rules
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|r| r["pass"] == json!(false))
                .map(|r| json!({"rule": r["rule"], "reason": r["reason"]}))
                .collect()
        })
        .unwrap_or_default()
}

/// Collects a cite and, for calc cites, the cites inside it.
fn leaf_cites(c: &Value, out: &mut Vec<Value>) {
    if c.get("calc").is_some() {
        if let Some(i) = c.get("inputs").and_then(|i| i.as_object()) {
            for v in i.values() {
                leaf_cites(v, out);
            }
        }
    } else {
        out.push(c.clone());
    }
}

/// Cites resolved ahead of the (synchronous) checker.
struct Resolved(HashMap<String, std::result::Result<Vec<f64>, String>>);

impl grounding::Resolver for Resolved {
    fn resolve(&self, cite: &Value) -> std::result::Result<Vec<f64>, String> {
        self.0
            .get(&cite.to_string())
            .cloned()
            .unwrap_or_else(|| Err("not resolved".into()))
    }
}

const MAX_CITES: usize = 300;

impl Service {
    /// Who a bearer token belongs to. A malformed or revoked agent token is
    /// refused rather than treated as public, so an agent knows.
    pub async fn actor(&self, bearer: Option<&str>) -> Result<Actor> {
        if self.caller(bearer) == Caller::Owner {
            return Ok(Actor::Owner);
        }
        match bearer {
            Some(t) if t.starts_with("mba_") => {
                match m::key_by_hash(&self.store.pg, &token_hash(t)).await? {
                    Some(k) => Ok(Actor::Agent {
                        scope: k
                            .scopes
                            .iter()
                            .filter_map(|s| Scope::parse(s))
                            .max()
                            .unwrap_or(Scope::Read),
                        name: k.name,
                    }),
                    None => Err(ServiceError::BadToken(
                        "unknown or revoked agent key".into(),
                    )),
                }
            }
            _ => Ok(Actor::Public),
        }
    }

    // ---- status ----

    pub async fn agent_status(&self, actor: &Actor) -> Result<Value> {
        let pg = &self.store.pg;
        let st = settings::load(pg).await?;
        let mandate = Mandate::from(&st);
        let generated = m::active_generated(pg, mb_types::now_us()).await?;
        let agenda: Map<String, Value> = m::agenda_counts(pg)
            .await?
            .into_iter()
            .map(|(s, n)| (s, json!(n)))
            .collect();
        let (memos, read, fed) = m::memo_usage(pg, Utc::now() - chrono::Duration::days(7)).await?;
        let s = self.status();
        let feeds: Map<String, Value> = s["feeds"]
            .as_object()
            .map(|f| {
                f.iter()
                    .map(|(k, v)| (k.clone(), json!({"state": v["state"], "stale": v["stale"]})))
                    .collect()
            })
            .unwrap_or_default();
        Ok(json!({
            "mode": "paper",
            "you": {"who": actor.who(), "scope": actor.scope().as_str()},
            "brain": {"version": s["version"], "started_at": s["started_at"], "feeds": feeds,
                      "coingecko": s["governor"], "helius_calls_today": s["helius_calls_today"],
                      "universe": s["universe"], "limits": s["limits"],
                      "anchor": {"state": s["anchor"]["state"], "detail": s["anchor"]["detail"],
                                 "last_landed_at": s["anchor"]["last_landed_at"]}},
            "engine": {"connected": s["engine"]["connected"],
                       "policies": s["engine"]["policies"].as_array().map(|a| a.len()).unwrap_or(0)},
            "agenda": agenda,
            "generated_policies": {"active": generated, "max": mandate.max_generated},
            "memos_7d": {"grounded": memos, "read": read, "fed_a_policy": fed},
            "mandate": mandate,
            "next": "find agenda, then describe an item; run agenda.claim before working on it",
        }))
    }

    // ---- find ----

    pub async fn find(&self, actor: &Actor, kind: &str, a: &Value) -> Result<Value> {
        actor.need(Scope::Read, "find")?;
        let pg = &self.store.pg;
        let n = limit(a, 50);
        let items: Value = match kind {
            "pools" => {
                let rows = m::pools_search(pg, opt_str(a, "q").unwrap_or(""), n).await?;
                to_json(rows)?
            }
            "candidates" => {
                let hours = a
                    .get("hours")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(24)
                    .clamp(1, 24 * 30);
                let pass = a.get("pass").and_then(|v| v.as_bool());
                let rows = m::recent_screens(pg, hours, pass, n).await?;
                Value::Array(
                    rows.into_iter()
                        .map(|s| {
                            json!({"screen": s.id, "pool": s.pool, "mint": s.mint, "at": s.at,
                                   "pass": s.pass, "config": s.config_hash,
                                   "failed": failed_rules(&s.rules)})
                        })
                        .collect(),
                )
            }
            "agenda" => {
                let state = opt_str(a, "state").unwrap_or("open");
                let state = (state != "all").then_some(state);
                to_json(m::agenda_list(pg, state, n).await?)?
            }
            "claims" => {
                if let Some(t) = opt_str(a, "as_of") {
                    let subject = arg_str(a, "subject")?;
                    let t: DateTime<Utc> = t
                        .parse()
                        .map_err(|_| ServiceError::BadRequest("as_of: an RFC 3339 time".into()))?;
                    to_json(m::claims_as_of(pg, subject, opt_str(a, "key"), t).await?)?
                } else {
                    to_json(
                        m::claims_history(pg, opt_str(a, "subject"), opt_str(a, "author"), n)
                            .await?,
                    )?
                }
            }
            "memos" => {
                let g = a.get("grounded").and_then(|v| v.as_bool());
                let rows = m::memos(pg, opt_str(a, "subject"), g, n).await?;
                Value::Array(
                    rows.into_iter()
                        .map(|x| {
                            json!({"id": x.id, "subject": x.subject, "title": x.title,
                                   "grounded": x.grounded, "numbers": x.numbers, "author": x.author,
                                   "model": x.model, "reads": x.reads, "fed_policy": x.fed_policy,
                                   "supersedes": x.supersedes, "created_at": x.created_at})
                        })
                        .collect(),
                )
            }
            "policies" => self.policies().await?["policies"].clone(),
            "proposals" => {
                let rows = m::proposals(pg, opt_str(a, "q"), n).await?;
                Value::Array(
                    rows.into_iter()
                        .map(|p| {
                            json!({"id": p.id, "policy": p.policy_name, "hash": p.policy_hash,
                                   "author": p.author, "accepted": p.accepted, "memo": p.memo_id,
                                   "screen": p.screen_id, "warnings": p.warnings,
                                   "failed": p.checks.as_array().map(|c| c.iter().filter(|x| x["pass"] == json!(false)).cloned().collect::<Vec<_>>()),
                                   "created_at": p.created_at})
                        })
                        .collect(),
                )
            }
            "templates" => {
                let st = settings::load(pg).await?;
                let allowed = st.strings("mandate.templates");
                Value::Array(
                    propose::TEMPLATES
                        .iter()
                        .map(|(name, _)| {
                            let t = propose::template(name).unwrap_or(Value::Null);
                            json!({"name": name, "description": t["description"],
                                   "allowed": allowed.iter().any(|x| x == name)})
                        })
                        .collect(),
                )
            }
            "actions" => Value::Array(
                ACTIONS
                    .iter()
                    .filter(|x| x.scope <= actor.scope() || x.scope != Scope::Owner)
                    .map(|x| {
                        json!({"name": x.name, "scope": x.scope.as_str(), "about": x.about,
                               "allowed": actor.scope() >= x.scope})
                    })
                    .collect(),
            ),
            "evidence" => Value::Array(
                self.recent_evidence(n).await?["evidence"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|e| {
                        // Named as cites name it.
                        let mut e = e.clone();
                        if let Some(h) = e.as_object_mut().and_then(|o| o.remove("hash_hex")) {
                            e["hash"] = h;
                        }
                        e
                    })
                    .collect(),
            ),
            "attention" => to_json(m::attention_recent(pg, opt_str(a, "q"), n).await?)?,
            "models" => self.models_list(opt_str(a, "stage"), n).await?,
            "tournament" => self.tournament().await?,
            "anchors" => self.anchors(n).await?["batches"].clone(),
            "narratives" => crate::community::narr_views::ask::find(self, a).await?,
            _ => {
                return Err(ServiceError::BadRequest(format!(
                    "unknown kind {kind}; kinds: {}",
                    KINDS.iter().map(|k| k.0).collect::<Vec<_>>().join(", ")
                )));
            }
        };
        Ok(json!({"kind": kind, "items": items}))
    }

    // ---- describe ----

    pub async fn describe(&self, actor: &Actor, kind: &str, id: &str, a: &Value) -> Result<Value> {
        actor.need(Scope::Read, "describe")?;
        let pg = &self.store.pg;
        let nf = |what: &str| ServiceError::NotFound(format!("no {what} {id}"));
        let num = || {
            id.parse::<i64>()
                .map_err(|_| ServiceError::BadRequest(format!("a {kind} id is a number")))
        };
        match kind {
            "pool" => {
                let p = m::pool_row(pg, id).await?.ok_or_else(|| nf("pool"))?;
                let screen = m::latest_screen(pg, id).await?;
                let subject = format!("pool:{id}");
                let claims = m::claims_as_of(pg, &subject, None, Utc::now()).await?;
                let memos = m::memos(pg, Some(&subject), None, 10).await?;
                let attention = m::attention_recent(pg, Some(id), 10).await?;
                let mint = traded_mint(&p.base_mint, &p.quote_mint);
                let holders = mb_store::market::holders(pg, std::slice::from_ref(&mint)).await?;
                let names: Vec<String> = propose::TEMPLATES
                    .iter()
                    .map(|t| propose::policy_name(t.0, id))
                    .collect();
                let mut proposals = vec![];
                for n in &names {
                    proposals.extend(m::proposals(pg, Some(n), 5).await?);
                }
                Ok(json!({
                    "pool": p, "traded_mint": mint,
                    "screen": screen, "claims": claims,
                    "memos": memos.into_iter().map(|x| json!({"id": x.id, "title": x.title, "grounded": x.grounded, "author": x.author, "created_at": x.created_at})).collect::<Vec<_>>(),
                    "attention": attention, "holders": holders[&mint],
                    "proposals": proposals.into_iter().map(|p| json!({"id": p.id, "policy": p.policy_name, "accepted": p.accepted, "created_at": p.created_at})).collect::<Vec<_>>(),
                    "links": {"series": "run series {pool}", "screen": "run screen.request {pool}"},
                }))
            }
            "screen" => Ok(to_json(m::screen(pg, num()?).await?.ok_or_else(|| nf("screen"))?)?),
            "memo" => Ok(to_json(m::memo(pg, num()?, true).await?.ok_or_else(|| nf("memo"))?)?),
            "claim" => Ok(to_json(m::claim(pg, num()?).await?.ok_or_else(|| nf("claim"))?)?),
            "agenda" => Ok(to_json(m::agenda_get(pg, num()?).await?.ok_or_else(|| nf("agenda item"))?)?),
            "proposal" => {
                let p = m::proposal(pg, num()?).await?.ok_or_else(|| nf("proposal"))?;
                Ok(to_json(p)?)
            }
            "policy" => {
                let all = self.policies().await?;
                let pol = all["policies"]
                    .as_array()
                    .and_then(|a| a.iter().find(|p| p["name"] == json!(id)).cloned())
                    .ok_or_else(|| nf("policy"))?;
                let proposals = m::proposals(pg, Some(id), 10).await?;
                let latest = proposals.iter().find(|p| p.accepted);
                let memo = match latest.and_then(|p| p.memo_id) {
                    Some(mid) => m::memo(pg, mid, false).await?,
                    None => None,
                };
                let screen = match latest.and_then(|p| p.screen_id) {
                    Some(sid) => m::screen(pg, sid).await?,
                    None => None,
                };
                let journal = mb_store::exec::journal_recent(
                    pg,
                    &["intent", "fill", "outcome", "refusal", "policy_state"],
                    Some(id),
                    30,
                )
                .await?;
                Ok(json!({
                    "mode": "paper", "policy": pol,
                    "generated": latest.is_some(),
                    "proposal": latest, "memo": memo, "screen": screen,
                    "journal": journal,
                }))
            }
            "template" => {
                let t = propose::template(id).map_err(ServiceError::NotFound)?;
                let st = settings::load(pg).await?;
                Ok(json!({"name": id, "policy": t, "text": propose::template_text(id),
                          "mandate": Mandate::from(&st),
                          "note": "policy.propose sets name, instruments, valid_from and expires_at, and adds the default invalidations"}))
            }
            "model" => self.model_show(id).await,
            "proof" => self.describe_proof(id).await,
            "action" => {
                let x = ACTIONS
                    .iter()
                    .find(|x| x.name == id)
                    .ok_or_else(|| nf("action"))?;
                Ok(json!({"name": x.name, "scope": x.scope.as_str(), "about": x.about,
                          "args": (x.args)(), "allowed": actor.scope() >= x.scope}))
            }
            "evidence" => {
                let e = self.evidence(id, false).await?;
                let index = a.get("index").and_then(|v| v.as_u64());
                let path = opt_str(a, "path");
                let body = grounding::scope(&e["body"], index, path)
                    .cloned()
                    .ok_or_else(|| ServiceError::NotFound("no such index or path in that evidence".into()))?;
                let text = body.to_string();
                const MAX: usize = 24_000;
                Ok(json!({
                    "meta": e["meta"], "verified": e["verified"],
                    "body": if text.len() <= MAX { body } else { Value::Null },
                    "truncated": (text.len() > MAX).then(|| json!({
                        "bytes": text.len(),
                        "preview": text.chars().take(MAX).collect::<String>(),
                        "hint": "narrow with index and path"})),
                }))
            }
            _ => Err(ServiceError::BadRequest(
                "kinds: pool, screen, memo, claim, agenda, proposal, policy, template, model, proof, action, evidence".into(),
            )),
        }
    }

    // ---- run ----

    pub async fn run(&self, actor: &Actor, action: &str, a: &Value) -> Result<Value> {
        let x = ACTIONS.iter().find(|x| x.name == action).ok_or_else(|| {
            ServiceError::BadRequest(format!("unknown action {action}; find actions lists them"))
        })?;
        actor.need(x.scope, action)?;
        if let Some(queued) = self.queue_if_agent(actor, action, a).await? {
            return Ok(queued);
        }
        let pg = &self.store.pg;
        let who = actor.who();
        match action {
            "agenda.claim" => {
                let lease = settings::load(pg).await?.i64("agenda.lease_s");
                match m::agenda_claim(pg, arg_i64(a, "id")?, &who, lease).await? {
                    Some(item) => Ok(json!({"claimed": true, "item": item})),
                    None => self.agenda_refusal(arg_i64(a, "id")?).await,
                }
            }
            "agenda.dismiss" | "agenda.complete" => {
                let id = arg_i64(a, "id")?;
                let (state, outcome) = if action == "agenda.dismiss" {
                    ("dismissed", json!({"reason": arg_str(a, "reason")?}))
                } else {
                    ("done", a.get("outcome").cloned().unwrap_or(json!({})))
                };
                match m::agenda_close(pg, id, &who, state, &outcome).await? {
                    Some(item) => Ok(json!({"closed": true, "item": item})),
                    None => self.agenda_refusal(id).await,
                }
            }
            "memo.check" | "memo.submit" => {
                let memo: MemoIn =
                    serde_json::from_value(a.get("memo").cloned().unwrap_or(Value::Null))
                        .map_err(|e| ServiceError::BadRequest(format!("memo: {e}")))?;
                self.memo(actor, memo, action == "memo.submit").await
            }
            "claim.add" => self.claim_add(actor, a).await,
            "screen.request" => {
                let pool = arg_str(a, "pool")?;
                if !m::request_screen(pg, pool, &who).await? {
                    return Err(ServiceError::NotFound(format!(
                        "unknown pool {pool}; the brain screens pools it has seen (find pools)"
                    )));
                }
                Ok(
                    json!({"queued": pool, "next": "the screener runs about every 2 minutes; describe the pool for its screen"}),
                )
            }
            "sim.run" | "policy.propose" => {
                let mut p: ProposeIn = serde_json::from_value(a.clone())
                    .map_err(|e| ServiceError::BadRequest(format!("proposal: {e}")))?;
                if action == "sim.run" {
                    p.dry_run = true;
                }
                self.propose(actor, p).await
            }
            "policy.suspend" => {
                let name = arg_str(a, "name")?;
                let reason = arg_str(a, "reason")?;
                // The version running now must be an agent's: an older
                // proposal under the same name doesn't make the owner's
                // current version fair game. Checked and applied under the
                // policy-write lock, so the owner can't load a version in
                // between.
                let _w = crate::exec::POLICY_WRITES.lock().await;
                if actor.scope() < Scope::Owner
                    && m::current_from_proposal(pg, name).await? != Some(true)
                {
                    return Err(ServiceError::Scope(format!(
                        "{name} was not proposed by an agent; only the owner can suspend it"
                    )));
                }
                self.policy_cmd_locked(
                    name,
                    mb_contracts::exec::PolicyCmd::Suspend {
                        reason: format!("{reason} ({who})"),
                    },
                )
                .await
            }
            "series" => {
                let pool = arg_str(a, "pool")?;
                let tf_s = opt_str(a, "tf").unwrap_or("5m");
                let tf = mb_store::market::Timeframe::parse(tf_s)
                    .ok_or_else(|| ServiceError::BadRequest("tf: 1m, 5m or 1h".into()))?;
                let hours = a
                    .get("hours")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(6.0)
                    .clamp(0.1, 24.0 * 30.0);
                let to = Utc::now();
                let from = to - chrono::Duration::seconds((hours * 3600.0) as i64);
                let bars = mb_store::market::bars(pg, &[pool.to_string()], tf, from, to).await?;
                Ok(
                    json!({"pool": pool, "tf": tf_s, "unit": "USD", "bars": bars, "source": "CoinGecko and the brain's own trades"}),
                )
            }
            "model.import" => self.model_import_args(actor, a).await,
            "model.staged" => self.models_staged(actor).await,
            "model.enter" => {
                let e: crate::models::EnterIn = serde_json::from_value(a.clone())
                    .map_err(|e| ServiceError::BadRequest(format!("model.enter: {e}")))?;
                self.model_enter(actor, e).await
            }
            "model.promote" | "model.retire" => {
                let to = if action == "model.promote" {
                    "promoted"
                } else {
                    "retired"
                };
                self.model_stage(actor, arg_str(a, "hash")?, to, arg_str(a, "reason")?)
                    .await
            }
            "venues" => self.venue_report().await,
            "holders" => {
                let mint = arg_str(a, "mint")?;
                let v = mb_store::market::holders(pg, &[mint.to_string()]).await?;
                Ok(json!({"mint": mint, "holders": v[mint], "source": "CoinGecko"}))
            }
            "settings.set" => {
                let key = arg_str(a, "key")?;
                let value = a.get("value").cloned().unwrap_or(Value::Null);
                self.settings_set(key, value, &who).await
            }
            // Gated: only the owner gets here (agents were queued above).
            "calibrate.live" => {
                self.calibrate_live(Caller::Owner, crate::calibrate::without_reason(a))
                    .await
            }
            "kill.off" => self.kill(Caller::Owner, false, false).await,
            "mandate.change" => match a.get("limits") {
                Some(l) => self.mandate_limits_tx(l).await,
                None => {
                    let key = arg_str(a, "key")?;
                    if !(key.starts_with("mandate.") || key.starts_with("signer.")) {
                        return Err(ServiceError::BadRequest(format!(
                            "{key} isn't a mandate limit (settings.set changes any setting)"
                        )));
                    }
                    let value = a.get("value").cloned().unwrap_or(Value::Null);
                    self.settings_set(key, value, &who).await
                }
            },
            "approval.status" => {
                self.approval_status(actor, a.get("id").and_then(|v| v.as_i64()))
                    .await
            }
            "approval.list" => {
                let all = a.get("all").and_then(|v| v.as_bool()).unwrap_or(false);
                self.approvals_list(actor, all, limit(a, 100)).await
            }
            "approval.decide" => {
                let approve = match arg_str(a, "decision")? {
                    "approve" => true,
                    "decline" => false,
                    _ => {
                        return Err(ServiceError::BadRequest(
                            "decision: approve or decline".into(),
                        ));
                    }
                };
                self.approval_decide(actor, arg_i64(a, "id")?, approve, opt_str(a, "reason"))
                    .await
            }
            "keys.create" => {
                let name = arg_str(a, "name")?;
                if !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                    || name.len() > 64
                {
                    return Err(ServiceError::BadRequest(
                        "name: letters, digits, '-' and '_'".into(),
                    ));
                }
                let scope = Scope::parse(arg_str(a, "scope")?).ok_or_else(|| {
                    ServiceError::BadRequest("scope: read, memo or propose".into())
                })?;
                let token = new_agent_token();
                m::create_key(pg, name, &token_hash(&token), &[scope.as_str().to_string()]).await?;
                Ok(
                    json!({"name": name, "scope": scope.as_str(), "token": token,
                          "note": "shown once; store it in the agent's secret store"}),
                )
            }
            "keys.list" => Ok(json!({"keys": m::keys(pg).await?})),
            "keys.revoke" => {
                let name = arg_str(a, "name")?;
                if !m::revoke_key(pg, name).await? {
                    return Err(ServiceError::NotFound(format!("no live key named {name}")));
                }
                Ok(json!({"revoked": name}))
            }
            _ => Err(ServiceError::Internal(anyhow::anyhow!(
                "action {action} has no handler"
            ))),
        }
    }

    /// Sets an owner setting (validated) and applies it where it applies
    /// at once.
    pub(crate) async fn settings_set(&self, key: &str, value: Value, who: &str) -> Result<Value> {
        let pg = &self.store.pg;
        settings::validate(key, &value).map_err(ServiceError::BadRequest)?;
        m::set_setting(pg, key, &value, who).await?;
        // The engine follows the accounting currency at once (it is
        // also sent on every connect).
        if key == "accounting.currency" {
            let c = settings::currency(&settings::load(pg).await?);
            self.to_engine(mb_contracts::ToEngine::Currency(c))?;
        }
        // The signer's own settings go into its mandate at once.
        if key.starts_with("signer.") {
            let signer = self.apply_signer_settings().await?;
            return Ok(json!({"key": key, "value": value, "signer": signer}));
        }
        Ok(json!({"key": key, "value": value}))
    }

    async fn agenda_refusal(&self, id: i64) -> Result<Value> {
        match m::agenda_get(&self.store.pg, id).await? {
            None => Err(ServiceError::NotFound(format!("no agenda item {id}"))),
            Some(i) if i.state != "open" => Err(ServiceError::Conflict(format!(
                "agenda item {id} is {}",
                i.state
            ))),
            Some(i) => Err(ServiceError::Conflict(format!(
                "agenda item {id} is leased to {} until {}",
                i.claimed_by.unwrap_or_default(),
                i.claimed_until.map(|t| t.to_rfc3339()).unwrap_or_default()
            ))),
        }
    }

    // ---- memos ----

    async fn resolve_one(&self, c: &Value) -> std::result::Result<Vec<f64>, String> {
        let pg = &self.store.pg;
        let mut out = vec![];
        if let Some(h) = c
            .get("evidence")
            .or_else(|| c.get("hash"))
            .and_then(|v| v.as_str())
        {
            let e = self.evidence(h, false).await.map_err(|e| match e {
                ServiceError::NotFound(m) | ServiceError::BadRequest(m) => m,
                _ => "evidence unreadable".into(),
            })?;
            let v = grounding::scope(
                &e["body"],
                c.get("index").and_then(|v| v.as_u64()),
                c.get("path").and_then(|v| v.as_str()),
            )
            .ok_or("no such index or path in that evidence")?;
            grounding::values(v, &mut out);
        } else if let Some(id) = c.get("claim").and_then(|v| v.as_i64()) {
            let cl = m::claim(pg, id)
                .await
                .map_err(|e| e.to_string())?
                .ok_or("no such claim")?;
            grounding::values(&cl.value, &mut out);
        } else if let Some(id) = c.get("screen").and_then(|v| v.as_i64()) {
            let s = m::screen(pg, id)
                .await
                .map_err(|e| e.to_string())?
                .ok_or("no such screen")?;
            match c.get("fact").and_then(|v| v.as_str()) {
                Some(f) => {
                    let v = s
                        .facts
                        .get(f)
                        .ok_or_else(|| format!("screen {id} has no fact {f}"))?;
                    grounding::values(&v["value"], &mut out);
                    if out.is_empty() {
                        return Err(format!("fact {f} has no value in screen {id}"));
                    }
                }
                None => {
                    for v in s.facts.as_object().into_iter().flat_map(|o| o.values()) {
                        grounding::values(&v["value"], &mut out);
                    }
                }
            }
        } else {
            return Err("cite evidence, a claim, a screen fact or a calc".into());
        }
        Ok(out)
    }

    /// Checks a memo; with `store`, stores it when it is grounded.
    pub async fn memo(&self, actor: &Actor, mut memo: MemoIn, store: bool) -> Result<Value> {
        let pg = &self.store.pg;
        let s = &memo.subject;
        if !(s == "market" || s.starts_with("pool:") || s.starts_with("token:")) || s.len() > 100 {
            return Err(ServiceError::BadRequest(
                "subject: pool:<address>, token:<mint> or market".into(),
            ));
        }
        let mut cites = vec![];
        for sec in &memo.sections {
            for st in &sec.statements {
                for c in &st.cites {
                    leaf_cites(c, &mut cites);
                }
            }
        }
        let mut resolved = HashMap::new();
        for c in cites {
            let k = c.to_string();
            if resolved.contains_key(&k) {
                continue;
            }
            if resolved.len() >= MAX_CITES {
                return Err(ServiceError::BadRequest(format!(
                    "at most {MAX_CITES} distinct cites"
                )));
            }
            let r = self.resolve_one(&c).await;
            resolved.insert(k, r);
        }
        let report = grounding::check(&memo, &Resolved(resolved));
        if !store || !report.grounded {
            return Ok(json!({"stored": false, "report": report}));
        }
        if let Some(prev) = memo.supersedes
            && m::memo(pg, prev, false).await?.is_none()
        {
            return Err(ServiceError::BadRequest(format!(
                "supersedes: no memo {prev}"
            )));
        }
        let author = actor.who();
        // The links let readers follow each number to its evidence.
        let body = json!({"sections": memo.sections, "links": report.links});
        let id = m::insert_memo(
            pg,
            &m::NewMemo {
                subject: memo.subject.clone(),
                title: std::mem::take(&mut memo.title),
                body,
                grounded: true,
                failures: json!([]),
                numbers: report.numbers as i32,
                author: author.clone(),
                session: memo.session.clone(),
                model: memo.model.clone(),
                agenda_id: memo.agenda_id,
                supersedes: memo.supersedes,
            },
        )
        .await?;
        let agenda = match memo.agenda_id {
            Some(aid) => m::agenda_close(pg, aid, &author, "done", &json!({"memo": id}))
                .await?
                .map(|_| "done")
                .or(Some("not closed: leased by someone else or no longer open")),
            None => None,
        };
        Ok(json!({"stored": true, "memo": id, "report": report, "agenda": agenda}))
    }

    async fn claim_add(&self, actor: &Actor, a: &Value) -> Result<Value> {
        let pg = &self.store.pg;
        let kind = arg_str(a, "kind")?;
        if !matches!(kind, "reported" | "inferred") {
            return Err(ServiceError::BadRequest(
                "kind: reported or inferred (observed and computed claims are the brain's)".into(),
            ));
        }
        let ev = a
            .get("evidence")
            .and_then(|v| v.as_array())
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                ServiceError::BadRequest("evidence: a non-empty array of refs".into())
            })?;
        for r in ev {
            let ok = if let Some(h) = r
                .get("evidence")
                .or_else(|| r.get("hash"))
                .and_then(|v| v.as_str())
            {
                match mb_contracts::hex32::decode(h) {
                    Some(hash) => self.store.evidence.meta(&hash).await?.is_some(),
                    None => false,
                }
            } else if let Some(id) = r.get("claim").and_then(|v| v.as_i64()) {
                m::claim(pg, id).await?.is_some()
            } else if let Some(id) = r.get("screen").and_then(|v| v.as_i64()) {
                m::screen(pg, id).await?.is_some()
            } else if let Some(id) = r.get("memo").and_then(|v| v.as_i64()) {
                m::memo(pg, id, false).await?.is_some_and(|x| x.grounded)
            } else {
                false
            };
            if !ok {
                return Err(ServiceError::BadRequest(format!(
                    "evidence ref {r} doesn't resolve (stored evidence, a claim, a screen or a grounded memo)"
                )));
            }
        }
        let valid_to = match opt_str(a, "valid_to") {
            Some(t) => Some(
                t.parse::<DateTime<Utc>>()
                    .map_err(|_| ServiceError::BadRequest("valid_to: an RFC 3339 time".into()))?,
            ),
            None => None,
        };
        let conf = a.get("confidence").and_then(|v| v.as_f64()).unwrap_or(0.5);
        if !(0.0..=1.0).contains(&conf) {
            return Err(ServiceError::BadRequest("confidence: 0 to 1".into()));
        }
        let id = m::insert_claim(
            pg,
            &m::NewClaim {
                subject: arg_str(a, "subject")?.into(),
                key: arg_str(a, "key")?.into(),
                kind: kind.into(),
                value: a.get("value").cloned().unwrap_or(Value::Null),
                valid_from: Utc::now(),
                valid_to,
                confidence: conf as f32,
                evidence: Value::Array(ev.clone()),
                author: actor.who(),
                session: opt_str(a, "session").map(String::from),
                model: opt_str(a, "model").map(String::from),
                source: "agent".into(),
            },
        )
        .await?;
        Ok(json!({"claim": id}))
    }

    // ---- proposals ----

    pub async fn propose(&self, actor: &Actor, p: ProposeIn) -> Result<Value> {
        let pg = &self.store.pg;
        let st = settings::load(pg).await?;
        let mandate = Mandate::from(&st);
        let now = mb_types::now_us();
        let name = propose::proposal_name(&p);
        let row = m::pool_row(pg, &p.pool).await?;
        let screen = m::latest_screen(pg, &p.pool).await?;
        let wsol = "So11111111111111111111111111111111111111112";
        let (tradeable, mint) = match &row {
            Some(r) => (
                r.dex.as_deref() == Some("pumpswap")
                    && (r.quote_mint == wsol || r.base_mint == wsol),
                Some(traded_mint(&r.base_mint, &r.quote_mint)),
            ),
            None => (false, None),
        };
        let top10 = match &mint {
            Some(mint) => {
                let h = mb_store::market::holders(pg, std::slice::from_ref(mint)).await?;
                h[mint]["info"]["top10_pct"]
                    .as_f64()
                    .or_else(|| h[mint]["top"]["top10_pct_from_list"].as_f64())
            }
            None => None,
        };
        let generated = m::active_generated(pg, now)
            .await?
            .into_iter()
            .filter(|n| *n != name)
            .count() as i64;
        let fees = mb_engine::sim::DEFAULT_FEES;
        let facts = propose::Facts {
            instrument: row
                .as_ref()
                .map(|r| mb_types::InstrumentId(r.instrument_id as u32)),
            tradeable,
            screen: screen.as_ref().map(|s| {
                (
                    s.id,
                    s.pass,
                    (Utc::now() - s.at).num_seconds() as f64 / 3600.0,
                )
            }),
            top10_pct: top10,
            generated_active: generated,
            fee_bps: (fees.lp + fees.protocol + fees.creator) as f64,
            version: (m::policy_max_version(pg, &name).await? + 1) as u32,
            now,
        };
        let mut built = propose::build(&p, &mandate, &facts);
        if m::current_from_proposal(pg, &name).await? == Some(false) {
            built.checks.push(propose::Check {
                check: "owner_policy".into(),
                pass: false,
                detail: format!(
                    "the owner loaded the current version of {name}; agents can't replace it"
                ),
            });
        }
        if let Some(mid) = p.memo_id {
            let ok = m::memo(pg, mid, false).await?.is_some_and(|x| x.grounded);
            built.checks.push(propose::Check {
                check: "memo".into(),
                pass: ok,
                detail: if ok {
                    format!("memo {mid} is grounded")
                } else {
                    format!("memo {mid} doesn't exist or isn't grounded")
                },
            });
        }
        if let Some(e) = &p.entrant {
            built.checks.extend(self.entrant_checks(e).await?);
        }
        if p.search_candidate.is_some() && !self.search_entrant_in(&name).await? {
            built.checks.push(self.places_check().await?);
        }
        let mut hash = None;
        if let Some(pol) = &built.policy {
            match self.check_policy(pol) {
                Ok(h) => hash = Some(h),
                Err(e) => built.checks.push(propose::Check {
                    check: "compiles".into(),
                    pass: false,
                    detail: e,
                }),
            }
        }
        // Replay only what could load: it costs seconds of CPU.
        let sim = if built.passed() {
            Some(
                self.replay(built.policy.as_ref().unwrap(), mandate.sim_hours)
                    .await,
            )
        } else {
            None
        };
        if let Some(s) = &sim
            && s["trades"] == json!(0)
        {
            built.warnings.push(format!(
                "no trades in the last {} h of recorded data: the entry may never fire",
                mandate.sim_hours
            ));
        }
        let mut accepted = built.passed() && !p.dry_run;
        // Commit under the policy-write lock, after checking again what may
        // have changed during the checks and the replay: another proposal
        // taking the last place, the owner loading their own version, or
        // another version of this name landing first.
        let _w = if accepted {
            Some(crate::exec::POLICY_WRITES.lock().await)
        } else {
            None
        };
        if accepted {
            let mut late = self
                .commit_checks(&name, mandate.max_generated, facts.version, now)
                .await?;
            // The model may have been retired, or the tournament filled,
            // during the replay.
            if let Some(e) = &p.entrant {
                late.extend(
                    self.entrant_checks(e)
                        .await?
                        .into_iter()
                        .filter(|c| !c.pass),
                );
            }
            if p.search_candidate.is_some() && !self.search_entrant_in(&name).await? {
                let c = self.places_check().await?;
                if !c.pass {
                    late.push(c);
                }
            }
            if !late.is_empty() {
                built.checks.extend(late);
                accepted = false;
            }
        }
        let mut out = json!({
            "mode": "paper",
            "name": name,
            "accepted": accepted,
            "dry_run": p.dry_run,
            "checks": built.checks,
            "defaults_added": built.defaults_added,
            "warnings": built.warnings,
            "sim": sim,
            "policy": built.policy,
        });
        if p.dry_run {
            return Ok(out);
        }
        let evidence = json!(
            [
                screen.as_ref().map(|s| json!({"screen": s.id})),
                p.memo_id.map(|m| json!({"memo": m})),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
        );
        let pid = m::insert_proposal(
            pg,
            &m::NewProposal {
                policy_name: name.clone(),
                policy_hash: hash
                    .filter(|_| accepted)
                    .map(|h| mb_contracts::hex32::encode(&h)),
                body: to_json(&built.policy)?,
                author: actor.who(),
                session: p.session.clone(),
                model: p.model.clone(),
                memo_id: p.memo_id,
                screen_id: screen.as_ref().map(|s| s.id),
                agenda_id: p.agenda_id,
                evidence,
                checks: to_json(&built.checks)?,
                sim: sim.clone(),
                warnings: to_json(&built.warnings)?,
                accepted,
            },
        )
        .await?;
        out["proposal"] = json!(pid);
        if accepted {
            let pol = built.policy.clone().unwrap();
            let version = pol.version;
            if p.search_candidate.is_some() {
                // An old entry whose policy is gone ends here, so this one
                // enters afresh (checked for a place above).
                self.leave_if_gone(&name).await?;
            }
            let loaded = self.store_and_send(pol, hash.unwrap()).await?;
            out["loaded"] = loaded;
            if let Some(e) = &p.entrant {
                out["model"] = self.entrant_entered(actor, e, &name, version, pid).await?;
            }
            if let Some(id) = &p.search_candidate {
                let e = mb_store::tournament::enter_search(
                    pg,
                    &name,
                    &id.to_ascii_lowercase(),
                    Some(pid),
                    &actor.who(),
                )
                .await?;
                out["tournament"] = json!({"entered_at": e.entered_at, "search_id": e.search_id});
            }
            self.policies_changed.notify_one();
            if let Some(mid) = p.memo_id {
                m::memo_fed_policy(pg, mid, &name).await?;
            }
            if let Some(aid) = p.agenda_id {
                let closed = m::agenda_close(
                    pg,
                    aid,
                    &actor.who(),
                    "done",
                    &json!({"proposal": pid, "policy": name}),
                )
                .await?;
                out["agenda"] = json!(if closed.is_some() {
                    "done"
                } else {
                    "not closed"
                });
            }
        }
        Ok(out)
    }

    /// What must still hold when a proposal commits (the caller holds the
    /// policy-write lock): failed checks, empty when it may load.
    async fn commit_checks(
        &self,
        name: &str,
        max_generated: i64,
        version: u32,
        now: i64,
    ) -> Result<Vec<propose::Check>> {
        let pg = &self.store.pg;
        let mut late = vec![];
        if m::current_from_proposal(pg, name).await? == Some(false) {
            late.push(propose::Check {
                check: "owner_policy".into(),
                pass: false,
                detail: format!("the owner loaded {name} meanwhile; agents can't replace it"),
            });
        }
        let others = m::active_generated(pg, now)
            .await?
            .into_iter()
            .filter(|n| n != name)
            .count() as i64;
        if others >= max_generated {
            late.push(propose::Check {
                check: "generated".into(),
                pass: false,
                detail: format!(
                    "{others} other generated policies became active meanwhile (mandate allows {max_generated})"
                ),
            });
        }
        if (m::policy_max_version(pg, name).await? + 1) as u32 != version {
            late.push(propose::Check {
                check: "version".into(),
                pass: false,
                detail: format!("another version of {name} loaded meanwhile: propose again"),
            });
        }
        Ok(late)
    }

    /// Replays a policy over the last `hours` of the event log (paper, the
    /// default PumpSwap fees). One replay at a time; a minute at most.
    async fn replay(&self, p: &mb_contracts::policy::Policy, hours: f64) -> Value {
        // The permit moves into the blocking task: a replay that outlives
        // the minute keeps it until it really ends, so a timeout can't let a
        // second one start beside it.
        static ONE: std::sync::LazyLock<std::sync::Arc<tokio::sync::Semaphore>> =
            std::sync::LazyLock::new(|| std::sync::Arc::new(tokio::sync::Semaphore::new(1)));
        let permit = match tokio::time::timeout(
            std::time::Duration::from_secs(60),
            ONE.clone().acquire_owned(),
        )
        .await
        {
            Ok(Ok(p)) => p,
            Ok(Err(_)) => return json!({"skipped": "replay unavailable"}),
            Err(_) => return json!({"skipped": "another replay is still running"}),
        };
        let events = self.data_dir.join("events");
        if !events.exists() {
            return json!({"skipped": "no event log on this brain"});
        }
        let to = mb_types::now_us();
        let from = to - (hours * 3_600_000_000.0) as i64;
        let mut pol = p.clone();
        pol.valid_from = from;
        pol.expires_at = to + 1;
        let models = self.models_dir();
        let job = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let spec = mb_engine::sim::SimSpec {
                events: &events,
                from,
                to,
                policies: vec![pol],
                cfg: mb_engine::core::CoreConfig {
                    models_dir: Some(models),
                    ..Default::default()
                },
                fees: vec![],
                default_fees: Some(mb_engine::sim::DEFAULT_FEES),
                tick_us: 100_000,
            };
            mb_engine::sim::simulate(&spec)
        });
        match tokio::time::timeout(std::time::Duration::from_secs(60), job).await {
            Ok(Ok(Ok(r))) => json!({
                "mode": "paper", "hours": hours, "from": r.from, "to": r.to,
                "events_in_range": r.events_in_range, "entries": r.entries,
                "trades": r.trades, "wins": r.wins, "pnl_sol": r.pnl_sol,
                "exits_by_reason": r.exits_by_reason, "refusals": r.refusals,
                "fills_failed": r.fills_failed, "mean_slippage_bps": r.mean_slippage_bps,
                "open_at_end": r.open_at_end, "fees": "default PumpSwap schedule",
                "digest": r.decisions_digest,
            }),
            Ok(Ok(Err(e))) => json!({"skipped": format!("replay failed: {e}")}),
            Ok(Err(e)) => json!({"skipped": format!("replay failed: {e}")}),
            Err(_) => json!({"skipped": "replay took over a minute"}),
        }
    }
}

/// The token a pool trades: the side that isn't SOL or a stablecoin.
pub fn traded_mint(base: &str, quote: &str) -> String {
    const PLAIN: &[&str] = &[
        "So11111111111111111111111111111111111111112",
        "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
        "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB",
    ];
    if PLAIN.contains(&base) && !PLAIN.contains(&quote) {
        quote.to_string()
    } else {
        base.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_order_and_parse() {
        assert!(
            Scope::Read < Scope::Memo
                && Scope::Memo < Scope::Propose
                && Scope::Propose < Scope::Owner
        );
        assert_eq!(Scope::parse("memo"), Some(Scope::Memo));
        assert_eq!(Scope::parse("owner"), None, "nobody can mint an owner key");
    }

    /// The scope matrix: each caller against each action.
    #[test]
    fn the_scope_matrix_holds() {
        let callers = [
            Actor::Public,
            Actor::Agent {
                name: "r".into(),
                scope: Scope::Read,
            },
            Actor::Agent {
                name: "m".into(),
                scope: Scope::Memo,
            },
            Actor::Agent {
                name: "p".into(),
                scope: Scope::Propose,
            },
            Actor::Owner,
        ];
        for x in ACTIONS {
            for c in &callers {
                let allowed = c.need(x.scope, x.name).is_ok();
                let want = match (x.scope, c) {
                    (Scope::Owner, Actor::Owner) => true,
                    (Scope::Owner, _) => false,
                    (s, Actor::Agent { scope, .. }) => *scope >= s,
                    (s, Actor::Public) => s == Scope::Read,
                    (_, Actor::Owner) => true,
                };
                assert_eq!(allowed, want, "{} by {:?}", x.name, c);
            }
        }
        // Owner-only actions are exactly the keys, settings, retiring and
        // deciding approvals.
        let owner: Vec<&str> = ACTIONS
            .iter()
            .filter(|x| x.scope == Scope::Owner)
            .map(|x| x.name)
            .collect();
        assert_eq!(
            owner,
            vec![
                "settings.set",
                "keys.create",
                "keys.list",
                "keys.revoke",
                "approval.list",
                "approval.decide",
                "model.retire"
            ]
        );
        // The consequential actions are the propose scope's to ask for,
        // never to do: they wait for the owner (approvals.rs).
        for g in crate::approvals::GATED {
            assert_eq!(
                ACTIONS.iter().find(|x| x.name == *g).unwrap().scope,
                Scope::Propose,
                "{g}"
            );
        }
        // Agents with the propose scope run the model loop up to entering.
        for (name, scope) in [
            ("model.import", Scope::Propose),
            ("model.enter", Scope::Propose),
            ("model.staged", Scope::Read),
        ] {
            assert_eq!(
                ACTIONS.iter().find(|x| x.name == name).unwrap().scope,
                scope
            );
        }
    }

    #[test]
    fn every_action_has_an_object_schema_and_a_description() {
        for x in ACTIONS {
            let s = (x.args)();
            assert_eq!(s["type"], "object", "{}", x.name);
            assert!(x.about.len() > 20, "{}", x.name);
        }
    }

    #[test]
    fn tokens_are_prefixed_random_and_hashed() {
        let a = new_agent_token();
        let b = new_agent_token();
        assert!(a.starts_with("mba_") && a.len() > 40);
        assert_ne!(a, b);
        assert_ne!(token_hash(&a), token_hash(&b));
        assert_eq!(token_hash(&a), token_hash(&a));
    }

    #[test]
    fn calc_cites_resolve_through_their_inputs() {
        let mut out = vec![];
        leaf_cites(
            &json!({"calc": "a/b", "inputs": {"a": {"evidence": "x"}, "b": {"calc": "c", "inputs": {"c": {"claim": 3}}}}}),
            &mut out,
        );
        assert_eq!(out, vec![json!({"evidence": "x"}), json!({"claim": 3})]);
    }

    #[test]
    fn the_traded_mint_is_the_non_sol_side() {
        let sol = "So11111111111111111111111111111111111111112";
        assert_eq!(traded_mint("T", sol), "T");
        assert_eq!(traded_mint(sol, "T"), "T");
    }
}
