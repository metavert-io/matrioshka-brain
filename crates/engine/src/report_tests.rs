//! Each figure of the honest report on a fixed market (the planted one),
//! the stress never better than base, the decay curve at exactly its
//! delays, and the deflated Sharpe bar rising with the variants tried.

use super::*;
use crate::sim::{SimSpec, simulate};
use crate::testkit::{T0, planted_market, planted_policy, write_log};
use mb_contracts::{Body, Event, Source};
use mb_types::known;

const S: i64 = 1_000_000;
const MIN: i64 = 60 * S;

fn log(minutes: i64, seed: u64) -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    write_log(d.path(), &planted_market(3, minutes, 2, seed)).unwrap();
    d
}

fn spec(events: &Path, minutes: i64, cfg: CoreConfig) -> ReportSpec<'_> {
    ReportSpec {
        threads: 4,
        ..ReportSpec::new(events, T0 + 10 * MIN, T0 + minutes * MIN, cfg)
    }
}

fn planted() -> Policy {
    planted_policy("planted", 0.035, 8.0)
}

/// The pessimistic landing model the live engine runs.
fn pessimistic() -> CoreConfig {
    CoreConfig {
        landing: LandingModel::PESSIMISTIC,
        ..CoreConfig::default()
    }
}

fn sim_with(events: &Path, s: &ReportSpec<'_>, p: &Policy, cfg: CoreConfig) -> Vec<f64> {
    let r = simulate(&SimSpec {
        events,
        from: s.from,
        to: s.to,
        policies: vec![p.clone()],
        cfg,
        fees: vec![],
        default_fees: s.default_fees,
        tick_us: s.tick_us,
    })
    .unwrap();
    crate::batch::trade_pnls(&r.records)
}

#[test]
fn stressed_is_never_better_than_base_on_a_fixed_market() {
    for (seed, cfg) in [
        (5, CoreConfig::default()),
        (5, pessimistic()),
        (7, CoreConfig::default()),
        (7, pessimistic()),
        (11, pessimistic()),
    ] {
        let l = log(180, seed);
        let s = spec(l.path(), 180, cfg);
        let r = honest_report(&s, &planted()).unwrap();
        assert!(r.base.summary.trades > 5, "seed {seed}: the base trades");
        assert!(
            r.base.summary.net_pnl > 0.0,
            "seed {seed}: the planted rule wins"
        );
        for (what, f) in [
            ("stressed", &r.stressed.run),
            ("stressed_p90", &r.stressed_p90.run),
        ] {
            assert!(
                f.summary.net_pnl <= r.base.summary.net_pnl,
                "seed {seed} {what}: {} > base {}",
                f.summary.net_pnl,
                r.base.summary.net_pnl
            );
            assert!(
                f.summary.mean_pnl <= r.base.summary.mean_pnl,
                "seed {seed} {what}"
            );
        }
        assert!(!r.stressed.scenario.selloff.moments.is_empty());
    }
}

#[test]
fn the_stress_is_what_the_report_says() {
    let s = Stress::STANDARD;
    let b = LandingModel::PESSIMISTIC;
    let l = s.landing(&b);
    assert_eq!(l.delay_us, [800_000, 1_200_000, 2_900_000, 6_400_000]);
    assert_eq!(l.impact_half_life_us, 40_000_000);
    assert_eq!(l.fail_bps, 600);
    assert_eq!(l.fail_per_move_bps, 200);
    assert_eq!(l.exit_sandwich_bps, 600);
    assert_eq!((l.seed, l.no_chasing), (b.seed, b.no_chasing));
    // From the fixed model (nothing configured): the floors.
    let f = s.landing(&LandingModel::fixed(400_000));
    assert_eq!(f.delay_us, [800_000; 4]);
    assert_eq!(f.impact_half_life_us, 40_000_000);
    assert_eq!((f.fail_bps, f.fail_per_move_bps), (500, 100));
    assert_eq!(f.exit_sandwich_bps, 300);
    // Pools' sandwich rates: doubled, at least 10%.
    let c = s.conditions(&CoreConfig::default(), Currency::Sol);
    assert_eq!(c.sandwich_rate_bps(0), 1_000);
    assert_eq!(c.sandwich_rate_bps(800), 1_600);
    assert_eq!(c.sandwich_rate_bps(7_000), 10_000);
    assert_eq!(Conditions::default().sandwich_rate_bps(123), 123);
    assert_eq!(s.describe().len(), 5);
    assert_eq!(fixed_delay(&b, 7).delay_us, [7; 4]);
    assert_eq!(p90_delay_us(&b), 2_500_000);
}

