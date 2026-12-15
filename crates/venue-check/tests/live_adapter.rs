//! The live adapter's transactions (`mb_chain::build`) run in LiteSVM
//! against the real PumpSwap program on the mainnet fixtures:
//! - a buy and a full sell fill exactly what the engine's `amm` math says,
//!   and the fill read back from the transaction (`parse_fill`, the same
//!   code `fill_from_chain` runs on `getTransaction`) says so too;
//! - `min_out` enforces the slippage limit: a pool that moved too far makes
//!   the transaction fail, paying only its fee;
//! - the asset's token account is opened before the buy and closed after
//!   the full sell, its rent paid and refunded;
//! - the compute limit and price are the ones built, and the limit holds.

use std::collections::{BTreeMap, HashMap};

use mb_chain::build::{BuildCtx, Built, ComputeUnits, PumpPool, Tip, build};
use mb_chain::programs::{self, NATIVE_MINT, decode_compute_budget};
use mb_chain::{
    Blockhash, ChainRpc, Direct, FillCtx, LiveFill, LocalKeypair, TxSigner, VersionedTransaction,
    parse_fill, pubkey,
};
use mb_contracts::exec::{Intent, Leg, Purpose, Route, Side, Stages, Venue};
use mb_engine::amm::{self, Swap};
use mb_types::InstrumentId;
use mb_venue_check::harness::Twin;
use mb_venue_check::pumpswap::ix;
use serde_json::{Value, json};
use solana_address::Address;
use solana_instruction::Instruction;
use solana_keypair::Keypair;
use solana_signer::Signer;

const SOL: u64 = 1_000_000_000;
const TIP: u64 = 1_000_000;
const PRICE: u64 = 25_000;

struct Env {
    t: Twin,
    pools: HashMap<InstrumentId, PumpPool>,
    me: Direct,
    key: Keypair,
}

fn env() -> Env {
    let mut t = Twin::load().expect("twin");
    let mut pools = HashMap::new();
    for i in 0..t.file.pools.len() {
        let a = t.pool_address(i);
        let s = t.pool(&a);
        let tp = |m: &Address| t.svm.get_account(m).unwrap().owner;
        let p = PumpPool::from_accounts(
            a,
            &s,
            &t.global,
            tp(&s.base_mint),
            tp(&s.quote_mint),
            t.engine_view(&a).fees,
        )
        .expect("an ordinary pool");
        pools.insert(InstrumentId(i as u32), p);
    }
    // The tip account exists on mainnet.
    t.svm
        .airdrop(&programs::HELIUS_SENDER_TIP_ACCOUNTS[0], SOL)
        .unwrap();
    let key = t.user.insecure_clone();
    Env {
        me: Direct(key.pubkey()),
        t,
        pools,
        key,
    }
}

fn intent(e: &Env, pool: u32, side: Side, amount_in: u64, expected_out: u64) -> Intent {
    let p = &e.pools[&InstrumentId(pool)];
    let (base, quote) = (pubkey(&p.base_mint), pubkey(&p.quote_mint));
    let (mint_in, mint_out) = match side {
        Side::Buy => (quote, base),
        Side::Sell => (base, quote),
    };
    Intent {
        id: 1,
        policy: "live-test".into(),
        policy_hash: [0; 32],
        instrument: InstrumentId(pool),
        asset: base,
        route: Route {
            purpose: if side == Side::Buy {
                Purpose::Enter
            } else {
                Purpose::Exit
            },
            legs: vec![Leg {
                venue: Venue::PumpSwap,
                pool: Some(InstrumentId(pool)),
                quote: None,
                mint_in,
                mint_out,
                amount_in,
                expected_out,
                expected_fees: 0,
            }],
        },
        side,
        position: 1,
        amount_in,
        expected_out,
        expected_price: 0.0,
        reason: "entry".into(),
        slot: 0,
        stages: Stages::default(),
        inputs: vec![],
    }
}

