//! The narratives' JSON, the shapes every surface uses (the the surfaces stream
//! draws them; the routes in `http` serve them):
//!
//! - A tag, everywhere: `{"slug", "label", "parent", "color"}` (`parent`
//!   null for a big narrative; a cultural tag's colour is its big
//!   narrative's). An item carries 1–2: its big narrative, then its
//!   cultural tag when it has one ([`tags_of`], [`coin_tags`]).
//! - A coin's narrative ([`coin`], `mb-coin-narrative/1`): what it is
//!   about (only when the line passed its checks), its tags, whether it
//!   claims to be software, how sure the model was, who took part.
//! - A tag's page ([`tag`], `mb-narrative/1`): the tag with its
//!   description and aliases, its big narrative or cultural tags, its
//!   participation over 7 and 28 days and per day, its stage and stage
//!   history, its coins, Pump overall for comparison, its sector (a big
//!   narrative).
//! - The ranking ([`now`], `mb-narratives/1`): tags by participation over a
//!   window, with their stage and survival, and Pump overall.
//!
//! Wallets never appear; coin names and labels pass the name filter (the
//! JSON layer, and `names::shown` here for names drawn into words).

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use mb_store::community_narratives::{self as store, StageRow, Tag, TagRef, WindowStats};
use serde_json::{Value, json};

use crate::Service;
use crate::community::names;

/// The tags of each item of `kind` (`coin`: by mint): the tag JSON shape,
/// big narrative first.
pub async fn tags_of(
    svc: &Service,
    kind: &str,
    refs: &[String],
) -> anyhow::Result<HashMap<String, Vec<Value>>> {
    let m = store::tag_refs(&svc.store.pg, kind, refs).await?;
    Ok(m.into_iter()
        .map(|(k, v)| (k, ordered(&v).iter().map(TagRef::json).collect()))
        .collect())
}

/// Coins' tags (by mint).
pub async fn coin_tags(
    svc: &Service,
    mints: &[String],
) -> anyhow::Result<HashMap<String, Vec<Value>>> {
    tags_of(svc, "coin", mints).await
}

fn ordered(v: &[TagRef]) -> Vec<TagRef> {
    let mut v = v.to_vec();
    v.sort_by_key(|t| (t.layer != "big") as u8);
    v
}

/// Survival in a window: at 1 hour, 24 hours, 7 days, alive/dying/dead with
/// how many were known.
fn survival(w: &WindowStats) -> Value {
    let one = |a: i32, d: i32, x: i32| {
        let known = a + d + x;
        json!({"alive": a, "dying": d, "dead": x, "known": known,
               "alive_pct": (known > 0).then(|| ((a as f64 / known as f64) * 1000.0).round() / 10.0)})
    };
    json!({
        "1h": one(w.alive_1h, w.dying_1h, w.dead_1h),
        "24h": one(w.alive_24h, w.dying_24h, w.dead_24h),
        "7d": one(w.alive_7d, w.dying_7d, w.dead_7d),
    })
}

/// A window's numbers.
pub fn window_json(w: &WindowStats) -> Value {
    json!({
        "participation": w.participation,
        "creators": w.creators,
        "creators_unknown": w.creators_unknown,
        "buyers": w.buyers,
        "buyers_seen": w.buyers_seen,
        "coins": w.coins,
        "coins_read": w.coins_read,
        "graduations": w.graduations,
        "claims_software": w.claims_software,
        "survival": survival(w),
    })
}

/// Pump overall in a window: every coin once (each has one big narrative).
pub fn overall(ws: &[WindowStats], bigs: &[&Tag]) -> WindowStats {
    let mut t = WindowStats {
        slug: "pump".into(),
        ..Default::default()
    };
    for w in ws.iter().filter(|w| bigs.iter().any(|b| b.slug == w.slug)) {
        t.coins += w.coins;
        t.graduations += w.graduations;
        t.creators += w.creators;
        t.creators_unknown += w.creators_unknown;
        t.coins_read += w.coins_read;
        t.buyers += w.buyers;
        t.buyers_seen += w.buyers_seen;
        t.participation += w.participation;
        t.alive_1h += w.alive_1h;
        t.dying_1h += w.dying_1h;
        t.dead_1h += w.dead_1h;
        t.alive_24h += w.alive_24h;
        t.dying_24h += w.dying_24h;
        t.dead_24h += w.dead_24h;
        t.alive_7d += w.alive_7d;
        t.dying_7d += w.dying_7d;
        t.dead_7d += w.dead_7d;
        t.claims_software += w.claims_software;
    }
    t
}

