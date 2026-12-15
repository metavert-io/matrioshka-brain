//! A USDC-mode entry: a Jupiter hop (USDC → SOL) built from the fake
//! Jupiter's swap-instructions answer, then the PumpSwap buy, in one
//! transaction, with the hop's lookup table read from the fake node.

use std::collections::HashMap;

use mb_chain::build::{BuildCtx, ComputeUnits, PumpPool, Tip, build};
use mb_chain::programs::{self, NATIVE_MINT, TOKEN_PROGRAM_ID};
use mb_chain::pumpswap::ix;
use mb_chain::{Address, Blockhash, ChainRpc, Direct, Hash, JupiterHttp, pubkey};
use mb_contracts::exec::{FeeBps, Intent, Leg, Purpose, Route, Side, Stages, Venue};
use mb_fakes::fixtures as fx;
use mb_fakes::{FakeJupiter, FakeSolana, jupiter as fj};
use mb_types::InstrumentId;
use solana_message::VersionedMessage;

fn k(b: u8) -> Address {
    Address::new_from_array([b; 32])
}

fn pool() -> PumpPool {
    PumpPool {
        pool: k(1),
        base_mint: k(2),
        quote_mint: NATIVE_MINT,
        base_vault: k(3),
        quote_vault: k(4),
        base_token_program: TOKEN_PROGRAM_ID,
        quote_token_program: TOKEN_PROGRAM_ID,
        coin_creator: k(5),
        protocol_fee_recipient: k(6),
        buyback_fee_recipient: k(7),
        fees: FeeBps {
            lp: 20,
            protocol: 5,
            creator: 5,
        },
    }
}

fn intent(usdc_in: u64, spend: u64, out: u64) -> Intent {
    let usdc: mb_types::Pubkey = fx::USDC_MINT.parse().unwrap();
    let wsol = pubkey(&NATIVE_MINT);
    let base = pubkey(&k(2));
    Intent {
        id: 9,
        policy: "p".into(),
        policy_hash: [0; 32],
        instrument: InstrumentId(3),
        asset: base,
        route: Route {
            purpose: Purpose::Enter,
            legs: vec![
                Leg {
                    venue: Venue::Jupiter,
                    pool: None,
                    quote: None,
                    mint_in: usdc,
                    mint_out: wsol,
                    amount_in: usdc_in,
                    expected_out: spend,
                    expected_fees: 0,
                },
                Leg {
                    venue: Venue::PumpSwap,
                    pool: Some(InstrumentId(3)),
                    quote: None,
                    mint_in: wsol,
                    mint_out: base,
                    amount_in: spend,
                    expected_out: out,
                    expected_fees: 0,
                },
            ],
        },
        side: Side::Buy,
        position: 1,
        amount_in: spend,
        expected_out: out,
        expected_price: 0.0,
        reason: "entry".into(),
        slot: 0,
        stages: Stages::default(),
        inputs: vec![],
    }
}

#[tokio::test]
async fn a_hop_leg_and_a_buy_in_one_transaction() {
    let node = FakeSolana::start();
    let jup = FakeJupiter::start(150.0);
    let alt: Vec<Address> = fj::alt_addresses()
        .iter()
        .map(|a| a.parse().unwrap())
        .collect();
    node.set_account(
        &fj::alt(),
        &programs::ADDRESS_LOOKUP_TABLE_PROGRAM_ID.to_string(),
        programs::encode_lookup_table(&alt),
    );
    let rpc = ChainRpc::new(&node.url, None);
    let client = JupiterHttp::new(Some(&jup.url), None, rpc.clone());
    let me = Direct(k(9));
    let pools = HashMap::from([(InstrumentId(3), pool())]);
    let ctx = BuildCtx {
        authority: &me,
        blockhash: Blockhash {
            hash: Hash::new_from_array([4; 32]),
            last_valid_block_height: 500,
        },
        priority_micro_lamports: 50_000,
        tip: Some(Tip {
            account: programs::HELIUS_SENDER_TIP_ACCOUNTS[0],
            lamports: 1_000_000,
        }),
        pools: &pools,
        jupiter: Some(&client),
        entry_slippage_bps: 300,
        exit_slippage_bps: None,
        close_after_sell: false,
        compute: ComputeUnits::default(),
    };
    // 15 USDC for 0.1 SOL, which buys 1e9 base.
    let it = intent(15_000_000, 100_000_000, 1_000_000_000);
    let b = build(&it, &ctx).await.unwrap();

    // Jupiter was asked for the leg's amount, for the owner.
    let q = &jup.calls()[0];
    assert_eq!(q["amount"], "15000000");
    assert_eq!(q["inputMint"], fx::USDC_MINT);
    assert_eq!(q["slippageBps"], "300");
    let sw = &jup.swap_calls()[0];
    assert_eq!(sw["userPublicKey"], k(9).to_string());
    assert_eq!(sw["wrapAndUnwrapSol"], true);

    // The buy spends what the hop is sure to return, at most the leg's
    // amount, and its floor scales with it.
    let hop = &b.legs[0];
    assert!(hop.min_out < 100_000_000 && hop.min_out > 0);
    assert!(hop.quote.is_some());
    let buy = &b.legs[1];
    assert_eq!(buy.amount_in, hop.min_out);
    let expected = 1_000_000_000u128 * hop.min_out as u128 / 100_000_000;
    assert_eq!(buy.expected_out as u128, expected);
    assert_eq!(buy.min_out, mb_chain::build::min_out(buy.expected_out, 300));

    // The limit: base, the hop, and the buy with its account work.
    let c = ComputeUnits::default();
    assert_eq!(
        b.compute_unit_limit,
        c.base + c.jupiter + c.pumpswap + c.accounts
    );
    assert_eq!(
        b.priority_fee,
        programs::priority_fee(b.compute_unit_limit, 50_000)
    );

    // The message: lookups through the hop's table, and the instructions
    // in order.
    let VersionedMessage::V0(m) = &b.tx.message else {
        panic!("a v0 message")
    };
    assert_eq!(m.address_table_lookups.len(), 1);
    assert_eq!(
        m.address_table_lookups[0].account_key,
        fj::alt().parse().unwrap()
    );
    let keys = &m.account_keys;
    let prog = |i: usize| keys[m.instructions[i].program_id_index as usize];
    let jup_program: Address = fj::PROGRAM.parse().unwrap();
    let want = [
        programs::COMPUTE_BUDGET_PROGRAM_ID,
        programs::COMPUTE_BUDGET_PROGRAM_ID,
        jup_program, // setup
        jup_program, // swap
        jup_program, // cleanup
        ix::ATA_PROGRAM_ID,
        programs::SYSTEM_PROGRAM_ID,
        TOKEN_PROGRAM_ID,
        ix::ATA_PROGRAM_ID,
        ix::PROGRAM_ID,
        TOKEN_PROGRAM_ID,
        programs::SYSTEM_PROGRAM_ID, // tip
    ];
    assert_eq!(
        (0..m.instructions.len()).map(prog).collect::<Vec<_>>(),
        want
    );
    assert_eq!(
        m.instructions[3].data,
        fj::swap_data(15_000_000, hop.min_out)
    );
    // The wrap moves exactly the buy's spend.
    let wrap = &m.instructions[6].data;
    assert_eq!(wrap[4..12], buy.amount_in.to_le_bytes());
    assert_eq!(keys[0], k(9), "the payer");

    // No Jupiter client: refused, not guessed.
    let none = BuildCtx {
        jupiter: None,
        ..ctx
    };
    assert_eq!(
        build(&it, &none).await.unwrap_err(),
        mb_chain::BuildError::NoJupiter
    );
}
