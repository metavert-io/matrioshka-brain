//! Ask's `culture_vs_pump {tag?, days?, limit?}` (one of the narrative
//! lookups, `narratives_ui::ask`): "did culture or Pump move first on
//! #tag?" with a tag, "which narratives match culture right now?" without.
//!
//! Only fields written in code reach the model (threat model TM-87,
//! SEC-G2): numbers, hours, enums said in fixed words, source names, tag
//! labels (active tags only, TM-68; through the name filter). No trend
//! title, no phenomenon line, no order-of-events sentence (they quote
//! outside titles), no description. A narrative whose coins had no real
//! buyers in the window is never compared: with a tag the lookup says so
//! and nothing about its culture; without one it isn't listed.
//!
//! The same narratives as the page ([`super::leveled`]): while no cultural
//! narrative can be compared it compares the big narratives, says so
//! (`level`, `level_words`: the real reason) and answers about a big
//! narrative by its tag.

use serde_json::{Value, json};

use super::big::{self, Reason};
use super::{Data, FORMULA_SHORT, First, NOT_SHOWN, Narrative, PAGE};
use crate::community::ask::tools::{self, Ctx, EMPTY, FOUND, Miss, Out, Tool, internal};
use crate::community::culture::sources;
use crate::community::names;
use mb_store::community_cvp as store;
use mb_store::community_cvp::Layer;
use mb_store::community_narratives_ui as nui;

pub const NAME: &str = "culture_vs_pump";

pub const TOOL: Tool = Tool {
    name: NAME,
    about: "Culture against Pump, from the culture radar's links between outside trends (Google Trends, Wikipedia, Bluesky, news counted by GDELT, Polymarket, Kalshi, CoinGecko's trending list) and Pump's cultural narratives, over the last N days (1 to 28, default 7); while no cultural narrative can be compared it compares the big narratives instead, as the page does (`level` says which, `level_words` why). With a tag (\"did culture or Pump move first on #pope-leo?\"): which came first as the radar saw it and by how many hours (not known when its first coin came before the radar was reading), the outside sources that showed it and on how many days, the people who took part on Pump and its graduations, how often each of those sources has come first before (counts, a percentage only from 20 judged), and its culture match. Without a tag (\"which narratives match culture right now?\"): cultural narratives ranked by culture match (0 to 100, worked out in code from how strongly and how early culture moved against the people taking part on Pump; its parts and formula included), each with which came first and its quadrant (both hot, Pump alone, fading). Only narratives whose coins had real buyers are compared; never name or guess at anything trending in culture without Pump coins. Facts about the past, never a tip or a prediction; link the page as [Culture vs Pump](#/narratives/culture).",
    can: "Whether culture or Pump moved first on a narrative, and which narratives match culture right now",
    schema: || {
        json!({"type": "object", "properties": {
            "tag": {"type": "string", "maxLength": 60, "description": "A cultural tag's slug (with or without #), label or another name (a big narrative's while the page compares big narratives); leave it out for the narratives that match culture best."},
            "days": {"type": "integer", "minimum": 1, "maximum": 28},
            "limit": {"type": "integer", "minimum": 1, "maximum": 15}},
            "additionalProperties": false})
    },
};

/// Plain words while it runs.
pub const STEP: &str = "Setting culture against Pump";

fn label(t: &mb_store::community_narratives::Tag) -> String {
    names::shown(&crate::community::ask::clean(&t.label, 24)).into_owned()
}

/// Hours apart, when there is an order to say.
fn hours_apart(n: &Narrative) -> Option<f64> {
    match n.first {
        Some(First::Culture | First::Pump | First::Together) => n
            .order
            .as_ref()
            .and_then(|o| o.lead_hours)
            .map(|l| (l.abs() * 10.0).round() / 10.0),
        _ => None,
    }
}

fn first_words(n: &Narrative) -> &'static str {
    n.first
        .map(First::words)
        .unwrap_or("not worked out yet (the radar works it out every hour)")
}

fn parts(n: &Narrative) -> Value {
    super::match_json(n)["parts"].clone()
}

