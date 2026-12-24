//! The breadth's JSON (every number from `model`, in code):
//!
//! - [`list`] (`mb-narratives-breadth/1`): every narrative with coins in the
//!   window: its breadth class and words, the Nakamoto coefficient and the
//!   largest entities' shares of its early buying, effective buyers,
//!   coverage, people by wallet and by entity, creator-linked coins, how
//!   many coordinated runs; the leaderboard's column and the treemap's
//!   colour read it.
//! - [`one`] (`mb-narrative-breadth/1`): one narrative: the same, its
//!   largest entities (this week's pseudonymous labels and their share,
//!   never a wallet), cohorts now and in the window before with what moved,
//!   coordinated buying (the coins, never who), self-dealing with the typed
//!   links behind it, and where its early buyers went next week.
//! - [`rotation`] (`mb-narratives-rotation/1`): flows between narratives
//!   from last week to this week (at least `community.breadth.flow_min`
//!   entities each; smaller ones only counted).
//!
//! Labels and coin names pass the name filter.

use std::collections::HashMap;

use mb_store::community_narratives::Tag;
use serde_json::{Value, json};

use super::Cfg;
use super::model::{self, Concentration, World};
use crate::community::names;

pub const LIST_FORMAT: &str = "mb-narratives-breadth/1";
pub const ONE_FORMAT: &str = "mb-narrative-breadth/1";
pub const ROTATION_FORMAT: &str = "mb-narratives-rotation/1";

/// Whether a narrative's page lists its largest entities by this week's
/// pseudonyms. Off: the list is empty everywhere (the API,
/// MCP, the CLI) and the page hides it; aggregates and cohorts stay.
pub const SHOW_LARGEST: bool = false;

const DAY: i64 = 86_400;
const WEEK: i64 = 7 * DAY;

/// A tag's JSON shape, its label through the name filter.
pub fn tag_json(t: &Tag) -> Value {
    json!({"slug": t.slug, "label": names::shown(&t.label), "parent": t.parent, "color": t.color})
}

/// The window `[at − days, at]` of a world, in unix seconds.
pub fn window(w: &World, days: i64) -> (i64, i64) {
    (w.at - days * DAY, w.at + 1)
}

fn ms(s: i64) -> i64 {
    s * 1000
}

/// How the people were counted for a window: `entities` when its breadth
/// is known, else `wallets`.
pub fn counted(c: &Concentration) -> &'static str {
    if model::known(c) {
        "entities"
    } else {
        "wallets"
    }
}

fn coverage_words(c: &Concentration) -> String {
    format!(
        "{} of {} coins have an ownership map; first-hour buyers read in {}.",
        c.coins_mapped, c.coins, c.coins_read
    )
}

/// A window's numbers for one narrative (the list's row and the page's
/// head).
pub fn row(w: &World, t: &Tag, from: i64, to: i64, cfg: &Cfg) -> Value {
    let label = names::shown(&t.label).into_owned();
    let c = model::concentration(w, &t.slug, from, to);
    let s = model::self_dealing(w, &t.slug, from, to);
    let runs = model::campaigns(
        w,
        &t.slug,
        from,
        to,
        cfg.campaign_min_coins,
        cfg.campaign_window_min * 60,
    );
    json!({
        "tag": tag_json(t),
        "kind": t.kind,
        "class": model::class(&c, cfg.min_buys),
        "words": model::concentration_words(&label, &c, cfg.min_buys),
        "buys": c.buys,
        "entities": c.entities,
        "wallets": c.wallets,
        "nakamoto": c.nakamoto,
        "top1_pct": c.top1_pct,
        "top5_pct": c.top5_pct,
        "top10_pct": c.top10_pct,
        "effective": c.effective,
        "coverage": {
            "coins": c.coins, "coins_read": c.coins_read, "coins_mapped": c.coins_mapped,
            "coins_traced": c.coins_traced, "words": coverage_words(&c),
        },
        "people": {"wallets": c.people, "entities": c.people_entities, "creators": c.creators,
                   "counted": counted(&c)},
        "self_dealing": {"coins": s.mapped, "linked": s.linked,
                         "pct": (s.mapped > 0).then(|| model::round2(s.linked as f64 / s.mapped as f64 * 100.0)),
                         "words": model::self_words(&label, &s)},
        "campaigns": runs.len(),
    })
}

