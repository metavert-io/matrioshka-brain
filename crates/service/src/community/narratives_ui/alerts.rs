//! Emerging-trend alerts (item 18), on participation, never on launches: a
//! cultural tag whose life cycle says `emerging` (its first coins came
//! within the last 7 days) and that, over the coins that started in its
//! last 3 days (today and the 2 days before, UTC), real people took part
//! in: at least `community.narratives.ui.alert_min_people` people (distinct
//! creators, those funded by the same wallet counting once, plus organic
//! first-hour buyers) from at least `alert_min_creators` distinct creators.
//! A burst of launches by one actor counts as one creator and no buyers, so
//! it never makes an alert.
//!
//! One alert a tag, ever ("emerging" happens once); at most
//! `alerts_per_day` a UTC day, the most people first. Words made in code
//! from the numbers: "Emerging narrative: Pope Leo (Celebrities & people).
//! 142 people took part in 3 days: 4 creators and 138 first-hour buyers
//! across 6 coins, 3 of them graduated." Each new alert goes to:
//! - the Brain Cam's Narratives panel (`GET /api/community/narratives/alerts`);
//! - the developers' feed as an `alert` event (`"alert": "narrative"`);
//! - the inbox of every wallet watching a coin in the narrative (and so its
//!   Telegram DM when linked), within the watch's own caps;
//! - the channels (Telegram, X), only when `community.narratives.ui.post`
//!   AND `community.social.post` are on and the channel's keys exist; each
//!   post recorded (`community_posts`, kind `narrative`) so the owner can
//!   take it down.

use chrono::{DateTime, Duration, Utc};
use mb_store::community_narratives::{self as nstore, Tag, WindowStats};
use mb_store::community_narratives_ui::{
    self as store, NarrativeAlert, NewNarrativeAlert, Recorded,
};
use serde_json::{Value, json};

use super::UiCfg;
use crate::Service;
use crate::community::narratives::day_start;
use crate::community::{Community, names, watch};

pub const KIND: &str = "emerging";
/// The window the people are counted over: today and the 2 days before.
pub const DAYS: i64 = 3;

/// A tag that qualifies, with its numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Emerging {
    pub tag: Tag,
    pub parent: Option<String>,
    pub w: WindowStats,
    pub first_day: Option<chrono::NaiveDate>,
}

/// The cultural tags that qualify now, the most people first.
pub fn qualify(
    tags: &[Tag],
    stages: &std::collections::HashMap<String, nstore::StageRow>,
    window: &[WindowStats],
    cfg: &UiCfg,
    now: DateTime<Utc>,
) -> Vec<Emerging> {
    let yesterday = now.date_naive() - Duration::days(1);
    let mut out: Vec<Emerging> = tags
        .iter()
        .filter(|t| t.kind == "culture" && t.status == "active")
        .filter_map(|t| {
            let s = stages.get(&t.slug)?;
            if s.stage.as_deref() != Some(KIND) || s.day < yesterday {
                return None;
            }
            let w = window.iter().find(|w| w.slug == t.slug)?;
            (i64::from(w.participation) >= cfg.min_people
                && i64::from(w.creators) >= cfg.min_creators)
                .then(|| Emerging {
                    tag: t.clone(),
                    parent: t.parent.as_ref().and_then(|p| {
                        tags.iter()
                            .find(|x| &x.slug == p)
                            .map(|x| names::shown(&x.label).into_owned())
                    }),
                    w: w.clone(),
                    first_day: s.first_day,
                })
        })
        .collect();
    out.sort_by(|a, b| {
        b.w.participation
            .cmp(&a.w.participation)
            .then_with(|| a.tag.slug.cmp(&b.tag.slug))
    });
    out
}

