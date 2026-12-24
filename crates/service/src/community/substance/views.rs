//! The substance check's JSON:
//!
//! - A coin ([`coin`], `mb-substance/1`): `{mint, class, words, repo,
//!   checked_at, evidence}` (the contract the surfaces builds to) plus its label,
//!   what the class means, the fee sharing, the model's reading (its enums
//!   and its checked line), the website and the sources. `class` is null
//!   until the coin is checked.
//! - Per class ([`classes`], `mb-substance-classes/1`) for a tag or Pump
//!   overall: `{slug, classes: [{class, coins, graduated, alive_1h,
//!   alive_24h}]}` plus survival in full (known counts, dying, dead, 7 days),
//!   participation, the coins not checked yet and the words.
//! - The overview ([`overview`]): Pump overall per class and per big
//!   narrative ("crossed with narratives").
//! - On the narratives' own answers (hooks in `narratives::http`):
//!   the ranking's narratives each carry their coins by class
//!   ([`ranking`], the index's code-backed filter in one read) and a
//!   narrative's coins their class ([`tag_coins`]).
//!
//! Wallets never appear (fee accounts are program addresses, shown short);
//! repo names and logins come from GitHub (checked against its rules) and
//! pass the name filter like every answer (`names::json_layer`).

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use mb_store::community_narratives as narr;
use mb_store::community_substance::{self as store, ClassStats, Substance};
use serde_json::{Value, json};

use super::check::{Facts, sol_words};
use super::{CLASSES, FORMAT, FORMAT_CLASSES, class_about, class_label};
use crate::Service;
use crate::community::names;

/// The coin's JSON from its stored check.
pub fn coin_json(s: &Substance) -> Value {
    let f: Facts = serde_json::from_value(s.facts.clone()).unwrap_or_default();
    let done = s.state == "done";
    let class = if done { s.class.clone() } else { None };
    let repo = f.repo.as_ref().map(|r| {
        json!({
            "url": r.url,
            "owner": r.owner,
            "name": r.full_name.split_once('/').map(|x| x.1).unwrap_or(""),
            "full_name": r.full_name,
            "created_at": r.created_at,
            "pushed_at": r.pushed_at,
            "commits": r.commits_before,
            "commits_capped": r.commits_capped,
            "commit_days": r.commit_days_before,
            "weeks_active": r.weeks_active_before,
            "contributors": r.contributors_before,
            "two_way": r.two_way.is_some(),
            "two_way_by": r.two_way,
            "names_mint_in": r.names_mint_in,
            "names_ticker": r.names_ticker,
            "homepage_is_site": r.homepage_is_site,
            "stars": r.stars,
            "forks": r.forks,
            "fork_of": r.fork_of,
            "copy": r.copy,
            "clones_of": r.clones_of,
            "has_code": r.has_code,
            "source_files": r.source_files,
            "files": r.files,
            "whole_tree": r.whole_tree,
            "language": r.language,
            "predates_days": r.predates_days,
            "activity": r.activity,
            "older_accounts": r.older_accounts,
            "outside_issues": r.outside_issues_before,
            "outside_prs": r.outside_prs_before,
            "accounts": r.accounts.iter().map(|a| json!({
                "login": a.login, "created_at": a.created_at, "age_days": a.age_days,
                "url": format!("https://github.com/{}", a.login),
            })).collect::<Vec<_>>(),
            "found_in": r.found_in,
            "aimed_at_ai": r.aimed_at_ai,
        })
    });
    let fee = f.fee.as_ref().map(|fee| {
        json!({
            "config": fee.config,
            "url": format!("https://solscan.io/account/{}", fee.config),
            "active": fee.active,
            "locked": fee.locked,
            "shares": fee.shares.iter().map(|sh| json!({
                "account": crate::community::short_wallet(&sh.account),
                // A GitHub fee account is the program's, not a person's
                // wallet: linked. A wallet is only ever shown short.
                "url": sh.github.as_ref().map(|_| format!("https://solscan.io/account/{}", sh.account)),
                "share_pct": sh.share_pct,
                "github": sh.github.as_ref().map(|g| json!({
                    "user_id": g.user_id,
                    "login": g.login,
                    "url": g.login.as_ref().map(|l| format!("https://github.com/{l}")),
                    "claimed_sol": g.claimed_sol,
                    "claimed_words": format!("{} SOL", sol_words(g.claimed_sol)),
                    "last_claimed": g.last_claimed,
                    "coins_seen": g.coins_seen,
                    "owns_repo": g.owns_repo,
                    "commits_to_repo": g.commits_to_repo,
                })),
            })).collect::<Vec<_>>(),
        })
    });
    let model = s.verdict.as_ref().map(|v| {
        json!({"matches": v["matches"], "template": v["template"], "copy_said": v["copy_said"],
               "copy_of": v["copy_of"], "what_it_is": v["what_it_is"], "confidence": v["confidence"]})
    });
    let has = |k: &str| {
        s.evidence.as_array().is_some_and(|a| {
            a.iter()
                .any(|e| e["kind"].as_str().is_some_and(|x| x.starts_with(k)))
        })
    };
    let mut sources = vec![];
    if has("github") || has("readme") {
        sources.push("github");
    }
    if has("fee") {
        sources.push("solana");
    }
    json!({
        "format": FORMAT,
        "mint": s.mint,
        "pool": s.pool,
        "state": s.state,
        "class": class,
        "label": class.as_deref().map(class_label),
        "about": class.as_deref().map(class_about),
        "words": if done {
            s.words.clone()
        } else {
            "The brain's check of this coin didn't finish; it is tried again later.".to_string()
        },
        "claims_software": f.claims_software,
        "links": f.links,
        "repo": repo,
        "fee_sharing": fee,
        "model": model,
        "website": f.website,
        "website_read": f.website_read,
        "x_bio": f.x_bio,
        "checked_at": s.checked_at.timestamp_millis(),
        "next_at": s.next_at.map(|t| t.timestamp_millis()),
        "checks": s.checks,
        "evidence": s.evidence,
        "sources": sources,
    })
}

