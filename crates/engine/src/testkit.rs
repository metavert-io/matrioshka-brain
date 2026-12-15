//! A synthetic hot market for benchmarks and the latency gate: hot PumpSwap
//! pools with known fees, a momentum policy like the demo one, and a stream
//! of single-vault updates as the engine's feed delivers them. Not part of
//! the engine's API.

use mb_contracts::exec::{FeeBps, PoolParams, Record, Stages};
use mb_contracts::policy::*;
use mb_contracts::{Body, Event, InstrumentDef, InstrumentInfo, PoolReserves, PriceRef, Source};
use mb_types::{InstrumentId, Ts, known};

use crate::core::{Core, CoreConfig, compile};
use crate::feed::VaultUpdate;

pub const T0: Ts = 1_796_000_000_000_000;
const LAMPORTS: u64 = 1_000_000_000;

/// The demo policy's shape (policies/momentum.toml).
pub fn momentum() -> Policy {
    Policy {
        contract: POLICY_CONTRACT,
        name: "momentum".into(),
        version: 1,
        description: String::new(),
        mode: Mode::Paper,
        instruments: Selector::Tier("hot".into()),
        model: None,
        entry: "ret_5m > 0.03 and vault_buy_share_5m > 0.6 and vault_swaps_pm_1m >= 3 \
                and quote_reserve_usd > 20000 and impact_100_bps < 150 \
                and mint_authority == 0 and freeze_authority == 0"
            .into(),
        exit: Exit {
            take_profit_pct: 12.0,
            stop_loss_pct: 6.0,
            max_hold_s: 1200,
            rule: "vault_buy_share_5m < 0.35".into(),
        },
        size: Sizing {
            quote_per_trade: 0.5,
        },
        limits: Limits {
            max_positions: 3,
            max_notional_quote: 1.5,
            max_entries_per_hour: 6,
            max_slippage_bps: 300,
            min_liquidity_quote: 40.0,
            daily_loss_quote: 1.5,
        },
        invalidations: Invalidations {
            max_ref_gap_pct: 5.0,
            reserve_drop_pct: 30.0,
            reserve_drop_window_s: 60,
            rules: vec![],
        },
        latency_budget_ms: 1500,
        valid_from: 0,
        expires_at: i64::MAX,
    }
}

/// Hot pools moving at random, one vault at a time.
pub struct Market {
    pub pools: u32,
    reserves: Vec<(u64, u64)>,
    slot: u64,
    rng: u64,
}

impl Market {
    pub fn new(pools: u32) -> Self {
        Market {
            pools,
            reserves: (0..pools)
                .map(|_| (1_000_000_000_000_000, 150 * LAMPORTS))
                .collect(),
            slot: 1_000,
            rng: 0x9e37_79b9_7f4a_7c15,
        }
    }

