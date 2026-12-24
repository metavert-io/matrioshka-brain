//! The JSON Schema of an `ownership/1` document (draft 2020-12), served at
//! `GET /api/v1/ownership/schema.json`. docs/ownership-1.md explains each
//! field and how to recompute it; a test holds the model's documents to it.

use serde_json::{Value, json};

use super::model::{FORMAT, LINK_TYPES};

pub const ID: &str = "https://pump-matrioshka.metavert.io/api/v1/ownership/schema.json";

fn pct() -> Value {
    json!({"type": "number", "minimum": 0, "maximum": 100})
}

fn raw() -> Value {
    json!({"type": "string", "pattern": "^[0-9]+$", "description": "A raw token amount (no decimals applied), as a string."})
}

fn address() -> Value {
    json!({"type": "string", "pattern": "^[1-9A-HJ-NP-Za-km-z]{32,44}$"})
}

fn measures() -> Value {
    json!({
        "type": "object",
        "required": ["counted", "top1_pct", "top5_pct", "top10_pct", "nakamoto", "effective_holders", "gini"],
        "properties": {
            "counted": {"type": "integer", "minimum": 0, "description": "Wallets or entities measured (people only)."},
            "top1_pct": pct(), "top5_pct": pct(), "top10_pct": pct(),
            "nakamoto": {"type": ["integer", "null"], "minimum": 1,
                "description": "The fewest of them holding more than half of what people hold (the supply less what is set aside); null when the listed ones together don't."},
            "nakamoto_at_least": {"type": ["integer", "null"]},
            "effective_holders": {"type": "number", "minimum": 0,
                "description": "1 / HHI, HHI = the sum of squared shares of what people hold; the unlisted rest counted as spread out."},
            "gini": {"type": "number", "minimum": 0, "maximum": 1},
        }
    })
}

fn trace_state() -> Value {
    json!({"enum": ["known", "busy", "none", "unread"]})
}

fn holders() -> Value {
    json!({
        "type": "object",
        "required": ["source", "complete", "accounts", "wallets", "persons", "list", "rest", "unlisted"],
        "properties": {
            "source": {"enum": ["getProgramAccountsV2", "getTokenLargestAccounts"]},
            "complete": {"type": "boolean", "description": "Every token account of the mint was listed."},
            "accounts": {"type": "integer"},
            "wallets": {"type": "integer"},
            "persons": {"type": "integer"},
            "classified": {"type": "integer", "description": "Owners whose own accounts were read for labels (the largest first)."},
            "list": {"type": "array", "items": {
                "type": "object",
                "required": ["rank", "wallet", "accounts", "amount", "pct", "kind", "traced"],
                "properties": {
                    "rank": {"type": "integer", "minimum": 1},
                    "wallet": address(),
                    "accounts": {"type": "array", "items": address()},
                    "amount": raw(),
                    "pct": pct(),
                    "kind": {"enum": ["person", "pool", "bonding_curve", "burn", "locker", "program"]},
                    "label": {"type": "object", "required": ["name", "source"]},
                    "role": {"const": "creator"},
                    "traced": {"type": "boolean"},
                    "funding": {"type": "object", "required": ["state"], "properties": {
                        "state": trace_state(), "from": address(), "tx": {"type": "string"},
                        "slot": {"type": "integer"}, "at": {"type": "integer"}}},
                    "acquired": {"type": "object", "required": ["state"], "properties": {
                        "state": trace_state(), "tx": {"type": "string"}, "slot": {"type": "integer"},
                        "at": {"type": "integer"}, "how": {"enum": ["buy", "transfer", "other"]},
                        "from": {"type": ["string", "null"]}, "payer": {"type": "string"}}},
                }
            }},
            "rest": {"type": "object", "required": ["wallets", "amount", "pct"]},
            "unlisted": {"type": "object", "required": ["amount", "pct"],
                         "description": "Supply in accounts the list didn't reach (only when not complete)."},
        }
    })
}

fn links() -> Value {
    json!({"type": "array", "items": {
        "type": "object",
        "required": ["a", "b", "type", "strength", "txs", "words"],
        "properties": {
            "a": address(), "b": address(),
            "type": {"enum": LINK_TYPES},
            "strength": {"enum": ["certain", "likely"]},
            "via": address(),
            "how": {"enum": ["funded", "sent", "paid", "same_tx", "funded_by", "sent_by", "paid_by", "same_slot"],
                    "description": "For creator links (the creator is always `a`): funded, sent, paid, same_tx (the creator to `b`); funded_by, sent_by, paid_by (`b` to the creator); same_slot (bought in one slot, different transactions: likely)."},
            "txs": {"type": "array", "items": {"type": "string"}, "maxItems": 5},
            "words": {"type": "string"},
        }
    }})
}

