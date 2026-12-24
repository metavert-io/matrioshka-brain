//! `POST /api/community/rpc`: the page's Solana reads, relayed. Solana's
//! public mainnet RPC refuses requests from web pages (HTTP 403 whenever a
//! browser sends an Origin), so the page asks the brain, which asks the
//! community RPC (`MB_COMMUNITY_RPC_URL`, the public RPC by default) for it.
//!
//! Only what the page needs goes through: one JSON-RPC request at a time (no
//! batches), a read method from [`METHODS`] with bounded parameters, rebuilt
//! before it is sent (nothing else in the body reaches the RPC), from this
//! site's own pages (the JSON and Origin checks every community POST
//! passes), at most [`PER_IP_PER_MIN`] a minute from one client address and
//! [`ALL_PER_MIN`] in all, and `stakes::RELAY_SLOTS` in flight at once. The
//! answer is the RPC's own JSON, read only up to [`MAX_ANSWER`] bytes: one
//! longer (stopped there, never read whole), an RPC that can't be reached or
//! one that fails is a 502 in plain words, and the RPC's address never
//! appears in it. Wallets
//! send transactions themselves, so nothing here sends one.
//!
//! Also here, for every per-visitor limit on the public edges: who the
//! client is ([`client_ip`]) and [`Visitors`], a sliding-window count per
//! visitor that never scans every visitor on each request.
//!
//! The client's address comes from the proxy the brain is told to trust,
//! `MB_TRUST_PROXY` (read once):
//! - `fly`: `Fly-Client-IP`, which Fly's edge sets itself on every request
//!   it forwards;
//! - `forwarded`: the last `X-Forwarded-For` entry, the one the reverse
//!   proxy in front added (earlier entries come from the client);
//! - `none`: no proxy, the connection's own address.
//!
//! Unset (or not one of those), it is `fly` only when Fly's own environment
//! is there (`FLY_APP_NAME`, which Fly sets on every machine), else `none`:
//! off Fly, `Fly-Client-IP` is whatever the client wrote. On Fly the header
//! is ignored when the connection comes from a private-network address
//! (`fc00::/7`, Fly's 6PN among it): that is another machine in the
//! organisation, not Fly's edge, and it can write any header (threat model
//! TM-25).
//!
//! Without the trusted header the connection's address is used (the HTTP
//! edge, `web::edge`, makes it known to handlers), else "direct". An IPv6
//! address counts as its /64 (one household or phone is given a whole
//! /64, so counting each address would give it a fresh allowance per
//! address); an IPv4-mapped one as its IPv4 address. Every per-visitor
//! limit counts by [`address`].

use std::collections::HashMap;
use std::hash::BuildHasher as _;
use std::net::IpAddr;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use super::stakes::Relayed;
use super::{Community, is_address, siws};

/// The read methods the page uses: its holder read (`getMultipleAccounts`),
/// the staking SDK's reads while it builds a transaction (`getAccountInfo`,
/// `getLatestBlockhash`), the wait for a sent one
/// (`getSignatureStatuses`), and the Proofs page's "Verify on Solana" (one
/// anchor transaction by its signature, `getTransaction`).
pub const METHODS: &[&str] = &[
    "getAccountInfo",
    "getMultipleAccounts",
    "getLatestBlockhash",
    "getSignatureStatuses",
    "getTransaction",
];
/// getMultipleAccounts' own limit.
pub const MAX_KEYS: usize = 100;
pub const MAX_SIGNATURES: usize = 16;
pub const MAX_ANSWER: usize = 2 * 1024 * 1024;
pub const PER_IP_PER_MIN: u32 = 120;
pub const ALL_PER_MIN: u32 = 600;
/// Reads relayed in a UTC day at most, in all (threat model TM-17: the
/// relay's Origin check is only a header, so this bounds what anyone can
/// spend of the community RPC in a day).
pub const ALL_PER_DAY: u32 = 50_000;

/// Sign-in requests (nonces) one visitor may ask for in [`SIGN_IN_WINDOW`].
pub const SIGN_IN_PER_VISITOR: usize = 20;
pub const SIGN_IN_WINDOW: Duration = Duration::from_secs(600);