fn stage_json(s: Option<&StageRow>) -> Value {
    match s {
        None => Value::Null,
        Some(s) => json!({"stage": s.stage, "day": s.day.to_string(), "words": s.words,
                          "last3": s.last3, "prev3": s.prev3, "peak3": s.peak3,
                          "peak_day": s.peak_day.map(|d| d.to_string()),
                          "first_day": s.first_day.map(|d| d.to_string())}),
    }
}

/// What participation means, said with every number that uses it.
pub const PARTICIPATION_WORDS: &str = "People, not launches: distinct creators (creators funded by the same wallet count once) plus organic buyers in each coin's first hour after graduating (snipers, same-funder groups and split-supply wallets left out; estimated from a sample where not every trade was read).";

/// The ranking over `days` (1–28) to `now` (`mb-narratives/1`): every tag
/// with coins in the window, most participation first.
pub async fn now(svc: &Service, days: i64, at: DateTime<Utc>) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let days = days.clamp(1, 28);
    let tags = store::tags(pg, false).await?;
    let ws = store::stats_window(pg, at - Duration::days(days), at).await?;
    let stages = store::latest_stages(pg).await?;
    let bigs: Vec<&Tag> = tags.iter().filter(|t| t.kind == "big").collect();
    let list: Vec<Value> = ws
        .iter()
        .filter_map(|w| {
            let t = tags.iter().find(|t| t.slug == w.slug)?;
            let mut v = window_json(w);
            v["tag"] = t.json();
            v["kind"] = json!(t.kind);
            v["description"] = json!(t.description);
            v["stage"] = stage_json(stages.get(&t.slug));
            Some(v)
        })
        .collect();
    let mut v = json!({
        "format": "mb-narratives/1",
        "at": at.timestamp_millis(),
        "days": days,
        "participation": PARTICIPATION_WORDS,
        "pump": window_json(&overall(&ws, &bigs)),
        "narratives": list,
        "sources": ["solana"],
    });
    super::backfill::views::mark_ranking(svc, &mut v, days, at).await?;
    Ok(v)
}

/// A coin's narrative (`mb-coin-narrative/1`), or `None` when it hasn't
/// been read.
pub async fn coin(svc: &Service, mint: &str) -> anyhow::Result<Option<Value>> {
    let pg = &svc.store.pg;
    let Some(n) = store::coin(pg, mint).await? else {
        return Ok(None);
    };
    if n.state != "done" {
        return Ok(Some(
            json!({"format": "mb-coin-narrative/1", "mint": n.mint, "state": n.state,
                              "tags": [], "about": null}),
        ));
    }
    let tags = coin_tags(svc, &[mint.to_string()])
        .await?
        .remove(mint)
        .unwrap_or_default();
    let p = store::participation(pg, mint).await?;
    let buyers = p.as_ref().map(|p| {
        json!({
            "state": p.buyers_state,
            "organic": p.organic_est,
            "exact": p.exact,
            "trades_read": p.tx_read,
            "first_hour_trades": p.trades_1h,
            "snipers": p.snipers,
            "grouped": p.clustered,
            "split": p.split,
            "note": p.note.clone().or_else(|| (p.buyers_state == "pending").then(|| "buyers not counted yet".to_string())),
        })
    });
    let mut v = json!({
        "format": "mb-coin-narrative/1",
        "mint": n.mint,
        "pool": n.pool,
        "state": n.state,
        // What the coin says it is about, screened again with today's words.
        "about": super::distill::about_shown(n.about.as_deref(), n.shown),
        "tags": tags,
        "claims_software": n.claims_software,
        "confidence": n.confidence,
        "at": n.at.timestamp_millis(),
        "started_at": n.started_at.timestamp_millis(),
        "source": n.source,
        "creator_known": p.as_ref().is_some_and(|p| p.creator.is_some()),
        "buyers": buyers,
        "evidence": {"input": n.input_hash.as_deref().map(crate::community::graduations::hex)},
    });
    super::backfill::views::mark_coin(svc, &mut v).await?;
    Ok(Some(v))
}

