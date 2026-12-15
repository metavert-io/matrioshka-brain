//! The signer's local check: within the mandate it signs (a valid
//! signature from the session key, in place); outside it refuses, and every
//! verdict is journaled.

mod common;

use std::sync::atomic::{AtomicU64, Ordering};

use common::*;
use mb_signer::key::SessionKey;
use mb_signer::policy::{self, JUPITER_ROUTE, JUPITER_SHARED_ACCOUNTS_ROUTE, Outflow};
use mb_signer::{Entry, Journal, Signer};
use mb_swig::ix::{self, SwigWallet};
use mb_swig::mandate::{Mandate, Mode};
use mb_swig::programs::{COMPUTE_BUDGET, JUPITER, TOKEN, USDC_MINT, WSOL_MINT, ata};
use serde_json::{Value, json};
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use solana_message::VersionedMessage;
use solana_message::v0;
use solana_transaction::versioned::VersionedTransaction;

fn clock() -> u64 {
    1_800_000_000_000
}

/// A clock only the window test moves.
static NOW: AtomicU64 = AtomicU64::new(1_800_000_000_000);
fn moving_clock() -> u64 {
    NOW.load(Ordering::SeqCst)
}

fn direct() -> Mandate {
    let mut m = Mandate::c2_default();
    m.mode = Mode::Direct;
    m
}

struct T {
    s: Signer,
    me: Address,
    _dir: tempfile::TempDir,
    journal: std::path::PathBuf,
}

fn signer(m: Mandate, key: SessionKey) -> T {
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("j.jsonl");
    let me = key.pubkey();
    let s = Signer::with_clock(key, m, Journal::open(&journal).unwrap(), clock).unwrap();
    T {
        s,
        me,
        _dir: dir,
        journal,
    }
}

impl T {
    fn sign(&self, ixs: &[Instruction]) -> Value {
        self.sign_tx(&unsigned(ixs, &self.me))
    }
    fn sign_tx(&self, tx: &VersionedTransaction) -> Value {
        let req = json!({"op": "sign", "tx": b64(tx), "purpose": "test"});
        self.s.handle(&req.to_string())
    }
    fn entries(&self) -> Vec<Entry> {
        Journal::open(&self.journal).unwrap().entries().unwrap()
    }
}

fn signed(v: &Value) -> VersionedTransaction {
    assert_eq!(v["ok"], true, "{v}");
    from_b64(v["tx"].as_str().unwrap())
}

fn refused(v: &Value, why: &str) {
    assert_eq!(v["ok"], false, "{v}");
    let r = v["refused"].as_str().unwrap_or_else(|| panic!("{v}"));
    assert!(r.contains(why), "refused for {r:?}, expected {why:?}");
}

#[test]
fn within_the_mandate_it_signs_with_the_session_key() {
    let t = signer(direct(), SessionKey::generate());
    let a = swap_accounts(t.me);
    let unsigned_tx = unsigned(&[buy_exact(&a, SOL / 10)], &t.me);
    let v = t.sign_tx(&unsigned_tx);
    let tx = signed(&v);
    assert_eq!(tx.message, unsigned_tx.message);
    assert_eq!(tx.signatures.len(), 1);
    assert!(
        tx.signatures[0].verify(t.me.as_ref(), &tx.message.serialize()),
        "a valid signature by the session key"
    );
    assert_eq!(v["signature"], tx.signatures[0].to_string());
    let e = t.entries();
    let last = e.last().unwrap();
    assert_eq!(last.verdict, "signed");
    assert_eq!(last.purpose.as_deref(), Some("test"));
    let o = last.outflow.as_ref().unwrap();
    assert_eq!(o.quote[&WSOL_MINT.to_string()], SOL / 10);
    assert!(
        last.programs
            .contains(&mb_swig::programs::PUMPSWAP.to_string())
    );
}

#[test]
fn a_program_off_the_list_is_refused() {
    let t = signer(direct(), SessionKey::generate());
    let ix = Instruction {
        program_id: Address::new_from_array([77; 32]),
        accounts: vec![AccountMeta::new(t.me, true)],
        data: vec![1, 2, 3],
    };
    refused(&t.sign(&[ix]), "is not in the mandate");
    let e = t.entries();
    assert_eq!(e.last().unwrap().verdict, "refused");
    assert!(e.last().unwrap().signature.is_none());
}

#[test]
fn over_the_daily_limit_is_refused() {
    let t = signer(direct(), SessionKey::generate());
    let a = swap_accounts(t.me);
    // At once: a buy whose maximum input is over the day's 0.5 SOL.
    refused(&t.sign(&[buy(&a, 6 * SOL / 10)]), "over the daily limit");
    // Cumulatively: 0.3 + 0.3.
    signed(&t.sign(&[buy_exact(&a, 3 * SOL / 10)]));
    refused(
        &t.sign(&[buy_exact(&a, 3 * SOL / 10)]),
        "over the daily limit",
    );
    signed(&t.sign(&[buy_exact(&a, 2 * SOL / 10)]));
    // Lamports: wrapping 0.6 SOL in one go.
    let wsol = ata(&t.me, &TOKEN, &WSOL_MINT);
    refused(
        &t.sign(&[transfer(&t.me, &wsol, 6 * SOL / 10)]),
        "over the daily limit",
    );
    // Sells take nothing out.
    signed(&t.sign(&[sell(&a, 1_000_000)]));
}

