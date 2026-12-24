//! A fake Jupiter quote API (`GET /swap/v1/quote`): SOL↔USDC at a set
//! price, with a price impact that grows with size and a slot that moves
//! on every answer. Requests are counted. Answers have the shape of the
//! real API's (checked against api.jup.ag, Dec 2026).
//!
//! `POST /swap/v1/swap-instructions` answers a quote with instructions of
//! the real shape (setup, swap, cleanup, one lookup table) that name the
//! user and [`alt_addresses`]; they are for building, not for running.
//!
//! `GET /price/v3?ids=…` answers the price API's shape (`{mint: {usdPrice,
//! decimals, …}}`) for the ids it was asked that have a price: SOL at the
//! set price, USDC at 1, and any a test set ([`FakeJupiter::set_token`]).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use base64::Engine as _;
use serde_json::{Value, json};

use crate::fixtures::{QUOTE_MINT as WSOL, USDC_MINT};

#[derive(Clone)]
struct Shared {
    /// USDC per SOL, in micro-units (6 decimals).
    price_micro: Arc<AtomicU64>,
    slot: Arc<AtomicU64>,
    calls: Arc<Mutex<Vec<HashMap<String, String>>>>,
    swap_calls: Arc<Mutex<Vec<Value>>>,
    failing: Arc<std::sync::atomic::AtomicBool>,
    /// Price API entries set by a test, by mint.
    tokens: Arc<Mutex<HashMap<String, Value>>>,
    price_calls: Arc<Mutex<Vec<HashMap<String, String>>>>,
}

pub struct FakeJupiter {
    /// Stands for https://api.jup.ag.
    pub url: String,
    sh: Shared,
    _server: crate::Server,
}

/// Price impact (fraction) the fake charges for `amount` lamports.
pub fn impact(lamports: u64) -> f64 {
    lamports as f64 / 1e9 * 0.0002
}

impl FakeJupiter {
    /// A fake quoting SOL at `usdc_per_sol`.
    pub fn start(usdc_per_sol: f64) -> FakeJupiter {
        Self::start_on(usdc_per_sol, std::net::Ipv4Addr::LOCALHOST.into())
    }

    /// As [`start`](Self::start), listening on `ip` (for `mb-fakes`). The
    /// URL names 127.0.0.1 when `ip` is every interface.
    pub fn start_on(usdc_per_sol: f64, ip: std::net::IpAddr) -> FakeJupiter {
        let sh = Shared {
            price_micro: Arc::new(AtomicU64::new((usdc_per_sol * 1e6) as u64)),
            slot: Arc::new(AtomicU64::new(478_000_000)),
            calls: Default::default(),
            swap_calls: Default::default(),
            failing: Default::default(),
            tokens: Default::default(),
            price_calls: Default::default(),
        };
        let router = Router::new()
            .route("/swap/v1/quote", get(quote))
            .route("/price/v3", get(price))
            .route("/swap/v1/swap-instructions", post(swap_instructions))
            .with_state(sh.clone());
        let server = crate::serve_on(router, ip);
        FakeJupiter {
            url: format!("http://{}", server.local()),
            sh,
            _server: server,
        }
    }

    pub fn set_price(&self, usdc_per_sol: f64) {
        self.sh
            .price_micro
            .store((usdc_per_sol * 1e6) as u64, Ordering::Relaxed);
    }

    /// Answer 500 from now on (or stop).
    pub fn set_failing(&self, failing: bool) {
        self.sh.failing.store(failing, Ordering::Relaxed);
    }

    /// The query of every request, in order.
    pub fn calls(&self) -> Vec<HashMap<String, String>> {
        self.sh.calls.lock().unwrap().clone()
    }

    /// The price API's entry for `mint` from now on (`{usdPrice, decimals,
    /// …}`; `Value::Null` removes it).
    pub fn set_token(&self, mint: &str, entry: Value) {
        let mut t = self.sh.tokens.lock().unwrap();
        if entry.is_null() {
            t.remove(mint);
        } else {
            t.insert(mint.to_string(), entry);
        }
    }

    /// The query of every price request, in order.
    pub fn price_calls(&self) -> Vec<HashMap<String, String>> {
        self.sh.price_calls.lock().unwrap().clone()
    }

    /// The body of every swap-instructions request, in order.
    pub fn swap_calls(&self) -> Vec<Value> {
        self.sh.swap_calls.lock().unwrap().clone()
    }
}

/// The fake's routing program (Jupiter's v6 program id).
pub const PROGRAM: &str = "JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4";

fn key(b: u8) -> String {
    bs58::encode([b; 32]).into_string()
}

/// The lookup table every swap names.
pub fn alt() -> String {
    key(199)
}

/// The addresses in [`alt`]: the accounts the swap instruction names
/// besides the user.
pub fn alt_addresses() -> Vec<String> {
    (200..208).map(key).collect()
}

/// The swap instruction's data: a tag, then the amount in and the least
/// amount out.
pub fn swap_data(amount_in: u64, min_out: u64) -> Vec<u8> {
    let mut d = vec![0xe5];
    d.extend(amount_in.to_le_bytes());
    d.extend(min_out.to_le_bytes());
    d
}

