//! Feature update cost per event and snapshot cost per boundary.

use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use mb_contracts::*;
use mb_features::{BUCKET_US, Features, N};
use mb_types::{InstrumentId, Pubkey, known};

const T0: i64 = 1_796_000_000_000_000;

fn instrument(id: u32) -> Event {
    Event {
        seq: 0,
        event_time: T0,
        available_at: T0,
        source: Source::Derived,
        instrument: Some(InstrumentId(id)),
        evidence: None,
        body: Body::Instrument(InstrumentInfo {
            def: InstrumentDef {
                id: InstrumentId(id),
                pool: Pubkey([id as u8; 32]),
                base_mint: Pubkey([id as u8 + 1; 32]),
                quote_mint: *known::WSOL,
                base_decimals: 6,
                quote_decimals: 9,
                dex: "pumpswap".into(),
                symbol: "B".into(),
            },
            created_at: Some(T0),
            tier: "hot".into(),
        }),
    }
}

/// 200 pools; reserves updates and trades from 50 traders, 1 ms apart.
fn stream(n: usize) -> Vec<Event> {
    let mut v: Vec<Event> = (0..200).map(instrument).collect();
    for i in 0..n {
        let t = T0 + i as i64 * 1_000;
        let id = InstrumentId((i % 200) as u32);
        let body = if i % 4 == 0 {
            Body::Trade(Trade {
                id: String::new(),
                side: if i % 8 == 0 { Side::Buy } else { Side::Sell },
                base_amount: 1000.0,
                quote_amount: 0.5,
                price_usd: None,
                volume_usd: Some(100.0),
                trader: Some(Pubkey([(i % 50) as u8; 32])),
                block: None,
            })
        } else {
            Body::PoolReserves(PoolReserves {
                slot: i as u64,
                base_raw: 1_000_000_000,
                quote_raw: 80_000_000_000 + i as u64,
                price_quote: Some(1e-6 * (1.0 + (i % 13) as f64 * 1e-4)),
                virtual_quote: 0,
            })
        };
        v.push(Event {
            seq: i as u64,
            event_time: t,
            available_at: t,
            source: Source::SolanaWs,
            instrument: Some(id),
            evidence: None,
            body,
        });
    }
    v
}

fn trader(n: u64) -> Pubkey {
    let mut b = [7u8; 32];
    b[..8].copy_from_slice(&n.to_le_bytes());
    Pubkey(b)
}

/// One busy pool over 90 minutes, more than the ring holds: a swap a second
/// on chain (two vault notifications each, as the stream sends them), a
/// CoinGecko trade every 2 s from 2,000 traders, pool stats every 30 s.
fn busy_pool() -> Vec<Event> {
    let mut v = vec![instrument(0)];
    let ev = |t: i64, source, body| Event {
        seq: 0,
        event_time: t,
        available_at: t,
        source,
        instrument: Some(InstrumentId(0)),
        evidence: None,
        body,
    };
    v.push(Event {
        instrument: None,
        ..ev(
            T0,
            Source::CoinGeckoRest,
            Body::PriceRef(PriceRef {
                asset: *known::WSOL,
                usd: 200.0,
            }),
        )
    });
    let (mut base, mut quote) = (1_000_000_000_000_000u64, 80_000_000_000u64);
    let k = base as u128 * quote as u128;
    for s in 0..5400i64 {
        let t = T0 + s * 1_000_000 + 1;
        // Mostly buys early, sells later; sizes 0.01–0.3 SOL.
        let dq = 10_000_000 + (s as u64 * 7919 % 30) * 10_000_000;
        let buy = (s * 31 % 100) < if s < 2700 { 60 } else { 40 };
        quote = if buy { quote + dq } else { quote - dq };
        let nb = (k / quote as u128) as u64;
        let slot = 300_000_000 + s as u64 * 3;
        let px = |b: u64, q: u64| Some((q as f64 / 1e9) / (b as f64 / 1e6));
        for (b, q, dt) in [
            (nb, if buy { quote - dq } else { quote + dq }, 0),
            (nb, quote, 200),
        ] {
            v.push(ev(
                t + dt,
                Source::SolanaWs,
                Body::PoolReserves(PoolReserves {
                    slot,
                    base_raw: b,
                    quote_raw: q,
                    price_quote: px(b, q),
                    virtual_quote: 0,
                }),
            ));
        }
        base = nb;
        if s % 2 == 0 {
            v.push(ev(
                t + 300,
                Source::CoinGeckoWs,
                Body::Trade(Trade {
                    id: format!("tx{s}"),
                    side: if buy { Side::Buy } else { Side::Sell },
                    base_amount: 1000.0,
                    quote_amount: dq as f64 / 1e9,
                    price_usd: None,
                    volume_usd: Some(dq as f64 / 1e9 * 200.0),
                    trader: Some(trader((s as u64 * 104_729) % 2000)),
                    block: None,
                }),
            ));
        }
        if s % 30 == 0 {
            v.push(ev(
                t + 400,
                Source::CoinGeckoRest,
                Body::PoolStats(PoolStats {
                    price_usd: Some(quote as f64 / base as f64 * 1e-3 * 200.0),
                    ..Default::default()
                }),
            ));
        }
    }
    v
}

fn bench(c: &mut Criterion) {
    let evs = stream(200_000);
    let mut g = c.benchmark_group("features");
    g.throughput(Throughput::Elements(evs.len() as u64));
    // Includes one snapshot of 200 pools every 10 s of event time (20 here).
    g.bench_function("replay_200k_events", |b| {
        b.iter(|| {
            let mut f = Features::new();
            let mut out = Vec::with_capacity(8192);
            for e in &evs {
                f.on_event(e, &mut out);
                out.clear();
            }
        })
    });
    g.finish();

    let mut f = Features::new();
    let mut out = vec![];
    for e in &evs {
        f.on_event(e, &mut out);
    }
    let at = (evs.last().unwrap().available_at / BUCKET_US + 1) * BUCKET_US;
    c.bench_function("snapshot_200_pools", |b| {
        b.iter(|| {
            out.clear();
            f.snapshot(at, &mut out);
        })
    });
    let mut i = 0usize;
    let warm = &evs[200..];
    c.bench_function("apply_one_event", |b| {
        b.iter(|| {
            let mut e = warm[i % warm.len()].clone();
            e.available_at = at - 1;
            e.event_time = at - 1;
            f.on_event(&e, &mut out);
            i += 1;
        })
    });
}

/// The decision path: one pool's vector between boundaries, with a full
/// ring behind it.
fn bench_vector_at(c: &mut Criterion) {
    let evs = busy_pool();
    let mut f = Features::new();
    let mut out = vec![];
    for e in &evs {
        f.on_event(e, &mut out);
    }
    let t = evs.last().unwrap().available_at + 4_500_000;
    let mut v = [0.0; N];
    assert!(f.vector_at(InstrumentId(0), t, &mut v));
    // Every family of features has data, so none of the work is skipped.
    let x = |n: &str| v[mb_features::registry::index_of(n).unwrap()];
    for n in ["price_usd", "ret_60m", "rvol_15m", "unique_traders_5m"] {
        assert!(x(n).is_finite(), "{n}");
    }
    assert!(x("vault_swaps_pm_1m") > 0.0);
    assert!(x("vault_buy_share_5m") > 0.0);
    c.bench_function("vector_at", |b| {
        b.iter(|| f.vector_at(black_box(InstrumentId(0)), black_box(t), &mut v))
    });
}

criterion_group!(benches, bench, bench_vector_at);
criterion_main!(benches);
