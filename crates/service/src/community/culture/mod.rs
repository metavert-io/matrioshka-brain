//! The culture radar (migration 9019):
//! what is trending outside Pump, linked to the narratives Pump's coins
//! follow, and which outside signals came before Pump's narratives with
//! real participation. The intersection of Google Trends and
//! culture trends with meme trends, and what else can be tracked from
//! socials. Facts and history only: what was seen, when, and what happened
//! next; never a tip, never a prediction.
//!
//! - `sources`: the adapters (Google Trends, Wikipedia, Bluesky, GDELT,
//!   Polymarket, Kalshi, CoinGecko; YouTube, Reddit and Twitch built and off
//!   without their keys) and their parsers. Every outside URL goes through
//!   the allow-listed fetcher (`community::fetch`), each source within its
//!   own daily cap (`community.culture.caps`); CoinGecko through the
//!   brain's CoinGecko client and governor.
//! - `read`: the reads: each list every `community.culture.every_min`
//!   minutes (Wikipedia's once its day is out), what each held kept as
//!   evidence (titles, terms, links and counts; never accounts' names,
//!   handles or pictures, though a title can name a person in the news:
//!   the owner hides one with `mb culture hide`), and for the cultural tags
//!   the radar follows, their news
//!   volume (GDELT) and Wikipedia article's views every
//!   `community.culture.series_every_h` hours.
//! - `link`: a small model links each new trend to a big narrative and,
//!   when it names one, a cultural tag (existing or proposed: the tag
//!   system's checks and at most `community.culture.new_tags_per_day` new
//!   ones), in validated JSON; and names the phenomenon behind a new
//!   cluster of coins (item 16). Trend titles are data: fenced, cleaned,
//!   no tools. Within `community.culture.daily_usd` and `chat.daily_usd`.
//! - `leads`: the order of events per cultural tag (its first outside
//!   signal and its first coin with real trading, and how far apart), and
//!   once a day which sources' signals came before a rise in a narrative's
//!   participation on Pump: tries, hits, the usual lead, how those coins
//!   did; a research memo written in code from those numbers, and a ballot
//!   suggestion. The "trending in culture, no coins with real buyers yet"
//!   view is not built (it reads close to a tip).
//! - `views`, `http`: the JSON and the routes
//!   (`/api/community/narratives/tags/{slug}/culture`,
//!   `/api/community/culture…`, the owner's reads).
//!
//! Settings (`community.culture.*`, seeded by migration 9019): `caps`
//! (reads a UTC day per source; 0 turns one off), `every_min` (60), `geo`
//! ("US"), `daily_usd` (0.75), `links_per_day` (500), `new_tags_per_day`
//! (15), `phenomena_per_day` (20), `tracked_tags` (20), `series_every_h`
//! (6), `lead_days` (30), `lead_window_h` (72), `rise_participation` (20).

pub mod http;
pub mod leads;
pub mod link;
pub mod model;
pub mod read;
pub mod sources;
pub mod views;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use super::Community;
use crate::Service;
use crate::community::fetch::Fetcher;
use crate::settings::Settings;

/// The radar's settings in force.
#[derive(Clone, Debug, PartialEq)]
pub struct Cfg {
    pub caps: BTreeMap<String, i64>,
    pub every_min: i64,
    pub geo: String,
    pub daily_usd: f64,
    pub links_per_day: i64,
    pub new_tags_per_day: i64,
    pub phenomena_per_day: i64,
    pub tracked_tags: i64,
    pub series_every_h: i64,
    pub lead_days: i64,
    pub lead_window_h: i64,
    pub rise_participation: i64,
}

impl Cfg {
    pub fn from_settings(st: &Settings) -> Cfg {
        let n = |k: &str| st.i64(&format!("community.culture.{k}"));
        let caps = st
            .get("community.culture.caps")
            .as_object()
            .map(|o| {
                o.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_i64()?)))
                    .collect()
            })
            .unwrap_or_default();
        Cfg {
            caps,
            every_min: n("every_min"),
            geo: st
                .get("community.culture.geo")
                .as_str()
                .unwrap_or("US")
                .to_string(),
            daily_usd: st.f64("community.culture.daily_usd"),
            links_per_day: n("links_per_day"),
            new_tags_per_day: n("new_tags_per_day"),
            phenomena_per_day: n("phenomena_per_day"),
            tracked_tags: n("tracked_tags"),
            series_every_h: n("series_every_h"),
            lead_days: n("lead_days"),
            lead_window_h: n("lead_window_h"),
            rise_participation: n("rise_participation"),
        }
    }

    pub async fn load(svc: &Service) -> anyhow::Result<Cfg> {
        Ok(Cfg::from_settings(
            &crate::settings::load(&svc.store.pg).await?,
        ))
    }

    /// A source's daily cap (0 when it isn't listed: off).
    pub fn cap(&self, source: &str) -> i64 {
        self.caps.get(source).copied().unwrap_or(0)
    }
}

