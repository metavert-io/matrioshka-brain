//! Shadow mode against the fake node: a paper buy becomes a simulation
//! with the program's own amounts; a failing simulation keeps its reason;
//! a sell runs as a real holder; routes, pools and payers that can't be
//! simulated are skipped without spending; every call is metered and
//! nothing is ever sent.

use std::sync::{Arc, Mutex};

use mb_chain::programs::{NATIVE_MINT, TOKEN_PROGRAM_ID};
use mb_chain::pumpswap::ix;
use mb_chain::shadow::{HOLDER_MIN_LAMPORTS, Outcome, PoolRef, Shadow};
use mb_chain::{Address, ChainRpc, pubkey, tx_from_base64};
use mb_contracts::exec::{FeeBps, Intent, Leg, Purpose, Route, Side, Stages, Venue};
use mb_fakes::FakeSolana;
use mb_fakes::fixtures as fx;
use mb_types::InstrumentId;

const SYSTEM: &str = "11111111111111111111111111111111";
const ID: InstrumentId = InstrumentId(7);

fn a(s: &str) -> Address {
    s.parse().unwrap()
}

fn fees() -> FeeBps {
    FeeBps {
        lp: 20,
        protocol: 5,
        creator: 0,
    }
}

fn pool_ref() -> PoolRef {
    PoolRef {
        address: a(fx::POOL),
        fees: fees(),
    }
}

/// The fixture pool, its global config and mints on the fake node, and a
/// payer holding `payer_lamports`.
fn chain(payer_lamports: u64) -> (FakeSolana, Address) {
    let node = FakeSolana::start();
    node.set_account(fx::POOL, fx::PUMPSWAP_PROGRAM, fx::pool_account());
    node.set_account(
        &ix::global_config().to_string(),
        fx::PUMPSWAP_PROGRAM,
        fx::pumpswap_global_config(),
    );
    node.set_account(fx::BASE_MINT, fx::TOKEN_PROGRAM, fx::mint_account());
    node.set_account(fx::QUOTE_MINT, fx::TOKEN_PROGRAM, fx::mint_account());
    let payer = a(&fx::address("shadow/payer"));
    node.set_account_lamports(&payer.to_string(), SYSTEM, vec![], payer_lamports);
    (node, payer)
}

