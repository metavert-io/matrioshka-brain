//! The validation suite on synthetic tapes with planted operators (some
//! with a funding trail, some co-signing, some only moving together) and
//! confounds (background wallets, launch snipers, a trading app's
//! copy-traders on its common settings). Deterministic seeds; no reads.

use super::*;

fn cell<'a>(o: &'a Outcome, kind: &str, strength: &str) -> &'a Measured {
    o.cells
        .iter()
        .find(|c| c.kind == kind && c.strength == strength)
        .unwrap_or_else(|| panic!("{kind}/{strength}"))
}

#[test]
fn intervals_tails_and_aucs_are_right() {
    let (p, lo, hi) = wilson(90, 100);
    assert!((p - 0.9).abs() < 1e-12);
    assert!(
        (lo - 0.8256).abs() < 1e-3 && (hi - 0.9448).abs() < 1e-3,
        "{lo} {hi}"
    );
    assert_eq!(wilson(0, 0), (0.0, 0.0, 1.0));
    // 30 of 30 is not yet 90% at its lower end; 40 of 40 is.
    assert!(wilson(30, 30).1 < BAR && wilson(40, 40).1 > BAR);
    // Poisson tails against direct sums.
    let direct = |k: usize, l: f64| -> f64 {
        let mut c = 0.0;
        let mut term = (-l).exp();
        for i in 0..k {
            if i > 0 {
                term *= l / i as f64;
            }
            c += term;
        }
        1.0 - c
    };
    for (k, l) in [(1, 0.5), (3, 2.0), (5, 1.0), (10, 9.0), (2, 0.01)] {
        assert!(
            (poisson_at_least(k, l) - direct(k, l)).abs() < 1e-9,
            "{k} {l}"
        );
    }
    assert_eq!(poisson_at_least(0, 3.0), 1.0);
    assert_eq!(poisson_at_least(2, 0.0), 0.0);
    // No underflow far in the tail.
    let t = poisson_at_least(1_000, 800.0);
    assert!(t > 0.0 && t < 1e-10, "{t}");
    assert!(poisson_at_least(700, 800.0) > 0.99);
    // AUC: perfect, none, ties.
    assert_eq!(auc(&[0.9, 0.8], &[0.1, 0.2]), 1.0);
    assert_eq!(auc(&[0.1], &[0.9]), 0.0);
    assert_eq!(auc(&[0.5], &[0.5]), 0.5);
    let (lo, hi) = auc_interval(0.9, 100, 2000);
    assert!(lo > 0.85 && hi < 0.95, "{lo} {hi}");
}

#[test]
fn the_label_frequency_needs_both_routes_to_overlap() {
    // 800 funding-route pairs, 600 co-signed, 480 both: the funding route
    // shows 80% of related pairs, so about 1,000 are related; 920 have a
    // trail.
    let f = LabelFreq::of(800, 600, 480, 920);
    assert!(f.estimated);
    assert!((f.c - 0.92).abs() < 1e-9, "{}", f.c);
    // c's upper end: from the exact upper end of 480 of 600.
    let (_, c1_hi) = clopper_pearson(480, 600);
    assert!(
        (f.high() - 920.0 * c1_hi / 800.0).abs() < 1e-9,
        "{}",
        f.high()
    );
    assert!(f.high() > f.c && f.high() < 1.0);
    // The same rates from a tenth of the pairs: c's upper end reaches 1, so
    // the correction can't lift anything.
    let small = LabelFreq::of(80, 60, 48, 92);
    assert!(small.estimated && small.high() == 1.0);
    // Too little overlap: not estimated (the labelled precision stands).
    let g = LabelFreq::of(80, 60, 10, 130);
    assert!(!g.estimated && g.c == 1.0 && g.high() == 1.0);
    // The gate: 92 of 100 flagged pairs labelled. Uncorrected, the lower
    // bound is under 90%; corrected, the labelled precision's exact lower
    // end over c's upper end.
    let (raw, none) = gate_precision(92, 100, &g, true);
    assert!(raw < 0.9 && none.is_none());
    assert_eq!(raw, clopper_pearson(92, 100).0);
    let (cor, point) = gate_precision(92, 100, &f, true);
    assert!((point.unwrap() - 1.0).abs() < 1e-9);
    assert!((cor - raw / f.high()).abs() < 1e-12);
    assert!(cor > raw && cor < 1.0, "{cor}");
    assert_eq!(gate_precision(92, 100, &small, true).0, raw);
    // When the routes' recalls disagree the correction isn't used.
    assert_eq!(gate_precision(92, 100, &f, false).0, raw);
    assert_eq!(gate_precision(0, 0, &f, true), (0.0, None));
}

