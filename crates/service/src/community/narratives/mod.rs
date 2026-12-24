//! Narratives (migration 9017):
//! what each coin with real trading is about, the one tag system, who really
//! took part in each narrative, Pump's narratives next to the market's
//! sectors, and each narrative's life cycle. The rule: distil the core of
//! what a narrative is, relate it to big market narratives and to cultural
//! phenomena, and never weight by bursts of launches (they are easy to fake).
//!
//! - `distill`: a small model reads a coin's name, ticker, description, image
//!   (through the allow-listed fetcher, `community::fetch`) and its links'
//!   text, and returns JSON: one line on what it is about, a big narrative,
//!   a cultural tag (existing or proposed), whether it claims to be software,
//!   how sure it is. Validated in code; the input stored as evidence.
//! - `tags`: the tag system: big narratives (owner-editable seed list) and
//!   cultural tags (model-proposed, each under one big narrative); labels and
//!   descriptions checked (lengths, the name filter, no accusations); the
//!   owner renames, merges, retires; the model proposes merges once a day.
//! - `participation`: per coin, its creator (pump.fun's bonding curve) and
//!   who funded the creator, and its organic buyers in the first hour after
//!   graduating (snipers, same-funder groups, a bundler's buyers and
//!   split-supply wallets taken out; services that pay fees for many people
//!   aren't a group), within `community.narratives.buyer_reads_per_day` and
//!   the chain watch's daily credits; per tag per day in the
//!   `narrative_stats` view.
//! - `market`: CoinGecko's categories hourly (one credit, backfill priority,
//!   through the governor), a fixed map from big narratives to categories,
//!   and each big narrative's share of Pump participation this week next to
//!   its sector's move: leading, pump only (its sector flat), following,
//!   together, unclear or no sector.
//! - `cycles`: emerging → growing → peaking → fading from participation over
//!   days, kept per day for weeks.
//! - `views`: the JSON every surface uses (the tag shape
//!   `{"slug","label","parent","color"}`, a coin's narrative, a tag's page,
//!   the ranking, the market); `http`: the public reads and the owner's tag
//!   routes.
//!
//! Settings (`community.narratives.*`, seeded by migration 9017): `per_day`
//! (400 coins read a day), `daily_usd` (1.50, inside `chat.daily_usd`),
//! `buyer_reads_per_day` (4000 chain reads), `fetches_per_day` (1000),
//! `fetch_hosts` and `ipfs_gateways` (the fetcher's allow list, the IPFS
//! gateways tried in order),
//! `market_every_min` (60), `new_tags_per_day` (60); `public_creators` (2,
//! migration 9023: a model-made tag shows once coins from this many
//! distinct creators with organic buyers carry it, or the owner accepts it;
//! 0 leaves it to the owner).

pub mod backfill;
pub mod cycles;
pub mod distill;
pub mod http;
pub mod market;
pub mod model;
pub mod participation;
pub mod tags;
pub mod views;

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use super::Community;
use crate::Service;
use crate::settings::Settings;

/// The narratives' settings in force.
#[derive(Clone, Debug, PartialEq)]
pub struct Cfg {
    /// Whose readings: the reader's own, or the owner's look-back.
    pub lane: backfill::Lane,
    pub per_day: i64,
    pub daily_usd: f64,
    pub buyer_reads_per_day: i64,
    pub fetches_per_day: i64,
    pub fetch_hosts: Vec<String>,
    pub ipfs_gateways: Vec<String>,
    pub market_every_min: i64,
    pub new_tags_per_day: i64,
    pub public_creators: i64,
}

