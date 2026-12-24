//! The strategy lab on paper and the public "called it" record
//! (migration 9018). Named `lab` inside
//! the community edition; on the site it is "Strategy lab" (`#/strategy`),
//! apart from the brain's own Lab view (models and the paper tournament).
//!
//! The strategy lab (staked holders: at least `community.min_hold_to_watch`
//! MATRIOSHKA staked, decision B; private to the wallet, decision E):
//! - `parse`: the holder's plain rule, read by a small model as data (fenced,
//!   no tools, a fixed JSON form out) into a typed rule (`rule`), checked in
//!   code and shown back in words built in code for the holder to confirm.
//!   `community.lab.parses_per_day` a wallet, inside its own daily budget
//!   `community.lab.daily_usd` and the chat's `chat.daily_usd`.
//! - `replay` (pure) and `load` (the records): the rule over a window of
//!   recorded graduates, each decision from facts recorded by then, priced
//!   with PumpSwap's pool math and fees; results with their sample.
//!   `community.lab.runs_per_day` a wallet, up to `community.lab.max_days`.
//! - `follow`: "follow it on paper", the same rule on each new graduate as
//!   the brain records it, every paper trade written down when decided
//!   (`community.lab.follows_per_wallet`, for `community.lab.follow_days`).
//!   Its job runs in the brain beside the chain watch; the upstream engine
//!   is never involved.
//! - `share`: a run, when its owner chooses, as a share card (`/s/<id>`):
//!   the rule in words and its results, never the wallet or the holder's
//!   own words.
//!
//! The record (public): `record`, every flag the brain recorded on a window's
//! graduates (its verdict at graduation, its 15-minute check, its shown
//! takes) with its seal and what happened next, hits and misses counted the
//! same way, with totals (`community.lab.record_days` back at most).
//!
//! What the upstream Lab and the paper tournament lend: the engine's PumpSwap
//! pool math (`mb_engine::amm`, checked against the real program) prices
//! every paper fill, and its honest statistics (`mb_engine::stats`:
//! `TradeSummary`, `mean_lower_bound`) sum the trades up; the "paper" wording
//! and basis tags follow the Lab view's. The tournament's replay runs
//! policies through the decision core over the event log, which only covers
//! pools System 1 watched, so the lab replays the community's own records of
//! every graduate instead.

pub mod follow;
pub mod http;
pub mod load;
pub mod parse;
pub mod record;
pub mod replay;
pub mod rule;
pub mod share;

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::Community;
use crate::Service;
use crate::settings::Settings;

pub const FORMAT: &str = "mb-lab/1";
/// Strategies kept this long after they were last used (unless followed).
pub const RETENTION_DAYS: i64 = 90;
/// The longest rule a holder may write.
pub const MAX_CHARS: usize = 600;

/// The lab's settings (`community.lab.*`, migration 9018).
#[derive(Clone, Debug, PartialEq)]
pub struct LabSettings {
    pub on: bool,
    pub runs_per_day: i64,
    pub parses_per_day: i64,
    pub daily_usd: f64,
    pub max_days: i64,
    pub follows_per_wallet: i64,
    pub follow_days: i64,
    pub record_days: i64,
    /// `community.min_hold_to_watch`: staked tokens a wallet needs.
    pub min_staked: f64,
}

impl LabSettings {
    pub fn from_settings(st: &Settings) -> LabSettings {
        let m = st.f64("community.min_hold_to_watch");
        LabSettings {
            on: st.get("community.lab.on").as_bool().unwrap_or(true),
            runs_per_day: st.i64("community.lab.runs_per_day"),
            parses_per_day: st.i64("community.lab.parses_per_day"),
            daily_usd: st.f64("community.lab.daily_usd"),
            max_days: st.i64("community.lab.max_days").max(1),
            follows_per_wallet: st.i64("community.lab.follows_per_wallet"),
            follow_days: st.i64("community.lab.follow_days").max(1),
            record_days: st.i64("community.lab.record_days").max(1),
            min_staked: if m.is_finite() { m } else { 0.0 },
        }
    }
}

/// The lab's in-memory state: wallets with a request under way, the lab's
/// model spend held by calls under way, and the record's recent answers.
#[derive(Default)]
pub struct State {
    busy: Arc<Mutex<HashSet<String>>>,
    turn: tokio::sync::Mutex<()>,
    held: Arc<Mutex<f64>>,
    pub(crate) record_cache: Mutex<HashMap<String, (Instant, Value)>>,
    /// Follows paused (their wallet didn't qualify) and when, last (SEC-G6):
    /// once it qualifies again nothing decided before then is entered. In
    /// memory: a restart forgets it (then the usual 13-hour look-back applies).
    pub(crate) paused: Mutex<HashMap<i64, chrono::DateTime<chrono::Utc>>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A wallet's request under way; let go when dropped.
pub struct Busy {
    set: Arc<Mutex<HashSet<String>>>,
    wallet: String,
}

impl Drop for Busy {
    fn drop(&mut self) {
        lock(&self.set).remove(&self.wallet);
    }
}

/// Dollars of the lab's own budget held for one model call; let go when
/// dropped (after its cost is recorded).
pub struct LabHold {
    held: Arc<Mutex<f64>>,
    usd: f64,
}

impl Drop for LabHold {
    fn drop(&mut self) {
        let mut h = lock(&self.held);
        *h = (*h - self.usd).max(0.0);
    }
}

impl State {
    /// One request at a time per wallet (`None` while one is under way).
    pub fn take(&self, wallet: &str) -> Option<Busy> {
        let mut s = lock(&self.busy);
        if !s.insert(wallet.to_string()) {
            return None;
        }
        Some(Busy {
            set: self.busy.clone(),
            wallet: wallet.to_string(),
        })
    }

