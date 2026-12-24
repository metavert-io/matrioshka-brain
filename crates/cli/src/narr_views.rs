//! `mb narratives now|coins|volume`: the narratives sized by a measure, as the
//! site's treemaps and leaderboard show them.
//!
//! - `mb narratives now [--days 7] [--by people|volume|pool_sol|graduations]
//!   [--limit 20]`: the ranking by that measure, each with its people,
//!   volume, SOL still in pools and SOL traded per person, and Pump overall.
//! - `mb narratives coins <slug> [--days 7] [--by people|volume|pool_sol]
//!   [--top 30]`: a narrative's coins sized by a measure, the rest in one
//!   line, the ones left out said.
//! - `mb narratives volume`: the volume reads (settings, today's calls, the
//!   latest reads, the method, credits a month).
//!
//! Volume counts every trade, bots and wash trading included; it comes from
//! GeckoTerminal (CoinGecko), always in SOL.

use serde_json::Value;

use crate::narratives::NarrativesCmd;
use crate::share::{plain, utc};
use crate::{Api, print};

/// The measures `--by` takes.
pub const BY: [&str; 4] = ["people", "volume", "pool_sol", "graduations"];

pub async fn run(api: &Api, json: bool, cmd: NarrativesCmd) -> anyhow::Result<()> {
    match cmd {
        NarrativesCmd::Now { days, by, limit } => {
            let v = api
                .get(&format!("/community/narratives?days={days}&by={by}"))
                .await?;
            print(json, &v, |v| print_now(v, limit));
        }
        NarrativesCmd::Coins {
            slug,
            days,
            by,
            top,
        } => {
            let v = api
                .get(&format!(
                    "/community/narratives/tags/{slug}/coins?days={days}&by={by}&top={top}"
                ))
                .await?;
            print(json, &v, print_coins);
        }
        NarrativesCmd::Volume => {
            let v = api.get("/community/narratives/volume").await?;
            print(json, &v, print_volume);
        }
        NarrativesCmd::Backfill { .. } => unreachable!("the look-back is narratives.rs's"),
        NarrativesCmd::Breadth(_) | NarrativesCmd::Rotation(_) => {
            unreachable!("narrative breadth is breadth.rs's")
        }
    }
    Ok(())
}

fn sol(v: &Value) -> String {
    match v.as_f64() {
        Some(x) if x.fract() == 0.0 => format!("{x:.0} SOL"),
        Some(_) => format!("{} SOL", plain(v)),
        None => "-".into(),
    }
}

/// The measure inside a sentence.
fn phrase(by: &Value) -> &'static str {
    match by.as_str() {
        Some("volume") => "volume",
        Some("pool_sol") => "SOL still in pools",
        Some("graduations") => "graduations",
        _ => "people taking part",
    }
}

fn window(days: &Value) -> String {
    match days.as_i64() {
        Some(1) => "last 24 hours".into(),
        Some(d) => format!("last {d} days"),
        None => "-".into(),
    }
}

/// The ranking by a measure.
pub fn print_now(v: &Value, limit: usize) {
    let p = &v["pump"];
    println!("Narratives by {}, {}", phrase(&v["by"]), window(&v["days"]));
    println!(
        "Pump overall: {} people, {} traded, {} still in pools, {} traded per person",
        plain(&p["participation"]),
        sol(&p["volume"]),
        sol(&p["pool_sol"]),
        sol(&p["per_person"])
    );
    println!();
    println!(
        "{:>3}  {:<28} {:>8} {:>14} {:>14} {:>12}",
        "#", "narrative", "people", "volume", "in pools", "per person"
    );
    for (i, n) in v["narratives"]
        .as_array()
        .into_iter()
        .flatten()
        .take(limit)
        .enumerate()
    {
        let label = plain(&n["tag"]["label"]);
        let label = if n["kind"] == "culture" {
            format!("  {label}")
        } else {
            label
        };
        println!(
            "{:>3}  {:<28} {:>8} {:>14} {:>14} {:>12}",
            i + 1,
            label.chars().take(28).collect::<String>(),
            plain(&n["participation"]),
            sol(&n["volume"]),
            sol(&n["pool_sol"]),
            sol(&n["per_person"])
        );
        if let Some(w) = n["per_person_words"].as_str() {
            println!("       {w}");
        }
    }
    println!();
    if let Some(w) = v["by_means"].as_str() {
        println!("{w}");
    }
    for k in ["volume_method", "volume_words", "volume_note"] {
        if let Some(w) = v[k].as_str() {
            println!("{w}");
        }
    }
    println!("{}", credit(v));
}

