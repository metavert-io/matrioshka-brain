use super::*;
use rand::{Rng, SeedableRng, rngs::StdRng};
use serde_json::{Value, json};

fn leaves(n: usize) -> Vec<Hash> {
    (0..n)
        .map(|i| {
            leaf(
                Kind::Journal,
                &i.to_string(),
                format!("record {i}").as_bytes(),
            )
        })
        .collect()
}

#[test]
fn known_vectors() {
    // SHA-256 of the exact preimages, computed independently:
    // printf '\0mb-anchor/1\0journal\0007\0hello' | sha256sum
    let l = leaf(Kind::Journal, "7", b"hello");
    let mut pre = vec![0u8];
    pre.extend_from_slice(b"mb-anchor/1\0journal\x007\0hello");
    assert_eq!(l, sha256(&[&pre]));
    let a = [0x11; 32];
    let b = [0x22; 32];
    let mut pre = vec![1u8];
    pre.extend_from_slice(&a);
    pre.extend_from_slice(&b);
    assert_eq!(node(&a, &b), sha256(&[&pre]));
    // Pinned (Python's hashlib on the same preimages), so a change to the
    // format can't pass unnoticed.
    assert_eq!(
        hex(&l),
        "3371a707671dd820aa04e21cc8ed7bacc970fcf922898ff177765dd93551684b"
    );
    assert_eq!(
        hex(&node(&a, &b)),
        "1d8f52d3ec81ac02cd97cb3281523be47af850c0f0295af866f04bc245f46bbf"
    );
}

#[test]
fn shapes_of_small_trees() {
    let l = leaves(5);
    assert_eq!(root(&[]), None);
    assert_eq!(root(&l[..1]), Some(l[0]));
    assert_eq!(root(&l[..2]), Some(node(&l[0], &l[1])));
    // Odd: the third moves up unchanged.
    assert_eq!(root(&l[..3]), Some(node(&node(&l[0], &l[1]), &l[2])));
    let left = node(&node(&l[0], &l[1]), &node(&l[2], &l[3]));
    assert_eq!(root(&l[..5]), Some(node(&left, &l[4])));
    // Never paired with itself: [a, b, c] and [a, b, c, c] differ.
    let mut dup = l[..3].to_vec();
    dup.push(l[2]);
    assert_ne!(root(&l[..3]), root(&dup));
}

#[test]
fn every_leaf_proves_and_a_changed_byte_fails() {
    let mut rng = StdRng::seed_from_u64(8);
    for _ in 0..200 {
        let n = rng.random_range(1..=70);
        let contents: Vec<Vec<u8>> = (0..n)
            .map(|_| (0..rng.random_range(0..40)).map(|_| rng.random()).collect())
            .collect();
        let ls: Vec<Hash> = contents
            .iter()
            .enumerate()
            .map(|(i, c)| leaf(Kind::Journal, &i.to_string(), c))
            .collect();
        let r = root(&ls).unwrap();
        for i in 0..n {
            let p = path(&ls, i);
            assert_eq!(fold(&ls[i], &p), Some(r), "leaf {i} of {n}");
            // The content changed by one byte (or one byte added).
            let mut c = contents[i].clone();
            if c.is_empty() {
                c.push(0);
            } else {
                let j = rng.random_range(0..c.len());
                c[j] ^= 1 << rng.random_range(0..8);
            }
            let bad = leaf(Kind::Journal, &i.to_string(), &c);
            assert_ne!(fold(&bad, &p), Some(r));
            // A step's hash changed by one bit.
            if !p.is_empty() {
                let mut q = p.clone();
                let k = rng.random_range(0..q.len());
                let mut h = unhex(&q[k].hash).unwrap();
                h[rng.random_range(0..32)] ^= 1;
                q[k].hash = hex(&h);
                assert_ne!(fold(&ls[i], &q), Some(r));
            }
            // Another leaf's path doesn't prove this one (n > 1).
            if n > 1 {
                let other = (i + 1) % n;
                assert_ne!(fold(&ls[i], &path(&ls, other)), Some(r));
            }
        }
    }
}

#[test]
fn kind_and_ref_are_part_of_the_leaf() {
    let a = leaf(Kind::Memo, "1", b"x");
    assert_ne!(a, leaf(Kind::Proposal, "1", b"x"));
    assert_ne!(a, leaf(Kind::Memo, "2", b"x"));
    // The separators keep ref and content apart.
    assert_ne!(leaf(Kind::Memo, "12", b"3"), leaf(Kind::Memo, "1", b"23"));
}

