//! Consolidation: once an hour, a summary of yesterday (final) and today
//! (so far), stored as computed claims on the subject `market` under
//! `daily:<date>`, which agents can query and the Phase 5 lab can use as
//! labels. Running hourly also covers "when a policy ends": its trades are
//! in the next run. A run that finds the same summary writes nothing.
//!
//! Each summary records:
//! - what was proposed and by whom;
//! - what traded: paper P&L by author, template and screen version;
//! - which invalidations fired;
//! - how screened pools fared a day later: passed and failed pools whose
//!   reserve fell below a fifth of its screen-time value ("rugged").

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use mb_store::mind::{self as m, DayInputs};
use serde_json::{Value, json};

use crate::universe::Ctx;

/// A pool whose reserve fell below this share of its screen-time value
/// within a day counts as rugged.
const RUG_SHARE: f64 = 0.2;

#[derive(Default)]
struct Tally {
    trades: u64,
    wins: u64,
    pnl_lamports: i64,
}

impl Tally {
    fn add(&mut self, pnl: i64) {
        self.trades += 1;
        self.wins += (pnl > 0) as u64;
        self.pnl_lamports += pnl;
    }
    fn json(&self) -> Value {
        json!({"trades": self.trades, "wins": self.wins, "pnl_sol": self.pnl_lamports as f64 / 1e9})
    }
}

fn template_of(policy: &str) -> &str {
    policy.split('-').next().unwrap_or(policy)
}

/// The day's summary. Pure and deterministic (sorted maps).
pub fn summarize(day: NaiveDate, i: &DayInputs) -> Value {
    let mut proposals: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for (_, _, author, accepted) in &i.proposals {
        let e = proposals.entry(author.clone()).or_default();
        e.0 += 1;
        e.1 += *accepted as u64;
    }
    let (mut by_author, mut by_template, mut by_screen, mut by_exit) = (
        BTreeMap::<String, Tally>::new(),
        BTreeMap::<String, Tally>::new(),
        BTreeMap::<String, Tally>::new(),
        BTreeMap::<String, u64>::new(),
    );
    let mut all = Tally::default();
    for (policy, pnl, exit, author, screen) in &i.outcomes {
        let author = author.clone().unwrap_or_else(|| "owner".into());
        let screen = screen.clone();
        by_author.entry(author).or_default().add(*pnl);
        by_template
            .entry(template_of(policy).to_string())
            .or_default()
            .add(*pnl);
        by_screen
            .entry(screen.unwrap_or_else(|| "none".into()))
            .or_default()
            .add(*pnl);
        *by_exit.entry(exit.clone()).or_default() += 1;
        all.add(*pnl);
    }
    let mut fired: BTreeMap<String, u64> = BTreeMap::new();
    for (_, reason) in &i.suspensions {
        // "invalidation rule 0: mint_authority == 1 …" → the rule's text.
        let key = reason.split_once(": ").map_or(reason.as_str(), |x| x.1);
        *fired.entry(key.to_string()).or_default() += 1;
    }
    let (mut passed, mut failed) = ((0u64, 0u64, vec![]), (0u64, 0u64, vec![]));
    for (id, pool, pass, at, low) in &i.screens {
        let (Some(at), Some(low)) = (at, low) else {
            continue; // no reserve at the screen, or no reading since
        };
        let rugged = *at > 0.0 && low / at < RUG_SHARE;
        let t = if *pass { &mut passed } else { &mut failed };
        t.0 += 1;
        if rugged {
            t.1 += 1;
            t.2.push(json!({"screen": id, "pool": pool}));
        }
    }
    let map = |m: BTreeMap<String, Tally>| -> Value {
        Value::Object(m.into_iter().map(|(k, v)| (k, v.json())).collect())
    };
    json!({
        "day": day.to_string(),
        "mode": "paper",
        "proposals": proposals.into_iter().map(|(a, (n, ok))| (a, json!({"proposed": n, "accepted": ok}))).collect::<serde_json::Map<_, _>>(),
        "trades": all.json(),
        "pnl_by_author": map(by_author),
        "pnl_by_template": map(by_template),
        "pnl_by_screen_version": map(by_screen),
        "exits": by_exit,
        "invalidations_fired": fired,
        "screens_a_day_later": {
            "rule": format!("rugged: reserve below {}% of its screen-time value within 24 h", RUG_SHARE * 100.0),
            "passed": {"checked": passed.0, "rugged": passed.1, "pools": passed.2},
            "failed": {"checked": failed.0, "rugged": failed.1, "pools": failed.2},
        },
    })
}

/// The evidence a day's summary rests on.
pub fn evidence(i: &DayInputs) -> Value {
    let mut ev = vec![json!({"query": "consolidation"})];
    if let Some((lo, hi)) = i.seqs {
        ev.push(json!({"journal": {"from": lo, "to": hi}}));
    }
    let p: Vec<i64> = i.proposals.iter().map(|p| p.0).take(200).collect();
    if !p.is_empty() {
        ev.push(json!({"proposals": p}));
    }
    let s: Vec<i64> = i.screens.iter().map(|s| s.0).take(500).collect();
    if !s.is_empty() {
        ev.push(json!({"screens": s}));
    }
    Value::Array(ev)
}

