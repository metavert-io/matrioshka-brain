//! Paper trading from the command line: policies, the kill switch, the
//! Execution summary and the simulator. Everything here is paper.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use clap::{Args, Subcommand};
use mb_contracts::policy::Policy;
use mb_engine::core::CoreConfig;
use mb_engine::sim;
use serde_json::{Value, json};

use crate::{Api, print};

const DAY_US: i64 = 86_400_000_000;

#[derive(Subcommand)]
pub enum PolicyCmd {
    /// Check a policy file (TOML or JSON) and load it into the engine
    /// (owner). A new version of a policy replaces the old one.
    Load {
        file: PathBuf,
        /// Model artifacts, for checking a policy that names a model.
        #[arg(long, env = "MB_MODELS_DIR")]
        models: Option<PathBuf>,
    },
    /// Check a policy file without loading it.
    Check {
        file: PathBuf,
        #[arg(long, env = "MB_MODELS_DIR")]
        models: Option<PathBuf>,
    },
    /// Every policy, with the engine's view of it.
    List,
    /// One policy in full.
    Show { name: String },
    /// Stop new entries (owner). Open positions still exit by their rules.
    Suspend {
        name: String,
        #[arg(long)]
        reason: Option<String>,
    },
    /// Resume a suspended policy (owner).
    Resume { name: String },
    /// Remove a policy (owner). Its open positions are closed.
    Remove { name: String },
    /// Propose a paper policy from a template for one pool (an agent key
    /// with the propose scope, or the owner). The brain adds an expiry and
    /// invalidations, checks the mandate, replays it and loads it if it
    /// passes.
    Propose {
        #[arg(long, default_value = "momentum")]
        template: String,
        #[arg(long)]
        pool: String,
        /// Changes to the template as JSON, e.g. '{"exit": {"stop_loss_pct": 8}}'.
        #[arg(long)]
        overrides: Option<String>,
        #[arg(long)]
        expiry_h: Option<f64>,
        /// The grounded memo behind it.
        #[arg(long)]
        memo: Option<i64>,
        /// The agenda item it completes.
        #[arg(long)]
        agenda: Option<i64>,
        /// Check and replay only.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum OnOff {
    On,
    Off,
}

#[derive(Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct SimArgs {
    #[command(subcommand)]
    pub cmd: Option<SimCmd>,
    #[command(flatten)]
    pub run: SimRun,
}

#[derive(Args)]
pub struct SimRun {
    /// Policy files (TOML or JSON); repeat for several.
    #[arg(long = "policy")]
    pub policies: Vec<PathBuf>,
    /// Start: UNIX seconds or RFC 3339.
    #[arg(long)]
    pub from: Option<String>,
    /// End: UNIX seconds or RFC 3339.
    #[arg(long)]
    pub to: Option<String>,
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
    /// How paper transactions land: "pessimistic" (a delay distribution,
    /// failures, sandwiches, our own impact: what the engine runs) or
    /// "fixed" (`--fill-latency-ms` and nothing else, as before Phase 5).
    #[arg(long, default_value = "pessimistic")]
    pub landing: String,
    /// Print this many of the last decisions.
    #[arg(long, default_value_t = 20)]
    pub show: usize,
}

#[derive(Subcommand)]
pub enum SimCmd {
    /// Replay the live paper sessions in a journal through the simulator and
    /// check it makes the same decisions.
    Verify {
        #[arg(long, env = "MB_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        #[arg(long, env = "MB_JOURNAL_DIR")]
        journal: Option<PathBuf>,
        #[arg(long, env = "MB_MODELS_DIR")]
        models: Option<PathBuf>,
    },
    /// Run many policy variants over one replay of the event log, in
    /// parallel (`--policy` files, or a `--variants` file); per-variant
    /// results as `mb sim` reports them.
    Batch(crate::lab::BatchArgs),
}

fn now_us() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_micros() as i64)
}

fn time(v: &Value) -> anyhow::Result<Option<i64>> {
    Ok(match v {
        Value::Null => None,
        Value::Number(n) => Some(n.as_i64().context("a time must be an integer (µs)")?),
        Value::String(s) => Some(
            mb_dataset::parse_time(s)
                .with_context(|| format!("not a time: {s} (UNIX seconds or RFC 3339)"))?,
        ),
        _ => bail!("a time must be a string or µs"),
    })
}