/// Requests per client address and in all, in fixed one-minute windows,
/// and each visitor's recent sign-in requests.
pub struct Limiter {
    windows: Mutex<(Option<Instant>, u32, HashMap<String, u32>)>,
    /// The UTC day and the reads relayed in it.
    day: Mutex<(chrono::NaiveDate, u32)>,
    sign_in: Mutex<Visitors>,
    keys: std::collections::hash_map::RandomState,
}

impl Default for Limiter {
    fn default() -> Self {
        Limiter {
            windows: Mutex::default(),
            day: Mutex::new((chrono::NaiveDate::MIN, 0)),
            sign_in: Mutex::default(),
            keys: std::collections::hash_map::RandomState::new(),
        }
    }
}

impl Limiter {
    /// Counts a sign-in request from `ip`; `Err(wait)` once it has had
    /// [`SIGN_IN_PER_VISITOR`] in the window.
    pub fn allow_sign_in(&self, ip: &str, now: Instant) -> Result<(), Duration> {
        let key = self.keys.hash_one(ip);
        self.sign_in
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .allow(key, now, SIGN_IN_WINDOW, SIGN_IN_PER_VISITOR)
    }

    /// Counts a request from `ip` on `today` (UTC): false when it is over
    /// the day's cap in all ([`ALL_PER_DAY`]).
    pub fn allow_today(&self, ip: &str, now: Instant, today: chrono::NaiveDate) -> bool {
        {
            let d = self.day.lock().unwrap_or_else(|e| e.into_inner());
            if d.0 == today && d.1 >= ALL_PER_DAY {
                return false;
            }
        }
        if !self.allow(ip, now) {
            return false;
        }
        let mut d = self.day.lock().unwrap_or_else(|e| e.into_inner());
        if d.0 != today {
            *d = (today, 0);
        }
        d.1 += 1;
        true
    }

    /// Counts a request from `ip`; false when it is over a limit.
    pub fn allow(&self, ip: &str, now: Instant) -> bool {
        let mut w = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        if w.0
            .is_none_or(|s| now.duration_since(s) >= Duration::from_secs(60))
        {
            *w = (Some(now), 0, HashMap::new());
        }
        if w.1 >= ALL_PER_MIN {
            return false;
        }
        let n = w.2.entry(ip.to_string()).or_insert(0);
        if *n >= PER_IP_PER_MIN {
            return false;
        }
        *n += 1;
        w.1 += 1;
        true
    }
}

/// Whose word the brain takes for a client's address (`MB_TRUST_PROXY`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustProxy {
    /// Fly's edge: `Fly-Client-IP`.
    Fly,
    /// A reverse proxy that appends the client to `X-Forwarded-For`.
    Forwarded,
    /// No proxy: the connection's own address.
    None,
}

/// The mode, once read (or set by a test before anything read it).
static MODE: OnceLock<TrustProxy> = OnceLock::new();

impl TrustProxy {
    pub fn parse(s: &str) -> Option<TrustProxy> {
        match s.trim().to_ascii_lowercase().as_str() {
            "fly" => Some(TrustProxy::Fly),
            "forwarded" | "x-forwarded-for" => Some(TrustProxy::Forwarded),
            "none" | "direct" => Some(TrustProxy::None),
            _ => None,
        }
    }

    /// The mode for `MB_TRUST_PROXY`'s value (`setting`) on a machine that
    /// is on Fly or not (`on_fly`: `FLY_APP_NAME` is set): the setting when
    /// it is one of the modes, else `fly` on Fly and `none` anywhere else.
    pub fn resolve(setting: Option<&str>, on_fly: bool) -> TrustProxy {
        let default = if on_fly {
            TrustProxy::Fly
        } else {
            TrustProxy::None
        };
        match setting.map(str::trim).filter(|v| !v.is_empty()) {
            None => default,
            Some(v) => TrustProxy::parse(v).unwrap_or_else(|| {
                tracing::warn!(
                    ?default,
                    "MB_TRUST_PROXY must be fly, forwarded or none; using the default"
                );
                default
            }),
        }
    }

    /// `MB_TRUST_PROXY`, read once (see [`TrustProxy::resolve`]).
    pub fn from_env() -> TrustProxy {
        *MODE.get_or_init(|| {
            let setting = std::env::var("MB_TRUST_PROXY").ok();
            let on_fly = std::env::var("FLY_APP_NAME").is_ok_and(|v| !v.trim().is_empty());
            TrustProxy::resolve(setting.as_deref(), on_fly)
        })
    }

