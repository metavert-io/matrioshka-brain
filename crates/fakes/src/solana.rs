//! A fake Solana node: JSON-RPC (POST /) and the subscription WebSocket
//! (GET /) on one port. Accounts live in memory; changing one bumps the slot
//! and notifies every connection subscribed to it, after a slot
//! notification, as a node does. Every call and subscription is counted so
//! tests can check what was asked.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::IntoResponse;
use axum::routing::post;
use base64::Engine as _;
use serde_json::{Value, json};
use tokio::sync::broadcast;

#[derive(Clone)]
struct Account {
    owner: String,
    data: Vec<u8>,
    /// None: a token account's rent (2,039,280).
    lamports: Option<u64>,
}

#[derive(Default)]
struct Inner {
    slot: u64,
    accounts: HashMap<String, Account>,
    signatures: HashMap<String, Vec<Value>>,
    transactions: HashMap<String, Value>,
    /// Signature statuses (`getSignatureStatuses`), set by tests or by
    /// landing sent transactions.
    statuses: HashMap<String, Value>,
    /// Transactions received by `sendTransaction` (base64), in order.
    sent: Vec<String>,
    /// Land every sent transaction at once, confirmed, and index it for
    /// `getTransaction`.
    auto_land: bool,
    /// `getLatestBlockhash` and `getBlockHeight`.
    blockhash: String,
    last_valid_block_height: u64,
    block_height: u64,
    /// `sendTransaction` answers this error while set.
    send_error: Option<String>,
    /// Token supplies (raw amounts) set by tests; others answer 10^15.
    supplies: HashMap<String, u64>,
    /// What `simulateTransaction` answers as its `value` (canned); unset:
    /// a success with no logs, events or accounts.
    simulation: Option<Value>,
    /// `getTokenLargestAccounts` per mint: (token account, raw amount).
    largest: HashMap<String, Vec<(String, u64)>>,
    /// `getBlockTime` per slot; others answer null.
    block_times: HashMap<u64, i64>,
    /// The next this many JSON-RPC requests answer HTTP 429.
    rate_limited: usize,
    calls: Vec<(String, Value)>,
    subscribed: Vec<String>,
    unsubscribed: usize,
    ws_connects: usize,
    ws_open: usize,
    next_sub: u64,
}

#[derive(Clone, Debug)]
enum Push {
    Slot(u64),
    Account {
        key: String,
        slot: u64,
        value: Value,
    },
    /// Every connection closes.
    Drop,
}

#[derive(Clone)]
struct Shared {
    inner: Arc<Mutex<Inner>>,
    push: broadcast::Sender<Push>,
}

pub struct FakeSolana {
    /// JSON-RPC address.
    pub url: String,
    /// WebSocket address.
    pub ws_url: String,
    sh: Shared,
    _server: crate::Server,
}

impl FakeSolana {
    pub fn start() -> FakeSolana {
        let sh = Shared {
            inner: Arc::new(Mutex::new(Inner {
                slot: 400_000_000,
                next_sub: 1000,
                blockhash: "EkSnNWid2cvwEVnVx9aBqawnmiCNiDgp3gUdkDPTKN1N".into(),
                block_height: 380_000_000,
                last_valid_block_height: 380_000_150,
                ..Default::default()
            })),
            push: broadcast::channel(4096).0,
        };
        let router = Router::new()
            .route("/", post(rpc_or_429).get(ws))
            // A sender's connection-warming ping (Helius answers "ok").
            .route("/ping", axum::routing::get(|| async { "ok" }))
            .with_state(sh.clone());
        let server = crate::serve(router);
        FakeSolana {
            url: format!("http://{}/", server.addr),
            ws_url: format!("ws://{}/", server.addr),
            sh,
            _server: server,
        }
    }

    pub fn slot(&self) -> u64 {
        self.sh.inner.lock().unwrap().slot
    }

    /// Sets a mint's supply for `getTokenSupply` (raw amount, 6 decimals).
    pub fn set_token_supply(&self, mint: &str, amount: u64) {
        self.sh
            .inner
            .lock()
            .unwrap()
            .supplies
            .insert(mint.into(), amount);
    }

