//! What a whole-life report says of planted lives, and what it doesn't.

use std::collections::BTreeSet;

use serde_json::json;
use sha2::{Digest, Sha256};

use super::model::{self, DAY_S, Finding, Inputs, Named};
use super::serve;
use crate::community::forensics::paths::{Flow, SOL_MINT, off_curve};
use crate::community::forensics::serve::Gate;

/// 1,000,000,000 coins of 6 decimals.
const SUPPLY: u64 = 1_000_000_000_000_000;
const T0: i64 = 1_797_000_000;

/// A wallet of its own (on the curve), always the same for `name`.
fn w(name: &str) -> String {
    (0u32..)
        .map(|n| {
            let h: [u8; 32] = Sha256::digest(format!("{name}/{n}")).into();
            mb_types::Pubkey::new(h).to_string()
        })
        .find(|a| !off_curve(a))
        .unwrap()
}

/// `pct` of the supply, raw.
fn of(pct: f64) -> u64 {
    (SUPPLY as f64 * pct / 100.0) as u64
}

fn flow(from: &str, to: &str, amount: u64, at: i64) -> Flow {
    Flow {
        sig: format!("{}-{}-{at}", &from[..6], &to[..6]),
        slot: at,
        at,
        from: from.into(),
        to: to.into(),
        mint: "coin".into(),
        amount,
        top: true,
    }
}

fn sol(from: &str, to: &str, at: i64) -> Flow {
    Flow {
        mint: SOL_MINT.into(),
        ..flow(from, to, 1_000_000_000, at)
    }
}

struct Coin(Inputs);

impl Coin {
    fn new() -> Coin {
        Coin(Inputs {
            mint: w("mint"),
            symbol: Some("TEST".into()),
            supply: SUPPLY,
            decimals: 6,
            pool: w("pool"),
            ..Default::default()
        })
    }
    fn buy(&mut self, who: &str, pct: f64, at: i64) {
        let f = flow(&self.0.pool.clone(), who, of(pct), at);
        self.0.big.push(f);
    }
    fn sell(&mut self, who: &str, pct: f64, at: i64) {
        let f = flow(who, &self.0.pool.clone(), of(pct), at);
        self.0.big.push(f);
    }
    fn send(&mut self, from: &str, to: &str, n: u64, at: i64) {
        let f = flow(from, to, n, at);
        self.0.moves.entry(from.into()).or_default().0.push(f);
    }
    fn found(&self, kind: &str) -> Vec<Finding> {
        let mut v = model::analyse(&self.0).findings;
        v.retain(|f| f.kind == kind);
        v
    }
}

#[test]
fn one_wallet_spreading_equal_parts_is_found_and_uneven_parts_are_not() {
    let mut c = Coin::new();
    let s = w("splitter");
    c.buy(&s, 6.0, T0);
    for i in 0..15 {
        c.send(&s, &w(&format!("part{i}")), of(0.4), T0 + 60 + i);
    }
    for i in 0..15 {
        c.send(&w(&format!("part{i}")), &s, of(0.4), T0 + 600 + i);
    }
    c.sell(&s, 6.0, T0 + 900);
    let f = c.found("equal_split");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].wallets.len(), 16);
    assert_eq!(f[0].wallets[0], s);
    assert!(!f[0].coordination);
    for said in [
        "bought 6.0% of the supply",
        "15 wallets an equal part each (0.40%)",
        "took them back",
        "was sold by",
    ] {
        assert!(f[0].words.contains(said), "{said}: {}", f[0].words);
    }
    // The parts coming back are the split's, not fifteen parked coins more.
    assert!(c.found("parked").is_empty());

    // Different amounts, or only four receivers: no split.
    let mut c = Coin::new();
    for i in 0..15u64 {
        c.send(
            &s,
            &w(&format!("part{i}")),
            of(0.4) + i * of(0.01),
            T0 + i as i64,
        );
    }
    assert!(c.found("equal_split").is_empty());
    let mut c = Coin::new();
    for i in 0..4 {
        c.send(&s, &w(&format!("part{i}")), of(0.4), T0 + i);
    }
    assert!(c.found("equal_split").is_empty());
    // Equal parts over hours aren't one act.
    let mut c = Coin::new();
    for i in 0..15 {
        c.send(&s, &w(&format!("part{i}")), of(0.4), T0 + i * 3_600);
    }
    assert!(c.found("equal_split").is_empty());
}

