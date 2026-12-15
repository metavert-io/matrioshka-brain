//! Pins the wire format. If this test fails after an intended change, bump
//! CONTRACT_VERSION and regenerate the golden bytes (see the panic message).

use mb_contracts::*;
use mb_types::{InstrumentId, Pubkey};

fn sample() -> Vec<ToEngine> {
    let pool: Pubkey = "uGJxymSRLaYrFMk2PKM4x9Q2oCFmYt3cKaQDvtcjwBU"
        .parse()
        .unwrap();
    let mint: Pubkey = "As3rxG4S3zAfWiKfxdJmZNP2YERkif94yio9MZ7Jpump"
        .parse()
        .unwrap();
    let wsol: Pubkey = "So11111111111111111111111111111111111111112"
        .parse()
        .unwrap();
    vec![
        ToEngine::Hello {
            contract: CONTRACT_VERSION,
            brain_started_at: 1_796_000_000_000_000,
        },
        ToEngine::Instrument(InstrumentDef {
            id: InstrumentId(7),
            pool,
            base_mint: mint,
            quote_mint: wsol,
            base_decimals: 6,
            quote_decimals: 9,
            dex: "pumpswap".into(),
            symbol: "JELLY".into(),
        }),
        ToEngine::Event(Event {
            seq: 42,
            event_time: 1_796_267_698_000_000,
            available_at: 1_796_267_698_250_000,
            source: Source::SolanaWs,
            instrument: Some(InstrumentId(7)),
            evidence: Some(EvidenceRef {
                hash: [0xab; 32],
                index: 3,
            }),
            body: Body::PoolReserves(PoolReserves {
                slot: 476_816_332,
                base_raw: 60_698_267_020_138,
                quote_raw: 535_000_000_000,
                price_quote: Some(0.000_009_130),
                virtual_quote: 18_494_286_432,
            }),
        }),
        ToEngine::Event(Event {
            seq: 43,
            event_time: 1_796_267_699_000_000,
            available_at: 1_796_267_699_000_000,
            source: Source::Derived,
            instrument: Some(InstrumentId(7)),
            evidence: None,
            body: Body::Instrument(InstrumentInfo {
                def: InstrumentDef {
                    id: InstrumentId(7),
                    pool,
                    base_mint: mint,
                    quote_mint: wsol,
                    base_decimals: 6,
                    quote_decimals: 9,
                    dex: "pumpswap".into(),
                    symbol: "JELLY".into(),
                },
                created_at: Some(1_796_260_000_000_000),
                tier: "hot".into(),
            }),
        }),
        ToEngine::Event(Event {
            seq: 44,
            event_time: 1_796_267_700_000_000,
            available_at: 1_796_267_700_500_000,
            source: Source::CoinGeckoRest,
            instrument: None,
            evidence: Some(EvidenceRef {
                hash: [0xcd; 32],
                index: 0,
            }),
            body: Body::Holders(Holders {
                mint: Some(mint),
                top: vec![
                    Holder {
                        address: pool,
                        pct: Some(12.5),
                        amount: Some(125_000_000.0),
                        label: Some("pool".into()),
                    },
                    Holder {
                        address: wsol,
                        pct: None,
                        amount: Some(1_000.0),
                        label: None,
                    },
                ],
                supply: Some(1_000_000_000.0),
                supply_evidence: Some(EvidenceRef {
                    hash: [0xef; 32],
                    index: 0,
                }),
            }),
        }),
        ToEngine::Event(Event {
            seq: 45,
            event_time: 1_796_267_700_000_000,
            available_at: 1_796_267_702_000_000,
            source: Source::Derived,
            instrument: None,
            evidence: None,
            body: Body::Regime(Regime {
                sol_ret_1h: Some(-0.012),
                sol_ret_24h: None,
                new_pools_1h: Some(37),
                rising_share_1h: Some(0.4),
                longtail_volume_usd_1h: Some(1_250_000.0),
                pools: 25,
            }),
        }),
        ToEngine::Event(Event {
            seq: 46,
            event_time: 1_796_267_703_000_000,
            available_at: 1_796_267_703_100_000,
            source: Source::Jupiter,
            instrument: None,
            evidence: Some(EvidenceRef {
                hash: [0x12; 32],
                index: 0,
            }),
            body: Body::Quote(ExternalQuote {
                venue: mb_contracts::exec::Venue::Jupiter,
                mint_in: wsol,
                mint_out: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"
                    .parse()
                    .unwrap(),
                amount_in: 1_000_000_000,
                amount_out: 61_609_960,
                min_out: 61_301_910,
                slippage_bps: 50,
                context_slot: Some(478_590_575),
                price_impact_pct: Some(0.000_163),
                route_label: "BisonFi+Meteora DLMM".into(),
                valid_for_us: 90_000_000,
            }),
        }),
        ToEngine::Dropped { count: 3, at: 5 },
    ]
}

// contract 5: Body::Quote and Source::Jupiter appended. Contract 1 and 2
// segments are read by `legacy::v1` and `legacy::v2`; contract 3 is the
// current format without Regime and Quote, contract 4 without Quote, both
// read by the current decoder.
const GOLDEN_HASH: &str = "f191e8d2-889";

#[test]
fn wire_format_is_pinned() {
    let mut bytes = Vec::new();
    for m in sample() {
        encode_into(&m, &mut bytes).unwrap();
    }
    let hash = format!("{:08x}-{}", crc32fast::hash(&bytes), bytes.len());
    assert_eq!(
        hash, GOLDEN_HASH,
        "wire format changed: bump CONTRACT_VERSION"
    );

    // And everything decodes back to what went in.
    let mut off = 0;
    for m in sample() {
        let (back, used): (ToEngine, usize) = decode_prefix(&bytes[off..]).unwrap().unwrap();
        assert_eq!(back, m);
        off += used;
    }
    assert_eq!(off, bytes.len());
}

#[test]
fn corrupted_frame_is_rejected() {
    let mut b = encode(&sample()[2]).unwrap();
    let n = b.len();
    b[n - 1] ^= 0xff;
    assert!(matches!(
        decode_prefix::<ToEngine>(&b),
        Err(FrameError::Checksum)
    ));
}

#[test]
fn json_form_is_readable() {
    let ToEngine::Event(e) = &sample()[2] else {
        unreachable!()
    };
    let j = serde_json::to_value(e).unwrap();
    assert_eq!(j["evidence"]["hash"], "ab".repeat(32));
    assert_eq!(j["body"]["PoolReserves"]["slot"], 476_816_332);
}