    /// Sets an account, bumps the slot and notifies subscribers.
    pub fn set_account(&self, key: &str, owner: &str, data: Vec<u8>) {
        self.put_account(key, owner, data, None)
    }

    /// Sets an account holding `lamports`.
    pub fn set_account_lamports(&self, key: &str, owner: &str, data: Vec<u8>, lamports: u64) {
        self.put_account(key, owner, data, Some(lamports))
    }

    /// What `simulateTransaction` answers as its `value` from now on (the
    /// context is the node's): `err`, `logs`, `unitsConsumed`, `accounts`,
    /// `innerInstructions`.
    pub fn set_simulation(&self, value: Value) {
        self.sh.inner.lock().unwrap().simulation = Some(value);
    }

    /// What `getTokenLargestAccounts` answers for `mint`: (token account,
    /// raw amount), largest first.
    pub fn set_largest_accounts(&self, mint: &str, accounts: Vec<(String, u64)>) {
        self.sh
            .inner
            .lock()
            .unwrap()
            .largest
            .insert(mint.into(), accounts);
    }

    fn put_account(&self, key: &str, owner: &str, data: Vec<u8>, lamports: Option<u64>) {
        let (slot, value) = {
            let mut g = self.sh.inner.lock().unwrap();
            g.slot += 1;
            let a = Account {
                owner: owner.into(),
                data,
                lamports,
            };
            let v = account_json(&a);
            g.accounts.insert(key.into(), a);
            (g.slot, v)
        };
        let _ = self.sh.push.send(Push::Slot(slot));
        let _ = self.sh.push.send(Push::Account {
            key: key.into(),
            slot,
            value,
        });
    }

    /// Moves the chain back `n` slots, as a fork switch does: the next
    /// change is reported for an earlier slot than the last.
    pub fn rewind(&self, n: u64) {
        let mut g = self.sh.inner.lock().unwrap();
        g.slot = g.slot.saturating_sub(n + 1);
    }

    /// A token account holding `amount`.
    pub fn set_token_amount(&self, key: &str, amount: u64) {
        self.set_account(
            key,
            crate::fixtures::TOKEN_PROGRAM,
            crate::fixtures::token_account(amount),
        );
    }

    /// An SPL token account (the Token program's 165-byte layout) of
    /// `owner` holding `amount` of `mint`: what `getTokenAccountsByOwner`
    /// finds.
    pub fn set_token_account(&self, key: &str, mint: &str, owner: &str, amount: u64) {
        let mut d = vec![0u8; 165];
        let b58 = |s: &str| bs58::decode(s).into_vec().expect("base58 address");
        d[..32].copy_from_slice(&b58(mint));
        d[32..64].copy_from_slice(&b58(owner));
        d[64..72].copy_from_slice(&amount.to_le_bytes());
        d[108] = 1; // initialized
        self.set_account(key, crate::fixtures::TOKEN_PROGRAM, d);
    }

    /// Removes an account (closed), bumping the slot.
    pub fn remove_account(&self, key: &str) {
        let mut g = self.sh.inner.lock().unwrap();
        g.slot += 1;
        g.accounts.remove(key);
    }

    /// What `getSignaturesForAddress` returns for `address`.
    pub fn set_signatures(&self, address: &str, sigs: Vec<Value>) {
        self.sh
            .inner
            .lock()
            .unwrap()
            .signatures
            .insert(address.into(), sigs);
    }

    /// What `getTransaction` returns for `signature`.
    pub fn set_transaction(&self, signature: &str, tx: Value) {
        self.sh
            .inner
            .lock()
            .unwrap()
            .transactions
            .insert(signature.into(), tx);
    }

    /// What `getSignatureStatuses` reports for `signature`: landed at
    /// `slot` with `err` (null if it succeeded) at `confirmation`
    /// ("processed", "confirmed", "finalized").
    pub fn set_status(&self, signature: &str, slot: u64, err: Value, confirmation: &str) {
        self.sh.inner.lock().unwrap().statuses.insert(
            signature.into(),
            json!({ "slot": slot, "confirmations": null, "err": err,
                    "status": if err.is_null() { json!({"Ok": null}) } else { json!({"Err": err}) },
                    "confirmationStatus": confirmation }),
        );
    }

