//! `mb wallets validation` end to end against a stub brain (F13): `--md`
//! prints the report's Markdown page (before any pass the page says so,
//! never a blank line), falls back to the JSON answer's page or headline on
//! a brain without the Markdown route, and `--json` prints the JSON answer.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::Arc;

use serde_json::{Value, json};

/// A tiny HTTP server answering `GET path` with `f(path)`: (status,
/// content type, body).
fn stub(f: impl Fn(&str) -> (u16, &'static str, String) + Send + Sync + 'static) -> String {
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
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if h == "\r\n" || h.is_empty() {
                        break;
                    }
                }
                let (status, ct, out) = f(&path);
                let _ = write!(
                    s,
                    "HTTP/1.1 {status} X\r\ncontent-type: {ct}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{out}",
                    out.len()
                );
            });
        }
    });
    format!("http://{addr}")
}

const NONE_YET: &str =
    "No validation pass has run yet: behavioural links stay \"not yet measured\" and internal.";

fn none_json() -> String {
    json!({"format": "validation/1", "kind": "validation", "state": "none", "headline": NONE_YET})
        .to_string()
}

fn mb(api: &str, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_mb"))
        .args(args)
        .env("MB_API", api)
        .env("MB_OWNER_TOKEN", "test-owner-token")
        .env_remove("MB_AGENT_TOKEN")
        .env_remove("MB_DEV_KEY")
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
    )
}

#[test]
fn the_markdown_page_before_any_pass_says_so() {
    let api = stub(|p| match p {
        "/api/v1/wallets/validation.md" => (
            200,
            "text/markdown; charset=utf-8",
            format!("# Wallet Forensics: validation report\n\n{NONE_YET}\n"),
        ),
        "/api/v1/wallets/validation" => (200, "application/json", none_json()),
        _ => (404, "application/json", "{}".into()),
    });
    let (ok, out) = mb(&api, &["wallets", "validation", "--md"]);
    assert!(ok);
    assert!(
        out.starts_with("# Wallet Forensics: validation report"),
        "{out:?}"
    );
    assert!(out.contains("No validation pass has run yet"), "{out:?}");
    // --json: the JSON answer, not the page.
    let (ok, out) = mb(&api, &["wallets", "validation", "--md", "--json"]);
    assert!(ok);
    let v: Value = serde_json::from_str(&out).expect("JSON");
    assert_eq!(v["state"], "none");
    // Without --md: the headline in words.
    let (ok, out) = mb(&api, &["wallets", "validation"]);
    assert!(
        ok && out.contains("No validation pass has run yet"),
        "{out:?}"
    );
}

#[test]
fn a_brain_without_the_markdown_route_gives_the_answers_page() {
    let api = stub(|p| match p {
        "/api/v1/wallets/validation" => (200, "application/json", none_json()),
        _ => (
            404,
            "application/json",
            json!({"error": "not found"}).to_string(),
        ),
    });
    let (ok, out) = mb(&api, &["wallets", "validation", "--md"]);
    assert!(ok);
    assert!(out.trim().len() > 10 && out.contains(NONE_YET), "{out:?}");
    // A measured answer's own page.
    let api = stub(|p| {
        match p {
        "/api/v1/wallets/validation" => (
            200,
            "application/json",
            json!({"state": "measured", "headline": "Measured.", "markdown": "# Page\n\nMeasured 20.\n"})
                .to_string(),
        ),
        _ => (404, "application/json", "{}".into()),
    }
    });
    let (_, out) = mb(&api, &["wallets", "validation", "--md"]);
    assert_eq!(out, "# Page\n\nMeasured 20.\n");
}

#[test]
fn a_refusal_is_an_error_not_a_page() {
    let api = stub(|_| {
        (
            401,
            "application/json",
            json!({"error": "Wallet Forensics is currently for MATRIOSHKA holders.", "code": "needs_key"})
                .to_string(),
        )
    });
    let (ok, out) = mb(&api, &["wallets", "validation", "--md"]);
    assert!(!ok && out.is_empty(), "{out:?}");
}

