use super::*;
use mb_contracts::*;
use mb_types::InstrumentId;

pub(crate) const T0: Ts = 1_796_000_000_000_000; // a boundary

fn mint(n: u8) -> Pubkey {
    Pubkey([n; 32])
}

pub(crate) fn instrument(id: u32, at: Ts) -> Event {
    Event {
        seq: 0,
        event_time: at,
        available_at: at,
        source: Source::Derived,
        instrument: Some(InstrumentId(id)),
        evidence: None,
        body: Body::Instrument(InstrumentInfo {
            def: InstrumentDef {
                id: InstrumentId(id),
                pool: mint(100 + id as u8),
                base_mint: mint(id as u8),
                quote_mint: *known::WSOL,
                base_decimals: 6,
                quote_decimals: 9,
                dex: "pumpswap".into(),
                symbol: format!("T{id}"),
            },
            created_at: Some(at - 7_200_000_000),
            tier: "hot".into(),
        }),
    }
}

pub(crate) fn reserves(id: u32, et: Ts, at: Ts, quote_sol: f64, px: f64) -> Event {
    Event {
        seq: 0,
        event_time: et,
        available_at: at,
        source: Source::SolanaWs,
        instrument: Some(InstrumentId(id)),
        evidence: None,
        body: Body::PoolReserves(PoolReserves {
            slot: 1,
            base_raw: 1,
            quote_raw: (quote_sol * 1e9) as u64,
            price_quote: Some(px),
            virtual_quote: 0,
        }),
    }
}

pub(crate) fn sol(at: Ts, usd: f64) -> Event {
    Event {
        seq: 0,
        event_time: at,
        available_at: at,
        source: Source::CoinGeckoRest,
        instrument: None,
        evidence: None,
        body: Body::PriceRef(PriceRef {
            asset: *known::WSOL,
            usd,
        }),
    }
}

pub(crate) fn trade(id: u32, et: Ts, at: Ts, side: Side, usd: f64, trader: u8) -> Event {
    Event {
        seq: 0,
        event_time: et,
        available_at: at,
        source: Source::CoinGeckoWs,
        instrument: Some(InstrumentId(id)),
        evidence: None,
        body: Body::Trade(Trade {
            id: format!("{et}-{trader}"),
            side,
            base_amount: 1000.0,
            quote_amount: usd / 200.0,
            price_usd: None,
            volume_usd: Some(usd),
            trader: Some(Pubkey([trader; 32])),
            block: None,
        }),
    }
}

pub(crate) fn regime(at: Ts, rising: f64) -> Event {
    Event {
        seq: 0,
        event_time: at - 2_000_000,
        available_at: at,
        source: Source::Derived,
        instrument: None,
        evidence: None,
        body: Body::Regime(Regime {
            sol_ret_1h: Some(0.01),
            sol_ret_24h: None,
            new_pools_1h: Some(40),
            rising_share_1h: Some(rising),
            longtail_volume_usd_1h: Some(2.5e6),
            pools: 20,
        }),
    }
}

pub(crate) fn network(at: Ts, tps: f64) -> Event {
    Event {
        seq: 0,
        event_time: at,
        available_at: at,
        source: Source::SolanaRpc,
        instrument: None,
        evidence: None,
        body: Body::Network(NetworkStat {
            slot: 1,
            tps: Some(tps),
            prio_fee_p50: Some(1000),
            prio_fee_p90: Some(5000),
        }),
    }
}

fn gap_brain(at: Ts) -> Event {
    Event {
        seq: 0,
        event_time: at,
        available_at: at,
        source: Source::Derived,
        instrument: None,
        evidence: None,
        body: Body::Gap(Gap {
            feed: "brain".into(),
            missing: None,
            reason: "restart".into(),
        }),
    }
}