/// What a coin that hasn't been checked says.
pub fn unchecked(mint: &str) -> Value {
    json!({
        "format": FORMAT, "mint": mint, "state": "pending", "class": null, "label": null,
        "about": null,
        "words": "Not checked yet: the brain checks coins with real trading once it has read what they're about, newest first.",
        "repo": null, "fee_sharing": null, "model": null, "checked_at": null, "evidence": [],
        "sources": [],
    })
}

/// A coin's substance (by mint): its check, or "not checked yet" when its
/// narrative was read; `None` when the brain doesn't know it.
pub async fn coin(svc: &Service, mint: &str) -> anyhow::Result<Option<Value>> {
    let pg = &svc.store.pg;
    if let Some(s) = store::get(pg, mint).await? {
        return Ok(Some(coin_json(&s)));
    }
    if store::narrative_read(pg, mint).await? {
        return Ok(Some(unchecked(mint)));
    }
    Ok(None)
}

fn pct(n: i32, of: i32) -> Value {
    if of > 0 {
        json!(((n as f64 / of as f64) * 1000.0).round() / 10.0)
    } else {
        Value::Null
    }
}

/// One class's numbers.
pub fn class_json(c: &ClassStats) -> Value {
    let k1 = c.alive_1h + c.dying_1h + c.dead_1h;
    let k24 = c.alive_24h + c.dying_24h + c.dead_24h;
    let k7 = c.alive_7d + c.dying_7d + c.dead_7d;
    json!({
        "class": c.class,
        "label": class_label(&c.class),
        "coins": c.coins,
        "graduated": c.graduated,
        "alive_1h": c.alive_1h,
        "alive_24h": c.alive_24h,
        "dying_1h": c.dying_1h,
        "dead_1h": c.dead_1h,
        "known_1h": k1,
        "alive_1h_pct": pct(c.alive_1h, k1),
        "dying_24h": c.dying_24h,
        "dead_24h": c.dead_24h,
        "known_24h": k24,
        "alive_24h_pct": pct(c.alive_24h, k24),
        "alive_7d": c.alive_7d,
        "known_7d": k7,
        "creators": c.creators,
        "buyers": c.buyers,
        "coins_read": c.coins_read,
        "participation": c.participation,
    })
}

/// Every class in order (zeros for a class with no coins), and the coins
/// not checked yet.
fn ordered(stats: &[ClassStats]) -> (Vec<Value>, i32) {
    let list = CLASSES
        .iter()
        .map(|k| {
            stats
                .iter()
                .find(|s| s.class == *k)
                .cloned()
                .unwrap_or(ClassStats {
                    class: k.to_string(),
                    ..Default::default()
                })
        })
        .map(|s| class_json(&s))
        .collect();
    let unchecked = stats
        .iter()
        .filter(|s| s.class == "unchecked")
        .map(|s| s.coins)
        .sum();
    (list, unchecked)
}

