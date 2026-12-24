//! `mb ask insights [--days N]` (owner): what holders asked Ask the Brain
//! and what the brain lacked, grouped by the brain in code (lookups used,
//! their outcomes, fixed topic word lists), never by a model. Questions
//! shown are cleaned and shortened by the brain; no wallet appears.

use clap::Subcommand;
use serde_json::Value;

use crate::{Api, print};

#[derive(Subcommand, Debug, PartialEq)]
pub enum AskCmd {
    /// What holders asked over the last days, and what the brain lacked.
    Insights {
        /// Days back (1 to 90).
        #[arg(long, default_value_t = 7)]
        days: i64,
    },
    /// The answers holders shared: `list`, `rm <id>`.
    Shares {
        #[command(subcommand)]
        cmd: crate::share::SharesCmd,
    },
}

pub async fn ask(api: &Api, json: bool, cmd: AskCmd) -> anyhow::Result<()> {
    match cmd {
        AskCmd::Insights { days } => {
            let v = api
                .get(&format!(
                    "/community/ask/insights?days={}",
                    days.clamp(1, 90)
                ))
                .await?;
            print(json, &v, print_insights);
        }
        AskCmd::Shares { cmd } => crate::share::shares(api, json, cmd).await?,
    }
    Ok(())
}

/// Text for a terminal: no control characters (no escape sequences), and
/// never a spreadsheet formula.
fn plain(v: &Value) -> String {
    let s: String = match v {
        Value::String(s) => s.clone(),
        Value::Null => "-".into(),
        v => v.to_string(),
    }
    .chars()
    .filter(|c| !c.is_control())
    .collect();
    if s.starts_with(['=', '+', '-', '@']) && s != "-" {
        format!("'{s}")
    } else {
        s
    }
}

pub fn print_insights(v: &Value) {
    println!(
        "ASK THE BRAIN, last {} days: {} asks from {} wallets; {} answered, {} held back, {} failed; ${:.2} spent",
        v["days"],
        v["asks"],
        v["wallets"],
        v["answered"],
        v["held"],
        v["failed"],
        v["cost_usd"].as_f64().unwrap_or(0.0)
    );
    println!("\nLOOKUPS");
    println!(
        "{:<18} {:>6} {:>6} {:>6} {:>10} {:>8} {:>6}",
        "lookup", "n", "found", "empty", "too_little", "refused", "error"
    );
    for l in v["by_lookup"].as_array().into_iter().flatten() {
        let o = &l["outcomes"];
        println!(
            "{:<18} {:>6} {:>6} {:>6} {:>10} {:>8} {:>6}",
            plain(&l["tool"]),
            l["n"],
            o["found"],
            o["empty"],
            o["too_little"],
            o["refused"],
            o["error"]
        );
    }
    for (title, key, name) in [("TOPICS", "topics", "topic"), ("GAPS", "gaps", "kind")] {
        println!("\n{title}");
        for t in v[key].as_array().into_iter().flatten() {
            println!("{:<12} {:>5}", plain(&t[name]), t["n"]);
            for e in t["examples"].as_array().into_iter().flatten() {
                println!("    \"{}\"", plain(e));
            }
        }
    }
    println!("\nCOINS WITHOUT DATA");
    for c in v["coins_without_data"].as_array().into_iter().flatten() {
        println!(
            "{:<46} {:<12} {:>4} asks",
            plain(&c["coin"]),
            plain(&c["symbol"]),
            c["n"]
        );
    }
    println!("\nCOLLECTED ON DEMAND");
    for a in v["acquisitions"].as_array().into_iter().flatten() {
        println!(
            "{:<46} {:<12} {:<8}",
            plain(&a["coin"]),
            plain(&a["symbol"]),
            plain(&a["state"])
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_insights_print_in_any_shape() {
        print_insights(&serde_json::json!({
            "days": 7, "asks": 3, "wallets": 2, "answered": 2, "held": 1, "failed": 0, "cost_usd": 0.04,
            "by_lookup": [{"tool": "coin", "n": 2, "outcomes": {"found": 1, "empty": 1}}],
            "topics": [{"topic": "prices", "n": 1, "examples": ["'=HYPERLINK(1)"]}],
            "gaps": [{"kind": "no_data", "n": 1, "examples": []}],
            "coins_without_data": [{"coin": "Ab12…yz09", "symbol": null, "n": 1}],
            "acquisitions": [{"coin": "Ab12…yz09", "symbol": "\u{1b}[2J", "state": "ready"}],
        }));
        print_insights(&serde_json::json!({}));
    }

    #[test]
    fn terminal_text_has_no_escapes_or_formulas() {
        assert_eq!(plain(&Value::String("\u{1b}[31mred".into())), "[31mred");
        assert_eq!(plain(&Value::String("=1+1".into())), "'=1+1");
        assert_eq!(plain(&Value::Null), "-");
    }
}
