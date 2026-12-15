//! `mb verify` end to end against a stub brain (serving a proof view) and a
//! stub Solana RPC (serving `getTransaction`): exit code 0 only when the
//! proof and the transaction both check, and the reason on the last line
//! otherwise.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::Arc;

use mb_anchor::{Kind, Landing, RecordRef};
use serde_json::{Value, json};

const KEY: &str = "So11111111111111111111111111111111111111112";
const MEMO_PROGRAM: &str = mb_anchor::MEMO_PROGRAM;

/// The anchor transaction's signature (64 bytes, base58).
fn sig() -> String {
    bs58::encode([7u8; 64]).into_string()
}

/// A tiny HTTP server answering every request with `f(path, body)`.
fn stub(f: impl Fn(&str, &str) -> Value + Send + Sync + 'static) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let f = Arc::new(f);
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            let f = f.clone();
            std::thread::spawn(move || {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let path = line.split(' ').nth(1).unwrap_or("/").to_string();
                let mut len = 0;
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if h == "\r\n" || h.is_empty() {
                        break;
                    }
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let out = f(&path, &String::from_utf8_lossy(&body)).to_string();
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{out}",
                    out.len()
                );
            });
        }
    });
    format!("http://{addr}")
}

/// A landed proof for a memo record, in a batch of three.
fn landed() -> mb_anchor::Proof {
    let rec = RecordRef::new(Kind::Memo, "42");
    let content = br#"{"id":42,"title":"t"}"#;
    let leaves = [
        mb_anchor::leaf(Kind::Journal, "7", b"a"),
        mb_anchor::leaf(rec.kind, &rec.reference, content),
        mb_anchor::leaf(Kind::Policy, &"ab".repeat(32), b"p"),
    ];
    let mut p = mb_anchor::prove(&leaves, 1, &rec, content, 9, "devnet");
    p.anchor_key = Some(KEY.into());
    p.landing = Some(Landing {
        signature: sig(),
        slot: 777,
        block_time: Some(1_796_806_800),
    });
    p
}

fn view(p: &mb_anchor::Proof, matches: bool) -> Value {
    json!({
        "format": "mb-proof-view/1", "record": format!("{}:{}", p.kind, p.reference),
        "state": if p.landing.is_some() { "landed" } else { "pending" },
        "proof": p, "current_matches": matches, "explorer": null, "detail": "committed in batch 9",
    })
}

/// `getTransaction` for a Memo transaction carrying `memo`, signed by `signer`.
fn tx(memo: &str, signer: &str, ok: bool) -> Value {
    tx_at(memo, signer, ok, 777, 1_796_806_800)
}

/// The same, landed at `slot` and `block_time`.
fn tx_at(memo: &str, signer: &str, ok: bool, slot: u64, block_time: i64) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "result": {
        "slot": slot, "blockTime": block_time, "version": 0,
        "meta": {"err": if ok { Value::Null } else { json!({"InstructionError": [0, "Custom"]}) },
                 "fee": 5000, "preBalances": [], "postBalances": [], "logMessages": []},
        "transaction": {"signatures": [sig()], "message": {
            "header": {"numRequiredSignatures": 1, "numReadonlySignedAccounts": 0, "numReadonlyUnsignedAccounts": 2},
            "accountKeys": [signer, "ComputeBudget111111111111111111111111111111", MEMO_PROGRAM],
            "recentBlockhash": "11111111111111111111111111111111",
            "instructions": [
                {"programIdIndex": 1, "accounts": [], "data": "3gJqkocMWaMm", "stackHeight": null},
                {"programIdIndex": 2, "accounts": [], "data": bs58::encode(memo.as_bytes()).into_string(), "stackHeight": null}
            ]}}
    }})
}

fn mb(brain: &str, rpc: &str, json: bool) -> (i32, String) {
    mb_with(brain, rpc, json, &[])
}