#[test]
fn memos_round_trip_and_strangers_are_refused() {
    let r = [0xab; 32];
    let m = memo_text(&r, 42, 1300);
    assert_eq!(m, format!("mb-anchor/1 {} 42 1300", "ab".repeat(32)));
    assert_eq!(parse_memo(&m), Some((r, 42, 1300)));
    assert_eq!(parse_memo("hello"), None);
    assert_eq!(parse_memo(&format!("{m} extra")), None);
    assert_eq!(parse_memo(&m.replace("mb-anchor/1", "mb-anchor/2")), None);
}

#[test]
fn record_names_parse() {
    assert_eq!(
        RecordRef::parse("1234").unwrap(),
        RecordRef::new(Kind::Journal, "1234")
    );
    assert_eq!(
        RecordRef::parse("journal:0042").unwrap(),
        RecordRef::new(Kind::Journal, "42")
    );
    let h = "AB".repeat(32);
    assert_eq!(
        RecordRef::parse(&format!("policy:{h}")).unwrap(),
        RecordRef::new(Kind::Policy, "ab".repeat(32))
    );
    assert_eq!(
        RecordRef::parse("memo:7").unwrap().to_string(),
        "memo:7".to_string()
    );
    assert_eq!(
        RecordRef::parse("model:abc"),
        Err(RefError::BadHash(Kind::Model))
    );
    assert_eq!(
        RecordRef::parse("proposal:x"),
        Err(RefError::BadNumber(Kind::Proposal))
    );
    assert_eq!(
        RecordRef::parse("community:screen.0012")
            .unwrap()
            .to_string(),
        "community:screen.12"
    );
    assert_eq!(
        RecordRef::parse("community:take.7").unwrap(),
        RecordRef::new(Kind::Community, "take.7")
    );
    assert_eq!(
        RecordRef::parse("community:verdict.003").unwrap(),
        RecordRef::new(Kind::Community, "verdict.3")
    );
    for bad in [
        "community:12",
        "community:screen",
        "community:screen.x",
        "community:memo.1",
        "community:screen.-1",
        "community:verdict",
        "community:verdict.x",
    ] {
        assert_eq!(RecordRef::parse(bad), Err(RefError::BadFlag), "{bad}");
    }
    assert_eq!(RecordRef::parse("thing:1"), Err(RefError::Unknown));
    assert_eq!(RecordRef::parse("x"), Err(RefError::Unknown));
}

#[test]
fn canonical_json_sorts_keys_at_every_depth() {
    let a = json!({"b": 1, "a": {"d": [ {"z": 1, "y": 2} ], "c": "é"}});
    assert_eq!(
        String::from_utf8(canonical_json(&a)).unwrap(),
        r#"{"a":{"c":"é","d":[{"y":2,"z":1}]},"b":1}"#
    );
}

fn sample_proof() -> (Proof, Vec<Hash>) {
    let contents: Vec<Vec<u8>> = (0..5).map(|i| format!("record {i}").into_bytes()).collect();
    let ls: Vec<Hash> = contents
        .iter()
        .enumerate()
        .map(|(i, c)| leaf(Kind::Journal, &(100 + i).to_string(), c))
        .collect();
    let mut p = prove(
        &ls,
        2,
        &RecordRef::new(Kind::Journal, "102"),
        &contents[2],
        9,
        "mainnet",
    );
    p.anchor_key = Some("Anchor1111111111111111111111111111111111111".into());
    p.landing = Some(Landing {
        signature: "5ig".into(),
        slot: 1,
        block_time: Some(2),
    });
    (p, ls)
}

fn chain_ok(p: &Proof) -> ChainTx {
    ChainTx {
        memos: vec![p.memo.clone()],
        succeeded: true,
        signers: vec![p.anchor_key.clone().unwrap()],
        slot: Some(1),
        block_time: Some(2),
    }
}

/// A ChainTx from the vectors' JSON.
fn tx_from(v: &Value) -> ChainTx {
    ChainTx {
        memos: serde_json::from_value(v["memos"].clone()).unwrap(),
        succeeded: v["succeeded"].as_bool().unwrap(),
        signers: serde_json::from_value(v["signers"].clone()).unwrap(),
        slot: v["slot"].as_u64(),
        block_time: v["block_time"].as_i64(),
    }
}

