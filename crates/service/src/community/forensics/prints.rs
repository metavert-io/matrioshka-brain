//! Fingerprints, destinations, funding and the ownership map's links as
//! typed links (item 3 with the prior-art corrections, §4 and §11):
//!
//! - **fee payer ≠ trader** → `paid_for` (both signed: a co-signed
//!   transaction) from the payer to each trader it paid for, and
//!   `shared_payer` (coordination: shared tooling) between two traders the
//!   same payer paid for. A payer that paid for `hub_fan_in` traders or
//!   more, or a service, makes nothing.
//! - **lookup tables** → with the table's authority read: `alt_authority`
//!   (authority → each user) and `shared_alt_authority` (users of tables
//!   with one authority); without it (unread or frozen): `shared_alt`
//!   (coordination). Users are the fee payers that used the table; one used
//!   by `hub_fan_in` payers or more is public (no link).
//! - **settings** (compute limit and price, tip, program path, how token
//!   accounts were opened) → `same_settings` (coordination) between payers
//!   sharing an uncommon combination; a combination at least
//!   [`super::confound::SOFTWARE_PAYERS`] payers use is software (no link).
//! - **destinations** (first hop) → `sent` / `rent_to` from the sender to a
//!   receiver that traded or paid on the tape, and `shared_destination`
//!   between senders paying the same third receiver; a receiver paid by
//!   `hub_fan_in` wallets or more, a tip account or a service makes
//!   nothing, and a shared receiver not yet read by the relayer rule makes
//!   only a weak link.
//! - **funding** (each wallet's first SOL) → `funded` and `shared_funder`
//!   (within 72 hours); a funder of `hub_fan_in` wallets or more makes
//!   nothing.
//! - **the ownership map** (`ownership/1`) → its links by type: certain
//!   funding, transfers, fee payers and one-transaction buys keep their
//!   paper trail (strong); its likely ones are moderate; same-slot buying
//!   and split balances are coordination (weak).
//!
//! Pairs through one third wallet are listed for every pair of its users
//! (at most `hub_fan_in` of them, so at most a few hundred pairs).

use std::collections::{BTreeMap, BTreeSet};

use super::confound::{Class, Confounds};
use super::model::{Link, Strength, private_strength};
use super::run::Params;
use super::tape::{AltUse, Combo, ComboUse, DestKind, DestUse, Id, Ref, Swap, Tape};

/// Two first fundings this close (seconds) make `shared_funder`.
pub const FUNDER_WINDOW_S: i64 = crate::community::ownership::model::FUNDER_WINDOW_S;

/// Every non-behavioural and settings link the tape and the maps show.
pub fn links(t: &Tape, c: &Confounds, p: &Params) -> Vec<Link> {
    let mut out = vec![];
    payers(t, c, p, &mut out);
    tables(t, c, p, &mut out);
    settings(t, c, p, &mut out);
    destinations(t, c, p, &mut out);
    funding(t, c, p, &mut out);
    own1(t, c, &mut out);
    out
}

/// Whether an address may be one end of a link: not a hub, not a service.
fn ok(c: &Confounds, w: Id) -> bool {
    !c.is_hub(w) && !c.has(w, Class::Service)
}

fn pairs(users: &[Id]) -> impl Iterator<Item = (Id, Id)> + '_ {
    users
        .iter()
        .enumerate()
        .flat_map(move |(i, a)| users[i + 1..].iter().map(move |b| (*a.min(b), *a.max(b))))
}

/// A swap as a reference a link rests on.
fn r(s: &Swap) -> Ref {
    Ref {
        coin: s.coin,
        wallet: s.wallet,
        slot: s.slot,
        buy: s.buy,
    }
}

