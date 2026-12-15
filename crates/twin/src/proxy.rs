//! A fault-injecting Solana RPC proxy: JSON-RPC over HTTP (`POST /`) and
//! the subscription WebSocket (`GET /`, upgraded) on one localhost port,
//! forwarding to a node (the twin's Surfpool, or any RPC URL) and breaking
//! things on purpose:
//!
//! - **drop sends:** `sendTransaction` answers with the transaction's
//!   signature, as a node that accepted it would, but never forwards it;
//! - **delay confirmations:** a landed signature reads as unknown in
//!   `getSignatureStatuses`, and its `signatureNotification` is held, until
//!   `confirm_delay_ms` after the proxy first saw it land;
//! - **expire blockhashes:** `getLatestBlockhash` returns a blockhash the
//!   node never issued (with a last valid height already passed), so a
//!   transaction signed with it is refused as "blockhash not found";
//! - **stale reads:** account and balance reads return the previous answer
//!   the proxy passed through for the same request;
//! - **cut the stream:** WebSocket connections close after a number of
//!   notifications, or whenever a test calls [`ProxyHandle::cut_streams`];
//! - **hold sends:** a [`SendHook`] (the [`crate::sandwich`] bot) sees each
//!   transaction before it is forwarded and acts around it.
//!
//! Every decision is a function of the seed, the fault kind and how many
//! times that kind has been asked, so a scenario replays the same faults
//! for the same seed. Every injected fault is logged for tests to check.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use axum::Router;
use axum::extract::ws::{Message as AxMsg, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use base64::Engine as _;
use futures_util::future::BoxFuture;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tokio_tungstenite::tungstenite::Message as TMsg;

/// How often a fault fires, decided per occurrence (the n-th time the
/// proxy could inject it, counting from 0).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rate {
    #[default]
    Never,
    Always,
    /// The first n occurrences.
    First(u64),
    /// Occurrences n-1, 2n-1, … (every n-th).
    Every(u64),
    /// Each occurrence with this probability, from the seed.
    Probability(f64),
}

/// The fault kinds, also the salt of each kind's decisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    DropSend,
    DelayConfirmation,
    ExpireBlockhash,
    StaleRead,
    CutStream,
    HoldSend,
}

/// SplitMix64: a fixed, portable mixer (results never change with a
/// dependency's version).
pub fn splitmix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Rate {
    pub fn fires(&self, seed: u64, kind: Kind, n: u64) -> bool {
        match *self {
            Rate::Never => false,
            Rate::Always => true,
            Rate::First(k) => n < k,
            Rate::Every(k) => k > 0 && (n + 1).is_multiple_of(k),
            Rate::Probability(p) => {
                let r = splitmix64(
                    seed ^ splitmix64(kind as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ n,
                );
                ((r >> 11) as f64 / (1u64 << 53) as f64) < p
            }
        }
    }
}

/// What the proxy breaks. Changeable while it runs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Faults {
    pub seed: u64,
    pub drop_send: Rate,
    pub expire_blockhash: Rate,
    /// How long a landed signature stays hidden; 0 for none.
    pub confirm_delay_ms: u64,
    pub stale_reads: Rate,
    /// Close each WebSocket connection after this many notifications.
    pub cut_ws_after: Option<u64>,
}

/// One injected fault.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Injected {
    pub kind: Kind,
    /// The occurrence it fired on (per kind).
    pub n: u64,
    pub detail: String,
}

/// Sees every transaction the proxy is about to forward. `before` runs
/// first and returns whether it acted; if so, `after` runs (in its own
/// task) once the transaction has been forwarded.
pub trait SendHook: Send + Sync {
    fn before(&self, tx: Vec<u8>) -> BoxFuture<'static, bool>;
    fn after(&self, tx: Vec<u8>, signature: String) -> BoxFuture<'static, ()>;
}

#[derive(Default)]
struct Inner {
    faults: Faults,
    seen: HashMap<Kind, u64>,
    log: Vec<Injected>,
    /// When the proxy first saw each signature landed.
    landed: HashMap<String, Instant>,
    delayed_logged: HashSet<String>,
    /// The last fresh answer to each read.
    reads: HashMap<String, Value>,
    /// Calls received, by method.
    calls: BTreeMap<String, u64>,
    /// Calls forwarded upstream, by method.
    upstream: BTreeMap<String, u64>,
    ws_connects: u64,
    hook: Option<Arc<dyn SendHook>>,
}