/// A synthetic hour: two pools, a price walk on chain, trades from a few
/// traders, the SOL price moving, a market-wide reading and the network's
/// rate every few minutes.
pub(crate) fn stream() -> Vec<Event> {
    let mut v = vec![instrument(1, T0), instrument(2, T0), sol(T0, 200.0)];
    let mut px = 1e-6;
    for i in 0..3600i64 {
        let t = T0 + i * 1_000_000 + 1;
        px *= 1.0 + ((i * 7919) % 13 - 6) as f64 * 1e-4;
        v.push(reserves(1, t, t + 300, 80.0 + (i % 50) as f64, px));
        if i % 3 == 0 {
            let side = if i % 2 == 0 { Side::Buy } else { Side::Sell };
            v.push(trade(
                1,
                t - 2_000_000,
                t + 400,
                side,
                50.0 + (i % 7) as f64,
                (i % 23) as u8,
            ));
        }
        if i % 600 == 0 {
            v.push(sol(t + 500, 200.0 + (i / 600) as f64));
        }
        if i % 600 == 300 {
            v.push(regime(t + 600, (i / 600) as f64 / 10.0));
            v.push(network(t + 700, 3000.0 + i as f64));
        }
    }
    v
}

pub(crate) fn run_all(evs: &[Event]) -> Vec<FeatureVector> {
    let mut f = Features::new();
    let mut out = vec![];
    for e in evs {
        f.on_event(e, &mut out);
    }
    out
}

#[test]
fn snapshots_fall_on_boundaries_and_see_only_the_past() {
    let out = run_all(&stream());
    assert!(!out.is_empty());
    for v in &out {
        assert_eq!(v.at % BUCKET_US, 0);
    }
    // Pool 2 never had input: no vectors for it.
    assert!(out.iter().all(|v| v.instrument == InstrumentId(1)));
    let last = out.last().unwrap();
    let r = |n: &str| last.values[registry::index_of(n).unwrap()];
    assert!(r("price_usd") > 0.0);
    assert!(r("ret_5m").is_finite());
    assert!(r("rvol_5m") > 0.0);
    assert!(
        (r("trades_pm_5m") - 20.0).abs() < 1.0,
        "{}",
        r("trades_pm_5m")
    );
    assert!(r("unique_traders_5m") >= 20.0);
    assert!(r("quote_reserve_usd") > 80.0 * 200.0);
    assert!((r("pool_age_h") - 3.0).abs() < 0.01);
    assert!(r("holders").is_nan());
    // Market-wide: the latest reading (at 3300 s), and the network's rate.
    assert_eq!(r("mkt_rising_share_1h"), 0.5);
    assert_eq!(r("mkt_new_pools_1h"), 40.0);
    assert_eq!(r("mkt_longtail_volume_usd_1h"), 2.5e6);
    assert_eq!(r("mkt_sol_ret_1h"), 0.01);
    assert!(r("mkt_sol_ret_24h").is_nan());
    assert!(r("mkt_regime_age_s") >= 0.0 && r("mkt_regime_age_s") < 600.0);
    assert_eq!(r("net_tps"), 3000.0 + 3300.0);
}

/// A market-wide reading reaches every pool's vector from the boundary
/// after it became available, never before, and its age grows from there.
#[test]
fn market_readings_apply_from_when_they_were_available() {
    let mut evs = vec![
        instrument(1, T0),
        instrument(2, T0),
        sol(T0, 100.0),
        reserves(1, T0 + 1, T0 + 1, 50.0, 1e-6),
        reserves(2, T0 + 2, T0 + 2, 60.0, 2e-6),
    ];
    let avail = T0 + 25_000_000; // between the 20 s and 30 s boundaries
    evs.push(regime(avail, 0.7));
    for k in 1..=6 {
        let t = T0 + k * 10_000_000 + 5;
        evs.push(reserves(1, t, t, 50.0, 1e-6));
        evs.push(reserves(2, t, t, 60.0, 2e-6));
    }
    let out = run_all(&evs);
    let i = registry::index_of("mkt_rising_share_1h").unwrap();
    let age = registry::index_of("mkt_regime_age_s").unwrap();
    for v in &out {
        if v.at < avail {
            assert!(v.values[i].is_nan(), "at {}: saw it early", v.at - T0);
        } else {
            assert_eq!(v.values[i], 0.7);
            assert_eq!(v.values[age], (v.at - avail) as f64 / 1e6);
        }
    }
    // Both pools carry it at the same boundary.
    let at30: Vec<_> = out.iter().filter(|v| v.at == T0 + 30_000_000).collect();
    assert_eq!(at30.len(), 2);
    assert!(at30.iter().all(|v| v.values[i] == 0.7));
}

