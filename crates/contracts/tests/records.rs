//! The engine's journal records: the current format is pinned, and records
//! written before contract 5 still read, as single-leg routes.

use mb_contracts::exec::*;
use mb_contracts::legacy::exec_v4::{self, UNKNOWN_ASSET};
use mb_types::{InstrumentId, Pubkey};

fn mint() -> Pubkey {
    "As3rxG4S3zAfWiKfxdJmZNP2YERkif94yio9MZ7Jpump"
        .parse()
        .unwrap()
}

fn wsol() -> Pubkey {
    "So11111111111111111111111111111111111111112"
        .parse()
        .unwrap()
}

fn intent() -> Intent {
    Intent {
        id: 9,
        policy: "momentum".into(),
        policy_hash: [3; 32],
        instrument: InstrumentId(7),
        asset: mint(),
        route: Route {
            purpose: Purpose::Enter,
            legs: vec![Leg {
                venue: Venue::PumpSwap,
                pool: Some(InstrumentId(7)),
                quote: None,
                mint_in: wsol(),
                mint_out: mint(),
                amount_in: 500_000_000,
                expected_out: 1_234_567,
                expected_fees: 1_500_000,
            }],
        },
        side: Side::Buy,
        position: 4,
        amount_in: 500_000_000,
        expected_out: 1_234_567,
        expected_price: 0.000405,
        reason: "entry".into(),
        slot: 476_816_332,
        stages: Stages::default(),
        inputs: vec![("vault_net_flow_1m".into(), 1.5)],
    }
}

fn sample() -> Vec<Record> {
    vec![
        Record::Intent(Box::new(intent())),
        Record::Fill(Box::new(Fill {
            intent: 9,
            ok: true,
            failure: String::new(),
            filled_at: 1_796_000_000_400_000,
            slot: 476_816_333,
            amount_in: 500_000_000,
            amount_out: 1_230_000,
            fees_quote: 1_500_000,
            price: 0.000406,
            expected_price: 0.000405,
            slippage_bps: 2.5,
            latency_us: 400_000,
            sandwiched: false,
            legs: vec![LegFill {
                venue: Venue::PumpSwap,
                pool: Some(InstrumentId(7)),
                amount_in: 500_000_000,
                amount_out: 1_230_000,
                fees: 1_500_000,
                slot: 476_816_333,
            }],
            network: NetworkCost {
                base: 5_000,
                priority: 20_000,
                tip: 10_000,
                rent: 2_039_280,
            },
            sol_usd: 201.5,
        })),
        Record::Outcome(Box::new(Outcome {
            position: 4,
            policy: "momentum".into(),
            instrument: InstrumentId(7),
            asset: mint(),
            exit_instrument: InstrumentId(8),
            opened_at: 1_796_000_000_400_000,
            closed_at: 1_796_000_060_000_000,
            quote_in: 500_000_000,
            quote_out: 540_000_000,
            pnl_quote: 37_900_000,
            pnl_pct: 7.58,
            exit_reason: "take_profit".into(),
            network_quote: 2_100_000,
            currency: Currency::Usdc,
            usdc_in: 100_000_000,
            usdc_out: 109_000_000,
            pnl_usdc: 8_577_000,
            sol_usd_open: 200.0,
            sol_usd_close: 201.5,
        })),
    ]
}

// Record format 5 (contract 5): routes, legs, assets and network costs.
const GOLDEN_RECORDS: &str = "cf4e7cf9-447";

#[test]
fn record_format_is_pinned() {
    let mut bytes = Vec::new();
    for r in sample() {
        let b = r.encode();
        assert_eq!(&b[..2], &[RECORD_MARKER, RECORD_VERSION]);
        assert_eq!(Record::decode(&b).unwrap(), r);
        bytes.extend_from_slice(&b);
    }
    let hash = format!("{:08x}-{}", crc32fast::hash(&bytes), bytes.len());
    assert_eq!(
        hash, GOLDEN_RECORDS,
        "record format changed: bump RECORD_VERSION and add the old one to legacy"
    );
}

