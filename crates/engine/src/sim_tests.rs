use super::*;
use mb_contracts::exec::{InputRef, PolicyState, RiskConfig};
use mb_contracts::log::LogWriter;
use mb_contracts::policy::*;
use mb_contracts::{InstrumentDef, InstrumentInfo, PoolReserves, PriceRef, Regime};
use mb_journal::{Journal, JournalOptions};
use mb_types::known;

const T0: Ts = 1_796_000_000_000_000;
const S: i64 = 1_000_000;
const LAMPORTS: u64 = 1_000_000_000;

fn def() -> InstrumentDef {
    InstrumentDef {
        id: InstrumentId(1),
        pool: *known::USDC,
        base_mint: *known::USDC,
        quote_mint: *known::WSOL,
        base_decimals: 6,
        quote_decimals: 9,
        dex: "pumpswap".into(),
        symbol: "T1".into(),
    }
}

fn ev(at: Ts, source: Source, instrument: Option<u32>, body: Body) -> Event {
    Event {
        seq: 0,
        event_time: at,
        available_at: at,
        source,
        instrument: instrument.map(InstrumentId),
        evidence: None,
        body,
    }
}

fn policy() -> Policy {
    Policy {
        contract: POLICY_CONTRACT,
        name: "sim".into(),
        version: 1,
        description: String::new(),
        mode: Mode::Paper,
        instruments: Selector::Tier("hot".into()),
        model: None,
        // The market-wide reading is part of the entry, so verify checks it
        // like any pool feature.
        entry: "price_usd > 0 and mkt_rising_share_1h > 0.5".into(),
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
            max_positions: 1,
            max_notional_quote: 0.5,
            max_entries_per_hour: 6,
            max_slippage_bps: 300,
            min_liquidity_quote: 20.0,
            daily_loss_quote: 1.0,
        },
        invalidations: Invalidations {
            max_ref_gap_pct: 0.0,
            reserve_drop_pct: 0.0,
            reserve_drop_window_s: 60,
            rules: vec![],
        },
        latency_budget_ms: 1500,
        valid_from: 0,
        expires_at: i64::MAX,
    }
}

/// The market: the pool's description and SOL's price, then buyers pushing
/// the price up for 120 s (one reading a second). Every fifth reading came
/// from the engine's own feed, and the recorder moved its time forward. A
/// market-wide reading arrives every 30 s.
fn market() -> Vec<Event> {
    let mut v = vec![
        ev(
            T0,
            Source::Derived,
            Some(1),
            Body::Instrument(InstrumentInfo {
                def: def(),
                created_at: Some(T0 - 3600 * S),
                tier: "hot".into(),
            }),
        ),
        ev(
            T0,
            Source::CoinGeckoRest,
            None,
            Body::PriceRef(PriceRef {
                asset: *known::WSOL,
                usd: 200.0,
            }),
        ),
    ];
    let regime = |at: Ts, rising: f64| {
        ev(
            at,
            Source::Derived,
            None,
            Body::Regime(Regime {
                rising_share_1h: Some(rising),
                new_pools_1h: Some(30),
                ..Default::default()
            }),
        )
    };
    v.push(regime(T0, 0.6));
    let (mut b, mut q) = (1_000_000_000_000_000u64, 100 * LAMPORTS);
    let k = b as u128 * q as u128;
    for i in 1..=120 {
        if i % 30 == 0 {
            v.push(regime(T0 + i * S - 1, 0.6 + i as f64 / 1000.0));
        }
        q += LAMPORTS / 2;
        b = (k / q as u128) as u64;
        let at = T0 + i * S;
        let src = if i % 5 == 0 {
            Source::SolanaProcessed
        } else {
            Source::SolanaWs
        };
        v.push(ev(
            at,
            src,
            Some(1),
            Body::PoolReserves(PoolReserves {
                slot: 1000 + i as u64,
                base_raw: b,
                quote_raw: q,
                price_quote: Some((q as f64 / 1e9) / (b as f64 / 1e6)),
                virtual_quote: 0,
            }),
        ));
    }
    for (i, e) in v.iter_mut().enumerate() {
        e.seq = i as u64 + 1;
    }
    v
}

