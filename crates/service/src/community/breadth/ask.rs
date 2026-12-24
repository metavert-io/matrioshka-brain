//! Ask's breadth lookups (item 15):
//!
//! - `narrative_breadth {tag, days?}`: "Who's moving #AI?", "Is #HatCat
//!   broad or a few big players?": how many entities made half of its early
//!   buying, the largest entities' shares, effective buyers, people by
//!   wallet and by entity, the cohorts (snipers, bundlers, flippers,
//!   holders, creators' own clusters) and what moved, coordinated buying
//!   (how many runs, the largest), how often the largest early buyer was
//!   linked to the coin's creator, coverage.
//! - `narrative_rotation {tag?, level?}`: "Where did #MooDeng's buyers go?":
//!   where a narrative's early buyers of last week were early this week
//!   (flows of at least `community.breadth.flow_min` entities), or the
//!   largest flows between narratives.
//!
//! Only numbers, fixed words and tag labels (active tags, through the name
//! filter) reach the model: never a wallet, never an entity's label, no
//! list of anyone to follow (threat model TM-87, SEC-G2).
//!
//! Both answer from the job's latest world (never building one) and follow
//! `community.breadth.on` as the routes do: off, they say so and no
//! question about them is suggested.

use serde_json::{Value, json};

use super::{Cfg, model, views};
use crate::community::ask::tools::{
    self, Ctx, EMPTY, FOUND, Miss, Out, TOO_LITTLE, Tool, internal,
};
use crate::community::names;
use mb_store::community_narratives::{self as nstore, Tag};
use mb_store::community_narratives_ui as nui;

pub const NAME_BREADTH: &str = "narrative_breadth";
pub const NAME_ROTATION: &str = "narrative_rotation";

pub const TOOL_BREADTH: Tool = Tool {
    name: NAME_BREADTH,
    about: "How broad one narrative's early buying is, over the last N days (1 to 28, default 7), from the ownership maps and the first-hour buyers: how many entities made half of it (the Nakamoto coefficient; an entity is wallets linked on chain: shared funders, transfers, fee payers, one transaction or slot, the same wallet across coins), the largest entities' shares, the effective number of buyers, the people taking part counted by wallet and by entity, the early holders' cohorts (snipers, bundlers, flippers, holders, creators' own clusters) with their share and how it moved against the window before, coordinated buying (one entity's traced buys into many of its coins within minutes), how often the coins' largest early buyer was linked to the coin's creator, and how many of its coins have ownership maps. Use it for \"who's moving #tag\", \"is #tag broad or a few big players\". Never say who anyone is, never name a wallet or suggest following anyone, never call it manufactured or say why anyone bought; link its page as [its name](#/narratives/SLUG).",
    can: "How broad a narrative's buying is: how many entities made half of it, its cohorts, coordinated buying",
    schema: || {
        json!({"type": "object", "properties": {
            "tag": {"type": "string", "maxLength": 60, "description": "The tag's slug (with or without #), label or another name."},
            "days": {"type": "integer", "minimum": 1, "maximum": 28}},
            "required": ["tag"], "additionalProperties": false})
    },
};

pub const TOOL_ROTATION: Tool = Tool {
    name: NAME_ROTATION,
    about: "Where narratives' early buyers went from last week to this week (each week the last 7 days and the 7 before): with a tag (\"where did #moo-deng's buyers go?\"), of the entities early in its coins last week, how many were early in it again, in which other narratives (each flow only with enough entities that none singles out a few), and in none; and which narratives its buyers this week came from. Without a tag, the largest flows between big narratives (level big) or cultural ones (level culture). Aggregates of entities (wallets linked on chain), never who. Link narratives as [their name](#/narratives/SLUG).",
    can: "Where a narrative's buyers went next: the flows between narratives week to week",
    schema: || {
        json!({"type": "object", "properties": {
            "tag": {"type": "string", "maxLength": 60, "description": "The tag's slug (with or without #), label or another name; leave it out for the largest flows."},
            "level": {"type": "string", "enum": ["big", "culture"]}},
            "additionalProperties": false})
    },
};

/// The lookups here.
pub const NAMES: &[&str] = &[NAME_BREADTH, NAME_ROTATION];

pub fn has(name: &str) -> bool {
    NAMES.contains(&name)
}

/// Plain words for one about to run.
pub fn step_words(name: &str) -> Option<&'static str> {
    Some(match name {
        NAME_BREADTH => "Reading who is moving the narrative",
        NAME_ROTATION => "Reading where the narrative's buyers went",
        _ => return None,
    })
}

/// What a lookup says while breadth is off.
pub const OFF: &str = "Narrative breadth is off on this brain.";
/// The bars a chart takes at most (Ask's charts draw 2 to 24).
pub const MAX_BARS: usize = 24;