async fn built(e: &mut Env, it: &Intent, close_after_sell: bool) -> Built {
    e.t.svm.expire_blockhash();
    let ctx = BuildCtx {
        authority: &e.me,
        blockhash: Blockhash {
            hash: e.t.svm.latest_blockhash(),
            last_valid_block_height: 1_000,
        },
        priority_micro_lamports: PRICE,
        tip: Some(Tip {
            account: programs::HELIUS_SENDER_TIP_ACCOUNTS[0],
            lamports: TIP,
        }),
        pools: &e.pools,
        jupiter: None,
        entry_slippage_bps: 300,
        exit_slippage_bps: Some(500),
        close_after_sell,
        compute: ComputeUnits::default(),
    };
    build(it, &ctx).await.expect("built")
}

/// What `getTransaction` (JSON encoding) would return for `tx`, from the
/// accounts before and after it ran.
/// A token account: mint, owner, amount.
type Token = (Address, Address, u64);

/// Each account's lamports and token balance, by its index in the message.
struct Snapshot(BTreeMap<usize, (u64, Option<Token>)>);

fn snapshot(t: &Twin, keys: &[Address]) -> Snapshot {
    let mut m = BTreeMap::new();
    for (i, k) in keys.iter().enumerate() {
        let a = t.svm.get_account(k);
        let lamports = a.as_ref().map_or(0, |a| a.lamports);
        let token = a.filter(|a| {
            (a.owner == ix::TOKEN_PROGRAM_ID || a.owner == ix::TOKEN_2022_PROGRAM_ID)
                && (a.data.len() == 165 || (a.data.len() > 165 && a.data[165] == 2))
        });
        let token = token.map(|a| {
            let at = |o: usize| Address::new_from_array(a.data[o..o + 32].try_into().unwrap());
            (
                at(0),
                at(32),
                u64::from_le_bytes(a.data[64..72].try_into().unwrap()),
            )
        });
        m.insert(i, (lamports, token));
    }
    Snapshot(m)
}

fn balances(s: &Snapshot) -> (Value, Value) {
    let lamports: Vec<u64> = s.0.values().map(|x| x.0).collect();
    let tokens: Vec<Value> =
        s.0.iter()
            .filter(|(_, (l, _))| *l > 0)
            .filter_map(|(i, (_, t))| {
                let (mint, owner, amount) = t.as_ref()?;
                Some(
                    json!({ "accountIndex": i, "mint": mint.to_string(), "owner": owner.to_string(),
                         "uiTokenAmount": { "amount": amount.to_string() } }),
                )
            })
            .collect();
    (json!(lamports), json!(tokens))
}

struct Ran {
    json: Value,
    fill: LiveFill,
    compute_units: u64,
    ok: bool,
}

fn run(e: &mut Env, b: &Built, it: &Intent) -> Ran {
    let tx: VersionedTransaction = LocalKeypair(e.key.insecure_clone())
        .sign(b.tx.clone(), "test")
        .unwrap();
    let keys = tx.message.static_account_keys().to_vec();
    let before = snapshot(&e.t, &keys);
    let (meta, err) = match e.t.svm.send_transaction(tx.clone()) {
        Ok(m) => (m, Value::Null),
        Err(f) => (f.meta, json!(format!("{:?}", f.err))),
    };
    let after = snapshot(&e.t, &keys);
    let (pre, pre_tok) = balances(&before);
    let (post, post_tok) = balances(&after);
    let inner: Vec<Value> = meta
        .inner_instructions
        .iter()
        .enumerate()
        .map(|(i, list)| {
            json!({ "index": i, "instructions": list.iter().map(|x| json!({
                "programIdIndex": x.instruction.program_id_index,
                "accounts": x.instruction.accounts,
                "data": bs58::encode(&x.instruction.data).into_string(),
                "stackHeight": x.stack_height,
            })).collect::<Vec<_>>() })
        })
        .collect();
    let json = json!({
        "slot": e.t.svm.get_sysvar::<solana_clock::Clock>().slot,
        "blockTime": 1_796_646_800,
        "transaction": {
            "signatures": tx.signatures.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            "message": { "accountKeys": keys.iter().map(|k| k.to_string()).collect::<Vec<_>>() },
        },
        "meta": {
            "err": err, "fee": meta.fee,
            "preBalances": pre, "postBalances": post,
            "preTokenBalances": pre_tok, "postTokenBalances": post_tok,
            "innerInstructions": inner,
            "loadedAddresses": { "writable": [], "readonly": [] },
            "computeUnitsConsumed": meta.compute_units_consumed,
        },
    });
    let ctx = FillCtx::new(&e.me, programs::HELIUS_SENDER_TIP_ACCOUNTS.to_vec());
    let fill = parse_fill(&json, it, &ctx).expect("parsed");
    Ran {
        ok: err.is_null(),
        json,
        fill,
        compute_units: meta.compute_units_consumed,
    }
}