fn write_log(dir: &Path, evs: &[Event]) {
    let mut w = LogWriter::open(dir).unwrap();
    for e in evs {
        let mut e = e.clone();
        if e.source == Source::SolanaProcessed {
            // The recorder keeps available_at monotonic.
            e.available_at += 300_000;
        }
        w.append(&e).unwrap();
    }
    w.sync().unwrap();
}

fn fees() -> PoolParams {
    PoolParams {
        id: InstrumentId(1),
        fees: DEFAULT_FEES,
        fees_source: "swap_event".into(),
        base_supply: 0,
        at: T0,
        sandwich_rate_bps: 0,
    }
}

/// A live session as the engine journals it: Start, then commands and
/// every input in the order consumed, each before what it led to; ticks
/// every 100 ms.
fn live_session(evs: &[Event], cfg: &CoreConfig) -> Vec<Record> {
    live_session_with(evs, cfg, policy())
}

fn live_session_with(evs: &[Event], cfg: &CoreConfig, p: Policy) -> Vec<Record> {
    live_session_in(evs, cfg, p, mb_contracts::exec::Currency::Sol)
}

/// [`live_session_with`], with the accounting currency set (and journaled)
/// at the start unless it's SOL.
fn live_session_in(
    evs: &[Event],
    cfg: &CoreConfig,
    p: Policy,
    currency: mb_contracts::exec::Currency,
) -> Vec<Record> {
    let mut out = vec![Record::Start {
        at: T0,
        engine_version: "test".into(),
        contract: mb_contracts::CONTRACT_VERSION,
        registry_hash: String::new(),
        restored_through: 0,
        risk: cfg.risk(),
    }];
    let mut core = Core::new(cfg.clone());
    out.push(Record::Instrument(def()));
    core.on_instrument(&def());
    core.on_pool_params(&fees(), &mut out);
    if currency != mb_contracts::exec::Currency::Sol {
        core.on_currency(currency, &mut out);
    }
    let hash = *blake3::hash(&p.canonical_bytes()).as_bytes();
    core.load_policy(compile(p, hash, None).unwrap(), &mut out);
    let mut next_tick = T0;
    for e in evs {
        while next_tick <= e.available_at {
            let at = next_tick.max(core.clock());
            out.push(Record::Inputs(vec![InputRef {
                stream: InputStream::Tick,
                key: 0,
                at,
            }]));
            core.on_tick(next_tick, &mut out);
            next_tick += 100_000;
        }
        let at = e.available_at.max(core.clock());
        let (stream, key) = if e.source == Source::SolanaProcessed {
            (InputStream::Feed, feed_key(e))
        } else {
            (InputStream::Brain, e.seq)
        };
        out.push(Record::Inputs(vec![InputRef { stream, key, at }]));
        let mut e = e.clone();
        e.available_at = at;
        core.on_event(&e, at, Stages::default(), &mut out);
    }
    out
}

fn write_journal(dir: &Path, recs: &[Record]) {
    let (mut w, _) = Journal::open(dir, JournalOptions::default()).unwrap();
    for r in recs {
        w.append(&r.encode()).unwrap();
    }
    w.sync().unwrap();
}

#[test]
fn verify_reproduces_a_live_session() {
    let evs = market();
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &evs);
    let cfg = CoreConfig::default();
    let live = live_session(&evs, &cfg);
    assert!(
        live.iter().any(|r| matches!(r, Record::Outcome(_))),
        "the session should trade"
    );
    let j = tempfile::tempdir().unwrap();
    write_journal(j.path(), &live);
    let rep = verify(j.path(), log.path(), None).unwrap();
    assert_eq!(rep.sessions.len(), 1);
    let s = &rep.sessions[0];
    assert_eq!(s.missing_events, 0);
    assert!(s.live_decisions > 0);
    assert!(rep.ok, "{s:?}");
    assert_eq!(s.live_digest, s.sim_digest);
    // Acceptance 6: the brain's featurizer, over its own log, saw the same
    // feature values each entry read.
    let f = &rep.features;
    assert!(f.decisions > 0 && f.values > 0, "{f:?}");
    // Each entry read two features, the market-wide one among them.
    assert_eq!(f.values, 2 * f.decisions, "{f:?}");
    assert_eq!(f.agree, f.values, "{f:?}");
    assert!(f.ok);
}

