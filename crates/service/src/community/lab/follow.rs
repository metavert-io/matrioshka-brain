//! "Follow it on paper": a followed strategy's rule on each new graduate as
//! the brain records it, in the community edition's own job (every
//! [`EVERY`]); System 1's engine is never involved and nothing is traded.
//!
//! Each pass decides, with the replay's own code (`replay::entries`,
//! `replay::exit`), every coin that graduated since the strategy was
//! followed, as of now: a coin bought is written down once
//! (`community_lab_trades`) with when the rule's facts were all in
//! (`decided_at`) and when the job wrote it (`recorded_at`, never before);
//! an open trade's exit is written down the pass after the brain sees it.
//! Since each decision reads only what was recorded by its time, what a pass
//! writes is what a replay of the same coins would say, and it is never
//! changed afterwards: the paper record is kept as it happened.
//!
//! A follow runs `community.lab.follow_days` (or until its holder stops it);
//! its open trades are still followed to their exits after that.

use std::collections::HashMap;
use std::time::Duration;

use chrono::{DateTime, Utc};
use mb_store::community_lab::{self as store, Follow, NewEntry};
use serde_json::{Value, json};

use super::load;
use super::replay::{self, Point};
use super::rule::Rule;
use crate::Service;
use crate::community::{Community, access};

/// How often the job runs.
pub const EVERY: Duration = Duration::from_secs(60);
/// Follows and open trades handled in one pass at most.
pub const PER_PASS: i64 = 500;
/// A graduate is decided by its 6-hour look at the latest, which may come
/// up to 6 hours late: coins this old or younger are read for new entries
/// (back further after the job was down).
pub const DECIDE_WITHIN: chrono::Duration = chrono::Duration::hours(13);

fn rule_of(v: Option<&Value>) -> Option<Rule> {
    v.and_then(|r| Rule::from_json(r).ok())
}

/// One pass: new entries for every live follow, then exits for every open
/// paper trade. How many entries and exits were written.
pub async fn pass(svc: &Service, c: &Community) -> anyhow::Result<usize> {
    let pg = &svc.store.pg;
    // The replays' reads on the lab's own pool, with its statement timeout.
    let svc = &c.reads.replay_svc(svc);
    let now = c.now();
    let st = super::LabSettings::from_settings(&crate::settings::load(pg).await?);
    let mut written = 0;
    let follows = store::live_follows(pg, now, PER_PASS).await?;
    let mut rules: HashMap<i64, Rule> = HashMap::new();
    if st.on && !follows.is_empty() {
        // A follow whose wallet no longer qualifies (unstaked, or one of the
        // site's own) is paused: no entries while it doesn't, none made up
        // afterwards (SEC-G6, TM-52). Unread stakes: no entries this pass.
        let stakes = super::super::watch::staked_map(c).await.ok();
        let mut todo: Vec<(Follow, Rule, DateTime<Utc>)> = vec![];
        for f in follows {
            let Some(stakes) = stakes.as_ref() else {
                break;
            };
            let staked = stakes.get(&f.wallet).copied().unwrap_or(0.0);
            if !access::weigh(c, &f.wallet, Some(staked), st.min_staked, true).ok() {
                c.lab
                    .paused
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(f.strategy, now);
                store::set_checked(pg, f.strategy, now).await?;
                continue;
            }
            let Some(s) = store::strategy_by_id(pg, f.strategy).await? else {
                continue;
            };
            let Some(rule) = rule_of(s.rule.as_ref()) else {
                continue;
            };
            // Resumed after a pause: nothing decided before it was last
            // paused, until the look-back no longer reaches that far.
            let floor = {
                let mut p = c.lab.paused.lock().unwrap_or_else(|e| e.into_inner());
                let t = p.get(&f.strategy).copied();
                if t.is_some_and(|t| now - DECIDE_WITHIN > t) {
                    p.remove(&f.strategy);
                }
                t
            };
            let mut f = f;
            if let Some(t) = floor {
                f.started_at = f.started_at.max(t);
            }
            let from = f
                .started_at
                .max(f.checked_at.unwrap_or(f.started_at) - DECIDE_WITHIN);
            rules.insert(f.strategy, rule.clone());
            todo.push((f, rule, from));
        }
        if let Some(from) = todo.iter().map(|t| t.2).min() {
            let l = load::coins_all(svc, c, from, now).await?;
            for (f, rule, from) in &todo {
                let coins: Vec<replay::Coin> = l
                    .coins
                    .iter()
                    .filter(|x| x.graduated_at >= *from && x.graduated_at >= f.started_at)
                    .cloned()
                    .collect();
                let (entries, _) = replay::entries(rule, &coins, &l.creators, now);
                for e in entries.iter().filter(|e| e.decided_at >= f.started_at) {
                    let facts: Value = e
                        .read
                        .iter()
                        .map(|(k, v)| (k.to_string(), json!(v)))
                        .collect::<serde_json::Map<String, Value>>()
                        .into();
                    if store::insert_entry(
                        pg,
                        &NewEntry {
                            strategy: f.strategy,
                            pool: &e.pool,
                            mint: &e.mint,
                            symbol: e.symbol.as_deref(),
                            stage: e.stage.name(),
                            decided_at: e.decided_at,
                            entry_sol: e.entry_sol,
                            entry_price: e.entry_price,
                            facts: &facts,
                            recorded_at: now.max(e.decided_at),
                        },
                    )
                    .await?
                    {
                        written += 1;
                    }
                }
                store::set_checked(pg, f.strategy, now).await?;
            }
        }
    }
    written += exits(svc, c, &mut rules, now).await?;
    Ok(written)
}

