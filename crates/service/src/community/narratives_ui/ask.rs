//! Ask's narrative lookups (item 18), on the narratives core's views:
//!
//! - `narratives_now {days?, kind?, big?, limit?}`: narratives ranked by
//!   who took part (people, not launches), with each one's stage and
//!   survival, and Pump overall to compare;
//! - `coin_narrative {coin}`: what one coin is about, its tags, whether it
//!   claims to be software, and how its narratives are doing;
//! - `narrative {tag}`: one narrative by its tag, label or alias ("Tell me
//!   about #pope-leo"): its description, stage, participation this week and
//!   this month against Pump overall, day by day, its coins, related tags.
//!
//! Every number is from the stored participation (`narrative_stats`); the
//! model only words it. Labels and coin names pass the name filter.
//!
//! Only fields written in code or by a person reach the model here (SEC-G2,
//! TM-87): labels, slugs, stages, counts, the reading's enums; a tag's
//! description and other names only when a person wrote them. A coin's
//! "what it is about" line and a model-made tag's description are model
//! prose steerable by a coin's creator, so they stay on the pages.

use std::collections::HashMap;

use chrono::Duration;
use mb_store::community_narratives::{self as nstore, Tag};
use mb_store::community_narratives_ui as store;
use serde_json::{Value, json};

use crate::Service;
use crate::community::Community;
use crate::community::ask::tools::{self, Ctx, EMPTY, FOUND, Miss, Out, Tool, internal};
use crate::community::names;
use crate::community::narratives::views;

pub const TOOL_NOW: Tool = Tool {
    name: "narratives_now",
    about: "The narratives coins are about, ranked by how many real people took part over the last N days (1 to 28, default 7): people = distinct creators (creators funded by the same wallet count once) plus organic buyers in each coin's first hour after graduating (snipers, same-funder groups and split-supply wallets left out), never launch counts. Each with its coins, how many graduated, how many were alive at 1 hour and 24 hours (alive = its pool kept at least half its starting SOL), and its stage (emerging, growing, peaking, fading, with the numbers behind it); and Pump overall to compare. kind: \"big\" for the big narratives (AI & agents, Politics, Animals…), \"culture\" for cultural tags (\"Pope Leo\", \"Hat Cat\"), or all; big: a big narrative's slug to list only its cultural tags. Use it for \"what narratives are real right now\", \"what's trending on Pump\". by ranks by another measure: volume (SOL traded in the narrative's coins, from GeckoTerminal; it counts every trade, bots and wash trading included: say so whenever you give a volume), pool_sol (SOL still in the pools of its coins that started in the window) or graduations; each narrative also carries its volume, SOL in pools and SOL traded per person. Use by volume for \"which narratives have the most volume this week\". Facts, never a prediction; amounts in SOL, never dollars; link a narrative's page as [its name](#/narratives/SLUG).",
    can: "Which narratives real people are taking part in now, ranked by people rather than launches",
    schema: || {
        json!({"type": "object", "properties": {
            "days": {"type": "integer", "minimum": 1, "maximum": 28},
            "kind": {"type": "string", "enum": ["all", "big", "culture"]},
            "big": {"type": "string", "maxLength": 40, "description": "A big narrative's slug (ai, politics, animals, people, gaming, crypto, events, internet, sports, markets, tech, other)."},
            "limit": {"type": "integer", "minimum": 1, "maximum": 15},
            "by": crate::community::narr_views::ask::by_schema()},
            "additionalProperties": false})
    },
};

pub const TOOL_COIN: Tool = Tool {
    name: "coin_narrative",
    about: "What one coin is about (by its pool or mint), as the brain read it from its name, ticker, description, picture and links: its big narrative and cultural tag, whether it claims to be software, how sure the reading is, its organic first-hour buyers, and how each of its narratives is doing this week (people, coins, stage). Its one-line reading is on its page, not here: link it as [its page](#/check/MINT). The brain reads coins with real trading (graduates, and coins Ask fetched that have a pool). Use it for \"what is this coin about\", \"what narrative is $FOO\".",
    can: "What a coin is about, and how its narrative is doing",
    schema: || {
        json!({"type": "object", "properties": {
            "coin": {"type": "string", "description": "The coin's pool or mint address."}},
            "required": ["coin"], "additionalProperties": false})
    },
};

