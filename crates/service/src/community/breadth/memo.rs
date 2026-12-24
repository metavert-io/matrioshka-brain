//! The System 2 research item (item 15): "Does breadth predict which
//! narratives last?", through the brain's memo path. Once a week (ISO
//! weeks, UTC; from [`READ_S`] after Monday 00:00, when the week before's
//! last coins have had their first-hour buyers read) the job puts the data
//! in the evidence store and an agenda
//! item for it (subject `market`, kind [`KIND`]), whose reason is the
//! memo's template: what to answer, the sections to write, where each
//! number is in the evidence (JSON pointers), and the limits to say. A
//! research run (an agent, or a holders' round) takes it like any agenda
//! item and stores a grounded memo with `memo.submit`, citing the evidence.
//!
//! The data, from the world (no reads beyond the stored facts): every
//! narrative and complete week in it with enough early buys (at least
//! `community.breadth.min_buys`) and the next week after it, that next week
//! ended at least [`READ_S`] before (a coin's first-hour buyers are read
//! within that long of its start; an unread coin counts no people, so a
//! fresher next week would look emptier than it was): that week's
//! breadth (early buys, entities, the Nakamoto coefficient, effective
//! buyers, the top five's share, its class) and the next week's people
//! (distinct creators plus first-hour buyers), and whether it kept at
//! least half of them ("lasted"). A summary by class: how many, how many
//! lasted, the median of next week's people over this week's.
//!
//! TODO (Proof of Foresight): this branch has no Proof of Foresight code
//! path, so no PoF question is entered. When it lands, enter one each
//! week: "Of this week's narratives, will more of the broad ones (10 or
//! more entities making half their early buying) than of the narrow ones
//! keep half their people next week?", sealed with this week's evidence
//! hash and judged from the next week's data. Said in the template too.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use mb_store::evidence::NewEvidence;
use serde_json::{Value, json};

use super::{Cfg, model};
use crate::Service;

pub const SUBJECT: &str = "market";
pub const KIND: &str = "narrative_breadth";
pub const QUESTION: &str = "Does breadth predict which narratives last?";
/// The item stays open this long (a week and a day).
pub const TTL_S: i64 = 8 * 86_400;
/// Its score on the agenda.
pub const SCORE: f64 = 2.0;
/// Narrative-weeks under which the template says too few to say.
pub const MIN_ROWS: usize = 20;
/// "Lasted": next week's people at least this share of this week's.
pub const LASTED: f64 = 0.5;
pub const CURSOR: &str = "breadth:memo";

const WEEK: i64 = 7 * 86_400;
/// How long after a coin starts its first-hour buyers may still be read
/// (participation's window): a next week counts only once this has passed.
pub const READ_S: i64 = crate::community::narratives::participation::WINDOW_H * 3600;

/// The data (see the module doc) from a world.
pub fn dataset(w: &model::World, cfg: &Cfg) -> Value {
    // Complete weeks with a full next week inside the world, whose coins'
    // first-hour buyers had their time to be read.
    let first = {
        let t = DateTime::<Utc>::from_timestamp(w.from, 0).unwrap_or_default();
        let monday = model::week_of(t);
        let start = monday
            .and_hms_opt(0, 0, 0)
            .map_or(w.from, |d| d.and_utc().timestamp());
        if start < w.from { start + WEEK } else { start }
    };
    let mut rows = vec![];
    let mut wk = first;
    while wk + 2 * WEEK + READ_S <= w.at {
        for s in w.slugs_in(wk, wk + WEEK) {
            let c = model::concentration(w, s, wk, wk + WEEK);
            let class = model::class(&c, cfg.min_buys);
            if !matches!(class, "few" | "some" | "broad") {
                continue;
            }
            let next = model::concentration(w, s, wk + WEEK, wk + 2 * WEEK);
            let ratio = (c.people > 0).then(|| model::round2(next.people as f64 / c.people as f64));
            rows.push(json!({
                "slug": s,
                "week": DateTime::<Utc>::from_timestamp(wk, 0).map(|d| d.date_naive().to_string()),
                "buys": c.buys, "entities": c.entities, "nakamoto": c.nakamoto,
                "effective": c.effective, "top5_pct": c.top5_pct, "class": class,
                "coins_mapped": c.coins_mapped, "coins": c.coins,
                "people": c.people, "people_next_week": next.people, "ratio": ratio,
                "lasted": ratio.is_some_and(|r| r >= LASTED),
            }));
        }
        wk += WEEK;
    }
    let mut by: BTreeMap<&str, (usize, usize, Vec<f64>)> = BTreeMap::new();
    for r in &rows {
        let k = match r["class"].as_str() {
            Some("broad") => "broad",
            Some("some") => "some",
            _ => "few",
        };
        let e = by.entry(k).or_default();
        e.0 += 1;
        e.1 += (r["lasted"] == true) as usize;
        if let Some(x) = r["ratio"].as_f64() {
            e.2.push(x);
        }
    }
    let summary: serde_json::Map<String, Value> = ["broad", "some", "few"]
        .iter()
        .map(|k| {
            let (n, lasted, mut ratios) = by.remove(k).unwrap_or_default();
            ratios.sort_by(|a, b| a.total_cmp(b));
            let median = (!ratios.is_empty()).then(|| {
                let m = ratios.len() / 2;
                if ratios.len() % 2 == 1 {
                    ratios[m]
                } else {
                    model::round2((ratios[m - 1] + ratios[m]) / 2.0)
                }
            });
            (
                k.to_string(),
                json!({"narrative_weeks": n, "lasted": lasted,
                       "lasted_pct": (n > 0).then(|| model::round2(lasted as f64 / n as f64 * 100.0)),
                       "median_ratio": median}),
            )
        })
        .collect();
    json!({
        "format": "mb-breadth-research/1",
        "question": QUESTION,
        "at": DateTime::<Utc>::from_timestamp(w.at, 0).map(|d| d.to_rfc3339()),
        "lasted_means": format!("next week's people at least {}% of this week's", (LASTED * 100.0) as i64),
        "classes": super::views::classes(cfg),
        "min_buys": cfg.min_buys,
        "rows": rows,
        "summary": Value::Object(summary),
    })
}

