//! `mb alerts list [--days N]` and `mb alerts rm <id>` (owner): the live
//! alerts (a pool that lost most of its SOL within minutes) with their posts
//! to Telegram and X and the channels' state, and taking one down: off the
//! site, and each of its posts deleted where the channel allows it.
//! `mb alerts rm post:<id>` takes down a single post (a Brain Brief's).

use clap::Subcommand;
use serde_json::{Value, json};

use crate::share::{plain, utc};
use crate::{Api, print};

#[derive(Subcommand, Debug, PartialEq)]
pub enum AlertsCmd {
    /// Alerts and posts over the last days, and each channel's state.
    List {
        #[arg(long, default_value_t = 7)]
        days: i64,
    },
    /// Takes an alert down (its id), or one post (`post:<id>`).
    Rm { id: String },
}

/// What `rm` takes down.
#[derive(Debug, PartialEq)]
pub enum Target {
    Alert(i64),
    Post(i64),
}

pub fn target(s: &str) -> anyhow::Result<Target> {
    let s = s.trim();
    let (post, n) = match s.strip_prefix("post:") {
        Some(n) => (true, n),
        None => (false, s),
    };
    let id: i64 = n
        .parse()
        .map_err(|_| anyhow::anyhow!("{s:?}: an alert's id (a number) or post:<id>"))?;
    Ok(if post {
        Target::Post(id)
    } else {
        Target::Alert(id)
    })
}

pub async fn alerts(api: &Api, json: bool, cmd: AlertsCmd) -> anyhow::Result<()> {
    match cmd {
        AlertsCmd::List { days } => {
            let v = api
                .get(&format!(
                    "/community/owner/alerts?days={}",
                    days.clamp(1, 90)
                ))
                .await?;
            print(json, &v, print_alerts);
        }
        AlertsCmd::Rm { id } => {
            let v = match target(&id)? {
                Target::Alert(n) => {
                    api.post(&format!("/community/owner/alerts/{n}/delete"), json!({}))
                        .await?
                }
                Target::Post(n) => {
                    api.post(&format!("/community/owner/posts/{n}/delete"), json!({}))
                        .await?
                }
            };
            print(json, &v, print_removed);
        }
    }
    Ok(())
}

fn post_line(p: &Value) -> String {
    let mut s = format!(
        "{} {} {}",
        plain(&p["channel"]),
        plain(&p["state"]),
        plain(&p["remote_id"])
    );
    if let Some(e) = p["error"].as_str() {
        s.push_str(&format!(" ({})", plain(&json!(e))));
    }
    format!("post:{} {s}", p["id"])
}

/// The posting line: off until the owner turns it on, whatever keys are set.
pub fn posting_line(v: &Value) -> Option<String> {
    match v["posting"]["on"].as_bool()? {
        true => Some("POSTING on: each channel with its keys posts, within its caps".into()),
        false => Some(format!(
            "POSTING off: nothing is posted, even to a channel with its keys. Turn it on with `{}`",
            v["posting"]["turn_on"]
                .as_str()
                .map(|s| plain(&json!(s)))
                .unwrap_or_else(|| "mb settings set community.social.post true".into())
        )),
    }
}

/// The Telegram bot's polling and last problem, with what a 401 or 409
/// means (threat model TM-64).
pub fn bot_line(v: &Value) -> Option<String> {
    let b = v.get("bot")?;
    let mut l = format!(
        "bot       {}",
        if b["polling"] == true {
            "polling"
        } else {
            "not polling"
        }
    );
    if let Some(e) = b["last_error"].as_object() {
        l.push_str(&format!(
            "; last problem {} ({}): {}",
            utc(&e["at"]),
            e["status"],
            plain(&e["words"])
        ));
        if let Some(f) = e.get("flag").and_then(Value::as_str) {
            l.push_str(&format!("\n            {}", plain(&json!(f))));
        }
    }
    Some(l)
}

