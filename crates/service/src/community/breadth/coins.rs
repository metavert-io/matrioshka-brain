//! Each graduate's early facts, from its stored ownership maps (no reads):
//! made when its maps come in and again when a newer one does
//! (`community_breadth_coins`).
//!
//! - The early map: the 15-minute map (else the 1-hour, else the 6-hour
//!   one). Each of its entities (likely view): its wallets, its share of
//!   the supply, whether the creator is in it, the link types inside, its
//!   first traced buy (and every traced buy, by wallet: only these count as
//!   its buys), and its behaviour: a sniper when that buy landed in
//!   the first [`model::SNIPER_SLOTS`] slots after graduating; a bundler
//!   when a bundle link is inside it; a flipper when the 1-hour map shows it
//!   holds at least [`model::SELL_SHARE`] less ("sold or sent elsewhere":
//!   a balance can't tell which), not one when it shows it doesn't, not
//!   known yet otherwise; a holder when the 6-hour map shows it still
//!   holds what it held (less than that share gone), not one when it
//!   doesn't. A wallet missing from a later map's list holds at most the
//!   list's smallest listed amount (nothing, when every holder is listed);
//!   an entity with more wallets than the map lists (its `size`) is not
//!   known either way.
//! - The wallets the maps join (entities of two or more, in the early map
//!   and the latest), and the wallets the maps found acting for many people.
//!   A wallet acting for many people (a map's service, or the creator when
//!   it launches for many people) joins nobody: an entity holding one, or
//!   tied to a launch service's creator, is split into the parts the map's
//!   other links join (links through those wallets, and a launch service's
//!   creator links, left out), and its early entry is marked `split`.
//! - The largest early entity: whether the creator is in it, and the typed
//!   links that tie them (`is_creator`, and each `creator` link's `how`: in
//!   `ownership/1` the creator is always the link's `a` and the holder its
//!   `b`, `how` saying which way it went: `funded`, `sent`, `paid`,
//!   `same_tx` from the creator, `funded_by`, `sent_by`, `paid_by` to it,
//!   `same_slot`; plus `likely` when the link is only likely). The creator is
//!   the one the map recorded from the chain (never a sealed commitment).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use mb_store::community_breadth::{self as store, CoinFacts};
use mb_store::community_ownership::{self as own, Doc};
use serde_json::{Value, json};

use super::model;
use crate::Service;

/// Coins whose facts are made per pass at most.
pub const PER_PASS: i64 = 300;
/// The rank up to which a map lists every holder (the largest 100).
const LISTED: u64 = crate::community::ownership::model::LIST_MAX as u64;

