//! The model's world from what is stored: the narratives' coins of the last
//! [`super::SPAN_DAYS`] days with their tags and first-hour buyers, their
//! early facts, and the known first funders of every wallet the model
//! interns (`model::nodes`: the first-hour buyers, the early maps' wallets,
//! the wallets the maps join, the creators in an early entity), with how
//! many wallets each funder funded. Database reads only, on the pool it is
//! given: the job's (the main pool); no request builds a world.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use mb_store::community_breadth as store;

use super::{Cfg, SPAN_DAYS, model};
use crate::Service;

/// Reads and builds the world as of `at`.
pub async fn load(svc: &Service, cfg: &Cfg, at: DateTime<Utc>) -> anyhow::Result<model::World> {
    let pg = &svc.store.pg;
    let from = at - Duration::days(SPAN_DAYS);
    let coins = store::narrative_coins(pg, from, at + Duration::seconds(1)).await?;
    let mints: Vec<String> = coins.iter().map(|c| c.mint.clone()).collect();
    let mut facts: HashMap<String, store::CoinFacts> = store::coins(pg, &mints)
        .await?
        .into_iter()
        .map(|f| (f.mint.clone(), f))
        .collect();
    let pairs: Vec<_> = coins
        .into_iter()
        .map(|c| {
            let f = facts.remove(&c.mint);
            (c, f)
        })
        .collect();
    let wallets: Vec<String> = model::nodes(&pairs).into_iter().map(String::from).collect();
    let funders = store::funders_of(pg, &wallets).await?;
    let mut fs: Vec<String> = funders.iter().map(|f| f.1.clone()).collect();
    fs.sort();
    fs.dedup();
    let funded = store::funded_counts(pg, &fs).await?;
    Ok(model::build(
        at,
        from,
        pairs,
        &funders,
        &funded,
        cfg.service_funded,
    ))
}
