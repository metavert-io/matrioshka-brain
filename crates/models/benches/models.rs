//! Inference cost per call: rule conditions, a 30-feature linear model and a
//! 100-tree depth-6 forest. Inputs cycle through 256 random feature vectors
//! (about 1 in 10 values missing) so branch predictors cannot memorize one row.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use mb_models::gbdt::LEAF;
use mb_models::{Gbdt, Linear, Link, MissingPolicy, Model, compile};

const WIDTH: usize = 30;
const ROWS: usize = 256;

const NAMES: [&str; WIDTH] = [
    "ret_1m",
    "ret_5m",
    "ret_15m",
    "ret_60m",
    "vol_5m",
    "vol_15m",
    "vol_60m",
    "buy_share_5m",
    "buy_share_15m",
    "liquidity_usd",
    "volume_usd_5m",
    "volume_usd_15m",
    "trades_5m",
    "traders_5m",
    "new_traders_5m",
    "spread_bps",
    "holders",
    "holders_delta_15m",
    "age_min",
    "price_usd",
    "mcap_usd",
    "top10_share",
    "lp_locked",
    "sol_ret_5m",
    "sol_vol_15m",
    "imbalance_1m",
    "imbalance_5m",
    "drawdown_15m",
    "runup_15m",
    "reserve_quote_sol",
];

fn resolve(name: &str) -> Option<usize> {
    NAMES.iter().position(|n| *n == name)
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn rows(r: &mut Rng) -> Vec<Vec<f64>> {
    (0..ROWS)
        .map(|_| {
            (0..WIDTH)
                .map(|i| {
                    if r.next().is_multiple_of(10) {
                        return f64::NAN;
                    }
                    match NAMES[i] {
                        "liquidity_usd" => r.unit() * 60_000.0,
                        n if n.starts_with("buy_share") => r.unit(),
                        n if n.starts_with("ret_") => (r.unit() - 0.45) * 0.1,
                        _ => r.unit() * 2.0 - 1.0,
                    }
                })
                .collect()
        })
        .collect()
}

fn forest(r: &mut Rng, trees: usize, depth: u32) -> Gbdt {
    let mut g = Gbdt {
        feature: vec![],
        threshold: vec![],
        left: vec![],
        right: vec![],
        default_left: vec![],
        leaf_value: vec![],
        roots: vec![],
        base_score: 0.0,
        link: Link::Sigmoid,
    };
    let internal = (1u32 << depth) - 1;
    for _ in 0..trees {
        let base = g.feature.len() as u32;
        let leaf_base = g.leaf_value.len() as u32;
        for i in 0..internal {
            g.feature.push((r.next() % WIDTH as u64) as u32);
            // Near the middle of most features' ranges.
            g.threshold.push(r.unit() - 0.5);
            g.default_left.push(r.next().is_multiple_of(2));
            let child = |c: u32| {
                if c < internal {
                    base + c
                } else {
                    LEAF | (leaf_base + c - internal)
                }
            };
            g.left.push(child(2 * i + 1));
            g.right.push(child(2 * i + 2));
        }
        for _ in 0..=internal {
            g.leaf_value.push(r.unit() * 0.2 - 0.1);
        }
        g.roots.push(base);
    }
    g.validate(WIDTH).unwrap();
    g
}

fn bench(c: &mut Criterion, name: &str, model: &Model, rows: &[Vec<f64>]) {
    let mut i = 0;
    c.bench_function(name, |b| {
        b.iter(|| {
            i = (i + 1) % ROWS;
            model.score(black_box(&rows[i]))
        })
    });
}

fn models(c: &mut Criterion) {
    let mut r = Rng(0x5EED_1234_ABCD_0001);
    let rows = rows(&mut r);

    let four = compile(
        "ret_5m > 0.02 and buy_share_5m > 0.6 and liquidity_usd > 20000 and not missing(vol_15m)",
        &resolve,
    )
    .unwrap();
    bench(c, "rules/4_clause", &Model::Rules(four), &rows);

    let ten = compile(
        "ret_5m > 0.02 and buy_share_5m > 0.6 and liquidity_usd > 20000 and not missing(vol_15m) \
         and abs(ret_1m) < 0.05 and coalesce(holders_delta_15m, 0) >= 0 \
         and min(spread_bps, 1) < 0.8 and max(drawdown_15m, -1) > -0.5 \
         and (volume_usd_5m - volume_usd_15m / 3) > -0.5 and top10_share <= 0.9",
        &resolve,
    )
    .unwrap();
    bench(c, "rules/10_term", &Model::Rules(ten), &rows);

    let linear = Linear {
        inputs: (0..WIDTH).collect(),
        weights: (0..WIDTH).map(|_| r.unit() - 0.5).collect(),
        bias: 0.1,
        missing: MissingPolicy::Zero,
        link: Link::Identity,
    };
    bench(c, "linear/30_zero", &Model::Linear(linear.clone()), &rows);
    let sigmoid = Linear {
        missing: MissingPolicy::Propagate,
        link: Link::Sigmoid,
        ..linear
    };
    bench(
        c,
        "linear/30_propagate_sigmoid",
        &Model::Linear(sigmoid),
        &rows,
    );

    bench(c, "gbdt/100x6", &Model::Gbdt(forest(&mut r, 100, 6)), &rows);
    bench(c, "gbdt/300x8", &Model::Gbdt(forest(&mut r, 300, 8)), &rows);
}

criterion_group!(benches, models);
criterion_main!(benches);
