//! System 1 engine state. Phase 1 keeps the latest market state per
//! instrument and measures the pipeline; Phase 3 adds features, models, risk
//! and execution on this same loop.
//!
//! Nothing here does I/O or waits on anything: [`Engine::apply`] is the
//! decision-thread hot path.

pub mod amm;
pub mod batch;
pub mod core;
pub mod execmodel;
pub mod feed;
pub mod idle;
pub mod labels;
pub mod report;
pub mod router;
pub mod search;
pub mod sim;
pub mod stats;
#[doc(hidden)]
pub mod testkit;
pub mod tournament;
pub mod venue;

use hdrhistogram::Histogram;
use mb_contracts::{Body, EngineStats, Event, InstrumentDef, Percentiles, ToEngine};
use mb_types::{Ts, now_us};

/// Latest known state of one instrument.
#[derive(Clone, Debug, Default)]
pub struct Instrument {
    pub def: Option<InstrumentDef>,
    pub price_quote: Option<f64>,
    pub price_usd: Option<f64>,
    /// Event time of the observation `price_usd` came from.
    pub price_at: Ts,
    pub base_raw: u64,
    pub quote_raw: u64,
    pub slot: u64,
    pub last_live_at: Ts,
    pub last_any_at: Ts,
    pub trades: u64,
    /// Set by a feed gap or dropped events; cleared by the next live update.
    pub stale: bool,
}

pub struct Engine {
    pub instruments: Vec<Instrument>,
    started: Ts,
    events: u64,
    by_kind: [u64; 12],
    dropped_reported: u64,
    latency_us: Histogram<u64>,
    latency_stream_us: Histogram<u64>,
    apply_ns: Histogram<u64>,
    pub queue_high_water: u32,
}

const KINDS: [&str; 12] = [
    "trade",
    "bar",
    "pool_stats",
    "pool_reserves",
    "token_info",
    "holders",
    "price_ref",
    "network",
    "gap",
    "instrument",
    "regime",
    "quote",
];

fn kind_index(b: &Body) -> usize {
    match b {
        Body::Trade(_) => 0,
        Body::Bar(_) => 1,
        Body::PoolStats(_) => 2,
        Body::PoolReserves(_) => 3,
        Body::TokenInfo(_) => 4,
        Body::Holders(_) => 5,
        Body::PriceRef(_) => 6,
        Body::Network(_) => 7,
        Body::Gap(_) => 8,
        Body::Instrument(_) => 9,
        Body::Regime(_) => 10,
        Body::Quote(_) => 11,
    }
}

