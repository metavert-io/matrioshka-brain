//! What the narrative pages, their numbers and Ask say about coins the
//! look-back read: plainly that the brain read them later ("looked back on
//! Dec 20"), and for a coin found on chain that the brain wasn't watching
//! when it graduated and that its survival is its pool as read on that day,
//! never at 1 hour, 24 hours or 7 days. Hooks in `narratives::views`:
//!
//! - a coin's narrative ([`mark_coin`]): `looked_back` `{kind, on, words,
//!   later}`;
//! - a tag's page ([`mark_tag`]): each coin's `looked_back` (and a found
//!   coin's name and ticker, which only the look-back has), and per window
//!   (`week`, `month`, `pump_week`, `pump_month`) how many of its coins were
//!   read later, with the found coins' later survival;
//! - the ranking ([`mark_ranking`]): the same per narrative and for Pump.
//!
//! Coin names pass the name filter.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use mb_store::community_backfill::{self as store, Mark, WindowMark};
use mb_store::community_narratives as nstore;
use serde_json::{Value, json};

use super::day_words;
use crate::Service;
use crate::community::names;

fn sol2(x: f64) -> String {
    format!("{x:.2}")
}

/// The words for one coin the look-back read.
pub fn coin_words(m: &Mark) -> String {
    let on = day_words(m.read_at);
    if m.kind != "chain" {
        return format!(
            "Read later: the brain looked back on {on} to read what this coin is about. Its graduation and how it did were recorded at the time."
        );
    }
    let when = m
        .graduated_at
        .map(|t| format!(" ({})", day_words(t)))
        .unwrap_or_default();
    let mut s = format!(
        "Read later: the brain wasn't watching when this coin graduated{when}; it looked back on {on} and found it on chain."
    );
    match (&m.later_state, m.later_sol, m.start_sol, m.later_read_at) {
        (Some(state), Some(sol), Some(start), Some(at)) => s.push_str(&format!(
            " Its survival is its pool as read on {}: {state} ({} of {} SOL), not at 1 hour, 24 hours or 7 days.",
            day_words(at),
            sol2(sol),
            sol2(start)
        )),
        // Read, and its SOL account was gone.
        (Some(state), None, _, Some(at)) => s.push_str(&format!(
            " Its survival is its pool as read on {}: {state} (its pool was gone), not at 1 hour, 24 hours or 7 days.",
            day_words(at)
        )),
        _ => s.push_str(" Its pool hasn't been read yet, so how it did isn't known."),
    }
    s
}

/// One coin's mark as JSON.
pub fn coin_json(m: &Mark) -> Value {
    let later = match (&m.later_state, m.later_read_at) {
        (Some(state), Some(at)) => json!({
            "state": state, "sol": m.later_sol.map(|x| (x * 100.0).round() / 100.0),
            "gone": m.later_sol.is_none(),
            "start_sol": m.start_sol.map(|x| (x * 100.0).round() / 100.0),
            "on": at.date_naive().to_string(),
        }),
        _ => Value::Null,
    };
    json!({
        "kind": m.kind,
        "on": m.read_at.date_naive().to_string(),
        "graduated_on": m.graduated_at.map(|t| t.date_naive().to_string()),
        "words": coin_words(m),
        "later": later,
    })
}

/// A window's mark as JSON (`None`: none of its coins were read later).
pub fn window_json(w: &WindowMark) -> Value {
    let on = w.last_read.map(day_words).unwrap_or_default();
    let known = w.later_alive + w.later_dying + w.later_dead;
    let mut words = format!(
        "{} of these coins were read later (looked back on {on}).",
        w.coins
    );
    if w.chain > 0 {
        words.push_str(&format!(
            " {} of them the brain found on chain after they graduated: their survival is their pools as read on {on} ({} alive, {} dying, {} dead{}), not counted at 1 hour, 24 hours or 7 days.",
            w.chain,
            w.later_alive,
            w.later_dying,
            w.later_dead,
            if w.later_unknown > 0 {
                format!(", {} not read yet", w.later_unknown)
            } else {
                String::new()
            }
        ));
    }
    json!({
        "coins": w.coins,
        "found_on_chain": w.chain,
        "later": {"alive": w.later_alive, "dying": w.later_dying, "dead": w.later_dead,
                  "known": known, "on": w.last_read.map(|t| t.date_naive().to_string())},
        "words": words,
    })
}

