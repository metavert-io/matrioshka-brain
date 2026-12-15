//! The learning laboratory from the command line: `mb sim batch` (many
//! policy variants in one replay of the event log) and `mb search` (rule
//! search over a template's numbers). Everything here is paper, and runs on
//! the machine that holds the event log.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use clap::Args;
use mb_contracts::exec::{Currency, LandingModel};
use mb_contracts::policy::Policy;
use mb_engine::batch::{BatchSpec, Variant, default_threads, simulate_batch};
use mb_engine::core::CoreConfig;
use mb_engine::report::{HonestReport, ReportSpec, Stress, honest_report};
use mb_engine::search::{SearchRun, SearchSpec, Template, search};
use mb_engine::sim;
use serde_json::{Value, json};

use crate::exec::{parse_policy, policy_from_value, read_policy};
use crate::print;

/// Where and how to replay: shared by `mb sim batch` and `mb search`.
#[derive(Args)]
pub struct Replay {
    /// Start: UNIX seconds or RFC 3339.
    #[arg(long)]
    pub from: String,
    /// End: UNIX seconds or RFC 3339.
    #[arg(long)]
    pub to: String,
    /// The brain's data folder (event log in `events/`).
    #[arg(long, env = "MB_DATA_DIR", default_value = "data")]
    pub data_dir: PathBuf,
    /// A journal to take calibrated fee rates from (default: the data
    /// folder's). Pools it doesn't cover use PumpSwap's flat rates.
    #[arg(long, env = "MB_JOURNAL_DIR")]
    pub journal: Option<PathBuf>,
    #[arg(long, env = "MB_MODELS_DIR")]
    pub models: Option<PathBuf>,
    /// Paper fill delay, ms, with `--landing fixed`.
    #[arg(long, default_value_t = 400)]
    pub fill_latency_ms: i64,
    /// Worker threads (default: one per core). Results never depend on it.
    #[arg(long)]
    pub threads: Option<usize>,
    /// How paper transactions land: `pessimistic` (the default, as the live
    /// engine runs: a delay distribution, failures, own impact,
    /// sandwiches) or `fixed` (every one after --fill-latency-ms, nothing
    /// fails, as before Phase 5).
    #[arg(long, value_parser = ["fixed", "pessimistic"])]
    pub landing: Option<String>,
    /// The accounting currency results are judged in (`sol` or `usdc`;
    /// USDC needs Jupiter quotes in the log).
    #[arg(long, default_value = "sol", value_parser = ["sol", "usdc"])]
    pub currency: String,
}

struct Setup {
    from: i64,
    to: i64,
    events: PathBuf,
    cfg: CoreConfig,
    fees: Vec<mb_contracts::exec::PoolParams>,
    threads: usize,
    currency: Currency,
}

impl Replay {
    fn setup(self) -> anyhow::Result<Setup> {
        self.setup_with("pessimistic")
    }

    /// With the landing model to use when `--landing` isn't given.
    fn setup_with(self, landing: &str) -> anyhow::Result<Setup> {
        let from =
            mb_dataset::parse_time(&self.from).context("--from: UNIX seconds or RFC 3339")?;
        let to = mb_dataset::parse_time(&self.to).context("--to: UNIX seconds or RFC 3339")?;
        let journal = self
            .journal
            .unwrap_or_else(|| self.data_dir.join("journal"));
        Ok(Setup {
            from,
            to,
            events: self.data_dir.join("events"),
            cfg: CoreConfig {
                fill_latency_us: self.fill_latency_ms * 1000,
                models_dir: self.models,
                landing: match self.landing.as_deref().unwrap_or(landing) {
                    "pessimistic" => LandingModel::PESSIMISTIC,
                    _ => LandingModel::fixed(self.fill_latency_ms * 1000),
                },
                ..CoreConfig::default()
            },
            fees: sim::journal_fees(&journal)?,
            threads: self.threads.unwrap_or_else(default_threads).max(1),
            currency: if self.currency == "usdc" {
                Currency::Usdc
            } else {
                Currency::Sol
            },
        })
    }
}

#[derive(Args)]
pub struct BatchArgs {
    /// Policy files (TOML or JSON); each is a variant of its own, named by
    /// its file. Repeat for several.
    #[arg(long = "policy")]
    pub policies: Vec<PathBuf>,
    /// A variants file (JSON): `[{"id": "a", "params": {"x": 1.0},
    /// "policies": ["file.toml", {…policy fields…}]}, …]`. Paths are
    /// relative to the file.
    #[arg(long)]
    pub variants: Option<PathBuf>,
    #[command(flatten)]
    pub replay: Replay,
}

