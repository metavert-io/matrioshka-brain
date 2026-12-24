//! The MCP tool `ownership` (hooks in `mcp::handle`'s `tools/list` and
//! `mcp::call`): a token's map (`ownership/1`) for any agent. Listed only
//! when the community feature is on. Without a key it answers as a visitor
//! does (`community.ownership.public_depth`, the visitors' caps, all MCP
//! callers without a key counted together); an agent key (`mba_`) counts
//! as a key (deeper maps, its own daily builds); the owner's token has no
//! per-key cap. Developer keys go deeper through `/api/v1/ownership`.

use serde_json::{Value, json};

use super::serve::{self, Answer, Ask, At, Who};
use crate::agent::Actor;
use crate::{Service, ServiceError};

pub const NAME: &str = "ownership";

/// The tool's definition.
pub fn tool() -> Value {
    json!({
        "name": NAME,
        "description": "Who really owns a Solana token (ownership/1): its holders at a slot with pools, curves, burns and programs set aside; typed links between holders with the transactions that prove them (common_funder, token_transfer, fee_payer, bundle, split, creator; each certain or likely); entities in a strict view (certain links) and a likely view; measures over wallets and entities (top-1/5/10 share, Nakamoto coefficient, effective number of holders, Gini, the wallet-vs-entity gap, coverage). Facts from Solana only; links are never claims about who anyone is. Schema: /api/v1/ownership/schema.json. A new map takes a few seconds; while it is built the answer says building (call again).",
        "inputSchema": {"type": "object", "properties": {
            "mint": {"type": "string", "description": "The token's mint (or a graduate's PumpSwap pool)."},
            "at": {"type": "string", "description": "graduation, 15m, 1h, 6h (a graduate's stored snapshot), a slot number, or latest (default)."},
            "depth": {"type": "integer", "minimum": 0, "maximum": 50, "description": "Largest holders traced (default 20; deeper needs a key)."},
            "view": {"type": "string", "enum": ["strict", "likely", "both"]}
        }, "required": ["mint"]},
        "annotations": {"readOnlyHint": true}
    })
}

/// `tools/list`'s tools with this one added when the feature is on.
pub fn with(svc: &Service, mut tools: Value) -> Value {
    if svc.dev.community().is_some()
        && let Some(a) = tools.as_array_mut()
    {
        a.push(tool());
    }
    tools
}

/// Runs a call.
pub async fn call(svc: &Service, actor: &Actor, args: &Value) -> Result<Value, ServiceError> {
    let Some(c) = svc.dev.community() else {
        return Err(ServiceError::NotFound(
            "ownership maps are off on this brain".into(),
        ));
    };
    let who = match actor {
        Actor::Owner => Who::Owner,
        Actor::Agent { name, .. } => Who::Key(format!("agent.{name}")),
        // An own copy's owner needs no token on their computer.
        Actor::Public
            if crate::community::access::is_owner(
                svc,
                &c,
                &crate::community::forensics::mcp::headers(),
            ) =>
        {
            Who::Owner
        }
        Actor::Public => Who::Visitor("mcp".into()),
    };
    let at = At::parse(args["at"].as_str()).map_err(ServiceError::BadRequest)?;
    let depth = match &args["depth"] {
        Value::Null => None,
        v => Some(
            v.as_u64()
                .ok_or_else(|| ServiceError::BadRequest("depth is a whole number".into()))?
                as usize,
        ),
    };
    let view = match args["view"].as_str() {
        None | Some("both") => None,
        Some(v @ ("strict" | "likely")) => Some(v),
        Some(_) => {
            return Err(ServiceError::BadRequest(
                "view is strict, likely or both".into(),
            ));
        }
    };
    // Making a new map spends the owner's Solana key: on an own copy that is
    // the owner's to start, or a key's they gave out.
    let build = c.has_token() || !matches!(who, Who::Visitor(_));
    let ask = Ask {
        at,
        depth,
        build,
        who,
    };
    match serve::get(svc, &c, args["mint"].as_str().unwrap_or(""), ask).await {
        Ok(Answer::Ready(d)) => Ok(serve::shaped(&d, view)),
        Ok(Answer::Building { retry_s }) => {
            Ok(json!({"format": super::model::FORMAT, "state": "building",
            "retry_after": retry_s, "message": "The map is being built from Solana now; call again in a few seconds."}))
        }
        Err(e) => Err(match e.status() {
            400 | 422 => ServiceError::BadRequest(e.words()),
            401 => ServiceError::Scope(e.words()),
            404 => ServiceError::NotFound(e.words()),
            429 | 503 => ServiceError::OverBudget(e.words()),
            _ => ServiceError::Conflict(e.words()),
        }),
    }
}
