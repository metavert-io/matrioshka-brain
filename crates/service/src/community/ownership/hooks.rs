//! What other features call (one function each, so they stay apart):
//!
//! - [`as_entities`]: the narratives' participation counts people, not
//!   wallets: wallets one entity holds (the coin's latest map, likely view)
//!   count once.
//! - [`check_rule`] / [`attach_check`]: the coin check's rule "one entity
//!   holds X%" from the coin's latest stored map (no read of its own), with
//!   the verdict reworded by the claims rules (never "passed"; "no failed
//!   check among N automated checks (not a safety rating)"). Only a recent
//!   map counts (`community.ownership.check_max_age_h`, or built since the
//!   check's own read); an older one is shown with its stage and age and
//!   leaves the verdict alone.
//! - [`entity_accounts`] / [`entity_sold`]: watchlists sample the largest
//!   entities' token accounts and alert when an entity sells.
//! - [`sealed`]: a document as a sealed record carries it: no creator
//!   address in any form (Proof of Foresight's decision A).

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use mb_store::community_ownership::{self as store, Doc};
use serde_json::{Value, json};

use super::model::pct_words;
use crate::Service;
use crate::community::claims;
use crate::community::watch::job::Acct;

/// The wallets as people: wallets in one entity (the coin's latest map,
/// likely view) are given as one (the entity's largest), the rest as they
/// are, in the order given. Also how many wallets were folded into another.
/// Without a map for the coin, the wallets unchanged.
pub async fn as_entities(
    pg: &sqlx::PgPool,
    mint: &str,
    wallets: Vec<String>,
) -> (Vec<String>, usize) {
    let map = match store::entity_map(pg, mint, "likely").await {
        Ok(m) if !m.is_empty() => m,
        _ => return (wallets, 0),
    };
    fold(&map, wallets)
}

/// [`as_entities`] on a wallet → (entity, size) map.
pub fn fold(map: &HashMap<String, (i32, i32)>, wallets: Vec<String>) -> (Vec<String>, usize) {
    let mut seen: HashSet<i32> = HashSet::new();
    let mut out = vec![];
    let mut folded = 0;
    for w in wallets {
        match map.get(&w) {
            Some((e, size)) if *size > 1 => {
                if seen.insert(*e) {
                    out.push(w);
                } else {
                    folded += 1;
                }
            }
            _ => out.push(w),
        }
    }
    (out, folded)
}

/// The rule's name in a check's rules.
pub const RULE: &str = "entity_concentration";

/// The coin check's rule from a document: the largest entity (likely view)
/// under `limit` percent of the supply.
pub fn check_rule(doc: &Value, limit: f64) -> Option<Value> {
    let e = doc["entities"]["likely"].as_array()?.first()?;
    let pct = e["estimated_pct"].as_f64().or_else(|| e["pct"].as_f64())?;
    let about = if e["estimated_pct"].is_number() {
        "about "
    } else {
        ""
    };
    let size = e["size"].as_u64().unwrap_or(1);
    let who = if size > 1 {
        format!("{size} linked wallets")
    } else {
        "one wallet".to_string()
    };
    let read = format!("the largest entity ({who}) holds {about}{}", pct_words(pct));
    let pass = pct < limit;
    Some(json!({
        "rule": RULE,
        "label": format!("No entity holds {}% or more", trim(limit)),
        "status": if pass { "pass" } else { "fail" },
        "read": read,
        "why": if pass { Value::Null } else {
            json!(format!("one entity ({who}) holds {about}{} of the supply", pct_words(pct)))
        },
        "source": "the ownership map",
    }))
}