/// The brain logged a reading the engine never consumed (a dropped
/// forward): decisions still reproduce from the journal, but the feature
/// check reports that the brain saw a different market.
#[test]
fn verify_reports_features_the_brain_saw_differently() {
    let evs = market();
    let cfg = CoreConfig::default();
    let live = live_session(&evs, &cfg);
    let first_reading = evs
        .iter()
        .position(|e| matches!(e.body, Body::PoolReserves(_)))
        .unwrap();
    let mut logged = evs.clone();
    let mut extra = evs[first_reading].clone();
    if let Body::PoolReserves(r) = &mut extra.body {
        r.quote_raw /= 2;
        r.price_quote = r.price_quote.map(|p| p / 2.0);
    }
    extra.seq = 10_000;
    logged.insert(first_reading + 1, extra);
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &logged);
    let j = tempfile::tempdir().unwrap();
    write_journal(j.path(), &live);
    let rep = verify(j.path(), log.path(), None).unwrap();
    assert!(rep.sessions[0].matches);
    assert!(!rep.features.ok, "{:?}", rep.features);
    assert!(!rep.features.disagreements.is_empty());
    assert!(!rep.ok);
}

#[test]
fn verify_catches_a_different_decision() {
    let evs = market();
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &evs);
    let cfg = CoreConfig::default();
    let mut live = live_session(&evs, &cfg);
    // The journal claims a slower fill than the session actually used.
    if let Record::Start { risk, .. } = &mut live[0] {
        risk.landing = mb_contracts::exec::LandingModel::fixed(2_000_000);
    }
    let j = tempfile::tempdir().unwrap();
    write_journal(j.path(), &live);
    let rep = verify(j.path(), log.path(), None).unwrap();
    assert!(!rep.ok);
    assert!(rep.sessions[0].first_difference.is_some());
}

#[test]
fn simulate_trades_the_recorded_market_deterministically() {
    let evs = market();
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &evs);
    let spec = SimSpec {
        events: log.path(),
        from: T0,
        to: T0 + 200 * S,
        policies: vec![policy()],
        cfg: CoreConfig::default(),
        fees: vec![],
        default_fees: Some(DEFAULT_FEES),
        tick_us: 100_000,
    };
    let a = simulate(&spec).unwrap();
    assert!(a.entries >= 1 && a.trades >= 1, "{a:?}");
    assert_eq!(a.pools_with_default_fees, 1);
    assert!(a.pnl_sol > 0.0, "the price only rose: {a:?}");
    let b = simulate(&spec).unwrap();
    assert_eq!(a.decisions_digest, b.decisions_digest);
    // Without fee rates, nothing trades: the core refuses, as live.
    let c = simulate(&SimSpec {
        default_fees: None,
        ..spec
    })
    .unwrap();
    assert_eq!(c.entries, 0);
    assert!(c.refusals.contains_key("fee_unknown"), "{c:?}");
}

/// Feed events the brain never logged (its queue was full) are journaled
/// by the engine, and verify finds them there.
#[test]
fn verify_finds_feed_events_the_brain_never_logged() {
    let evs = market();
    let cfg = CoreConfig::default();
    let mut live = live_session(&evs, &cfg);
    let (logged, unlogged): (Vec<Event>, Vec<Event>) = evs
        .iter()
        .cloned()
        .partition(|e| e.source != Source::SolanaProcessed);
    assert!(!unlogged.is_empty());
    live.extend(unlogged.into_iter().map(|e| Record::FeedEvent(Box::new(e))));
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &logged);
    let j = tempfile::tempdir().unwrap();
    write_journal(j.path(), &live);
    let rep = verify(j.path(), log.path(), None).unwrap();
    let s = &rep.sessions[0];
    assert_eq!(s.missing_events, 0);
    assert!(s.matches, "{s:?}");
}

