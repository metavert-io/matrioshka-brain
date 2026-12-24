//! Market moves (see `live`): the SOL in each pool System 1 watches (the
//! inner shell), read from its SOL vault every `watch_every` (one call for
//! all of them), and what changed between two reads.
//!
//! - Inflow / outflow: SOL in or out between two reads of at least
//!   [`FLOW_MIN_SOL`] and [`FLOW_MIN_SHARE`] of the pool's SOL before
//!   (buying puts SOL in, selling takes it out; a PumpSwap pool from pump.fun
//!   has its LP tokens burned, so nothing else moves it this much). At most
//!   one a pool per [`FLOW_GAP_S`] seconds.
//! - Drop: the pool's SOL [`DROP_SHARE`] or more below its highest read in
//!   the last [`DROP_WINDOW_S`] seconds, at most once a pool per
//!   [`DROP_GAP_S`] seconds.
//!
//! Each move is stored with the read that showed it as evidence. Public
//! chain facts in plain words; System 1's own paper decisions stay late.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use mb_perceive::solana::{rpc::parse_multiple_accounts, token_account_amount};
use mb_store::community::{self as store, NewMove, WatchPool};
use serde_json::json;

use super::Community;
use super::live::{self, LiveConfig, ReadError, Reader};
use crate::Service;

pub const FLOW_MIN_SOL: f64 = 5.0;
pub const FLOW_MIN_SHARE: f64 = 0.05;
pub const DROP_SHARE: f64 = 0.25;
pub const FLOW_GAP_S: i64 = 120;
pub const DROP_WINDOW_S: i64 = 600;
pub const DROP_GAP_S: i64 = 1800;

/// What the watch remembers about one pool.
#[derive(Default, Clone, Debug)]
pub struct Track {
    /// Reads in the last [`DROP_WINDOW_S`] seconds: (time, SOL).
    reads: VecDeque<(DateTime<Utc>, f64)>,
    last_flow: Option<DateTime<Utc>>,
    last_drop: Option<DateTime<Utc>>,
}

/// A move found between reads (not yet stored).
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub kind: &'static str,
    pub sol: f64,
    pub share: f64,
    pub before: f64,
    pub after: f64,
    pub window_s: i64,
}

impl Track {
    /// Takes a read of `sol` at `at`: the moves it shows.
    pub fn read(&mut self, at: DateTime<Utc>, sol: f64) -> Vec<Found> {
        let mut out = vec![];
        if let Some(&(t0, before)) = self.reads.back() {
            let d = sol - before;
            let share = if before > 0.0 { d.abs() / before } else { 0.0 };
            let quiet = self
                .last_flow
                .is_none_or(|t| (at - t).num_seconds() >= FLOW_GAP_S);
            if d.abs() >= FLOW_MIN_SOL && share >= FLOW_MIN_SHARE && quiet {
                out.push(Found {
                    kind: if d > 0.0 { "inflow" } else { "outflow" },
                    sol: d.abs(),
                    share,
                    before,
                    after: sol,
                    window_s: (at - t0).num_seconds().max(1),
                });
                self.last_flow = Some(at);
            }
        }
        while self
            .reads
            .front()
            .is_some_and(|(t, _)| (at - *t).num_seconds() > DROP_WINDOW_S)
        {
            self.reads.pop_front();
        }
        if let Some(&(t_hi, hi)) = self.reads.iter().max_by(|a, b| a.1.total_cmp(&b.1))
            && hi > 0.0
            && sol <= hi * (1.0 - DROP_SHARE)
            && self
                .last_drop
                .is_none_or(|t| (at - t).num_seconds() >= DROP_GAP_S)
        {
            out.push(Found {
                kind: "drop",
                sol: hi - sol,
                share: (hi - sol) / hi,
                before: hi,
                after: sol,
                window_s: (at - t_hi).num_seconds().max(1),
            });
            self.last_drop = Some(at);
        }
        self.reads.push_back((at, sol));
        out
    }
}

pub fn start(svc: &Service, c: &Arc<Community>, r: &Reader, cfg: &LiveConfig) {
    if cfg.watch_every.is_zero() {
        return;
    }
    let (svc, c, r, cfg) = (svc.clone(), c.clone(), r.clone(), cfg.clone());
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(35)).await;
        let mut tracks: HashMap<String, Track> = HashMap::new();
        let mut tick = tokio::time::interval(cfg.watch_every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut paused_until: Option<DateTime<Utc>> = None;
        loop {
            tick.tick().await;
            let now = c.now();
            if paused_until.is_some_and(|t| now < t) {
                continue;
            }
            match pass(&svc, &c, &r, &mut tracks, now).await {
                Ok(_) => {}
                Err(ReadError::Paused) => {
                    paused_until = Some(super::mind::next_utc_midnight(now));
                    tracks.clear();
                }
                Err(ReadError::Failed(e)) => {
                    tracing::warn!(error = %e, "community moves: a read failed")
                }
            }
        }
    });
}

