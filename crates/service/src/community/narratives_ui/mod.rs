//! The narratives' surfaces (migration
//! 9021), built on the narratives core's tags and participation (`narratives`):
//!
//! - `attach`: tags on every surface. Items that name a coin (by mint or
//!   pool) get `tags`, the tag JSON shape `{"slug","label","parent","color"}`,
//!   big narrative first, 1–2 of them: the Brain Cam's feed (events, the
//!   ticker, takes, verdicts, research, the race, System 1's coins), coin
//!   cards, today's lists, coin checks (and so Check a coin, `/api/v1/checks`
//!   and the Telegram bot's `/check`), live alerts and their posts, `/api/v1`
//!   graduations, Ask's evidence and answers, share cards (the PNG too).
//!   Items without tags carry none (the key is left out).
//! - `ask`: Ask's lookups `narratives_now`, `coin_narrative`, `narrative`
//!   ("Tell me about #tag").
//! - `alerts`: emerging-trend alerts, on participation (distinct creators
//!   and organic buyers), never on a burst of launches: on the Brain Cam's
//!   Narratives panel, the developers' feed (`alert` events), the inboxes of
//!   wallets watching a coin in the narrative, and the channels when the
//!   owner turns posting on.
//! - `feed`: the developers' feed's `tags` events, one per coin read.
//! - `http`: the alerts' routes.
//!
//! Settings (`community.narratives.ui.*`, seeded by migration 9021):
//! `alerts` (true), `alert_min_people` (100), `alert_min_creators` (3),
//! `alerts_per_day` (4), `post` (false).

pub mod alerts;
pub mod ask;
pub mod attach;
pub mod feed;
pub mod http;

use std::sync::Arc;
use std::time::Duration;

use super::Community;
use crate::Service;
use crate::settings::Settings;

/// The surfaces' settings in force.
#[derive(Clone, Debug, PartialEq)]
pub struct UiCfg {
    pub alerts: bool,
    pub min_people: i64,
    pub min_creators: i64,
    pub per_day: i64,
    pub post: bool,
}

impl UiCfg {
    pub fn from_settings(st: &Settings) -> UiCfg {
        let n = |k: &str| st.i64(&format!("community.narratives.ui.{k}"));
        let b = |k: &str| {
            st.get(&format!("community.narratives.ui.{k}"))
                .as_bool()
                .unwrap_or(false)
        };
        UiCfg {
            alerts: b("alerts"),
            min_people: n("alert_min_people").max(1),
            min_creators: n("alert_min_creators").max(1),
            per_day: n("alerts_per_day").max(0),
            post: b("post"),
        }
    }

    pub async fn load(svc: &Service) -> anyhow::Result<UiCfg> {
        Ok(UiCfg::from_settings(
            &crate::settings::load(&svc.store.pg).await?,
        ))
    }
}

/// How often the feed's `tags` events are followed.
pub const FEED_EVERY: Duration = Duration::from_secs(15);
/// How often emerging trends are looked for (the life cycles are worked out
/// every minute; an alert is never urgent to the second).
pub const ALERTS_EVERY: Duration = Duration::from_secs(600);

/// The brain's hook (`spawn_jobs`): the feed's `tags` events and the
/// emerging-trend alerts. Each logs its own failure and carries on.
pub fn start(svc: &Service, c: &Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(70)).await;
        let mut tick = tokio::time::interval(FEED_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut looked: Option<std::time::Instant> = None;
        loop {
            tick.tick().await;
            if let Err(e) = feed::tail(&svc, &c).await {
                tracing::warn!(error = %format!("{e:#}"), "narratives: the feed's tags failed");
            }
            if looked.is_none_or(|t| t.elapsed() >= ALERTS_EVERY) {
                looked = Some(std::time::Instant::now());
                if let Err(e) = alerts::pass(&svc, &c, c.now()).await {
                    tracing::warn!(error = %format!("{e:#}"), "narratives: emerging trends failed");
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn settings_have_their_defaults_and_checks() {
        let cfg = UiCfg::from_settings(&Settings::defaults());
        assert_eq!(
            cfg,
            UiCfg {
                alerts: true,
                min_people: 100,
                min_creators: 3,
                per_day: 4,
                post: false
            }
        );
        let v = |k: &str, x: serde_json::Value| {
            crate::settings::validate(&format!("community.narratives.ui.{k}"), &x)
        };
        assert!(v("alerts", json!("yes")).is_err());
        assert!(v("alert_min_people", json!(0)).is_err());
        assert!(v("alert_min_creators", json!(2)).is_ok());
        assert!(v("alerts_per_day", json!(51)).is_err());
        assert!(v("post", json!(true)).is_ok());
    }
}