/// "Of 12 coins checked, …", from the numbers (in code).
pub fn class_words(stats: &[ClassStats], what: &str, days: i64) -> String {
    let n = |k: &str| stats.iter().find(|s| s.class == k).map_or(0, |s| s.coins);
    let checked: i32 = CLASSES.iter().map(|k| n(k)).sum();
    let unchecked = n("unchecked");
    if checked == 0 {
        return format!(
            "No coins {what} in the last {days} days have been checked for code yet{}.",
            if unchecked > 0 {
                format!(" ({unchecked} waiting)")
            } else {
                String::new()
            }
        );
    }
    let part = |k: &str, one: &str, many: &str| {
        let c = n(k);
        format!("{c} {}", if c == 1 { one } else { many })
    };
    format!(
        "Of {checked} {} {what} checked in the last {days} days: {}, {}, {} and {}.",
        if checked == 1 { "coin" } else { "coins" },
        part("pure", "is a pure narrative", "are pure narratives"),
        part(
            "claims_no_code",
            "claims software with no code counted",
            "claim software with no code counted"
        ),
        part("code", "links a repo with code", "link a repo with code"),
        part(
            "developer",
            "is named by its project",
            "are named by their projects"
        ),
    )
}

/// Per class over the last `days` (1–90) to `now`: for the tag `slug`, or
/// Pump overall (`None`). `None` when there's no such active tag.
pub async fn classes(
    svc: &Service,
    slug: Option<&str>,
    days: i64,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<Value>> {
    let pg = &svc.store.pg;
    let days = days.clamp(1, 90);
    let from = now - Duration::days(days);
    let tag = match slug {
        Some(s) => match narr::tag(pg, s).await? {
            Some(t) if t.status == "merged" => {
                return Ok(Some(json!({
                    "format": FORMAT_CLASSES, "slug": t.slug, "status": "merged",
                    "merged_into": t.merged_into, "classes": [],
                })));
            }
            Some(t) if t.status == "active" => Some(t),
            _ => return Ok(None),
        },
        None => None,
    };
    let stats = store::class_stats(pg, slug, from, now).await?;
    let pump = if slug.is_some() {
        store::class_stats(pg, None, from, now).await?
    } else {
        stats.clone()
    };
    let (list, unchecked) = ordered(&stats);
    let (pump_list, pump_unchecked) = ordered(&pump);
    let what = match &tag {
        Some(t) => format!("tagged {}", names::shown(&t.label)),
        None => "on Pump".to_string(),
    };
    Ok(Some(json!({
        "format": FORMAT_CLASSES,
        "slug": slug.unwrap_or("pump"),
        "tag": tag.as_ref().map(|t| t.json()),
        "days": days,
        "classes": list,
        "unchecked": unchecked,
        "pump": {"classes": pump_list, "unchecked": pump_unchecked},
        "words": class_words(&stats, &what, days),
        "definitions": CLASSES.iter().map(|k| json!({"class": k, "label": class_label(k), "about": class_about(k)})).collect::<Vec<_>>(),
        "survival": "Alive: 50% or more of the pool's starting SOL kept; dying: 10% to 50%; dead: under 10%. Known: coins whose pool was read at that time.",
        "sources": ["github", "solana"],
    })))
}

/// Pump overall per class, and per big narrative.
pub async fn overview(svc: &Service, days: i64, now: DateTime<Utc>) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let days = days.clamp(1, 90);
    let mut v = classes(svc, None, days, now)
        .await?
        .unwrap_or_else(|| json!({}));
    let by = store::class_stats_by_big(pg, now - Duration::days(days), now).await?;
    let tags = narr::tags(pg, false).await?;
    let mut out = vec![];
    for t in tags.iter().filter(|t| t.kind == "big") {
        let mine: Vec<ClassStats> = by
            .iter()
            .filter(|(s, _)| *s == t.slug)
            .map(|(_, c)| c.clone())
            .collect();
        if mine.is_empty() {
            continue;
        }
        let (list, unchecked) = ordered(&mine);
        out.push(json!({"tag": t.json(), "classes": list, "unchecked": unchecked}));
    }
    v["narratives"] = json!(out);
    Ok(v)
}

// ---- on the narratives' answers ----

/// A tag's coins by class (`checked` counts the four classes, `unchecked`
/// the coins waiting), from `(slug, class, coins)` rows.
pub fn counts_json(rows: &HashMap<String, HashMap<String, i32>>, slug: &str) -> Value {
    let mine = rows.get(slug);
    let n = |k: &str| mine.and_then(|m| m.get(k)).copied().unwrap_or(0);
    let checked: i32 = CLASSES.iter().map(|k| n(k)).sum();
    json!({
        "checked": checked,
        "pure": n("pure"),
        "claims_no_code": n("claims_no_code"),
        "code": n("code"),
        "developer": n("developer"),
        "unchecked": n("unchecked"),
    })
}