/// The exact interval against known values, and its ends' coverage.
#[test]
fn clopper_pearson_is_exact() {
    // Known values (by direct binomial sums and bisection, independently).
    for (k, n, lo, hi) in [
        (90, 100, 0.823_777_402, 0.950_995_311),
        (36, 50, 0.575_094_643, 0.837_689_399),
        (50, 50, 0.928_878_264, 1.0),
        (0, 20, 0.0, 0.168_433_471),
        (1, 3, 0.008_403_759, 0.905_700_676),
        (480, 600, 0.765_716_915, 0.831_297_530),
    ] {
        let (a, b) = clopper_pearson(k, n);
        assert!(
            (a - lo).abs() < 1e-8 && (b - hi).abs() < 1e-8,
            "{k}/{n}: {a} {b}"
        );
    }
    assert_eq!(clopper_pearson(0, 0), (0.0, 1.0));
    // Large n stays finite and inside Wilson's neighbourhood.
    let (a, b) = clopper_pearson(900_000, 1_000_000);
    let (_, wl, wh) = wilson(900_000, 1_000_000);
    assert!((a - wl).abs() < 1e-4 && (b - wh).abs() < 1e-4, "{a} {b}");
    // The tail it inverts.
    assert!((binom_at_least(3, 5, 0.5) - 0.5).abs() < 1e-12);
    assert!((binom_at_least(1, 10, 0.1) - (1.0 - 0.9f64.powi(10))).abs() < 1e-12);
}

/// The reviewers' cases (F2): a cell whose labelled share is above c's
/// upper end can't use the correction, and nothing writes a precision of 1
/// (an error rate of 0) from 50 pairs.
#[test]
fn the_gate_never_overstates_small_cells() {
    let lf = |c: f64, var_log: f64| LabelFreq {
        c,
        var_log,
        estimated: true,
        funding: 0,
        co_signed: 0,
        both: 0,
        any: 0,
    };
    // 36 of 50 labelled with c = 0.64: 72% is above c's upper end (about
    // 71%), so the labels aren't a fair sample here; the labelled lower end
    // stands, far under the bar.
    let a = lf(0.64, 0.003);
    assert!(!a.fits(36, 50));
    let (g, point) = gate_precision(36, 50, &a, true);
    assert!(g < BAR && point.is_none(), "{g}");
    assert_eq!(g, clopper_pearson(36, 50).0);
    // Every one of 50 labelled with c = 0.90: never 1.0 / error 0.0.
    let b = lf(0.90, 0.001);
    let (g, _) = gate_precision(50, 50, &b, true);
    assert!(g < 0.95 && 1.0 - g > 0.05, "{g}");
    // Not even without a correction.
    let (g, _) = gate_precision(50, 50, &LabelFreq::of(0, 0, 0, 0), true);
    assert!(g < 0.93, "{g}");
}

