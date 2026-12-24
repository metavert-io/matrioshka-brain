//! The money paths on recorded mainnet answers
//! (`tests/fixtures/community/forensics/`, read-only, 2026-12-21) and on
//! synthetic graphs.

use super::*;
use crate::community::forensics::confound;
use crate::community::forensics::exchanges::{self, Recv};
use crate::community::forensics::tape::{Checked as Svc, Coin, Funding};

fn fixture(name: &str) -> Value {
    let p = format!(
        "{}/tests/fixtures/community/forensics/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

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

fn base() -> (Tape, u32) {
    let mut t = Tape::default();
    let c = t.coin(Coin {
        mint: addr(250),
        symbol: None,
        graduated_at: 1_000_000,
        anchor: 5_000,
        pool_done: true,
        curve_done: false,
        creator: None,
    });
    t.paths.hops = 3;
    (t, c)
}

/// A wallet's funding read, from the recorded answer.
fn fund(t: &mut Tape, paths: &Value, w: &str) {
    let flows = Flow::all(&paths["funding"][w]["result"]);
    let id = t.names.id(w);
    let step = first_funding(w, &flows).map(|f| Step {
        funder: t.names.id(&f.from),
        sig: f.sig.clone(),
        at: f.at,
        lamports: f.amount,
        ev: Some("ev".into()),
        raw: false,
    });
    t.paths.funding.insert(id, step);
}

/// A recorded transaction, decoded by the brain.
fn decoded(t: &mut Tape, paths: &Value, sig: &str) {
    let mut x = decode(&paths["transactions"][sig]["result"]);
    x.ev = Some(format!("tx-{}", &sig[..6]));
    t.paths.txs.insert(sig.to_string(), x);
}

fn link<'a>(ls: &'a [Link], t: &Tape, kind: &str, a: &str, b: &str) -> Option<&'a Link> {
    let (x, y) = (t.names.get(a)?, t.names.get(b)?);
    ls.iter()
        .find(|l| l.kind == kind && l.pair() == (x.min(y), x.max(y)))
}

const W62: &str = "62et6Xmnqb4okzzJcfRuTuCDGK2afau58xFxfuyn5V7C";
const W51: &str = "51ftAYx5Pm9Z8rSCdZfoTnSXgNkyyfVhnib9sW5saDrs";
const E1K: &str = "E1kuDi6GjugW3yv3WbUr7WHfqX69M7LeiA2zdoYq1qP5";
const FMD: &str = "FMD8Db2Zm5949pFQa8GYaLXTMqqRoY3DdePNs1XxgMuF";
const B89: &str = "89sNMWmM3Mm2zdZ7sSyostbNpNdvED7aF6mtRfJuwf5e";
const F8U: &str = "F8ujsh4FTRMqS22oMwJoFHjnhgGfER4nxDfo7QRcqYMN";
const TX62: &str =
    "2hnL67GF3jdHTLcpCCS1DGX7nL7SaDuYAoYR3x9yLjJCZL3Qd7m6XAjqMs1MRrq9E5QcsjeVbecVgJN1nazB9tMN";
const TXE1: &str =
    "SmvLtM3f5BpdbjiXGbv9aacUgWwF7DppZZFA7up1gxqvoNbxAquRKsruuDJYitoTdUVEceAJ9ALcz1BrCqEyFFJ";
const TXF8: &str =
    "2snHpTaCtkZGX2WXLvCvhd5kwVR7BHBTpgn5hiMuxKPETMRztZ2MsnWZjy9UaBntRj4by6PLN5uKzHL4rUkM7JwM";

/// The recorded bundle: four wallets bought in the pool's first slot; two
/// more traders' first SOL came, two transfers back each, from the wallet
/// that opened the four's accounts.
fn bundle() -> (Tape, Value) {
    let paths = fixture("paths.json");
    let (mut t, c) = base();
    for (i, w) in [W62, E1K, F8U].iter().enumerate() {
        t.swap(
            c,
            w,
            w,
            &format!("buy{i}"),
            0,
            5_001 + i as i64,
            true,
            1,
            "e",
        );
    }
    for w in [W62, W51, E1K, FMD, B89, F8U] {
        fund(&mut t, &paths, w);
    }
    (t, paths)
}

#[test]
fn recorded_transfers_parse_and_the_first_funding_is_the_oldest_payment() {
    let paths = fixture("paths.json");
    let flows = Flow::all(&paths["funding"][W62]["result"]);
    assert!(flows.len() >= 3);
    let f = first_funding(W62, &flows).unwrap();
    assert_eq!((f.from.as_str(), f.sig.as_str()), (W51, TX62));
    assert_eq!(f.amount, 3_817_961_494);
    assert_eq!(Flow::from_compact(&f.compact()).as_ref(), Some(f));
    let rows = Flow::all(&paths["funding"][F8U]["result"]);
    let f8 = first_funding(F8U, &rows).unwrap();
    assert_eq!((f8.from.as_str(), f8.amount), (B89, 1_488_440));
}

/// The second decoder: the recorded transactions' balances and signers
/// stand behind Helius's rows where they should and refuse the one that
/// describes rent paid for someone else's token account.
#[test]
fn the_brains_decode_confirms_real_funding_and_refuses_rent_for_an_account() {
    let paths = fixture("paths.json");
    let x = decode(&paths["transactions"][TX62]["result"]);
    assert!(x.ok);
    assert_eq!(x.signers, vec![B89.to_string(), W51.to_string()]);
    let rows = Flow::all(&paths["funding"][W62]["result"]);
    let hop1 = first_funding(W62, &rows).unwrap();
    assert!(x.shows(hop1), "51ft signed; 62et gained");
    let rows = Flow::all(&paths["funding"][W51]["result"]);
    assert!(
        x.shows(first_funding(W51, &rows).unwrap()),
        "89sN paid; 51ft signed"
    );
    // 89sN only paid the rent of F8uj's wrapped-SOL account: F8uj gained no
    // SOL and didn't sign.
    let y = decode(&paths["transactions"][TXF8]["result"]);
    let rows = Flow::all(&paths["funding"][F8U]["result"]);
    assert!(!y.shows(first_funding(F8U, &rows).unwrap()));
    // A failed transaction shows nothing.
    let mut bad = paths["transactions"][TX62]["result"].clone();
    bad["meta"]["err"] = json!({"InstructionError": [0, "Custom"]});
    assert!(!decode(&bad).shows(hop1));
}

