use super::*;
use crate::sim::DEFAULT_FEES;
use crate::testkit::{T0, planted_market, planted_policy, write_log};

const H: i64 = 3_600_000_000;

/// The planted policy as a template: the entry threshold and the
/// take-profit vary.
fn template() -> Template {
    let mut p = planted_policy("planted-${id}", 0.0, 777.0);
    p.entry = "ret_1m > ${thr}".into();
    let text = serde_json::to_string_pretty(&p)
        .unwrap()
        .replace("777.0", "${tp}");
    Template::parse(&text).unwrap()
}

fn spec(population: usize, generations: usize) -> SearchSpec {
    serde_json::from_value(serde_json::json!({
        "population": population,
        "generations": generations,
        "elite": 3,
        "candidates": 3,
        "folds": 4,
        "min_trades": 8,
        "drawdown_penalty": 1.0,
        "params": {
            "thr": { "min": 0.0, "max": 0.15, "step": 0.001 },
            "tp": { "min": 2.0, "max": 15.0, "step": 0.5 }
        }
    }))
    .unwrap()
}

fn parse(text: &str) -> anyhow::Result<Policy> {
    Ok(serde_json::from_str(text)?)
}

fn run<'a>(log: &'a Path, seed: u64, threads: usize) -> SearchRun<'a> {
    SearchRun {
        events: log,
        from: T0 + 600_000_000,
        to: T0 + 600_000_000 + 4 * H,
        seed,
        cfg: CoreConfig::default(),
        fees: vec![],
        default_fees: Some(DEFAULT_FEES),
        tick_us: 100_000,
        threads,
        currency: Default::default(),
        parse: &parse,
        reports: false,
    }
}

fn planted_log() -> tempfile::TempDir {
    let log = tempfile::tempdir().unwrap();
    write_log(log.path(), &planted_market(3, 4 * 60 + 15, 2, 5)).unwrap();
    log
}

#[test]
fn templates_mark_the_numbers_that_vary() {
    let t =
        Template::parse("name = \"m-${id}\"\nentry = \"ret_5m > ${ret}\"\ntp = ${tp}\n").unwrap();
    assert_eq!(
        t.names.iter().cloned().collect::<Vec<_>>(),
        ["id", "ret", "tp"]
    );
    let v = BTreeMap::from([("ret".into(), "0.035".into()), ("tp".into(), "12.5".into())]);
    assert_eq!(
        t.render("ab12cd34", &v),
        "name = \"m-ab12cd34\"\nentry = \"ret_5m > 0.035\"\ntp = 12.5\n"
    );
    assert!(
        Template::parse("name = \"m\"\ntp = ${tp}").is_err(),
        "no ${{id}}"
    );
    assert!(Template::parse("name = \"m-${id}\"\ntp = ${tp").is_err());
    assert!(Template::parse("name = \"m-${id}\"\ntp = ${t p}").is_err());
    // Every placeholder needs a range, and every range a placeholder.
    let mut s = spec(4, 1);
    assert!(template().check(&s).is_ok());
    s.params.remove("tp");
    assert!(
        template()
            .check(&s)
            .unwrap_err()
            .to_string()
            .contains("${tp}")
    );
    let mut s = spec(4, 1);
    s.params.insert(
        "other".into(),
        ParamRange {
            min: 0.0,
            max: 1.0,
            step: None,
            integer: false,
        },
    );
    assert!(
        template()
            .check(&s)
            .unwrap_err()
            .to_string()
            .contains("other")
    );
}

#[test]
fn specs_are_checked_and_values_snap_to_their_grid() {
    let s = spec(4, 1);
    s.validate().unwrap();
    let thr = &s.params["thr"];
    assert_eq!(thr.snap(0.03549), 0.035);
    assert_eq!(thr.snap(-1.0), 0.0);
    assert_eq!(thr.snap(9.0), 0.15);
    assert_eq!(thr.format(thr.snap(0.0356)), "0.036");
    let tp = &s.params["tp"];
    assert_eq!(tp.snap(12.74), 12.5);
    assert_eq!(tp.format(12.5), "12.5");
    let n = ParamRange {
        min: 1.0,
        max: 5.0,
        step: None,
        integer: true,
    };
    assert_eq!((n.snap(2.6), n.format(3.0)), (3.0, "3".to_string()));
    let d = ParamRange {
        min: 0.0,
        max: 1.0,
        step: None,
        integer: false,
    };
    assert_eq!(d.snap(0.12345), 0.123);

    for bad in [
        serde_json::json!({ "params": {} }),
        serde_json::json!({ "params": { "x": { "min": 1.0, "max": 1.0 } } }),
        serde_json::json!({ "params": { "id": { "min": 0.0, "max": 1.0 } } }),
        serde_json::json!({ "folds": 1, "params": { "x": { "min": 0.0, "max": 1.0 } } }),
        serde_json::json!({ "elite": 30, "params": { "x": { "min": 0.0, "max": 1.0 } } }),
    ] {
        let s: SearchSpec = serde_json::from_value(bad.clone()).unwrap();
        assert!(s.validate().is_err(), "{bad}");
    }
    // Unknown settings are refused, not ignored.
    assert!(
        serde_json::from_value::<SearchSpec>(serde_json::json!({ "popsize": 3, "params": {} }))
            .is_err()
    );
}