impl Cfg {
    pub fn from_settings(st: &Settings) -> Cfg {
        let n = |k: &str| st.i64(&format!("community.narratives.{k}"));
        Cfg {
            lane: backfill::Lane::Live,
            per_day: n("per_day"),
            daily_usd: st.f64("community.narratives.daily_usd"),
            buyer_reads_per_day: n("buyer_reads_per_day"),
            fetches_per_day: n("fetches_per_day"),
            fetch_hosts: st.strings("community.narratives.fetch_hosts"),
            ipfs_gateways: st.strings("community.narratives.ipfs_gateways"),
            market_every_min: n("market_every_min"),
            new_tags_per_day: n("new_tags_per_day"),
            public_creators: n("public_creators"),
        }
    }

    pub async fn load(svc: &Service) -> anyhow::Result<Cfg> {
        Ok(Cfg::from_settings(
            &crate::settings::load(&svc.store.pg).await?,
        ))
    }
}

/// The fetcher's hosts by default: IPFS and Arweave gateways pump.fun
/// metadata uses, and CoinGecko's image hosts (a fetched coin's picture).
pub fn default_hosts() -> Value {
    json!([
        "ipfs.io",
        "gateway.pinata.cloud",
        "*.mypinata.cloud",
        "arweave.net",
        "*.arweave.net",
        "gateway.irys.xyz",
        "nftstorage.link",
        "*.ipfs.nftstorage.link",
        "dweb.link",
        "*.ipfs.dweb.link",
        "w3s.link",
        "*.ipfs.w3s.link",
        "ipfs.filebase.io",
        "coin-images.coingecko.com",
        "assets.coingecko.com"
    ])
}

/// A host the allow list may hold: a DNS name of letters, digits, dots and
/// hyphens with at least one dot, optionally `*.` in front; never an
/// address.
pub fn host_ok(h: &str) -> bool {
    let name = h.strip_prefix("*.").unwrap_or(h);
    !name.is_empty()
        && name.len() <= 253
        && name.contains('.')
        && name.parse::<std::net::IpAddr>().is_err()
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
        && !name.chars().all(|c| c.is_ascii_digit() || c == '.')
}

pub fn check_hosts(v: &Value) -> Result<(), String> {
    match v.as_array() {
        Some(a) if a.len() <= 50 && a.iter().all(|h| h.as_str().is_some_and(host_ok)) => Ok(()),
        _ => Err(
            "expected a list of at most 50 lowercase host names (\"ipfs.io\", \"*.mypinata.cloud\")"
                .into(),
        ),
    }
}

/// The IPFS gateways by default, in order: ipfs.io answers scripts with a
/// notice instead of content since Dec 2026; Pinata's and Filebase's
/// public gateways serve pump.fun's files.
pub fn default_gateways() -> Value {
    json!(["gateway.pinata.cloud", "ipfs.filebase.io"])
}

pub fn check_gateways(v: &Value) -> Result<(), String> {
    match v.as_array() {
        Some(a)
            if !a.is_empty()
                && a.len() <= 4
                && a.iter().all(|h| {
                    h.as_str()
                        .is_some_and(|h| host_ok(h) && !h.starts_with("*."))
                }) =>
        {
            Ok(())
        }
        _ => {
            Err("expected a list of 1 to 4 lowercase host names (\"gateway.pinata.cloud\")".into())
        }
    }
}

/// The start of `now`'s UTC day.
pub fn day_start(now: DateTime<Utc>) -> DateTime<Utc> {
    now.date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc())
        .unwrap_or(now)
}

/// The narratives' state in the community feature: the fetcher (tests
/// point it at local servers).
#[derive(Default)]
pub struct State {
    fetcher: std::sync::RwLock<Option<crate::community::fetch::Fetcher>>,
    /// The owner's look-back (`backfill`).
    pub backfill: backfill::State,
    /// Fee payers judged in the last few hours (`participation::Payers`).
    pub payers: participation::Payers,
}

impl State {
    pub fn fetcher(&self) -> crate::community::fetch::Fetcher {
        self.fetcher
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_default()
    }

    /// Tests: the fetcher to use (`Fetcher::for_tests`).
    #[doc(hidden)]
    pub fn set_fetcher(&self, f: crate::community::fetch::Fetcher) {
        *self.fetcher.write().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }
}