/// F2: the gate's miss rate (how often it is above the true precision at
/// the deployed base rate) at 50 flagged pairs, for every precision from 0.9
/// to 1, with c known (not estimated) and estimated from 60 and from 600
/// co-signed pairs. Exactly, over every outcome (the labelled count and the
/// routes' overlap), and by a seeded simulation of the same draws.
#[test]
fn the_gate_misses_at_most_its_share_at_fifty_pairs() {
    const F: usize = 50;
    fn binom_pmf(k: usize, n: usize, p: f64) -> f64 {
        if p <= 0.0 {
            return f64::from(u8::from(k == 0));
        }
        if p >= 1.0 {
            return f64::from(u8::from(k == n));
        }
        let ln_c =
            ln_gamma(n as f64 + 1.0) - ln_gamma(k as f64 + 1.0) - ln_gamma((n - k) as f64 + 1.0);
        (ln_c + k as f64 * p.ln() + (n - k) as f64 * (1.0 - p).ln()).exp()
    }
    // (co-signed pairs, the funding route's true rate among them); None:
    // c not estimated (= 1).
    let settings: [Option<(usize, f64)>; 4] =
        [None, Some((60, 0.8)), Some((600, 0.8)), Some((60, 0.9))];
    let mut worst = 0.0f64;
    for set in settings {
        // The gate for every outcome, computed once.
        let overlaps: Vec<usize> = match set {
            None => vec![0],
            Some((m, _)) => (0..=m).collect(),
        };
        let lf_of = |both: usize| match set {
            // funding = any: c = both / m.
            Some((m, _)) => LabelFreq::of(1_000, m, both, 1_000),
            None => LabelFreq::of(0, 0, 0, 0),
        };
        let table: Vec<Vec<f64>> = overlaps
            .iter()
            .map(|b| {
                let lf = lf_of(*b);
                (0..=F)
                    .map(|tp| gate_precision(tp, F, &lf, true).0)
                    .collect()
            })
            .collect();
        let c_true = set.map_or(1.0, |s| s.1);
        let mut rng = Rng(0x5eed_0fc0_ffee);
        for step in 0..=40 {
            let pi = 0.90 + 0.0025 * step as f64;
            let p_lab = pi * c_true;
            // Exactly.
            let mut miss = 0.0;
            for (bi, b) in overlaps.iter().enumerate() {
                let pb = match set {
                    Some((m, c1)) => binom_pmf(*b, m, c1),
                    None => 1.0,
                };
                if pb < 1e-15 {
                    continue;
                }
                for (tp, g) in table[bi].iter().enumerate() {
                    if *g > pi + 1e-12 {
                        miss += pb * binom_pmf(tp, F, p_lab);
                    }
                }
            }
            worst = worst.max(miss);
            assert!(
                miss <= 0.025 + 1e-9,
                "{set:?} precision {pi:.4}: misses {miss:.4}"
            );
            // The same by simulation (20,000 draws of both counts, each by
            // its distribution's inverse).
            let cdf = |n: usize, p: f64| -> Vec<f64> {
                let mut acc = 0.0;
                (0..=n)
                    .map(|k| {
                        acc += binom_pmf(k, n, p);
                        acc
                    })
                    .collect()
            };
            let draw =
                |cdf: &[f64], u: f64| cdf.iter().position(|x| u <= *x).unwrap_or(cdf.len() - 1);
            let tp_cdf = cdf(F, p_lab);
            let b_cdf = match set {
                Some((m, c1)) => cdf(m, c1),
                None => vec![1.0],
            };
            let trials = 20_000;
            let mut sim = 0usize;
            for _ in 0..trials {
                let tp = draw(&tp_cdf, rng.unit());
                let bi = draw(&b_cdf, rng.unit());
                sim += usize::from(table[bi][tp] > pi + 1e-12);
            }
            let rate = sim as f64 / trials as f64;
            assert!(
                rate <= 0.03,
                "{set:?} precision {pi:.4}: simulated misses {rate:.4}"
            );
        }
    }
    eprintln!("the gate's worst exact miss rate at 50 pairs: {worst:.4}");
}

#[test]
fn too_little_data_is_not_enough_and_writes_nothing() {
    for t in [Tape::default(), planted(3, 60, 40, 0.8, 0.7)] {
        let o = validate(&t, &VParams::default(), None);
        assert_eq!(o.state, "not_enough");
        assert!(o.cells.is_empty() && o.passed.is_empty() && o.export.is_none());
        assert!(o.independent.is_empty() && !o.model_passed);
        assert!(!o.report["reasons"].as_array().unwrap().is_empty());
        assert!(o.markdown.contains("Not enough yet"), "{}", o.markdown);
        assert!(o.markdown.contains("Nothing was written"));
    }
}

#[test]
fn masking_removes_every_funding_input_and_labels_keep_them() {
    let t = planted(5, 200, 60, 1.0, 0.0);
    let all: Vec<u32> = (0..t.coins.len() as u32).collect();
    let m = masked(&t, &all);
    assert!(m.funders.is_empty() && m.funded.is_empty() && m.dests.is_empty());
    assert_eq!(m.swaps.len(), t.swaps.len());
    assert_eq!(m.names.len(), t.names.len(), "ids are kept");
    let p = VParams::default().run;
    // The masked analysis has no funding link; the labels have every
    // operator's.
    let a = run::analyse(&m, &p);
    assert!(
        a.links
            .iter()
            .all(|l| model::of(l.kind).unwrap().family != "funding")
    );
    let l = labels(&t, &p);
    let x = t.names.get("OPX0000").unwrap();
    let y = t.names.get("OPY0000").unwrap();
    assert_eq!(l.route(&pair(x, y)), FUNDING_ROUTE);
    assert!(l.kinds.contains_key("shared_funder"));
}

