//! `mb narratives breadth [<slug>] [--days N] [--json]` and
//! `mb narratives rotation [--level big|culture] [--json]`: narrative
//! breadth (how many entities made a narrative's early buying, its cohorts,
//! coordinated buying, creator-linked coins; and where narratives' early
//! buyers went next week) through the public `GET /api/v1/narratives/…`
//! routes. Aggregates only: no wallet ever, entities only as this week's
//! pseudonymous labels. `--json` prints the whole answer.

use clap::Args;
use serde_json::Value;

use crate::share::plain;
use crate::{Api, print};

#[derive(Args, Debug, PartialEq)]
pub struct BreadthArgs {
    /// One narrative's slug (leave out for every narrative).
    pub slug: Option<String>,
    /// The window in days (1 to 28).
    #[arg(long, default_value_t = 7)]
    pub days: i64,
}

#[derive(Args, Debug, PartialEq)]
pub struct RotationArgs {
    /// big (default) or culture.
    #[arg(long, default_value = "big")]
    pub level: String,
}

/// The request's path.
pub fn path(a: &BreadthArgs) -> String {
    match &a.slug {
        Some(s) => format!(
            "/v1/narratives/{}/breadth?days={}",
            s.trim_start_matches('#'),
            a.days
        ),
        None => format!("/v1/narratives/breadth?days={}", a.days),
    }
}

pub async fn breadth(api: &Api, json: bool, a: BreadthArgs) -> anyhow::Result<()> {
    let v = api.get(&path(&a)).await?;
    if a.slug.is_some() {
        print(json, &v, print_one);
    } else {
        print(json, &v, print_list);
    }
    Ok(())
}

pub async fn rotation(api: &Api, json: bool, a: RotationArgs) -> anyhow::Result<()> {
    let v = api
        .get(&format!("/v1/narratives/rotation?level={}", a.level))
        .await?;
    print(json, &v, print_rotation);
    Ok(())
}

fn print_list(v: &Value) {
    println!(
        "Narrative breadth, last {} days ({} narratives):",
        plain(&v["days"]),
        v["narratives"].as_array().map_or(0, Vec::len)
    );
    println!(
        "  {:<24} {:>7} {:>5} {:>8} {:>9}  creator-linked",
        "narrative", "class", "half", "buys", "entities"
    );
    for n in v["narratives"].as_array().into_iter().flatten() {
        println!(
            "  {:<24} {:>7} {:>5} {:>8} {:>9}  {}/{}",
            plain(&n["tag"]["label"])
                .chars()
                .take(24)
                .collect::<String>(),
            plain(&n["class"]),
            plain(&n["nakamoto"]),
            plain(&n["buys"]),
            plain(&n["entities"]),
            plain(&n["self_dealing"]["linked"]),
            plain(&n["self_dealing"]["coins"]),
        );
    }
    for c in v["campaigns"].as_array().into_iter().flatten() {
        println!("Coordinated buying: {}", plain(&c["words"]));
    }
    println!("{}", plain(&v["about"]));
}

fn print_one(v: &Value) {
    if v["status"] == "merged" {
        println!("Merged into {}.", plain(&v["merged_into"]));
        return;
    }
    println!(
        "{} ({}), last {} days: {}",
        plain(&v["tag"]["label"]),
        plain(&v["class"]),
        plain(&v["days"]),
        plain(&v["words"])
    );
    println!(
        "  largest entity {}%, largest five {}%, effective buyers {}; people {} by wallet, {} by entity",
        plain(&v["top1_pct"]),
        plain(&v["top5_pct"]),
        plain(&v["effective"]),
        plain(&v["people"]["wallets"]),
        plain(&v["people"]["entities"]),
    );
    println!("  {}", plain(&v["coverage"]["words"]));
    for e in v["largest"].as_array().into_iter().flatten() {
        println!(
            "  {:<22} {:>4} buys {:>6}%",
            plain(&e["label"]),
            plain(&e["buys"]),
            plain(&e["share_pct"])
        );
    }
    println!("Cohorts: {}", plain(&v["cohorts"]["words"]));
    if let Some(by) = v["cohorts"]["by"].as_object() {
        for (_, c) in by {
            println!(
                "  {:<24} {:>6}%  (before {}%, {})",
                plain(&c["words"]),
                plain(&c["share_pct"]),
                plain(&c["before_pct"]),
                plain(&c["moving"])
            );
        }
    }
    for c in v["coordinated"].as_array().into_iter().flatten() {
        println!("Coordinated: {}", plain(&c["words"]));
    }
    if let Some(w) = v["self_dealing"]["words"].as_str() {
        println!("{w}");
    }
    let r = &v["rotation"];
    println!(
        "Next week: of {} early last week, {} again, {} elsewhere, {} in none.",
        plain(&r["last_week"]),
        plain(&r["stayed"]),
        plain(&r["elsewhere"]),
        plain(&r["not_seen"])
    );
    for g in r["went"].as_array().into_iter().flatten() {
        println!(
            "  → {} ({})",
            plain(&g["tag"]["label"]),
            plain(&g["entities"])
        );
    }
}

fn print_rotation(v: &Value) {
    println!(
        "Where early buyers went, {} narratives (flows of {} or more entities):",
        plain(&v["level"]),
        plain(&v["flow_min"])
    );
    for f in v["flows"].as_array().into_iter().flatten() {
        println!(
            "  {} → {}: {}",
            plain(&f["from"]["label"]),
            plain(&f["to"]["label"]),
            plain(&f["entities"])
        );
    }
    println!("  {} smaller flows left out.", plain(&v["small"]["flows"]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_carries_the_slug_and_window() {
        let a = BreadthArgs {
            slug: Some("#hat-cat".into()),
            days: 28,
        };
        assert_eq!(path(&a), "/v1/narratives/hat-cat/breadth?days=28");
        let a = BreadthArgs {
            slug: None,
            days: 7,
        };
        assert_eq!(path(&a), "/v1/narratives/breadth?days=7");
    }
}