impl Inner {
    /// Whether the next occurrence of `kind` fires under `rate`; counts it.
    fn decide(&mut self, kind: Kind, rate: &Rate) -> Option<u64> {
        let n = self.seen.entry(kind).or_insert(0);
        let k = *n;
        *n += 1;
        rate.fires(self.faults.seed, kind, k).then_some(k)
    }

    fn record(&mut self, kind: Kind, n: u64, detail: impl Into<String>) {
        self.log.push(Injected {
            kind,
            n,
            detail: detail.into(),
        });
    }
}

#[derive(Clone)]
struct Shared {
    inner: Arc<Mutex<Inner>>,
    upstream: String,
    upstream_ws: Option<String>,
    http: reqwest::Client,
    cut: broadcast::Sender<()>,
}

/// The running proxy. Dropping it stops the server.
pub struct ProxyHandle {
    pub addr: SocketAddr,
    shared: Shared,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for ProxyHandle {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl ProxyHandle {
    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn ws_url(&self) -> String {
        format!("ws://{}", self.addr)
    }

    pub fn set_faults(&self, f: Faults) {
        self.shared.inner.lock().unwrap().faults = f;
    }

    pub fn faults(&self) -> Faults {
        self.shared.inner.lock().unwrap().faults.clone()
    }

    pub fn set_hook(&self, h: Option<Arc<dyn SendHook>>) {
        self.shared.inner.lock().unwrap().hook = h;
    }

    /// Every fault injected so far.
    pub fn log(&self) -> Vec<Injected> {
        self.shared.inner.lock().unwrap().log.clone()
    }

    pub fn injected(&self, kind: Kind) -> usize {
        self.log().iter().filter(|i| i.kind == kind).count()
    }

    /// Calls received, by method.
    pub fn calls(&self) -> BTreeMap<String, u64> {
        self.shared.inner.lock().unwrap().calls.clone()
    }

    /// Calls forwarded upstream, by method (what a metered upstream would
    /// charge for).
    pub fn upstream_calls(&self) -> BTreeMap<String, u64> {
        self.shared.inner.lock().unwrap().upstream.clone()
    }

    pub fn ws_connects(&self) -> u64 {
        self.shared.inner.lock().unwrap().ws_connects
    }

    /// Closes every open WebSocket connection now.
    pub fn cut_streams(&self) {
        let _ = self.shared.cut.send(());
        let mut g = self.shared.inner.lock().unwrap();
        let n = g.seen.get(&Kind::CutStream).copied().unwrap_or(0);
        g.seen.insert(Kind::CutStream, n + 1);
        g.record(Kind::CutStream, n, "cut on request");
    }
}

/// Starts the proxy on `127.0.0.1:port` (0 for any free port) in front of
/// `upstream` (HTTP) and `upstream_ws` (WebSocket; `None` refuses
/// upgrades). The upstream URL is never logged.
pub async fn start(
    upstream: impl Into<String>,
    upstream_ws: Option<String>,
    faults: Faults,
    port: u16,
) -> Result<ProxyHandle> {
    let (cut, _) = broadcast::channel(16);
    let shared = Shared {
        inner: Arc::new(Mutex::new(Inner {
            faults,
            ..Default::default()
        })),
        upstream: upstream.into(),
        upstream_ws,
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            .build()?,
        cut,
    };
    let app = Router::new()
        .route("/", post(rpc).get(ws))
        .with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let addr = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok(ProxyHandle { addr, shared, task })
}

async fn forward(s: &Shared, body: &Value) -> Result<Value, String> {
    {
        let mut g = s.inner.lock().unwrap();
        let methods: Vec<String> = match body {
            Value::Array(a) => a.iter().map(method_of).collect(),
            b => vec![method_of(b)],
        };
        for m in methods {
            *g.upstream.entry(m).or_insert(0) += 1;
        }
    }
    let r = s
        .http
        .post(&s.upstream)
        .json(body)
        .send()
        .await
        .map_err(|e| format!("upstream: {}", e.without_url()))?;
    r.json()
        .await
        .map_err(|e| format!("upstream: {}", e.without_url()))
}

fn method_of(v: &Value) -> String {
    v["method"].as_str().unwrap_or("?").to_string()
}

fn error(id: &Value, msg: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": msg}})
}

/// The raw bytes of a `sendTransaction` request's transaction.
pub fn send_tx_bytes(params: &Value) -> Option<Vec<u8>> {
    let s = params[0].as_str()?;
    match params[1]["encoding"].as_str() {
        Some("base64") => base64::engine::general_purpose::STANDARD.decode(s).ok(),
        _ => bs58::decode(s).into_vec().ok(),
    }
}

/// The first signature of a wire-format transaction, base58.
pub fn first_signature(tx: &[u8]) -> Option<String> {
    // A compact-u16 signature count below 128 is one byte.
    if *tx.first()? == 0 || *tx.first()? >= 0x80 {
        return None;
    }
    Some(bs58::encode(tx.get(1..65)?).into_string())
}

/// A blockhash the node never issued, from the seed and the occurrence.
pub fn stale_blockhash(seed: u64, n: u64) -> String {
    let mut b = [0u8; 32];
    for (i, c) in b.chunks_mut(8).enumerate() {
        c.copy_from_slice(&splitmix64(seed ^ (n << 8) ^ i as u64 ^ 0x5EED).to_le_bytes());
    }
    bs58::encode(b).into_string()
}

const READS: [&str; 5] = [
    "getAccountInfo",
    "getMultipleAccounts",
    "getBalance",
    "getTokenAccountBalance",
    "getProgramAccounts",
];

async fn rpc(State(s): State<Shared>, body: axum::body::Bytes) -> Response {
    let Ok(req) = serde_json::from_slice::<Value>(&body) else {
        return axum::Json(error(&Value::Null, "parse error")).into_response();
    };
    if req.is_array() {
        // Batches pass through untouched.
        let r = forward(&s, &req)
            .await
            .unwrap_or_else(|e| error(&Value::Null, &e));
        return axum::Json(r).into_response();
    }
    axum::Json(handle(&s, req).await).into_response()
}

async fn handle(s: &Shared, req: Value) -> Value {
    let id = req["id"].clone();
    let method = method_of(&req);
    let params = req["params"].clone();
    *s.inner
        .lock()
        .unwrap()
        .calls
        .entry(method.clone())
        .or_insert(0) += 1;
    match method.as_str() {
        "sendTransaction" => {
            let Some(tx) = send_tx_bytes(&params) else {
                return forward(s, &req).await.unwrap_or_else(|e| error(&id, &e));
            };
            let sig = first_signature(&tx).unwrap_or_default();
            let (dropped, hook) = {
                let mut g = s.inner.lock().unwrap();
                let rate = g.faults.drop_send.clone();
                let d = g.decide(Kind::DropSend, &rate);
                if let Some(n) = d {
                    g.record(Kind::DropSend, n, sig.clone());
                }
                (d.is_some(), g.hook.clone())
            };
            if dropped {
                return json!({"jsonrpc": "2.0", "id": id, "result": sig});
            }
            let acted = match &hook {
                Some(h) => h.before(tx.clone()).await,
                None => false,
            };
            if acted {
                let mut g = s.inner.lock().unwrap();
                let n = g.seen.entry(Kind::HoldSend).or_insert(0);
                let k = *n;
                *n += 1;
                g.record(Kind::HoldSend, k, sig.clone());
            }
            let r = forward(s, &req).await.unwrap_or_else(|e| error(&id, &e));
            if let (true, Some(h), Some(sig)) = (acted, hook, r["result"].as_str()) {
                tokio::spawn(h.after(tx, sig.to_string()));
            }
            r
        }
        "getLatestBlockhash" => {
            let mut r = forward(s, &req).await.unwrap_or_else(|e| error(&id, &e));
            let mut g = s.inner.lock().unwrap();
            let rate = g.faults.expire_blockhash.clone();
            if r["result"]["value"].is_object()
                && let Some(n) = g.decide(Kind::ExpireBlockhash, &rate)
            {
                let h = stale_blockhash(g.faults.seed, n);
                let v = &mut r["result"]["value"];
                let lv = v["lastValidBlockHeight"].as_u64().unwrap_or(0);
                v["blockhash"] = json!(h);
                v["lastValidBlockHeight"] = json!(lv.saturating_sub(300));
                g.record(Kind::ExpireBlockhash, n, h);
            }
            r
        }
        "getSignatureStatuses" => {
            let mut r = forward(s, &req).await.unwrap_or_else(|e| error(&id, &e));
            let mut g = s.inner.lock().unwrap();
            let delay = Duration::from_millis(g.faults.confirm_delay_ms);
            let sigs: Vec<String> = params[0]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|x| x.as_str().unwrap_or("").to_string())
                        .collect()
                })
                .unwrap_or_default();
            if let Some(vals) = r["result"]["value"].as_array_mut() {
                for (v, sig) in vals.iter_mut().zip(sigs) {
                    if v.is_null() {
                        continue;
                    }
                    let first = *g.landed.entry(sig.clone()).or_insert_with(Instant::now);
                    if first.elapsed() < delay {
                        *v = Value::Null;
                        if g.delayed_logged.insert(sig.clone()) {
                            let n = g.seen.entry(Kind::DelayConfirmation).or_insert(0);
                            let k = *n;
                            *n += 1;
                            g.record(Kind::DelayConfirmation, k, sig);
                        }
                    }
                }
            }
            r
        }
        m if READS.contains(&m) => {
            let key = format!("{m}{params}");
            {
                let mut g = s.inner.lock().unwrap();
                let rate = g.faults.stale_reads.clone();
                if g.reads.contains_key(&key)
                    && let Some(n) = g.decide(Kind::StaleRead, &rate)
                {
                    let mut old = g.reads[&key].clone();
                    old["id"] = id.clone();
                    g.record(Kind::StaleRead, n, key);
                    return old;
                }
            }
            let r = forward(s, &req).await.unwrap_or_else(|e| error(&id, &e));
            if r.get("result").is_some() {
                s.inner.lock().unwrap().reads.insert(key, r.clone());
            }
            r
        }
        _ => forward(s, &req).await.unwrap_or_else(|e| error(&id, &e)),
    }
}

