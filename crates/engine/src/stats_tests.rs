//! Each figure on fixed inputs, checked against values computed by hand
//! (or with Python's `statistics.NormalDist` and printed t tables).

use super::*;

fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} vs {b}");
}

#[test]
fn the_normal_distribution_and_its_quantiles() {
    close(norm_cdf(0.0), 0.5, 1e-15);
    close(norm_cdf(1.96), 0.975_002_104_851_779_5, 1e-12);
    close(norm_cdf(-3.5), 0.000_232_629_079_035_525, 1e-15);
    close(norm_cdf(-1.96) + norm_cdf(1.96), 1.0, 1e-14);
    close(norm_quantile(0.975), 1.959_963_984_540_053_4, 1e-9);
    close(norm_quantile(0.9), 1.281_551_565_544_600_6, 1e-9);
    close(norm_quantile(1e-6), -4.753_424_308_822_899, 1e-8);
    assert_eq!(norm_quantile(0.5), 0.0);
    assert!(norm_quantile(0.0).is_infinite() && norm_quantile(1.5).is_nan());
}

#[test]
fn student_t_quantiles_match_the_tables() {
    close(student_t_quantile(0.95, 9.0), 1.833_112_932_653_634, 1e-9);
    close(student_t_quantile(0.975, 4.0), 2.776_445_105_197_799, 1e-9);
    close(student_t_quantile(0.95, 4.0), 2.131_846_786_326_649, 1e-9);
    close(student_t_quantile(0.95, 1.0), 6.313_751_514_675_043, 1e-8);
    close(student_t_cdf(0.0, 7.0), 0.5, 1e-15);
    // Many degrees of freedom: the normal.
    close(
        student_t_quantile(0.975, 1e6),
        1.959_963_984_540_053_4,
        1e-5,
    );
}

#[test]
fn a_trade_list_summarized() {
    let s = TradeSummary::of(&[1.0, -2.0, 3.0, 4.0, -1.0]);
    assert_eq!(s.trades, 5);
    assert_eq!(s.wins, 3);
    close(s.net_pnl, 5.0, 1e-15);
    close(s.win_rate, 0.6, 1e-15);
    close(s.mean_pnl, 1.0, 1e-15);
    // Squared deviations 0, 9, 4, 9, 4 → 26 / 4.
    close(s.std_pnl, 6.5f64.sqrt(), 1e-15);
    close(s.sharpe_per_trade, 1.0 / 6.5f64.sqrt(), 1e-15);
    // Cumulative 1, −1, 2, 6, 5: down 2 from the first peak.
    close(s.max_drawdown, 2.0, 1e-15);
    // Five round trips earning 5: one more unit each brings it to zero.
    close(s.break_even_cost_per_round_trip, 1.0, 1e-15);

    let m = moments(&[1.0, -2.0, 3.0, 4.0, -1.0]);
    close(m.skew, 0.0, 1e-15);
    // m4 = 194/5, m2 = 26/5.
    close(m.kurtosis, (194.0 / 5.0) / (26.0f64 / 5.0).powi(2), 1e-12);

    assert_eq!(TradeSummary::of(&[]), TradeSummary::default());
    let one = TradeSummary::of(&[-0.5]);
    assert_eq!((one.trades, one.wins, one.sharpe_per_trade), (1, 0, 0.0));
    close(one.max_drawdown, 0.5, 1e-15);
    close(one.break_even_cost_per_round_trip, -0.5, 1e-15);
}

#[test]
fn drawdown_counts_from_the_running_peak() {
    assert_eq!(max_drawdown(&[]), 0.0);
    assert_eq!(max_drawdown(&[1.0, 2.0, 3.0]), 0.0);
    close(max_drawdown(&[2.0, -1.0, -1.5, 3.0, -4.0, 1.0]), 4.0, 1e-15);
    // Losing from the start counts from zero.
    close(max_drawdown(&[-1.0, -1.0, 0.5]), 2.0, 1e-15);
}

