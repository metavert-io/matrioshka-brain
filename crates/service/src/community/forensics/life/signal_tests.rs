//! The five questions on planted coins: what each says, and what it doesn't
//! say of ordinary ones.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::look::{creator_of, moved};
use super::model::{self, Inputs};
use super::signals::{self, Creation, Launch, Liquidity, Lock, Look, Trade};
use crate::community::check;
use crate::community::forensics::paths::{Flow, SOL_MINT, off_curve};
use crate::community::substance::chain::{Fees, Share, Sharing};

const T0: i64 = 1_797_000_000;
const SOL: u64 = 1_000_000_000;
/// 1,000,000,000 coins of 6 decimals.
const SUPPLY: u64 = 1_000_000_000_000_000;

fn w(name: &str) -> String {
    (0u32..)
        .map(|n| {
            let h: [u8; 32] = Sha256::digest(format!("{name}/{n}")).into();
            mb_types::Pubkey::new(h).to_string()
        })
        .find(|a| !off_curve(a))
        .unwrap()
}

fn anyone(_: &str) -> bool {
    true
}

fn trade(who: &str, buy: bool, amount: u64, at: i64) -> Trade {
    Trade {
        wallet: who.into(),
        buy,
        amount,
        at,
        sig: format!("{who}-{at}-{buy}"),
    }
}

/// `n` round trips of about `amount`, one every `every` seconds, each sold
/// back after `held`.
fn trips(who: &str, n: i64, amount: u64, every: i64, held: i64) -> Vec<Trade> {
    (0..n)
        .flat_map(|i| {
            let t = T0 + i * every;
            [
                trade(who, true, amount, t),
                trade(who, false, amount - amount / 500, t + held),
            ]
        })
        .collect()
}

#[test]
fn buying_and_selling_the_same_amount_over_and_over_is_counted() {
    let mut ts = trips("loop", 6, 1_000_000, 90, 20);
    // Others trade too: a holder, and one who sold at a loss once.
    ts.push(trade("holder", true, 4_000_000, T0 + 5));
    ts.extend(trips("once", 1, 2_000_000, 1, 30));
    let s = signals::volume(Some(&ts), "the pool’s latest 15 trades", anyone);
    assert_eq!((s.state, s.wallets.len()), ("note", 1), "{s:?}");
    assert_eq!(s.wallets[0], "loop");
    assert_eq!(s.data["round_trips"], 6);
    // 12 of about 1M among 12M + 4M + 4M.
    assert!(
        (s.data["pct"].as_f64().unwrap() - 60.0).abs() < 1.0,
        "{}",
        s.data
    );
    assert!(s.words.contains("went round in circles"), "{}", s.words);
    assert!(!s.txs.is_empty());
}

#[test]
fn ordinary_quick_trading_is_not_trading_in_circles() {
    for (what, ts) in [
        ("four round trips", trips("a", 4, 1_000_000, 90, 20)),
        ("held for longer", trips("a", 9, 1_000_000, 90, 61)),
        ("spread over hours", trips("a", 9, 1_000_000, 900, 20)),
        (
            "different amounts",
            (0..9)
                .flat_map(|i| {
                    [
                        trade("a", true, 1_000_000, T0 + i * 60),
                        trade("a", false, 950_000, T0 + i * 60 + 20),
                    ]
                })
                .collect(),
        ),
        (
            "many wallets, once each",
            (0..9)
                .flat_map(|i| trips(&format!("w{i}"), 1, 1_000_000, 1, 20))
                .collect(),
        ),
    ] {
        let s = signals::volume(Some(&ts), "x", anyone);
        assert_eq!(
            (s.state, s.value.as_str()),
            ("clear", "None seen"),
            "{what}"
        );
    }
    // Selling first and buying back is no round trip of the coin.
    let back: Vec<Trade> = (0..5)
        .map(|i| trade("a", i % 2 == 1, 1_000_000, T0 + i * 10))
        .collect();
    assert!(signals::loops(&back).is_empty());
}

#[test]
fn both_sides_in_one_transaction_count_at_once_and_only_for_wallets() {
    let mut a = trade("self", true, 5_000_000, T0);
    let mut b = trade("self", false, 5_000_000, T0);
    (a.sig, b.sig) = ("same".into(), "same".into());
    let ts = [a, b, trade("else", true, 10_000_000, T0 + 9)];
    let l = signals::loops(&ts);
    assert_eq!((l["self"].at_once, l["self"].times), (1, 0));
    let s = signals::volume(Some(&ts), "x", anyone);
    assert_eq!(s.data["pct"], json!(50.0));
    // A program's trades are nobody's: in the total, never named.
    let s = signals::volume(Some(&ts), "x", |w| w != "self");
    assert_eq!((s.state, s.wallets.len()), ("clear", 0));
    // Nothing read is never "none".
    assert_eq!(signals::volume(None, "x", anyone).state, "unread");
    assert_eq!(signals::volume(Some(&[]), "x", anyone).state, "unread");
}