/// The program's swap events in a transaction.
fn events(json: &Value) -> Vec<mb_venue_check::pumpswap::SwapEvent> {
    json["meta"]["innerInstructions"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["instructions"].as_array().unwrap().iter())
        .filter_map(|i| bs58::decode(i["data"].as_str()?).into_vec().ok())
        .filter_map(|d| mb_venue_check::pumpswap::SwapEvent::decode(&d))
        .collect()
}

fn check_amounts(f: &LiveFill, ours: &Swap) {
    assert!(f.ok, "{f:?}");
    assert_eq!(f.amount_in, ours.amount_in, "amount in");
    assert_eq!(f.amount_out, ours.amount_out, "amount out");
    assert_eq!(f.fees_quote, ours.fees_quote, "pool fees");
    assert_eq!((f.route_in, f.route_out), (f.amount_in, f.amount_out));
    assert_eq!(f.legs.len(), 1);
    assert_eq!(f.legs[0].amount_in, ours.amount_in);
    assert_eq!(f.legs[0].amount_out, ours.amount_out);
    assert_eq!(f.legs[0].fees, ours.fees_quote);
}

fn lamports(t: &Twin, a: &Address) -> u64 {
    t.svm.get_account(a).map_or(0, |a| a.lamports)
}

/// A buy, then a sell of everything, in both pools: exactly the engine's
/// math, the asset account opened and closed, every lamport accounted for.
#[tokio::test]
async fn a_round_trip_fills_what_the_engine_computes() {
    let mut e = env();
    for pool in 0..e.pools.len() as u32 {
        let p = e.pools[&InstrumentId(pool)].clone();
        let addr = p.pool;
        let a = p.swap_accounts(e.me.0);
        let base_ata = a.user_base_token_account;
        assert_eq!(lamports(&e.t, &base_ata), 0, "no asset account yet");

        // Buy.
        let spend = SOL / 10 + 7;
        let v = e.t.engine_view(&addr);
        let ours = amm::buy_exact_quote_in(
            spend,
            v.base_reserve,
            v.quote_vault,
            v.virtual_quote,
            v.fees,
        )
        .unwrap();
        let it = intent(&e, pool, Side::Buy, spend, ours.amount_out);
        let b = built(&mut e, &it, false).await;
        let accumulator = ix::user_volume_accumulator(&e.me.0);
        let accumulator_before = lamports(&e.t, &accumulator);
        let payer_before = lamports(&e.t, &e.me.0);
        let r = run(&mut e, &b, &it);
        assert!(r.ok, "{:#}", r.json["meta"]["err"]);
        check_amounts(&r.fill, &ours);
        // The event's amounts (what a leg inside a route is read from) are
        // the balances'.
        let ev = events(&r.json);
        assert_eq!(ev.len(), 1);
        assert_eq!(
            (ev[0].trader_quote(), ev[0].base_amount),
            (ours.amount_in, ours.amount_out)
        );
        assert_eq!(ev[0].fees(), ours.fees_quote);
        assert_eq!(e.t.token_amount(&base_ata), ours.amount_out);
        // The wrapped-SOL account was closed again.
        assert_eq!(lamports(&e.t, &a.user_quote_token_account), 0);
        let n = &r.fill.network;
        assert_eq!(n.base, 5_000);
        assert_eq!(n.priority, b.priority_fee);
        assert_eq!(n.tip, TIP);
        let ata_rent = lamports(&e.t, &base_ata);
        // The program opens the trader's volume accumulator on a first buy.
        let rent = ata_rent + lamports(&e.t, &accumulator) - accumulator_before;
        assert_eq!(
            n.rent, rent as i64,
            "rent: the asset account (and the volume accumulator)"
        );
        assert!(ata_rent > 0);
        // Every lamport: the spend and the network costs, nothing else.
        let spent = payer_before - lamports(&e.t, &e.me.0);
        assert_eq!(spent as i64, ours.amount_in as i64 + n.total());
        assert!(
            r.compute_units <= b.compute_unit_limit as u64,
            "{} CU",
            r.compute_units
        );
        assert_eq!(r.fill.compute_units, Some(r.compute_units));

        // Read over JSON-RPC, the fill is the same.
        let node = mb_fakes::FakeSolana::start();
        let signature = r.json["transaction"]["signatures"][0]
            .as_str()
            .unwrap()
            .to_string();
        node.set_transaction(&signature, r.json.clone());
        let rpc = ChainRpc::new(&node.url, None);
        let ctx = FillCtx::new(&e.me, programs::HELIUS_SENDER_TIP_ACCOUNTS.to_vec());
        let over_rpc = rpc
            .fill_from_chain(&signature.parse().unwrap(), &it, &ctx)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(over_rpc, r.fill);
        assert_eq!(over_rpc.signature, signature);

        // Sell everything and close the account.
        let held = ours.amount_out;
        let v = e.t.engine_view(&addr);
        let ours = amm::sell(held, v.base_reserve, v.quote_vault, v.virtual_quote, v.fees).unwrap();
        let it = intent(&e, pool, Side::Sell, held, ours.amount_out);
        let b = built(&mut e, &it, true).await;
        assert_eq!(
            b.legs[0].min_out,
            mb_chain::build::min_out(ours.amount_out, 500)
        );
        let payer_before = lamports(&e.t, &e.me.0);
        let r = run(&mut e, &b, &it);
        assert!(r.ok, "{:#}", r.json["meta"]["err"]);
        check_amounts(&r.fill, &ours);
        let ev = events(&r.json);
        assert_eq!(
            (ev[0].base_amount, ev[0].trader_quote()),
            (ours.amount_in, ours.amount_out)
        );
        assert_eq!(ev[0].fees(), ours.fees_quote);
        assert_eq!(lamports(&e.t, &base_ata), 0, "closed");
        assert_eq!(
            r.fill.network.rent,
            -(ata_rent as i64),
            "its rent came back"
        );
        let got = lamports(&e.t, &e.me.0) - payer_before;
        assert_eq!(got as i64, ours.amount_out as i64 - r.fill.network.total());
        assert!(r.compute_units <= b.compute_unit_limit as u64);
    }
}

