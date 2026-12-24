//! Co-signed evidence from the tape (hidden ownership item 3; spec
//! docs/ownership-2.md §4c): a transaction in which several
//! wallets each swapped. PumpSwap's and pump.fun's swaps require their
//! `user` to sign, so every one of those wallets signed the same message:
//! Meiklejohn's "multi-input" heuristic on Solana, the one link the
//! literature calls safe. Pure.
//!
//! Also (b): the signers of a transfer the money paths read again and the
//! brain decoded (`Tape::paths.txs`). Both sources are counted together:
//! a wallet's co-signers are every wallet it signed with in either, so a
//! pair gets one link, at one strength.
//!
//! Guards: a wallet off the ed25519 curve (a program's account acting as
//! the swap's user) never signs, so it never counts; and a transaction
//! whose required signatures are fewer than its trading wallets plus its
//! fee payer (a program signed for one of them) links nobody, as does one
//! whose signer count isn't known. A wallet that signed with
//! `hub_fan_in` others or more (a custodial tool) links none of them; one
//! that signed with more than three others makes moderate links. A hub
//! (the confound filters', or a funder of `hub_fan_in` wallets or more by
//! the brain's count or the money paths' reads) and a service link nobody.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::confound::{Class, Confounds};
use super::model::{Link, Strength};
use super::paths::off_curve;
use super::run::Params;
use super::tape::{Id, Ref, Tape};

