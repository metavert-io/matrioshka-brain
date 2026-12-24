//! A narrative's share card: "#ai this week: 312 people, growing, culture
//! moved 6 h first" as a picture and a page, through the existing share
//! system (`social::share`: a `mb-share/1` snapshot in `community_shares`,
//! kind `narrative`; `/s/<id>` with its preview tags and `/s/<id>.png`).
//!
//! - One a narrative a UTC day: its id is made from the slug and the day
//!   ([`card_id`]), so everyone sharing a narrative that day gets the same
//!   card, made the first time someone asks and frozen then. At most
//!   [`PER_DAY`] cards a day across the site.
//! - Every word and number is built here in code from the narratives'
//!   stored facts ([`Facts`]): the people who took part this week (the
//!   ranking's participation), its coins and graduations, survival at 1
//!   hour, its share of Pump against the week before, its stage, and,
//!   only when the culture radar has it, which moved first (culture or
//!   Pump) for a cultural tag. Never a wallet; the label through the name
//!   filter; facts, not advice.
//! - Screened like an answer's share before it is published (threat model
//!   TM-5, the setting `community.ask.share_screen`): its title and line.
//! - The card's row has no sharer ([`store::CARD_WALLET`]): "Ask, share,
//!   reach" counts only shares of answers (`community_go::crossed`), so a
//!   narrative card never counts toward a bounty; the owner takes one down
//!   like any share, and it stays down: that day's card isn't made again
//!   (`community_card_takedowns`, migration 9027).
//! - Anyone may ask (no session): see [`make`] for what is counted and
//!   refused before any model call or write.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use mb_store::community_narratives::{self as narr, Tag};
use mb_store::community_narratives_viz as store;
use mb_store::community_share::ShareRow;
use serde_json::{Value, json};

use super::movement;
use crate::Service;
use crate::community::narratives::views::PARTICIPATION_WORDS;
use crate::community::social::cards::group;
use crate::community::{Community, names};

/// The card's top line.
pub const KICKER: &str = "Matrioshka · Narratives";
/// Narrative cards made a UTC day across the site, at most.
pub const PER_DAY: i64 = 300;
/// The card's window.
pub const DAYS: i64 = 7;

/// A narrative card's id for a day: 16 bytes of SHA-256 over the slug and
/// the day, base64url (the shape every share id has).
pub fn card_id(slug: &str, day: NaiveDate) -> String {
    use base64::Engine as _;
    use sha2::{Digest, Sha256};
    let d = Sha256::digest(format!("mb-narrative-card/1\n{slug}\n{day}").as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&d[..16])
}

/// What a card says, all from stored facts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub slug: String,
    /// The label as shown (the name filter applied).
    pub label: String,
    pub kind: String,
    /// Its tags as items carry them: its big narrative first.
    pub tags: Vec<Value>,
    pub people: i32,
    pub creators: i32,
    pub buyers: i32,
    pub coins: i32,
    pub graduations: i32,
    pub alive_1h: i32,
    pub known_1h: i32,
    /// Its share of everyone taking part on Pump this week and the week before.
    pub share: Option<f64>,
    pub share_prev: Option<f64>,
    pub momentum: Option<f64>,
    /// Whether the week before compares (`movement::compare`, people): its
    /// coins read and their buyers counted. When it doesn't, the card says
    /// so instead of "nobody the 7 days before".
    pub before_read: bool,
    /// When it will, at the latest (`movement::people_by`): once a whole
    /// week before was read live (the look-back's coins never count their
    /// buyers).
    pub before_by: Option<DateTime<Utc>>,
    pub stage: Option<String>,
    /// Hours from culture's first signal to Pump's first coin (positive:
    /// culture first), when the culture radar has the order.
    pub lead_hours: Option<f64>,
    /// People per UTC day, the last 7 days (today so far last).
    pub days: Vec<(NaiveDate, i32)>,
    pub at: DateTime<Utc>,
}

/// "6 h", "2 days".
pub fn span(hours: f64) -> String {
    let h = hours.abs();
    if h < 48.0 {
        format!("{} h", h.round().max(1.0))
    } else {
        let d = (h / 24.0).round();
        format!("{d} {}", if d == 1.0 { "day" } else { "days" })
    }
}