/// Reads a variants file.
pub fn read_variants(path: &Path) -> anyhow::Result<Vec<Variant>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let v: Value = serde_json::from_str(&text).context("a variants file is JSON")?;
    let base = path.parent().unwrap_or(Path::new("."));
    let list = v.as_array().context("a variants file is a list")?;
    list.iter()
        .enumerate()
        .map(|(i, x)| {
            let id = x["id"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| format!("v{i}"));
            let params: BTreeMap<String, f64> = match &x["params"] {
                Value::Null => BTreeMap::new(),
                p => serde_json::from_value(p.clone())
                    .with_context(|| format!("variant {id}: params are names and numbers"))?,
            };
            let policies = x["policies"]
                .as_array()
                .with_context(|| format!("variant {id}: no policies"))?
                .iter()
                .map(|p| match p {
                    Value::String(f) => read_policy(&base.join(f)),
                    o @ Value::Object(_) => policy_from_value(o.clone()),
                    _ => bail!("a policy is a file name or an object"),
                })
                .collect::<anyhow::Result<Vec<Policy>>>()
                .with_context(|| format!("variant {id}"))?;
            if policies.is_empty() {
                bail!("variant {id}: no policies");
            }
            Ok(Variant {
                id,
                params,
                policies,
                conditions: Default::default(),
            })
        })
        .collect()
}

pub fn batch(json: bool, a: BatchArgs) -> anyhow::Result<()> {
    let mut variants = match &a.variants {
        Some(f) => read_variants(f)?,
        None => vec![],
    };
    for f in &a.policies {
        variants.push(Variant {
            id: f
                .file_stem()
                .map_or_else(|| f.display().to_string(), |s| s.to_string_lossy().into()),
            params: BTreeMap::new(),
            policies: vec![read_policy(f)?],
            conditions: Default::default(),
        });
    }
    if variants.is_empty() {
        bail!("give --policy files or a --variants file");
    }
    let s = a.replay.setup()?;
    // Every variant is judged in the accounting currency asked for.
    for v in &mut variants {
        v.conditions.currency = s.currency;
    }
    let usdc = s.currency == Currency::Usdc;
    let rep = simulate_batch(&BatchSpec {
        events: &s.events,
        from: s.from,
        to: s.to,
        variants,
        cfg: s.cfg,
        fees: s.fees,
        default_fees: Some(sim::DEFAULT_FEES),
        tick_us: 100_000,
        threads: s.threads,
        keep_records: false,
    })?;
    let mut v = serde_json::to_value(&rep)?;
    v["paper"] = json!(true);
    print(json, &v, |_| {
        println!(
            "SIMULATED PAPER TRADING: {} variants over the recorded event log ({} events read once)",
            rep.results.len(),
            rep.events_read
        );
        println!(
            "{:<24} {:>7} {:>6} {:>12} {:>6}  digest",
            "variant",
            "trades",
            "won",
            if usdc { "P&L USDC" } else { "P&L SOL" },
            "open"
        );
        for r in &rep.results {
            println!(
                "{:<24} {:>7} {:>6} {:>+12.4} {:>6}  {}",
                r.id,
                r.report.trades,
                r.report.wins,
                if usdc {
                    r.report.pnl_usdc
                } else {
                    r.report.pnl_sol
                },
                r.report.open_at_end,
                &r.report.decisions_digest[..12]
            );
        }
    });
    Ok(())
}

#[derive(Args)]
pub struct SearchArgs {
    /// The policy template (TOML or JSON): `${name}` where a number
    /// varies; the name must contain `${id}`.
    #[arg(long)]
    pub template: PathBuf,
    /// The search spec (TOML or JSON): each name's range and the
    /// search's settings.
    #[arg(long)]
    pub spec: PathBuf,
    /// The same seed gives the same candidates.
    #[arg(long)]
    pub seed: u64,
    /// Also write each candidate policy here, as a file (and the report as
    /// `search.json`).
    #[arg(long)]
    pub out: Option<PathBuf>,
    #[command(flatten)]
    pub replay: Replay,
}

