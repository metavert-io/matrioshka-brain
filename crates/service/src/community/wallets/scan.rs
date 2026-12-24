//! Helius's Parsed Events scan (`POST /v1/parsed-events/scan`): one
//! address's history within a time window, the transactions in which a
//! given program ran with that address, each with its raw transaction
//! (`rawTransaction: json`, the `getTransaction` shape). The tape reads
//! only the raw transactions; Helius's own parsing is ignored.
//!
//! Billing (helius.dev/docs/billing/credits, Dec 2026): 10 credits a
//! request plus 1 per history page of 1,000 transactions scanned; every
//! answer reports what it was charged (`scan.creditsCharged`). Failed
//! requests are free. A request is charged [`MAX_REQUEST_CREDITS`] before
//! it is made and the difference given back once the answer says what it
//! cost (both against the chain watch's day and the tape's own allowance).
//!
//! The URL carries the key: it is never logged or put in an error.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

/// Matches returned per request at most (the scan's own limit).
pub const SCAN_LIMIT: u64 = 100;
/// History scanned per request at most.
pub const SCAN_BUDGET: u64 = 10_000;
/// The most one request can cost: 10, plus 1 per 1,000 scanned.
pub const MAX_REQUEST_CREDITS: i64 = 10 + (SCAN_BUDGET / 1_000) as i64;
/// The largest answer read (an answer of 100 matches is about 3.5 MB).
pub const MAX_ANSWER_BYTES: usize = 48 << 20;

/// One request: `address`'s transactions in which `program` ran with it,
/// with block times `from <= t < to` (UNIX seconds), from `cursor` on.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub address: String,
    pub program: String,
    pub from: i64,
    pub to: i64,
    pub cursor: Option<String>,
}

impl Request {
    /// The request's body (successful transactions only, oldest first,
    /// finalized, raw transactions in `json`).
    pub fn body(&self) -> Value {
        let mut b = json!({
            "address": self.address,
            "match": {"programs": [{"programId": self.program}]},
            "time": {"gte": self.from, "lt": self.to},
            "sortOrder": "asc",
            "status": "succeeded",
            "commitment": "finalized",
            "limit": SCAN_LIMIT,
            "rawTransaction": "json",
            "budget": {"maxScannedTransactions": SCAN_BUDGET},
        });
        if let Some(c) = &self.cursor {
            b["paginationToken"] = json!(c);
        }
        b
    }
}

/// The longest pagination token taken: tokens are opaque and stored as
/// text; one longer than this is an unreadable answer, never dropped.
pub const MAX_CURSOR_BYTES: usize = 16 * 1024;

/// Why a request didn't give an answer to read.
#[derive(Clone, Debug, PartialEq)]
pub enum ScanError {
    /// Nothing wrong with the window: the network, a timeout, Helius's rate
    /// limit or a server error. `billed` when Helius may have answered and
    /// charged (a timeout or a broken answer after the request went out).
    Transient { billed: bool, why: String },
    /// Helius refused this request (a 4xx or an error answer): the
    /// window's own problem (e.g. a cursor it no longer takes). Not billed.
    Refused(String),
    /// Helius answered, and so charged, but the answer can't be read (too
    /// large, not JSON, no data or summary, "more" without a cursor).
    Unreadable(String),
}

impl ScanError {
    /// Whether Helius (may have) charged for it.
    pub fn billed(&self) -> bool {
        match self {
            ScanError::Transient { billed, .. } => *billed,
            ScanError::Refused(_) => false,
            ScanError::Unreadable(_) => true,
        }
    }

    /// Whether it counts against the window (towards giving it up): only
    /// what is about this window, never an outage.
    pub fn counts(&self) -> bool {
        !matches!(self, ScanError::Transient { .. })
    }

    fn transient(billed: bool, why: impl Into<String>) -> ScanError {
        ScanError::Transient {
            billed,
            why: why.into(),
        }
    }
}