/// Reads a policy file. Hand-written files may leave out `contract`
/// (1), `mode` (paper), `description`, `model` and `rules`, and give
/// `valid_from` / `expires_at` as RFC 3339 (default: now, and 7 days on).
pub fn read_policy(path: &Path) -> anyhow::Result<Policy> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let json = path.extension().is_some_and(|e| e == "json");
    parse_policy(&text, json).with_context(|| format!("{} is not a policy", path.display()))
}

/// A policy from the text of a policy file (JSON or TOML), with the same
/// defaults as [`read_policy`].
pub fn parse_policy(text: &str, json: bool) -> anyhow::Result<Policy> {
    let v: Value = if json {
        serde_json::from_str(text)?
    } else {
        let t: toml::Value = toml::from_str(text).context("not TOML")?;
        serde_json::to_value(t)?
    };
    policy_from_value(v)
}

/// A policy from its fields, with the same defaults as [`read_policy`].
pub fn policy_from_value(mut v: Value) -> anyhow::Result<Policy> {
    let o = v.as_object_mut().context("a policy is a table of fields")?;
    o.entry("contract")
        .or_insert(json!(mb_contracts::policy::POLICY_CONTRACT));
    o.entry("mode").or_insert(json!("paper"));
    o.entry("description").or_insert(json!(""));
    o.entry("model").or_insert(Value::Null);
    if let Some(i) = o.get_mut("invalidations").and_then(|i| i.as_object_mut()) {
        i.entry("rules").or_insert(json!([]));
    }
    if let Some(x) = o.get_mut("exit").and_then(|i| i.as_object_mut()) {
        x.entry("rule").or_insert(json!(""));
    }
    let now = now_us();
    let from = time(o.get("valid_from").unwrap_or(&Value::Null))?.unwrap_or(now);
    let to = time(o.get("expires_at").unwrap_or(&Value::Null))?.unwrap_or(now + 7 * DAY_US);
    o.insert("valid_from".into(), json!(from));
    o.insert("expires_at".into(), json!(to));
    Ok(serde_json::from_value(v)?)
}

fn check(p: &Policy, models: Option<&Path>) -> anyhow::Result<String> {
    let hash = *blake3::hash(&p.canonical_bytes()).as_bytes();
    mb_engine::core::compile(p.clone(), hash, models).map_err(|e| anyhow::anyhow!(e))?;
    mb_engine::core::cost_guard(p, &mb_contracts::exec::CostModel::PESSIMISTIC)
        .map_err(|e| anyhow::anyhow!(e))?;
    Ok(mb_contracts::hex32::encode(&hash))
}