/// The narratives' ranking (`mb-narratives/1`, its window `days` back from
/// `now`): each narrative gets `substance`, its coins in that window by
/// class (one read for the whole list). A failed read leaves the ranking as
/// it was (logged).
pub async fn ranking(svc: &Service, v: &mut Value, now: DateTime<Utc>) {
    let days = v["days"].as_i64().unwrap_or(7).clamp(1, 90);
    let rows = match store::tag_class_counts(&svc.store.pg, now - Duration::days(days), now).await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "substance: the ranking's counts failed");
            return;
        }
    };
    let mut by: HashMap<String, HashMap<String, i32>> = HashMap::new();
    for (slug, class, coins) in rows {
        *by.entry(slug).or_default().entry(class).or_default() += coins;
    }
    for n in v
        .get_mut("narratives")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if let Some(slug) = n["tag"]["slug"].as_str().map(String::from) {
            n["substance"] = counts_json(&by, &slug);
        }
    }
}

/// A narrative's page (`mb-narrative/1`): each of its coins whose check is
/// done gets `substance` `{class, label}` (others are left as they were).
/// A failed read leaves the page as it was (logged).
pub async fn tag_coins(svc: &Service, v: &mut Value) {
    // (`get_mut`, never `v["coins"]`: a merged tag's answer has no coins
    // and must not gain the key.)
    let mints: Vec<String> = v
        .get("coins")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| c["mint"].as_str().map(String::from))
        .collect();
    if mints.is_empty() {
        return;
    }
    let classes = match store::classes_of(&svc.store.pg, &mints).await {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "substance: a narrative's coins' classes failed");
            return;
        }
    };
    for c in v
        .get_mut("coins")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if let Some(k) = c["mint"].as_str().and_then(|m| classes.get(m)) {
            c["substance"] = json!({"class": k, "label": class_label(k)});
        }
    }
}

/// One coin's item (a coin check, the Telegram bot's `/check`) by its
/// `mint`: `substance` `{class, label}` once its check is done.
pub async fn coin_class(svc: &Service, v: &mut Value) {
    let Some(mint) = v["mint"].as_str().map(String::from) else {
        return;
    };
    match store::classes_of(&svc.store.pg, std::slice::from_ref(&mint)).await {
        Ok(m) => {
            if let Some(k) = m.get(&mint) {
                v["substance"] = json!({"class": k, "label": class_label(k)});
            }
        }
        Err(e) => tracing::warn!(error = %format!("{e:#}"), "substance: a coin's class failed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(class: &str, coins: i32) -> ClassStats {
        ClassStats {
            class: class.into(),
            coins,
            ..Default::default()
        }
    }

    #[test]
    fn class_words_are_counts_in_plain_words() {
        let w = class_words(
            &[
                s("pure", 5),
                s("claims_no_code", 1),
                s("code", 2),
                s("developer", 0),
                s("unchecked", 3),
            ],
            "tagged AI & agents",
            30,
        );
        assert_eq!(
            w,
            "Of 8 coins tagged AI & agents checked in the last 30 days: 5 are pure narratives, 1 claims software with no code counted, 2 link a repo with code and 0 are named by their projects."
        );
        assert_eq!(
            class_words(&[s("unchecked", 2)], "on Pump", 7),
            "No coins on Pump in the last 7 days have been checked for code yet (2 waiting)."
        );
        let (list, unchecked) = ordered(&[s("code", 2), s("unchecked", 3)]);
        assert_eq!(list.len(), 4);
        assert_eq!(list[0]["class"], "pure");
        assert_eq!(list[0]["coins"], 0);
        assert_eq!(list[2]["coins"], 2);
        assert_eq!(unchecked, 3);
        let mut c = s("code", 4);
        c.alive_1h = 1;
        c.dead_1h = 3;
        let j = class_json(&c);
        assert_eq!(j["known_1h"], 4);
        assert_eq!(j["alive_1h_pct"], 25.0);
        assert_eq!(j["alive_24h_pct"], Value::Null);
    }

    #[test]
    fn a_tags_counts_add_its_four_classes() {
        let mut by: HashMap<String, HashMap<String, i32>> = HashMap::new();
        let m = by.entry("ai".into()).or_default();
        m.insert("code".into(), 2);
        m.insert("pure".into(), 3);
        m.insert("unchecked".into(), 4);
        let j = counts_json(&by, "ai");
        assert_eq!(j["checked"], 5);
        assert_eq!(j["code"], 2);
        assert_eq!(j["developer"], 0);
        assert_eq!(j["unchecked"], 4);
        let none = counts_json(&by, "politics");
        assert_eq!(none["checked"], 0);
        assert_eq!(none["unchecked"], 0);
    }
}