async fn swap_instructions(
    State(sh): State<Shared>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    sh.swap_calls.lock().unwrap().push(body.clone());
    if sh.failing.load(Ordering::Relaxed) {
        return (StatusCode::INTERNAL_SERVER_ERROR, "fake failure").into_response();
    }
    let q = &body["quoteResponse"];
    let num = |v: &Value| v.as_str().and_then(|s| s.parse::<u64>().ok());
    let (Some(user), Some(amount), Some(min_out)) = (
        body["userPublicKey"].as_str(),
        num(&q["inAmount"]),
        num(&q["otherAmountThreshold"]),
    ) else {
        return (
            StatusCode::BAD_REQUEST,
            "missing quoteResponse or userPublicKey",
        )
            .into_response();
    };
    let b64 = |d: &[u8]| base64::engine::general_purpose::STANDARD.encode(d);
    let me = json!({"pubkey": user, "isSigner": true, "isWritable": true});
    let mut accounts = vec![me.clone()];
    for (i, a) in alt_addresses().into_iter().enumerate() {
        accounts.push(json!({"pubkey": a, "isSigner": false, "isWritable": i % 2 == 0}));
    }
    Json(json!({
        "tokenLedgerInstruction": null,
        "computeBudgetInstructions": [
            {"programId": "ComputeBudget111111111111111111111111111111", "accounts": [], "data": "AsBcAA=="}
        ],
        "setupInstructions": [
            {"programId": PROGRAM, "accounts": [me.clone()], "data": b64(&[1])}
        ],
        "swapInstruction": {"programId": PROGRAM, "accounts": accounts, "data": b64(&swap_data(amount, min_out))},
        "cleanupInstruction": {"programId": PROGRAM, "accounts": [me], "data": b64(&[2])},
        "otherInstructions": [],
        "addressLookupTableAddresses": [alt()],
    }))
    .into_response()
}

async fn price(
    State(sh): State<Shared>,
    Query(q): Query<HashMap<String, String>>,
) -> axum::response::Response {
    sh.price_calls.lock().unwrap().push(q.clone());
    if sh.failing.load(Ordering::Relaxed) {
        return (StatusCode::INTERNAL_SERVER_ERROR, "fake failure").into_response();
    }
    let price = sh.price_micro.load(Ordering::Relaxed) as f64 / 1e6;
    let set = sh.tokens.lock().unwrap().clone();
    let mut out = serde_json::Map::new();
    for id in q.get("ids").map(String::as_str).unwrap_or("").split(',') {
        let entry = if let Some(e) = set.get(id) {
            e.clone()
        } else if id == WSOL {
            json!({"usdPrice": price, "blockId": 348_004_023u64, "decimals": 9, "priceChange24h": 0.0})
        } else if id == USDC_MINT {
            json!({"usdPrice": 1.0, "blockId": 348_004_023u64, "decimals": 6, "priceChange24h": 0.0})
        } else {
            continue;
        };
        out.insert(id.to_string(), entry);
    }
    Json(Value::Object(out)).into_response()
}

async fn quote(
    State(sh): State<Shared>,
    Query(q): Query<HashMap<String, String>>,
) -> axum::response::Response {
    sh.calls.lock().unwrap().push(q.clone());
    if sh.failing.load(Ordering::Relaxed) {
        return (StatusCode::INTERNAL_SERVER_ERROR, "fake failure").into_response();
    }
    let (Some(inp), Some(out), Some(amount)) = (
        q.get("inputMint"),
        q.get("outputMint"),
        q.get("amount").and_then(|a| a.parse::<u64>().ok()),
    ) else {
        return (StatusCode::BAD_REQUEST, "missing parameters").into_response();
    };
    let slippage: u64 = q
        .get("slippageBps")
        .and_then(|s| s.parse().ok())
        .unwrap_or(50);
    let price = sh.price_micro.load(Ordering::Relaxed) as f64 / 1e6;
    let (out_amount, sol) = if inp == WSOL && out == USDC_MINT {
        (amount as f64 / 1e9 * price * 1e6, amount)
    } else if inp == USDC_MINT && out == WSOL {
        let lamports = amount as f64 / 1e6 / price * 1e9;
        (lamports, lamports as u64)
    } else {
        return (StatusCode::BAD_REQUEST, "the fake quotes SOL/USDC only").into_response();
    };
    let imp = impact(sol);
    let out_amount = (out_amount * (1.0 - imp)).floor() as u64;
    let min_out = out_amount - out_amount * slippage / 10_000;
    let slot = sh.slot.fetch_add(3, Ordering::Relaxed);
    axum::Json(json!({
        "inputMint": inp,
        "inAmount": amount.to_string(),
        "outputMint": out,
        "outAmount": out_amount.to_string(),
        "otherAmountThreshold": min_out.to_string(),
        "swapMode": "ExactIn",
        "slippageBps": slippage,
        "platformFee": null,
        "priceImpactPct": format!("{imp}"),
        "routePlan": [
            {"swapInfo": {"ammKey": "FakeAmm1111111111111111111111111111111111111", "label": "FakeAMM",
              "inputMint": inp, "outputMint": out, "inAmount": amount.to_string(), "outAmount": out_amount.to_string()},
             "percent": 100, "bps": 10000}
        ],
        "contextSlot": slot,
        "timeTaken": 0.001,
    }))
    .into_response()
}