/// An instrument counts as live if it had on-chain or stream data this recently.
pub const LIVE_WINDOW_US: i64 = 60_000_000;

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    pub fn new() -> Self {
        Engine {
            instruments: Vec::with_capacity(1024),
            started: now_us(),
            events: 0,
            by_kind: [0; 12],
            dropped_reported: 0,
            latency_us: Histogram::new_with_bounds(1, 60_000_000, 3).unwrap(),
            latency_stream_us: Histogram::new_with_bounds(1, 60_000_000, 3).unwrap(),
            apply_ns: Histogram::new_with_bounds(1, 10_000_000, 3).unwrap(),
            queue_high_water: 0,
        }
    }

    fn slot(&mut self, id: u32) -> &mut Instrument {
        let i = id as usize;
        if i >= self.instruments.len() {
            self.instruments.resize_with(i + 1, Instrument::default);
        }
        &mut self.instruments[i]
    }

    /// Applies one message. `now` is the engine's clock at receipt.
    pub fn apply(&mut self, msg: &ToEngine, now: Ts) {
        match msg {
            ToEngine::Instrument(def) => {
                let d = def.clone();
                self.slot(def.id.0).def = Some(d);
            }
            ToEngine::Event(ev) => self.apply_event(ev, now),
            ToEngine::Dropped { count, .. } => {
                self.dropped_reported += count;
                self.mark_all_stale();
            }
            // Policies, commands and pool parameters are the core's.
            ToEngine::Hello { .. }
            | ToEngine::Heartbeat { .. }
            | ToEngine::Policy { .. }
            | ToEngine::PolicyCmd { .. }
            | ToEngine::Kill { .. }
            | ToEngine::Feed(_)
            | ToEngine::PoolParams(_)
            | ToEngine::Currency(_) => {}
        }
    }

    fn apply_event(&mut self, ev: &Event, now: Ts) {
        self.events += 1;
        self.by_kind[kind_index(&ev.body)] += 1;
        let lat = (now - ev.available_at).max(1) as u64;
        let _ = self.latency_us.record(lat.min(60_000_000));
        let live = ev.source.is_stream();
        if live {
            let _ = self.latency_stream_us.record(lat.min(60_000_000));
        }
        if let Body::Gap(_) = ev.body {
            self.mark_all_stale();
            return;
        }
        let Some(id) = ev.instrument else { return };
        let inst = self.slot(id.0);
        inst.last_any_at = now;
        if live {
            inst.last_live_at = now;
            inst.stale = false;
        }
        match &ev.body {
            Body::PoolReserves(r) => {
                if r.slot >= inst.slot {
                    inst.slot = r.slot;
                    inst.base_raw = r.base_raw;
                    inst.quote_raw = r.quote_raw;
                    inst.price_quote = r.price_quote;
                }
            }
            // History (backfill) arrives late: an older observation never
            // replaces a newer price.
            Body::Trade(t) => {
                inst.trades += 1;
                if t.price_usd.is_some() && ev.event_time >= inst.price_at {
                    inst.price_usd = t.price_usd;
                    inst.price_at = ev.event_time;
                }
            }
            Body::PoolStats(s) if s.price_usd.is_some() && ev.event_time >= inst.price_at => {
                inst.price_usd = s.price_usd;
                inst.price_at = ev.event_time;
            }
            _ => {}
        }
    }

    fn mark_all_stale(&mut self) {
        for i in &mut self.instruments {
            i.stale = true;
        }
    }

    pub fn record_apply_ns(&mut self, ns: u64) {
        let _ = self.apply_ns.record(ns.clamp(1, 10_000_000));
    }

    pub fn stats(&self, now: Ts) -> EngineStats {
        let pct = |h: &Histogram<u64>| Percentiles {
            count: h.len(),
            p50: h.value_at_quantile(0.5),
            p95: h.value_at_quantile(0.95),
            p99: h.value_at_quantile(0.99),
            p999: h.value_at_quantile(0.999),
            max: h.max(),
        };
        let defined = self.instruments.iter().filter(|i| i.def.is_some()).count() as u32;
        let live = self
            .instruments
            .iter()
            .filter(|i| i.def.is_some() && now - i.last_live_at < LIVE_WINDOW_US && !i.stale)
            .count() as u32;
        let stale = self
            .instruments
            .iter()
            .filter(|i| {
                i.def.is_some()
                    && i.last_live_at > 0
                    && (i.stale || now - i.last_live_at >= LIVE_WINDOW_US)
            })
            .count() as u32;
        EngineStats {
            at: now,
            uptime_s: ((now - self.started) / 1_000_000).max(0) as u64,
            events: self.events,
            events_by_kind: KINDS
                .iter()
                .zip(self.by_kind)
                .filter(|(_, n)| *n > 0)
                .map(|(k, n)| (k.to_string(), n))
                .collect(),
            instruments: defined,
            live_instruments: live,
            stale_instruments: stale,
            dropped_reported: self.dropped_reported,
            queue_high_water: self.queue_high_water,
            latency_us: pct(&self.latency_us),
            latency_stream_us: pct(&self.latency_stream_us),
            apply_ns: pct(&self.apply_ns),
            ..Default::default()
        }
    }

    /// Starts a new measurement window.
    pub fn reset_histograms(&mut self) {
        self.latency_us.reset();
        self.latency_stream_us.reset();
        self.apply_ns.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_contracts::{Gap, PoolReserves, Source};
    use mb_types::{InstrumentId, known};

    fn def(id: u32) -> InstrumentDef {
        InstrumentDef {
            id: InstrumentId(id),
            pool: *known::USDC,
            base_mint: *known::USDC,
            quote_mint: *known::WSOL,
            base_decimals: 6,
            quote_decimals: 9,
            dex: "pumpswap".into(),
            symbol: "T".into(),
        }
    }

    fn reserves(id: u32, slot: u64, at: Ts) -> ToEngine {
        ToEngine::Event(Event {
            seq: 1,
            event_time: at,
            available_at: at,
            source: Source::SolanaWs,
            instrument: Some(InstrumentId(id)),
            evidence: None,
            body: Body::PoolReserves(PoolReserves {
                slot,
                base_raw: 1000,
                quote_raw: 10,
                price_quote: Some(0.01),
                virtual_quote: 0,
            }),
        })
    }

    #[test]
    fn tracks_live_state_and_staleness() {
        let mut e = Engine::new();
        let now = now_us();
        e.apply(&ToEngine::Instrument(def(3)), now);
        e.apply(&reserves(3, 10, now), now + 5);
        assert_eq!(e.instruments[3].price_quote, Some(0.01));
        let s = e.stats(now + 10);
        assert_eq!(
            (s.instruments, s.live_instruments, s.stale_instruments),
            (1, 1, 0)
        );

        // An older slot never overwrites newer state.
        let ToEngine::Event(mut old) = reserves(3, 9, now) else {
            unreachable!()
        };
        if let Body::PoolReserves(r) = &mut old.body {
            r.price_quote = Some(99.0)
        }
        e.apply(&ToEngine::Event(old), now + 20);
        assert_eq!(e.instruments[3].price_quote, Some(0.01));

        // A gap makes everything stale until fresh data.
        e.apply(
            &ToEngine::Event(Event {
                seq: 2,
                event_time: now,
                available_at: now,
                source: Source::Derived,
                instrument: None,
                evidence: None,
                body: Body::Gap(Gap {
                    feed: "x".into(),
                    missing: None,
                    reason: "t".into(),
                }),
            }),
            now + 30,
        );
        assert_eq!(e.stats(now + 40).stale_instruments, 1);
        e.apply(&reserves(3, 11, now + 50), now + 60);
        assert_eq!(e.stats(now + 70).stale_instruments, 0);

        // Silence beyond the live window also counts as stale.
        assert_eq!(e.stats(now + 60 + LIVE_WINDOW_US + 1).stale_instruments, 1);
    }

    #[test]
    fn dropped_notice_counts_and_marks_stale() {
        let mut e = Engine::new();
        let now = now_us();
        e.apply(&ToEngine::Instrument(def(1)), now);
        e.apply(&reserves(1, 1, now), now);
        e.apply(&ToEngine::Dropped { count: 7, at: now }, now);
        let s = e.stats(now);
        assert_eq!(s.dropped_reported, 7);
        assert_eq!(s.stale_instruments, 1);
    }
}