fn trim(x: f64) -> String {
    let s = format!("{x:.1}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Adds the entity rule to a coin check's answer (`mb-coin-check/1`) when
/// the coin has a stored map, and words the verdict again with it counted
/// (see [`attach_doc`]).
pub async fn attach_check(svc: &Service, v: &mut Value) {
    let Some(mint) = v["mint"].as_str().map(String::from) else {
        return;
    };
    let pg = &svc.store.pg;
    let Ok(Some(d)) = store::latest(pg, &mint, 0, None).await else {
        return;
    };
    let Ok(cfg) = super::Cfg::load(pg).await else {
        return;
    };
    // The check's own read time (a cached check keeps it).
    let read_at = v["at"]
        .as_i64()
        .and_then(DateTime::from_timestamp_millis)
        .unwrap_or_else(Utc::now);
    attach_doc(v, &d, cfg.entity_check_pct, cfg.check_max_age_h, read_at);
}

/// [`attach_check`] with the map: the rule counts in the verdict only when
/// the map was built within `max_age_h` hours of the check's read
/// (`read_at`), or after it; an older map is shown with its stage and age
/// (`ownership.counted` false, `ownership.words`) and leaves the verdict and
/// the rules alone.
pub fn attach_doc(v: &mut Value, d: &Doc, limit: f64, max_age_h: i64, read_at: DateTime<Utc>) {
    let Some(rule) = check_rule(&d.doc, limit) else {
        return;
    };
    let age = read_at - d.built_at;
    let counted = age <= Duration::hours(max_age_h);
    v["ownership"] = json!({
        "stage": d.stage, "slot": d.slot, "built_at": d.built_at,
        "headline": d.doc["words"]["headline"],
        "largest_entity_pct": d.doc["measures"]["gap"]["largest_entity_pct"],
        "largest_wallet_pct": d.doc["measures"]["gap"]["largest_wallet_pct"],
        "counted": counted,
    });
    if !counted {
        v["ownership"]["words"] = json!(format!(
            "The latest ownership map is {}, built {} before this check, so its rule \"one entity holds {}% or more\" isn't counted here (only maps from the last {} hours are).",
            stage_words(&d.stage),
            age_words(age),
            trim(limit),
            max_age_h
        ));
        return;
    }
    let Some(rules) = v["rules"].as_array_mut() else {
        return;
    };
    rules.retain(|r| r["rule"] != RULE);
    rules.push(rule.clone());
    reword(v, &rule);
}

/// A stored map's stage in words.
fn stage_words(stage: &str) -> &'static str {
    match stage {
        "graduation" => "the graduation snapshot",
        "15m" => "the 15-minute snapshot",
        "1h" => "the 1-hour snapshot",
        "6h" => "the 6-hour snapshot",
        _ => "a map read on demand",
    }
}

/// An age in words: "40 minutes", "7 hours", "30 days".
fn age_words(age: Duration) -> String {
    let (n, unit) = if age >= Duration::hours(48) {
        (age.num_days(), "day")
    } else if age >= Duration::hours(1) {
        (age.num_hours(), "hour")
    } else {
        (age.num_minutes().max(0), "minute")
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

/// The verdict again with the entity rule counted (the claims rules).
fn reword(v: &mut Value, rule: &Value) {
    let passed = v["rules"]
        .as_array()
        .map_or(0, |r| r.iter().filter(|r| r["status"] == "pass").count());
    let failed = v["rules"]
        .as_array()
        .map_or(0, |r| r.iter().filter(|r| r["status"] == "fail").count());
    let verdict = &mut v["verdict"];
    verdict["passed"] = json!(passed);
    verdict["failed"] = json!(failed);
    match (verdict["state"].as_str(), rule["status"].as_str()) {
        (Some("passes"), Some("pass")) => {
            verdict["words"] = json!(format!(
                "{} ({})",
                claims::none_failed_cap(passed, false),
                claims::NOT_A_RATING
            ));
        }
        // A failed rule rules the coin out from an incomplete check too, as
        // the check's own verdict does (only a curve's stays a curve).
        (Some("passes" | "incomplete"), Some("fail")) => {
            let why = rule["why"].as_str().unwrap_or("").to_string();
            verdict["state"] = json!("ruled_out");
            verdict["first_failed"] = json!(why);
            verdict["words"] = json!(format!("Ruled out: {why}"));
        }
        _ => {}
    }
}

/// The role watchlists give an entity's accounts: `entity:<id>`.
pub fn role(id: &str) -> String {
    format!("entity:{id}")
}

/// Entities (likely view, two or more wallets) of the coin's latest map
/// that watchlists sample: their token accounts with the entity's role, at
/// most `max` entities and 40 accounts.
pub async fn entity_accounts(pg: &sqlx::PgPool, mint: &str, max: usize) -> Vec<(String, String)> {
    let Ok(Some(d)) = store::latest(pg, mint, 1, None).await else {
        return vec![];
    };
    accounts_of(&d.doc, max)
}

/// Adds the largest entities' token accounts (their `entity:<id>` role) to
/// a watched coin's sampled accounts.
pub async fn add_entity_accounts(pg: &sqlx::PgPool, mint: &str, accts: &mut Vec<Acct>) {
    for (address, role) in entity_accounts(pg, mint, WATCHED_ENTITIES).await {
        match accts.iter_mut().find(|a| a.address == address) {
            Some(a) => {
                if !a.roles.contains(&role) {
                    a.roles.push(role);
                }
            }
            None => accts.push(Acct {
                address,
                roles: vec![role],
                amount: None,
            }),
        }
    }
}

/// Entities a watchlist samples per coin.
pub const WATCHED_ENTITIES: usize = 3;

/// [`entity_accounts`] on a document.
pub fn accounts_of(doc: &Value, max: usize) -> Vec<(String, String)> {
    let by_wallet: HashMap<&str, Vec<&str>> = doc["holders"]["list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|h| {
            Some((
                h["wallet"].as_str()?,
                h["accounts"]
                    .as_array()?
                    .iter()
                    .filter_map(Value::as_str)
                    .collect(),
            ))
        })
        .collect();
    let mut out = vec![];
    for e in doc["entities"]["likely"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["size"].as_u64().unwrap_or(0) >= 2)
        .take(max)
    {
        let id = e["id"].as_str().unwrap_or("E");
        for w in e["wallets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            for a in by_wallet.get(w).into_iter().flatten() {
                if out.len() < 40 {
                    out.push((a.to_string(), role(id)));
                }
            }
        }
    }
    out
}

/// An entity that sold between two reads of watched accounts.
#[derive(Clone, Debug, PartialEq)]
pub struct Sold {
    pub entity: String,
    pub accounts: usize,
    pub before: u64,
    pub after: u64,
}

/// Entities whose sampled accounts together hold [`super::diff::SELL_SHARE`]
/// fewer tokens than at the last read, that being at least
/// [`super::diff::MIN_SUPPLY_PCT`]% of `supply` (an account missing from
/// `now` was closed: zero).
pub fn entity_sold(old: &[Acct], now: &HashMap<String, u64>, supply: Option<f64>) -> Vec<Sold> {
    let mut by: std::collections::BTreeMap<String, (usize, u64, u64)> = Default::default();
    for a in old {
        let Some(before) = a.amount else { continue };
        for r in a.roles.iter().filter(|r| r.starts_with("entity:")) {
            let e = by
                .entry(r.trim_start_matches("entity:").to_string())
                .or_default();
            e.0 += 1;
            e.1 += before;
            e.2 += now.get(&a.address).copied().unwrap_or(0);
        }
    }
    by.into_iter()
        .filter(|(_, (n, b, a))| {
            *n >= 2
                && *b > 0
                && a < b
                && (b - a) as f64 >= *b as f64 * super::diff::SELL_SHARE - 1e-9
                && supply.is_none_or(|s| {
                    s <= 0.0 || (b - a) as f64 / s * 100.0 >= super::diff::MIN_SUPPLY_PCT - 1e-12
                })
        })
        .map(|(entity, (accounts, before, after))| Sold {
            entity,
            accounts,
            before,
            after,
        })
        .collect()
}

/// A watchlist alert's words for an entity that sold: "$FOO: an entity of
/// 4 linked wallets sold or sent elsewhere 3.1% of the supply in 10
/// minutes (12% → 8.9%)".
pub fn sold_words(coin: &str, s: &Sold, supply: Option<f64>, since: &str) -> String {
    match supply.filter(|x| *x > 0.0) {
        Some(sp) => format!(
            "{coin}: an entity of {} linked accounts sold or sent elsewhere {} of the supply in {since} ({} → {}).",
            s.accounts,
            pct_words((s.before - s.after) as f64 / sp * 100.0),
            pct_words(s.before as f64 / sp * 100.0),
            pct_words(s.after as f64 / sp * 100.0)
        ),
        None => format!(
            "{coin}: an entity of {} linked accounts holds {}% fewer tokens than {since} ago.",
            s.accounts,
            (((s.before - s.after) as f64 / s.before as f64) * 100.0).round()
        ),
    }
}

/// What a sealed document says in place of the creator's address: a role,
/// never a key or anything made from one.
pub const SEALED_CREATOR: &str = "creator";

/// The document as a sealed record carries it (Proof of Foresight's
/// decision A; the chain itself links each coin to its creator): no
/// creator address in any form, nor what leads straight to it. The address
/// is replaced by [`SEALED_CREATOR`] wherever it appears, in values and
/// object keys, whole or inside longer text; the shortened address is
/// dropped from words; `creator.wallet` is null. The creator's own holder
/// row keeps its rank, amount, share and kind but not its token
/// `accounts` (made from its key: emptied) nor the transactions and
/// wallets of its `funding` and `acquired` (only their `state` stays), and
/// a link with the creator at either end keeps no transactions (`txs`
/// emptied).
pub fn sealed(doc: &Value) -> Value {
    let Some(creator) = doc["creator"]["wallet"].as_str().map(String::from) else {
        return doc.clone();
    };
    let short = crate::community::ask::viral::short(&creator);
    let named = format!("the creator {short}");
    // The address as a whole value stands as the role; "the creator
    // 8ESb…vwrr" reads "the creator", the short address elsewhere "the
    // creator", and the full address inside longer text the role.
    let scrub = |s: &str| -> String {
        if s == creator {
            return SEALED_CREATOR.to_string();
        }
        s.replace(named.as_str(), "the creator")
            .replace(short.as_str(), "the creator")
            .replace(creator.as_str(), SEALED_CREATOR)
    };
    fn walk(v: &mut Value, scrub: &dyn Fn(&str) -> String) {
        match v {
            Value::String(s) => *s = scrub(s),
            Value::Array(a) => a.iter_mut().for_each(|x| walk(x, scrub)),
            Value::Object(o) => {
                let fields = std::mem::take(o);
                for (k, mut x) in fields {
                    walk(&mut x, scrub);
                    o.insert(scrub(&k), x);
                }
            }
            _ => {}
        }
    }
    let mut out = doc.clone();
    // Before the walk, while the creator's rows still name it.
    if let Some(list) = out["holders"]["list"].as_array_mut() {
        for h in list.iter_mut().filter(|h| h["wallet"] == creator.as_str()) {
            h["accounts"] = json!([]);
            for k in ["funding", "acquired"] {
                if let Some(o) = h.get_mut(k).and_then(Value::as_object_mut) {
                    o.retain(|field, _| field == "state");
                }
            }
        }
    }
    if let Some(links) = out["links"].as_array_mut() {
        for l in links
            .iter_mut()
            .filter(|l| l["a"] == creator.as_str() || l["b"] == creator.as_str())
        {
            if l.get("txs").is_some() {
                l["txs"] = json!([]);
            }
        }
    }
    walk(&mut out, &scrub);
    out["creator"]["wallet"] = Value::Null;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallets_of_one_entity_count_once() {
        let map: HashMap<String, (i32, i32)> = [
            ("A".to_string(), (1, 3)),
            ("B".to_string(), (1, 3)),
            ("C".to_string(), (1, 3)),
            ("D".to_string(), (2, 1)),
        ]
        .into_iter()
        .collect();
        let (out, folded) = fold(
            &map,
            vec!["B".into(), "X".into(), "A".into(), "D".into(), "C".into()],
        );
        assert_eq!(out, vec!["B", "X", "D"]);
        assert_eq!(folded, 2);
    }

    fn check(rules: Value, state: &str) -> Value {
        json!({"mint": "M", "rules": rules, "verdict": {"state": state, "words": "x", "passed": 0, "failed": 0}})
    }

    #[test]
    fn the_entity_rule_counts_in_the_verdict_and_never_says_passed() {
        let doc = json!({"entities": {"likely": [{"id": "E1", "size": 4, "pct": 34.2}]}});
        let r = check_rule(&doc, 30.0).unwrap();
        assert_eq!(r["status"], "fail");
        assert_eq!(
            r["why"],
            "one entity (4 linked wallets) holds 34.2% of the supply"
        );
        assert_eq!(r["label"], "No entity holds 30% or more");
        let mut v = check(json!([{"rule": "holders", "status": "pass"}]), "passes");
        v["rules"].as_array_mut().unwrap().push(r);
        let rule = v["rules"][1].clone();
        reword(&mut v, &rule);
        assert_eq!(v["verdict"]["state"], "ruled_out");
        assert_eq!(
            v["verdict"]["words"],
            "Ruled out: one entity (4 linked wallets) holds 34.2% of the supply"
        );
        // Under the limit: one more check, worded as the claims rules say.
        let doc = json!({"entities": {"likely": [{"id": "E1", "size": 1, "pct": 8.0}]}});
        let r = check_rule(&doc, 30.0).unwrap();
        let mut v = check(
            json!([{"rule": "holders", "status": "pass"}, {"rule": "x", "status": "pass"}]),
            "passes",
        );
        v["rules"].as_array_mut().unwrap().push(r.clone());
        reword(&mut v, &r);
        assert_eq!(
            v["verdict"]["words"],
            "No failed check among 3 automated checks (not a safety rating)"
        );
        assert!(!claims::says_passed(
            v["verdict"]["words"].as_str().unwrap()
        ));
        assert!(!claims::says_passed(r["label"].as_str().unwrap()));
        // An estimated split share reads "about".
        let doc = json!({"entities": {"likely": [{"id": "E1", "size": 19, "pct": 0.95, "estimated_pct": 99.7}]}});
        assert!(
            check_rule(&doc, 30.0).unwrap()["why"]
                .as_str()
                .unwrap()
                .contains("about 99.7%")
        );
    }

    #[test]
    fn a_failed_entity_rule_rules_out_an_incomplete_check_too() {
        let doc = json!({"entities": {"likely": [{"id": "E1", "size": 3, "pct": 70.0}]}});
        let r = check_rule(&doc, 30.0).unwrap();
        let mut v = check(
            json!([{"rule": "pool_age_h", "status": "unchecked"}]),
            "incomplete",
        );
        v["rules"].as_array_mut().unwrap().push(r.clone());
        reword(&mut v, &r);
        assert_eq!(v["verdict"]["state"], "ruled_out");
        assert_eq!(
            v["verdict"]["first_failed"],
            "one entity (3 linked wallets) holds 70% of the supply"
        );
        assert_eq!(
            v["verdict"]["words"],
            "Ruled out: one entity (3 linked wallets) holds 70% of the supply"
        );
        assert_eq!(v["verdict"]["failed"], 1);
        // A coin still on its curve stays one.
        let mut v = check(json!([]), "curve");
        v["rules"].as_array_mut().unwrap().push(r.clone());
        reword(&mut v, &r);
        assert_eq!(v["verdict"]["state"], "curve");
    }

    fn stored(stage: &str, built_at: DateTime<Utc>, pct: f64) -> Doc {
        Doc {
            id: 1,
            mint: "M".into(),
            pool: None,
            stage: stage.into(),
            slot: 1,
            band: 0,
            depth: 20,
            traced: 5,
            complete: true,
            built_at,
            doc: json!({"entities": {"likely": [{"id": "E1", "size": 4, "pct": pct}]},
                        "words": {"headline": "h"},
                        "measures": {"gap": {"largest_entity_pct": pct, "largest_wallet_pct": 9.0}}}),
            reads: 1,
            credits: 1,
        }
    }

    #[test]
    fn only_a_recent_map_counts_in_the_coin_check() {
        use chrono::TimeZone;
        let read_at = Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap();
        let passes = || check(json!([{"rule": "holders", "status": "pass"}]), "passes");
        // A 6-hour snapshot from 30 days before: shown with its age, the
        // verdict and the rules left alone.
        let mut v = passes();
        attach_doc(
            &mut v,
            &stored("6h", read_at - Duration::days(30), 35.0),
            30.0,
            6,
            read_at,
        );
        assert_eq!(v["verdict"]["state"], "passes");
        assert_eq!(v["rules"].as_array().unwrap().len(), 1);
        assert_eq!(v["ownership"]["counted"], false);
        let w = v["ownership"]["words"].as_str().unwrap();
        assert!(
            w.contains("the 6-hour snapshot, built 30 days before this check"),
            "{w}"
        );
        assert!(!claims::says_passed(w));
        // Two hours old: counted.
        let mut v = passes();
        attach_doc(
            &mut v,
            &stored("1h", read_at - Duration::hours(2), 35.0),
            30.0,
            6,
            read_at,
        );
        assert_eq!(v["verdict"]["state"], "ruled_out");
        assert_eq!(v["ownership"]["counted"], true);
        // Built after the check read: counted.
        let mut v = passes();
        attach_doc(
            &mut v,
            &stored("demand", read_at + Duration::minutes(3), 8.0),
            30.0,
            6,
            read_at,
        );
        assert_eq!(v["rules"][1]["rule"], RULE);
        assert_eq!(v["ownership"]["counted"], true);
    }

    #[test]
    fn an_entity_selling_is_found_across_its_accounts() {
        let a = |addr: &str, role: &str, n: u64| Acct {
            address: addr.into(),
            roles: vec![role.into()],
            amount: Some(n),
        };
        let old = vec![
            a("t1", "entity:E1", 600),
            a("t2", "entity:E1", 400),
            a("t3", "top", 100),
            a("t4", "entity:E2", 50),
        ];
        let now: HashMap<String, u64> = [
            ("t1".to_string(), 600),
            ("t3".to_string(), 0),
            ("t4".to_string(), 0),
        ]
        .into_iter()
        .collect();
        let s = entity_sold(&old, &now, Some(10_000.0));
        assert_eq!(
            s,
            vec![Sold {
                entity: "E1".into(),
                accounts: 2,
                before: 1000,
                after: 600
            }]
        );
        assert_eq!(
            sold_words("$FOO", &s[0], Some(10_000.0), "10 minutes"),
            "$FOO: an entity of 2 linked accounts sold or sent elsewhere 4% of the supply in 10 minutes (10% → 6%)."
        );
        // Too small a share of the supply: no alert.
        assert!(entity_sold(&old, &now, Some(1e9)).is_empty());
    }

    #[test]
    fn a_sealed_document_carries_no_creator_address_in_any_form() {
        let creator = "31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump";
        let doc = json!({"creator": {"wallet": creator, "holds_pct": 5.0},
                         "links": [{"a": creator, "b": "B", "words": "the creator 31Y7…pump sent B its first SOL"}],
                         "holders": {"list": [{"wallet": creator, "role": "creator"}]}});
        let s = sealed(&doc);
        let text = s.to_string();
        assert!(!text.contains(creator));
        assert!(!text.contains("31Y7…pump"));
        assert_eq!(s["links"][0]["words"], "the creator sent B its first SOL");
        assert_eq!(s["links"][0]["a"], SEALED_CREATOR);
        assert_eq!(s["holders"]["list"][0]["wallet"], SEALED_CREATOR);
        assert_eq!(s["creator"]["wallet"], Value::Null);
        assert_eq!(s["creator"]["holds_pct"], 5.0, "the facts stay");
        // Nothing made from the address: no commitment, no other field.
        assert!(s["creator"].get("commitment").is_none());
        assert_eq!(s["creator"].as_object().unwrap().len(), 2);
        // Nothing random, nothing kept aside to link it back later.
        assert_eq!(sealed(&doc), s);
    }

    /// Review F5: nor what leads straight to it: the creator's token
    /// accounts, the transactions of its funding, its buy and its links,
    /// the address inside longer text, and the address as an object key.
    #[test]
    fn a_sealed_document_keeps_nothing_that_leads_to_the_creator() {
        let creator = "31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump";
        let doc = json!({
            "creator": {"wallet": creator, "holds_pct": 5.0},
            "holders": {"list": [
                {"rank": 1, "wallet": creator, "accounts": ["CreatorAta111"], "amount": "50", "pct": 5.0,
                 "kind": "person", "role": "creator", "traced": true,
                 "funding": {"state": "known", "from": "Funder111", "tx": "sigFunding", "slot": 7, "at": 1},
                 "acquired": {"state": "known", "tx": "sigAcquired", "slot": 8, "at": 2, "how": "buy",
                              "from": null, "payer": "Payer111"}},
                {"rank": 2, "wallet": "B", "accounts": ["BAta111"], "amount": "40", "pct": 4.0,
                 "kind": "person", "traced": true,
                 "funding": {"state": "known", "from": "Funder222", "tx": "sigB", "slot": 9, "at": 3}}]},
            "links": [
                {"a": creator, "b": "B", "type": "creator", "txs": ["sigLink"], "words": "the creator 31Y7…pump sent B its first SOL"},
                {"a": "B", "b": "C", "type": "bundle", "txs": ["sigBC"], "words": "B and C"}],
            "reads": {"evidence": [{"shows": format!("getSignaturesForAddress {creator} (first page)")}]},
            "trace": {"shared": {creator: 3, "B": 1}},
        });
        let s = sealed(&doc);
        let text = s.to_string();
        for gone in [
            creator,
            "31Y7…pump",
            "CreatorAta111",
            "Funder111",
            "sigFunding",
            "sigAcquired",
            "Payer111",
            "sigLink",
        ] {
            assert!(!text.contains(gone), "{gone} in {text}");
        }
        let h = &s["holders"]["list"][0];
        assert_eq!(h["accounts"], json!([]));
        assert_eq!(h["funding"], json!({"state": "known"}));
        assert_eq!(h["acquired"], json!({"state": "known"}));
        assert_eq!(
            (&h["rank"], &h["amount"], &h["pct"], &h["role"]),
            (&json!(1), &json!("50"), &json!(5.0), &json!("creator"))
        );
        assert_eq!(s["links"][0]["txs"], json!([]));
        assert_eq!(
            s["reads"]["evidence"][0]["shows"],
            "getSignaturesForAddress creator (first page)"
        );
        assert_eq!(s["trace"]["shared"], json!({SEALED_CREATOR: 3, "B": 1}));
        // Everyone else's rows and links are as they were.
        assert_eq!(s["holders"]["list"][1], doc["holders"]["list"][1]);
        assert_eq!(s["links"][1], doc["links"][1]);
    }
}