fn wallets_of(e: &Value) -> Vec<String> {
    e["wallets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| w.as_str().map(String::from))
        .collect()
}

fn amount(v: &Value) -> u128 {
    v.as_str().and_then(|s| s.parse().ok()).unwrap_or(0)
}

/// A later map's holdings: each listed wallet's amount, and what a wallet
/// missing from the list holds at most.
struct Later {
    amounts: HashMap<String, u128>,
    missing: u128,
}

fn later(doc: &Value) -> Later {
    let list = doc["holders"]["list"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut amounts = HashMap::new();
    let mut smallest: Option<u128> = None;
    for h in &list {
        let (Some(w), a) = (h["wallet"].as_str(), amount(&h["amount"])) else {
            continue;
        };
        amounts.insert(w.to_string(), a);
        if h["rank"].as_u64().unwrap_or(u64::MAX) <= LISTED {
            smallest = Some(smallest.map_or(a, |s| s.min(a)));
        }
    }
    let everyone = doc["holders"]["complete"] == true
        && doc["holders"]["rest"]["wallets"].as_u64().unwrap_or(1) == 0;
    Later {
        amounts,
        missing: if everyone {
            0
        } else {
            smallest.unwrap_or(u128::MAX)
        },
    }
}

/// Whether an entity of `size` wallets (`wallets`: those its map lists)
/// that held `held` together sold (or sent elsewhere) at least
/// [`model::SELL_SHARE`] of it by `doc`: `Some(true)`, `Some(false)`, or
/// `None` when the map can't tell (also when it has more wallets than are
/// listed: the others' balances aren't known).
fn sold(doc: &Value, wallets: &[String], size: usize, held: u128) -> Option<bool> {
    if held == 0 || size > wallets.len() {
        return None;
    }
    let l = later(doc);
    let (mut lo, mut hi) = (0u128, 0u128);
    for w in wallets {
        match l.amounts.get(w) {
            Some(a) => {
                lo += a;
                hi = hi.saturating_add(*a);
            }
            None => hi = hi.saturating_add(l.missing),
        }
    }
    let floor = held as f64 * (1.0 - model::SELL_SHARE);
    if hi as f64 <= floor + 1e-9 {
        Some(true)
    } else if lo as f64 > floor {
        Some(false)
    } else {
        None
    }
}

/// The traced buys in a map: wallet → (slot, unix time) of its first buy.
fn buys(doc: &Value) -> HashMap<String, (i64, i64)> {
    doc["holders"]["list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|h| h["acquired"]["state"] == "known" && h["acquired"]["how"] == "buy")
        .filter_map(|h| {
            Some((
                h["wallet"].as_str()?.to_string(),
                (
                    h["acquired"]["slot"].as_i64()?,
                    h["acquired"]["at"].as_i64()?,
                ),
            ))
        })
        .collect()
}

/// The wallets that join nobody in a coin: the services its maps found,
/// and its creator when the creator launches for many people.
struct Blocked<'a> {
    wallets: &'a BTreeSet<String>,
    /// The creator, when it is a launch service.
    service_creator: Option<&'a str>,
}

impl Blocked<'_> {
    /// Whether a map's entity can't be joined as a whole: a wallet in it
    /// acts for many people, or a launch service's creator is tied to it.
    fn splits(&self, e: &Value) -> bool {
        let ws = wallets_of(e);
        if ws.iter().any(|w| self.wallets.contains(w)) {
            return true;
        }
        self.service_creator.is_some()
            && (e["creator"] == true
                || e["links"]
                    .as_array()
                    .is_some_and(|l| l.iter().any(|x| x == "creator")))
    }

    /// Whether a link goes through a wallet that joins nobody.
    fn blocks(&self, l: &Value) -> bool {
        let through = |x: &Value| {
            x.as_str()
                .is_some_and(|x| self.wallets.contains(x) || Some(x) == self.service_creator)
        };
        through(&l["a"])
            || through(&l["b"])
            || (self.service_creator.is_some() && l["type"] == "creator")
    }
}

/// The parts of an entity the map's links join without going through a
/// wallet that joins nobody (each sorted; the wallets acting for many
/// people left out).
fn parts(doc: &Value, ws: &[String], b: &Blocked) -> Vec<Vec<String>> {
    let inside: HashSet<&str> = ws
        .iter()
        .map(String::as_str)
        .filter(|w| !b.wallets.contains(*w) && Some(*w) != b.service_creator)
        .collect();
    let mut parent: HashMap<&str, &str> = inside.iter().map(|w| (*w, *w)).collect();
    fn root<'a>(p: &mut HashMap<&'a str, &'a str>, x: &'a str) -> &'a str {
        let mut r = x;
        while p[r] != r {
            r = p[r];
        }
        let mut x = x;
        while p[x] != r {
            let n = p[x];
            p.insert(x, r);
            x = n;
        }
        r
    }
    for l in doc["links"].as_array().into_iter().flatten() {
        if b.blocks(l) {
            continue;
        }
        let (Some(a), Some(c)) = (l["a"].as_str(), l["b"].as_str()) else {
            continue;
        };
        let (Some(a), Some(c)) = (inside.get(a).copied(), inside.get(c).copied()) else {
            continue;
        };
        let (ra, rc) = (root(&mut parent, a), root(&mut parent, c));
        if ra != rc {
            let (lo, hi) = if ra < rc { (ra, rc) } else { (rc, ra) };
            parent.insert(hi, lo);
        }
    }
    let mut by: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut sorted: Vec<&str> = inside.iter().copied().collect();
    sorted.sort();
    for w in sorted {
        let r = root(&mut parent, w);
        by.entry(r).or_default().push(w.to_string());
    }
    by.into_values().collect()
}

