//! The owner's transactions (`mb_swig::owner`) exactly as the brain builds
//! them for the owner's wallet, run against the real Swig program in
//! LiteSVM: each signed by the owner alone, under its own compute limit,
//! and small enough for one Solana packet.

use mb_swig::ix::SwigWallet;
use mb_swig::mandate::{Mandate, QuoteAsset, SOL};
use mb_swig::owner::{self, WALLET_RESERVE};
use mb_swig_testkit::{Env, setup};
use solana_address::Address;
use solana_instruction::Instruction;
use solana_keypair::Keypair;
use solana_signer::Signer;
use solana_transaction::Transaction;

/// Solana's packet limit for a whole transaction.
const PACKET: usize = 1232;

fn send_as_owner(e: &mut Env, ixs: &[Instruction]) -> anyhow::Result<u64> {
    let owner = e.owner.insecure_clone();
    e.t.svm.expire_blockhash();
    let tx = Transaction::new_signed_with_payer(
        ixs,
        Some(&owner.pubkey()),
        &[&owner],
        e.t.svm.latest_blockhash(),
    );
    let size = bincode::serialize(&tx).unwrap().len();
    assert!(size <= PACKET, "{size} bytes");
    let m = e.send_tx(tx.into())?;
    Ok(m.compute_units_consumed)
}

fn with_mints(n: u8) -> Mandate {
    let mut m = Mandate::c2_default();
    for i in 0..n {
        m.quote_assets.push(QuoteAsset {
            symbol: format!("T{i}"),
            mint: Address::new_from_array([100 + i; 32]),
            decimals: 6,
            per_window: 1_000_000,
        });
    }
    m
}

fn size_of(ixs: &[Instruction], payer: &Address) -> usize {
    let tx = Transaction::new_with_payer(ixs, Some(payer));
    bincode::serialize(&tx).unwrap().len()
}

/// The largest number of extra mint limits that fits in one transaction,
/// for create and for a change of limits.
#[test]
fn how_many_token_limits_fit_in_one_transaction() {
    let s = SwigWallet::new([1; 32]);
    let o = Address::new_from_array([2; 32]);
    let k = Address::new_from_array([3; 32]);
    let fits = |f: &dyn Fn(&Mandate) -> Vec<Instruction>| {
        (0..20u8)
            .take_while(|n| size_of(&f(&with_mints(*n)), &o) <= PACKET)
            .last()
    };
    let create = fits(&|m| owner::create(&s, &o, &k, m)).unwrap();
    let change = fits(&|m| owner::set_limits(&s, &o, Some(1), &k, m)).unwrap();
    assert!(create >= 3, "create fits {create} extra mints");
    assert!(change >= 3, "a change fits {change} extra mints");
    // C2 lists two token limits (wSOL, USDC) before the extra mints.
    assert_eq!(
        (2 + create as usize, 2 + change as usize),
        (
            owner::MAX_TOKEN_LIMITS_CREATE,
            owner::MAX_TOKEN_LIMITS_CHANGE
        )
    );
}

#[test]
fn create_change_revoke_fund_and_withdraw_from_the_owners_wallet() {
    let mut e = setup();
    let o = e.owner.pubkey();
    let session = Keypair::new();
    e.t.svm.airdrop(&session.pubkey(), SOL).unwrap();
    let swig = SwigWallet::new([77; 32]);

    // Create: the wallet and the brain's role in one transaction.
    let m = Mandate::c2_default();
    let cu =
        send_as_owner(&mut e, &owner::create(&swig, &o, &session.pubkey(), &m)).expect("create");
    assert!(cu < owner::COMPUTE_UNITS as u64, "create used {cu}");
    let c = mb_swig::state::ConfigView::decode(&e.t.svm.get_account(&swig.config).unwrap().data)
        .unwrap();
    assert_eq!(c.role_for(&session.pubkey()), Some(1));
    assert_eq!(c.role_for(&o), Some(0));
    assert_eq!(c.role(1).unwrap().sol_left(), Some(SOL / 2));

    // Fund: a plain transfer.
    let before = e.t.svm.get_balance(&swig.wallet).unwrap_or(0);
    send_as_owner(&mut e, &owner::fund(&swig, &o, SOL)).expect("fund");
    assert_eq!(e.t.svm.get_balance(&swig.wallet).unwrap(), before + SOL);

    // Change limits, with a token the brain may now sell.
    let token = Address::new_from_array([90; 32]);
    let mut m2 = Mandate::c2_default().with_sol_per_window(SOL / 10);
    m2.quote_assets.push(QuoteAsset {
        symbol: "X".into(),
        mint: token,
        decimals: 6,
        per_window: 5_000_000,
    });
    send_as_owner(
        &mut e,
        &owner::set_limits(&swig, &o, Some(1), &session.pubkey(), &m2),
    )
    .expect("change");
    let c = mb_swig::state::ConfigView::decode(&e.t.svm.get_account(&swig.config).unwrap().data)
        .unwrap();
    let role = c.role_for(&session.pubkey()).unwrap();
    assert_ne!(role, 1, "a replaced role gets a new id");
    assert!(c.role(1).is_none());
    assert_eq!(c.role(role).unwrap().sol_left(), Some(SOL / 10));
    assert_eq!(c.role(role).unwrap().token_left(&token), Some(5_000_000));

    // Revoke, then add the role again.
    send_as_owner(&mut e, &owner::revoke(&swig, &o, role)).expect("revoke");
    let c = mb_swig::state::ConfigView::decode(&e.t.svm.get_account(&swig.config).unwrap().data)
        .unwrap();
    assert_eq!(c.role_for(&session.pubkey()), None);
    send_as_owner(
        &mut e,
        &owner::set_limits(&swig, &o, None, &session.pubkey(), &m),
    )
    .expect("grant again");
    let c = mb_swig::state::ConfigView::decode(&e.t.svm.get_account(&swig.config).unwrap().data)
        .unwrap();
    assert!(c.role_for(&session.pubkey()).is_some());

    // Withdraw through the root role, leaving the reserve.
    let bal = e.t.svm.get_balance(&swig.wallet).unwrap();
    let owner_before = e.t.svm.get_balance(&o).unwrap();
    send_as_owner(&mut e, &owner::withdraw(&swig, &o, bal - WALLET_RESERVE)).expect("withdraw");
    assert_eq!(e.t.svm.get_balance(&swig.wallet).unwrap(), WALLET_RESERVE);
    assert!(e.t.svm.get_balance(&o).unwrap() > owner_before);
}

/// Only the wallet's root can change it: another wallet's transaction to
/// revoke the brain's role fails on chain.
#[test]
fn another_wallet_cannot_change_the_mandate() {
    let mut e = setup();
    let thief = Keypair::new();
    e.t.svm.airdrop(&thief.pubkey(), SOL).unwrap();
    let ixs = owner::revoke(&e.swig, &thief.pubkey(), e.role);
    e.t.svm.expire_blockhash();
    let tx = Transaction::new_signed_with_payer(
        &ixs,
        Some(&thief.pubkey()),
        &[&thief],
        e.t.svm.latest_blockhash(),
    );
    assert!(e.send_tx(tx.into()).is_err());
    assert!(e.config().role(e.role).is_some());
}
