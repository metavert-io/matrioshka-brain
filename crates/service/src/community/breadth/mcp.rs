//! The MCP tool `narrative_breadth` (hooks in `mcp::handle`'s `tools/list`
//! and `mcp::call`): the narratives' breadth for any agent, the same public
//! aggregates as `/api/v1/narratives/…/breadth` and `/rotation` (no key
//! needed; nothing per entity but this week's pseudonymous labels). Listed
//! only when the community feature is on.

use serde_json::{Value, json};

use crate::agent::Actor;
use crate::{Service, ServiceError};

pub const NAME: &str = "narrative_breadth";

/// The tool's definition.
pub fn tool() -> Value {
    json!({
        "name": NAME,
        "description": "How broad Pump's narratives are (breadth/1 aggregates from the ownership maps, ownership/1, and the first-hour buyers): per narrative, how many entities made half of its early buying (Nakamoto coefficient; an entity is wallets linked on chain), the largest entities' shares, effective buyers, people by wallet and by entity, coverage, how often the coins' largest early buyer was linked to the coin's creator, coordinated buying runs. With tag: one narrative in full, adding its early holders' cohorts (snipers, bundlers, flippers, holders, creators' own clusters) against the window before, the coordinated runs (coins, span) and where its early buyers went next week. With rotation: true, the flows between narratives from last week to this week (level big or culture). Facts from Solana; never who anyone is, never a wallet; entity labels are pseudonyms that change every week.",
        "inputSchema": {"type": "object", "properties": {
            "tag": {"type": "string", "description": "A narrative's slug (leave out for every narrative)."},
            "days": {"type": "integer", "minimum": 1, "maximum": 28, "description": "The window (default 7)."},
            "rotation": {"type": "boolean", "description": "The flows between narratives instead."},
            "level": {"type": "string", "enum": ["big", "culture"]}
        }},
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

/// Runs a call (anyone: public aggregates).
pub async fn call(svc: &Service, _actor: &Actor, args: &Value) -> Result<Value, ServiceError> {
    let days = match &args["days"] {
        Value::Null => 7,
        v => v
            .as_i64()
            .filter(|d| (1..=28).contains(d))
            .ok_or_else(|| ServiceError::BadRequest("days is 1 to 28".into()))?,
    };
    let q = super::http::Query {
        days: Some(days),
        level: args["level"].as_str().map(String::from),
    };
    let r = if args["rotation"] == true {
        super::http::rotation_answer(svc, &q).await
    } else if let Some(t) = args["tag"].as_str().filter(|t| !t.trim().is_empty()) {
        super::http::one_answer(svc, t.trim().trim_start_matches('#'), &q).await
    } else {
        super::http::list_answer(svc, &q).await
    };
    r.map_err(|(status, words)| match status {
        400 => ServiceError::BadRequest(words),
        404 => ServiceError::NotFound(words),
        _ => ServiceError::Conflict(words),
    })
}
