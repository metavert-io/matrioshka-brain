//! The live executor against the fake node and a fake signer, with every
//! transaction the node receives run in LiteSVM on the mainnet PumpSwap
//! fixtures (see `common`):
//! - a live entry becomes a `Landed` fill with the program's amounts, and a
//!   full exit closes the token account;
//! - a dropped send becomes `NotLanded` once its blockhash expires, and is
//!   never sent again;
//! - a confirmation that doesn't come in time is `Unknown`, and
//!   reconciliation later resolves it from the chain;
//! - an executor stopped mid-confirmation leaves the signature on disk, and
//!   the next one resolves it; an intent never signed is `NotLanded`;
//! - a balance changed from outside is reported (and the token unblocked
//!   when it agrees again);
//! - an intent reconciliation reported never sent is never sent if it
//!   arrives afterwards;
//! - a refusal from the signer (its mandate changed) makes the executor ask
//!   for the mandate again, and so does every reconciliation.

mod common;

use std::time::Duration;

use common::*;
use mb_contracts::exec::{LiveBalance, LiveStatus, Side};
use mb_live::state::StateFile;
use mb_live::{Held, Out, Snapshot};

fn fill(o: Out) -> mb_contracts::exec::LiveFill {
    match o {
        Out::Fill(f) => f,
        o => panic!("expected a fill, got {o:?}"),
    }
}

/// An entry lands with the program's amounts; the exit sells everything,
/// closes the account and lands too. Balances then agree: nothing reported.
#[test]
fn a_live_round_trip_lands_with_the_chain_amounts() {
    let c = Chain::start();
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("live.jsonl");
    let (x, rx) = executor(c.config(&state));
    x.publish(Snapshot::default());
    let (order, ours) = c.buy(1, SOL / 10 + 7);
    let intent = order.intent.clone();
    x.submit(order);
    let f = fill(next(&rx, 20));
    assert_eq!(f.status, LiveStatus::Landed, "{f:?}");
    assert_eq!(f.intent, 1);
    assert_eq!(
        (f.amount_in, f.amount_out),
        (ours.amount_in, ours.amount_out)
    );
    assert_eq!(f.fees_quote, ours.fees_quote);
    assert_eq!(f.legs.len(), 1);
    assert_eq!(f.network.base, 5_000);
    assert!(f.network.priority > 0, "the priority bid was paid");
    assert_eq!(f.network.tip, 0, "no tip without the sender");
    let sent = c.node.sent();
    assert_eq!(sent.len(), 1);
    let tx = mb_chain::tx_from_base64(&sent[0]).unwrap();
    assert_eq!(f.signature, tx.signatures[0].to_string());
    // The signature was on disk before it went out.
    let s = StateFile::open(&state).unwrap();
    let r = s.get(1).unwrap();
    assert_eq!(
        (r.signature.as_str(), r.position),
        (f.signature.as_str(), 1)
    );
    assert_eq!(r.last_valid_block_height, LAST_VALID);
    let st = x.status();
    assert_eq!((st.sent, st.landed), (1, 1));
    wait_until(5, "nothing in flight", || x.status().in_flight == 0);

    // The core applied it: the position holds what the wallet holds.
    let held = |base: u64| Held {
        position: 1,
        asset: intent.asset,
        base,
        pending: None,
    };
    x.publish(Snapshot {
        positions: vec![held(f.amount_out)],
        applied: 1,
    });
    quiet(&rx, 600);
    let st = x.status();
    assert_eq!(st.state, "ok", "{st:?}");
    assert!(st.reconciled_at > 0);

    // Sell everything: the account is closed, its tokens all sold.
    let exit = c.intent(2, Side::Sell, f.amount_out, 1);
    x.submit(c.order(exit));
    let g = fill(next(&rx, 20));
    assert_eq!(g.status, LiveStatus::Landed, "{g:?}");
    assert_eq!(g.amount_in, f.amount_out);
    assert!(g.amount_out > 0);
    assert!(g.network.rent < 0, "the account's rent came back");
    x.publish(Snapshot {
        positions: vec![],
        applied: 2,
    });
    quiet(&rx, 600);
    assert_eq!(x.status().state, "ok");
    assert_eq!(c.signs.load(std::sync::atomic::Ordering::SeqCst), 2);
}

/// A send the network drops: not landed once the blockhash has expired,
/// and never sent again.
#[test]
fn a_dropped_send_is_not_landed_and_never_resent() {
    let c = Chain::start();
    let dir = tempfile::tempdir().unwrap();
    let (x, rx) = executor(c.config(&dir.path().join("live.jsonl")));
    c.plan(&[Fate::Drop]);
    let (order, _) = c.buy(1, SOL / 10);
    x.submit(order);
    wait_until(10, "the send", || c.node.sent().len() == 1);
    quiet(&rx, 200);
    c.node.set_block_height(LAST_VALID + 1);
    let f = fill(next(&rx, 10));
    assert_eq!(f.status, LiveStatus::NotLanded, "{f:?}");
    assert_eq!(f.failure, "blockhash expired");
    assert!(!f.signature.is_empty());
    quiet(&rx, 300);
    assert_eq!(c.node.sent().len(), 1, "an entry is never resent");
    assert_eq!(x.status().not_landed, 1);
}