#[test]
fn a_recorded_chain_meets_two_transfers_back_on_each_side() {
    let (mut t, paths) = bundle();
    let p = Params::default();
    let conf = confound::classify(&t, &p);
    // Nothing decoded yet: no link, every transfer is pending.
    let f = links(&t, &conf, &p);
    assert!(
        f.links.iter().all(|l| l.kind != "funded_via"),
        "{:?}",
        f.links
    );
    assert!(f.pending.contains(TX62) && f.pending.contains(TXE1));
    // Decoded: 62et ← 51ft ← 89sN and E1ku ← FMD8 ← 89sN meet at 89sN.
    for s in [TX62, TXE1, TXF8] {
        decoded(&mut t, &paths, s);
    }
    let f = links(&t, &conf, &p);
    let l = link(&f.links, &t, "funded_via", W62, E1K).expect("funded_via");
    assert_eq!(l.via, t.names.get(B89));
    assert_eq!(l.strength, Strength::Moderate, "two private hops a side");
    assert_eq!(l.path.len(), 4);
    assert!(l.txs.contains(TX62) && l.txs.contains(TXE1));
    assert!(l.evs.contains("tx-2hnL67") && l.evs.contains("ev"));
    assert_eq!(l.extra["meeting_point"], B89);
    // F8uj's first "SOL" was rent for its token account: its chain stops
    // there, and nothing links through it.
    assert!(link(&f.links, &t, "funded_via", W62, F8U).is_none());
    let (_, why) = chain(&t, &conf, &p, &fans(&t), t.names.get(F8U).unwrap());
    assert_eq!(why, Stop::Unconfirmed);
    // The decoded transactions' two signers co-signed (`cosign` makes it,
    // counted with the tape's co-signed transactions).
    assert!(link(&f.links, &t, "co_signed", B89, W51).is_none());
    let cs = crate::community::forensics::cosign::links(&t, &conf, &p);
    let cs = link(&cs, &t, "co_signed", B89, W51).expect("co_signed");
    assert!(cs.txs.contains(TX62));
    assert_eq!(f.report["links"]["funded_via"], 1);
}

#[test]
fn chains_stop_at_exchanges_services_hubs_and_their_hop_limit() {
    let paths = fixture("paths.json");
    let (mut t, c) = base();
    let p = Params::default();
    // Recorded: 63h1's first SOL came from Coinbase Hot Wallet 3; Fs9R's
    // funder was funded by Bybit Hot Wallet 1.
    let (w63, wfs) = (
        "63h1KZSKzVmS24mcB4A3G2fszzf2nM3P2XVEQBqU8hsc",
        "Fs9RN3wAsuJKPbTmtX5eek1bhW5krNH8RkQxkFAtgNfR",
    );
    let mid = "iGdFcQoyR6MKbJYcnCyuq8DigsYMjQPPRDsxeeYrcBKV";
    for w in [w63, wfs] {
        t.swap(c, w, w, w, 0, 5_100, true, 1, "e");
        fund(&mut t, &paths, w);
    }
    let mid_full = Flow::all(&paths["funding"][wfs]["result"])[0].from.clone();
    assert!(mid_full.starts_with(&mid[..6]), "{mid_full}");
    fund(&mut t, &paths, &mid_full);
    let conf = confound::classify(&t, &p);
    let fan = fans(&t);
    let (ch, why) = chain(&t, &conf, &p, &fan, t.names.get(w63).unwrap());
    assert_eq!((ch.len(), why), (0, Stop::Exchange));
    let (ch, why) = chain(&t, &conf, &p, &fan, t.names.get(wfs).unwrap());
    assert_eq!((ch.len(), why), (1, Stop::Exchange));
    // A synthetic chain A ← B ← C ← D ← E: three hops, then the limit.
    let (mut t, c) = base();
    let ids: Vec<String> = (1..=5).map(key).collect();
    t.swap(c, &ids[0], &ids[0], "s", 0, 5_100, true, 1, "e");
    for k in 0..4 {
        let (w, f) = (t.names.id(&ids[k]), t.names.id(&ids[k + 1]));
        t.paths.funding.insert(
            w,
            Some(Step {
                funder: f,
                sig: format!("f{k}"),
                at: 100,
                lamports: 1_000_000_000,
                ev: None,
                raw: false,
            }),
        );
    }
    let a = t.names.get(&ids[0]).unwrap();
    let conf = confound::classify(&t, &p);
    let (ch, why) = chain(&t, &conf, &p, &fans(&t), a);
    assert_eq!((ch.len(), why), (3, Stop::Hops));
    // The third funder acts for many (relayer rule): the chain stops before it.
    let s = t.names.get(&ids[3]).unwrap();
    t.checked.insert(
        s,
        Svc {
            service: true,
            transactions: 1000,
            span_s: Some(60),
            ev: None,
        },
    );
    let (ch, why) = chain(&t, &conf, &p, &fans(&t), a);
    assert_eq!((ch.len(), why), (2, Stop::Service));
    // The second funded many wallets: a hub.
    t.checked.clear();
    t.funded.insert(t.names.get(&ids[2]).unwrap(), 50);
    let conf = confound::classify(&t, &p);
    let (ch, why) = chain(&t, &conf, &p, &fans(&t), a);
    assert_eq!((ch.len(), why), (1, Stop::Hub));
    // The ownership map's funder is the first step, as read from the raw
    // transaction.
    let (mut t, _) = base();
    let (w, f) = (t.names.id(&key(1)), t.names.id(&key(2)));
    t.funders.insert(
        w,
        Funding {
            funder: f,
            at: 1,
            sig: "raw".into(),
            ev: None,
        },
    );
    assert!(step(&t, w).unwrap().unwrap().raw);
}

