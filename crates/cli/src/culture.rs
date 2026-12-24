//! `mb culture`: the culture radar.
//! What is trending outside Pump, linked to its narratives, and which
//! outside signals came before Pump's narratives with real participation.
//!
//! - `mb culture status`: each source (on or why not, reads today of its
//!   cap, its last read), today's new and linked trends, the latest memo.
//! - `mb culture trends [--hours 48] [--source S]`: trends with their tags.
//! - `mb culture tag <slug> [--days 30]`: a narrative's outside signals,
//!   Pump's participation by day, the order of events, the sources' records.
//! - `mb culture leads`: which sources' signals came before Pump (the
//!   latest daily run).
//! - `mb culture memos [--limit 10]`: the research memos, newest first.
//! - `mb culture emerging [--days 14]`: new clusters of coins with their
//!   phenomenon and order of events.
//! - `mb culture read <source> [--tag <slug>]` (owner): one read now,
//!   within its daily cap (a list; GDELT's and Wikipedia's series for a tag).
//! - `mb culture run` (owner): the order of events and which signals lead,
//!   computed now.
//! - `mb culture hide --trend <id> | --phenomenon <slug> [--show]` (owner):
//!   hide an outside trend or a narrative's phenomenon line from every page
//!   and from the radar's numbers (a title can name a person in the news),
//!   or show it again.

use clap::Subcommand;
use serde_json::{Value, json};

use crate::share::{plain, utc};
use crate::{Api, print};

#[derive(Subcommand, Debug, PartialEq)]
pub enum CultureCmd {
    /// Each source, today's counts, the latest memo.
    Status,
    /// Trends seen recently, with their tags.
    Trends {
        #[arg(long, default_value_t = 48)]
        hours: i64,
        #[arg(long)]
        source: Option<String>,
    },
    /// A narrative's outside signals, Pump by day and the order of events.
    Tag {
        slug: String,
        #[arg(long, default_value_t = 30)]
        days: i64,
    },
    /// Which sources' signals came before Pump (the latest run).
    Leads,
    /// The research memos.
    Memos {
        #[arg(long, default_value_t = 10)]
        limit: i64,
    },
    /// New clusters of coins with their phenomenon.
    Emerging {
        #[arg(long, default_value_t = 14)]
        days: i64,
    },
    /// One read now (owner), within the source's daily cap.
    Read {
        source: String,
        /// A tag, for GDELT's or Wikipedia's series.
        #[arg(long)]
        tag: Option<String>,
    },
    /// The order of events and which signals lead, now (owner).
    Run,
    /// Hide (or show again) a trend or a narrative's phenomenon line (owner).
    Hide {
        #[arg(
            long,
            conflicts_with = "phenomenon",
            required_unless_present = "phenomenon"
        )]
        trend: Option<i64>,
        #[arg(long)]
        phenomenon: Option<String>,
        /// Show it again.
        #[arg(long)]
        show: bool,
    },
}

pub async fn culture(api: &Api, json: bool, cmd: CultureCmd) -> anyhow::Result<()> {
    match cmd {
        CultureCmd::Status => {
            let v = api.get("/community/culture").await?;
            print(json, &v, print_status);
        }
        CultureCmd::Trends { hours, source } => {
            let mut path = format!("/community/culture/trends?hours={hours}");
            if let Some(s) = source {
                path.push_str(&format!("&source={s}"));
            }
            let v = api.get(&path).await?;
            print(json, &v, print_trends);
        }
        CultureCmd::Tag { slug, days } => {
            let v = api
                .get(&format!(
                    "/community/narratives/tags/{slug}/culture?days={days}"
                ))
                .await?;
            print(json, &v, print_tag);
        }
        CultureCmd::Leads => {
            let v = api.get("/community/culture").await?;
            print(json, &v["leads"], print_leads);
        }
        CultureCmd::Memos { limit } => {
            let v = api
                .get(&format!("/community/culture/memos?limit={limit}"))
                .await?;
            print(json, &v, |v| {
                for m in v["memos"].as_array().into_iter().flatten() {
                    print_memo(m);
                    println!();
                }
            });
        }
        CultureCmd::Emerging { days } => {
            let v = api
                .get(&format!("/community/culture/emerging?days={days}"))
                .await?;
            print(json, &v, print_emerging);
        }
        CultureCmd::Read { source, tag } => {
            let mut b = json!({"source": source});
            if let Some(t) = tag {
                b["tag"] = json!(t);
            }
            let v = api.post("/community/owner/culture/read", b).await?;
            print(json, &v, |v| {
                if v["ok"] == true {
                    println!(
                        "read: {} items{}",
                        plain(if v["items"].is_null() {
                            &v["points"]
                        } else {
                            &v["items"]
                        }),
                        v["new"]
                            .as_u64()
                            .map(|n| format!(", {n} new"))
                            .unwrap_or_default()
                    );
                } else {
                    println!("not read: {}", plain(&v["why"]));
                }
            });
        }
        CultureCmd::Hide {
            trend,
            phenomenon,
            show,
        } => {
            let b = json!({"trend": trend, "phenomenon": phenomenon, "show": show});
            let v = api.post("/community/owner/culture/hide", b).await?;
            print(json, &v, |v| {
                println!(
                    "{}",
                    if v["hidden"] == true {
                        "hidden"
                    } else {
                        "shown again"
                    }
                )
            });
        }
        CultureCmd::Run => {
            let v = api.post("/community/owner/culture/run", json!({})).await?;
            print(json, &v, |v| {
                println!("orders of events: {}", plain(&v["orders"]));
                if v["run"].is_null() {
                    println!("nothing to judge yet");
                }
                if v["memo"].is_object() {
                    print_memo(&v["memo"]);
                }
            });
        }
    }
    Ok(())
}

