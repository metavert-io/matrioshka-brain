use criterion::{Criterion, criterion_group, criterion_main};
use mb_contracts::*;
use mb_engine::Engine;
use mb_types::{InstrumentId, known};
use std::hint::black_box;

fn bench(c: &mut Criterion) {
    let mut e = Engine::new();
    for id in 0..256u32 {
        e.apply(
            &ToEngine::Instrument(InstrumentDef {
                id: InstrumentId(id),
                pool: *known::USDC,
                base_mint: *known::USDC,
                quote_mint: *known::WSOL,
                base_decimals: 6,
                quote_decimals: 9,
                dex: "pumpswap".into(),
                symbol: "T".into(),
            }),
            0,
        );
    }
    let mut slot = 0u64;
    c.bench_function("engine_apply_pool_reserves", |b| {
        b.iter(|| {
            slot += 1;
            let msg = ToEngine::Event(Event {
                seq: slot,
                event_time: 1,
                available_at: 1,
                source: Source::SolanaWs,
                instrument: Some(InstrumentId((slot % 256) as u32)),
                evidence: None,
                body: Body::PoolReserves(PoolReserves {
                    slot,
                    base_raw: 1_000_000,
                    quote_raw: 5_000,
                    price_quote: Some(0.005),
                    virtual_quote: 0,
                }),
            });
            e.apply(black_box(&msg), 2);
        })
    });
}

criterion_group!(benches, bench);
criterion_main!(benches);