fn groups_in(doc: &Value, b: &Blocked, out: &mut BTreeSet<Vec<String>>) {
    for e in doc["entities"]["likely"].as_array().into_iter().flatten() {
        let ws = wallets_of(e);
        if ws.len() < 2 {
            continue;
        }
        let found = if b.splits(e) {
            parts(doc, &ws, b)
        } else {
            vec![ws]
        };
        for mut g in found.into_iter().filter(|g| g.len() >= 2) {
            g.sort();
            out.insert(g);
        }
    }
}

/// The typed links that tie entity `e` to the coin's creator: `creator`
/// links whose holder end (`b`; the creator is always `a`) is one of its
/// wallets.
fn creator_links(doc: &Value, e: &Value, creator: Option<&str>) -> Vec<String> {
    let ws: HashSet<String> = wallets_of(e).into_iter().collect();
    let mut how: BTreeSet<String> = BTreeSet::new();
    if let Some(c) = creator
        && ws.contains(c)
    {
        how.insert("is_creator".into());
    }
    for l in doc["links"].as_array().into_iter().flatten() {
        if l["type"] != "creator" {
            continue;
        }
        // The creator is `a`; a link of another shape (an older map) counts
        // when either end is one of the entity's wallets other than the
        // creator's own.
        let holder_end = |x: &Value| {
            x.as_str()
                .is_some_and(|x| ws.contains(x) && Some(x) != creator)
        };
        let touches = if creator.is_some() && l["a"].as_str() == creator {
            holder_end(&l["b"])
        } else {
            holder_end(&l["a"]) || holder_end(&l["b"])
        };
        if !touches {
            continue;
        }
        if let Some(h) = l["how"].as_str() {
            how.insert(h.to_string());
        }
        if l["strength"] == "likely" {
            how.insert("likely".into());
        }
    }
    how.into_iter().collect()
}

