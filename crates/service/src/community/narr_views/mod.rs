//! More ways to size the narratives, and a treemap of each one's coins. Migration 9035.
//!
//! The measures ([`By`]), each with its share of Pump overall, how that
//! share moved against the window before and whether that window compares
//! yet (the movement's `compare`, #39):
//! - `people`: distinct creators plus organic first-hour buyers (as before);
//! - `volume`: SOL traded in the narrative's coins in the window, from
//!   GeckoTerminal's 24-hour pool volume (`volume`: the reads and the
//!   method, said in [`volume::METHOD_WORDS`]). Every trade counts, bots and
//!   wash trading included ([`VOLUME_NOTE`]);
//! - `pool_sol`: SOL still in the pools of the narrative's coins that
//!   started in the window, at each pool's latest look (the looks the brain
//!   already reads; no new chain reads);
//! - `graduations` (as before).
//!
//! And SOL traded per person taking part (volume / people), with the
//! narratives where it is at least [`PER_PERSON_HIGH_X`] times Pump
//! overall's said as a fact.
//!
//! - `volume`: the read job (every `volume_every_h` hours on the UTC clock,
//!   graduates of the last 28 days alive at their latest look, 30 pools a
//!   `pools/multi` call through the governor, inside `volume_calls_per_day`)
//!   and the window method;
//! - `measures`: the extra measures added to the movement
//!   (`mb-narratives-movement/1`) and the ranking (`mb-narratives/1`, sorted
//!   by `by`);
//! - `coins`: a narrative's coin treemap (`mb-narrative-coins/1`);
//! - `http`: its route; `ask`: Ask's `narratives_now` by a measure.
//!
//! Settings (`community.narratives.volume_*`, migration 9035): `every_h` (3;
//! 0 turns the reads off), `floor_sol` (20), `calls_per_day` (300).
//!
//! Facts only: activity, never gains or losses; always SOL, never a dollar
//! figure in words; GeckoTerminal credited wherever volume shows.

pub mod ask;
pub mod coins;
pub mod http;
pub mod measures;
pub mod volume;

use std::sync::Arc;

use serde_json::{Value, json};

use super::Community;
use crate::Service;
use crate::settings::Settings;

/// How a narrative (or a coin) is sized.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum By {
    People,
    Volume,
    PoolSol,
    Graduations,
}

impl By {
    /// Every measure, in the order the switches show them.
    pub const ALL: [By; 4] = [By::People, By::Volume, By::PoolSol, By::Graduations];

    pub fn parse(s: &str) -> Option<By> {
        Some(match s {
            "people" => By::People,
            "volume" => By::Volume,
            "pool_sol" => By::PoolSol,
            "graduations" => By::Graduations,
            _ => return None,
        })
    }

    /// `by` from a query: the default (people) when absent, an error in
    /// words when it names no measure.
    pub fn from_query(s: Option<&str>) -> Result<By, String> {
        match s.map(str::trim).filter(|s| !s.is_empty()) {
            None => Ok(By::People),
            Some(s) => By::parse(s).ok_or_else(|| BY_ERROR.to_string()),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            By::People => "people",
            By::Volume => "volume",
            By::PoolSol => "pool_sol",
            By::Graduations => "graduations",
        }
    }

    /// The measure in words (a switch's label, a column's heading).
    pub fn words(self) -> &'static str {
        match self {
            By::People => "People taking part",
            By::Volume => "Volume (SOL traded)",
            By::PoolSol => "SOL still in pools",
            By::Graduations => "Graduations",
        }
    }

    /// The measure inside a sentence: "people taking part", "volume", "SOL
    /// still in pools", "graduations".
    pub fn phrase(self) -> &'static str {
        match self {
            By::People => "people taking part",
            By::Volume => "volume",
            By::PoolSol => "SOL still in pools",
            By::Graduations => "graduations",
        }
    }

    /// What it counts, said with it.
    pub fn means(self) -> &'static str {
        match self {
            By::People => super::narratives::views::PARTICIPATION_WORDS,
            By::Volume => VOLUME_WORDS,
            By::PoolSol => POOL_SOL_WORDS,
            By::Graduations => super::narratives_viz::movement::GRADUATIONS_WORDS,
        }
    }

    /// Whether the measure sizes a single coin (graduations doesn't).
    pub fn for_coins(self) -> By {
        if self == By::Graduations {
            By::People
        } else {
            self
        }
    }
}

/// A `by` that names no measure.
pub const BY_ERROR: &str = "by: people, volume, pool_sol or graduations";

/// Volume, said with it.
pub const VOLUME_WORDS: &str = "SOL traded in the narrative's coins in the window, from GeckoTerminal's 24-hour volume of each coin's pool, shown in SOL at the brain's SOL price when it was read.";
/// The caveat said wherever volume shows.
pub const VOLUME_NOTE: &str = "Volume counts every trade, bots and wash trading included.";
/// SOL still in pools, said with it.
pub const POOL_SOL_WORDS: &str = "SOL in the pools of the narrative's coins that started in the window (graduated, for a graduate), at each pool's latest look (15 minutes, 1 hour, 6 hours, 24 hours, 3 days, 7 days after graduating, or the look-back's later read).";
/// SOL traded per person, said with it.
pub const PER_PERSON_WORDS: &str = "SOL traded in the window divided by the people taking part in it (creators and organic first-hour buyers). Volume counts every trade, bots included, while people count only creators and first-hour buyers: a high figure means a lot of SOL changed hands for each of them.";

