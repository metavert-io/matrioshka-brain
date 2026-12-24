//! "Ask, share, reach" (idea 1 of 12-20; migration 9026): a holder asks
//! the Brain, shares the answer (`social::share`, `/s/<id>`), and once at
//! least N different people have opened that page, the brain confirms the
//! completion to pump.fun's bounties system ("Go") for the sharer's wallet,
//! so they can submit it on pump.fun with the same wallet. Fully automated.
//!
//! - `reach`: who opened a share. A visit counts only when the share page's
//!   own script reports it after the page showed (`POST
//!   /api/community/shares/{id}/seen`, JSON from this site), never the page
//!   fetch, so link-preview crawlers never count; known crawler and script
//!   User-Agents are dropped too. A person is a keyed hash of their address
//!   (IPv4, or an IPv6 /64) under a key derived from the edition's secret
//!   (never in the database; the address is never stored). The sharer's own
//!   visits never count (their session's wallet, and their address's hash
//!   when they shared). One address counts toward at most
//!   `community.go.address_shares_per_day` shares a UTC day; the beacon is
//!   limited per address and in all, and answers 204 whatever happened.
//! - `api`: pump.fun's integration API (`GET /bounties/{taskId}`,
//!   `POST /verifications`) through the allow-listed fetcher, with the key
//!   (`PUMP_GO_API_KEY`, from the environment only, sent only to
//!   [`api::HOST`]) and the integration's Origin (`community.go.origin`).
//! - `job`: every minute, shares that reached a live bounty's count become
//!   confirmations for their wallet (one per wallet and bounty; the wallet
//!   must hold or stake enough, and not be one of the site's own), sent with
//!   the idempotency key `share:<shareId>:<taskId>`, every try recorded,
//!   429 and 5xx tried again later with backoff, within
//!   `community.go.per_minute` and `community.go.calls_per_day`. A share
//!   taken down before its confirmation was sent cancels it (a trigger in
//!   migration 9026).
//! - `http`: the beacon, the live bounties (`GET /api/community/go`), the
//!   sharer's progress (`GET /api/community/go/mine`) and the owner's routes
//!   behind `mb go …`.
//!
//! Nothing is sent to pump.fun without the key and a bounty the owner added
//! that pump.fun confirmed exists; without the key, holders see nothing of
//! it and nothing is counted toward a bounty.

pub mod api;
pub mod http;
pub mod job;
pub mod reach;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use mb_store::community_go::Bounty;

use super::fetch::Fetcher;
use super::{Community, Params, relay};
use crate::Service;
use crate::settings::Settings;

/// The settings `community.go.*`.
#[derive(Clone, Debug, PartialEq)]
pub struct Cfg {
    pub on: bool,
    pub origin: String,
    pub address_shares_per_day: i32,
    pub per_minute: usize,
    pub calls_per_day: i64,
    pub keep_days: i64,
    /// `community.min_hold_to_watch`: held + staked a sharer needs (unless
    /// the bounty names a stake).
    pub min_hold: f64,
}

impl Cfg {
    pub fn from_settings(st: &Settings) -> Cfg {
        Cfg {
            on: st.get("community.go.on").as_bool() != Some(false),
            origin: st
                .get("community.go.origin")
                .as_str()
                .map(|s| s.trim_end_matches('/').to_string())
                .filter(|s| s != MIGRATED_ORIGIN || ours(s))
                .unwrap_or_else(default_origin),
            address_shares_per_day: st.i64("community.go.address_shares_per_day").clamp(1, 100)
                as i32,
            per_minute: st.i64("community.go.per_minute").clamp(1, 120) as usize,
            calls_per_day: st.i64("community.go.calls_per_day").max(0),
            keep_days: st.i64("community.go.keep_days").clamp(7, 365),
            min_hold: {
                let m = st.f64("community.min_hold_to_watch");
                if m.is_finite() { m.max(0.0) } else { 0.0 }
            },
        }
    }

    pub async fn load(svc: &Service) -> anyhow::Result<Cfg> {
        Ok(Cfg::from_settings(
            &crate::settings::load(&svc.store.pg).await?,
        ))
    }
}

/// What migration 9026 stored in every database: the live site's address
/// when it was written. It means that site's; any other's is its own.
const MIGRATED_ORIGIN: &str = "https://pump-matrioshka.metavert.io";

fn ours(origin: &str) -> bool {
    super::site::current().is_none_or(|s| s.origin_allowed(origin))
}