fn payers(t: &Tape, c: &Confounds, p: &Params, out: &mut Vec<Link>) {
    let mut paid: BTreeMap<Id, BTreeMap<Id, Vec<usize>>> = BTreeMap::new();
    for (i, s) in t.swaps.iter().enumerate() {
        if s.payer == s.wallet {
            continue;
        }
        // Co-signed only: a transaction known to carry one signature paid
        // for an account a program signed for.
        if t.signers.get(&s.tx).is_some_and(|n| *n < 2) {
            continue;
        }
        paid.entry(s.payer)
            .or_default()
            .entry(s.wallet)
            .or_default()
            .push(i);
    }
    for (payer, traders) in paid {
        if !ok(c, payer) || traders.len() >= p.hub_fan_in {
            continue;
        }
        let n = traders.len();
        let users: Vec<Id> = traders.keys().copied().filter(|w| ok(c, *w)).collect();
        for (w, idx) in &traders {
            if !ok(c, *w) {
                continue;
            }
            let mut l = Link::new(payer, *w, "paid_for", private_strength(n));
            l.base = Some(n);
            for i in idx.iter().take(8) {
                let s = &t.swaps[*i];
                l.coins.insert(s.coin);
                l.refs.insert(r(s));
            }
            out.push(l);
        }
        for (a, b) in pairs(&users) {
            let mut l = Link::new(a, b, "shared_payer", Strength::Weak);
            l.via = Some(payer);
            l.base = Some(n);
            for w in [a, b] {
                for i in traders.get(&w).into_iter().flatten().take(3) {
                    let s = &t.swaps[*i];
                    l.coins.insert(s.coin);
                    l.refs.insert(r(s));
                }
            }
            l.via_checked = t.checked.get(&payer).map(|k| k.service);
            out.push(l);
        }
    }
}

fn tables(t: &Tape, c: &Confounds, p: &Params, out: &mut Vec<Link>) {
    // Table → its users (fee payers), one use each.
    let mut users: BTreeMap<Id, BTreeMap<Id, &AltUse>> = BTreeMap::new();
    for u in &t.alt_uses {
        users.entry(u.alt).or_default().entry(u.payer).or_insert(u);
    }
    let add = |l: &mut Link, u: &AltUse| {
        l.coins.insert(u.coin);
        l.txs.insert(u.sig.clone());
        l.evs.insert(u.ev.clone());
    };
    // Authority → the tables' users, for shared authority.
    let mut by_authority: BTreeMap<Id, BTreeMap<Id, &AltUse>> = BTreeMap::new();
    for (alt, us) in &users {
        if c.is_hub(*alt) || us.len() >= p.hub_fan_in {
            continue;
        }
        let n = us.len();
        let ids: Vec<Id> = us.keys().copied().filter(|w| ok(c, *w)).collect();
        let fact = t.alts.get(alt);
        match fact.and_then(|a| a.authority) {
            // A service's or a hub's table: shared tooling, nothing more
            // (never `shared_alt` between its users).
            Some(auth) if !ok(c, auth) => continue,
            Some(auth) => {
                for w in &ids {
                    by_authority
                        .entry(auth)
                        .or_default()
                        .entry(*w)
                        .or_insert(us[w]);
                    if *w == auth {
                        continue;
                    }
                    let mut l = Link::new(auth, *w, "alt_authority", private_strength(n));
                    l.via = Some(*alt);
                    l.base = Some(n);
                    add(&mut l, us[w]);
                    if let Some(e) = fact.and_then(|f| f.ev.clone()) {
                        l.evs.insert(e);
                    }
                    out.push(l);
                }
            }
            None => {
                let s = if n <= 3 {
                    Strength::Moderate
                } else {
                    Strength::Weak
                };
                for (a, b) in pairs(&ids) {
                    let mut l = Link::new(a, b, "shared_alt", s);
                    l.via = Some(*alt);
                    l.base = Some(n);
                    add(&mut l, us[&a]);
                    add(&mut l, us[&b]);
                    out.push(l);
                }
            }
        }
    }
    for (auth, us) in by_authority {
        let ids: Vec<Id> = us.keys().copied().filter(|w| *w != auth).collect();
        if ids.len() >= p.hub_fan_in {
            continue;
        }
        for (a, b) in pairs(&ids) {
            let mut l = Link::new(a, b, "shared_alt_authority", Strength::Moderate);
            l.via = Some(auth);
            l.base = Some(ids.len());
            add(&mut l, us[&a]);
            add(&mut l, us[&b]);
            out.push(l);
        }
    }
}