/// Writes down the exits of open paper trades the brain has seen.
async fn exits(
    svc: &Service,
    c: &Community,
    rules: &mut HashMap<i64, Rule>,
    now: DateTime<Utc>,
) -> anyhow::Result<usize> {
    let pg = &svc.store.pg;
    let open = store::open_trades(pg, PER_PASS).await?;
    if open.is_empty() {
        return Ok(0);
    }
    // Each looked at now, judged or not (REV-F12): the next pass starts with
    // the ones looked at longest ago, so none holds a place for good.
    let looked: Vec<(i64, String)> = open.iter().map(|t| (t.strategy, t.pool.clone())).collect();
    store::mark_exit_checked(pg, &looked, now).await?;
    let mut pools: Vec<String> = open.iter().map(|t| t.pool.clone()).collect();
    pools.sort();
    pools.dedup();
    let mut coins = load::coins_of_pools(svc, c, &pools).await?;
    // The reserves since the earliest open buy, for the coins bought.
    let stand_in: Vec<replay::Trade> = open
        .iter()
        .map(|t| replay::Trade {
            pool: t.pool.clone(),
            mint: t.mint.clone(),
            symbol: None,
            stage: super::rule::Stage::Graduation,
            decided_at: t.decided_at,
            entry_sol: t.entry_sol,
            entry_price: t.entry_price,
            tokens: 0,
            read: vec![],
            sale: None,
            value_now: None,
        })
        .collect();
    load::add_reserves(svc, &mut coins, &stand_in, now).await?;
    let by: HashMap<&str, &replay::Coin> = coins.iter().map(|x| (x.pool.as_str(), x)).collect();
    let mut n = 0;
    for t in &open {
        let rule = match rules.get(&t.strategy) {
            Some(r) => r.clone(),
            None => {
                let Some(r) = store::strategy_by_id(pg, t.strategy)
                    .await?
                    .and_then(|s| rule_of(s.rule.as_ref()))
                else {
                    continue;
                };
                rules.insert(t.strategy, r.clone());
                r
            }
        };
        let Some(coin) = by.get(t.pool.as_str()) else {
            continue;
        };
        let entry = Point {
            at: t.decided_at,
            sol: t.entry_sol,
            base: t.entry_sol / t.entry_price,
            look: None,
        };
        let Some(tokens) = replay::buy(&entry) else {
            continue;
        };
        if let (Some(s), _) = replay::exit(coin, &rule, t.decided_at, &entry, tokens, now)
            && store::close_trade(
                pg,
                t.strategy,
                &t.pool,
                s.at,
                s.why.key(),
                s.price,
                s.sol_back,
                now.max(s.at),
            )
            .await?
        {
            n += 1;
        }
    }
    Ok(n)
}

/// A followed strategy's paper trades as the API shows them, with totals.
pub fn trades_json(trades: &[store::Trade], f: Option<&Follow>, now: DateTime<Utc>) -> Value {
    let r4 = |v: f64| (v * 10_000.0).round() / 10_000.0;
    let closed: Vec<&store::Trade> = trades.iter().filter(|t| t.exit_at.is_some()).collect();
    let back: f64 = closed.iter().filter_map(|t| t.sol_back).sum();
    let ahead = closed
        .iter()
        .filter(|t| t.sol_back.is_some_and(|b| b > 1.0))
        .count();
    let list: Vec<Value> = trades
        .iter()
        .map(|t| {
            json!({
                "pool": t.pool,
                "mint": t.mint,
                "symbol": t.symbol.as_deref().map(|s| crate::community::names::ticker(s).into_owned()),
                "stage": t.stage,
                "bought_at": t.decided_at.timestamp_millis(),
                "recorded_at": t.recorded_at.timestamp_millis(),
                "pool_sol": r4(t.entry_sol),
                "read": t.facts,
                "sold_at": t.exit_at.map(|x| x.timestamp_millis()),
                "why": t.exit_reason,
                "multiple": t.exit_price.map(|p| r4(p / t.entry_price)),
                "sol_back": t.sol_back.map(r4),
                "sold_recorded_at": t.exit_recorded_at.map(|x| x.timestamp_millis()),
            })
        })
        .collect();
    json!({
        "following": f.is_some_and(|f| f.live(now)),
        "started_at": f.map(|f| f.started_at.timestamp_millis()),
        "ends_at": f.map(|f| f.ends_at.timestamp_millis()),
        "stopped_at": f.and_then(|f| f.stopped_at.map(|x| x.timestamp_millis())),
        "checked_at": f.and_then(|f| f.checked_at.map(|x| x.timestamp_millis())),
        "trades": list,
        "totals": {"trades": trades.len(), "closed": closed.len(), "open": trades.len() - closed.len(),
                   "ahead": ahead, "sol_in": closed.len(), "sol_back": r4(back)},
    })
}
