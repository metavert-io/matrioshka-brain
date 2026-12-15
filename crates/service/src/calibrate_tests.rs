use super::*;
use mb_contracts::LiveExecStats;

fn input(v: Value) -> CalibrateIn {
    serde_json::from_value(v).unwrap()
}

fn live(state: &str) -> LiveExecStats {
    LiveExecStats {
        state: state.into(),
        detail: format!("detail for {state}"),
        ..Default::default()
    }
}

#[test]
fn every_gate_must_pass() {
    let ok = live("ok");
    let all = gates(Some(&ok), 25, 0.95, Some("5sigDevnet"));
    assert!(all.iter().all(|g| g.pass), "{all:?}");
    assert_eq!(
        all.iter().map(|g| g.gate).collect::<Vec<_>>(),
        ["live", "shadow", "devnet"]
    );
    // No live executor, or one that disagrees with the wallet.
    assert!(!gates(None, 25, 0.95, Some("s"))[0].pass);
    let bad = gates(Some(&live("mismatch")), 25, 0.95, Some("s"));
    assert!(!bad[0].pass);
    assert!(bad[0].detail.contains("mismatch"), "{}", bad[0].detail);
    assert!(!gates(Some(&live("off")), 25, 0.95, Some("s"))[0].pass);
    // Too few shadow simulations, or too many that would fail.
    assert!(!gates(Some(&ok), SHADOW_MIN - 1, 1.0, Some("s"))[1].pass);
    assert!(!gates(Some(&ok), 100, 0.89, Some("s"))[1].pass);
    assert!(gates(Some(&ok), SHADOW_MIN, SHADOW_SUCCESS, Some("s"))[1].pass);
    // No devnet run recorded.
    assert!(!gates(Some(&ok), 25, 0.95, None)[2].pass);
    assert!(!gates(Some(&ok), 25, 0.95, Some(""))[2].pass);
}

#[test]
fn the_live_policy_and_its_twin_differ_only_in_mode_and_name() {
    let c = input(json!({"pools": [3, 7]}));
    assert_eq!(
        (c.trades, c.size_sol, c.hours, c.confirm),
        (40, 0.02, 24.0, false)
    );
    let now = 1_800_000_000_000_000;
    let (l, p) = policies(&c, "ab12", now);
    assert_eq!(l.mode, Mode::Live);
    assert_eq!(p.mode, Mode::Paper);
    assert_eq!(l.name, "calibration-live-ab12");
    assert_eq!(p.name, "calibration-paper-ab12");
    let same = |mut x: Policy| {
        x.name = String::new();
        x.mode = Mode::Paper;
        x
    };
    assert_eq!(same(l.clone()), same(p.clone()));
    assert_eq!(
        l.instruments,
        Selector::Ids(vec![InstrumentId(3), InstrumentId(7)])
    );
    assert_eq!(l.size.quote_per_trade, 0.02);
    assert_eq!(l.limits.max_positions, 1);
    assert_eq!(l.limits.max_entries_per_hour, 2, "40 trades over 24 h");
    assert_eq!(l.exit.max_hold_s, 60);
    assert_eq!(
        (l.valid_from, l.expires_at),
        (now, now + 24 * 3_600_000_000)
    );
    // Both pass the checks a policy load runs (structure, conditions, costs).
    for x in [&l, &p] {
        x.validate().unwrap();
        let hash = *blake3::hash(&x.canonical_bytes()).as_bytes();
        mb_engine::core::compile(x.clone(), hash, None).unwrap();
        mb_engine::core::cost_guard(x, &CostModel::PESSIMISTIC).unwrap();
    }
}

#[test]
fn unknown_fields_are_refused() {
    assert!(serde_json::from_value::<CalibrateIn>(json!({"pools": [1], "mode": "paper"})).is_err());
}

fn row(kind: &str, policy: &str, inst: i32, record: Value) -> Row {
    Row {
        kind: kind.into(),
        policy: Some(policy.into()),
        instrument: Some(inst),
        record,
    }
}

