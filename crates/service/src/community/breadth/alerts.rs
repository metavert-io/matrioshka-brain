//! Coordinated buying as an alert kind (item 11): one entity's observed
//! buys (traced on chain, each at its own time) into
//! `community.breadth.campaign_min_coins` or more coins of one narrative
//! within `campaign_window_min` minutes, measured between the buys, among
//! coins that started in the last [`RECENT_H`] hours. One alert per
//! narrative, entity and week, the week being the one the run's first buy
//! fell in (so a run seen on both sides of Monday 00:00 UTC is the same
//! alert; never earlier than last week): the entity only as that week's
//! salted hash and pseudonymous label, and its wallets as that week's
//! salted hashes (a later run whose entity shares any wallet with an
//! earlier alert's in the narrative that week is the same entity, even
//! when new maps joined more wallets to it; the alert then takes its
//! current label, so the page and the alert show one pseudonym), at most
//! `campaign_alerts_per_day` a UTC day, the most coins first. Entities that
//! act for many people (launch services, relayers, exchanges) never make
//! one. Words made in code from the numbers: "Coordinated buying in AI &
//! agents: one entity bought early into 9 of its coins within 20 minutes."
//! Each new one goes to:
//! - the narrative's page (`breadth::views::one` lists the window's runs,
//!   `GET /api/community/narratives/breadth` the recent alerts);
//! - the developers' feed as an `alert` event (`"alert": "campaign"`);
//! - the channels (Telegram, X) only when `community.narratives.ui.post`
//!   AND `community.social.post` are on and the channel's keys exist, its
//!   words shortened, never a wallet; each post recorded (`community_posts`,
//!   kind `campaign`) so the owner can take it down.

use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use mb_store::community_breadth::{self as store, Campaign, NewCampaign, Recorded};
use mb_store::community_narratives::{self as nstore, Tag};
use serde_json::{Value, json};

use super::{Cfg, model, views};
use crate::Service;
use crate::community::{Community, names};

pub const KIND: &str = "campaign";
/// Coins whose coordinated buying is alerted: those that started in the
/// last this many hours.
pub const RECENT_H: i64 = 24;
/// Alerts the list shows (the last 7 days).
pub const LISTED: i64 = 20;
/// An entity's wallets kept per alert (as salted hashes): one cap, for what
/// a run hands over and what the row keeps.
pub const MEMBERS_KEPT: usize = store::MEMBERS_KEPT;

/// The weekly salts a pass hashes with: this week's and last week's.
#[derive(Clone, Debug)]
pub struct Salts {
    pub this: (NaiveDate, [u8; 32]),
    pub last: (NaiveDate, [u8; 32]),
}

impl Salts {
    /// The week a run whose first buy was at `first` (unix seconds) is
    /// recorded under, and its salt: the week of its first buy, never
    /// before last week.
    pub fn of(&self, first: i64) -> (NaiveDate, &[u8; 32]) {
        let wk = model::week_of(at(first));
        if wk < self.this.0 {
            (self.last.0, &self.last.1)
        } else {
            (self.this.0, &self.this.1)
        }
    }
}

/// The alert's words, from its numbers only.
pub fn words(label: &str, under: Option<&str>, coins: usize, span_s: i64) -> String {
    let under = under.map(|p| format!(" ({p})")).unwrap_or_default();
    format!(
        "Coordinated buying in {label}{under}: one entity bought early into {coins} of its coins within {}.",
        model::span_words(span_s)
    )
}

/// A channel post's words: the alert, "not advice", the narrative's page.
pub fn post_text(c: &Community, words: &str, slug: &str) -> String {
    format!(
        "{words} Facts from Solana, not advice. {}",
        crate::community::narratives_ui::alerts::page(c, slug)
    )
}

fn at(s: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(s, 0).single().unwrap_or_default()
}