/// A synthetic money graph: candidates A and B both send SOL to X.
fn sweeps(x_class: Recv, decoded_ok: bool) -> (Tape, Found) {
    let (mut t, c) = base();
    let (a, b, x) = (key(1), key(2), x_class.address.clone());
    for w in [&a, &b] {
        t.swap(c, w, w, w, 0, 5_100, true, 1, "e");
    }
    for (w, sig) in [(&a, "sa"), (&b, "sb")] {
        let f = Flow {
            sig: sig.into(),
            slot: 1,
            at: 1_000_100,
            from: w.clone(),
            to: x.clone(),
            mint: SOL_MINT.into(),
            amount: 2_000_000_000,
            top: true,
        };
        let id = t.names.id(w);
        t.names.id(&x);
        t.paths.outflows.insert(id, vec![(f, format!("out-{sig}"))]);
        let mut d = Checked {
            ok: decoded_ok,
            signers: vec![w.clone()],
            ..Checked::default()
        };
        d.deltas.insert((x.clone(), SOL_MINT.into()), 2_000_000_000);
        t.paths.txs.insert(sig.into(), d);
    }
    if x_class.sigs > 0 || !x_class.flows.is_empty() {
        let xid = t.names.id(&x);
        t.paths.receivers.insert(xid, x_class);
    }
    t.paths.enabled.insert("coinbase".into());
    let p = Params::default();
    let conf = confound::classify(&t, &p);
    let f = links(&t, &conf, &p);
    (t, f)
}

fn recv(x: &str, flows: Vec<(String, String, f64, i64)>, sigs: usize, span: i64) -> Recv {
    Recv {
        address: x.into(),
        flows: flows
            .into_iter()
            .map(|(from, to, sol, at)| Flow {
                sig: format!("{from}{to}{at}"),
                slot: at,
                at,
                from,
                to,
                mint: SOL_MINT.into(),
                amount: (sol * 1e9) as u64,
                top: true,
            })
            .collect(),
        sigs,
        span_s: Some(span),
        memos: 0,
        ev: vec!["recv".into()],
    }
}

#[test]
fn shared_receivers_link_only_when_read_private_and_decoded() {
    let x = key(9);
    let (a, b) = (key(1), key(2));
    let incoming = vec![
        (a.clone(), x.clone(), 2.0, 1_000_100),
        (b.clone(), x.clone(), 2.0, 1_000_100),
    ];
    // Private: common_sweep, strong (two payers).
    let (t, f) = sweeps(recv(&x, incoming.clone(), 5, 99_999), true);
    let l = link(&f.links, &t, "common_sweep", &a, &b).expect("common_sweep");
    assert_eq!(l.strength, Strength::Strong);
    assert_eq!(l.via, t.names.get(&x));
    assert!(l.txs.contains("sa") && l.txs.contains("sb"));
    assert!(l.evs.contains("out-sa"));
    assert_eq!(l.path.len(), 2);
    // Not decoded by the brain (or contradicted): nothing, and the decode is
    // asked for.
    let (t, f) = sweeps(recv(&x, incoming.clone(), 5, 99_999), false);
    assert!(link(&f.links, &t, "common_sweep", &a, &b).is_none());
    // Not read yet: nothing; counted.
    let (t, f) = sweeps(
        Recv {
            address: x.clone(),
            ..Recv::default()
        },
        true,
    );
    assert!(link(&f.links, &t, "common_sweep", &a, &b).is_none());
    assert_eq!(f.report["receivers"]["shared"]["not_read"], 1);
    // A service by the relayer rule: nothing.
    let (t, f) = sweeps(recv(&x, incoming.clone(), 1000, 70), true);
    assert!(f.links.iter().all(|l| l.via != t.names.get(&x)));
    // Paid by twenty wallets: a hub.
    let many: Vec<(String, String, f64, i64)> = (30..50u8)
        .map(|k| (key(k), x.clone(), 1.0, 1_000_000 + k as i64))
        .collect();
    let (t, f) = sweeps(recv(&x, many, 5, 99_999), true);
    assert!(f.links.iter().all(|l| l.via != t.names.get(&x)));
    // A Coinbase deposit address (forwards each receipt to Coinbase):
    // same_deposit, since Coinbase is enabled here; never common_sweep.
    let cb = "D89hHJT5Aqyx1trP6EnGY9jJUB3whgnq3aUvvCqedvzf".to_string();
    let dep = vec![
        (a.clone(), x.clone(), 2.0, 1_000_100),
        (x.clone(), cb.clone(), 2.0, 1_000_150),
        (b.clone(), x.clone(), 2.0, 1_000_200),
        (x.clone(), cb, 2.0, 1_000_250),
    ];
    let (t, f) = sweeps(recv(&x, dep.clone(), 4, 99_999), true);
    let l = link(&f.links, &t, "same_deposit", &a, &b).expect("same_deposit");
    assert_eq!(l.extra["receiver"]["exchange"], "coinbase");
    assert!(link(&f.links, &t, "common_sweep", &a, &b).is_none());
    // The same, with Coinbase not enabled: no link, counted.
    let (mut t, _) = sweeps(recv(&x, dep, 4, 99_999), true);
    t.paths.enabled.clear();
    let p = Params::default();
    let f = links(&t, &confound::classify(&t, &p), &p);
    assert!(f.links.iter().all(|l| l.kind != "same_deposit"));
    assert_eq!(
        f.report["receivers"]["deposits_of_exchanges_not_enabled"]["coinbase"],
        1
    );
}

