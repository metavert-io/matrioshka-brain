//! The breadth's job, every `community.breadth.every_min` minutes (off with
//! `community.breadth.on` false): coins' early facts from their new maps,
//! the world built again, each narrative's rows for the last
//! [`DAYS_KEPT_FRESH`] UTC days, coordinated-buying alerts, the weekly
//! research item, and once a day the old rows, facts and salts pruned. Each
//! part logs its own failure and never stops the others. No chain reads.

use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use mb_store::community_breadth::{self as store, DayRow};
use serde_json::{Value, json};

use super::{Cfg, SPAN_DAYS, alerts, coins, memo, model};
use crate::Service;
use crate::community::Community;

/// Days whose rows are written again each pass (a coin's buyers are read
/// within 48 hours).
pub const DAYS_KEPT_FRESH: i64 = 3;
const PRUNED: &str = "breadth:pruned";

/// What a pass did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub coins: usize,
    pub days: usize,
    pub campaigns: usize,
    pub memo: Option<i64>,
}

pub fn start(svc: &Service, c: &Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(StdDuration::from_secs(70)).await;
        loop {
            let every = match Cfg::load(&svc.store.pg).await {
                Ok(cfg) => cfg.every_min,
                Err(_) => 10,
            };
            match pass(&svc, &c, c.now()).await {
                Ok(r) if r.coins + r.campaigns > 0 => {
                    tracing::debug!(coins = r.coins, campaigns = r.campaigns, "breadth: a pass");
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %format!("{e:#}"), "breadth: the pass failed"),
            }
            tokio::time::sleep(StdDuration::from_secs(every.max(1) as u64 * 60)).await;
        }
    });
}

/// A narrative's row for one UTC day from the world.
pub fn day_rows(w: &model::World, day: NaiveDate) -> Vec<DayRow> {
    let Some(from) = day.and_hms_opt(0, 0, 0).map(|d| d.and_utc().timestamp()) else {
        return vec![];
    };
    let to = from + 86_400;
    w.slugs_in(from, to)
        .into_iter()
        .map(|s| {
            let c = model::concentration(w, s, from, to);
            let sd = model::self_dealing(w, s, from, to);
            let co = model::cohorts(w, s, from, to);
            // Each cohort's share of the holdings its flag is known for, and
            // how much of the holdings that is.
            let cohorts: serde_json::Map<String, Value> = model::COHORTS
                .iter()
                .map(|k| {
                    (
                        k.to_string(),
                        json!({"share_pct": co.share(k), "known_pct": co.known_share(k)}),
                    )
                })
                .collect();
            DayRow {
                slug: s.to_string(),
                day,
                coins: c.coins as i32,
                coins_read: c.coins_read as i32,
                coins_mapped: c.coins_mapped as i32,
                buys: c.buys as i32,
                entities: c.entities as i32,
                wallets: c.wallets as i32,
                nakamoto: c.nakamoto.map(|n| n as i32),
                top1_pct: c.top1_pct,
                top5_pct: c.top5_pct,
                effective: c.effective,
                people: c.people.clamp(0, i32::MAX as i64) as i32,
                people_entities: c.people_entities.clamp(0, i32::MAX as i64) as i32,
                self_linked: sd.linked as i32,
                self_mapped: sd.mapped as i32,
                cohorts: Value::Object(cohorts),
            }
        })
        .collect()
}

/// One pass at `now`.
pub async fn pass(svc: &Service, c: &Community, now: DateTime<Utc>) -> anyhow::Result<Report> {
    let pg = &svc.store.pg;
    let cfg = Cfg::load(pg).await?;
    let mut r = Report::default();
    if !cfg.on {
        return Ok(r);
    }
    let warn = |what: &str, e: anyhow::Error| {
        tracing::warn!(error = %format!("{e:#}"), "breadth: {what} failed");
    };
    match coins::pass(svc, now, SPAN_DAYS).await {
        Ok(n) => r.coins = n,
        Err(e) => warn("coins' facts", e),
    }
    let w = super::rebuild(svc, c, &cfg).await?;
    for k in 0..DAYS_KEPT_FRESH {
        let day = now.date_naive() - Duration::days(k);
        let rows = day_rows(&w, day);
        r.days += rows.len();
        if let Err(e) = store::put_days(pg, &rows).await {
            warn("the days' rows", e);
        }
    }
    match alerts::pass(svc, c, &w, &cfg, now).await {
        Ok(n) => r.campaigns = n,
        Err(e) => warn("coordinated buying", e),
    }
    match memo::pass(svc, &w, &cfg, now, false).await {
        Ok(id) => r.memo = id,
        Err(e) => warn("the research item", e),
    }
    // Once a UTC day: old salts, rows and facts go.
    let today = now.date_naive().to_string();
    if mb_store::community::cursor(pg, PRUNED).await?.as_deref() != Some(today.as_str()) {
        let res = store::prune(
            pg,
            model::week_of(now) - Duration::days(14),
            now.date_naive() - Duration::days(cfg.keep_days),
            now - Duration::days(SPAN_DAYS + 7),
        )
        .await;
        match res {
            Ok(()) => mb_store::community::set_cursor(pg, PRUNED, &today).await?,
            Err(e) => warn("pruning", e),
        }
    }
    Ok(r)
}