#[test]
fn sell_offs_on_fixed_trades() {
    let s = Stress {
        selloffs_per_day: 1.0,
        selloff_share: 1.0,
        selloff_loss_pct: 10.0,
        ..Stress::STANDARD
    };
    let (from, to) = (0, 86_400 * S);
    // One moment (one day at one a day); everything open then is forced.
    let (_, probe) = apply_selloffs(&[], from, to, &s);
    assert_eq!(probe.moments.len(), 1);
    let t = probe.moments[0];
    let trades = [
        (1, t - 10, t + 10, 0.3, 1.0),  // open then: −0.1
        (2, t - 10, t + 10, -0.5, 1.0), // open, already worse: kept
        (3, t + 1, t + 50, 0.3, 1.0),   // opened after: kept
        (4, t - 50, t, 0.2, 2.0),       // closed at the moment: kept
        (5, t - 50, t + 1, 0.05, 2.0),  // open: −0.2
    ];
    let (p, sell) = apply_selloffs(&trades, from, to, &s);
    assert_eq!(p, vec![-0.1, -0.5, 0.3, 0.2, -0.2]);
    // Three were open at the moment (one had already lost more).
    assert_eq!(sell.forced, 3);
    // Never better, and the same every time.
    let (p2, _) = apply_selloffs(&trades, from, to, &Stress::STANDARD);
    assert!(p2.iter().zip(&trades).all(|(a, t)| *a <= t.3));
    assert_eq!(apply_selloffs(&trades, from, to, &Stress::STANDARD).0, p2);
    // Three a day over three days: nine moments.
    let (_, m) = apply_selloffs(&[], 0, 3 * 86_400 * S, &Stress::STANDARD);
    assert_eq!(m.moments.len(), 9);
    assert!(m.moments.windows(2).all(|w| w[0] <= w[1]));
}

#[test]
fn the_decay_curve_is_computed_at_exactly_its_delays() {
    let l = log(120, 5);
    let s = spec(l.path(), 120, pessimistic());
    let p = planted();
    let r = honest_report(&s, &p).unwrap();
    let xs: Vec<f64> = r.decay.points.iter().map(|q| q.x).collect();
    assert_eq!(xs, DECAY_DELAYS_S.to_vec());
    // Each point is a replay with every transaction at that fixed delay.
    for q in &r.decay.points {
        let mut cfg = pessimistic();
        cfg.landing = fixed_delay(&cfg.landing, (q.x * 1e6) as i64);
        let pnls = sim_with(l.path(), &s, &p, cfg);
        assert_eq!(q.trades, pnls.len(), "{}", q.x);
        assert!(
            (q.net_pnl - pnls.iter().sum::<f64>()).abs() < 1e-12,
            "{}",
            q.x
        );
    }
    // Promotion's delay: the landing model's 90th percentile.
    assert_eq!(r.stressed_p90.delay_s, Some(2.9));
    assert_eq!(r.decay.p90_delay_s, Some(2.5));
    assert!(r.decay.edge_at_p90.is_some());
}

#[test]
fn the_deflated_bar_rises_with_the_variants_tried() {
    let l = log(120, 5);
    let p = planted();
    let mut last: Option<(f64, f64)> = None;
    for n in [1u64, 10, 100, 1000] {
        let s = ReportSpec {
            variants_tried: n,
            ..spec(l.path(), 120, CoreConfig::default())
        };
        let r = honest_report(&s, &p).unwrap();
        assert_eq!(r.variants.tried, n);
        assert_eq!(r.variants.deflated.trials, n);
        let d = r.variants.deflated;
        if let Some((bar, dsr)) = last {
            assert!(d.bar > bar, "{n}: bar {} vs {bar}", d.bar);
            assert!(d.dsr <= dsr, "{n}");
        } else {
            assert_eq!(d.bar, 0.0, "one variant: no selection to correct for");
        }
        last = Some((d.bar, d.dsr));
    }
}