#[test]
fn recorded_tip_services_paid_by_two_traders_link_nobody() {
    let paths = fixture("paths.json");
    let rec = fixture("receivers.json");
    let (mut t, c) = base();
    let (fs, fnn) = (
        "Fs9RN3wAsuJKPbTmtX5eek1bhW5krNH8RkQxkFAtgNfR",
        "Fn9n3ftUzjhcmoLwXbTqJdATzamCp3xPEu4LmLSS8ELr",
    );
    let dtt = "DttWaMuVvTiduZRnguLF7jNxTgiMBZ1hyAumKUiL2KRL";
    for w in [fs, fnn] {
        t.swap(c, w, w, w, 0, 5_100, true, 1, "e");
        let id = t.names.id(w);
        let out: Vec<(Flow, String)> = Flow::all(&paths["outflows"][w]["result"])
            .into_iter()
            .filter(|f| f.from == w && f.top && f.amount >= SWEEP_MIN_LAMPORTS)
            .map(|f| (f, "out".into()))
            .collect();
        assert!(out.iter().any(|(f, _)| f.to == dtt));
        for (f, _) in &out {
            t.names.id(&f.to);
        }
        t.paths.outflows.insert(id, out);
    }
    let r = Recv::read(
        dtt,
        &rec["receivers"][dtt]["transfers"]["result"],
        &rec["receivers"][dtt]["signatures"]["result"],
    );
    assert!(r.service(), "1,000 signatures in about a minute");
    assert_eq!(exchanges::classify(&r, 20), exchanges::Class::Service);
    let id = t.names.id(dtt);
    t.paths.receivers.insert(id, r);
    let p = Params::default();
    let f = links(&t, &confound::classify(&t, &p), &p);
    assert!(f.links.iter().all(|l| l.via != Some(id)), "{:?}", f.links);
    // 89sN's latest 1,000 signatures span hours: not a service.
    let s = &rec["signatures"][B89]["result"];
    assert!(crate::community::ownership::read::service_of(B89, s).is_none());
}

#[test]
fn consolidated_needs_two_senders_before_the_sale_and_the_brains_decode() {
    let (mut t, c) = base();
    let mint = t.coins[c as usize].mint.clone();
    let (s, a, b, late) = (key(1), key(2), key(3), key(4));
    // S sold the coin 100 slots after graduation (about 40 s).
    t.swap(c, &s, &s, "sell", 0, 5_100, false, 1, "e");
    for w in [&a, &b] {
        t.swap(c, w, w, w, 0, 5_001, true, 1, "e");
    }
    let sid = t.names.id(&s);
    let flow = |from: &str, at: i64| Flow {
        sig: format!("c-{from}"),
        slot: at,
        at,
        from: from.into(),
        to: s.clone(),
        mint: mint.clone(),
        amount: 5_000_000,
        top: true,
    };
    let fs = vec![
        (flow(&a, 1_000_010), "ca".to_string()),
        (flow(&b, 1_000_020), "cb".to_string()),
        (flow(&late, 1_009_000), "cl".to_string()),
    ];
    for (f, _) in &fs {
        t.names.id(&f.from);
        let mut d = Checked {
            ok: true,
            signers: vec![f.from.clone()],
            ..Checked::default()
        };
        d.deltas.insert((s.clone(), mint.clone()), 5_000_000);
        t.paths.txs.insert(f.sig.clone(), d);
    }
    t.paths.coin_in.insert((sid, c), fs);
    let p = Params::default();
    let conf = confound::classify(&t, &p);
    let f = links(&t, &conf, &p);
    let l: Vec<&Link> = f
        .links
        .iter()
        .filter(|l| l.kind == "consolidated")
        .collect();
    assert_eq!(l.len(), 2, "{l:?}");
    assert!(
        l.iter()
            .all(|l| l.to == sid && l.strength == Strength::Strong)
    );
    assert!(l.iter().all(|l| l.coins.contains(&c)));
    // The late one (after the sale) isn't among them.
    assert!(l.iter().all(|l| l.from != t.names.get(&late).unwrap()));
    // One sender only: no consolidation.
    t.paths.coin_in.get_mut(&(sid, c)).unwrap().remove(1);
    let f = links(&t, &conf, &p);
    assert!(f.links.iter().all(|l| l.kind != "consolidated"));
}

#[test]
fn recorded_exchange_checks_coinbase_and_okx_per_customer_kraken_not_shown() {
    let read = |ex: &str| -> Vec<Recv> {
        let v = fixture(&format!("check-{ex}.json"));
        v["samples"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| {
                Recv::read(
                    s["address"].as_str().unwrap(),
                    &s["transfers"]["result"],
                    &s["signatures"]["result"],
                )
            })
            .collect()
    };
    // The numbers in docs/ownership-2.md §4b's table. Every forward counts
    // (review F10): one Coinbase sender forwards nearly all its SOL to
    // Coinbase, but only 27 of its 39 forwards, so it is a person's wallet.
    let cb = exchanges::check("coinbase", &read("coinbase"), 20);
    assert_eq!(cb.result, "per_customer", "{}", cb.facts);
    assert_eq!(
        (
            cb.facts["sampled"].as_u64(),
            cb.facts["deposits"].as_u64(),
            cb.facts["median_senders"].as_u64()
        ),
        (Some(16), Some(14), Some(1)),
        "{}",
        cb.facts
    );
    let okx = exchanges::check("okx", &read("okx"), 20);
    assert_eq!(okx.result, "per_customer", "{}", okx.facts);
    assert_eq!(
        (
            okx.facts["sampled"].as_u64(),
            okx.facts["deposits"].as_u64(),
            okx.facts["median_senders"].as_u64()
        ),
        (Some(8), Some(6), Some(3)),
        "{}",
        okx.facts
    );
    let kr = exchanges::check("kraken", &read("kraken"), 20);
    assert_eq!(kr.result, "inconclusive", "{}", kr.facts);
    // Sampling a recorded hot wallet's incoming transfers never picks the
    // registry's own wallets or dust.
    let v = fixture("check-coinbase.json");
    let inbound = Flow::all(&v["hot"][0]["result"]);
    let s = exchanges::sample(&inbound, 8);
    assert_eq!(s.len(), 8);
    assert!(s.iter().all(|a| exchanges::hot_wallet(a).is_none()));
}

