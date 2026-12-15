//! The router choosing an entry and a stressed exit among a token's pools
//! (2 and 8 candidates): on the decision path for every entry and every
//! open position's valuation.

use criterion::{Criterion, criterion_group, criterion_main};
use mb_contracts::exec::{FeeBps, VENUE_MATH, Venue};
use mb_engine::router::{Candidate, ExitMode, enter, exit};
use mb_engine::venue::PoolState;
use mb_types::InstrumentId;
use std::hint::black_box;

const NOW: i64 = 1_796_000_000_000_000;

fn pools(n: u32) -> Vec<Candidate> {
    (0..n)
        .map(|i| Candidate {
            id: InstrumentId(i + 1),
            venue: Venue::PumpSwap,
            state: PoolState {
                base_raw: 1_000_000_000_000_000 + i as u64 * 7_000_000_000,
                quote_raw: (100 + i as u64 * 13) * 1_000_000_000,
                virtual_quote: 0,
                fees: FeeBps {
                    lp: 20 + i as u16,
                    protocol: 5,
                    creator: 30,
                },
                math: VENUE_MATH,
            },
            read_at: NOW,
            stale: false,
            sandwich_bps: i * 3,
            network: 80_000,
        })
        .collect()
}

fn bench(c: &mut Criterion) {
    for n in [2u32, 8] {
        let cands = pools(n);
        c.bench_function(&format!("router_enter/{n}_pools"), |b| {
            b.iter(|| enter(black_box(&cands), 500_000_000, NOW, 1_500_000))
        });
        c.bench_function(&format!("router_exit_stressed/{n}_pools"), |b| {
            b.iter(|| {
                exit(
                    black_box(&cands),
                    2_000_000_000_000,
                    ExitMode::Stressed {
                        adverse_quote: 2_500_000_000,
                    },
                    InstrumentId(1),
                    NOW,
                    i64::MAX,
                )
            })
        });
    }
}

criterion_group!(benches, bench);
criterion_main!(benches);
