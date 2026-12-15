//! `mb sim batch` throughput: variants simulated per second over one hour
//! of a recorded market (10 pools, a reading every 2 s: 18k events), the
//! log read once per batch. Criterion's "elements" are variants, so its
//! throughput line is variants per second (one thread and all of them).

use std::collections::BTreeMap;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use mb_engine::batch::{BatchSpec, Variant, default_threads, simulate_batch};
use mb_engine::core::CoreConfig;
use mb_engine::sim::DEFAULT_FEES;
use mb_engine::testkit::{T0, planted_market, planted_policy, write_log};

const VARIANTS: usize = 32;

fn bench(c: &mut Criterion) {
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &planted_market(10, 60, 2, 1)).unwrap();
    let variants: Vec<Variant> = (0..VARIANTS)
        .map(|i| {
            let thr = 0.005 + 0.004 * i as f64;
            Variant {
                id: format!("v{i}"),
                params: BTreeMap::from([("thr".into(), thr)]),
                policies: vec![planted_policy(&format!("v{i}"), thr, 8.0)],
                conditions: Default::default(),
            }
        })
        .collect();
    let mut g = c.benchmark_group("sim_batch");
    g.sample_size(10);
    g.throughput(Throughput::Elements(VARIANTS as u64));
    for threads in [1, default_threads()] {
        g.bench_with_input(
            BenchmarkId::new("variants_1h_10_pools", format!("{threads}_threads")),
            &threads,
            |b, &threads| {
                b.iter(|| {
                    let r = simulate_batch(&BatchSpec {
                        events: log.path(),
                        from: T0 + 600_000_000,
                        to: T0 + 3_600_000_000,
                        variants: variants.clone(),
                        cfg: CoreConfig::default(),
                        fees: vec![],
                        default_fees: Some(DEFAULT_FEES),
                        tick_us: 100_000,
                        threads,
                        keep_records: false,
                    })
                    .unwrap();
                    assert_eq!(r.results.len(), VARIANTS);
                })
            },
        );
    }
    g.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
