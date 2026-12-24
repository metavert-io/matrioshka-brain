//! Every graduate's snapshots: at graduation (holders and
//! labels only), 15 minutes after (traced to `community.ownership.graduate_depth`
//! within `graduate_reads`), and an hour and six hours after (refreshes:
//! holders read again, the 15-minute map's traces reused and at most
//! `refresh_trace` new large holders traced), with what changed since the
//! snapshot before (`diff`). Each snapshot after graduation goes to the
//! developers' feed as an `ownership` event. Reads go through the chain
//! watch's reader for background extras (within its share of the day) and
//! the map's own daily allowance; at either cap the pass stops until the
//! next. Documents past `keep_days` are deleted (on-demand ones sooner).

use std::sync::Arc;
use std::time::{Duration as StdDuration, Instant};

use chrono::{DateTime, Duration, Utc};
use mb_store::community_ownership::{self as store, Doc};
use serde_json::{Value, json};

use super::read::{self, BuildError, Plan};
use super::{Cfg, diff, serve};
use crate::Service;
use crate::community::ask::viral::short;
use crate::community::live::Reader;
use crate::community::{Community, fast};

/// How often the job looks for graduates due.
pub const EVERY: StdDuration = StdDuration::from_secs(20);
/// The snapshots: stage, minutes after graduating, how late it may still be
/// taken (minutes).
pub const STAGES: [(&str, i64, i64); 4] = [
    ("graduation", 0, 10),
    ("15m", 15, 45),
    ("1h", 60, 120),
    ("6h", 360, 360),
];
/// Graduates per stage per pass.
pub const PER_PASS: i64 = 6;
/// A graduate whose snapshot failed this many times is left.
pub const TRIES: u32 = 3;
/// Failure counts kept at most (then forgotten).
pub const RETRIES_KEPT: usize = 10_000;
/// Reads a graduation snapshot may make (no tracing).
pub const GRADUATION_READS: i64 = 8;
/// Largest entities an `ownership` event lists.
pub const EVENT_ENTITIES: usize = 5;

pub fn start(svc: &Service, c: &Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(StdDuration::from_secs(45)).await;
        let mut tick = tokio::time::interval(EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let Some(r) = c.check.extras().cloned() else {
                continue;
            };
            match pass(&svc, &c, &r, c.now()).await {
                Ok(n) if n > 0 => tracing::debug!(maps = n, "ownership: graduates mapped"),
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %format!("{e:#}"), "ownership: the pass failed"),
            }
        }
    });
}

/// What a stage's plan is. A refresh (1h, 6h) reuses the 15-minute map's
/// traces and reads the holders again, a few new large ones traced, the
/// shared transactions and the third wallets' checks; with no 15-minute map
/// to reuse it traces as that map would have, on its budget.
pub fn plan_for(stage: &str, cfg: &Cfg, reuse: Option<Value>) -> Plan {
    let (depth, max_reads, new_trace) = match (stage, &reuse) {
        ("graduation", _) => (0, GRADUATION_READS, 0),
        ("15m", _) | (_, None) => (cfg.graduate_depth, cfg.graduate_reads, cfg.graduate_depth),
        _ => (
            cfg.graduate_depth,
            GRADUATION_READS
                + 4 * cfg.refresh_trace as i64
                + read::MAX_SHARED as i64
                + read::MAX_VIA_CHECKS as i64,
            cfg.refresh_trace,
        ),
    };
    Plan {
        stage: stage.into(),
        depth,
        max_reads,
        enumerate: cfg.enumerate,
        daily_credits: cfg.daily_credits,
        new_trace,
        reuse,
    }
}

/// The snapshot before `stage` (for its changes and its traces).
async fn before(pg: &sqlx::PgPool, mint: &str, stage: &str) -> anyhow::Result<Option<Doc>> {
    let order = ["graduation", "15m", "1h", "6h"];
    let Some(i) = order.iter().position(|s| *s == stage) else {
        return Ok(None);
    };
    for s in order[..i].iter().rev() {
        if let Some(d) = store::by_stage(pg, mint, s).await? {
            return Ok(Some(d));
        }
    }
    Ok(None)
}