#[test]
fn the_registry_matches_the_recorded_identity_answers() {
    let v = fixture("identity.json");
    let mut labelled = std::collections::BTreeMap::new();
    for a in v["answers"].as_array().unwrap() {
        for r in a["result"].as_array().unwrap() {
            if r["category"] == "Centralized Exchange" {
                labelled.insert(
                    r["address"].as_str().unwrap().to_string(),
                    r["name"].as_str().unwrap().to_string(),
                );
            }
        }
    }
    assert_eq!(labelled.len(), exchanges::REGISTRY.len());
    for h in exchanges::REGISTRY {
        assert_eq!(labelled.get(h.address).map(String::as_str), Some(h.label));
    }
}

/// One side's first funder known from the ownership map (raw), the other's
/// chain read: they meet; two map-only transfers are left to `prints`.
#[test]
fn a_read_chain_meets_a_funder_the_ownership_map_knew() {
    let (mut t, c) = base();
    let (x, z, q, f1, m) = (key(1), key(2), key(3), key(4), key(5));
    for w in [&x, &z, &q] {
        t.swap(c, w, w, w, 0, 5_100, true, 1, "e");
    }
    let (xi, zi, qi, f1i, mi) = (
        t.names.id(&x),
        t.names.id(&z),
        t.names.id(&q),
        t.names.id(&f1),
        t.names.id(&m),
    );
    for (w, f, sig) in [(zi, mi, "rz"), (qi, mi, "rq")] {
        t.funders.insert(
            w,
            Funding {
                funder: f,
                at: 1_000,
                sig: sig.into(),
                ev: Some("map".into()),
            },
        );
    }
    let step = |f: Id, sig: &str| {
        Some(Step {
            funder: f,
            sig: sig.into(),
            at: 900,
            lamports: 2_000_000_000,
            ev: Some("read".into()),
            raw: false,
        })
    };
    t.paths.funding.insert(xi, step(f1i, "fx"));
    t.paths.funding.insert(f1i, step(mi, "f1"));
    for (sig, from, to) in [("fx", &f1, &x), ("f1", &m, &f1)] {
        let mut d = Checked {
            ok: true,
            signers: vec![from.clone()],
            ..Checked::default()
        };
        d.deltas
            .insert((to.clone(), SOL_MINT.into()), 2_000_000_000);
        t.paths.txs.insert(sig.into(), d);
    }
    let p = Params::default();
    let f = links(&t, &confound::classify(&t, &p), &p);
    let l = link(&f.links, &t, "funded_via", &x, &z).expect("funded_via");
    assert_eq!(l.via, Some(mi));
    assert_eq!(l.path.len(), 3);
    assert!(l.txs.contains("rz") && l.txs.contains("fx"));
    // Z and Q share M through the map alone: prints' shared_funder, not here.
    assert!(link(&f.links, &t, "shared_funder", &z, &q).is_none());
}

/// A transaction moving `amount` of `mint` (a coin, `decimals` places) from
/// `from` (its signer and fee payer) to `to`, for the brain's own decode.
fn token_tx(from: &str, to: &str, mint: &str, amount: u64, decimals: u8) -> Value {
    let bal = |i: usize, owner: &str, a: u64| {
        json!({"accountIndex": i, "mint": mint, "owner": owner,
               "uiTokenAmount": {"amount": a.to_string(), "decimals": decimals}})
    };
    json!({"slot": 1, "blockTime": 1, "version": 0,
           "transaction": {"signatures": ["x"],
               "message": {"header": {"numRequiredSignatures": 1, "numReadonlySignedAccounts": 0,
                                      "numReadonlyUnsignedAccounts": 0},
                           "accountKeys": [from, to, "ta", "tb"], "instructions": [], "recentBlockhash": "x"}},
           "meta": {"err": null, "fee": 5000, "preBalances": [1_000_000_000i64, 1, 2_039_280, 2_039_280],
                    "postBalances": [1_000_000_000i64 - 5000, 1, 2_039_280, 2_039_280],
                    "preTokenBalances": [bal(2, from, amount), bal(3, to, 0)],
                    "postTokenBalances": [bal(2, from, 0), bal(3, to, amount)],
                    "innerInstructions": [], "loadedAddresses": {"writable": [], "readonly": []}}})
}

/// A confirmed (or contradicted) SOL transfer for the brain's decode.
fn sol_decoded(t: &mut Tape, sig: &str, from: &str, to: &str, lamports: u64, ok: bool) {
    let mut d = Checked {
        ok,
        signers: vec![from.to_string()],
        ..Checked::default()
    };
    d.deltas
        .insert((to.to_string(), SOL_MINT.into()), lamports as i128);
    t.paths.txs.insert(sig.into(), d);
}

/// A funding step read by the money paths.
fn read_step(t: &mut Tape, w: &str, funder: &str, sig: &str) {
    let (w, f) = (t.names.id(w), t.names.id(funder));
    t.paths.funding.insert(
        w,
        Some(Step {
            funder: f,
            sig: sig.into(),
            at: 900,
            lamports: 2_000_000_000,
            ev: Some(format!("read-{sig}")),
            raw: false,
        }),
    );
}