fn mb_with(brain: &str, rpc: &str, json: bool, extra: &[&str]) -> (i32, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_mb"));
    c.args(["--api", brain, "verify", "memo:42", "--rpc", rpc]);
    c.args(extra);
    if json {
        c.arg("--json");
    }
    let out = c.env_remove("MB_OWNER_TOKEN").output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

fn last(s: &str) -> &str {
    s.trim_end().lines().last().unwrap_or("")
}

#[test]
fn a_landed_record_verifies_against_the_chain() {
    let p = landed();
    let v = view(&p, true);
    let brain = stub(move |path, _| {
        assert_eq!(path, "/api/proofs/memo:42");
        v.clone()
    });
    let memo = p.memo.clone();
    let rpc = stub(move |_, body| {
        assert!(
            body.contains("getTransaction") && body.contains(&sig()),
            "{body}"
        );
        tx(&memo, KEY, true)
    });
    let (code, out) = mb(&brain, &rpc, false);
    assert_eq!(code, 0, "{out}");
    assert_eq!(last(&out), "verified");
    assert!(out.contains(&p.root) && out.contains(&p.leaf) && out.contains(&sig()));
    // The slot and time shown are the chain's; the key's origin is said.
    assert!(
        out.contains("chain    slot 777, 2026-12-09 09:00:00 UTC"),
        "{out}"
    );
    assert!(
        out.contains(&format!("key      {KEY} (as the brain gave it; pin")),
        "{out}"
    );
    let (code, out) = mb(&brain, &rpc, true);
    assert_eq!(code, 0);
    let j: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["verified"], true);
    assert_eq!(j["chain"]["slot"], 777);
    assert_eq!(j["chain"]["block_time"], 1_796_806_800);
    assert_eq!(j["anchor_key_pinned"], false);
    // Pinned to the right key: verified, and said so.
    let (code, out) = mb_with(&brain, &rpc, false, &["--anchor-key", KEY]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&format!("key      {KEY} (pinned)")), "{out}");
}

#[test]
fn a_pinned_key_the_proof_doesnt_name_fails_signer() {
    let p = landed();
    let v = view(&p, true);
    let brain = stub(move |_, _| v.clone());
    let memo = p.memo.clone();
    let rpc = stub(move |_, _| tx(&memo, KEY, true));
    let other = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
    let (code, out) = mb_with(&brain, &rpc, false, &["--anchor-key", other]);
    assert_eq!(code, 1, "{out}");
    assert!(last(&out).contains("not the key you pinned"), "{out}");
    let (_, out) = mb_with(&brain, &rpc, true, &["--anchor-key", other]);
    let j: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        (j["code"].as_str(), j["anchor_key_pinned"].as_bool()),
        (Some("signer"), Some(true))
    );
}

#[test]
fn each_failure_says_why_and_exits_nonzero() {
    let p = landed();
    let cases: Vec<(&str, Value, Value)> = vec![
        // The chain's transaction carries another memo.
        (
            "chain_memo",
            view(&p, true),
            tx("mb-anchor/1 something else", KEY, true),
        ),
        // Signed by another key.
        (
            "signer",
            view(&p, true),
            tx(
                &p.memo,
                "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                true,
            ),
        ),
        // Failed on chain.
        ("tx_failed", view(&p, true), tx(&p.memo, KEY, false)),
        // The database's copy changed since.
        ("changed", view(&p, false), tx(&p.memo, KEY, true)),
        // A tampered proof: other content.
        (
            "leaf",
            {
                let mut q = p.clone();
                q.content = "e30=".into();
                view(&q, true)
            },
            tx(&p.memo, KEY, true),
        ),
        // Not landed yet.
        (
            "not_landed",
            {
                let mut q = p.clone();
                q.landing = None;
                view(&q, true)
            },
            tx(&p.memo, KEY, true),
        ),
        // The brain claims an earlier slot than the chain's.
        (
            "landing",
            view(&p, true),
            tx_at(&p.memo, KEY, true, 9_999, 1_796_806_800),
        ),
        // Or another block time.
        (
            "landing",
            view(&p, true),
            tx_at(&p.memo, KEY, true, 777, 1_796_900_000),
        ),
        // No anchor key in the proof.
        (
            "format",
            {
                let mut q = p.clone();
                q.anchor_key = None;
                view(&q, true)
            },
            tx(&p.memo, KEY, true),
        ),
        // In a batch the owner gave up on.
        (
            "failed",
            {
                let mut q = p.clone();
                q.landing = None;
                let mut v = view(&q, true);
                v["state"] = json!("failed");
                v["detail"] = json!("given up before it landed");
                v
            },
            tx(&p.memo, KEY, true),
        ),
    ];
    for (code_want, v, t) in cases {
        let brain = stub(move |_, _| v.clone());
        let rpc = stub(move |_, _| t.clone());
        let (code, out) = mb(&brain, &rpc, false);
        assert_eq!(code, 1, "{code_want}: {out}");
        assert!(
            last(&out).starts_with("NOT verified: "),
            "{code_want}: {out}"
        );
        let (_, out) = mb(&brain, &rpc, true);
        let j: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(j["verified"], false);
        assert_eq!(j["code"], code_want, "{out}");
    }
}

#[test]
fn a_record_not_batched_or_not_found_is_not_verified() {
    for state in ["not_batched", "not_found"] {
        let brain = stub(move |_, _| {
            json!({"format": "mb-proof-view/1", "record": "memo:42", "state": state,
                   "proof": null, "current_matches": null, "explorer": null, "detail": "plain words"})
        });
        let rpc = stub(|_, _| panic!("the chain isn't asked"));
        let (code, out) = mb(&brain, &rpc, false);
        assert_eq!(code, 1);
        assert_eq!(last(&out), "NOT verified: plain words");
    }
}
