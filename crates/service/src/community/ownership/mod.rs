//! The ownership model `ownership/1`: "who really
//! owns this token, and how concentrated is it?", for any SPL token, from
//! Solana data alone, in a documented form any system can recompute and
//! interrogate (docs/ownership-1.md; the JSON schema at
//! `/api/v1/ownership/schema.json`). Shown on the site as "Ownership map".
//!
//! - `model`: the document from what was read (holders, typed links with
//!   their transactions, entities in a strict and a likely view, measures);
//!   no reads, no clock.
//! - `labels`: the label registry (pools, curves, burns, lockers, programs).
//! - `read`: the reads, inside the chain watch's credits and the map's own
//!   daily allowance, within a read budget per document.
//! - `serve`: one request: stored snapshots, the cache per token and slot
//!   band, building on demand under the site's, visitors' and keys' caps,
//!   and the public/keyed rule (deeper than `public_depth` needs a key).
//! - `job`: every graduate's snapshots (graduation, 15 minutes at depth 20,
//!   1 hour and 6 hours as refreshes) and the developers' feed events.
//! - `diff`: what changed between two snapshots (an entity selling, a split
//!   appearing).
//! - `http`: `GET /api/community/ownership/{coin}` (the site),
//!   `GET /api/v1/ownership/{mint}`, `/api/v1/ownership?mints=` (keyed) and
//!   `/api/v1/ownership/schema.json`.
//! - `ask`, `mcp`: Ask's `ownership` lookup (and its bubble map), the MCP
//!   tool `ownership`.
//! - `hooks`: what other features call: the narratives' participation
//!   counts entities ([`hooks::as_entities`]), the coin check's entity rule,
//!   watchlists' entity alerts, the sealed form for Proof of Foresight.
//!
//! Facts only: links are facts about transactions, never who anyone is;
//! wallets are shortened in words (full addresses only in machine fields;
//! it is all public chain data); MATRIOSHKA's own coin is left out.

pub mod ask;
pub mod diff;
pub mod hooks;
pub mod http;
pub mod job;
pub mod labels;
pub mod mcp;
pub mod model;
pub mod read;
pub mod schema;
pub mod serve;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::settings::Settings;

/// The site's name for it.
pub const NAME: &str = "Ownership map";

/// The ownership map's settings (`community.ownership.*`).
#[derive(Clone, Debug, PartialEq)]
pub struct Cfg {
    pub on: bool,
    pub graduate_depth: usize,
    pub graduate_reads: i64,
    pub refresh_trace: usize,
    pub daily_credits: i64,
    pub demand_per_day: i64,
    pub per_visitor: usize,
    pub per_key_per_day: i64,
    pub public_depth: usize,
    pub max_depth: usize,
    pub entity_check_pct: f64,
    /// The coin check counts the entity rule only from a map built this
    /// recently (hours), or since the check's own read.
    pub check_max_age_h: i64,
    pub enumerate: bool,
    pub keep_days: i64,
}

impl Cfg {
    pub fn from_settings(st: &Settings) -> Cfg {
        let n = |k: &str| st.i64(&format!("community.ownership.{k}")).max(0);
        Cfg {
            on: st.get("community.ownership.on") != &serde_json::Value::Bool(false),
            graduate_depth: n("graduate_depth") as usize,
            graduate_reads: n("graduate_reads"),
            refresh_trace: n("refresh_trace") as usize,
            daily_credits: n("daily_credits"),
            demand_per_day: n("demand_per_day"),
            per_visitor: n("per_visitor") as usize,
            per_key_per_day: n("per_key_per_day"),
            public_depth: n("public_depth") as usize,
            max_depth: n("max_depth") as usize,
            entity_check_pct: st
                .f64("community.ownership.entity_check_pct")
                .clamp(1.0, 100.0),
            check_max_age_h: n("check_max_age_h").max(1),
            enumerate: st.get("community.ownership.enumerate") != &serde_json::Value::Bool(false),
            keep_days: n("keep_days").max(7),
        }
    }

    pub async fn load(pg: &sqlx::PgPool) -> anyhow::Result<Cfg> {
        Ok(Cfg::from_settings(&crate::settings::load(pg).await?))
    }
}

/// Reads a document of `depth` may make: the mint, the holders (a few
/// pages), the labels, four per traced holder and the shared transactions.
pub fn reads_for(depth: usize) -> i64 {
    8 + 4 * depth as i64 + read::MAX_SHARED as i64 + read::MAX_VIA_CHECKS as i64
}

/// The window a visitor's builds are counted in.
pub const VISITOR_WINDOW: Duration = Duration::from_secs(600);
/// A failed build is said so for this long (and not tried again sooner).
pub const FAILED_FOR: Duration = Duration::from_secs(60);
/// A build that never finished (its task panicked) frees its mint after
/// this long.
pub const STALE_BUILD: Duration = Duration::from_secs(300);