/// The bar: planted operators pass with the filters on; with them off, the
/// copy-traders and the app's common settings bring the precision down.
#[test]
fn with_the_filters_planted_operators_pass_and_without_them_precision_is_low() {
    let t = planted(7, 320, 500, 0.8, 0.7);
    let started = std::time::Instant::now();
    let o = validate(&t, &VParams::default(), None);
    eprintln!("validation in {:?}", started.elapsed());
    assert_eq!(o.state, "measured", "{}", o.report["reasons"]);
    for c in o.cells.iter().filter(|c| c.flagged > 0) {
        eprintln!(
            "{}/{}: flagged {} labelled {} gate {:.3} labelled precision {:.3}",
            c.kind, c.strength, c.flagged, c.labelled, c.gate, c.labelled_precision
        );
    }
    eprintln!("label frequency {}", o.report["label_frequency"]);
    eprintln!("independence {}", o.report["independence"]);
    let strong = cell(&o, "co_entry", "strong");
    assert!(strong.enough && strong.passed, "{}", strong.json);
    assert!(o.passed.contains(&"co_entry/strong".to_string()));
    let settings = cell(&o, "same_settings", "moderate");
    assert!(settings.passed, "{}", settings.json);
    // Recall on each route separately, and the activity-matched rate.
    let r = &strong.json["recall"];
    assert!(r["funding_route"]["value"].as_f64().unwrap() > 0.8, "{r}");
    assert!(r["co_signed"]["value"].as_f64().unwrap() > 0.8, "{r}");
    assert!(strong.json["lift"].as_f64().unwrap() > 1000.0);
    // The copy-traders are capped at weak by their template: the weak cell
    // is far below the bar.
    let weak = cell(&o, "co_entry", "weak");
    assert!(weak.flagged > 0 && !weak.passed && weak.labelled_precision < 0.5);
    // Timing and settings are close to independent (with the filters).
    assert!(
        o.independent.contains(&"settings+timing".to_string()),
        "{}",
        o.report["independence"]
    );
    // Without the filters (the report's own check): the copy-traders join
    // the strong co-entries and the app's settings make links.
    let wf = o.report["without_filters"].as_array().unwrap();
    let find = |k: &str, s: &str| {
        wf.iter()
            .find(|x| x["type"] == k && x["strength"] == s)
            .unwrap_or_else(|| panic!("{k}/{s} without filters"))
    };
    let lp = |v: &Value| v["labelled_precision"].as_f64().unwrap();
    assert!(
        lp(find("co_entry", "strong")) < 0.6,
        "{}",
        find("co_entry", "strong")
    );
    assert!(lp(find("same_settings", "weak")) < 0.1);
    assert_eq!(find("co_entry", "strong")["passed"], false);
    // The same measurement run without the filters says so too: nothing
    // passes, and timing and settings are dependent (the template makes
    // both).
    let mut vp = VParams::default();
    vp.run.filters = false;
    let off = validate(&t, &vp, None);
    assert_eq!(off.state, "measured");
    assert!(
        !off.passed.contains(&"co_entry/strong".to_string()),
        "{:?}",
        off.passed
    );
    assert!(cell(&off, "co_entry", "strong").gate < BAR);
    assert!(
        !off.independent.contains(&"settings+timing".to_string()),
        "{}",
        off.report["independence"]
    );
    // Failure examples: public ones without wallets, the owner's with.
    let fx = &o.report["failures"]["flagged_without_paper_trail"];
    let any = fx.as_object().unwrap().values().next().unwrap()[0].clone();
    assert!(any.get("a").is_none() && any.get("words").is_none());
    let fi = &o.internal["failures"]["flagged_without_paper_trail"];
    let one = fi.as_object().unwrap().values().next().unwrap()[0].clone();
    assert!(one["a"].is_string() && one["words"].is_string());
    // The page.
    assert!(
        o.markdown.contains("| co_entry | strong |"),
        "{}",
        o.markdown
    );
    assert!(o.markdown.contains("Are the families independent?"));
    assert!(!o.markdown.contains("OPX"), "no wallets on the public page");
}