/// Review F2: a consolidation's hops are the coin, not SOL: the stored path
/// says which mint, with its decimals and symbol; SOL hops say SOL.
#[test]
fn path_hops_carry_their_unit() {
    let (mut t, c) = base();
    t.coins[c as usize].symbol = Some("TEST".into());
    let mint = t.coins[c as usize].mint.clone();
    let (s, a, b) = (key(1), key(2), key(3));
    t.swap(c, &s, &s, "sell", 0, 5_100, false, 1, "e");
    for w in [&a, &b] {
        t.swap(c, w, w, w, 0, 5_001, true, 1, "e");
    }
    let sid = t.names.id(&s);
    let mut fs = vec![];
    for (w, sig) in [(&a, "ca"), (&b, "cb")] {
        let f = Flow {
            sig: sig.into(),
            slot: 1,
            at: 1_000_010,
            from: w.clone(),
            to: s.clone(),
            mint: mint.clone(),
            amount: 3_500_000_000_000,
            top: true,
        };
        t.names.id(w);
        let mut x = decode(&token_tx(w, &s, &mint, 3_500_000_000_000, 6));
        x.ev = Some(format!("tx-{sig}"));
        assert!(x.shows(&f));
        t.paths.txs.insert(sig.into(), x);
        fs.push((f, format!("in-{sig}")));
    }
    t.paths.coin_in.insert((sid, c), fs);
    // And a SOL path: A's first SOL from F, B's from F, F's from M (funded
    // a few hops back).
    let (f1, f2, m) = (key(4), key(5), key(6));
    read_step(&mut t, &a, &f1, "fa");
    read_step(&mut t, &f1, &m, "f1");
    read_step(&mut t, &b, &f2, "fb");
    read_step(&mut t, &f2, &m, "f2");
    for (sig, from, to) in [
        ("fa", &f1, &a),
        ("f1", &m, &f1),
        ("fb", &f2, &b),
        ("f2", &m, &f2),
    ] {
        sol_decoded(&mut t, sig, from, to, 2_000_000_000, true);
    }
    let p = Params::default();
    let an = crate::community::forensics::run::analyse(&t, &p);
    let (rows, _, _) = crate::community::forensics::job::records(&t, &an);
    let co = rows
        .iter()
        .find(|r| r.kind == "consolidated")
        .expect("consolidated");
    let hop = &co.facts["path"][0];
    assert_eq!(hop["amount"], "3500000000000");
    assert_eq!(hop["mint"], mint.as_str(), "{hop}");
    assert_eq!(hop["decimals"], 6);
    assert_eq!(hop["symbol"], "TEST");
    let fv = rows
        .iter()
        .find(|r| r.kind == "funded_via")
        .expect("funded_via");
    let hop = &fv.facts["path"][0];
    assert_eq!(hop["mint"], SOL_MINT, "{hop}");
    assert_eq!(hop["decimals"], 9);
    assert_eq!(hop["symbol"], "SOL");
}

/// Review F5: only senders whose transfers the brain's decode confirmed
/// count towards a consolidation (its two-sender minimum and its
/// strength); a contradicted one never counts, an unread one waits.
#[test]
fn consolidated_counts_only_confirmed_senders() {
    let (mut t, c) = base();
    let mint = t.coins[c as usize].mint.clone();
    let (s, a, b, d) = (key(1), key(2), key(3), key(4));
    t.swap(c, &s, &s, "sell", 0, 5_100, false, 1, "e");
    let sid = t.names.id(&s);
    let mut fs = vec![];
    for (w, sig) in [(&a, "ca"), (&b, "cb"), (&d, "cd")] {
        t.names.id(w);
        fs.push((
            Flow {
                sig: sig.into(),
                slot: 1,
                at: 1_000_010,
                from: w.clone(),
                to: s.clone(),
                mint: mint.clone(),
                amount: 5_000_000,
                top: true,
            },
            format!("in-{sig}"),
        ));
    }
    t.paths.coin_in.insert((sid, c), fs);
    let coin = |t: &mut Tape, sig: &str, from: &str, ok: bool| {
        let mut x = Checked {
            ok,
            signers: vec![from.to_string()],
            ..Checked::default()
        };
        x.deltas.insert((s.clone(), mint.clone()), 5_000_000);
        t.paths.txs.insert(sig.into(), x);
    };
    // A confirmed, B contradicted, D not read yet: one sender, no link; D's
    // transfer is asked for.
    coin(&mut t, "ca", &a, true);
    coin(&mut t, "cb", &b, false);
    let p = Params::default();
    let conf = confound::classify(&t, &p);
    let f = links(&t, &conf, &p);
    assert!(
        f.links.iter().all(|l| l.kind != "consolidated"),
        "{:?}",
        f.links
    );
    assert!(f.pending.contains("cd"));
    // D confirmed: two senders, each linked, counted as two (B never).
    coin(&mut t, "cd", &d, true);
    let f = links(&t, &conf, &p);
    let l: Vec<&Link> = f
        .links
        .iter()
        .filter(|l| l.kind == "consolidated")
        .collect();
    assert_eq!(l.len(), 2, "{l:?}");
    assert!(
        l.iter()
            .all(|l| l.base == Some(2) && l.extra["senders"] == 2)
    );
    assert!(l.iter().all(|l| l.from != t.names.get(&b).unwrap()));
}

