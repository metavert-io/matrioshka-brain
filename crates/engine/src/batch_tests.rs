use super::*;
use crate::sim::{DEFAULT_FEES, SimSpec, simulate};
use crate::testkit::{T0, planted_market, planted_policy, write_log};

const S: i64 = 1_000_000;

fn variants() -> Vec<Variant> {
    let mut v = vec![];
    for (i, thr) in [0.01, 0.02, 0.04, 0.05, 0.08, 0.12].iter().enumerate() {
        for tp in [3.0, 8.0] {
            let name = format!("v{i}-{tp}");
            v.push(Variant {
                id: name.clone(),
                params: BTreeMap::from([("thr".into(), *thr), ("tp".into(), tp)]),
                policies: vec![planted_policy(&name, *thr, tp)],
                conditions: Default::default(),
            });
        }
    }
    // A variant of two policies at once.
    v.push(Variant {
        id: "pair".into(),
        params: BTreeMap::new(),
        policies: vec![
            planted_policy("a", 0.04, 8.0),
            planted_policy("b", 0.01, 3.0),
        ],
        conditions: Default::default(),
    });
    v
}

fn spec<'a>(log: &'a Path, threads: usize) -> BatchSpec<'a> {
    BatchSpec {
        events: log,
        from: T0 + 10 * 60 * S,
        to: T0 + 60 * 60 * S,
        variants: variants(),
        cfg: CoreConfig::default(),
        fees: vec![],
        default_fees: Some(DEFAULT_FEES),
        tick_us: 100_000,
        threads,
        keep_records: true,
    }
}

fn digests(r: &BatchReport) -> Vec<(String, String, u64, f64)> {
    r.results
        .iter()
        .map(|x| {
            (
                x.id.clone(),
                x.report.decisions_digest.clone(),
                x.report.trades,
                x.report.pnl_sol,
            )
        })
        .collect()
}

#[test]
fn each_variant_equals_its_own_sim_run() {
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &planted_market(3, 60, 2, 7)).unwrap();
    let s = spec(log.path(), 4);
    let b = simulate_batch(&s).unwrap();
    assert_eq!(b.results.len(), s.variants.len());
    assert!(
        b.results.iter().filter(|r| r.report.trades > 0).count() >= 6,
        "most variants should trade: {:?}",
        digests(&b)
    );
    for (r, v) in b.results.iter().zip(&s.variants) {
        let one = simulate(&SimSpec {
            events: log.path(),
            from: s.from,
            to: s.to,
            policies: v.policies.clone(),
            cfg: s.cfg.clone(),
            fees: vec![],
            default_fees: s.default_fees,
            tick_us: s.tick_us,
        })
        .unwrap();
        assert_eq!(r.id, v.id);
        assert_eq!(r.params, v.params);
        // Every figure `mb sim` reports, and every record.
        assert_eq!(
            serde_json::to_value(&r.report).unwrap(),
            serde_json::to_value(&one).unwrap(),
            "{}",
            v.id
        );
        assert_eq!(
            untimed(&r.report.records),
            untimed(&one.records),
            "{}",
            v.id
        );
        assert_eq!(r.trade_pnl_sol, trade_pnls(&one.records));
        let sum: f64 = r.trade_pnl_sol.iter().sum();
        assert!((sum - one.pnl_sol).abs() < 1e-9);
    }
}

#[test]
fn the_thread_count_changes_nothing() {
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &planted_market(3, 60, 2, 11)).unwrap();
    let one = simulate_batch(&spec(log.path(), 1)).unwrap();
    let base = serde_json::to_string(&one).unwrap();
    for threads in [2, 3, 8, 64] {
        let n = simulate_batch(&spec(log.path(), threads)).unwrap();
        assert_eq!(
            serde_json::to_string(&n).unwrap(),
            base,
            "{threads} threads"
        );
        for (a, b) in one.results.iter().zip(&n.results) {
            assert_eq!(untimed(&a.report.records), untimed(&b.report.records));
        }
    }
}

#[test]
fn a_variant_that_does_not_compile_fails_the_batch_before_reading() {
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &planted_market(1, 20, 2, 1)).unwrap();
    let mut s = spec(log.path(), 2);
    s.variants[3].policies[0].entry = "no_such_feature > 1".into();
    let e = simulate_batch(&s).unwrap_err().to_string();
    assert!(e.contains(&s.variants[3].id), "{e}");
    s.variants.clear();
    assert!(simulate_batch(&s).is_err());
}

#[test]
fn records_are_dropped_unless_kept() {
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &planted_market(2, 30, 2, 3)).unwrap();
    let mut s = spec(log.path(), 2);
    s.to = T0 + 30 * 60 * S;
    s.keep_records = false;
    let b = simulate_batch(&s).unwrap();
    assert!(b.results.iter().all(|r| r.report.records.is_empty()));
    // The trade list survives.
    let traded = b.results.iter().find(|r| r.report.trades > 0).unwrap();
    assert_eq!(traded.trade_pnl_sol.len() as u64, traded.report.trades);
}

/// The planted rule (see `testkit::planted_market`): thresholds between
/// the fake's jump and the pump's win most; lower ones lose on the fakes;
/// higher ones win less.
#[test]
fn the_planted_market_rewards_the_planted_region() {
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &planted_market(3, 180, 2, 5)).unwrap();
    let mut s = spec(log.path(), 4);
    s.to = T0 + 180 * 60 * S;
    s.keep_records = false;
    let thresholds = [0.01, 0.025, 0.035, 0.045, 0.055, 0.07, 0.1];
    s.variants = thresholds
        .iter()
        .map(|thr| Variant {
            id: format!("{thr}"),
            params: BTreeMap::from([("thr".into(), *thr)]),
            policies: vec![planted_policy("p", *thr, 12.0)],
            conditions: Default::default(),
        })
        .collect();
    let b = simulate_batch(&s).unwrap();
    let pnl = |thr: f64| {
        let r = b.results.iter().find(|r| r.params["thr"] == thr).unwrap();
        assert!(r.report.trades > 0, "{thr}");
        r.report.pnl_sol
    };
    let best = pnl(0.035);
    assert!(best > 0.5, "{best}");
    for t in [0.045, 0.055] {
        assert!((pnl(t) - best).abs() < 1e-9, "{t}: same trades as 0.035");
    }
    for t in [0.01, 0.025] {
        assert!(pnl(t) < 0.0, "{t} buys the fakes: {}", pnl(t));
    }
    assert!(pnl(0.07) < best && pnl(0.1) < pnl(0.07));
}

/// Records without the decision thread's own timings (`decide_ns`), which
/// differ from run to run.
fn untimed(rs: &[Record]) -> Vec<Record> {
    rs.iter()
        .map(|r| match r {
            Record::Intent(i) => {
                let mut i = (**i).clone();
                i.stages.decide_ns = 0;
                Record::Intent(Box::new(i))
            }
            r => r.clone(),
        })
        .collect()
}