#[test]
fn the_deflated_sharpe_ratio_on_fixed_inputs() {
    // SR 0.3 per trade over 50 trades, skew −0.5, kurtosis 4, the best of
    // 10 variants; Sharpe variance defaults to 1/49.
    let d = deflated_sharpe(0.3, 50, -0.5, 4.0, 10, None);
    close(d.sr_variance, 1.0 / 49.0, 1e-15);
    // √(1/49) · ((1−γ) Φ⁻¹(0.9) + γ Φ⁻¹(1 − 1/(10e))) = 1.5745983/7.
    close(d.bar, 0.224_942_614_477_964_26, 1e-9);
    close(d.psr, 0.971_492_882_237_989_7, 1e-9);
    close(d.dsr, 0.683_021_395_535_224_5, 1e-8);
    assert!(!d.passes(0.95));
    // One variant: no deflation; the bar is zero and DSR is PSR.
    let one = deflated_sharpe(0.3, 50, -0.5, 4.0, 1, None);
    assert_eq!(one.bar, 0.0);
    close(one.dsr, one.psr, 1e-15);
    close(expected_max_sharpe(100, 1.0), 2.530_602_893_201_685, 1e-8);
}

#[test]
fn the_bar_rises_with_the_number_of_variants() {
    let mut last = deflated_sharpe(0.3, 50, -0.5, 4.0, 1, None);
    for n in [2, 5, 10, 100, 1_000, 10_000, 1_000_000] {
        let d = deflated_sharpe(0.3, 50, -0.5, 4.0, n, None);
        assert!(d.bar > last.bar, "{n}: {} <= {}", d.bar, last.bar);
        assert!(d.dsr < last.dsr, "{n}: {} >= {}", d.dsr, last.dsr);
        assert_eq!(d.psr, last.psr, "PSR ignores selection");
        last = d;
    }
    // A wider spread of Sharpe estimates across trials raises it too.
    assert!(expected_max_sharpe(100, 0.04) > expected_max_sharpe(100, 0.01));
    // From a trade list: the same as from its moments.
    let pnls = [1.0, -2.0, 3.0, 4.0, -1.0, 0.5, 2.0, -0.5];
    let a = deflated_sharpe_of(&pnls, 20, None);
    let m = moments(&pnls);
    let b = deflated_sharpe(a.sharpe, 8, m.skew, m.kurtosis, 20, None);
    assert_eq!(a, b);
}

#[test]
fn the_decay_curve_is_shaped_from_results_at_each_delay() {
    let at = [
        (10.0, vec![-0.02]),
        (0.4, vec![0.05, 0.03]),
        (1.0, vec![0.03]),
        (2.0, vec![0.02, 0.02]),
        (5.0, vec![0.01, -0.01]),
    ];
    let r: Vec<(f64, &[f64])> = at.iter().map(|(d, v)| (*d, v.as_slice())).collect();
    let c = decay_curve(&r, Some(1.5));
    let xs: Vec<f64> = c.points.iter().map(|p| p.x).collect();
    assert_eq!(xs, DECAY_DELAYS_S.to_vec());
    let edges: Vec<f64> = c.points.iter().map(|p| p.edge).collect();
    for (e, want) in edges.iter().zip([0.04, 0.03, 0.02, 0.0, -0.02]) {
        close(*e, want, 1e-15);
    }
    close(c.points[2].retained, 0.5, 1e-12);
    // Half of 0.04 is reached at 2 s; zero at 5 s.
    close(c.half_life_s.unwrap(), 2.0, 1e-12);
    close(c.break_even_delay_s.unwrap(), 5.0, 1e-12);
    close(c.edge_at_p90.unwrap(), 0.025, 1e-12);
    close(c.edge_at(7.5).unwrap(), -0.01, 1e-12);
    assert_eq!(c.edge_at(20.0), None);
    // An edge that never decays to zero has no break-even delay.
    let flat = [(0.4, vec![0.01]), (10.0, vec![0.008])];
    let r: Vec<(f64, &[f64])> = flat.iter().map(|(d, v)| (*d, v.as_slice())).collect();
    let c = decay_curve(&r, None);
    assert_eq!((c.half_life_s, c.break_even_delay_s), (None, None));
}