/// Review F7, F13: when the meeting point is one of the two wallets, the
/// link is directed ("funded a few transfers back", three transfers or
/// more) or nothing, never funded_via through one of its own ends; an
/// ancestor on the tape needs no funding read of its own.
#[test]
fn a_meeting_point_that_is_an_end_is_never_a_via() {
    let (mut t, c) = base();
    let (a, b, i1, i2) = (key(1), key(2), key(3), key(4));
    for w in [&a, &b] {
        t.swap(c, w, w, w, 0, 5_100, true, 1, "e");
    }
    // B ← I1 ← A: two transfers, A's own funding read (none).
    let ai = t.names.id(&a);
    t.paths.funding.insert(ai, None);
    read_step(&mut t, &b, &i1, "b1");
    read_step(&mut t, &i1, &a, "b2");
    sol_decoded(&mut t, "b1", &i1, &b, 2_000_000_000, true);
    sol_decoded(&mut t, "b2", &a, &i1, 2_000_000_000, true);
    let p = Params::default();
    let conf = confound::classify(&t, &p);
    let ends = |l: &Link| [Some(l.from), Some(l.to)].contains(&l.via);
    let f = links(&t, &conf, &p);
    assert!(f.links.iter().all(|l| !ends(l)), "{:?}", f.links);
    assert!(link(&f.links, &t, "funded_via", &a, &b).is_none());
    // Three transfers (B ← I1 ← I2 ← A), A's funding not read: directed,
    // from A, weak, every transfer on its path.
    t.paths.funding.remove(&ai);
    read_step(&mut t, &i1, &i2, "b2");
    read_step(&mut t, &i2, &a, "b3");
    sol_decoded(&mut t, "b2", &i2, &i1, 2_000_000_000, true);
    sol_decoded(&mut t, "b3", &a, &i2, 2_000_000_000, true);
    let conf = confound::classify(&t, &p);
    let f = links(&t, &conf, &p);
    assert!(f.links.iter().all(|l| !ends(l)), "{:?}", f.links);
    let l = f
        .links
        .iter()
        .find(|l| l.from == ai && l.to == t.names.get(&b).unwrap())
        .expect("a directed link from A");
    assert_ne!(l.kind, "funded_via");
    assert_eq!(l.strength, Strength::Weak);
    assert_eq!(l.path.len(), 3);
    assert!(l.via.is_none());
    // One hop back (the setting at 1), A unread: A funded B.
    let (mut t, c) = base();
    t.paths.hops = 1;
    for w in [&a, &b] {
        t.swap(c, w, w, w, 0, 5_100, true, 1, "e");
    }
    read_step(&mut t, &b, &a, "ab");
    sol_decoded(&mut t, "ab", &a, &b, 2_000_000_000, true);
    let f = links(&t, &confound::classify(&t, &p), &p);
    let l = link(&f.links, &t, "funded", &a, &b).expect("funded");
    assert_eq!(l.from, t.names.get(&a).unwrap());
}

/// Review F8: a shared-receiver link carries the receiver read that decided
/// its class, sender count and strength.
#[test]
fn shared_receiver_links_carry_the_receivers_read() {
    let x = key(9);
    let (a, b) = (key(1), key(2));
    let incoming = vec![
        (a.clone(), x.clone(), 2.0, 1_000_100),
        (b.clone(), x.clone(), 2.0, 1_000_100),
    ];
    let (t, f) = sweeps(recv(&x, incoming, 5, 99_999), true);
    let l = link(&f.links, &t, "common_sweep", &a, &b).expect("common_sweep");
    assert!(l.evs.contains("recv"), "{:?}", l.evs);
    assert_eq!(l.extra["receiver"]["evidence"][0], "recv", "{}", l.extra);
}

/// Review F12: the transfers a shared-receiver link keeps show both
/// wallets paying, however many one of them made.
#[test]
fn a_shared_receiver_link_shows_both_payers() {
    let (mut t, c) = base();
    // `a` sorts first, so its transfers come first, and it made twelve.
    let (a, b) = if key(1) < key(2) {
        (key(1), key(2))
    } else {
        (key(2), key(1))
    };
    let x = key(9);
    for w in [&a, &b] {
        t.swap(c, w, w, w, 0, 5_100, true, 1, "e");
    }
    let mut incoming = vec![];
    for (w, n) in [(&a, 12), (&b, 2)] {
        let id = t.names.id(w);
        let mut out = vec![];
        for k in 0..n {
            let sig = format!("{}-{k}", &w[..4]);
            out.push((
                Flow {
                    sig: sig.clone(),
                    slot: k,
                    at: 1_000_000 + k,
                    from: w.clone(),
                    to: x.clone(),
                    mint: SOL_MINT.into(),
                    amount: 1_000_000_000,
                    top: true,
                },
                format!("out-{sig}"),
            ));
            sol_decoded(&mut t, &sig, w, &x, 1_000_000_000, true);
            incoming.push((w.clone(), x.clone(), 1.0, 1_000_000 + k));
        }
        t.paths.outflows.insert(id, out);
    }
    let xid = t.names.id(&x);
    t.paths
        .receivers
        .insert(xid, recv(&x, incoming, 20, 99_999));
    let p = Params::default();
    let f = links(&t, &confound::classify(&t, &p), &p);
    let l = link(&f.links, &t, "common_sweep", &a, &b).expect("common_sweep");
    let (ai, bi) = (t.names.get(&a).unwrap(), t.names.get(&b).unwrap());
    assert!(l.path.len() <= 10);
    assert!(l.path.iter().any(|h| h.from == ai));
    assert!(l.path.iter().any(|h| h.from == bi), "{:?}", l.path);
    assert!(l.txs.iter().any(|s| s.starts_with(&b[..4])));
}