fn plural(n: i32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The alert's words, from its numbers only.
pub fn words(e: &Emerging) -> String {
    let label = names::shown(&e.tag.label);
    let under = e
        .parent
        .as_deref()
        .map(|p| format!(" ({p})"))
        .unwrap_or_default();
    let grads = match e.w.graduations {
        0 => String::new(),
        n if n == e.w.coins => {
            format!(
                ", {}",
                if n == 1 {
                    "and it graduated".into()
                } else {
                    "all of them graduated".to_string()
                }
            )
        }
        n => format!(", {n} of them graduated"),
    };
    format!(
        "Emerging narrative: {label}{under}. {} took part in {DAYS} days: {} and {} across {}{grads}.",
        plural(e.w.participation, "person", "people"),
        plural(e.w.creators, "creator", "creators"),
        plural(e.w.buyers, "first-hour buyer", "first-hour buyers"),
        plural(e.w.coins, "coin", "coins"),
    )
}

/// The facts an alert keeps (its words are made from these).
pub fn facts(e: &Emerging) -> Value {
    json!({
        "days": DAYS, "people": e.w.participation, "creators": e.w.creators, "buyers": e.w.buyers,
        "coins": e.w.coins, "coins_read": e.w.coins_read, "graduations": e.w.graduations,
        "first_day": e.first_day.map(|d| d.to_string()), "parent": e.tag.parent,
    })
}

/// One pass at `now`: the new alerts made (each delivered).
pub async fn pass(svc: &Service, c: &Community, now: DateTime<Utc>) -> anyhow::Result<usize> {
    let cfg = UiCfg::load(svc).await?;
    if !cfg.alerts || cfg.per_day == 0 {
        return Ok(0);
    }
    let pg = &svc.store.pg;
    let tags = nstore::tags(pg, false).await?;
    let stages = nstore::latest_stages(pg).await?;
    let from = day_start(now) - Duration::days(DAYS - 1);
    let window = nstore::stats_window(pg, from, now + Duration::seconds(1)).await?;
    // Breadth-gated (breadth): people as entities where the
    // ownership maps cover the coins (said in the words either way).
    let gates =
        crate::community::breadth::gates::window(svc, from, now + Duration::seconds(1)).await;
    let window = gates.apply(window);
    let mut made = 0;
    for e in qualify(&tags, &stages, &window, &cfg, now) {
        if let Some(why) = gates.holds_back(&e.tag.slug) {
            tracing::info!(tag = %e.tag.slug, why, "narratives: an emerging trend held back by breadth");
            continue;
        }
        let mut f = facts(&e);
        f["breadth"] = gates.facts(&e.tag.slug);
        let a = NewNarrativeAlert {
            slug: e.tag.slug.clone(),
            kind: KIND.into(),
            at: now,
            words: gates.worded(&e.tag.slug, words(&e)),
            facts: f,
        };
        match store::record_alert(pg, &a, cfg.per_day).await? {
            Recorded::New(id) => {
                made += 1;
                tracing::info!(alert = id, tag = %a.slug, "narratives: an emerging trend");
                deliver(svc, c, &cfg, id, &e, &a).await;
            }
            Recorded::Already => {}
            Recorded::Capped => break,
        }
    }
    Ok(made)
}

/// The tag's page on the site.
pub fn page(c: &Community, slug: &str) -> String {
    format!(
        "{}/#/narratives/{slug}",
        crate::community::social::site_url(c)
    )
}

/// A channel post's words: the alert, "not advice", the narrative's page.
pub fn post_text(c: &Community, words: &str, slug: &str) -> String {
    format!("{words} Facts from Solana, not advice. {}", page(c, slug))
}

/// The tags an alert carries: its big narrative, then the tag.
fn alert_tags(e: &Emerging, tags: &[Tag]) -> Vec<Value> {
    let mut out = vec![];
    if let Some(p) = e
        .tag
        .parent
        .as_ref()
        .and_then(|p| tags.iter().find(|t| &t.slug == p))
    {
        out.push(super::attach::tag_of(&p.json()).unwrap_or(Value::Null));
    }
    out.push(super::attach::tag_of(&e.tag.json()).unwrap_or(Value::Null));
    out.retain(|t| !t.is_null());
    out
}

async fn deliver(
    svc: &Service,
    c: &Community,
    cfg: &UiCfg,
    id: i64,
    e: &Emerging,
    a: &NewNarrativeAlert,
) {
    let pg = &svc.store.pg;
    let all = nstore::tags(pg, false).await.unwrap_or_default();
    let tags = alert_tags(e, &all);
    // The developers' feed.
    let published = c.now();
    crate::community::fast::events::publish(
        svc,
        c,
        "alert",
        &format!("narrative:{id}"),
        None,
        None,
        json!({
            "alert": "narrative",
            "kind": KIND,
            "tag": tags.last(),
            "tags": tags,
            "words": a.words,
            "facts": a.facts,
            "page": format!("#/narratives/{}", a.slug),
            "latency": {"read_at": a.at.timestamp_millis(), "published_at": published.timestamp_millis(),
                        "ms": {"published": (published - a.at).num_milliseconds()}},
        }),
    )
    .await;
    // Watchlists' inboxes: the wallets watching a coin in it.
    match store::watched_in(pg, &a.slug).await {
        Ok(coins) if !coins.is_empty() => {
            let st = watch::WatchSettings::load(svc).await;
            let stakes = watch::staked_map(c).await.ok();
            if let Ok(st) = st {
                for (pool, _mint, symbol) in coins {
                    let coin = watch::coin_name(symbol.as_deref(), &pool);
                    let d = watch::Draft {
                        pool: pool.clone(),
                        kind: "narrative",
                        source: format!("narrative:{}:{}", a.slug, KIND),
                        at: a.at,
                        words: format!("{coin} is in it. {}", a.words),
                        facts: json!({"tag": a.slug, "alert": id, "facts": a.facts}),
                        evidence: None,
                    };
                    if let Err(e) = watch::notify(svc, c, &st, stakes.as_ref(), &d).await {
                        tracing::warn!(error = %format!("{e:#}"), "narratives: an inbox alert failed");
                    }
                }
            }
        }
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %format!("{e:#}"), "narratives: reading watchers failed"),
    }
    // The channels, behind their own switch (and posting's).
    if cfg.post {
        let ch = c.social.channels();
        if ch.any() {
            let text = post_text(c, &a.words, &a.slug);
            crate::community::social::post::post_all(
                svc,
                &ch,
                "narrative",
                &id.to_string(),
                &text,
                None,
                published,
            )
            .await;
        }
    }
}