#[test]
fn coins_sent_away_and_taken_back_within_a_day_are_parked() {
    let mut c = Coin::new();
    let (a, b) = (w("a"), w("b"));
    c.send(&a, &b, of(2.0), T0);
    c.send(&b, &a, of(2.0), T0 + 7_200);
    c.sell(&a, 1.9, T0 + 7_500);
    let f = c.found("parked");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].wallets, vec![a.clone(), b.clone()]);
    assert!(
        f[0].words.contains("took it back 2 hours later"),
        "{}",
        f[0].words
    );
    assert!(f[0].words.contains("then sold 1.9%"), "{}", f[0].words);

    // Back two days later, half of it, or too small to matter: not parked.
    for (n, back) in [(2.0, 2 * DAY_S), (1.0, 7_200)] {
        let mut c = Coin::new();
        c.send(&a, &b, of(2.0), T0);
        c.send(&b, &a, of(n), T0 + back);
        assert!(c.found("parked").is_empty());
    }
    let mut c = Coin::new();
    c.send(&a, &b, of(0.2), T0);
    c.send(&b, &a, of(0.2), T0 + 60);
    assert!(c.found("parked").is_empty());
}

/// A coin's ordinary large traders: each on its own time.
fn crowd(c: &mut Coin, n: i64) {
    for i in 0..n {
        let who = w(&format!("crowd{i}"));
        let entry = T0 + i * 5_000;
        c.buy(&who, 1.0, entry);
        c.sell(&who, 1.0, entry + 7_000 + (i * 7_919) % 80_000);
    }
}

#[test]
fn selling_out_together_is_coordination_and_only_when_chance_wont_do() {
    let mut c = Coin::new();
    crowd(&mut c, 40);
    assert!(c.found("sold_together").is_empty(), "a crowd alone");
    let ws: Vec<String> = (0..5).map(|i| w(&format!("ring{i}"))).collect();
    for (i, x) in ws.iter().enumerate() {
        c.buy(x, 0.8, T0 + 31_000 + i as i64 * 40);
        c.sell(x, 0.8, T0 + 260_000 + i as i64 * 30);
    }
    let f = c.found("sold_together");
    assert_eq!(f.len(), 1);
    assert_eq!(
        f[0].wallets.iter().collect::<BTreeSet<_>>(),
        ws.iter().collect()
    );
    assert!(f[0].coordination);
    assert!(f[0].alternative.contains("never one owner"));
    // Never an ownership link.
    assert!(model::analyse(&c.0).links.is_empty());

    // Everyone selling at one moment (news): nothing stands out.
    let mut c = Coin::new();
    for i in 0..30 {
        let who = w(&format!("news{i}"));
        c.buy(&who, 1.0, T0 + i * 200);
        c.sell(&who, 1.0, T0 + 90_000 + i * 10);
    }
    assert!(c.found("sold_together").is_empty());
}

