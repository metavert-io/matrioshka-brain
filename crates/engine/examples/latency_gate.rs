//! The latency gate (Phase 3 targets), on the engine's real hot path:
//!
//! - event → decision: composing a feed update and deciding on it, timed on
//!   the decision thread. Target p99 < 50 µs.
//! - receipt → decision: a feed thread stamps each update when "received"
//!   and pushes it through the same SPSC ring the engine uses; the decision
//!   thread pops, composes and decides. Target p99 < 1 ms.
//!
//! - idle gaps (Phase 4, item 4.14): one update every 30 ms, about the live
//!   rate, so the decision thread parks between updates as it does in
//!   production and each decision starts on a cold core. A neighbour thread
//!   sweeps 64 MB at half duty, as the brain and Postgres do on the same
//!   machine. The decision thread waits exactly as `mb-engine` does
//!   (`mb_engine::idle::Idle`), with warm-keeping on unless `--no-warm`.
//!   Reports wake (push → decision thread starts) and decide (the core's own
//!   per-decision timing, as the engine reports it). Target: decide p99
//!   < 50 µs.
//!
//! 20 hot pools (two of them trading one token, so routing between them is on
//! the path), the demo momentum policy and one model-scored entrant (the
//! trainer's fixture model), warmed with 10 minutes of trading.
//! Best of up to three trials (as the benchmark gate takes the best of two),
//! so a busy machine pausing the thread once does not fail it.
//!   cargo run --release -p mb-engine --example latency_gate [-- --json] [--no-warm] [--idle-only]
//! Exits 1 when a target is missed.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use hdrhistogram::Histogram;
use mb_contracts::exec::{Record, Stages};
use mb_engine::feed::VaultUpdate;
use mb_engine::idle::Idle;
use mb_engine::testkit::{Market, hot_core_with};
use mb_types::now_us;

const EVENT_TO_DECISION_P99_NS: u64 = 50_000;
const RECEIPT_TO_DECISION_P99_US: u64 = 1_000;
const IDLE_DECIDE_P99_NS: u64 = 50_000;
const IDLE_GAP: Duration = Duration::from_millis(30);
const IDLE_UPDATES: usize = 800;
/// Model-scored policies (the trainer's fixture model) beside momentum,
/// as tournament entrants (Phase 5, 5.18).
const ENTRANTS: usize = 1;

type H = Histogram<u64>;

/// Idle-gap results: wake µs, decide ns, warm runs, warm µs.
struct IdleRun {
    wake: H,
    decide: H,
    warm_runs: u64,
    warm_us: u64,
}

fn idle_trial(warm: Option<Duration>, neighbour_on: bool) -> IdleRun {
    let mut m = Market::new(20);
    let (mut core, _) = hot_core_with(&mut m, 600, ENTRANTS);
    let mut sink: Vec<Record> = Vec::with_capacity(1 << 16);
    let (mut prod, mut cons) = rtrb::RingBuffer::<VaultUpdate>::new(1_024);
    let stop = Arc::new(AtomicBool::new(false));
    let me = std::thread::current();

    // A neighbour evicting caches: sweeps 64 MB, rests as long, repeats.
    let neighbour = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut buf = vec![0u64; 8 << 20];
            let mut x = 0u64;
            while neighbour_on && !stop.load(Ordering::Relaxed) {
                let t = Instant::now();
                for (i, v) in buf.iter_mut().enumerate().step_by(8) {
                    *v = v.wrapping_add(i as u64 ^ x);
                }
                x = x.wrapping_add(buf[x as usize % buf.len()]);
                std::thread::sleep(t.elapsed());
            }
            std::hint::black_box(x);
        })
    };
    let feeder = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut m = m;
            for _ in 0..IDLE_UPDATES {
                std::thread::sleep(IDLE_GAP);
                let mut u = m.update(now_us());
                u.enqueued_at = now_us();
                let _ = prod.push(u);
                me.unpark();
            }
            stop.store(true, Ordering::Relaxed);
            me.unpark();
        })
    };

    let mut idle = Idle::new(warm);
    let mut wake = Histogram::<u64>::new_with_bounds(1, 60_000_000, 3).unwrap();
    let mut decide = Histogram::<u64>::new_with_bounds(1, 1_000_000_000, 3).unwrap();
    let mut last_tick = Instant::now();
    core.timings.clear();
    loop {
        match cons.pop() {
            Ok(u) => {
                wake.record((now_us() - u.enqueued_at).max(1) as u64)
                    .unwrap();
                let at = u.received_at.max(core.clock());
                if let Some(e) = core.compose_feed(&u) {
                    core.on_event(&e, at, Stages::default(), &mut sink);
                }
                for ns in core.timings.drain(..) {
                    decide.record(ns.max(1)).unwrap();
                }
                if sink.len() > 60_000 {
                    sink.clear();
                }
                idle.worked(Some(&u));
            }
            Err(_) => {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                idle.wait(&core);
            }
        }
        if last_tick.elapsed() >= Duration::from_millis(100) {
            last_tick = Instant::now();
            core.on_tick(now_us(), &mut sink);
            core.timings.clear();
        }
    }
    feeder.join().unwrap();
    neighbour.join().unwrap();
    IdleRun {
        wake,
        decide,
        warm_runs: idle.warm_runs,
        warm_us: idle.warm_ns / 1_000,
    }
}

