//! The verdict seconds after graduation, the developers' feed and the
//! Jupiter links (migration 9014, settings `community.fast.*` and
//! `community.swap.*`).
//!
//! - `socket`: pump.fun's migrations over Solana's WebSocket
//!   (`logsSubscribe`, mentions of the migration account) on the brain's
//!   Helius key, instead of polling every 15 seconds. Its bytes and
//!   connections count against the chain watch's daily credits. Polling
//!   (`graduations::poll`) takes over by itself whenever the socket is down,
//!   and runs every `community.fast.safety_poll_s` anyway to catch anything
//!   the socket missed.
//! - `verdict`: on each graduation, the brain's first checks read in
//!   parallel (authorities and sale blockers from the mint read at
//!   graduation; holders and split supply; the pool's SOL and trades so far
//!   for "filled by few"; the creator's record; the first minute's buyers on
//!   the bonding curve, `coin_origins`' cheap part, waited for at most
//!   `community.fast.wait_ms`), stored with the time each stage took and
//!   published to the Brain Cam and the feed. Facts only: the brain's own
//!   rules on chain facts, never advice.
//! - `creators`: who created each graduate (PumpSwap's event names them),
//!   stored as they arrive and filled in for older ones from their stored
//!   transactions, and a creator's record in plain words.
//! - `events` and `stream`: the developers' feed `GET /api/v1/feed`
//!   (Server-Sent Events, developer or partner keys): graduations, verdicts,
//!   drains, alerts (and narrative tags once the surfaces adds them), each with its
//!   latency stamps; resume by the last event id; a cap per key.
//! - `speed`: how long each stage took today (p50 and p95), on the Brain
//!   Cam's status.
//! - `swap` and `http`: the "Open on Jupiter" links' settings
//!   (`GET /api/community/swap`): a plain link, no referral fee unless the
//!   owner sets one.
//!
//! Hooks: `live::start` starts it; `graduations` asks [`known`] before
//! reading a migration and calls [`graduated`] after storing one; the Brain
//! Cam's feed and coin cards add [`speed::mind`], [`verdict::with_verdicts`]
//! and [`verdict::card_extras`].

pub mod conns;
pub mod creators;
pub mod events;
pub mod http;
pub mod socket;
pub mod socket_guard;
pub mod speed;
pub mod stream;
pub mod swap;
pub mod verdict;

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use mb_perceive::solana::meter::UsageMeter;

use super::Community;
use super::live::{CreatePool, Reader};
use crate::Service;
use crate::settings::{self, Settings};

/// How a graduation reached the brain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    /// The WebSocket's notification.
    Socket,
    /// A poll of the migration account's signatures.
    Poll,
}

impl Via {
    pub fn name(self) -> &'static str {
        match self {
            Via::Socket => "socket",
            Via::Poll => "poll",
        }
    }
}

/// When and how the brain heard of a graduation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrival {
    pub received_at: DateTime<Utc>,
    pub via: Via,
}

impl Arrival {
    pub fn poll(at: DateTime<Utc>) -> Arrival {
        Arrival {
            received_at: at,
            via: Via::Poll,
        }
    }

    pub fn socket(at: DateTime<Utc>) -> Arrival {
        Arrival {
            received_at: at,
            via: Via::Socket,
        }
    }
}

/// The settings, as read (`community.fast.*`).
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub socket: bool,
    pub safety_poll_s: u64,
    pub verdict: bool,
    pub verdicts_per_day: i64,
    pub wait_ms: u64,
    pub origin_pages: usize,
    pub first_tx: usize,
    pub backlog: i64,
}

impl Config {
    pub fn from_settings(st: &Settings) -> Config {
        let n = |k: &str| st.i64(k).max(0);
        Config {
            socket: st.get("community.fast.socket").as_bool().unwrap_or(true),
            safety_poll_s: n("community.fast.safety_poll_s").max(30) as u64,
            verdict: st.get("community.fast.verdict").as_bool().unwrap_or(true),
            verdicts_per_day: n("community.fast.verdicts_per_day"),
            wait_ms: n("community.fast.wait_ms") as u64,
            origin_pages: n("community.fast.origin_pages") as usize,
            first_tx: n("community.fast.first_tx") as usize,
            backlog: n("community.fast.backlog"),
        }
    }

    /// The settings now (the defaults when they can't be read).
    pub async fn load(pg: &sqlx::PgPool) -> Config {
        match settings::load(pg).await {
            Ok(st) => Config::from_settings(&st),
            Err(e) => {
                tracing::warn!(error = %e, "fast: reading the settings failed; using the defaults");
                Config::from_settings(&Settings::defaults())
            }
        }
    }
}

/// Whether `s` is a transaction signature (64 bytes in base58).
pub fn is_signature(s: &str) -> bool {
    s.len() <= 90 && bs58::decode(s).into_vec().is_ok_and(|b| b.len() == 64)
}

/// Signatures the socket has dealt with, remembered at most.
const HANDLED_MAX: usize = 10_000;

