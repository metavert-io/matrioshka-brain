//! The substance check (migration 9020).
//! It cross-references "pure" narratives (just an idea or a framing) with
//! things that have observable GitHub activity. For each coin with real
//! trading whose narrative the brain has read (`narratives::distill`), is
//! there code behind it? Four classes, each with its evidence:
//!
//! - `pure`: the coin doesn't claim to be software and its own text links
//!   no GitHub repo (no outside read is made for these);
//! - `claims_no_code`: it claims a product, but no code of its own was
//!   counted (no repo, no source files, a fork, code that arrived all at
//!   once just before the coin, a repo made on GitHub less than a week
//!   before the coin or after it, a README or file names aimed at AI
//!   readers, code the model couldn't read against the claim, or code that
//!   is something else);
//! - `code`: a linked repo with real code, but nothing from the project
//!   names this coin, so it may only use the project's name;
//! - `developer`: as `code`, and the project itself names this coin's mint
//!   (its repo's README, description or homepage, or the site the repo
//!   calls its home). That shows where the project points, never who made
//!   or launched the coin; its label says only what was checked (threat
//!   model TM-76), and Ask's answers are checked for the claim
//!   (`ask::answer::developer_claim`).
//!
//! History counts only what GitHub itself timed (SEC-G1, TM-76): the repo's
//! creation, outside issues and pull requests, the owner's account, and the
//! accounts behind verified commits. Commit dates are whatever the committer
//! set, so they are shown as that and weigh nothing.
//!
//! Fees a coin sends to a GitHub account through pump.fun's fee sharing,
//! and whether that account has ever claimed, are read from Solana and
//! shown as facts. They never make a coin `developer` on their own: claims
//! aren't per coin, and copycats send fees to the same developer (the real
//! three.ws case in the tests: two coins named after the project pay its
//! developer; only the one its README names is `developer`). Stars are
//! shown and weigh nothing (they're easy to buy).
//!
//! - `find`: GitHub links in the coin's own text and its website's page,
//!   and whether a text names a mint or a ticker (pure functions).
//! - `github`: GitHub's API (api.github.com) and raw files
//!   (raw.githubusercontent.com) through the allow-listed fetcher, with the
//!   token from `GITHUB_TOKEN` when set (sent to api.github.com only), each
//!   call counted against an hourly cap, every answer kept as evidence.
//! - `chain`: pump.fun's fee sharing for the coin (one or two reads through
//!   the chain watch's reader, inside its daily credits and our own cap).
//! - `read`: the small model reads the README and the file layout against
//!   what the coin claims (data in fences, JSON out, validated; never any
//!   tools; a README with text aimed at AI readers is never sent).
//! - `model`: that call under `community.substance.daily_usd` (inside
//!   `chat.daily_usd`).
//! - `check`: one coin's whole check, the classes and their words (built in
//!   code from the facts), the pass.
//! - `views`, `http`: the JSON and the routes; `ask`: the Ask lookup
//!   `substance`.
//!
//! Settings (`community.substance.*`, seeded by migration 9020): `per_day`
//! (60 coins checked with outside reads a UTC day), `daily_usd` (0.50),
//! `github_per_hour` (50 calls without a token), `github_per_hour_token`
//! (600 with one), `chain_reads_per_day` (300), `website_reads` (true) and
//! `website_per_day` (100), `window_days` (7: how old a coin may be and
//! still be checked), `recheck_hours` (24: a checked coin with a software
//! claim is checked once more after this long).

pub mod ask;
pub mod chain;
pub mod check;
pub mod find;
pub mod github;
pub mod http;
pub mod model;
pub mod read;
pub mod views;

use std::sync::{Arc, RwLock};
use std::time::Duration;

use super::Community;
use crate::Service;
use crate::community::fetch::Fetcher;
use crate::settings::Settings;

/// A coin's substance as the routes serve it.
pub const FORMAT: &str = "mb-substance/1";
/// Per-class numbers for a tag or Pump overall.
pub const FORMAT_CLASSES: &str = "mb-substance-classes/1";

/// The classes, in order from least to most substance.
pub const CLASSES: &[&str] = &["pure", "claims_no_code", "code", "developer"];

/// A class's name on screens.
pub fn class_label(class: &str) -> &'static str {
    match class {
        "pure" => "Pure narrative",
        "claims_no_code" => "Claims software, no code counted",
        "code" => "Links a repo with code",
        "developer" => "Its project names this coin",
        _ => "Not checked yet",
    }
}

/// What a class means, in one line.
pub fn class_about(class: &str) -> &'static str {
    match class {
        "pure" => "The coin doesn't claim to be software and links no code: an idea or a framing.",
        "claims_no_code" => {
            "The coin claims to be software, but no code of its own was counted: none linked, a fork or copy, a repo too new, or code that couldn't be read against the claim."
        }
        "code" => {
            "A linked repo has real code, but nothing from the project names this coin: it may only use the project's name."
        }
        "developer" => {
            "A linked repo has real code, and the project itself names this coin's mint. That shows where the project points, not who made the coin."
        }
        _ => "The brain hasn't checked this coin yet.",
    }
}