#[test]
fn stakes_and_locks_stay_their_owners_and_no_program_is_a_holder() {
    let mut c = Coin::new();
    let (a, b, stake) = (w("a"), w("b"), w("stake"));
    let pool = c.0.pool.clone();
    c.0.named.insert(
        stake.clone(),
        Named {
            kind: "locker".into(),
            name: "A staking pool".into(),
        },
    );
    c.buy(&a, 3.0, T0);
    c.send(&a, &stake, of(2.5), T0 + 100);
    c.send(&a, &b, of(0.3), T0 + 200);
    c.0.holders = vec![
        (pool.clone(), of(10.0)),
        (stake.clone(), of(9.0)),
        (a.clone(), of(0.2)),
        (b.clone(), of(0.3)),
    ];
    let d = model::analyse(&c.0).doc;
    let row = d["wallets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["wallet"] == json!(a))
        .unwrap()
        .clone();
    assert_eq!(
        (row["now_pct"].as_f64(), row["locked_pct"].as_f64()),
        (Some(0.2), Some(2.5))
    );
    assert_eq!(row["sold_pct"], json!(0.0), "a stake is no sale");
    let drawn: Vec<&str> = d["wallets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["wallet"].as_str().unwrap())
        .collect();
    assert!(!drawn.contains(&pool.as_str()) && !drawn.contains(&stake.as_str()));
    assert_eq!(d["programs"].as_array().unwrap().len(), 2);
    assert!(
        d["words"]["headline"]
            .as_str()
            .unwrap()
            .contains("programs hold 19.0%"),
        "{}",
        d["words"]["headline"]
    );
    // Linked by the coin sent; what is staked counts.
    let f = c.found("linked_holders");
    assert_eq!(f.len(), 1);
    assert!(
        f[0].words.contains("have 2.5% more in stakes or locks"),
        "{}",
        f[0].words
    );

    // The project's own wallets are named as such.
    c.0.project.insert(a.clone(), "The project’s wallet".into());
    assert!(c.found("linked_holders").is_empty());
    let f = c.found("project_wallets");
    assert!(
        f[0].words.contains("No sale by them was found"),
        "{}",
        f[0].words
    );
}

#[test]
fn a_vault_many_trade_through_is_no_link_between_them() {
    let mut c = Coin::new();
    let vault = w("vault");
    c.0.named.insert(
        vault.clone(),
        Named {
            kind: "program".into(),
            name: "A program".into(),
        },
    );
    for i in 0..4 {
        c.send(&w(&format!("in{i}")), &vault, of(1.0), T0 + i);
        let out = flow(&vault, &w(&format!("out{i}")), of(1.0), T0 + 50 + i);
        c.0.big.push(out);
    }
    let got = model::analyse(&c.0);
    assert!(got.links.is_empty());
    let sold: f64 = got.doc["wallets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["sold_pct"].as_f64().unwrap())
        .sum();
    assert!((sold - 4.0).abs() < 0.01, "sent there is sold: {sold}");
}

#[test]
fn a_transfer_the_brains_own_decode_refutes_is_never_shown() {
    let mut c = Coin::new();
    let (a, b) = (w("a"), w("b"));
    c.send(&a, &b, of(2.0), T0);
    c.0.first.insert(b.clone(), sol(&a, &b, T0 - 50));
    let got = model::analyse(&c.0);
    assert_eq!(
        got.links.iter().map(|l| l.kind).collect::<BTreeSet<_>>(),
        ["funded", "sent"].into()
    );
    for s in got.sigs() {
        c.0.checked.insert(s, false);
    }
    let got = model::analyse(&c.0);
    assert!(got.links.is_empty() && got.findings.is_empty());
}

#[test]
fn a_shared_first_funder_links_unless_it_serves_many() {
    let mut c = Coin::new();
    let (a, b, from) = (w("a"), w("b"), w("source"));
    c.0.holders = vec![(a.clone(), of(1.0)), (b.clone(), of(1.0))];
    c.0.first.insert(a.clone(), sol(&from, &a, T0));
    c.0.first.insert(b.clone(), sol(&from, &b, T0 + 300));
    let got = model::analyse(&c.0);
    assert_eq!(got.links.len(), 1);
    assert_eq!(
        (got.links[0].kind, got.links[0].via.as_str()),
        ("shared_funder", from.as_str())
    );
    c.0.services.insert(from.clone());
    assert!(model::analyse(&c.0).links.is_empty());
}

#[test]
fn who_may_not_see_coordination_sees_neither_it_nor_the_wallets_only_it_names() {
    let mut c = Coin::new();
    // Enough larger traders that the ring is on the map only for its finding.
    for i in 0..80 {
        let who = w(&format!("crowd{i}"));
        c.buy(&who, 1.0, T0 + i * 5_000);
        c.sell(&who, 1.0, T0 + i * 5_000 + 7_000 + (i * 7_919) % 80_000);
    }
    let ring: Vec<String> = (0..5).map(|i| w(&format!("ring{i}"))).collect();
    for (i, x) in ring.iter().enumerate() {
        c.buy(x, 0.5, T0 + 31_000 + i as i64 * 40);
        c.sell(x, 0.5, T0 + 700_000 + i as i64 * 30);
    }
    let doc = model::analyse(&c.0).doc;
    let see = |g: Gate| {
        let mut v = doc.clone();
        serve::gate(&mut v, &g);
        v
    };
    let hidden = see(Gate::default()).to_string();
    for x in &ring {
        assert!(!hidden.contains(x.as_str()));
    }
    assert!(!hidden.contains("sold_together") && !hidden.contains("coordination_only"));
    let v = see(Gate {
        unvalidated: true,
        ..Default::default()
    });
    let f = v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["kind"] == "sold_together")
        .unwrap();
    assert_eq!(f["unvalidated"], json!(true));
    assert!(
        ring.iter()
            .all(|x| v["wallets"].to_string().contains(x.as_str()))
    );
    assert!(!v.to_string().contains("coordination_only"));
}

#[test]
fn chance_and_words() {
    assert!((model::tail(3, 3, 0.5) - 0.125).abs() < 1e-9);
    assert!((model::tail(10, 0, 0.1) - 1.0).abs() < 1e-9);
    assert_eq!(model::span(1), "1 second");
    assert_eq!(model::span(600), "10 minutes");
    assert_eq!(model::span(3 * DAY_S), "3 days");
    assert_eq!(model::pct_words(0.001), "under 0.01%");
    assert_eq!(model::pct_words(9.24), "9.2%");
}