/// SOL per person at least this many times Pump overall's is said as a fact
/// ("much SOL per person").
pub const PER_PERSON_HIGH_X: f64 = 3.0;
/// ... from at least this many people (fewer make the ratio swing).
pub const PER_PERSON_MIN_PEOPLE: i64 = 10;

/// The volume reads' settings in force.
#[derive(Clone, Debug, PartialEq)]
pub struct Cfg {
    /// Hours between reads (0: off). The reads run at the UTC hours this
    /// divides (00:00, 03:00, …).
    pub every_h: i64,
    /// Pool SOL at the latest look a graduate needs to be read.
    pub floor_sol: f64,
    /// `pools/multi` calls in a UTC day.
    pub calls_per_day: i64,
}

impl Cfg {
    pub fn from_settings(st: &Settings) -> Cfg {
        Cfg {
            every_h: st.i64("community.narratives.volume_every_h"),
            floor_sol: st.f64("community.narratives.volume_floor_sol"),
            calls_per_day: st.i64("community.narratives.volume_calls_per_day"),
        }
    }

    pub async fn load(svc: &Service) -> anyhow::Result<Cfg> {
        Ok(Cfg::from_settings(
            &crate::settings::load(&svc.store.pg).await?,
        ))
    }
}

/// `volume_every_h`: 0 (off) or an hour count that divides a day, so a read
/// lands on every UTC day's end.
pub fn check_every_h(v: &Value) -> Result<(), String> {
    match v.as_i64() {
        Some(0 | 1 | 2 | 3 | 4 | 6 | 8 | 12 | 24) => Ok(()),
        _ => Err("expected 0 (off) or hours that divide a day: 1, 2, 3, 4, 6, 8, 12 or 24".into()),
    }
}

/// A measure's numbers in a JSON answer, rounded for people to read: SOL to
/// one decimal (two under 10).
pub fn sol(x: f64) -> Value {
    if !x.is_finite() {
        return Value::Null;
    }
    json!(round_sol(x))
}

/// SOL as [`sol`] shows it: two decimals under 10, one from 10.
pub fn round_sol(x: f64) -> f64 {
    if x.abs() < 10.0 {
        (x * 100.0).round() / 100.0
    } else {
        (x * 10.0).round() / 10.0
    }
}

/// The brain's hook (`community::spawn_jobs`): the volume reads.
pub fn start(svc: &Service, c: &Arc<Community>) {
    volume::start(svc, c);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_parse_and_say_what_they_count() {
        for b in By::ALL {
            assert_eq!(By::parse(b.as_str()), Some(b));
            assert!(!b.words().is_empty() && !b.means().is_empty());
        }
        assert_eq!(By::from_query(None), Ok(By::People));
        assert_eq!(By::from_query(Some(" ")), Ok(By::People));
        assert_eq!(By::from_query(Some("volume")), Ok(By::Volume));
        assert_eq!(By::from_query(Some("usd")), Err(BY_ERROR.to_string()));
        assert_eq!(By::Graduations.for_coins(), By::People);
        assert_eq!(By::PoolSol.for_coins(), By::PoolSol);
        // What SOL in pools counts is said as the store filters it: coins that started in the window (review F6).
        assert!(POOL_SOL_WORDS.contains("coins that started in the window"));
        assert!(!POOL_SOL_WORDS.contains("graduated in the window"));
        assert!(
            !super::ask::by_schema()
                .to_string()
                .contains("graduated in the window")
        );
        for w in [VOLUME_WORDS, VOLUME_NOTE, POOL_SOL_WORDS, PER_PERSON_WORDS] {
            let l = w.to_lowercase();
            for bad in ["$", "usd", "profit", " made", " lost", "whale", "dollar"] {
                assert!(!l.contains(bad), "{bad}: {w}");
            }
        }
    }

    #[test]
    fn settings_have_their_defaults_and_checks() {
        let cfg = Cfg::from_settings(&Settings::defaults());
        assert_eq!(
            cfg,
            Cfg {
                every_h: 3,
                floor_sol: 20.0,
                calls_per_day: 300
            }
        );
        let v = |k: &str, x: Value| {
            crate::settings::validate(&format!("community.narratives.volume_{k}"), &x)
        };
        assert!(v("every_h", json!(0)).is_ok());
        assert!(v("every_h", json!(6)).is_ok());
        assert!(v("every_h", json!(5)).is_err(), "doesn't divide a day");
        assert!(v("every_h", json!(-3)).is_err());
        assert!(v("floor_sol", json!(0)).is_ok());
        assert!(v("floor_sol", json!(-1)).is_err());
        assert!(v("calls_per_day", json!(0)).is_ok());
        assert!(v("calls_per_day", json!(100_000)).is_err());
    }

    #[test]
    fn sol_rounds_for_reading() {
        assert_eq!(sol(1234.5678), json!(1234.6));
        assert_eq!(sol(4.56789), json!(4.57));
        assert_eq!(sol(f64::NAN), Value::Null);
    }
}
