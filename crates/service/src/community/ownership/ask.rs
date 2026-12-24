//! Ask's lookup `ownership(mint, at?)` (one-line hooks in `ask::tools`,
//! `ask::engine` and `ask::answer`): the coin's map as the model reads it
//! (the measures, the largest entities with the links joining them, wallets
//! shortened) and a series a bubble map is drawn from (`chart_from`: the
//! nodes, entities and links come from the lookup itself, never from the
//! model's numbers, under the evidence contract).

use serde_json::{Value, json};

use super::serve::{self, Answer, At, OwnError, Who};
use crate::community::ask::tools::{self, Ctx, Miss, Out, Tool};
use crate::community::ask::viral::short;

pub const TOOL: Tool = Tool {
    name: "ownership",
    about: "Who really owns a coin, by its mint (or graduate pool), from Solana alone (the ownership map, ownership/1): its holders (pools, curves, burns and programs set aside), joined into entities by links that transactions prove: the same funder (first SOL), transfers of the coin between them, the same fee payer, getting it in one transaction or slot, identical balances (a split supply), and the creator. Two views: strict (certain links only) and likely. Gives the largest entity's share against the largest single wallet's, how many entities hold half, the effective number of holders, how much of the supply was analysed and set aside, and the largest entities with the links joining them. `at`: graduation, 15m, 1h or 6h for a graduate's stored snapshot (default: the latest; a new map takes a few seconds and a few a day). A bubble map can be drawn from it (```chart {\"type\": \"bubbles\", \"from\": \"eN\"}). Wallets are shortened. Report links as facts about transactions, never who anyone is; never call it a scam.",
    can: "Who really owns a coin: its holders joined into entities by what Solana shows (same funder, transfers, bundles, split supply, the creator), with a bubble map",
    schema: || {
        json!({"type": "object", "properties": {
            "mint": {"type": "string", "description": "The coin's mint (or its graduate pool)."},
            "at": {"type": "string", "enum": ["latest", "graduation", "15m", "1h", "6h"]}},
            "required": ["mint"], "additionalProperties": false})
    },
};

pub fn has(name: &str) -> bool {
    name == TOOL.name
}

pub fn step_words() -> &'static str {
    "Mapping who owns the coin"
}

/// Nodes a bubble map draws at most (the largest holders).
pub const MAP_NODES: usize = 40;
/// Entities the model reads.
pub const MODEL_ENTITIES: usize = 8;

/// The map as the model reads it: shortened wallets, words built in code.
pub fn body_of(doc: &Value) -> Value {
    let m = &doc["measures"];
    let entities: Vec<Value> = doc["entities"]["likely"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MODEL_ENTITIES)
        .map(|e| {
            json!({
                "entity": e["id"], "wallets": e["size"], "pct_of_supply": e["pct"],
                "estimated_pct": e.get("estimated_pct"),
                "joined_by": e["links"], "creator_in_it": e["creator"], "words": e["words"],
                "largest_wallets": e["wallets"].as_array().into_iter().flatten().take(3)
                    .filter_map(|w| w.as_str().map(short)).collect::<Vec<_>>(),
            })
        })
        .collect();
    let mut by_type = serde_json::Map::new();
    for l in doc["links"].as_array().into_iter().flatten() {
        let k = format!(
            "{} ({})",
            l["type"].as_str().unwrap_or(""),
            l["strength"].as_str().unwrap_or("")
        );
        let n = by_type.get(&k).and_then(Value::as_u64).unwrap_or(0) + 1;
        by_type.insert(k, json!(n));
    }
    let measure = |x: &Value| {
        json!({"largest_pct": x["top1_pct"], "largest_5_pct": x["top5_pct"], "largest_10_pct": x["top10_pct"],
               "how_many_hold_half": x["nakamoto"], "effective_holders": x["effective_holders"], "gini": x["gini"]})
    };
    json!({
        "found": true,
        "headline": doc["words"]["headline"],
        "notes": doc["words"]["notes"],
        "snapshot": {"stage": doc["stage"], "slot": doc["slot"], "at": doc["at"]},
        "wallets": measure(&m["wallets"]),
        "entities_likely": measure(&m["likely"]),
        "entities_strict": measure(&m["strict"]),
        "gap": {"largest_wallet_pct": m["gap"]["largest_wallet_pct"],
                "largest_entity_pct": m["gap"]["largest_entity_pct"], "points": m["gap"]["points"]},
        "coverage": {"analysed_pct_of_what_people_hold": m["coverage"]["listed_pct"],
                     "traced_pct": m["coverage"]["traced_pct"],
                     "set_aside_pct": m["coverage"]["set_aside_pct"],
                     "set_aside": doc["set_aside"]["by_kind"]},
        "holders": {"listed_every_account": doc["holders"]["complete"], "wallets": doc["holders"]["persons"],
                    "traced": doc["trace"]["traced"], "depth": doc["trace"]["depth"]},
        "creator": doc["creator"].as_object().map(|c| json!({
            "wallet": c.get("wallet").and_then(|w| w.as_str()).map(short),
            "holds_pct": c.get("holds_pct"), "launch_service": c.get("launch_service")})),
        "largest_entities": entities,
        "links_by_type": by_type,
        "changes": doc.get("changes").map(|c| c["words"].clone()),
        "note": "Shares are of the coin's whole supply. A link is a fact about Solana transactions (who sent whom SOL or the coin, who paid, what landed together), not proof of who anyone is: an exchange funds many people. strict uses certain links only; likely adds patterns that usually mean one owner.",
    })
}