/// What the numbers mean, short enough for Ask (its strings are cut at 600
/// characters).
pub const ABOUT_SHORT: &str = "Early buying: each coin's first-hour organic buyers after graduating; each coin an entity bought into counts once. An entity: wallets linked on chain (shared funders, transfers, fee payers, one transaction or slot, the creator, the same wallet across coins); wallets acting for many people never join others. Nakamoto: the fewest entities making at least half the early buying. Effective buyers: 1 ÷ the sum of each entity's share squared. Facts, never who anyone is.";

fn label(t: &Tag) -> String {
    names::shown(&crate::community::ask::clean(&t.label, 24)).into_owned()
}

/// The settings and the job's latest world, or why a lookup can't answer:
/// breadth is off, or no world is worked out yet.
async fn ready(cx: &Ctx<'_>) -> Result<(Cfg, std::sync::Arc<model::World>), Miss> {
    let cfg = Cfg::load(&cx.svc.store.pg).await.map_err(internal)?;
    if !cfg.on {
        return Err(Miss::empty(OFF));
    }
    let w = super::world(cx.c).ok_or_else(|| Miss::empty(super::NOT_READY))?;
    Ok((cfg, w))
}

async fn tag_of(cx: &Ctx<'_>, q: &str) -> Result<Tag, Miss> {
    let pg = &cx.svc.store.pg;
    let Some(slug) = nui::find_tag(pg, q).await.map_err(internal)? else {
        return Err(Miss::empty(
            "No narrative tag goes by that name; narratives_now lists them.",
        ));
    };
    nstore::tag(pg, &slug)
        .await
        .map_err(internal)?
        .filter(|t| t.status == "active")
        .ok_or_else(|| Miss::empty("No narrative tag goes by that name."))
}

pub async fn run(cx: &mut Ctx<'_>, name: &str, input: &Value) -> Result<Out, Miss> {
    match name {
        NAME_BREADTH => breadth(cx, input).await,
        NAME_ROTATION => rotation(cx, input).await,
        other => Err(format!(
            "There is no lookup called {}.",
            crate::community::ask::clean(other, 30)
        )
        .into()),
    }
}

/// The lookup's body for one narrative (pure: the tests drive it).
pub fn body(
    w: &model::World,
    t: &Tag,
    days: i64,
    cfg: &Cfg,
) -> (Value, &'static str, Option<Value>) {
    let name = label(t);
    let (from, to) = views::window(w, days);
    let c = model::concentration(w, &t.slug, from, to);
    let class = model::class(&c, cfg.min_buys);
    let now = model::cohorts(w, &t.slug, from, to);
    let prev = model::cohorts(w, &t.slug, from - days * 86_400, from);
    let cohorts: serde_json::Map<String, Value> = model::COHORTS
        .iter()
        .map(|k| {
            (
                model::cohort_words(k).to_string(),
                json!({"share_of_early_holdings_pct": now.share(k), "before_pct": prev.share(k),
                       "known_for_pct_of_holdings": now.known_share(k),
                       "moving": model::moving(&now, &prev, k, cfg.cohort_move_pts)}),
            )
        })
        .collect();
    let moves: Vec<(&str, &str)> = model::COHORTS
        .iter()
        .filter_map(|k| model::moving(&now, &prev, k, cfg.cohort_move_pts).map(|m| (*k, m)))
        .collect();
    let runs = model::campaigns(
        w,
        &t.slug,
        from,
        to,
        cfg.campaign_min_coins,
        cfg.campaign_window_min * 60,
    );
    let s = model::self_dealing(w, &t.slug, from, to);
    let body = json!({
        "narrative": name,
        "slug": t.slug,
        "days": days,
        "breadth": class,
        "breadth_means": views::classes(cfg)[class],
        "early_buying": {
            "words": model::concentration_words(&name, &c, cfg.min_buys),
            "first_hour_buys": c.buys, "entities": c.entities, "wallets": c.wallets,
            "entities_making_half": c.nakamoto, "largest_entity_pct": c.top1_pct,
            "largest_five_pct": c.top5_pct, "effective_buyers": c.effective,
        },
        "people": {"by_wallet": c.people, "by_entity": c.people_entities, "creators": c.creators},
        "coverage": {"coins": c.coins, "coins_with_buyers_read": c.coins_read,
                     "coins_with_ownership_maps": c.coins_mapped},
        "early_holders": {"coins": now.coins, "cohorts": cohorts,
                          "what_moved": model::cohort_sentence(&name, &moves),
                          "shares_are_of": "the early holdings whose behaviour the later maps could tell (known_for_pct_of_holdings); no move is said under half",
                          "an_entity_can_be_in_more_than_one": true},
        "coordinated_buying": {
            "runs": runs.len(),
            "largest": runs.first().map(|r| json!({"coins": r.coins.len(),
                "within": model::span_words(r.last - r.first)})),
            "rule": format!("one entity buying early into {} or more coins within {} minutes", cfg.campaign_min_coins, cfg.campaign_window_min),
        },
        "creator_linked": {"coins_with_maps": s.mapped, "largest_early_buyer_linked": s.linked,
                           "words": model::self_words(&name, &s)},
        "means": ABOUT_SHORT,
        "page": format!("#/narratives/{}", t.slug),
    });
    let outcome = match class {
        "not_read" if c.coins == 0 => EMPTY,
        "not_read" | "too_few" => TOO_LITTLE,
        _ => FOUND,
    };
    // Only the cohorts whose share is known (an unknown one is no bar, not 0).
    let rows: Vec<Value> = model::COHORTS
        .iter()
        .filter_map(|k| {
            now.share(k)
                .map(|p| json!({"cohort": model::cohort_words(k), "share": p}))
        })
        .collect();
    let series = (now.coins > 0 && rows.len() >= 2).then(|| {
        json!({"kind": "bars", "xKey": "cohort", "stacked": false, "unit": "pct",
               "series": [{"key": "share", "label": "Share of early holdings"}],
               "rows": rows})
    });
    (body, outcome, series)
}