/// One pass: the graduates due at each stage. Returns the maps stored.
pub async fn pass(
    svc: &Service,
    c: &Community,
    r: &Reader,
    now: DateTime<Utc>,
) -> anyhow::Result<usize> {
    let pg = &svc.store.pg;
    let cfg = Cfg::load(pg).await?;
    prune(svc, c, &cfg, now).await;
    if !cfg.on {
        return Ok(0);
    }
    let mut exclude: Vec<String> = c.own_addresses();
    exclude.extend(crate::community::kept_out_pools_for(pg, Some(&c.cfg.mint)).await?);
    let mut made = 0;
    for (stage, after, grace) in STAGES {
        // Graduates whose snapshot failed too often are left out before the
        // limit, so they never hold back newer ones.
        let given_up: Vec<String> = c
            .ownership
            .retries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|((_, s), n)| s == stage && **n >= TRIES)
            .map(|((m, _), _)| m.clone())
            .collect();
        let due = store::due(pg, stage, now, after, grace, &exclude, &given_up, PER_PASS).await?;
        for g in due {
            let key = (g.mint.clone(), stage.to_string());
            let prev = before(pg, &g.mint, stage).await?;
            // Refreshes reuse the 15-minute map's traces; without one (it
            // failed or was missed) the refresh traces as that map would
            // have (the graduation snapshot traces nothing to reuse).
            let reuse = if matches!(stage, "1h" | "6h") {
                store::by_stage(pg, &g.mint, "15m").await?.map(|d| d.doc)
            } else {
                None
            };
            let plan = plan_for(stage, &cfg, reuse);
            match read::build(svc, r, &g.mint, &plan, now).await {
                Ok(mut b) => {
                    if let Some(p) = &prev {
                        b.doc["changes"] = diff::changes(&p.doc, &b.doc, b.balances.as_ref());
                    }
                    if let Some(d) =
                        serve::store_built(pg, &g.mint, Some(&g.pool), stage, &b, now).await?
                    {
                        made += 1;
                        if stage != "graduation" {
                            let body = event_body(&d, &g.pool);
                            fast::events::publish(
                                svc,
                                c,
                                "ownership",
                                &format!("{}:{stage}", g.pool),
                                Some(&g.pool),
                                Some(&g.mint),
                                body,
                            )
                            .await;
                        }
                    }
                }
                Err(BuildError::Paused | BuildError::Cap) => return Ok(made),
                Err(e) => {
                    tracing::debug!(mint = %g.mint, stage, error = %e, "ownership: a graduate's map failed");
                    let mut r = c
                        .ownership
                        .retries
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    // Graduates are due for hours at most: an old count goes.
                    if r.len() >= RETRIES_KEPT {
                        r.clear();
                    }
                    *r.entry(key).or_default() += 1;
                }
            }
        }
    }
    Ok(made)
}

/// An `ownership` event for the developers' feed: the headline, the
/// measures and the largest entities (wallets shortened; the document
/// itself at `/api/v1/ownership/{mint}?at=<stage>`).
pub fn event_body(d: &Doc, pool: &str) -> Value {
    let doc = &d.doc;
    let m = &doc["measures"];
    let entities: Vec<Value> = doc["entities"]["likely"]
        .as_array()
        .into_iter()
        .flatten()
        .take(EVENT_ENTITIES)
        .map(|e| {
            json!({
                "id": e["id"], "size": e["size"], "pct": e["pct"],
                "estimated_pct": e.get("estimated_pct"),
                "links": e["links"], "creator": e["creator"],
                "wallets": e["wallets"].as_array().into_iter().flatten().take(5)
                    .filter_map(|w| w.as_str().map(short)).collect::<Vec<_>>(),
                "words": e["words"],
            })
        })
        .collect();
    json!({
        "format": super::model::FORMAT,
        "stage": d.stage,
        "slot": d.slot,
        "pool": pool,
        "words": doc["words"]["headline"],
        "measures": {
            "largest_entity_pct": m["gap"]["largest_entity_pct"],
            "largest_strict_entity_pct": m["strict"]["top1_pct"],
            "largest_wallet_pct": m["wallets"]["top1_pct"],
            "nakamoto": m["likely"]["nakamoto"],
            "effective_holders": m["likely"]["effective_holders"],
            "coverage_pct": m["coverage"]["listed_pct"],
            "set_aside_pct": m["coverage"]["set_aside_pct"],
        },
        "entities": entities,
        "links": doc["links"].as_array().map_or(0, Vec::len),
        "changes": doc.get("changes").map(|c| json!({"sold": c["sold"], "split_appeared": c["split_appeared"], "words": c["words"]})),
        "document": format!("/api/v1/ownership/{}?at={}", doc["mint"].as_str().unwrap_or(""), d.stage),
        "note": "Links are facts about Solana transactions, never about who anyone is.",
    })
}

/// Deletes old documents, at most once an hour.
async fn prune(svc: &Service, c: &Community, cfg: &Cfg, now: DateTime<Utc>) {
    {
        let mut last = c.ownership.pruned.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed() < StdDuration::from_secs(3600)) {
            return;
        }
        *last = Some(Instant::now());
    }
    let keep = Duration::days(cfg.keep_days);
    match store::prune(
        &svc.store.pg,
        now - keep,
        now - keep / 4,
        now - Duration::days(cfg.keep_days * 2),
    )
    .await
    {
        Ok(n) if n > 0 => tracing::info!(maps = n, "ownership: old maps deleted"),
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "ownership: pruning failed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn a_refresh_without_a_fifteen_minute_map_traces_as_that_map_would() {
        let cfg = Cfg::from_settings(&Settings::defaults());
        let p = plan_for("15m", &cfg, None);
        assert_eq!((p.depth, p.max_reads, p.new_trace), (20, 100, 20));
        // Reusing the 15-minute map: a few new holders, the shared
        // transactions and the third wallets' checks.
        let p = plan_for("1h", &cfg, Some(json!({})));
        assert_eq!(p.new_trace, 3);
        assert_eq!(
            p.max_reads,
            GRADUATION_READS + 12 + read::MAX_SHARED as i64 + read::MAX_VIA_CHECKS as i64
        );
        // Nothing to reuse: the 15-minute map's depth and budget.
        for stage in ["1h", "6h"] {
            let p = plan_for(stage, &cfg, None);
            assert_eq!(
                (p.depth, p.max_reads, p.new_trace),
                (20, 100, 20),
                "{stage}"
            );
        }
        let p = plan_for("graduation", &cfg, None);
        assert_eq!((p.depth, p.max_reads), (0, GRADUATION_READS));
    }
}
