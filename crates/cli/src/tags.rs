//! `mb tags` (owner): the narratives' tag system.
//! Big narratives (the seed list, edited here) and cultural tags (proposed by
//! the model, each under one big narrative).
//!
//! - `mb tags list [--all]`: every tag by big narrative (`--all`: merged and
//!   retired too), with its coins in the last 7 days and in all; the tags
//!   the model made that wait for review; the model's open merge proposals.
//! - `mb tags show <slug>`: a tag's page (its numbers, stage, coins).
//! - `mb tags add <label> --parent <big> [--description …]` (a cultural tag),
//!   `mb tags add <label> --color '#rrggbb' [--description …]` (a big
//!   narrative).
//! - `mb tags edit <slug> [--label …] [--description …] [--aliases a,b]
//!   [--parent <big>] [--color '#rrggbb']`: a rename keeps the slug.
//! - `mb tags merge <from> <into>`, `mb tags retire <slug>`,
//!   `mb tags restore <slug>`.
//! - `mb tags approve <slug>`: shows a tag the model made (hidden until the
//!   owner approves it or coins from enough creators with real buyers carry
//!   it).
//! - `mb tags lock <slug>`, `mb tags unlock <slug>`: a locked tag gets no
//!   more coins or trends from the model (a popular tag a creator could
//!   otherwise ride).
//! - `mb tags accept <proposal>`, `mb tags dismiss <proposal>`.
//! - `mb tags history`: the latest changes, by whom.

use clap::Subcommand;
use serde_json::{Value, json};

use crate::share::{plain, utc};
use crate::{Api, print};

#[derive(Subcommand, Debug, PartialEq)]
pub enum TagsCmd {
    /// Every tag by big narrative, and the model's open merge proposals.
    List {
        /// Merged and retired tags too.
        #[arg(long)]
        all: bool,
    },
    /// A tag's page.
    Show { slug: String },
    /// A new tag: a cultural one (--parent) or a big narrative (--color).
    Add {
        label: String,
        #[arg(long)]
        parent: Option<String>,
        #[arg(long)]
        color: Option<String>,
        #[arg(long, default_value = "")]
        description: String,
    },
    /// Changes a tag's label, description, aliases, parent or colour.
    Edit {
        slug: String,
        #[arg(long)]
        label: Option<String>,
        #[arg(long)]
        description: Option<String>,
        /// Comma-separated; replaces the list.
        #[arg(long)]
        aliases: Option<String>,
        #[arg(long)]
        parent: Option<String>,
        #[arg(long)]
        color: Option<String>,
    },
    /// Merges a cultural tag into another (its coins and aliases move).
    Merge { from: String, into: String },
    /// Retires a cultural tag (no longer given or shown).
    Retire { slug: String },
    /// Restores a retired tag.
    Restore { slug: String },
    /// Shows a tag the model made that waits for review.
    Approve { slug: String },
    /// Locks a tag: the model adds no more coins or trends to it.
    Lock { slug: String },
    /// Unlocks a tag.
    Unlock { slug: String },
    /// Accepts the model's merge proposal (merges it).
    Accept { id: i64 },
    /// Dismisses the model's merge proposal.
    Dismiss { id: i64 },
    /// The latest changes to tags.
    History,
}

/// The edit's body: only the fields given.
pub fn edit_body(
    label: Option<String>,
    description: Option<String>,
    aliases: Option<String>,
    parent: Option<String>,
    color: Option<String>,
) -> Value {
    let mut b = json!({});
    if let Some(l) = label {
        b["label"] = json!(l);
    }
    if let Some(d) = description {
        b["description"] = json!(d);
    }
    if let Some(a) = aliases {
        let list: Vec<String> = a
            .split(',')
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect();
        b["aliases"] = json!(list);
    }
    if let Some(p) = parent {
        b["parent"] = json!(p);
    }
    if let Some(c) = color {
        b["color"] = json!(c);
    }
    b
}