fn mint(auth: Value, freeze: Value, ext: Value) -> Value {
    json!({"owner": "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb",
           "data": {"program": "spl-token-2022", "parsed": {"type": "mint", "info": {
               "decimals": 6, "supply": SUPPLY.to_string(), "isInitialized": true,
               "mintAuthority": auth, "freezeAuthority": freeze, "extensions": ext}}}})
}

fn plain() -> Value {
    mint(
        Value::Null,
        Value::Null,
        json!([{"extension": "metadataPointer", "state": {"authority": null, "metadataAddress": "m"}},
               {"extension": "tokenMetadata", "state": {"updateAuthority": null, "name": "Test", "symbol": "T"}}]),
    )
}

fn fees(revoked: bool, active: bool) -> Fees {
    let share = |a: &str, share_bps| Share {
        account: a.into(),
        share_bps,
        github: None,
    };
    Fees {
        config: "config".into(),
        sharing: Sharing {
            active,
            mint: "coin".into(),
            admin: "admin".into(),
            admin_revoked: revoked,
            shareholders: vec![("first".into(), 7_500), ("second".into(), 2_500)],
        },
        shares: vec![share("first", 7_500), share("second", 2_500)],
    }
}

#[test]
fn powers_are_listed_only_while_someone_holds_them() {
    let mut l = Look {
        mint: Some(plain()),
        fees: Some(None),
        coin_creator: Some(w("creator")),
        ..Default::default()
    };
    let s = signals::powers(&l);
    assert_eq!((s.state, s.value.as_str()), ("clear", "None left"), "{s:?}");
    assert!(s.words.contains("All its creator fees go to one account"));

    l.mint = Some(mint(
        json!("someone"),
        json!("someone"),
        json!([
        {"extension": "permanentDelegate", "state": {"delegate": "someone"}},
        {"extension": "transferFeeConfig", "state": {"transferFeeConfigAuthority": "someone",
            "newerTransferFee": {"transferFeeBasisPoints": 0}, "olderTransferFee": {"transferFeeBasisPoints": 0}}},
        {"extension": "tokenMetadata", "state": {"updateAuthority": "someone", "name": "T", "symbol": "T"}}]),
    ));
    let s = signals::powers(&l);
    assert_eq!((s.state, s.value.as_str()), ("note", "5 still open"));
    for said in [
        "make more coins",
        "freeze anyone’s coins",
        "take or burn anyone’s coins",
        "change the fee on every transfer",
        "change its name and picture",
    ] {
        assert!(s.words.contains(said), "{said}: {}", s.words);
    }
    l.mint = None;
    assert_eq!(signals::powers(&l).state, "unread");
}

#[test]
fn who_gets_the_fees_and_whether_that_changed() {
    let mut l = Look {
        mint: Some(plain()),
        fees: Some(Some(fees(true, true))),
        ..Default::default()
    };
    let first = signals::powers(&l);
    assert!(
        first
            .words
            .contains("split between 2 accounts, and that can’t be changed")
    );
    assert_eq!(first.facts[0].1, "75.0% of the creator fees");
    // The same again: nothing changed.
    l.before = Some((T0, first.data.clone()));
    assert_eq!(signals::powers(&l).state, "clear");
    // Someone else gets them now.
    let mut f = fees(false, true);
    f.shares[1].account = "third".into();
    l.fees = Some(Some(f));
    let s = signals::powers(&l);
    assert_eq!((s.state, s.value.as_str()), ("note", "Changed"));
    assert!(
        s.words.contains("Who gets the fees changed since"),
        "{}",
        s.words
    );
    assert!(s.words.contains("that can still be changed"));
    // Not read isn't "changed", nor "none".
    l.fees = None;
    let s = signals::powers(&l);
    assert_eq!(s.state, "clear");
    assert!(s.words.contains("couldn’t be read"));
}

fn sol(from: &str, to: &str, lamports: u64, at: i64) -> Flow {
    Flow {
        sig: format!("pay-{}-{}", &from[..4], &to[..4]),
        slot: at,
        at,
        from: from.into(),
        to: to.into(),
        mint: SOL_MINT.into(),
        amount: lamports,
        top: true,
    }
}