fn intent(side: Side, amount_in: u64, expected_out: u64) -> Intent {
    let (base, quote) = (a(fx::BASE_MINT), NATIVE_MINT);
    let (mint_in, mint_out) = match side {
        Side::Buy => (quote, base),
        Side::Sell => (base, quote),
    };
    Intent {
        id: 41,
        policy: "p".into(),
        policy_hash: [0; 32],
        instrument: ID,
        asset: pubkey(&base),
        route: Route {
            purpose: Purpose::Enter,
            legs: vec![Leg {
                venue: Venue::PumpSwap,
                pool: Some(ID),
                quote: None,
                mint_in: pubkey(&mint_in),
                mint_out: pubkey(&mint_out),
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
        slot: 1,
        stages: Stages::default(),
        inputs: vec![],
    }
}

fn metered(node: &FakeSolana) -> (ChainRpc, Arc<Mutex<Vec<String>>>) {
    let seen: Arc<Mutex<Vec<String>>> = Default::default();
    let s = seen.clone();
    let rpc = ChainRpc::new(&node.url, None)
        .with_meter(Arc::new(move |m: &str| s.lock().unwrap().push(m.into())));
    (rpc, seen)
}

#[tokio::test]
async fn a_paper_buy_becomes_a_simulation_with_the_programs_amounts() {
    let (node, payer) = chain(10_000_000_000);
    let ata = ix::ata(&payer, &TOKEN_PROGRAM_ID, &a(fx::BASE_MINT));
    // The program: 20_000_000 lamports in (19_950_000 with the LP fee, plus
    // 10_000 protocol fee), 4_900_000 tokens out.
    node.set_simulation(fx::simulation_ok(
        &fx::swap_event(true, 4_900_000, 19_990_000, 40_000, 10_000, 0),
        107_508,
        &[Some(fx::token_account_of(
            fx::BASE_MINT,
            &payer.to_string(),
            4_900_000,
        ))],
    ));
    let (rpc, seen) = metered(&node);
    let mut s = Shadow::new(rpc, payer);
    let r = s
        .run(&intent(Side::Buy, 20_000_000, 5_000_000), pool_ref(), 300)
        .await;
    assert_eq!(r.outcome, Outcome::Ok, "{r:?}");
    assert_eq!(r.simulated_as, "payer");
    assert_eq!(r.owner, Some(payer));
    assert_eq!(
        (r.amount_in, r.amount_out, r.fees_quote),
        (Some(20_000_000), Some(4_900_000), Some(50_000))
    );
    assert_eq!(r.balance_change, Some(4_900_000));
    assert_eq!(r.compute_units, Some(107_508));
    assert_eq!(r.slot, Some(node.slot()));
    // Pool + global config, the mints, the payer's balances, the simulation.
    assert_eq!(r.calls, 4);
    assert_eq!(
        *seen.lock().unwrap(),
        [
            "getMultipleAccounts",
            "getMultipleAccounts",
            "getMultipleAccounts",
            "simulateTransaction"
        ]
    );

    // What was asked: unsigned, not verified, a fresh blockhash, the
    // payer's token account after it.
    let call = &node.calls("simulateTransaction")[0];
    assert_eq!(call[1]["sigVerify"], false);
    assert_eq!(call[1]["replaceRecentBlockhash"], true);
    assert_eq!(call[1]["innerInstructions"], true);
    assert_eq!(call[1]["accounts"]["addresses"][0], ata.to_string());
    let tx = tx_from_base64(call[0].as_str().unwrap()).unwrap();
    assert!(tx.signatures.iter().all(|s| *s == Default::default()));
    assert_eq!(tx.message.static_account_keys()[0], payer);
    assert!(node.sent().is_empty(), "shadow mode never sends");

    // The pool is cached: the next one costs two calls.
    let r = s
        .run(&intent(Side::Buy, 20_000_000, 5_000_000), pool_ref(), 300)
        .await;
    assert_eq!((r.outcome, r.calls), (Outcome::Ok, 2));
}

#[tokio::test]
async fn a_failing_simulation_is_recorded_with_its_reason() {
    let (node, payer) = chain(10_000_000_000);
    node.set_simulation(fx::simulation_failed(
        5,
        "BuySlippageBelowMinBaseAmountOut",
        6040,
        61_000,
        1,
    ));
    let (rpc, _) = metered(&node);
    let mut s = Shadow::new(rpc, payer);
    let r = s
        .run(
            &intent(Side::Buy, 20_000_000, 9_000_000_000),
            pool_ref(),
            300,
        )
        .await;
    assert_eq!(r.outcome, Outcome::Failed);
    assert_eq!(r.reason, "BuySlippageBelowMinBaseAmountOut");
    assert!(r.detail.contains("6040"), "{}", r.detail);
    assert_eq!((r.amount_out, r.compute_units), (None, Some(61_000)));
}

#[tokio::test]
async fn a_sell_runs_as_a_real_holder_or_is_skipped() {
    let (node, payer) = chain(10_000_000_000);
    let mint = a(fx::BASE_MINT);
    // A holder whose account is its associated token account, with SOL;
    // one without SOL; the pool's vault (never used).
    let holder = a(&fx::address("shadow/holder"));
    let broke = a(&fx::address("shadow/broke"));
    let h_ata = ix::ata(&holder, &TOKEN_PROGRAM_ID, &mint);
    let b_ata = ix::ata(&broke, &TOKEN_PROGRAM_ID, &mint);
    for (o, acct, amt, lamports) in [
        (broke, b_ata, 90_000_000, 0),
        (holder, h_ata, 50_000_000, HOLDER_MIN_LAMPORTS),
    ] {
        node.set_account(
            &acct.to_string(),
            fx::TOKEN_PROGRAM,
            fx::token_account_of(fx::BASE_MINT, &o.to_string(), amt),
        );
        node.set_account_lamports(&o.to_string(), SYSTEM, vec![], lamports);
    }
    node.set_largest_accounts(
        fx::BASE_MINT,
        vec![
            (fx::BASE_VAULT.into(), 900_000_000_000),
            (b_ata.to_string(), 90_000_000),
            (h_ata.to_string(), 50_000_000),
        ],
    );
    node.set_simulation(fx::simulation_ok(
        &fx::swap_event(false, 30_000_000, 1_000_000, 2_000, 500, 0),
        90_301,
        &[Some(fx::token_account_of(
            fx::BASE_MINT,
            &holder.to_string(),
            20_000_000,
        ))],
    ));
    let (rpc, seen) = metered(&node);
    let mut s = Shadow::new(rpc, payer);
    let r = s
        .run(&intent(Side::Sell, 30_000_000, 990_000), pool_ref(), 300)
        .await;
    assert_eq!(r.outcome, Outcome::Ok, "{r:?}");
    assert_eq!((r.simulated_as.as_str(), r.owner), ("holder", Some(holder)));
    // Base sold, quote received net of the protocol and creator fees.
    assert_eq!(
        (r.amount_in, r.amount_out, r.fees_quote),
        (Some(30_000_000), Some(999_500), Some(2_500))
    );
    assert_eq!(r.balance_change, Some(-30_000_000));
    assert!(
        seen.lock()
            .unwrap()
            .contains(&"getTokenLargestAccounts".to_string())
    );
    // The payer pays; the holder signs for its own tokens.
    let call = &node.calls("simulateTransaction")[0];
    let tx = tx_from_base64(call[0].as_str().unwrap()).unwrap();
    let keys = tx.message.static_account_keys();
    assert_eq!((keys[0], keys[1]), (payer, holder));
    assert_eq!(call[1]["accounts"]["addresses"][0], h_ata.to_string());

    // More than any usable holder has: skipped, nothing simulated.
    let r = s
        .run(&intent(Side::Sell, 60_000_000, 1), pool_ref(), 300)
        .await;
    assert_eq!(
        (r.outcome, r.reason.as_str()),
        (Outcome::Skipped, "no_holder")
    );
    assert_eq!(node.calls("simulateTransaction").len(), 1);
}

#[tokio::test]
async fn what_cant_be_simulated_is_skipped_without_spending() {
    let (node, payer) = chain(15_000_000);
    let (rpc, seen) = metered(&node);
    let mut s = Shadow::new(rpc, payer);

    // A hop route (USDC mode): skipped before any call.
    let mut hop = intent(Side::Buy, 20_000_000, 1);
    let mut j = hop.route.legs[0].clone();
    j.venue = Venue::Jupiter;
    j.pool = None;
    hop.route.legs.insert(0, j);
    let r = s.run(&hop, pool_ref(), 300).await;
    assert_eq!(
        (r.outcome, r.reason.as_str(), r.calls),
        (Outcome::Skipped, "hop_route", 0)
    );
    assert!(seen.lock().unwrap().is_empty());

    // A buy bigger than the payer can afford: skipped, not a failure.
    let r = s
        .run(&intent(Side::Buy, 20_000_000, 1), pool_ref(), 300)
        .await;
    assert_eq!(
        (r.outcome, r.reason.as_str()),
        (Outcome::Skipped, "payer_underfunded")
    );
    assert!(node.calls("simulateTransaction").is_empty());

    // An RPC that fails: an error, its message without the URL.
    let dead = ChainRpc::new("http://127.0.0.1:9/?api-key=secret", None);
    let mut s = Shadow::new(dead, payer);
    let r = s.run(&intent(Side::Buy, 1, 1), pool_ref(), 300).await;
    assert_eq!((r.outcome, r.reason.as_str()), (Outcome::Error, "rpc"));
    assert!(!r.detail.contains("secret"), "{}", r.detail);
}