    /// Tests: the mode this process uses, set before anything has read it
    /// (a test binary's requests carry `Fly-Client-IP` for their visitors).
    /// Whether the process now uses `mode`.
    #[doc(hidden)]
    pub fn use_for_tests(mode: TrustProxy) -> bool {
        let _ = MODE.set(mode);
        TrustProxy::from_env() == mode
    }
}

tokio::task_local! {
    /// The connection's address, for the request being handled.
    static PEER: Option<IpAddr>;
}

/// Runs `f` (a request's handling) with the connection's address known to
/// [`client_ip`].
pub async fn with_peer<F: std::future::Future>(peer: Option<IpAddr>, f: F) -> F::Output {
    PEER.scope(peer, f).await
}

/// The connection's address of the request being handled, when known.
pub fn peer() -> Option<IpAddr> {
    PEER.try_with(|p| *p).ok().flatten()
}

/// The request being handled as the edge saw it: the client's address
/// (what every per-visitor limit counts) and whether a wrong owner token
/// was already counted for it.
pub struct Visit {
    pub client: String,
    pub(crate) owner_try_counted: std::cell::Cell<bool>,
}

tokio::task_local! {
    static VISIT: Visit;
}

/// Runs `f` (a request's handling) with its client known to [`visit`].
pub async fn with_client<F: std::future::Future>(client: String, f: F) -> F::Output {
    VISIT
        .scope(
            Visit {
                client,
                owner_try_counted: std::cell::Cell::new(false),
            },
            f,
        )
        .await
}

/// Calls `f` with the request being handled, when the edge recorded it.
pub fn visit<T>(f: impl FnOnce(&Visit) -> T) -> Option<T> {
    VISIT.try_with(f).ok()
}

/// The client's address as the trusted proxy reports it, if it does.
pub fn proxy_ip(mode: TrustProxy, h: &HeaderMap) -> Option<String> {
    let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).map(str::trim);
    match mode {
        TrustProxy::Fly => get("fly-client-ip"),
        TrustProxy::Forwarded => get("x-forwarded-for")
            .and_then(|v| v.rsplit(',').next())
            .map(str::trim),
        TrustProxy::None => None,
    }
    .filter(|v| !v.is_empty())
    .map(|v| v.chars().take(64).collect())
}

/// Whether `ip` is on a private IPv6 network (`fc00::/7`; Fly's 6PN is
/// `fdaa::/16`): another machine of the organisation, never Fly's edge.
pub fn private_network(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V6(v6) => (v6.segments()[0] & 0xfe00) == 0xfc00,
        IpAddr::V4(_) => false,
    }
}

/// The client's address under `mode`: the trusted proxy's word, else the
/// connection's address, else "direct"; an IPv6 address as its /64 (see
/// [`visitor_of`]). Fly's header is not taken from a private-network peer.
pub fn address(mode: TrustProxy, h: &HeaderMap, peer: Option<IpAddr>) -> String {
    let trusted = !(mode == TrustProxy::Fly && peer.is_some_and(private_network));
    trusted
        .then(|| proxy_ip(mode, h))
        .flatten()
        .map(|v| match v.parse::<IpAddr>() {
            Ok(ip) => visitor_of(ip),
            Err(_) => v,
        })
        .or_else(|| peer.map(visitor_of))
        .unwrap_or_else(|| "direct".into())
}

/// What a per-visitor limit counts an address as: an IPv4 address itself
/// (an IPv4-mapped IPv6 one too), an IPv6 address its /64
/// (`2001:db8:1:2::/64`), the block one subscriber is given.
pub fn visitor_of(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => {
                let s = v6.segments();
                let net = std::net::Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0);
                format!("{net}/64")
            }
        },
    }
}

/// The client's address (see the module's notes): what every per-visitor
/// limit counts by.
pub fn client_ip(h: &HeaderMap) -> String {
    client_ip_with(h, None)
}

/// [`client_ip`] for a handler that knows the connection's address itself
/// (`peer`), else the one the HTTP edge recorded.
pub fn client_ip_with(h: &HeaderMap, peer_ip: Option<IpAddr>) -> String {
    address(TrustProxy::from_env(), h, peer_ip.or_else(peer))
}