/// The item's reason: the memo's template (with the evidence's hash).
pub fn template(data: &Value, hash: &str) -> String {
    let n = data["rows"].as_array().map_or(0, Vec::len);
    let enough = if n < MIN_ROWS {
        format!(
            " There are {n} narrative-weeks so far (under {MIN_ROWS}): say it is too few to tell, give the counts, and don't compare rates."
        )
    } else {
        String::new()
    };
    format!(
        "Research: {QUESTION} The data is evidence {hash} (format mb-breadth-research/1): each narrative-week with enough early buys, its breadth (rows/i/class, nakamoto, effective, top5_pct, entities, buys) and its people the next week (people, people_next_week, ratio, lasted), and a summary by class (/summary/broad, /summary/some, /summary/few: narrative_weeks, lasted, lasted_pct, median_ratio).{enough} \
Write a memo with subject market and these sections, every number cited to the evidence by its JSON pointer: \
1 How breadth is counted (classes and what lasted means, from /classes and /lasted_means). \
2 Broad and narrow narratives (how many narrative-weeks in each class). \
3 What happened the next week (lasted and the median ratio, by class). \
4 What this can't say (how few weeks there are, coins without ownership maps, that this describes the past and is not a forecast). \
Facts only: no advice, no predictions, no names of people or wallets. \
TODO (Proof of Foresight): no PoF question yet, as this branch has no PoF code path; when it lands, each week's broad-vs-narrow comparison becomes a sealed PoF question."
    )
}

/// Whether this week's item may be made at `now`: [`READ_S`] after its
/// Monday 00:00 UTC, when last week's coins have had their buyers read.
pub fn settled(now: DateTime<Utc>) -> bool {
    model::week_of(now)
        .and_hms_opt(0, 0, 0)
        .is_some_and(|m| now.timestamp() >= m.and_utc().timestamp() + READ_S)
}

