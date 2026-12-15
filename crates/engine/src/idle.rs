//! How the decision thread waits when there is nothing to do, and how it
//! keeps itself warm meanwhile (Phase 4, item 4.14).
//!
//! After work it spins briefly (a burst of updates often follows), then
//! parks until a producer unparks it. At the live event rate (tens of
//! updates a second) almost every decision starts on a parked, cold core:
//! its caches and branch predictors hold other work, and the CPU may have
//! clocked down. Warm-keeping runs [`Core::rehearse`], a read-only dry run
//! of the decision path, every `warm_every` while parked, so the next real
//! decision finds the code and the policy's data in cache. It cannot change
//! the core (`&self`), so decisions, the journal and replay are unaffected.

use std::thread;
use std::time::{Duration, Instant};

use crate::core::Core;
use crate::feed::VaultUpdate;

/// Spins after work before parking.
const SPINS: u32 = 2_000;
/// The longest park; bounds how late ticks can run.
const MAX_PARK: Duration = Duration::from_millis(5);

pub struct Idle {
    idle: u32,
    warm_every: Option<Duration>,
    last_warm: Instant,
    cursor: usize,
    last_update: Option<VaultUpdate>,
    /// Dry runs done.
    pub warm_runs: u64,
    /// Time spent in them, ns.
    pub warm_ns: u64,
}

impl Idle {
    /// `warm_every`: how often to rehearse while idle; `None` turns
    /// warm-keeping off.
    pub fn new(warm_every: Option<Duration>) -> Self {
        Idle {
            idle: 0,
            warm_every,
            last_warm: Instant::now(),
            cursor: 0,
            last_update: None,
            warm_runs: 0,
            warm_ns: 0,
        }
    }

    /// From `MB_ENGINE_WARM_US` (default 1000; 0 turns it off).
    pub fn from_env() -> Self {
        let us: u64 = std::env::var("MB_ENGINE_WARM_US")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1_000);
        Idle::new((us > 0).then(|| Duration::from_micros(us)))
    }

    pub fn warm_enabled(&self) -> bool {
        self.warm_every.is_some()
    }

    /// The thread did work; `update` is the feed update it handled, if any,
    /// which rehearsals compose again.
    pub fn worked(&mut self, update: Option<&VaultUpdate>) {
        self.idle = 0;
        self.last_warm = Instant::now();
        if let Some(u) = update {
            self.last_update = Some(*u);
        }
    }

    /// Nothing to do: spin, rehearse when due, or park.
    pub fn wait(&mut self, core: &Core) {
        self.idle = self.idle.saturating_add(1);
        if self.idle < SPINS {
            std::hint::spin_loop();
            return;
        }
        let Some(every) = self.warm_every else {
            thread::park_timeout(MAX_PARK);
            return;
        };
        if self.last_warm.elapsed() >= every {
            let t = Instant::now();
            let mut sum = core.rehearse(&mut self.cursor);
            if let Some(u) = &self.last_update
                && let Some(ev) = core.compose_feed(u)
            {
                sum += ev.available_at as f64;
            }
            std::hint::black_box(sum);
            self.warm_runs += 1;
            self.warm_ns += t.elapsed().as_nanos() as u64;
            self.last_warm = Instant::now();
        }
        thread::park_timeout(every.min(MAX_PARK));
    }
}
