//! The Founder Badge's transactions run against the real Token-2022 and
//! Associated Token programs in LiteSVM (both bundled with it, signatures
//! verified): the mint's creation with each extension, a claim, a second
//! claim, a transfer, a holder short of tokens, a claim tampered with after
//! the server signed it, a badge account someone else opened first, and
//! minting closed for good once the supply is reached.
//! The world (`badge_world`) is shared with `community_badge`.

use badge_world::*;
use mb_chain::Signature;
use mb_chain::programs::{TOKEN_2022_PROGRAM_ID, create_ata_idempotent};
use mb_service::community::badge::{self, BADGE_ACCOUNT_SPACE, BADGE_MINT_SPACE, CLAIM_CU_LIMIT};
use solana_keypair::Keypair;
use solana_message::VersionedMessage;
use solana_signer::Signer;

mod badge_world;

#[test]
fn the_mint_is_created_with_every_extension() {
    let w = World::new();
    let acct = w.svm.get_account(&w.badge_mint).unwrap();
    assert_eq!(acct.owner, TOKEN_2022_PROGRAM_ID);
    assert_eq!(
        acct.data.len(),
        badge::badge_mint_total_space(&badge_world::badge_meta())
    );
    assert!(acct.data.len() > BADGE_MINT_SPACE, "the metadata grew it");
    assert!(acct.lamports >= w.svm.minimum_balance_for_rent_exemption(acct.data.len()));
    // Base mint: the badge key mints, nobody freezes, decimals 0, no supply.
    let (authority, decimals, sup) = badge::read_mint(&acct.owner.to_string(), &acct.data).unwrap();
    assert_eq!(authority, Some(w.badge_key.pubkey().to_string()));
    assert_eq!((decimals, sup), (0, 0));
    assert_eq!(acct.data[46..50], [0, 0, 0, 0], "no freeze authority");
    assert_eq!(acct.data[165], 1, "a mint");
    let ext = extensions(&acct.data);
    let types: Vec<u16> = ext.iter().map(|e| e.0).collect();
    assert_eq!(
        types,
        vec![9, 18, 19],
        "NonTransferable, MetadataPointer, TokenMetadata"
    );
    // The pointer: moved only by the treasury, pointing at the mint itself.
    let ptr = &ext[1].1;
    assert_eq!(ptr[..32], w.treasury.pubkey().to_bytes());
    assert_eq!(ptr[32..64], w.badge_mint.to_bytes());
    // The metadata: the treasury may update it; name, symbol, uri; nothing else.
    let md = &ext[2].1;
    assert_eq!(md[..32], w.treasury.pubkey().to_bytes());
    assert_eq!(md[32..64], w.badge_mint.to_bytes());
    let mut i = 64;
    let mut strings = vec![];
    for _ in 0..3 {
        let len = u32::from_le_bytes(md[i..i + 4].try_into().unwrap()) as usize;
        strings.push(String::from_utf8(md[i + 4..i + 4 + len].to_vec()).unwrap());
        i += 4 + len;
    }
    let m = badge_world::badge_meta();
    assert_eq!(strings, [m.name, m.symbol, m.uri]);
    assert_eq!(md[i..], [0, 0, 0, 0], "no additional metadata");
}