/// The integration's allowed origin, unless the owner sets another
/// (`community.go.origin`): this site's own (`site.rs`).
pub fn default_origin() -> String {
    super::site::current().map_or_else(|| "https://localhost".into(), |s| s.origin())
}

/// Whether `s` is an https origin: a host (and port), no path, query,
/// fragment or credentials (a trailing slash is dropped).
pub fn origin_ok(s: &str) -> bool {
    let s = s.trim().trim_end_matches('/');
    if s.len() > 200 || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    match reqwest::Url::parse(s) {
        Ok(u) => {
            u.scheme() == "https"
                && u.host_str().is_some_and(|h| !h.is_empty())
                && u.username().is_empty()
                && u.password().is_none()
                && u.path() == "/"
                && u.query().is_none()
                && u.fragment().is_none()
                && s.matches('/').count() == 2
        }
        Err(_) => false,
    }
}

/// Whether `s` is a bounty's task id (a UUID): its lowercase form.
pub fn task_id(s: &str) -> Option<String> {
    let s = s.trim().to_ascii_lowercase();
    let b = s.as_bytes();
    let ok = b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_hexdigit(),
        });
    ok.then_some(s)
}

/// The hosts a bounty's link may point at.
pub const LINK_HOSTS: &[&str] = &["pump.fun", "*.pump.fun"];

/// A bounty link's longest length, as kept (the column's CHECK).
pub const LINK_MAX: usize = 300;

/// Whether `s` is a link to pump.fun (https, `pump.fun` or a name under
/// it, at most [`LINK_MAX`] characters as kept, i.e. once percent-encoded):
/// its cleaned form.
pub fn bounty_link(s: &str) -> Option<String> {
    let s = s.trim();
    if s.len() > LINK_MAX || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let u = reqwest::Url::parse(s).ok()?;
    let host = u.host_str()?.to_ascii_lowercase();
    let hosts: Vec<String> = LINK_HOSTS.iter().map(|h| h.to_string()).collect();
    let kept = u.to_string();
    (u.scheme() == "https"
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none()
        && super::fetch::host_allowed(&host, &hosts)
        && kept.len() <= LINK_MAX)
        .then_some(kept)
}

/// Where holders are sent to see a bounty when its own page isn't known:
/// pump.fun's bounties site.
pub const GO_SITE: &str = "https://go.pump.fun";

/// A bounty's link for holders: its own page (the owner's link, or one
/// pump.fun's answer gave), else pump.fun's bounties site.
pub fn link_of(b: &Bounty) -> String {
    b.link
        .as_deref()
        .and_then(bounty_link)
        .unwrap_or_else(|| GO_SITE.to_string())
}

/// Whether a bounty counts and confirms now: live, pump.fun confirmed it
/// exists, not past its end.
pub fn live(b: &Bounty, now: DateTime<Utc>) -> bool {
    b.state == "live" && b.check_state == "found" && b.ends_at.is_none_or(|e| now < e)
}

/// The key's longest accepted length.
const KEY_MAX: usize = 512;

/// `PUMP_GO_API_KEY` as accepted: printable ASCII without spaces.
fn key_from(v: Option<String>) -> Option<String> {
    v.map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty() && k.len() <= KEY_MAX && k.bytes().all(|b| b.is_ascii_graphic()))
}

/// Beacons one address may send in [`BEACON_WINDOW`].
pub const BEACONS_PER_ADDRESS: usize = 20;
pub const BEACON_WINDOW: Duration = Duration::from_secs(600);
/// Beacons a minute in all.
pub const BEACONS_PER_MIN: u32 = 1_200;

/// The feature's state in the community: the fetcher (tests point it at a
/// local fake), the key, and the in-memory limits.
pub struct State {
    fetcher: RwLock<Option<Fetcher>>,
    key: RwLock<Option<String>>,
    /// Calls to pump.fun in the last minute.
    calls: Mutex<VecDeque<Instant>>,
    /// No calls until then (after a 429).
    cool_until: Mutex<Option<Instant>>,
    /// Beacons per address, and in all this minute.
    beacons: Mutex<relay::Visitors>,
    beacons_all: Mutex<(Option<Instant>, u32)>,
    keys: std::collections::hash_map::RandomState,
    /// One job run at a time.
    pub(crate) running: tokio::sync::Mutex<()>,
}

