//! The mandate on chain: the real Swig program (fetched from mainnet, see
//! `fixtures/swig/README.md`) in LiteSVM, beside the real PumpSwap program
//! and the pools `mb-venue-check` copied from mainnet.
//!
//! The owner creates a Swig wallet, grants the brain's session key a role
//! with C2's limits, and funds it; the session key then trades through
//! `wrap`. Within the limits a swap passes; past the daily limit, to a
//! program off the list, with another key, or after revoke, Swig refuses.

use anyhow::Result;
use litesvm::types::TransactionMetadata;
use mb_swig::errors;
use mb_swig::ix::{self, ROOT_ROLE};
use mb_swig::mandate::{DAY_SLOTS, Mandate, QuoteAsset, SOL};
use mb_swig::programs::{self, WSOL_MINT};
use mb_swig::state::ActionView;
use mb_swig_testkit::{setup, setup_with, transfer};
use mb_venue_check::pumpswap::ix as pix;
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_signer::Signer;

fn err_of(r: Result<TransactionMetadata>) -> String {
    match r {
        Ok(_) => panic!("expected the transaction to fail"),
        Err(e) => e.to_string(),
    }
}

fn custom(code: u32) -> String {
    format!("Custom({code})")
}

#[test]
fn the_role_carries_the_mandate() {
    let e = setup();
    let c = e.config();
    assert_eq!(c.role(ROOT_ROLE).unwrap().actions, vec![ActionView::All]);
    assert_eq!(
        c.role(ROOT_ROLE).unwrap().authority,
        e.owner.pubkey().as_ref()
    );
    let r = c.role(e.role).unwrap();
    assert_eq!(r.authority, e.session.pubkey().as_ref());
    let mut got = r.programs();
    let mut want: Vec<Address> = e.mandate.programs.iter().map(|p| p.id).collect();
    got.sort();
    want.sort();
    assert_eq!(got, want);
    assert_eq!(r.sol_left(), Some(SOL / 2));
    assert_eq!(r.token_left(&WSOL_MINT), Some(SOL / 2));
    assert_eq!(r.token_left(&programs::USDC_MINT), Some(75_000_000));
    for a in &r.actions {
        if let ActionView::SolRecurringLimit { window, .. }
        | ActionView::TokenRecurringLimit { window, .. } = a
        {
            assert_eq!(*window, DAY_SLOTS);
        }
    }
}

#[test]
fn a_swap_within_the_limits_passes() {
    let mut e = setup();
    let base = e.a.user_base_token_account;
    let wsol = e.a.user_quote_token_account;
    let before = e.token(&wsol);
    let meta = e.buy(SOL / 10).expect("buy within limits");
    assert!(e.token(&base) > 0, "bought tokens");
    let spent = before - e.token(&wsol);
    assert!(spent > 0 && spent <= SOL / 10);
    // Swig charged the wSOL limit by what left the account.
    let left = e
        .config()
        .role(e.role)
        .unwrap()
        .token_left(&WSOL_MINT)
        .unwrap();
    assert_eq!(left, SOL / 2 - spent);
    eprintln!("buy through Swig: {} CU", meta.compute_units_consumed);
}

#[test]
fn over_the_daily_limit_fails_then_the_window_resets() {
    let mut e = setup();
    e.buy(3 * SOL / 10).expect("first 0.3 SOL");
    let err = err_of(e.buy(3 * SOL / 10));
    assert!(err.contains("InsufficientFunds"), "{err}");
    // In one transaction, more than the whole day's limit.
    let mut f = setup();
    let err = err_of(f.buy(6 * SOL / 10));
    assert!(err.contains("InsufficientFunds"), "{err}");
    // A day later the limit is back.
    e.warp_slots(DAY_SLOTS + 1);
    e.buy(3 * SOL / 10).expect("0.3 SOL the next day");
}

#[test]
fn sol_leaving_the_wallet_is_limited_but_not_by_destination() {
    let mut e = setup();
    let stranger = Address::new_from_array([99; 32]);
    let w = e.swig.wallet;
    let err = err_of(e.trade(vec![transfer(&w, &stranger, 6 * SOL / 10)]));
    assert!(err.contains("InsufficientFunds"), "{err}");
    // Within the amount, Swig lets SOL go anywhere: destinations are
    // checked only by mb-signer.
    e.trade(vec![transfer(&w, &stranger, SOL / 10)])
        .expect("Swig does not restrict destinations");
    assert_eq!(e.t.svm.get_balance(&stranger), Some(SOL / 10));
    assert_eq!(
        e.config().role(e.role).unwrap().sol_left(),
        Some(SOL / 2 - SOL / 10)
    );
}