/// How often the narratives' pass runs.
pub const EVERY: Duration = Duration::from_secs(60);

/// The brain's hook (`spawn_jobs`): the narratives' passes, every minute:
/// coins read, creators and buyers (when the chain watch's reader is up),
/// the market's categories when due, the merge review once a day, the life
/// cycles. Each part logs its own failure and never stops the others.
pub fn start(svc: &Service, c: &Arc<Community>) {
    backfill::start(svc, c);
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(50)).await;
        let mut tick = tokio::time::interval(EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            pass(&svc, &c).await;
        }
    });
}

/// One pass of everything (see [`start`]).
pub async fn pass(svc: &Service, c: &Community) {
    let now = c.now();
    let cfg = match Cfg::load(svc).await {
        Ok(cfg) => cfg,
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "narratives: settings unread");
            return;
        }
    };
    let warn = |what: &str, e: anyhow::Error| {
        tracing::warn!(error = %format!("{e:#}"), "narratives: {what} failed");
    };
    if let Err(e) = distill::pass(svc, c, &cfg, now).await {
        warn("reading coins", e);
    }
    if let Some(r) = c.check.extras()
        && let Err(e) = participation::pass(svc, c, r, &cfg, now).await
    {
        warn("participation", e);
    }
    if let Err(e) = market::pass(svc, &cfg, now).await {
        warn("the market's categories", e);
    }
    if let Err(e) = tags::review_pass(svc, c, &cfg, now).await {
        warn("the merge review", e);
    }
    if let Err(e) = tags::show_pass(svc, &cfg).await {
        warn("showing tags", e);
    }
    if let Err(e) = cycles::pass(svc, now).await {
        warn("life cycles", e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_have_their_defaults_and_checks() {
        let cfg = Cfg::from_settings(&Settings::defaults());
        assert_eq!(cfg.per_day, 400);
        assert_eq!(cfg.daily_usd, 1.5);
        assert_eq!(cfg.buyer_reads_per_day, 4000);
        assert_eq!(cfg.fetches_per_day, 1000);
        assert_eq!(
            cfg.ipfs_gateways,
            vec!["gateway.pinata.cloud", "ipfs.filebase.io"]
        );
        for g in &cfg.ipfs_gateways {
            assert!(cfg.fetch_hosts.contains(g), "{g} is on the allow list");
        }
        assert_eq!(cfg.market_every_min, 60);
        assert_eq!(cfg.new_tags_per_day, 60);
        assert!(cfg.fetch_hosts.contains(&"*.mypinata.cloud".to_string()));
        for k in [
            "per_day",
            "daily_usd",
            "buyer_reads_per_day",
            "fetches_per_day",
            "fetch_hosts",
            "ipfs_gateways",
            "market_every_min",
            "new_tags_per_day",
        ] {
            assert!(
                crate::settings::key(&format!("community.narratives.{k}")).is_some(),
                "{k}"
            );
        }
        let v =
            |k: &str, x: Value| crate::settings::validate(&format!("community.narratives.{k}"), &x);
        assert!(v("per_day", json!(-1)).is_err());
        assert!(v("daily_usd", json!(1000)).is_err());
        assert!(v("fetch_hosts", json!(["ipfs.io", "*.mypinata.cloud"])).is_ok());
        for bad in [
            "127.0.0.1",
            "localhost",
            "IPFS.io",
            "*.",
            "a..b",
            "http://ipfs.io",
            "*.*.io",
        ] {
            assert!(v("fetch_hosts", json!([bad])).is_err(), "{bad}");
        }
        assert!(v("ipfs_gateways", json!(["*.ipfs.io"])).is_err());
        assert!(v("ipfs_gateways", json!([])).is_err());
        assert!(v("ipfs_gateways", json!(["dweb.link"])).is_ok());
    }
}