#[test]
fn each_figure_on_a_fixed_market() {
    let l = log(150, 7);
    let mut cfg = pessimistic();
    // Enough failed entries to compare missed with filled.
    cfg.landing.fail_bps = 2_000;
    let s = spec(l.path(), 150, cfg.clone());
    let p = planted();
    let r = honest_report(&s, &p).unwrap();
    assert_eq!(
        (r.format, r.basis, r.mode),
        ("mb-report/1", "backtest", "paper")
    );
    assert_eq!(r.subject.name, "planted");
    assert_eq!(r.currency, "SOL");
    assert_eq!(r.universe.caveat, UNIVERSE_CAVEAT);
    assert_eq!((r.universe.pools, r.universe.tokens), (3, 3));
    assert!((r.window.days - 140.0 / 1440.0).abs() < 1e-12);
    // Base is the configured replay, alone.
    let base = sim_with(l.path(), &s, &p, cfg.clone());
    assert_eq!(r.base.summary, TradeSummary::of(&base));
    // Break-even cost per round trip: net over trades.
    assert!(
        (r.break_even_cost_per_round_trip - base.iter().sum::<f64>() / base.len() as f64).abs()
            < 1e-15
    );
    // Capacity: at 0.5, 1, 2 and 4 times the size; 1x is the base.
    let xs: Vec<f64> = r.capacity.points.iter().map(|q| q.x).collect();
    assert_eq!(xs, vec![0.25, 0.5, 1.0, 2.0]);
    assert_eq!(r.capacity.points[1].trades, base.len());
    assert!((r.capacity.points[1].net_pnl - base.iter().sum::<f64>()).abs() < 1e-12);
    // 2x is the policy at twice the size, its limits scaled.
    let mut c2 = cfg.clone();
    c2.max_exposure_quote *= 2.0;
    c2.daily_loss_quote *= 2.0;
    let twice = sim_with(l.path(), &s, &scaled(&p, 2.0), c2);
    assert!((r.capacity.points[2].net_pnl - twice.iter().sum::<f64>()).abs() < 1e-12);
    assert!(
        r.capacity.points[3].trades > 0,
        "the limits scale with the size"
    );
    // Tail loss: the stated scenario on the base trades, losing what each
    // put in.
    assert_eq!(r.tail.total_loss_rate, DEFAULT_TAIL_LOSS_RATE);
    assert!((r.tail.size - 0.5).abs() < 1e-3, "{}", r.tail.size);
    assert_eq!(
        r.tail,
        crate::stats::tail_loss(&base, r.tail.size, DEFAULT_TAIL_LOSS_RATE)
    );
    // Missed against filled: every failed entry is valued or counted
    // unmatched; filled are the base trades.
    let m = &r.missed_vs_filled;
    assert!(m.failed_entries > 0, "{m:?}");
    assert_eq!(m.stats.missed.trades + m.unmatched, m.failed_entries);
    assert!(m.stats.missed.trades > 0);
    assert_eq!(m.stats.filled, TradeSummary::of(&base));
    // Profit: SOL; no quotes in the log, so no USDC.
    assert_eq!(r.profit.sol, Some(base.iter().sum::<f64>()));
    assert_eq!(r.profit.usdc, None);
    assert_eq!(
        r.profit.note.as_deref(),
        Some("USDC not available: no quotes recorded")
    );
    // The JSON the Lab view reads.
    let v = serde_json::to_value(&r).unwrap();
    for k in [
        "base",
        "stressed",
        "stressed_p90",
        "decay",
        "missed_vs_filled",
        "break_even_cost_per_round_trip",
        "capacity",
        "variants",
        "tail",
        "profit",
        "universe",
        "subject",
        "window",
    ] {
        assert!(!v[k].is_null(), "{k}");
    }
    assert_eq!(v["base"]["summary"]["trades"], base.len());
    assert_eq!(v["currency"], "SOL");
    assert_eq!(
        v["stressed"]["scenario"]["description"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    assert!(v["stressed_p90"]["delay_s"].is_number() && v["stressed"]["delay_s"].is_null());
    // Base P&L in both currencies (no quotes: no USDC); costs paid.
    assert_eq!(v["base"]["pnl"]["sol"], v["profit"]["sol"]);
    assert!(v["base"]["pnl"]["usdc"].is_null());
    assert!(r.base.costs.pool_fees > 0.0 && r.base.costs.network > 0.0);
    assert_eq!(
        (r.base.costs.hop_legs, r.base.costs.hop_modelled),
        (None, false)
    );
    // A NaN goes out as null.
    assert!(
        v["missed_vs_filled"]["welch_t"].is_number() || v["missed_vs_filled"]["welch_t"].is_null()
    );
    // The same inputs, the same report.
    assert_eq!(
        serde_json::to_string(&honest_report(&s, &p).unwrap()).unwrap(),
        serde_json::to_string(&r).unwrap()
    );
}

/// Jupiter quotes every 10 s at $200 a SOL, both ways.
fn with_quotes(evs: Vec<Event>) -> Vec<Event> {
    let mut out = vec![];
    for e in evs {
        let at = e.available_at;
        let reading = matches!(e.body, Body::PoolReserves(_));
        out.push(e);
        if reading && (at - T0) % (10 * S) == 0 {
            for (mint_in, mint_out, amount_in, amount_out) in [
                (*known::USDC, *known::WSOL, 200_000_000, 1_000_000_000),
                (*known::WSOL, *known::USDC, 1_000_000_000, 200_000_000),
            ] {
                out.push(Event {
                    seq: 0,
                    event_time: at + 1,
                    available_at: at + 1,
                    source: Source::Jupiter,
                    instrument: None,
                    evidence: None,
                    body: Body::Quote(mb_contracts::ExternalQuote {
                        venue: mb_contracts::exec::Venue::Jupiter,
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
                });
            }
        }
    }
    // Quotes after every reading of their moment (a stable sort).
    out.sort_by_key(|e| e.available_at);
    for (i, e) in out.iter_mut().enumerate() {
        e.seq = i as u64 + 1;
    }
    out
}

#[test]
fn profit_in_both_currencies_when_quotes_were_recorded() {
    let d = tempfile::tempdir().unwrap();
    write_log(d.path(), &with_quotes(planted_market(3, 90, 2, 5))).unwrap();
    let s = spec(d.path(), 90, CoreConfig::default());
    let r = honest_report(&s, &planted()).unwrap();
    assert_eq!(r.profit.note, None);
    let (sol, usdc) = (r.profit.sol.unwrap(), r.profit.usdc.unwrap());
    assert!(r.profit.usdc_trades.unwrap() > 0);
    // SOL at a flat $200, both hops at the same rate: the same trades in
    // USDC are worth about 200 times as much (costs convert too).
    assert!(sol > 0.0 && usdc > 0.0, "{sol} {usdc}");
    assert!((usdc / sol - 200.0).abs() < 20.0, "{sol} {usdc}");
    // Judged in USDC, the headline figures are the USDC run's.
    let su = ReportSpec {
        currency: Currency::Usdc,
        ..spec(d.path(), 90, CoreConfig::default())
    };
    let ru = honest_report(&su, &planted()).unwrap();
    assert_eq!((ru.accounting, ru.currency), (Currency::Usdc, "USDC"));
    assert!(ru.base.costs.hop_legs.is_some());
    assert_eq!(ru.base.pnl.usdc, Some(ru.base.summary.net_pnl));
    assert!((ru.base.summary.net_pnl - usdc).abs() < 1e-9);
    assert!((ru.profit.sol.unwrap() - sol).abs() < 1e-12);
}

#[test]
fn several_policies_report_from_one_replay_as_each_alone() {
    let l = log(90, 5);
    let s = spec(l.path(), 90, CoreConfig::default());
    let a = planted_policy("a", 0.035, 8.0);
    let b = planted_policy("b", 0.02, 4.0);
    let both = honest_reports(&s, &[a.clone(), b.clone()]).unwrap();
    // (As JSON: a NaN is not equal to itself.)
    let j = |r: &HonestReport| serde_json::to_string(r).unwrap();
    let j2 = |r: &StressedRun| serde_json::to_string(r).unwrap();
    assert_eq!(j(&both[0]), j(&honest_report(&s, &a).unwrap()));
    assert_eq!(j(&both[1]), j(&honest_report(&s, &b).unwrap()));
    // The tournament's figure is the report's stressed_p90.
    let st = stressed_p90(&s, &[a, b]).unwrap();
    assert_eq!(j2(&st[0].run), j2(&both[0].stressed_p90));
    assert_eq!(j2(&st[1].run), j2(&both[1].stressed_p90));
    assert_eq!(
        TradeSummary::of(&st[0].pnls),
        both[0].stressed_p90.run.summary
    );
}

#[test]
fn stressed_p90_size_with_no_trades_is_never_sol_in_usdc() {
    let l = log(60, 5);
    // An entry that never fires.
    let never = planted_policy("never", 1e9, 8.0);
    let s = spec(l.path(), 60, CoreConfig::default());
    let sol = stressed_p90(&s, std::slice::from_ref(&never)).unwrap();
    assert!(sol[0].pnls.is_empty());
    assert_eq!(sol[0].mean_size_in, never.size.quote_per_trade);
    let su = ReportSpec {
        currency: Currency::Usdc,
        ..spec(l.path(), 60, CoreConfig::default())
    };
    let usdc = stressed_p90(&su, &[never]).unwrap();
    assert!(usdc[0].pnls.is_empty());
    assert!(usdc[0].mean_size_in.is_nan(), "no SOL size in USDC mode");
    let v = serde_json::to_value(&usdc[0]).unwrap();
    assert!(v["mean_size_in"].is_null(), "NaN serializes as null");
    assert!(
        serde_json::to_string(&usdc[0])
            .unwrap()
            .contains("\"mean_size_in\":null")
    );
}
