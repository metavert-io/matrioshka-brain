//! The Brain Brief's narratives (lead, 12-20): the day's top three big
//! narratives by the people taking part, each with how its share of the
//! day's people moved against the day before and its stage, and one
//! narrative that passed the emerging-alert bar that day, if any. Built in
//! code from the narratives' stored facts (no model), stored with the
//! brief's facts (`narratives`), drawn as one row of its picture and page,
//! and said in its post.
//!
//! - Only public tags: active ones (a tag the model made waits for review
//!   unseen, TM-68; an emerging alert whose tag is pending, retired or
//!   merged, or that the owner took down, is left out); labels through the
//!   name filter.
//! - "Other" (coins that fit no narrative) is never one of the three.
//! - Too little data, no section: under [`MIN_COINS`] coins with a
//!   narrative read that day, the facts say "too few coins to say" and the
//!   picture, page and post leave the narratives out (never a misleading
//!   top three).
//! - People on a day: `narrative_stats` (distinct creators that day plus
//!   organic first-hour buyers, the coins that started trading that UTC
//!   day); Pump's people that day the sum over the big narratives.

use std::collections::HashMap;

use chrono::{Duration, NaiveDate};
use mb_store::community_narratives as narr;
use mb_store::community_narratives_viz as store;
use serde_json::{Value, json};

use crate::Service;
use crate::community::names;
use crate::community::social::cards::group;

/// Coins with a narrative read on the day below which the brief says
/// nothing about narratives.
pub const MIN_COINS: i32 = 10;
/// Narratives in the brief's top.
pub const TOP: usize = 3;
/// What the brief says instead of a top when there's too little data.
pub const TOO_FEW: &str = "too few coins to say";
/// The big narrative that holds coins fitting none of the others.
pub const OTHER: &str = "other";
/// The row's label on the picture and the page.
pub const ROW_LABEL: &str = "Narratives · ↑↓ share vs the day before";

/// How a share moved: `up`, `down`, `same`, or `new` (nobody the day
/// before).
pub fn change(people: i32, total: i32, prev: i32, prev_total: i32) -> &'static str {
    if prev <= 0 || prev_total <= 0 {
        return "new";
    }
    let a = (people as f64 / total.max(1) as f64 * 1000.0).round();
    let b = (prev as f64 / prev_total as f64 * 1000.0).round();
    if a > b {
        "up"
    } else if a < b {
        "down"
    } else {
        "same"
    }
}

/// The day's narratives facts (see the module doc), from each big
/// narrative's people on `day` and the day before (`(slug, label, people,
/// coins, people_before)`, active big narratives only), their stages and
/// the day's emerging narrative (`(slug, label)`).
pub fn facts(
    bigs: &[(String, String, i32, i32, i32)],
    stages: &HashMap<String, String>,
    emerging: Option<(String, String)>,
) -> Value {
    let coins: i32 = bigs.iter().map(|b| b.3).sum();
    let total: i32 = bigs.iter().map(|b| b.2).sum();
    let total_before: i32 = bigs.iter().map(|b| b.4).sum();
    if coins < MIN_COINS || total <= 0 {
        return json!({"coins": coins, "skipped": TOO_FEW});
    }
    let mut ranked: Vec<&(String, String, i32, i32, i32)> =
        bigs.iter().filter(|b| b.0 != OTHER && b.2 > 0).collect();
    ranked.sort_by(|a, b| b.2.cmp(&a.2).then(b.3.cmp(&a.3)).then(a.0.cmp(&b.0)));
    let share = |p: i32, t: i32| (t > 0).then(|| ((p as f64 / t as f64) * 1000.0).round() / 10.0);
    json!({
        "coins": coins,
        "people": total,
        "top": ranked.iter().take(TOP).map(|b| json!({
            "slug": b.0,
            "label": names::shown(&b.1),
            "people": b.2,
            "share_pct": share(b.2, total),
            "share_before_pct": share(b.4, total_before),
            "change": change(b.2, total, b.4, total_before),
            "stage": stages.get(&b.0),
        })).collect::<Vec<_>>(),
        "emerging": emerging.map(|(slug, label)| json!({"slug": slug, "label": names::shown(&label)})),
    })
}