/// F4: without the filters a popular app's settings, shared by 10,000
/// payers of the later half, would pair all of them (about 50 million
/// links). The measurement samples such a combination (the cap's payers,
/// chosen by the seed), the pass completes, and the report and its page say
/// the unfiltered figures are sampled.
#[test]
fn a_crowded_setting_is_sampled_without_the_filters() {
    let mut t = planted(7, 320, 500, 0.8, 0.7);
    let split = super::super::tape::split_time(&t.coins).unwrap();
    let late: Vec<u32> = (0..t.coins.len() as u32)
        .filter(|c| t.coins[*c as usize].graduated_at >= split)
        .collect();
    let crowd = super::super::tape::Combo {
        cu_limit: Some(140_000),
        cu_price: Some(5_000),
        tip: None,
        programs: t.texts.id("pAMM>crowd"),
        opens: t.texts.id("ata_idempotent"),
    };
    let mut r = Rng(42);
    for i in 0..10_000usize {
        let c = late[i % late.len()];
        let a = t.coins[c as usize].anchor;
        let name = format!("CROWD{i:05}");
        let sig = format!("crowd{i}");
        t.swap(
            c,
            &name,
            &name,
            &sig,
            0,
            a + r.range(40, 3_000),
            true,
            1,
            "syn",
        );
        let id = t.names.id(&name);
        t.combos.push(super::super::tape::ComboUse {
            payer: id,
            combo: crowd.clone(),
            txs: 1,
            sig,
            coin: c,
            ev: "syn".into(),
        });
    }
    let started = std::time::Instant::now();
    let o = validate(&t, &VParams::default(), None);
    eprintln!("validation with the crowd in {:?}", started.elapsed());
    assert_eq!(o.state, "measured", "{}", o.report["reasons"]);
    let s = &o.report["without_filters_sampled"];
    assert_eq!(s["sampled"], true, "{s}");
    assert_eq!(
        (s["combinations"].as_u64(), s["largest"].as_u64()),
        (Some(1), Some(10_000))
    );
    assert!(s["pairs_left_out"].as_u64().unwrap() > 49_000_000);
    let wf = o.report["without_filters"].as_array().unwrap();
    let flagged: u64 = wf
        .iter()
        .filter(|x| x["type"] == "same_settings")
        .map(|x| x["flagged"].as_u64().unwrap())
        .sum();
    assert!((19_000..=19_900 + 5_000).contains(&flagged), "{flagged}");
    assert!(
        o.markdown.contains("Sampled: 1 setting combination"),
        "{}",
        o.markdown
    );
    // With the filters it is software: no link at all.
    assert!(
        o.cells
            .iter()
            .filter(|c| c.kind == "same_settings")
            .all(|c| c.flagged < 5_000)
    );
}

#[test]
fn the_export_is_deterministic_and_carries_no_addresses() {
    let t = planted(7, 320, 500, 0.8, 0.7);
    let a = validate(&t, &VParams::default(), None);
    let b = validate(&t, &VParams::default(), None);
    let (csv, meta, rows) = a.export.clone().expect("an export");
    assert_eq!(Some(csv.clone()), b.export.map(|e| e.0));
    assert_eq!(a.report, b.report);
    assert_eq!(meta["format"], PAIRS_FORMAT);
    assert_eq!(meta["registry_hash"], pairs::registry_hash());
    assert_eq!(meta["rows"], rows);
    assert!(meta["fit_positives"].as_u64().unwrap() >= MIN_TRAIN_POSITIVES as u64);
    let header = csv.lines().next().unwrap();
    assert!(header.starts_with("period,t_us,stratum,label,route,sample,act_min"));
    assert_eq!(header.split(',').count(), 6 + FEATURES.len());
    assert!(!csv.contains("OPX") && !csv.contains("BG0"));
    // Both halves have rows; within a half each pair is one row.
    for half in [false, true] {
        let ps: Vec<Pair> = a
            .rows
            .iter()
            .filter(|r| r.eval == half)
            .map(|r| r.pair)
            .collect();
        let set: HashSet<Pair> = ps.iter().copied().collect();
        assert!(!ps.is_empty() && set.len() == ps.len(), "half {half}");
        assert!(a.rows.iter().any(|r| r.eval == half && r.label));
    }
    let pos = a.rows.iter().filter(|r| r.label).count();
    let neg = a.rows.iter().filter(|r| !r.label).count();
    assert!(neg >= pos * (NEG_PER_POS - 4), "{pos} {neg}");
    assert!(a.rows.iter().any(|r| r.sample == "together"));
}

