//! Wallet Forensics' data: the early-window tape. The
//! schema, what each column means and how coverage reads:
//! `docs/wallets-tape.md`.
//!
//! - `decode`: swaps from PumpSwap's and pump.fun's own Anchor events, from
//!   a transaction's inner instructions (self-CPI) or its logs (no reads,
//!   no clock).
//! - `scan`: Helius's Parsed Events scan (one address's matching
//!   transactions in a time window, with each raw transaction), its
//!   billing, and the evidence kept of each answer.
//! - `fingerprint`: how each transaction was sent and where SOL went from
//!   it (the first hop), from the raw transaction already read.
//! - `job`: two windows per graduate (its pool's first
//!   `community.wallets.pool_minutes`, its curve's last
//!   `community.wallets.curve_minutes`), read in priority order (the
//!   screen's passes, then coins in narratives or checked by visitors, then
//!   the rest with the fewest trades first) within the day's credits
//!   (`community.wallets.daily_credits`, inside the chain watch's daily
//!   credits, its share for extras), resumable, given up after
//!   `community.wallets.max_age_h`. Off unless `community.wallets.on`. Coins
//!   someone asked for (`forensics::request`) are read before all others,
//!   up to [`REQUEST_DAYS`] days after graduation, from what is left of the
//!   day's credits, `community.wallets.request_credits` of which automatic
//!   reading never uses ([`spend_automatic`]).
//!
//! Switching the source later (a full log stream on a bigger plan) changes
//! `scan` and `job` only: the tables, the decoder and the fingerprints stay.
//!
//! Hooks: `live::start` starts the job; the Brain Cam's `chain` carries its
//! status ([`mind`]); a window given up puts an agenda item up.

pub mod decode;
pub mod fingerprint;
pub mod job;
pub mod scan;

use std::sync::Mutex;

use chrono::{DateTime, Timelike, Utc};
use serde_json::{Value, json};

use crate::Service;
use crate::community::Community;
use crate::settings::Settings;

/// The site's name for the section.
pub const NAME: &str = "Wallet Forensics";
/// The allowance kind the tape's credits count under
/// (`community_outside_reads`).
pub const CREDITS_KIND: &str = "wallets.credits";
/// Of those, the credits windows someone asked for used (counted apart, so
/// automatic reading never uses `request_credits`).
pub const REQUESTED_KIND: &str = "wallets.requested";
/// Days after its graduation a coin may be asked for, and its windows read.
pub const REQUEST_DAYS: i64 = 7;

/// The tape's settings (`community.wallets.*`).
#[derive(Clone, Debug, PartialEq)]
pub struct Cfg {
    pub on: bool,
    pub daily_credits: i64,
    pub pool_minutes: i64,
    pub curve_minutes: i64,
    pub max_age_h: i64,
    /// The part of `daily_credits` automatic reading leaves alone.
    pub request_credits: i64,
    /// The graduates' windows get the day's credits spread over it, this many
    /// hours ahead (24: all at once).
    pub pace_head_h: i64,
    /// New coins a holder may ask for in a UTC day.
    pub requests_per_wallet: i64,
}

impl Cfg {
    pub fn from_settings(st: &Settings) -> Cfg {
        let n = |k: &str| st.i64(&format!("community.wallets.{k}")).max(0);
        let pool_minutes = n("pool_minutes").max(1);
        Cfg {
            on: st.get("community.wallets.on") == &Value::Bool(true),
            daily_credits: n("daily_credits"),
            pool_minutes,
            curve_minutes: n("curve_minutes"),
            max_age_h: n("max_age_h").max(min_age_h(pool_minutes)),
            request_credits: n("request_credits"),
            pace_head_h: n("pace_head_h"),
            requests_per_wallet: n("requests_per_wallet"),
        }
    }

    /// The allowance as graduates' windows may use it at `now`: the
    /// automatic part grows over the UTC day, so a coin graduating in the
    /// evening is read too; the requests' part is there all day.
    pub fn paced(&self, now: DateTime<Utc>) -> Cfg {
        let auto = (self.daily_credits - self.request_credits).max(0);
        Cfg {
            daily_credits: self.daily_credits - auto + self.so_far(auto, now),
            ..self.clone()
        }
    }

    /// How much of a day's `credits` may be used by `now`.
    pub fn so_far(&self, credits: i64, now: DateTime<Utc>) -> i64 {
        let hours = f64::from(now.num_seconds_from_midnight()) / 3600.0;
        (credits as f64 * ((hours + self.pace_head_h as f64) / 24.0).min(1.0)) as i64
    }

    pub async fn load(pg: &sqlx::PgPool) -> anyhow::Result<Cfg> {
        Ok(Cfg::from_settings(&crate::settings::load(pg).await?))
    }
}

