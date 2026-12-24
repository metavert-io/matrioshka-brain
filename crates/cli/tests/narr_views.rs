//! `mb narratives now|coins|volume` end to end against a stub brain: the
//! path asked (the window, the measure, the top), `--json` passing the
//! answer through, and the plain words (always SOL, GeckoTerminal credited
//! when volume shows, the bots caveat).

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

/// A tiny HTTP server answering every GET with `f(path)`; the paths asked.
fn stub(f: impl Fn(&str) -> Value + Send + Sync + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let f = Arc::new(f);
    let asked = Arc::new(Mutex::new(vec![]));
    let seen = asked.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            let (f, seen) = (f.clone(), seen.clone());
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
                seen.lock().unwrap().push(path.clone());
                let out = f(&path).to_string();
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{out}",
                    out.len()
                );
            });
        }
    });
    (format!("http://{addr}"), asked)
}

fn mb(brain: &str, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_mb"))
        .arg("--api")
        .arg(brain)
        .args(args)
        .env_remove("MB_OWNER_TOKEN")
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

fn ranking() -> Value {
    json!({
        "format": "mb-narratives/1", "days": 7, "by": "volume", "by_words": "Volume (SOL traded)",
        "by_means": "SOL traded in the narrative's coins in the window.",
        "pump": {"participation": 300, "volume": 1040.0, "pool_sol": 500.0, "per_person": 3.47},
        "narratives": [
            {"tag": {"slug": "ai", "label": "AI & agents", "parent": null}, "kind": "big",
             "participation": 50, "volume": 900.0, "pool_sol": 400.0, "per_person": 18.0,
             "per_person_words": "Much SOL per person: 18.0 SOL traded per person taking part, 5.2 times Pump overall's (3.47 SOL)."},
            {"tag": {"slug": "hat-cat", "label": "Hat Cat", "parent": "animals"}, "kind": "culture",
             "participation": 0, "volume": 40.5, "pool_sol": 0.0, "per_person": null, "only_traded": true}
        ],
        "volume_method": "Volume over 7 days: the 7 whole UTC days before today (Dec 13 to Dec 19).",
        "volume_note": "Volume counts every trade, bots and wash trading included.",
        "sources": ["solana", "coingecko"]
    })
}

#[test]
fn now_asks_for_the_measure_and_says_it_plainly() {
    let (brain, asked) = stub(|_| ranking());
    let (ok, out) = mb(&brain, &["narratives", "now", "--by", "volume"]);
    assert!(ok, "{out}");
    assert_eq!(
        asked.lock().unwrap().as_slice(),
        ["/api/community/narratives?days=7&by=volume"]
    );
    assert!(
        out.starts_with("Narratives by volume, last 7 days"),
        "{out}"
    );
    assert!(out.contains("Pump overall: 300 people, 1040 SOL traded, 500 SOL still in pools, 3.47 SOL traded per person"), "{out}");
    assert!(out.contains("900 SOL"), "{out}");
    assert!(out.contains("40.5 SOL"), "{out}");
    assert!(out.contains("Much SOL per person"), "{out}");
    assert!(out.contains("bots and wash trading included"), "{out}");
    assert!(
        out.contains("volume from GeckoTerminal (CoinGecko)"),
        "{out}"
    );
    for bad in ["$", "USD", "profit"] {
        assert!(!out.contains(bad), "{bad}: {out}");
    }
    // --json passes the answer through.
    let (ok, out) = mb(
        &brain,
        &[
            "narratives",
            "now",
            "--by",
            "pool_sol",
            "--days",
            "28",
            "--json",
        ],
    );
    assert!(ok);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v, ranking());
    assert_eq!(
        asked.lock().unwrap().last().unwrap(),
        "/api/community/narratives?days=28&by=pool_sol"
    );
}

#[test]
fn coins_and_volume_read_their_routes() {
    let (brain, asked) = stub(|path| {
        if path.contains("/coins") {
            json!({
                "format": "mb-narrative-coins/1", "tag": {"slug": "ai", "label": "AI & agents"}, "days": 7,
                "by": "volume", "by_words": "Volume (SOL traded)",
                "coins": [{"mint": "Mint1111111111111111111111111111111111111111", "symbol": "AGENT", "value": 140.0,
                           "people": 0, "volume": 140.0, "pool_sol": 75.0, "kept_pct": 88.2,
                           "graduated_at": 1766016000000_i64}],
                "other": {"coins": 3, "value": 70.0, "people": 31, "volume": 70.0, "pool_sol": 40.0},
                "left_out_words": "1 of its 3 coins in this window is left out by volume: 1 coin had no volume read.",
                "volume_note": "Volume counts every trade, bots and wash trading included.",
                "sources": ["solana", "coingecko"]
            })
        } else {
            json!({"format": "mb-narratives-volume/1", "on": true, "every_h": 3, "floor_sol": 20, "batch": 30,
                   "reach_days": 28, "calls_per_day": 300, "calls_today": 34, "monthly_credits_at_pace": 8269,
                   "monthly_credits_cap": 9120, "first_read": 1766188800000_i64,
                   "reads": [{"slot": 1766232000000_i64, "state": "done", "due": 1000, "planned": 1000,
                              "read": 990, "calls": 34, "note": null}],
                   "method": "A pool's daily volume is its 24-hour volume read nearest the UTC day's end.",
                   "note": "Volume counts every trade, bots and wash trading included.", "sources": ["coingecko"]})
        }
    });
    let (ok, out) = mb(
        &brain,
        &["narratives", "coins", "ai", "--by", "volume", "--top", "1"],
    );
    assert!(ok, "{out}");
    assert!(out.contains("$AGENT"), "{out}");
    assert!(out.contains("+3 more"), "{out}");
    assert!(out.contains("88%"), "{out}");
    assert!(out.contains("1 coin had no volume read"), "{out}");
    let (ok, out) = mb(&brain, &["narratives", "volume"]);
    assert!(ok, "{out}");
    assert!(out.contains("every 3 hours"), "{out}");
    assert!(
        out.contains("credits a month at the latest pace: 8269 (at most 9120)"),
        "{out}"
    );
    assert!(out.contains("Data: GeckoTerminal (CoinGecko)."), "{out}");
    assert_eq!(
        asked.lock().unwrap().as_slice(),
        [
            "/api/community/narratives/tags/ai/coins?days=7&by=volume&top=1",
            "/api/community/narratives/volume"
        ]
    );
}