impl Default for State {
    fn default() -> Self {
        State {
            fetcher: RwLock::new(None),
            key: RwLock::new(key_from(std::env::var("PUMP_GO_API_KEY").ok())),
            calls: Mutex::default(),
            cool_until: Mutex::default(),
            beacons: Mutex::default(),
            beacons_all: Mutex::new((None, 0)),
            keys: std::collections::hash_map::RandomState::new(),
            running: tokio::sync::Mutex::new(()),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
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

    /// The key, when there is one. Never logged or shown.
    pub(crate) fn key(&self) -> Option<String> {
        self.key.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn has_key(&self) -> bool {
        self.key.read().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// Tests: the key to send (or none).
    #[doc(hidden)]
    pub fn set_key(&self, k: Option<&str>) {
        *self.key.write().unwrap_or_else(|e| e.into_inner()) = key_from(k.map(String::from));
    }

    /// Takes one of the minute's calls: false when `per_minute` were made in
    /// the last minute, or pump.fun asked us to wait.
    pub(crate) fn take_call(&self, per_minute: usize, now: Instant) -> bool {
        if lock(&self.cool_until).is_some_and(|t| now < t) {
            return false;
        }
        let mut q = lock(&self.calls);
        while q
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= Duration::from_secs(60))
        {
            q.pop_front();
        }
        if q.len() >= per_minute {
            return false;
        }
        q.push_back(now);
        true
    }

    /// No calls for `d` (pump.fun answered 429).
    pub(crate) fn cool_down(&self, d: Duration) {
        *lock(&self.cool_until) = Some(Instant::now() + d);
    }

    /// Tests: forget the minute's calls and any wait.
    #[doc(hidden)]
    pub fn reset_limits(&self) {
        lock(&self.calls).clear();
        *lock(&self.cool_until) = None;
        *lock(&self.beacons) = relay::Visitors::default();
        *lock(&self.beacons_all) = (None, 0);
    }

    /// Counts a beacon from `address`: false when the address sent
    /// [`BEACONS_PER_ADDRESS`] in [`BEACON_WINDOW`], or all sent
    /// [`BEACONS_PER_MIN`] this minute. The address's own limit comes first:
    /// a beacon it refuses never counts toward the minute's in all (else a
    /// couple of addresses could use it up for everyone), and one the
    /// minute's refuses is given back to the address.
    pub(crate) fn allow_beacon(&self, address: &str, now: Instant) -> bool {
        use std::hash::BuildHasher as _;
        let k = self.keys.hash_one(address);
        let mut per = lock(&self.beacons);
        if per
            .allow(k, now, BEACON_WINDOW, BEACONS_PER_ADDRESS)
            .is_err()
        {
            return false;
        }
        let mut all = lock(&self.beacons_all);
        if all
            .0
            .is_none_or(|s| now.saturating_duration_since(s) >= Duration::from_secs(60))
        {
            *all = (Some(now), 0);
        }
        if all.1 >= BEACONS_PER_MIN {
            per.give_back(k, now);
            return false;
        }
        all.1 += 1;
        true
    }
}

/// Why a wallet can't be confirmed for a bounty now.
#[derive(Clone, Debug, PartialEq)]
pub enum NotYet {
    /// One of the site's own wallets, or not a wallet at all.
    Excluded,
    /// Holds and stakes less than the minimum.
    Hold(f64),
    /// Stakes less than the bounty's minimum stake.
    Stake(f64),
    /// The chain couldn't be read just now.
    Unread,
}

impl NotYet {
    /// The `why` stored with a waiting confirmation.
    pub fn code(&self) -> String {
        match self {
            NotYet::Excluded => "excluded".into(),
            NotYet::Hold(n) => format!("hold:{n}"),
            NotYet::Stake(n) => format!("stake:{n}"),
            NotYet::Unread => "unread".into(),
        }
    }
}

/// What a sharer's wallet must have for `b`: `("stake", n)` when the bounty
/// names a stake, else `("hold_or_stake", min_hold_to_watch)`.
pub fn needs(b: &Bounty, cfg: &Cfg) -> (&'static str, f64) {
    match b.min_stake {
        Some(n) => ("stake", n),
        None => ("hold_or_stake", cfg.min_hold),
    }
}

/// Whether `wallet` may be confirmed for `b` now (read from the chain,
/// reused for the wallet cache's time).
pub async fn eligible(
    c: &Community,
    st: &Settings,
    cfg: &Cfg,
    b: &Bounty,
    wallet: &str,
) -> Result<(), NotYet> {
    if !super::is_address(wallet) || c.exclusion(wallet).is_some() {
        return Err(NotYet::Excluded);
    }
    let v = match c.wallet_view(wallet, &Params::from_settings(st)).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "go: reading a sharer's wallet failed");
            return Err(NotYet::Unread);
        }
    };
    let ok = |have: f64, n: f64, some: bool| {
        !c.has_token() || super::access::enough(Some(have), n, some).ok()
    };
    match needs(b, cfg) {
        ("stake", n) if !ok(v.staked, n, n > 0.0) => Err(NotYet::Stake(n)),
        ("hold_or_stake", n) if !ok(v.holding + v.staked, n, true) => Err(NotYet::Hold(n)),
        _ => Ok(()),
    }
}