/// A reading made available just after a boundary leaves that boundary's
/// vectors untouched, byte for byte.
#[test]
fn a_market_reading_after_a_boundary_never_changes_it() {
    let base = stream();
    let mut evs = base.clone();
    let b = T0 + 1_800_000_000;
    let pos = evs.iter().position(|e| e.available_at > b + 1).unwrap();
    evs.insert(pos, regime(b + 1, 0.99));
    let with = run_all(&evs);
    let without = run_all(&base);
    let at = |vs: &[FeatureVector], t: Ts| -> Vec<FeatureVector> {
        vs.iter().filter(|v| v.at == t).cloned().collect()
    };
    assert_eq!(digest(&at(&with, b)), digest(&at(&without, b)));
    let i = registry::index_of("mkt_rising_share_1h").unwrap();
    assert_eq!(at(&with, b + BUCKET_US)[0].values[i], 0.99);
}

/// Same events, same vectors, byte for byte: the property live-vs-replay rests on.
#[test]
fn deterministic() {
    let a = run_all(&stream());
    let b = run_all(&stream());
    assert_eq!(digest(&a), digest(&b));
}

/// Delaying every input's availability shifts the outputs later and never
/// lets a vector see an event before it was available.
#[test]
fn look_ahead_guard() {
    let base = run_all(&stream());
    let delay = 60_000_000;
    let delayed: Vec<Event> = stream()
        .into_iter()
        .map(|mut e| {
            if !matches!(e.body, Body::Instrument(_)) {
                e.available_at += delay;
            }
            e
        })
        .collect();
    let late = run_all(&delayed);
    // Any vector at boundary B in the delayed run must equal the original
    // run's vector at B - delay in everything event-time-based that has fully
    // arrived; the simplest strict check: at a boundary B, the delayed run
    // must not know anything the original run knew only after B - delay.
    let find = |vs: &[FeatureVector], at: Ts| vs.iter().find(|v| v.at == at).cloned();
    let pick = T0 + 30 * 60 * 1_000_000;
    let orig_early = find(&base, pick - delay).unwrap();
    let late_now = find(&late, pick).unwrap();
    let i = registry::index_of("price_usd").unwrap();
    assert_eq!(orig_early.values[i], late_now.values[i]);
    // Market-wide readings move with their availability, age included.
    for name in ["mkt_rising_share_1h", "mkt_regime_age_s", "net_tps"] {
        let k = registry::index_of(name).unwrap();
        assert!(late_now.values[k].is_finite(), "{name}");
        assert_eq!(orig_early.values[k], late_now.values[k], "{name}");
    }
    let j = registry::index_of("trades_pm_5m").unwrap();
    // Trades are windowed by event time, so a delayed vector sees fewer trades
    // inside its window (the latest minute hasn't arrived), never more.
    assert!(late_now.values[j] <= find(&base, pick).unwrap().values[j]);

    // And an event made available after B never changes the vector at B.
    let mut evs = stream();
    let cut = evs.len() / 2;
    let b = boundary_at_or_after(evs[cut].available_at);
    // Insert it where the recorder would have: in available_at order.
    let extra = trade(1, b - 1_000_000, b + 1, Side::Buy, 1e9, 99);
    let pos = evs.iter().position(|e| e.available_at > b + 1).unwrap();
    evs.insert(pos, extra);
    let with_future = run_all(&evs);
    let without = run_all(&stream());
    let at_b = |vs: &[FeatureVector]| vs.iter().find(|v| v.at == b).cloned().unwrap();
    // NaN != NaN, so compare canonical bytes.
    assert_eq!(digest([&at_b(&with_future)]), digest([&at_b(&without)]));
}

#[test]
fn brain_restart_resets_state() {
    let mut evs = stream();
    let end = evs.last().unwrap().available_at + 10_000_000;
    evs.push(gap_brain(end));
    evs.push(reserves(1, end + 1, end + 1, 50.0, 1e-6));
    evs.push(sol(end + 2, 1.0));
    let out = run_all(&evs);
    // After the restart the pool is unknown until its Instrument event: no
    // vectors past `end`.
    assert!(out.iter().all(|v| v.at <= end));
}

#[test]
fn late_trades_land_where_they_happened() {
    let mut f = Features::new();
    let mut out = vec![];
    f.on_event(&instrument(1, T0), &mut out);
    f.on_event(&sol(T0, 100.0), &mut out);
    // A trade from 2 minutes earlier arriving now counts in the 5-minute window.
    let now = T0 + 600_000_000;
    f.on_event(
        &trade(1, now - 120_000_000, now, Side::Buy, 100.0, 1),
        &mut out,
    );
    f.on_event(&sol(now + BUCKET_US, 100.0), &mut out);
    let v = out.last().unwrap();
    assert_eq!(v.at, boundary_at_or_after(now));
    assert!((v.values[registry::index_of("trades_pm_5m").unwrap()] - 0.2).abs() < 1e-12);
    assert_eq!(
        v.values[registry::index_of("flow_imbalance_5m").unwrap()],
        1.0
    );
}