fn quadrant(n: &Narrative) -> Value {
    json!(n.quadrant.and_then(super::quadrant_words))
}

pub async fn run(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let days = match &input["days"] {
        Value::Null => 7,
        d => d
            .as_i64()
            .filter(|d| (1..=28).contains(d))
            .ok_or("days: 1 to 28")?,
    };
    let limit = input["limit"].as_u64().unwrap_or(8).clamp(1, 15) as usize;
    let tag = input["tag"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let (d, reason) = super::leveled(cx.svc, days, cx.now)
        .await
        .map_err(internal)?;
    match tag {
        Some(q) => one(cx, &d, reason, q).await,
        None => Ok(list(cx, &d, reason, limit)),
    }
}

/// The formula in short at the data's level.
fn formula(d: &Data) -> &'static str {
    match d.layer {
        Layer::Culture => FORMULA_SHORT,
        Layer::Big => big::FORMULA_SHORT,
    }
}

/// Which narratives are compared and, by big narrative, why.
fn level(body: &mut Value, d: &Data, reason: Option<Reason>) {
    body["level"] = json!(d.layer.key());
    body["level_words"] = json!(reason.map(Reason::words));
}

fn list(cx: &Ctx<'_>, d: &Data, reason: Option<Reason>, limit: usize) -> Out {
    let all: Vec<&Narrative> = d.plotted().collect();
    let shown: Vec<&Narrative> = all.iter().take(limit).copied().collect();
    let rows: Vec<Value> = shown
        .iter()
        .map(|n| {
            json!({
                "narrative": label(&n.tag),
                "slug": n.tag.slug,
                "under": n.big.as_ref().map(label),
                "culture_match": n.score,
                "parts": parts(n),
                "which_came_first": first_words(n),
                "hours_apart": hours_apart(n),
                "culture_source_days": n.heat,
                "culture_sources": n.by_source.keys().map(|s| sources::label(s)).collect::<Vec<_>>(),
                "people": n.w.participation,
                "graduated": n.w.graduations,
                "coins": n.w.coins,
                "quadrant": quadrant(n),
                "page": format!("#/narratives/{}", n.tag.slug),
            })
        })
        .collect();
    let mut body = json!({
        "days": d.days,
        "culture_match_means": formula(d),
        "radar_started_at": d.since.map(|s| s.timestamp_millis()),
        "times_are": "when the radar first saw each signal",
        "narratives": rows,
        "more": all.len().saturating_sub(limit),
        "not_compared": NOT_SHOWN,
        "page": PAGE,
    });
    level(&mut body, d, reason);
    tools::humanize(&mut body, cx.now);
    // A bar chart may be drawn from the scores (2 to 24 bars).
    let series = (shown.len() >= 2).then(|| {
        json!({"kind": "bars", "xKey": "narrative", "stacked": false,
               "series": [{"key": "score", "label": "Culture match"}],
               "rows": shown.iter().map(|n| json!({"narrative": label(&n.tag), "score": n.score})).collect::<Vec<_>>()})
    });
    Out {
        outcome: if shown.is_empty() { EMPTY } else { FOUND },
        body,
        kind: "narrative",
        // The page's address under the narratives (`#/narratives/culture`).
        reference: Some("culture".into()),
        label: format!(
            "Culture vs Pump, last {} {}",
            d.days,
            if d.days == 1 { "day" } else { "days" }
        ),
        series,
        coins: vec![],
    }
}