/// The new alerts to record from a world at `now` (pure: the tests drive
/// it), the most coins first.
pub fn found(
    w: &model::World,
    tags: &[Tag],
    cfg: &Cfg,
    salts: &Salts,
    now: DateTime<Utc>,
) -> Vec<NewCampaign> {
    let by: HashMap<&str, &Tag> = tags.iter().map(|t| (t.slug.as_str(), t)).collect();
    let (from, to) = (w.at - RECENT_H * 3600, w.at + 1);
    let mut out = vec![];
    for s in w.slugs_in(from, to) {
        let Some(t) = by.get(s) else { continue };
        let label = names::shown(&t.label).into_owned();
        let parent = t
            .parent
            .as_deref()
            .and_then(|p| by.get(p))
            .map(|p| names::shown(&p.label).into_owned());
        for r in model::campaigns(
            w,
            s,
            from,
            to,
            cfg.campaign_min_coins,
            cfg.campaign_window_min * 60,
        ) {
            let (week, salt) = salts.of(r.first);
            let (hash, name) = model::label(salt, w.key(r.entity));
            let span = r.last - r.first;
            let symbols: Vec<String> = r
                .coins
                .iter()
                .filter_map(|i| w.coins[*i].symbol.as_deref())
                .map(|x| names::ticker(x).into_owned())
                .collect();
            let members: Vec<String> = w
                .members(r.entity, MEMBERS_KEPT)
                .into_iter()
                .map(|x| model::member_hash(salt, x))
                .collect();
            out.push(NewCampaign {
                slug: s.to_string(),
                week,
                entity: hash,
                members,
                label: name.clone(),
                coins: r.coins.len() as i32,
                span_s: span as i32,
                first_at: at(r.first),
                last_at: at(r.last),
                mints: r.coins.iter().map(|i| w.coins[*i].mint.clone()).collect(),
                at: now,
                words: words(&label, parent.as_deref(), r.coins.len(), span),
                facts: json!({
                    "coins": r.coins.len(), "span_s": span, "label": name, "symbols": symbols,
                    "window_min": cfg.campaign_window_min, "min_coins": cfg.campaign_min_coins,
                    "parent": t.parent,
                }),
            });
        }
    }
    out.sort_by(|a, b| {
        b.coins
            .cmp(&a.coins)
            .then(a.first_at.cmp(&b.first_at))
            .then(a.slug.cmp(&b.slug))
    });
    out
}

/// One pass at `now`: the new alerts made (each delivered).
pub async fn pass(
    svc: &Service,
    c: &Community,
    w: &model::World,
    cfg: &Cfg,
    now: DateTime<Utc>,
) -> anyhow::Result<usize> {
    if cfg.campaign_alerts_per_day <= 0 {
        return Ok(0);
    }
    let pg = &svc.store.pg;
    let tags = nstore::tags(pg, false).await?;
    let this = model::week_of(now);
    let last = this - Duration::days(7);
    let salts = Salts {
        this: (this, store::salt(pg, this, rand::random()).await?),
        last: (last, store::salt(pg, last, rand::random()).await?),
    };
    let mut made = 0;
    for a in found(w, &tags, cfg, &salts, now) {
        match store::record_campaign(pg, &a, cfg.campaign_alerts_per_day).await? {
            Recorded::New(id) => {
                made += 1;
                tracing::info!(campaign = id, tag = %a.slug, coins = a.coins, "breadth: coordinated buying");
                deliver(svc, c, id, &a, &tags).await;
            }
            Recorded::Already(_) => {}
            Recorded::Capped => break,
        }
    }
    Ok(made)
}

async fn deliver(svc: &Service, c: &Community, id: i64, a: &NewCampaign, tags: &[Tag]) {
    let tag = tags.iter().find(|t| t.slug == a.slug);
    let parent = tag
        .and_then(|t| t.parent.as_deref())
        .and_then(|p| tags.iter().find(|t| t.slug == p));
    let tag_list: Vec<Value> = parent.into_iter().chain(tag).map(views::tag_json).collect();
    let published = c.now();
    crate::community::fast::events::publish(
        svc,
        c,
        "alert",
        &format!("campaign:{id}"),
        None,
        None,
        json!({
            "alert": KIND,
            "kind": KIND,
            "tag": tag.map(views::tag_json),
            "tags": tag_list,
            "words": a.words,
            "facts": a.facts,
            "page": format!("#/narratives/{}", a.slug),
            "latency": {"read_at": a.at.timestamp_millis(), "published_at": published.timestamp_millis(),
                        "ms": {"published": (published - a.at).num_milliseconds()}},
        }),
    )
    .await;
    // The channels, behind the narratives' switch (and posting's).
    let post = crate::community::narratives_ui::UiCfg::load(svc)
        .await
        .map(|u| u.post)
        .unwrap_or(false);
    if post {
        let ch = c.social.channels();
        if ch.any() {
            let text = post_text(c, &a.words, &a.slug);
            crate::community::social::post::post_all(
                svc,
                &ch,
                KIND,
                &id.to_string(),
                &text,
                None,
                published,
            )
            .await;
        }
    }
}