/// The users of one combination a capped measurement pairs: all of them up
/// to `cap`, else `cap` of them chosen by a hash of the seed and each
/// address (deterministic, independent of the tape's order).
pub fn sampled(t: &Tape, ids: Vec<Id>, cap: Option<(usize, u64)>) -> Vec<Id> {
    let Some((cap, seed)) = cap else { return ids };
    if ids.len() <= cap {
        return ids;
    }
    let key = |w: Id| {
        let mut h: u64 = seed ^ 0xcbf2_9ce4_8422_2325;
        for b in t.name(w).bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    };
    let mut v: Vec<(u64, Id)> = ids.into_iter().map(|w| (key(w), w)).collect();
    v.sort_unstable();
    v.truncate(cap);
    let mut out: Vec<Id> = v.into_iter().map(|x| x.1).collect();
    out.sort_unstable();
    out
}

fn settings(t: &Tape, c: &Confounds, p: &Params, out: &mut Vec<Link>) {
    // Combination → payer → its use.
    let mut by: BTreeMap<&Combo, BTreeMap<Id, &ComboUse>> = BTreeMap::new();
    for u in t.combos.iter().filter(|u| u.combo.informative()) {
        by.entry(&u.combo).or_default().entry(u.payer).or_insert(u);
    }
    for (k, us) in by {
        let n = us.len();
        if n < 2 || c.software(k) {
            continue;
        }
        let ids: Vec<Id> = us
            .keys()
            .copied()
            .filter(|w| ok(c, *w) && !c.excluded(*w))
            .collect();
        let ids = sampled(t, ids, p.settings_cap);
        let s = if n <= 3 {
            Strength::Moderate
        } else {
            Strength::Weak
        };
        for (a, b) in pairs(&ids) {
            let mut l = Link::new(a, b, "same_settings", s);
            l.base = Some(n);
            for w in [a, b] {
                let u = us[&w];
                l.txs.insert(u.sig.clone());
                l.coins.insert(u.coin);
                l.evs.insert(u.ev.clone());
            }
            out.push(l);
        }
    }
}

fn destinations(t: &Tape, c: &Confounds, p: &Params, out: &mut Vec<Link>) {
    // Addresses that traded or paid on the tape.
    let mut on_tape: BTreeSet<Id> = BTreeSet::new();
    for s in &t.swaps {
        on_tape.insert(s.wallet);
        on_tape.insert(s.payer);
    }
    // Receiver → sender → its payments.
    let mut by: BTreeMap<Id, BTreeMap<Id, Vec<&DestUse>>> = BTreeMap::new();
    for d in &t.dests {
        if d.kind == DestKind::Tip || d.dest == d.wallet {
            continue;
        }
        by.entry(d.dest)
            .or_default()
            .entry(d.wallet)
            .or_default()
            .push(d);
    }
    let add = |l: &mut Link, uses: &[&DestUse]| {
        for d in uses {
            l.coins.extend(d.coins.iter().copied());
            l.txs.extend(d.sigs.iter().take(5).cloned());
            l.evs.extend(d.evs.iter().take(5).cloned());
        }
    };
    for (dest, senders) in by {
        let n = senders.len();
        if !ok(c, dest) || n >= p.hub_fan_in {
            continue;
        }
        if on_tape.contains(&dest) {
            for (w, uses) in &senders {
                if !ok(c, *w) {
                    continue;
                }
                let rent = uses.iter().all(|d| d.kind == DestKind::RentReturn);
                let kind = if rent { "rent_to" } else { "sent" };
                let mut l = Link::new(*w, dest, kind, private_strength(n));
                l.base = Some(n);
                add(&mut l, uses);
                out.push(l);
            }
        }
        let checked = t.checked.get(&dest).map(|k| k.service);
        let s = if checked == Some(false) {
            Strength::Moderate
        } else {
            Strength::Weak
        };
        let ids: Vec<Id> = senders.keys().copied().filter(|w| ok(c, *w)).collect();
        for (a, b) in pairs(&ids) {
            let mut l = Link::new(a, b, "shared_destination", s);
            l.via = Some(dest);
            l.base = Some(n);
            l.via_checked = checked;
            add(&mut l, &senders[&a]);
            add(&mut l, &senders[&b]);
            out.push(l);
        }
    }
}