#[test]
fn a_claim_pays_the_price_to_the_treasury_and_mints_one_badge() {
    let mut w = World::new();
    let h = w.holder(250_000 * UNIT);
    let before = w.balances(&h.pubkey());
    assert_eq!(before, (250_000 * UNIT, 0, None, 0));
    let r = w
        .svm
        .send_transaction(w.claim(&h))
        .unwrap_or_else(|e| panic!("{:?}\n{:#?}", e.err, e.meta.logs));
    assert!(
        r.compute_units_consumed < CLAIM_CU_LIMIT as u64,
        "{}",
        r.compute_units_consumed
    );
    eprintln!("a claim used {} compute units", r.compute_units_consumed);
    assert_eq!(
        w.balances(&h.pubkey()),
        (150_000 * UNIT, PRICE_RAW, Some(1), 1)
    );
    // The badge account: the holder's, the size the summary's rent is for.
    let acct = w.svm.get_account(&w.badge_of(&h.pubkey())).unwrap();
    assert_eq!(acct.data[32..64], h.pubkey().to_bytes());
    assert_eq!(acct.data.len(), BADGE_ACCOUNT_SPACE);
    assert_eq!(
        acct.lamports,
        w.svm
            .minimum_balance_for_rent_exemption(BADGE_ACCOUNT_SPACE)
    );
    let types: Vec<u16> = extensions(&acct.data).iter().map(|e| e.0).collect();
    assert!(types.contains(&13), "NonTransferableAccount: {types:?}");

    // A second claim from the same wallet fails with its payment.
    w.svm.expire_blockhash();
    let mut p = w.parts(&h.pubkey());
    p.badge_account_exists = false;
    let mut t = badge::claim_tx(&p, w.svm.latest_blockhash(), &w.badge_key).unwrap();
    t.signatures[0] = h.sign_message(&t.message.serialize());
    assert!(w.svm.send_transaction(t).is_err());
    assert_eq!(
        w.balances(&h.pubkey()),
        (150_000 * UNIT, PRICE_RAW, Some(1), 1)
    );
    // Nor does the close-and-reopen form get past a badge already there.
    w.svm.expire_blockhash();
    assert!(w.parts(&h.pubkey()).badge_account_exists);
    let e = w.svm.send_transaction(w.claim(&h)).unwrap_err();
    assert!(
        e.meta
            .logs
            .iter()
            .any(|l| l.contains("Non-native account can only be closed if its balance is zero")),
        "{:#?}",
        e.meta.logs
    );
    assert_eq!(
        w.balances(&h.pubkey()),
        (150_000 * UNIT, PRICE_RAW, Some(1), 1)
    );
}

#[test]
fn a_badge_cannot_be_transferred() {
    let mut w = World::new();
    let h = w.holder(100_000 * UNIT);
    w.svm.send_transaction(w.claim(&h)).unwrap();
    let other = Keypair::new();
    w.svm.airdrop(&other.pubkey(), 100_000_000).unwrap();
    let ixs = [
        create_ata_idempotent(
            &h.pubkey(),
            &other.pubkey(),
            &w.badge_mint,
            &TOKEN_2022_PROGRAM_ID,
        ),
        badge::transfer_checked(
            &w.badge_of(&h.pubkey()),
            &w.badge_mint,
            &w.badge_of(&other.pubkey()),
            &h.pubkey(),
            1,
            0,
        ),
    ];
    let e = w
        .svm
        .send_transaction(tx(&w.svm, &h.pubkey(), &ixs, &[&h]))
        .unwrap_err();
    assert!(
        e.meta
            .logs
            .iter()
            .any(|l| l.contains("Transfer is disabled for this mint")),
        "{:#?}",
        e.meta.logs
    );
    assert_eq!(amount(&w.svm, &w.badge_of(&h.pubkey())), Some(1));
    assert_eq!(amount(&w.svm, &w.badge_of(&other.pubkey())), None);
}

#[test]
fn a_holder_short_of_the_price_gets_nothing_and_pays_nothing_but_the_fee() {
    let mut w = World::new();
    let h = w.holder(100_000 * UNIT - 1);
    let sol = w.svm.get_account(&h.pubkey()).unwrap().lamports;
    let e = w.svm.send_transaction(w.claim(&h)).unwrap_err();
    assert!(
        e.meta.logs.iter().any(|l| l.contains("insufficient funds")),
        "{:#?}",
        e.meta.logs
    );
    assert_eq!(w.balances(&h.pubkey()), (100_000 * UNIT - 1, 0, None, 0));
    let spent = sol - w.svm.get_account(&h.pubkey()).unwrap().lamports;
    assert!(spent < 1_000_000, "only the fee: {spent}");
}

#[test]
fn a_claim_changed_after_the_server_signed_it_fails_its_signature_check() {
    let mut w = World::new();
    let h = w.holder(250_000 * UNIT);
    let thief = w.holder(0);
    // The brain's claim, with its payment redirected to another account
    // and its price cut, then signed by the holder.
    let mut t = badge::claim_tx(
        &w.parts(&h.pubkey()),
        w.svm.latest_blockhash(),
        &w.badge_key,
    )
    .unwrap();
    let VersionedMessage::V0(m) = &mut t.message else {
        panic!("v0")
    };
    let treasury_tokens = w.tokens_of(&w.treasury.pubkey());
    let i = m
        .account_keys
        .iter()
        .position(|k| *k == treasury_tokens)
        .unwrap();
    m.account_keys[i] = w.tokens_of(&thief.pubkey());
    t.signatures[0] = h.sign_message(&t.message.serialize());
    let e = w.svm.send_transaction(t.clone()).unwrap_err();
    assert_eq!(
        e.err.to_string(),
        "Transaction did not pass signature verification"
    );
    // Only the price changed: refused the same way.
    let mut t2 = w.claim(&h);
    let VersionedMessage::V0(m) = &mut t2.message else {
        panic!("v0")
    };
    let transfer = m
        .instructions
        .iter_mut()
        .find(|ix| ix.data.first() == Some(&12))
        .unwrap();
    transfer.data[1..9].copy_from_slice(&1u64.to_le_bytes());
    t2.signatures[0] = h.sign_message(&t2.message.serialize());
    assert_eq!(
        w.svm.send_transaction(t2).unwrap_err().err.to_string(),
        "Transaction did not pass signature verification"
    );
    // A claim the holder builds without the badge key's signature.
    let mut t3 = w.claim(&h);
    t3.signatures[1] = Signature::default();
    assert!(w.svm.send_transaction(t3).is_err());
    assert_eq!(w.balances(&h.pubkey()), (250_000 * UNIT, 0, None, 0));
    assert_eq!(amount(&w.svm, &w.tokens_of(&thief.pubkey())), Some(0));
}