pub async fn policy(api: &Api, json: bool, cmd: PolicyCmd) -> anyhow::Result<()> {
    match cmd {
        PolicyCmd::Check { file, models } => {
            let p = read_policy(&file)?;
            let hash = check(&p, models.as_deref())?;
            let v = json!({"name": p.name, "version": p.version, "hash": hash, "ok": true});
            print(json, &v, |_| {
                println!("{} v{} is valid (hash {})", p.name, p.version, &hash[..12])
            });
        }
        PolicyCmd::Load { file, models } => {
            let p = read_policy(&file)?;
            check(&p, models.as_deref())?;
            let v = api.post("/policies", serde_json::to_value(&p)?).await?;
            print(json, &v, |v| {
                println!(
                    "loaded {} v{} (paper), hash {}{}",
                    v["name"].as_str().unwrap_or("?"),
                    v["version"],
                    &v["hash"].as_str().unwrap_or("")
                        [..12.min(v["hash"].as_str().map_or(0, |s| s.len()))],
                    if v["sent_to_engine"].as_bool() == Some(true) {
                        ""
                    } else {
                        "; the engine is not connected, it gets it when it connects"
                    }
                )
            });
        }
        PolicyCmd::List => {
            let v = api.get("/policies").await?;
            print(json, &v, |v| {
                let list = v["policies"].as_array().cloned().unwrap_or_default();
                if list.is_empty() {
                    println!("no policies");
                }
                for p in list {
                    let e = &p["engine"];
                    println!(
                        "{:<20} v{:<3} {:<10} {:<10} positions {:<3} today {:+.4} SOL (paper)  {}",
                        p["name"].as_str().unwrap_or("?"),
                        p["version"],
                        p["owner_state"].as_str().unwrap_or("?"),
                        e["state"].as_str().unwrap_or("not in engine"),
                        e["open_positions"].as_u64().unwrap_or(0),
                        e["realized_pnl_today_sol"].as_f64().unwrap_or(0.0),
                        e["reason"].as_str().unwrap_or("")
                    );
                }
            });
        }
        PolicyCmd::Show { name } => {
            let v = api.get("/policies").await?;
            let p = v["policies"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|p| p["name"] == name)
                .cloned()
                .with_context(|| format!("no policy named {name}"))?;
            print(json, &p, |p| {
                println!("{}", serde_json::to_string_pretty(p).unwrap_or_default())
            });
        }
        PolicyCmd::Suspend { name, reason } => {
            let body = json!({ "reason": reason });
            let v = api.post(&format!("/policies/{name}/suspend"), body).await?;
            print(json, &v, |_| println!("{name} suspended"));
        }
        PolicyCmd::Resume { name } => {
            let v = api
                .post(&format!("/policies/{name}/resume"), json!({}))
                .await?;
            print(json, &v, |_| println!("{name} resumed"));
        }
        PolicyCmd::Remove { name } => {
            let v = api
                .post(&format!("/policies/{name}/remove"), json!({}))
                .await?;
            print(json, &v, |_| println!("{name} removed"));
        }
        PolicyCmd::Propose {
            template,
            pool,
            overrides,
            expiry_h,
            memo,
            agenda,
            dry_run,
        } => {
            crate::mind::propose(
                api, json, template, pool, overrides, expiry_h, memo, agenda, dry_run,
            )
            .await?
        }
    }
    Ok(())
}

pub async fn kill(api: &Api, json: bool, state: OnOff, flatten: bool) -> anyhow::Result<()> {
    let engaged = matches!(state, OnOff::On);
    let v = api
        .post("/kill", json!({ "engaged": engaged, "flatten": flatten }))
        .await?;
    if crate::approvals::awaiting(json, &v) {
        return Ok(());
    }
    print(json, &v, |v| {
        println!(
            "kill switch {}{}{}",
            if engaged { "ON: no new entries" } else { "off" },
            if flatten {
                ", flattening open paper positions"
            } else {
                ""
            },
            if v["sent_to_engine"].as_bool() == Some(true) {
                ""
            } else {
                " (the engine is not connected)"
            }
        )
    });
    Ok(())
}

pub async fn execution(api: &Api, json: bool) -> anyhow::Result<()> {
    let v = api.get("/execution").await?;
    print(json, &v, |v| {
        println!("PAPER TRADING");
        let e = &v["engine"];
        if e.is_null() {
            println!("engine: no telemetry yet");
        } else {
            let p = |x: &Value, unit: &str| {
                format!(
                    "p50 {} p99 {} p99.9 {} {unit}",
                    x["p50"], x["p99"], x["p999"]
                )
            };
            println!("decision (ns)        {}", p(&e["decide_ns"], ""));
            println!(
                "receipt → decision   {}",
                p(&e["receipt_to_decision_us"], "µs")
            );
            println!(
                "chain → receipt      {}",
                p(&e["chain_to_receipt_us"], "µs")
            );
            let f = &e["feed"];
            println!(
                "feed {} {}  ·  policies active {}  ·  open {}  ·  kill {}",
                f["state"].as_str().unwrap_or("?"),
                f["detail"].as_str().unwrap_or(""),
                e["policies_active"],
                e["open_positions"],
                if e["kill_engaged"].as_bool() == Some(true) {
                    "ON"
                } else {
                    "off"
                }
            );
        }
        let pnl = &v["pnl"];
        println!(
            "P&L (paper): today {:+.4} SOL over {} trades ({} won); all time {:+.4} SOL over {}",
            pnl["today_sol"].as_f64().unwrap_or(0.0),
            pnl["trades_today"],
            pnl["wins_today"],
            pnl["all_sol"].as_f64().unwrap_or(0.0),
            pnl["trades_all"]
        );
        let r = v["refusals_24h"].as_array().cloned().unwrap_or_default();
        if !r.is_empty() {
            let parts: Vec<String> = r
                .iter()
                .map(|x| format!("{} {}", x["check"].as_str().unwrap_or("?"), x["count"]))
                .collect();
            println!("refusals (24 h): {}", parts.join(", "));
        }
        println!(
            "open positions: {}",
            v["positions"].as_array().map_or(0, |a| a.len())
        );
    });
    Ok(())
}