fn fixture_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../trainer/fixtures/pairs")
}

/// The trainer's pairs fixture (trainer/fixtures/pairs/) is this world's
/// export: `FORENSICS_WRITE_PAIRS_FIXTURE=1` rewrites it (then `make
/// pairs-fixture` in trainer/ gzips and trains it); otherwise its hash and
/// sidecar must match, so the brain and the trainer agree on the format.
#[test]
fn the_trainers_pairs_fixture_is_this_export() {
    let t = planted(7, 320, 500, 0.8, 0.7);
    let o = validate(&t, &VParams::default(), None);
    let (csv, meta, _) = o.export.expect("an export");
    let dir = fixture_dir();
    let hash = blake3::hash(csv.as_bytes()).to_hex().to_string();
    let meta_text = serde_json::to_string_pretty(&meta).unwrap() + "\n";
    if std::env::var_os("FORENSICS_WRITE_PAIRS_FIXTURE").is_some() {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pairs.csv"), &csv).unwrap();
        std::fs::write(dir.join("pairs.meta.json"), &meta_text).unwrap();
        std::fs::write(dir.join("export_blake3.txt"), format!("{hash}\n")).unwrap();
        return;
    }
    // Byte for byte on macOS, where the fixture was written. Elsewhere the
    // logarithms round differently in the last digits: every field must be
    // the same, or the same number to within a billionth.
    let words = "the export changed: regenerate the trainer's pairs fixture (trainer/Makefile, pairs-fixture)";
    if cfg!(target_os = "macos") {
        let pinned = std::fs::read_to_string(dir.join("export_blake3.txt")).unwrap();
        assert_eq!(pinned.trim(), hash, "{words}");
    }
    let mut kept = String::new();
    let gz = std::fs::File::open(dir.join("pairs.csv.gz")).unwrap();
    std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(gz), &mut kept).unwrap();
    assert_eq!(kept.lines().count(), csv.lines().count(), "{words}");
    let same = |a: &str, b: &str| {
        a == b
            || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y))
                if (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1e-3))
    };
    for (a, b) in kept.lines().zip(csv.lines()) {
        assert_eq!(a.split(',').count(), b.split(',').count(), "{words}");
        assert!(
            a.split(',').zip(b.split(',')).all(|(a, b)| same(a, b)),
            "{words}\n{a}\n{b}"
        );
    }
    let committed: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("pairs.meta.json")).unwrap())
            .unwrap();
    assert_eq!(committed, meta);
}

/// The model the trainer made from that fixture loads here (its feature
/// set, registry hash and test vectors) and passes the suite's model bar on
/// the later half of its world.
#[test]
fn the_trainers_pairs_model_passes_on_its_world() {
    if std::env::var_os("FORENSICS_WRITE_PAIRS_FIXTURE").is_some() {
        return;
    }
    let m = PairModel::load(&fixture_dir().join("model")).expect("the fixture model loads");
    let t = planted(7, 320, 500, 0.8, 0.7);
    let o = validate(&t, &VParams::default(), Some(&m));
    eprintln!("{}", o.report["model"]);
    assert_eq!(o.model.as_deref(), Some(m.hash().as_str()));
    assert!(o.model_passed, "{}", o.report["model"]);
    assert!(o.report["model"]["auc"]["low"].as_f64().unwrap() >= MODEL_AUC);
    assert!(
        o.markdown
            .contains("passed: it may order behavioural links")
    );
}