    /// Holds `worst` dollars on the lab's budget when what the day spent
    /// (`spent`, read while no other hold is weighed), what calls under way
    /// hold and `worst` fit within `cap`.
    pub async fn hold<F, Fut>(
        &self,
        cap: f64,
        worst: f64,
        spent: F,
    ) -> anyhow::Result<Option<LabHold>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = anyhow::Result<f64>>,
    {
        if !cap.is_finite() || !worst.is_finite() || worst < 0.0 {
            return Ok(None);
        }
        let _turn = self.turn.lock().await;
        let spent = spent().await?;
        let mut h = lock(&self.held);
        if !spent.is_finite() || spent + *h + worst > cap {
            return Ok(None);
        }
        *h += worst;
        Ok(Some(LabHold {
            held: self.held.clone(),
            usd: worst,
        }))
    }

    /// What calls under way hold on the lab's budget.
    pub fn held(&self) -> f64 {
        *lock(&self.held)
    }

    /// Forgets the record's answers (tests, and when anchoring changes).
    pub fn forget(&self) {
        lock(&self.record_cache).clear();
    }
}

/// Where a wallet stands for the strategy lab.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub eligible: bool,
    /// `None`: the stakes couldn't be read just now (or not read: one of the
    /// site's own wallets).
    pub staked: Option<f64>,
    pub min_staked: f64,
    pub why: Option<String>,
    /// The refusal's code when not eligible: `not_staked`, `excluded`,
    /// `chain`.
    pub code: Option<&'static str>,
}

impl Standing {
    pub fn json(&self) -> Value {
        json!({"eligible": self.eligible, "staked": self.staked, "min_staked": self.min_staked,
               "why": self.why})
    }
}

/// Whether `wallet` may use the strategy lab: at least `min_staked`
/// MATRIOSHKA staked (decision B, as watchlists read it), and not one of the
/// site's own wallets.
pub async fn standing(c: &Community, st: &LabSettings, wallet: &str) -> Standing {
    let min = st.min_staked;
    if !c.has_token() {
        return Standing {
            eligible: true,
            staked: None,
            min_staked: 0.0,
            why: None,
            code: None,
        };
    }
    if c.exclusion(wallet).is_some() {
        return Standing {
            eligible: false,
            staked: None,
            min_staked: min,
            why: Some(
                "This is one of the site's own wallets, so it doesn't use the strategy lab.".into(),
            ),
            code: Some("excluded"),
        };
    }
    match super::watch::staked_map(c).await {
        Ok(m) => {
            let s = m.get(wallet).copied().unwrap_or(0.0);
            let ok = crate::community::access::weigh(c, wallet, Some(s), min, true).ok();
            Standing {
                eligible: ok,
                staked: Some(s),
                min_staked: min,
                why: (!ok).then(|| {
                    crate::community::site::tformat!(
                        "The strategy lab is for wallets with at least {} MATRIOSHKA staked; this wallet has {} staked. A new stake can take a couple of minutes to count.",
                        super::mind::thousands(min),
                        super::mind::thousands(s)
                    )
                }),
                code: (!ok).then_some("not_staked"),
            }
        }
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "lab: reading the stakes failed");
            Standing {
                eligible: false,
                staked: None,
                min_staked: min,
                why: Some(
                    "The brain can't read the stakes from Solana just now. Try again in a minute."
                        .into(),
                ),
                code: Some("chain"),
            }
        }
    }
}

/// The brain's hook (`community::spawn_jobs`): the follow job, every minute
/// (and the daily prune of strategies nobody used for [`RETENTION_DAYS`]).
pub fn start(svc: &Service, c: &Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(50)).await;
        let mut tick = tokio::time::interval(follow::EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut pruned: Option<chrono::NaiveDate> = None;
        loop {
            tick.tick().await;
            match follow::pass(&svc, &c).await {
                Ok(n) if n > 0 => tracing::info!(trades = n, "lab: paper trades recorded"),
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %format!("{e:#}"), "lab: follow pass failed"),
            }
            let now = c.now();
            if pruned != Some(now.date_naive()) {
                pruned = Some(now.date_naive());
                let before = now - chrono::Duration::days(RETENTION_DAYS);
                match mb_store::community_lab::prune(&svc.store.pg, before, now).await {
                    Ok(n) if n > 0 => tracing::info!(strategies = n, "lab: old strategies pruned"),
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %format!("{e:#}"), "lab: prune failed"),
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_have_their_defaults() {
        let s = LabSettings::from_settings(&Settings::defaults());
        assert!(s.on);
        assert_eq!((s.runs_per_day, s.parses_per_day, s.max_days), (5, 10, 14));
        assert_eq!(
            (s.follows_per_wallet, s.follow_days, s.record_days),
            (3, 14, 14)
        );
        assert_eq!(s.daily_usd, 0.5);
        assert_eq!(s.min_staked, 100_000.0);
    }

    #[tokio::test]
    async fn one_request_at_a_time_and_holds_within_the_budget() {
        let st = State::default();
        let a = st.take("w").unwrap();
        assert!(st.take("w").is_none());
        assert!(st.take("v").is_some());
        drop(a);
        assert!(st.take("w").is_some());
        let h = st.hold(0.10, 0.06, || async { Ok(0.0) }).await.unwrap();
        assert!(h.is_some());
        // Another 0.06 would pass 0.10 with the first still held.
        assert!(
            st.hold(0.10, 0.06, || async { Ok(0.0) })
                .await
                .unwrap()
                .is_none()
        );
        drop(h);
        assert_eq!(st.held(), 0.0);
        assert!(
            st.hold(0.10, 0.06, || async { Ok(0.05) })
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            st.hold(0.10, 0.04, || async { Ok(0.05) })
                .await
                .unwrap()
                .is_some()
        );
    }
}