fn print_status(v: &Value) {
    println!("SOURCE           ON   TODAY/CAP  LAST READ          ITEMS  NOTE");
    for s in v["sources"].as_array().into_iter().flatten() {
        let note = if s["on"] == true {
            s["last_error"]
                .as_str()
                .filter(|_| s["last_ok_at"] != s["last_at"])
                .map(|e| format!("last read failed: {e}"))
                .unwrap_or_default()
        } else {
            plain(&s["why"])
        };
        println!(
            "{:<16} {:<4} {:>4}/{:<5} {:<18} {:>5}  {note}",
            plain(&s["label"]),
            if s["on"] == true { "yes" } else { "no" },
            s["reads_today"],
            s["cap"],
            utc(&s["last_at"]),
            plain(&s["last_items"]),
        );
    }
    println!(
        "\nToday: {} new trends, {} linked by the model.",
        v["today"]["new_trends"], v["today"]["linked"]
    );
    if v["memo"].is_object() {
        println!();
        print_memo(&v["memo"]);
    }
}

fn print_trends(v: &Value) {
    for t in v["trends"].as_array().into_iter().flatten() {
        let tags: Vec<String> = t["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|x| plain(&x["label"]))
            .collect();
        println!(
            "{:<18} {:<14} {:<60} {} {}  [{}]",
            utc(&t["at"]),
            plain(&t["label"]),
            plain(&t["title"]).chars().take(60).collect::<String>(),
            plain(&t["value"]),
            plain(&t["unit"]),
            tags.join(", ")
        );
    }
}

fn print_tag(v: &Value) {
    println!(
        "{} ({}), the last {} days",
        plain(&v["tag"]["label"]),
        plain(&v["slug"]),
        v["days"]
    );
    if let Some(w) = v["phenomenon"]["words"].as_str() {
        println!("What it is: {}", plain(&json!(w)));
    }
    if let Some(w) = v["order"]["words"].as_str() {
        println!("{}", plain(&json!(w)));
    }
    println!("\nOUTSIDE SIGNALS");
    for s in v["signals"].as_array().into_iter().flatten() {
        if s["kind"] == "series" && s["rise"] != true {
            continue;
        }
        println!(
            "  {:<18} {:<14} {}{}",
            utc(&s["at"]),
            plain(&s["label"]),
            plain(&s["title"]),
            if s["kind"] == "series" {
                " (a rise)"
            } else {
                ""
            }
        );
    }
    println!("\nPUMP BY DAY (coins, graduations, organic buyers)");
    for d in v["pump"].as_array().into_iter().flatten() {
        println!(
            "  {}  {:>3} {:>3} {:>5}",
            plain(&d["day"]),
            d["coins"],
            d["graduations"],
            d["organic_buyers"]
        );
    }
    let srcs = v["sources"].as_array().cloned().unwrap_or_default();
    if !srcs.is_empty() {
        println!("\nSOURCES' RECORDS (came first / judged, usual lead)");
        for s in srcs {
            println!(
                "  {:<14} {}/{}  {}",
                plain(&s["label"]),
                s["hits"],
                s["tries"],
                s["lead_hours"]
                    .as_f64()
                    .map(|h| format!("{h} h"))
                    .unwrap_or_else(|| "-".into())
            );
        }
    }
}

fn print_leads(v: &Value) {
    if v.is_null() {
        println!("No run yet: nothing judged.");
        return;
    }
    println!(
        "Run of {} over {} days (a rise: {} within {} hours)",
        plain(&v["day"]),
        v["window_days"],
        v["rise_participation"],
        v["lead_window_h"]
    );
    for s in v["sources"].as_array().into_iter().flatten() {
        println!("  {}", plain(&s["words"]));
    }
}

fn print_memo(m: &Value) {
    println!("{}  {}", plain(&m["day"]), plain(&m["title"]));
    println!("{}", plain(&m["text"]));
    if let Some(b) = m["ballot"].as_str() {
        println!("\nBallot suggestion: {}", plain(&json!(b)));
    }
}

fn print_emerging(v: &Value) {
    for c in v["clusters"].as_array().into_iter().flatten() {
        println!(
            "{:<24} first coin {}  {} coins, {} creators, {} organic buyers",
            plain(&c["tag"]["label"]),
            utc(&c["first_at"]),
            c["coins"],
            c["creators"],
            c["organic_buyers"]
        );
        if let Some(w) = c["phenomenon"]["words"].as_str() {
            println!("  {}", plain(&json!(w)));
        }
        if let Some(w) = c["order"]["words"].as_str() {
            println!("  {}", plain(&json!(w)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The printers read the routes' shapes (as the integration tests
    /// check them) without panicking on missing or odd fields.
    #[test]
    fn printers_read_the_routes_shapes() {
        let memo = json!({"id": 1, "at": 1766232000000i64, "day": "2026-12-20",
            "title": "Which outside signals came before Pump's narratives (30 days to Dec 20)",
            "text": "How it's counted: …\n\nGoogle Trends: came first 5 of 6 times (83%).", "ballot": "Research: …"});
        print_status(&json!({
            "sources": [
                {"source": "google_trends", "label": "Google Trends", "on": true, "why": null, "cap": 48,
                 "reads_today": 3, "last_at": 1766232000000i64, "last_ok_at": 1766232000000i64, "last_items": 10,
                 "last_error": null},
                {"source": "youtube", "label": "YouTube", "on": false, "why": "needs YOUTUBE_API_KEY", "cap": 48,
                 "reads_today": 0, "last_at": null, "last_ok_at": null, "last_items": null, "last_error": null},
            ],
            "today": {"new_trends": 12, "linked": 9},
            "memo": memo,
        }));
        print_status(&json!({}));
        print_trends(
            &json!({"trends": [{"at": 1766232000000i64, "label": "Bluesky", "title": "=cmd|' /C calc'!A0",
            "value": 544, "unit": "posts", "tags": [{"slug": "politics", "label": "Politics"}]}]}),
        );
        print_tag(&json!({
            "slug": "avengers-doomsday", "days": 30, "tag": {"label": "Avengers Doomsday"},
            "phenomenon": {"words": "The release of the film."},
            "order": {"words": "Culture first: …", "lead_hours": 54.0},
            "signals": [{"kind": "trend", "at": 1766232000000i64, "label": "Bluesky", "title": "Avengers: Doomsday reviews"},
                        {"kind": "series", "rise": true, "at": 1766232000000i64, "label": "Wikipedia", "title": "Wikipedia: Avengers: Doomsday"},
                        {"kind": "series", "rise": false, "at": 1766232000000i64, "label": "Wikipedia", "title": "x"}],
            "pump": [{"day": "2026-12-17", "coins": 3, "graduations": 3, "organic_buyers": 21}],
            "sources": [{"label": "Wikipedia", "hits": 1, "tries": 2, "lead_hours": 66.0}],
        }));
        print_leads(&Value::Null);
        print_leads(
            &json!({"day": "2026-12-20", "window_days": 30, "rise_participation": 20, "lead_window_h": 72,
            "sources": [{"words": "Google Trends: came first 5 of 6 times."}]}),
        );
        print_memo(&memo);
        print_emerging(
            &json!({"clusters": [{"tag": {"label": "Hat Cat"}, "first_at": 1766232000000i64, "coins": 2,
            "creators": 2, "organic_buyers": 25, "phenomenon": null, "order": {"words": "Pump first: …"}}]}),
        );
        // A spreadsheet-formula title is printed defused.
        assert!(plain(&json!("=cmd|' /C calc'!A0")).starts_with('\''));
    }
}