/// Vectors from the log equal vectors computed as the events arrived, from
/// the last brain restart, across hourly segments.
#[test]
fn replay_from_the_log_matches_live() {
    use mb_contracts::log::LogWriter;
    use std::ops::ControlFlow;
    let dir = tempfile::tempdir().unwrap();
    // Some history before a restart, then the run that "live" computed.
    let mut evs: Vec<Event> = stream()
        .into_iter()
        .map(|mut e| {
            e.available_at -= 2 * 3_600_000_000;
            e.event_time -= 2 * 3_600_000_000;
            e
        })
        .collect();
    let live_part = {
        let mut v = vec![gap_brain(T0 - 1)];
        v.extend(stream());
        v
    };
    evs.extend(live_part.iter().cloned());
    let mut w = LogWriter::open(dir.path()).unwrap();
    for (i, e) in evs.iter_mut().enumerate() {
        e.seq = i as u64 + 1;
        w.append(e).unwrap();
    }
    w.sync().unwrap();

    let mut live = vec![];
    let mut f = Features::new();
    for e in &evs {
        f.on_event(e, &mut live);
    }
    let from = T0 + 600_000_000;
    let to = T0 + 3_000_000_000;
    let expect: Vec<_> = live
        .iter()
        .filter(|v| v.at >= from && v.at <= to)
        .cloned()
        .collect();
    let mut got = vec![];
    let s = replay::run(dir.path(), from, to, |it| {
        if let replay::Item::Vector(v) = it {
            got.push(v.clone());
        }
        ControlFlow::Continue(())
    })
    .unwrap();
    assert!(!got.is_empty());
    assert_eq!(got.len(), expect.len());
    assert_eq!(digest(&got), digest(&expect));
    assert_eq!(s.digest, hex32::encode(&digest(&expect)));
    // It started at the restart, not at the beginning of the log.
    assert!(s.events_read < evs.len() as u64);
    assert_eq!(s.resets, 1);
    // The market-wide features came through the log too.
    let i = registry::index_of("mkt_rising_share_1h").unwrap();
    assert!(got.last().unwrap().values[i].is_finite());
    let j = registry::index_of("net_tps").unwrap();
    assert!(got.last().unwrap().values[j].is_finite());
}

/// The same swap from the stream, the trades poll and backfill counts once.
#[test]
fn a_trade_seen_twice_counts_once() {
    let mut f = Features::new();
    let mut out = vec![];
    f.on_event(&instrument(1, T0), &mut out);
    f.on_event(&sol(T0, 100.0), &mut out);
    let now = T0 + 600_000_000;
    let tr = trade(1, now - 120_000_000, now - 1000, Side::Buy, 100.0, 1);
    f.on_event(&tr, &mut out);
    f.on_event(
        &Event {
            available_at: now,
            ..tr.clone()
        },
        &mut out,
    );
    f.on_event(&sol(now + BUCKET_US, 100.0), &mut out);
    let v = out.last().unwrap();
    assert!((v.values[registry::index_of("trades_pm_5m").unwrap()] - 0.2).abs() < 1e-12);
}

/// A backfilled trade from hours ago does not replace a newer price.
#[test]
fn an_older_trade_does_not_replace_a_newer_price() {
    let mut f = Features::new();
    let mut out = vec![];
    let mut ev = instrument(1, T0);
    if let Body::Instrument(i) = &mut ev.body {
        i.def.quote_mint = Pubkey([77; 32]); // no on-chain or SOL price: CoinGecko's is used
    }
    f.on_event(&ev, &mut out);
    let now = T0 + 600_000_000;
    let mut fresh = trade(1, now - 1_000_000, now - 1000, Side::Buy, 100.0, 1);
    if let Body::Trade(t) = &mut fresh.body {
        t.price_usd = Some(2.0);
    }
    let mut old = trade(1, now - 7_200_000_000, now, Side::Sell, 100.0, 2);
    if let Body::Trade(t) = &mut old.body {
        t.price_usd = Some(1.0);
    }
    f.on_event(&fresh, &mut out);
    f.on_event(&old, &mut out);
    f.on_event(&sol(now + BUCKET_US, 100.0), &mut out);
    let v = out.last().unwrap();
    assert_eq!(v.values[registry::index_of("price_usd").unwrap()], 2.0);
}