/// `mb wallets scan` and `mb wallets group` against a stub brain: the
/// filters go into the query, the words shorten wallets and say which
/// groups aren't validated yet, `--json` prints the answer.
#[test]
fn the_scanner_and_a_group_in_words() {
    let (a, b) = (
        "AAAAq1111111111111111111111111111111111zzzz",
        "BBBBq1111111111111111111111111111111111yyyy",
    );
    let scan = json!({"format": "ownership/2", "kind": "scan", "total": 1,
        "filters": {"channel": "coordination", "offset": 0},
        "items": [{"id": "g1", "kind": "coordination", "tier": "behaviour", "strength": "strong",
                   "size": 2, "coins_together": 3, "sol_in": 1.5, "unvalidated": true,
                   "coins": ["E1"], "coins_count": 1,
                   "coins_bought_together": [{"mint": "M1", "symbol": "PUP"}, {"mint": "M2", "symbol": null}],
                   "members_info": [{"wallet": a, "short": "AAAA…zzzz", "role": "holder", "sol_in": 1.0},
                                    {"wallet": b, "short": "BBBB…yyyy", "role": "flipper", "sol_in": 0.5}]}],
        "families": [{"family": "timing", "groups": 1}],
        "words": {"headline": "1 group matches in the latest run: 1 moving together (coordination, not ownership).",
                  "notes": ["Moving together is coordination, not ownership."]}})
    .to_string();
    let group = json!({"format": "ownership/2", "kind": "group",
        "group": {"id": "g1", "kind": "coordination", "tier": "behaviour", "words": "two wallets",
                  "robustness_words": "holds", "links": []},
        "members_info": [{"wallet": a, "role": "holder", "sol_in": 1.0, "coins": 3, "first_s": 12.5},
                         {"wallet": b, "role": "flipper", "sol_in": 0.0, "coins": 0, "first_s": null}],
        "coins": [{"mint": "M1", "symbol": "PUP", "members": [{"wallet": a, "first_s": 1.2}, {"wallet": b, "first_s": -9.5}]}],
        "words": {"headline": "2 wallets moving together.", "notes": []}})
    .to_string();
    let asked = Arc::new(std::sync::Mutex::new(vec![]));
    let seen = asked.clone();
    let api = stub(move |p| {
        seen.lock().unwrap().push(p.to_string());
        if p.starts_with("/api/v1/wallets/scan") {
            (200, "application/json", scan.clone())
        } else if p == "/api/v1/wallets/group/g1" {
            (200, "application/json", group.clone())
        } else {
            (404, "application/json", "{}".into())
        }
    });
    let (ok, out) = mb(
        &api,
        &[
            "wallets",
            "scan",
            "--channel",
            "coordination",
            "--sort",
            "coins",
            "--limit",
            "5",
        ],
    );
    assert!(ok, "{out}");
    assert_eq!(
        asked.lock().unwrap()[0],
        "/api/v1/wallets/scan?channel=coordination&sort=coins&limit=5"
    );
    assert!(out.starts_with("1 group matches"), "{out}");
    assert!(
        out.contains("group g1 (behaviour, coordination, strong, 2 wallets): 3 coins together, 1.5 SOL in ($PUP, M2)"),
        "{out}"
    );
    assert!(out.contains("AAAA…zzzz holder, BBBB…yyyy flipper"), "{out}");
    assert!(out.contains("not yet validated"), "{out}");
    assert!(
        out.contains("Families: timing 1") && out.contains("Showing 1-1 of 1"),
        "{out}"
    );
    let (ok, out) = mb(&api, &["wallets", "scan", "--json"]);
    assert!(ok);
    let v: Value = serde_json::from_str(&out).expect("JSON");
    assert_eq!(v["kind"], "scan");
    let (ok, out) = mb(&api, &["wallets", "group", "g1"]);
    assert!(ok, "{out}");
    assert!(out.starts_with("2 wallets moving together."), "{out}");
    // A buy on the bonding curve reads as before graduation, never as a
    // spreadsheet-escaped number; no median reads as none.
    assert!(
        out.contains("$PUP: AAAA…zzzz 1.2 s after graduation, BBBB…yyyy 9.5 s before graduation"),
        "{out}"
    );
    assert!(
        out.contains("first buy (median): 12.5 s after graduation"),
        "{out}"
    );
    assert!(out.contains("first buy (median): none"), "{out}");
    assert!(!out.contains("'-"), "{out}");
    assert!(out.contains(a), "the members' full addresses are listed");
    let (ok, _) = mb(&api, &["wallets", "group", "nope"]);
    assert!(!ok, "a 404 is an error");
    // An id that isn't one is refused before any request is made.
    let before = asked.lock().unwrap().len();
    for bad in ["../coins/M1", "g1?deep=1", "g 1"] {
        let (ok, out) = mb(&api, &["wallets", "group", bad]);
        assert!(!ok, "{bad}: {out}");
    }
    assert_eq!(asked.lock().unwrap().len(), before);
}