#[test]
fn the_capacity_curve_is_shaped_from_results_at_each_size() {
    let at = [
        (0.1, vec![0.002, 0.002]),
        (0.5, vec![0.008]),
        (1.0, vec![0.01, 0.0]),
        (2.0, vec![-0.01]),
    ];
    let r: Vec<(f64, &[f64])> = at.iter().map(|(d, v)| (*d, v.as_slice())).collect();
    let c = capacity_curve(&r);
    assert_eq!(c.best_size, Some(0.5));
    for (e, want) in c.edge_per_unit.iter().zip([0.02, 0.016, 0.005, -0.005]) {
        close(*e, want, 1e-12);
    }
    // 0.005 at 1 SOL, −0.01 at 2: zero a third of the way.
    close(c.max_profitable_size.unwrap(), 1.0 + 1.0 / 3.0, 1e-12);
}

#[test]
fn missed_trades_against_filled_ones() {
    let c = missed_vs_filled(&[0.1, -0.1, 0.0], &[0.2, 0.0]);
    close(c.fill_rate, 0.6, 1e-15);
    close(c.mean_difference, 0.1, 1e-15);
    // se = √(0.01/3 + 0.02/2).
    close(c.welch_t, 0.1 / (0.01f64 / 3.0 + 0.01).sqrt(), 1e-12);
    assert!(c.missed_better);
    let c = missed_vs_filled(&[0.1, 0.2], &[]);
    assert!(c.mean_difference.is_nan() && !c.missed_better);
    close(c.fill_rate, 1.0, 1e-15);
}

#[test]
fn a_stated_tail_loss_scenario() {
    // Mean 0.05 SOL a trade at 0.5 SOL a trade; one trade in 50 lost whole.
    let t = tail_loss(&[0.1, 0.1, -0.05, 0.05], 0.5, 0.02);
    close(t.mean_pnl, 0.05, 1e-15);
    close(t.expected_pnl_per_trade, 0.98 * 0.05 - 0.02 * 0.5, 1e-15);
    close(t.expected_net_pnl, 0.156, 1e-12);
    close(t.expected_tail_cost, 0.044, 1e-12);
    close(t.expected_net_pnl + t.expected_tail_cost, 0.2, 1e-12);
    close(t.break_even_loss_rate, 0.05 / 0.55, 1e-15);
    // At the break-even rate the expectation is zero.
    let z = tail_loss(&[0.1, 0.1, -0.05, 0.05], 0.5, t.break_even_loss_rate);
    close(z.expected_net_pnl, 0.0, 1e-12);
    assert_eq!(tail_loss(&[-0.1], 0.5, 0.01).break_even_loss_rate, 0.0);
}

#[test]
fn a_lower_bound_on_the_mean_for_promotion() {
    // Mean 1, s = √6.5, n = 5: 1 − t(0.95, 4) · √6.5/√5.
    let b = mean_lower_bound(&[1.0, -2.0, 3.0, 4.0, -1.0], 0.95);
    close(b.std_error, 1.140_175_425_099_137_8, 1e-12);
    close(b.lower, -1.430_679_315_846_218, 1e-8);
    assert!(!b.positive());
    // A steady small edge clears it.
    let steady: Vec<f64> = (0..40).map(|i| 0.01 + 0.002 * (i % 3) as f64).collect();
    let b = mean_lower_bound(&steady, 0.95);
    assert!(b.positive() && b.lower < b.mean, "{b:?}");
    // Higher confidence, lower bound.
    assert!(mean_lower_bound(&steady, 0.99).lower < b.lower);
    assert!(mean_lower_bound(&[0.1], 0.95).lower.is_nan());
}