#[test]
fn a_program_off_the_list_fails() {
    let mut e = setup();
    // The Pump Fees program is loaded but not on the mandate's list.
    let ix = Instruction {
        program_id: pix::FEE_PROGRAM_ID,
        accounts: vec![AccountMeta::new(e.swig.wallet, true)],
        data: vec![0; 8],
    };
    let err = err_of(e.trade(vec![ix]));
    assert!(err.contains(&custom(errors::MISSING_PERMISSION)), "{err}");
}

#[test]
fn another_key_cannot_use_the_role() {
    let mut e = setup();
    let thief = Keypair::new_from_array([13; 32]);
    e.t.svm.airdrop(&thief.pubkey(), SOL).unwrap();
    let w = e.swig.wallet;
    // The role's id with the thief's signature in the authority slot.
    let ixs = ix::wrap(
        &e.swig,
        e.role,
        &thief.pubkey(),
        vec![transfer(&w, &thief.pubkey(), 1)],
    );
    let err = err_of(e.send(&ixs, &thief, &[]));
    assert!(err.contains(&custom(errors::PERMISSION_DENIED)), "{err}");
}

#[test]
fn revoke_stops_the_role() {
    let mut e = setup();
    e.buy(SOL / 100).expect("trades before revoke");
    let o = e.owner.pubkey();
    let rm = ix::remove_role(&e.swig, &o, &o, ROOT_ROLE, e.role);
    e.owner_does(&[rm]).expect("revoke");
    assert!(e.config().role(e.role).is_none());
    let err = err_of(e.buy(SOL / 100));
    assert!(err.contains(&custom(errors::ROLE_NOT_FOUND)), "{err}");
    // The owner, as root, can still move the funds.
    let w = e.swig.wallet;
    let root = ix::wrap(&e.swig, ROOT_ROLE, &o, vec![transfer(&w, &o, SOL / 2)]);
    e.owner_does(&root).expect("owner withdraws");
}

#[test]
fn replace_gives_new_limits_under_a_new_id() {
    let mut e = setup();
    let o = e.owner.pubkey();
    let s = e.session.pubkey();
    let old = e.role;
    let tighter = Mandate::c2_default().with_sol_per_window(SOL / 20);
    let ixs = ix::replace_role(&e.swig, &o, &o, ROOT_ROLE, old, &s, &tighter);
    e.owner_does(&ixs).expect("replace");
    let c = e.config();
    assert!(c.role(old).is_none());
    e.role = c.role_for(&s).unwrap();
    assert_ne!(e.role, old);
    let err = err_of(e.buy(SOL / 10));
    assert!(err.contains("InsufficientFunds"), "{err}");
    e.buy(SOL / 50).expect("within the new limit");
}

/// The gap with C2: Swig charges every token leaving a wallet token account
/// against a limit for its mint, and refuses when the role has none. With
/// C2's limits (SOL and USDC only) the brain can buy but not sell. A role
/// that also carries a limit for the token's mint can sell it.
#[test]
fn selling_needs_a_limit_for_the_mint() {
    let mut e = setup();
    e.buy(SOL / 10).expect("buy");
    let held = e.token(&e.a.user_base_token_account);
    let err = err_of(e.sell(held));
    assert!(err.contains(&custom(errors::MISSING_PERMISSION)), "{err}");

    let mut m = Mandate::c2_default();
    m.quote_assets.push(QuoteAsset {
        symbol: "base".into(),
        mint: e.a.base_mint,
        decimals: 6,
        per_window: u64::MAX,
    });
    let mut f = setup_with(m);
    f.buy(SOL / 10).expect("buy");
    let held = f.token(&f.a.user_base_token_account);
    let wsol = f.a.user_quote_token_account;
    let before = f.token(&wsol);
    f.sell(held).expect("sell with a limit for the mint");
    assert!(f.token(&wsol) > before);
}