/// Takes `credits` from the day's allowance for something read
/// automatically (graduates' windows, a run's checks, money paths, targeted
/// reads): within `daily_credits` less the requests' reserve. False when
/// they don't fit (nothing taken).
pub async fn spend_automatic(
    pg: &sqlx::PgPool,
    cfg: &Cfg,
    day: chrono::NaiveDate,
    credits: i64,
) -> anyhow::Result<bool> {
    Ok(mb_store::community_wallets::spend_automatic(
        pg,
        day,
        (CREDITS_KIND, REQUESTED_KIND),
        credits,
        cfg.daily_credits,
        cfg.request_credits,
    )
    .await?
    .is_some())
}

/// The youngest `max_age_h` that still lets a pool window be read: it ends
/// `pool_minutes` after graduation and is read [`job::READY_S`] after that,
/// rounded up to whole hours, plus an hour to read it in. A smaller setting
/// is taken as this.
pub fn min_age_h(pool_minutes: i64) -> i64 {
    let s = pool_minutes.max(1) * 60 + job::READY_S;
    (s + 3599) / 3600 + 1
}

/// The job's state in this process, for status.
#[derive(Default)]
pub struct State {
    inner: Mutex<(String, String, Option<DateTime<Utc>>)>,
    /// Someone asked for a coin: the job's next pass starts now.
    pub wake: tokio::sync::Notify,
}

impl State {
    /// `off`, `waiting`, `reading`, `paused` (a day's credits used) or
    /// `failing`, and why in plain words.
    pub fn set(&self, state: &str, detail: &str) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        *g = (
            state.to_string(),
            crate::community::live::clean(detail, 200).unwrap_or_default(),
            Some(Utc::now()),
        );
    }

    pub fn get(&self) -> (String, String) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.0.is_empty() {
            return ("off".into(), "not started".into());
        }
        (g.0.clone(), g.1.clone())
    }
}

/// The tape's status: its state, today's (UTC) windows read, given up and
/// failed, swaps stored, credits used of the day's allowance, and the
/// backlog (windows ready to read, and waiting for their window to end).
pub async fn status(svc: &Service, c: &Community) -> anyhow::Result<Value> {
    let now = c.now();
    let pg = &svc.store.pg;
    let day = now
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc())
        .unwrap_or(now);
    let cfg = Cfg::load(pg).await?;
    let n = mb_store::community_wallets::counts(pg, day, now, job::READY_S).await?;
    let credits =
        mb_store::community_narratives::outside_count(pg, now.date_naive(), CREDITS_KIND).await?;
    let requested =
        mb_store::community_narratives::outside_count(pg, now.date_naive(), REQUESTED_KIND).await?;
    let (state, detail) = c.wallets.get();
    Ok(json!({
        "name": NAME,
        "on": cfg.on,
        "state": state,
        "detail": detail,
        "today": {"windows_read": n.done, "skipped": n.skipped, "failed": n.failed, "swaps": n.swaps,
                  "credits": credits, "daily_credits": cfg.daily_credits,
                  "requested_credits": requested, "request_credits": cfg.request_credits},
        "backlog": {"ready": n.ready, "waiting": n.waiting},
        "windows": {"pool_minutes": cfg.pool_minutes, "curve_minutes": cfg.curve_minutes,
                    "max_age_h": cfg.max_age_h},
    }))
}

/// The Brain Cam's hook: the tape's status under `chain.wallets`.
pub async fn mind(svc: &Service, c: &Community, v: &mut Value) {
    match status(svc, c).await {
        Ok(s) => v["chain"]["wallets"] = s,
        Err(e) => tracing::warn!(error = %format!("{e:#}"), "wallets: status failed"),
    }
}

/// The agenda item when windows were given up: today's (UTC) totals of
/// windows given up unread (too old) and after failed reads, and the
/// day's numbers that tell why (the tape's credits, the chain watch's day,
/// the backlog), one item a day, refreshed.
pub async fn missed(svc: &Service, cfg: &Cfg, chain_ceiling: i64, now: DateTime<Utc>) {
    let r = async {
        let pg = &svc.store.pg;
        let day0 = now
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .map(|d| d.and_utc())
            .unwrap_or(now);
        let n = mb_store::community_wallets::counts(pg, day0, now, job::READY_S).await?;
        let own =
            mb_store::community_narratives::outside_count(pg, now.date_naive(), CREDITS_KIND).await?;
        let chain = mb_store::community::chain_spent(pg, now.date_naive()).await?;
        let day = now.format("%Y-%m-%d").to_string();
        let reason = format!(
            "{NAME}: today {} graduate windows were given up unread (older than {} hours) and {} after \
             failed reads; those coins' early trading is missing, not quiet. Today the tape used {own} of its \
             {} credits, the chain watch's day is at {chain} of the {chain_ceiling} its background reads may \
             use, and {} windows are ready and waiting",
            n.skipped, cfg.max_age_h, n.failed, cfg.daily_credits, n.ready
        );
        mb_store::mind::agenda_refresh(
            pg,
            "wallets:tape",
            "wallets_tape_missed",
            &reason,
            2.0,
            &json!([{"day": day}]),
            24 * 3600,
        )
        .await?;
        anyhow::Ok(())
    }
    .await;
    if let Err(e) = r {
        tracing::warn!(error = %format!("{e:#}"), "wallets: the agenda item failed");
    }
}