/// Every source's daily cap by default.
pub fn default_caps() -> Value {
    json!({
        "google_trends": 48, "wikipedia": 200, "bluesky": 96, "gdelt": 120, "polymarket": 48,
        "kalshi": 48, "coingecko": 30, "youtube": 48, "reddit": 96, "twitch": 96,
    })
}

/// The caps setting: an object of known sources, each 0–10000 reads a day.
pub fn check_caps(v: &Value) -> Result<(), String> {
    let bad = || {
        Err(format!(
            "expected an object of daily reads per source (0 to 10000 each; sources: {})",
            sources::SOURCES
                .iter()
                .map(|s| s.name)
                .collect::<Vec<_>>()
                .join(", ")
        ))
    };
    let Some(o) = v.as_object() else { return bad() };
    for (k, x) in o {
        if sources::source(k).is_none() || !x.as_i64().is_some_and(|n| (0..=10_000).contains(&n)) {
            return bad();
        }
    }
    Ok(())
}

/// The region setting: two capital letters.
pub fn check_geo(v: &Value) -> Result<(), String> {
    match v.as_str() {
        Some(g) if sources::geo_ok(g) => Ok(()),
        _ => Err("expected a two-letter region code in capitals (\"US\", \"GB\")".into()),
    }
}

/// The keys the key-gated sources read, from the environment (never
/// printed; tests set their own).
#[derive(Clone, Default)]
pub struct Keys {
    pub values: HashMap<String, String>,
}

impl Keys {
    pub fn from_env() -> Keys {
        let mut values = HashMap::new();
        for s in sources::SOURCES {
            for k in s.keys {
                if let Ok(v) = std::env::var(k)
                    && !v.trim().is_empty()
                {
                    values.insert(k.to_string(), v.trim().to_string());
                }
            }
        }
        Keys { values }
    }

    pub fn get(&self, k: &str) -> Option<&str> {
        self.values.get(k).map(String::as_str)
    }

    /// The keys `source` needs and doesn't have.
    pub fn missing(&self, source: &str) -> Vec<&'static str> {
        sources::source(source)
            .map(|s| {
                s.keys
                    .iter()
                    .copied()
                    .filter(|k| self.get(k).is_none())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The radar's state in the community feature: the fetcher (tests point it
/// at local servers), the keys, access tokens held in memory, GDELT's pace.
#[derive(Default)]
pub struct State {
    fetcher: RwLock<Option<Fetcher>>,
    keys: RwLock<Option<Keys>>,
    /// Access tokens (Reddit, Twitch) and when they stop working.
    tokens: Mutex<HashMap<String, (String, Instant)>>,
    /// GDELT asks for one request every 5 seconds: the next allowed.
    gdelt_next: Mutex<Option<Instant>>,
    /// One pass at a time (the job and an owner's read).
    pub(crate) busy: tokio::sync::Mutex<()>,
    /// The overview as last built (the Brain Cam asks for it from every
    /// viewer): reused for [`OVERVIEW_TTL`], dropped by the owner's reads.
    overview: Mutex<Option<(Instant, Value)>>,
}

/// How long the overview is reused.
pub const OVERVIEW_TTL: Duration = Duration::from_secs(60);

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

    pub fn keys(&self) -> Keys {
        self.keys
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(Keys::from_env)
    }

    /// Tests: the keys to use instead of the environment's.
    #[doc(hidden)]
    pub fn set_keys(&self, k: Keys) {
        *self.keys.write().unwrap_or_else(|e| e.into_inner()) = Some(k);
        self.tokens
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub(crate) fn token(&self, source: &str) -> Option<String> {
        let t = self.tokens.lock().unwrap_or_else(|e| e.into_inner());
        t.get(source)
            .filter(|(_, until)| *until > Instant::now())
            .map(|(t, _)| t.clone())
    }

    pub(crate) fn set_token(&self, source: &str, token: String, secs: i64) {
        // A minute's margin, at most a day.
        let secs = (secs - 60).clamp(30, 86_400) as u64;
        self.tokens
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                source.to_string(),
                (token, Instant::now() + Duration::from_secs(secs)),
            );
    }

    pub(crate) fn forget_token(&self, source: &str) {
        self.tokens
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(source);
    }

    /// Whether GDELT may be asked now (and, if so, holds the next slot).
    pub(crate) fn gdelt_slot(&self, gap: Duration) -> bool {
        let mut n = self.gdelt_next.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if n.is_some_and(|t| t > now) {
            return false;
        }
        *n = Some(now + gap);
        true
    }

    /// GDELT said to slow down: wait `d`.
    pub(crate) fn gdelt_pause(&self, d: Duration) {
        *self.gdelt_next.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + d);
    }

    /// The overview if it was built within [`OVERVIEW_TTL`].
    pub(crate) fn overview(&self) -> Option<Value> {
        self.overview
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|(at, _)| at.elapsed() < OVERVIEW_TTL)
            .map(|(_, v)| v.clone())
    }

    pub(crate) fn set_overview(&self, v: Option<Value>) {
        *self.overview.lock().unwrap_or_else(|e| e.into_inner()) = v.map(|v| (Instant::now(), v));
    }