/// An optional WebSocket upgrade: plain POSTs and GETs without one still
/// reach the handler.
struct MaybeWs(Option<WebSocketUpgrade>);

impl<S: Send + Sync> FromRequestParts<S> for MaybeWs {
    type Rejection = std::convert::Infallible;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        Ok(MaybeWs(
            WebSocketUpgrade::from_request_parts(parts, state)
                .await
                .ok(),
        ))
    }
}

async fn ws(State(s): State<Shared>, MaybeWs(up): MaybeWs) -> Response {
    let Some(up) = up else {
        return (axum::http::StatusCode::OK, "mb-twin proxy").into_response();
    };
    let Some(target) = s.upstream_ws.clone() else {
        return (axum::http::StatusCode::NOT_FOUND, "no upstream WebSocket").into_response();
    };
    up.on_upgrade(move |sock| bridge(s, sock, target))
}

async fn bridge(s: Shared, client: WebSocket, target: String) {
    s.inner.lock().unwrap().ws_connects += 1;
    let Ok((upstream, _)) = tokio_tungstenite::connect_async(target.as_str()).await else {
        return;
    };
    let (mut c_tx, mut c_rx) = client.split();
    let (mut u_tx, mut u_rx) = upstream.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<AxMsg>();
    let mut cut = s.cut.subscribe();
    let writer = tokio::spawn(async move {
        while let Some(m) = out_rx.recv().await {
            let close = matches!(m, AxMsg::Close(_));
            if c_tx.send(m).await.is_err() || close {
                break;
            }
        }
        let _ = c_tx.close().await;
    });
    // Client → upstream.
    let up = tokio::spawn(async move {
        while let Some(Ok(m)) = c_rx.next().await {
            let t = match m {
                AxMsg::Text(t) => TMsg::Text(t.as_str().into()),
                AxMsg::Binary(b) => TMsg::Binary(b),
                AxMsg::Ping(b) => TMsg::Ping(b),
                AxMsg::Pong(b) => TMsg::Pong(b),
                AxMsg::Close(_) => break,
            };
            if u_tx.send(t).await.is_err() {
                break;
            }
        }
        let _ = u_tx.close().await;
    });
    // Upstream → client, with faults.
    let mut notified = 0u64;
    loop {
        let m = tokio::select! {
            _ = cut.recv() => break,
            m = u_rx.next() => m,
        };
        let Some(Ok(m)) = m else { break };
        let text = match m {
            TMsg::Text(t) => t.as_str().to_string(),
            TMsg::Binary(b) => {
                let _ = out_tx.send(AxMsg::Binary(b));
                continue;
            }
            TMsg::Ping(b) => {
                let _ = out_tx.send(AxMsg::Ping(b));
                continue;
            }
            TMsg::Close(_) => break,
            _ => continue,
        };
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let is_note = v.get("method").is_some();
        let (delay, cut_after) = {
            let g = s.inner.lock().unwrap();
            (g.faults.confirm_delay_ms, g.faults.cut_ws_after)
        };
        if is_note && v["method"] == "signatureNotification" && delay > 0 {
            let tx = out_tx.clone();
            {
                let mut g = s.inner.lock().unwrap();
                let n = g.seen.entry(Kind::DelayConfirmation).or_insert(0);
                let k = *n;
                *n += 1;
                g.record(Kind::DelayConfirmation, k, "signatureNotification");
            }
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(delay)).await;
                let _ = tx.send(AxMsg::Text(text.into()));
            });
        } else {
            let _ = out_tx.send(AxMsg::Text(text.into()));
        }
        if is_note {
            notified += 1;
            if cut_after.is_some_and(|k| notified >= k) {
                let mut g = s.inner.lock().unwrap();
                let n = g.seen.entry(Kind::CutStream).or_insert(0);
                let k = *n;
                *n += 1;
                g.record(
                    Kind::CutStream,
                    k,
                    format!("after {notified} notifications"),
                );
                break;
            }
        }
    }
    // Whatever was already passed on is delivered, then the connection
    // closes; notifications still held back (delayed) are lost with it.
    up.abort();
    let _ = out_tx.send(AxMsg::Close(None));
    drop(out_tx);
    let abort = writer.abort_handle();
    if tokio::time::timeout(Duration::from_secs(2), writer)
        .await
        .is_err()
    {
        abort.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_are_deterministic_by_seed() {
        let r = Rate::Probability(0.3);
        let a: Vec<bool> = (0..200).map(|n| r.fires(42, Kind::DropSend, n)).collect();
        let b: Vec<bool> = (0..200).map(|n| r.fires(42, Kind::DropSend, n)).collect();
        let c: Vec<bool> = (0..200).map(|n| r.fires(43, Kind::DropSend, n)).collect();
        let d: Vec<bool> = (0..200).map(|n| r.fires(42, Kind::StaleRead, n)).collect();
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, d, "each kind draws its own sequence");
        let hits = a.iter().filter(|x| **x).count();
        assert!((40..=80).contains(&hits), "{hits} of 200 at p = 0.3");
        assert!(Rate::First(2).fires(0, Kind::DropSend, 1));
        assert!(!Rate::First(2).fires(0, Kind::DropSend, 2));
        let every: Vec<u64> = (0..9)
            .filter(|n| Rate::Every(3).fires(0, Kind::DropSend, *n))
            .collect();
        assert_eq!(every, vec![2, 5, 8]);
    }

    #[test]
    fn faults_read_from_json() {
        let f: Faults = serde_json::from_str(
            r#"{"seed": 7, "drop_send": {"first": 1}, "expire_blockhash": "always",
                "stale_reads": {"probability": 0.5}, "confirm_delay_ms": 800, "cut_ws_after": 3}"#,
        )
        .unwrap();
        assert_eq!(f.drop_send, Rate::First(1));
        assert_eq!(f.expire_blockhash, Rate::Always);
        assert_eq!(f.cut_ws_after, Some(3));
        assert_eq!(Faults::default().drop_send, Rate::Never);
    }

    #[test]
    fn stale_blockhashes_are_valid_hashes_and_repeatable() {
        let h = stale_blockhash(1, 0);
        assert_eq!(bs58::decode(&h).into_vec().unwrap().len(), 32);
        assert_eq!(h, stale_blockhash(1, 0));
        assert_ne!(h, stale_blockhash(1, 1));
    }
}