fn trial() -> (H, H) {
    let mut m = Market::new(20);
    let (mut core, mut t) = hot_core_with(&mut m, 600, ENTRANTS);
    let mut sink: Vec<Record> = Vec::with_capacity(1 << 16);

    // 1. Event → decision, on this thread.
    let mut h = Histogram::<u64>::new_with_bounds(1, 1_000_000_000, 3).unwrap();
    for _ in 0..200_000 {
        t += 50_000;
        let u = m.update(t);
        let s = Instant::now();
        if let Some(e) = core.compose_feed(&u) {
            core.on_event(&e, t, Stages::default(), &mut sink);
        }
        h.record(s.elapsed().as_nanos().max(1) as u64).unwrap();
        if t % 100_000 == 0 {
            core.on_tick(t, &mut sink);
        }
        if sink.len() > 60_000 {
            sink.clear();
        }
    }

    // 2. Receipt → decision, across the feed ring at 5,000 updates a second
    // (several times the busiest hot set seen live).
    let (mut prod, mut cons) = rtrb::RingBuffer::new(16_384);
    let stop = Arc::new(AtomicBool::new(false));
    let feeder = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut m = m;
            let every = Duration::from_micros(200);
            let mut next = Instant::now();
            for _ in 0..100_000 {
                while Instant::now() < next {
                    std::hint::spin_loop();
                }
                next += every;
                let u = m.update(now_us());
                if prod.push(u).is_err() {
                    eprintln!("feed ring full");
                }
            }
            stop.store(true, Ordering::Relaxed);
        })
    };
    let mut r = Histogram::<u64>::new_with_bounds(1, 60_000_000, 3).unwrap();
    let mut last_tick = Instant::now();
    loop {
        match cons.pop() {
            Ok(u) => {
                let at = u.received_at.max(core.clock());
                if let Some(e) = core.compose_feed(&u) {
                    core.on_event(&e, at, Stages::default(), &mut sink);
                }
                r.record((now_us() - u.received_at).max(1) as u64).unwrap();
                if sink.len() > 60_000 {
                    sink.clear();
                }
            }
            Err(_) => {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                std::hint::spin_loop();
            }
        }
        if last_tick.elapsed() >= Duration::from_millis(100) {
            last_tick = Instant::now();
            core.on_tick(now_us(), &mut sink);
        }
    }
    feeder.join().unwrap();
    (h, r)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let json = has("--json");
    let warm_us: u64 = args
        .iter()
        .find_map(|a| a.strip_prefix("--warm-us="))
        .and_then(|v| v.parse().ok())
        .unwrap_or(1_000);
    let warm_every = (!has("--no-warm") && warm_us > 0).then(|| Duration::from_micros(warm_us));
    let warm = warm_every.is_some();
    let neighbour = !has("--no-neighbour");
    let idle_only = has("--idle-only");

    // Back to back (Phase 3): best of up to three.
    let mut tries = 0;
    let mut hot = None;
    if !idle_only {
        loop {
            tries += 1;
            let (h, r) = trial();
            let ok = h.value_at_quantile(0.99) < EVENT_TO_DECISION_P99_NS
                && r.value_at_quantile(0.99) < RECEIPT_TO_DECISION_P99_US;
            if ok || tries == 3 {
                hot = Some((h, r, ok));
                break;
            }
        }
    }
    // Idle gaps: best of up to three.
    let mut idle_tries = 0;
    let (run, idle_ok) = loop {
        idle_tries += 1;
        let run = idle_trial(warm_every, neighbour);
        let ok = run.decide.value_at_quantile(0.99) < IDLE_DECIDE_P99_NS;
        if ok || idle_tries == 3 {
            break (run, ok);
        }
    };
    let ok = idle_ok && hot.as_ref().is_none_or(|h| h.2);
    let secs = IDLE_GAP.as_secs_f64() * IDLE_UPDATES as f64;
    let warm_duty = run.warm_us as f64 / (secs * 1e6);

    if json {
        let mut out = serde_json::json!({
            "idle_gap": {
                "gap_ms": IDLE_GAP.as_millis() as u64,
                "warm": warm,
                "wake_us": {
                    "p50": run.wake.value_at_quantile(0.5),
                    "p99": run.wake.value_at_quantile(0.99),
                    "max": run.wake.max(), "samples": run.wake.len(),
                },
                "decide_ns": {
                    "p50": run.decide.value_at_quantile(0.5),
                    "p99": run.decide.value_at_quantile(0.99),
                    "max": run.decide.max(), "samples": run.decide.len(),
                    "target_p99": IDLE_DECIDE_P99_NS,
                },
                "warm_runs": run.warm_runs,
                "warm_us": run.warm_us,
                "warm_duty": warm_duty,
                "ok": idle_ok,
                "trials": idle_tries,
            },
            "ok": ok,
        });
        if let Some((h, r, hot_ok)) = &hot {
            out["event_to_decision_ns"] = serde_json::json!({
                "p50": h.value_at_quantile(0.5), "p99": h.value_at_quantile(0.99),
                "p999": h.value_at_quantile(0.999), "max": h.max(),
                "target_p99": EVENT_TO_DECISION_P99_NS, "samples": h.len(),
            });
            out["receipt_to_decision_us"] = serde_json::json!({
                "p50": r.value_at_quantile(0.5), "p99": r.value_at_quantile(0.99),
                "p999": r.value_at_quantile(0.999), "max": r.max(),
                "target_p99": RECEIPT_TO_DECISION_P99_US, "samples": r.len(),
            });
            out["back_to_back"] = serde_json::json!({ "ok": hot_ok, "trials": tries });
        }
        println!("{out}");
    } else {
        if let Some((h, r, hot_ok)) = &hot {
            println!(
                "event → decision    p50 {:>6} ns  p99 {:>6} ns  p99.9 {:>6} ns  max {:>8} ns  (target p99 < {} ns)",
                h.value_at_quantile(0.5),
                h.value_at_quantile(0.99),
                h.value_at_quantile(0.999),
                h.max(),
                EVENT_TO_DECISION_P99_NS
            );
            println!(
                "receipt → decision  p50 {:>6} µs  p99 {:>6} µs  p99.9 {:>6} µs  max {:>8} µs  (target p99 < {} µs)",
                r.value_at_quantile(0.5),
                r.value_at_quantile(0.99),
                r.value_at_quantile(0.999),
                r.max(),
                RECEIPT_TO_DECISION_P99_US
            );
            println!(
                "back to back: {} (trial {tries} of up to 3)",
                if *hot_ok { "PASS" } else { "FAIL" }
            );
        }
        println!(
            "idle gaps ({} ms, warm-keeping {}):",
            IDLE_GAP.as_millis(),
            if warm { "on" } else { "off" }
        );
        println!(
            "  wake              p50 {:>6} µs  p99 {:>6} µs  max {:>8} µs",
            run.wake.value_at_quantile(0.5),
            run.wake.value_at_quantile(0.99),
            run.wake.max()
        );
        println!(
            "  decide            p50 {:>6} ns  p99 {:>6} ns  max {:>8} ns  (target p99 < {} ns)",
            run.decide.value_at_quantile(0.5),
            run.decide.value_at_quantile(0.99),
            run.decide.max(),
            IDLE_DECIDE_P99_NS
        );
        println!(
            "  warm runs {}  ({} µs in all, {:.3}% of one core)",
            run.warm_runs,
            run.warm_us,
            warm_duty * 100.0
        );
        println!(
            "idle gaps: {} (trial {idle_tries} of up to 3)",
            if idle_ok { "PASS" } else { "FAIL" }
        );
    }
    if !ok {
        std::process::exit(1);
    }
}
