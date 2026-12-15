use criterion::{Criterion, criterion_group, criterion_main};
use mb_contracts::*;
use mb_types::InstrumentId;
use std::hint::black_box;

fn event() -> ToEngine {
    ToEngine::Event(Event {
        seq: 1,
        event_time: 1,
        available_at: 2,
        source: Source::SolanaWs,
        instrument: Some(InstrumentId(3)),
        evidence: Some(EvidenceRef {
            hash: [7; 32],
            index: 0,
        }),
        body: Body::PoolReserves(PoolReserves {
            slot: 9,
            base_raw: 123_456_789,
            quote_raw: 987_654_321,
            price_quote: Some(1.5),
            virtual_quote: 0,
        }),
    })
}

fn bench(c: &mut Criterion) {
    let msg = event();
    let bytes = encode(&msg).unwrap();
    let mut buf = Vec::with_capacity(256);
    c.bench_function("frame_encode_reserves", |b| {
        b.iter(|| {
            buf.clear();
            encode_into(black_box(&msg), &mut buf).unwrap();
        })
    });
    c.bench_function("frame_decode_reserves", |b| {
        b.iter(|| {
            let r: (ToEngine, usize) = decode_prefix(black_box(&bytes)).unwrap().unwrap();
            black_box(r);
        })
    });
}

criterion_group!(benches, bench);
criterion_main!(benches);