pub const TOOL_TAG: Tool = Tool {
    name: "narrative",
    about: "One narrative by its tag (\"#pope-leo\", a label like \"Pope Leo\", or another name it goes by): what it is, its stage (emerging, growing, peaking, fading) and why, the people who took part this week and over 28 days (distinct creators plus organic first-hour buyers) against Pump overall, survival at 1 hour and 24 hours against Pump overall, its last 14 days, its newest coins (whether each graduated and how it did), its cultural tags or its big narrative, and for a big narrative the market's sectors it maps to. Use it for \"tell me about #tag\" and questions about one narrative; link its page as [its name](#/narratives/SLUG).",
    can: "Tell you about one narrative: who takes part, how its coins do, its stage",
    schema: || {
        json!({"type": "object", "properties": {
            "tag": {"type": "string", "maxLength": 60, "description": "The tag's slug (with or without #), label or another name."}},
            "required": ["tag"], "additionalProperties": false})
    },
};

/// The lookups in this module.
pub const NAMES: &[&str] = &[
    "narratives_now",
    "coin_narrative",
    "narrative",
    "culture_vs_pump",
];

pub fn has(name: &str) -> bool {
    NAMES.contains(&name)
}

/// Plain words for one of them about to run.
pub fn step_words(name: &str) -> Option<&'static str> {
    Some(match name {
        "narratives_now" => "Reading which narratives people take part in",
        "coin_narrative" => "Reading what the coin is about",
        "narrative" => "Reading the narrative",
        "culture_vs_pump" => crate::community::cvp::ask::STEP,
        _ => return None,
    })
}

/// Who their data comes from.
pub fn sources(name: &str) -> Vec<String> {
    if name == crate::community::cvp::ask::NAME {
        // Pump's side from Solana; CoinGecko's trending list is one of the radar's sources.
        vec!["solana".into(), "coingecko".into()]
    } else if has(name) {
        vec!["solana".into()]
    } else {
        vec![]
    }
}

/// Runs one of them.
pub async fn run(cx: &mut Ctx<'_>, name: &str, input: &Value) -> Result<Out, Miss> {
    match name {
        "narratives_now" => now(cx, input).await,
        "coin_narrative" => coin(cx, input).await,
        "narrative" => tag(cx, input).await,
        "culture_vs_pump" => crate::community::cvp::ask::run(cx, input).await,
        other => Err(format!(
            "There is no lookup called {}.",
            crate::community::ask::clean(other, 30)
        )
        .into()),
    }
}

/// The Ask panel's suggested questions (always three): what's real now, a
/// recent graduate's narrative, the top cultural tag this week (each with a
/// general question in its place when there's no coin or tag to name).
pub async fn suggested(svc: &Service, c: &Community) -> Vec<String> {
    let sym = match crate::community::mind::today(svc, c).await {
        Ok(t) => t["graduated"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|x| {
                x["symbol"]
                    .as_str()
                    .and_then(crate::community::ask::plain_symbol)
            })
            .filter(|s| !names::blocked(s)),
        Err(_) => None,
    };
    let slug = match views::now(svc, 7, c.now()).await {
        Ok(v) => v["narratives"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|n| n["kind"] == "culture")
            .find_map(|n| n["tag"]["slug"].as_str().map(String::from)),
        Err(_) => None,
    };
    vec![
        "What narratives are real right now?".to_string(),
        match sym {
            Some(s) => format!("What is ${s} about?"),
            None => "Which narratives are emerging this week?".into(),
        },
        match slug {
            Some(s) => format!("Tell me about #{s}"),
            None => "Which big narratives had the most people this week?".into(),
        },
    ]
}

fn label(t: &Value) -> String {
    names::shown(&crate::community::ask::clean(
        t["label"].as_str().unwrap_or(""),
        24,
    ))
    .into_owned()
}

fn pct(alive: &Value) -> Value {
    json!({"alive": alive["alive"], "of_known": alive["known"], "alive_pct": alive["alive_pct"]})
}