/// A live entry and its paper twin at `at` in pool 3, with fills and
/// outcomes. Live lands `delay` later than paper.
fn trade(id: i64, at: i64, delay: i64, live_pnl: i64, paper_pnl: i64) -> Vec<Row> {
    let (l, p) = ("calibration-live-t", "calibration-paper-t");
    let (li, pi) = (id * 10, id * 10 + 1);
    let (lpos, ppos) = (id * 100, id * 100 + 1);
    vec![
        row(
            "intent",
            l,
            3,
            json!({"id": li, "position": lpos, "reason": "entry", "stages": {"decided_at": at}}),
        ),
        row(
            "intent",
            p,
            3,
            json!({"id": pi, "position": ppos, "reason": "entry", "stages": {"decided_at": at}}),
        ),
        row(
            "fill",
            l,
            3,
            json!({"intent": li, "ok": true, "failure": "", "filled_at": at + delay, "slippage_bps": 40.0}),
        ),
        row(
            "fill",
            p,
            3,
            json!({"intent": pi, "ok": true, "failure": "", "filled_at": at + 400_000, "slippage_bps": 10.0}),
        ),
        row(
            "outcome",
            l,
            3,
            json!({"position": lpos, "pnl_quote": live_pnl, "network_quote": 30_000, "exit_reason": "max_hold"}),
        ),
        row(
            "outcome",
            p,
            3,
            json!({"position": ppos, "pnl_quote": paper_pnl, "network_quote": 20_000, "exit_reason": "max_hold"}),
        ),
    ]
}

#[test]
fn live_trades_pair_with_their_twins() {
    let t0 = 1_800_000_000_000_000;
    let mut rows = trade(2, t0 + 5_000_000, 700_000, -50_000, -20_000);
    rows.extend(trade(1, t0, 900_000, -10_000, -12_000));
    // A live entry that never landed, with its twin.
    rows.push(row(
        "intent",
        "calibration-live-t",
        3,
        json!({"id": 90, "position": 900, "reason": "entry", "stages": {"decided_at": t0 + 9_000_000}}),
    ));
    rows.push(row(
        "fill",
        "calibration-live-t",
        3,
        json!({"intent": 90, "ok": false, "failure": "not_landed", "filled_at": t0 + 9_400_000, "slippage_bps": null}),
    ));
    // Exits and other policies are left out.
    rows.push(row(
        "intent",
        "calibration-live-t",
        3,
        json!({"id": 91, "position": 100, "reason": "max_hold", "stages": {"decided_at": t0 + 60_000_000}}),
    ));
    rows.push(row(
        "intent",
        "momentum",
        3,
        json!({"id": 92, "position": 920, "reason": "entry", "stages": {"decided_at": t0}}),
    ));
    let pairs = pair(&rows);
    assert_eq!(pairs.len(), 3, "{pairs:#?}");
    assert_eq!(pairs[0].decided_at, t0);
    assert_eq!(pairs[0].pool, Some(3));
    assert_eq!(pairs[0].live.landing_us, Some(900_000));
    assert_eq!(pairs[0].paper.landing_us, Some(400_000));
    assert_eq!(pairs[0].live.slippage_bps, Some(40.0));
    assert_eq!(pairs[0].live.network_lamports, Some(30_000));
    assert_eq!(pairs[0].shortfall_lamports, Some(2_000));
    assert_eq!(pairs[1].shortfall_lamports, Some(-30_000));
    let nl = &pairs[2];
    assert_eq!(nl.live.entry_ok, Some(false));
    assert_eq!(nl.live.failure.as_deref(), Some("not_landed"));
    assert_eq!(nl.paper, Leg::default(), "no twin");
    assert_eq!(nl.shortfall_lamports, None);
}