/// How often the job runs.
pub const EVERY: Duration = Duration::from_secs(60);

/// The brain's hook (`spawn_jobs`): the confirmation job, every minute.
pub fn start(svc: &Service, c: &Arc<Community>) {
    if c.go.has_key() {
        tracing::info!("go: pump.fun's bounties key is set");
    }
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(50)).await;
        let mut tick = tokio::time::interval(EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(e) = job::run(&svc, &c).await {
                tracing::warn!(error = %format!("{e:#}"), "go: the job failed");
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
        assert!(cfg.on);
        assert_eq!(cfg.origin, default_origin());
        assert_eq!(cfg.address_shares_per_day, 5);
        assert_eq!(cfg.per_minute, 100);
        assert_eq!(cfg.calls_per_day, 1000);
        assert_eq!(cfg.keep_days, 60);
        let v = |k: &str, x: serde_json::Value| {
            crate::settings::validate(&format!("community.go.{k}"), &x)
        };
        assert!(
            v("per_minute", json!(121)).is_err(),
            "pump.fun allows 120 a minute"
        );
        assert!(v("per_minute", json!(120)).is_ok());
        assert!(v("origin", json!("http://pump-matrioshka.metavert.io")).is_err());
        assert!(v("origin", json!("https://pump-matrioshka.metavert.io/path")).is_err());
        assert!(v("origin", json!("https://x.example:8443")).is_ok());
        assert!(v("address_shares_per_day", json!(0)).is_err());
        assert!(v("on", json!("yes")).is_err());
    }

    #[test]
    fn task_ids_links_and_origins_are_checked() {
        assert_eq!(
            task_id(" 3F2504E0-4F89-11D3-9A0C-0305E82C3301 ").as_deref(),
            Some("3f2504e0-4f89-11d3-9a0c-0305e82c3301")
        );
        assert!(task_id("3f2504e0-4f89-11d3-9a0c-0305e82c330").is_none());
        assert!(task_id("3f2504e0/4f89-11d3-9a0c-0305e82c3301").is_none());
        assert!(task_id("../../etc/passwd-0000-0000-000000000000").is_none());
        assert_eq!(
            bounty_link("https://go.pump.fun/bounty/abc").as_deref(),
            Some("https://go.pump.fun/bounty/abc")
        );
        assert!(bounty_link("https://pump.fun/x").is_some());
        assert!(bounty_link("http://pump.fun/x").is_none());
        assert!(bounty_link("https://pump.fun.evil.example/x").is_none());
        assert!(bounty_link("https://evilpump.fun/x").is_none());
        assert!(bounty_link("javascript:alert(1)").is_none());
        assert!(bounty_link("https://user@pump.fun/").is_none());
        assert!(origin_ok("https://pump-matrioshka.metavert.io"));
        // A trailing slash is dropped (the header is sent without it).
        assert!(origin_ok("https://pump-matrioshka.metavert.io/"));
        assert!(!origin_ok("https://pump-matrioshka.metavert.io/x"));
        assert!(!origin_ok("https://pump-matrioshka.metavert.io?x=1"));
        assert!(!origin_ok("https://a b"));
    }

    #[test]
    fn keys_are_printable_and_never_spaces() {
        assert_eq!(key_from(Some(" abc123 ".into())).as_deref(), Some("abc123"));
        assert!(key_from(Some("".into())).is_none());
        assert!(key_from(Some("a b".into())).is_none());
        assert!(key_from(Some("a\nb".into())).is_none());
        assert!(key_from(Some("k".repeat(513))).is_none());
        assert!(key_from(None).is_none());
    }

    #[test]
    fn calls_keep_to_the_minute_and_a_429_waits() {
        let st = State::default();
        let t = Instant::now();
        for _ in 0..3 {
            assert!(st.take_call(3, t));
        }
        assert!(!st.take_call(3, t + Duration::from_secs(30)));
        assert!(st.take_call(3, t + Duration::from_secs(61)));
        st.cool_down(Duration::from_secs(60));
        assert!(!st.take_call(100, Instant::now()));
        st.reset_limits();
        assert!(st.take_call(100, Instant::now()));
    }

    #[test]
    fn beacons_are_limited_per_address() {
        let st = State::default();
        let t = Instant::now();
        for _ in 0..BEACONS_PER_ADDRESS {
            assert!(st.allow_beacon("198.51.100.7", t));
        }
        assert!(!st.allow_beacon("198.51.100.7", t));
        assert!(st.allow_beacon("198.51.100.8", t));
        assert!(st.allow_beacon("198.51.100.7", t + BEACON_WINDOW));
    }

    #[test]
    fn an_address_over_its_limit_never_uses_up_everyones() {
        let st = State::default();
        let t = Instant::now();
        // One address sending all minute long: only its own allowance counts
        // toward the minute's in all.
        let one = (0..2 * BEACONS_PER_MIN)
            .filter(|_| st.allow_beacon("198.51.100.7", t))
            .count();
        assert_eq!(one, BEACONS_PER_ADDRESS);
        let addr = |i: u32| format!("10.{}.{}.{}", i / 65_536, (i / 256) % 256, i % 256);
        let others = (0..BEACONS_PER_MIN)
            .filter(|i| st.allow_beacon(&addr(*i), t))
            .count();
        assert_eq!(others, BEACONS_PER_MIN as usize - BEACONS_PER_ADDRESS);
        // The minute's are used up: a new address is refused, and the
        // refusal doesn't use its own allowance either.
        for _ in 0..5 {
            assert!(!st.allow_beacon("203.0.113.9", t));
        }
        let next = t + Duration::from_secs(60);
        let z = (0..2 * BEACONS_PER_ADDRESS)
            .filter(|_| st.allow_beacon("203.0.113.9", next))
            .count();
        assert_eq!(z, BEACONS_PER_ADDRESS);
    }

    #[test]
    fn a_link_is_measured_as_it_is_kept() {
        // Under 300 characters as typed, far over once percent-encoded.
        let typed = format!("https://go.pump.fun/b/{}", "é".repeat(130));
        assert!(typed.len() <= 300);
        assert!(bounty_link(&typed).is_none());
        let braces = format!("https://go.pump.fun/b/{}", "{".repeat(100));
        assert!(braces.len() <= 300);
        assert!(bounty_link(&braces).is_none());
        // At the limit once encoded: kept.
        let fits = format!("https://go.pump.fun/b/{}", "%7B".repeat(92));
        assert_eq!(bounty_link(&fits).map(|l| l.len()), Some(298));
        for l in [typed, braces, fits] {
            assert!(bounty_link(&l).is_none_or(|k| k.len() <= 300), "{l}");
        }
    }

    fn bounty() -> Bounty {
        let t = Utc::now();
        Bounty {
            task_id: "3f2504e0-4f89-11d3-9a0c-0305e82c3301".into(),
            visitors: 10,
            min_stake: None,
            since: t,
            link: None,
            state: "live".into(),
            added_at: t,
            updated_at: t,
            check_state: "found".into(),
            checked_at: Some(t),
            check_status: Some(200),
            title: None,
            ends_at: None,
            details: None,
        }
    }

    #[test]
    fn a_bounty_is_live_only_when_found_live_and_not_ended() {
        let now = Utc::now();
        let b = bounty();
        assert!(live(&b, now));
        assert!(!live(
            &Bounty {
                state: "paused".into(),
                ..b.clone()
            },
            now
        ));
        assert!(!live(
            &Bounty {
                check_state: "unchecked".into(),
                ..b.clone()
            },
            now
        ));
        assert!(!live(
            &Bounty {
                ends_at: Some(now),
                ..b.clone()
            },
            now
        ));
        assert!(live(
            &Bounty {
                ends_at: Some(now + chrono::Duration::hours(1)),
                ..b.clone()
            },
            now
        ));
        let cfg = Cfg::from_settings(&Settings::defaults());
        assert_eq!(needs(&b, &cfg), ("hold_or_stake", cfg.min_hold));
        assert_eq!(
            needs(
                &Bounty {
                    min_stake: Some(5.0),
                    ..b.clone()
                },
                &cfg
            ),
            ("stake", 5.0)
        );
        assert_eq!(link_of(&b), GO_SITE);
        assert_eq!(
            link_of(&Bounty {
                link: Some("https://go.pump.fun/b/1".into()),
                ..b
            }),
            "https://go.pump.fun/b/1"
        );
    }
}
