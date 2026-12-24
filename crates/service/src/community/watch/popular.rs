//! What staked holders ask about most today:
//! from Ask's lookup log, the coins and the kinds of question that at least
//! [`MIN_WALLETS`] distinct staked wallets asked about since 00:00 UTC.
//! Never a wallet, never a question's words: only the coin (its name through
//! the name filter), the kind of question and how many wallets.
//!
//! A wallet counts when its allowance that day was above zero and it had at
//! least `community.min_hold_to_watch` staked (as Ask's question signal
//! counts it): held tokens alone, the site's own wallets and the demo bot
//! never do. Counted every [`TTL`] at most (`GET /api/community/asked-today`,
//! the Brain Cam's panel, Ask's suggestions).

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use chrono::{DateTime, Utc};
use mb_store::community_watch as store;
use serde_json::{Value, json};

use super::{coin_name, shown_symbol};
use crate::Service;
use crate::community::Community;

pub const FORMAT: &str = "mb-asked/1";
/// Distinct staked wallets a coin or a kind needs before it is shown.
pub const MIN_WALLETS: usize = 5;
/// How long a count is reused.
pub const TTL: Duration = Duration::from_secs(300);
/// The most coins and kinds shown.
pub const SHOWN: usize = 5;
/// Staked wallets a coin needs before Ask suggests a question about it
/// (a higher bar than being listed: threat model TM-66).
pub const SUGGEST_COIN_MIN: u64 = 10;

/// How many wallets, rounded down to a step (5, 10, 20, 50, 100, …), so a
/// few colluding stakers can't learn whether one more asked (TM-66); the
/// pages say "N+".
pub fn rounded(n: usize) -> u64 {
    const STEPS: [u64; 8] = [5, 10, 20, 50, 100, 200, 500, 1000];
    STEPS
        .iter()
        .rev()
        .copied()
        .find(|s| n as u64 >= *s)
        .unwrap_or(0)
}

/// A kind of question, by the lookups that answer it.
pub struct Kind {
    pub id: &'static str,
    pub label: &'static str,
    pub tools: &'static [&'static str],
    /// A question to suggest in Ask (none when one needs a coin named).
    pub ask: Option<&'static str>,
}

pub const KINDS: &[Kind] = &[
    Kind {
        id: "coin",
        label: "Facts about a coin",
        tools: &["coin", "check_coin", "find_coin"],
        ask: None,
    },
    Kind {
        id: "graduates",
        label: "Today's graduates",
        tools: &["today", "graduation_report", "graduate_movers"],
        ask: Some("How many of today's PumpSwap graduates are already dead?"),
    },
    Kind {
        id: "emptied",
        label: "Emptied and faked pools",
        tools: &["emptied_pools", "filled_pools"],
        ask: Some("Show me today's rugs."),
    },
    Kind {
        id: "prices",
        label: "Prices",
        tools: &[
            "sol_price",
            "price_history",
            "token_price",
            "compare_prices",
        ],
        ask: Some("How has SOL moved in the last 5 hours?"),
    },
    Kind {
        id: "checks",
        label: "The brain's checks",
        tools: &["screen_scorecard", "receipts"],
        ask: Some("Does the brain's safety check actually work?"),
    },
    Kind {
        id: "origins",
        label: "Who's behind a coin",
        tools: &["coin_origins", "creator_record", "wallet_record"],
        ask: None,
    },
    Kind {
        id: "bags",
        label: "Their own coins",
        tools: &["my_bags", "my_trades"],
        ask: Some("Roast my bags."),
    },
    Kind {
        id: "flow",
        label: "Buying and selling",
        tools: &["trade_flow"],
        ask: None,
    },
    Kind {
        id: "base_rates",
        label: "What usually happens to coins like this",
        tools: &["base_rates"],
        ask: None,
    },
    Kind {
        id: "exit",
        label: "What selling would return",
        tools: &["exit_math"],
        ask: None,
    },
    Kind {
        id: "research",
        label: "Research and the vote",
        tools: &["research", "vote", "research_question"],
        ask: Some("What is the brain researching this round?"),
    },
];