/// Builds under way and failed lately, shared with the build tasks.
#[derive(Default)]
pub struct Builds {
    /// Mints being built now (one build per mint at a time).
    building: Mutex<HashMap<String, Instant>>,
    /// Mints whose last build failed, and why (words).
    failed: Mutex<HashMap<String, (Instant, String)>>,
}

impl Builds {
    /// Claims `mint` for a build: false when one is under way.
    pub fn start(&self, mint: &str) -> bool {
        let mut b = lock(&self.building);
        // A build that never finished (a panic) frees its mint.
        b.retain(|_, t| t.elapsed() < STALE_BUILD);
        if b.contains_key(mint) {
            return false;
        }
        b.insert(mint.to_string(), Instant::now());
        lock(&self.failed).remove(mint);
        true
    }

    /// Ends `mint`'s build, with why it failed if it did.
    pub fn finish(&self, mint: &str, failed: Option<String>) {
        lock(&self.building).remove(mint);
        if let Some(w) = failed {
            let mut f = lock(&self.failed);
            f.retain(|_, (t, _)| t.elapsed() < FAILED_FOR);
            f.insert(mint.to_string(), (Instant::now(), w));
        }
    }

    /// Whether `mint` is being built (a build older than [`STALE_BUILD`]
    /// never finished: it isn't).
    pub fn is_building(&self, mint: &str) -> bool {
        lock(&self.building)
            .get(mint)
            .is_some_and(|t| t.elapsed() < STALE_BUILD)
    }

    /// Tests: `mint`'s build as started at `at`.
    #[cfg(test)]
    fn started_at(&self, mint: &str, at: Instant) {
        lock(&self.building).insert(mint.to_string(), at);
    }

    /// Why `mint`'s last build failed, if it failed lately.
    pub fn failed(&self, mint: &str) -> Option<String> {
        lock(&self.failed)
            .get(mint)
            .filter(|(t, _)| t.elapsed() < FAILED_FOR)
            .map(|(_, w)| w.clone())
    }
}

/// The ownership map's state in the community feature.
pub struct State {
    pub builds: Arc<Builds>,
    visitors: Mutex<super::relay::Visitors>,
    salt: [u8; 16],
    /// The job's failures per (mint, stage): given up after a few.
    pub(crate) retries: Mutex<HashMap<(String, String), u32>>,
    /// When the job last pruned.
    pub(crate) pruned: Mutex<Option<Instant>>,
}

impl Default for State {
    fn default() -> Self {
        State {
            builds: Arc::default(),
            visitors: Mutex::default(),
            salt: rand::random(),
            retries: Mutex::default(),
            pruned: Mutex::default(),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl State {
    fn visitor(&self, ip: &str) -> u64 {
        let mut h = Sha256::new();
        h.update(self.salt);
        h.update(ip.as_bytes());
        let d = h.finalize();
        u64::from_le_bytes(d[..8].try_into().unwrap_or_default())
    }

    /// Counts a build for a visitor (`per` in [`VISITOR_WINDOW`]):
    /// `Err(how long until another)`.
    pub fn allow(&self, ip: &str, per: usize) -> Result<(), Duration> {
        let key = self.visitor(ip);
        lock(&self.visitors).allow(key, Instant::now(), VISITOR_WINDOW, per)
    }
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
                graduate_depth: 20,
                graduate_reads: 100,
                refresh_trace: 3,
                daily_credits: 60_000,
                demand_per_day: 300,
                per_visitor: 3,
                per_key_per_day: 200,
                public_depth: 20,
                max_depth: 50,
                entity_check_pct: 30.0,
                check_max_age_h: 6,
                enumerate: true,
                keep_days: 60,
            }
        );
        assert_eq!(reads_for(20), 102);
    }

    #[test]
    fn one_build_per_mint_and_failures_are_remembered() {
        let st = State::default();
        let s = &st.builds;
        assert!(s.start("M"));
        assert!(!s.start("M"));
        assert!(s.is_building("M"));
        s.finish("M", Some("no".into()));
        assert!(!s.is_building("M"));
        assert_eq!(s.failed("M").as_deref(), Some("no"));
        assert!(s.start("M"));
        assert_eq!(s.failed("M"), None);
        // Visitors: `per` builds in the window.
        assert!(st.allow("1.2.3.4", 2).is_ok());
        assert!(st.allow("1.2.3.4", 2).is_ok());
        assert!(st.allow("1.2.3.4", 2).is_err());
        assert!(st.allow("5.6.7.8", 2).is_ok());
    }

    #[test]
    fn a_build_that_never_finished_isnt_building_after_five_minutes() {
        let b = Builds::default();
        let old = Instant::now()
            .checked_sub(STALE_BUILD + Duration::from_secs(1))
            .unwrap();
        b.started_at("M", old);
        // Its task panicked after the request stopped waiting: no `finish`.
        assert!(!b.is_building("M"), "a stale build answers as not building");
        assert!(b.start("M"), "and a new one may start");
        assert!(b.is_building("M"));
        b.started_at("N", Instant::now());
        assert!(b.is_building("N"));
    }
}