#[test]
fn a_contract_4_journal_reads_as_single_leg_routes() {
    let old = exec_v4::downgrade(&sample()[0]).encode();
    assert_eq!(Record::version_of(&old), 4);
    let Record::Intent(i) = Record::decode(&old).unwrap() else {
        panic!("an intent")
    };
    assert_eq!(i.instrument, InstrumentId(7));
    assert_eq!(i.asset, UNKNOWN_ASSET, "contract 4 didn't record the token");
    assert_eq!(i.route.purpose, Purpose::Enter);
    assert_eq!(i.route.legs.len(), 1);
    let leg = &i.route.legs[0];
    assert_eq!(leg.pool, Some(InstrumentId(7)));
    assert_eq!((leg.amount_in, leg.expected_out), (500_000_000, 1_234_567));
    assert_eq!(i.inputs, intent().inputs);

    let Record::Fill(f) = Record::decode(&exec_v4::downgrade(&sample()[1]).encode()).unwrap()
    else {
        panic!("a fill")
    };
    assert_eq!(f.legs.len(), 1);
    assert_eq!(f.legs[0].amount_out, 1_230_000);
    assert_eq!(f.network, NetworkCost::default());

    let Record::Outcome(o) = Record::decode(&exec_v4::downgrade(&sample()[2]).encode()).unwrap()
    else {
        panic!("an outcome")
    };
    assert_eq!(
        o.exit_instrument, o.instrument,
        "one pool before contract 5"
    );
    assert_eq!(o.pnl_quote, 37_900_000);
}

#[test]
fn an_unknown_record_version_is_refused() {
    let mut b = sample()[0].encode();
    b[1] = RECORD_VERSION + 1;
    assert!(Record::decode(&b).is_err());
}

/// Every kind of record a contract-4 build wrote reads back: a fee
/// calibration among them (contract 5 added its sandwich rate).
#[test]
fn a_contract_4_fee_calibration_reads() {
    let p = PoolParams {
        id: InstrumentId(7),
        fees: FeeBps {
            lp: 20,
            protocol: 5,
            creator: 95,
        },
        fees_source: "swap_event".into(),
        base_supply: 1_000_000,
        at: 1_796_000_000_000_000,
        sandwich_rate_bps: 0,
    };
    let old = exec_v4::downgrade(&Record::PoolParams(p.clone())).encode();
    assert_eq!(Record::version_of(&old), 4);
    assert_eq!(Record::decode(&old).unwrap(), Record::PoolParams(p));
}

/// The journal's JSON copy in Postgres (what the tournament replays read)
/// of a calibration from before contract 5 still parses.
#[test]
fn a_contract_4_fee_calibration_parses_from_its_json() {
    let j = serde_json::json!({
        "id": 7, "fees": {"lp": 20, "protocol": 5, "creator": 95},
        "fees_source": "swap_event", "base_supply": 0, "at": 1_796_000_000_000_000i64
    });
    let p: PoolParams = serde_json::from_value(j).unwrap();
    assert_eq!((p.fees.creator, p.sandwich_rate_bps), (95, 0));
}

/// The reconciliation record (Phase 6) is appended to the format: it round
/// trips, and its variant index follows `LiveFill`'s, so every earlier
/// record (pinned above) reads unchanged.
#[test]
fn a_live_balance_round_trips_after_the_pinned_records() {
    let r = Record::LiveBalance(LiveBalance {
        asset: mint(),
        expected: 1_234_567,
        found: 0,
        at: 1_796_000_000_000_000,
    });
    let b = r.encode();
    assert_eq!(&b[..2], &[RECORD_MARKER, RECORD_VERSION]);
    assert_eq!(Record::decode(&b).unwrap(), r);
    assert_eq!(r.kind(), "live_balance");
    // Variant 15 (LiveFill is 14).
    assert_eq!(b[2], 15);
}