// ---- Revision 3: stale chain price, vault flow, vector_at ----

fn value(v: &[f64; N], name: &str) -> f64 {
    v[registry::index_of(name).unwrap()]
}

/// A vault reading: raw balances (base 6 decimals, quote 9) at a slot.
fn vault(id: u32, t: Ts, slot: u64, base: u64, quote: u64) -> Event {
    Event {
        seq: 0,
        event_time: t,
        available_at: t,
        source: Source::SolanaWs,
        instrument: Some(InstrumentId(id)),
        evidence: None,
        body: Body::PoolReserves(PoolReserves {
            slot,
            base_raw: base,
            quote_raw: quote,
            price_quote: Some((quote as f64 / 1e9) / (base as f64 / 1e6)),
            virtual_quote: 0,
        }),
    }
}

fn pool_stats(id: u32, t: Ts, price_usd: f64) -> Event {
    Event {
        seq: 0,
        event_time: t,
        available_at: t,
        source: Source::CoinGeckoRest,
        instrument: Some(InstrumentId(id)),
        evidence: None,
        body: Body::PoolStats(PoolStats {
            price_usd: Some(price_usd),
            ..Default::default()
        }),
    }
}

fn gap(feed: &str, at: Ts) -> Event {
    Event {
        body: Body::Gap(Gap {
            feed: feed.into(),
            missing: None,
            reason: "disconnected".into(),
        }),
        ..gap_brain(at)
    }
}

/// Applies `evs`, then returns instrument `id`'s vector as of `t`.
fn at(evs: &[Event], id: u32, t: Ts) -> [f64; N] {
    let mut f = Features::new();
    let mut out = vec![];
    for e in evs {
        f.on_event(e, &mut out);
    }
    let mut v = [0.0; N];
    assert!(f.vector_at(InstrumentId(id), t, &mut v));
    v
}

const SOL: u64 = 1_000_000_000;
const TOK: u64 = 1_000_000;

#[test]
fn chain_price_wins_unless_coingecko_is_much_newer() {
    let base = vec![instrument(1, T0), sol(T0, 200.0)];
    // On chain: 100 SOL against 1e6 tokens = 1e-4 SOL = $0.02.
    let chain = vault(1, T0 + 1_000_000, 10, 1_000_000 * TOK, 100 * SOL);
    let px = |evs: &[Event]| value(&at(evs, 1, T0 + 600_000_000), "price_usd");

    // CoinGecko's price is newer, but within the grace: the chain keeps it
    // (a live pool that hasn't swapped since).
    let mut evs = base.clone();
    evs.push(chain.clone());
    evs.push(pool_stats(1, T0 + 500_000_000, 0.05));
    assert!((px(&evs) - 0.02).abs() < 1e-12, "{}", px(&evs));

    // CoinGecko's price is more than the grace newer (the stream went quiet
    // for good): it wins over the older chain reading.
    let mut evs = base.clone();
    evs.push(chain.clone());
    evs.push(pool_stats(1, T0 + 1_000_000 + CHAIN_GRACE_US + 1, 0.05));
    assert_eq!(
        value(&at(&evs, 1, T0 + 2 * CHAIN_GRACE_US), "price_usd"),
        0.05
    );

    // The chain reading is newer: it wins.
    let mut evs = base.clone();
    evs.push(pool_stats(1, T0 + 1_000, 0.05));
    evs.push(chain.clone());
    assert!((px(&evs) - 0.02).abs() < 1e-12, "{}", px(&evs));

    // A newer chain reading after CoinGecko's takes over again.
    let mut evs = base.clone();
    evs.push(chain);
    evs.push(pool_stats(1, T0 + 500_000_000, 0.05));
    evs.push(vault(1, T0 + 550_000_000, 11, 1_000_000 * TOK, 150 * SOL));
    assert!((px(&evs) - 0.03).abs() < 1e-12, "{}", px(&evs));

    // Chain newer but no SOL price to convert it: CoinGecko's, as before.
    let evs = vec![
        instrument(1, T0),
        pool_stats(1, T0 + 1_000, 0.05),
        vault(1, T0 + 2_000, 10, 1_000_000 * TOK, 100 * SOL),
    ];
    assert_eq!(px(&evs), 0.05);
}