/// Every narrative with coins in the last `days` (`mb-narratives-breadth/1`),
/// the most early buys first.
pub fn list(w: &World, tags: &[Tag], days: i64, cfg: &Cfg, recent: Vec<Value>) -> Value {
    let (from, to) = window(w, days);
    let by: HashMap<&str, &Tag> = tags.iter().map(|t| (t.slug.as_str(), t)).collect();
    let mut rows: Vec<Value> = w
        .slugs_in(from, to)
        .into_iter()
        .filter_map(|s| by.get(s))
        .map(|t| row(w, t, from, to, cfg))
        .collect();
    rows.sort_by(|a, b| {
        b["buys"]
            .as_u64()
            .cmp(&a["buys"].as_u64())
            .then(a["tag"]["slug"].as_str().cmp(&b["tag"]["slug"].as_str()))
    });
    json!({
        "format": LIST_FORMAT,
        "at": ms(w.at),
        "days": days,
        "about": model::ABOUT,
        "classes": classes(cfg),
        "narratives": rows,
        "campaigns": recent,
        "sources": ["solana"],
    })
}

/// What each class means, with the settings in force.
pub fn classes(cfg: &Cfg) -> Value {
    json!({
        "broad": "10 or more entities made half of its early buying",
        "some": "3 to 9 entities made half of its early buying",
        "few": "1 or 2 entities made half of its early buying",
        "too_few": format!("fewer than {} early buys read: too few to say", cfg.min_buys.max(1)),
        "not_read": "no first-hour buyers read yet",
    })
}

fn cohort_json(now: &model::Cohorts, prev: &model::Cohorts, move_pts: f64) -> Value {
    let mut by = serde_json::Map::new();
    for k in model::COHORTS {
        let c = now.by.get(k).cloned().unwrap_or_default();
        by.insert(
            k.to_string(),
            json!({
                "words": model::cohort_words(k),
                "share_pct": now.share(k),
                "entities": c.entities,
                "known_pct": now.known_share(k),
                "before_pct": prev.share(k),
                "change_pts": model::change(now, prev, k),
                "moving": model::moving(now, prev, k, move_pts),
            }),
        );
    }
    Value::Object(by)
}

/// The cohorts' words: what moved, else their shares now.
fn cohort_sentence(label: &str, now: &model::Cohorts, prev: &model::Cohorts, cfg: &Cfg) -> String {
    let moves: Vec<(&str, &str)> = model::COHORTS
        .iter()
        .filter_map(|k| model::moving(now, prev, k, cfg.cohort_move_pts).map(|m| (*k, m)))
        .collect();
    if let Some(s) = model::cohort_sentence(label, &moves) {
        return s;
    }
    if now.coins == 0 {
        return format!(
            "No ownership map of {} coins in this window yet.",
            model::possessive(label)
        );
    }
    let parts: Vec<String> = model::COHORTS
        .iter()
        .filter_map(|k| {
            now.share(k)
                .filter(|p| *p > 0.0)
                .map(|p| format!("{} {}%", model::cohort_words(k), p))
        })
        .collect();
    if parts.is_empty() {
        format!(
            "Of {} early holders, none was a sniper, bundler, flipper, holder or the creator's own cluster as far as the maps tell.",
            model::possessive(label)
        )
    } else {
        format!(
            "Of what {} early holders held: {}.",
            model::possessive(label),
            parts.join(", ")
        )
    }
}