/// A calibration applies from when it was made, never before: a backtest
/// of a range gives the same result whenever it is run.
#[test]
fn simulate_applies_fee_calibrations_from_their_time() {
    let evs = market();
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &evs);
    let known_at = T0 + 60 * S;
    let spec = SimSpec {
        events: log.path(),
        from: T0,
        to: T0 + 200 * S,
        policies: vec![policy()],
        cfg: CoreConfig::default(),
        fees: vec![PoolParams {
            at: known_at,
            ..fees()
        }],
        default_fees: None,
        tick_us: 100_000,
    };
    let r = simulate(&spec).unwrap();
    assert!(r.refusals.contains_key("fee_unknown"), "{r:?}");
    let first = r
        .records
        .iter()
        .find_map(|x| match x {
            Record::Intent(i) => Some(i.stages.decided_at),
            _ => None,
        })
        .expect("it trades once the fees are known");
    assert!(
        first >= known_at,
        "entered at {first}, fees known at {known_at}"
    );
    assert_eq!(r.pools_with_calibrated_fees, 1);
}

/// The policy `policy.propose` builds (see the service's
/// `the_engine_fixture_is_what_a_proposal_builds`): one pool, a 90 s
/// expiry and the default invalidations.
fn proposed() -> Policy {
    serde_json::from_str(include_str!("../tests/data/proposed_policy.json")).unwrap()
}

fn token_info(at: Ts, mint_authority: bool) -> Event {
    ev(
        at,
        Source::CoinGeckoRest,
        None,
        Body::TokenInfo(mb_contracts::TokenInfo {
            mint: Some(*known::USDC),
            mint_authority: Some(mint_authority),
            freeze_authority: Some(false),
            ..Default::default()
        }),
    )
}

/// Whether an entry intent follows the first record of policy state `s`.
fn entries_after(recs: &[Record], s: PolicyState) -> bool {
    let Some(at) = recs
        .iter()
        .position(|r| matches!(r, Record::PolicyState { state, .. } if *state == s))
    else {
        return false;
    };
    recs[at..]
        .iter()
        .any(|r| matches!(r, Record::Intent(i) if i.reason == "entry"))
}

fn states(recs: &[Record]) -> Vec<(PolicyState, String)> {
    recs.iter()
        .filter_map(|r| match r {
            Record::PolicyState { state, reason, .. } => Some((*state, reason.clone())),
            _ => None,
        })
        .collect()
}

/// Acceptance 3: the engine honours a proposed policy. It trades on paper,
/// expires on time, and is suspended by an authority change, each
/// journaled with its reason; `verify` reproduces both sessions.
#[test]
fn a_proposed_policy_expires_and_an_authority_change_suspends_it() {
    let cfg = CoreConfig::default();
    let with_info = |change_at: Option<Ts>| {
        let mut evs = market();
        evs.insert(2, token_info(T0, false));
        if let Some(at) = change_at {
            let i = evs.iter().position(|e| e.available_at > at).unwrap();
            evs.insert(i, token_info(at, true));
        }
        for (i, e) in evs.iter_mut().enumerate() {
            e.seq = i as u64 + 1;
        }
        evs
    };

    // (a) Nothing changes: it trades, then expires at 90 s.
    let evs = with_info(None);
    let live = live_session_with(&evs, &cfg, proposed());
    assert!(
        live.iter()
            .any(|r| matches!(r, Record::Intent(i) if i.reason == "entry"))
    );
    let st = states(&live);
    assert_eq!(st.last().unwrap().0, PolicyState::Expired, "{st:?}");
    assert!(
        !entries_after(&live, PolicyState::Expired),
        "no entry after expiry"
    );

    // (b) The mint authority comes back at 30 s: suspended, journaled with
    // the rule that fired; no entries after it.
    let evs2 = with_info(Some(T0 + 30 * S + 500_000));
    let live2 = live_session_with(&evs2, &cfg, proposed());
    let st2 = states(&live2);
    let (state, reason) = st2
        .iter()
        .find(|s| s.0 == PolicyState::Suspended)
        .unwrap_or_else(|| panic!("{st2:?}"));
    assert_eq!(*state, PolicyState::Suspended);
    assert!(reason.contains("invalidation rule 0"), "{reason}");
    assert!(
        !entries_after(&live2, PolicyState::Suspended),
        "no entry after the suspension"
    );

    // mb sim verify reproduces both.
    for (evs, live) in [(&evs, &live), (&evs2, &live2)] {
        let log = tempfile::tempdir().unwrap();
        write_log(log.path(), evs);
        let j = tempfile::tempdir().unwrap();
        write_journal(j.path(), live);
        let rep = verify(j.path(), log.path(), None).unwrap();
        let s = &rep.sessions[0];
        assert!(s.matches, "{s:?}");
        assert_eq!(s.live_digest, s.sim_digest);
    }
}