/// Reads a search spec (TOML, or JSON by extension).
pub fn read_spec(path: &Path) -> anyhow::Result<SearchSpec> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let v: Value = if path.extension().is_some_and(|e| e == "json") {
        serde_json::from_str(&text)?
    } else {
        serde_json::to_value(toml::from_str::<toml::Value>(&text).context("not TOML")?)?
    };
    let s: SearchSpec = serde_json::from_value(v)
        .with_context(|| format!("{} is not a search spec", path.display()))?;
    s.validate()?;
    Ok(s)
}

pub fn search_cmd(json: bool, a: SearchArgs) -> anyhow::Result<()> {
    let spec = read_spec(&a.spec)?;
    let text = std::fs::read_to_string(&a.template)
        .with_context(|| format!("reading {}", a.template.display()))?;
    let template = Template::parse(&text)?;
    let is_json = a.template.extension().is_some_and(|e| e == "json");
    let parse = |t: &str| parse_policy(t, is_json);
    let s = a.replay.setup()?;
    let s_currency = s.currency;
    let rep = search(
        &spec,
        &template,
        &SearchRun {
            events: &s.events,
            from: s.from,
            to: s.to,
            seed: a.seed,
            cfg: s.cfg,
            fees: s.fees,
            default_fees: Some(sim::DEFAULT_FEES),
            tick_us: 100_000,
            threads: s.threads,
            currency: s.currency,
            parse: &parse,
            reports: true,
        },
    )?;
    let unit = if s_currency == Currency::Usdc {
        "USDC"
    } else {
        "SOL"
    };
    let mut v = serde_json::to_value(&rep)?;
    v["paper"] = json!(true);
    v["currency"] = json!(unit);
    if let Some(dir) = &a.out {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let ext = if is_json { "json" } else { "toml" };
        for c in &rep.candidates {
            std::fs::write(dir.join(format!("{}.{ext}", c.name)), &c.policy_text)?;
        }
        std::fs::write(dir.join("search.json"), serde_json::to_string_pretty(&v)?)?;
    }
    print(json, &v, |_| {
        println!(
            "RULE SEARCH (paper, simulated): seed {}, {} variants tried ({} invalid), {} folds (the last validates)",
            rep.seed,
            rep.variants_tried,
            rep.invalid,
            rep.folds.len()
        );
        for (i, g) in rep.generations.iter().enumerate() {
            println!(
                "  generation {}: {} new, best fitness {:+.4} at {:?}",
                i + 1,
                g.evaluated,
                g.best_fitness,
                g.best_params
            );
        }
        if rep.candidates.is_empty() {
            println!("no candidate met the minimum trade count");
        }
        for c in &rep.candidates {
            let train: f64 = c.train.iter().map(|f| f.summary.net_pnl).sum();
            let trades: usize = c.train.iter().map(|f| f.summary.trades).sum();
            println!(
                "#{} {}  {:?}\n    train: {} trades, {:+.4} {unit}, fitness {:+.4}   validation: {} trades, {:+.4} {unit}, max drawdown {:.4}",
                c.rank,
                c.name,
                c.params,
                trades,
                train,
                c.fitness,
                c.validation.summary.trades,
                c.validation.summary.net_pnl,
                c.validation.summary.max_drawdown
            );
            if let Some(r) = &c.report {
                print_report_lines(r, "    ");
            }
        }
        if let Some(dir) = &a.out {
            println!("candidates written to {}", dir.display());
        }
    });
    Ok(())
}

#[derive(Args)]
pub struct ReportArgs {
    /// The policy file (TOML or JSON).
    #[arg(long)]
    pub policy: PathBuf,
    /// Variants tried to find it (a rule search's population ×
    /// generations; 1 for a hand-written policy): raises the deflated
    /// Sharpe bar.
    #[arg(long, default_value_t = 1)]
    pub variants_tried: u64,
    /// The tail-loss scenario: the share of trades that lose everything.
    #[arg(long, default_value_t = mb_engine::report::DEFAULT_TAIL_LOSS_RATE)]
    pub tail_loss_rate: f64,
    #[command(flatten)]
    pub replay: Replay,
}

fn money(x: Option<f64>, unit: &str) -> String {
    x.map_or_else(|| "n/a".into(), |v| format!("{v:+.4} {unit}"))
}