/// A coin's facts from its maps (see the module doc). `grad`: its pool,
/// graduation slot and time.
pub fn facts_of(
    mint: &str,
    grad: Option<&(String, i64, DateTime<Utc>)>,
    early: Option<&Doc>,
    h1: Option<&Doc>,
    h6: Option<&Doc>,
    latest: &Doc,
) -> CoinFacts {
    let first = early.unwrap_or(latest);
    let creator = first.doc["creator"]["wallet"]
        .as_str()
        .or(latest.doc["creator"]["wallet"].as_str())
        .map(String::from);
    let launch_service = first.doc["creator"]["launch_service"] == true
        || latest.doc["creator"]["launch_service"] == true;
    let mut services: BTreeSet<String> = BTreeSet::new();
    for d in [early, h1, h6, Some(latest)].into_iter().flatten() {
        for s in d.doc["services"].as_array().into_iter().flatten() {
            if let Some(w) = s["wallet"].as_str() {
                services.insert(w.to_string());
            }
        }
    }
    let blocked = Blocked {
        wallets: &services,
        service_creator: creator.as_deref().filter(|_| launch_service),
    };
    let mut groups: BTreeSet<Vec<String>> = BTreeSet::new();
    if let Some(e) = early {
        groups_in(&e.doc, &blocked, &mut groups);
    }
    groups_in(&latest.doc, &blocked, &mut groups);
    let grad_slot = grad.map(|g| g.1);
    let mut early_v = vec![];
    let mut largest = None;
    if let Some(d) = early {
        let bought = buys(&d.doc);
        // The later maps only count when they come after the early one.
        let h1 = h1.filter(|x| x.id != d.id && x.slot >= d.slot);
        let h6 = h6.filter(|x| x.id != d.id && x.slot >= d.slot);
        for e in d.doc["entities"]["likely"].as_array().into_iter().flatten() {
            let ws = wallets_of(e);
            if ws.is_empty() {
                continue;
            }
            let held = amount(&e["amount"]);
            let size = e["size"].as_u64().map_or(ws.len(), |n| n as usize);
            let mut traced: Vec<(&String, (i64, i64))> = ws
                .iter()
                .filter_map(|w| bought.get(w).map(|b| (w, *b)))
                .collect();
            traced.sort_by(|a, b| a.1.1.cmp(&b.1.1).then(a.0.cmp(b.0)));
            let first_buy = ws.iter().filter_map(|w| bought.get(w)).min().copied();
            let links: Vec<&str> = e["links"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let sniper = match (first_buy, grad_slot) {
                (Some((slot, _)), Some(g)) => slot >= g && slot < g + model::SNIPER_SLOTS,
                _ => false,
            };
            let flipper = h1.and_then(|x| sold(&x.doc, &ws, size, held));
            let holder = h6.and_then(|x| sold(&x.doc, &ws, size, held)).map(|s| !s);
            early_v.push(json!({
                "w": ws,
                "pct": e["pct"].as_f64().unwrap_or(0.0),
                "creator": e["creator"] == true,
                "links": links,
                "buy_slot": first_buy.map(|b| b.0),
                "buy_at": first_buy.map(|b| b.1),
                "buys": traced.iter().map(|(w, b)| json!([w, b.1])).collect::<Vec<_>>(),
                "split": blocked.splits(e),
                "sniper": sniper,
                "bundler": links.contains(&"bundle"),
                "flipper": flipper,
                "holder": holder,
            }));
        }
        if let Some(e) = d.doc["entities"]["likely"]
            .as_array()
            .and_then(|a| a.first())
        {
            let how = creator_links(&d.doc, e, creator.as_deref());
            largest = Some(json!({
                "pct": e["pct"],
                "size": e["size"],
                "creator_linked": e["creator"] == true || !how.is_empty(),
                "how": how,
            }));
        }
    }
    CoinFacts {
        mint: mint.to_string(),
        pool: grad.map(|g| g.0.clone()).or(latest.pool.clone()),
        graduated_at: grad.map(|g| g.2),
        grad_slot,
        creator,
        launch_service,
        early_stage: early.map(|d| d.stage.clone()),
        doc_early: early.map(|d| d.id),
        doc_1h: h1.map(|d| d.id),
        doc_6h: h6.map(|d| d.id),
        doc_latest: latest.id,
        early: Value::Array(early_v),
        groups: json!(groups.into_iter().collect::<Vec<_>>()),
        services: services.into_iter().collect(),
        largest,
    }
}

/// One pass: the facts of coins whose maps changed, at most [`PER_PASS`].
/// Returns the coins done.
pub async fn pass(svc: &Service, now: DateTime<Utc>, span_days: i64) -> anyhow::Result<usize> {
    let pg = &svc.store.pg;
    let due = store::coins_due(pg, now - Duration::days(span_days), PER_PASS).await?;
    let mut n = 0;
    for (mint, latest_id) in due {
        let Some(latest) = own::by_id(pg, latest_id).await? else {
            continue;
        };
        let m15 = own::by_stage(pg, &mint, "15m").await?;
        let h1 = own::by_stage(pg, &mint, "1h").await?;
        let h6 = own::by_stage(pg, &mint, "6h").await?;
        let early = m15.as_ref().or(h1.as_ref()).or(h6.as_ref());
        let grad = store::graduation(pg, &mint).await?;
        let f = facts_of(
            &mint,
            grad.as_ref(),
            early,
            h1.as_ref(),
            h6.as_ref(),
            &latest,
        );
        store::put_coin(pg, &f).await?;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn doc(id: i64, stage: &str, slot: i64, d: Value) -> Doc {
        Doc {
            id,
            mint: "M".into(),
            pool: Some("P".into()),
            stage: stage.into(),
            slot,
            band: slot / 750,
            depth: 20,
            traced: 3,
            complete: d["holders"]["complete"] == true,
            built_at: Utc.with_ymd_and_hms(2026, 12, 20, 0, 0, 0).unwrap(),
            doc: d,
            reads: 0,
            credits: 0,
        }
    }

    fn holder(rank: u64, w: &str, amount: u64, buy: Option<(i64, i64)>) -> Value {
        let mut h =
            json!({"rank": rank, "wallet": w, "amount": amount.to_string(), "kind": "person"});
        if let Some((slot, at)) = buy {
            h["traced"] = json!(true);
            h["acquired"] = json!({"state": "known", "how": "buy", "slot": slot, "at": at});
        }
        h
    }

    fn map(holders: Vec<Value>, entities: Value, links: Value, complete: bool, rest: u64) -> Value {
        json!({
            "holders": {"complete": complete, "list": holders, "rest": {"wallets": rest}},
            "entities": {"likely": entities},
            "links": links,
            "creator": {"wallet": "CR", "launch_service": false},
            "services": [{"wallet": "RELAY"}],
        })
    }

    #[test]
    fn early_entities_get_their_cohorts_from_the_later_maps() {
        let grad = (
            "P".to_string(),
            1000i64,
            Utc.with_ymd_and_hms(2026, 12, 20, 0, 0, 0).unwrap(),
        );
        let m15 = doc(
            1,
            "15m",
            3000,
            map(
                vec![
                    holder(1, "S", 1000, Some((1001, 100))),
                    holder(2, "H", 800, Some((900, 90))),
                    holder(3, "B1", 300, Some((1500, 150))),
                    holder(4, "B2", 300, None),
                    holder(5, "CR", 100, None),
                ],
                json!([
                    {"wallets": ["S"], "amount": "1000", "pct": 10.0, "creator": false, "links": [], "size": 1},
                    {"wallets": ["H"], "amount": "800", "pct": 8.0, "creator": false, "links": [], "size": 1},
                    {"wallets": ["B1", "B2"], "amount": "600", "pct": 6.0, "creator": false, "links": ["bundle"], "size": 2},
                    {"wallets": ["CR"], "amount": "100", "pct": 1.0, "creator": true, "links": [], "size": 1},
                ]),
                json!([{"a": "CR", "b": "X", "type": "creator", "strength": "certain", "how": "paid"}]),
                true,
                40,
            ),
        );
        // At 1 hour: S is gone from a list of the largest (the 3rd holds
        // 200, so S holds at most that: sold); H holds the same; the bundle
        // keeps 500 to 700 of 600 (B2 missing: at most 200), so it can't be
        // said.
        let h1 = doc(
            2,
            "1h",
            4000,
            map(
                vec![
                    holder(1, "H", 800, None),
                    holder(2, "B1", 500, None),
                    holder(3, "Z", 200, None),
                ],
                json!([]),
                json!([]),
                true,
                10,
            ),
        );
        // At 6 hours every holder is listed: H holds 790 (a holder), S none.
        let h6 = doc(
            3,
            "6h",
            9000,
            map(
                vec![holder(1, "H", 790, None), holder(2, "B1", 600, None)],
                json!([{"wallets": ["H", "Q"], "size": 2}]),
                json!([]),
                true,
                0,
            ),
        );
        let f = facts_of("M", Some(&grad), Some(&m15), Some(&h1), Some(&h6), &h6);
        let e = f.early.as_array().unwrap();
        assert_eq!(e.len(), 4);
        assert_eq!(
            e[0]["sniper"], true,
            "bought in slot 1001, graduated in 1000"
        );
        assert_eq!(e[0]["flipper"], true);
        assert_eq!(e[0]["holder"], false);
        assert_eq!(e[1]["sniper"], false, "bought on the curve");
        assert_eq!(e[1]["flipper"], false);
        assert_eq!(e[1]["holder"], true);
        assert_eq!(e[2]["bundler"], true);
        assert_eq!(e[2]["flipper"], Value::Null, "can't tell");
        assert_eq!(e[2]["holder"], true, "B1 600 + B2 nothing ≥ 90% of 600");
        assert_eq!(e[2]["buy_at"], 150);
        assert_eq!(e[3]["creator"], true);
        assert_eq!(f.services, vec!["RELAY"]);
        assert_eq!(f.creator.as_deref(), Some("CR"));
        assert_eq!(f.doc_latest, 3);
        assert_eq!(f.early_stage.as_deref(), Some("15m"));
        // Groups from the early and the latest maps.
        assert_eq!(f.groups, json!([["B1", "B2"], ["H", "Q"]]));
        // The largest early entity isn't the creator's.
        assert_eq!(f.largest.as_ref().unwrap()["creator_linked"], false);
    }

    #[test]
    fn the_largest_entity_linked_to_the_creator_says_how() {
        let m = doc(
            1,
            "15m",
            10,
            map(
                vec![holder(1, "A", 100, None), holder(2, "CR", 50, None)],
                json!([{"wallets": ["A", "CR"], "amount": "150", "pct": 15.0, "creator": true, "links": ["creator"], "size": 2}]),
                json!([{"a": "CR", "b": "A", "type": "creator", "strength": "certain", "how": "funded"},
                       {"a": "CR", "b": "A", "type": "creator", "strength": "likely", "how": "paid"}]),
                true,
                0,
            ),
        );
        let f = facts_of("M", None, Some(&m), None, None, &m);
        let l = f.largest.unwrap();
        assert_eq!(l["creator_linked"], true);
        assert_eq!(l["how"], json!(["funded", "is_creator", "likely", "paid"]));
        // The other ways a link goes (the creator always `a`): the holder
        // funded or paid for the creator, or bought in its slot.
        let m = doc(
            2,
            "15m",
            10,
            map(
                vec![holder(1, "B", 100, None), holder(2, "C", 90, None)],
                json!([{"wallets": ["B"], "amount": "100", "pct": 10.0, "creator": true, "links": ["creator"], "size": 1},
                       {"wallets": ["C"], "amount": "90", "pct": 9.0, "creator": false, "links": [], "size": 1}]),
                json!([{"a": "CR", "b": "B", "type": "creator", "strength": "certain", "how": "funded_by"},
                       {"a": "CR", "b": "B", "type": "creator", "strength": "likely", "how": "same_slot"},
                       {"a": "CR", "b": "C", "type": "creator", "strength": "certain", "how": "paid_by"}]),
                true,
                0,
            ),
        );
        let f = facts_of("M", None, Some(&m), None, None, &m);
        let l = f.largest.unwrap();
        assert_eq!(l["creator_linked"], true);
        assert_eq!(
            l["how"],
            json!(["funded_by", "likely", "same_slot"]),
            "C's link isn't B's"
        );
        // No graduation slot: nobody is a sniper; no later maps: not known.
        let e = &f.early[0];
        assert_eq!(
            (e["sniper"].clone(), e["flipper"].clone()),
            (json!(false), Value::Null)
        );
    }

    /// An entity with more wallets than its map lists (F2): the unlisted
    /// ones' balances aren't known, so it is neither a flipper nor a holder.
    #[test]
    fn an_entity_listed_in_part_is_not_known_to_have_sold() {
        // 300 wallets of 1,000 each; the map lists 200 of them.
        let all: Vec<String> = (0..300).map(|i| format!("S{i:03}")).collect();
        let listed: Vec<&String> = all.iter().take(200).collect();
        let e = json!([{"wallets": listed, "amount": "300000", "pct": 30.0, "creator": false,
                        "links": ["split"], "size": 300}]);
        let holders: Vec<Value> = all
            .iter()
            .enumerate()
            .map(|(i, w)| holder(i as u64 + 1, w, 1000, None))
            .collect();
        let m15 = doc(1, "15m", 10, map(holders.clone(), e, json!([]), true, 0));
        // An hour and six hours on, every one of them holds the same.
        let h1 = doc(
            2,
            "1h",
            20,
            map(holders.clone(), json!([]), json!([]), true, 0),
        );
        let h6 = doc(3, "6h", 30, map(holders, json!([]), json!([]), true, 0));
        let f = facts_of("M", None, Some(&m15), Some(&h1), Some(&h6), &h6);
        let x = &f.early[0];
        assert_eq!(x["flipper"], Value::Null, "{x}");
        assert_eq!(x["holder"], Value::Null);
        // The same entity listed in full: a holder, not a flipper.
        let listed: Vec<&String> = all.iter().take(200).collect();
        let e = json!([{"wallets": listed, "amount": "200000", "pct": 20.0, "creator": false,
                        "links": ["split"], "size": 200}]);
        let holders: Vec<Value> = all
            .iter()
            .take(200)
            .enumerate()
            .map(|(i, w)| holder(i as u64 + 1, w, 1000, None))
            .collect();
        let m15 = doc(1, "15m", 10, map(holders.clone(), e, json!([]), true, 0));
        let h1 = doc(
            2,
            "1h",
            20,
            map(holders.clone(), json!([]), json!([]), true, 0),
        );
        let f = facts_of("M", None, Some(&m15), Some(&h1), Some(&h1), &h1);
        assert_eq!(
            (f.early[0]["flipper"].clone(), f.early[0]["holder"].clone()),
            (json!(false), json!(true))
        );
    }

    /// A launch service's creator links and a relayer join nobody (F13):
    /// the entity is split into the parts the other links join, and each
    /// traced buy is kept by wallet (F11).
    #[test]
    fn links_through_a_launch_service_or_a_relayer_join_nobody() {
        let m = json!({
            "holders": {"complete": true, "rest": {"wallets": 0}, "list": [
                holder(1, "A", 100, Some((5, 50))), holder(2, "B", 90, Some((6, 60))),
                holder(3, "C", 80, None), holder(4, "R", 70, None), holder(5, "D", 60, None),
                holder(6, "E", 50, None)]},
            "entities": {"likely": [
                {"wallets": ["A", "B", "C"], "amount": "270", "pct": 27.0, "creator": true,
                 "links": ["bundle", "creator"], "size": 3},
                {"wallets": ["D", "E", "R"], "amount": "180", "pct": 18.0, "creator": false,
                 "links": ["fee_payer"], "size": 3}]},
            "links": [
                {"a": "LS", "b": "A", "type": "creator", "strength": "likely", "how": "funded"},
                {"a": "LS", "b": "B", "type": "creator", "strength": "likely", "how": "funded"},
                {"a": "A", "b": "C", "type": "bundle", "strength": "certain"},
                {"a": "R", "b": "D", "type": "fee_payer", "strength": "certain"},
                {"a": "R", "b": "E", "type": "fee_payer", "strength": "certain"}],
            "creator": {"wallet": "LS", "launch_service": true},
            "services": [{"wallet": "R"}],
        });
        let d = doc(1, "15m", 10, m);
        let f = facts_of("M", None, Some(&d), None, None, &d);
        assert!(f.launch_service);
        // Only A and C are joined (a bundle); B, D, E stand alone.
        assert_eq!(f.groups, json!([["A", "C"]]));
        assert_eq!(f.early[0]["split"], true);
        assert_eq!(f.early[1]["split"], true);
        // Each traced buy by its wallet, the first first.
        assert_eq!(f.early[0]["buys"], json!([["A", 50], ["B", 60]]));
        assert_eq!(f.early[0]["buy_at"], 50);
        assert_eq!(f.early[1]["buys"], json!([]));
    }

    /// The three recorded mainnet maps (20 Dec 2026) give facts without a
    /// full wallet in anything but the machine fields.
    #[test]
    fn recorded_mainnet_maps_give_facts() {
        for m in [
            "D2iA8zAgMG3nvTRPqkQUX9TLttSUddHunUHAK9GNpump",
            "8mKqrzhE1MRDtLYgb8BL7ioeogEPqS5sV2oNt2qzMf28",
            "A66vETrj8G16jvYfRgvuHz8b9iZnAEEC7nDLsES2pump",
        ] {
            let p = format!(
                "{}/tests/fixtures/community/ownership/{m}.json",
                env!("CARGO_MANIFEST_DIR")
            );
            let f: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
            let d = doc(
                1,
                "15m",
                f["expected"]["slot"].as_i64().unwrap(),
                f["expected"].clone(),
            );
            let x = facts_of(m, None, Some(&d), None, None, &d);
            let n = f["expected"]["entities"]["likely"]
                .as_array()
                .unwrap()
                .len();
            assert_eq!(x.early.as_array().unwrap().len(), n, "{m}");
            assert!(x.largest.is_some());
            // The bundles the maps found are bundlers here.
            let bundles = f["expected"]["entities"]["likely"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|e| e["links"].as_array().unwrap().iter().any(|l| l == "bundle"))
                .count();
            assert_eq!(
                x.early
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|e| e["bundler"] == true)
                    .count(),
                bundles
            );
        }
    }
}