/// A journal as a contract-4 build wrote it.
fn write_old_journal(dir: &Path, recs: &[Record]) {
    use mb_contracts::legacy::exec_v4;
    let (mut w, _) = Journal::open(dir, JournalOptions::default()).unwrap();
    for r in recs {
        w.append(&exec_v4::downgrade(r).encode()).unwrap();
    }
    w.sync().unwrap();
}

#[test]
fn verify_reproduces_a_session_written_before_contract_5() {
    let evs = market();
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &evs);
    // A contract-4 build charged no network costs and used the swap math
    // from before the program check.
    let cfg = CoreConfig {
        costs: mb_contracts::exec::CostModel::NONE,
        venue_math: 1,
        ..CoreConfig::default()
    };
    let live = live_session(&evs, &cfg);
    assert!(live.iter().any(|r| matches!(r, Record::Outcome(_))));
    let j = tempfile::tempdir().unwrap();
    write_old_journal(j.path(), &live);
    // It reads back as single-leg routes with the token unknown...
    let back = read_journal(j.path()).unwrap();
    assert!(back.iter().any(|(_, r)| matches!(r,
        Record::Intent(i) if i.asset == mb_contracts::legacy::exec_v4::UNKNOWN_ASSET
            && i.route.legs.len() == 1)));
    // ...and the replay makes the same decisions, compared in its terms.
    let rep = verify(j.path(), log.path(), None).unwrap();
    let s = &rep.sessions[0];
    assert!(s.live_decisions > 0);
    assert!(rep.ok, "{s:?}");

    // A different decision in an old journal is still caught.
    let mut changed = live.clone();
    if let Record::Start { risk, .. } = &mut changed[0] {
        *risk = RiskConfig {
            fill_latency_us: 2_000_000,
            ..*risk
        };
    }
    let j2 = tempfile::tempdir().unwrap();
    write_old_journal(j2.path(), &changed);
    let rep = verify(j2.path(), log.path(), None).unwrap();
    assert!(!rep.ok);
}

/// Jupiter quotes every 10 s, SOL drifting up from $200, both ways.
fn with_quotes(mut evs: Vec<Event>) -> Vec<Event> {
    use mb_contracts::exec::Venue;
    let mut out = vec![];
    for e in evs.drain(..) {
        let at = e.available_at;
        let reading = matches!(e.body, Body::PoolReserves(_));
        out.push(e);
        if reading && (at - T0) % (10 * S) == 0 {
            let usd = 200.0 + (at - T0) as f64 / S as f64 / 10.0;
            for (mint_in, mint_out, amount_in, amount_out) in [
                (*known::USDC, *known::WSOL, (usd * 1e6) as u64, LAMPORTS),
                (*known::WSOL, *known::USDC, LAMPORTS, (usd * 1e6) as u64),
            ] {
                out.push(ev(
                    at + 500_000,
                    Source::Jupiter,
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
                ));
            }
        }
    }
    for (i, e) in out.iter_mut().enumerate() {
        e.seq = i as u64 + 1;
    }
    out
}