/// A coin made at T0 (slot 100): its creator bought 5%, `a` 3% in the same
/// slot, `b` 2% two slots later, `late` 9% after 8 seconds.
fn launch() -> (Look, String) {
    let curve = check::bonding_curve(&w("coin")).unwrap();
    let buy = |who: &str, pct: u64, slot: i64| Flow {
        slot,
        mint: "coin".into(),
        ..sol(&curve, &w(who), SUPPLY / 100 * pct, T0 + (slot - 100) / 2)
    };
    let l = Look {
        creation: Some(Creation {
            sig: "made".into(),
            slot: 100,
            at: T0,
            by: w("creator"),
        }),
        first: Some(vec![
            buy("creator", 5, 100),
            buy("a", 3, 100),
            buy("b", 2, 102),
            buy("late", 9, 121),
        ]),
        paid_out: Some(vec![]),
        paid_in: Some(vec![]),
        ..Default::default()
    };
    (l, curve)
}

fn start(l: &Look, curve: &str) -> (signals::Signal, Vec<signals::Paid>) {
    signals::start(
        l,
        curve,
        anyone,
        |n| n as f64 / SUPPLY as f64 * 100.0,
        |_| Some(0),
    )
}

#[test]
fn first_buyers_the_creator_paid_are_named_with_the_payment() {
    let (mut l, curve) = launch();
    let (s, paid) = start(&l, &curve);
    assert_eq!((s.state, paid.len()), ("clear", 0), "{s:?}");
    assert_eq!(s.value, "2 bought 5.0%");
    assert!(
        s.words
            .contains("No payment from the creator to them was found.")
    );
    assert_eq!(s.data["creator_pct"], json!(5.0));

    // The creator sent `b` SOL ten minutes before.
    l.paid_out = Some(vec![sol(&w("creator"), &w("b"), SOL, T0 - 600)]);
    let (s, paid) = start(&l, &curve);
    assert_eq!((s.state, s.value.as_str()), ("note", "1 tied to creator"));
    assert_eq!((paid[0].wallet.clone(), paid[0].creator), (w("b"), true));
    assert_eq!(s.data["tied_pct"], json!(2.0));
    assert!(s.txs.contains(&paid[0].flow.sig));

    // One wallet paid both the creator and `a`.
    l.paid_out = Some(vec![]);
    l.paid_in = Some(vec![sol(&w("funder"), &w("creator"), SOL, T0 - 900)]);
    l.buyers_in
        .insert(w("a"), vec![sol(&w("funder"), &w("a"), SOL, T0 - 800)]);
    let (s, paid) = start(&l, &curve);
    assert_eq!((paid[0].by.clone(), paid[0].creator), (w("funder"), false));
    assert!(s.words.contains("the same wallet that paid the creator"));
    // Unless it pays many people.
    l.services.insert(w("funder"));
    assert_eq!(start(&l, &curve).1.len(), 0);
}

#[test]
fn a_creator_who_took_much_at_the_start_is_pointed_at_and_flips_are_said() {
    let (mut l, curve) = launch();
    let sold = |who: &str, pct: u64| Flow {
        slot: 110,
        mint: "coin".into(),
        ..sol(&w(who), &curve, SUPPLY / 100 * pct, T0 + 5)
    };
    assert!(!start(&l, &curve).0.words.contains("sold back"));
    let v = l.first.as_mut().unwrap();
    v.push(sold("a", 3));
    let s = start(&l, &curve).0;
    assert!(
        s.words.contains("sold back within those seconds"),
        "{}",
        s.words
    );
    assert_eq!(s.data["kept_pct"], json!(7.0));
    l.first.as_mut().unwrap()[0].amount = SUPPLY / 10;
    let s = start(&l, &curve).0;
    assert_eq!(
        (s.state, s.value.as_str()),
        ("note", "Creator bought 10.0%")
    );
}