#[test]
fn the_same_seed_gives_the_same_candidates() {
    let log = planted_log();
    let (s, t) = (spec(8, 3), template());
    let a = search(&s, &t, &run(log.path(), 42, 1)).unwrap();
    let b = search(&s, &t, &run(log.path(), 42, 4)).unwrap();
    assert!(!a.candidates.is_empty());
    assert_eq!(
        serde_json::to_string(&a).unwrap(),
        serde_json::to_string(&b).unwrap()
    );
    // Another seed starts elsewhere.
    let c = search(&s, &t, &run(log.path(), 43, 4)).unwrap();
    assert_ne!(
        serde_json::to_string(&a.generations).unwrap(),
        serde_json::to_string(&c.generations).unwrap()
    );
}

/// The planted rule (`testkit::planted_market`): a one-minute return
/// threshold between ln 1.03 and ln 1.06 buys only the pumps, and a
/// take-profit near or above the pump's plateau (~9%) holds to it. The search
/// finds it from a random start, and the last fold, never seen in
/// training, confirms it.
#[test]
fn the_search_finds_the_planted_rule() {
    let log = planted_log();
    let r = search(&spec(16, 8), &template(), &run(log.path(), 7, 4)).unwrap();
    assert_eq!(r.folds.len(), 4);
    assert!(r.variants_tried > 16, "{}", r.variants_tried);
    let best = &r.candidates[0];
    let (thr, tp) = (best.params["thr"], best.params["tp"]);
    assert!(
        thr > 1.03f64.ln() && thr < 1.06f64.ln(),
        "thr {thr} outside the planted region: {:?}",
        r.generations
    );
    assert!(tp >= 8.0, "tp {tp}: {:?}", r.generations);
    assert!(best.fitness > 0.0);
    assert_eq!(best.train.len(), 3);
    assert!(best.train.iter().all(|f| f.summary.net_pnl > 0.0));
    let v = &best.validation;
    assert!(v.summary.trades > 0 && v.summary.net_pnl > 0.0, "{v:?}");
    assert_eq!(v.to, r.to);
    // A candidate is a policy file with its numbers filled in, named apart.
    assert!(best.name.starts_with("planted-") && best.name.ends_with(&best.id));
    assert!(best.policy_text.contains(&format!("ret_1m > {thr}")));
    assert_eq!(parse(&best.policy_text).unwrap(), best.policy);
    // Ranked by fitness on the training folds.
    for w in r.candidates.windows(2) {
        assert!(w[0].fitness >= w[1].fitness);
    }
}

#[test]
fn invalid_variants_are_unfit_not_fatal() {
    let log = planted_log();
    // A take-profit below 3x the round trip's cost fails the cost guard.
    let mut s = spec(8, 2);
    s.params.insert(
        "tp".into(),
        ParamRange {
            min: 0.5,
            max: 15.0,
            step: Some(0.5),
            integer: false,
        },
    );
    let r = search(&s, &template(), &run(log.path(), 3, 2)).unwrap();
    assert!(r.invalid > 0, "some draws fall below the guard");
    let costs = CoreConfig::default().costs;
    assert!(!r.candidates.is_empty());
    for c in &r.candidates {
        let floor = crate::core::COST_GUARD_X * crate::core::round_trip_cost_pct(&c.policy, &costs);
        assert!(c.policy.exit.take_profit_pct >= floor, "{c:?}");
    }
    // Invalid draws don't count as variants tried.
    let simulated: usize = r.generations.iter().map(|g| g.evaluated).sum();
    assert_eq!(r.variants_tried, simulated);
}

#[test]
fn candidates_carry_honest_reports_over_the_validation_fold() {
    let log = planted_log();
    let s = spec(8, 3);
    let mut rr = run(log.path(), 42, 4);
    rr.reports = true;
    let r = search(&s, &template(), &rr).unwrap();
    assert!(!r.candidates.is_empty());
    let (from, to) = *r.folds.last().unwrap();
    for c in &r.candidates {
        let rep = c.report.as_ref().expect("a report");
        assert_eq!((rep.window.from, rep.window.to), (from, to));
        assert_eq!(rep.subject.name, c.name);
        // Every variant the search could have tried raises the bar.
        assert_eq!(rep.variants.tried, 24);
        assert_eq!(rep.variants.deflated.trials, 24);
        // The base figures are the validation fold's own.
        assert_eq!(rep.base.summary, c.validation.summary);
        assert!(rep.stressed.run.summary.net_pnl <= rep.base.summary.net_pnl);
    }
    // Without the flag, none.
    let plain = search(&s, &template(), &run(log.path(), 42, 4)).unwrap();
    assert!(plain.candidates.iter().all(|c| c.report.is_none()));
}