    /// Tests: GDELT may be asked again at once.
    #[doc(hidden)]
    pub fn gdelt_reset(&self) {
        *self.gdelt_next.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// The start of `now`'s UTC day.
pub fn day_start(now: DateTime<Utc>) -> DateTime<Utc> {
    super::narratives::day_start(now)
}

/// How often the radar's pass runs.
pub const EVERY: Duration = Duration::from_secs(60);

/// The brain's hook (`spawn_jobs`): the radar's pass every minute.
pub fn start(svc: &Service, c: &Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(70)).await;
        let mut tick = tokio::time::interval(EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            pass(&svc, &c).await;
        }
    });
}

/// One pass: the lists due, the followed tags' series due, new trends
/// linked, a phenomenon named, the order of events (hourly), which signals
/// lead (daily), old reads pruned (daily). Each part logs its own failure.
pub async fn pass(svc: &Service, c: &Community) {
    let _one = c.culture.busy.lock().await;
    let now = c.now();
    let cfg = match Cfg::load(svc).await {
        Ok(cfg) => cfg,
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "culture: settings unread");
            return;
        }
    };
    let warn = |what: &str, e: anyhow::Error| {
        tracing::warn!(error = %format!("{e:#}"), "culture: {what} failed");
    };
    if let Err(e) = read::list_pass(svc, c, &cfg, now).await {
        warn("reading the lists", e);
    }
    if let Err(e) = read::series_pass(svc, c, &cfg, now).await {
        warn("reading the series", e);
    }
    if let Err(e) = link::link_pass(svc, c, &cfg, now).await {
        warn("linking trends", e);
    }
    if let Err(e) = link::phenomena_pass(svc, c, &cfg, now).await {
        warn("naming phenomena", e);
    }
    if let Err(e) = leads::orders_pass(svc, &cfg, now, false).await {
        warn("the order of events", e);
    }
    if let Err(e) = leads::run_pass(svc, &cfg, now, false).await {
        warn("which signals lead", e);
    }
    if let Err(e) = read::prune_pass(svc, now).await {
        warn("pruning", e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_have_their_defaults_and_checks() {
        let cfg = Cfg::from_settings(&Settings::defaults());
        assert_eq!(cfg.cap("google_trends"), 48);
        assert_eq!(cfg.cap("youtube"), 48);
        assert_eq!(cfg.cap("nope"), 0);
        assert_eq!(cfg.caps.len(), sources::SOURCES.len());
        for s in sources::SOURCES {
            assert!(cfg.caps.contains_key(s.name), "{}", s.name);
        }
        assert_eq!(cfg.every_min, 60);
        assert_eq!(cfg.geo, "US");
        assert_eq!(cfg.daily_usd, 0.75);
        assert_eq!(cfg.links_per_day, 500);
        assert_eq!(cfg.new_tags_per_day, 15);
        assert_eq!(cfg.phenomena_per_day, 20);
        assert_eq!(cfg.tracked_tags, 20);
        assert_eq!(cfg.series_every_h, 6);
        assert_eq!(cfg.lead_days, 30);
        assert_eq!(cfg.lead_window_h, 72);
        assert_eq!(cfg.rise_participation, 20);
        for k in [
            "caps",
            "every_min",
            "geo",
            "daily_usd",
            "links_per_day",
            "new_tags_per_day",
            "phenomena_per_day",
            "tracked_tags",
            "series_every_h",
            "lead_days",
            "lead_window_h",
            "rise_participation",
        ] {
            assert!(
                crate::settings::key(&format!("community.culture.{k}")).is_some(),
                "{k}"
            );
        }
        let v =
            |k: &str, x: Value| crate::settings::validate(&format!("community.culture.{k}"), &x);
        assert!(v("caps", json!({"google_trends": 0, "twitch": 10})).is_ok());
        assert!(v("caps", json!({"tiktok": 10})).is_err());
        assert!(v("caps", json!({"google_trends": -1})).is_err());
        assert!(v("caps", json!({"google_trends": 10001})).is_err());
        assert!(v("caps", json!([1])).is_err());
        assert!(v("geo", json!("GB")).is_ok());
        assert!(v("geo", json!("gb")).is_err());
        assert!(v("geo", json!("US&x=1")).is_err());
        assert!(v("daily_usd", json!(1000)).is_err());
        assert!(v("every_min", json!(1)).is_err());
        assert!(v("lead_window_h", json!(0)).is_err());
    }

    #[test]
    fn keys_say_what_is_missing() {
        let mut k = Keys::default();
        assert_eq!(k.missing("youtube"), vec!["YOUTUBE_API_KEY"]);
        assert_eq!(
            k.missing("reddit"),
            vec!["REDDIT_CLIENT_ID", "REDDIT_CLIENT_SECRET"]
        );
        assert!(k.missing("google_trends").is_empty());
        k.values.insert("REDDIT_CLIENT_ID".into(), "x".into());
        assert_eq!(k.missing("reddit"), vec!["REDDIT_CLIENT_SECRET"]);
    }
}