impl std::fmt::Display for ScanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScanError::Transient { why, .. } => write!(f, "scan unavailable: {why}"),
            ScanError::Refused(why) => write!(f, "scan refused: {why}"),
            ScanError::Unreadable(why) => write!(f, "scan answer unreadable: {why}"),
        }
    }
}

/// One answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// The matches, each with its `signature` and `rawTransaction`.
    pub items: Vec<Value>,
    /// The scan's summary as given (`stoppedOn`, `scannedTransactions`,
    /// `matchedTransactions`, `scannedThrough`, `creditsCharged`).
    pub scan: Value,
    pub cursor: Option<String>,
    pub bytes: usize,
    pub latency_ms: u32,
}

/// Stop reasons that say there is more to read (Helius's scan docs:
/// `limit`, `budget`, `deadline`); `windowEnd` says the window is read.
const MORE: [&str; 3] = ["limit", "budget", "deadline"];
const END: &str = "windowEnd";

impl Answer {
    /// Reads an answer Helius gave (a 200): refusals inside it are
    /// [`ScanError::Refused`], anything else unreadable is
    /// [`ScanError::Unreadable`].
    pub fn parse(v: &Value, bytes: usize, latency_ms: u32) -> Result<Answer, ScanError> {
        if let Some(e) = v.get("error") {
            let e = e
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| e.to_string());
            return Err(ScanError::Refused(
                crate::community::live::clean(&e, 200).unwrap_or_default(),
            ));
        }
        let unreadable = |w: &str| ScanError::Unreadable(w.to_string());
        let items = v["data"]
            .as_array()
            .ok_or_else(|| unreadable("no data"))?
            .clone();
        if !v["scan"].is_object() {
            return Err(unreadable("no summary"));
        }
        let cursor = match &v["paginationToken"] {
            Value::Null => None,
            Value::String(c) if c.is_empty() => None,
            Value::String(c) if c.len() <= MAX_CURSOR_BYTES => Some(c.clone()),
            Value::String(_) => return Err(unreadable("a pagination token too long to keep")),
            _ => return Err(unreadable("a pagination token that isn't text")),
        };
        let stopped = v["scan"]["stoppedOn"].as_str();
        if cursor.is_none() && stopped.is_some_and(|s| MORE.contains(&s)) {
            return Err(unreadable("it says there is more but gives no cursor"));
        }
        Ok(Answer {
            items,
            scan: v["scan"].clone(),
            cursor,
            bytes,
            latency_ms,
        })
    }

    /// What Helius charged for it (`None`: not said, so the most).
    pub fn credits(&self) -> i64 {
        self.scan["creditsCharged"]
            .as_i64()
            .filter(|c| *c >= 0)
            .unwrap_or(MAX_REQUEST_CREDITS)
    }

    /// Whether the window is read to its end: only when the scan says it
    /// reached the window's end (`windowEnd`) or gives no cursor on. Any
    /// other reason with a cursor, known or not, reads on.
    pub fn finished(&self) -> bool {
        self.scan["stoppedOn"].as_str() == Some(END) || self.cursor.is_none()
    }

    /// What is kept as evidence: the request (no key), the summary, the
    /// cursor and each match's raw transaction as Helius gave it, without
    /// its balances, and without its logs when the swaps are read from its
    /// inner instructions (kept whole); a transaction whose swaps come
    /// from its logs keeps them. Helius's own parsing is left out. Every
    /// kept field is verbatim, so any of it can be compared with
    /// `getTransaction` for the same signature.
    pub fn evidence(&self, request: &Value) -> Vec<u8> {
        let txs: Vec<Value> = self
            .items
            .iter()
            .map(|it| {
                let tx = &it["rawTransaction"];
                if !tx.is_object() {
                    return json!({"signature": it["signature"], "rawTransaction": null});
                }
                let mut meta = json!({
                    "err": tx["meta"]["err"],
                    "fee": tx["meta"]["fee"],
                    "loadedAddresses": tx["meta"]["loadedAddresses"],
                    "innerInstructions": tx["meta"]["innerInstructions"],
                });
                if super::decode::swaps_in_tx(tx).from_logs {
                    meta["logMessages"] = tx["meta"]["logMessages"].clone();
                }
                json!({
                    "slot": tx["slot"],
                    "blockTime": tx["blockTime"],
                    "version": tx["version"],
                    "transaction": tx["transaction"],
                    "meta": meta,
                })
            })
            .collect();
        serde_json::to_vec(&json!({
            "request": request,
            "scan": self.scan,
            "paginationToken": self.cursor,
            "transactions": txs,
        }))
        .unwrap_or_default()
    }
}