/// Which moved first, in words, when it is known.
pub fn culture_words(lead_hours: Option<f64>) -> Option<String> {
    let h = lead_hours.filter(|h| h.is_finite())?;
    Some(if h.abs() < 1.0 {
        "culture and Pump moved within the hour".to_string()
    } else if h > 0.0 {
        format!("culture moved {} first", span(h))
    } else {
        format!("Pump moved {} first", span(h))
    })
}

/// (big number, line, title) of a card.
pub fn words(f: &Facts) -> (String, String, String) {
    let n = group(f.people as f64);
    let stage = f.stage.as_deref().map(str::to_lowercase);
    let culture = culture_words(f.lead_hours);
    let mut line = format!(
        "{} took part in {} this week",
        if f.people == 1 { "person" } else { "people" },
        f.label
    );
    if let Some(s) = &stage {
        line.push_str(&format!(", {s}"));
    }
    if let Some(c) = &culture {
        line.push_str(&format!("; {c}"));
    }
    line.push('.');
    let mut title = format!(
        "#{} this week: {n} {}",
        f.slug,
        if f.people == 1 { "person" } else { "people" }
    );
    for x in stage.iter().chain(culture.iter()) {
        title.push_str(&format!(", {x}"));
    }
    (n, line, title)
}

fn pct(x: f64) -> String {
    let s = format!("{x:.1}");
    s.strip_suffix(".0").map(String::from).unwrap_or(s)
}

/// The card's page text (the answer the share page draws): the facts in
/// short lines, then what "people" means.
pub fn answer(f: &Facts) -> String {
    let mut out = vec![format!(
        "**{}**, the 7 days to {}:",
        f.label,
        f.at.format("%-d %b %Y, %H:%M UTC")
    )];
    out.push(format!(
        "- {} took part: {} {} and {} first-hour {}.",
        if f.people == 1 {
            "1 person".to_string()
        } else {
            format!("{} people", group(f.people as f64))
        },
        group(f.creators as f64),
        if f.creators == 1 {
            "creator"
        } else {
            "creators"
        },
        group(f.buyers as f64),
        if f.buyers == 1 { "buyer" } else { "buyers" },
    ));
    out.push(format!(
        "- {} {}, {} graduated.",
        group(f.coins as f64),
        if f.coins == 1 { "coin" } else { "coins" },
        group(f.graduations as f64)
    ));
    if f.known_1h > 0 {
        out.push(format!(
            "- {} of {} looked at were alive an hour after graduating ({}%).",
            f.alive_1h,
            f.known_1h,
            pct(f.alive_1h as f64 * 100.0 / f.known_1h as f64)
        ));
    }
    if let Some(s) = f.share {
        let before = match f.share_prev {
            _ if !f.before_read => format!(
                "the 7 days before compare once a whole week was read live{}",
                f.before_by
                    .map(|t| format!(", by {}", t.format("%b %-d")))
                    .unwrap_or_default()
            ),
            Some(p) => format!("the 7 days before: {}%", pct(p)),
            None => "nobody the 7 days before".to_string(),
        };
        out.push(format!(
            "- Its share of everyone taking part on Pump: {}% ({before}).",
            pct(s)
        ));
    }
    if let Some(s) = &f.stage {
        out.push(format!("- Stage: {}.", s.to_lowercase()));
    }
    if let Some(c) = culture_words(f.lead_hours) {
        let mut c = c;
        if let Some(first) = c.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        out.push(format!(
            "- {c} (the brain's culture radar against the narrative's first coin)."
        ));
    }
    out.push(String::new());
    out.push(format!(
        "{PARTICIPATION_WORDS} Facts from Solana, not advice."
    ));
    out.join("\n")
}

/// The card's chart: people per day over the last 7 days.
pub fn chart(f: &Facts) -> Option<Value> {
    (f.days.len() >= 2).then(|| {
        json!({
            "type": "bar",
            "title": "People taking part per day (UTC)",
            "xKey": "day",
            "series": [{"key": "people", "label": "People"}],
            "data": f.days.iter().map(|(d, n)| json!({"day": d.format("%-d %b").to_string(), "people": n})).collect::<Vec<_>>(),
            "unit": "count",
            "at": null,
        })
    })
}