/// The day's narratives facts from the database.
pub async fn gather(svc: &Service, day: NaiveDate) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let tags = narr::tags(pg, false).await?;
    let rows = store::big_days(pg, day - Duration::days(1), day).await?;
    // People as entities where the ownership maps cover the coins.
    let (rows, counted) = crate::community::breadth::gates::days_as_entities(svc, rows, day).await;
    let mut by: HashMap<(&str, NaiveDate), (i32, i32)> = HashMap::new();
    for r in &rows {
        by.insert((r.slug.as_str(), r.day), (r.people, r.coins));
    }
    let bigs: Vec<(String, String, i32, i32, i32)> = tags
        .iter()
        .filter(|t| t.kind == "big")
        .map(|t| {
            let (people, coins) = by.get(&(t.slug.as_str(), day)).copied().unwrap_or((0, 0));
            let before = by
                .get(&(t.slug.as_str(), day - Duration::days(1)))
                .map_or(0, |x| x.0);
            (t.slug.clone(), t.label.clone(), people, coins, before)
        })
        .collect();
    let stages: HashMap<String, String> = store::stages_on(pg, day).await?.into_iter().collect();
    // The day's emerging alert on a public tag (the newest that day; the
    // day bounded in the query, so later alerts never push it out).
    let alerts = mb_store::community_narratives_ui::alerts_on(pg, day, "emerging", 50).await?;
    let emerging = alerts.iter().find_map(|a| {
        let t = tags.iter().find(|t| t.slug == a.slug)?;
        Some((t.slug.clone(), t.label.clone()))
    });
    let mut f = facts(&bigs, &stages, emerging);
    if f.get("top").is_some() {
        f["counted"] = json!(counted);
    }
    Ok(f)
}

/// The narratives in words: `AI & agents 212 people ↑ growing, Animals 140
/// ↓ fading, Politics 96 ↑; emerging: Hat Cat`, with `up`/`down` the
/// arrows to use (the picture's font has ↑↓, a post's text ▲▼) and at most
/// `n` of the top. `None` when the day had too little to say.
pub fn words(n: &Value, up: &str, down: &str, stages: bool, max: usize) -> Option<String> {
    let top = n["top"].as_array().filter(|t| !t.is_empty())?;
    let parts: Vec<String> = top
        .iter()
        .take(max)
        .enumerate()
        .map(|(i, t)| {
            let label = names::shown(t["label"].as_str().unwrap_or("")).into_owned();
            let people = group(t["people"].as_f64().unwrap_or(0.0));
            let mark = match t["change"].as_str() {
                Some("up") => up,
                Some("down") => down,
                Some("new") => "new",
                _ => "=",
            };
            let mut s = format!(
                "{label} {people}{} {mark}",
                if i == 0 { " people" } else { "" }
            );
            if stages && let Some(st) = t["stage"].as_str() {
                s.push_str(&format!(" {st}"));
            }
            s
        })
        .collect();
    let mut s = parts.join(", ");
    if let Some(e) = n["emerging"]["label"].as_str() {
        s.push_str(&format!("; emerging: {}", names::shown(e)));
    }
    // How people were counted, when not (all) as entities.
    match n["counted"].as_str() {
        Some("wallets") => s.push_str(" (people counted by wallet)"),
        Some("mixed") => s.push_str(" (people partly counted by wallet)"),
        _ => {}
    }
    Some(s)
}

/// The brief's row (label, words) for its picture and page, if it has one.
pub fn row(facts: &Value) -> Option<(String, String)> {
    words(&facts["narratives"], "↑", "↓", true, TOP).map(|w| (ROW_LABEL.to_string(), w))
}