/// Scripted answers for tests: per address and cursor ("" for the first
/// request), in order; the last one repeats.
#[derive(Default)]
pub struct ScanScript {
    answers: Mutex<HashMap<String, VecDeque<Result<Value, ScanError>>>>,
    calls: Mutex<Vec<Value>>,
}

impl ScanScript {
    fn key(address: &str, cursor: Option<&str>) -> String {
        format!("{address} {}", cursor.unwrap_or(""))
    }

    fn push(&self, address: &str, cursor: Option<&str>, r: Result<Value, ScanError>) {
        self.answers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(Self::key(address, cursor))
            .or_default()
            .push_back(r);
    }

    pub fn answer(&self, address: &str, cursor: Option<&str>, v: Value) {
        self.push(address, cursor, Ok(v));
    }

    /// The request fails as an outage would (once, then what comes next).
    pub fn fail(&self, address: &str, cursor: Option<&str>, why: &str) {
        self.push(address, cursor, Err(ScanError::transient(false, why)));
    }

    /// The request fails after Helius may have charged (a timeout).
    pub fn time_out(&self, address: &str, cursor: Option<&str>) {
        self.push(
            address,
            cursor,
            Err(ScanError::transient(true, "timed out")),
        );
    }

    /// Helius refuses the request.
    pub fn refuse(&self, address: &str, cursor: Option<&str>, why: &str) {
        self.push(address, cursor, Err(ScanError::Refused(why.to_string())));
    }

    /// Every request's body, in order.
    pub fn calls(&self) -> Vec<Value> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn get(&self, body: &Value) -> Result<Value, ScanError> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(body.clone());
        let key = Self::key(
            body["address"].as_str().unwrap_or(""),
            body["paginationToken"].as_str(),
        );
        let mut a = self.answers.lock().unwrap_or_else(|e| e.into_inner());
        let Some(q) = a.get_mut(&key) else {
            return Err(ScanError::Refused("no scripted answer".into()));
        };
        let next = if q.len() > 1 {
            q.pop_front()
        } else {
            q.front().cloned()
        };
        next.unwrap_or_else(|| Err(ScanError::Refused("no scripted answer".into())))
    }
}

/// Where scans go.
#[derive(Clone)]
pub enum ScanSource {
    Http { http: reqwest::Client, url: String },
    Script(Arc<ScanScript>),
}

impl ScanSource {
    /// `MB_WALLETS_SCAN_URL` (tests, a stand-in), else Helius's with the
    /// brain's key (`HELIUS_API_KEY`); none with a stand-in chain
    /// (`MB_SOLANA_RPC_URL`) or no key.
    pub fn from_env() -> Option<ScanSource> {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let url = match var("MB_WALLETS_SCAN_URL") {
            Some(u) => u,
            None if var("MB_SOLANA_RPC_URL").is_some() => return None,
            None => format!(
                "https://mainnet.helius-rpc.com/v1/parsed-events/scan?api-key={}",
                var("HELIUS_API_KEY")?.trim()
            ),
        };
        Some(ScanSource::http(url))
    }