/// The schema.
pub fn schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": ID,
        "title": "ownership/1",
        "description": "Who owns an SPL token at a slot: holders (non-person holders labelled and set aside), typed links between holders with the transactions that prove them, entities in a strict view (certain links) and a likely view (certain and likely links), and concentration measures over wallets and entities. Everything comes from Solana; docs/ownership-1.md is the algorithm.",
        "type": "object",
        "required": ["format", "mint", "token_program", "decimals", "supply", "slot", "at", "stage", "depth",
                     "holders", "set_aside", "creator", "links", "entities", "measures", "trace", "words", "params"],
        "properties": {
            "format": {"const": FORMAT},
            "mint": address(),
            "token_program": address(),
            "decimals": {"type": "integer", "minimum": 0, "maximum": 255},
            "supply": raw(),
            "slot": {"type": "integer", "minimum": 1, "description": "The slot the holder list was read at (its answer's context, else the slot read right after it)."},
            "at": {"type": "string", "format": "date-time"},
            "stage": {"enum": ["graduation", "15m", "1h", "6h", "demand"]},
            "depth": {"type": "integer", "minimum": 0, "description": "The largest person holders asked to be traced."},
            "pool": address(),
            "bonding_curve": address(),
            "holders": holders(),
            "set_aside": {"type": "object", "required": ["amount", "pct", "by_kind"]},
            "creator": {"type": ["object", "null"], "required": ["wallet", "coins_seen", "launch_service", "holds_pct", "source"]},
            "links": links(),
            "entities": {"type": "object", "properties": {
                "strict": {"$ref": "#/$defs/entities"},
                "likely": {"$ref": "#/$defs/entities"},
            }},
            "measures": {
                "type": "object",
                "required": ["wallets", "strict", "likely", "gap", "coverage"],
                "properties": {
                    "wallets": measures(), "strict": measures(), "likely": measures(),
                    "gap": {"type": "object", "required": ["largest_wallet_pct", "largest_entity_pct", "points"]},
                    "coverage": {"type": "object", "required": ["listed_pct", "traced_pct", "set_aside_pct", "held_pct"]},
                }
            },
            "trace": {"type": "object", "required": ["depth", "traced", "funders_known", "acquisitions_known", "shared_read", "budget_stopped", "shared"]},
            "changes": {"type": "object", "description": "What changed since the snapshot before (graduates' 15m, 1h and 6h maps)."},
            "reads": {"type": "object", "required": ["calls", "credits", "by_method", "evidence"]},
            "words": {"type": "object", "required": ["headline", "notes"]},
            "params": {"type": "object"},
            "stored": {"type": "object"},
        },
        "$defs": {
            "entities": {"type": "array", "items": {
                "type": "object",
                "required": ["id", "rank", "size", "wallets", "amount", "pct", "creator", "links", "words"],
                "properties": {
                    "id": {"type": "string", "pattern": "^E[0-9]+$"},
                    "rank": {"type": "integer", "minimum": 1},
                    "size": {"type": "integer", "minimum": 1},
                    "wallets": {"type": "array", "items": address(), "maxItems": 200},
                    "amount": raw(),
                    "pct": pct(),
                    "estimated_pct": pct(),
                    "creator": {"type": "boolean"},
                    "links": {"type": "array", "items": {"enum": LINK_TYPES}},
                    "words": {"type": "string"},
                }
            }}
        }
    })
}

/// The keys `doc` lacks that `schema` requires, as paths (a structural
/// check for tests: required keys, `const`, `enum` and types of objects and
/// arrays, following `$ref`s into `$defs`).
pub fn missing(schema: &Value, doc: &Value) -> Vec<String> {
    let mut out = vec![];
    walk(schema, schema, doc, "$", &mut out);
    out
}

fn walk(root: &Value, s: &Value, d: &Value, path: &str, out: &mut Vec<String>) {
    if let Some(r) = s["$ref"].as_str() {
        let name = r.trim_start_matches("#/$defs/");
        return walk(root, &root["$defs"][name], d, path, out);
    }
    if let Some(c) = s.get("const")
        && c != d
    {
        out.push(format!("{path}: not {c}"));
    }
    if let Some(e) = s["enum"].as_array()
        && !e.contains(d)
    {
        out.push(format!(
            "{path}: {d} not one of {}",
            Value::Array(e.clone())
        ));
    }
    let types: Vec<&str> = match &s["type"] {
        Value::String(t) => vec![t.as_str()],
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    };
    if !types.is_empty() {
        let ok = types.iter().any(|t| match *t {
            "object" => d.is_object(),
            "array" => d.is_array(),
            "string" => d.is_string(),
            "integer" => d.is_i64() || d.is_u64(),
            "number" => d.is_number(),
            "boolean" => d.is_boolean(),
            "null" => d.is_null(),
            _ => true,
        });
        if !ok {
            out.push(format!("{path}: not {}", types.join("|")));
            return;
        }
    }
    if let Some(o) = d.as_object() {
        for k in s["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if !o.contains_key(k) {
                out.push(format!("{path}.{k}: missing"));
            }
        }
        if let Some(props) = s["properties"].as_object() {
            for (k, ps) in props {
                if let Some(v) = o.get(k) {
                    walk(root, ps, v, &format!("{path}.{k}"), out);
                }
            }
        }
    }
    if let Some(a) = d.as_array()
        && s.get("items").is_some()
    {
        for (i, v) in a.iter().enumerate() {
            walk(root, &s["items"], v, &format!("{path}[{i}]"), out);
        }
    }
}