/// The brief's post: `head` (the title and summary), the narratives as
/// much as fits, and the link last, within `max` characters (the link is
/// never cut: the narratives shorten first, then go).
pub fn caption(head: &str, facts: &Value, link: &str, max: usize) -> String {
    let n = &facts["narratives"];
    let fits = |s: &str| s.chars().count() <= max;
    for (stages, k) in [(true, TOP), (false, TOP), (false, 2), (false, 1)] {
        if let Some(w) = words(n, "▲", "▼", stages, k) {
            let s = format!("{head} Narratives: {w}. {link}");
            if fits(&s) {
                return s;
            }
        }
    }
    let s = format!("{head} {link}");
    if fits(&s) {
        return s;
    }
    // The head itself too long: cut it, keep the link.
    let room = max.saturating_sub(link.chars().count() + 2);
    let cut: String = head.chars().take(room).collect();
    format!("{}… {link}", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bigs() -> Vec<(String, String, i32, i32, i32)> {
        vec![
            ("ai".into(), "AI & agents".into(), 212, 9, 100),
            ("animals".into(), "Animals".into(), 140, 6, 200),
            ("politics".into(), "Politics".into(), 96, 4, 40),
            ("other".into(), "Other".into(), 500, 20, 300),
            ("sports".into(), "Sports".into(), 10, 1, 0),
            ("gaming".into(), "Gaming".into(), 0, 0, 30),
        ]
    }

    #[test]
    fn the_top_three_leave_other_out_and_say_how_shares_moved() {
        let mut st = HashMap::new();
        st.insert("ai".to_string(), "growing".to_string());
        let f = facts(&bigs(), &st, Some(("hat-cat".into(), "Hat Cat".into())));
        let top = f["top"].as_array().unwrap();
        assert_eq!(
            top.iter()
                .map(|t| t["slug"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["ai", "animals", "politics"]
        );
        // 212 of 958 today against 100 of 670 the day before: up.
        assert_eq!(top[0]["change"], "up");
        assert_eq!(top[1]["change"], "down");
        assert_eq!(top[0]["stage"], "growing");
        assert_eq!(f["coins"], 40);
        assert_eq!(
            words(&f, "▲", "▼", false, 3).unwrap(),
            "AI & agents 212 people ▲, Animals 140 ▼, Politics 96 ▲; emerging: Hat Cat"
        );
        assert_eq!(
            row(&json!({"narratives": f})).unwrap().1,
            "AI & agents 212 people ↑ growing, Animals 140 ↓, Politics 96 ↑; emerging: Hat Cat"
        );
        assert_eq!(change(10, 100, 0, 100), "new");
        assert_eq!(change(10, 100, 10, 100), "same");
    }

    #[test]
    fn too_few_coins_says_nothing() {
        let few = vec![("ai".to_string(), "AI & agents".to_string(), 30, 3, 10)];
        let f = facts(&few, &HashMap::new(), None);
        assert_eq!(f["skipped"], TOO_FEW);
        assert_eq!(words(&f, "▲", "▼", true, 3), None);
        assert_eq!(row(&json!({"narratives": f})), None);
        assert_eq!(row(&json!({})), None, "an older brief has no narratives");
    }

    #[test]
    fn the_caption_keeps_its_link_and_fits() {
        let f = json!({"narratives": facts(&bigs(), &HashMap::new(), Some(("hat-cat".into(), "Hat Cat".into())))});
        let link = "https://pump-matrioshka.metavert.io/brief/2026-12-19";
        let head = "Brain Brief · 19 Dec 2026: 212 coins graduated from pump.fun; 62% were dead within an hour (131 of 212).";
        let c = caption(head, &f, link, 270);
        assert!(c.chars().count() <= 270, "{c}");
        assert!(c.ends_with(link));
        assert!(c.contains("Narratives: AI & agents 212 people ▲"), "{c}");
        // A long head: the narratives shorten, then go; the link stays.
        let long = "x".repeat(150);
        let c = caption(&long, &f, link, 270);
        assert!(c.ends_with(link) && c.chars().count() <= 270, "{c}");
        let longer = "y".repeat(400);
        let c = caption(&longer, &f, link, 270);
        assert!(c.ends_with(link) && c.chars().count() <= 270, "{c}");
        assert!(!c.contains("Narratives"));
        // No narratives: the head and the link.
        assert_eq!(
            caption("Head.", &json!({}), link, 270),
            format!("Head. {link}")
        );
    }
}