/// The card's snapshot (`mb-share/1`, kind `narrative`).
pub fn snapshot(f: &Facts) -> Value {
    let (number, line, title) = words(f);
    json!({
        "format": crate::community::social::share::FORMAT,
        "kind": "narrative",
        "asked_at": f.at.timestamp_millis(),
        "question": "",
        "title": title,
        "about": null,
        "answer": answer(f),
        "headline": {"number": number, "line": line},
        "charts": chart(f).into_iter().collect::<Vec<_>>(),
        "evidence": [],
        "flagged": [],
        "sources": ["solana"],
        "bags": false,
        "tags": f.tags,
        "narrative": {
            "slug": f.slug, "label": f.label, "kind": f.kind,
            "day": f.at.date_naive().to_string(),
            "page": format!("#/narratives/{}", f.slug),
            "people": f.people, "share": f.share, "share_prev": f.share_prev,
            "momentum": f.momentum, "stage": f.stage,
        },
    })
}

/// A narrative card's page title (the share system's preview tags).
pub fn og_title(snapshot: &Value) -> String {
    let t = crate::community::ask::clean(snapshot["title"].as_str().unwrap_or(""), 140);
    if t.is_empty() {
        "Narratives on Pump · Matrioshka".to_string()
    } else {
        format!("{t} · Matrioshka")
    }
}

/// The facts of `slug`'s card at `at`: `None` for no active tag, or
/// nobody taking part in it this week.
pub async fn facts(svc: &Service, slug: &str, at: DateTime<Utc>) -> anyhow::Result<Option<Facts>> {
    let pg = &svc.store.pg;
    let Some(tag) = narr::tag(pg, slug).await?.filter(|t| t.status == "active") else {
        return Ok(None);
    };
    let week = narr::stats_window(pg, at - Duration::days(DAYS), at).await?;
    let Some(w) = week
        .iter()
        .find(|w| w.slug == slug)
        .filter(|w| w.participation > 0)
    else {
        return Ok(None);
    };
    let all = narr::tags(pg, false).await?;
    let bigs: Vec<&Tag> = all.iter().filter(|t| t.kind == "big").collect();
    let pair = mb_store::community_narratives_viz::windows(
        pg,
        at - Duration::days(2 * DAYS),
        at - Duration::days(DAYS),
        at,
    )
    .await?;
    let t = movement::totals(&pair, &bigs);
    let before_read = movement::compare(&t).people;
    let before_by = if before_read {
        None
    } else {
        let from = at - Duration::days(2 * DAYS);
        movement::people_by(store::live_since(pg, from).await?, DAYS, at)
    };
    let prev = pair
        .iter()
        .find(|p| p.slug == slug)
        .map_or(0, |p| p.people_prev);
    let stage = narr::latest_stages(pg)
        .await?
        .remove(slug)
        .and_then(|s| s.stage)
        .map(|s| {
            let mut s = s;
            if let Some(f) = s.get_mut(0..1) {
                f.make_ascii_uppercase();
            }
            s
        });
    // Which moved first: only a cultural tag's order, and only when the
    // culture radar has it (read, never written, here).
    let lead_hours = if tag.kind == "culture" {
        match crate::community::culture::views::tag_culture(svc, slug, 30, at).await {
            Ok(Some(v)) => v["order"]["lead_hours"].as_f64(),
            _ => None,
        }
    } else {
        None
    };
    let today = at.date_naive();
    let rows =
        mb_store::community_narratives_viz::days(pg, today - Duration::days(DAYS - 1), today)
            .await?;
    let spark = movement::spark(&rows, slug, today, DAYS);
    let days = spark
        .iter()
        .enumerate()
        .map(|(i, n)| (today - Duration::days(DAYS - 1 - i as i64), *n))
        .collect();
    let label = names::shown(&tag.label).into_owned();
    let mut tags = vec![];
    if let Some(p) = tag.parent.as_deref()
        && let Some(b) = all.iter().find(|x| x.slug == p)
    {
        tags.push(b.json());
    }
    tags.push(tag.json());
    Ok(Some(Facts {
        slug: tag.slug.clone(),
        label,
        kind: tag.kind.clone(),
        tags,
        people: w.participation,
        creators: w.creators,
        buyers: w.buyers,
        coins: w.coins,
        graduations: w.graduations,
        alive_1h: w.alive_1h,
        known_1h: w.alive_1h + w.dying_1h + w.dead_1h,
        share: movement::share(w.participation, t.people_now),
        share_prev: movement::share(prev, t.people_prev).filter(|_| prev > 0 && before_read),
        momentum: movement::momentum(w.participation, t.people_now, prev, t.people_prev)
            .filter(|_| before_read),
        before_read,
        before_by,
        stage,
        lead_hours,
        days,
        at,
    }))
}