#[test]
fn a_payment_too_small_too_early_or_after_the_buy_ties_no_one() {
    for (what, f) in [
        ("dust", sol(&w("creator"), &w("b"), 9_999_999, T0 - 60)),
        (
            "two days before",
            sol(&w("creator"), &w("b"), SOL, T0 - 2 * 86_400),
        ),
        ("after it bought", sol(&w("creator"), &w("b"), SOL, T0 + 60)),
        (
            "to someone else",
            sol(&w("creator"), &w("late"), SOL, T0 - 60),
        ),
        (
            "from someone else",
            sol(&w("friend"), &w("b"), SOL, T0 - 60),
        ),
    ] {
        let (mut l, curve) = launch();
        l.paid_out = Some(vec![f]);
        assert_eq!(start(&l, &curve).1.len(), 0, "{what}");
    }
    // Payments not read: never "no payment was found".
    let (mut l, curve) = launch();
    l.paid_out = None;
    let (s, _) = start(&l, &curve);
    assert_eq!(s.state, "unread");
    assert!(s.words.contains("couldn’t be read"));
    l.creation = None;
    assert_eq!(start(&l, &curve).0.value, "Not read");
}

#[test]
fn what_can_leave_the_pool_and_what_did() {
    let mut l = Look {
        lp: Some((1_000, 0)),
        lp_moves: Some(vec![]),
        ..Default::default()
    };
    let s = signals::liquidity(&l);
    assert_eq!(
        (s.state, s.value.as_str()),
        ("clear", "No, locked for good")
    );
    assert!(s.words.contains("None has been taken out."));

    let out = |sig: &str, at: i64, sol: i128, before: u64| Liquidity {
        sig: sig.into(),
        at,
        lamports: -sol * SOL as i128,
        before: before * SOL,
        by: "taker".into(),
    };
    // 10% at a time, an hour apart: nothing sudden.
    l.lp = Some((1_000, 150));
    l.lp_moves = Some(vec![out("1", T0, 10, 100), out("2", T0 + 3_600, 9, 90)]);
    let s = signals::liquidity(&l);
    assert_eq!((s.state, s.value.as_str()), ("clear", "15.0% can leave"));
    assert!(
        s.words.contains("19.0 SOL left in 2 withdrawals"),
        "{}",
        s.words
    );
    // The same two within five minutes, and most of the pool.
    l.lp_moves = Some(vec![out("1", T0, 40, 100), out("2", T0 + 200, 30, 60)]);
    let s = signals::liquidity(&l);
    assert_eq!((s.state, s.data["most_pct"].clone()), ("note", json!(70.0)));
    assert_eq!(s.wallets, ["taker"]);
    // Most of it can still be taken: said before anyone does.
    l.lp = Some((1_000, 990));
    l.lp_moves = Some(vec![]);
    assert_eq!(signals::liquidity(&l).state, "note");
    l.lp = None;
    assert_eq!(signals::liquidity(&l).state, "unread");
}

#[test]
fn a_lock_says_who_can_change_its_program_and_what_is_not_known() {
    let lock = |authority| Lock {
        address: w("lock"),
        name: "A lock".into(),
        pct: 10.0,
        authority,
    };
    for (authority, said) in [
        (None, "wasn’t read"),
        (Some(None), "can’t be changed"),
        (
            Some(Some("k".to_string())),
            "still be changed by its makers",
        ),
    ] {
        let l = Look {
            lp: Some((1, 0)),
            lp_moves: Some(vec![]),
            locks: vec![lock(authority)],
            ..Default::default()
        };
        let s = signals::liquidity(&l);
        assert!(s.facts.iter().any(|(_, v)| v.contains(said)), "{said}");
        assert!(s.words.contains("doesn’t read when each one opens"));
    }
}

/// A transaction that changed the pool's coins and SOL by these.
fn pool_tx(pool: &str, coins: i64, sol: i64) -> Value {
    let bal = |mint: &str, n: i64| json!({"owner": pool, "mint": mint, "uiTokenAmount": {"amount": n.to_string(), "decimals": 6}});
    json!({"slot": 1, "blockTime": T0, "version": 0,
           "transaction": {"message": {"header": {"numRequiredSignatures": 1}, "accountKeys": [w("taker"), pool]}, "signatures": []},
           "meta": {"err": null, "fee": 5000, "preBalances": [9, 9], "postBalances": [9, 9],
                    "preTokenBalances": [bal("coin", 1_000), bal(SOL_WRAPPED, 1_000)],
                    "postTokenBalances": [bal("coin", 1_000 + coins), bal(SOL_WRAPPED, 1_000 + sol)]}})
}
const SOL_WRAPPED: &str = "So11111111111111111111111111111111111111112";

