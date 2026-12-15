//! `mb approvals` (Phase 7, 7.2): requests from agents waiting for the
//! owner (a live policy load, a model promotion, turning the kill switch
//! off, a mandate change): list, show, approve, decline. Approving checks
//! the request again against the brain's state now and carries it out only
//! if every check passes.

use clap::Subcommand;
use serde_json::{Value, json};

use crate::{Api, print};

#[derive(Subcommand, Debug, PartialEq)]
pub enum ApprovalsCmd {
    /// Requests waiting for you (`--all`: every request, decided ones too).
    List {
        #[arg(long)]
        all: bool,
    },
    /// One request: what was asked, by whom, and what came of it.
    Show { id: i64 },
    /// Approve: the brain checks it again now and carries it out if every
    /// check passes.
    Approve {
        id: i64,
        #[arg(long)]
        reason: Option<String>,
    },
    /// Decline, with an optional reason the agent will see.
    Decline {
        id: i64,
        #[arg(long)]
        reason: Option<String>,
    },
}

pub async fn approvals(api: &Api, json: bool, cmd: Option<ApprovalsCmd>) -> anyhow::Result<()> {
    match cmd.unwrap_or(ApprovalsCmd::List { all: false }) {
        ApprovalsCmd::List { all } => {
            let path = if all {
                "/approvals?all=true"
            } else {
                "/approvals"
            };
            let v = api.get(path).await?;
            print(json, &v, print_list);
        }
        ApprovalsCmd::Show { id } => {
            let v = api.get(&format!("/approvals/{id}")).await?;
            print(json, &v, print_one);
        }
        ApprovalsCmd::Approve { id, reason } => {
            let v = api
                .post(
                    &format!("/approvals/{id}/approve"),
                    json!({"reason": reason}),
                )
                .await?;
            print(json, &v, print_one);
        }
        ApprovalsCmd::Decline { id, reason } => {
            let v = api
                .post(
                    &format!("/approvals/{id}/decline"),
                    json!({"reason": reason}),
                )
                .await?;
            print(json, &v, print_one);
        }
    }
    Ok(())
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("-")
}

pub fn print_list(v: &Value) {
    let rows = v["approvals"].as_array().cloned().unwrap_or_default();
    if rows.is_empty() {
        println!("Nothing waiting for your approval.");
        return;
    }
    for r in rows {
        println!(
            "#{:<5} {:<9} {}  (asked by {}, {})",
            r["id"],
            s(&r["status"]).to_uppercase(),
            s(&r["summary"]),
            s(&r["requested_by"]),
            if r["status"] == "pending" {
                format!("expires {}", s(&r["expires_at"]))
            } else {
                format!("decided by {} {}", s(&r["decided_by"]), s(&r["decided_at"]))
            }
        );
    }
}

pub fn print_one(r: &Value) {
    println!("APPROVAL #{} {}", r["id"], s(&r["status"]).to_uppercase());
    println!("  {}", s(&r["summary"]));
    println!(
        "  asked by {} at {}; expires {}",
        s(&r["requested_by"]),
        s(&r["created_at"]),
        s(&r["expires_at"])
    );
    if !r["decided_by"].is_null() {
        println!(
            "  decided by {} at {}{}",
            s(&r["decided_by"]),
            s(&r["decided_at"]),
            r["reason"]
                .as_str()
                .map(|x| format!(": {x}"))
                .unwrap_or_default()
        );
    }
    let o = &r["outcome"];
    if let Some(x) = o["done"].as_str() {
        println!("  done: {x}");
    }
    if let Some(x) = o["refused"].as_str() {
        println!("  refused: {x}");
    }
    for g in o["gates"].as_array().into_iter().flatten() {
        println!(
            "    {:<4} {:<7} {}",
            if g["pass"] == Value::Bool(true) {
                "ok"
            } else {
                "NO"
            },
            s(&g["gate"]),
            s(&g["detail"])
        );
    }
    if let Some(x) = o["note"].as_str() {
        println!("  {x}");
    }
}

/// An agent's request that now waits for the owner: printed (unless
/// `--json`), and true, so the caller's own printer is skipped.
pub fn awaiting(json: bool, v: &Value) -> bool {
    if v["status"] != "awaiting_approval" {
        return false;
    }
    print(json, v, |v| {
        println!(
            "Waiting for the owner's approval (request #{}, expires {}).",
            v["approval"],
            s(&v["expires_at"])
        );
        println!("  {}", s(&v["what"]));
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cli, Cmd};
    use clap::Parser;

    fn parse(args: &[&str]) -> Option<ApprovalsCmd> {
        match Cli::try_parse_from(args).unwrap().cmd {
            Cmd::Approvals { cmd } => cmd,
            _ => panic!("not approvals"),
        }
    }

    #[test]
    fn the_commands_parse() {
        assert_eq!(parse(&["mb", "approvals"]), None);
        assert_eq!(
            parse(&["mb", "approvals", "list", "--all"]),
            Some(ApprovalsCmd::List { all: true })
        );
        assert_eq!(
            parse(&["mb", "approvals", "show", "7"]),
            Some(ApprovalsCmd::Show { id: 7 })
        );
        assert_eq!(
            parse(&["mb", "approvals", "approve", "7"]),
            Some(ApprovalsCmd::Approve {
                id: 7,
                reason: None
            })
        );
        assert_eq!(
            parse(&[
                "mb",
                "approvals",
                "decline",
                "7",
                "--reason",
                "not now",
                "--json"
            ]),
            Some(ApprovalsCmd::Decline {
                id: 7,
                reason: Some("not now".into())
            })
        );
    }

    #[test]
    fn the_printers_take_real_shapes() {
        let row = json!({"id": 3, "action": "kill.off", "summary": "Turn the kill switch off",
            "requested_by": "agent:a", "created_at": "t", "expires_at": "t2", "status": "failed",
            "decided_by": "owner", "decided_at": "t3", "reason": null,
            "outcome": {"refused": "a gate", "gates": [{"gate": "live", "pass": false, "detail": "off"}]}});
        print_one(&row);
        print_list(&json!({"approvals": [row], "pending": 0}));
        print_list(&json!({"approvals": []}));
        assert!(awaiting(
            false,
            &json!({"status": "awaiting_approval", "approval": 4, "expires_at": "t", "what": "x"})
        ));
        assert!(!awaiting(false, &json!({"engaged": false})));
    }
}