/// A window's numbers as the model reads them.
fn window(w: &Value) -> Value {
    json!({
        "people": w["participation"], "creators": w["creators"], "first_hour_buyers": w["buyers"],
        "coins": w["coins"], "coins_with_buyers_read": w["coins_read"], "graduated": w["graduations"],
        "alive_at_1h": pct(&w["survival"]["1h"]), "alive_at_24h": pct(&w["survival"]["24h"]),
        "read_later": w["looked_back"]["words"],
    })
}

fn labels_of(tags: &[Tag]) -> HashMap<String, String> {
    tags.iter()
        .map(|t| (t.slug.clone(), names::shown(&t.label).into_owned()))
        .collect()
}

async fn now(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let days = match &input["days"] {
        Value::Null => 7,
        d => d
            .as_i64()
            .filter(|d| (1..=28).contains(d))
            .ok_or("days: 1 to 28")?,
    };
    let kind = input["kind"].as_str().unwrap_or("all");
    if !["all", "big", "culture"].contains(&kind) {
        return Err("kind: all, big or culture".into());
    }
    let big = input["big"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let limit = input["limit"].as_u64().unwrap_or(8).clamp(1, 15) as usize;
    let by = crate::community::narr_views::ask::by_of(input)?;
    let mut v = views::now(cx.svc, days, cx.now).await.map_err(internal)?;
    crate::community::narr_views::measures::ranking(cx.svc, &mut v, by, days, cx.now)
        .await
        .map_err(internal)?;
    let tags = nstore::tags(&cx.svc.store.pg, false)
        .await
        .map_err(internal)?;
    let labels = labels_of(&tags);
    if let Some(b) = big
        && !tags.iter().any(|t| t.kind == "big" && t.slug == b)
    {
        return Err(format!(
            "big: one of {}",
            tags.iter()
                .filter(|t| t.kind == "big")
                .map(|t| t.slug.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
        .into());
    }
    let all: Vec<&Value> = v["narratives"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|n| kind == "all" || n["kind"] == kind)
        .filter(|n| big.is_none_or(|b| n["tag"]["parent"] == b))
        .collect();
    let list: Vec<Value> = all
        .iter()
        .take(limit)
        .map(|n| {
            let mut o = window(n);
            o["narrative"] = json!(label(&n["tag"]));
            o["slug"] = n["tag"]["slug"].clone();
            o["kind"] = json!(if n["kind"] == "big" {
                "big narrative"
            } else {
                "cultural tag"
            });
            if let Some(p) = n["tag"]["parent"].as_str() {
                o["under"] = json!(labels.get(p).cloned().unwrap_or_else(|| p.to_string()));
            }
            o["stage"] = n["stage"]["stage"].clone();
            o["stage_words"] = n["stage"]["words"].clone();
            o["page"] = json!(format!(
                "#/narratives/{}",
                n["tag"]["slug"].as_str().unwrap_or("")
            ));
            crate::community::narr_views::ask::item(&mut o, n);
            o
        })
        .collect();
    let mut body = json!({
        "days": days,
        "people_means": views::PARTICIPATION_WORDS,
        "pump_overall": window(&v["pump"]),
        "narratives": list,
        "more": all.len().saturating_sub(limit),
    });
    crate::community::narr_views::ask::body(&mut body, &v, by);
    tools::humanize(&mut body, cx.now);
    Ok(Out {
        outcome: if list_empty(&body) { EMPTY } else { FOUND },
        body,
        kind: "narratives",
        reference: None,
        label: crate::community::narr_views::ask::label(by, days),
        series: None,
        coins: vec![],
    })
}

fn list_empty(body: &Value) -> bool {
    body["narratives"].as_array().is_none_or(|a| a.is_empty())
}

async fn coin(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let asked = input["coin"]
        .as_str()
        .or(input["pool"].as_str())
        .or(input["mint"].as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if !crate::community::is_address(&asked) {
        return Err("coin: a pool or mint address (find_coin finds one by its symbol).".into());
    }
    if cx.own(&asked) {
        return Err(crate::community::site::tok(
            "The brain leaves MATRIOSHKA, the community's own coin, out of everything it looks at.",
        )
        .into());
    }
    let pg = &cx.svc.store.pg;
    let unread = || {
        Miss::empty(
            "The brain hasn't read what this coin is about. It reads coins with real trading: graduates, and coins Ask fetched that have a pool.",
        )
    };
    let mint = store::mint_of(pg, &asked)
        .await
        .map_err(internal)?
        .ok_or_else(unread)?;
    if cx.own(&mint) {
        return Err(crate::community::site::tok(
            "The brain leaves MATRIOSHKA, the community's own coin, out of everything it looks at.",
        )
        .into());
    }
    let n = views::coin(cx.svc, &mint)
        .await
        .map_err(internal)?
        .ok_or_else(unread)?;
    let (sym, gpool) = store::coin_of(pg, &mint).await.map_err(internal)?;
    let symbol = sym
        .as_deref()
        .and_then(crate::community::ask::plain_symbol)
        .filter(|s| !names::blocked(s));
    let pool = n["pool"].as_str().map(String::from).or(gpool);
    let name = match &symbol {
        Some(s) => format!("${s}"),
        None => crate::community::short_wallet(&mint),
    };
    if n["state"] != "done" {
        return Err(Miss::empty(format!(
            "The brain tried to read what {name} is about but couldn't say (no name or description it could use)."
        )));
    }
    let tags = nstore::tags(pg, false).await.map_err(internal)?;
    let labels = labels_of(&tags);
    let week = nstore::stats_window(pg, cx.now - Duration::days(7), cx.now)
        .await
        .map_err(internal)?;
    let stages = nstore::latest_stages(pg).await.map_err(internal)?;
    let narratives: Vec<Value> = n["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| {
            let slug = t["slug"].as_str().unwrap_or("");
            let w = week.iter().find(|w| w.slug == slug);
            let mut o = json!({
                "narrative": label(t), "slug": slug,
                "kind": if t["parent"].is_null() { "big narrative" } else { "cultural tag" },
                "this_week": w.map(|w| json!({"people": w.participation, "coins": w.coins, "graduated": w.graduations})),
                "stage": stages.get(slug).and_then(|s| s.stage.clone()),
                "stage_words": stages.get(slug).map(|s| s.words.clone()),
                "page": format!("#/narratives/{slug}"),
            });
            if let Some(p) = t["parent"].as_str() {
                o["under"] = json!(labels.get(p).cloned().unwrap_or_else(|| p.to_string()));
            }
            o
        })
        .collect();
    let b = &n["buyers"];
    let mut body = json!({
        "coin": name,
        "mint": mint,
        "narratives": narratives,
        "claims_software": n["claims_software"],
        "how_sure": n["confidence"],
        "first_hour_buyers": if b.is_null() { Value::Null } else {
            json!({"organic": b["organic"], "exact": b["exact"], "snipers": b["snipers"],
                   "same_funder_groups": b["grouped"], "split_supply": b["split"], "note": b["note"]})
        },
        "read_at": n["at"],
        "page": format!("#/check/{mint}"),
        "read_later": n["looked_back"]["words"],
    });
    tools::humanize(&mut body, cx.now);
    let (kind, reference) = match pool {
        Some(p) => ("coin", Some(p)),
        None => ("check", Some(mint.clone())),
    };
    Ok(Out {
        outcome: FOUND,
        body,
        kind,
        coins: reference.clone().into_iter().collect(),
        reference,
        label: format!("What {name} is about"),
        series: None,
    })
}

async fn tag(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let q = input["tag"].as_str().unwrap_or("").trim();
    if q.is_empty() {
        return Err("tag: a tag's slug, label or another name.".into());
    }
    let pg = &cx.svc.store.pg;
    let Some(slug) = store::find_tag(pg, q).await.map_err(internal)? else {
        return Err(Miss::empty(
            "No narrative tag goes by that name; narratives_now lists them.",
        ));
    };
    let Some(v) = views::tag(cx.svc, &slug, cx.now).await.map_err(internal)? else {
        return Err(Miss::empty("No narrative tag goes by that name."));
    };
    let tags = nstore::tags(pg, false).await.map_err(internal)?;
    let labels = labels_of(&tags);
    let t = &v["tag"];
    let name = label(t);
    let (described, named) = store::owner_words(pg, &slug).await.map_err(internal)?;
    let days: Vec<Value> = v["days"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .take(14)
        .map(|d| json!({"day": d["day"], "people": d["participation"], "coins": d["coins"], "graduated": d["graduations"]}))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let coins: Vec<Value> = v["coins"]
        .as_array()
        .into_iter()
        .flatten()
        .take(8)
        .map(|c| {
            let sym = c["symbol"]
                .as_str()
                .and_then(crate::community::ask::plain_symbol)
                .filter(|s| !names::blocked(s))
                .map(|s| format!("${s}"));
            json!({"coin": sym, "pool": c["pool"], "started": c["started_at"],
                   "graduated": c["graduated"], "first_hour_buyers": c["organic_buyers"],
                   "at_1h": c["at_1h"], "at_24h": c["at_24h"], "claims_software": c["claims_software"],
                   "read_later": c["looked_back"]["words"]})
        })
        .collect();
    let related: Vec<String> = v["related"]
        .as_array()
        .into_iter()
        .flatten()
        .take(10)
        .map(label)
        .collect();
    let mut body = json!({
        "narrative": name,
        "slug": slug,
        "kind": if v["kind"] == "big" { "big narrative" } else { "cultural tag" },
        "under": t["parent"].as_str().map(|p| labels.get(p).cloned().unwrap_or_else(|| p.to_string())),
        "description": if described { v["description"].clone() } else { Value::Null },
        "other_names": if named { v["aliases"].clone() } else { Value::Null },
        "stage": v["stage"]["stage"],
        "stage_words": v["stage"]["words"],
        "people_means": views::PARTICIPATION_WORDS,
        "this_week": window(&v["week"]),
        "last_28_days": window(&v["month"]),
        "pump_overall_this_week": window(&v["pump_week"]),
        "pump_overall_28_days": window(&v["pump_month"]),
        "days": days,
        "newest_coins": coins,
        if v["kind"] == "big" { "cultural_tags" } else { "big_narrative" }: related,
        "market_sectors": v["sector"]["categories"],
        "page": format!("#/narratives/{slug}"),
    });
    tools::humanize(&mut body, cx.now);
    let pools: Vec<String> = v["coins"]
        .as_array()
        .into_iter()
        .flatten()
        .take(8)
        .filter_map(|c| c["pool"].as_str().map(String::from))
        .collect();
    Ok(Out {
        outcome: if v["week"]["coins"].as_i64().unwrap_or(0) == 0
            && v["month"]["coins"].as_i64().unwrap_or(0) == 0
        {
            EMPTY
        } else {
            FOUND
        },
        body,
        kind: "narrative",
        reference: Some(slug.clone()),
        label: format!("The {name} narrative"),
        series: None,
        coins: pools,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lookups_are_named_and_described() {
        for t in [TOOL_NOW, TOOL_COIN, TOOL_TAG] {
            assert!(has(t.name), "{}", t.name);
            assert!(step_words(t.name).is_some());
            assert_eq!(sources(t.name), vec!["solana".to_string()]);
            assert_eq!((t.schema)()["type"], "object");
            for w in ["you should", "will moon", "buy ", "sell ", "scam"] {
                assert!(!t.about.to_lowercase().contains(w), "{}: {w}", t.name);
            }
        }
        assert!(!has("my_bags"));
        assert!(step_words("coin").is_none());
    }

    #[test]
    fn windows_read_plainly() {
        let w = json!({"participation": 142, "creators": 4, "buyers": 138, "coins": 6, "coins_read": 5,
                       "graduations": 3, "survival": {"1h": {"alive": 2, "dying": 1, "dead": 3, "known": 6, "alive_pct": 33.3},
                                                       "24h": {"alive": 1, "known": 4, "alive_pct": 25.0}}});
        let o = window(&w);
        assert_eq!(o["people"], 142);
        assert_eq!(o["first_hour_buyers"], 138);
        assert_eq!(
            o["alive_at_1h"],
            json!({"alive": 2, "of_known": 6, "alive_pct": 33.3})
        );
        assert_eq!(o["alive_at_24h"]["alive_pct"], 25.0);
    }
}