/// Most visitors one [`Visitors`] keeps at once; past it a new visitor is
/// refused until the window frees room (no visitor's count is ever dropped
/// early to make room).
pub const MAX_VISITORS: usize = 50_000;

/// Each visitor's recent events in a sliding window. Visitors with nothing
/// left in the window are swept at most every `min(window, 60 s)`, or once a
/// second while full, never on every request.
#[derive(Default)]
pub struct Visitors {
    map: HashMap<u64, Vec<Instant>>,
    swept: Option<Instant>,
    sweeps: u64,
}

impl Visitors {
    /// Counts one event for `key` unless it has had `per` in `window`:
    /// `Err(how long until another is allowed)`.
    pub fn allow(
        &mut self,
        key: u64,
        now: Instant,
        window: Duration,
        per: usize,
    ) -> Result<(), Duration> {
        self.sweep(now, window);
        if !self.map.contains_key(&key) && self.map.len() >= MAX_VISITORS {
            return Err(window);
        }
        let t = self.map.entry(key).or_default();
        t.retain(|x| now.saturating_duration_since(*x) < window);
        if t.len() >= per {
            let oldest = t.iter().min().copied().unwrap_or(now);
            return Err(window.saturating_sub(now.saturating_duration_since(oldest)));
        }
        t.push(now);
        Ok(())
    }

    /// Takes back one event of `key`'s counted at `at` (one that turned out
    /// not to count).
    pub fn give_back(&mut self, key: u64, at: Instant) {
        if let Some(t) = self.map.get_mut(&key) {
            if let Some(i) = t.iter().position(|x| *x == at) {
                t.swap_remove(i);
            }
            if t.is_empty() {
                self.map.remove(&key);
            }
        }
    }

    /// Whether a new visitor can't be counted: the map is full and `key`
    /// isn't in it (what [`Visitors::allow`] refuses for want of room).
    pub fn full_for(&self, key: u64) -> bool {
        !self.map.contains_key(&key) && self.map.len() >= MAX_VISITORS
    }

    /// Whether `key` has had `per` events in `window` (counts nothing).
    pub fn over(&self, key: u64, now: Instant, window: Duration, per: usize) -> bool {
        self.map.get(&key).is_some_and(|t| {
            t.iter()
                .filter(|x| now.saturating_duration_since(**x) < window)
                .count()
                >= per
        })
    }

    fn sweep(&mut self, now: Instant, window: Duration) {
        let since = self.swept.map(|t| now.saturating_duration_since(t));
        let every = window.min(Duration::from_secs(60));
        let full = self.map.len() >= MAX_VISITORS;
        let due = since.is_none_or(|d| d >= every || (full && d >= Duration::from_secs(1)));
        if !due {
            return;
        }
        self.swept = Some(now);
        self.sweeps += 1;
        self.map.retain(|_, t| {
            t.retain(|x| now.saturating_duration_since(*x) < window);
            !t.is_empty()
        });
    }

    /// Visitors held now.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Full sweeps so far (tests).
    #[doc(hidden)]
    pub fn sweeps(&self) -> u64 {
        self.sweeps
    }
}

fn is_signature(s: &str) -> bool {
    bs58::decode(s).into_vec().is_ok_and(|b| b.len() == 64)
}