    /// Lands every transaction sent from now on (confirmed, no error) and
    /// indexes it for `getTransaction` (JSON encoding, built from its wire
    /// bytes: keys, header, instructions with base58 data, `meta.err` null,
    /// the slot and a block time), unless a test set one for its signature.
    /// Nothing is executed: tests that need effects run what `sent` returns
    /// in LiteSVM and publish them.
    pub fn set_auto_land(&self, on: bool) {
        self.sh.inner.lock().unwrap().auto_land = on;
    }

    /// What `getBlockTime` answers for `slot` (null until set).
    pub fn set_block_time(&self, slot: u64, unix_seconds: i64) {
        self.sh
            .inner
            .lock()
            .unwrap()
            .block_times
            .insert(slot, unix_seconds);
    }

    /// The next `n` JSON-RPC requests answer HTTP 429 Too Many Requests, as
    /// a rate-limited public RPC does (`getProgramAccounts` on mainnet).
    pub fn set_rate_limited(&self, n: usize) {
        self.sh.inner.lock().unwrap().rate_limited = n;
    }

    /// `sendTransaction` fails with `message` while set.
    pub fn set_send_error(&self, message: Option<&str>) {
        self.sh.inner.lock().unwrap().send_error = message.map(Into::into);
    }

    /// What `getLatestBlockhash` answers.
    pub fn set_blockhash(&self, blockhash: &str, last_valid_block_height: u64) {
        let mut g = self.sh.inner.lock().unwrap();
        g.blockhash = blockhash.into();
        g.last_valid_block_height = last_valid_block_height;
    }

    /// What `getBlockHeight` answers.
    pub fn set_block_height(&self, h: u64) {
        self.sh.inner.lock().unwrap().block_height = h;
    }

    /// The transactions `sendTransaction` received (base64), in order.
    pub fn sent(&self) -> Vec<String> {
        self.sh.inner.lock().unwrap().sent.clone()
    }

    /// Closes every WebSocket connection (a dropped stream).
    pub fn drop_connections(&self) {
        let _ = self.sh.push.send(Push::Drop);
    }

    /// Calls made to `method`, with their params.
    pub fn calls(&self, method: &str) -> Vec<Value> {
        self.sh
            .inner
            .lock()
            .unwrap()
            .calls
            .iter()
            .filter(|c| c.0 == method)
            .map(|c| c.1.clone())
            .collect()
    }

    /// Accounts subscribed to, in order, over every connection.
    pub fn subscribed(&self) -> Vec<String> {
        self.sh.inner.lock().unwrap().subscribed.clone()
    }

    pub fn unsubscribed(&self) -> usize {
        self.sh.inner.lock().unwrap().unsubscribed
    }

    /// WebSocket connections accepted so far.
    pub fn ws_connects(&self) -> usize {
        self.sh.inner.lock().unwrap().ws_connects
    }

    /// WebSocket connections open now.
    pub fn ws_open(&self) -> usize {
        self.sh.inner.lock().unwrap().ws_open
    }
}

/// The blockhash `getBlock` gives for any block: one whose last valid
/// height (its block height + 150) has long passed. `sendTransaction`
/// refuses transactions on it, as a cluster does ("Blockhash not found").
pub const EXPIRED_BLOCKHASH: &str = "4sGjMW1sUnHzSxGspuhpqLDx6wiyjNtZAMdL4VZHirAn";

/// A short-vec (compact-u16) at `b[i..]`: its value and length.
fn short_vec(b: &[u8], i: usize) -> Option<(usize, usize)> {
    let (mut v, mut n) = (0usize, 0usize);
    loop {
        let x = *b.get(i + n)? as usize;
        v |= (x & 0x7f) << (7 * n);
        n += 1;
        if x & 0x80 == 0 || n == 3 {
            return Some((v, n));
        }
    }
}

/// The recent blockhash of a base64 wire transaction (legacy or v0).
fn tx_blockhash(b64: &str) -> Option<String> {
    let b = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let (sigs, n) = short_vec(&b, 0)?;
    let mut i = n + 64 * sigs;
    if *b.get(i)? & 0x80 != 0 {
        i += 1; // the version byte
    }
    i += 3; // the header
    let (keys, n) = short_vec(&b, i)?;
    i += n + 32 * keys;
    Some(bs58::encode(b.get(i..i + 32)?).into_string())
}