pub async fn tags(api: &Api, json: bool, cmd: TagsCmd) -> anyhow::Result<()> {
    let owner = "/community/owner/tags";
    match cmd {
        TagsCmd::List { all } => {
            let v = api.get(owner).await?;
            print(json, &v, |v| print_list(v, all));
        }
        TagsCmd::Show { slug } => {
            let v = api
                .get(&format!("/community/narratives/tags/{slug}"))
                .await?;
            print(json, &v, print_page);
        }
        TagsCmd::Add {
            label,
            parent,
            color,
            description,
        } => {
            let mut b = json!({"label": label, "description": description});
            if let Some(p) = parent {
                b["parent"] = json!(p);
            }
            if let Some(c) = color {
                b["color"] = json!(c);
            }
            let v = api.post(owner, b).await?;
            print(json, &v, print_changed);
        }
        TagsCmd::Edit {
            slug,
            label,
            description,
            aliases,
            parent,
            color,
        } => {
            let b = edit_body(label, description, aliases, parent, color);
            if b.as_object().is_some_and(|o| o.is_empty()) {
                anyhow::bail!(
                    "nothing to change: give --label, --description, --aliases, --parent or --color"
                );
            }
            let v = api.post(&format!("{owner}/{slug}"), b).await?;
            print(json, &v, print_changed);
        }
        TagsCmd::Merge { from, into } => {
            let v = api
                .post(&format!("{owner}/{from}/merge"), json!({"into": into}))
                .await?;
            print(json, &v, print_changed);
        }
        TagsCmd::Retire { slug } => {
            let v = api
                .post(&format!("{owner}/{slug}/retire"), json!({}))
                .await?;
            print(json, &v, print_changed);
        }
        TagsCmd::Restore { slug } => {
            let v = api
                .post(&format!("{owner}/{slug}/restore"), json!({}))
                .await?;
            print(json, &v, print_changed);
        }
        TagsCmd::Approve { slug } => {
            let v = api
                .post(&format!("{owner}/{slug}/accept"), json!({}))
                .await?;
            print(json, &v, print_changed);
        }
        TagsCmd::Lock { slug } => lock(api, json, owner, &slug, "lock").await?,
        TagsCmd::Unlock { slug } => lock(api, json, owner, &slug, "unlock").await?,
        TagsCmd::Accept { id } => {
            let v = api
                .post(&format!("{owner}/proposals/{id}/accept"), json!({}))
                .await?;
            print(json, &v, print_changed);
        }
        TagsCmd::Dismiss { id } => {
            let v = api
                .post(&format!("{owner}/proposals/{id}/dismiss"), json!({}))
                .await?;
            print(json, &v, |_| println!("dismissed proposal {id}"));
        }
        TagsCmd::History => {
            let v = api.get(owner).await?;
            print(json, &v["history"], print_history);
        }
    }
    Ok(())
}

/// Locks or unlocks a tag (TM-70).
async fn lock(api: &Api, json: bool, owner: &str, slug: &str, action: &str) -> anyhow::Result<()> {
    let v = api
        .post(&format!("{owner}/{slug}/{action}"), json!({}))
        .await?;
    print(json, &v, |v| {
        println!(
            "{} {}",
            plain(&v["slug"]),
            if v["locked"] == true {
                "is locked"
            } else {
                "is unlocked"
            }
        )
    });
    Ok(())
}

fn print_changed(v: &Value) {
    let t = &v["tag"];
    println!(
        "{}  {}  ({}, {}{})",
        plain(&t["slug"]),
        plain(&t["label"]),
        plain(&v["kind"]),
        plain(&v["status"]),
        t["parent"]
            .as_str()
            .map(|p| format!(", under {p}"))
            .unwrap_or_default()
    );
    if let Some(d) = v["description"].as_str().filter(|d| !d.is_empty()) {
        println!("  {}", plain(&json!(d)));
    }
    if let Some(a) = v["aliases"].as_array().filter(|a| !a.is_empty()) {
        println!(
            "  also: {}",
            a.iter().map(plain).collect::<Vec<_>>().join(", ")
        );
    }
}

