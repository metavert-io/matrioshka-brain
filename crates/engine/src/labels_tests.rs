use std::path::Path;

use super::*;
use mb_contracts::log::LogWriter;
use mb_contracts::policy::*;
use mb_contracts::{Event, InstrumentDef, InstrumentInfo, PoolReserves, PriceRef, Source};
use mb_types::known;

use crate::sim::DEFAULT_FEES;

const T0: Ts = 1_796_000_000_000_000;
const S: i64 = 1_000_000;
const LAMPORTS: u64 = 1_000_000_000;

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

/// The template: 10% take-profit, 5% stop, a minute's hold.
fn template() -> Policy {
    Policy {
        contract: POLICY_CONTRACT,
        name: "tmpl".into(),
        version: 1,
        description: String::new(),
        mode: Mode::Paper,
        instruments: Selector::Tier("hot".into()),
        model: None,
        entry: "ret_5m > 0".into(),
        exit: Exit {
            take_profit_pct: 10.0,
            stop_loss_pct: 5.0,
            max_hold_s: 60,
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

/// The pool and SOL's price, then a reading a second for `secs` seconds,
/// the SOL in the pool following `path(second)` (constant product).
fn market(secs: i64, path: impl Fn(i64) -> f64) -> Vec<Event> {
    let mut v = vec![
        ev(
            T0,
            Some(1),
            Body::Instrument(InstrumentInfo {
                def: def(),
                created_at: Some(T0 - 3600 * S),
                tier: "hot".into(),
            }),
        ),
        ev(
            T0,
            None,
            Body::PriceRef(PriceRef {
                asset: *known::WSOL,
                usd: 200.0,
            }),
        ),
    ];
    let k = 1_000_000_000_000_000u128 * (100 * LAMPORTS) as u128;
    for i in 1..=secs {
        let q = (100.0 * path(i) * LAMPORTS as f64) as u64;
        let b = (k / q as u128) as u64;
        v.push(ev(
            T0 + i * S,
            Some(1),
            Body::PoolReserves(PoolReserves {
                slot: 1000 + i as u64,
                base_raw: b,
                quote_raw: q,
                price_quote: None,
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
        w.append(e).unwrap();
    }
    w.sync().unwrap();
}

fn run(evs: &[Event], to_s: i64, currency: Currency) -> Labels {
    let dir = tempfile::tempdir().unwrap();
    write_log(dir.path(), evs);
    let spec = LabelSpec {
        events: dir.path(),
        from: T0,
        to: T0 + to_s * S,
        template: template(),
        cfg: CoreConfig::default(),
        currency,
        fees: vec![],
        default_fees: Some(DEFAULT_FEES),
        interval_us: 10 * S,
        tick_us: 100_000,
    };
    label(&spec).unwrap()
}

#[test]
fn planted_price_paths_give_known_labels() {
    // Rising 1% a second: every trade takes profit.
    let up = run(&market(200, |i| 1.0 + 0.01 * i as f64), 200, Currency::Sol);
    assert!(up.rows.len() >= 10, "{}", up.rows.len());
    let early: Vec<&Row> = up.rows.iter().filter(|r| r.t_us < T0 + 150 * S).collect();
    assert!(
        early
            .iter()
            .all(|r| r.outcome == "take_profit" && r.label == 1),
        "{early:?}"
    );
    assert!(early.iter().all(|r| r.net_return > 0.05));
    // Falling: every trade stops out, at a loss.
    let down = run(
        &market(200, |i| 1.0 / (1.0 + 0.01 * i as f64)),
        200,
        Currency::Sol,
    );
    let early: Vec<&Row> = down.rows.iter().filter(|r| r.t_us < T0 + 150 * S).collect();
    assert!(!early.is_empty());
    assert!(
        early
            .iter()
            .all(|r| r.outcome == "stop_loss" && r.label == 0)
    );
    // Flat: the trade times out, losing its costs.
    let flat = run(&market(200, |_| 1.0), 200, Currency::Sol);
    let early: Vec<&Row> = flat.rows.iter().filter(|r| r.t_us < T0 + 120 * S).collect();
    assert!(!early.is_empty());
    for r in early {
        assert_eq!((r.outcome, r.label), ("timeout", 0));
        assert!(
            r.net_return < 0.0 && r.net_return > -0.03,
            "{}",
            r.net_return
        );
        assert!(r.exit_at_us - r.t_us >= 60 * S, "held its minute");
    }
}

#[test]
fn no_label_reads_an_event_after_its_exit() {
    let rising = |i: i64| 1.0 + 0.005 * i as f64;
    let base = market(300, rising);
    // The same market, then a crash from 200 s on.
    let crash = market(300, |i| if i < 200 { rising(i) } else { 0.3 });
    let a = run(&base, 300, Currency::Sol);
    let b = run(&crash, 300, Currency::Sol);
    let cut = T0 + 200 * S;
    // Compared as text: missing features are NaN, which never equals itself.
    let before = |l: &Labels| -> Vec<String> {
        l.rows
            .iter()
            .filter(|r| r.exit_at_us < cut)
            .map(|r| format!("{r:?}"))
            .collect()
    };
    assert!(!before(&a).is_empty());
    assert_eq!(before(&a), before(&b), "rows that closed before the crash");
    // Rows still open at the crash are labelled differently.
    let all = |l: &Labels| format!("{:?}", l.rows);
    assert_ne!(all(&a), all(&b));
}

#[test]
fn two_exports_are_byte_identical() {
    let evs = market(200, |i| {
        1.0 + 0.003 * (i as f64 * 0.3).sin() + 0.002 * i as f64
    });
    let csv = |l: &Labels| {
        let mut v = vec![];
        write_csv(l, &mut v).unwrap();
        v
    };
    let a = csv(&run(&evs, 200, Currency::Sol));
    let b = csv(&run(&evs, 200, Currency::Sol));
    assert_eq!(a, b);
    let text = String::from_utf8(a).unwrap();
    let head = text.lines().next().unwrap();
    assert!(head.starts_with("t_us,asset,pool,exit_at_us,"));
    assert!(head.ends_with(",label,net_return,outcome"));
    let cols = head.split(',').count();
    assert_eq!(cols, 4 + registry::N + 3);
    assert!(text.lines().skip(1).all(|l| l.split(',').count() == cols));
}