/// No confirmation in time: unknown. The core keeps the intent pending;
/// reconciliation finds it landed later and sends its fill.
#[test]
fn a_confirm_timeout_is_unknown_until_reconciliation_resolves_it() {
    let c = Chain::start();
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = c.config(&dir.path().join("live.jsonl"));
    cfg.confirm_timeout = Duration::from_millis(300);
    let (x, rx) = executor(cfg);
    c.plan(&[Fate::Hide]);
    let (order, ours) = c.buy(1, SOL / 10);
    let intent = order.intent.clone();
    x.submit(order);
    let f = fill(next(&rx, 10));
    assert_eq!(f.status, LiveStatus::Unknown);
    wait_until(10, "it ran", || {
        c.ran.load(std::sync::atomic::Ordering::SeqCst) == 1
    });
    // The core holds it unknown, pending.
    x.publish(Snapshot {
        positions: vec![Held {
            position: 1,
            asset: intent.asset,
            base: 0,
            pending: Some(intent.clone()),
        }],
        applied: 1,
    });
    quiet(&rx, 400);
    assert_eq!(x.status().unresolved, 1);
    c.reveal();
    let f = fill(next(&rx, 10));
    assert_eq!(f.status, LiveStatus::Landed, "{f:?}");
    assert_eq!(f.amount_out, ours.amount_out);
    assert_eq!(c.node.sent().len(), 1, "looked up, not resent");
    // Applied: the balances agree.
    x.publish(Snapshot {
        positions: vec![Held {
            position: 1,
            asset: intent.asset,
            base: f.amount_out,
            pending: None,
        }],
        applied: 2,
    });
    quiet(&rx, 600);
    let st = x.status();
    assert_eq!((st.state.as_str(), st.unresolved), ("ok", 0), "{st:?}");
}

/// Stopped mid-confirmation (a crash): the next executor, restarted on the
/// same state file, finds the transaction by its signature. An intent the
/// core has pending but that was never signed was never sent: not landed.
#[test]
fn a_restart_resolves_what_was_in_flight() {
    let c = Chain::start();
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("live.jsonl");
    let mut cfg = c.config(&state);
    cfg.confirm_timeout = Duration::from_secs(60);
    let (x, rx) = executor(cfg.clone());
    c.plan(&[Fate::Hide]);
    let (order, ours) = c.buy(1, SOL / 10);
    let intent = order.intent.clone();
    x.submit(order);
    wait_until(10, "the send", || c.node.sent().len() == 1);
    drop(x);
    assert!(rx.try_recv().is_err(), "no result before the crash");
    wait_until(10, "it ran", || {
        c.ran.load(std::sync::atomic::Ordering::SeqCst) == 1
    });
    c.reveal();
    // After the restart, the core's restore has both pending: ours, and one
    // it decided but never handed over.
    let never = c.intent(7, Side::Buy, SOL / 20, 1);
    let (x, rx) = executor(cfg);
    x.publish(Snapshot {
        positions: vec![
            Held {
                position: 1,
                asset: intent.asset,
                base: 0,
                pending: Some(intent.clone()),
            },
            Held {
                position: 7,
                asset: intent.asset,
                base: 0,
                pending: Some(never.clone()),
            },
        ],
        applied: 0,
    });
    let mut got: Vec<_> = (0..2).map(|_| fill(next(&rx, 10))).collect();
    got.sort_by_key(|f| f.intent);
    assert_eq!(got[0].status, LiveStatus::Landed, "{:?}", got[0]);
    assert_eq!(got[0].amount_out, ours.amount_out);
    assert_eq!(got[1].intent, 7);
    assert_eq!(got[1].status, LiveStatus::NotLanded);
    assert_eq!(got[1].failure, "never sent");
    assert_eq!(c.node.sent().len(), 1, "nothing sent again");
    // Once applied, nothing more.
    x.publish(Snapshot {
        positions: vec![Held {
            position: 1,
            asset: intent.asset,
            base: ours.amount_out,
            pending: None,
        }],
        applied: 2,
    });
    quiet(&rx, 600);
    assert_eq!(x.status().state, "ok");
}