fn tx_json(t: &ChainTx) -> Value {
    json!({"memos": t.memos, "succeeded": t.succeeded, "signers": t.signers,
           "slot": t.slot, "block_time": t.block_time})
}

#[test]
fn the_landing_is_checked_against_the_chain() {
    let (p, _) = sample_proof();
    // A chain that doesn't know the block's time still verifies (the slot
    // does); a proof without one too.
    let mut tx = chain_ok(&p);
    tx.block_time = None;
    assert_eq!(p.check_chain(&tx), Ok(()));
    let mut q = p.clone();
    q.landing.as_mut().unwrap().block_time = None;
    assert_eq!(q.check_chain(&chain_ok(&p)), Ok(()));
    // The brain claiming an earlier slot or time than the chain's fails.
    let mut q = p.clone();
    q.landing.as_mut().unwrap().slot = 0;
    assert_eq!(q.check_chain(&chain_ok(&p)), Err(VerifyError::Landing));
    assert_eq!(VerifyError::Landing.code(), "landing");
}

#[test]
fn the_anchor_key_is_required_and_can_be_pinned() {
    let (p, _) = sample_proof();
    let mut q = p.clone();
    q.anchor_key = None;
    assert_eq!(q.check(), Err(VerifyError::Format));
    let k = p.anchor_key.clone().unwrap();
    assert_eq!(p.check_key(&k), Ok(()));
    assert_eq!(p.check_key(&format!(" {k}\n")), Ok(()));
    assert_eq!(
        p.check_key("Someone1111111111111111111111111111111111111"),
        Err(VerifyError::Signer)
    );
    assert_eq!(q.check_key(&k), Err(VerifyError::Signer));
}

#[test]
fn a_proof_checks_and_each_tampering_fails_for_its_reason() {
    let (p, _) = sample_proof();
    p.check().unwrap();
    p.check_chain(&chain_ok(&p)).unwrap();
    for (bad, tx, why) in tamperings(&p) {
        let got = match &tx {
            Some(tx) => bad.check_chain(tx),
            None => bad.check(),
        };
        assert_eq!(got.map_err(|e| e.code()), Err(why), "{bad:?}");
    }
}

/// Each tampering, the transaction to check it against (if any) and the
/// code it must fail with.
fn tamperings(p: &Proof) -> Vec<(Proof, Option<ChainTx>, &'static str)> {
    let mut out = vec![];
    let mut b = p.clone();
    b.content = B64.encode(b"record 3");
    out.push((b, None, "leaf"));
    let mut b = p.clone();
    b.reference = "103".into();
    out.push((b, None, "leaf"));
    let mut b = p.clone();
    b.path[0].hash = hex(&[0u8; 32]);
    out.push((b, None, "path"));
    let mut b = p.clone();
    b.path.pop();
    out.push((b, None, "path"));
    let mut b = p.clone();
    b.path[0].side = match b.path[0].side {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    };
    out.push((b, None, "path"));
    let mut b = p.clone();
    b.memo = memo_text(&unhex(&p.root).unwrap(), p.batch + 1, p.count);
    out.push((b, None, "memo"));
    let mut b = p.clone();
    b.content = "***".into();
    out.push((b, None, "content"));
    let mut b = p.clone();
    b.format = "mb-proof/0".into();
    out.push((b, None, "format"));
    let mut b = p.clone();
    b.landing = None;
    out.push((b, Some(chain_ok(p)), "not_landed"));
    let mut tx = chain_ok(p);
    tx.succeeded = false;
    out.push((p.clone(), Some(tx), "tx_failed"));
    let mut tx = chain_ok(p);
    tx.signers = vec!["Someone1111111111111111111111111111111111111".into()];
    out.push((p.clone(), Some(tx), "signer"));
    let mut tx = chain_ok(p);
    tx.memos = vec![memo_text(&[0; 32], p.batch, p.count)];
    out.push((p.clone(), Some(tx), "chain_memo"));
    let mut b = p.clone();
    b.anchor_key = None;
    out.push((b, None, "format"));
    let mut tx = chain_ok(p);
    tx.slot = Some(2);
    out.push((p.clone(), Some(tx), "landing"));
    let mut tx = chain_ok(p);
    tx.slot = None;
    out.push((p.clone(), Some(tx), "landing"));
    let mut tx = chain_ok(p);
    tx.block_time = Some(3);
    out.push((p.clone(), Some(tx), "landing"));
    out
}

