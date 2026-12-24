//! `mb substance`: the substance check:
//! whether there is code behind each coin with real trading, in four
//! classes (pure, claims_no_code, code, developer) with their evidence.
//!
//! - `mb substance show <coin>`: a coin's class, words and evidence (its
//!   mint or pool).
//! - `mb substance tag <slug> [--days N]`: per class for a narrative, with
//!   Pump overall beside it.
//! - `mb substance overview [--days N]`: Pump overall per class and per big
//!   narrative.
//! - `mb substance list [--class c] [--limit N]` (owner): the latest checks
//!   and today's counts against the caps.
//! - `mb substance check <coin>` (owner): checks the coin now, within the
//!   same caps.

use clap::Subcommand;
use serde_json::{Value, json};

use crate::share::{plain, utc};
use crate::{Api, print};

#[derive(Subcommand, Debug, PartialEq)]
pub enum SubstanceCmd {
    /// A coin's class, words and evidence.
    Show { coin: String },
    /// Per class for a narrative (by its slug).
    Tag {
        slug: String,
        #[arg(long, default_value_t = 30)]
        days: i64,
    },
    /// Pump overall per class and per big narrative.
    Overview {
        #[arg(long, default_value_t = 30)]
        days: i64,
    },
    /// The latest checks and today's counts (owner).
    List {
        /// Only this class: pure, claims_no_code, code or developer.
        #[arg(long)]
        class: Option<String>,
        #[arg(long, default_value_t = 30)]
        limit: i64,
    },
    /// Checks a coin now, within the same caps (owner).
    Check { coin: String },
}

pub async fn substance(api: &Api, json: bool, cmd: SubstanceCmd) -> anyhow::Result<()> {
    match cmd {
        SubstanceCmd::Show { coin } => {
            let v = api
                .get(&format!("/community/narratives/coins/{coin}/substance"))
                .await?;
            print(json, &v, print_coin);
        }
        SubstanceCmd::Tag { slug, days } => {
            let v = api
                .get(&format!(
                    "/community/narratives/tags/{slug}/substance?days={days}"
                ))
                .await?;
            print(json, &v, print_classes);
        }
        SubstanceCmd::Overview { days } => {
            let v = api
                .get(&format!("/community/substance?days={days}"))
                .await?;
            print(json, &v, |v| {
                print_classes(v);
                for n in v["narratives"].as_array().into_iter().flatten() {
                    println!("\n{}", plain(&n["tag"]["label"]));
                    print_rows(&n["classes"]);
                }
            });
        }
        SubstanceCmd::List { class, limit } => {
            let mut path = format!("/community/owner/substance?limit={limit}");
            if let Some(c) = class {
                path.push_str(&format!("&class={c}"));
            }
            let v = api.get(&path).await?;
            print(json, &v, print_list);
        }
        SubstanceCmd::Check { coin } => {
            let v = api
                .post(
                    &format!("/community/owner/substance/{coin}/check"),
                    json!({}),
                )
                .await?;
            print(json, &v, print_coin);
        }
    }
    Ok(())
}

fn print_coin(v: &Value) {
    println!(
        "{}  {}",
        plain(&v["mint"]),
        v["label"].as_str().unwrap_or("not checked yet")
    );
    println!("  {}", plain(&v["words"]));
    if let Some(r) = v["repo"].as_object() {
        println!(
            "  repo {}  made {}  commits before {}{}  weeks {}  accounts {}  activity {}",
            plain(&r["url"]),
            utc(&r["created_at"]),
            plain(&r["commits"]),
            if r["commits_capped"] == true { "+" } else { "" },
            plain(&r["weeks_active"]),
            plain(&r["contributors"]),
            plain(&r["activity"])
        );
        println!(
            "  names the mint: {}  source code: {}  fork of: {}",
            r["names_mint_in"]
                .as_array()
                .filter(|a| !a.is_empty())
                .map(|a| a.iter().map(plain).collect::<Vec<_>>().join(", "))
                .unwrap_or_else(|| "no".into()),
            plain(&r["has_code"]),
            plain(&r["fork_of"])
        );
    }
    for s in v["fee_sharing"]["shares"].as_array().into_iter().flatten() {
        if let Some(g) = s["github"].as_object() {
            println!(
                "  fees {}% to GitHub {} (claimed {} in all; {} coins seen paying it)",
                plain(&s["share_pct"]),
                plain(g.get("login").unwrap_or(&Value::Null)),
                plain(g.get("claimed_words").unwrap_or(&Value::Null)),
                plain(g.get("coins_seen").unwrap_or(&Value::Null))
            );
        }
    }
    if let Some(t) = v["checked_at"].as_i64() {
        println!("  checked {}", utc(&json!(t)));
    }
}

