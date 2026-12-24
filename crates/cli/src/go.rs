//! `mb go`: "Ask, share, reach" with pump.fun's bounties (owner). A holder's
//! shared answer that enough people open is confirmed to pump.fun for the
//! sharer's wallet.
//!
//! - `mb go add <taskId> --visitors 10 [--min-stake N] [--since <time>]
//!   [--link URL]`: adds a bounty (looked up on pump.fun first when the key
//!   is set). Only shares made after it was added (or `--since`) count.
//!   `--min-stake`: the sharer must have that much MATRIOSHKA staked
//!   (otherwise held + staked of at least community.min_hold_to_watch).
//!   `--link`: its page on pump.fun, shown to holders.
//! - `mb go list [--all]`: bounties with their counts, the key, today's calls.
//! - `mb go show <taskId>`: one bounty with its confirmations and their tries.
//! - `mb go pause|resume|rm <taskId>`.
//! - `mb go retry <id>`: tries a failed confirmation again.

use clap::Subcommand;
use serde_json::{Value, json};

use crate::share::{plain, utc};
use crate::{Api, print};

#[derive(Subcommand, Debug, PartialEq)]
pub enum GoCmd {
    /// Adds a pump.fun bounty (its task id): shares opened by --visitors people count.
    Add {
        task_id: String,
        /// People who must open a share before the brain confirms it.
        #[arg(long)]
        visitors: i64,
        /// MATRIOSHKA the sharer must have staked (default: held + staked of
        /// at least community.min_hold_to_watch).
        #[arg(long)]
        min_stake: Option<f64>,
        /// Shares made from this time count (2026-12-20T15:00:00Z or
        /// 2026-12-20, UTC); default now.
        #[arg(long)]
        since: Option<String>,
        /// The bounty's page on pump.fun, shown to holders.
        #[arg(long)]
        link: Option<String>,
    },
    /// Bounties with their counts.
    List {
        /// Removed ones too.
        #[arg(long)]
        all: bool,
    },
    /// One bounty with its confirmations.
    Show { task_id: String },
    /// Stops counting and confirming for a bounty.
    Pause { task_id: String },
    /// Starts it again.
    Resume { task_id: String },
    /// Removes a bounty (confirmations not yet sent are cancelled).
    Rm { task_id: String },
    /// Tries a failed confirmation again.
    Retry { id: i64 },
}

pub async fn go(api: &Api, json: bool, cmd: GoCmd) -> anyhow::Result<()> {
    match cmd {
        GoCmd::Add {
            task_id,
            visitors,
            min_stake,
            since,
            link,
        } => {
            let v = api
                .post(
                    "/community/owner/go/bounties",
                    json!({"task_id": task_id, "visitors": visitors, "min_stake": min_stake,
                           "since": since, "link": link}),
                )
                .await?;
            print(json, &v, print_bounty);
        }
        GoCmd::List { all } => {
            let v = api.get("/community/owner/go").await?;
            let v = if all {
                v
            } else {
                let mut v = v;
                if let Some(b) = v["bounties"].as_array_mut() {
                    b.retain(|b| b["state"] != "removed");
                }
                v
            };
            print(json, &v, print_list);
        }
        GoCmd::Show { task_id } => {
            let v = api
                .get(&format!("/community/owner/go/bounties/{task_id}"))
                .await?;
            print(json, &v, print_bounty);
        }
        GoCmd::Pause { task_id } => state(api, json, &task_id, "pause").await?,
        GoCmd::Resume { task_id } => state(api, json, &task_id, "resume").await?,
        GoCmd::Rm { task_id } => state(api, json, &task_id, "delete").await?,
        GoCmd::Retry { id } => {
            let v = api
                .post(
                    &format!("/community/owner/go/attestations/{id}/retry"),
                    json!({}),
                )
                .await?;
            print(json, &v, |_| {
                println!("Confirmation {id} will be tried again within a minute.")
            });
        }
    }
    Ok(())
}

/// Pauses, resumes or removes a bounty.
async fn state(api: &Api, json: bool, task: &str, action: &str) -> anyhow::Result<()> {
    let v = api
        .post(
            &format!("/community/owner/go/bounties/{task}/{action}"),
            json!({}),
        )
        .await?;
    print(json, &v, print_bounty);
    Ok(())
}

fn bounty_line(b: &Value) -> String {
    let needs = &b["needs"];
    let who = if needs["kind"] == "stake" {
        format!("{} staked", plain(&needs["tokens"]))
    } else {
        format!("{} held or staked", plain(&needs["tokens"]))
    };
    let c = &b["counts"];
    format!(
        "{}  {:<7} {}  {} people  ({})  since {}\n  {}\n  pump.fun: {}{}\n  shares opened {}, reached {}; confirmed {}, waiting {}, sending {}, failed {}, cancelled {}",
        plain(&b["task_id"]),
        plain(&b["state"]),
        if b["live"] == true {
            "live"
        } else {
            "not live"
        },
        plain(&b["visitors"]),
        who,
        utc(&b["since"]),
        b["title"].as_str().unwrap_or("(no title)"),
        plain(&b["check"]["state"]),
        b["check"]["status"]
            .as_i64()
            .map(|s| format!(" (HTTP {s})"))
            .unwrap_or_default(),
        plain(&c["shares_opened"]),
        plain(&c["reached"]),
        plain(&c["verified"]),
        plain(&c["waiting"]),
        plain(&c["pending"]),
        plain(&c["failed"]),
        plain(&c["cancelled"]),
    )
}