/// Why a card wasn't made.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    /// No active narrative has that address.
    NotFound,
    /// Nobody took part in it this week.
    Quiet,
    /// The day's cards are made.
    Limit,
    /// The owner took today's card for this narrative down.
    TakenDown,
    /// This visitor asked for many cards lately: wait this long.
    Visitor(std::time::Duration),
    /// Another request is making this card now.
    Making,
    /// The share screen refused its words (today: kept, never screened again).
    Screened(String),
    /// The words couldn't be screened now (no model, the budget, a failure).
    Unchecked { busy: bool, why: String },
}

/// Today's card for `slug`: the one made already, else made now for the
/// visitor at `ip`. `Ok((row, existing))`.
///
/// A card made already is answered at once (no count, no screen). Anything
/// else is first counted against the visitor ([`super::CARDS_PER_VISITOR`]
/// in [`super::CARD_WINDOW`]) and the day's cards ([`PER_DAY`], the ones
/// taken down included), before any read of the narratives, model call or
/// write; one request at a time makes a card; a card the owner took down
/// today, or one the screen refused today, is refused again at once. Its
/// facts are read on the public reads' pool (`community::reads`).
pub async fn make(
    svc: &Service,
    c: &Community,
    slug: &str,
    ip: &str,
) -> anyhow::Result<Result<(ShareRow, bool), Refusal>> {
    let pg = &svc.store.pg;
    let now = c.now();
    let day = now.date_naive();
    let id = card_id(slug, day);
    if let Some(r) = store::card(pg, &id).await? {
        return Ok(Ok((r, true)));
    }
    if store::taken_down(pg, &id).await? {
        return Ok(Err(Refusal::TakenDown));
    }
    if let Some(why) = c.narratives_viz.refused(&id, day) {
        return Ok(Err(Refusal::Screened(why)));
    }
    if let Err(wait) = c.narratives_viz.allow(ip, std::time::Instant::now()) {
        return Ok(Err(Refusal::Visitor(wait)));
    }
    let Some(_making) = c.narratives_viz.start(&id) else {
        return Ok(Err(Refusal::Making));
    };
    if store::cards_made(pg, day).await? >= PER_DAY {
        return Ok(Err(Refusal::Limit));
    }
    let reads = c.reads.svc(svc);
    if narr::tag(&reads.store.pg, slug)
        .await?
        .is_none_or(|t| t.status != "active")
    {
        return Ok(Err(Refusal::NotFound));
    }
    let Some(f) = facts(&reads, slug, now).await? else {
        return Ok(Err(Refusal::Quiet));
    };
    let mut snap = snapshot(&f);
    names::scrub_json(&mut snap);
    // Its public words checked before it is published (threat model TM-5).
    let screen_on = crate::settings::load(pg)
        .await
        .map(|st| st.get("community.ask.share_screen").as_bool() != Some(false))
        .unwrap_or(true);
    if screen_on {
        let title = snap["title"].as_str().unwrap_or("").to_string();
        let line = snap["headline"]["line"].as_str().unwrap_or("").to_string();
        match crate::community::screen::share_screen(svc, c, &title, &line).await {
            Ok(Ok(())) => {}
            Ok(Err(why)) => {
                c.narratives_viz.refuse(&id, day, &why);
                return Ok(Err(Refusal::Screened(why)));
            }
            Err(crate::ServiceError::OverBudget(m)) => {
                return Ok(Err(Refusal::Unchecked { busy: true, why: m }));
            }
            Err(crate::ServiceError::Conflict(m)) => {
                return Ok(Err(Refusal::Unchecked {
                    busy: false,
                    why: m,
                }));
            }
            Err(e) => return Err(anyhow::anyhow!("{e:?}")),
        }
    }
    let bytes = serde_json::to_vec(&snap).map_or(0, |b| b.len());
    Ok(
        match store::put_card(pg, &id, now, &snap, bytes.min(i32::MAX as usize) as i32).await? {
            Some((row, made)) => Ok((row, !made)),
            // Taken down while it was being made.
            None => Err(Refusal::TakenDown),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn facts() -> Facts {
        let at = Utc.with_ymd_and_hms(2026, 12, 20, 14, 5, 0).unwrap();
        Facts {
            slug: "ai".into(),
            label: "AI & agents".into(),
            kind: "big".into(),
            tags: vec![
                json!({"slug": "ai", "label": "AI & agents", "parent": null, "color": "#8b5cf6"}),
            ],
            people: 312,
            creators: 40,
            buyers: 272,
            coins: 61,
            graduations: 18,
            alive_1h: 12,
            known_1h: 25,
            share: Some(12.4),
            share_prev: Some(9.0),
            momentum: Some(37.8),
            before_read: true,
            before_by: None,
            stage: Some("Growing".into()),
            lead_hours: Some(6.2),
            days: (0..7)
                .map(|i| (at.date_naive() - Duration::days(6 - i), 10 * i as i32))
                .collect(),
            at,
        }
    }

    #[test]
    fn a_card_id_is_one_a_narrative_a_day_and_shaped_like_a_share() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let a = card_id("ai", d);
        assert!(crate::community::social::share::valid_id(&a), "{a}");
        assert_eq!(a, card_id("ai", d));
        assert_ne!(a, card_id("ai", d + Duration::days(1)));
        assert_ne!(a, card_id("animals", d));
    }

    #[test]
    fn the_words_say_people_stage_and_which_moved_first_only_when_known() {
        let f = facts();
        let (n, line, title) = words(&f);
        assert_eq!(n, "312");
        assert_eq!(
            line,
            "people took part in AI & agents this week, growing; culture moved 6 h first."
        );
        assert_eq!(
            title,
            "#ai this week: 312 people, growing, culture moved 6 h first"
        );
        let quiet = Facts {
            stage: None,
            lead_hours: None,
            people: 1,
            ..f.clone()
        };
        let (_, line, title) = words(&quiet);
        assert_eq!(line, "person took part in AI & agents this week.");
        assert_eq!(title, "#ai this week: 1 person");
        assert_eq!(
            culture_words(Some(-50.0)).unwrap(),
            "Pump moved 2 days first"
        );
        assert_eq!(
            culture_words(Some(0.4)).unwrap(),
            "culture and Pump moved within the hour"
        );
        assert_eq!(culture_words(None), None);
    }

    #[test]
    fn the_snapshot_is_a_share_with_facts_and_no_advice() {
        let s = snapshot(&facts());
        assert_eq!(s["kind"], "narrative");
        assert_eq!(s["format"], "mb-share/1");
        assert_eq!(s["question"], "");
        assert_eq!(s["headline"]["number"], "312");
        assert_eq!(s["charts"][0]["data"].as_array().unwrap().len(), 7);
        assert_eq!(s["narrative"]["page"], "#/narratives/ai");
        let a = s["answer"].as_str().unwrap();
        assert!(a.contains("- 312 people took part: 40 creators and 272 first-hour buyers."));
        assert!(a.contains("- 12 of 25 looked at were alive an hour after graduating (48%)."));
        assert!(a.contains(
            "- Its share of everyone taking part on Pump: 12.4% (the 7 days before: 9%)."
        ));
        assert!(a.contains("- Culture moved 6 h first"));
        assert!(a.contains("not advice"));
        // The week before not read live: said, with when it compares; never
        // "nobody", never that its buyers will be counted (the look-back's
        // coins never are).
        let unread = Facts {
            share_prev: None,
            momentum: None,
            before_read: false,
            before_by: Some(chrono::TimeZone::with_ymd_and_hms(&Utc, 2027, 1, 3, 0, 0, 0).unwrap()),
            ..facts()
        };
        let a = snapshot(&unread)["answer"].as_str().unwrap().to_string();
        assert!(
            a.contains("- Its share of everyone taking part on Pump: 12.4% (the 7 days before compare once a whole week was read live, by Jan 3)."),
            "{a}"
        );
        assert!(!a.contains("nobody") && !a.contains("counted yet"), "{a}");
        let a = snapshot(&Facts {
            before_by: None,
            ..unread
        })["answer"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            a.contains("(the 7 days before compare once a whole week was read live)."),
            "{a}"
        );
        for w in ["buy", "sell", "moon", "safe"] {
            assert!(
                !s.to_string().to_lowercase().contains(&format!(" {w} ")),
                "{w}"
            );
        }
        assert_eq!(
            og_title(&s),
            "#ai this week: 312 people, growing, culture moved 6 h first · Matrioshka"
        );
    }
}