/// A report in a few lines (for `mb report` and each `mb search`
/// candidate).
fn print_report_lines(r: &HonestReport, ind: &str) {
    let cur = r.currency;
    let line = |what: &str, f: &mb_engine::report::Run| {
        println!(
            "{ind}{what:<14} {:>5} trades  {:>+10.4} {cur}  edge {:>+9.5}/trade  win {:>3.0}%  max dd {:.4}",
            f.summary.trades,
            f.summary.net_pnl,
            f.summary.mean_pnl,
            f.summary.win_rate * 100.0,
            f.summary.max_drawdown
        );
    };
    line("base", &r.base);
    line("stressed", &r.stressed.run);
    line(
        &format!("stressed@{}s", r.stressed_p90.delay_s.unwrap_or(f64::NAN)),
        &r.stressed_p90.run,
    );
    let decay: Vec<String> = r
        .decay
        .points
        .iter()
        .map(|p| format!("{}s {:+.5}", p.x, p.edge))
        .collect();
    println!(
        "{ind}decay (edge/trade by entry delay): {}",
        decay.join(", ")
    );
    let cap: Vec<String> = r
        .capacity
        .points
        .iter()
        .map(|p| format!("{} SOL {:+.5}", p.x, p.edge))
        .collect();
    println!("{ind}capacity (edge/trade by size): {}", cap.join(", "));
    let m = &r.missed_vs_filled;
    println!(
        "{ind}missed vs filled: {} entries failed ({} valued, {} unmatched); missed mean {:+.5} vs filled {:+.5}{}",
        m.failed_entries,
        m.stats.missed.trades,
        m.unmatched,
        m.stats.missed.mean_pnl,
        m.stats.filled.mean_pnl,
        if m.stats.missed_better {
            " (missed did better: fills adversely selected)"
        } else {
            ""
        }
    );
    println!(
        "{ind}break-even cost per round trip {:+.5} {cur}; {} variants tried: deflated Sharpe {:.3} (bar {:.3}), stressed@p90 {:.3}",
        r.break_even_cost_per_round_trip,
        r.variants.tried,
        r.variants.deflated.dsr,
        r.variants.deflated.bar,
        r.variants.deflated_stressed_p90.dsr
    );
    println!(
        "{ind}tail: {}% of trades a total loss → {:+.5}/trade (stressed@p90 {:+.5}); break-even loss rate {:.2}%",
        r.tail.total_loss_rate * 100.0,
        r.tail.expected_pnl_per_trade,
        r.tail_stressed_p90.expected_pnl_per_trade,
        r.tail.break_even_loss_rate * 100.0
    );
    println!(
        "{ind}profit: {} / {}{}",
        money(r.profit.sol, "SOL"),
        money(r.profit.usdc, "USDC"),
        r.profit
            .note
            .as_deref()
            .map_or_else(String::new, |n| format!("  ({n})"))
    );
    println!(
        "{ind}{} pools, {} tokens. {}",
        r.universe.pools, r.universe.tokens, r.universe.caveat
    );
}