/// The request rebuilt from its checked parts, or why it isn't relayed.
pub fn checked(body: &[u8]) -> Result<Value, String> {
    let v: Value = serde_json::from_slice(body).map_err(|_| "not JSON".to_string())?;
    let Some(o) = v.as_object() else {
        return Err("one JSON-RPC request at a time (no batches)".into());
    };
    let method = o.get("method").and_then(Value::as_str).unwrap_or("");
    if !METHODS.contains(&method) {
        return Err(format!("{method:?} is not relayed"));
    }
    let id = match o.get("id") {
        None | Some(Value::Null) => json!(1),
        Some(Value::Number(n)) => Value::Number(n.clone()),
        Some(Value::String(s)) if s.len() <= 64 => Value::String(s.clone()),
        Some(_) => return Err("the id must be a number or a short string".into()),
    };
    let params = match o.get("params") {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(a)) => a.clone(),
        Some(_) => return Err("params must be a list".into()),
    };
    // The last parameter may be a config object; nothing else may follow.
    let (args, config) = match params.last() {
        Some(Value::Object(_)) => (&params[..params.len() - 1], params.last()),
        _ => (&params[..], None),
    };
    let ok = match method {
        "getAccountInfo" => args.len() == 1 && args[0].as_str().is_some_and(is_address),
        "getMultipleAccounts" => {
            args.len() == 1
                && args[0].as_array().is_some_and(|keys| {
                    keys.len() <= MAX_KEYS
                        && keys.iter().all(|k| k.as_str().is_some_and(is_address))
                })
        }
        "getSignatureStatuses" => {
            args.len() == 1
                && args[0].as_array().is_some_and(|sigs| {
                    !sigs.is_empty()
                        && sigs.len() <= MAX_SIGNATURES
                        && sigs.iter().all(|s| s.as_str().is_some_and(is_signature))
                })
        }
        "getLatestBlockhash" => args.is_empty(),
        "getTransaction" => args.len() == 1 && args[0].as_str().is_some_and(is_signature),
        _ => false,
    };
    if !ok {
        return Err(format!("{method}: parameters not relayed"));
    }
    if config.is_some_and(|c| c.to_string().len() > 512) {
        return Err(format!("{method}: config too long"));
    }
    let mut params: Vec<Value> = args.to_vec();
    if let Some(c) = config {
        params.push(c.clone());
    }
    Ok(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
}

fn plain(code: StatusCode, msg: &str) -> Response {
    (code, axum::Json(json!({"error": msg}))).into_response()
}