fn read<'a>(b: &'a [u8], i: &mut usize, n: usize) -> Option<&'a [u8]> {
    let s = b.get(*i..*i + n)?;
    *i += n;
    Some(s)
}

fn read_short_vec(b: &[u8], i: &mut usize) -> Option<usize> {
    let (v, n) = short_vec(b, *i)?;
    *i += n;
    Some(v)
}

/// A base64 wire transaction (legacy or v0) as `getTransaction` describes
/// it in its JSON encoding, landed at `slot` without error.
pub fn transaction_json(b64: &str, slot: u64, block_time: i64) -> Option<Value> {
    let b = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let b58 = |x: &[u8]| bs58::encode(x).into_string();
    let mut i = 0;
    let nsig = read_short_vec(&b, &mut i)?;
    let signatures: Vec<String> = (0..nsig)
        .map(|_| read(&b, &mut i, 64).map(b58))
        .collect::<Option<_>>()?;
    let version = if *b.get(i)? & 0x80 != 0 {
        let v = b[i] & 0x7f;
        i += 1;
        Some(v)
    } else {
        None
    };
    let h = read(&b, &mut i, 3)?.to_vec();
    let nkeys = read_short_vec(&b, &mut i)?;
    let keys: Vec<String> = (0..nkeys)
        .map(|_| read(&b, &mut i, 32).map(b58))
        .collect::<Option<_>>()?;
    let blockhash = b58(read(&b, &mut i, 32)?);
    let nix = read_short_vec(&b, &mut i)?;
    let mut instructions = vec![];
    for _ in 0..nix {
        let program = *read(&b, &mut i, 1)?.first()?;
        let na = read_short_vec(&b, &mut i)?;
        let accounts = read(&b, &mut i, na)?.to_vec();
        let nd = read_short_vec(&b, &mut i)?;
        let data = b58(read(&b, &mut i, nd)?);
        instructions.push(json!({ "programIdIndex": program, "accounts": accounts,
                                   "data": data, "stackHeight": null }));
    }
    let mut message = json!({
        "header": { "numRequiredSignatures": h[0], "numReadonlySignedAccounts": h[1],
                    "numReadonlyUnsignedAccounts": h[2] },
        "accountKeys": keys,
        "recentBlockhash": blockhash,
        "instructions": instructions,
    });
    let mut lookups = vec![];
    if version.is_some() {
        let nl = read_short_vec(&b, &mut i)?;
        for _ in 0..nl {
            let key = b58(read(&b, &mut i, 32)?);
            let nw = read_short_vec(&b, &mut i)?;
            let w = read(&b, &mut i, nw)?.to_vec();
            let nr = read_short_vec(&b, &mut i)?;
            let r = read(&b, &mut i, nr)?.to_vec();
            lookups.push(json!({ "accountKey": key, "writableIndexes": w, "readonlyIndexes": r }));
        }
        message["addressTableLookups"] = json!(lookups);
    }
    Some(json!({
        "slot": slot,
        "blockTime": block_time,
        "version": version.map_or(json!("legacy"), |v| json!(v)),
        "transaction": { "signatures": signatures, "message": message },
        "meta": {
            "err": null, "status": { "Ok": null }, "fee": 5000 * nsig as u64,
            "preBalances": [], "postBalances": [], "innerInstructions": [],
            "logMessages": [], "preTokenBalances": [], "postTokenBalances": [],
            "loadedAddresses": { "writable": [], "readonly": [] },
            "computeUnitsConsumed": 0,
        },
    }))
}

/// The JSON-RPC error a node answers `getTransaction` with when the
/// transaction's version is newer than the request's
/// `maxSupportedTransactionVersion` (`config`, the call's second
/// parameter), or when it is versioned and the request names none; `None`
/// when it would return the transaction (a legacy one, or not found). The
/// rule and the words are `mb_types::tx_version_refusal`'s, shared with the
/// community's scripted reader.
pub fn version_refusal(tx: &Value, config: &Value) -> Option<Value> {
    let (code, message) = mb_types::tx_version_refusal(
        tx["version"].as_u64(),
        config["maxSupportedTransactionVersion"].as_u64(),
    )?;
    Some(json!({"code": code, "message": message}))
}

