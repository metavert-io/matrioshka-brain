//! The agent interface from the terminal: the same four verbs agents use
//! over MCP (`mb find`, `mb describe`, `mb run`, `mb status --agent`) and
//! shortcuts for the common ones. An agent token (`MB_AGENT_TOKEN`, an
//! `mba_…` key) or the owner token authorizes; reading needs neither.

use std::path::PathBuf;

use anyhow::Context;
use clap::Subcommand;
use serde_json::{Value, json};

use crate::{Api, print};

#[derive(Subcommand)]
pub enum AgendaCmd {
    /// Take the lease on an item.
    Claim { id: i64 },
    /// Close an item without work, with the reason.
    Dismiss {
        id: i64,
        #[arg(long)]
        reason: String,
    },
    /// Close an item as done (memo.submit and policy propose do this when
    /// given the item).
    Done {
        id: i64,
        /// The outcome, as JSON.
        #[arg(long)]
        outcome: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum MemoCmd {
    /// Memos, newest first.
    List {
        #[arg(long)]
        subject: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: i64,
    },
    /// One memo in full (counts as a read).
    Show { id: i64 },
    /// Check a memo file's grounding without storing it.
    Check { file: PathBuf },
    /// Check and store a memo file (stored only when grounded).
    Submit { file: PathBuf },
}

#[derive(Subcommand)]
pub enum KeysCmd {
    /// Create (or re-key) a named agent key; prints the token once (owner).
    Create {
        name: String,
        /// read, memo or propose.
        #[arg(long)]
        scope: String,
    },
    /// Agent keys: names, scopes, last use (owner).
    List,
    /// Revoke a key (owner).
    Revoke { name: String },
}

#[derive(Subcommand)]
pub enum SettingsCmd {
    /// Every setting with its value.
    Show,
    /// Set a setting to a JSON value (owner), e.g. `mb settings set
    /// mandate.max_generated 3`.
    Set { key: String, value: String },
}

async fn run(api: &Api, action: &str, args: Value) -> anyhow::Result<Value> {
    api.post("/agent/run", json!({"action": action, "args": args}))
        .await
}

pub async fn find(api: &Api, kind: &str, args: Value) -> anyhow::Result<Value> {
    let mut b = args;
    b["kind"] = json!(kind);
    api.post("/agent/find", b).await
}

pub async fn describe(api: &Api, kind: &str, id: &str) -> anyhow::Result<Value> {
    api.post("/agent/describe", json!({"kind": kind, "id": id}))
        .await
}

fn read_json(file: &PathBuf) -> anyhow::Result<Value> {
    let t = std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    serde_json::from_str(&t).with_context(|| format!("{} is not JSON", file.display()))
}

fn parse_value(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or_else(|_| json!(s))
}

fn pretty(v: &Value) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

fn s(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Null => "-".into(),
        x => x.to_string(),
    }
}

pub async fn agenda(
    api: &Api,
    json: bool,
    cmd: Option<AgendaCmd>,
    state: &str,
    limit: i64,
) -> anyhow::Result<()> {
    let v = match cmd {
        None => {
            let v = find(api, "agenda", json!({"state": state, "limit": limit})).await?;
            print(json, &v, |v| {
                let items = v["items"].as_array().cloned().unwrap_or_default();
                if items.is_empty() {
                    println!("nothing on the agenda ({state})");
                }
                for i in items {
                    println!(
                        "#{:<5} {:>5.1}  {:<16} {:<50} {}{}",
                        s(&i["id"]),
                        i["score"].as_f64().unwrap_or(0.0),
                        s(&i["kind"]),
                        s(&i["subject"]),
                        s(&i["reason"]),
                        i["claimed_by"]
                            .as_str()
                            .map(|c| format!("  [leased to {c}]"))
                            .unwrap_or_default()
                    );
                }
            });
            return Ok(());
        }
        Some(AgendaCmd::Claim { id }) => run(api, "agenda.claim", json!({"id": id})).await?,
        Some(AgendaCmd::Dismiss { id, reason }) => {
            run(api, "agenda.dismiss", json!({"id": id, "reason": reason})).await?
        }
        Some(AgendaCmd::Done { id, outcome }) => {
            let outcome = outcome.map(|o| parse_value(&o)).unwrap_or(json!({}));
            run(
                api,
                "agenda.complete",
                json!({"id": id, "outcome": outcome}),
            )
            .await?
        }
    };
    print(json, &v, |v| {
        let i = &v["item"];
        println!(
            "#{} {} ({})",
            s(&i["id"]),
            s(&i["state"]),
            s(&i["claimed_by"])
        );
    });
    Ok(())
}

pub async fn discover(
    api: &Api,
    json: bool,
    pass: Option<bool>,
    hours: i64,
    limit: i64,
) -> anyhow::Result<()> {
    let mut args = json!({"hours": hours, "limit": limit});
    if let Some(p) = pass {
        args["pass"] = json!(p);
    }
    let v = find(api, "candidates", args).await?;
    print(json, &v, |v| {
        for c in v["items"].as_array().into_iter().flatten() {
            let failed: Vec<String> = c["failed"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|f| s(&f["rule"]))
                .collect();
            println!(
                "{} {:<46} screen {:<6} {}",
                if c["pass"] == json!(true) {
                    "PASS"
                } else {
                    "fail"
                },
                s(&c["pool"]),
                s(&c["screen"]),
                failed.join(", ")
            );
        }
    });
    Ok(())
}

pub async fn screen(api: &Api, json: bool, pool: &str, request: bool) -> anyhow::Result<()> {
    if request {
        let v = run(api, "screen.request", json!({"pool": pool})).await?;
        print(json, &v, |v| {
            println!("queued {}: {}", s(&v["queued"]), s(&v["next"]))
        });
        return Ok(());
    }
    let v = describe(api, "pool", pool).await?;
    let sc = v["screen"].clone();
    print(json, &sc, |sc| {
        if sc.is_null() {
            println!("not screened yet (mb screen {pool} --request)");
            return;
        }
        println!(
            "screen {} at {}: {} (rules {})",
            s(&sc["id"]),
            s(&sc["at"]),
            if sc["pass"] == json!(true) {
                "PASS"
            } else {
                "FAIL"
            },
            s(&sc["config_hash"])
        );
        for r in sc["rules"].as_array().into_iter().flatten() {
            println!(
                "  {} {:<12} {}",
                if r["pass"] == json!(true) {
                    "ok  "
                } else {
                    "FAIL"
                },
                s(&r["rule"]),
                s(&r["reason"])
            );
        }
    });
    Ok(())
}

pub async fn claims(
    api: &Api,
    json: bool,
    subject: Option<String>,
    as_of: Option<String>,
    author: Option<String>,
) -> anyhow::Result<()> {
    let v = find(
        api,
        "claims",
        json!({"subject": subject, "as_of": as_of, "author": author}),
    )
    .await?;
    print(json, &v, |v| {
        for c in v["items"].as_array().into_iter().flatten() {
            println!(
                "#{} {} {} = {} [{} by {}{}]",
                s(&c["id"]),
                s(&c["subject"]),
                s(&c["key"]),
                c["value"],
                s(&c["kind"]),
                s(&c["author"]),
                if c["superseded_by"].is_null() {
                    ""
                } else {
                    ", superseded"
                }
            );
        }
    });
    Ok(())
}

pub async fn memo(api: &Api, json: bool, cmd: MemoCmd) -> anyhow::Result<()> {
    match cmd {
        MemoCmd::List { subject, limit } => {
            let v = find(api, "memos", json!({"subject": subject, "limit": limit})).await?;
            print(json, &v, |v| {
                for m in v["items"].as_array().into_iter().flatten() {
                    println!(
                        "#{} {} {}  {} ({} reads{})",
                        s(&m["id"]),
                        if m["grounded"] == json!(true) {
                            "GROUNDED"
                        } else {
                            "ungrounded"
                        },
                        s(&m["title"]),
                        s(&m["author"]),
                        s(&m["reads"]),
                        m["fed_policy"]
                            .as_str()
                            .map(|p| format!(", fed {p}"))
                            .unwrap_or_default()
                    );
                }
            });
        }
        MemoCmd::Show { id } => {
            let v = describe(api, "memo", &id.to_string()).await?;
            print(json, &v, pretty);
        }
        MemoCmd::Check { file } => {
            let v = run(api, "memo.check", json!({"memo": read_json(&file)?})).await?;
            print(json, &v, report);
        }
        MemoCmd::Submit { file } => {
            let v = run(api, "memo.submit", json!({"memo": read_json(&file)?})).await?;
            print(json, &v, |v| {
                report(v);
                if v["stored"] == json!(true) {
                    println!("stored as memo {}", s(&v["memo"]));
                }
            });
        }
    }
    Ok(())
}

fn report(v: &Value) {
    let r = &v["report"];
    if r["grounded"] == json!(true) {
        println!(
            "grounded: every one of {} numbers found in what it cites",
            s(&r["numbers"])
        );
        return;
    }
    println!("NOT grounded:");
    for f in r["failures"].as_array().into_iter().flatten() {
        println!(
            "  section {} statement {}: {} {}",
            s(&f["section"]),
            s(&f["statement"]),
            f["number"]
                .as_str()
                .map(|n| format!("{n}:"))
                .unwrap_or_default(),
            s(&f["why"])
        );
    }
}

pub async fn attention(
    api: &Api,
    json: bool,
    pool: Option<String>,
    limit: i64,
) -> anyhow::Result<()> {
    let v = find(api, "attention", json!({"q": pool, "limit": limit})).await?;
    print(json, &v, |v| {
        for a in v["items"].as_array().into_iter().flatten() {
            println!(
                "{}  {:<46} {} → {}  {:.2}  {}",
                s(&a["at"]),
                s(&a["pool"]),
                s(&a["tier_from"]),
                s(&a["tier_to"]),
                a["score"].as_f64().unwrap_or(0.0),
                s(&a["reason"])
            );
        }
    });
    Ok(())
}

pub async fn keys(api: &Api, json: bool, cmd: KeysCmd) -> anyhow::Result<()> {
    let v = match cmd {
        KeysCmd::Create { name, scope } => {
            run(api, "keys.create", json!({"name": name, "scope": scope})).await?
        }
        KeysCmd::List => run(api, "keys.list", json!({})).await?,
        KeysCmd::Revoke { name } => run(api, "keys.revoke", json!({"name": name})).await?,
    };
    print(json, &v, |v| {
        if let Some(t) = v["token"].as_str() {
            println!("{} ({}): {t}", s(&v["name"]), s(&v["scope"]));
            println!("shown once: keep it safe; agents read it as MB_AGENT_TOKEN");
        } else if let Some(k) = v["keys"].as_array() {
            for k in k {
                println!(
                    "{:<24} {:<8} last used {}{}",
                    s(&k["name"]),
                    k["scopes"]
                        .as_array()
                        .map(|a| a.iter().map(s).collect::<Vec<_>>().join(","))
                        .unwrap_or_default(),
                    s(&k["last_used_at"]),
                    if k["revoked_at"].is_null() {
                        ""
                    } else {
                        "  REVOKED"
                    }
                );
            }
        } else {
            pretty(v);
        }
    });
    Ok(())
}

/// `prefix` is "" for settings, "mandate." for the mandate.
pub async fn settings(api: &Api, json: bool, cmd: SettingsCmd, prefix: &str) -> anyhow::Result<()> {
    match cmd {
        SettingsCmd::Show => {
            let v = api.get("/agent/status").await?;
            if prefix == "mandate." {
                print(json, &v["mandate"], pretty);
            } else {
                let st = api.get("/settings").await?;
                print(json, &st, |st| {
                    for (k, x) in st["values"].as_object().into_iter().flatten() {
                        println!("{k:<30} {x}");
                    }
                });
            }
        }
        SettingsCmd::Set { key, value } => {
            let key = if key.starts_with(prefix) {
                key
            } else {
                format!("{prefix}{key}")
            };
            let v = run(
                api,
                "settings.set",
                json!({"key": key, "value": parse_value(&value)}),
            )
            .await?;
            print(json, &v, |v| println!("{} = {}", s(&v["key"]), v["value"]));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn propose(
    api: &Api,
    json: bool,
    template: String,
    pool: String,
    overrides: Option<String>,
    expiry_h: Option<f64>,
    memo: Option<i64>,
    agenda: Option<i64>,
    dry_run: bool,
) -> anyhow::Result<()> {
    let mut args = json!({"template": template, "pool": pool, "dry_run": dry_run});
    if let Some(o) = overrides {
        args["overrides"] = serde_json::from_str(&o).context("--overrides: a JSON object")?;
    }
    if let Some(x) = expiry_h {
        args["expiry_h"] = json!(x);
    }
    if let Some(x) = memo {
        args["memo_id"] = json!(x);
    }
    if let Some(x) = agenda {
        args["agenda_id"] = json!(x);
    }
    let v = run(api, "policy.propose", args).await?;
    print(json, &v, |v| {
        println!(
            "{} (PAPER): {}",
            s(&v["name"]),
            if v["accepted"] == json!(true) {
                "accepted and loaded"
            } else if v["dry_run"] == json!(true) {
                "dry run"
            } else {
                "refused"
            }
        );
        for c in v["checks"].as_array().into_iter().flatten() {
            println!(
                "  {} {:<11} {}",
                if c["pass"] == json!(true) {
                    "ok  "
                } else {
                    "FAIL"
                },
                s(&c["check"]),
                s(&c["detail"])
            );
        }
        for d in v["defaults_added"].as_array().into_iter().flatten() {
            println!("  added: {}", s(d));
        }
        for w in v["warnings"].as_array().into_iter().flatten() {
            println!("  warning: {}", s(w));
        }
        let sim = &v["sim"];
        if let Some(t) = sim["trades"].as_u64() {
            println!(
                "  replay over {} h: {} trades, {} wins, {:+.4} SOL (paper)",
                s(&sim["hours"]),
                t,
                s(&sim["wins"]),
                sim["pnl_sol"].as_f64().unwrap_or(0.0)
            );
        } else if let Some(x) = sim["skipped"].as_str() {
            println!("  replay: {x}");
        }
    });
    Ok(())
}