/// The bubble map's series: the largest holders (shortened), their
/// entities in both views, and the links between them with one transaction
/// each.
pub fn series_of(doc: &Value) -> Value {
    let list: Vec<&Value> = doc["holders"]["list"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MAP_NODES)
        .collect();
    let entity_of = |view: &str, w: &str| -> Option<String> {
        doc["entities"][view].as_array()?.iter().find_map(|e| {
            e["wallets"]
                .as_array()?
                .iter()
                .any(|x| x.as_str() == Some(w))
                .then(|| e["id"].as_str().unwrap_or("").to_string())
        })
    };
    let ids: std::collections::HashMap<&str, String> = list
        .iter()
        .enumerate()
        .filter_map(|(i, h)| Some((h["wallet"].as_str()?, format!("n{}", i + 1))))
        .collect();
    let nodes: Vec<Value> = list
        .iter()
        .filter_map(|h| {
            let w = h["wallet"].as_str()?;
            Some(json!({
                "id": ids.get(w)?,
                "label": short(w),
                "pct": h["pct"],
                "kind": h["kind"],
                "name": h["label"]["name"],
                "creator": h["role"] == "creator",
                "likely": entity_of("likely", w),
                "strict": entity_of("strict", w),
            }))
        })
        .collect();
    let links: Vec<Value> = doc["links"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| {
            let (a, b) = (ids.get(l["a"].as_str()?)?, ids.get(l["b"].as_str()?)?);
            Some(json!({
                "a": a, "b": b, "type": l["type"], "strength": l["strength"],
                "tx": l["txs"][0], "words": l["words"],
            }))
        })
        .collect();
    let entities = |view: &str| -> Vec<Value> {
        doc["entities"][view]
            .as_array()
            .into_iter()
            .flatten()
            .take(12)
            .map(|e| {
                json!({"id": e["id"], "pct": e["pct"], "estimated_pct": e.get("estimated_pct"),
                            "size": e["size"], "words": e["words"]})
            })
            .collect()
    };
    json!({
        "kind": "bubbles",
        "unit": "pct",
        "mint": doc["mint"],
        "nodes": nodes,
        "links": links,
        "entities": {"likely": entities("likely"), "strict": entities("strict")},
        "coverage_pct": doc["measures"]["coverage"]["listed_pct"],
        "sources": ["solana"],
    })
}

/// A chart drawn from this lookup's series (`None` for another lookup's).
pub fn chart_from(v: &Value, kind: &str, s: &Value, out: &Value) -> Option<Result<Value, String>> {
    if s["kind"] != "bubbles" {
        return None;
    }
    if kind != "bubbles" {
        return Some(Err(
            "only a bubble map can be drawn from the ownership lookup".into(),
        ));
    }
    let nodes = s["nodes"].as_array().filter(|n| n.len() >= 2);
    let Some(nodes) = nodes else {
        return Some(Err("a bubble map needs at least two holders".into()));
    };
    let mut c = out.clone();
    c["type"] = json!("bubbles");
    c["unit"] = json!("pct");
    c["view"] = json!(match v["view"].as_str() {
        Some("strict") => "strict",
        _ => "likely",
    });
    c["nodes"] = json!(nodes);
    c["links"] = s["links"].clone();
    c["entities"] = s["entities"].clone();
    c["coverage_pct"] = s["coverage_pct"].clone();
    c["sources"] = json!(["solana"]);
    Some(Ok(c))
}

/// Ask's suggested question (it takes the place of "Who's behind $X?":
/// the same question, answered by the whole map).
pub fn suggested(symbol: Option<&str>) -> String {
    match symbol {
        Some(s) => format!("Who really owns ${s}?"),
        None => "Who really owns this coin?".into(),
    }
}

fn miss(e: OwnError) -> Miss {
    match e {
        OwnError::NotFound(w) => Miss::empty(w),
        OwnError::Failed(_) => Miss::error(e.words()),
        e => Miss::from(e.words()),
    }
}

/// Runs the lookup.
pub async fn run(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let asked = input["mint"]
        .as_str()
        .or(input["coin"].as_str())
        .or(input["pool"].as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if !crate::community::is_address(&asked) {
        return Err("That isn't a Solana address; use find_coin with the symbol first.".into());
    }
    if cx.own(&asked) {
        return Err(crate::community::facts::own().into());
    }
    let at = At::parse(input["at"].as_str()).map_err(Miss::from)?;
    let ask = serve::Ask {
        at,
        depth: None,
        build: true,
        // On an own copy only its owner can ask.
        who: if cx.c.has_token() {
            Who::Visitor(cx.ip.to_string())
        } else {
            Who::Owner
        },
    };
    let d = match serve::get(cx.svc, cx.c, &asked, ask).await.map_err(miss)? {
        Answer::Ready(d) => d,
        Answer::Building { .. } => {
            return Ok(Out {
                body: json!({"note": "The brain is reading Solana for this coin's ownership map now; ask again in a minute."}),
                kind: "coin",
                reference: None,
                label: "The coin's ownership map".into(),
                series: None,
                outcome: tools::TOO_LITTLE,
                coins: vec![],
            });
        }
    };
    let reference = d.pool.clone().or(Some(d.mint.clone()));
    let mut body = body_of(&d.doc);
    tools::humanize(&mut body, cx.now);
    Ok(Out {
        body,
        kind: if d.pool.is_some() { "coin" } else { "check" },
        reference: reference.clone(),
        label: "The coin's ownership map".into(),
        series: Some(series_of(&d.doc)),
        outcome: tools::FOUND,
        coins: reference.into_iter().collect(),
    })
}