fn funding(t: &Tape, c: &Confounds, p: &Params, out: &mut Vec<Link>) {
    let mut by: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    for (w, f) in &t.funders {
        by.entry(f.funder).or_default().push(*w);
    }
    for (funder, mut ws) in by {
        let fan = t.funded.get(&funder).copied().unwrap_or(ws.len() as i64) as usize;
        if !ok(c, funder) || fan >= p.hub_fan_in {
            continue;
        }
        ws.sort_unstable();
        let ws: Vec<Id> = ws.into_iter().filter(|w| ok(c, *w)).collect();
        let tx = |l: &mut Link, w: Id| {
            if let Some(f) = t.funders.get(&w) {
                if !f.sig.is_empty() {
                    l.txs.insert(f.sig.clone());
                }
                if let Some(e) = &f.ev {
                    l.evs.insert(e.clone());
                }
            }
        };
        for w in &ws {
            let mut l = Link::new(funder, *w, "funded", Strength::Strong);
            l.base = Some(fan);
            tx(&mut l, *w);
            out.push(l);
        }
        for (a, b) in pairs(&ws) {
            let (fa, fb) = (&t.funders[&a], &t.funders[&b]);
            if (fa.at - fb.at).abs() > FUNDER_WINDOW_S {
                continue;
            }
            let mut l = Link::new(a, b, "shared_funder", Strength::Moderate);
            l.via = Some(funder);
            l.base = Some(fan);
            l.via_checked = t.checked.get(&funder).map(|k| k.service);
            tx(&mut l, a);
            tx(&mut l, b);
            out.push(l);
        }
    }
}