/// A tag's page (`mb-narrative/1`), or `None` for no such tag (or one the
/// model made that waits for review: never shown, TM-68). A merged tag
/// answers with where it went (`merged_into`) and nothing else.
pub async fn tag(svc: &Service, slug: &str, at: DateTime<Utc>) -> anyhow::Result<Option<Value>> {
    let pg = &svc.store.pg;
    let Some(t) = store::tag(pg, slug)
        .await?
        .filter(|t| t.status != "pending")
    else {
        return Ok(None);
    };
    if t.status == "merged" {
        return Ok(Some(
            json!({"format": "mb-narrative/1", "slug": t.slug, "status": "merged",
                              "merged_into": t.merged_into}),
        ));
    }
    if t.status == "retired" {
        return Ok(Some(
            json!({"format": "mb-narrative/1", "slug": t.slug, "status": "retired"}),
        ));
    }
    let all = store::tags(pg, false).await?;
    let bigs: Vec<&Tag> = all.iter().filter(|x| x.kind == "big").collect();
    let w7 = store::stats_window(pg, at - Duration::days(7), at).await?;
    let w28 = store::stats_window(pg, at - Duration::days(28), at).await?;
    let mine = |ws: &[WindowStats]| {
        ws.iter()
            .find(|w| w.slug == t.slug)
            .cloned()
            .unwrap_or(WindowStats {
                slug: t.slug.clone(),
                ..Default::default()
            })
    };
    let today = at.date_naive();
    let days = store::stats_days(pg, &t.slug, today - Duration::days(27), today).await?;
    let stages = store::stages(pg, &t.slug, today - Duration::days(55)).await?;
    let coins = store::tag_coins(pg, &t.slug, 30).await?;
    let mints: Vec<String> = coins.iter().map(|c| c.mint.clone()).collect();
    let coin_tags = coin_tags(svc, &mints).await?;
    let related: Vec<Value> = match t.kind.as_str() {
        "big" => {
            let ranked: Vec<&WindowStats> = w28.iter().collect();
            let mut kids: Vec<&Tag> = all
                .iter()
                .filter(|x| x.parent.as_deref() == Some(t.slug.as_str()))
                .collect();
            kids.sort_by_key(|k| {
                std::cmp::Reverse(
                    ranked
                        .iter()
                        .find(|w| w.slug == k.slug)
                        .map_or(0, |w| w.participation),
                )
            });
            kids.into_iter().take(30).map(Tag::json).collect()
        }
        _ => all
            .iter()
            .filter(|x| x.kind == "big" && Some(&x.slug) == t.parent.as_ref())
            .map(Tag::json)
            .collect(),
    };
    let sector =
        (t.kind == "big").then(|| json!({"categories": super::market::categories_of(&t.slug)}));
    let mut v = json!({
        "format": "mb-narrative/1",
        "status": "active",
        "tag": t.json(),
        "kind": t.kind,
        "description": t.description,
        "aliases": t.aliases,
        "related": related,
        "participation": PARTICIPATION_WORDS,
        "week": window_json(&mine(&w7)),
        "month": window_json(&mine(&w28)),
        "pump_week": window_json(&overall(&w7, &bigs)),
        "pump_month": window_json(&overall(&w28, &bigs)),
        "days": days.iter().map(|d| json!({
            "day": d.day.to_string(), "participation": d.participation, "creators": d.creators,
            "buyers": d.buyers, "coins": d.coins, "graduations": d.graduations,
        })).collect::<Vec<_>>(),
        "stage": stage_json(stages.last()),
        "stages": stages.iter().map(|s| json!({"day": s.day.to_string(), "stage": s.stage})).collect::<Vec<_>>(),
        "coins": coins.iter().map(|c| json!({
            "mint": c.mint, "pool": c.pool,
            "symbol": c.symbol.as_deref().map(|s| names::ticker(s).into_owned()),
            "name": c.name.as_deref().map(|s| names::shown(s).into_owned()),
            "about": super::distill::about_shown(c.about.as_deref(), true),
            "started_at": c.started_at.timestamp_millis(),
            "graduated": c.graduated, "organic_buyers": c.organic_est, "buyers_exact": c.exact,
            "buyers_state": c.buyers_state, "at_1h": c.at_1h, "at_24h": c.at_24h, "at_7d": c.at_7d,
            "claims_software": c.claims_software,
            "tags": coin_tags.get(&c.mint).cloned().unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "sector": sector,
        "sources": ["solana"],
    });
    super::backfill::views::mark_tag(svc, &mut v, at).await?;
    Ok(Some(v))
}

/// The active tags (`mb-tags/1`): the tag shape with kind and description,
/// big narratives first.
pub async fn tag_list(svc: &Service) -> anyhow::Result<Value> {
    let tags = store::tags(&svc.store.pg, false).await?;
    Ok(json!({
        "format": "mb-tags/1",
        "tags": tags.iter().map(|t| {
            let mut v = t.json();
            v["kind"] = json!(t.kind);
            v["description"] = json!(t.description);
            v
        }).collect::<Vec<_>>(),
    }))
}

/// The owner's view of every tag (`mb-tags-owner/1`): all statuses (the
/// model's tags waiting for review among them), aliases, coins linked (all
/// time and the last 7 days), distinct creators with organic buyers
/// carrying each cultural tag, how many show a pending tag
/// (`public_creators`), open proposals, recent history.
pub async fn owner(svc: &Service, at: DateTime<Utc>) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let tags = store::tags(pg, true).await?;
    let week = store::stats_window(pg, at - Duration::days(7), at).await?;
    let ever = store::stats_window(pg, at - Duration::days(3650), at).await?;
    let props = store::proposals(pg, Some("open"), 100).await?;
    let events = store::tag_events(pg, None, 50).await?;
    let creators = store::tag_creators(pg).await?;
    let cfg = super::Cfg::load(svc).await?;
    let count =
        |ws: &[WindowStats], s: &str| ws.iter().find(|w| w.slug == s).map_or(0, |w| w.coins);
    let label = |s: &str| {
        tags.iter()
            .find(|t| t.slug == s)
            .map(|t| t.label.clone())
            .unwrap_or_else(|| s.to_string())
    };
    Ok(json!({
        "format": "mb-tags-owner/1",
        "tags": tags.iter().map(|t| json!({
            "slug": t.slug, "label": t.label, "parent": t.parent, "color": t.color,
            "kind": t.kind, "description": t.description, "aliases": t.aliases,
            "status": t.status, "merged_into": t.merged_into, "proposed_by": t.proposed_by,
            "created_at": t.created_at.timestamp_millis(),
            "coins_7d": count(&week, &t.slug), "coins": count(&ever, &t.slug),
            "creators": creators.get(&t.slug).copied().unwrap_or(0),
        })).collect::<Vec<_>>(),
        "public_creators": cfg.public_creators,
        "proposals": props.iter().map(|p| json!({
            "id": p.id, "from": p.from_slug, "from_label": label(&p.from_slug),
            "into": p.into_slug, "into_label": label(&p.into_slug), "why": p.why,
            "proposed_at": p.proposed_at.timestamp_millis(),
        })).collect::<Vec<_>>(),
        "history": events.iter().map(|e| json!({
            "at": e.at.timestamp_millis(), "slug": e.slug, "action": e.action,
            "detail": e.detail, "by": e.actor,
        })).collect::<Vec<_>>(),
    }))
}
