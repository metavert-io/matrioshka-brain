//! The narratives drawn: the server's side of the narrative map, the treemap,
//! the
//! leaderboard with movement, the narrative weather, the narrative cards
//! and the Brain Cam's movers. Every number is computed here, in code, from
//! the narratives' stored facts (`mb_store::community_narratives_viz`); no
//! model writes any of it.
//!
//! - `movement`: each narrative over a window and the window of the same
//!   length before it (`mb-narratives-movement/1`): people and graduations
//!   with their shares of Pump, how those shares moved, rank and rank
//!   change, the last 7 days' people, survival, stage.
//! - `weather`: each big narrative's share of the people on Pump, day by
//!   day over 28 days (`mb-narratives-weather/1`).
//! - `card`: a narrative's share card (`mb-share/1`, kind `narrative`), one
//!   a narrative a UTC day, through the existing share system
//!   (`social::share`: `/s/<id>` and its picture).
//! - `brief`: the daily Brain Brief's narratives (the day's top three big
//!   narratives by people, how their shares moved, an emerging one).
//! - `http`: the routes (public reads cached by `community::reads`).
//!
//! Wallets never appear; labels pass the name filter (the JSON layer, and
//! `names::shown` where a label is drawn into words or a picture).

pub mod brief;
pub mod card;
pub mod http;
pub mod movement;
pub mod weather;

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::NaiveDate;

use crate::community::relay;

/// Cards one visitor may ask to have made in [`CARD_WINDOW`] (a card made
/// already is answered without counting; a POST anyone can send, threat
/// model TM-5: counted before any read of the narratives, model call or
/// write).
pub const CARDS_PER_VISITOR: usize = 6;
pub const CARD_WINDOW: Duration = Duration::from_secs(600);

/// The narrative cards' own state (in memory): each visitor's recent
/// requests, the cards being made now (one at a time each: a second request
/// for the same card is told to wait, never screened twice), and the cards
/// the share screen refused today (refused again without another screen).
pub struct State {
    visitors: Mutex<relay::Visitors>,
    keys: std::collections::hash_map::RandomState,
    making: Mutex<HashSet<String>>,
    refused: Mutex<(NaiveDate, HashMap<String, String>)>,
}

impl Default for State {
    fn default() -> Self {
        State {
            visitors: Mutex::default(),
            keys: std::collections::hash_map::RandomState::new(),
            making: Mutex::default(),
            refused: Mutex::new((NaiveDate::MIN, HashMap::new())),
        }
    }
}

/// A card being made: its id is let go however the making ends.
pub struct Making<'a> {
    st: &'a State,
    id: String,
}

impl Drop for Making<'_> {
    fn drop(&mut self) {
        self.st
            .making
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.id);
    }
}

impl State {
    /// Counts a request to make a card from `ip`; `Err(wait)` once it made
    /// [`CARDS_PER_VISITOR`] in the window.
    pub fn allow(&self, ip: &str, now: Instant) -> Result<(), Duration> {
        use std::hash::BuildHasher as _;
        let key = self.keys.hash_one(ip);
        self.visitors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .allow(key, now, CARD_WINDOW, CARDS_PER_VISITOR)
    }

    /// Starts making card `id`: `None` while another request makes it.
    pub fn start(&self, id: &str) -> Option<Making<'_>> {
        let mut m = self.making.lock().unwrap_or_else(|e| e.into_inner());
        m.insert(id.to_string()).then(|| Making {
            st: self,
            id: id.to_string(),
        })
    }

    /// Why the share screen refused card `id` on `day`, if it did.
    pub fn refused(&self, id: &str, day: NaiveDate) -> Option<String> {
        let r = self.refused.lock().unwrap_or_else(|e| e.into_inner());
        (r.0 == day).then(|| r.1.get(id).cloned()).flatten()
    }

    /// Keeps the share screen's refusal of card `id` for `day`.
    pub fn refuse(&self, id: &str, day: NaiveDate, why: &str) {
        let mut r = self.refused.lock().unwrap_or_else(|e| e.into_inner());
        if r.0 != day {
            *r = (day, HashMap::new());
        }
        r.1.insert(id.to_string(), why.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_visitor_makes_a_few_cards_in_ten_minutes() {
        let st = State::default();
        let t = Instant::now();
        for _ in 0..CARDS_PER_VISITOR {
            assert!(st.allow("198.51.100.7", t).is_ok());
        }
        assert!(st.allow("198.51.100.7", t).is_err());
        assert!(st.allow("198.51.100.8", t).is_ok(), "per visitor");
        assert!(st.allow("198.51.100.7", t + CARD_WINDOW).is_ok());
    }

    #[test]
    fn one_making_a_card_at_a_time_and_refusals_kept_for_the_day() {
        let st = State::default();
        let a = st.start("card-a").expect("free");
        assert!(st.start("card-a").is_none(), "being made");
        assert!(st.start("card-b").is_some());
        drop(a);
        assert!(st.start("card-a").is_some(), "let go when done");
        let d = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        st.refuse("card-a", d, "Not this one.");
        assert_eq!(st.refused("card-a", d).as_deref(), Some("Not this one."));
        assert_eq!(st.refused("card-b", d), None);
        assert_eq!(st.refused("card-a", d.succ_opt().unwrap()), None);
    }
}