#[test]
fn verify_reproduces_a_usdc_session_reading_each_quote_as_it_was() {
    let evs = with_quotes(market());
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &evs);
    let cfg = CoreConfig::default();
    let live = live_session_in(&evs, &cfg, policy(), mb_contracts::exec::Currency::Usdc);
    let outcomes: Vec<&mb_contracts::exec::Outcome> = live
        .iter()
        .filter_map(|r| match r {
            Record::Outcome(o) => Some(&**o),
            _ => None,
        })
        .collect();
    assert!(!outcomes.is_empty(), "the session should trade");
    assert!(outcomes.iter().all(|o| o.usdc_in > 0 && o.usdc_out > 0));
    // The same USDC each time; the SOL it bought followed the quote
    // current at each entry as SOL drifted.
    let usdc: std::collections::HashSet<u64> = outcomes.iter().map(|o| o.usdc_in).collect();
    let sol: std::collections::HashSet<u64> = outcomes.iter().map(|o| o.quote_in).collect();
    assert_eq!(usdc.len(), 1);
    assert!(sol.len() > 1 || outcomes.len() == 1, "{sol:?}");
    let j = tempfile::tempdir().unwrap();
    write_journal(j.path(), &live);
    let rep = verify(j.path(), log.path(), None).unwrap();
    // The decisions replay exactly. (The feature cross-check is
    // verify_reproduces_a_live_session's: this harness logs feed events
    // 300 ms after the engine read them, so the brain's featurizer sees a
    // decision made on one a moment late.)
    let s = &rep.sessions[0];
    assert!(s.matches && s.missing_events == 0, "{s:?}");
    assert!(s.live_decisions > 0);
}

/// A live session: every live intent is answered by a (fake) executor
/// with the chain's result, journaled as the core receives it. Verify
/// replays those results and reaches the same decisions.
#[test]
fn verify_reproduces_a_live_session_from_its_recorded_results() {
    use mb_contracts::exec::{LiveFill, LiveStatus};
    let evs = market();
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &evs);
    let cfg = CoreConfig::default();
    let mut p = policy();
    p.mode = Mode::Live;
    let mut out = vec![Record::Start {
        at: T0,
        engine_version: "test".into(),
        contract: mb_contracts::CONTRACT_VERSION,
        registry_hash: String::new(),
        restored_through: 0,
        risk: cfg.risk(),
    }];
    let mut core = Core::new(cfg.clone());
    out.push(Record::Instrument(def()));
    core.on_instrument(&def());
    core.on_pool_params(&fees(), &mut out);
    let hash = *blake3::hash(&p.canonical_bytes()).as_bytes();
    core.load_policy(compile(p, hash, None).unwrap(), &mut out);
    let mut fills = 0;
    for e in &evs {
        let at = e.available_at.max(core.clock());
        let (stream, key) = if e.source == Source::SolanaProcessed {
            (InputStream::Feed, feed_key(e))
        } else {
            (InputStream::Brain, e.seq)
        };
        out.push(Record::Inputs(vec![InputRef { stream, key, at }]));
        let mut e = e.clone();
        e.available_at = at;
        core.on_event(&e, at, Stages::default(), &mut out);
        // The executor answers 700 ms later with the chain's amounts
        // (2% worse than expected).
        for it in core.take_live() {
            let lf = LiveFill {
                intent: it.id,
                status: LiveStatus::Landed,
                signature: format!("s{}", it.id),
                slot: 1,
                amount_in: it.amount_in,
                amount_out: it.expected_out * 98 / 100,
                fees_quote: 0,
                legs: vec![],
                network: Default::default(),
                failure: String::new(),
                at: at + 700_000,
            };
            core.on_live_fill(&lf, &mut out);
            fills += 1;
        }
    }
    assert!(fills >= 2, "an entry and an exit at least: {fills}");
    assert!(out.iter().any(|r| matches!(r, Record::Outcome(_))));
    let j = tempfile::tempdir().unwrap();
    write_journal(j.path(), &out);
    let rep = verify(j.path(), log.path(), None).unwrap();
    let s = &rep.sessions[0];
    assert!(s.matches && s.live_decisions > 0, "{s:?}");
}
