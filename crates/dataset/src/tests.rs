use super::*;
use mb_contracts::log::LogWriter;
use mb_contracts::*;
use mb_types::{InstrumentId, Pubkey, known};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;

const T0: Ts = 1_796_000_000_000_000;

fn ev(at: Ts, inst: Option<u32>, evidence: Option<u8>, body: Body) -> Event {
    Event {
        seq: 0,
        event_time: at,
        available_at: at,
        source: Source::SolanaWs,
        instrument: inst.map(InstrumentId),
        evidence: evidence.map(|n| EvidenceRef {
            hash: [n; 32],
            index: 0,
        }),
        body,
    }
}

fn instrument(id: u32, at: Ts) -> Event {
    ev(
        at,
        Some(id),
        None,
        Body::Instrument(InstrumentInfo {
            def: InstrumentDef {
                id: InstrumentId(id),
                pool: Pubkey([100 + id as u8; 32]),
                base_mint: Pubkey([id as u8; 32]),
                quote_mint: *known::WSOL,
                base_decimals: 6,
                quote_decimals: 9,
                dex: "pumpswap".into(),
                symbol: format!("T{id}"),
            },
            created_at: Some(at - 7_200_000_000),
            tier: "hot".into(),
        }),
    )
}

/// Half an hour of two pools; pool 2 is defined before the range starts.
fn log() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut evs = vec![
        instrument(1, T0),
        instrument(2, T0),
        ev(
            T0,
            None,
            Some(9),
            Body::PriceRef(PriceRef {
                asset: *known::WSOL,
                usd: 200.0,
            }),
        ),
        // Holder shares filled from a Solana supply read: both responses count.
        ev(
            T0,
            None,
            Some(30),
            Body::Holders(Holders {
                mint: Some(Pubkey([1; 32])),
                top: vec![],
                supply: Some(1e9),
                supply_evidence: Some(EvidenceRef {
                    hash: [31; 32],
                    index: 0,
                }),
            }),
        ),
    ];
    for i in 0..1800i64 {
        let t = T0 + i * 1_000_000 + 1;
        for id in [1u32, 2] {
            evs.push(ev(
                t,
                Some(id),
                Some((i % 5) as u8 + 10 * id as u8),
                Body::PoolReserves(PoolReserves {
                    slot: i as u64,
                    base_raw: 1,
                    quote_raw: 80_000_000_000 + i as u64,
                    price_quote: Some(1e-6 * (1.0 + i as f64 * 1e-5)),
                    virtual_quote: 0,
                }),
            ));
        }
    }
    let mut w = LogWriter::open(dir.path()).unwrap();
    for (i, e) in evs.iter_mut().enumerate() {
        e.seq = i as u64 + 1;
        w.append(e).unwrap();
    }
    w.sync().unwrap();
    dir
}

#[test]
fn export_reads_back_and_matches_its_manifest() {
    let events = log();
    let out = tempfile::tempdir().unwrap();
    let (from, to) = (T0 + 600_000_000, T0 + 1_200_000_000);
    let m = export(&Request {
        events: events.path(),
        from,
        to,
        features: None,
        out: out.path(),
        git_commit: "test".into(),
    })
    .unwrap();

    // The digest is the one replay reports for the same range.
    let s = replay::run(events.path(), from, to, |_| ControlFlow::Continue(())).unwrap();
    assert_eq!(m.replay.digest, s.digest);
    assert_eq!(m.rows, s.vectors);
    assert_eq!(m.rows, 2 * 61, "61 boundaries in 10 minutes, two pools");
    assert_eq!(m.instruments.len(), 2);
    assert_eq!(m.instruments[1].symbol, "T2");
    // Evidence: 9 (SOL price), 30 and 31 (holders and the supply behind
    // them), 10..14 and 20..24 (reserves).
    assert_eq!(m.evidence.count, 13);

    let f = File::open(out.path().join("features.parquet")).unwrap();
    let r = ParquetRecordBatchReaderBuilder::try_new(f)
        .unwrap()
        .build()
        .unwrap();
    let mut n = 0;
    for b in r {
        let b = b.unwrap();
        assert_eq!(b.num_columns(), 4 + FEATURES.len());
        assert_eq!(b.schema().field(4).name(), FEATURES[0].name);
        n += b.num_rows();
    }
    assert_eq!(n as u64, m.rows);
    let ev = std::fs::read_to_string(out.path().join("evidence.txt")).unwrap();
    assert_eq!(ev.lines().count(), 13);
    assert!(ev.contains(&hex32::encode(&[31; 32])));

    // A second export into the same folder is refused.
    assert!(
        export(&Request {
            events: events.path(),
            from,
            to,
            features: None,
            out: out.path(),
            git_commit: "test".into(),
        })
        .is_err()
    );
}

#[test]
fn feature_subsets() {
    assert_eq!(columns(None).unwrap().len(), FEATURES.len());
    let c = columns(Some(&["ret_5m".into(), "price_usd".into()])).unwrap();
    assert_eq!(c, vec![0, registry::index_of("ret_5m").unwrap()]);
    assert!(columns(Some(&["nope".into()])).is_err());
    assert_eq!(
        columns(Some(&["core".into()])).unwrap().len(),
        FEATURES.len()
    );
}