fn attestation_line(a: &Value) -> String {
    format!(
        "#{:<5} {:<9} {}  share {}  {} people  tries {}{}{}",
        plain(&a["id"]),
        plain(&a["state"]),
        plain(&a["wallet"]),
        plain(&a["share"]),
        plain(&a["visitors"]),
        plain(&a["tries"]),
        a["verified_at"]
            .as_i64()
            .map(|_| format!("  confirmed {}", utc(&a["verified_at"])))
            .unwrap_or_default(),
        match (&a["last_status"], a["last_error"].as_str()) {
            (Value::Null, None) => String::new(),
            (s, e) => format!("  last: {} {}", plain(s), e.unwrap_or("")),
        }
    )
}

fn print_list(v: &Value) {
    println!(
        "Ask, share, reach: {}; pump.fun key {}; origin {}; calls today {} of {} ({} a minute)",
        if v["on"] == true { "on" } else { "off" },
        if v["key"] == true {
            "set"
        } else {
            "NOT SET (PUMP_GO_API_KEY)"
        },
        plain(&v["origin"]),
        plain(&v["calls"]["today"]),
        plain(&v["calls"]["per_day"]),
        plain(&v["calls"]["per_minute"]),
    );
    let bs = v["bounties"].as_array().cloned().unwrap_or_default();
    if bs.is_empty() {
        println!("No bounties. Add one with mb go add <taskId> --visitors 10.");
    }
    for b in &bs {
        println!("{}", bounty_line(b));
    }
    let atts = v["attestations"].as_array().cloned().unwrap_or_default();
    if !atts.is_empty() {
        println!("\nLatest confirmations:");
        for a in atts.iter().take(30) {
            println!("  {}", attestation_line(a));
        }
    }
}

fn print_bounty(v: &Value) {
    if let Some(n) = v["note"].as_str() {
        println!("{n}");
    }
    println!("{}", bounty_line(v));
    println!("  link for holders: {}", plain(&v["link"]));
    for a in v["attestations"].as_array().into_iter().flatten() {
        println!("  {}", attestation_line(a));
        for t in a["tries_made"].as_array().into_iter().flatten().take(5) {
            println!(
                "      {}  {}  {}  {}",
                utc(&t["at"]),
                plain(&t["status"]),
                plain(&t["outcome"]),
                plain(&t["detail"])
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct T {
        #[command(subcommand)]
        cmd: GoCmd,
    }

    #[test]
    fn commands_parse() {
        let t = T::try_parse_from([
            "go",
            "add",
            "3f2504e0-4f89-11d3-9a0c-0305e82c3301",
            "--visitors",
            "10",
            "--min-stake",
            "5000",
            "--since",
            "2026-12-20",
        ])
        .unwrap();
        assert_eq!(
            t.cmd,
            GoCmd::Add {
                task_id: "3f2504e0-4f89-11d3-9a0c-0305e82c3301".into(),
                visitors: 10,
                min_stake: Some(5000.0),
                since: Some("2026-12-20".into()),
                link: None
            }
        );
        assert!(
            T::try_parse_from(["go", "add", "x"]).is_err(),
            "--visitors is needed"
        );
        assert_eq!(
            T::try_parse_from(["go", "list", "--all"]).unwrap().cmd,
            GoCmd::List { all: true }
        );
        assert_eq!(
            T::try_parse_from(["go", "rm", "x"]).unwrap().cmd,
            GoCmd::Rm {
                task_id: "x".into()
            }
        );
        assert_eq!(
            T::try_parse_from(["go", "retry", "7"]).unwrap().cmd,
            GoCmd::Retry { id: 7 }
        );
    }

    #[test]
    fn printers_read_every_shape() {
        let b = json!({"task_id": "t", "state": "live", "live": true, "visitors": 10, "since": 1797000000000i64,
            "title": "Share it", "check": {"state": "found", "status": 200}, "link": "https://go.pump.fun",
            "needs": {"kind": "hold_or_stake", "tokens": 100000},
            "counts": {"shares_opened": 3, "reached": 1, "verified": 1, "waiting": 0, "pending": 0, "failed": 0, "cancelled": 0},
            "attestations": [{"id": 1, "state": "verified", "wallet": "G4cT…Rh", "share": "s", "visitors": 10, "tries": 1,
                              "verified_at": 1797000000000i64, "last_status": 200, "last_error": null,
                              "tries_made": [{"at": 1797000000000i64, "status": 200, "outcome": "verified", "detail": null}]}],
            "note": null});
        print_bounty(&b);
        print_bounty(&json!({}));
        print_list(
            &json!({"on": true, "key": false, "origin": "https://x", "calls": {"today": 0, "per_day": 1000, "per_minute": 100},
                           "bounties": [b.clone()], "attestations": b["attestations"].clone()}),
        );
        print_list(&json!({}));
        assert!(bounty_line(&b).contains("100000 held or staked"));
        assert!(attestation_line(&b["attestations"][0]).contains("confirmed"));
    }
}