#[test]
fn the_window_rolls_and_survives_a_restart() {
    let key = SessionKey::generate();
    let b58 = key.insecure_base58();
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("j.jsonl");
    let me = key.pubkey();
    let t = T {
        s: Signer::with_clock(
            key,
            direct(),
            Journal::open(&journal).unwrap(),
            moving_clock,
        )
        .unwrap(),
        me,
        _dir: dir,
        journal,
    };
    let a = swap_accounts(t.me);
    signed(&t.sign(&[buy_exact(&a, 4 * SOL / 10)]));
    // A new signer on the same journal remembers the spend.
    let again = Signer::with_clock(
        SessionKey::from_base58(&b58).unwrap(),
        direct(),
        Journal::open(&t.journal).unwrap(),
        moving_clock,
    )
    .unwrap();
    let m: Value = again.handle(r#"{"op":"mandate"}"#);
    assert_eq!(m["left"]["quote"][WSOL_MINT.to_string()], SOL / 10);
    let tx = unsigned(&[buy_exact(&a, 2 * SOL / 10)], &t.me);
    let req = json!({"op": "sign", "tx": b64(&tx)}).to_string();
    refused(&again.handle(&req), "over the daily limit");
    // A day later it is free again.
    NOW.fetch_add(86_400_000 + 1, Ordering::SeqCst);
    assert_eq!(again.handle(&req)["ok"], true);
}

#[test]
fn foreign_destinations_are_refused() {
    let t = signer(direct(), SessionKey::generate());
    let stranger = Address::new_from_array([99; 32]);
    refused(
        &t.sign(&[transfer(&t.me, &stranger, 1)]),
        "not the wallet's own account",
    );
    // A token transfer out of the wSOL account to someone else's.
    let wsol = ata(&t.me, &TOKEN, &WSOL_MINT);
    let theirs = ata(&stranger, &TOKEN, &WSOL_MINT);
    let mut data = vec![3];
    data.extend(1000u64.to_le_bytes());
    let tok = Instruction {
        program_id: TOKEN,
        accounts: vec![
            AccountMeta::new(wsol, false),
            AccountMeta::new(theirs, false),
            AccountMeta::new_readonly(t.me, true),
        ],
        data,
    };
    refused(&t.sign(&[tok]), "not the wallet's own account");
    // A swap paying out to someone else's token account.
    let mut a = swap_accounts(t.me);
    a.user_base_token_account = ata(&stranger, &TOKEN, &a.base_mint);
    refused(&t.sign(&[buy_exact(&a, SOL / 100)]), "not the wallet's own");
    // Closing a token account into someone else's.
    let close = Instruction {
        program_id: TOKEN,
        accounts: vec![
            AccountMeta::new(wsol, false),
            AccountMeta::new(stranger, false),
            AccountMeta::new_readonly(t.me, true),
        ],
        data: vec![9],
    };
    refused(&t.sign(&[close]), "into another account");
}

#[test]
fn shape_checks() {
    let t = signer(direct(), SessionKey::generate());
    let other = Address::new_from_array([3; 32]);
    let a = swap_accounts(t.me);
    // Paid by another account.
    let tx = unsigned(&[buy_exact(&a, 1)], &other);
    refused(&t.sign_tx(&tx), "fee payer");
    // Needs a second signature.
    let ix = transfer(&other, &t.me, 1);
    let tx = unsigned(&[ix], &t.me);
    refused(&t.sign_tx(&tx), "signatures besides");
    // Address lookup tables.
    let m = v0::Message {
        header: solana_message::MessageHeader {
            num_required_signatures: 1,
            num_readonly_signed_accounts: 0,
            num_readonly_unsigned_accounts: 0,
        },
        account_keys: vec![t.me],
        recent_blockhash: Default::default(),
        instructions: vec![],
        address_table_lookups: vec![solana_message::v0::MessageAddressTableLookup {
            account_key: other,
            writable_indexes: vec![0],
            readonly_indexes: vec![],
        }],
    };
    let tx = VersionedTransaction {
        signatures: vec![Default::default()],
        message: VersionedMessage::V0(m),
    };
    refused(&t.sign_tx(&tx), "lookup tables");
    // Garbage.
    let v = t.s.handle(r#"{"op":"sign","tx":"!!"}"#);
    assert_eq!(v["error"], "tx is not base64");
    let v = t.s.handle("not json");
    assert_eq!(v["ok"], false);
    let v = t.s.handle(r#"{"op":"steal"}"#);
    assert_eq!(v["ok"], false);
}

fn swig_mandate(me: Address) -> (Mandate, SwigWallet) {
    let s = SwigWallet::new([42; 32]);
    let mut m = Mandate::c2_default();
    m.swig = Some(s.config);
    m.wallet = Some(s.wallet);
    m.role_id = Some(1);
    m.session_key = Some(me);
    (m, s)
}

#[test]
fn swig_mode_signs_only_through_the_role() {
    let key = SessionKey::generate();
    let me = key.pubkey();
    let (m, s) = swig_mandate(me);
    let t = signer(m, key);
    let a = swap_accounts(s.wallet);
    let wsol = a.user_quote_token_account;
    let compute = Instruction {
        program_id: mb_swig::programs::COMPUTE_BUDGET,
        accounts: vec![],
        data: vec![2, 0, 0, 1, 0],
    };
    let open =
        mb_venue_check::pumpswap::ix::create_ata_idempotent(&me, &s.wallet, &a.base_mint, &TOKEN);
    let mut ixs = vec![compute, open];
    ixs.extend(ix::wrap(&s, 1, &me, vec![buy_exact(&a, SOL / 10)]));
    signed(&t.sign(&ixs));
    // The wallet wraps SOL into its own wSOL account through the role.
    signed(&t.sign(&ix::wrap(
        &s,
        1,
        &me,
        vec![transfer(&s.wallet, &wsol, SOL / 10)],
    )));
    // The same swap not wrapped needs the wallet's signature: refused.
    refused(&t.sign(&[buy_exact(&a, SOL / 10)]), "signatures besides");
    // Any other top-level instruction: refused, even a transfer of the
    // session key's own SOL.
    refused(&t.sign(&[transfer(&me, &wsol, 1)]), "at top level");
    // Through another role, or for another wallet.
    refused(
        &t.sign(&ix::wrap(&s, 0, &me, vec![buy_exact(&a, SOL / 10)])),
        "through role 0",
    );
    let other = SwigWallet::new([43; 32]);
    let a2 = swap_accounts(other.wallet);
    refused(
        &t.sign(&ix::wrap(&other, 1, &me, vec![buy_exact(&a2, SOL / 10)])),
        "another Swig wallet",
    );
    // Over the limit inside the wrap (0.1 wSOL spent; 0.45 more is too much).
    refused(
        &t.sign(&ix::wrap(&s, 1, &me, vec![buy_exact(&a, 45 * SOL / 100)])),
        "over the daily limit",
    );
    // A swap by the session key's own accounts instead of the wallet's.
    let mine = swap_accounts(me);
    refused(
        &t.sign(&ix::wrap(&s, 1, &me, vec![buy_exact(&mine, 1)])),
        "the user is not the wallet",
    );
    // Role management is the owner's, never the signer's.
    let add = ix::add_role(&s, &me, &me, 1, &me, &Mandate::c2_default());
    refused(&t.sign(&[add]), "Swig");
}

#[test]
fn a_swig_mandate_without_a_wallet_signs_nothing() {
    let t = signer(Mandate::c2_default(), SessionKey::generate());
    let a = swap_accounts(t.me);
    refused(&t.sign(&[buy_exact(&a, 1)]), "no Swig wallet");
}

#[test]
fn a_mandate_for_another_key_is_refused_at_start() {
    let (m, _) = swig_mandate(Address::new_from_array([1; 32]));
    let dir = tempfile::tempdir().unwrap();
    let j = Journal::open(&dir.path().join("j")).unwrap();
    let e = Signer::new(SessionKey::generate(), m, j).err().unwrap();
    assert!(e.to_string().contains("granted to"));
}

fn jupiter(disc: [u8; 8], accounts: Vec<Address>, in_amount: u64) -> Instruction {
    let mut data = disc.to_vec();
    if disc == JUPITER_SHARED_ACCOUNTS_ROUTE {
        data.push(0); // id
    }
    data.extend([1, 0, 0, 0, 9, 9, 9, 100, 0, 1]); // a route plan the signer doesn't read
    data.extend(in_amount.to_le_bytes());
    data.extend(123u64.to_le_bytes());
    data.extend(50u16.to_le_bytes());
    data.push(0);
    Instruction {
        program_id: JUPITER,
        accounts: accounts
            .into_iter()
            .map(|a| AccountMeta::new(a, false))
            .collect(),
        data,
    }
}

#[test]
fn jupiter_routes_count_their_input() {
    use sha2::{Digest, Sha256};
    let d = |name: &str| -> [u8; 8] {
        Sha256::digest(format!("global:{name}").as_bytes())[..8]
            .try_into()
            .unwrap()
    };
    assert_eq!(d("route"), JUPITER_ROUTE);
    assert_eq!(d("shared_accounts_route"), JUPITER_SHARED_ACCOUNTS_ROUTE);

    let t = signer(direct(), SessionKey::generate());
    let me = t.me;
    let x = Address::new_from_array([60; 32]);
    let meme = Address::new_from_array([61; 32]);
    let wsol = ata(&me, &TOKEN, &WSOL_MINT);
    let usdc = ata(&me, &TOKEN, &USDC_MINT);
    // USDC -> SOL hop: counts 20 USDC.
    let route = |src, dst, mint, amt| {
        jupiter(
            JUPITER_ROUTE,
            vec![TOKEN, me, src, dst, JUPITER, mint, JUPITER, x, JUPITER],
            amt,
        )
    };
    let v = t.sign(&[route(usdc, wsol, WSOL_MINT, 20_000_000)]);
    signed(&v);
    let o = t.entries().last().unwrap().outflow.clone().unwrap();
    assert_eq!(o.quote[&USDC_MINT.to_string()], 20_000_000);
    // Over USDC's 75 a day.
    refused(
        &t.sign(&[route(usdc, wsol, WSOL_MINT, 60_000_000)]),
        "over the daily limit",
    );
    // A meme token sold into wSOL: no quote out.
    let meme_acc = ata(&me, &TOKEN, &meme);
    signed(&t.sign(&[route(meme_acc, wsol, WSOL_MINT, 5_000)]));
    // Meme to meme: refused; to a stranger: refused.
    let meme2 = Address::new_from_array([62; 32]);
    let meme2_acc = ata(&me, &TOKEN, &meme2);
    refused(
        &t.sign(&[route(meme_acc, meme2_acc, meme2, 5)]),
        "non-quote token to a non-quote",
    );
    let stranger = ata(&Address::new_from_array([99; 32]), &TOKEN, &WSOL_MINT);
    refused(
        &t.sign(&[route(usdc, stranger, WSOL_MINT, 5)]),
        "not the wallet's own",
    );
    // shared_accounts_route: wSOL -> meme counts its input.
    let shared = jupiter(
        JUPITER_SHARED_ACCOUNTS_ROUTE,
        vec![
            TOKEN, x, me, wsol, x, x, meme_acc, WSOL_MINT, meme, JUPITER, x, x, JUPITER,
        ],
        SOL / 10,
    );
    signed(&t.sign(&[shared]));
    let o = t.entries().last().unwrap().outflow.clone().unwrap();
    assert_eq!(o.quote[&WSOL_MINT.to_string()], SOL / 10);
    // Other Jupiter instructions can't be decoded: refused.
    let mut other = route(usdc, wsol, WSOL_MINT, 1);
    other.data[0] ^= 1;
    refused(&t.sign(&[other]), "only route");
}

#[test]
fn left_is_reported_with_the_mandate() {
    let t = signer(direct(), SessionKey::generate());
    let v = t.s.handle(r#"{"op":"mandate"}"#);
    assert_eq!(v["ok"], true);
    assert_eq!(v["mandate"]["schema"], "mb-mandate/1");
    assert_eq!(v["left"]["lamports"], SOL / 2);
    let pk = t.s.handle(r#"{"op":"pubkey"}"#);
    assert_eq!(pk["pubkey"], t.me.to_string());
    // The pure check agrees with an empty allowance.
    let a = swap_accounts(t.me);
    let tx = unsigned(&[buy_exact(&a, 1)], &t.me);
    assert!(policy::check(&direct(), &t.me, &tx, &Outflow::default()).is_err());
}

/// `reload` picks up a mandate the brain rewrote from the chain; a file
/// that doesn't validate, or one granted to another key, leaves the old
/// mandate in force. Without a mandate file, `reload` is refused.
#[test]
fn reload_reads_the_mandate_file_again() {
    let key = SessionKey::generate();
    let me = key.pubkey();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("mandate.json");
    std::fs::write(&file, Mandate::c2_default().to_json()).unwrap();
    let j = Journal::open(&dir.path().join("j")).unwrap();
    let s = Signer::with_clock(key, Mandate::c2_default(), j, clock)
        .unwrap()
        .with_mandate_file(&file);
    let reload = || s.handle(r#"{"op":"reload"}"#);
    // The role is granted on chain: the brain writes the wallet in.
    let (m, sw) = swig_mandate(me);
    std::fs::write(&file, m.to_json()).unwrap();
    let r = reload();
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["mandate"]["wallet"], sw.wallet.to_string());
    assert_eq!(s.mandate(), m);
    let v = s.handle(r#"{"op":"mandate"}"#);
    assert_eq!(v["mandate"]["role_id"], 1);

    // Granted to another key: refused, the old one stays.
    let (other, _) = swig_mandate(Address::new_from_array([1; 32]));
    std::fs::write(&file, other.to_json()).unwrap();
    let r = reload();
    assert_eq!(r["ok"], false);
    assert!(r["error"].as_str().unwrap().contains("granted to"), "{r}");
    assert_eq!(s.mandate(), m);
    // Not JSON: refused, the old one stays.
    std::fs::write(&file, "{").unwrap();
    assert_eq!(reload()["ok"], false);
    assert_eq!(s.mandate(), m);

    // A signer started without a file can't reload.
    let t = signer(Mandate::c2_default(), SessionKey::generate());
    let r = t.s.handle(r#"{"op":"reload"}"#);
    assert_eq!(r["ok"], false);
    assert!(
        t.entries()
            .iter()
            .any(|e| e.op == "reload" && e.verdict == "error")
    );
}

/// A tip from the session key to a listed tip account (Helius's sender
/// needs one) is signed up to the mandate's cap and counts toward the day's
/// limit; anything else to a foreign account is refused.
#[test]
fn a_capped_tip_to_a_listed_account_is_allowed() {
    let t = signer(direct(), SessionKey::generate());
    let a = swap_accounts(t.me);
    let helius: Address = "4ACfpUFoaSD9bfPdeu6DBt89gB6ENTeHBXCAi87NhDEE"
        .parse()
        .unwrap();
    let v = t.sign(&[buy_exact(&a, SOL / 10), transfer(&t.me, &helius, 1_000_000)]);
    signed(&v);
    let o = t.entries().last().unwrap().outflow.clone().unwrap();
    assert_eq!(o.lamports, 1_000_000, "the tip counts as SOL out");
    // Over the cap.
    refused(
        &t.sign(&[transfer(&t.me, &helius, 1_000_001)]),
        "over the mandate's",
    );
    // To an account that isn't a listed tip account.
    let stranger = Address::new_from_array([42; 32]);
    refused(
        &t.sign(&[transfer(&t.me, &stranger, 1_000)]),
        "not the wallet's own account",
    );
}

// Review 2026-12-07: F4 (exits near the limit), F14 (Jupiter platform fees),
// F16 (tips per transaction), F17 (PumpSwap sells of listed tokens), F18
// (priority fees).

const HELIUS: [&str; 2] = [
    "4ACfpUFoaSD9bfPdeu6DBt89gB6ENTeHBXCAi87NhDEE",
    "D2L6yPZ2FmmmTKPgzaMKdhu6EWZcTpLy1Vhx8uvZe7NZ",
];

fn helius(i: usize) -> Address {
    HELIUS[i].parse().unwrap()
}

fn cu_limit(units: u32) -> Instruction {
    let mut data = vec![2];
    data.extend(units.to_le_bytes());
    Instruction {
        program_id: COMPUTE_BUDGET,
        accounts: vec![],
        data,
    }
}

fn cu_price(micro_lamports: u64) -> Instruction {
    let mut data = vec![3];
    data.extend(micro_lamports.to_le_bytes());
    Instruction {
        program_id: COMPUTE_BUDGET,
        accounts: vec![],
        data,
    }
}

fn close(account: &Address, owner: &Address) -> Instruction {
    Instruction {
        program_id: TOKEN,
        accounts: vec![
            AccountMeta::new(*account, false),
            AccountMeta::new(*owner, false),
            AccountMeta::new_readonly(*owner, true),
        ],
        data: vec![9],
    }
}

fn open(owner: &Address, mint: &Address) -> Instruction {
    mb_venue_check::pumpswap::ix::create_ata_idempotent(owner, owner, mint, &TOKEN)
}

/// An exit as the live executor builds it: compute limit and price, the
/// wrapped-SOL account opened, the sale, the account closed (the proceeds
/// arrive as SOL), the tip.
fn exit_ixs(me: &Address, base_in: u64, units: u32, price: u64, tip: u64) -> Vec<Instruction> {
    let a = swap_accounts(*me);
    let wsol = ata(me, &TOKEN, &WSOL_MINT);
    vec![
        cu_limit(units),
        cu_price(price),
        open(me, &WSOL_MINT),
        sell(&a, base_in),
        close(&wsol, me),
        transfer(me, &helius(0), tip),
    ]
}

fn last_lamports(t: &T) -> u64 {
    t.entries()
        .last()
        .unwrap()
        .outflow
        .as_ref()
        .unwrap()
        .lamports
}

/// F4: once buys have spent the day's SOL, an exit is still signed. Its
/// wrapped-SOL account is opened and closed in the same transaction, so it
/// costs no rent; its tip and priority fee are counted (they come out of
/// what later buys may spend) but don't block it.
#[test]
fn an_exit_is_signed_when_the_day_is_spent() {
    let t = signer(direct(), SessionKey::generate());
    let me = t.me;
    let wsol = ata(&me, &TOKEN, &WSOL_MINT);
    signed(&t.sign(&[transfer(&me, &wsol, SOL / 2)]));
    let v = t.sign(&exit_ixs(&me, 1_000_000, 161_000, 200_000, 1_000_000));
    signed(&v);
    assert_eq!(
        last_lamports(&t),
        1_000_000 + 32_200,
        "the tip and the priority fee count; the reopened wSOL account doesn't"
    );
    // Buys stay refused.
    refused(&t.sign(&[transfer(&me, &wsol, 1)]), "over the daily limit");
    // A sale that also takes SOL out of the wallet is not an exit.
    let a = swap_accounts(me);
    refused(
        &t.sign(&[sell(&a, 1), transfer(&me, &wsol, 1)]),
        "over the daily limit",
    );
    // Nor is one that buys as well.
    refused(
        &t.sign(&[
            sell(&a, 1),
            buy_exact(&a, 1),
            transfer(&me, &helius(0), 1_000),
        ]),
        "over the daily limit",
    );
}

/// F4: exits past the day's SOL limit are bounded: their tips and fees may
/// use the exit reserve, and no more.
#[test]
fn exits_past_the_limit_stop_at_the_reserve() {
    let m = direct();
    let reserve = policy::exit_reserve(&m);
    assert_eq!(reserve, 20 * (1_000_000 + 2_000_000));
    let t = signer(m, SessionKey::generate());
    let me = t.me;
    let wsol = ata(&me, &TOKEN, &WSOL_MINT);
    signed(&t.sign(&[transfer(&me, &wsol, SOL / 2)]));
    let v = t.s.handle(r#"{"op":"mandate"}"#);
    assert_eq!(v["left"]["lamports"], 0);
    assert_eq!(v["left"]["exit_lamports"], reserve);
    // Each exit at both caps: a 1,000,000 tip and a 2,000,000 fee.
    let mut n = 0;
    loop {
        let v = t.sign(&exit_ixs(&me, 1, 200_000, 10_000_000, 1_000_000));
        if v["ok"] == true {
            assert_eq!(last_lamports(&t), 3_000_000);
            n += 1;
            assert!(n <= 20, "the reserve doesn't bound exits");
            continue;
        }
        refused(&v, "exit reserve");
        break;
    }
    assert_eq!(n, 20);
    // A cheaper exit doesn't fit either.
    refused(&t.sign(&exit_ixs(&me, 1, 161_000, 0, 1)), "exit reserve");
    // Without costs an exit spends nothing and is signed.
    signed(&t.sign(&[sell(&swap_accounts(me), 1)]));
}

/// The owner sets the exit reserve (the brain's `signer.exit_reserve_sol`
/// writes it into the mandate): two exits at both caps fit in 6,000,000.
#[test]
fn the_exit_reserve_is_the_owners_setting() {
    let mut m = direct();
    m.exit_reserve_lamports = 6_000_000;
    let t = signer(m, SessionKey::generate());
    let me = t.me;
    let wsol = ata(&me, &TOKEN, &WSOL_MINT);
    signed(&t.sign(&[transfer(&me, &wsol, SOL / 2)]));
    let v = t.s.handle(r#"{"op":"mandate"}"#);
    assert_eq!(v["left"]["exit_lamports"], 6_000_000);
    signed(&t.sign(&exit_ixs(&me, 1, 200_000, 10_000_000, 1_000_000)));
    signed(&t.sign(&exit_ixs(&me, 1, 200_000, 10_000_000, 1_000_000)));
    refused(
        &t.sign(&exit_ixs(&me, 1, 200_000, 10_000_000, 1_000_000)),
        "exit reserve",
    );
}

/// F4: a token account's rent counts only when the wallet pays for it and
/// doesn't close it back into itself later in the same transaction.
#[test]
fn rent_counts_only_for_accounts_left_open() {
    let t = signer(direct(), SessionKey::generate());
    let me = t.me;
    let a = swap_accounts(me);
    let wsol = ata(&me, &TOKEN, &WSOL_MINT);
    // A buy as the live executor builds it: wSOL opened, wrapped, spent and
    // closed; the asset's account opened and kept.
    let sync = Instruction {
        program_id: TOKEN,
        accounts: vec![AccountMeta::new(wsol, false)],
        data: vec![17],
    };
    signed(&t.sign(&[
        open(&me, &WSOL_MINT),
        transfer(&me, &wsol, SOL / 10),
        sync,
        open(&me, &a.base_mint),
        buy_exact(&a, SOL / 10),
        close(&wsol, &me),
    ]));
    assert_eq!(
        last_lamports(&t),
        SOL / 10 + policy::ATA_RENT_ALLOWANCE,
        "rent for the asset's account only"
    );
    // Closed before it is opened: the rent is spent.
    signed(&t.sign(&[close(&wsol, &me), open(&me, &WSOL_MINT)]));
    assert_eq!(last_lamports(&t), policy::ATA_RENT_ALLOWANCE);
    // An "associated" account that isn't the wallet's for that mint.
    let mut bad = open(&me, &WSOL_MINT);
    bad.accounts[1].pubkey = Address::new_from_array([98; 32]);
    refused(&t.sign(&[bad]), "not the wallet's for that mint");
}

fn jupiter_fee(disc: [u8; 8], accounts: Vec<Address>, fee_bps: u8) -> Instruction {
    let mut ix = jupiter(disc, accounts, 1_000);
    *ix.data.last_mut().unwrap() = fee_bps;
    ix
}

/// F14: a Jupiter route with a platform fee, or naming a platform fee
/// account, is refused: up to 2.55% of the output would go to that account.
#[test]
fn jupiter_platform_fees_are_refused() {
    let t = signer(direct(), SessionKey::generate());
    let me = t.me;
    let x = Address::new_from_array([60; 32]);
    let meme = Address::new_from_array([61; 32]);
    let thief = Address::new_from_array([66; 32]);
    let wsol = ata(&me, &TOKEN, &WSOL_MINT);
    let usdc = ata(&me, &TOKEN, &USDC_MINT);
    let meme_acc = ata(&me, &TOKEN, &meme);
    let route = |fee_account| {
        vec![
            TOKEN,
            me,
            usdc,
            wsol,
            JUPITER,
            WSOL_MINT,
            fee_account,
            x,
            JUPITER,
        ]
    };
    let shared = |fee_account| {
        vec![
            TOKEN,
            x,
            me,
            wsol,
            x,
            x,
            meme_acc,
            WSOL_MINT,
            meme,
            fee_account,
            x,
            x,
            JUPITER,
        ]
    };
    // Without a fee both are signed.
    signed(&t.sign(&[jupiter_fee(JUPITER_ROUTE, route(JUPITER), 0)]));
    signed(&t.sign(&[jupiter_fee(
        JUPITER_SHARED_ACCOUNTS_ROUTE,
        shared(JUPITER),
        0,
    )]));
    // A fee in bps, with or without an account.
    for fee_account in [JUPITER, thief] {
        refused(
            &t.sign(&[jupiter_fee(JUPITER_ROUTE, route(fee_account), 255)]),
            "platform fee",
        );
        refused(
            &t.sign(&[jupiter_fee(
                JUPITER_SHARED_ACCOUNTS_ROUTE,
                shared(fee_account),
                1,
            )]),
            "platform fee",
        );
    }
    // A fee account with no fee in bps.
    refused(
        &t.sign(&[jupiter_fee(JUPITER_ROUTE, route(thief), 0)]),
        "platform fee account",
    );
    refused(
        &t.sign(&[jupiter_fee(JUPITER_SHARED_ACCOUNTS_ROUTE, shared(thief), 0)]),
        "platform fee account",
    );
}

/// F16: the tip cap is per transaction: several tips, each under it, are
/// refused together when their sum is over it.
#[test]
fn tips_are_capped_per_transaction() {
    let t = signer(direct(), SessionKey::generate());
    let me = t.me;
    signed(&t.sign(&[
        transfer(&me, &helius(0), 500_000),
        transfer(&me, &helius(1), 500_000),
    ]));
    assert_eq!(last_lamports(&t), 1_000_000);
    refused(
        &t.sign(&[
            transfer(&me, &helius(0), 600_000),
            transfer(&me, &helius(1), 600_000),
        ]),
        "over the mandate's",
    );
    let many: Vec<_> = (0..20)
        .map(|i| transfer(&me, &helius(i % 2), 1_000_000))
        .collect();
    refused(&t.sign(&many), "over the mandate's");

    // Swig mode: tips at top level, beside the wrap.
    let key = SessionKey::generate();
    let me = key.pubkey();
    let (m, s) = swig_mandate(me);
    let t = signer(m, key);
    let a = swap_accounts(s.wallet);
    let mut ixs = ix::wrap(&s, 1, &me, vec![buy_exact(&a, SOL / 100)]);
    ixs.push(transfer(&me, &helius(0), 700_000));
    signed(&t.sign(&ixs));
    ixs.push(transfer(&me, &helius(1), 700_000));
    refused(&t.sign(&ixs), "over the mandate's");
}

/// F17: a PumpSwap sell counts its base input against the base mint's limit
/// when that mint is a listed asset: a token the owner lets the brain sell,
/// or a pool whose base is USDC.
#[test]
fn pumpswap_sells_of_listed_tokens_count() {
    let mut m = direct();
    let a = swap_accounts(Address::default());
    m.quote_assets.push(mb_swig::mandate::QuoteAsset {
        symbol: "MEME".into(),
        mint: a.base_mint,
        decimals: 6,
        per_window: 1_000,
    });
    let t = signer(m, SessionKey::generate());
    let me = t.me;
    let a = swap_accounts(me);
    signed(&t.sign(&[sell(&a, 600)]));
    let o = t.entries().last().unwrap().outflow.clone().unwrap();
    assert_eq!(o.quote[&a.base_mint.to_string()], 600);
    refused(&t.sign(&[sell(&a, 600)]), "over the daily limit");
    signed(&t.sign(&[sell(&a, 400)]));

    // A pool with USDC as its base, wSOL as its quote: selling USDC counts
    // against USDC's 75 a day.
    let mut u = swap_accounts(me);
    u.base_mint = USDC_MINT;
    u.user_base_token_account = ata(&me, &TOKEN, &USDC_MINT);
    refused(&t.sign(&[sell(&u, 80_000_000)]), "over the daily limit");
    signed(&t.sign(&[sell(&u, 70_000_000)]));
    let o = t.entries().last().unwrap().outflow.clone().unwrap();
    assert_eq!(o.quote[&USDC_MINT.to_string()], 70_000_000);
    // An unlisted base still counts nothing (Swig refuses it on chain
    // unless the owner lists it).
    let mut other = swap_accounts(me);
    other.base_mint = Address::new_from_array([70; 32]);
    other.user_base_token_account = ata(&me, &TOKEN, &other.base_mint);
    signed(&t.sign(&[sell(&other, u64::MAX)]));
}

/// F18: the priority fee (price × limit, rounded up; the largest limit when
/// none is set) is capped by the mandate and counts as SOL out; only one
/// limit and one price, nothing else from Compute Budget, and only at top
/// level.
#[test]
fn priority_fees_are_capped_and_counted() {
    let t = signer(direct(), SessionKey::generate());
    let me = t.me;
    let a = swap_accounts(me);
    let buy = || buy_exact(&a, SOL / 100);
    // 1.4 SOL in fees: refused.
    refused(
        &t.sign(&[cu_limit(1_400_000), cu_price(1_000_000_000), buy()]),
        "priority fee of 1400000000 lamports, over the mandate's 2000000",
    );
    // The live executor's PumpSwap limit at the core's default bid.
    signed(&t.sign(&[cu_limit(161_000), cu_price(200_000), buy()]));
    assert_eq!(last_lamports(&t), 32_200);
    // Rounded up.
    signed(&t.sign(&[cu_limit(1_000_001), cu_price(1), buy()]));
    assert_eq!(last_lamports(&t), 2);
    // A price without a limit is charged at 1.4M units.
    signed(&t.sign(&[cu_price(1_000_000), buy()]));
    assert_eq!(last_lamports(&t), 1_400_000);
    refused(&t.sign(&[cu_price(1_500_000), buy()]), "priority fee");
    // At the cap exactly: signed.
    signed(&t.sign(&[cu_limit(200_000), cu_price(10_000_000), buy()]));
    assert_eq!(last_lamports(&t), 2_000_000);
    // A limit alone costs nothing.
    signed(&t.sign(&[cu_limit(1_400_000), buy()]));
    assert_eq!(last_lamports(&t), 0);
    // Twice, or another kind.
    refused(
        &t.sign(&[cu_limit(1), cu_limit(2), buy()]),
        "SetComputeUnitLimit twice",
    );
    refused(
        &t.sign(&[cu_price(1), cu_price(2), buy()]),
        "SetComputeUnitPrice twice",
    );
    for data in [
        vec![1, 0, 0, 1, 0],                // RequestHeapFrame
        vec![4, 0, 0, 1, 0],                // SetLoadedAccountsDataSizeLimit
        vec![0, 0, 0, 0, 0, 0, 0, 0, 0],    // RequestUnits (deprecated)
        vec![2, 0, 0],                      // a short limit
        vec![3, 1, 0, 0, 0, 0, 0, 0, 0, 0], // a long price
    ] {
        let ix = Instruction {
            program_id: COMPUTE_BUDGET,
            accounts: vec![],
            data,
        };
        refused(&t.sign(&[ix, buy()]), "compute budget: only");
    }
    // The fee counts against the day's SOL: with 39,999 lamports left a
    // 40,000-lamport fee is refused.
    let tx = unsigned(&[cu_limit(200_000), cu_price(200_000), buy()], &me);
    let mut quote = std::collections::BTreeMap::new();
    quote.insert(WSOL_MINT.to_string(), SOL);
    let left = |lamports| Outflow {
        lamports,
        quote: quote.clone(),
        ..Outflow::default()
    };
    let e = policy::check(&direct(), &me, &tx, &left(39_999)).unwrap_err();
    assert!(e.0.contains("over the daily limit"), "{e}");
    let ok = policy::check(&direct(), &me, &tx, &left(40_000)).unwrap();
    assert_eq!(ok.outflow.lamports, 40_000);
    // The mandate's own cap.
    let mut m = direct();
    m.max_priority_lamports = 0;
    let t0 = signer(m, SessionKey::generate());
    let a0 = swap_accounts(t0.me);
    refused(
        &t0.sign(&[cu_price(1), buy_exact(&a0, 1)]),
        "over the mandate's 0",
    );
    signed(&t0.sign(&[cu_limit(1_400_000), cu_price(0), buy_exact(&a0, 1)]));

    // Swig mode: at top level as before; inside the wrap, refused.
    let key = SessionKey::generate();
    let me = key.pubkey();
    let (m, s) = swig_mandate(me);
    let t = signer(m, key);
    let a = swap_accounts(s.wallet);
    let mut ixs = vec![cu_limit(161_000), cu_price(200_000)];
    ixs.extend(ix::wrap(&s, 1, &me, vec![buy_exact(&a, SOL / 100)]));
    signed(&t.sign(&ixs));
    assert_eq!(last_lamports(&t), 32_200);
    refused(&t.sign(&[cu_price(3_000_000_000)]), "priority fee");
    refused(
        &t.sign(&ix::wrap(
            &s,
            1,
            &me,
            vec![cu_price(1), buy_exact(&a, SOL / 100)],
        )),
        "only at top level",
    );
}

/// The devnet run's round trip (`mb_service::devnet`), as built there: the
/// wallet's wSOL account opened, 0.005 SOL wrapped, synced and closed back,
/// through the role, with a compute limit and price. The signer signs it.
#[test]
fn the_devnet_round_trip_is_within_the_mandate() {
    let key = SessionKey::generate();
    let me = key.pubkey();
    let (m, s) = swig_mandate(me);
    let t = signer(m, key);
    let wsol = ata(&s.wallet, &TOKEN, &WSOL_MINT);
    let sync = Instruction {
        program_id: TOKEN,
        accounts: vec![AccountMeta::new(wsol, false)],
        data: vec![17],
    };
    let mut ixs = vec![cu_limit(120_000), cu_price(10_000)];
    ixs.extend(ix::wrap(
        &s,
        1,
        &me,
        vec![
            open(&s.wallet, &WSOL_MINT),
            transfer(&s.wallet, &wsol, 5_000_000),
            sync,
            close(&wsol, &s.wallet),
        ],
    ));
    signed(&t.sign(&ixs));
}