fn journal_dir(data_dir: &Path, journal: Option<PathBuf>) -> PathBuf {
    journal.unwrap_or_else(|| data_dir.join("journal"))
}

/// The landing model a replay runs with: `pessimistic` or `fixed`.
pub fn landing(
    name: &str,
    fill_latency_ms: i64,
) -> anyhow::Result<mb_contracts::exec::LandingModel> {
    use mb_contracts::exec::LandingModel;
    match name {
        "pessimistic" => Ok(LandingModel::PESSIMISTIC),
        "fixed" => Ok(LandingModel::fixed(fill_latency_ms * 1000)),
        _ => anyhow::bail!("--landing: \"pessimistic\" or \"fixed\""),
    }
}

pub fn sim(json: bool, a: SimArgs) -> anyhow::Result<()> {
    match a.cmd {
        Some(SimCmd::Batch(b)) => crate::lab::batch(json, b)?,
        Some(SimCmd::Verify {
            data_dir,
            journal,
            models,
        }) => {
            let j = journal_dir(&data_dir, journal);
            let rep = sim::verify(&j, &data_dir.join("events"), models)?;
            let v = serde_json::to_value(&rep)?;
            print(json, &v, |_| {
                if rep.sessions.is_empty() {
                    println!("no engine sessions in {}", j.display());
                }
                for s in &rep.sessions {
                    println!(
                        "session from journal seq {}: {} inputs, {} live decisions, {} simulated: {}",
                        s.start_seq,
                        s.inputs,
                        s.live_decisions,
                        s.sim_decisions,
                        if s.matches {
                            "SAME DECISIONS"
                        } else {
                            "DIFFERENT"
                        }
                    );
                    if s.missing_events > 0 {
                        println!("  {} inputs not found in the event log", s.missing_events);
                    }
                    if let Some((l, r)) = &s.first_difference {
                        println!("  first difference:\n    live: {l}\n    sim:  {r}");
                    }
                }
                let f = &rep.features;
                if f.decisions > 0 {
                    println!(
                        "features at {} entry decisions: {} of {} values agree with the brain's{}",
                        f.decisions,
                        f.agree,
                        f.values,
                        if f.brain_missing > 0 {
                            format!("; the brain had no vector for {}", f.brain_missing)
                        } else {
                            String::new()
                        }
                    );
                    for d in &f.disagreements {
                        println!("  {d}");
                    }
                }
            });
            if !rep.ok {
                std::process::exit(2);
            }
        }
        None => {
            let r = a.run;
            if r.policies.is_empty() {
                bail!("give at least one --policy file");
            }
            let from = r.from.as_deref().context("--from is required")?;
            let to = r.to.as_deref().context("--to is required")?;
            let from = mb_dataset::parse_time(from).context("--from: UNIX seconds or RFC 3339")?;
            let to = mb_dataset::parse_time(to).context("--to: UNIX seconds or RFC 3339")?;
            let policies = r
                .policies
                .iter()
                .map(|p| read_policy(p))
                .collect::<anyhow::Result<Vec<_>>>()?;
            let fees = sim::journal_fees(&journal_dir(&r.data_dir, r.journal))?;
            let spec = sim::SimSpec {
                events: &r.data_dir.join("events"),
                from,
                to,
                policies,
                cfg: CoreConfig {
                    fill_latency_us: r.fill_latency_ms * 1000,
                    models_dir: r.models,
                    landing: landing(&r.landing, r.fill_latency_ms)?,
                    ..CoreConfig::default()
                },
                fees,
                default_fees: Some(sim::DEFAULT_FEES),
                tick_us: 100_000,
            };
            let rep = sim::simulate(&spec)?;
            let mut v = serde_json::to_value(&rep)?;
            let shown: Vec<Value> = rep
                .records
                .iter()
                .filter(|x| {
                    matches!(
                        x,
                        mb_contracts::exec::Record::Intent(_)
                            | mb_contracts::exec::Record::Fill(_)
                            | mb_contracts::exec::Record::Outcome(_)
                    )
                })
                .rev()
                .take(r.show)
                .map(|x| json!({ "kind": x.kind(), "record": x }))
                .collect();
            v["last_decisions"] = Value::Array(shown.into_iter().rev().collect());
            print(json, &v, |_| {
                println!("SIMULATED PAPER TRADING over the recorded event log");
                println!(
                    "{} events in range ({} read), {} ticks",
                    rep.events_in_range, rep.events_read, rep.ticks
                );
                println!(
                    "entries {}  exits {}  fills ok {} failed {}  mean slippage {:.1} bps",
                    rep.entries, rep.exits, rep.fills_ok, rep.fills_failed, rep.mean_slippage_bps
                );
                println!(
                    "trades {}  won {}  P&L {:+.4} SOL (paper)  open at end {}",
                    rep.trades, rep.wins, rep.pnl_sol, rep.open_at_end
                );
                if !rep.exits_by_reason.is_empty() {
                    println!("exits: {:?}", rep.exits_by_reason);
                }
                if !rep.refusals.is_empty() {
                    println!("refusals: {:?}", rep.refusals);
                }
                println!(
                    "fees: {} pools at their calibrated rates from when calibrated, {} at PumpSwap's flat rates until then",
                    rep.pools_with_calibrated_fees, rep.pools_with_default_fees
                );
                println!("decisions digest {}", rep.decisions_digest);
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hand_written_toml_policy_reads_with_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("m.toml");
        std::fs::write(
            &f,
            r#"
name = "momentum"
version = 1
instruments = { tier = "hot" }
entry = "ret_5m > 0.02 and vault_buy_share_5m > 0.6"
latency_budget_ms = 1500
valid_from = "2026-12-03T00:00:00Z"

[exit]
take_profit_pct = 12.0
stop_loss_pct = 6.0
max_hold_s = 1200

[size]
quote_per_trade = 0.5

[limits]
max_positions = 3
max_notional_quote = 1.5
max_entries_per_hour = 6
max_slippage_bps = 300
min_liquidity_quote = 30.0
daily_loss_quote = 1.0

[invalidations]
max_ref_gap_pct = 5.0
reserve_drop_pct = 30.0
reserve_drop_window_s = 60
"#,
        )
        .unwrap();
        let p = read_policy(&f).unwrap();
        assert_eq!(p.name, "momentum");
        assert_eq!(p.valid_from, 1_796_256_000_000_000);
        assert!(p.expires_at > p.valid_from);
        assert!(p.exit.rule.is_empty() && p.invalidations.rules.is_empty());
        p.validate().unwrap();
    }

    #[test]
    fn the_cost_guard_refuses_momentum_where_costs_eat_its_take_profit() {
        use mb_contracts::exec::CostModel;
        use mb_engine::core::{COST_GUARD_X, cost_guard, round_trip_cost_pct};
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../policies/momentum.toml");
        let p = read_policy(&path).unwrap();
        let costs = CostModel::PESSIMISTIC;
        // At its real size the round trip is mostly pool fees, well under a
        // third of its take-profit.
        let rt = round_trip_cost_pct(&p, &costs);
        assert!(rt < p.exit.take_profit_pct / COST_GUARD_X, "{rt}");
        assert!(check(&p, None).is_ok());
        // At 0.005 SOL a trade the network fees alone are ~3% of it.
        let mut tiny = p.clone();
        tiny.size.quote_per_trade = 0.005;
        tiny.limits.max_notional_quote = 1.0;
        let e = check(&tiny, None).unwrap_err().to_string();
        assert!(e.contains("round-trip cost"), "{e}");
        // With no network costs, size doesn't matter.
        assert!(cost_guard(&tiny, &CostModel::NONE).is_ok());
    }
}