/// `vectors.json` as this build makes it.
fn vectors() -> Value {
    let samples: Vec<(Kind, &str, Vec<u8>)> = vec![
        (Kind::Journal, "7", b"hello".to_vec()),
        (Kind::Journal, "0", vec![]),
        (Kind::Journal, "5573391", (0u8..=255).collect()),
        (
            Kind::Policy,
            "ab".repeat(32).leak(),
            canonical_json(&json!({"name": "momentum", "version": 3, "hash": "ab".repeat(32)})),
        ),
        (
            Kind::Model,
            "cd".repeat(32).leak(),
            canonical_json(
                &json!({"hash": "cd".repeat(32), "name": "m", "format": "gbdt", "registry_hash": "ef".repeat(32)}),
            ),
        ),
        (
            Kind::Memo,
            "12",
            canonical_json(&json!({"id": 12, "title": "Ünïcode ✓", "body": {"b": [1, 2.5]}})),
        ),
        (
            Kind::Proposal,
            "3",
            canonical_json(&json!({"id": 3, "accepted": true})),
        ),
        (
            Kind::Community,
            "screen.42",
            canonical_json(
                &json!({"id": 42, "pass": false, "rules": [{"rule": "split_supply", "pass": false}]}),
            ),
        ),
    ];
    let leaf_vectors: Vec<Value> = samples
        .iter()
        .map(|(k, r, c)| {
            json!({"kind": k, "ref": r, "content": B64.encode(c), "leaf": hex(&leaf(*k, r, c))})
        })
        .collect();
    let trees: Vec<Value> = (1..=9)
        .map(|n| {
            let ls = leaves(n);
            json!({
                "leaves": ls.iter().map(|l| hex(l)).collect::<Vec<_>>(),
                "root": hex(&root(&ls).unwrap()),
                "paths": (0..n).map(|i| path(&ls, i)).collect::<Vec<_>>(),
            })
        })
        .collect();
    let (p, _) = sample_proof();
    let bad: Vec<Value> = tamperings(&p)
        .into_iter()
        .map(|(b, tx, why)| {
            json!({
                "proof": b,
                "tx": tx.map(|t| tx_json(&t)),
                "error": why,
            })
        })
        .collect();
    let ok = chain_ok(&p);
    json!({
        "format": DOMAIN,
        "about": "Test vectors for mb-anchor/1 and mb-proof/1, made by `cargo test -p mb-anchor -- --ignored write_vectors`. Every verifier (Rust, scripts/verify_anchor.py, web/src/proofs.ts) checks itself against this file.",
        "leaves": leaf_vectors,
        "trees": trees,
        "memos": [{"root": "ab".repeat(32), "batch": 42, "count": 1300, "text": memo_text(&[0xab; 32], 42, 1300)}],
        "proof": p,
        "tx": tx_json(&ok),
        "bad": bad,
    })
}

const VECTORS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors.json");

#[test]
fn vectors_file_is_current() {
    let want = serde_json::to_string_pretty(&vectors()).unwrap() + "\n";
    let have = std::fs::read_to_string(VECTORS).unwrap_or_default();
    assert!(
        have == want,
        "crates/anchor/vectors.json is out of date: run `cargo test -p mb-anchor -- --ignored write_vectors` (and check the other verifiers still pass)"
    );
}

#[test]
#[ignore]
fn write_vectors() {
    let s = serde_json::to_string_pretty(&vectors()).unwrap() + "\n";
    std::fs::write(VECTORS, s).unwrap();
}

#[test]
fn vectors_verify_with_this_code() {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(VECTORS).unwrap()).unwrap();
    for l in v["leaves"].as_array().unwrap() {
        let k = Kind::parse(l["kind"].as_str().unwrap()).unwrap();
        let c = B64.decode(l["content"].as_str().unwrap()).unwrap();
        assert_eq!(hex(&leaf(k, l["ref"].as_str().unwrap(), &c)), l["leaf"]);
    }
    let p: Proof = serde_json::from_value(v["proof"].clone()).unwrap();
    p.check_chain(&tx_from(&v["tx"])).unwrap();
    for b in v["bad"].as_array().unwrap() {
        let bp: Proof = serde_json::from_value(b["proof"].clone()).unwrap();
        let got = if b["tx"].is_null() {
            bp.check()
        } else {
            bp.check_chain(&tx_from(&b["tx"]))
        };
        assert_eq!(got.unwrap_err().code(), b["error"].as_str().unwrap());
    }
}