    pub fn http(url: String) -> ScanSource {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(90))
            .build()
            .expect("http client");
        ScanSource::Http { http, url }
    }

    /// One request: the answer. 429s and server errors are asked again
    /// twice. Every failure says whether it was billed and whether it is
    /// about the window ([`ScanError`]).
    pub async fn scan(&self, body: &Value) -> Result<Answer, ScanError> {
        match self {
            ScanSource::Script(s) => {
                let v = s.get(body)?;
                let n = serde_json::to_vec(&v).map(|b| b.len()).unwrap_or(0);
                Answer::parse(&v, n, 0)
            }
            ScanSource::Http { http, url } => {
                let strip =
                    |e: &dyn std::fmt::Display| mb_perceive::solana::rpc::strip_url(&e.to_string());
                let mut wait = Duration::from_millis(500);
                for attempt in 0..3 {
                    let started = std::time::Instant::now();
                    let mut res = match http.post(url).json(body).send().await {
                        Ok(r) => r,
                        // Never sent: not billed. A timeout may have been.
                        Err(e) => {
                            return Err(ScanError::transient(
                                !e.is_connect() && !e.is_builder(),
                                strip(&e),
                            ));
                        }
                    };
                    let status = res.status();
                    if status.as_u16() == 429 || status.is_server_error() {
                        if attempt < 2 {
                            tokio::time::sleep(wait).await;
                            wait *= 2;
                            continue;
                        }
                        return Err(ScanError::transient(false, format!("HTTP {status}")));
                    }
                    let mut bytes: Vec<u8> = vec![];
                    loop {
                        match res.chunk().await {
                            Ok(Some(chunk)) => {
                                if bytes.len() + chunk.len() > MAX_ANSWER_BYTES {
                                    return Err(ScanError::Unreadable(format!(
                                        "larger than {MAX_ANSWER_BYTES} bytes"
                                    )));
                                }
                                bytes.extend_from_slice(&chunk);
                            }
                            Ok(None) => break,
                            Err(e) => return Err(ScanError::transient(true, strip(&e))),
                        }
                    }
                    let latency = started.elapsed().as_millis().min(u32::MAX as u128) as u32;
                    let parsed = serde_json::from_slice::<Value>(&bytes);
                    if !status.is_success() {
                        let why = parsed
                            .ok()
                            .and_then(|v| v.get("error").map(|e| e.to_string()))
                            .unwrap_or_default();
                        return Err(ScanError::Refused(format!(
                            "HTTP {status} {}",
                            crate::community::live::clean(&why, 200).unwrap_or_default()
                        )));
                    }
                    let v = parsed.map_err(|_| ScanError::Unreadable("not JSON".into()))?;
                    return Answer::parse(&v, bytes.len(), latency);
                }
                Err(ScanError::transient(false, "Helius kept refusing"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_asks_for_raw_successful_transactions_in_order() {
        let r = Request {
            address: "Pool".into(),
            program: "Prog".into(),
            from: 100,
            to: 1000,
            cursor: None,
        };
        let b = r.body();
        assert_eq!(b["match"]["programs"][0]["programId"], "Prog");
        assert_eq!(b["time"], json!({"gte": 100, "lt": 1000}));
        assert_eq!(
            (
                &b["status"],
                &b["commitment"],
                &b["rawTransaction"],
                &b["sortOrder"]
            ),
            (
                &json!("succeeded"),
                &json!("finalized"),
                &json!("json"),
                &json!("asc")
            )
        );
        assert!(b.get("paginationToken").is_none());
        let b = Request {
            cursor: Some("483859867:197".into()),
            ..r
        }
        .body();
        assert_eq!(b["paginationToken"], "483859867:197");
        assert_eq!(MAX_REQUEST_CREDITS, 20);
    }

    #[test]
    fn answers_say_what_they_cost_and_whether_more_follows() {
        let v = json!({"data": [], "scan": {"stoppedOn": "limit", "creditsCharged": 11}, "paginationToken": "1:2"});
        let a = Answer::parse(&v, 10, 0).unwrap();
        assert_eq!(a.credits(), 11);
        assert!(!a.finished());
        let end = json!({"data": [], "scan": {"stoppedOn": "windowEnd", "creditsCharged": 12}});
        assert!(Answer::parse(&end, 10, 0).unwrap().finished());
        let no_cost = json!({"data": [], "scan": {"stoppedOn": "windowEnd"}});
        assert_eq!(
            Answer::parse(&no_cost, 10, 0).unwrap().credits(),
            MAX_REQUEST_CREDITS
        );
        assert!(matches!(
            Answer::parse(&json!({"error": "limit must be between 1 and 100"}), 1, 0),
            Err(ScanError::Refused(_))
        ));
        assert!(matches!(
            Answer::parse(&json!({"scan": {}}), 1, 0),
            Err(ScanError::Unreadable(_))
        ));
    }

    /// Review F3: only `windowEnd` or no cursor ends a window; a missing,
    /// null or unknown stop reason with a cursor reads on; "more" without a
    /// cursor is unreadable, never the end.
    #[test]
    fn only_the_windows_end_or_no_cursor_finishes_it() {
        for stopped in [json!(null), json!("someNewReason"), json!("deadline")] {
            let v = json!({"data": [], "scan": {"stoppedOn": stopped}, "paginationToken": "9:9"});
            assert!(!Answer::parse(&v, 1, 0).unwrap().finished(), "{stopped}");
        }
        let missing = json!({"data": [], "scan": {}, "paginationToken": "9:9"});
        assert!(!Answer::parse(&missing, 1, 0).unwrap().finished());
        let no_cursor = json!({"data": [], "scan": {"stoppedOn": "someNewReason"}});
        assert!(Answer::parse(&no_cursor, 1, 0).unwrap().finished());
        for more in ["limit", "budget", "deadline"] {
            let v = json!({"data": [], "scan": {"stoppedOn": more}});
            assert!(
                matches!(Answer::parse(&v, 1, 0), Err(ScanError::Unreadable(_))),
                "{more}"
            );
        }
    }

    /// Review F4: a long pagination token is kept as given; one past what
    /// is kept is an unreadable answer, never dropped into "finished".
    #[test]
    fn long_pagination_tokens_are_kept_never_dropped() {
        let long = "x".repeat(500);
        let v = json!({"data": [], "scan": {"stoppedOn": "limit"}, "paginationToken": long});
        let a = Answer::parse(&v, 1, 0).unwrap();
        assert_eq!(a.cursor.as_deref(), Some(long.as_str()));
        assert!(!a.finished());
        let too_long = json!({"data": [], "scan": {"stoppedOn": "limit"},
                              "paginationToken": "x".repeat(MAX_CURSOR_BYTES + 1)});
        assert!(matches!(
            Answer::parse(&too_long, 1, 0),
            Err(ScanError::Unreadable(_))
        ));
    }

    /// Review F14: a transaction whose swaps come from its logs keeps its
    /// logs in the evidence; one read from its inner instructions doesn't
    /// need them.
    #[test]
    fn evidence_keeps_the_logs_the_swaps_came_from() {
        let path = format!(
            "{}/tests/fixtures/community/wallets/scan-pool-4Wc.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut a = Answer::parse(&v["answer"], 0, 0).unwrap();
        a.items[1]["rawTransaction"]["meta"]["innerInstructions"] = json!([]);
        let ev: Value = serde_json::from_slice(&a.evidence(&json!({}))).unwrap();
        let txs = ev["transactions"].as_array().unwrap();
        assert!(txs[0]["meta"].get("logMessages").is_none());
        assert!(
            txs[1]["meta"]["logMessages"]
                .as_array()
                .is_some_and(|l| !l.is_empty())
        );
        assert!(txs[1]["meta"].get("preTokenBalances").is_none());
    }

    #[test]
    fn scripted_answers_follow_the_cursor_and_the_last_repeats() {
        let s = ScanScript::default();
        s.fail("A", None, "down");
        s.answer(
            "A",
            None,
            json!({"data": [], "scan": {"stoppedOn": "windowEnd"}}),
        );
        let src = ScanSource::Script(Arc::new(s));
        let body = json!({"address": "A"});
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        rt.block_on(async {
            let e = src.scan(&body).await.unwrap_err();
            assert!(!e.counts() && !e.billed());
            assert!(src.scan(&body).await.unwrap().finished());
            assert!(src.scan(&body).await.unwrap().finished());
            assert!(
                src.scan(&json!({"address": "B"}))
                    .await
                    .unwrap_err()
                    .counts()
            );
        });
    }
}