/// The first signature of a base64 wire transaction (a short-vec count,
/// then 64-byte signatures), base58.
fn first_signature(b64: &str) -> Option<String> {
    let b = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let n = *b.first()?;
    if n == 0 || n >= 0x80 {
        return None;
    }
    Some(bs58::encode(b.get(1..65)?).into_string())
}

fn account_json(a: &Account) -> Value {
    json!({
        "data": [base64::engine::general_purpose::STANDARD.encode(&a.data), "base64"],
        "executable": false,
        "lamports": a.lamports.unwrap_or(2_039_280),
        "owner": a.owner,
        "rentEpoch": u64::MAX,
        "space": a.data.len(),
    })
}

/// HTTP 429 while `set_rate_limited` has requests left (counted, not
/// recorded as calls), else the JSON-RPC answer.
async fn rpc_or_429(State(sh): State<Shared>, body: String) -> axum::response::Response {
    {
        let mut g = sh.inner.lock().unwrap();
        if g.rate_limited > 0 {
            g.rate_limited -= 1;
            return (
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                "Too many requests",
            )
                .into_response();
        }
    }
    rpc(State(sh), body).await.into_response()
}

/// A `getProgramAccounts` filter: `dataSize`, or `memcmp` with base58
/// bytes (or `"encoding": "base64"`).
fn filter_matches(f: &Value, data: &[u8]) -> bool {
    if let Some(n) = f["dataSize"].as_u64() {
        return data.len() as u64 == n;
    }
    let m = &f["memcmp"];
    let (Some(off), Some(b)) = (m["offset"].as_u64(), m["bytes"].as_str()) else {
        return false;
    };
    let bytes = if m["encoding"] == "base64" {
        base64::engine::general_purpose::STANDARD.decode(b).ok()
    } else {
        bs58::decode(b).into_vec().ok()
    };
    let off = off as usize;
    bytes.is_some_and(|b| data.get(off..off + b.len()) == Some(&b[..]))
}