#[test]
fn vault_deltas_are_classified_as_buys_sells_and_liquidity() {
    let t = |s: i64| T0 + s * 1_000_000;
    let evs = vec![
        instrument(1, T0),
        sol(T0, 200.0),
        // First reading: no flow from it.
        vault(1, t(1), 100, 1_000_000 * TOK, 100 * SOL),
        // Buy: 2 SOL in, tokens out.
        vault(1, t(2), 101, 980_000 * TOK, 102 * SOL),
        // Sell: 1 SOL out, tokens in.
        vault(1, t(3), 102, 990_000 * TOK, 101 * SOL),
        // Liquidity added (both up): not flow.
        vault(1, t(4), 103, 1_100_000 * TOK, 120 * SOL),
        // Liquidity removed (both down): 60 SOL out.
        vault(1, t(5), 104, 550_000 * TOK, 60 * SOL),
    ];
    let v = at(&evs, 1, t(8));
    assert!((value(&v, "vault_net_flow_1m") - 1.0).abs() < 1e-12);
    assert!((value(&v, "vault_buy_share_5m") - 2.0 / 3.0).abs() < 1e-12);
    assert_eq!(value(&v, "vault_swaps_pm_1m"), 2.0);
    // 60 SOL removed, 60 SOL left: half the pool.
    assert!((value(&v, "vault_liq_removed_1m") - 0.5).abs() < 1e-12);

    // A minute later the 1-minute window is empty; the 5-minute share stays.
    let v = at(&evs, 1, t(70));
    assert_eq!(value(&v, "vault_net_flow_1m"), 0.0);
    assert_eq!(value(&v, "vault_swaps_pm_1m"), 0.0);
    assert_eq!(value(&v, "vault_liq_removed_1m"), 0.0);
    assert!((value(&v, "vault_buy_share_5m") - 2.0 / 3.0).abs() < 1e-12);

    // One reading only: nothing to compare, NaN.
    let v = at(&evs[..3], 1, t(8));
    assert!(value(&v, "vault_net_flow_1m").is_nan());
    assert!(value(&v, "vault_buy_share_5m").is_nan());
    assert!(value(&v, "vault_swaps_pm_1m").is_nan());
    assert!(value(&v, "vault_liq_removed_1m").is_nan());
}

/// One swap arrives as two notifications (one per vault), each with the
/// other vault unchanged; the processed and confirmed streams may both send
/// them. Per slot it counts once, as the net change.
#[test]
fn one_swap_in_two_notifications_counts_once() {
    let t = |ms: i64| T0 + 1_000_000 + ms * 1000;
    let evs = vec![
        instrument(1, T0),
        sol(T0, 200.0),
        vault(1, t(0), 100, 1_000_000 * TOK, 100 * SOL),
        // Slot 101: the base vault first (quote unchanged), then the quote.
        vault(1, t(400), 101, 980_000 * TOK, 100 * SOL),
        vault(1, t(401), 101, 980_000 * TOK, 102 * SOL),
        // The same slot again from the other stream, in the same two steps.
        vault(1, t(900), 101, 980_000 * TOK, 100 * SOL),
        vault(1, t(901), 101, 980_000 * TOK, 102 * SOL),
    ];
    let v = at(&evs, 1, T0 + 5_000_000);
    assert!((value(&v, "vault_net_flow_1m") - 2.0).abs() < 1e-12);
    assert_eq!(value(&v, "vault_swaps_pm_1m"), 1.0);
    assert_eq!(value(&v, "vault_buy_share_5m"), 1.0);
}