/// The kind a lookup belongs to (none for the general ones).
pub fn kind_of(tool: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.tools.contains(&tool))
}

/// The counts from (key, wallet) pairs: each key with at least `min`
/// distinct wallets, the most first (ties by key).
pub fn tally(pairs: &[(String, String)], min: usize) -> Vec<(String, usize)> {
    let mut by: HashMap<&str, HashSet<&str>> = HashMap::new();
    for (k, w) in pairs {
        by.entry(k.as_str()).or_default().insert(w.as_str());
    }
    let mut out: Vec<(String, usize)> = by
        .into_iter()
        .filter(|(_, w)| w.len() >= min)
        .map(|(k, w)| (k.to_string(), w.len()))
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// The question a coin's chip asks.
pub fn coin_question(name: &str) -> String {
    if name.starts_with('$') {
        format!("What's happened to {name} since it graduated?")
    } else {
        "What's happened to this coin since it graduated?".into()
    }
}

/// Today's counts, from the stored asks.
pub async fn compute(svc: &Service, c: &Community, now: DateTime<Utc>) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let st = crate::settings::load(pg).await?;
    let min_staked = st.f64("community.min_hold_to_watch").max(0.0);
    let day = now.date_naive();
    let since = day.and_hms_opt(0, 0, 0).map(|d| d.and_utc()).unwrap_or(now);
    let (coin_pairs, tool_pairs) = store::asked_since(pg, since, day, min_staked).await?;
    // Coins: each address resolved to its pool (a mint and its pool are one
    // coin); MATRIOSHKA's own never.
    let ours: HashSet<String> = crate::community::kept_out_pools_for(pg, Some(&c.cfg.mint))
        .await?
        .into_iter()
        .chain(c.own_addresses())
        .collect();
    let addresses: Vec<String> = coin_pairs
        .iter()
        .map(|(a, _)| a.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let named: HashMap<String, (String, String, Option<String>)> =
        store::coins_named(pg, &addresses)
            .await?
            .into_iter()
            .map(|(a, pool, mint, sym)| (a, (pool, mint, sym)))
            .collect();
    let by_pool: Vec<(String, String)> = coin_pairs
        .iter()
        .filter_map(|(a, w)| named.get(a).map(|(pool, _, _)| (pool.clone(), w.clone())))
        .filter(|(pool, _)| !ours.contains(pool))
        .collect();
    let coins: Vec<Value> = tally(&by_pool, MIN_WALLETS)
        .into_iter()
        .take(SHOWN)
        .filter_map(|(pool, n)| {
            let (_, mint, sym) = named.values().find(|(p, _, _)| *p == pool)?;
            if ours.contains(mint) {
                return None;
            }
            let name = coin_name(sym.as_deref(), &pool);
            Some(
                json!({"pool": pool, "mint": mint, "symbol": shown_symbol(sym.as_deref()),
                        "name": name, "wallets": rounded(n), "ask": coin_question(&name), "about": pool}),
            )
        })
        .collect();
    let by_kind: Vec<(String, String)> = tool_pairs
        .iter()
        .filter_map(|(t, w)| kind_of(t).map(|k| (k.id.to_string(), w.clone())))
        .collect();
    let kinds: Vec<Value> = tally(&by_kind, MIN_WALLETS)
        .into_iter()
        .take(SHOWN)
        .filter_map(|(id, n)| {
            let k = KINDS.iter().find(|k| k.id == id)?;
            Some(json!({"kind": k.id, "label": k.label, "wallets": rounded(n), "ask": k.ask}))
        })
        .collect();
    Ok(json!({
        "format": FORMAT,
        "day": day.to_string(),
        "min_wallets": MIN_WALLETS,
        "coins": coins,
        "kinds": kinds,
        "at": now.timestamp_millis(),
    }))
}

/// Today's counts, reused for [`TTL`] (a stale count is served while it is
/// counted again). `None` when it can't be counted.
pub async fn today(svc: &Service, c: &std::sync::Arc<Community>) -> Option<Value> {
    let (svc2, c2) = (svc.clone(), c.clone());
    crate::community::ask::cached(&c.watch.popular, TTL, move || async move {
        let now = c2.now();
        compute(&svc2, &c2, now).await
    })
    .await
}

/// Ask's overview's hook: what staked holders ask about most today, as
/// suggestions (none while Ask is off or nothing reaches the threshold).
pub async fn for_ask(svc: &Service, c: &std::sync::Arc<Community>, off: bool) -> Vec<Value> {
    if off {
        return vec![];
    }
    today(svc, c)
        .await
        .map(|v| suggestions(&v, 3))
        .unwrap_or_default()
}

/// The suggestions Ask's panel shows from today's counts: a coin's question
/// (with the coin as its subject) or a kind's, at most `n`.
pub fn suggestions(v: &Value, n: usize) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    for c in v["coins"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["wallets"].as_u64().unwrap_or(0) >= SUGGEST_COIN_MIN)
    {
        out.push(json!({"text": c["ask"], "about": c["about"], "label": c["name"], "wallets": c["wallets"]}));
    }
    for k in v["kinds"].as_array().into_iter().flatten() {
        if let Some(q) = k["ask"].as_str() {
            out.push(
                json!({"text": q, "about": null, "label": k["label"], "wallets": k["wallets"]}),
            );
        }
    }
    out.truncate(n);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn only_what_five_wallets_asked_shows_and_each_wallet_counts_once() {
        let mut p = vec![];
        for w in ["a", "b", "c", "d", "e"] {
            p.push(("pool1", w));
        }
        // The same wallet many times is one.
        for _ in 0..10 {
            p.push(("pool2", "a"));
        }
        for w in ["b", "c", "d"] {
            p.push(("pool2", w));
        }
        for w in ["a", "b", "c", "d", "e", "f"] {
            p.push(("pool3", w));
        }
        let t = tally(&pairs(&p), MIN_WALLETS);
        assert_eq!(t, vec![("pool3".into(), 6), ("pool1".into(), 5)]);
        assert!(tally(&pairs(&p), 7).is_empty());
    }

    #[test]
    fn lookups_group_into_kinds() {
        assert_eq!(kind_of("price_history").unwrap().id, "prices");
        assert_eq!(kind_of("emptied_pools").unwrap().id, "emptied");
        assert_eq!(kind_of("my_bags").unwrap().id, "bags");
        assert!(kind_of("capabilities").is_none());
        assert!(kind_of("query").is_none());
        // Every lookup in one kind at most.
        let mut seen = HashSet::new();
        for k in KINDS {
            for t in k.tools {
                assert!(seen.insert(*t), "{t} twice");
            }
        }
        assert_eq!(
            coin_question("$FOO"),
            "What's happened to $FOO since it graduated?"
        );
        assert_eq!(
            coin_question("The pool 51BD…78"),
            "What's happened to this coin since it graduated?"
        );
    }

    /// Counts are shown rounded down to a step, and a coin is suggested
    /// in Ask only from 10 wallets (TM-66).
    #[test]
    fn counts_are_rounded_and_coin_suggestions_need_more_wallets() {
        assert_eq!(
            [4, 5, 9, 10, 19, 20, 73, 5000].map(rounded),
            [0, 5, 5, 10, 10, 20, 50, 1000]
        );
        let v = json!({
            "coins": [{"ask": "What's happened to $FOO since it graduated?", "about": "P", "name": "$FOO", "wallets": 5}],
            "kinds": [],
        });
        assert!(
            suggestions(&v, 4).is_empty(),
            "5 wallets: listed, not suggested"
        );
    }

    #[test]
    fn suggestions_come_from_coins_then_kinds_with_a_question() {
        let v = json!({
            "coins": [{"ask": "What's happened to $FOO since it graduated?", "about": "P", "name": "$FOO", "wallets": 10}],
            "kinds": [{"label": "Prices", "ask": "How has SOL moved in the last 5 hours?", "wallets": 5},
                      {"label": "Facts about a coin", "ask": null, "wallets": 9}],
        });
        let s = suggestions(&v, 4);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0]["about"], "P");
        assert_eq!(s[1]["about"], Value::Null);
        assert_eq!(suggestions(&v, 1).len(), 1);
    }
}
