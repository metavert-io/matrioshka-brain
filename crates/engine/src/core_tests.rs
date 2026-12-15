use super::*;
use mb_contracts::exec::{FeeBps, InputStream};
use mb_contracts::policy::*;
use mb_contracts::{Gap, InstrumentInfo, PoolReserves, PriceRef, Regime, Source};
use mb_types::known;

const T0: Ts = 1_796_000_000_000_000;
const S: i64 = 1_000_000;
const LAMPORTS: u64 = 1_000_000_000;

/// A token of its own per pool unless a test says otherwise.
fn mint(n: u32) -> mb_types::Pubkey {
    let mut b = [7u8; 32];
    b[..4].copy_from_slice(&n.to_le_bytes());
    mb_types::Pubkey(b)
}

fn def(id: u32) -> InstrumentDef {
    InstrumentDef {
        id: InstrumentId(id),
        pool: *known::USDC,
        base_mint: mint(id),
        quote_mint: *known::WSOL,
        base_decimals: 6,
        quote_decimals: 9,
        dex: "pumpswap".into(),
        symbol: format!("T{id}"),
    }
}

fn ev(at: Ts, instrument: Option<u32>, body: Body) -> Event {
    Event {
        seq: 0,
        event_time: at,
        available_at: at,
        source: Source::SolanaWs,
        instrument: instrument.map(InstrumentId),
        evidence: None,
        body,
    }
}

fn info(id: u32, at: Ts) -> Event {
    ev(
        at,
        Some(id),
        Body::Instrument(InstrumentInfo {
            def: def(id),
            created_at: Some(at - 3600 * S),
            tier: "hot".into(),
        }),
    )
}

fn sol(at: Ts) -> Event {
    ev(
        at,
        None,
        Body::PriceRef(PriceRef {
            asset: *known::WSOL,
            usd: 200.0,
        }),
    )
}

fn reserves(id: u32, at: Ts, slot: u64, base: u64, quote: u64) -> Event {
    ev(
        at,
        Some(id),
        Body::PoolReserves(PoolReserves {
            slot,
            base_raw: base,
            quote_raw: quote,
            price_quote: Some((quote as f64 / 1e9) / (base as f64 / 1e6)),
            virtual_quote: 0,
        }),
    )
}

fn policy(entry: &str) -> Policy {
    Policy {
        contract: POLICY_CONTRACT,
        name: "test".into(),
        version: 1,
        description: String::new(),
        mode: Mode::Paper,
        instruments: Selector::Tier("hot".into()),
        model: None,
        entry: entry.into(),
        exit: Exit {
            take_profit_pct: 10.0,
            stop_loss_pct: 5.0,
            max_hold_s: 600,
            rule: String::new(),
        },
        size: Sizing {
            quote_per_trade: 0.5,
        },
        limits: Limits {
            max_positions: 3,
            max_notional_quote: 1.5,
            max_entries_per_hour: 6,
            max_slippage_bps: 300,
            min_liquidity_quote: 20.0,
            daily_loss_quote: 1.0,
        },
        invalidations: Invalidations {
            max_ref_gap_pct: 0.0,
            reserve_drop_pct: 30.0,
            reserve_drop_window_s: 60,
            rules: vec![],
        },
        latency_budget_ms: 1500,
        valid_from: 0,
        expires_at: i64::MAX,
    }
}

fn load(c: &mut Core, p: Policy, out: &mut Vec<Record>) {
    let hash = *blake3::hash(&p.canonical_bytes()).as_bytes();
    c.load_policy(compile(p, hash, None).unwrap(), out);
}

const FLAT: FeeBps = FeeBps {
    lp: 25,
    protocol: 5,
    creator: 0,
};

/// A core with one hot pool (100 SOL against 1e9 tokens), SOL at $200 and
/// fee rates known.
fn setup(fees: bool) -> (Core, Vec<Record>) {
    let mut c = Core::new(CoreConfig::default());
    let mut out = vec![];
    let st = Stages::default();
    c.on_event(&info(1, T0), T0, st, &mut out);
    c.on_event(&sol(T0), T0, st, &mut out);
    if fees {
        c.on_pool_params(
            &PoolParams {
                id: InstrumentId(1),
                fees: FLAT,
                fees_source: "swap_event".into(),
                base_supply: 1_000_000_000_000_000,
                at: T0,
                sandwich_rate_bps: 0,
            },
            &mut out,
        );
    }
    (c, out)
}

/// Buyers push the price up: every second 0.5 SOL in, constant product.
fn pump(c: &mut Core, out: &mut Vec<Record>, from: Ts, secs: i64, start: (u64, u64)) -> (u64, u64) {
    let (mut b, mut q) = start;
    let k = b as u128 * q as u128;
    for i in 0..secs {
        q += LAMPORTS / 2;
        b = (k / q as u128) as u64;
        let at = from + i * S;
        c.on_event(
            &reserves(1, at, 1000 + (at - T0) as u64 / S as u64, b, q),
            at,
            Stages::default(),
            out,
        );
    }
    (b, q)
}

fn kinds(out: &[Record]) -> Vec<&'static str> {
    out.iter().map(|r| r.kind()).collect()
}

fn refusals(out: &[Record]) -> Vec<String> {
    out.iter()
        .filter_map(|r| match r {
            Record::Refusal(x) => Some(x.check.clone()),
            _ => None,
        })
        .collect()
}

const START: (u64, u64) = (1_000_000_000_000_000, 100 * LAMPORTS);

#[test]
fn momentum_round_trip_enters_fills_and_takes_profit() {
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("vault_net_flow_1m > 1"), &mut out);
    // 1 SOL of net buying takes 3 readings; the entry fills one slot later.
    let end = pump(&mut c, &mut out, T0 + S, 40, START);
    let intents: Vec<&Intent> = out
        .iter()
        .filter_map(|r| match r {
            Record::Intent(i) => Some(&**i),
            _ => None,
        })
        .collect();
    assert_eq!(intents[0].side, Side::Buy);
    assert_eq!(intents[0].reason, "entry");
    assert_eq!(intents[0].amount_in, LAMPORTS / 2);
    assert_eq!(intents[0].inputs[0].0, "vault_net_flow_1m");
    let fill = out
        .iter()
        .find_map(|r| match r {
            Record::Fill(f) if f.intent == intents[0].id => Some(f.clone()),
            _ => None,
        })
        .unwrap();
    assert!(fill.ok, "{fill:?}");
    assert_eq!(fill.latency_us, 400_000, "the configured fill latency");
    // Nothing traded between the decision and 400 ms later: the expected
    // price, exactly.
    assert!(fill.slippage_bps.abs() < 1e-9, "{}", fill.slippage_bps);
    // 40 s of buying lifts the price well past +10%: take profit.
    let outcome = out
        .iter()
        .find_map(|r| match r {
            Record::Outcome(o) => Some(o.clone()),
            _ => None,
        })
        .expect("a closed position");
    assert_eq!(outcome.exit_reason, "take_profit");
    assert!(outcome.pnl_pct >= 10.0, "{}", outcome.pnl_pct);
    assert!(c.statuses()[0].realized_pnl_today > 0.0);
    let _ = end;
}

