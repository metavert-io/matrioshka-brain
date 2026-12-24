//! `mb ask shares list [--limit N]` and `mb ask shares rm <id>` (owner):
//! the answers holders shared (each with its wallet shortened), and taking
//! one down for good (its page and card stop at once).

use clap::Subcommand;
use serde_json::{Value, json};

use crate::{Api, print};

#[derive(Subcommand, Debug, PartialEq)]
pub enum SharesCmd {
    /// Shared answers, newest first.
    List {
        #[arg(long, default_value_t = 100)]
        limit: i64,
    },
    /// Takes a shared answer down (its id, from the list or its /s/<id> link).
    Rm { id: String },
}

/// A share id from an id or a link (`…/s/<id>`, `…/s/<id>.png`).
pub fn share_id(s: &str) -> String {
    let s = s.trim().trim_end_matches('/');
    let s = s.rsplit("/s/").next().unwrap_or(s);
    s.trim_end_matches(".png").to_string()
}

pub async fn shares(api: &Api, json: bool, cmd: SharesCmd) -> anyhow::Result<()> {
    match cmd {
        SharesCmd::List { limit } => {
            let v = api
                .get(&format!(
                    "/community/owner/shares?limit={}",
                    limit.clamp(1, 500)
                ))
                .await?;
            print(json, &v, print_shares);
        }
        SharesCmd::Rm { id } => {
            let id = share_id(&id);
            let v = api
                .post(&format!("/community/owner/shares/{id}/delete"), json!({}))
                .await?;
            print(json, &v, |_| println!("Share {id} taken down."));
        }
    }
    Ok(())
}

/// Text for a terminal: no control characters, never a spreadsheet formula.
pub fn plain(v: &Value) -> String {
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

/// A time in milliseconds as `YYYY-MM-DD HH:MM UTC` (no time crate).
pub fn utc(v: &Value) -> String {
    let Some(ms) = v.as_i64() else {
        return "-".into();
    };
    let t = ms.div_euclid(1000);
    let (days, secs) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // Civil from days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        secs / 3600,
        secs % 3600 / 60
    )
}

pub fn print_shares(v: &Value) {
    let list = v["shares"].as_array().cloned().unwrap_or_default();
    if list.is_empty() {
        println!("No shared answers.");
        return;
    }
    println!("{:<22}  {:<20}  {:<10}  question", "id", "made", "wallet");
    for s in list {
        let q: String = plain(&s["question"]).chars().take(70).collect();
        println!(
            "{:<22}  {:<20}  {:<10}  {q}",
            plain(&s["id"]),
            utc(&s["created_at"]),
            plain(&s["wallet"])
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_come_from_ids_or_links() {
        assert_eq!(share_id("AbCdEfGhIjKlMnOpQrStUv"), "AbCdEfGhIjKlMnOpQrStUv");
        assert_eq!(
            share_id("https://pump-matrioshka.metavert.io/s/AbCdEfGhIjKlMnOpQrStUv"),
            "AbCdEfGhIjKlMnOpQrStUv"
        );
        assert_eq!(
            share_id("/s/AbCdEfGhIjKlMnOpQrStUv.png"),
            "AbCdEfGhIjKlMnOpQrStUv"
        );
    }

    #[test]
    fn the_list_prints_in_any_shape_without_escapes() {
        print_shares(&json!({"shares": [
            {"id": "AbCdEfGhIjKlMnOpQrStUv", "created_at": 1797600000000_i64, "wallet": "G4cT…Rh",
             "question": "=HYPERLINK(\"x\") \u{1b}[2J how many died?"}
        ]}));
        print_shares(&json!({}));
        assert_eq!(plain(&json!("=1+1")), "'=1+1");
        assert_eq!(plain(&json!("\u{1b}[31mred")), "[31mred");
        assert_eq!(utc(&json!(1797600000000_i64)), "2026-12-18 13:20 UTC");
    }
}