async fn one(cx: &Ctx<'_>, d: &Data, reason: Option<Reason>, q: &str) -> Result<Out, Miss> {
    let pg = &cx.svc.store.pg;
    let Some(slug) = nui::find_tag(pg, q).await.map_err(internal)? else {
        return Err(Miss::empty(
            "No narrative tag goes by that name; narratives_now lists them.",
        ));
    };
    let Some(t) = mb_store::community_narratives::tag(pg, &slug)
        .await
        .map_err(internal)?
        .filter(|t| t.status == "active")
    else {
        return Err(Miss::empty("No narrative tag goes by that name."));
    };
    let name = label(&t);
    // Only a narrative of the level the page compares now (review F8).
    match (d.layer, t.kind.as_str()) {
        (Layer::Culture, "culture") => {}
        (Layer::Big, "big") if t.slug != big::OTHER => {}
        (Layer::Big, "big") => {
            return Err(Miss::empty(format!(
                "{name} holds the coins that fit no other big narrative, so culture_vs_pump doesn't set culture against Pump for it."
            )));
        }
        (Layer::Culture, _) => {
            return Err(format!(
                "{name} is a big narrative; culture_vs_pump compares cultural tags (leave the tag out for the narratives that match culture best)."
            )
            .into());
        }
        (Layer::Big, _) => {
            let parent = match t.parent.as_deref() {
                Some(p) => mb_store::community_narratives::tag(pg, p)
                    .await
                    .map_err(internal)?,
                None => None,
            };
            let under = parent
                .map(|b| format!(" (ask about its big narrative, {})", label(&b)))
                .unwrap_or_default();
            return Err(Miss::empty(format!(
                "{} So culture_vs_pump doesn't set culture against Pump for {name} on its own{under}; leave the tag out for the big narratives that match culture best.",
                reason.unwrap_or(Reason::Pending).words()
            )));
        }
    }
    // Real buyers first: without them nothing about its culture is said.
    let Some(n) = d.get(&slug) else {
        return Err(Miss::empty(format!(
            "No coins with real buyers carry {name} in the last {} days, so the brain doesn't set culture against Pump for it.",
            d.days
        )));
    };
    let recs = match store::latest_sources(pg).await.map_err(internal)? {
        Some((_, s, _)) => super::records(&s),
        None => vec![],
    };
    let o = n.order.as_ref();
    let by_source: Vec<Value> = n
        .by_source
        .iter()
        .map(|(s, days)| {
            json!({
                "source": sources::label(s),
                "days": days,
                "came_first_before": recs.iter().find(|r| r["source"] == s.as_str()).map(|r| r["words"].clone())
                    .unwrap_or_else(|| json!("nothing judged yet")),
            })
        })
        .collect();
    let mut body = json!({
        "narrative": name,
        "slug": slug,
        "under": n.big.as_ref().map(label),
        "days": d.days,
        "which_came_first": first_words(n),
        "hours_apart": hours_apart(n),
        "first_outside_source": match n.first {
            Some(First::Culture | First::Pump | First::Together) => o.and_then(|o| o.culture_source.as_deref()).map(sources::label),
            _ => None,
        },
        "first_outside_signal_at": o.and_then(|o| o.culture_at).map(|t| t.timestamp_millis()),
        "first_coin_at": o.and_then(|o| o.pump_at).map(|t| t.timestamp_millis()),
        "radar_started_at": d.since.map(|s| s.timestamp_millis()),
        "times_are": "when the radar first saw each signal",
        "culture": {"source_days": n.heat, "by_source": by_source},
        "pump": {"people": n.w.participation, "creators": n.w.creators, "first_hour_buyers": n.w.buyers,
                 "graduated": n.w.graduations, "coins": n.w.coins},
        "culture_match": n.score,
        "parts": parts(n),
        "culture_match_means": formula(d),
        "quadrant": quadrant(n),
        "page": format!("#/narratives/{slug}"),
        "all": PAGE,
    });
    level(&mut body, d, reason);
    tools::humanize(&mut body, cx.now);
    let series = (n.by_source.len() >= 2).then(|| {
        json!({"kind": "bars", "xKey": "source", "stacked": false, "unit": "count",
               "series": [{"key": "days", "label": "Days it showed it"}],
               "rows": n.by_source.iter().map(|(s, d)| json!({"source": sources::label(s), "days": d})).collect::<Vec<_>>()})
    });
    Ok(Out {
        outcome: FOUND,
        body,
        kind: "narrative",
        reference: Some(slug.clone()),
        label: format!("Culture vs Pump on {name}"),
        series,
        coins: vec![],
    })
}