/// One read of every watched pool; returns the moves stored.
pub async fn pass(
    svc: &Service,
    c: &Community,
    r: &Reader,
    tracks: &mut HashMap<String, Track>,
    now: DateTime<Utc>,
) -> Result<usize, ReadError> {
    let pg = &svc.store.pg;
    let ours: Vec<String> = super::kept_out_pools_for(pg, Some(&c.cfg.mint))
        .await
        .map_err(ReadError::Failed)?
        .into_iter()
        .collect();
    let pools: Vec<WatchPool> = store::watch_pools(pg, &ours)
        .await
        .map_err(ReadError::Failed)?
        .into_iter()
        .take(100)
        .collect();
    tracks.retain(|p, _| pools.iter().any(|w| &w.pool == p));
    if pools.is_empty() {
        return Ok(0);
    }
    // The alerts also read recent graduates in this call (`social::alerts`).
    let extra = super::social::alerts::graduates_to_read(svc, &pools, &ours, now).await;
    let keys: Vec<&str> = pools
        .iter()
        .chain(&extra)
        .map(|w| w.quote_vault.as_str())
        .collect();
    let params = json!([keys, {"encoding": "base64", "commitment": "confirmed"}]);
    let res = r.call("getMultipleAccounts", params.clone(), now).await?;
    let (slot, accts) = parse_multiple_accounts(&res.result);
    let mut found: Vec<(String, Found)> = vec![];
    let mut reads: Vec<(String, f64)> = vec![];
    for (i, (w, a)) in pools.iter().chain(&extra).zip(accts).enumerate() {
        let Some(raw) = a.and_then(|a| token_account_amount(&a.data)) else {
            continue;
        };
        reads.push((w.pool.clone(), live::sol(raw)));
        if i >= pools.len() {
            continue;
        }
        for f in tracks
            .entry(w.pool.clone())
            .or_default()
            .read(now, live::sol(raw))
        {
            found.push((w.pool.clone(), f));
        }
    }
    super::social::alerts::after_read(svc, c, &reads, now, slot, &params, &res).await;
    if found.is_empty() {
        return Ok(0);
    }
    let evidence = live::keep(svc, "getMultipleAccounts", &params, &res, now).await;
    for (pool, f) in &found {
        store::insert_move(
            pg,
            &NewMove {
                pool: pool.clone(),
                kind: f.kind.into(),
                at: now,
                sol: f.sol,
                share: f.share,
                before_sol: f.before,
                after_sol: f.after,
                window_s: f.window_s.min(i32::MAX as i64) as i32,
                slot: Some(slot as i64),
                evidence: evidence.clone(),
            },
        )
        .await
        .map_err(ReadError::Failed)?;
    }
    Ok(found.len())
}

/// How long a window is, in words: "15 seconds", "4 minutes".
pub fn window_words(s: i64) -> String {
    if s < 90 {
        format!("{s} seconds")
    } else {
        let m = (s as f64 / 60.0).round() as i64;
        format!("{m} {}", if m == 1 { "minute" } else { "minutes" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_797_600_000 + s, 0).unwrap()
    }

    #[test]
    fn flows_need_size_and_share_and_are_spaced() {
        let mut k = Track::default();
        assert!(k.read(t(0), 100.0).is_empty());
        // 4 SOL: under the floor.
        assert!(k.read(t(15), 104.0).is_empty());
        let f = k.read(t(30), 116.0);
        assert_eq!(f.len(), 1);
        assert_eq!((f[0].kind, f[0].window_s), ("inflow", 15));
        assert!((f[0].sol - 12.0).abs() < 1e-9);
        // Another within two minutes is not reported.
        assert!(k.read(t(45), 130.0).is_empty());
        // Big pools need 5% too: 6 SOL of 400 is not a move.
        let mut big = Track::default();
        big.read(t(0), 400.0);
        assert!(big.read(t(15), 406.0).is_empty());
        let f = big.read(t(200), 380.0);
        assert_eq!(f[0].kind, "outflow");
    }

    #[test]
    fn a_sharp_drop_from_the_high_is_reported_once() {
        let mut k = Track::default();
        k.read(t(0), 100.0);
        k.read(t(60), 120.0);
        let f = k.read(t(180), 85.0);
        let drop = f.iter().find(|x| x.kind == "drop").expect("a drop");
        assert!((drop.share - 35.0 / 120.0).abs() < 1e-9);
        assert_eq!((drop.before, drop.after, drop.window_s), (120.0, 85.0, 120));
        // Lower still, soon after: not again.
        assert!(k.read(t(400), 60.0).iter().all(|x| x.kind != "drop"));
        // Highs older than ten minutes are forgotten.
        let mut k = Track::default();
        k.read(t(0), 200.0);
        k.read(t(700), 140.0);
        assert!(k.read(t(715), 139.0).iter().all(|x| x.kind != "drop"));
    }

    #[test]
    fn windows_in_words() {
        assert_eq!(window_words(15), "15 seconds");
        assert_eq!(window_words(120), "2 minutes");
        assert_eq!(window_words(60), "60 seconds");
        assert_eq!(window_words(95), "2 minutes");
    }
}