/// One narrative over the last `days` (`mb-narrative-breadth/1`). `salt`:
/// this week's, for the labels.
pub fn one(w: &World, t: &Tag, tags: &[Tag], days: i64, cfg: &Cfg, salt: &[u8; 32]) -> Value {
    let label = names::shown(&t.label).into_owned();
    let (from, to) = window(w, days);
    let mut v = row(w, t, from, to, cfg);
    let c = model::concentration(w, &t.slug, from, to);
    // The largest entities: this week's labels and their share, never a wallet.
    let top: Vec<Value> = c
        .top
        .iter()
        .take(if SHOW_LARGEST { model::TOP_LISTED } else { 0 })
        .map(|(e, n)| {
            let (_, name) = model::label(salt, w.key(*e));
            json!({"label": name, "buys": n,
                   "share_pct": (c.buys > 0).then(|| model::round2(*n as f64 / c.buys as f64 * 100.0))})
        })
        .collect();
    v["largest"] = json!(top);
    // Cohorts against the window before.
    let now = model::cohorts(w, &t.slug, from, to);
    let prev = model::cohorts(w, &t.slug, from - days * DAY, from);
    v["cohorts"] = json!({
        "coins": now.coins,
        "entities": now.entities,
        "before_coins": prev.coins,
        "by": cohort_json(&now, &prev, cfg.cohort_move_pts),
        "words": cohort_sentence(&label, &now, &prev, cfg),
        "about": format!("Early holders: each coin's early ownership map (15 minutes after graduating), weighted by what each entity held. Snipers bought in the first 3 slots after graduating; bundlers bought in one transaction or slot with others; flippers held at least 10% less by the 1-hour map (sold or sent elsewhere); holders still held it at the 6-hour map; creators' own clusters have the coin's creator in them. An entity can be in more than one. Flippers' and holders' shares are of the holdings the later maps could tell about (known_pct; not known yet is never counted as no), and a move is said only when that is at least {}% in both windows.", model::COHORT_MIN_KNOWN_PCT),
    });
    // Coordinated buying: the coins, the span, this week's label.
    let runs = model::campaigns(
        w,
        &t.slug,
        from,
        to,
        cfg.campaign_min_coins,
        cfg.campaign_window_min * 60,
    );
    v["coordinated"] =
        json!(runs.iter().take(10).map(|r| {
        let (_, name) = model::label(salt, w.key(r.entity));
        json!({
            "label": name,
            "coins": r.coins.len(),
            "span_s": r.last - r.first,
            "first_at": ms(r.first),
            "last_at": ms(r.last),
            "words": model::campaign_words(&label, r.coins.len(), r.last - r.first),
            "symbols": r.coins.iter().filter_map(|i| w.coins[*i].symbol.as_deref())
                .map(|s| names::ticker(s).into_owned()).collect::<Vec<_>>(),
            "mints": r.coins.iter().map(|i| w.coins[*i].mint.clone()).collect::<Vec<_>>(),
        })
    }).collect::<Vec<_>>());
    v["coordinated_rule"] = json!(format!(
        "One entity buying early into {} or more of its coins within {} minutes, between its first and last buy: only buys the ownership maps traced on chain, each at its own time. Wallets that act for many people (exchanges, relayers, launch services) count once and never make one.",
        cfg.campaign_min_coins, cfg.campaign_window_min
    ));
    // Self-dealing's typed links.
    let s = model::self_dealing(w, &t.slug, from, to);
    v["self_dealing"]["how"] = json!(s.how);
    v["self_dealing"]["about"] = json!(
        "The largest early buyer: the largest entity in the coin's early ownership map. Linked to the creator: the creator is in it, or the map's creator links tie them (the creator funded, sent to or paid for it, it funded, sent to or paid for the creator, they shared a transaction, or, only likely, bought in the same slot); the creator as the chain shows it."
    );
    // Where its early buyers went next week.
    let rot = rotation_of(w, tags, level_of(t), cfg.flow_min);
    let mine = rot.from.get(&t.slug).cloned().unwrap_or_default();
    let by: HashMap<&str, &Tag> = tags.iter().map(|t| (t.slug.as_str(), t)).collect();
    let small = |n: usize| {
        if n >= cfg.flow_min {
            json!(n)
        } else {
            Value::Null
        }
    };
    v["rotation"] = json!({
        "level": level_of(t),
        "last_week": small(mine.last_week),
        "stayed": small(mine.stayed),
        "elsewhere": small(mine.elsewhere),
        "not_seen": small(mine.not_seen),
        "went": rot.flows.iter().filter(|f| f.0 == t.slug).filter_map(|f| {
            by.get(f.1.as_str()).map(|b| json!({"tag": tag_json(b), "entities": f.2}))
        }).collect::<Vec<_>>(),
        "came": rot.flows.iter().filter(|f| f.1 == t.slug).filter_map(|f| {
            by.get(f.0.as_str()).map(|a| json!({"tag": tag_json(a), "entities": f.2}))
        }).collect::<Vec<_>>(),
        "flow_min": cfg.flow_min,
    });
    v["format"] = json!(ONE_FORMAT);
    v["at"] = json!(ms(w.at));
    v["days"] = json!(days);
    v["about"] = json!(model::ABOUT);
    v["classes"] = classes(cfg);
    v["sources"] = json!(["solana"]);
    v
}

