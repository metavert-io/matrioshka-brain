//! `mb ownership <mint> [--at stage|slot] [--depth N] [--view strict|likely] [--json]`:
//! a token's ownership map (`ownership/1`) through `GET /api/v1/ownership/{mint}`
//! (deeper than the public depth with the owner's or an agent's token). A
//! map being built is asked for again every few seconds, at most a minute.
//! Words shorten wallets; `--json` prints the whole document.

use std::time::Duration;

use clap::Args;
use serde_json::Value;

use crate::share::plain;
use crate::{Api, print};

#[derive(Args, Debug, PartialEq)]
pub struct OwnershipArgs {
    /// The token's mint (or a graduate's PumpSwap pool).
    pub mint: String,
    /// A stored snapshot (graduation, 15m, 1h, 6h), a slot, or latest.
    #[arg(long)]
    pub at: Option<String>,
    /// Holders traced (deeper than the public depth needs a key).
    #[arg(long)]
    pub depth: Option<u32>,
    /// One view only: strict or likely.
    #[arg(long)]
    pub view: Option<String>,
}

/// The query string for the request.
pub fn query(a: &OwnershipArgs) -> String {
    let mut q = vec![];
    if let Some(at) = &a.at {
        q.push(format!("at={at}"));
    }
    if let Some(d) = a.depth {
        q.push(format!("depth={d}"));
    }
    if let Some(v) = &a.view {
        q.push(format!("view={v}"));
    }
    if q.is_empty() {
        String::new()
    } else {
        format!("?{}", q.join("&"))
    }
}

pub async fn ownership(api: &Api, json: bool, a: OwnershipArgs) -> anyhow::Result<()> {
    let path = format!("/v1/ownership/{}{}", a.mint, query(&a));
    let mut v = api.get(&path).await?;
    for _ in 0..12 {
        if v["state"] != "building" {
            break;
        }
        let wait = v["retry_after"].as_u64().unwrap_or(5).clamp(1, 10);
        if !json {
            eprintln!("Being built from Solana; asking again in {wait} s…");
        }
        tokio::time::sleep(Duration::from_secs(wait)).await;
        v = api.get(&path).await?;
    }
    print(json, &v, print_map);
    Ok(())
}

fn measure_line(name: &str, m: &Value) -> String {
    format!(
        "  {name:<16} largest {:>6}%  top 5 {:>6}%  top 10 {:>6}%  half held by {}  effective holders {}  Gini {}",
        plain(&m["top1_pct"]),
        plain(&m["top5_pct"]),
        plain(&m["top10_pct"]),
        match m["nakamoto"].as_u64() {
            Some(n) => n.to_string(),
            None => format!("{}+", plain(&m["nakamoto_at_least"])),
        },
        plain(&m["effective_holders"]),
        plain(&m["gini"]),
    )
}

fn print_map(v: &Value) {
    if v["state"] == "building" {
        println!("Still being built; try again in a minute.");
        return;
    }
    println!(
        "{}  ({} at slot {}, {} holders traced of {})",
        plain(&v["mint"]),
        plain(&v["stage"]),
        plain(&v["slot"]),
        plain(&v["trace"]["traced"]),
        plain(&v["depth"]),
    );
    println!("{}", plain(&v["words"]["headline"]));
    if let Some(c) = v["check"].as_object() {
        println!(
            "  check: {} ({}; an automated check, not a safety rating)",
            plain(&c["label"].clone()),
            if c["status"] == "pass" {
                "no fail"
            } else {
                "failed"
            }
        );
    }
    let m = &v["measures"];
    println!("{}", measure_line("wallets", &m["wallets"]));
    for view in ["strict", "likely"] {
        if m[view].is_object() {
            println!("{}", measure_line(&format!("entities, {view}"), &m[view]));
        }
    }
    println!(
        "  analysed {}% of what people hold; traced {}%; set aside {}% (pools, curves, burns, lockers, programs)",
        plain(&m["coverage"]["listed_pct"]),
        plain(&m["coverage"]["traced_pct"]),
        plain(&m["coverage"]["set_aside_pct"]),
    );
    for view in ["likely", "strict"] {
        let Some(es) = v["entities"][view].as_array() else {
            continue;
        };
        println!("Largest entities ({view}):");
        for e in es.iter().take(8) {
            let pct = e
                .get("estimated_pct")
                .filter(|p| p.is_number())
                .map(|p| format!("about {}", plain(p)))
                .unwrap_or_else(|| plain(&e["pct"]));
            println!(
                "  {:<4} {:>10}%  {}",
                plain(&e["id"]),
                pct,
                plain(&e["words"])
            );
        }
    }
    let links = v["links"].as_array().map_or(0, Vec::len);
    println!("{links} links; the first ones:");
    for l in v["links"].as_array().into_iter().flatten().take(10) {
        println!(
            "  [{} {}] {}",
            plain(&l["type"]),
            plain(&l["strength"]),
            plain(&l["words"])
        );
    }
    for n in v["words"]["notes"].as_array().into_iter().flatten() {
        println!("Note: {}", plain(n));
    }
    println!(
        "{} reads, {} credits.",
        plain(&v["stored"]["reads"]),
        plain(&v["stored"]["credits"])
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_carries_only_what_was_given() {
        let a = OwnershipArgs {
            mint: "M".into(),
            at: Some("15m".into()),
            depth: Some(30),
            view: None,
        };
        assert_eq!(query(&a), "?at=15m&depth=30");
        let a = OwnershipArgs {
            mint: "M".into(),
            at: None,
            depth: None,
            view: None,
        };
        assert_eq!(query(&a), "");
    }
}