async fn rpc(State(sh): State<Shared>, body: String) -> impl IntoResponse {
    let Ok(req) = serde_json::from_str::<Value>(&body) else {
        return axum::Json(json!({"jsonrpc": "2.0", "id": null,
            "error": {"code": -32700, "message": "parse error"}}));
    };
    let method = req["method"].as_str().unwrap_or("").to_string();
    let params = req["params"].clone();
    let mut g = sh.inner.lock().unwrap();
    g.calls.push((method.clone(), params.clone()));
    let slot = g.slot;
    let ctx = json!({ "slot": slot, "apiVersion": "2.3.0" });
    let acct = |k: &Value| {
        k.as_str()
            .and_then(|k| g.accounts.get(k))
            .map_or(Value::Null, account_json)
    };
    let result = match method.as_str() {
        "getSlot" => json!(slot),
        "getAccountInfo" => json!({ "context": ctx, "value": acct(&params[0]) }),
        "getMultipleAccounts" => {
            let v: Vec<Value> = params[0]
                .as_array()
                .into_iter()
                .flatten()
                .map(acct)
                .collect();
            json!({ "context": ctx, "value": v })
        }
        // Token accounts by their owner field (bytes 32..64), for one
        // token program (`programId`) or one mint; base64 like the rest.
        "getTokenAccountsByOwner" => {
            let owner = params[0]
                .as_str()
                .and_then(|o| bs58::decode(o).into_vec().ok());
            let program = params[1]["programId"].as_str();
            let mint = params[1]["mint"]
                .as_str()
                .and_then(|m| bs58::decode(m).into_vec().ok());
            let mut v: Vec<(String, Value)> = g
                .accounts
                .iter()
                .filter(|(_, a)| a.data.len() >= 165)
                .filter(|(_, a)| owner.as_deref() == Some(&a.data[32..64]))
                .filter(|(_, a)| program.is_none_or(|p| p == a.owner))
                .filter(|(_, a)| mint.as_deref().is_none_or(|m| m == &a.data[..32]))
                .map(|(k, a)| (k.clone(), account_json(a)))
                .collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            let v: Vec<Value> = v
                .into_iter()
                .map(|(k, a)| json!({ "pubkey": k, "account": a }))
                .collect();
            json!({ "context": ctx, "value": v })
        }
        // Accounts owned by a program that pass every filter, base64;
        // `withContext` wraps them with the slot as a node does.
        "getProgramAccounts" => {
            let program = params[0].as_str().unwrap_or_default();
            let filters = params[1]["filters"].as_array().cloned().unwrap_or_default();
            let mut v: Vec<(String, Value)> = g
                .accounts
                .iter()
                .filter(|(_, a)| a.owner == program)
                .filter(|(_, a)| filters.iter().all(|f| filter_matches(f, &a.data)))
                .map(|(k, a)| (k.clone(), account_json(a)))
                .collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            let v: Vec<Value> = v
                .into_iter()
                .map(|(k, a)| json!({ "pubkey": k, "account": a }))
                .collect();
            if params[1]["withContext"] == json!(true) {
                json!({ "context": ctx, "value": v })
            } else {
                json!(v)
            }
        }
        "getRecentPrioritizationFees" => json!([
            { "slot": slot - 1, "prioritizationFee": 1000 },
            { "slot": slot, "prioritizationFee": 50_000 },
        ]),
        "getRecentPerformanceSamples" => json!([
            { "slot": slot, "numSlots": 150, "numTransactions": 240_000, "samplePeriodSecs": 60 }
        ]),
        "getSignaturesForAddress" => json!(
            params[0]
                .as_str()
                .and_then(|a| g.signatures.get(a))
                .cloned()
                .unwrap_or_default()
        ),
        // As a node: a versioned transaction newer than the request's
        // `maxSupportedTransactionVersion` (or any, without one) is refused.
        "getTransaction" => {
            let tx = params[0]
                .as_str()
                .and_then(|s| g.transactions.get(s))
                .cloned()
                .unwrap_or(Value::Null);
            if let Some(e) = version_refusal(&tx, &params[1]) {
                return axum::Json(json!({"jsonrpc": "2.0", "id": req["id"], "error": e}));
            }
            tx
        }
        "sendTransaction" => {
            if let Some(e) = g.send_error.clone() {
                return axum::Json(json!({"jsonrpc": "2.0", "id": req["id"],
                    "error": {"code": -32002, "message": e}}));
            }
            let Some(sig) = params[0].as_str().and_then(first_signature) else {
                return axum::Json(json!({"jsonrpc": "2.0", "id": req["id"],
                    "error": {"code": -32602, "message": "invalid transaction"}}));
            };
            if params[0].as_str().and_then(tx_blockhash).as_deref() == Some(EXPIRED_BLOCKHASH) {
                return axum::Json(json!({"jsonrpc": "2.0", "id": req["id"],
                    "error": {"code": -32002, "message": "Transaction simulation failed: Blockhash not found"}}));
            }
            g.sent
                .push(params[0].as_str().unwrap_or_default().to_string());
            if g.auto_land {
                g.statuses.insert(
                    sig.clone(),
                    json!({ "slot": slot, "confirmations": 0, "err": null,
                            "status": {"Ok": null}, "confirmationStatus": "confirmed" }),
                );
                if !g.transactions.contains_key(&sig) {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_secs() as i64);
                    if let Some(t) = params[0]
                        .as_str()
                        .and_then(|t| transaction_json(t, slot, now))
                    {
                        g.transactions.insert(sig.clone(), t);
                    }
                }
            }
            json!(sig)
        }
        "getSignatureStatuses" => {
            let v: Vec<Value> = params[0]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| {
                    s.as_str()
                        .and_then(|s| g.statuses.get(s))
                        .cloned()
                        .unwrap_or(Value::Null)
                })
                .collect();
            json!({ "context": ctx, "value": v })
        }
        "getLatestBlockhash" => json!({ "context": ctx, "value": {
            "blockhash": g.blockhash, "lastValidBlockHeight": g.last_valid_block_height } }),
        "getBlockHeight" => json!(g.block_height),
        "getBlockTime" => params[0]
            .as_u64()
            .and_then(|s| g.block_times.get(&s))
            .map_or(Value::Null, |t| json!(t)),
        // Any block: an old one, its blockhash long expired.
        "getBlock" => json!({
            "blockhash": EXPIRED_BLOCKHASH,
            "blockHeight": g.block_height.saturating_sub(400),
            "parentSlot": params[0].as_u64().unwrap_or(1).saturating_sub(1),
        }),
        // The faucet: credits a system account at once.
        "requestAirdrop" => {
            let key = params[0].as_str().unwrap_or_default().to_string();
            let add = params[1].as_u64().unwrap_or(0);
            let a = g.accounts.entry(key).or_insert_with(|| Account {
                owner: "11111111111111111111111111111111".into(),
                data: vec![],
                lamports: Some(0),
            });
            a.lamports = Some(a.lamports.unwrap_or(0) + add);
            json!(
                "airdrop1111111111111111111111111111111111111111111111111111111111111111111111111111"
            )
        }
        // An account's lamports (`set_account_lamports`, the faucet); 0
        // for one the node doesn't hold.
        "getBalance" => json!({ "context": ctx, "value": params[0]
            .as_str()
            .and_then(|k| g.accounts.get(k))
            .and_then(|a| a.lamports)
            .unwrap_or(0) }),
        "getHealth" => json!("ok"),
        "simulateTransaction" => {
            if params[0]
                .as_str()
                .and_then(|t| base64::engine::general_purpose::STANDARD.decode(t).ok())
                .is_none()
            {
                return axum::Json(json!({"jsonrpc": "2.0", "id": req["id"],
                    "error": {"code": -32602, "message": "invalid transaction"}}));
            }
            let n = params[1]["accounts"]["addresses"]
                .as_array()
                .map_or(0, |a| a.len());
            let value = g.simulation.clone().unwrap_or_else(|| {
                json!({ "err": null, "logs": [], "unitsConsumed": 0,
                        "accounts": vec![Value::Null; n], "innerInstructions": [] })
            });
            json!({ "context": ctx, "value": value })
        }
        "getTokenLargestAccounts" => {
            let v: Vec<Value> = params[0]
                .as_str()
                .and_then(|m| g.largest.get(m))
                .into_iter()
                .flatten()
                .map(|(a, n)| {
                    json!({ "address": a, "amount": n.to_string(), "decimals": 6,
                    "uiAmount": *n as f64 / 1e6, "uiAmountString": (*n as f64 / 1e6).to_string() })
                })
                .collect();
            json!({ "context": ctx, "value": v })
        }
        "getTokenSupply" => {
            let amount = params[0]
                .as_str()
                .and_then(|m| g.supplies.get(m).copied())
                .unwrap_or(1_000_000_000_000_000);
            let ui = amount as f64 / 1e6;
            json!({ "context": ctx, "value": {
                "amount": amount.to_string(), "decimals": 6,
                "uiAmount": ui, "uiAmountString": ui.to_string() } })
        }
        _ => {
            return axum::Json(json!({"jsonrpc": "2.0", "id": req["id"],
                "error": {"code": -32601, "message": "Method not found"}}));
        }
    };
    axum::Json(json!({ "jsonrpc": "2.0", "id": req["id"], "result": result }))
}