/// `mb report`: the honest report for one policy over a period.
pub fn report_cmd(json: bool, a: ReportArgs) -> anyhow::Result<()> {
    let policy = read_policy(&a.policy)?;
    let s = a.replay.setup_with("pessimistic")?;
    let r = honest_report(
        &ReportSpec {
            events: &s.events,
            from: s.from,
            to: s.to,
            cfg: s.cfg,
            fees: s.fees,
            default_fees: Some(sim::DEFAULT_FEES),
            tick_us: 100_000,
            threads: s.threads,
            currency: s.currency,
            variants_tried: a.variants_tried.max(1),
            tail_loss_rate: a.tail_loss_rate,
            stress: Stress::STANDARD,
        },
        &policy,
    )?;
    let v = serde_json::to_value(&r)?;
    print(json, &v, |_| {
        println!(
            "HONEST REPORT (paper, simulated over the recorded event log): {} in {}",
            r.subject.name, r.currency
        );
        print_report_lines(&r, "  ");
        println!("  stressed means:");
        for d in &r.stressed.scenario.description {
            println!("    - {d}");
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variants_file_names_files_and_inline_policies() {
        let dir = tempfile::tempdir().unwrap();
        let m = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../policies/momentum.toml");
        std::fs::copy(&m, dir.path().join("m.toml")).unwrap();
        let mut inline: Value = serde_json::to_value(read_policy(&m).unwrap()).unwrap();
        inline["name"] = json!("inline");
        inline.as_object_mut().unwrap().remove("valid_from");
        let f = dir.path().join("v.json");
        std::fs::write(
            &f,
            serde_json::to_string(&json!([
                { "id": "file", "params": { "tp": 12.0 }, "policies": ["m.toml"] },
                { "policies": [inline, "m.toml"] }
            ]))
            .unwrap(),
        )
        .unwrap();
        let v = read_variants(&f).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].id.as_str(), v[0].params["tp"]), ("file", 12.0));
        assert_eq!(v[0].policies[0].name, "momentum");
        assert_eq!(v[1].id, "v1");
        assert_eq!(v[1].policies[0].name, "inline");
        assert_eq!(v[1].policies.len(), 2);
        std::fs::write(&f, r#"[{ "id": "x", "policies": [] }]"#).unwrap();
        assert!(read_variants(&f).is_err());
    }

    /// The example template and spec in `policies/search/` read, match
    /// each other, and render to a policy that compiles.
    #[test]
    fn the_example_search_files_agree() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../policies/search");
        let spec = read_spec(&dir.join("momentum.search.toml")).unwrap();
        let text = std::fs::read_to_string(dir.join("momentum.template.toml")).unwrap();
        let t = Template::parse(&text).unwrap();
        t.check(&spec).unwrap();
        let values: BTreeMap<String, String> = spec
            .params
            .iter()
            .map(|(n, r)| (n.clone(), r.format(r.snap((r.min + r.max) / 2.0))))
            .collect();
        let p = parse_policy(&t.render("00000000", &values), false).unwrap();
        assert_eq!(p.name, "momentum-00000000");
        let hash = *blake3::hash(&p.canonical_bytes()).as_bytes();
        mb_engine::core::compile(p, hash, None).unwrap();
    }
}

#[derive(Args)]
pub struct LabelArgs {
    /// The template policy (TOML or JSON): its exits, size, slippage limit
    /// and instruments make the trade that is labelled.
    #[arg(long)]
    pub template: PathBuf,
    /// One row per pool every this many seconds.
    #[arg(long, default_value_t = 10)]
    pub interval_s: i64,
    /// Where to write: `<out>.csv` and `<out>.meta.json` (mb-labels/1).
    #[arg(long)]
    pub out: PathBuf,
    #[command(flatten)]
    pub replay: Replay,
}

/// `mb labels`: the template's trade, entered every `--interval-s` in every
/// pool it trades, through the simulator; one row per outcome, written as
/// mb-labels/1 for the trainer (`make train LABELS=<out>.csv`).
pub fn labels_cmd(json: bool, a: LabelArgs) -> anyhow::Result<()> {
    use mb_engine::labels::{LabelSpec, label, meta, write_csv};
    let template = read_policy(&a.template)?;
    let s = a.replay.setup()?;
    let currency = s.currency;
    let spec = LabelSpec {
        events: &s.events,
        from: s.from,
        to: s.to,
        template,
        cfg: s.cfg,
        currency,
        fees: s.fees,
        default_fees: Some(sim::DEFAULT_FEES),
        interval_us: a.interval_s.max(1) * 1_000_000,
        tick_us: 100_000,
    };
    let labels = label(&spec)?;
    let csv = a.out.with_extension("csv");
    let side = a.out.with_extension("meta.json");
    let mut w = std::io::BufWriter::new(
        std::fs::File::create(&csv).with_context(|| format!("creating {}", csv.display()))?,
    );
    write_csv(&labels, &mut w)?;
    std::io::Write::flush(&mut w)?;
    let m = meta(&labels, &spec);
    std::fs::write(&side, serde_json::to_vec_pretty(&m)?)
        .with_context(|| format!("writing {}", side.display()))?;
    let positive = labels.rows.iter().filter(|r| r.label == 1).count();
    let v = json!({
        "rows": labels.rows.len(),
        "positive": positive,
        "entries_failed": labels.entries_failed,
        "open_at_end": labels.open_at_end,
        "other_exits": labels.other_exits,
        "csv": csv,
        "meta": side,
        "paper": true,
    });
    print(json, &v, |_| {
        println!(
            "{} rows ({} net positive after every cost) -> {} and {} (backtest)",
            labels.rows.len(),
            positive,
            csv.display(),
            side.display()
        );
        if labels.entries_failed > 0 || labels.open_at_end > 0 {
            println!(
                "no rows for {} entries that failed to fill and {} trades still open at the end",
                labels.entries_failed, labels.open_at_end
            );
        }
    });
    Ok(())
}