    fn next_u64(&mut self) -> u64 {
        // xorshift64*: deterministic and cheap.
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        self.rng.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// One trade's effect on one vault, received at `at`.
    pub fn update(&mut self, at: Ts) -> VaultUpdate {
        let r = self.next_u64();
        let i = (r % self.pools as u64) as usize;
        let (b, q) = self.reserves[i];
        let k = b as u128 * q as u128;
        // Up to ±0.3 SOL a trade, slightly more buying than selling.
        let dq = (r >> 32) % (3 * LAMPORTS / 10);
        let q2 = if (r >> 8) % 100 < 55 {
            q + dq
        } else {
            q.saturating_sub(dq).max(LAMPORTS)
        };
        let b2 = (k / q2 as u128) as u64;
        self.reserves[i] = (b2, q2);
        self.slot += (r >> 16) % 2;
        let base = (r >> 24).is_multiple_of(2);
        VaultUpdate {
            id: InstrumentId(i as u32 + 1),
            base,
            amount: if base { b2 } else { q2 },
            slot: self.slot,
            received_at: at,
            slot_seen_at: at - 300_000,
            enqueued_at: at,
        }
    }

    /// Full readings of every pool, as the brain seeds them.
    pub fn seeds(&self, at: Ts) -> Vec<Event> {
        self.reserves
            .iter()
            .enumerate()
            .map(|(i, &(b, q))| Event {
                seq: 0,
                event_time: at,
                available_at: at,
                source: Source::SolanaRpc,
                instrument: Some(InstrumentId(i as u32 + 1)),
                evidence: None,
                body: Body::PoolReserves(PoolReserves {
                    slot: self.slot,
                    base_raw: b,
                    quote_raw: q,
                    price_quote: Some((q as f64 / 1e9) / (b as f64 / 1e6)),
                    virtual_quote: 0,
                }),
            })
            .collect()
    }
}

fn ev(at: Ts, instrument: Option<u32>, body: Body) -> Event {
    Event {
        seq: 0,
        event_time: at,
        available_at: at,
        source: Source::Derived,
        instrument: instrument.map(InstrumentId),
        evidence: None,
        body,
    }
}

/// Pool `id`'s token: its own, except pools 1 and 2, which trade the same
/// token (a two-pool asset, so routing and cross-pool exits are on the
/// measured path).
pub fn mint_of(id: u32) -> mb_types::Pubkey {
    let n = if id == 2 { 1 } else { id };
    let mut b = [9u8; 32];
    b[..4].copy_from_slice(&n.to_le_bytes());
    mb_types::Pubkey(b)
}

/// The trainer's committed fixture model (trainer/fixtures/model), laid out
/// as the engine loads models (`<dir>/<hash>/`) under the temp folder: the
/// directory and the hash. `None` outside the source tree.
pub fn fixture_models() -> Option<(std::path::PathBuf, String)> {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../trainer/fixtures");
    let hash = std::fs::read_to_string(src.join("expected_hash.txt")).ok()?;
    let hash = hash.trim().to_string();
    let dir = std::env::temp_dir().join("mb-fixture-models");
    let to = dir.join(&hash);
    std::fs::create_dir_all(&to).ok()?;
    for f in ["manifest.toml", "model.bin", "test_vectors.json"] {
        std::fs::copy(src.join("model").join(f), to.join(f)).ok()?;
    }
    Some((dir, hash))
}

/// A policy scored by the fixture model (`hash`), named `name`: momentum's
/// exits and limits, entering on a high score.
pub fn model_policy(name: &str, hash: &str) -> Policy {
    let mut p = momentum();
    p.name = name.into();
    p.model = Some(hash.into());
    p.entry = "score >= 0.7 and quote_reserve_usd > 20000".into();
    p
}

/// A core with `market`'s pools registered, fees known, SOL priced, the
/// momentum policy loaded and every pool seeded, warmed up over
/// `warm_s` seconds of trading (20 updates a second) ending at the
/// returned time.
pub fn hot_core(market: &mut Market, warm_s: i64) -> (Core, Ts) {
    hot_core_with(market, warm_s, 0)
}

/// [`hot_core`] with `entrants` model policies (the fixture model) trading
/// beside momentum, as tournament entrants do.
pub fn hot_core_with(market: &mut Market, warm_s: i64, entrants: usize) -> (Core, Ts) {
    let models = (entrants > 0).then(fixture_models).flatten();
    let mut core = Core::new(CoreConfig {
        models_dir: models.as_ref().map(|m| m.0.clone()),
        ..CoreConfig::default()
    });
    let mut sink: Vec<Record> = vec![];
    let st = Stages::default();
    for id in 1..=market.pools {
        let def = InstrumentDef {
            id: InstrumentId(id),
            pool: *known::USDC,
            base_mint: mint_of(id),
            quote_mint: *known::WSOL,
            base_decimals: 6,
            quote_decimals: 9,
            dex: "pumpswap".into(),
            symbol: format!("T{id}"),
        };
        let info = InstrumentInfo {
            def: def.clone(),
            created_at: Some(T0 - 86_400_000_000),
            tier: "hot".into(),
        };
        core.on_event(&ev(T0, Some(id), Body::Instrument(info)), T0, st, &mut sink);
        core.on_pool_params(
            &PoolParams {
                id: InstrumentId(id),
                fees: FeeBps {
                    lp: 25,
                    protocol: 5,
                    creator: 0,
                },
                fees_source: "swap_event".into(),
                base_supply: 0,
                at: T0,
                sandwich_rate_bps: 0,
            },
            &mut sink,
        );
    }
    let sol = Body::PriceRef(PriceRef {
        asset: *known::WSOL,
        usd: 200.0,
    });
    core.on_event(&ev(T0, None, sol), T0, st, &mut sink);
    let p = momentum();
    let hash = *blake3::hash(&p.canonical_bytes()).as_bytes();
    core.load_policy(
        compile(p, hash, None).expect("momentum compiles"),
        &mut sink,
    );
    if let Some((dir, model)) = &models {
        for k in 0..entrants {
            let p = model_policy(&format!("entrant-{k}"), model);
            let h = *blake3::hash(&p.canonical_bytes()).as_bytes();
            core.load_policy(
                compile(p, h, Some(dir)).expect("the fixture model loads"),
                &mut sink,
            );
        }
    }
    for s in market.seeds(T0) {
        core.on_event(&s, T0, st, &mut sink);
    }
    let mut t = T0;
    for _ in 0..warm_s * 20 {
        t += 50_000;
        let u = market.update(t);
        if let Some(e) = core.compose_feed(&u) {
            core.on_event(&e, t, st, &mut sink);
        }
        if t % 100_000 == 0 {
            core.on_tick(t, &mut sink);
        }
    }
    (core, t)
}

/// What kind of move a planted episode is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Episode {
    /// A jump of +6%, a steady climb to +16% over the next minute, then
    /// flat there.
    Pump,
    /// A jump of +3%, then straight down to 7% below the start.
    Fake,
}