async fn ws(State(sh): State<Shared>, up: WebSocketUpgrade) -> impl IntoResponse {
    up.on_upgrade(move |s| conn(s, sh))
}

async fn conn(mut sock: WebSocket, sh: Shared) {
    let mut rx = sh.push.subscribe();
    {
        let mut g = sh.inner.lock().unwrap();
        g.ws_connects += 1;
        g.ws_open += 1;
    }
    // account → subscription id, on this connection
    let mut subs: HashMap<String, u64> = HashMap::new();
    let mut slot_sub: Option<u64> = None;
    loop {
        tokio::select! {
            m = sock.recv() => {
                let t = match m {
                    Some(Ok(Message::Text(t))) => t,
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => continue,
                };
                let Ok(req) = serde_json::from_str::<Value>(&t) else { continue };
                let id = req["id"].clone();
                let reply = {
                    let mut g = sh.inner.lock().unwrap();
                    match req["method"].as_str() {
                        Some("accountSubscribe") => {
                            let key = req["params"][0].as_str().unwrap_or("").to_string();
                            g.next_sub += 1;
                            let sub = g.next_sub;
                            g.subscribed.push(key.clone());
                            subs.insert(key, sub);
                            json!({ "jsonrpc": "2.0", "id": id, "result": sub })
                        }
                        Some("slotSubscribe") => {
                            g.next_sub += 1;
                            slot_sub = Some(g.next_sub);
                            json!({ "jsonrpc": "2.0", "id": id, "result": g.next_sub })
                        }
                        Some("accountUnsubscribe") => {
                            let sub = req["params"][0].as_u64();
                            subs.retain(|_, s| Some(*s) != sub);
                            g.unsubscribed += 1;
                            json!({ "jsonrpc": "2.0", "id": id, "result": true })
                        }
                        _ => json!({ "jsonrpc": "2.0", "id": id,
                            "error": { "code": -32601, "message": "Method not found" } }),
                    }
                };
                if sock.send(Message::Text(reply.to_string().into())).await.is_err() {
                    break;
                }
            }
            p = rx.recv() => {
                let msg = match p {
                    Ok(Push::Slot(s)) => slot_sub.map(|sub| json!({
                        "jsonrpc": "2.0", "method": "slotNotification",
                        "params": { "result": { "parent": s - 1, "root": s - 32, "slot": s }, "subscription": sub }
                    })),
                    Ok(Push::Account { key, slot, value }) => subs.get(&key).map(|sub| json!({
                        "jsonrpc": "2.0", "method": "accountNotification",
                        "params": { "result": { "context": { "slot": slot }, "value": value }, "subscription": sub }
                    })),
                    Ok(Push::Drop) | Err(broadcast::error::RecvError::Closed) => break,
                    Err(broadcast::error::RecvError::Lagged(_)) => None,
                };
                if let Some(m) = msg
                    && sock.send(Message::Text(m.to_string().into())).await.is_err()
                {
                    break;
                }
            }
        }
    }
    sh.inner.lock().unwrap().ws_open -= 1;
}

