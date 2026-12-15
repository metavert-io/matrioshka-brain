//! `mb calibrate` (Phase 6, 6.10): the calibration trades (real money, owner,
//! behind gates), their ledger (each live trade beside its paper twin) and
//! the landing and cost models the ledger supports.

use clap::Subcommand;
use serde_json::{Value, json};

use crate::{Api, print};

#[derive(Subcommand, Debug)]
pub enum CalibrateCmd {
    /// Shows the gates and the two policies (a live one and its paper twin);
    /// with `--confirm`, and every gate passing, loads them (REAL MONEY).
    Live {
        /// Instrument ids of the pools to trade, comma-separated.
        #[arg(long, value_delimiter = ',', required = true)]
        pools: Vec<u32>,
        #[arg(long, default_value_t = 40)]
        trades: u32,
        /// SOL per trade (at most 0.1).
        #[arg(long, default_value_t = 0.02)]
        size: f64,
        /// Hours to spread the trades over.
        #[arg(long, default_value_t = 24.0)]
        hours: f64,
        #[arg(long)]
        confirm: bool,
    },
    /// The ledger: every live trade beside its paper twin, and the fit.
    Ledger {
        /// The window, hours (default two weeks).
        #[arg(long)]
        hours: Option<i64>,
    },
    /// The fitted models as the engine's environment lines.
    Fit {
        #[arg(long)]
        hours: Option<i64>,
    },
    /// The devnet run (owner): after the mandate is created and funded on
    /// devnet, a real round trip through the Swig role, signed by the
    /// signer, an expired transaction reported not landed, and the wallet
    /// reconciled; on success it records the devnet gate. `--last` shows
    /// the last run without running one.
    Devnet {
        #[arg(long)]
        last: bool,
    },
}

pub fn body(pools: &[u32], trades: u32, size: f64, hours: f64, confirm: bool) -> Value {
    json!({"pools": pools, "trades": trades, "size_sol": size, "hours": hours, "confirm": confirm})
}

pub async fn calibrate(api: &Api, json: bool, cmd: CalibrateCmd) -> anyhow::Result<()> {
    match cmd {
        CalibrateCmd::Live {
            pools,
            trades,
            size,
            hours,
            confirm,
        } => {
            let v = api
                .post("/calibrate", body(&pools, trades, size, hours, confirm))
                .await?;
            if !crate::approvals::awaiting(json, &v) {
                print(json, &v, print_live);
            }
        }
        CalibrateCmd::Ledger { hours } => {
            let v = api.get(&ledger_path(hours)).await?;
            print(json, &v, print_ledger);
        }
        CalibrateCmd::Fit { hours } => {
            let v = api.get(&ledger_path(hours)).await?;
            print(json, &v["fit"], print_fit);
        }
        CalibrateCmd::Devnet { last } => {
            let v = if last {
                api.get("/devnet/run").await?
            } else {
                api.post("/devnet/run", json!({})).await?
            };
            print(json, &v, print_devnet);
        }
    }
    Ok(())
}

fn ledger_path(hours: Option<i64>) -> String {
    match hours {
        Some(h) => format!("/calibration?hours={h}"),
        None => "/calibration".into(),
    }
}