/// A narrative's coins sized by a measure.
pub fn print_coins(v: &Value) {
    println!(
        "{}: its coins by {}, {}",
        plain(&v["tag"]["label"]),
        phrase(&v["by"]),
        window(&v["days"])
    );
    if let Some(w) = v["by_note"].as_str() {
        println!("{w}");
    }
    println!();
    println!(
        "{:<14} {:>10} {:>8} {:>14} {:>14} {:>8}  graduated",
        "coin", "size", "people", "volume", "pool SOL", "kept"
    );
    for c in v["coins"].as_array().into_iter().flatten() {
        let name = c["symbol"]
            .as_str()
            .map(|s| format!("${s}"))
            .unwrap_or_else(|| {
                let m = c["mint"].as_str().unwrap_or("");
                format!(
                    "{}…{}",
                    &m[..m.len().min(4)],
                    &m[m.len().saturating_sub(4)..]
                )
            });
        println!(
            "{:<14} {:>10} {:>8} {:>14} {:>14} {:>8}  {}",
            name.chars().take(14).collect::<String>(),
            plain(&c["value"]),
            plain(&c["people"]),
            sol(&c["volume"]),
            sol(&c["pool_sol"]),
            c["kept_pct"]
                .as_f64()
                .map(|k| format!("{k:.0}%"))
                .unwrap_or_else(|| "-".into()),
            utc(&c["graduated_at"])
        );
    }
    if let Some(o) = v["other"].as_object() {
        println!(
            "{:<14} {:>10} {:>8} {:>14} {:>14}",
            format!("+{} more", plain(&o["coins"])),
            plain(&o["value"]),
            plain(&o["people"]),
            sol(&o["volume"]),
            sol(&o["pool_sol"])
        );
    }
    println!();
    for k in [
        "by_means",
        "left_out_words",
        "kept_words",
        "volume_method",
        "volume_words",
        "volume_note",
    ] {
        if let Some(w) = v[k].as_str() {
            println!("{w}");
        }
    }
    println!("{}", credit(v));
}

/// The volume reads.
pub fn print_volume(v: &Value) {
    if v["on"] == false {
        println!("Volume reads: off (community.narratives.volume_every_h is 0)");
    } else {
        println!(
            "Volume reads: every {} hours on the UTC clock, graduates of the last {} days with at least {} SOL in their pool at their latest look, {} pools a call",
            plain(&v["every_h"]),
            plain(&v["reach_days"]),
            plain(&v["floor_sol"]),
            plain(&v["batch"])
        );
    }
    println!(
        "calls today: {} of {}; credits a month at the latest pace: {} (at most {})",
        plain(&v["calls_today"]),
        plain(&v["calls_per_day"]),
        plain(&v["monthly_credits_at_pace"]),
        plain(&v["monthly_credits_cap"])
    );
    println!("first finished read: {}", utc(&v["first_read"]));
    println!();
    for r in v["reads"].as_array().into_iter().flatten() {
        println!(
            "{}  {:<8} due {:>5}  planned {:>5}  read {:>5}  calls {:>3}{}",
            utc(&r["slot"]),
            plain(&r["state"]),
            plain(&r["due"]),
            plain(&r["planned"]),
            plain(&r["read"]),
            plain(&r["calls"]),
            r["note"]
                .as_str()
                .map(|n| format!("  ({n})"))
                .unwrap_or_default()
        );
    }
    println!();
    println!("{}", plain(&v["method"]));
    println!("{}", plain(&v["note"]));
    println!("Data: GeckoTerminal (CoinGecko).");
}

fn credit(v: &Value) -> &'static str {
    let cg = v["sources"]
        .as_array()
        .is_some_and(|s| s.iter().any(|x| x == "coingecko"));
    if cg {
        "Data: Solana; volume from GeckoTerminal (CoinGecko)."
    } else {
        "Data: Solana."
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sol_reads_plainly() {
        assert_eq!(sol(&json!(210.0)), "210 SOL");
        assert_eq!(sol(&json!(6.56)), "6.56 SOL");
        assert_eq!(sol(&Value::Null), "-");
        assert_eq!(window(&json!(1)), "last 24 hours");
        assert_eq!(window(&json!(7)), "last 7 days");
    }

    #[test]
    fn credit_names_geckoterminal_only_when_volume_shows() {
        assert_eq!(
            credit(&json!({"sources": ["solana", "coingecko"]})),
            "Data: Solana; volume from GeckoTerminal (CoinGecko)."
        );
        assert_eq!(credit(&json!({"sources": ["solana"]})), "Data: Solana.");
    }
}