/// Review F14: no `sent` link to a wallet on the tape whose read says it
/// acts for many (a service, a hub) or is a memo-told shared deposit.
#[test]
fn sent_honours_the_receivers_class() {
    let x = key(9);
    let (a, b) = (key(1), key(2));
    let with_x_on_tape = |r: Recv| {
        let (mut t, c) = base();
        for w in [&a, &b, &x] {
            t.swap(c, w, w, w, 0, 5_100, true, 1, "e");
        }
        for (w, sig) in [(&a, "sa"), (&b, "sb")] {
            let id = t.names.id(w);
            let f = Flow {
                sig: sig.into(),
                slot: 1,
                at: 1_000_100,
                from: w.clone(),
                to: x.clone(),
                mint: SOL_MINT.into(),
                amount: 2_000_000_000,
                top: true,
            };
            t.paths.outflows.insert(id, vec![(f, format!("out-{sig}"))]);
            sol_decoded(&mut t, sig, w, &x, 2_000_000_000, true);
        }
        let xid = t.names.id(&x);
        t.paths.receivers.insert(xid, r);
        let p = Params::default();
        links(&t, &confound::classify(&t, &p), &p).links
    };
    let incoming = vec![
        (a.clone(), x.clone(), 2.0, 1_000_100),
        (b.clone(), x.clone(), 2.0, 1_000_100),
    ];
    // Private: sent, strong (two payers).
    let ls = with_x_on_tape(recv(&x, incoming.clone(), 5, 99_999));
    assert_eq!(ls.iter().filter(|l| l.kind == "sent").count(), 2, "{ls:?}");
    // A service by the relayer rule: none.
    let ls = with_x_on_tape(recv(&x, incoming.clone(), 1000, 70));
    assert!(ls.iter().all(|l| l.kind != "sent"), "{ls:?}");
    // A hub (twenty payers): none.
    let many: Vec<(String, String, f64, i64)> = (30..50u8)
        .map(|k| (key(k), x.clone(), 1.0, 1_000_000 + k as i64))
        .collect();
    let ls = with_x_on_tape(recv(&x, many, 5, 99_999));
    assert!(ls.iter().all(|l| l.kind != "sent"), "{ls:?}");
    // A memo-told shared deposit: none.
    let cb = "D89hHJT5Aqyx1trP6EnGY9jJUB3whgnq3aUvvCqedvzf".to_string();
    let mut dep = recv(
        &x,
        vec![
            (a.clone(), x.clone(), 2.0, 1_000_100),
            (x.clone(), cb.clone(), 2.0, 1_000_150),
            (b.clone(), x.clone(), 2.0, 1_000_200),
            (x.clone(), cb, 2.0, 1_000_250),
        ],
        4,
        99_999,
    );
    dep.memos = 4;
    assert!(matches!(
        exchanges::classify(&dep, 20),
        exchanges::Class::Shared { .. }
    ));
    let ls = with_x_on_tape(dep);
    assert!(ls.iter().all(|l| l.kind != "sent"), "{ls:?}");
}

/// Review F3, F4: a read that failed, or a transaction the node answered
/// null for, is unread: the link waits for it (never contradicted), and it
/// is read again at the next run, then a week on.
#[test]
fn a_missing_transaction_is_unread_and_read_again() {
    use crate::community::forensics::tape;
    use mb_store::community_forensics_paths::ReadRow;
    let f = |tries, at| Some(Failure { tries, at });
    assert!(retry_due(None, 100));
    assert!(
        !retry_due(f(1, 100).as_ref(), 100),
        "not again in the same run"
    );
    assert!(retry_due(f(1, 100).as_ref(), 101), "the next run");
    assert!(!retry_due(f(2, 100).as_ref(), 100 + 6 * 86_400));
    assert!(retry_due(f(2, 100).as_ref(), 100 + RETRY_DAYS * 86_400));
    // X ← F1 ← M and Y ← F2 ← M, F2's funding transaction not found.
    let (mut t, c) = base();
    let (x, y, f1, f2, m) = (key(1), key(2), key(3), key(4), key(5));
    for w in [&x, &y] {
        t.swap(c, w, w, w, 0, 5_100, true, 1, "e");
    }
    read_step(&mut t, &x, &f1, "fx");
    read_step(&mut t, &f1, &m, "f1");
    read_step(&mut t, &y, &f2, "fy");
    read_step(&mut t, &f2, &m, "f2");
    for (sig, from, to) in [("fx", &f1, &x), ("f1", &m, &f1), ("fy", &f2, &y)] {
        sol_decoded(&mut t, sig, from, to, 2_000_000_000, true);
    }
    let row = |state: &str, key: &str| ReadRow {
        address: "f2".into(),
        kind: "tx".into(),
        key: key.into(),
        state: state.into(),
        rows: json!([]),
        facts: json!({"ok": false, "deltas": [], "signers": [], "tries": 1}),
        evidence: vec!["null-answer".into()],
        credits: 1,
        read_at: chrono::DateTime::from_timestamp(1_000, 0).unwrap(),
    };
    let index = HashMap::new();
    tape::put_read(&mut t, &index, &row("failed", "failed:"));
    // An older null read stored as `none` is unread too.
    tape::put_read(&mut t, &index, &row("none", ""));
    assert!(!t.paths.txs.contains_key("f2"));
    assert!(!t.paths.due("tx", "f2", "", 1_000));
    assert!(t.paths.due("tx", "f2", "", 1_001));
    let p = Params::default();
    let conf = confound::classify(&t, &p);
    let f = links(&t, &conf, &p);
    assert!(f.pending.contains("f2"), "the link waits for it");
    assert!(
        f.report["chains_stopped"]["not_confirmed"].is_null(),
        "{}",
        f.report
    );
    assert!(link(&f.links, &t, "funded_via", &x, &y).is_none());
    // Read again and found: the path links.
    sol_decoded(&mut t, "f2", &m, &f2, 2_000_000_000, true);
    let f = links(&t, &conf, &p);
    assert!(link(&f.links, &t, "funded_via", &x, &y).is_some());
}