/// Every `co_signed` link: the tape's multi-wallet transactions and the
/// signers of the transfers the brain decoded, counted together.
pub fn links(t: &Tape, c: &Confounds, p: &Params) -> Vec<Link> {
    // Transaction → its swaps (indexes).
    let mut by_tx: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, s) in t.swaps.iter().enumerate() {
        by_tx.entry(s.tx).or_default().push(i);
    }
    let fan = super::paths::fans(t);
    let ok = |w: Id| {
        !c.is_hub(w)
            && !c.has(w, Class::Service)
            && !t.is_service(w)
            && fan.get(&w).copied().unwrap_or(0) < p.hub_fan_in
    };
    // Pair → the swaps that show it, and the decoded transfers that do;
    // each wallet's co-signers across both.
    let mut pairs: BTreeMap<(Id, Id), Vec<usize>> = BTreeMap::new();
    let mut signed: BTreeMap<(Id, Id), Vec<&String>> = BTreeMap::new();
    let mut with: HashMap<Id, BTreeSet<Id>> = HashMap::new();
    let join = |ws: &[Id], with: &mut HashMap<Id, BTreeSet<Id>>| {
        let mut out = vec![];
        for a in 0..ws.len() {
            for b in a + 1..ws.len() {
                with.entry(ws[a]).or_default().insert(ws[b]);
                with.entry(ws[b]).or_default().insert(ws[a]);
                out.push((ws[a].min(ws[b]), ws[a].max(ws[b])));
            }
        }
        out
    };
    let mut txs: Vec<(&u64, &Vec<usize>)> = by_tx.iter().filter(|(_, v)| v.len() >= 2).collect();
    txs.sort_unstable_by_key(|(k, _)| **k);
    for (tx, idx) in txs {
        let wallets: BTreeSet<Id> = idx.iter().map(|i| t.swaps[*i].wallet).collect();
        if wallets.len() < 2 {
            continue;
        }
        let payer = t.swaps[idx[0]].payer;
        let mut needed = wallets.clone();
        needed.insert(payer);
        match t.signers.get(tx) {
            Some(n) if (*n as usize) >= needed.len() => {}
            _ => continue,
        }
        if wallets.iter().any(|w| off_curve(t.name(*w))) {
            continue;
        }
        let ws: Vec<Id> = wallets.into_iter().filter(|w| ok(*w)).collect();
        for k in join(&ws, &mut with) {
            // Only the pair's own swaps (a transaction can carry others').
            pairs.entry(k).or_default().extend(
                idx.iter()
                    .copied()
                    .filter(|i| t.swaps[*i].wallet == k.0 || t.swaps[*i].wallet == k.1),
            );
        }
    }
    // The transfers the brain decoded: two of their signers that are both
    // wallets the run knows (traders, payers, path wallets).
    let mut sigs: Vec<&String> = t.paths.txs.keys().collect();
    sigs.sort();
    for sig in sigs {
        let x = &t.paths.txs[sig];
        if !x.ok || x.signers.len() < 2 || x.signers.len() >= p.hub_fan_in {
            continue;
        }
        let mut ws: Vec<Id> = x
            .signers
            .iter()
            .filter(|s| super::exchanges::hot_wallet(s).is_none())
            .filter_map(|s| t.names.get(s))
            .filter(|w| ok(*w))
            .collect();
        ws.sort_unstable();
        ws.dedup();
        for k in join(&ws, &mut with) {
            signed.entry(k).or_default().push(sig);
        }
    }
    let keys: BTreeSet<(Id, Id)> = pairs.keys().chain(signed.keys()).copied().collect();
    let mut out = vec![];
    for (a, b) in keys {
        let n = with[&a].len().max(with[&b].len());
        if n >= p.hub_fan_in {
            continue;
        }
        let strength = if n <= 3 {
            Strength::Strong
        } else {
            Strength::Moderate
        };
        let mut l = Link::new(a, b, "co_signed", strength);
        l.base = Some(n);
        for i in pairs.get(&(a, b)).into_iter().flatten().take(16) {
            let s = &t.swaps[*i];
            l.coins.insert(s.coin);
            l.refs.insert(Ref {
                coin: s.coin,
                wallet: s.wallet,
                slot: s.slot,
                buy: s.buy,
            });
        }
        for sig in signed.get(&(a, b)).into_iter().flatten().take(16) {
            l.txs.insert((*sig).clone());
            if let Some(e) = &t.paths.txs[*sig].ev {
                l.evs.insert(e.clone());
            }
        }
        out.push(l);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::community::forensics::confound;
    use crate::community::forensics::tape::{Coin, tx_hash};

    fn addr(n: u8) -> String {
        mb_types::Pubkey::new([n; 32]).to_string()
    }

    /// A wallet's address (a real key's: on the curve).
    fn key(n: u8) -> String {
        use solana_signer::Signer;
        solana_keypair::Keypair::new_from_array([n; 32])
            .pubkey()
            .to_string()
    }

    fn tape() -> (Tape, u32) {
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

    #[test]
    fn wallets_trading_in_one_transaction_signed_it() {
        let (mut t, c) = tape();
        let p = Params::default();
        let (a, b, d) = (key(1), key(2), key(3));
        // A pays; A, B and D each buy in one transaction with three
        // required signatures.
        for w in [&a, &b, &d] {
            t.swap(c, w, &a, "bundle", 0, 5_001, true, 1, "e");
        }
        t.signers.insert(tx_hash("bundle"), 3);
        let conf = confound::classify(&t, &p);
        let ls = links(&t, &conf, &p);
        assert_eq!(ls.len(), 3, "{ls:?}");
        assert!(
            ls.iter()
                .all(|l| l.kind == "co_signed" && l.strength == Strength::Strong)
        );
        assert!(ls.iter().all(|l| l.refs.len() == 2));
        // Two signatures for three wallets: a program signed for one; no link.
        t.signers.insert(tx_hash("bundle"), 2);
        assert!(links(&t, &confound::classify(&t, &p), &p).is_empty());
        // Unknown signer count: no link.
        t.signers.clear();
        assert!(links(&t, &confound::classify(&t, &p), &p).is_empty());
    }

    #[test]
    fn programs_never_sign_and_many_co_signers_make_a_hub() {
        let (mut t, c) = tape();
        let p = Params {
            hub_fan_in: 5,
            ..Params::default()
        };
        // A program's account (off curve) as one swap's user.
        let pda =
            crate::community::live::ata(&key(1), crate::community::live::TOKEN_PROGRAM, &addr(5))
                .unwrap();
        assert!(off_curve(&pda));
        t.swap(c, &key(1), &key(1), "route", 0, 5_001, true, 1, "e");
        t.swap(c, &pda, &key(1), "route", 1, 5_001, true, 1, "e");
        t.signers.insert(tx_hash("route"), 2);
        assert!(links(&t, &confound::classify(&t, &p), &p).is_empty());
        // One key signing with six others across transactions: a hub.
        let (mut t, c) = tape();
        for k in 0..6u8 {
            let sig = format!("t{k}");
            t.swap(c, &key(9), &key(9), &sig, 0, 5_010, true, 1, "e");
            t.swap(c, &key(20 + k), &key(9), &sig, 1, 5_010, true, 1, "e");
            t.signers.insert(tx_hash(&sig), 2);
        }
        assert!(links(&t, &confound::classify(&t, &p), &p).is_empty());
        let p = Params::default();
        let ls = links(&t, &confound::classify(&t, &p), &p);
        assert_eq!(ls.len(), 6);
        assert!(ls.iter().all(|l| l.strength == Strength::Moderate));
    }

    /// Every co_signed link the run would keep, from every source that
    /// makes one (this and the money paths), merged per pair as the run
    /// merges them (the stronger wins).
    fn co_signed_all(t: &Tape, p: &Params) -> BTreeMap<(Id, Id), Strength> {
        let c = confound::classify(t, p);
        let mut out: BTreeMap<(Id, Id), Strength> = BTreeMap::new();
        let paths = crate::community::forensics::paths::links(t, &c, p).links;
        for l in links(t, &c, p).into_iter().chain(paths) {
            if l.kind == "co_signed" {
                let e = out.entry(l.pair()).or_insert(l.strength);
                *e = (*e).max(l.strength);
            }
        }
        out
    }

    /// A transfer the brain decoded, signed by `signers`.
    fn decoded(t: &mut Tape, sig: &str, signers: &[&String]) {
        for s in signers {
            t.names.id(s);
        }
        let x = crate::community::forensics::paths::Checked {
            ok: true,
            signers: signers.iter().map(|s| s.to_string()).collect(),
            ev: Some(format!("ev-{sig}")),
            ..Default::default()
        };
        t.paths.txs.insert(sig.to_string(), x);
    }

    /// Review F1: a key that signed decoded transfers with many wallets, one
    /// transaction each, is counted across them all: moderate above three
    /// co-signers, nothing from `hub_fan_in` on; never strong per
    /// transaction.
    #[test]
    fn decoded_transfers_count_co_signers_across_transactions() {
        let (mut t, _) = tape();
        let k = key(9);
        let others: Vec<String> = (20..28u8).map(key).collect();
        for (i, w) in others.iter().enumerate() {
            decoded(&mut t, &format!("d{i}"), &[&k, w]);
        }
        let p = Params::default();
        let all = co_signed_all(&t, &p);
        assert_eq!(all.len(), 8, "{all:?}");
        assert!(all.values().all(|s| *s == Strength::Moderate), "{all:?}");
        // The links carry the decoded transactions and their answers.
        let ls = links(&t, &confound::classify(&t, &p), &p);
        assert!(ls.iter().all(|l| l.txs.len() == 1 && l.evs.len() == 1));
        assert!(ls.iter().all(|l| l.base == Some(8)));
        // Signed with as many as the hub threshold: a custodial tool, no link.
        let p = Params {
            hub_fan_in: 8,
            ..Params::default()
        };
        assert!(co_signed_all(&t, &p).is_empty());
    }

    /// Review F1: a pair the tape shows co-signed at moderate (a wallet with
    /// four co-signers) and a decoded transfer shows too stays moderate.
    #[test]
    fn a_decoded_transfer_never_raises_the_tapes_moderate() {
        let (mut t, c) = tape();
        let a = key(1);
        for k in 0..4u8 {
            let sig = format!("t{k}");
            t.swap(c, &a, &a, &sig, 0, 5_010, true, 1, "e");
            t.swap(c, &key(30 + k), &a, &sig, 1, 5_010, true, 1, "e");
            t.signers.insert(tx_hash(&sig), 2);
        }
        let b = key(30);
        decoded(&mut t, "d", &[&a, &b]);
        let p = Params::default();
        let all = co_signed_all(&t, &p);
        let (ia, ib) = (t.names.get(&a).unwrap(), t.names.get(&b).unwrap());
        assert_eq!(all[&(ia.min(ib), ia.max(ib))], Strength::Moderate);
        // One link for the pair, with the tape's swaps and the decoded
        // transaction both.
        let ls = links(&t, &confound::classify(&t, &p), &p);
        let l: Vec<&Link> = ls
            .iter()
            .filter(|l| l.pair() == (ia.min(ib), ia.max(ib)))
            .collect();
        assert_eq!(l.len(), 1);
        assert!(l[0].txs.contains("d") && !l[0].refs.is_empty());
    }

    /// Review F1: a funder of many wallets by the money paths' reads is a hub:
    /// the transfers it signed link nobody.
    #[test]
    fn a_funder_hub_by_the_reads_co_signs_nothing() {
        let (mut t, _) = tape();
        let (h, w) = (key(9), key(10));
        decoded(&mut t, "d", &[&h, &w]);
        let p = Params::default();
        assert_eq!(co_signed_all(&t, &p).len(), 1);
        let hid = t.names.get(&h).unwrap();
        for k in 0..p.hub_fan_in {
            let id = t.names.id(&format!("funded-{k}"));
            t.paths.funding.insert(
                id,
                Some(crate::community::forensics::paths::Step {
                    funder: hid,
                    sig: format!("f{k}"),
                    at: 1,
                    lamports: 1_000_000_000,
                    ev: None,
                    raw: false,
                }),
            );
        }
        assert!(co_signed_all(&t, &p).is_empty());
    }

    /// Review F9: a pair's evidence is its own swaps, even when the
    /// transaction's first sixteen swaps are another wallet's.
    #[test]
    fn a_pairs_evidence_is_its_own_swaps() {
        let (mut t, c) = tape();
        let (a, b, d) = (key(1), key(2), key(3));
        for i in 0..16 {
            t.swap(c, &a, &a, "big", i, 5_001, true, 1, "e");
        }
        t.swap(c, &b, &a, "big", 16, 5_001, true, 1, "e");
        t.swap(c, &d, &a, "big", 17, 5_001, true, 1, "e");
        t.signers.insert(tx_hash("big"), 3);
        let p = Params::default();
        let ls = links(&t, &confound::classify(&t, &p), &p);
        assert_eq!(ls.len(), 3);
        let (ib, id) = (t.names.get(&b).unwrap(), t.names.get(&d).unwrap());
        let bd = ls
            .iter()
            .find(|l| l.pair() == (ib.min(id), ib.max(id)))
            .unwrap();
        assert_eq!(bd.refs.len(), 2, "{bd:?}");
        assert!(bd.refs.iter().all(|r| r.wallet == ib || r.wallet == id));
        assert!(!bd.coins.is_empty());
    }

    /// The recorded bundle (2026-12-21, a PumpSwap pool's first slot): the
    /// tape's own decoder finds four buys by four wallets in one
    /// transaction with four signatures; they co-signed, pairwise.
    #[test]
    fn a_recorded_four_wallet_bundle_is_co_signed() {
        let p = format!(
            "{}/tests/fixtures/community/forensics/cosigned-bundle.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        let tx = &v["answer"]["result"];
        let found = crate::community::wallets::decode::swaps_in_tx(tx);
        assert_eq!(found.swaps.len(), 4);
        let sig = tx["transaction"]["signatures"][0].as_str().unwrap();
        let keys = crate::community::live::account_keys(tx);
        let (mut t, c) = tape();
        for (i, (s, _)) in found.swaps.iter().enumerate() {
            assert!(s.buy);
            t.swap(
                c,
                &s.wallet,
                &keys[0],
                sig,
                i as i16,
                tx["slot"].as_i64().unwrap(),
                true,
                1,
                "e",
            );
        }
        let n = tx["transaction"]["message"]["header"]["numRequiredSignatures"]
            .as_i64()
            .unwrap();
        t.signers.insert(tx_hash(sig), n as i16);
        let p = Params::default();
        let ls = links(&t, &confound::classify(&t, &p), &p);
        assert_eq!(ls.len(), 6, "four wallets, six pairs");
        assert!(ls.iter().all(|l| l.strength == Strength::Strong
            && l.channel() == crate::community::forensics::model::Channel::Ownership));
        assert_eq!(crate::community::forensics::model::tier("co_signed"), 0);
    }
}
