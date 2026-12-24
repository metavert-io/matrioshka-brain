//! `mb dev` (the community edition's Developers program, owner): who uses
//! the API (`usage`), the partner apps (`partners`) and the live build
//! (`version`). Developer keys themselves belong to holders and are made on
//! the site.

use clap::Subcommand;
use serde_json::Value;

use crate::{Api, print};

#[derive(Subcommand)]
pub enum DevCmd {
    /// Requests to /api/v1 and /mcp by kind of caller, developer key and
    /// partner, and the busiest routes (owner). Callers without a key are
    /// only counted.
    Usage {
        /// UTC days, today included (1 to 90).
        #[arg(long, default_value_t = 7)]
        days: i64,
    },
    /// The partner apps (`mb client add`), when each last called and its
    /// last 7 days' requests (owner).
    Partners,
    /// The commit the running brain was built from.
    Version,
}

pub async fn dev(api: &Api, json: bool, cmd: DevCmd) -> anyhow::Result<()> {
    match cmd {
        DevCmd::Usage { days } => {
            let v = api
                .get(&format!("/community/dev/usage?days={}", days.clamp(1, 90)))
                .await?;
            print(json, &v, print_usage);
        }
        DevCmd::Partners => {
            let v = api.get("/community/dev/partners").await?;
            print(json, &v, print_partners);
        }
        DevCmd::Version => {
            let v = api.get("/version").await?;
            print(json, &v, |v| {
                println!(
                    "{} (built {})",
                    v["commit"].as_str().unwrap_or("unknown"),
                    v["built_at"].as_str().unwrap_or("at an unrecorded time")
                );
            });
        }
    }
    Ok(())
}

fn n(v: &Value) -> i64 {
    v.as_i64().unwrap_or(0)
}

pub fn print_usage(v: &Value) {
    let t = &v["totals"];
    println!(
        "API USAGE, {} to {} ({} days)",
        v["since"].as_str().unwrap_or("?"),
        v["until"].as_str().unwrap_or("?"),
        v["days"]
    );
    println!(
        "  developer keys {}  partners {}  without a key {} ({} callers)  owner {}",
        n(&t["developer"]),
        n(&t["partner"]),
        n(&t["keyless"]),
        n(&t["keyless_callers"]),
        n(&t["owner"])
    );
    let callers = v["by_caller"].as_array().cloned().unwrap_or_default();
    if callers.is_empty() {
        println!("  no developer key or partner called");
    } else {
        println!(
            "{:<10} {:<40} {:<11} {:>9}  busiest",
            "kind", "name", "wallet", "requests"
        );
        for c in callers {
            let top = c["top_endpoints"]
                .as_array()
                .and_then(|a| a.first())
                .map(|e| {
                    format!(
                        "{} ({})",
                        e["endpoint"].as_str().unwrap_or(""),
                        n(&e["requests"])
                    )
                })
                .unwrap_or_default();
            println!(
                "{:<10} {:<40} {:<11} {:>9}  {}{}",
                c["kind"].as_str().unwrap_or(""),
                c["name"].as_str().unwrap_or(""),
                c["wallet_short"].as_str().unwrap_or("-"),
                n(&c["requests"]),
                top,
                if c["revoked"] == Value::Bool(true) {
                    "  REVOKED"
                } else {
                    ""
                }
            );
        }
    }
    let eps = v["by_endpoint"].as_array().cloned().unwrap_or_default();
    if !eps.is_empty() {
        println!("busiest routes:");
        for e in eps.iter().take(10) {
            println!(
                "  {:>9}  {}",
                n(&e["requests"]),
                e["endpoint"].as_str().unwrap_or("")
            );
        }
    }
}

pub fn print_partners(v: &Value) {
    let ps = v["partners"].as_array().cloned().unwrap_or_default();
    if ps.is_empty() {
        println!("no partner apps (make one with `mb client add <name>`)");
        return;
    }
    println!(
        "{:<20} {:<22} {:<22} {:>12}",
        "name", "created", "last called", "requests 7d"
    );
    for p in ps {
        println!(
            "{:<20} {:<22} {:<22} {:>12}",
            p["name"].as_str().unwrap_or(""),
            p["created_at"].as_str().unwrap_or(""),
            p["last_used_at"].as_str().unwrap_or("never"),
            n(&p["requests_7d"])
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cli, Cmd};
    use clap::Parser;

    #[test]
    fn dev_commands_parse_and_print() {
        let cli = Cli::try_parse_from(["mb", "dev", "usage", "--days", "30", "--json"]).unwrap();
        assert!(
            cli.json
                && matches!(
                    cli.cmd,
                    Cmd::Dev {
                        cmd: DevCmd::Usage { days: 30 }
                    }
                )
        );
        let cli = Cli::try_parse_from(["mb", "dev", "usage"]).unwrap();
        assert!(matches!(
            cli.cmd,
            Cmd::Dev {
                cmd: DevCmd::Usage { days: 7 }
            }
        ));
        let cli = Cli::try_parse_from(["mb", "dev", "partners", "--json"]).unwrap();
        assert!(
            cli.json
                && matches!(
                    cli.cmd,
                    Cmd::Dev {
                        cmd: DevCmd::Partners
                    }
                )
        );
        let cli = Cli::try_parse_from(["mb", "dev", "version"]).unwrap();
        assert!(matches!(
            cli.cmd,
            Cmd::Dev {
                cmd: DevCmd::Version
            }
        ));
        // The reports print, full and empty, without a panic.
        print_usage(&serde_json::json!({
            "days": 7, "since": "2026-12-13", "until": "2026-12-19",
            "totals": {"developer": 5, "partner": 4, "keyless": 9, "keyless_callers": 3, "owner": 1},
            "by_caller": [{"kind": "developer", "name": "bot", "wallet_short": "5EiW…W1kw", "requests": 5,
                           "revoked": true, "top_endpoints": [{"endpoint": "/api/v1/universe", "requests": 3}]}],
            "by_endpoint": [{"endpoint": "/api/v1/universe", "requests": 10}]}));
        print_usage(&serde_json::json!({}));
        print_partners(
            &serde_json::json!({"partners": [{"name": "murmuration", "created_at": "2026-12-19T12:00:00Z",
                                                        "last_used_at": null, "requests_7d": 0}]}),
        );
        print_partners(&serde_json::json!({}));
    }
}