/// `min_out` is the slippage limit: a pool that moved further than it
/// fails the transaction (the fee is paid; no tip, no rent, no trade); one
/// that moved less fills, below the expected output but within the limit.
#[tokio::test]
async fn min_out_enforces_the_slippage_limit() {
    let mut e = env();
    let p = e.pools[&InstrumentId(0)].clone();
    let a = p.swap_accounts(e.me.0);
    let spend = SOL;
    let v = e.t.engine_view(&p.pool);
    let ours = amm::buy_exact_quote_in(
        spend,
        v.base_reserve,
        v.quote_vault,
        v.virtual_quote,
        v.fees,
    )
    .unwrap();
    let it = intent(&e, 0, Side::Buy, spend, ours.amount_out);

    // Someone buys first: the quote vault grows 5%, past the 3% limit.
    let b = built(&mut e, &it, false).await;
    let q = e.t.token_amount(&p.quote_vault);
    e.t.set_token_amount(&p.quote_vault, q + q / 20);
    let before = lamports(&e.t, &e.me.0);
    let r = run(&mut e, &b, &it);
    assert!(!r.ok);
    let f = &r.fill;
    assert!(!f.ok && f.legs.is_empty() && f.amount_out == 0, "{f:?}");
    assert!(!f.failure.is_empty());
    assert_eq!(f.network.tip, 0);
    assert_eq!(f.network.rent, 0);
    assert_eq!(f.network.priority, b.priority_fee);
    assert_eq!(before - lamports(&e.t, &e.me.0), 5_000 + b.priority_fee);
    assert_eq!(e.t.token_amount(&a.user_base_token_account), 0);

    // A 1% move: fills, worse than expected, within the limit.
    e.t.set_token_amount(&p.quote_vault, q + q / 100);
    let b = built(&mut e, &it, false).await;
    let r = run(&mut e, &b, &it);
    assert!(r.ok, "{:#}", r.json["meta"]["err"]);
    assert!(r.fill.amount_out < ours.amount_out);
    assert!(r.fill.amount_out >= b.legs[0].min_out);
}

