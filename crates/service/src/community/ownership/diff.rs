//! What changed between two snapshots of a token's map: each of the earlier
//! map's largest entities (likely view) followed by its wallets into the
//! later one, an entity that sold (as the watchlists' rule: at least
//! [`SELL_SHARE`] of what it held, that being at least [`MIN_SUPPLY_PCT`]%
//! of the supply), a split appearing, the largest entity's share before and
//! after. A balance read can't tell a sale from a transfer elsewhere: the
//! words say "sold or sent elsewhere".
//!
//! The later balances come from every holder the later read listed (the
//! document itself lists only the largest 100 and the traced ones): a
//! wallet missing from them holds nothing. Without them, a wallet missing
//! from the document's list holds nothing only when that list is every
//! holder; otherwise it isn't known, and neither is an entity whose own
//! wallet list was cut short (200 at most): no sale is said that a balance
//! read didn't show.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::model::pct_words;
use crate::community::ask::viral::short;

pub const SELL_SHARE: f64 = crate::community::watch::job::SELL_SHARE;
pub const MIN_SUPPLY_PCT: f64 = crate::community::watch::job::MIN_SUPPLY_PCT;
/// The earlier map's entities followed.
pub const FOLLOWED: usize = 10;

fn amounts(doc: &Value) -> HashMap<String, u128> {
    doc["holders"]["list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|h| {
            Some((
                h["wallet"].as_str()?.to_string(),
                h["amount"].as_str()?.parse().ok()?,
            ))
        })
        .collect()
}