/// The feature's state in the community (one per process).
pub struct State {
    on: AtomicBool,
    me: OnceLock<Weak<Community>>,
    /// The WebSocket's health (what the poll's fallback and the Brain Cam read).
    pub socket: Arc<socket::Status>,
    handled: Mutex<(HashSet<String>, VecDeque<String>)>,
    /// New events, to every open feed.
    pub hub: events::Hub,
    safety_poll_s: AtomicU64,
    inflight: AtomicUsize,
    idle: tokio::sync::Notify,
}

impl Default for State {
    fn default() -> State {
        State {
            on: AtomicBool::new(false),
            me: OnceLock::new(),
            socket: Arc::default(),
            handled: Mutex::default(),
            hub: events::Hub::default(),
            safety_poll_s: AtomicU64::new(300),
            inflight: AtomicUsize::new(0),
            idle: tokio::sync::Notify::new(),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl State {
    /// Whether verdicts, creators and graduation events run in this process
    /// (the live watch turns it on; tests with [`enable`]).
    pub fn on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    fn community(&self) -> Option<Arc<Community>> {
        self.me.get().and_then(Weak::upgrade)
    }

    /// Whether the socket dealt with this signature already.
    pub fn handled(&self, sig: &str) -> bool {
        lock(&self.handled).0.contains(sig)
    }

    /// Remembers that the socket dealt with a signature.
    pub fn mark(&self, sig: &str) {
        let mut g = lock(&self.handled);
        if g.0.insert(sig.to_string()) {
            g.1.push_back(sig.to_string());
        }
        while g.1.len() > HANDLED_MAX {
            if let Some(old) = g.1.pop_front() {
                g.0.remove(&old);
            }
        }
    }

    /// Whether the graduations' poll should run now: always while the
    /// socket isn't live, else once every `community.fast.safety_poll_s`
    /// since `last`.
    pub fn poll_due(&self, last: Option<Instant>) -> bool {
        if !self.on() || !self.socket.live() {
            return true;
        }
        let every = Duration::from_secs(self.safety_poll_s.load(Ordering::Relaxed));
        last.is_none_or(|t| t.elapsed() >= every)
    }

    pub fn set_safety_poll(&self, s: u64) {
        self.safety_poll_s.store(s.max(30), Ordering::Relaxed);
    }

    /// Verdicts being made now.
    pub fn running(&self) -> usize {
        self.inflight.load(Ordering::SeqCst)
    }

    /// Waits until no verdict is being made (tests; at most `max`).
    pub async fn settled(&self, max: Duration) -> bool {
        let deadline = tokio::time::Instant::now() + max;
        loop {
            let wait = self.idle.notified();
            if self.running() == 0 {
                return true;
            }
            if tokio::time::timeout_at(deadline, wait).await.is_err() {
                return self.running() == 0;
            }
        }
    }
}

/// One verdict under way; done when dropped.
struct Busy<'a>(&'a State);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        if self.0.inflight.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.0.idle.notify_waiters();
        }
    }
}

/// Turns the feature on for a community (the live watch's start; tests).
pub fn enable(c: &Arc<Community>) {
    let _ = c.fast.me.set(Arc::downgrade(c));
    c.fast.on.store(true, Ordering::Relaxed);
}

/// The live watch's hook: turns the feature on, follows the moves and
/// alerts for the feed, fills in older graduates' creators, and follows
/// the migrations over the WebSocket when a URL is given.
pub fn start(
    svc: &Service,
    c: &Arc<Community>,
    r: &Reader,
    ws_url: Option<String>,
    meter: Option<Arc<UsageMeter>>,
) {
    enable(c);
    events::start(svc, c);
    match ws_url {
        Some(url) => socket::start(svc, c, r, url, meter),
        None => tracing::info!("fast: no WebSocket URL; graduations are polled"),
    }
}

/// Whether a migration's signature needs no reading: the socket dealt with
/// it, or its graduation is stored already (only while the feature is on).
pub async fn known(svc: &Service, c: &Community, sig: &str) -> bool {
    if !c.fast.on() {
        return false;
    }
    if c.fast.handled(sig) {
        return true;
    }
    mb_store::community_fast::signature_stored(&svc.store.pg, sig)
        .await
        .unwrap_or(false)
}

/// `graduations`' hook after a graduation is stored: its creator, its feed
/// event, and its verdict (made in its own task).
pub async fn graduated(
    svc: &Service,
    c: &Community,
    r: &Reader,
    cp: &CreatePool,
    slot: Option<i64>,
    chain_at: DateTime<Utc>,
    arrival: Arrival,
) {
    if !c.fast.on() {
        return;
    }
    let stored_at = c.now();
    // The creator was recorded just before (`facts::creators::at_graduation`).
    let stamps = verdict::Stamps {
        via: arrival.via,
        slot,
        chain_at,
        received_at: arrival.received_at,
        stored_at,
    };
    events::graduation(svc, c, &cp.pool, &stamps).await;
    let Some(me) = c.fast.community() else {
        return;
    };
    let (svc, r, pool) = (svc.clone(), r.clone(), cp.pool.clone());
    me.fast.inflight.fetch_add(1, Ordering::SeqCst);
    tokio::spawn(async move {
        let _busy = Busy(&me.fast);
        if let Err(e) = verdict::run(&svc, &me, &r, &pool, stamps).await {
            tracing::warn!(pool = %pool, error = %format!("{e:#}"), "fast: the verdict failed");
        }
    });
}