/// The pool layout `mb-chain` decodes is the one the brain's feed decodes.
#[test]
fn pool_discriminators_agree() {
    assert_eq!(
        mb_venue_check::pumpswap::POOL_DISCRIMINATOR,
        mb_perceive::solana::pumpswap::POOL_DISCRIMINATOR
    );
}

/// The compute budget instructions come first with the values built; the
/// fee charged is the base fee plus the price at the limit.
#[tokio::test]
async fn compute_budget_and_priority_are_set() {
    let mut e = env();
    let p = e.pools[&InstrumentId(1)].clone();
    let v = e.t.engine_view(&p.pool);
    let ours = amm::buy_exact_quote_in(SOL, v.base_reserve, v.quote_vault, v.virtual_quote, v.fees)
        .unwrap();
    let it = intent(&e, 1, Side::Buy, SOL, ours.amount_out);
    let b = built(&mut e, &it, false).await;
    let m = &b.tx.message;
    let keys = m.static_account_keys();
    let ixs: Vec<Instruction> = m
        .instructions()
        .iter()
        .map(|c| Instruction {
            program_id: keys[c.program_id_index as usize],
            accounts: vec![],
            data: c.data.clone(),
        })
        .collect();
    let c = ComputeUnits::default();
    assert_eq!(b.compute_unit_limit, c.base + c.pumpswap + c.accounts);
    assert_eq!(
        decode_compute_budget(&ixs[0]),
        Some((Some(b.compute_unit_limit), None))
    );
    assert_eq!(decode_compute_budget(&ixs[1]), Some((None, Some(PRICE))));
    assert_eq!(
        ixs.iter()
            .filter(|i| decode_compute_budget(i).is_some())
            .count(),
        2
    );
    // The tip is last, to the tip account.
    let last = m.instructions().last().unwrap();
    assert_eq!(
        keys[last.accounts[1] as usize],
        programs::HELIUS_SENDER_TIP_ACCOUNTS[0]
    );
    assert_eq!(last.data[4..12], TIP.to_le_bytes());
    assert_eq!(
        b.priority_fee,
        programs::priority_fee(b.compute_unit_limit, PRICE)
    );
    let r = run(&mut e, &b, &it);
    assert!(r.ok);
    assert_eq!(r.json["meta"]["fee"], 5_000 + b.priority_fee);
    // The wrapped SOL account: created, funded with the spend, closed.
    let wsol = ix::ata(&e.me.0, &ix::TOKEN_PROGRAM_ID, &NATIVE_MINT);
    assert_eq!(lamports(&e.t, &wsol), 0);
}
