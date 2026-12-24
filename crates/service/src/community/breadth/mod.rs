//! Narrative-level concentration, on top of the ownership model
//! `ownership/1` and the narratives' participation. Aggregates only, in
//! code, from what is stored (no chain reads of its own):
//!
//! - `coins`: each graduate's early facts from its ownership maps (the early
//!   map's entities with their behaviour, the wallets the maps join, the
//!   largest early entity and its creator links), made when its maps come.
//! - `model`: entities across a narrative's coins (the maps' entities, the
//!   same wallet, the same first funder within 72 hours; wallets acting for
//!   many people never join) and every measure: early buying's
//!   concentration (item 9), people as entities (item 10), coordinated
//!   buying (item 11), cohorts (item 12), rotation (item 13), self-dealing
//!   (item 14). Its module doc says how each is counted.
//! - `world`: the stored facts read into the model's world (the last
//!   [`SPAN_DAYS`] days), built only by the job (on the main pool) and kept
//!   in memory; requests (the routes, Ask, MCP, the gates) read the latest
//!   one and never build one: until the job's first pass they say breadth
//!   isn't worked out yet ([`NOT_READY`]), and the gates count by wallet.
//! - `views`: the JSON (`mb-narratives-breadth/1`, `mb-narrative-breadth/1`,
//!   `mb-narratives-rotation/1`); `http`: the site's and `/api/v1`'s routes.
//! - `gates`: the breadth-gated signals (item 10): emerging alerts, the
//!   culture match and the Brain Brief's top three count people as
//!   entities where the maps cover the coins (else by wallet, and their
//!   words say so); emerging alerts also need
//!   `community.breadth.gate_min_nakamoto` entities making half the early
//!   buying.
//! - `alerts`: coordinated buying as an alert kind (the developers' feed,
//!   and the channels when posting is on).
//! - `ask`, `mcp`: Ask's lookups and the MCP tool; `memo`: the System 2
//!   research item "does breadth predict which narratives last?".
//! - `job`: every `community.breadth.every_min` minutes: coins' facts, the
//!   world, the days' rows, coordinated buying, the weekly research item.
//!
//! Ethics (the plan's line): facts and aggregates only; no identities, no
//! list of wallets or entities to follow anywhere; wallets never shown
//! (entities only as pseudonymous labels that change every week, made with
//! a weekly secret salt); cohorts, not people. Words never say why anyone
//! bought ("manufactured", "scam" or any intent).

pub mod alerts;
pub mod ask;
pub mod coins;
pub mod gates;
pub mod http;
pub mod job;
pub mod mcp;
pub mod memo;
pub mod model;
pub mod views;
pub mod world;

use std::sync::{Arc, RwLock};

use crate::settings::Settings;

/// Days of coins the world holds (a 28-day window and the one before it).
pub const SPAN_DAYS: i64 = 56;
/// The windows the site shows (days).
pub const WINDOWS: [i64; 3] = [1, 7, 28];

/// The settings (`community.breadth.*`, seeded by migration 9034).
#[derive(Clone, Debug, PartialEq)]
pub struct Cfg {
    pub on: bool,
    pub every_min: i64,
    pub min_buys: usize,
    pub gate_min_nakamoto: usize,
    pub service_funded: i64,
    pub campaign_min_coins: usize,
    pub campaign_window_min: i64,
    pub campaign_alerts_per_day: i64,
    pub flow_min: usize,
    pub cohort_move_pts: f64,
    pub keep_days: i64,
}

impl Cfg {
    pub fn from_settings(st: &Settings) -> Cfg {
        let n = |k: &str| st.i64(&format!("community.breadth.{k}")).max(0);
        Cfg {
            on: st.get("community.breadth.on") != &serde_json::Value::Bool(false),
            every_min: n("every_min").max(1),
            min_buys: n("min_buys") as usize,
            gate_min_nakamoto: n("gate_min_nakamoto") as usize,
            service_funded: n("service_funded").max(2),
            campaign_min_coins: (n("campaign_min_coins") as usize).max(2),
            campaign_window_min: n("campaign_window_min").max(1),
            campaign_alerts_per_day: n("campaign_alerts_per_day"),
            flow_min: (n("flow_min") as usize).max(1),
            cohort_move_pts: st.f64("community.breadth.cohort_move_pts").max(0.0),
            keep_days: n("keep_days").max(14),
        }
    }

    pub async fn load(pg: &sqlx::PgPool) -> anyhow::Result<Cfg> {
        Ok(Cfg::from_settings(&crate::settings::load(pg).await?))
    }
}

/// The breadth's state in the community feature: the latest world, and one
/// build at a time.
#[derive(Default)]
pub struct State {
    world: RwLock<Option<Arc<model::World>>>,
    building: tokio::sync::Mutex<()>,
}

impl State {
    /// The latest world, if one was built.
    pub fn latest(&self) -> Option<Arc<model::World>> {
        self.world.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set(&self, w: model::World) -> Arc<model::World> {
        let w = Arc::new(w);
        *self.world.write().unwrap_or_else(|e| e.into_inner()) = Some(w.clone());
        w
    }

    /// Forgets the world (tests).
    #[doc(hidden)]
    pub fn clear(&self) {
        *self.world.write().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// What a request says before the job has built a world.
pub const NOT_READY: &str =
    "Narrative breadth is still being worked out on this brain; try again in a few minutes.";

/// The world to answer from: the latest the job built, if any. A request
/// never builds one (a 56-day read is the job's, on the main pool).
pub fn world(c: &crate::community::Community) -> Option<Arc<model::World>> {
    c.breadth.latest()
}

/// Builds the world again now (the job, on the main pool; tests).
pub async fn rebuild(
    svc: &crate::Service,
    c: &crate::community::Community,
    cfg: &Cfg,
) -> anyhow::Result<Arc<model::World>> {
    let _turn = c.breadth.building.lock().await;
    let w = world::load(svc, cfg, c.now()).await?;
    Ok(c.breadth.set(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_have_their_defaults() {
        let c = Cfg::from_settings(&Settings::defaults());
        assert_eq!(
            c,
            Cfg {
                on: true,
                every_min: 10,
                min_buys: 10,
                gate_min_nakamoto: 3,
                service_funded: 20,
                campaign_min_coins: 5,
                campaign_window_min: 30,
                campaign_alerts_per_day: 6,
                flow_min: 5,
                cohort_move_pts: 5.0,
                keep_days: 120,
            }
        );
        for k in [
            "on",
            "every_min",
            "min_buys",
            "gate_min_nakamoto",
            "service_funded",
            "campaign_min_coins",
            "campaign_window_min",
            "campaign_alerts_per_day",
            "flow_min",
            "cohort_move_pts",
            "keep_days",
        ] {
            assert!(
                crate::settings::key(&format!("community.breadth.{k}")).is_some(),
                "{k}"
            );
        }
        let v = |k: &str, x: serde_json::Value| {
            crate::settings::validate(&format!("community.breadth.{k}"), &x)
        };
        assert!(v("flow_min", serde_json::json!(0)).is_err());
        assert!(v("campaign_min_coins", serde_json::json!(1)).is_err());
        assert!(v("cohort_move_pts", serde_json::json!(5.5)).is_ok());
    }
}