fn own1(t: &Tape, c: &Confounds, out: &mut Vec<Link>) {
    for o in &t.own1 {
        if !ok(c, o.a) || !ok(c, o.b) || o.via.is_some_and(|v| !ok(c, v)) {
            continue;
        }
        let certain = o.strength == "certain";
        let paper = if certain {
            Strength::Strong
        } else {
            Strength::Moderate
        };
        let kind: &'static str = match (o.kind.as_str(), certain, o.how.as_deref()) {
            ("common_funder", true, _) => "funded",
            ("common_funder", false, _) => "shared_funder",
            ("token_transfer", true, _) => "sent",
            ("token_transfer", false, _) => "shared_sender",
            ("fee_payer", true, _) => "paid_for",
            ("fee_payer", false, _) => "shared_payer",
            ("bundle", true, _) => "same_tx",
            ("bundle", false, _) => "same_slot",
            ("split", _, _) => "split",
            ("creator", _, Some("funded" | "funded_by")) => "funded",
            ("creator", _, Some("sent" | "sent_by")) => "sent",
            ("creator", _, Some("paid" | "paid_by")) => "paid_for",
            ("creator", _, Some("same_tx")) => "same_tx",
            ("creator", _, Some("same_slot")) => "same_slot",
            _ => continue,
        };
        let strength = match kind {
            "same_slot" | "split" | "shared_payer" => Strength::Weak,
            _ => paper,
        };
        // `b` got from `a`, except the creator's "_by" links.
        let (from, to) = match o.how.as_deref() {
            Some("funded_by" | "sent_by" | "paid_by") => (o.b, o.a),
            _ => (o.a, o.b),
        };
        let mut l = Link::new(from, to, kind, strength);
        l.via = o.via;
        l.coins.insert(o.coin);
        l.txs.extend(o.txs.iter().cloned());
        out.push(l);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::community::forensics::confound;
    use crate::community::forensics::tape::{Alt, Checked, Coin, Funding, Own1};

    fn base() -> (Tape, u32) {
        let mut t = Tape::default();
        let c = t.coin(Coin {
            mint: "M".into(),
            symbol: None,
            graduated_at: 1000,
            anchor: 5_000,
            pool_done: true,
            curve_done: false,
            creator: None,
        });
        (t, c)
    }

    fn find<'a>(ls: &'a [Link], t: &Tape, kind: &str, a: &str, b: &str) -> Option<&'a Link> {
        let (x, y) = (t.names.get(a)?, t.names.get(b)?);
        ls.iter()
            .find(|l| l.kind == kind && l.pair() == (x.min(y), x.max(y)))
    }

    fn use_alt(t: &mut Tape, c: u32, w: &str, alt: Id) {
        let payer = t.names.id(w);
        t.alt_uses.push(AltUse {
            alt,
            payer,
            sig: format!("{w}-sig"),
            coin: c,
            ev: "e".into(),
        });
    }

    /// F4: a combination's users are paired in full, or with a cap only
    /// the pairs among that many of them (the same ones whatever the
    /// tape's order): 600 payers sharing one make 179,700 links unfiltered
    /// without the cap, at most 19,900 with it.
    #[test]
    fn a_capped_combination_pairs_a_seeded_sample_of_its_users() {
        let (mut t, c) = base();
        let combo = Combo {
            cu_limit: Some(140_000),
            cu_price: Some(5_000),
            tip: None,
            programs: t.texts.id("pAMM"),
            opens: t.texts.id("ata"),
        };
        for i in 0..600 {
            let w = format!("U{i:04}");
            let payer = t.names.id(&w);
            t.combos.push(ComboUse {
                payer,
                combo: combo.clone(),
                txs: 1,
                sig: format!("s{i}"),
                coin: c,
                ev: "e".into(),
            });
        }
        let none = Confounds::default();
        let count = |p: &Params| {
            links(&t, &none, p)
                .iter()
                .filter(|l| l.kind == "same_settings")
                .count()
        };
        assert_eq!(count(&Params::default()), 600 * 599 / 2);
        let capped = Params {
            settings_cap: Some((200, 7)),
            ..Params::default()
        };
        assert_eq!(count(&capped), 200 * 199 / 2);
        // The sample: deterministic, and the tape's order doesn't change it.
        let ids: Vec<Id> = (0..600)
            .map(|i| t.names.get(&format!("U{i:04}")).unwrap())
            .collect();
        let a = sampled(&t, ids.clone(), Some((200, 7)));
        let mut rev = ids.clone();
        rev.reverse();
        assert_eq!(a, sampled(&t, rev, Some((200, 7))));
        assert_eq!(a.len(), 200);
        assert_ne!(
            a,
            sampled(&t, ids.clone(), Some((200, 8))),
            "the seed chooses"
        );
        assert_eq!(sampled(&t, ids[..50].to_vec(), Some((200, 7))).len(), 50);
    }

    #[test]
    fn a_payer_links_to_its_traders_and_a_relayer_to_none() {
        let (mut t, c) = base();
        let p = Params {
            hub_fan_in: 4,
            ..Params::default()
        };
        for (i, w) in ["T1", "T2"].iter().enumerate() {
            t.swap(
                c,
                w,
                "PAY",
                &format!("p{i}"),
                0,
                5_100 + i as i64,
                true,
                1,
                "ev1",
            );
        }
        for i in 0..5 {
            t.swap(
                c,
                &format!("U{i}"),
                "RELAY",
                &format!("r{i}"),
                0,
                5_200,
                true,
                1,
                "ev2",
            );
        }
        // A one-signer transaction (a program signed for the trader): no link.
        t.swap(c, "T9", "PAY2", "one", 0, 5_300, true, 1, "e");
        t.signers
            .insert(crate::community::forensics::tape::tx_hash("one"), 1);
        let conf = confound::classify(&t, &p);
        let ls = links(&t, &conf, &p);
        let l = find(&ls, &t, "paid_for", "PAY", "T1").unwrap();
        assert_eq!(l.strength, Strength::Strong);
        assert_eq!(l.from, t.names.get("PAY").unwrap());
        let r = l.refs.iter().next().unwrap();
        assert_eq!(
            (r.wallet, r.slot, r.buy),
            (t.names.get("T1").unwrap(), 5_100, true)
        );
        assert_eq!(
            find(&ls, &t, "shared_payer", "T1", "T2").unwrap().strength,
            Strength::Weak
        );
        assert!(
            ls.iter().all(|l| l.from != t.names.get("RELAY").unwrap()),
            "a hub"
        );
        assert!(find(&ls, &t, "paid_for", "PAY2", "T9").is_none());
    }

    #[test]
    fn tables_link_by_their_authority_or_as_shared_tooling() {
        let (mut t, c) = base();
        let p = Params::default();
        let (owned, loose) = (t.names.id("ALT1"), t.names.id("ALT2"));
        use_alt(&mut t, c, "A", owned);
        use_alt(&mut t, c, "B", owned);
        use_alt(&mut t, c, "C", loose);
        use_alt(&mut t, c, "D", loose);
        let auth = t.names.id("A");
        t.alts.insert(
            owned,
            Alt {
                authority: Some(auth),
                ev: Some("altev".into()),
            },
        );
        let conf = confound::classify(&t, &p);
        let ls = links(&t, &conf, &p);
        let l = find(&ls, &t, "alt_authority", "A", "B").unwrap();
        assert_eq!(l.from, auth);
        assert_eq!(l.strength, Strength::Strong);
        assert!(l.evs.contains("altev") && l.txs.contains("B-sig"));
        let s = find(&ls, &t, "shared_alt", "C", "D").unwrap();
        assert_eq!(s.strength, Strength::Moderate);
        assert_eq!(s.via, Some(loose));
        assert!(find(&ls, &t, "shared_alt", "A", "B").is_none());
    }

    /// F8: a table whose authority is a service (or a hub) is a service's
    /// tooling: its users are never linked, not even as `shared_alt`.
    #[test]
    fn a_services_table_links_nobody() {
        let (mut t, c) = base();
        let p = Params::default();
        let alt = t.names.id("SVCALT");
        use_alt(&mut t, c, "E", alt);
        use_alt(&mut t, c, "F", alt);
        let svc = t.names.id("SVC");
        t.alts.insert(
            alt,
            Alt {
                authority: Some(svc),
                ev: None,
            },
        );
        t.checked.insert(
            svc,
            Checked {
                service: true,
                transactions: 1000,
                span_s: Some(60),
                ev: None,
            },
        );
        let ls = links(&t, &confound::classify(&t, &p), &p);
        assert!(find(&ls, &t, "shared_alt", "E", "F").is_none(), "{ls:?}");
        assert!(ls.is_empty());
        // An authority whose small tables add up to many payers: a hub, no
        // strong authority links to its users.
        let (mut t, c) = base();
        let auth = t.names.id("AUTH");
        for k in 0..3 {
            let a = t.names.id(&format!("T{k}"));
            t.alts.insert(
                a,
                Alt {
                    authority: Some(auth),
                    ev: None,
                },
            );
            for u in 0..2 {
                use_alt(&mut t, c, &format!("U{k}{u}"), a);
            }
        }
        let p = Params {
            hub_fan_in: 6,
            ..Params::default()
        };
        let ls = links(&t, &confound::classify(&t, &p), &p);
        assert!(
            ls.iter()
                .all(|l| l.kind != "alt_authority" && l.kind != "shared_alt"),
            "{ls:?}"
        );
    }

    #[test]
    fn destinations_need_a_private_receiver_and_a_service_check_for_moderate() {
        let (mut t, c) = base();
        let p = Params {
            hub_fan_in: 5,
            ..Params::default()
        };
        let dest = |t: &mut Tape, w: &str, d: &str, sig: &str, kind: DestKind| {
            t.swap(c, w, w, sig, 0, 5_100, true, 1, "e");
            let x = DestUse {
                dest: t.names.id(d),
                wallet: t.names.id(w),
                kind,
                n: 1,
                sigs: vec![sig.to_string()],
                coins: vec![c],
                evs: vec!["e".into()],
            };
            t.dests.push(x);
        };
        dest(&mut t, "A", "SINK", "d1", DestKind::SolOut);
        dest(&mut t, "B", "SINK", "d2", DestKind::RentReturn);
        dest(&mut t, "C", "B", "d3", DestKind::RentReturn);
        for i in 0..6 {
            dest(
                &mut t,
                &format!("X{i}"),
                "TERMINAL",
                &format!("x{i}"),
                DestKind::SolOut,
            );
        }
        let tip = t.names.id("TIP");
        t.tips.insert(tip);
        let conf = confound::classify(&t, &p);
        let ls = links(&t, &conf, &p);
        let s = find(&ls, &t, "shared_destination", "A", "B").unwrap();
        assert_eq!(s.strength, Strength::Weak, "not read yet");
        assert!(s.txs.contains("d1") && s.txs.contains("d2"));
        let r = find(&ls, &t, "rent_to", "C", "B").unwrap();
        assert_eq!(r.strength, Strength::Strong);
        assert!(ls.iter().all(|l| l.via != t.names.get("TERMINAL")));
        assert_eq!(conf.hubs[&tip].kind, "tip_account");
        // Read and not a service: moderate.
        let sink = t.names.get("SINK").unwrap();
        t.checked.insert(
            sink,
            Checked {
                service: false,
                transactions: 12,
                span_s: Some(99_999),
                ev: None,
            },
        );
        let ls = links(&t, &confound::classify(&t, &p), &p);
        let s = find(&ls, &t, "shared_destination", "A", "B").unwrap();
        assert_eq!(s.strength, Strength::Moderate);
        assert_eq!(s.via_checked, Some(false));
    }

    #[test]
    fn funding_and_the_maps_links_carry_over_by_type() {
        let (mut t, c) = base();
        let p = Params::default();
        let (f, a, b, z) = (
            t.names.id("F"),
            t.names.id("A"),
            t.names.id("B"),
            t.names.id("Z"),
        );
        for (w, at) in [(a, 100), (b, 200), (z, 900_000)] {
            t.funders.insert(
                w,
                Funding {
                    funder: f,
                    at,
                    sig: format!("fund{w}"),
                    ev: None,
                },
            );
        }
        t.funded.insert(f, 3);
        t.own1.push(Own1 {
            a,
            b,
            kind: "bundle".into(),
            strength: "likely".into(),
            via: None,
            how: None,
            txs: vec!["sl".into()],
            coin: c,
        });
        t.own1.push(Own1 {
            a: z,
            b,
            kind: "token_transfer".into(),
            strength: "certain".into(),
            via: None,
            how: None,
            txs: vec!["tt".into()],
            coin: c,
        });
        let conf = confound::classify(&t, &p);
        let ls = links(&t, &conf, &p);
        assert_eq!(
            find(&ls, &t, "funded", "F", "A").unwrap().strength,
            Strength::Strong
        );
        assert!(find(&ls, &t, "shared_funder", "A", "B").is_some());
        assert!(
            find(&ls, &t, "shared_funder", "A", "Z").is_none(),
            "72 hours"
        );
        assert_eq!(
            find(&ls, &t, "same_slot", "A", "B").unwrap().strength,
            Strength::Weak
        );
        assert_eq!(
            find(&ls, &t, "sent", "Z", "B").unwrap().strength,
            Strength::Strong
        );
        // A funder of many wallets makes nothing.
        t.funded.insert(f, 500);
        let ls = links(&t, &confound::classify(&t, &p), &p);
        assert!(find(&ls, &t, "funded", "F", "A").is_none());
    }
}