pub fn print_alerts(v: &Value) {
    if let Some(l) = posting_line(v) {
        println!("{l}\n");
    }
    println!("CHANNELS");
    for c in v["channels"].as_array().into_iter().flatten() {
        println!(
            "  {:<9} {}  ({} in the last hour of {}, {} today of {})",
            plain(&c["name"]),
            plain(&c["state"]),
            c["last_hour"],
            c["per_hour"],
            c["today"],
            c["per_day"]
        );
    }
    if let Some(l) = bot_line(v) {
        println!("  {l}");
    }
    println!("\nALERTS, last {} days", v["days"]);
    let list = v["alerts"].as_array().cloned().unwrap_or_default();
    if list.is_empty() {
        println!("  none");
    }
    for a in &list {
        let gone = if a["removed_at"].is_null() {
            ""
        } else {
            " [taken down]"
        };
        println!(
            "  #{} {}  {}{gone}",
            a["id"],
            utc(&a["at"]),
            plain(&a["words"])
        );
        for p in a["posts"].as_array().into_iter().flatten() {
            println!("      {}", post_line(p));
        }
    }
    let briefs: Vec<&Value> = v["posts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["kind"] == "brief")
        .collect();
    if !briefs.is_empty() {
        println!("\nBRAIN BRIEF POSTS");
        for p in briefs {
            println!("  {} {}  {}", utc(&p["at"]), plain(&p["ref"]), post_line(p));
        }
    }
    // The demo bot's answers in the official chat (and any other kind).
    let others: Vec<&Value> = v["posts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["kind"] != "brief" && p["kind"] != "alert")
        .collect();
    if !others.is_empty() {
        println!("\nOTHER POSTS (the demo bot's answers)");
        for p in others {
            let first = p["text"]
                .as_str()
                .unwrap_or("")
                .lines()
                .next()
                .unwrap_or("");
            println!(
                "  {} {} {}  {}  {}",
                utc(&p["at"]),
                plain(&p["kind"]),
                plain(&p["ref"]),
                post_line(p),
                plain(&json!(first))
            );
        }
    }
}

pub fn print_removed(v: &Value) {
    if let Some(posts) = v["posts"].as_array() {
        println!("Alert taken down.");
        for p in posts {
            println!(
                "  post:{} on {}: {}",
                p["id"],
                plain(&p["channel"]),
                if p["removed"] == true {
                    "deleted".to_string()
                } else {
                    format!("not deleted: {}", plain(&p["why"]))
                }
            );
        }
    } else {
        println!(
            "post:{} on {}: {}",
            v["id"],
            plain(&v["channel"]),
            if v["removed"] == true {
                "deleted".to_string()
            } else {
                format!("not deleted: {}", plain(&v["why"]))
            }
        );
        // A demo post's share card goes with it (threat model TM-62).
        match v["share_removed"].as_bool() {
            Some(true) => println!("  its share card: deleted"),
            Some(false) => println!("  its share card: none to delete"),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rm_takes_an_alert_or_a_post() {
        assert_eq!(target("12").unwrap(), Target::Alert(12));
        assert_eq!(target("post:7").unwrap(), Target::Post(7));
        assert!(target("x").is_err() && target("post:").is_err());
    }

    /// TM-64: the bot's polling and its last problem, a 409 said in words.
    #[test]
    fn the_bot_line_says_a_stolen_key_may_be_why() {
        assert_eq!(bot_line(&json!({})), None);
        assert_eq!(
            bot_line(&json!({"bot": {"polling": true, "last_error": null}})).as_deref(),
            Some("bot       polling")
        );
        let l = bot_line(&json!({"bot": {"polling": false, "last_error": {
            "at": 1797600000000_i64, "status": 409, "words": "Conflict\u{1b}[2J",
            "flag": "Telegram says something else is reading the bot's messages."}}}))
        .unwrap();
        assert!(l.starts_with("bot       not polling; last problem "), "{l}");
        assert!(
            l.contains("(409)") && l.contains("something else is reading"),
            "{l}"
        );
        assert!(!l.contains('\u{1b}'), "{l}");
    }

    #[test]
    fn the_lists_print_in_any_shape() {
        print_alerts(&json!({
            "days": 7,
            "channels": [{"name": "telegram", "state": "off: needs TELEGRAM_BOT_TOKEN, TELEGRAM_CHAT_ID", "last_hour": 0, "today": 0, "per_hour": 6, "per_day": 40}],
            "alerts": [{"id": 3, "at": 1797600000000_i64, "words": "$USQR's pool lost 99% of its SOL in 4 minutes: 5,066 → 0.4 SOL",
                        "removed_at": null, "posts": [{"id": 9, "channel": "x", "state": "sent", "remote_id": "190", "error": null}]}],
            "posts": [{"id": 10, "kind": "brief", "ref": "2026-12-18", "at": 1797600000000_i64, "channel": "telegram", "state": "failed", "remote_id": null, "error": "=evil\u{1b}[2J"},
                      {"id": 11, "kind": "demo", "ref": "4", "at": 1797600000000_i64, "channel": "telegram", "state": "sent", "remote_id": "702", "error": null,
                       "text": "Show me today's rugs.\nThe answer: https://x/s/abc"}],
        }));
        print_alerts(&json!({}));
        assert_eq!(posting_line(&json!({})), None);
        print_removed(
            &json!({"removed": true, "posts": [{"id": 9, "channel": "x", "removed": false, "why": "refused"}]}),
        );
        print_removed(&json!({"id": 10, "channel": "telegram", "removed": true}));
    }

    /// Posting off says so, and how to turn it on (review F17).
    #[test]
    fn posting_off_is_said_with_how_to_turn_it_on() {
        let v = json!({"posting": {"on": false, "setting": "community.social.post",
                                   "turn_on": "mb settings set community.social.post true"},
                       "channels": [{"name": "telegram", "state": "off: posting is turned off (owner setting community.social.post); turn it on with `mb settings set community.social.post true`"}]});
        let l = posting_line(&v).unwrap();
        assert!(l.starts_with("POSTING off"), "{l}");
        assert!(
            l.contains("mb settings set community.social.post true"),
            "{l}"
        );
        print_alerts(&v);
        assert!(
            posting_line(&json!({"posting": {"on": true}}))
                .unwrap()
                .starts_with("POSTING on")
        );
    }
}
