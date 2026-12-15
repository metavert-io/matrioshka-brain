//! `mb sim batch` and `mb search` end to end, on a synthetic event log
//! with a planted rule (`mb_engine::testkit::planted_market`).

use std::path::Path;
use std::process::Command;

use mb_engine::testkit::{T0, planted_market, planted_policy, write_log};
use serde_json::{Value, json};

fn mb(args: &[&str], data: &Path) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_mb"))
        .args(args)
        .args(["--json", "--data-dir"])
        .arg(data)
        .env_remove("MB_JOURNAL_DIR")
        .env_remove("MB_MODELS_DIR")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "mb {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn data() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    write_log(&d.path().join("events"), &planted_market(3, 75, 2, 9)).unwrap();
    d
}

fn secs(us: i64) -> String {
    (us / 1_000_000).to_string()
}

#[test]
fn batch_results_equal_separate_sim_runs() {
    let d = data();
    let (from, to) = (secs(T0 + 600_000_000), secs(T0 + 75 * 60_000_000));
    let mut files = vec![];
    for (i, (thr, tp)) in [(0.01, 12.0), (0.04, 12.0), (0.04, 3.0), (0.09, 8.0)]
        .iter()
        .enumerate()
    {
        let f = d.path().join(format!("p{i}.json"));
        let p = planted_policy(&format!("p{i}"), *thr, *tp);
        std::fs::write(&f, serde_json::to_string(&p).unwrap()).unwrap();
        files.push(f);
    }
    let mut args = vec![
        "sim",
        "batch",
        "--from",
        &from,
        "--to",
        &to,
        "--threads",
        "3",
    ];
    let names: Vec<String> = files.iter().map(|f| f.display().to_string()).collect();
    for n in &names {
        args.extend(["--policy", n.as_str()]);
    }
    let b = mb(&args, d.path());
    assert_eq!(b["paper"], json!(true));
    let results = b["results"].as_array().unwrap();
    assert_eq!(results.len(), 4);
    assert!(results.iter().any(|r| r["trades"].as_u64().unwrap() > 0));
    for (i, n) in names.iter().enumerate() {
        let one = mb(
            &["sim", "--policy", n, "--from", &from, "--to", &to],
            d.path(),
        );
        let r = &results[i];
        assert_eq!(r["id"], json!(format!("p{i}")));
        for (k, v) in one.as_object().unwrap() {
            if k != "last_decisions" {
                assert_eq!(&r[k], v, "p{i}: {k}");
            }
        }
    }
    // One thread or many: the same output.
    let mut one_thread = args.clone();
    one_thread[7] = "1";
    assert_eq!(mb(&one_thread, d.path()), b);
}

#[test]
fn search_writes_the_same_candidates_for_a_seed() {
    let d = data();
    let mut p = planted_policy("planted-${id}", 0.0, 777.0);
    p.entry = "ret_1m > ${thr}".into();
    let template = serde_json::to_string_pretty(&p)
        .unwrap()
        .replace("777.0", "${tp}");
    let t = d.path().join("planted.template.json");
    std::fs::write(&t, template).unwrap();
    let s = d.path().join("planted.search.toml");
    std::fs::write(
        &s,
        "population = 6\ngenerations = 2\nelite = 2\ncandidates = 2\nfolds = 2\nmin_trades = 1\n\
         [params.thr]\nmin = 0.0\nmax = 0.15\nstep = 0.005\n\
         [params.tp]\nmin = 8.0\nmax = 15.0\nstep = 0.5\n",
    )
    .unwrap();
    let (from, to) = (secs(T0 + 600_000_000), secs(T0 + 75 * 60_000_000));
    let out = d.path().join("out");
    let args = |o: &str| {
        vec![
            "search".to_string(),
            "--template".into(),
            t.display().to_string(),
            "--spec".into(),
            s.display().to_string(),
            "--from".into(),
            from.clone(),
            "--to".into(),
            to.clone(),
            "--seed".into(),
            "5".into(),
            "--out".into(),
            o.into(),
        ]
    };
    let a1: Vec<String> = args(&out.display().to_string());
    let a = mb(&a1.iter().map(|x| x.as_str()).collect::<Vec<_>>(), d.path());
    let out2 = d.path().join("out2");
    let a2: Vec<String> = args(&out2.display().to_string());
    let b = mb(&a2.iter().map(|x| x.as_str()).collect::<Vec<_>>(), d.path());
    assert_eq!(a, b);
    let cands = a["candidates"].as_array().unwrap();
    assert!(!cands.is_empty());
    for c in cands {
        let name = c["name"].as_str().unwrap();
        let file = out.join(format!("{name}.json"));
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, c["policy_text"].as_str().unwrap());
        assert_eq!(
            text,
            std::fs::read_to_string(out2.join(format!("{name}.json"))).unwrap()
        );
    }
    assert!(out.join("search.json").exists());
}