async fn breadth(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let days = match &input["days"] {
        Value::Null => 7,
        d => d
            .as_i64()
            .filter(|d| (1..=28).contains(d))
            .ok_or("days: 1 to 28")?,
    };
    let q = input["tag"].as_str().map(str::trim).unwrap_or("");
    if q.is_empty() {
        return Err("tag: a narrative's tag, label or another name".into());
    }
    let (cfg, w) = ready(cx).await?;
    let t = tag_of(cx, q).await?;
    let (mut body, outcome, series) = self::body(&w, &t, days, &cfg);
    tools::humanize(&mut body, cx.now);
    Ok(Out {
        outcome,
        body,
        kind: "narrative",
        reference: Some(t.slug.clone()),
        label: format!("Who's moving {}", label(&t)),
        series,
        coins: vec![],
    })
}

/// The bars of where a narrative's early buyers went: the largest
/// [`MAX_BARS`] − 1 flows and the rest summed into one "other narratives"
/// bar (all of them when they fit).
pub fn went_rows(went: &[Value]) -> Vec<Value> {
    let row = |g: &Value| json!({"narrative": g["narrative"], "entities": g["entities"]});
    if went.len() <= MAX_BARS {
        return went.iter().map(row).collect();
    }
    let mut rows: Vec<Value> = went[..MAX_BARS - 1].iter().map(row).collect();
    let rest = &went[MAX_BARS - 1..];
    let n: u64 = rest.iter().filter_map(|g| g["entities"].as_u64()).sum();
    rows.push(json!({"narrative": format!("{} other narratives", rest.len()), "entities": n}));
    rows
}

/// The chart of where a narrative's early buyers went (two flows or more):
/// entities counted, at most [`MAX_BARS`] bars.
pub fn went_series(went: &[Value]) -> Option<Value> {
    (went.len() >= 2).then(|| {
        json!({"kind": "bars", "xKey": "narrative", "stacked": false, "unit": "count",
               "series": [{"key": "entities", "label": "Entities that went there"}],
               "rows": went_rows(went)})
    })
}

