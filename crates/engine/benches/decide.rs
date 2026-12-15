//! One decision on the decision thread: a vault update from the engine's
//! feed composed into a reading, features updated and every policy check
//! and condition evaluated (20 hot pools, two of them one token; the demo
//! momentum policy), with 0, 1, 3 and 6 model-scored entrants beside it:
//! what each tournament entrant costs a decision.

use criterion::{Criterion, criterion_group, criterion_main};
use mb_contracts::exec::{Record, Stages};
use mb_engine::testkit::{Market, hot_core_with};
use std::hint::black_box;

fn bench(c: &mut Criterion) {
    for entrants in [0usize, 1, 3, 6] {
        let mut m = Market::new(20);
        let (mut core, mut t) = hot_core_with(&mut m, 600, entrants);
        let mut sink: Vec<Record> = Vec::with_capacity(1 << 16);
        let name = if entrants == 0 {
            "core_decide_feed_update".to_string()
        } else {
            format!("core_decide_feed_update/{entrants}_entrants")
        };
        c.bench_function(&name, |b| {
            b.iter(|| {
                t += 50_000;
                let u = m.update(t);
                if let Some(e) = core.compose_feed(&u) {
                    core.on_event(black_box(&e), t, Stages::default(), &mut sink);
                }
                if sink.len() > 60_000 {
                    sink.clear();
                }
            })
        });
    }
}

criterion_group!(benches, bench);
criterion_main!(benches);