/// Once a week, from [`READ_S`] after its Monday (or `force`): the data
/// stored as evidence and the agenda item put (refreshed if still open).
/// Returns the item's id.
pub async fn pass(
    svc: &Service,
    w: &model::World,
    cfg: &Cfg,
    now: DateTime<Utc>,
    force: bool,
) -> anyhow::Result<Option<i64>> {
    let pg = &svc.store.pg;
    let week = model::week_of(now).to_string();
    if !force
        && (!settled(now)
            || mb_store::community::cursor(pg, CURSOR).await?.as_deref() == Some(week.as_str()))
    {
        return Ok(None);
    }
    let data = dataset(w, cfg);
    let bytes = serde_json::to_vec(&data)?;
    let h = svc
        .store
        .evidence
        .put(NewEvidence {
            source: "community",
            endpoint: "breadth.research",
            params: json!({"week": week, "question": QUESTION}),
            status: 200,
            fetched_at: now,
            latency_ms: None,
            items: data["rows"].as_array().map_or(0, Vec::len) as i32,
            bytes: &bytes,
        })
        .await?;
    let hash = crate::community::graduations::hex(&h);
    let id = mb_store::mind::agenda_put(
        pg,
        SUBJECT,
        KIND,
        &template(&data, &hash),
        SCORE,
        &json!([{"evidence": hash}]),
        TTL_S,
    )
    .await?;
    mb_store::community::set_cursor(pg, CURSOR, &week).await?;
    Ok(Some(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use mb_store::community_breadth::NarrCoin;
    use std::collections::HashMap;

    /// The newest next week counts only once its coins' first hours could
    /// be read (F3): minutes after Monday its last coins are still unread
    /// and would make "lasted" look false.
    #[test]
    fn a_next_week_counts_once_its_buyers_could_be_read() {
        let t = |d: u32, h: u32| Utc.with_ymd_and_hms(2026, 12, d, h, 0, 0).unwrap();
        // Hat Cat: broad the week of Monday 7 Dec; the next week (14 Dec)
        // as busy, but its Sunday coins' buyers aren't read yet.
        let mut coins = vec![];
        for (week_start, read) in [(7u32, true), (14, false)] {
            for i in 0..4u32 {
                let ws: Vec<String> = (0..5).map(|k| format!("b{week_start}{i}{k}")).collect();
                let day = week_start + if read { i } else { 6 };
                coins.push(NarrCoin {
                    mint: format!("h{week_start}{i}"),
                    started_at: t(day, 20),
                    creator_key: Some(format!("c{week_start}{i}")),
                    buyers_state: if read || i < 1 { "done" } else { "pending" }.into(),
                    organic_est: Some(5),
                    organic_wallets: ws,
                    slugs: vec!["hat-cat".into()],
                    ..Default::default()
                });
            }
        }
        let cfg = Cfg::from_settings(&crate::settings::Settings::defaults());
        let world = |at: DateTime<Utc>| {
            let pairs = coins.iter().cloned().map(|c| (c, None)).collect();
            model::build(
                at,
                at - chrono::Duration::days(super::super::SPAN_DAYS),
                pairs,
                &[],
                &HashMap::new(),
                20,
            )
        };
        let row = |d: &Value| {
            d["rows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["week"] == "2026-12-07")
                .cloned()
        };
        // Monday 21 Dec, 00:10: the week of 7 Dec isn't in the data yet.
        let monday = t(21, 0) + chrono::Duration::minutes(10);
        assert!(row(&dataset(&world(monday), &cfg)).is_none());
        assert!(!settled(monday));
        // Wednesday 23 Dec, 00:10: it is (whatever was read by then).
        let wed = t(23, 0) + chrono::Duration::minutes(10);
        assert!(settled(wed));
        assert!(row(&dataset(&world(wed), &cfg)).is_some());
    }

    #[test]
    fn weeks_with_a_next_week_make_rows_and_a_summary() {
        // Mondays: 2026-11-30, 12-07, 12-14. Broad in week one (20 buyers
        // each once), kept up the next week; narrow (2 buyers in 6 coins)
        // and gone the next.
        let t = |d: u32, h: u32| Utc.with_ymd_and_hms(2026, 12, d, h, 0, 0).unwrap();
        let mut coins = vec![];
        for i in 0..4u32 {
            let ws: Vec<String> = (0..5).map(|k| format!("b{i}{k}")).collect();
            for (day, tag) in [(1 + i, "broad-one"), (8 + i, "broad-one")] {
                coins.push(NarrCoin {
                    mint: format!("{tag}{day}"),
                    started_at: t(day, 1),
                    creator_key: Some(format!("c{day}")),
                    buyers_state: "done".into(),
                    organic_est: Some(5),
                    organic_wallets: ws.iter().map(|w| format!("{w}{day}")).collect(),
                    slugs: vec![tag.into()],
                    ..Default::default()
                });
            }
        }
        for i in 0..6u32 {
            coins.push(NarrCoin {
                mint: format!("narrow{i}"),
                started_at: t(1 + i % 5, 2),
                creator_key: Some("one".into()),
                buyers_state: "done".into(),
                organic_est: Some(2),
                organic_wallets: vec!["whale".into(), "w2".into()],
                slugs: vec!["narrow-one".into()],
                ..Default::default()
            });
        }
        let pairs = coins.into_iter().map(|c| (c, None)).collect();
        let w = model::build(
            t(20, 0),
            t(20, 0) - chrono::Duration::days(super::super::SPAN_DAYS),
            pairs,
            &[],
            &HashMap::new(),
            20,
        );
        let cfg = Cfg::from_settings(&crate::settings::Settings::defaults());
        let d = dataset(&w, &cfg);
        let rows = d["rows"].as_array().unwrap();
        let broad = rows
            .iter()
            .find(|r| r["slug"] == "broad-one" && r["week"] == "2026-11-30")
            .unwrap();
        assert_eq!(broad["class"], "broad");
        assert_eq!(broad["lasted"], true);
        let narrow = rows.iter().find(|r| r["slug"] == "narrow-one").unwrap();
        assert_eq!(narrow["class"], "few");
        assert_eq!(narrow["people_next_week"], 0);
        assert_eq!(narrow["lasted"], false);
        assert_eq!(d["summary"]["few"]["narrative_weeks"], 1);
        assert_eq!(d["summary"]["few"]["lasted"], 0);
        let text = template(&d, "abc");
        assert!(text.contains("evidence abc"));
        assert!(text.contains("too few to tell"));
        assert!(text.contains("TODO (Proof of Foresight)"));
        for bad in ["buy now", "will rise", "scam"] {
            assert!(!text.to_lowercase().contains(bad));
        }
    }
}
