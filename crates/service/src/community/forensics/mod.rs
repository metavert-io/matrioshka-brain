//! Wallet Forensics' methods (spec
//! `docs/ownership-2.md`, format [`FORMAT`]). On top of the early-window
//! tape (`community::wallets`, docs/wallets-tape.md) and the ownership map
//! (`ownership/1`):
//!
//! - `tape`: what a run reads, interned (only `done` windows: observed
//!   coverage; every other coin is unobserved).
//! - `confound`: the filters that run before any behaviour statistic: bot
//!   classes (snipers, every-launch buyers, copy-traders, template bots),
//!   services (the relayer rule: 1,000 signatures in under an hour), MEV
//!   (sandwich-shaped and same-transaction round trips, tagged), and hubs
//!   (funders, fee payers, lookup tables and destinations used by many).
//! - `cotrade`: co-trading statistics over `done` windows: entries (and
//!   exits) within Δ slots across coins, tested against a launch-relative
//!   jitter null (exact, per coin), a lead–lag test, the Benjamini–Hochberg
//!   false-discovery rate within activity strata, support ≥ 5 coins.
//! - `prints`: fingerprints and destinations as typed links (lookup-table
//!   authority and shared private tables, fee payer ≠ trader, identical
//!   rare settings with their base rates (common ones are "software"),
//!   SOL and rent sent to the same first-hop destination, after the
//!   service rule).
//! - `model`: `ownership/2`'s link types, channels (ownership vs
//!   coordination), strengths (strong / moderate / weak, never "certain"),
//!   words and alternative explanations; `groups`: constrained group
//!   building (core and support, no single-bridge merges, size caps, a
//!   collapse alarm), leave-one-out robustness, content-addressed ids.
//! - `run`: the whole analysis over a tape (pure); `job`: the hourly pass
//!   (reads, bounded chain checks, the run stored); `serve`: the answers
//!   (wallet, coin, pair, methods) with the publication gate
//!   (`community.wallets.public_links`; `holders_see_unvalidated` shows
//!   holders coordination before validation, marked); `scan`: the coin
//!   answer's map and timeline, the coordination scanner and the group
//!   answer; `http`, `ask`, `mcp`.
//! - `validate`: the validation suite (item 12: masked funding, time
//!   split, activity strata, PU-aware, precision at the deployed base rate,
//!   the families' independence); `pairs`: the pairwise model's features
//!   and the model (item 7: behaviour only, never funding; it orders links,
//!   never makes one); `vjob`: the weekly and on-demand pass, drift, the
//!   report, the model's install (docs/forensics-validation.md).
//!
//! Behaviour alone is coordination, never ownership: a pair or group is
//! called "one owner" only when a non-behavioural channel (funding,
//! transfers, co-signed transactions, lookup-table authority) backs it.
//! Behavioural (coordination) links stay internal until the validation
//! report passes decision C (≥ 2 independent signal types and ≥ 90%
//! precision on the masked-funding test) and the owner turns
//! `community.wallets.public_links` on. Facts only: no identities, no
//! intent words, no rankings of wallets, no alerts that follow a wallet.

pub mod ask;
pub mod confound;
pub mod cosign;
pub mod cotrade;
pub mod exchanges;
pub mod groups;
pub mod http;
pub mod job;
pub mod life;
pub mod mcp;
pub mod model;
pub mod pairs;
pub mod paths;
pub mod patterns;
pub mod prints;
pub mod reports;
pub mod request;
pub mod run;
pub mod scan;
pub mod serve;
pub mod tape;
pub mod trace;
pub mod validate;
pub mod vhttp;
pub mod vjob;

use std::sync::Mutex;

use serde_json::Value;

use crate::settings::Settings;

/// The site's name for the section.
pub const NAME: &str = crate::community::wallets::NAME;
/// The document format (versioned: a change to any rule or constant that
/// changes an answer for the same tape is a new version).
pub const FORMAT: &str = "ownership/2";
/// The method's version inside the format (group ids hash it in).
pub const METHOD: &str = "ownership/2.1";

/// The settings (`community.wallets.*` beside the tape's; migration 9038).
#[derive(Clone, Debug, PartialEq)]
pub struct Cfg {
    /// Behavioural (coordination) links and groups shown publicly (decision
    /// C: only once the validation report passes; default off).
    pub public_links: bool,
    /// `community.wallets.holders_see_unvalidated`: everyone past the
    /// holder gate (the site, `/api/v1`, MCP) also sees coordination not
    /// yet validated, marked `unvalidated` (default off; the owner's view
    /// doesn't change).
    pub holders_see_unvalidated: bool,
    pub every_min: i64,
    pub days: i64,
    pub delta_slots: i64,
    pub min_coins: usize,
    pub fdr_q: f64,
    pub hub_fan_in: usize,
    pub checks_per_run: usize,
    /// The money paths' credits a UTC day (inside the tape's).
    pub path_credits: i64,
    pub path_hops: usize,
    pub path_wallets: usize,
    /// Exchanges whose deposit addresses may link (each only once its
    /// latest check says per customer).
    pub deposit_exchanges: Vec<String>,
    /// `community.wallets.min_hold`: MATRIOSHKA held plus staked a wallet
    /// needs for the section, for now (`http::access`).
    pub min_hold: f64,
}