/// An alert as pages show it.
pub fn alert_json(a: &NarrativeAlert) -> Value {
    let tag = json!({"slug": a.slug, "label": names::shown(&a.label), "parent": a.parent, "color": a.color});
    json!({
        "id": a.id, "kind": a.kind, "at": a.at.timestamp_millis(), "words": a.words,
        "tag": tag, "facts": a.facts, "page": format!("#/narratives/{}", a.slug),
        "removed": a.removed_at.is_some(),
    })
}

/// The rule in words, for the panel.
pub fn rule_words(cfg: &UiCfg) -> String {
    format!(
        "A new cultural tag (its first coins within 7 days) that at least {} people took part in over {DAYS} days, from at least {} different creators: never a burst of launches.",
        cfg.min_people, cfg.min_creators
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone};
    use std::collections::HashMap;

    fn tag(slug: &str, kind: &str, parent: Option<&str>, label: &str) -> Tag {
        Tag {
            slug: slug.into(),
            kind: kind.into(),
            label: label.into(),
            description: String::new(),
            aliases: vec![],
            parent: parent.map(String::from),
            status: "active".into(),
            merged_into: None,
            color: Some("#ec4899".into()),
            sort: 100,
            proposed_by: "model".into(),
            created_at: Utc.timestamp_opt(1_797_000_000, 0).unwrap(),
            updated_at: Utc.timestamp_opt(1_797_000_000, 0).unwrap(),
        }
    }

    fn stage(slug: &str, st: &str, day: NaiveDate) -> nstore::StageRow {
        nstore::StageRow {
            slug: slug.into(),
            day,
            stage: Some(st.into()),
            last3: 0.0,
            prev3: 0.0,
            peak3: 0.0,
            peak_day: None,
            first_day: Some(day),
            coins_28d: 5,
            words: String::new(),
        }
    }

    fn w(slug: &str, people: i32, creators: i32, coins: i32, grads: i32) -> WindowStats {
        WindowStats {
            slug: slug.into(),
            participation: people,
            creators,
            buyers: people - creators,
            coins,
            coins_read: coins,
            graduations: grads,
            ..Default::default()
        }
    }

    #[test]
    fn people_not_launches_make_an_alert() {
        let now = Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap();
        let today = now.date_naive();
        let tags = vec![
            tag("people", "big", None, "Celebrities & people"),
            tag("pope-leo", "culture", Some("people"), "Pope Leo"),
            tag("burst", "culture", Some("people"), "Burst"),
            tag("old", "culture", Some("people"), "Old"),
            tag("stale", "culture", Some("people"), "Stale"),
            tag("small", "culture", Some("people"), "Small"),
        ];
        let stages: HashMap<String, nstore::StageRow> = [
            stage("pope-leo", "emerging", today),
            stage("burst", "emerging", today),
            stage("old", "growing", today),
            stage("stale", "emerging", today - Duration::days(3)),
            stage("small", "emerging", today),
            stage("people", "emerging", today),
        ]
        .into_iter()
        .map(|s| (s.slug.clone(), s))
        .collect();
        let window = vec![
            w("pope-leo", 142, 4, 6, 3),
            // Thirty launches by one creator (and their funded copies): one
            // creator, no organic buyers.
            w("burst", 1, 1, 30, 0),
            w("old", 500, 20, 10, 5),
            w("stale", 500, 20, 10, 5),
            w("small", 99, 5, 3, 1),
            w("people", 900, 30, 40, 20),
        ];
        let cfg = UiCfg::from_settings(&crate::settings::Settings::defaults());
        let got = qualify(&tags, &stages, &window, &cfg, now);
        assert_eq!(
            got.iter().map(|e| e.tag.slug.as_str()).collect::<Vec<_>>(),
            vec!["pope-leo"],
            "a burst, a growing tag, a stale stage, too few people and a big narrative make none"
        );
        assert_eq!(
            words(&got[0]),
            "Emerging narrative: Pope Leo (Celebrities & people). 142 people took part in 3 days: 4 creators and 138 first-hour buyers across 6 coins, 3 of them graduated."
        );
        // Enough people from too few creators: none either.
        let cfg2 = UiCfg {
            min_creators: 5,
            ..cfg.clone()
        };
        assert!(qualify(&tags, &stages, &window, &cfg2, now).is_empty());
        let one = Emerging {
            w: w("pope-leo", 101, 1, 1, 1),
            ..got[0].clone()
        };
        assert_eq!(
            words(&one),
            "Emerging narrative: Pope Leo (Celebrities & people). 101 people took part in 3 days: 1 creator and 100 first-hour buyers across 1 coin, and it graduated."
        );
        let f = facts(&got[0]);
        assert_eq!(
            (f["people"].as_i64(), f["creators"].as_i64()),
            (Some(142), Some(4))
        );
        for bad in ["buy ", "sell", "moon", "scam", "will "] {
            assert!(!words(&got[0]).to_lowercase().contains(bad), "{bad}");
        }
    }
}