/// F8: the ranking computes a pair's features exactly as the model's
/// evaluation did: over the run tape's latest window of the evaluated
/// length (the later half's), masked, with the run's complete
/// classification. On the whole unmasked run tape (as before) most pairs'
/// features differ.
#[test]
fn the_ranking_uses_the_evaluations_features() {
    use super::super::{job, vjob};
    if std::env::var_os("FORENSICS_WRITE_PAIRS_FIXTURE").is_some() {
        return;
    }
    let m = PairModel::load(&fixture_dir().join("model")).expect("the fixture model loads");
    let t = planted(7, 320, 500, 0.8, 0.7);
    let o = validate(&t, &VParams::default(), Some(&m));
    let on = &o.report["model"]["evaluated_on"];
    assert_eq!(on["feature_set"], pairs::FEATURE_SET);
    let w = on["window_days"].as_f64().unwrap();
    assert!(w > 9.0 && w < 11.0, "{w}");
    // The ranking's window is the later half's coins.
    let split = super::super::tape::split_time(&t.coins).unwrap();
    let later: Vec<u32> = (0..t.coins.len() as u32)
        .filter(|c| t.coins[*c as usize].graduated_at >= split)
        .collect();
    assert_eq!(latest_days(&t, w).unwrap(), later);
    let p = VParams::default().run;
    let a = run::analyse(&t, &p);
    let mut rows = job::records(&t, &a).0;
    let r = vjob::Ranker {
        model: PairModel::load(&fixture_dir().join("model")).unwrap(),
        window_days: w,
    };
    assert!(vjob::rank(&t, &mut rows, &r, &p));
    let sub = masked(&t, &later);
    let conf = run::confounds(&sub, &p);
    let ctx = pairs::Ctx::new(&sub, &conf, p.delta);
    let old = pairs::Ctx::new(&t, &a.confounds, p.delta);
    let (mut n, mut differ) = (0, 0);
    for row in rows.iter().filter(|r| r.channel == "coordination") {
        let (x, y) = (t.names.get(&row.a).unwrap(), t.names.get(&row.b).unwrap());
        let want = (m.score(&ctx.features(x, y)) * 1e6).round() / 1e6;
        assert_eq!(
            row.facts["rank"].as_f64(),
            Some(want),
            "{} {}",
            row.a,
            row.b
        );
        let same = |a: &[f64], b: &[f64]| {
            a.iter()
                .zip(b)
                .all(|(u, v)| u == v || (u.is_nan() && v.is_nan()))
        };
        differ += usize::from(!same(&old.features(x, y), &ctx.features(x, y)));
        n += 1;
    }
    assert!(n > 100, "{n}");
    assert!(
        differ * 2 > n,
        "on the whole run tape most pairs' features differ ({differ} of {n})"
    );
    // A run tape that doesn't reach back the window: no ranking.
    let recent: Vec<u32> = later[later.len() / 2..].to_vec();
    let short = window(&t, &recent);
    let mut rows2 = rows.clone();
    assert!(!vjob::rank(&short, &mut rows2, &r, &p));
}

/// F7: the export's rows (training and evaluation) count the `filtered`
/// feature with the same complete classification the runs and the ranking
/// use, copy-traders included: every row's features are the ranking path's
/// on its half, and rows of copy-traders count them as left out (the
/// classification without the lead–lag test wouldn't).
#[test]
fn the_export_and_the_ranking_share_one_classification() {
    use super::super::confound::Class;
    use super::super::tape::Funding;
    let mut t = planted(7, 320, 500, 0.8, 0.7);
    // A copy-trader: FOLLOW enters two slots after LEADA (or LEADB) in
    // every fifth coin, both halves; it and LEADA share a private funder,
    // so their pair is a paper-trail positive in both halves' rows.
    for c in (0..t.coins.len() as u32).step_by(5) {
        let a = t.coins[c as usize].anchor;
        let o = 300 + 41 * i64::from(c % 13) + 7 * i64::from(c % 5);
        let lead = if c % 2 == 0 { "LEADA" } else { "LEADB" };
        t.swap(
            c,
            lead,
            lead,
            &format!("{lead}-{c}"),
            0,
            a + o,
            true,
            1,
            "syn",
        );
        t.swap(
            c,
            "FOLLOW",
            "FOLLOW",
            &format!("follow-{c}"),
            0,
            a + o + 2,
            true,
            1,
            "syn",
        );
    }
    let fund = t.names.id("FUNDCOPY");
    for (w, dt) in [("FOLLOW", 0), ("LEADA", 900)] {
        let id = t.names.id(w);
        t.funders.insert(
            id,
            Funding {
                funder: fund,
                at: 1_799_500_000 + dt,
                sig: format!("fundcopy-{w}"),
                ev: None,
            },
        );
    }
    t.funded.insert(fund, 2);
    let p = VParams::default().run;
    let o = validate(&t, &VParams::default(), None);
    let split = super::super::tape::split_time(&t.coins).unwrap();
    let f = pairs::position("filtered").unwrap();
    let mut copiers_seen = 0;
    for eval in [false, true] {
        let keep: Vec<u32> = (0..t.coins.len() as u32)
            .filter(|c| (t.coins[*c as usize].graduated_at >= split) == eval)
            .collect();
        let half = masked(&t, &keep);
        let full = run::confounds(&half, &p);
        let partial = confound::classify(&half, &p);
        let ctx = pairs::Ctx::new(&half, &full, p.delta);
        let copier = |w: Id| full.has(w, Class::CopyTrader) && !partial.excluded(w);
        for r in o.rows.iter().filter(|r| r.eval == eval) {
            let want = ctx.features(r.pair.0, r.pair.1);
            let same =
                r.x.iter()
                    .zip(&want)
                    .all(|(u, v)| u == v || (u.is_nan() && v.is_nan()));
            assert!(same, "half {eval}: {:?} against {:?}", r.x, want);
            let n = usize::from(copier(r.pair.0)) + usize::from(copier(r.pair.1));
            if n > 0 {
                copiers_seen += 1;
                assert!(r.x[f] >= n as f64, "{:?}", r.x);
            }
        }
    }
    assert!(copiers_seen >= 2, "the copy-trader's rows, in both halves");
}