async fn rotation(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let (cfg, w) = ready(cx).await?;
    let tags = nstore::tags(&cx.svc.store.pg, false)
        .await
        .map_err(internal)?;
    let q = input["tag"].as_str().map(str::trim).unwrap_or("");
    let lbl = |s: &str| {
        tags.iter()
            .find(|t| t.slug == s)
            .map(label)
            .unwrap_or_default()
    };
    let small = |n: usize| {
        if n >= cfg.flow_min {
            json!(n)
        } else {
            json!(format!("fewer than {}", cfg.flow_min))
        }
    };
    if !q.is_empty() {
        let t = tag_of(cx, q).await?;
        let level = views::level_of(&t);
        let r = views::rotation_of(&w, &tags, level, cfg.flow_min);
        let mine = r.from.get(&t.slug).cloned().unwrap_or_default();
        let went: Vec<Value> = r
            .flows
            .iter()
            .filter(|f| f.0 == t.slug)
            .map(|f| json!({"narrative": lbl(&f.1), "slug": f.1, "entities": f.2}))
            .collect();
        let came: Vec<Value> = r
            .flows
            .iter()
            .filter(|f| f.1 == t.slug)
            .map(|f| json!({"narrative": lbl(&f.0), "slug": f.0, "entities": f.2}))
            .collect();
        let mut body = json!({
            "narrative": label(&t),
            "slug": t.slug,
            "weeks": "last week: 14 to 7 days ago; this week: the last 7 days",
            "early_last_week": small(mine.last_week),
            "early_in_it_again": small(mine.stayed),
            "early_in_other_narratives": small(mine.elsewhere),
            "early_in_none_this_week": small(mine.not_seen),
            "went_to": went,
            "came_from": came,
            "flows_shown_from": cfg.flow_min,
            "means": "Entities (wallets linked on chain) that bought early: a first-hour organic buyer, or a buy a coin's early ownership map traced; aggregates only.",
            "page": format!("#/narratives/{}", t.slug),
        });
        tools::humanize(&mut body, cx.now);
        let series = went_series(&went);
        return Ok(Out {
            outcome: if mine.last_week == 0 { EMPTY } else { FOUND },
            body,
            kind: "narrative",
            reference: Some(t.slug.clone()),
            label: format!("Where {} buyers went", model::possessive(&label(&t))),
            series,
            coins: vec![],
        });
    }
    let level = match input["level"].as_str() {
        None | Some("big") => "big",
        Some("culture") => "culture",
        Some(_) => return Err("level: big or culture".into()),
    };
    let r = views::rotation_of(&w, &tags, level, cfg.flow_min);
    let flows: Vec<Value> = r
        .flows
        .iter()
        .take(10)
        .map(|f| {
            json!({"from": lbl(&f.0), "to": lbl(&f.1), "entities": f.2,
                        "from_slug": f.0, "to_slug": f.1})
        })
        .collect();
    let mut body = json!({
        "level": level,
        "weeks": "last week: 14 to 7 days ago; this week: the last 7 days",
        "flows": flows,
        "more_flows": r.flows.len().saturating_sub(10),
        "smaller_flows_left_out": r.small_flows,
        "flows_shown_from": cfg.flow_min,
        "page": "#/narratives",
    });
    tools::humanize(&mut body, cx.now);
    Ok(Out {
        outcome: if flows.is_empty() { EMPTY } else { FOUND },
        body,
        kind: "narrative",
        reference: None,
        label: "Where narratives' buyers went".into(),
        series: None,
        coins: vec![],
    })
}

/// Ask's suggested question for these lookups (shown only while the list,
/// capped at 16, has a free slot): about this week's top cultural tag.
/// None while breadth is off.
pub async fn suggested(svc: &crate::Service, c: &crate::community::Community) -> Vec<String> {
    match Cfg::load(&svc.store.pg).await {
        Ok(cfg) if cfg.on => {}
        _ => return vec![],
    }
    let slug = match crate::community::narratives::views::now(svc, 7, c.now()).await {
        Ok(v) => v["narratives"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|n| n["kind"] == "culture")
            .find_map(|n| n["tag"]["slug"].as_str().map(String::from)),
        Err(_) => None,
    };
    vec![match slug {
        Some(s) => format!("Is #{s} broad or a few big players?"),
        None => "Who's moving the narratives this week?".into(),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_short_words_fit_and_say_no_intent() {
        assert!(ABOUT_SHORT.chars().count() <= 600);
        for s in [ABOUT_SHORT, TOOL_BREADTH.about, TOOL_ROTATION.about] {
            let l = s.to_lowercase();
            assert!(!l.contains("scam"));
        }
        assert!(has(NAME_BREADTH) && has(NAME_ROTATION) && !has("narrative"));
        assert!(step_words(NAME_ROTATION).is_some());
    }

    /// Where a narrative's buyers went, as a chart Ask can draw (F16): at
    /// most 24 bars (the rest summed into one), counted in entities.
    #[test]
    fn the_flows_chart_fits_and_counts_entities() {
        let went: Vec<Value> = (0..30)
            .map(|i| json!({"narrative": format!("N{i}"), "slug": format!("n{i}"), "entities": 40 - i}))
            .collect();
        let s = went_series(&went).unwrap();
        assert_eq!(s["unit"], "count");
        let rows = s["rows"].as_array().unwrap();
        assert_eq!(rows.len(), MAX_BARS);
        assert_eq!(rows[0], json!({"narrative": "N0", "entities": 40}));
        // The last 7 flows (17 down to 11 entities) as one bar.
        assert_eq!(
            rows[23],
            json!({"narrative": "7 other narratives", "entities": 98})
        );
        // Ask draws it: 2 to 24 bars, its unit kept.
        let drawn = crate::community::ask::viral::chart_from(
            &json!({"type": "bar", "from": "e1"}),
            "bar",
            &s,
            &json!({"title": "Where its buyers went", "unit": "pct"}),
        )
        .unwrap()
        .unwrap();
        assert_eq!(drawn["unit"], "count");
        assert_eq!(drawn["data"].as_array().unwrap().len(), MAX_BARS);
        // Fewer fit as they are; one flow is no chart.
        assert_eq!(
            went_series(&went[..24]).unwrap()["rows"]
                .as_array()
                .unwrap()
                .len(),
            24
        );
        assert!(went_series(&went[..1]).is_none());
    }
}