/// The planted market's cycle per pool, seconds.
pub const PLANTED_CYCLE_S: i64 = 600;

/// The price multiplier at second `s` of a cycle of kind `e`, relative to
/// the cycle's start: flat for four minutes, the episode, then flat where
/// it ended ([`planted_path`] at the cycle's end).
pub fn planted_path(e: Episode, s: i64) -> f64 {
    match e {
        _ if s < 240 => 1.0,
        Episode::Pump if s < 300 => 1.06 + 0.10 * (s - 240) as f64 / 60.0,
        Episode::Pump => 1.16,
        Episode::Fake if s < 242 => 1.03,
        Episode::Fake => 0.93,
    }
}

/// A recorded market with one profitable rule planted in it, for the
/// simulator's batch and search tests and benchmarks: `pools` hot PumpSwap
/// pools, each its own token (fees unknown: the simulator's defaults
/// apply), SOL at $200, and a reading of each pool every `step_s` seconds
/// (even) for `minutes`. Each pool repeats 10-minute cycles (offset per
/// pool): four flat minutes, then an episode, a [`Episode::Pump`] one time
/// in three and a [`Episode::Fake`] otherwise (chosen by `seed`).
///
/// Planted: entering on a one-minute log return between the fake's jump
/// (ln 1.03 ≈ 0.030) and the pump's (ln 1.06 ≈ 0.058) buys pumps only, at
/// the jump, and a take-profit up to ~8% is reached in the climb. Lower
/// thresholds also buy fakes, which fall straight through the stop; higher
/// ones buy pumps later, with less left to gain.
pub fn planted_market(pools: u32, minutes: i64, step_s: i64, seed: u64) -> Vec<Event> {
    let mut rng = seed ^ 0x9e37_79b9_7f4a_7c15;
    let mut next = move || {
        rng ^= rng >> 12;
        rng ^= rng << 25;
        rng ^= rng >> 27;
        rng.wrapping_mul(0x2545_f491_4f6c_dd1d)
    };
    let mut v = vec![];
    for id in 1..=pools {
        // Each pool its own token.
        let key = |tag: u8| {
            let mut k = [tag; 32];
            k[..4].copy_from_slice(&id.to_le_bytes());
            mb_types::Pubkey(k)
        };
        let def = InstrumentDef {
            id: InstrumentId(id),
            pool: key(0xa0),
            base_mint: key(0xb0),
            quote_mint: *known::WSOL,
            base_decimals: 6,
            quote_decimals: 9,
            dex: "pumpswap".into(),
            symbol: format!("P{id}"),
        };
        v.push(ev(
            T0,
            Some(id),
            Body::Instrument(InstrumentInfo {
                def,
                created_at: Some(T0 - 86_400_000_000),
                tier: "hot".into(),
            }),
        ));
    }
    v.push(ev(
        T0,
        None,
        Body::PriceRef(PriceRef {
            asset: *known::WSOL,
            usd: 200.0,
        }),
    ));
    // Each pool's episodes, one per cycle (plus one for the offset).
    let cycles = (minutes * 60 / PLANTED_CYCLE_S + 2) as usize;
    let kinds: Vec<Vec<Episode>> = (0..pools)
        .map(|_| {
            (0..cycles)
                .map(|_| {
                    if next() % 3 == 0 {
                        Episode::Pump
                    } else {
                        Episode::Fake
                    }
                })
                .collect()
        })
        .collect();
    // Where each cycle starts: where the ones before it ended.
    let levels: Vec<Vec<f64>> = kinds
        .iter()
        .map(|ks| {
            let mut l = 1.0;
            ks.iter()
                .map(|e| {
                    let start = l;
                    l *= planted_path(*e, PLANTED_CYCLE_S);
                    start
                })
                .collect()
        })
        .collect();
    let (b0, q0) = (1_000_000_000_000_000u64, 200 * LAMPORTS);
    let k = b0 as u128 * q0 as u128;
    for step in 1..=(minutes * 60 / step_s) {
        let s = step * step_s;
        let at = T0 + s * 1_000_000;
        for id in 0..pools {
            let t = s + (id as i64) * PLANTED_CYCLE_S / pools as i64;
            let cycle = (t / PLANTED_CYCLE_S) as usize;
            let (i, c) = (id as usize, cycle);
            let m = levels[i][c] * planted_path(kinds[i][c], t % PLANTED_CYCLE_S);
            // Constant product: the price is q²/k, so q moves with √m.
            let q = (q0 as f64 * m.sqrt()) as u64;
            let b = (k / q as u128) as u64;
            v.push(Event {
                seq: 0,
                event_time: at,
                available_at: at,
                source: Source::SolanaWs,
                instrument: Some(InstrumentId(id + 1)),
                evidence: None,
                body: Body::PoolReserves(PoolReserves {
                    slot: 1_000 + step as u64,
                    base_raw: b,
                    quote_raw: q,
                    price_quote: Some((q as f64 / 1e9) / (b as f64 / 1e6)),
                    virtual_quote: 0,
                }),
            });
        }
    }
    for (i, e) in v.iter_mut().enumerate() {
        e.seq = i as u64 + 1;
    }
    v
}