/// The substance check's settings in force.
#[derive(Clone, Debug, PartialEq)]
pub struct Cfg {
    pub per_day: i64,
    pub daily_usd: f64,
    pub github_per_hour: i64,
    pub github_per_hour_token: i64,
    pub chain_reads_per_day: i64,
    pub website_reads: bool,
    pub website_per_day: i64,
    pub window_days: i64,
    pub recheck_hours: i64,
}

impl Cfg {
    pub fn from_settings(st: &Settings) -> Cfg {
        let n = |k: &str| st.i64(&format!("community.substance.{k}"));
        Cfg {
            per_day: n("per_day"),
            daily_usd: st.f64("community.substance.daily_usd"),
            github_per_hour: n("github_per_hour"),
            github_per_hour_token: n("github_per_hour_token"),
            chain_reads_per_day: n("chain_reads_per_day"),
            website_reads: st
                .get("community.substance.website_reads")
                .as_bool()
                .unwrap_or(true),
            website_per_day: n("website_per_day"),
            window_days: n("window_days"),
            recheck_hours: n("recheck_hours"),
        }
    }

    pub async fn load(svc: &Service) -> anyhow::Result<Cfg> {
        Ok(Cfg::from_settings(
            &crate::settings::load(&svc.store.pg).await?,
        ))
    }

    /// GitHub API calls allowed an hour, with or without a token.
    pub fn github_cap(&self, token: bool) -> i64 {
        if token {
            self.github_per_hour_token
        } else {
            self.github_per_hour
        }
    }
}

/// The substance check's state in the community feature: the fetcher
/// (tests point it at local servers) and the GitHub token.
pub struct State {
    fetcher: RwLock<Option<Fetcher>>,
    token: RwLock<Option<String>>,
    /// One pass (or owner's check) at a time.
    pub(crate) running: tokio::sync::Mutex<()>,
}

impl Default for State {
    fn default() -> Self {
        let token = std::env::var("GITHUB_TOKEN")
            .ok()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty() && t.len() <= 255 && t.is_ascii());
        State {
            fetcher: RwLock::new(None),
            token: RwLock::new(token),
            running: tokio::sync::Mutex::new(()),
        }
    }
}

impl State {
    pub fn fetcher(&self) -> Fetcher {
        self.fetcher
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_default()
    }

    /// Tests: the fetcher to use (`Fetcher::for_tests`).
    #[doc(hidden)]
    pub fn set_fetcher(&self, f: Fetcher) {
        *self.fetcher.write().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    /// The GitHub token (`GITHUB_TOKEN`), when there is one. Never logged.
    pub(crate) fn token(&self) -> Option<String> {
        self.token.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn has_token(&self) -> bool {
        self.token
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// Tests: the token to send (or none).
    #[doc(hidden)]
    pub fn set_token(&self, t: Option<&str>) {
        *self.token.write().unwrap_or_else(|e| e.into_inner()) = t.map(String::from);
    }
}

/// How often the pass runs.
pub const EVERY: Duration = Duration::from_secs(60);

/// The brain's hook (`spawn_jobs`): the substance pass, every minute.
pub fn start(svc: &Service, c: &Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(70)).await;
        let mut tick = tokio::time::interval(EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(e) = check::pass(&svc, &c).await {
                tracing::warn!(error = %format!("{e:#}"), "substance: the pass failed");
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
        let cfg = Cfg::from_settings(&Settings::defaults());
        assert_eq!(
            cfg,
            Cfg {
                per_day: 60,
                daily_usd: 0.5,
                github_per_hour: 50,
                github_per_hour_token: 600,
                chain_reads_per_day: 300,
                website_reads: true,
                website_per_day: 100,
                window_days: 7,
                recheck_hours: 24,
            }
        );
        assert_eq!(cfg.github_cap(false), 50);
        assert_eq!(cfg.github_cap(true), 600);
        let v = |k: &str, x: serde_json::Value| {
            crate::settings::validate(&format!("community.substance.{k}"), &x)
        };
        assert!(v("per_day", json!(-1)).is_err());
        assert!(
            v("github_per_hour", json!(61)).is_err(),
            "GitHub allows 60 without a token"
        );
        assert!(v("github_per_hour", json!(50)).is_ok());
        assert!(v("github_per_hour_token", json!(5000)).is_err());
        assert!(v("daily_usd", json!(1000)).is_err());
        assert!(v("website_reads", json!("yes")).is_err());
        assert!(v("window_days", json!(0)).is_err());
        assert!(v("recheck_hours", json!(0)).is_ok(), "0: never again");
    }

    #[test]
    fn classes_have_labels_and_plain_meanings() {
        for c in CLASSES {
            assert_ne!(class_label(c), "Not checked yet");
            let about = class_about(c).to_lowercase();
            for w in ["scam", "fake", "rug", "should", "safe", "behind"] {
                assert!(!about.contains(w), "{c}: {w}");
            }
        }
        assert_eq!(class_label("x"), "Not checked yet");
    }
}