pub async fn relay(c: &Community, h: &HeaderMap, body: &[u8]) -> Response {
    if let Err(e) = siws::check_post(c, h) {
        return e.into_response();
    }
    let req = match checked(body) {
        Ok(r) => r,
        Err(why) => return plain(StatusCode::BAD_REQUEST, &why),
    };
    if !c
        .relay_limit
        .allow_today(&client_ip(h), Instant::now(), c.now().date_naive())
    {
        let mut r = plain(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many Solana reads just now; try again in a minute.",
        );
        r.headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("30"));
        return r;
    }
    match c.rpc.relay(req.to_string(), MAX_ANSWER).await {
        Ok(Relayed::TooLarge(status)) => {
            tracing::warn!(status, "community relay: answer too large");
            plain(
                StatusCode::BAD_GATEWAY,
                "Solana's answer was too large to pass on.",
            )
        }
        Ok(Relayed::Busy) => {
            let mut r = plain(
                StatusCode::TOO_MANY_REQUESTS,
                "Solana reads are busy just now; try again in a moment.",
            );
            r.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
            r
        }
        Ok(Relayed::Answer(200, raw)) => {
            let mut r = (StatusCode::OK, raw).into_response();
            let hs = r.headers_mut();
            hs.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            hs.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            r
        }
        Ok(Relayed::Answer(429, _)) => plain(
            StatusCode::TOO_MANY_REQUESTS,
            "Solana's public RPC is busy; try again in a minute.",
        ),
        Ok(Relayed::Answer(status, _)) => {
            tracing::warn!(status, "community relay: the RPC answered with an error");
            plain(
                StatusCode::BAD_GATEWAY,
                &format!("Solana's RPC answered HTTP {status}."),
            )
        }
        Err(e) => {
            tracing::warn!(error = %e, "community relay: the RPC couldn't be reached");
            plain(StatusCode::BAD_GATEWAY, "Solana's RPC couldn't be reached.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "4xMx2123swHp1j9qHff14rVQBwKQdJ2YsGP47daq4pUv";

    #[test]
    fn only_listed_reads_with_bounded_params_are_relayed() {
        let ok = |b: Value| checked(b.to_string().as_bytes());
        let r = ok(
            json!({"jsonrpc":"2.0","id":7,"method":"getMultipleAccounts",
            "params":[[A, A], {"encoding":"base64","commitment":"confirmed"}], "extra": "dropped"}),
        )
        .unwrap();
        assert_eq!(
            r,
            json!({"jsonrpc":"2.0","id":7,"method":"getMultipleAccounts",
            "params":[[A, A], {"encoding":"base64","commitment":"confirmed"}]})
        );
        assert!(
            ok(json!({"method":"getLatestBlockhash","params":[{"commitment":"confirmed"}]}))
                .is_ok()
        );
        assert!(ok(json!({"method":"getLatestBlockhash"})).is_ok());
        assert!(ok(json!({"method":"getAccountInfo","params":[A, {"encoding":"base64"}]})).is_ok());
        let sig = bs58::encode([9u8; 64]).into_string();
        assert!(ok(json!({"method":"getSignatureStatuses","params":[[sig]]})).is_ok());
        // The Proofs page's "Verify on Solana": one transaction by its signature.
        assert!(
            ok(json!({"method":"getTransaction","params":[sig, {"encoding":"json","maxSupportedTransactionVersion":1,"commitment":"confirmed"}]}))
                .is_ok()
        );

        // Batches, other methods, writes, bad or too many keys, extra args.
        assert!(checked(b"[{\"method\":\"getLatestBlockhash\"}]").is_err());
        assert!(checked(b"nope").is_err());
        for bad in [
            json!({"method":"sendTransaction","params":["AA=="]}),
            json!({"method":"getProgramAccounts","params":[A]}),
            json!({"method":"requestAirdrop","params":[A, 1]}),
            json!({"method":"getAccountInfo","params":["not-an-address"]}),
            json!({"method":"getAccountInfo","params":[A, A]}),
            json!({"method":"getMultipleAccounts","params":[vec![A; MAX_KEYS + 1]]}),
            json!({"method":"getSignatureStatuses","params":[[A]]}),
            json!({"method":"getSignatureStatuses","params":[[]]}),
            json!({"method":"getLatestBlockhash","params":[A]}),
            json!({"method":"getTransaction","params":[A]}),
            json!({"method":"getTransaction","params":[[sig.clone()]]}),
            json!({"method":"getTransaction","params":[sig.clone(), sig.clone()]}),
            json!({"method":"getTransaction"}),
            json!({"method":"getAccountInfo","params":[A, {"x": "y".repeat(600)}]}),
            json!({"method":"getAccountInfo","id":{"a":1},"params":[A]}),
        ] {
            assert!(ok(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_limiter_counts_per_address_and_in_all() {
        let l = Limiter::default();
        let t = Instant::now();
        for _ in 0..PER_IP_PER_MIN {
            assert!(l.allow("1.2.3.4", t));
        }
        assert!(!l.allow("1.2.3.4", t), "over the address's limit");
        assert!(l.allow("5.6.7.8", t), "another address still may");
        assert!(
            l.allow("1.2.3.4", t + Duration::from_secs(61)),
            "a new minute"
        );
        let all = Limiter::default();
        for i in 0..ALL_PER_MIN {
            assert!(all.allow(&format!("ip{}", i % 50), t));
        }
        assert!(!all.allow("fresh", t), "over the limit in all");
    }

    #[test]
    fn the_client_address_is_the_trusted_proxys_word_else_the_peer() {
        let peer: IpAddr = "10.0.0.9".parse().unwrap();
        let mut h = HeaderMap::new();
        for mode in [TrustProxy::Fly, TrustProxy::Forwarded, TrustProxy::None] {
            assert_eq!(address(mode, &h, None), "direct");
            assert_eq!(address(mode, &h, Some(peer)), "10.0.0.9");
        }
        // What a client writes itself never counts: the leftmost entry, or a
        // header the trusted proxy doesn't set.
        h.insert("x-forwarded-for", "6.6.6.6, 203.0.113.9".parse().unwrap());
        assert_eq!(
            address(TrustProxy::Forwarded, &h, Some(peer)),
            "203.0.113.9"
        );
        assert_eq!(address(TrustProxy::Fly, &h, Some(peer)), "10.0.0.9");
        assert_eq!(address(TrustProxy::None, &h, Some(peer)), "10.0.0.9");
        h.insert("fly-client-ip", "198.51.100.7".parse().unwrap());
        assert_eq!(address(TrustProxy::Fly, &h, Some(peer)), "198.51.100.7");
        assert_eq!(
            address(TrustProxy::Forwarded, &h, Some(peer)),
            "203.0.113.9"
        );
        assert_eq!(address(TrustProxy::None, &h, Some(peer)), "10.0.0.9");
        assert_eq!(
            TrustProxy::parse(" Forwarded "),
            Some(TrustProxy::Forwarded)
        );
        assert_eq!(TrustProxy::parse("NONE"), Some(TrustProxy::None));
        assert_eq!(TrustProxy::parse("cloudflare"), None);
    }

    #[test]
    fn the_fly_header_is_trusted_only_on_fly_unless_told() {
        assert_eq!(TrustProxy::resolve(None, true), TrustProxy::Fly);
        assert_eq!(TrustProxy::resolve(None, false), TrustProxy::None);
        assert_eq!(TrustProxy::resolve(Some(""), false), TrustProxy::None);
        assert_eq!(TrustProxy::resolve(Some("fly"), false), TrustProxy::Fly);
        assert_eq!(
            TrustProxy::resolve(Some("forwarded"), true),
            TrustProxy::Forwarded
        );
        assert_eq!(TrustProxy::resolve(Some("none"), true), TrustProxy::None);
        // Something unknown: the default for where it runs.
        assert_eq!(TrustProxy::resolve(Some("nginx"), true), TrustProxy::Fly);
        assert_eq!(TrustProxy::resolve(Some("nginx"), false), TrustProxy::None);
        // Off Fly, a client's own Fly-Client-IP counts for nothing.
        let mut h = HeaderMap::new();
        h.insert("fly-client-ip", "198.51.100.7".parse().unwrap());
        let peer: IpAddr = "10.0.0.9".parse().unwrap();
        let mode = TrustProxy::resolve(None, false);
        assert_eq!(address(mode, &h, Some(peer)), "10.0.0.9");
    }

    #[test]
    fn an_ipv6_visitor_counts_as_its_64() {
        let a = |s: &str| visitor_of(s.parse().unwrap());
        assert_eq!(a("2001:db8:1:2:aaaa::1"), "2001:db8:1:2::/64");
        assert_eq!(a("2001:db8:1:2:ffff:ffff:ffff:ffff"), "2001:db8:1:2::/64");
        assert_ne!(a("2001:db8:1:3::1"), a("2001:db8:1:2::1"));
        assert_eq!(a("::ffff:203.0.113.5"), "203.0.113.5");
        assert_eq!(a("203.0.113.5"), "203.0.113.5");
        // From the trusted proxy's header and from the connection alike.
        let mut h = HeaderMap::new();
        h.insert("fly-client-ip", "2001:db8:7:7:1:2:3:4".parse().unwrap());
        assert_eq!(address(TrustProxy::Fly, &h, None), "2001:db8:7:7::/64");
        let peer: IpAddr = "2001:db8:9:9:5:6:7:8".parse().unwrap();
        assert_eq!(
            address(TrustProxy::None, &h, Some(peer)),
            "2001:db8:9:9::/64"
        );
        // So every address in one /64 shares one allowance.
        let l = Limiter::default();
        let t = Instant::now();
        for i in 0..SIGN_IN_PER_VISITOR {
            let ip: IpAddr = format!("2001:db8:5:5::{:x}", i + 1).parse().unwrap();
            assert!(l.allow_sign_in(&visitor_of(ip), t).is_ok());
        }
        let next: IpAddr = "2001:db8:5:5:9::1".parse().unwrap();
        assert!(l.allow_sign_in(&visitor_of(next), t).is_err());
        let other: IpAddr = "2001:db8:5:6::1".parse().unwrap();
        assert!(l.allow_sign_in(&visitor_of(other), t).is_ok());
    }

    /// Another machine on the private network can write any header: its
    /// `Fly-Client-IP` is ignored (threat model TM-25).
    #[test]
    fn flys_header_is_not_taken_from_the_private_network() {
        let mut h = HeaderMap::new();
        h.insert("fly-client-ip", HeaderValue::from_static("198.51.100.7"));
        let edge: IpAddr = "172.16.5.9".parse().unwrap();
        assert_eq!(address(TrustProxy::Fly, &h, Some(edge)), "198.51.100.7");
        assert_eq!(address(TrustProxy::Fly, &h, None), "198.51.100.7");
        let sixpn: IpAddr = "fdaa:0:1:a7b:1::2".parse().unwrap();
        assert_eq!(
            address(TrustProxy::Fly, &h, Some(sixpn)),
            "fdaa:0:1:a7b::/64"
        );
        assert!(private_network("fc00::1".parse().unwrap()));
        assert!(!private_network("2001:db8::1".parse().unwrap()));
        assert!(!private_network("10.0.0.1".parse().unwrap()));
    }

    #[tokio::test]
    async fn handlers_see_the_connections_address() {
        let h = HeaderMap::new();
        assert_eq!(client_ip(&h), "direct", "outside a request");
        let peer: IpAddr = "192.0.2.4".parse().unwrap();
        let seen = with_peer(Some(peer), async { client_ip(&h) }).await;
        assert_eq!(seen, "192.0.2.4");
    }

    #[test]
    fn visitors_are_counted_without_scanning_everyone_each_time() {
        let w = Duration::from_secs(600);
        let t = Instant::now();
        let mut v = Visitors::default();
        for k in 0..5u64 {
            assert!(v.allow(1, t + Duration::from_secs(k), w, 5).is_ok());
        }
        let wait = v.allow(1, t + Duration::from_secs(10), w, 5).unwrap_err();
        assert_eq!(wait, Duration::from_secs(590), "until the oldest leaves");
        assert!(v.allow(2, t, w, 5).is_ok(), "another visitor still may");
        assert!(v.allow(1, t + w, w, 5).is_ok(), "the window moved");

        // Thousands of visitors, then thousands of requests within a minute:
        // one sweep, not one per request.
        let mut v = Visitors::default();
        for k in 0..10_000u64 {
            v.allow(k, t, w, 5).unwrap();
        }
        let before = v.sweeps();
        for k in 0..10_000u64 {
            v.allow(k, t + Duration::from_secs(30), w, 5).unwrap();
        }
        assert_eq!(v.sweeps(), before, "no full sweep within the minute");
        // Expired visitors stay until the next sweep is due, then all go.
        let later = t + w + Duration::from_secs(120);
        v.allow(99_999, later, w, 5).unwrap();
        assert_eq!(v.len(), 1, "swept once, only the new visitor left");
    }

    #[test]
    fn a_full_map_refuses_new_visitors_and_keeps_everyones_count() {
        let w = Duration::from_secs(600);
        let t = Instant::now();
        let mut v = Visitors::default();
        for k in 0..MAX_VISITORS as u64 {
            v.allow(k, t, w, 2).unwrap();
        }
        assert!(v.allow(u64::MAX, t, w, 2).is_err(), "no room");
        assert!(v.allow(7, t, w, 2).is_ok(), "a known visitor still counts");
        assert!(v.allow(7, t, w, 2).is_err(), "and its limit still holds");
        assert!(
            v.allow(u64::MAX, t + w, w, 2).is_ok(),
            "room once they expire"
        );
    }

    /// The relay stops at its day's cap in all, and starts again the next
    /// UTC day (TM-17).
    #[test]
    fn the_relay_has_a_daily_cap() {
        let l = Limiter::default();
        let d = chrono::NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let mut t = Instant::now();
        let mut n = 0;
        // A new minute window every ALL_PER_MIN reads, many addresses.
        while n < ALL_PER_DAY {
            let i = n % ALL_PER_MIN;
            if i == 0 && n > 0 {
                t += Duration::from_secs(61);
            }
            assert!(l.allow_today(&format!("10.{}.{}.1", i / 100, i % 100), t, d));
            n += 1;
        }
        t += Duration::from_secs(61);
        assert!(!l.allow_today("10.9.9.9", t, d), "the day's cap");
        assert!(
            l.allow_today("10.9.9.9", t, d.succ_opt().unwrap()),
            "a new day"
        );
    }

    #[test]
    fn sign_in_requests_are_limited_per_visitor() {
        let l = Limiter::default();
        let t = Instant::now();
        for _ in 0..SIGN_IN_PER_VISITOR {
            assert!(l.allow_sign_in("1.2.3.4", t).is_ok());
        }
        assert!(l.allow_sign_in("1.2.3.4", t).is_err());
        assert!(l.allow_sign_in("5.6.7.8", t).is_ok());
        assert!(l.allow_sign_in("1.2.3.4", t + SIGN_IN_WINDOW).is_ok());
    }
}