fn print_rows(classes: &Value) {
    for c in classes.as_array().into_iter().flatten() {
        println!(
            "  {:<34} {:>4} coins  {:>4} graduated  alive at 1h {:>3} of {:<3}  at 24h {:>3} of {}",
            plain(&c["label"]),
            c["coins"],
            c["graduated"],
            c["alive_1h"],
            c["known_1h"],
            c["alive_24h"],
            c["known_24h"]
        );
    }
}

fn print_classes(v: &Value) {
    println!("{}", plain(&v["words"]));
    print_rows(&v["classes"]);
    if v["unchecked"].as_i64().unwrap_or(0) > 0 {
        println!("  not checked yet: {}", v["unchecked"]);
    }
}

fn print_list(v: &Value) {
    let t = &v["today"];
    println!(
        "Today: {} of {} coins checked; GitHub {} of {} this hour (token: {}); Solana {} of {}; websites {} of {}; model ${:.2} of ${}",
        t["coins"],
        t["coins_cap"],
        t["github_this_hour"],
        t["github_hour_cap"],
        if v["github_token"] == true {
            "yes"
        } else {
            "no"
        },
        t["chain_reads"],
        t["chain_cap"],
        t["websites"],
        t["websites_cap"],
        t["model_usd"].as_f64().unwrap_or(0.0),
        t["model_usd_cap"]
    );
    for c in v["checks"].as_array().into_iter().flatten() {
        println!(
            "{}  {:<16} {:<34} {}",
            utc(&c["checked_at"]),
            plain(&c["class"]),
            plain(&c["mint"]),
            c["error"]
                .as_str()
                .map(|e| format!("error: {}", plain(&json!(e))))
                .unwrap_or_else(|| plain(&c["words"]).chars().take(100).collect())
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printers_read_every_shape() {
        let coin = json!({"mint": "FeMb…pump", "label": "Developer involved", "words": "Developer involved: a/b names this coin's mint in its README.",
            "repo": {"url": "https://github.com/a/b", "created_at": 1767905163000i64, "commits": 100, "commits_capped": true,
                     "weeks_active": 3, "contributors": 1, "activity": "some", "names_mint_in": ["readme"], "has_code": true, "fork_of": null},
            "fee_sharing": {"shares": [{"share_pct": 100.0, "github": {"login": "a", "claimed_words": "4,745.5 SOL", "coins_seen": 2}}]},
            "checked_at": 1797000000000i64});
        print_coin(&coin);
        print_coin(&json!({"mint": "x", "label": null, "words": "Not checked yet.", "repo": null}));
        let classes = json!({"words": "Of 3 coins…", "unchecked": 1,
            "classes": [{"label": "Pure narrative", "coins": 1, "graduated": 1, "alive_1h": 1, "known_1h": 1, "alive_24h": 0, "known_24h": 0}]});
        print_classes(&classes);
        print_list(
            &json!({"github_token": false, "today": {"coins": 1, "coins_cap": 60, "model_usd": 0.01},
            "checks": [{"checked_at": 1797000000000i64, "class": "pure", "mint": "x", "words": "Pure narrative.", "error": null}]}),
        );
    }
}