#[test]
fn the_fit_uses_the_data_only_when_there_is_enough() {
    let t0 = 1_800_000_000_000_000;
    // Too little: every field stays pessimistic.
    let few: Vec<Row> = (1..=5)
        .flat_map(|i| trade(i, t0 + i * 1_000_000, 500_000, 0, 0))
        .collect();
    let (l, c, note) = fit(&pair(&few));
    assert_eq!(l, LandingModel::PESSIMISTIC);
    assert_eq!(c, CostModel::PESSIMISTIC);
    assert_eq!(note["delay_quantiles_from_data"], false);
    // Twenty filled at 100..2000 ms, and five that never landed.
    let mut rows: Vec<Row> = (1..=20)
        .flat_map(|i| trade(i, t0 + i * 1_000_000, i * 100_000, -i, 0))
        .collect();
    for k in 0..5 {
        let id = 1000 + k;
        rows.push(row(
            "intent",
            "calibration-live-t",
            3,
            json!({"id": id, "position": id * 7, "reason": "entry", "stages": {"decided_at": t0 + 90_000_000 + k}}),
        ));
        rows.push(row(
            "fill",
            "calibration-live-t",
            3,
            json!({"intent": id, "ok": false, "failure": "not_landed", "filled_at": t0 + 91_000_000}),
        ));
    }
    // Three never sent (the signer refused): not landing failures.
    for k in 0..3 {
        let id = 2000 + k;
        rows.push(row(
            "intent",
            "calibration-live-t",
            3,
            json!({"id": id, "position": id * 7, "reason": "entry", "stages": {"decided_at": t0 + 95_000_000 + k}}),
        ));
        rows.push(row(
            "fill",
            "calibration-live-t",
            3,
            json!({"intent": id, "ok": false, "failure": "not_sent", "filled_at": t0 + 95_100_000}),
        ));
    }
    let pairs = pair(&rows);
    let (l, _, note) = fit(&pairs);
    assert_eq!(note["not_sent"], 3);
    assert_eq!(note["live_entries_attempted"], 25);
    // Nearest-rank quantiles of 100..2000 ms in steps of 100.
    assert_eq!(l.delay_us, [300_000, 1_100_000, 1_800_000, 2_000_000]);
    assert_eq!(l.fail_bps, 2_000, "5 of 25");
    assert!(l.delay_us.windows(2).all(|w| w[0] <= w[1]));
    // What isn't measured stays pessimistic.
    assert_eq!(
        l.fail_per_move_bps,
        LandingModel::PESSIMISTIC.fail_per_move_bps
    );
    assert_eq!(
        l.exit_sandwich_bps,
        LandingModel::PESSIMISTIC.exit_sandwich_bps
    );
    assert_eq!(note["live_entries_filled"], 20);
    assert_eq!(note["not_landed"], 5);
    assert_eq!(note["mean_shortfall_lamports"], -10.5);
    // The engine accepts what the fit produces.
    let lj = serde_json::to_string(&l).unwrap();
    let (_, loaded) =
        mb_engine::execmodel::from_env(|k| (k == "MB_LANDING_JSON").then(|| lj.clone())).unwrap();
    assert_eq!(loaded, l);
}

/// Option 1 for selling under a Swig mandate: every calibration token must
/// have a limit in the role, else the gate fails and names what to add.
#[test]
fn every_calibration_token_needs_a_limit_in_a_swig_mandate() {
    use mb_swig::mandate::{Mandate, Mode, QuoteAsset};
    let bonk = "DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263";
    let wif = "EKpQGSJtjMFqKZ9KQanSqYXRcF8fBopzLHYxdM65zcjm";
    let known = vec![
        PoolToken {
            pool: 3,
            mint: bonk.into(),
            symbol: Some("BONK".into()),
        },
        PoolToken {
            pool: 7,
            mint: wif.into(),
            symbol: None,
        },
    ];
    let mut m = Mandate::c2_default();
    m.mode = Mode::Swig;
    let (g, missing) = tokens_gate(Ok(&m), &[3, 7], &known);
    assert!(!g.pass);
    assert_eq!(g.gate, "tokens");
    assert!(
        g.detail.contains("BONK (") && g.detail.contains(wif),
        "{}",
        g.detail
    );
    assert_eq!(missing.len(), 2);
    m.quote_assets.push(QuoteAsset {
        symbol: "BONK".into(),
        mint: bonk.parse().unwrap(),
        decimals: 5,
        per_window: u64::MAX / 2,
    });
    let (g, missing) = tokens_gate(Ok(&m), &[3, 7], &known);
    assert!(!g.pass);
    assert_eq!(missing, vec![known[1].clone()]);
    m.quote_assets.push(QuoteAsset {
        symbol: "WIF".into(),
        mint: wif.parse().unwrap(),
        decimals: 6,
        per_window: 1,
    });
    let (g, missing) = tokens_gate(Ok(&m), &[3, 7], &known);
    assert!(g.pass, "{}", g.detail);
    assert!(missing.is_empty());
    // Direct mode has no Swig limits; an unreadable signer or an unknown
    // pool fails.
    m.mode = Mode::Direct;
    m.quote_assets.clear();
    assert!(tokens_gate(Ok(&m), &[3, 7], &known).0.pass);
    assert!(!tokens_gate(Err("no signer"), &[3], &known).0.pass);
    let (g, _) = tokens_gate(Ok(&m), &[3, 99], &known);
    assert!(!g.pass && g.detail.contains("99"), "{}", g.detail);
}