#[test]
fn older_slot_readings_are_ignored() {
    let t = |s: i64| T0 + s * 1_000_000;
    let evs = vec![
        instrument(1, T0),
        sol(T0, 200.0),
        vault(1, t(1), 100, 1_000_000 * TOK, 100 * SOL),
        vault(1, t(2), 102, 980_000 * TOK, 102 * SOL), // buy, 2 SOL
        // Slot 101 arrives late (the confirmed stream behind the processed
        // one): no flow, no price, no reserve change.
        vault(1, t(3), 101, 1_000_000 * TOK, 50 * SOL),
    ];
    let v = at(&evs, 1, t(5));
    assert!((value(&v, "vault_net_flow_1m") - 2.0).abs() < 1e-12);
    assert_eq!(value(&v, "vault_swaps_pm_1m"), 1.0);
    assert_eq!(value(&v, "vault_liq_removed_1m"), 0.0);
    assert!((value(&v, "quote_reserve_usd") - 102.0 * 200.0).abs() < 1e-9);
    let px = 102.0 / 980_000.0 * 200.0;
    assert!((value(&v, "price_usd") - px).abs() < 1e-15);
    // It was still a reading: the age counts from it.
    assert_eq!(value(&v, "chain_age_s"), 2.0);
}

#[test]
fn a_stream_gap_forgets_the_last_reading() {
    let t = |s: i64| T0 + s * 1_000_000;
    let before = vec![
        instrument(1, T0),
        sol(T0, 200.0),
        vault(1, t(1), 100, 1_000_000 * TOK, 100 * SOL),
        vault(1, t(2), 101, 1_000_000 * TOK, 100 * SOL), // nothing moved
    ];
    // Across the outage the pool moved a lot; the next reading is a fresh
    // start, not one giant swap.
    let after = vault(1, t(20), 5_000, 500_000 * TOK, 200 * SOL);
    let mut evs = before.clone();
    evs.push(gap("solana_ws", t(10)));
    evs.push(after.clone());
    let v = at(&evs, 1, t(25));
    assert_eq!(value(&v, "vault_net_flow_1m"), 0.0);
    assert_eq!(value(&v, "vault_swaps_pm_1m"), 0.0);
    assert!(value(&v, "vault_buy_share_5m").is_nan());
    // The next reading after that compares with the fresh start.
    evs.push(vault(1, t(21), 5_001, 490_000 * TOK, 204 * SOL));
    let v = at(&evs, 1, t(25));
    assert!((value(&v, "vault_net_flow_1m") - 4.0).abs() < 1e-12);

    // A CoinGecko gap says nothing about the vaults: the delta counts.
    let mut evs = before.clone();
    evs.push(gap("coingecko_ws:G2", t(10)));
    evs.push(after.clone());
    let v = at(&evs, 1, t(25));
    assert!((value(&v, "vault_net_flow_1m") - 100.0).abs() < 1e-12);

    // A consumer told of dropped events forgets readings the same way.
    let mut f = Features::new();
    let mut out = vec![];
    for e in &before {
        f.on_event(e, &mut out);
    }
    f.forget_vault_readings();
    f.on_event(&after, &mut out);
    let mut v = [0.0; N];
    assert!(f.vector_at(InstrumentId(1), t(25), &mut v));
    assert_eq!(value(&v, "vault_net_flow_1m"), 0.0);
}

/// `stream()` with its vault readings made into swaps on a constant
/// product, one slot each, so the flow features have data.
fn flow_stream() -> Vec<Event> {
    let mut slot = 1_000;
    stream()
        .into_iter()
        .map(|mut e| {
            if let Body::PoolReserves(r) = &mut e.body {
                slot += 1;
                r.slot = slot;
                r.base_raw = (8e22 / r.quote_raw as f64) as u64;
                if slot % 97 == 0 {
                    r.base_raw /= 2; // now and then, liquidity leaves
                }
            }
            e
        })
        .collect()
}

/// At a boundary, `vector_at` is exactly the vector the snapshot emits.
#[test]
fn vector_at_a_boundary_equals_the_snapshot() {
    let evs = flow_stream();
    let mut f = Features::new();
    let mut out = vec![];
    let mut checked = 0;
    for e in &evs {
        let mut expect = vec![];
        if let Some(mut b) = f.next {
            while e.available_at > b {
                for id in [1, 2] {
                    let mut v = [0.0; N];
                    if f.vector_at(InstrumentId(id), b, &mut v) {
                        expect.push(FeatureVector {
                            at: b,
                            instrument: InstrumentId(id),
                            values: v,
                        });
                    }
                }
                // Unique traders counted by bucket equal a direct count.
                if let Some(Some(inst)) = f.insts.get(1)
                    && inst.had_trade
                    && let Some(v) = expect.last()
                {
                    let direct = inst.traders.values().filter(|t| **t > b - 300_000_000);
                    assert_eq!(value(&v.values, "unique_traders_5m"), direct.count() as f64);
                }
                b += BUCKET_US;
            }
        }
        out.clear();
        f.on_event(e, &mut out);
        assert_eq!(out.len(), expect.len());
        assert_eq!(digest(&out), digest(&expect));
        checked += out.len();
    }
    assert!(checked > 300, "{checked}");
    let mut v = [0.0; N];
    assert!(f.vector_at(InstrumentId(1), f.applied_to.unwrap(), &mut v));
    assert!(value(&v, "vault_swaps_pm_1m") > 0.0);
    assert!(value(&v, "vault_buy_share_5m").is_finite());
    assert!(value(&v, "vault_net_flow_1m").is_finite());
}