impl Cfg {
    pub fn from_settings(st: &Settings) -> Cfg {
        let n = |k: &str| st.i64(&format!("community.wallets.{k}")).max(0);
        Cfg {
            public_links: st.get("community.wallets.public_links") == &Value::Bool(true),
            holders_see_unvalidated: st.get("community.wallets.holders_see_unvalidated")
                == &Value::Bool(true),
            every_min: n("link_every_min").max(5),
            days: n("link_days").clamp(1, 60),
            delta_slots: n("delta_slots").clamp(0, 10),
            min_coins: (n("min_coins") as usize).max(3),
            fdr_q: st.f64("community.wallets.fdr_q").clamp(0.0001, 0.2),
            hub_fan_in: (n("hub_fan_in") as usize).max(3),
            checks_per_run: n("checks_per_run") as usize,
            path_credits: n("path_credits"),
            path_hops: (n("path_hops") as usize).clamp(1, 6),
            path_wallets: n("path_wallets") as usize,
            deposit_exchanges: st
                .get("community.wallets.deposit_exchanges")
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str())
                .filter(|x| exchanges::known(x))
                .map(String::from)
                .collect(),
            min_hold: {
                let m = st.f64("community.wallets.min_hold");
                if m.is_finite() { m.max(0.0) } else { 200_000.0 }
            },
        }
    }

    pub async fn load(pg: &sqlx::PgPool) -> anyhow::Result<Cfg> {
        Ok(Cfg::from_settings(&crate::settings::load(pg).await?))
    }

    /// The analysis' parameters from the settings.
    pub fn params(&self) -> run::Params {
        run::Params {
            delta: self.delta_slots,
            min_coins: self.min_coins,
            q: self.fdr_q,
            hub_fan_in: self.hub_fan_in,
            ..run::Params::default()
        }
    }
}

/// The job's state in this process: what it is doing, for status.
#[derive(Default)]
pub struct State {
    inner: Mutex<(String, String)>,
    /// One run at a time (a validation pass takes the same turn).
    pub(crate) running: tokio::sync::Mutex<()>,
    /// A coin someone asked for has been read: the job may start its next
    /// run early (`job::next_run`).
    pub(crate) wake: tokio::sync::Notify,
    /// The validation job's state (`vjob`).
    pub validation: vjob::VState,
}

impl State {
    pub fn set(&self, state: &str, detail: &str) {
        *self.inner.lock().unwrap_or_else(|e| e.into_inner()) = (
            state.to_string(),
            crate::community::live::clean(detail, 200).unwrap_or_default(),
        );
    }

    pub fn get(&self) -> (String, String) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.0.is_empty() {
            return ("waiting".into(), "no run yet".into());
        }
        g.clone()
    }
}

/// Shortens an address for words ("8ESb…vwrr"); machine fields keep it
/// whole (it is all public chain data).
pub fn short(a: &str) -> String {
    let n = a.chars().count();
    if n <= 12 {
        return a.to_string();
    }
    let head: String = a.chars().take(4).collect();
    let tail: String = a.chars().skip(n - 4).collect();
    format!("{head}…{tail}")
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
                public_links: false,
                holders_see_unvalidated: false,
                every_min: 60,
                days: 14,
                delta_slots: 2,
                min_coins: 5,
                fdr_q: 0.05,
                hub_fan_in: 20,
                checks_per_run: 40,
                path_credits: 5_000,
                path_hops: 3,
                path_wallets: 25,
                deposit_exchanges: vec![],
                min_hold: 200_000.0,
            }
        );
        for k in [
            "public_links",
            "holders_see_unvalidated",
            "link_every_min",
            "link_days",
            "delta_slots",
            "min_coins",
            "fdr_q",
            "hub_fan_in",
            "checks_per_run",
            "path_credits",
            "path_hops",
            "path_wallets",
            "deposit_exchanges",
            "min_hold",
        ] {
            assert!(
                crate::settings::key(&format!("community.wallets.{k}")).is_some(),
                "{k}"
            );
        }
        let v = |k: &str, x: serde_json::Value| {
            crate::settings::validate(&format!("community.wallets.{k}"), &x)
        };
        assert!(v("public_links", serde_json::json!(true)).is_ok());
        assert!(v("public_links", serde_json::json!(1)).is_err());
        assert!(v("holders_see_unvalidated", serde_json::json!(true)).is_ok());
        assert!(v("holders_see_unvalidated", serde_json::json!("yes")).is_err());
        assert_eq!(
            crate::settings::key("community.wallets.holders_see_unvalidated")
                .map(|k| (k.default)()),
            Some(serde_json::json!(false)),
            "never on by default"
        );
        assert!(v("min_coins", serde_json::json!(2)).is_err());
        assert!(v("fdr_q", serde_json::json!(0.5)).is_err());
        assert!(v("deposit_exchanges", serde_json::json!(["coinbase", "okx"])).is_ok());
        assert!(v("deposit_exchanges", serde_json::json!(["nowhere"])).is_err());
        assert!(v("deposit_exchanges", serde_json::json!("coinbase")).is_err());
        assert!(v("path_hops", serde_json::json!(0)).is_err());
        assert!(v("min_hold", serde_json::json!(250_000)).is_ok());
        assert!(v("min_hold", serde_json::json!(-1)).is_err());
        assert_eq!(short("8ESbQ1111111111111111111111111111vwrr"), "8ESb…vwrr");
    }
}