/// An alert as pages show it (the coins, never who).
pub fn alert_json(a: &Campaign) -> Value {
    json!({
        "id": a.id,
        "kind": KIND,
        "at": a.at.timestamp_millis(),
        "words": a.words,
        "tag": {"slug": a.slug, "label": names::shown(&a.tag_label), "parent": a.parent, "color": a.color},
        "coins": a.coins,
        "span_s": a.span_s,
        "label": a.label,
        "symbols": a.facts["symbols"],
        "page": format!("#/narratives/{}", a.slug),
        "removed": a.removed_at.is_some(),
    })
}

/// The last 7 days' alerts, as the list shows them.
pub async fn recent(svc: &Service, now: DateTime<Utc>) -> anyhow::Result<Vec<Value>> {
    Ok(store::campaigns(
        &svc.store.pg,
        None,
        now - chrono::Duration::days(7),
        false,
        LISTED,
    )
    .await?
    .iter()
    .map(alert_json)
    .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_store::community_breadth::{CoinFacts, NarrCoin};

    fn tag(slug: &str, label: &str) -> Tag {
        Tag {
            slug: slug.into(),
            kind: "big".into(),
            label: label.into(),
            description: String::new(),
            aliases: vec![],
            parent: None,
            status: "active".into(),
            merged_into: None,
            color: None,
            sort: 0,
            proposed_by: "owner".into(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    /// A run seen on both sides of Monday 00:00 UTC is recorded under the
    /// week of its first buy, with that week's salt (F1): Monday's pass
    /// finds Sunday's alert again instead of making a second one. A run
    /// that starts this week is this week's.
    #[test]
    fn a_run_across_monday_keeps_the_week_of_its_first_buy() {
        // Sunday 20 Dec 2026, 23:40 UTC on: five coins four minutes apart,
        // the same wallet's buy traced in each.
        let sunday = Utc.with_ymd_and_hms(2026, 12, 20, 23, 40, 0).unwrap();
        let coins: Vec<(NarrCoin, Option<CoinFacts>)> = (0..5)
            .map(|i| {
                let at = sunday + Duration::minutes(4 * i);
                let mint = format!("a{i}");
                (
                    NarrCoin {
                        mint: mint.clone(),
                        started_at: at,
                        graduated_at: Some(at),
                        buyers_state: "done".into(),
                        slugs: vec!["ai".into()],
                        symbol: Some(format!("A{i}")),
                        ..Default::default()
                    },
                    Some(CoinFacts {
                        mint,
                        early: json!([{"w": ["W"], "pct": 4.0, "buy_at": at.timestamp() + 30,
                                       "buys": [["W", at.timestamp() + 30]]}]),
                        groups: json!([]),
                        doc_latest: 1,
                        ..Default::default()
                    }),
                )
            })
            .collect();
        let monday = Utc.with_ymd_and_hms(2026, 12, 21, 0, 10, 0).unwrap();
        let w = model::build(
            monday,
            monday - Duration::days(56),
            coins,
            &[],
            &HashMap::new(),
            20,
        );
        let cfg = Cfg::from_settings(&crate::settings::Settings::defaults());
        let this = model::week_of(monday);
        let last = this - Duration::days(7);
        let salts = Salts {
            this: (this, [7u8; 32]),
            last: (last, [9u8; 32]),
        };
        let found = found(&w, &[tag("ai", "AI & agents")], &cfg, &salts, monday);
        assert_eq!(found.len(), 1);
        let a = &found[0];
        assert_eq!(a.week, last, "the week of its first buy (Sunday)");
        assert_eq!(a.week.to_string(), "2026-12-14");
        assert_eq!(
            a.entity,
            model::label(&[9u8; 32], "W").0,
            "hashed with that week's salt"
        );
        assert_eq!(a.members, vec![model::member_hash(&[9u8; 32], "W")]);
        assert_eq!(a.label, model::label(&[9u8; 32], "W").1);
        assert_eq!(a.span_s, 16 * 60, "between its first and last buy");
        // A first buy this week: this week's.
        assert_eq!(salts.of(monday.timestamp()).0, this);
        // Never earlier than last week.
        assert_eq!(salts.of((monday - Duration::days(30)).timestamp()).0, last);
    }
}