pub fn print_live(v: &Value) {
    println!("CALIBRATION TRADES (LIVE: REAL MONEY)");
    for g in v["gates"].as_array().cloned().unwrap_or_default() {
        println!(
            "  {:<4} {:<7} {}",
            if g["pass"] == Value::Bool(true) {
                "ok"
            } else {
                "NO"
            },
            g["gate"].as_str().unwrap_or("?"),
            g["detail"].as_str().unwrap_or("")
        );
    }
    let add = v["token_limits_to_add"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if !add.is_empty() {
        println!("  add to the mandate's per-token list (Live view, change limits):");
        for t in add {
            println!(
                "    {} {}",
                t["symbol"].as_str().unwrap_or("?"),
                t["mint"].as_str().unwrap_or("?")
            );
        }
    }
    for p in v["policies"].as_array().cloned().unwrap_or_default() {
        println!(
            "  {} ({}): {} SOL a trade, up to {} an hour, until {}",
            p["name"].as_str().unwrap_or("?"),
            p["mode"].as_str().unwrap_or("?"),
            p["size"]["quote_per_trade"],
            p["limits"]["max_entries_per_hour"],
            p["expires_at"]
        );
    }
    if v["loaded"] == Value::Bool(true) {
        println!("  loaded: the paper twin, then the live policy");
    } else {
        println!(
            "  not loaded: {}",
            v["why_not"].as_str().unwrap_or("see the gates")
        );
    }
}

pub fn print_devnet(v: &Value) {
    if v["ran"] == Value::Bool(false) {
        println!("DEVNET RUN: none yet (mb calibrate devnet)");
        return;
    }
    println!(
        "DEVNET RUN: {}",
        if v["pass"] == Value::Bool(true) {
            "PASSED"
        } else {
            "NOT PASSED"
        }
    );
    for s in v["steps"].as_array().cloned().unwrap_or_default() {
        println!(
            "  {:<4} {:<15} {}",
            if s["pass"] == Value::Bool(true) {
                "ok"
            } else {
                "NO"
            },
            s["step"].as_str().unwrap_or("?"),
            s["detail"].as_str().unwrap_or("")
        );
    }
    if let Some(sig) = v["signature"].as_str() {
        println!("  round trip: {sig}");
    }
    if let Some(k) = v["recorded"].as_str() {
        println!("  recorded as {k}: the calibration trades' devnet gate passes");
    }
}

fn lamports(x: &Value) -> String {
    x.as_i64()
        .map(|l| format!("{:+.6}", l as f64 / 1e9))
        .unwrap_or_else(|| "-".into())
}

fn ms(x: &Value) -> String {
    x.as_i64()
        .map(|u| format!("{} ms", u / 1000))
        .unwrap_or_else(|| "-".into())
}

pub fn print_ledger(v: &Value) {
    println!(
        "CALIBRATION LEDGER (LIVE: REAL MONEY), {} trades, each beside its paper twin",
        v["trades"]
    );
    for p in v["pairs"].as_array().cloned().unwrap_or_default() {
        let (l, pp) = (&p["live"], &p["paper"]);
        println!(
            "  {} pool {:>5}  live {:<11} land {:>8} slip {:>7} pnl {:>10} SOL | paper land {:>8} pnl {:>10} | shortfall {:>10}",
            p["decided_at"],
            p["pool"],
            match (l["entry_ok"].as_bool(), l["failure"].as_str()) {
                (Some(true), _) => "filled",
                (Some(false), Some(f)) => f,
                (Some(false), None) => "failed",
                (None, _) => "pending",
            },
            ms(&l["landing_us"]),
            l["slippage_bps"]
                .as_f64()
                .map(|b| format!("{b:.0} bps"))
                .unwrap_or_else(|| "-".into()),
            lamports(&l["pnl_lamports"]),
            ms(&pp["landing_us"]),
            lamports(&pp["pnl_lamports"]),
            lamports(&p["shortfall_lamports"]),
        );
    }
    print_fit(&v["fit"]);
}

pub fn print_fit(f: &Value) {
    let n = &f["note"];
    println!(
        "  fit: {} live entries filled of {} sent, {} never landed ({} never sent); delays {}, fail rate {}",
        n["live_entries_filled"],
        n["live_entries_attempted"],
        n["not_landed"],
        n["not_sent"],
        if n["delay_quantiles_from_data"] == Value::Bool(true) {
            "measured"
        } else {
            "still pessimistic (fewer than 10)"
        },
        if n["fail_rate_from_data"] == Value::Bool(true) {
            "measured"
        } else {
            "still pessimistic (fewer than 10)"
        },
    );
    println!("  for the engine:");
    println!("    MB_LANDING_JSON='{}'", f["landing"]);
    println!("    MB_COSTS_JSON='{}'", f["costs"]);
}