fn has_split(doc: &Value) -> bool {
    doc["links"]
        .as_array()
        .is_some_and(|l| l.iter().any(|l| l["type"] == "split"))
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// The changes from `before` to `after` (two documents of one token).
/// `balances`: every holder's balance in the later read when every account
/// was listed ([`super::read::Built::balances`]).
pub fn changes(before: &Value, after: &Value, balances: Option<&HashMap<String, u64>>) -> Value {
    let supply: f64 = after["supply"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0);
    let pct = |x: u128| {
        if supply > 0.0 {
            round2(x as f64 / supply * 100.0)
        } else {
            0.0
        }
    };
    let listed = amounts(after);
    // A wallet missing from these holds nothing: every holder's balance, or
    // the document's list when it lists every holder.
    let every = after["holders"]["complete"] == true
        && after["holders"]["rest"]["wallets"].as_u64() == Some(0);
    let now: HashMap<&str, u128> = match balances {
        Some(b) => b.iter().map(|(w, n)| (w.as_str(), *n as u128)).collect(),
        None => listed.iter().map(|(w, n)| (w.as_str(), *n)).collect(),
    };
    let complete = balances.is_some() || every;
    let mut entities = vec![];
    let mut words = vec![];
    for e in before["entities"]["likely"]
        .as_array()
        .into_iter()
        .flatten()
        .take(FOLLOWED)
    {
        let wallets: Vec<&str> = e["wallets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let was: u128 = e["amount"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        if was == 0 {
            continue;
        }
        // A wallet missing from every holder's balance holds nothing; from a
        // list of the largest only, it isn't known; nor is an entity whose
        // wallets weren't all listed.
        let size = e["size"].as_u64().unwrap_or(wallets.len() as u64);
        let mut known = size as usize == wallets.len();
        let mut is: u128 = 0;
        for w in &wallets {
            match now.get(*w) {
                Some(n) => is += n,
                None if complete => {}
                None => known = false,
            }
        }
        let fell = was.saturating_sub(is);
        let sold = known
            && fell as f64 >= was as f64 * SELL_SHARE - 1e-9
            && supply > 0.0
            && fell as f64 / supply * 100.0 >= MIN_SUPPLY_PCT - 1e-12;
        let who = if size == 1 {
            format!(
                "the wallet {}",
                wallets.first().map(|w| short(w)).unwrap_or_default()
            )
        } else {
            format!("an entity of {size} linked wallets")
        };
        if sold {
            words.push(format!(
                "{} holding {} sold or sent elsewhere {} of the supply; it holds {} now.",
                capital(&who),
                pct_words(pct(was)),
                pct_words(pct(fell)),
                pct_words(pct(is))
            ));
        }
        entities.push(json!({
            "id": e["id"],
            "size": size,
            "wallets": wallets.iter().take(5).collect::<Vec<_>>(),
            "before_pct": pct(was),
            "after_pct": if known { json!(pct(is)) } else { Value::Null },
            "change_pts": if known { json!(round2(pct(is) - pct(was))) } else { Value::Null },
            "known": known,
            "sold": sold,
        }));
    }
    let split_appeared = has_split(after) && !has_split(before);
    if split_appeared {
        words.push("A supply split into identical balances appeared.".into());
    }
    let top = |d: &Value| d["measures"]["gap"]["largest_entity_pct"].as_f64();
    json!({
        "since": {"stage": before["stage"], "slot": before["slot"], "at": before["at"]},
        "entities": entities,
        "sold": entities.iter().filter(|e| e["sold"] == true).count(),
        "split_appeared": split_appeared,
        "largest": {"before_pct": top(before), "after_pct": top(after)},
        "words": words,
    })
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(
        stage: &str,
        complete: bool,
        holders: &[(&str, u64)],
        entities: Value,
        split: bool,
    ) -> Value {
        json!({
            "stage": stage, "slot": 1, "at": "x", "supply": "1000000",
            "holders": {"complete": complete, "rest": {"wallets": 0},
                        "list": holders.iter().map(|(w, n)| json!({"wallet": w, "amount": n.to_string()})).collect::<Vec<_>>()},
            "entities": {"likely": entities},
            "links": if split { json!([{"type": "split"}]) } else { json!([]) },
            "measures": {"gap": {"largest_entity_pct": 30.0}},
        })
    }

    #[test]
    fn an_entity_that_sold_is_found_and_a_missing_wallet_in_a_full_list_holds_nothing() {
        let e = json!([{"id": "E1", "size": 2, "wallets": ["A", "B"], "amount": "300000"},
                       {"id": "E2", "size": 1, "wallets": ["C"], "amount": "100000"}]);
        let before = doc(
            "15m",
            true,
            &[("A", 200_000), ("B", 100_000), ("C", 100_000)],
            e,
            false,
        );
        // A sold everything (gone from the full list); C sold 5%: not a sale.
        let after = doc(
            "1h",
            true,
            &[("B", 100_000), ("C", 95_000)],
            json!([]),
            true,
        );
        let c = changes(&before, &after, None);
        assert_eq!(c["sold"], 1);
        assert_eq!(c["entities"][0]["after_pct"], 10.0);
        assert_eq!(c["entities"][0]["change_pts"], -20.0);
        assert_eq!(c["entities"][1]["sold"], false);
        assert_eq!(c["split_appeared"], true);
        assert_eq!(
            c["words"][0],
            "An entity of 2 linked wallets holding 30% sold or sent elsewhere 20% of the supply; it holds 10% now."
        );
        // From a list of the largest only, a missing wallet isn't known.
        let after = doc(
            "1h",
            false,
            &[("B", 100_000), ("C", 100_000)],
            json!([]),
            false,
        );
        let c = changes(&before, &after, None);
        assert_eq!(c["entities"][0]["known"], false);
        assert_eq!(c["sold"], 0);
    }

    /// A document of a coin with every account listed but only the largest
    /// 100 holders in its list: `n` copies of one balance (one entity), each
    /// `each`, then a larger holder.
    fn big(n: usize, each: u64, listed: usize) -> (Value, HashMap<String, u64>) {
        let wallets: Vec<String> = (0..n).map(|i| format!("W{i:04}")).collect();
        let list: Vec<Value> = wallets
            .iter()
            .take(listed)
            .map(|w| json!({"wallet": w, "amount": each.to_string()}))
            .collect();
        let doc = json!({
            "stage": "15m", "slot": 1, "at": "x", "supply": "1000000",
            "holders": {"complete": true, "rest": {"wallets": n - listed}, "list": list},
            "entities": {"likely": [{"id": "E1", "size": n, "amount": (each * n as u64).to_string(),
                                     "wallets": wallets.iter().take(200).collect::<Vec<_>>()}]},
            "links": [{"type": "split"}],
            "measures": {"gap": {"largest_entity_pct": 30.0}},
        });
        (doc, wallets.into_iter().map(|w| (w, each)).collect())
    }

    #[test]
    fn holders_past_the_list_are_never_counted_as_sold() {
        // 150 copies of 2,000 (30% of the supply), nothing moved: the list
        // holds 100 of them.
        let (d, all) = big(150, 2_000, 100);
        let c = changes(&d, &d, None);
        assert_eq!(c["sold"], 0, "{c}");
        assert_eq!(c["entities"][0]["known"], false);
        assert_eq!(c["words"], json!([]));
        // With every holder's balance: known, and nothing sold.
        let c = changes(&d, &d, Some(&all));
        assert_eq!(c["entities"][0]["known"], true);
        assert_eq!(c["sold"], 0);
        assert_eq!(c["entities"][0]["after_pct"], 30.0);
        // Half of them sold: a sale, of what they held.
        let mut half = all.clone();
        for i in 0..75 {
            half.remove(&format!("W{i:04}"));
        }
        let c = changes(&d, &d, Some(&half));
        assert_eq!(c["sold"], 1);
        assert_eq!(c["entities"][0]["after_pct"], 15.0);
        // An entity whose wallets weren't all listed (300 copies, 200
        // listed): not known, even with every balance.
        let (d, all) = big(300, 1_000, 100);
        let c = changes(&d, &d, Some(&all));
        assert_eq!(c["entities"][0]["known"], false);
        assert_eq!(c["sold"], 0);
    }
}