#[test]
fn report_shows_every_figure_and_search_candidates_carry_one() {
    let d = data();
    let f = d.path().join("planted.json");
    std::fs::write(
        &f,
        serde_json::to_string(&planted_policy("planted", 0.035, 8.0)).unwrap(),
    )
    .unwrap();
    let (from, to) = (secs(T0 + 600_000_000), secs(T0 + 75 * 60_000_000));
    let file = f.display().to_string();
    let r = mb(
        &[
            "report",
            "--policy",
            &file,
            "--from",
            &from,
            "--to",
            &to,
            "--variants-tried",
            "48",
        ],
        d.path(),
    );
    assert_eq!(r["mode"], "paper");
    assert_eq!(r["format"], "mb-report/1");
    assert_eq!(r["subject"]["name"], "planted");
    assert_eq!(r["variants"]["tried"], 48);
    assert_eq!(r["variants"]["deflated"]["trials"], 48);
    // The live engine's landing model by default: p90 at 2.5 s.
    assert_eq!(r["decay"]["p90_delay_s"], 2.5);
    let delays: Vec<f64> = r["decay"]["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["x"].as_f64().unwrap())
        .collect();
    assert_eq!(delays, vec![0.4, 1.0, 2.0, 5.0, 10.0]);
    assert_eq!(r["capacity"]["points"].as_array().unwrap().len(), 4);
    assert_eq!(
        r["profit"]["note"],
        "USDC not available: no quotes recorded"
    );
    assert!(
        r["universe"]["caveat"]
            .as_str()
            .unwrap()
            .contains("backtest can't undo")
    );
    assert!(
        r["stressed"]["summary"]["net_pnl"].as_f64() <= r["base"]["summary"]["net_pnl"].as_f64()
    );
    // With the same landing model as `mb sim`, base equals its result.
    let fixed = mb(
        &[
            "report",
            "--policy",
            &file,
            "--from",
            &from,
            "--to",
            &to,
            "--landing",
            "fixed",
        ],
        d.path(),
    );
    let sim = mb(
        &[
            "sim",
            "--policy",
            &file,
            "--from",
            &from,
            "--to",
            &to,
            "--landing",
            "fixed",
        ],
        d.path(),
    );
    assert_eq!(fixed["base"]["summary"]["trades"], sim["trades"]);
    assert_eq!(fixed["base"]["decisions_digest"], sim["decisions_digest"]);

    // mb search: each candidate's report, variants tried = population ×
    // generations.
    let mut p = planted_policy("planted-${id}", 0.0, 777.0);
    p.entry = "ret_1m > ${thr}".into();
    let t = d.path().join("planted.template.json");
    std::fs::write(
        &t,
        serde_json::to_string_pretty(&p)
            .unwrap()
            .replace("777.0", "${tp}"),
    )
    .unwrap();
    let s = d.path().join("planted.search.toml");
    std::fs::write(
        &s,
        "population = 6\ngenerations = 2\nelite = 2\ncandidates = 2\nfolds = 2\nmin_trades = 1\n\
         [params.thr]\nmin = 0.0\nmax = 0.15\nstep = 0.005\n\
         [params.tp]\nmin = 8.0\nmax = 15.0\nstep = 0.5\n",
    )
    .unwrap();
    let (ts, ss) = (t.display().to_string(), s.display().to_string());
    let out = mb(
        &[
            "search",
            "--template",
            &ts,
            "--spec",
            &ss,
            "--from",
            &from,
            "--to",
            &to,
            "--seed",
            "5",
        ],
        d.path(),
    );
    let cands = out["candidates"].as_array().unwrap();
    assert!(!cands.is_empty());
    for c in cands {
        assert_eq!(c["report"]["variants"]["tried"], 12, "{c}");
        assert_eq!(c["report"]["subject"]["name"], c["name"]);
        assert_eq!(
            c["report"]["base"]["summary"]["trades"],
            c["validation"]["trades"]
        );
    }
}

#[test]
fn labels_write_mb_labels_1_for_the_trainer() {
    let d = data();
    let t = d.path().join("template.json");
    std::fs::write(
        &t,
        serde_json::to_string(&planted_policy("tmpl", 0.0, 8.0)).unwrap(),
    )
    .unwrap();
    let (from, to) = (secs(T0 + 600_000_000), secs(T0 + 75 * 60_000_000));
    let stem = d.path().join("labels");
    let r = mb(
        &[
            "labels",
            "--template",
            &t.display().to_string(),
            "--from",
            &from,
            "--to",
            &to,
            "--interval-s",
            "30",
            "--out",
            &stem.display().to_string(),
        ],
        d.path(),
    );
    assert_eq!(r["paper"], json!(true));
    let rows = r["rows"].as_u64().unwrap();
    assert!(rows > 0, "{r}");
    let csv = std::fs::read_to_string(stem.with_extension("csv")).unwrap();
    assert_eq!(
        csv.lines().count() as u64,
        rows + 1,
        "a header and the rows"
    );
    let meta: Value =
        serde_json::from_slice(&std::fs::read(stem.with_extension("meta.json")).unwrap()).unwrap();
    assert_eq!(meta["format"], "mb-labels/1");
    assert_eq!(meta["rows"], json!(rows));
    assert_eq!(meta["accounting_currency"], "SOL");
    assert_eq!(meta["sample_interval_us"], json!(30_000_000));
    // The trainer reads columns by the sidecar's feature list.
    let head: Vec<&str> = csv.lines().next().unwrap().split(',').collect();
    let feats: Vec<&str> = meta["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap())
        .collect();
    assert_eq!(&head[4..4 + feats.len()], feats.as_slice());
}

/// Review F3/F12: `--currency usdc` reaches every replay. The synthetic log
/// has no Jupiter quotes, so USDC-mode entries are refused for want of one
/// (in SOL mode the same policy trades).
#[test]
fn batch_and_search_run_in_the_currency_asked_for() {
    let d = data();
    let f = d.path().join("p.json");
    std::fs::write(
        &f,
        serde_json::to_string(&planted_policy("p", 0.035, 8.0)).unwrap(),
    )
    .unwrap();
    let (from, to) = (secs(T0 + 600_000_000), secs(T0 + 75 * 60_000_000));
    let file = f.display().to_string();
    let run = |cur: &str| {
        mb(
            &[
                "sim",
                "batch",
                "--policy",
                &file,
                "--from",
                &from,
                "--to",
                &to,
                "--currency",
                cur,
            ],
            d.path(),
        )
    };
    let sol = run("sol");
    let usdc = run("usdc");
    assert!(sol["results"][0]["trades"].as_u64().unwrap() > 0);
    assert_eq!(usdc["results"][0]["trades"], json!(0));
    assert!(
        usdc["results"][0]["refusals"]["hop_quote_stale"]
            .as_u64()
            .unwrap()
            > 0,
        "{}",
        usdc["results"][0]
    );
}

/// Review F12: `mb search --currency usdc` trains and validates in USDC
/// (with no quotes in the log nothing can enter, so no candidate is fit).
#[test]
fn search_trains_in_the_currency_asked_for() {
    let d = data();
    let mut p = planted_policy("planted-${id}", 0.0, 777.0);
    p.entry = "ret_1m > ${thr}".into();
    let template = serde_json::to_string_pretty(&p)
        .unwrap()
        .replace("777.0", "${tp}");
    let t = d.path().join("planted.template.json");
    std::fs::write(&t, template).unwrap();
    let s = d.path().join("planted.search.toml");
    std::fs::write(
        &s,
        "population = 4\ngenerations = 1\nelite = 1\ncandidates = 2\nfolds = 2\nmin_trades = 1\n\
         [params.thr]\nmin = 0.0\nmax = 0.1\nstep = 0.01\n\
         [params.tp]\nmin = 8.0\nmax = 12.0\nstep = 1.0\n",
    )
    .unwrap();
    let (from, to) = (secs(T0 + 600_000_000), secs(T0 + 75 * 60_000_000));
    let run = |cur: &str| {
        mb(
            &[
                "search",
                "--template",
                &t.display().to_string(),
                "--spec",
                &s.display().to_string(),
                "--from",
                &from,
                "--to",
                &to,
                "--seed",
                "3",
                "--currency",
                cur,
            ],
            d.path(),
        )
    };
    let sol = run("sol");
    assert!(!sol["candidates"].as_array().unwrap().is_empty());
    let usdc = run("usdc");
    assert_eq!(usdc["currency"], "USDC");
    assert!(
        usdc["candidates"].as_array().unwrap().is_empty(),
        "{}",
        usdc["candidates"]
    );
}