#[test]
fn a_badge_account_someone_else_opened_first_doesnt_block_the_claim() {
    let mut w = World::new();
    let h = w.holder(100_000 * UNIT);
    let griefer = Keypair::new();
    w.svm.airdrop(&griefer.pubkey(), 100_000_000).unwrap();
    let ix = create_ata_idempotent(
        &griefer.pubkey(),
        &h.pubkey(),
        &w.badge_mint,
        &TOKEN_2022_PROGRAM_ID,
    );
    w.svm
        .send_transaction(tx(&w.svm, &griefer.pubkey(), &[ix], &[&griefer]))
        .unwrap();
    assert_eq!(amount(&w.svm, &w.badge_of(&h.pubkey())), Some(0));
    assert!(w.parts(&h.pubkey()).badge_account_exists);
    let sol = w.svm.get_account(&h.pubkey()).unwrap().lamports;
    let r = w
        .svm
        .send_transaction(w.claim(&h))
        .unwrap_or_else(|e| panic!("{:?}\n{:#?}", e.err, e.meta.logs));
    assert!(
        r.compute_units_consumed < CLAIM_CU_LIMIT as u64,
        "{}",
        r.compute_units_consumed
    );
    eprintln!(
        "a claim closing the account first used {} compute units",
        r.compute_units_consumed
    );
    assert_eq!(w.balances(&h.pubkey()), (0, PRICE_RAW, Some(1), 1));
    // The rent the griefer paid came back to the holder and paid for the new
    // account, so the holder spent only the fee.
    let spent = sol - w.svm.get_account(&h.pubkey()).unwrap().lamports;
    assert!(spent < 1_000_000, "{spent}");
}

#[test]
fn closing_minting_ends_every_claim_for_good() {
    let mut w = World::new();
    let first = w.holder(100_000 * UNIT);
    w.svm.send_transaction(w.claim(&first)).unwrap();
    assert_eq!(supply(&w.svm, &w.badge_mint), 1);
    // A claim signed before minting closed, sent after.
    let late = w.holder(100_000 * UNIT);
    let signed_before = w.claim(&late);

    // Only the badge key can close it: the treasury alone can't.
    let by_treasury = tx(
        &w.svm,
        &w.treasury.pubkey(),
        &[badge::remove_mint_authority(
            &w.badge_mint,
            &w.treasury.pubkey(),
        )],
        &[&w.treasury],
    );
    assert!(w.svm.send_transaction(by_treasury).is_err());
    let close = tx(
        &w.svm,
        &w.treasury.pubkey(),
        &[badge::remove_mint_authority(
            &w.badge_mint,
            &w.badge_key.pubkey(),
        )],
        &[&w.treasury, &w.badge_key],
    );
    w.svm
        .send_transaction(close)
        .unwrap_or_else(|e| panic!("{:?}\n{:#?}", e.err, e.meta.logs));
    let mint = w.svm.get_account(&w.badge_mint).unwrap();
    assert_eq!(&mint.data[..4], &[0, 0, 0, 0], "no mint authority");

    let e = w.svm.send_transaction(signed_before).unwrap_err();
    assert!(
        e.meta.logs.iter().any(|l| l.contains("fixed")),
        "{:#?}",
        e.meta.logs
    );
    assert_eq!(
        w.balances(&late.pubkey()),
        (100_000 * UNIT, PRICE_RAW, None, 1)
    );
    assert_eq!(supply(&w.svm, &w.badge_mint), 1);
}