/// Writes events to an event log in `dir`.
pub fn write_log(dir: &std::path::Path, evs: &[Event]) -> anyhow::Result<()> {
    let mut w = mb_contracts::log::LogWriter::open(dir)?;
    for e in evs {
        w.append(e)?;
    }
    w.sync()?;
    Ok(())
}

/// The planted market's rule as a policy: enter on a one-minute log return
/// above `threshold`, take profit at `take_profit_pct`.
pub fn planted_policy(name: &str, threshold: f64, take_profit_pct: f64) -> Policy {
    Policy {
        contract: POLICY_CONTRACT,
        name: name.into(),
        version: 1,
        description: String::new(),
        mode: Mode::Paper,
        instruments: Selector::Tier("hot".into()),
        model: None,
        entry: format!("ret_1m > {threshold:?}"),
        exit: Exit {
            take_profit_pct,
            stop_loss_pct: 5.0,
            max_hold_s: 300,
            rule: String::new(),
        },
        size: Sizing {
            quote_per_trade: 0.5,
        },
        limits: Limits {
            max_positions: 3,
            max_notional_quote: 1.5,
            max_entries_per_hour: 60,
            max_slippage_bps: 300,
            min_liquidity_quote: 20.0,
            daily_loss_quote: 50.0,
        },
        invalidations: Invalidations {
            max_ref_gap_pct: 0.0,
            reserve_drop_pct: 0.0,
            reserve_drop_window_s: 60,
            rules: vec![],
        },
        latency_budget_ms: 5000,
        valid_from: 0,
        expires_at: i64::MAX,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kit_has_a_two_pool_token_and_model_entrants_that_score() {
        assert_eq!(mint_of(1), mint_of(2));
        assert_ne!(mint_of(1), mint_of(3));
        let mut m = Market::new(20);
        let (core, _) = hot_core_with(&mut m, 60, 2);
        assert_eq!(core.active_policies(), 3, "momentum and two entrants");
        let i = core.slot_of("entrant-0").unwrap();
        assert!(!core.enterable(i).is_empty());
    }
}