/// The marks of a window per tag, and Pump's (the big narratives summed:
/// every coin has one).
async fn window_marks(
    svc: &Service,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<(HashMap<String, WindowMark>, Option<WindowMark>)> {
    let pg = &svc.store.pg;
    let ws = store::window_marks(pg, from, to).await?;
    let bigs: Vec<String> = nstore::tags(pg, false)
        .await?
        .into_iter()
        .filter(|t| t.kind == "big")
        .map(|t| t.slug)
        .collect();
    let mut pump = WindowMark {
        slug: "pump".into(),
        ..Default::default()
    };
    for w in ws.iter().filter(|w| bigs.contains(&w.slug)) {
        pump.coins += w.coins;
        pump.chain += w.chain;
        pump.later_alive += w.later_alive;
        pump.later_dying += w.later_dying;
        pump.later_dead += w.later_dead;
        pump.later_unknown += w.later_unknown;
        pump.first_read = match (pump.first_read, w.first_read) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        pump.last_read = pump.last_read.max(w.last_read);
    }
    let pump = (pump.coins > 0).then_some(pump);
    Ok((ws.into_iter().map(|w| (w.slug.clone(), w)).collect(), pump))
}

/// A coin's narrative (`mb-coin-narrative/1`): its `looked_back`.
pub async fn mark_coin(svc: &Service, v: &mut Value) -> anyhow::Result<()> {
    let Some(mint) = v["mint"].as_str().map(String::from) else {
        return Ok(());
    };
    if let Some(m) = store::marks(&svc.store.pg, &[mint]).await?.first() {
        v["looked_back"] = coin_json(m);
    }
    Ok(())
}

/// A tag's page (`mb-narrative/1`): its coins' marks and names, its
/// windows' marks.
pub async fn mark_tag(svc: &Service, v: &mut Value, at: DateTime<Utc>) -> anyhow::Result<()> {
    let Some(slug) = v["tag"]["slug"].as_str().map(String::from) else {
        return Ok(());
    };
    let mints: Vec<String> = v["coins"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["mint"].as_str().map(String::from))
        .collect();
    let marks: HashMap<String, Mark> = store::marks(&svc.store.pg, &mints)
        .await?
        .into_iter()
        .map(|m| (m.mint.clone(), m))
        .collect();
    if let Some(coins) = v["coins"].as_array_mut() {
        for c in coins {
            let Some(m) = c["mint"].as_str().and_then(|k| marks.get(k)) else {
                continue;
            };
            c["looked_back"] = coin_json(m);
            if c["symbol"].is_null()
                && let Some(s) = &m.symbol
            {
                c["symbol"] = json!(names::ticker(s).into_owned());
            }
            if c["name"].is_null()
                && let Some(n) = &m.name
            {
                c["name"] = json!(names::shown(n).into_owned());
            }
        }
    }
    for (key, days) in [("week", 7), ("month", 28)] {
        let (ws, pump) = window_marks(svc, at - Duration::days(days), at).await?;
        if let Some(w) = ws.get(&slug) {
            v[key]["looked_back"] = window_json(w);
        }
        if let Some(p) = pump {
            v[format!("pump_{key}")]["looked_back"] = window_json(&p);
        }
    }
    Ok(())
}

/// The ranking (`mb-narratives/1`) over `days`: each narrative's and Pump's
/// marks.
pub async fn mark_ranking(
    svc: &Service,
    v: &mut Value,
    days: i64,
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    let (ws, pump) = window_marks(svc, at - Duration::days(days), at).await?;
    if let Some(list) = v["narratives"].as_array_mut() {
        for n in list {
            if let Some(w) = n["tag"]["slug"].as_str().and_then(|s| ws.get(s)) {
                n["looked_back"] = window_json(w);
            }
        }
    }
    if let Some(p) = pump {
        v["pump"]["looked_back"] = window_json(&p);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn mark(kind: &str) -> Mark {
        Mark {
            mint: "m".into(),
            kind: kind.into(),
            read_at: Utc.with_ymd_and_hms(2026, 12, 20, 9, 0, 0).unwrap(),
            graduated_at: Some(Utc.with_ymd_and_hms(2026, 12, 8, 15, 0, 0).unwrap()),
            symbol: Some("NULLA".into()),
            name: None,
            start_sol: Some(0.795203539),
            later_sol: Some(0.110282772),
            later_state: Some("dying".into()),
            later_read_at: Some(Utc.with_ymd_and_hms(2026, 12, 20, 9, 5, 0).unwrap()),
        }
    }

    #[test]
    fn a_found_coin_says_it_was_read_later_and_how_its_survival_was_read() {
        let w = coin_words(&mark("chain"));
        assert_eq!(
            w,
            "Read later: the brain wasn't watching when this coin graduated (Dec 8); it looked back on Dec 20 and found it on chain. Its survival is its pool as read on Dec 20: dying (0.11 of 0.80 SOL), not at 1 hour, 24 hours or 7 days."
        );
        let v = coin_json(&mark("chain"));
        assert_eq!(v["on"], "2026-12-20");
        assert_eq!(v["later"]["state"], "dying");
        assert_eq!(v["later"]["sol"], 0.11);
        assert_eq!(v["later"]["start_sol"], 0.8);
        let mut unread = mark("chain");
        unread.later_state = None;
        assert!(coin_words(&unread).contains("isn't known"));
        assert!(coin_json(&unread)["later"].is_null());
        let s = coin_words(&mark("stored"));
        assert!(s.contains("looked back on Dec 20") && s.contains("recorded at the time"));
    }

    #[test]
    fn a_found_coin_whose_pool_is_gone_reads_as_dead() {
        let mut gone = mark("chain");
        gone.later_state = Some("dead".into());
        gone.later_sol = None;
        let w = coin_words(&gone);
        assert!(
            w.ends_with(
                "Its survival is its pool as read on Dec 20: dead (its pool was gone), not at 1 hour, 24 hours or 7 days."
            ),
            "{w}"
        );
        assert!(!w.contains("isn't known"), "{w}");
        let v = coin_json(&gone);
        assert_eq!(v["later"]["state"], "dead");
        assert_eq!(v["later"]["gone"], true);
        assert!(v["later"]["sol"].is_null());
        assert_eq!(coin_json(&mark("chain"))["later"]["gone"], false);
    }

    #[test]
    fn a_window_says_how_many_were_read_later() {
        let w = WindowMark {
            slug: "x".into(),
            coins: 12,
            chain: 10,
            later_alive: 3,
            later_dying: 5,
            later_dead: 1,
            later_unknown: 1,
            first_read: Some(Utc.with_ymd_and_hms(2026, 12, 20, 9, 0, 0).unwrap()),
            last_read: Some(Utc.with_ymd_and_hms(2026, 12, 20, 10, 0, 0).unwrap()),
        };
        let v = window_json(&w);
        assert_eq!(v["later"]["known"], 9);
        let words = v["words"].as_str().unwrap();
        assert!(words.starts_with("12 of these coins were read later (looked back on Dec 20)."));
        assert!(
            words.contains("3 alive, 5 dying, 1 dead, 1 not read yet"),
            "{words}"
        );
        assert!(words.contains("not counted at 1 hour, 24 hours or 7 days"));
    }
}