#[cfg(test)]
mod version_tests {
    use super::*;

    /// What mainnet answered on 20 Dec 2026 for a version-1 transaction
    /// asked for with `maxSupportedTransactionVersion` 0.
    #[test]
    fn versions_newer_than_asked_for_are_refused_as_a_node_does() {
        let v1 = crate::fixtures::v1_transaction();
        let e = version_refusal(&v1, &json!({"maxSupportedTransactionVersion": 0})).unwrap();
        assert_eq!(e["code"], -32015);
        assert_eq!(
            e["message"],
            "Transaction version (1) is not supported by the requesting client. Please try the request again with the following configuration parameter: \"maxSupportedTransactionVersion\": 1"
        );
        assert!(version_refusal(&v1, &json!({"encoding": "json"})).is_some());
        assert!(version_refusal(&v1, &json!({"maxSupportedTransactionVersion": 1})).is_none());
        let v0 = json!({"version": 0});
        assert!(version_refusal(&v0, &json!({"maxSupportedTransactionVersion": 0})).is_none());
        assert!(version_refusal(&v0, &Value::Null).is_some());
        for found in [json!({"version": "legacy"}), json!({}), Value::Null] {
            assert!(version_refusal(&found, &Value::Null).is_none());
        }
    }

    /// The node over HTTP: refused below version 1, returned at 1.
    #[tokio::test]
    async fn the_fake_node_refuses_a_v1_transaction_asked_for_as_v0() {
        let n = FakeSolana::start();
        let sig = crate::fixtures::V1_SIGNATURE;
        n.set_transaction(sig, crate::fixtures::v1_transaction());
        let ask = |max: u8| {
            let url = n.url.clone();
            async move {
                reqwest::Client::new()
                    .post(url)
                    .json(&json!({"jsonrpc": "2.0", "id": 1, "method": "getTransaction",
                        "params": [sig, {"encoding": "json", "maxSupportedTransactionVersion": max}]}))
                    .send()
                    .await
                    .unwrap()
                    .json::<Value>()
                    .await
                    .unwrap()
            }
        };
        let r = ask(0).await;
        assert_eq!(r["error"]["code"], -32015);
        assert!(r["result"].is_null());
        let r = ask(mb_types::MAX_TX_VERSION).await;
        assert!(r.get("error").is_none());
        assert_eq!(r["result"]["version"], 1);
        assert_eq!(r["result"]["slot"], crate::fixtures::V1_SLOT);
    }
}