/// Tags grouped under their big narratives.
pub fn print_list(v: &Value, all: bool) {
    let tags = v["tags"].as_array().cloned().unwrap_or_default();
    let shown = |t: &Value| t["status"] != "pending" && (all || t["status"] == "active");
    for big in tags.iter().filter(|t| t["kind"] == "big") {
        println!(
            "{:<10} {:<24} {:>4} coins this week, {} in all",
            plain(&big["slug"]),
            plain(&big["label"]),
            big["coins_7d"],
            big["coins"]
        );
        for t in tags
            .iter()
            .filter(|t| t["parent"] == big["slug"] && shown(t))
        {
            let status = match t["status"].as_str() {
                Some("merged") => format!(" [merged into {}]", plain(&t["merged_into"])),
                Some("retired") => " [retired]".into(),
                _ => String::new(),
            };
            println!(
                "  {:<28} {:<24} {:>4} / {}{status}",
                plain(&t["slug"]),
                plain(&t["label"]),
                t["coins_7d"],
                t["coins"]
            );
        }
    }
    let waiting: Vec<&Value> = tags
        .iter()
        .filter(|t| t["kind"] == "culture" && t["status"] == "pending")
        .collect();
    if waiting.is_empty() {
        println!("\nNo tags waiting for review.");
    } else {
        let n = v["public_creators"].as_i64().unwrap_or(0);
        println!(
            "\nWAITING FOR REVIEW (hidden on the site; show with `mb tags approve <slug>`{})",
            if n > 0 {
                format!(", or once coins from {n} creators with real buyers carry it")
            } else {
                String::new()
            }
        );
        for t in waiting {
            println!(
                "  {:<28} {:<24} under {:<10} {} coins, {} creators",
                plain(&t["slug"]),
                plain(&t["label"]),
                plain(&t["parent"]),
                t["coins"],
                t["creators"]
            );
        }
    }
    let props = v["proposals"].as_array().cloned().unwrap_or_default();
    if props.is_empty() {
        println!("\nNo merge proposals open.");
    } else {
        println!("\nMERGE PROPOSALS (accept with `mb tags accept <id>`)");
        for p in props {
            println!(
                "  {:>4}  {} → {}  {}",
                p["id"],
                plain(&p["from_label"]),
                plain(&p["into_label"]),
                plain(&p["why"])
            );
        }
    }
}

fn print_page(v: &Value) {
    if v["status"] == "merged" {
        println!(
            "{} was merged into {}",
            plain(&v["slug"]),
            plain(&v["merged_into"])
        );
        return;
    }
    if v["status"] == "retired" {
        println!("{} is retired", plain(&v["slug"]));
        return;
    }
    println!(
        "{}  {}",
        plain(&v["tag"]["slug"]),
        plain(&v["tag"]["label"])
    );
    if let Some(d) = v["description"].as_str().filter(|d| !d.is_empty()) {
        println!("  {}", plain(&json!(d)));
    }
    for (w, k) in [("This week", "week"), ("Last 28 days", "month")] {
        let x = &v[k];
        println!(
            "  {w}: {} coins, {} creators, about {} organic buyers ({} coins read)",
            x["coins"], x["creators"], x["buyers"], x["coins_read"]
        );
    }
    if let Some(s) = v["stage"]["words"].as_str() {
        println!("  {}", plain(&json!(s)));
    }
    for c in v["coins"].as_array().into_iter().flatten().take(10) {
        println!("    {:<14} {}", plain(&c["symbol"]), plain(&c["about"]));
    }
}

fn print_history(v: &Value) {
    for e in v.as_array().into_iter().flatten() {
        println!(
            "{}  {:<16} {:<28} by {}",
            utc(&e["at"]),
            plain(&e["action"]),
            plain(&e["slug"]),
            plain(&e["by"])
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_send_only_what_was_given() {
        assert_eq!(
            edit_body(
                Some("Pope Leo".into()),
                None,
                Some("Leo XIV, , Pope".into()),
                None,
                None
            ),
            json!({"label": "Pope Leo", "aliases": ["Leo XIV", "Pope"]})
        );
        assert_eq!(edit_body(None, None, None, None, None), json!({}));
    }
}