/// The wallet's balance changes with no transaction of ours: reported,
/// once, and again when it agrees.
#[test]
fn a_balance_changed_from_outside_is_flagged() {
    let c = Chain::start();
    let dir = tempfile::tempdir().unwrap();
    let (x, rx) = executor(c.config(&dir.path().join("live.jsonl")));
    let (order, _) = c.buy(1, SOL / 10);
    let asset = order.intent.asset;
    x.submit(order);
    let f = fill(next(&rx, 20));
    assert_eq!(f.status, LiveStatus::Landed);
    let held = |base| Snapshot {
        positions: vec![Held {
            position: 1,
            asset,
            base,
            pending: None,
        }],
        applied: 1,
    };
    x.publish(held(f.amount_out));
    quiet(&rx, 500);
    // Someone takes some out.
    let me = c.me().to_string();
    let ata = c.base_ata().to_string();
    let mint = c.base_mint.to_string();
    c.node
        .set_token_account(&ata, &mint, &me, f.amount_out - 1_000);
    let b = match next(&rx, 5) {
        Out::Balance(b) => b,
        o => panic!("{o:?}"),
    };
    assert_eq!(
        (b.asset, b.expected, b.found),
        (asset, f.amount_out, f.amount_out - 1_000)
    );
    let st = x.status();
    assert_eq!(st.state, "mismatch");
    assert_eq!(st.mismatches.len(), 1);
    assert_eq!(st.mismatches[0].found, f.amount_out - 1_000);
    // Reported once, though it stays wrong.
    let mut s = held(f.amount_out);
    s.applied = 2;
    x.publish(s.clone());
    quiet(&rx, 600);
    // Put back: it agrees again.
    c.node.set_token_account(&ata, &mint, &me, f.amount_out);
    let b = match next(&rx, 5) {
        Out::Balance(b) => b,
        o => panic!("{o:?}"),
    };
    assert_eq!(
        b,
        LiveBalance {
            at: b.at,
            asset,
            expected: f.amount_out,
            found: f.amount_out
        }
    );
    s.applied = 3;
    x.publish(s);
    quiet(&rx, 400);
    assert_eq!(x.status().state, "ok");
    assert!(x.status().mismatches.is_empty());
}

/// No signer: nothing is built or sent, the intent is not landed, and the
/// status says why.
#[test]
fn without_a_signer_nothing_is_sent() {
    let c = Chain::start();
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = c.config(&dir.path().join("live.jsonl"));
    cfg.signer_socket = dir.path().join("none.sock");
    let (x, rx) = executor(cfg);
    let (order, _) = c.buy(1, SOL / 10);
    x.submit(order);
    let f = fill(next(&rx, 10));
    assert_eq!(f.status, LiveStatus::NotLanded);
    assert!(f.failure.starts_with("not sent: signer"), "{}", f.failure);
    assert!(c.node.sent().is_empty());
    let st = x.status();
    assert_eq!(st.state, "degraded", "{st:?}");
    assert_eq!(st.sent, 0);
}

/// The core's snapshot showed an intent before the executor got it, and
/// reconciliation reported it never sent: when it arrives it is dropped,
/// never signed or sent, and nothing more is reported for it.
#[test]
fn an_intent_reported_never_sent_is_never_sent_later() {
    let c = Chain::start();
    let dir = tempfile::tempdir().unwrap();
    let (x, rx) = executor(c.config(&dir.path().join("live.jsonl")));
    let (order, _) = c.buy(1, SOL / 10);
    x.publish(Snapshot {
        positions: vec![Held {
            position: 1,
            asset: order.intent.asset,
            base: 0,
            pending: Some(order.intent.clone()),
        }],
        applied: 0,
    });
    let f = fill(next(&rx, 10));
    assert_eq!(f.status, LiveStatus::NotLanded);
    assert_eq!(f.failure, "never sent");
    x.submit(order);
    quiet(&rx, 800);
    assert!(c.node.sent().is_empty(), "never sent");
    assert_eq!(c.signs.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert_eq!(x.status().in_flight, 0);
}

/// The signer refuses (the owner changed the mandate, so the role the
/// executor built for is gone): not landed, and the next intent is built
/// for the mandate as the signer has it now. Reconciliation asks too.
#[test]
fn a_refusal_asks_the_signer_for_its_mandate_again() {
    use std::sync::atomic::Ordering::SeqCst;
    let c = Chain::start();
    let dir = tempfile::tempdir().unwrap();
    let (x, rx) = executor(c.config(&dir.path().join("live.jsonl")));
    wait_until(5, "the first mandate", || c.mandates.load(SeqCst) >= 1);
    c.refuse.store(true, SeqCst);
    let (order, _) = c.buy(1, SOL / 10);
    x.submit(order);
    let f = fill(next(&rx, 10));
    assert_eq!(f.status, LiveStatus::NotLanded);
    assert!(f.failure.contains("the mandate changed"), "{}", f.failure);
    let asked = c.mandates.load(SeqCst);
    c.refuse.store(false, SeqCst);
    let (order, _) = c.buy(2, SOL / 10);
    x.submit(order);
    let f = fill(next(&rx, 20));
    assert_eq!(f.status, LiveStatus::Landed, "{f:?}");
    assert!(c.mandates.load(SeqCst) > asked, "asked again");
    // Each reconciliation asks as well.
    let asked = c.mandates.load(SeqCst);
    x.publish(Snapshot {
        positions: vec![],
        applied: 2,
    });
    wait_until(5, "a reconciliation", || c.mandates.load(SeqCst) > asked);
}