#[test]
fn liquidity_moves_both_sides_the_same_way_and_a_swap_does_not() {
    let pool = w("pool");
    let out = moved(&pool_tx(&pool, -400, -400), "s", &pool, "coin").unwrap();
    assert_eq!(
        (out.lamports, out.before, out.by),
        (-400, 1_000, w("taker"))
    );
    assert!(
        moved(&pool_tx(&pool, 100, 100), "s", &pool, "coin")
            .unwrap()
            .lamports
            > 0
    );
    assert_eq!(moved(&pool_tx(&pool, -400, 300), "s", &pool, "coin"), None);
    assert_eq!(moved(&pool_tx(&pool, 0, -300), "s", &pool, "coin"), None);
}

#[test]
fn the_creators_other_coins_and_the_money_between_creators() {
    let me = w("creator");
    let coin = |n: i64, days: i64| Launch {
        mint: format!("mint{n}"),
        symbol: Some(format!("C{n}")),
        at: T0 - days * 86_400,
    };
    let mut l = Look {
        launches: Some(vec![coin(0, 0), coin(1, 3), coin(2, 90)]),
        ..Default::default()
    };
    let get = |l: &Look| signals::launches(l, "mint0", Some(&me), T0, anyone);
    let s = get(&l);
    // Its own coin isn't another one; two others, one of them recent.
    assert_eq!((s.state, s.value.as_str()), ("clear", "2 other coins"));
    assert_eq!(s.data["within_30_days"], 1);
    l.launches = Some((0..5).map(|n| coin(n, n)).collect());
    assert_eq!(get(&l).state, "note");
    l.launches = Some((0..40).map(|n| coin(n, n)).collect());
    assert!(get(&l).words.contains("may be a launch service"));

    // Another creator paid this one.
    l.launches = Some(vec![]);
    l.paid_in = Some(vec![sol(&w("other"), &me, 2 * SOL, T0 - 60)]);
    assert_eq!(get(&l).value, "None seen", "not a creator");
    l.creators.insert(w("other"), 2);
    let s = get(&l);
    assert_eq!((s.state, s.value.as_str()), ("note", "Tied to 1 creator"));
    assert!(s.words.contains("it got 2.0 SOL from") && s.words.contains("created 2 graduates"));
    // Not when that one launches for many, or for small change.
    l.creators.insert(w("other"), signals::SERVICE_GRADUATES);
    assert_eq!(get(&l).state, "clear");
    l.creators.insert(w("other"), 2);
    l.paid_in = Some(vec![sol(&w("other"), &me, SOL / 100, T0 - 60)]);
    assert_eq!(get(&l).state, "clear");
    // Not read, or no creator known.
    l.launches = None;
    assert_eq!(get(&l).state, "unread");
}

#[test]
fn a_report_answers_all_five_and_shows_a_funded_first_buyer_as_a_finding() {
    let (mut l, _) = launch();
    let pay = sol(&w("creator"), &w("b"), SOL, T0 - 600);
    l.paid_out = Some(vec![pay.clone()]);
    let mut x = Inputs {
        mint: w("coin"),
        supply: SUPPLY,
        decimals: 6,
        pool: w("pool"),
        look: Some(l),
        ..Default::default()
    };
    let r = model::analyse(&x);
    let keys: Vec<&str> = r.signals.iter().map(|s| s.key).collect();
    assert_eq!(keys, ["volume", "powers", "start", "liquidity", "creator"]);
    assert_eq!(r.doc["signals"].as_array().unwrap().len(), 5);
    let f = r
        .findings
        .iter()
        .find(|f| f.kind == "creator_funded")
        .unwrap();
    assert_eq!(f.wallets, [w("creator"), w("b")]);
    assert!(
        f.title.contains("1 wallet tied to the creator bought 2.0%"),
        "{}",
        f.title
    );
    assert!(!f.coordination);
    // The brain decodes the payment itself; one it can't see never happened.
    assert!(r.sigs().contains(&pay.sig));
    x.checked.insert(pay.sig.clone(), false);
    let r = model::analyse(&x);
    assert!(r.findings.iter().all(|f| f.kind != "creator_funded"));
    assert_eq!(r.signals[2].state, "clear");
    // Nothing looked at: no answers, not empty ones.
    x.look = None;
    assert!(model::analyse(&x).signals.is_empty());
}

#[test]
fn the_creator_is_the_named_wallet_unless_that_is_a_programs_address() {
    let (mut l, curve) = launch();
    assert_eq!(creator_of(&l), Some(w("creator")));
    l.coin_creator = Some(w("named"));
    assert_eq!(creator_of(&l), Some(w("named")));
    l.coin_creator = Some(curve);
    assert_eq!(creator_of(&l), Some(w("creator")));
}