/// Writes the day's claim unless the latest one already says the same.
/// Returns whether it wrote.
pub async fn consolidate_day(pg: &sqlx::PgPool, day: NaiveDate) -> anyhow::Result<bool> {
    let from: DateTime<Utc> = day.and_hms_opt(0, 0, 0).unwrap().and_utc();
    let to = from + Duration::days(1);
    let inputs = m::day_inputs(pg, from, to).await?;
    let value = summarize(day, &inputs);
    let key = format!("daily:{day}");
    let now = Utc::now();
    let current = m::claims_as_of(pg, "market", Some(&key), now).await?;
    if current
        .iter()
        .any(|c| c.author == "brain" && c.value == value)
    {
        return Ok(false);
    }
    m::insert_claim(
        pg,
        &m::NewClaim {
            subject: "market".into(),
            key,
            kind: "computed".into(),
            value,
            valid_from: now,
            valid_to: None,
            confidence: 1.0,
            evidence: evidence(&inputs),
            author: "brain".into(),
            session: None,
            model: None,
            source: "consolidation".into(),
        },
    )
    .await?;
    Ok(true)
}

impl Ctx {
    pub async fn consolidate(&self) -> anyhow::Result<()> {
        let today = Utc::now().date_naive();
        for day in [today - Duration::days(1), today] {
            if consolidate_day(&self.store.pg, day).await? {
                tracing::info!(%day, "consolidated");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(policy: &str, pnl: i64, exit: &str, author: &str, cfg: &str) -> m::DayOutcome {
        (
            policy.into(),
            pnl,
            exit.into(),
            Some(author.into()),
            Some(cfg.into()),
        )
    }

    fn fixture() -> DayInputs {
        DayInputs {
            outcomes: vec![
                o(
                    "momentum-AAA",
                    50_000_000,
                    "take_profit",
                    "agent:dev-vscode",
                    "cfgA",
                ),
                o(
                    "momentum-AAA",
                    -20_000_000,
                    "stop_loss",
                    "agent:dev-vscode",
                    "cfgA",
                ),
                o(
                    "momentum-BBB",
                    -10_000_000,
                    "max_hold",
                    "agent:hl-research",
                    "cfgB",
                ),
                (
                    "momentum".into(),
                    5_000_000,
                    "take_profit".into(),
                    None,
                    None,
                ),
            ],
            proposals: vec![
                (1, "momentum-AAA".into(), "agent:dev-vscode".into(), true),
                (2, "momentum-BBB".into(), "agent:hl-research".into(), true),
                (3, "momentum-CCC".into(), "agent:hl-research".into(), false),
            ],
            suspensions: vec![
                (
                    "momentum-AAA".into(),
                    "invalidation rule 0: mint_authority == 1 or freeze_authority == 1".into(),
                ),
                (
                    "momentum-BBB".into(),
                    "invalidation rule 1: quote_reserve_usd < 10000".into(),
                ),
            ],
            screens: vec![
                (10, "P1".into(), true, Some(50_000.0), Some(4_000.0)),
                (11, "P2".into(), true, Some(50_000.0), Some(45_000.0)),
                (12, "P3".into(), false, Some(30_000.0), Some(1_000.0)),
                (13, "P4".into(), false, None, Some(1.0)),
            ],
            seqs: Some((100, 250)),
        }
    }

    #[test]
    fn a_fixture_day_summarizes_as_expected() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let s = summarize(day, &fixture());
        assert_eq!(
            s["trades"],
            json!({"trades": 4, "wins": 2, "pnl_sol": 0.025})
        );
        assert_eq!(
            s["proposals"]["agent:hl-research"],
            json!({"proposed": 2, "accepted": 1})
        );
        assert_eq!(
            s["pnl_by_author"]["agent:dev-vscode"],
            json!({"trades": 2, "wins": 1, "pnl_sol": 0.03})
        );
        assert_eq!(
            s["pnl_by_author"]["owner"]["trades"], 1,
            "hand-loaded policies are the owner's"
        );
        assert_eq!(s["pnl_by_template"]["momentum"]["trades"], 4);
        assert_eq!(s["pnl_by_screen_version"]["cfgB"]["pnl_sol"], -0.01);
        assert_eq!(s["pnl_by_screen_version"]["none"]["trades"], 1);
        assert_eq!(s["exits"]["take_profit"], 2);
        assert_eq!(s["invalidations_fired"]["quote_reserve_usd < 10000"], 1);
        let later = &s["screens_a_day_later"];
        assert_eq!(later["passed"]["checked"], 2);
        assert_eq!(later["passed"]["rugged"], 1);
        assert_eq!(
            later["passed"]["pools"],
            json!([{"screen": 10, "pool": "P1"}])
        );
        assert_eq!(
            later["failed"]["checked"], 1,
            "a screen without a reserve isn't judged"
        );
        assert_eq!(later["failed"]["rugged"], 1);
        let ev = evidence(&fixture());
        assert_eq!(ev[1], json!({"journal": {"from": 100, "to": 250}}));
    }

    /// Running twice writes once (needs `MB_TEST_DATABASE_URL`).
    #[tokio::test]
    async fn consolidation_is_idempotent() {
        let Ok(url) = std::env::var("MB_TEST_DATABASE_URL") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let store = mb_store::Store::connect(&url, dir.path()).await.unwrap();
        store.migrate().await.unwrap();
        let day = NaiveDate::from_ymd_opt(2001, 1, 1).unwrap();
        consolidate_day(&store.pg, day).await.unwrap();
        assert!(
            !consolidate_day(&store.pg, day).await.unwrap(),
            "the same summary twice"
        );
        let c = m::claims_as_of(&store.pg, "market", Some("daily:2001-01-01"), Utc::now())
            .await
            .unwrap();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].value["trades"]["trades"], 0);
        assert_eq!(c[0].kind, "computed");
    }

    #[test]
    fn the_summary_is_deterministic() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        assert_eq!(summarize(day, &fixture()), summarize(day, &fixture()));
        let empty = summarize(day, &DayInputs::default());
        assert_eq!(empty["trades"]["trades"], 0);
    }
}