/// The level a tag's rotation is read at: its own kind.
pub fn level_of(t: &Tag) -> &'static str {
    if t.kind == "big" { "big" } else { "culture" }
}

/// The flows from last week to this week between narratives of `level`.
pub fn rotation_of(w: &World, tags: &[Tag], level: &str, min: usize) -> model::Rotation {
    let kinds: HashMap<&str, &str> = tags
        .iter()
        .map(|t| (t.slug.as_str(), t.kind.as_str()))
        .collect();
    let in_level = |s: &str| kinds.get(s).is_some_and(|k| *k == level);
    let this = model::early_sets(w, &in_level, w.at - WEEK, w.at + 1);
    let last = model::early_sets(w, &in_level, w.at - 2 * WEEK, w.at - WEEK);
    model::rotation(&last, &this, min)
}

/// The flows between narratives (`mb-narratives-rotation/1`).
pub fn rotation(w: &World, tags: &[Tag], level: &str, cfg: &Cfg) -> Value {
    let r = rotation_of(w, tags, level, cfg.flow_min);
    let by: HashMap<&str, &Tag> = tags.iter().map(|t| (t.slug.as_str(), t)).collect();
    let small = |n: usize| {
        if n >= cfg.flow_min {
            json!(n)
        } else {
            Value::Null
        }
    };
    json!({
        "format": ROTATION_FORMAT,
        "at": ms(w.at),
        "level": level,
        "weeks": {
            "last": {"from": ms(w.at - 2 * WEEK), "to": ms(w.at - WEEK)},
            "this": {"from": ms(w.at - WEEK), "to": ms(w.at)},
        },
        "flow_min": cfg.flow_min,
        "flows": r.flows.iter().filter_map(|(a, b, n)| {
            Some(json!({"from": tag_json(by.get(a.as_str())?), "to": tag_json(by.get(b.as_str())?), "entities": n}))
        }).collect::<Vec<_>>(),
        "small": {"flows": r.small_flows, "entities": r.small_entities},
        "narratives": r.from.iter().filter_map(|(s, f)| {
            Some(json!({"tag": tag_json(by.get(s.as_str())?), "last_week": small(f.last_week),
                        "stayed": small(f.stayed), "elsewhere": small(f.elsewhere),
                        "not_seen": small(f.not_seen)}))
        }).collect::<Vec<_>>(),
        "about": format!(
            "Entities that bought early (a first-hour organic buyer, or a buy a coin's early ownership map traced) into a narrative's coins in the 7 days before last, and into another's in the last 7 days. A flow shows only with {} or more entities, so none singles out a few; numbers under that show as fewer than {}. Entities that act for many people are left out. Aggregates only, never who.",
            cfg.flow_min, cfg.flow_min
        ),
        "sources": ["solana"],
    })
}