#[test]
fn stop_loss_and_max_hold_close_positions() {
    let (mut c, mut out) = setup(true);
    let mut p = policy("vault_net_flow_1m > 1");
    p.limits.max_entries_per_hour = 1;
    load(&mut c, p, &mut out);
    let (b, q) = pump(&mut c, &mut out, T0 + S, 4, START);
    // Sellers: 1 SOL out per second.
    let k = b as u128 * q as u128;
    let mut q2 = q;
    for i in 0..15 {
        q2 -= LAMPORTS;
        let b2 = (k / q2 as u128) as u64;
        let at = T0 + (10 + i) * S;
        c.on_event(
            &reserves(1, at, 2000 + i as u64, b2, q2),
            at,
            Stages::default(),
            &mut out,
        );
    }
    let o = out
        .iter()
        .find_map(|r| match r {
            Record::Outcome(o) => Some(o.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{:?}", kinds(&out)));
    assert_eq!(o.exit_reason, "stop_loss");
    assert!(o.pnl_pct <= -5.0);

    // Max hold: enter, then nothing moves; a tick past 600 s closes it.
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("vault_net_flow_1m > 1"), &mut out);
    pump(&mut c, &mut out, T0 + S, 4, START);
    c.on_tick(T0 + 700 * S, &mut out);
    c.on_tick(T0 + 701 * S, &mut out);
    let o = out
        .iter()
        .find_map(|r| match r {
            Record::Outcome(o) => Some(o.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{:?}", out));
    assert_eq!(o.exit_reason, "max_hold");
}

#[test]
fn each_risk_check_refuses_and_is_recorded() {
    // No fee rates yet.
    let (mut c, mut out) = setup(false);
    load(&mut c, policy("price_usd > 0"), &mut out);
    pump(&mut c, &mut out, T0 + S, 2, START);
    assert_eq!(refusals(&out), vec!["fee_unknown"]);
    assert!(!kinds(&out).contains(&"intent"));

    // Kill switch.
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("price_usd > 0"), &mut out);
    c.on_kill(true, false, "owner", &mut out);
    pump(&mut c, &mut out, T0 + S, 2, START);
    assert_eq!(refusals(&out), vec!["kill_switch"]);

    // Stale: the reading was taken 5 s before it arrived, budget 1.5 s.
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("price_usd > 0"), &mut out);
    let mut e = reserves(1, T0 + S, 5, START.0, START.1);
    e.event_time = T0 - 4 * S;
    c.on_event(&e, T0 + S, Stages::default(), &mut out);
    assert_eq!(refusals(&out), vec!["stale"]);

    // A stream gap: unknown until fresh data.
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("price_usd > 0"), &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    out.clear();
    let gap = ev(
        T0 + 2 * S,
        None,
        Body::Gap(Gap {
            feed: "solana_ws".into(),
            missing: None,
            reason: "x".into(),
        }),
    );
    c.on_event(&gap, T0 + 2 * S, Stages::default(), &mut out);
    assert!(c.pools[1].stale);

    // The drained pool: half the quote leaves in one reading.
    let (mut c, mut out) = setup(true);
    let mut p = policy("price_usd > 0");
    p.limits.max_positions = 1;
    p.limits.max_notional_quote = 0.5;
    load(&mut c, p, &mut out);
    c.kill = true; // hold entries while the history fills
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    c.kill = false;
    out.clear();
    c.on_event(
        &reserves(1, T0 + 2 * S, 6, START.0 / 2, START.1 / 2),
        T0 + 2 * S,
        Stages::default(),
        &mut out,
    );
    assert_eq!(refusals(&out), vec!["reserve_drop"]);

    // Too little liquidity: 10 SOL against a 20 SOL floor.
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("price_usd > 0"), &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, 10 * LAMPORTS),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    assert_eq!(refusals(&out), vec!["min_liquidity"]);

    // Position limits: one per pool, at most 1 here, so a second pool is refused.
    let (mut c, mut out) = setup(true);
    c.on_event(&info(2, T0), T0, Stages::default(), &mut out);
    c.on_pool_params(
        &PoolParams {
            id: InstrumentId(2),
            fees: FLAT,
            fees_source: "swap_event".into(),
            base_supply: 1,
            at: T0,
            sandwich_rate_bps: 0,
        },
        &mut out,
    );
    let mut p = policy("price_usd > 0");
    p.limits.max_positions = 1;
    load(&mut c, p, &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    c.on_event(
        &reserves(2, T0 + 2 * S, 5, START.0, START.1),
        T0 + 2 * S,
        Stages::default(),
        &mut out,
    );
    assert_eq!(refusals(&out), vec!["max_positions"]);

    // Refusals are rate-limited per check: the same one again within a minute
    // is not recorded twice.
    c.on_event(
        &reserves(2, T0 + 3 * S, 6, START.0, START.1),
        T0 + 3 * S,
        Stages::default(),
        &mut out,
    );
    assert_eq!(refusals(&out).len(), 1);
}

#[test]
fn kill_with_flatten_closes_open_positions() {
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("price_usd > 0"), &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    c.on_tick(T0 + 2 * S, &mut out);
    assert_eq!(c.open_positions(), 1);
    c.on_kill(true, true, "owner", &mut out);
    c.on_tick(T0 + 3 * S, &mut out);
    assert_eq!(c.open_positions(), 0);
    let o = out
        .iter()
        .find_map(|r| match r {
            Record::Outcome(o) => Some(o.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(o.exit_reason, "kill");
    // Round trip at an unchanged price: 0.5 SOL against 100 SOL moves the
    // price ~0.5% each way, plus 30 bps of fees each way.
    assert!(o.pnl_pct < -1.4 && o.pnl_pct > -1.8, "{}", o.pnl_pct);
}

#[test]
fn policy_lifecycle_expiry_suspend_and_hash_check() {
    let (mut c, mut out) = setup(true);
    let mut p = policy("price_usd > 0");
    p.valid_from = T0 + 10 * S;
    p.expires_at = T0 + 20 * S;
    let hash = *blake3::hash(&p.canonical_bytes()).as_bytes();
    assert!(
        compile(p.clone(), [0; 32], None)
            .unwrap_err()
            .contains("hash")
    );
    assert!(
        compile(
            policy("nope > 1"),
            *blake3::hash(&policy("nope > 1").canonical_bytes()).as_bytes(),
            None
        )
        .unwrap_err()
        .contains("entry")
    );
    c.load_policy(compile(p, hash, None).unwrap(), &mut out);
    assert_eq!(c.statuses()[0].state, PolicyState::Pending);
    c.on_tick(T0 + 11 * S, &mut out);
    assert_eq!(c.statuses()[0].state, PolicyState::Active);
    c.on_policy_cmd(
        "test",
        &PolicyCmd::Suspend {
            reason: "owner".into(),
        },
        &mut out,
    );
    assert_eq!(c.statuses()[0].state, PolicyState::Suspended);
    c.on_event(
        &reserves(1, T0 + 12 * S, 5, START.0, START.1),
        T0 + 12 * S,
        Stages::default(),
        &mut out,
    );
    assert!(
        !kinds(&out).contains(&"intent"),
        "suspended policies don't enter"
    );
    c.on_policy_cmd("test", &PolicyCmd::Resume, &mut out);
    assert_eq!(c.statuses()[0].state, PolicyState::Active);
    c.on_tick(T0 + 21 * S, &mut out);
    assert_eq!(c.statuses()[0].state, PolicyState::Expired);
}

#[test]
fn same_inputs_same_decisions() {
    let run = || {
        let (mut c, mut out) = setup(true);
        load(&mut c, policy("vault_net_flow_1m > 1"), &mut out);
        pump(&mut c, &mut out, T0 + S, 40, START);
        c.on_tick(T0 + 900 * S, &mut out);
        out
    };
    let (a, b) = (run(), run());
    assert!(a.iter().any(|r| r.kind() == "outcome"));
    assert_eq!(decisions_digest(&a), decisions_digest(&b));
    assert_eq!(a.len(), b.len());
}

#[test]
fn restore_rebuilds_positions_and_cancels_unfilled_entries() {
    // Live: an entry that filled.
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("price_usd > 0"), &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    c.on_tick(T0 + 2 * S, &mut out);
    assert_eq!(c.open_positions(), 1);

    // Restart: the position, the policy and the fees come back.
    let mut c2 = Core::new(CoreConfig::default());
    let mut sink = vec![];
    let r = c2.restore(&out, &mut sink);
    assert_eq!(
        (r.policies, r.open_positions, r.cancelled_entries),
        (1, 1, 0)
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(sink.is_empty());
    // It can exit what it holds: flatten.
    c2.on_event(
        &info(1, T0 + 3 * S),
        T0 + 3 * S,
        Stages::default(),
        &mut sink,
    );
    c2.on_event(
        &reserves(1, T0 + 3 * S, 9, START.0, START.1),
        T0 + 3 * S,
        Stages::default(),
        &mut sink,
    );
    c2.on_kill(true, true, "owner", &mut sink);
    c2.on_tick(T0 + 4 * S, &mut sink);
    assert_eq!(c2.open_positions(), 0);
    assert!(sink.iter().any(|r| r.kind() == "outcome"));

    // A crash between intent and fill: the entry is cancelled, on record.
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("price_usd > 0"), &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    assert!(kinds(&out).contains(&"intent") && !kinds(&out).contains(&"fill"));
    let mut c3 = Core::new(CoreConfig::default());
    let mut sink = vec![];
    let r = c3.restore(&out, &mut sink);
    assert_eq!((r.open_positions, r.cancelled_entries), (0, 1));
    let Record::Fill(f) = &sink[0] else { panic!() };
    assert_eq!(f.failure, "engine_restart");
    // Ids continue past the journal's.
    assert!(c3.next_intent > 1 && c3.next_position > 1);
}

#[test]
fn feed_updates_compose_with_the_other_side() {
    let (mut c, mut out) = setup(true);
    let u = crate::feed::VaultUpdate {
        id: InstrumentId(1),
        base: false,
        amount: 101 * LAMPORTS,
        slot: 7,
        received_at: T0 + 2 * S,
        slot_seen_at: 0,
        enqueued_at: 0,
    };
    assert!(c.compose_feed(&u).is_none(), "needs a seed first");
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    let e = c.compose_feed(&u).unwrap();
    let Body::PoolReserves(r) = &e.body else {
        panic!()
    };
    assert_eq!(
        (r.base_raw, r.quote_raw, r.slot),
        (START.0, 101 * LAMPORTS, 7)
    );
    assert_eq!(e.source, mb_contracts::Source::SolanaProcessed);
    assert!(
        c.compose_feed(&crate::feed::VaultUpdate { slot: 4, ..u })
            .is_none(),
        "older slot"
    );
}

#[test]
fn an_engine_feed_gap_waits_for_a_fresh_seed() {
    let (mut c, mut out) = setup(true);
    let u = crate::feed::VaultUpdate {
        id: InstrumentId(1),
        base: false,
        amount: 101 * LAMPORTS,
        slot: 9,
        received_at: T0 + 3 * S,
        slot_seen_at: 0,
        enqueued_at: 0,
    };
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    let gap = |feed: &str| {
        ev(
            T0 + 2 * S,
            None,
            Body::Gap(Gap {
                feed: feed.into(),
                missing: None,
                reason: "test".into(),
            }),
        )
    };
    // The brain's stream sends full readings: its gap only marks pools stale.
    c.on_event(&gap("solana_ws"), T0 + 2 * S, Stages::default(), &mut out);
    assert!(c.compose_feed(&u).is_some());
    // A gap in the engine's feed may have hidden a vault update.
    c.on_event(&gap(ENGINE_FEED), T0 + 2 * S, Stages::default(), &mut out);
    assert!(c.compose_feed(&u).is_none(), "waits for a reseed");
    c.on_event(
        &reserves(1, T0 + 3 * S, 8, START.0, START.1),
        T0 + 3 * S,
        Stages::default(),
        &mut out,
    );
    assert!(c.compose_feed(&u).is_some());
}

#[test]
fn a_drained_pool_gets_one_exit_per_reading_then_a_write_off() {
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("price_usd > 0"), &mut out);
    let st = Stages::default();
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        st,
        &mut out,
    );
    c.on_tick(T0 + 2 * S, &mut out);
    assert_eq!(c.open_positions(), 1);
    // The pool is drained: nothing to sell into.
    c.on_event(
        &reserves(1, T0 + 3 * S, 6, START.0, 0),
        T0 + 3 * S,
        st,
        &mut out,
    );
    for i in 0..1000 {
        c.on_tick(T0 + 4 * S + i * 100_000, &mut out);
    }
    let sells = |out: &[Record]| {
        out.iter()
            .filter(|r| matches!(r, Record::Intent(i) if i.side == Side::Sell))
            .count()
    };
    assert_eq!(sells(&out), 1, "no retry until a new reading");
    c.on_event(
        &reserves(1, T0 + 200 * S, 7, START.0, 0),
        T0 + 200 * S,
        st,
        &mut out,
    );
    c.on_tick(T0 + 201 * S, &mut out);
    assert_eq!(sells(&out), 2, "one retry for the new reading");
    // An hour past the policy's maximum hold, it is written off.
    c.on_tick(T0 + (600 + 3600 + 10) * S, &mut out);
    let o = out
        .iter()
        .find_map(|r| match r {
            Record::Outcome(o) => Some(o),
            _ => None,
        })
        .expect("written off");
    assert_eq!((o.exit_reason.as_str(), o.quote_out), ("written_off", 0));
    assert_eq!(c.open_positions(), 0);
}

#[test]
fn a_fresh_core_reports_before_any_input() {
    // The clock starts at its minimum: nothing may overflow before the
    // first input sets it.
    let mut c = Core::new(CoreConfig::default());
    let mut out = vec![];
    load(&mut c, policy("price_usd > 0"), &mut out);
    let _ = c.statuses();
    c.on_tick(T0, &mut out);
    let _ = c.statuses();
}

#[test]
fn policies_start_and_expire_on_the_event_that_crosses_their_times() {
    let (mut c, mut out) = setup(true);
    let mut p = policy("price_usd > 0");
    p.valid_from = T0 + 10 * S;
    p.expires_at = T0 + 20 * S;
    load(&mut c, p, &mut out);
    let st = Stages::default();
    // Before valid_from: no entry.
    c.on_event(
        &reserves(1, T0 + 5 * S, 5, START.0, START.1),
        T0 + 5 * S,
        st,
        &mut out,
    );
    assert!(!kinds(&out).contains(&"intent"));
    // The first event past valid_from decides, without waiting for a tick.
    c.on_event(
        &reserves(1, T0 + 11 * S, 6, START.0, START.1),
        T0 + 11 * S,
        st,
        &mut out,
    );
    assert!(kinds(&out).contains(&"intent"));
    out.clear();
    // Past expires_at, an event alone ends it: no further entries.
    c.on_event(
        &reserves(1, T0 + 21 * S, 7, START.0, START.1),
        T0 + 21 * S,
        st,
        &mut out,
    );
    assert!(out.iter().any(|r| matches!(
        r,
        Record::PolicyState {
            state: PolicyState::Expired,
            ..
        }
    )));
    assert!(
        !out.iter()
            .any(|r| matches!(r, Record::Intent(i) if i.side == Side::Buy))
    );
}

/// Acceptance 7: when the engine's feed pauses at the Helius budget it sends
/// a gap; from then on nothing enters on the last reading, however long the
/// pause, and trading resumes on the first fresh one.
#[test]
fn the_budget_pause_stops_entries_until_fresh_readings() {
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("price_usd > 0"), &mut out);
    let st = Stages::default();
    c.kill = true; // the reading arrives with entries held
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        st,
        &mut out,
    );
    c.kill = false;
    let paused = ev(
        T0 + 2 * S,
        None,
        Body::Gap(Gap {
            feed: ENGINE_FEED.into(),
            missing: None,
            reason: "daily Helius budget reached".into(),
        }),
    );
    c.on_event(&paused, T0 + 2 * S, st, &mut out);
    out.clear();
    // An hour of ticks and other inputs while paused.
    for i in 0..36_000 {
        c.on_tick(T0 + 3 * S + i * 100_000, &mut out);
    }
    c.on_event(&sol(T0 + 3_700 * S), T0 + 3_700 * S, st, &mut out);
    assert!(!kinds(&out).contains(&"intent"), "{:?}", kinds(&out));
    assert!(refusals(&out).iter().all(|r| r == "stale"));
    // The feed is back after midnight: a fresh reading trades.
    c.on_event(
        &reserves(1, T0 + 3_800 * S, 50, START.0, START.1),
        T0 + 3_800 * S,
        st,
        &mut out,
    );
    c.on_tick(T0 + 3_801 * S, &mut out);
    assert!(kinds(&out).contains(&"intent"));
}

/// A live session's journal: one entry filled, then flattened by the owner
/// and closed (fill, then outcome).
fn entered_and_closed() -> Vec<Record> {
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("price_usd > 0"), &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    c.on_tick(T0 + 2 * S, &mut out);
    c.on_kill(true, true, "owner", &mut out);
    c.on_tick(T0 + 4 * S, &mut out);
    assert_eq!(c.open_positions(), 0);
    out
}

fn sells(out: &[Record]) -> usize {
    out.iter()
        .filter(|r| matches!(r, Record::Intent(i) if i.side == Side::Sell))
        .count()
}

/// Restored positions are valued on live reserves only: the ticks before
/// the first reading must not read empty pools as a total loss.
#[test]
fn restored_positions_wait_for_a_live_reading() {
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("price_usd > 0"), &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    c.on_tick(T0 + 2 * S, &mut out);
    assert_eq!(c.open_positions(), 1);

    let mut c2 = Core::new(CoreConfig::default());
    let mut sink = vec![];
    c2.restore(&out, &mut sink);
    c2.kill = true; // entries held; exits still run
    let st = Stages::default();
    c2.on_event(&info(1, T0 + 3 * S), T0 + 3 * S, st, &mut sink);
    c2.on_event(&sol(T0 + 3 * S), T0 + 3 * S, st, &mut sink);
    for i in 0..50 {
        c2.on_tick(T0 + 3 * S + i * 100_000, &mut sink);
    }
    assert_eq!(sells(&sink), 0, "no exit on an empty pool");
    // The first reading: the price has not moved, so it holds.
    c2.on_event(
        &reserves(1, T0 + 9 * S, 9, START.0, START.1),
        T0 + 9 * S,
        st,
        &mut sink,
    );
    c2.on_tick(T0 + 10 * S, &mut sink);
    assert_eq!(sells(&sink), 0);
    assert_eq!(c2.open_positions(), 1);
}

/// A crash between an exit's fill and its outcome: the restart closes the
/// position with the outcome live would have written, once, and never
/// sells again.
#[test]
fn a_sold_position_without_its_outcome_closes_on_restore() {
    let out = entered_and_closed();
    let outcome = out
        .iter()
        .find(|r| matches!(r, Record::Outcome(_)))
        .cloned()
        .unwrap();
    let lost: Vec<Record> = out
        .into_iter()
        .filter(|r| !matches!(r, Record::Outcome(_)))
        .collect();
    let mut c = Core::new(CoreConfig::default());
    let mut sink = vec![];
    let r = c.restore(&lost, &mut sink);
    assert_eq!((r.open_positions, r.recovered_outcomes), (0, 1));
    assert_eq!(sink, vec![outcome.clone()]);
    let Record::Outcome(o) = &outcome else {
        panic!()
    };
    assert!((c.realized_today - o.pnl_quote as f64 / 1e9).abs() < 1e-12);
    // Restoring the repaired journal finds nothing left to do.
    let mut repaired = lost.clone();
    repaired.extend(sink);
    let mut c2 = Core::new(CoreConfig::default());
    let mut sink2 = vec![];
    let r = c2.restore(&repaired, &mut sink2);
    assert_eq!((r.open_positions, r.recovered_outcomes), (0, 0));
    assert!(sink2.is_empty());
}

/// Daily loss limits count today's closes (UTC) only, wherever the
/// journal's days fall.
#[test]
fn restored_daily_pnl_is_todays_only() {
    let out = entered_and_closed();
    let mut c = Core::new(CoreConfig::default());
    c.restore(&out, &mut vec![]);
    assert!(c.realized_today != 0.0, "closed today: counts");

    let mut next_day = out.clone();
    next_day.push(Record::Inputs(vec![InputRef {
        stream: InputStream::Tick,
        key: 0,
        at: T0 + 86_400 * S,
    }]));
    let mut c = Core::new(CoreConfig::default());
    c.restore(&next_day, &mut vec![]);
    assert_eq!(c.realized_today, 0.0, "yesterday's close does not count");
    assert!(c.slots.iter().all(|s| s.realized_today == 0.0));
}

/// Invalidation rules suspend the whole policy on any reading, whether or
/// not it would enter; what it holds still exits.
#[test]
fn an_invalidation_rule_suspends_the_policy() {
    // It would never enter: the rule is checked anyway.
    let (mut c, mut out) = setup(true);
    let mut p = policy("price_usd < 0");
    p.invalidations.rules = vec!["price_usd > 0".into()];
    load(&mut c, p, &mut out);
    pump(&mut c, &mut out, T0 + S, 1, START);
    assert_eq!(c.slots[0].state, PolicyState::Suspended);
    assert!(c.slots[0].reason.contains("invalidation rule 0"));
    assert!(out.iter().any(
        |r| matches!(r, Record::PolicyState { state, .. } if *state == PolicyState::Suspended)
    ));

    // Holding a position when the rule fires: no new entries, and the
    // position still takes its profit.
    let (mut c, mut out) = setup(true);
    let mut p = policy("price_usd > 0");
    p.limits.max_positions = 1;
    p.limits.max_notional_quote = 0.5;
    p.invalidations.rules = vec!["price_usd > 0.0000205".into()];
    load(&mut c, p, &mut out);
    let at = pump(&mut c, &mut out, T0 + S, 1, START);
    c.on_tick(T0 + 2 * S, &mut out);
    assert_eq!(c.open_positions(), 1);
    pump(&mut c, &mut out, T0 + 3 * S, 40, at);
    c.on_tick(T0 + 60 * S, &mut out);
    assert_eq!(c.slots[0].state, PolicyState::Suspended);
    let buys = out
        .iter()
        .filter(|r| matches!(r, Record::Intent(i) if i.side == Side::Buy))
        .count();
    assert_eq!(buys, 1);
    assert!(
        out.iter()
            .any(|r| matches!(r, Record::Outcome(o) if o.exit_reason == "take_profit"))
    );
}

/// Flatten while an entry is still filling: it is sold the moment it
/// fills, and nothing stays open.
#[test]
fn flatten_closes_an_entry_still_filling() {
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("price_usd > 0"), &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    assert!(kinds(&out).contains(&"intent") && !kinds(&out).contains(&"fill"));
    c.on_kill(true, true, "owner", &mut out);
    assert_eq!(sells(&out), 0, "nothing to sell yet");
    c.on_tick(T0 + 2 * S, &mut out);
    c.on_tick(T0 + 3 * S, &mut out);
    assert_eq!(c.open_positions(), 0);
    assert!(
        out.iter()
            .any(|r| matches!(r, Record::Outcome(o) if o.exit_reason == "kill"))
    );
}

/// A reading that jumps the clock past both a pending policy's start and
/// its expiry: it expires, and never enters.
#[test]
fn a_policy_crossed_past_its_expiry_never_activates() {
    let (mut c, mut out) = setup(true);
    let mut p = policy("price_usd > 0");
    p.valid_from = T0 + 2 * S;
    p.expires_at = T0 + 3 * S;
    load(&mut c, p, &mut out);
    assert_eq!(c.slots[0].state, PolicyState::Pending);
    pump(&mut c, &mut out, T0 + 5 * S, 1, START);
    assert_eq!(c.slots[0].state, PolicyState::Expired);
    assert!(!kinds(&out).contains(&"intent"));
}

fn market(at: Ts, rising: f64) -> Event {
    ev(
        at,
        None,
        Body::Regime(Regime {
            rising_share_1h: Some(rising),
            ..Default::default()
        }),
    )
}

/// Policies read the market-wide features like any other: an entry can
/// wait for a rising long tail, and an invalidation rule can suspend the
/// policy when the long tail falls.
#[test]
fn market_readings_gate_entries_and_can_suspend_a_policy() {
    let buys = |out: &[Record]| {
        out.iter()
            .filter(|r| matches!(r, Record::Intent(i) if i.side == Side::Buy))
            .count()
    };
    for (rising, expect) in [(0.2, 0), (0.8, 1)] {
        let (mut c, mut out) = setup(true);
        c.on_event(&market(T0, rising), T0, Stages::default(), &mut out);
        let mut p = policy("vault_net_flow_1m > 1 and mkt_rising_share_1h > 0.5");
        p.limits.max_positions = 1;
        p.limits.max_notional_quote = 0.5;
        load(&mut c, p, &mut out);
        pump(&mut c, &mut out, T0 + S, 5, START);
        assert_eq!(buys(&out), expect, "rising share {rising}");
    }

    let (mut c, mut out) = setup(true);
    let mut p = policy("price_usd < 0");
    p.invalidations.rules = vec!["mkt_rising_share_1h < 0.3".into()];
    load(&mut c, p, &mut out);
    c.on_event(
        &market(T0 + S / 2, 0.1),
        T0 + S / 2,
        Stages::default(),
        &mut out,
    );
    pump(&mut c, &mut out, T0 + S, 1, START);
    assert_eq!(c.slots[0].state, PolicyState::Suspended);
    assert!(
        c.slots[0].reason.contains("mkt_rising_share_1h"),
        "{}",
        c.slots[0].reason
    );
}

/// A second pool of the same token, quoted in SOL, with its fees known.
fn second_pool(c: &mut Core, out: &mut Vec<Record>, at: Ts) {
    let mut d = def(2);
    d.base_mint = mint(1);
    c.on_event(
        &ev(
            at,
            Some(2),
            Body::Instrument(InstrumentInfo {
                def: d,
                created_at: Some(at - 3600 * S),
                tier: "hot".into(),
            }),
        ),
        at,
        Stages::default(),
        out,
    );
    c.on_pool_params(
        &PoolParams {
            id: InstrumentId(2),
            fees: FLAT,
            fees_source: "swap_event".into(),
            base_supply: 1,
            at,
            sandwich_rate_bps: 0,
        },
        out,
    );
}

#[test]
fn a_position_bought_in_one_pool_is_sold_in_another_that_pays_more() {
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("vault_net_flow_1m > 1"), &mut out);
    // Buying lifts pool 1 until the entry fills there (no take-profit yet).
    let (b, q) = pump(&mut c, &mut out, T0 + S, 5, START);
    let entry = out
        .iter()
        .find_map(|r| match r {
            Record::Intent(i) if i.side == Side::Buy => Some(i.clone()),
            _ => None,
        })
        .expect("an entry");
    assert_eq!(entry.instrument, InstrumentId(1));
    assert_eq!(entry.asset, mint(1));
    assert_eq!(entry.route.purpose, Purpose::Enter);
    assert_eq!(entry.route.legs.len(), 1);
    let leg = &entry.route.legs[0];
    assert_eq!(leg.pool, Some(InstrumentId(1)));
    assert_eq!((leg.mint_in, leg.mint_out), (*known::WSOL, mint(1)));
    assert!(leg.expected_fees > 0);
    assert!(
        !out.iter().any(|r| matches!(r, Record::Outcome(_))),
        "still open"
    );
    // The same token trades at twice pool 1's price in pool 2. Its reading
    // values the position there, and the policy doesn't buy the token again.
    let at = T0 + 7 * S;
    second_pool(&mut c, &mut out, at);
    c.on_event(
        &reserves(2, at, 5000, b, 2 * q),
        at,
        Stages::default(),
        &mut out,
    );
    // Another reading lets the exit's fill come due.
    let later = at + 2 * S;
    c.on_event(
        &reserves(2, later, 5001, b, 2 * q),
        later,
        Stages::default(),
        &mut out,
    );
    let buys = out
        .iter()
        .filter(|r| matches!(r, Record::Intent(i) if i.side == Side::Buy))
        .count();
    assert_eq!(buys, 1, "one position per token, whichever pool");
    let exit = out
        .iter()
        .find_map(|r| match r {
            Record::Intent(i) if i.side == Side::Sell => Some(i.clone()),
            _ => None,
        })
        .expect("an exit");
    assert_eq!(exit.instrument, InstrumentId(2), "sold where it pays most");
    assert_eq!(exit.reason, "take_profit");
    assert_eq!(exit.route.purpose, Purpose::Exit);
    assert_eq!(
        (exit.route.legs[0].mint_in, exit.route.legs[0].mint_out),
        (mint(1), *known::WSOL)
    );
    let o = out
        .iter()
        .find_map(|r| match r {
            Record::Outcome(o) => Some(o.clone()),
            _ => None,
        })
        .expect("closed");
    assert_eq!(
        (o.instrument, o.exit_instrument),
        (InstrumentId(1), InstrumentId(2))
    );
    assert_eq!(o.asset, mint(1));
    // Paid what pool 2 gives for it, less pool 2's fees, and the network.
    let sw = amm::sell(entry_base(&out, entry.id), b, 2 * q, 0, FLAT).unwrap();
    assert_eq!(o.quote_out, sw.amount_out);
    assert!(o.network_quote > 0);
    assert_eq!(
        o.pnl_quote,
        sw.amount_out as i64 - entry.amount_in as i64 - o.network_quote
    );
}

#[test]
fn a_pool_of_another_quote_mint_never_takes_the_exit() {
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("vault_net_flow_1m > 1"), &mut out);
    let (b, q) = pump(&mut c, &mut out, T0 + S, 5, START);
    // Same token, but quoted in USDC: a SOL position can't sell there.
    let at = T0 + 7 * S;
    let mut d = def(2);
    d.base_mint = mint(1);
    d.quote_mint = *known::USDC;
    c.on_instrument(&d);
    c.on_pool_params(
        &PoolParams {
            id: InstrumentId(2),
            fees: FLAT,
            fees_source: "swap_event".into(),
            base_supply: 1,
            at,
            sandwich_rate_bps: 0,
        },
        &mut out,
    );
    c.on_event(
        &reserves(2, at, 5000, b, 4 * q),
        at,
        Stages::default(),
        &mut out,
    );
    assert!(
        !out.iter()
            .any(|r| matches!(r, Record::Intent(i) if i.side == Side::Sell)),
        "no exit priced in a USDC pool"
    );
}

/// What the entry `intent` bought.
fn entry_base(out: &[Record], intent: u64) -> u64 {
    out.iter()
        .find_map(|r| match r {
            Record::Fill(f) if f.intent == intent && f.ok => Some(f.amount_out),
            _ => None,
        })
        .expect("the entry filled")
}

#[test]
fn an_entry_signalled_in_one_pool_buys_in_the_tokens_cheapest_fresh_pool() {
    let (mut c, mut out) = setup(true);
    // Pool 2: the same token, as deep, with lower fees.
    let mut d = def(2);
    d.base_mint = mint(1);
    c.on_instrument(&d);
    c.on_pool_params(
        &PoolParams {
            id: InstrumentId(2),
            fees: FeeBps {
                lp: 5,
                protocol: 0,
                creator: 0,
            },
            fees_source: "swap_event".into(),
            base_supply: 1,
            at: T0,
            sandwich_rate_bps: 0,
        },
        &mut out,
    );
    c.on_event(
        &reserves(2, T0 + S / 2, 900, START.0, START.1),
        T0 + S / 2,
        Stages::default(),
        &mut out,
    );
    load(&mut c, policy("price_usd > 0"), &mut out);
    // Pool 1's reading signals the entry.
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    let entry = out
        .iter()
        .find_map(|r| match r {
            Record::Intent(i) if i.side == Side::Buy => Some(i.clone()),
            _ => None,
        })
        .expect("an entry");
    assert_eq!(entry.instrument, InstrumentId(2), "the cheaper pool");
    assert_eq!(entry.route.legs[0].pool, Some(InstrumentId(2)));
    let cheap = crate::venue::buy(
        Venue::PumpSwap,
        &PoolState {
            base_raw: START.0,
            quote_raw: START.1,
            virtual_quote: 0,
            fees: FeeBps {
                lp: 5,
                protocol: 0,
                creator: 0,
            },
            math: mb_contracts::exec::VENUE_MATH,
        },
        entry.amount_in,
    )
    .unwrap();
    assert_eq!(entry.expected_out, cheap.amount_out);

    // Once pool 2's reading is older than the policy's latency budget, the
    // next entry signal buys in pool 1 again.
    let (mut c, mut out) = setup(true);
    c.on_instrument(&d);
    c.on_pool_params(
        &PoolParams {
            id: InstrumentId(2),
            fees: FeeBps::default(),
            fees_source: "swap_event".into(),
            base_supply: 1,
            at: T0,
            sandwich_rate_bps: 0,
        },
        &mut out,
    );
    c.on_event(
        &reserves(2, T0, 900, START.0, START.1),
        T0,
        Stages::default(),
        &mut out,
    );
    load(&mut c, policy("price_usd > 0"), &mut out);
    c.on_event(
        &reserves(1, T0 + 5 * S, 5, START.0, START.1),
        T0 + 5 * S,
        Stages::default(),
        &mut out,
    );
    let entry = out
        .iter()
        .find_map(|r| match r {
            Record::Intent(i) if i.side == Side::Buy => Some(i.clone()),
            _ => None,
        })
        .expect("an entry");
    assert_eq!(
        entry.instrument,
        InstrumentId(1),
        "pool 2's reading is stale"
    );
}

fn fills(out: &[Record]) -> Vec<Fill> {
    out.iter()
        .filter_map(|r| match r {
            Record::Fill(f) => Some((**f).clone()),
            _ => None,
        })
        .collect()
}

/// The program can debit a unit less than a buy may spend; the fill and
/// the position record what it took.
#[test]
fn a_buy_records_what_the_program_debits() {
    let (mut c, mut out) = setup(true);
    let mut p = policy("price_usd > 0");
    // At these fee rates, 0.500001519 SOL buys for one lamport less.
    p.size.quote_per_trade = 0.500_001_519;
    load(&mut c, p, &mut out);
    let st = Stages::default();
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        st,
        &mut out,
    );
    c.on_tick(T0 + 2 * S, &mut out);
    let intent = out
        .iter()
        .find_map(|r| match r {
            Record::Intent(i) => Some(i.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(intent.amount_in, 500_001_519);
    let fill = &fills(&out)[0];
    assert!(fill.ok, "{fill:?}");
    assert_eq!(fill.amount_in, 500_001_518);
    assert!(fill.slippage_bps.abs() < 1e-9, "{}", fill.slippage_bps);
    assert_eq!(c.positions[0].quote_in, 500_001_518);
}

/// A sale the program would fill for nothing (dust against a vault with
/// one lamport) is a failed fill: the position stays open for a retry.
#[test]
fn a_sale_worth_nothing_keeps_the_position() {
    let (mut c, mut out) = setup(true);
    load(&mut c, policy("price_usd > 0"), &mut out);
    let st = Stages::default();
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        st,
        &mut out,
    );
    c.on_tick(T0 + 2 * S, &mut out);
    assert_eq!(c.open_positions(), 1);
    let base = c.positions[0].base;
    assert_eq!(
        amm::sell(base, START.0, 1, 0, FLAT).map(|s| s.amount_out),
        Some(0)
    );
    c.on_event(
        &reserves(1, T0 + 3 * S, 6, START.0, 1),
        T0 + 3 * S,
        st,
        &mut out,
    );
    c.on_kill(true, true, "owner", &mut out);
    c.on_tick(T0 + 4 * S, &mut out);
    let sold = fills(&out);
    let last = sold.last().unwrap();
    assert!(!last.ok);
    assert_eq!(last.failure, "no_liquidity");
    assert_eq!(c.open_positions(), 1);
}

fn net(at: Ts, pool: Option<u32>, p50: u64, p90: u64) -> Event {
    ev(
        at,
        pool,
        Body::Network(mb_contracts::NetworkStat {
            slot: 1,
            tps: None,
            prio_fee_p50: Some(p50),
            prio_fee_p90: Some(p90),
        }),
    )
}

#[test]
fn a_round_trip_charges_every_cost_exactly_once() {
    let (mut c, mut out) = setup(true);
    let costs = c.cfg.costs;
    // Network-wide fees, then a reading on pool 1's own accounts, which wins.
    c.on_event(
        &net(T0, None, 1_000, 2_000),
        T0,
        Stages::default(),
        &mut out,
    );
    c.on_event(
        &net(T0, Some(1), 10_000, 300_000),
        T0,
        Stages::default(),
        &mut out,
    );
    load(&mut c, policy("vault_net_flow_1m > 1"), &mut out);
    pump(&mut c, &mut out, T0 + S, 40, START);
    let fills: Vec<Fill> = out
        .iter()
        .filter_map(|r| match r {
            Record::Fill(f) => Some((**f).clone()),
            _ => None,
        })
        .collect();
    assert!(fills.len() >= 2, "an entry and its exit first");
    // 120k CU at the 90th percentile of pool 1's fees: 300k µlamports/CU.
    let prio = 120_000 * 300_000 / 1_000_000;
    let leg = NetworkCost {
        base: costs.base_fee,
        priority: prio,
        tip: costs.tip,
        rent: 0,
    };
    let rent = costs.token_account_rent as i64;
    assert_eq!(
        fills[0].network,
        NetworkCost { rent, ..leg },
        "entry opens the token account"
    );
    assert_eq!(
        fills[1].network,
        NetworkCost { rent: -rent, ..leg },
        "exit closes it"
    );
    let o = out
        .iter()
        .find_map(|r| match r {
            Record::Outcome(o) => Some(o.clone()),
            _ => None,
        })
        .unwrap();
    // Rent comes back: twice the base fee, priority fee and tip.
    let paid = 2 * (costs.base_fee + prio + costs.tip) as i64;
    assert_eq!(o.network_quote, paid);
    assert_eq!(o.pnl_quote, o.quote_out as i64 - o.quote_in as i64 - paid);
    // The day's P&L is the outcomes' and nothing else (no failed fills).
    assert!(fills.iter().all(|f| f.ok));
    let total: i64 = out
        .iter()
        .filter_map(|r| match r {
            Record::Outcome(o) => Some(o.pnl_quote),
            _ => None,
        })
        .sum();
    assert!((c.realized_today - total as f64 / 1e9).abs() < 1e-12);
}

#[test]
fn a_failed_transaction_pays_its_fees_and_changes_no_position() {
    let (mut c, mut out) = setup(true);
    let costs = c.cfg.costs;
    let mut p = policy("price_usd > 0");
    p.limits.max_slippage_bps = 1;
    load(&mut c, p, &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    // Someone buys hard before the entry lands: past the slippage limit.
    c.on_event(
        &reserves(1, T0 + S + 200_000, 6, START.0 / 2, START.1 * 2),
        T0 + S + 200_000,
        Stages::default(),
        &mut out,
    );
    c.on_tick(T0 + 2 * S, &mut out);
    let f = out
        .iter()
        .find_map(|r| match r {
            Record::Fill(f) => Some((**f).clone()),
            _ => None,
        })
        .unwrap();
    assert!(!f.ok);
    assert_eq!(f.failure, "slippage");
    // No defaults overridden: the default priority bid, no tip, no rent.
    let prio = 120_000 * costs.priority_default / 1_000_000;
    assert_eq!(
        f.network,
        NetworkCost {
            base: costs.base_fee,
            priority: prio,
            tip: 0,
            rent: 0
        }
    );
    assert_eq!(c.open_positions(), 0);
    assert!((c.realized_today + (costs.base_fee + prio) as f64 / 1e9).abs() < 1e-12);
}

/// Jupiter quotes both ways at `usd` per SOL (no spread), valid 60 s.
fn quotes(c: &mut Core, out: &mut Vec<Record>, at: Ts, usd: f64) {
    let q = |mint_in, mint_out, amount_in: u64, amount_out: u64| {
        ev(
            at,
            None,
            Body::Quote(mb_contracts::ExternalQuote {
                venue: Venue::Jupiter,
                mint_in,
                mint_out,
                amount_in,
                amount_out,
                min_out: amount_out,
                slippage_bps: 50,
                context_slot: None,
                price_impact_pct: None,
                route_label: "test".into(),
                valid_for_us: 60 * S as u64,
            }),
        )
    };
    let usdc_per_sol = (usd * 1e6) as u64;
    c.on_event(
        &q(*known::USDC, *known::WSOL, usdc_per_sol, LAMPORTS),
        at,
        Stages::default(),
        out,
    );
    c.on_event(
        &q(*known::WSOL, *known::USDC, LAMPORTS, usdc_per_sol),
        at,
        Stages::default(),
        out,
    );
}

fn sol_at(c: &mut Core, out: &mut Vec<Record>, at: Ts, usd: f64) {
    let mut e = sol(at);
    if let Body::PriceRef(r) = &mut e.body {
        r.usd = usd;
    }
    c.on_event(&e, at, Stages::default(), out);
}

/// One round trip: enter at SOL $200, flatten at $220. Returns the outcome.
fn trip(currency: Currency) -> (Outcome, Vec<Record>) {
    let (mut c, mut out) = setup(true);
    c.on_currency(currency, &mut out);
    quotes(&mut c, &mut out, T0, 200.0);
    load(&mut c, policy("price_usd > 0"), &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    c.on_tick(T0 + 2 * S, &mut out);
    assert_eq!(c.open_positions(), 1, "{:?}", refusals(&out));
    sol_at(&mut c, &mut out, T0 + 3 * S, 220.0);
    quotes(&mut c, &mut out, T0 + 3 * S, 220.0);
    c.on_kill(true, true, "test", &mut out);
    c.on_tick(T0 + 4 * S, &mut out);
    let o = out
        .iter()
        .find_map(|r| match r {
            Record::Outcome(o) => Some((**o).clone()),
            _ => None,
        })
        .expect("closed");
    (o, out)
}

#[test]
fn the_same_trade_in_sol_and_usdc_differs_by_the_hops_and_sols_move() {
    let (s, _) = trip(Currency::Sol);
    let (u, out) = trip(Currency::Usdc);
    assert_eq!((s.currency, u.currency), (Currency::Sol, Currency::Usdc));
    // The same SOL went in (the hop bought exactly 0.5 SOL) and came out.
    assert_eq!((u.quote_in, u.quote_out), (s.quote_in, s.quote_out));
    assert_eq!(u.usdc_in, 100_000_000, "0.5 SOL at $200");
    assert_eq!(
        u.usdc_out,
        s.quote_out * 220 / 1000,
        "out through the $220 hop"
    );
    // The hops' compute (and nothing else) is the extra network cost.
    let hops = u.network_quote - s.network_quote;
    assert!(hops > 0);
    let (sol_open, sol_close) = (200.0, 220.0);
    // USDC P&L = SOL P&L at the close, plus SOL's move on what went in,
    // less the hops.
    let from_sol = (s.pnl_quote as f64 / 1e9) * sol_close
        + (s.quote_in as f64 / 1e9) * (sol_close - sol_open)
        - (hops as f64 / 1e9) * sol_close;
    assert!(
        (u.pnl_usdc as f64 / 1e6 - from_sol).abs() < 2e-6,
        "{} vs {from_sol}",
        u.pnl_usdc as f64 / 1e6
    );
    assert!(u.pnl_usdc > 0 && s.pnl_quote < 0, "SOL's rise wins in USDC");
    // Both legs of each transaction are on record: the hop first on entry,
    // last on exit, each marked as Jupiter (not modelled).
    let intents: Vec<&Intent> = out
        .iter()
        .filter_map(|r| match r {
            Record::Intent(i) => Some(&**i),
            _ => None,
        })
        .collect();
    assert_eq!(intents[0].route.legs[0].venue, Venue::Jupiter);
    assert_eq!(intents[0].route.legs[0].mint_in, *known::USDC);
    assert_eq!(intents[1].route.legs.last().unwrap().venue, Venue::Jupiter);
}

#[test]
fn a_usdc_entry_needs_a_valid_quote() {
    let (mut c, mut out) = setup(true);
    c.on_currency(Currency::Usdc, &mut out);
    quotes(&mut c, &mut out, T0, 200.0);
    load(&mut c, policy("price_usd > 0"), &mut out);
    // The quotes are 61 s old: stale.
    let at = T0 + 61 * S;
    c.on_event(
        &reserves(1, at, 5, START.0, START.1),
        at,
        Stages::default(),
        &mut out,
    );
    assert_eq!(refusals(&out), vec!["hop_quote_stale"]);
    assert_eq!(c.open_positions(), 0);
}

#[test]
fn the_currency_changes_without_a_restart_and_open_positions_keep_theirs() {
    let (mut c, mut out) = setup(true);
    quotes(&mut c, &mut out, T0, 200.0);
    let mut p = policy("price_usd > 0");
    p.instruments = Selector::Ids(vec![InstrumentId(1), InstrumentId(3)]);
    load(&mut c, p, &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    c.on_tick(T0 + 2 * S, &mut out);
    // Switched while pool 1's position is open.
    c.on_currency(Currency::Usdc, &mut out);
    assert!(out.iter().any(|r| matches!(
        r,
        Record::Currency {
            currency: Currency::Usdc,
            ..
        }
    )));
    c.on_event(
        &info(3, T0 + 2 * S),
        T0 + 2 * S,
        Stages::default(),
        &mut out,
    );
    c.on_pool_params(
        &PoolParams {
            id: InstrumentId(3),
            fees: FLAT,
            fees_source: "swap_event".into(),
            base_supply: 1,
            at: T0,
            sandwich_rate_bps: 0,
        },
        &mut out,
    );
    c.on_event(
        &reserves(3, T0 + 3 * S, 5, START.0, START.1),
        T0 + 3 * S,
        Stages::default(),
        &mut out,
    );
    c.on_tick(T0 + 4 * S, &mut out);
    c.on_kill(true, true, "test", &mut out);
    c.on_tick(T0 + 5 * S, &mut out);
    let closed: Vec<Outcome> = out
        .iter()
        .filter_map(|r| match r {
            Record::Outcome(o) => Some((**o).clone()),
            _ => None,
        })
        .collect();
    assert_eq!(closed.len(), 2);
    let by_pool = |id| {
        closed
            .iter()
            .find(|o| o.instrument == InstrumentId(id))
            .unwrap()
    };
    assert_eq!(
        by_pool(1).currency,
        Currency::Sol,
        "opened before the switch"
    );
    assert_eq!(by_pool(3).currency, Currency::Usdc, "opened after it");
}

#[test]
fn in_usdc_mode_the_loss_limit_counts_usdc_losses() {
    // SOL falls from $200 to $150 while the token holds its SOL price: a
    // small loss in SOL, a large one in USDC.
    let (mut c, mut out) = setup(true);
    c.on_currency(Currency::Usdc, &mut out);
    quotes(&mut c, &mut out, T0, 200.0);
    let mut p = policy("price_usd > 0");
    p.limits.daily_loss_quote = 0.1;
    load(&mut c, p, &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    c.on_tick(T0 + 2 * S, &mut out);
    sol_at(&mut c, &mut out, T0 + 3 * S, 150.0);
    quotes(&mut c, &mut out, T0 + 3 * S, 150.0);
    c.on_kill(true, true, "test", &mut out);
    c.on_tick(T0 + 4 * S, &mut out);
    c.on_kill(false, false, "test", &mut out);
    let o = out
        .iter()
        .find_map(|r| match r {
            Record::Outcome(o) => Some((**o).clone()),
            _ => None,
        })
        .unwrap();
    assert!(
        o.pnl_quote > -10_000_000,
        "under 0.01 SOL lost in SOL: {}",
        o.pnl_quote
    );
    assert!(
        o.pnl_usdc < -20_000_000,
        "over $20 lost in USDC: {}",
        o.pnl_usdc
    );
    // 0.13+ SOL-equivalent lost: past the 0.1 limit, so no new entry.
    quotes(&mut c, &mut out, T0 + 5 * S, 150.0);
    c.on_event(
        &reserves(1, T0 + 5 * S, 9, START.0, START.1),
        T0 + 5 * S,
        Stages::default(),
        &mut out,
    );
    assert!(
        refusals(&out).contains(&"daily_loss".to_string()),
        "{:?}",
        refusals(&out)
    );
}

fn realistic() -> Core {
    let mut c = Core::new(CoreConfig {
        landing: LandingModel::PESSIMISTIC,
        ..CoreConfig::default()
    });
    let mut out = vec![];
    c.on_event(&info(1, T0), T0, Stages::default(), &mut out);
    c.on_event(&sol(T0), T0, Stages::default(), &mut out);
    c
}

#[test]
fn fixed_seeds_give_fixed_landing_delays_from_the_distribution() {
    let c = realistic();
    let d: Vec<i64> = (1..=2000).map(|id| c.landing_delay(id)).collect();
    // The same seed, the same delays.
    let again: Vec<i64> = (1..=2000).map(|id| realistic().landing_delay(id)).collect();
    assert_eq!(d, again);
    // Another seed, other delays.
    let mut other = realistic();
    other.cfg.landing.seed ^= 1;
    assert_ne!(
        d,
        (1..=2000)
            .map(|id| other.landing_delay(id))
            .collect::<Vec<_>>()
    );
    // The draws follow the configured percentiles (0.8 s median, 2.5 s at
    // the 90th).
    let mut s = d.clone();
    s.sort_unstable();
    let q = |p: f64| s[(p * s.len() as f64) as usize];
    assert!((700_000..900_000).contains(&q(0.5)), "{}", q(0.5));
    assert!((2_200_000..2_800_000).contains(&q(0.9)), "{}", q(0.9));
    assert!(*s.last().unwrap() <= 9_000_000);
}

#[test]
fn a_stop_loss_in_a_crash_fills_below_its_level() {
    let mut c = realistic();
    let mut out = vec![];
    c.on_pool_params(
        &PoolParams {
            id: InstrumentId(1),
            fees: FLAT,
            fees_source: "swap_event".into(),
            base_supply: 1,
            at: T0,
            sandwich_rate_bps: 0,
        },
        &mut out,
    );
    c.cfg.landing.fail_bps = 0;
    c.cfg.landing.fail_per_move_bps = 0;
    load(&mut c, policy("price_usd > 0"), &mut out);
    let (b, q) = START;
    c.on_event(
        &reserves(1, T0 + S, 5, b, q),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    // Readings every 100 ms until the entry lands.
    let mut t = T0 + S;
    while c.open_positions() == 1 && !out.iter().any(|r| matches!(r, Record::Fill(_))) {
        t += S / 10;
        c.on_event(&reserves(1, t, 6, b, q), t, Stages::default(), &mut out);
    }
    // Then the pool's SOL drains 2% every 100 ms: past the 5% stop within
    // a few readings, and far past it by the time the exit lands.
    let mut quote = q;
    for k in 0..200 {
        t += S / 10;
        quote = quote * 98 / 100;
        let base = (b as u128 * q as u128 / quote as u128) as u64;
        c.on_event(
            &reserves(1, t, 100 + k, base, quote),
            t,
            Stages::default(),
            &mut out,
        );
    }
    let o = out
        .iter()
        .find_map(|r| match r {
            Record::Outcome(o) => Some((**o).clone()),
            _ => None,
        })
        .expect("stopped out");
    assert_eq!(o.exit_reason, "stop_loss");
    assert!(
        o.pnl_pct < -10.0,
        "slid well past the 5% stop: {}",
        o.pnl_pct
    );
}

#[test]
fn two_policies_buying_one_pool_at_once_pay_different_prices() {
    let mut c = realistic();
    let mut out = vec![];
    c.cfg.landing.fail_bps = 0;
    c.cfg.landing.delay_us = [400_000; 4];
    c.on_pool_params(
        &PoolParams {
            id: InstrumentId(1),
            fees: FLAT,
            fees_source: "swap_event".into(),
            base_supply: 1,
            at: T0,
            sandwich_rate_bps: 0,
        },
        &mut out,
    );
    for name in ["a", "b"] {
        let mut p = policy("price_usd > 0");
        p.name = name.into();
        load(&mut c, p, &mut out);
    }
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    c.on_tick(T0 + 2 * S, &mut out);
    let fills: Vec<Fill> = out
        .iter()
        .filter_map(|r| match r {
            Record::Fill(f) => Some((**f).clone()),
            _ => None,
        })
        .collect();
    assert_eq!(fills.len(), 2);
    assert!(fills.iter().all(|f| f.ok));
    // The second bought after the first moved the pool: fewer tokens.
    assert!(fills[1].amount_out < fills[0].amount_out, "{fills:?}");
    // Our impact is still in the next reading of the same reserves.
    let before = c.pools[1].quote_raw;
    c.on_event(
        &reserves(1, T0 + 3 * S, 9, START.0, START.1),
        T0 + 3 * S,
        Stages::default(),
        &mut out,
    );
    assert!(
        c.pools[1].quote_raw > START.1,
        "{} vs {}",
        c.pools[1].quote_raw,
        START.1
    );
    assert!(c.pools[1].quote_raw <= before);
}

#[test]
fn after_a_failed_entry_the_signal_must_reset_before_re_entry() {
    let mut c = realistic();
    let mut out = vec![];
    // Every transaction fails to land.
    c.cfg.landing.fail_bps = 10_000;
    c.on_pool_params(
        &PoolParams {
            id: InstrumentId(1),
            fees: FLAT,
            fees_source: "swap_event".into(),
            base_supply: 1,
            at: T0,
            sandwich_rate_bps: 0,
        },
        &mut out,
    );
    load(&mut c, policy("vault_net_flow_1m > 1"), &mut out);
    let entries = |out: &[Record]| {
        out.iter()
            .filter(|r| matches!(r, Record::Intent(i) if i.side == Side::Buy))
            .count()
    };
    // Buying keeps the signal on: one attempt, no chasing.
    let (b, q) = pump(&mut c, &mut out, T0 + S, 20, START);
    assert_eq!(entries(&out), 1);
    let f = out
        .iter()
        .find_map(|r| match r {
            Record::Fill(f) => Some((**f).clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(f.failure, "not_landed");
    assert_eq!(
        f.network,
        NetworkCost::default(),
        "never landed: nothing paid"
    );
    // A quiet two minutes: the net flow over the last minute falls to zero
    // and the signal resets; then buying again may enter again.
    let mut t = T0 + 21 * S;
    for _ in 0..120 {
        let slot = 1000 + ((t - T0) / S) as u64;
        c.on_event(&reserves(1, t, slot, b, q), t, Stages::default(), &mut out);
        t += S;
    }
    c.cfg.landing.fail_bps = 0;
    pump(&mut c, &mut out, t, 10, (b, q));
    assert_eq!(entries(&out), 2);
}

#[test]
fn a_pools_sandwich_rate_is_charged_on_its_fills() {
    let run = |rate: u32| {
        let mut c = realistic();
        let mut out = vec![];
        c.cfg.landing.fail_bps = 0;
        c.cfg.landing.fail_per_move_bps = 0;
        c.on_pool_params(
            &PoolParams {
                id: InstrumentId(1),
                fees: FLAT,
                fees_source: "swap_event".into(),
                base_supply: 1,
                at: T0,
                sandwich_rate_bps: rate,
            },
            &mut out,
        );
        load(&mut c, policy("price_usd > 0"), &mut out);
        c.on_event(
            &reserves(1, T0 + S, 5, START.0, START.1),
            T0 + S,
            Stages::default(),
            &mut out,
        );
        c.on_tick(T0 + 20 * S, &mut out);
        out.iter()
            .find_map(|r| match r {
                Record::Fill(f) => Some((**f).clone()),
                _ => None,
            })
            .unwrap()
    };
    let calm = run(0);
    let hit = run(10_000); // every buy sandwiched
    assert!(!calm.sandwiched && hit.sandwiched);
    assert!(hit.ok, "still within the slippage limit: {hit:?}");
    // Down to the policy's 3% slippage limit.
    assert!(
        hit.slippage_bps > 290.0 && hit.slippage_bps <= 300.0,
        "{}",
        hit.slippage_bps
    );
    assert!(hit.amount_out < calm.amount_out);
}

/// Review F11: a restart keeps each pool's sandwich rate, not just its fees.
#[test]
fn restore_keeps_a_pools_sandwich_rate() {
    let mut out = vec![];
    let p = PoolParams {
        id: InstrumentId(1),
        fees: FLAT,
        fees_source: "swap_event".into(),
        base_supply: 1,
        at: T0,
        sandwich_rate_bps: 750,
    };
    let mut c = Core::new(CoreConfig::default());
    c.on_pool_params(&p, &mut out);
    let mut r = Core::new(CoreConfig::default());
    r.restore(&out, &mut vec![]);
    assert_eq!(r.pools[1].sandwich_rate_bps, 750);
}

/// Review F7: a pool on a DEX the engine doesn't model is never routed to,
/// even with fee rates and a reading.
#[test]
fn a_pool_on_an_unmodelled_dex_is_never_routed_to() {
    let (mut c, mut out) = setup(true);
    let mut d = def(2);
    d.base_mint = mint(1);
    d.dex = "raydium".into();
    c.on_instrument(&d);
    c.on_pool_params(
        &PoolParams {
            id: InstrumentId(2),
            fees: FeeBps::default(),
            fees_source: "swap_event".into(),
            base_supply: 1,
            at: T0,
            sandwich_rate_bps: 0,
        },
        &mut out,
    );
    c.on_event(
        &reserves(2, T0 + S / 2, 900, START.0, START.1 * 3),
        T0 + S / 2,
        Stages::default(),
        &mut out,
    );
    assert_eq!(c.sibling_pools(InstrumentId(1)), vec![InstrumentId(1)]);
}

/// Review F15: in USDC mode a sandwiched buy whose hop gave more SOL at
/// fill time than at decision still fills, at its slippage limit.
#[test]
fn a_sandwiched_usdc_buy_fills_at_its_limit_when_the_hop_moved() {
    let (mut c, mut out) = setup(true);
    c.cfg.landing = LandingModel::PESSIMISTIC;
    c.cfg.landing.fail_bps = 0;
    c.cfg.landing.fail_per_move_bps = 0;
    c.cfg.landing.delay_us = [400_000; 4];
    c.on_pool_params(
        &PoolParams {
            id: InstrumentId(1),
            fees: FLAT,
            fees_source: "swap_event".into(),
            base_supply: 1,
            at: T0,
            sandwich_rate_bps: 10_000,
        },
        &mut out,
    );
    c.on_currency(Currency::Usdc, &mut out);
    quotes(&mut c, &mut out, T0, 200.0);
    load(&mut c, policy("price_usd > 0"), &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    // SOL a little cheaper before the entry lands: the hop gives more SOL.
    quotes(&mut c, &mut out, T0 + S + 100_000, 198.0);
    c.on_tick(T0 + 2 * S, &mut out);
    let f = out
        .iter()
        .find_map(|r| match r {
            Record::Fill(f) => Some((**f).clone()),
            _ => None,
        })
        .unwrap();
    assert!(f.sandwiched);
    assert!(f.ok, "{f:?}");
    assert!(
        f.slippage_bps <= 300.0 && f.slippage_bps > 290.0,
        "{}",
        f.slippage_bps
    );
}

fn live_policy(entry: &str) -> Policy {
    let mut p = policy(entry);
    p.mode = Mode::Live;
    p
}

fn live_fill(intent: &Intent, status: LiveStatus, amount_out: u64, at: Ts) -> LiveFill {
    LiveFill {
        intent: intent.id,
        status,
        signature: format!("sig{}", intent.id),
        slot: 9_999,
        amount_in: intent.amount_in,
        amount_out,
        fees_quote: 1_500_000,
        legs: vec![],
        network: NetworkCost {
            base: 5_000,
            priority: 30_000,
            tip: 0,
            rent: 0,
        },
        failure: String::new(),
        at,
    }
}

#[test]
fn a_live_round_trip_fills_only_from_what_the_chain_says() {
    let (mut c, mut out) = setup(true);
    let mut live = live_policy("price_usd > 0");
    live.instruments = Selector::Ids(vec![InstrumentId(1)]);
    load(&mut c, live, &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    // Long past the paper fill time: no fill from pool math.
    c.on_tick(T0 + 5 * S, &mut out);
    assert!(!out.iter().any(|r| matches!(r, Record::Fill(_))));
    let sent = c.take_live();
    assert_eq!(sent.len(), 1);
    assert!(c.take_live().is_empty(), "taken once");
    let entry = sent[0].clone();
    // The executor reports the chain's amounts.
    c.on_live_fill(
        &live_fill(&entry, LiveStatus::Landed, 4_900_000_000_000, T0 + 6 * S),
        &mut out,
    );
    let f = out
        .iter()
        .find_map(|r| match r {
            Record::Fill(f) => Some((**f).clone()),
            _ => None,
        })
        .unwrap();
    assert!(f.ok);
    assert_eq!(
        f.amount_out, 4_900_000_000_000,
        "the chain's amount, not the math's"
    );
    assert_eq!(f.network.priority, 30_000);
    assert!(
        out.iter().any(|r| matches!(r, Record::LiveFill(_))),
        "journaled as received"
    );
    assert_eq!(c.open_positions(), 1);
    assert_eq!(c.live_open_positions(), 1, "deploys wait for it");
    // A paper position in another token isn't counted.
    let mut paper = policy("price_usd > 0");
    paper.name = "paper".into();
    load(&mut c, paper, &mut out);
    c.on_event(
        &info(3, T0 + 6 * S),
        T0 + 6 * S,
        Stages::default(),
        &mut out,
    );
    c.on_pool_params(
        &PoolParams {
            id: InstrumentId(3),
            fees: FLAT,
            fees_source: "swap_event".into(),
            base_supply: 1,
            at: T0,
            sandwich_rate_bps: 0,
        },
        &mut out,
    );
    c.on_event(
        &reserves(3, T0 + 6 * S, 7, START.0, START.1),
        T0 + 6 * S,
        Stages::default(),
        &mut out,
    );
    c.on_tick(T0 + 7 * S, &mut out);
    assert_eq!(c.open_positions(), 2);
    assert_eq!(c.live_open_positions(), 1);
    // Exit: also live.
    c.on_kill(true, true, "owner", &mut out);
    let exit = c.take_live();
    assert_eq!(exit.len(), 1);
    assert_eq!(exit[0].side, Side::Sell);
    c.on_live_fill(
        &live_fill(&exit[0], LiveStatus::Landed, 480_000_000, T0 + 8 * S),
        &mut out,
    );
    let o = out
        .iter()
        .find_map(|r| match r {
            Record::Outcome(o) if o.position == entry.position => Some((**o).clone()),
            _ => None,
        })
        .expect("closed");
    assert_eq!(o.quote_out, 480_000_000);
    assert_eq!(o.network_quote, 2 * 35_000);
    assert_eq!(c.live_open_positions(), 0);
}

#[test]
fn an_unconfirmed_live_transaction_blocks_its_token_until_resolved() {
    let (mut c, mut out) = setup(true);
    load(&mut c, live_policy("price_usd > 0"), &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    let entry = c.take_live().remove(0);
    c.on_live_fill(
        &live_fill(&entry, LiveStatus::Unknown, 0, T0 + 2 * S),
        &mut out,
    );
    // A second live policy wants the same token: refused while unknown.
    let mut p2 = live_policy("price_usd > 0");
    p2.name = "other".into();
    load(&mut c, p2, &mut out);
    c.on_event(
        &reserves(1, T0 + 3 * S, 6, START.0, START.1),
        T0 + 3 * S,
        Stages::default(),
        &mut out,
    );
    assert!(
        refusals(&out).contains(&"unknown_position".to_string()),
        "{:?}",
        refusals(&out)
    );
    // Reconciliation finds it landed.
    c.on_live_fill(
        &live_fill(&entry, LiveStatus::Landed, 4_900_000_000_000, T0 + 4 * S),
        &mut out,
    );
    assert!(out.iter().any(|r| matches!(r, Record::Fill(f) if f.ok)));
    assert_eq!(c.open_positions(), 1);
}

#[test]
fn a_live_transaction_with_no_answer_becomes_unknown() {
    let (mut c, mut out) = setup(true);
    load(&mut c, live_policy("price_usd > 0"), &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    let _ = c.take_live();
    c.on_tick(T0 + 120 * S, &mut out);
    assert_eq!(c.positions[0].state, PosState::Unknown);
}

#[test]
fn restore_never_cancels_a_live_transaction_without_a_result() {
    let (mut c, mut out) = setup(true);
    load(&mut c, live_policy("price_usd > 0"), &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    let entry = c.take_live().remove(0);
    // The engine dies before the result arrives.
    let mut r = Core::new(CoreConfig::default());
    let mut sink = vec![];
    let rep = r.restore(&out, &mut sink);
    assert_eq!(rep.unknown_live, 1);
    assert_eq!(rep.cancelled_entries, 0);
    assert!(
        !sink.iter().any(|x| matches!(x, Record::Fill(_))),
        "no made-up failure"
    );
    assert_eq!(r.positions[0].state, PosState::Unknown);
    // The result, when it comes, applies.
    r.on_live_fill(
        &live_fill(&entry, LiveStatus::Landed, 4_900_000_000_000, T0 + 5 * S),
        &mut sink,
    );
    assert_eq!(r.positions[0].state, PosState::Open);
    assert_eq!(r.positions[0].base, 4_900_000_000_000);
}

/// What the executor reads from the core: the order context (pool address,
/// fee rates, slippage limit, priority bid) and the live positions with
/// their pending intents.
#[test]
fn the_executor_reads_orders_and_positions() {
    let (mut c, mut out) = setup(true);
    let mut live = live_policy("price_usd > 0");
    live.instruments = Selector::Ids(vec![InstrumentId(1)]);
    load(&mut c, live, &mut out);
    assert!(c.live_positions().is_empty());
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    let entry = c.take_live().remove(0);
    let o = c.live_order(&entry);
    assert_eq!(o.pools, vec![(InstrumentId(1), def(1).pool, FLAT)]);
    assert_eq!(o.max_slippage_bps, 300);
    assert_eq!(
        o.priority_micro_lamports,
        CostModel::PESSIMISTIC.priority_default
    );
    let ps = c.live_positions();
    assert_eq!(ps.len(), 1);
    assert_eq!(ps[0].state, LiveState::Opening);
    assert_eq!(ps[0].asset, mint(1));
    assert_eq!(ps[0].base, 0);
    assert_eq!(ps[0].pending.as_ref().map(|i| i.id), Some(entry.id));
    c.on_live_fill(
        &live_fill(&entry, LiveStatus::Landed, 4_900_000_000_000, T0 + 2 * S),
        &mut out,
    );
    let ps = c.live_positions();
    assert_eq!(ps[0].state, LiveState::Open);
    assert_eq!(ps[0].base, 4_900_000_000_000);
    assert!(ps[0].pending.is_none());
}

/// Reconciliation finds the wallet's balance changed from outside: the
/// token is blocked and its position unknown (no entries, no exits), until
/// a reading agrees again. A finding with a transaction in flight is left
/// to that transaction's result.
#[test]
fn a_balance_changed_from_outside_blocks_the_token_until_it_agrees() {
    let (mut c, mut out) = setup(true);
    let mut live = live_policy("price_usd > 0");
    live.instruments = Selector::Ids(vec![InstrumentId(1)]);
    load(&mut c, live, &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    let entry = c.take_live().remove(0);
    c.on_live_fill(
        &live_fill(&entry, LiveStatus::Landed, 4_900_000_000_000, T0 + 2 * S),
        &mut out,
    );
    let b = |found: u64, at: Ts| LiveBalance {
        asset: mint(1),
        expected: 4_900_000_000_000,
        found,
        at,
    };
    c.on_live_balance(&b(1_000, T0 + 3 * S), &mut out);
    assert!(matches!(out.last(), Some(Record::LiveBalance(_))));
    assert_eq!(c.blocked_assets(), &[mint(1)]);
    assert_eq!(c.live_positions()[0].state, LiveState::Unknown);
    // Entries refused (another live policy wants the token); and no exit,
    // though the kill switch flattens.
    let mut p2 = live_policy("price_usd > 0");
    p2.name = "other".into();
    p2.instruments = Selector::Ids(vec![InstrumentId(1)]);
    load(&mut c, p2, &mut out);
    let n = out.len();
    c.on_event(
        &reserves(1, T0 + 4 * S, 6, START.0, START.1),
        T0 + 4 * S,
        Stages::default(),
        &mut out,
    );
    let r = refusals(&out[n..]);
    assert!(
        r.contains(&"unknown_position".to_string()),
        "{r:?} {:?}",
        kinds(&out[n..])
    );
    c.on_kill(true, true, "owner", &mut out);
    c.on_tick(T0 + 5 * S, &mut out);
    assert!(
        c.take_live().is_empty(),
        "nothing to sell that we can trust"
    );
    c.on_kill(false, false, "owner", &mut out);
    // It agrees again: open, unblocked.
    c.on_live_balance(&b(4_900_000_000_000, T0 + 6 * S), &mut out);
    assert!(c.blocked_assets().is_empty());
    assert_eq!(c.live_positions()[0].state, LiveState::Open);
    // A finding with a transaction in flight is left to its result.
    c.on_kill(true, true, "owner", &mut out);
    let exit = c.take_live().remove(0);
    c.on_live_balance(&b(0, T0 + 7 * S), &mut out);
    assert_eq!(c.live_positions()[0].state, LiveState::Closing);
    c.on_live_fill(
        &live_fill(&exit, LiveStatus::Landed, 480_000_000, T0 + 8 * S),
        &mut out,
    );
    assert!(c.live_positions().is_empty());
    // Tokens appear in the wallet with no position: blocked all the same.
    c.on_kill(false, false, "owner", &mut out);
    c.on_live_balance(
        &LiveBalance {
            asset: mint(1),
            expected: 0,
            found: 77,
            at: T0 + 9 * S,
        },
        &mut out,
    );
    let n = out.len();
    c.on_event(
        &reserves(1, T0 + 10 * S, 9, START.0, START.1),
        T0 + 10 * S,
        Stages::default(),
        &mut out,
    );
    assert!(refusals(&out[n..]).contains(&"unknown_position".to_string()));
    assert!(c.take_live().is_empty());
}

/// A live entry and its result (review 2026-12-07): its token blocked
/// (unknown, or changed from outside) stops live entries only; paper
/// policies, the calibration's paper twin among them, trade on.
#[test]
fn a_blocked_live_token_leaves_paper_policies_trading() {
    let (mut c, mut out) = setup(true);
    let mut live = live_policy("price_usd > 0");
    live.instruments = Selector::Ids(vec![InstrumentId(1)]);
    load(&mut c, live, &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    let entry = c.take_live().remove(0);
    c.on_live_fill(
        &live_fill(&entry, LiveStatus::Unknown, 0, T0 + 2 * S),
        &mut out,
    );
    c.on_live_balance(
        &LiveBalance {
            asset: mint(1),
            expected: 0,
            found: 7,
            at: T0 + 2 * S,
        },
        &mut out,
    );
    let mut paper = policy("price_usd > 0");
    paper.name = "twin".into();
    paper.instruments = Selector::Ids(vec![InstrumentId(1)]);
    load(&mut c, paper, &mut out);
    let n = out.len();
    c.on_event(
        &reserves(1, T0 + 3 * S, 6, START.0, START.1),
        T0 + 3 * S,
        Stages::default(),
        &mut out,
    );
    assert!(
        !refusals(&out[n..]).contains(&"unknown_position".to_string()),
        "{:?}",
        refusals(&out[n..])
    );
    assert!(
        out[n..]
            .iter()
            .any(|r| matches!(r, Record::Intent(i) if i.policy == "twin")),
        "the paper policy entered"
    );
    assert!(c.take_live().is_empty(), "no live entry");
}

/// An engine without a live executor: live policies restore suspended
/// (journaled so), the owner can't resume them, and their open positions
/// make no intents; with an executor they restore as they were.
#[test]
fn live_policies_restore_suspended_without_an_executor() {
    let (mut c, mut out) = setup(true);
    let mut live = live_policy("price_usd > 0");
    live.instruments = Selector::Ids(vec![InstrumentId(1)]);
    load(&mut c, live, &mut out);
    let mut paper = policy("price_usd > 0");
    paper.name = "paper".into();
    load(&mut c, paper, &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    let entry = c.take_live().remove(0);
    c.on_live_fill(
        &live_fill(&entry, LiveStatus::Landed, 4_900_000_000_000, T0 + 2 * S),
        &mut out,
    );
    let state = |r: &Core, name: &str| {
        r.statuses()
            .into_iter()
            .find(|s| s.name == name)
            .map(|s| (s.state, s.reason))
            .unwrap()
    };

    let mut r = Core::new(CoreConfig::default());
    r.set_live_allowed(false);
    let mut sink = vec![];
    let rep = r.restore(&out, &mut sink);
    assert_eq!(
        state(&r, &entry.policy),
        (PolicyState::Suspended, LIVE_OFF.to_string())
    );
    assert_eq!(state(&r, "paper").0, PolicyState::Active);
    assert!(
        rep.errors.iter().any(|e| e.contains("suspended")),
        "{rep:?}"
    );
    assert!(
        sink.iter().any(|x| matches!(
            x,
            Record::PolicyState {
                state: PolicyState::Suspended,
                ..
            }
        )),
        "journaled"
    );
    r.on_policy_cmd(&entry.policy, &PolicyCmd::Resume, &mut sink);
    assert_eq!(state(&r, &entry.policy).0, PolicyState::Suspended);
    // Its position is held: no exit, even when the kill switch flattens.
    r.on_kill(true, true, "owner", &mut sink);
    r.on_tick(T0 + 10 * S, &mut sink);
    assert!(r.take_live().is_empty());
    assert_eq!(r.live_open_positions(), 1);

    let mut r = Core::new(CoreConfig::default());
    let mut sink = vec![];
    r.restore(&out, &mut sink);
    assert_eq!(state(&r, &entry.policy).0, PolicyState::Active);
}

/// The executor's slippage limit for an intent is the one it was decided
/// under, even after its policy is reloaded with another (a new hash).
#[test]
fn an_order_keeps_its_slippage_limit_after_its_policy_is_reloaded() {
    let (mut c, mut out) = setup(true);
    let mut live = live_policy("price_usd > 0");
    live.instruments = Selector::Ids(vec![InstrumentId(1)]);
    load(&mut c, live.clone(), &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    let entry = c.take_live().remove(0);
    live.version += 1;
    live.limits.max_slippage_bps = 450;
    load(&mut c, live, &mut out);
    assert_eq!(c.live_order(&entry).max_slippage_bps, 300, "as decided");
    c.on_live_fill(
        &live_fill(&entry, LiveStatus::Landed, 4_900_000_000_000, T0 + 2 * S),
        &mut out,
    );
    // An exit of the old version's position: the policy as it is now.
    c.on_kill(true, true, "owner", &mut out);
    let exit = c.take_live().remove(0);
    assert_ne!(exit.policy_hash, entry.policy_hash);
    let mut old = exit.clone();
    old.policy_hash = entry.policy_hash;
    assert_eq!(c.live_order(&old).max_slippage_bps, 450, "by name, not 0");
}

/// A live entry that was never sent (no signature) is journaled as
/// `not_sent`; one sent that expired as `not_landed`.
#[test]
fn a_never_sent_live_entry_is_told_from_one_that_never_landed() {
    let failure = |sig: &str| {
        let (mut c, mut out) = setup(true);
        load(&mut c, live_policy("price_usd > 0"), &mut out);
        c.on_event(
            &reserves(1, T0 + S, 5, START.0, START.1),
            T0 + S,
            Stages::default(),
            &mut out,
        );
        let entry = c.take_live().remove(0);
        let mut lf = live_fill(&entry, LiveStatus::NotLanded, 0, T0 + 2 * S);
        lf.signature = sig.into();
        c.on_live_fill(&lf, &mut out);
        out.iter()
            .find_map(|r| match r {
                Record::Fill(f) => Some(f.failure.clone()),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(failure(""), "not_sent");
    assert_eq!(failure("5sig"), "not_landed");
}

/// Live entries are refused in USDC mode: a hop leg needs lookup tables,
/// which the signer refuses, so the position could never be closed.
#[test]
fn live_entries_are_sol_only() {
    let (mut c, mut out) = setup(true);
    c.on_currency(Currency::Usdc, &mut out);
    quotes(&mut c, &mut out, T0 + S, 200.0);
    load(&mut c, live_policy("price_usd > 0"), &mut out);
    let mut paper = policy("price_usd > 0");
    paper.name = "paper".into();
    load(&mut c, paper, &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    assert!(refusals(&out).contains(&"live_sol_only".to_string()));
    assert!(c.take_live().is_empty());
    assert!(
        out.iter()
            .any(|r| matches!(r, Record::Intent(i) if i.policy == "paper")),
        "paper still trades in USDC mode"
    );
}

/// Restoring an unconfirmed live buy whose pool was described by an event
/// (not in the journal): the position keeps its token, from the intent, so
/// reconciliation compares the right balance; one opened through a USDC hop
/// keeps its USDC terms.
#[test]
fn restore_of_an_unconfirmed_live_buy_keeps_its_token_and_terms() {
    let (mut c, mut out) = setup(true);
    load(&mut c, live_policy("price_usd > 0"), &mut out);
    c.on_event(
        &reserves(1, T0 + S, 5, START.0, START.1),
        T0 + S,
        Stages::default(),
        &mut out,
    );
    let entry = c.take_live().remove(0);
    let records: Vec<Record> = out
        .iter()
        .filter(|r| !matches!(r, Record::Instrument(_)))
        .cloned()
        .collect();
    let mut r = Core::new(CoreConfig::default());
    let mut sink = vec![];
    assert_eq!(r.restore(&records, &mut sink).unknown_live, 1);
    let ps = r.live_positions();
    assert_eq!(ps[0].asset, mint(1));
    assert!(r.positions[0].asset.is_some());
    assert_eq!(r.positions[0].currency, Currency::Sol);

    // The same, opened through a hop from USDC (an older journal: live
    // USDC entries are refused now).
    let usdc_in = 20_000_000;
    let records: Vec<Record> = records
        .into_iter()
        .map(|rec| match rec {
            Record::Intent(mut i) if i.id == entry.id => {
                i.route.legs.insert(
                    0,
                    Leg {
                        venue: Venue::Jupiter,
                        pool: None,
                        quote: None,
                        mint_in: *known::USDC,
                        mint_out: i.route.legs[0].mint_in,
                        amount_in: usdc_in,
                        expected_out: i.amount_in,
                        expected_fees: 0,
                    },
                );
                Record::Intent(i)
            }
            x => x,
        })
        .collect();
    let mut r = Core::new(CoreConfig::default());
    let mut sink = vec![];
    r.restore(&records, &mut sink);
    let p = &r.positions[0];
    assert_eq!(p.currency, Currency::Usdc);
    assert_eq!(p.usdc_in, usdc_in);
    assert_eq!(p.quote_in, entry.amount_in);
    let sol_usd = (usdc_in as f64 / 1e6) / (entry.amount_in as f64 / 1e9);
    assert!(
        (p.sol_usd_open - sol_usd).abs() < 1e-9,
        "{}",
        p.sol_usd_open
    );
}