/// F9: a pass given the runs' window stores each cell's run-comparable
/// baseline: the share with a paper trail in a run over that window,
/// unmasked, computed as the drift watch computes it on a run.
#[test]
fn a_pass_stores_the_run_comparable_baseline() {
    use super::super::job;
    let t = planted(7, 320, 500, 0.8, 0.7);
    let vp = VParams {
        run_days: Some(14.0),
        ..VParams::default()
    };
    let o = validate(&t, &vp, None);
    let strong = cell(&o, "co_entry", "strong");
    let b = &strong.json["run_baseline"];
    // The same computed directly: a run over the latest 14 days.
    let keep = latest_days(&t, 14.0).unwrap();
    assert!(keep.len() < t.coins.len());
    let w = window(&t, &keep);
    let a = run::analyse(&w, &vp.run);
    let rows = job::records(&w, &a).0;
    let shares = live_shares(rows.iter().map(|r| {
        (
            r.a.as_str(),
            r.b.as_str(),
            r.kind.as_str(),
            r.channel.as_str(),
            r.strength.as_str(),
        )
    }));
    let (n, k) = shares[&("co_entry".to_string(), "strong".to_string())];
    assert!(n >= MIN_FLAGGED, "{n}");
    assert_eq!(b["flagged"], n);
    assert_eq!(b["with_trail"], k);
    assert_eq!(b["share"].as_f64(), Some(round(k as f64 / n as f64, 6)));
    // Unmasked, the run sees the funding trails the masked half hid.
    assert!(window(&t, &keep).funders.len() == t.funders.len());
    // Without the runs' window, no baseline.
    let o = validate(&t, &VParams::default(), None);
    assert!(
        cell(&o, "co_entry", "strong")
            .json
            .get("run_baseline")
            .is_none()
    );
}

/// How long a pass takes at size (`FORENSICS_VSIZE=coins,operators cargo
/// test --release -p mb-service validation_at_size -- --ignored
/// --nocapture`; peak memory with `/usr/bin/time -l` around the test
/// binary). 6,000 coins make about the run's 8 million swaps bound.
#[test]
#[ignore]
fn validation_at_size() {
    let (coins, ops) = std::env::var("FORENSICS_VSIZE")
        .ok()
        .and_then(|v| {
            let (a, b) = v.split_once(',')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        })
        .unwrap_or((2_000, 1_000));
    let t = planted(5, coins, ops, 0.8, 0.7);
    eprintln!("{} coins, {} swaps", t.coins.len(), t.swaps.len());
    let started = std::time::Instant::now();
    let o = validate(&t, &VParams::default(), None);
    eprintln!(
        "{} in {:?}: passed {:?}, export rows {}",
        o.state,
        started.elapsed(),
        o.passed,
        o.rows.len()
    );
    assert_eq!(o.state, "measured");
}