/// Between boundaries `vector_at` counts the bucket so far, and it refuses
/// once an event that was not yet available at `t` has been applied.
#[test]
fn vector_at_sees_the_current_bucket_and_never_the_future() {
    let t = T0 + 600_000_000;
    let mut f = Features::new();
    let mut out = vec![];
    f.on_event(&instrument(1, T0), &mut out);
    f.on_event(&sol(T0, 100.0), &mut out);
    f.on_event(
        &trade(1, t + 3_000_000, t + 3_000_000, Side::Buy, 100.0, 1),
        &mut out,
    );
    let mut v = [0.0; N];
    // Mid-bucket: the trade 3 s into the bucket is in the 5-minute window.
    assert!(f.vector_at(InstrumentId(1), t + 6_000_000, &mut v));
    assert!((value(&v, "trades_pm_5m") - 0.2).abs() < 1e-12);
    assert_eq!(value(&v, "unique_traders_5m"), 1.0);
    // Unknown instruments, and ones quiet for an hour, have no vector.
    assert!(!f.vector_at(InstrumentId(2), t + 6_000_000, &mut v));
    assert!(!f.vector_at(InstrumentId(1), t + 3_000_001 + QUIET_US, &mut v));
    // Contract: the caller applies events in order up to `t`. A late trade
    // that happened before `t` but became available after it would change
    // the answer, so once it is applied, `t` is refused.
    f.on_event(
        &trade(1, t + 4_000_000, t + 7_000_000, Side::Sell, 1e6, 2),
        &mut out,
    );
    assert!(!f.vector_at(InstrumentId(1), t + 6_000_000, &mut v));
    assert!(f.vector_at(InstrumentId(1), t + 7_000_000, &mut v));
    assert!((value(&v, "trades_pm_5m") - 0.4).abs() < 1e-12);
    assert_eq!(value(&v, "unique_traders_5m"), 2.0);
}

/// The engine's decide-only state emits no snapshots and decides on the
/// same vectors as the brain's.
#[test]
fn decide_only_emits_nothing_and_decides_alike() {
    let evs = flow_stream();
    let (mut full, mut lean) = (Features::new(), Features::decide_only());
    let (mut a, mut b) = (vec![], vec![]);
    let mut compared = 0;
    for e in &evs {
        full.on_event(e, &mut a);
        lean.on_event(e, &mut b);
        assert!(b.is_empty());
        let t = e.available_at;
        for id in [1, 2] {
            let (mut x, mut y) = ([0.0; N], [0.0; N]);
            let (ok_x, ok_y) = (
                full.vector_at(InstrumentId(id), t, &mut x),
                lean.vector_at(InstrumentId(id), t, &mut y),
            );
            assert_eq!(ok_x, ok_y);
            if ok_x {
                assert_eq!(x.map(f64::to_bits), y.map(f64::to_bits));
                compared += 1;
            }
        }
    }
    assert!(!a.is_empty() && compared > 300, "{compared}");
}

#[test]
fn a_pools_own_fee_reading_is_not_the_markets() {
    use mb_contracts::NetworkStat;
    let mut f = Features::new();
    let mut out = vec![];
    let reading = |instrument: Option<u32>, p90: u64| Event {
        seq: 0,
        event_time: 1,
        available_at: 1,
        source: mb_contracts::Source::SolanaRpc,
        instrument: instrument.map(InstrumentId),
        evidence: None,
        body: Body::Network(NetworkStat {
            slot: 1,
            tps: None,
            prio_fee_p50: Some(1),
            prio_fee_p90: Some(p90),
        }),
    };
    f.on_event(&reading(None, 2_000), &mut out);
    f.on_event(&reading(Some(7), 900_000), &mut out);
    assert_eq!(f.prio_p90, Some(2_000.0));
}
