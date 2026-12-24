//! Serving the built web app so a deploy never leaves a page blank.
//!
//! Vite names each built script and stylesheet by its content
//! (`/assets/index-c0rYiNbQ.js`), so a deploy replaces them all. Before this,
//! the page itself carried no cache rule (a browser could keep the old one,
//! which points at files the new build doesn't have), and a missing
//! `/assets/…` file was answered with the page (200, text/html), which a
//! browser can't run as a script: the app died and the page stayed blank.
//!
//! Now: files under `/assets` are kept for a year (their names change with
//! their content) and a missing one is a 404 (never stored); everything else,
//! the page included, must be checked again on every load (`no-cache`, so a
//! browser always learns of a new build).
//!
//! [`edge`] wraps the whole app (pages, the API, `/mcp`): every JSON answer
//! passes the name filter (`names::json_layer`; decision H), and each request runs
//! with its connection's address known to the per-visitor limits
//! (`relay::client_ip`), and every answer carries the security headers in
//! `web/security-headers.json` ([`SECURITY_HEADERS`]; `vite preview` sends
//! the same file, so the browser checks run under them): a
//! Content-Security-Policy with no inline script (scripts, styles, fonts and
//! media from this site; images also from CoinGecko's CDNs, data: and
//! blob:; connections only to this site, the relay included, to Solana's
//! public RPCs (https and wss, mainnet-beta and devnet), which the owner's
//! wallet panel and the proof check use, and, only for a page served on
//! this computer, to http://127.0.0.1 and http://localhost on any port (a
//! local test chain for the proof check; [`security_headers_for`]),
//! so a page can't send what it holds, the owner's token among it, anywhere
//! else (the Proofs page says an RPC outside these can't be asked from the
//! browser and names `mb verify` and `scripts/verify_anchor.py`, which can:
//! `web/src/community/rpcPolicy.ts`); no plugins; `frame-ancestors
//! 'none'`), HSTS for a year (no preload),
//! `nosniff`, `strict-origin-when-cross-origin` and `X-Frame-Options: DENY`.
//! A header an answer already has is kept.
//!
//! The edge also counts each visitor's API requests (threat model TM-10,
//! TM-11): at most [`API_PER_VISITOR`] a minute to `/api/*` and `/mcp`
//! (`/api/v1` has its own limiter), and of those at most
//! [`AGENT_PER_VISITOR`] calls without a key to `/mcp` and `/api/agent/*`;
//! past either the answer is a 429 with `Retry-After`. A GET or HEAD to
//! `/api/*`, `/mcp`, `/s/*` or `/brief/*` that isn't answered within
//! [`READ_TIMEOUT`] is a 503 (streams are answered at once and keep going;
//! uploads and other POSTs are left alone).
//!
//! [`auth_first`] sits in front of the routes that accept big bodies
//! (`/mcp`, `/api/agent/run`, the model import and staging): the key is
//! checked before the body is read, and without the owner's token or an
//! agent key a body may be at most [`PUBLIC_BODY`] bytes; the big limits
//! apply only to those who have one.

use std::hash::BuildHasher as _;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderValue, Response, StatusCode, header};
use axum::middleware::Next;
use axum::response::IntoResponse as _;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeader;

use super::relay;
use crate::Service;
use crate::agent::Actor;

/// The largest body a caller without a key may send to the routes that
/// take big ones.
pub const PUBLIC_BODY: usize = 64 * 1024;

/// Requests one visitor may make to `/api/*` (but `/api/v1`) and `/mcp` in
/// [`EDGE_WINDOW`]: the pages poll a few routes, so this only bounds loops
/// and scrapers.
pub const API_PER_VISITOR: usize = 600;
/// Of those, calls without a key to `/mcp` and `/api/agent/*`.
pub const AGENT_PER_VISITOR: usize = 60;
pub const EDGE_WINDOW: Duration = Duration::from_secs(60);
/// A GET or HEAD answered later than this is a 503.
pub const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a built file may be kept: a year, and it never changes.
pub const ASSETS: &str = "public, max-age=31536000, immutable";
/// The page and other files: kept, but checked again before each use.
pub const PAGES: &str = "no-cache";
/// A built file that isn't there: never kept.
pub const MISSING: &str = "no-store";

/// The cache rule for a built file's answer.
fn asset_rule<B>(r: &Response<B>) -> Option<HeaderValue> {
    Some(HeaderValue::from_static(if r.status().is_success() {
        ASSETS
    } else {
        MISSING
    }))
}

fn page_rule<B>(_: &Response<B>) -> Option<HeaderValue> {
    Some(HeaderValue::from_static(PAGES))
}

/// `app` with the web app in `dir` served under it: `/assets/…` (404 when
/// missing), any other file, and the page for every other path.
pub fn serve(app: Router, dir: PathBuf) -> Router {
    super::social::set_page_dir(&dir);
    let index = dir.join("index.html");
    let assets = SetResponseHeader::overriding(
        ServeDir::new(dir.join("assets")),
        header::CACHE_CONTROL,
        asset_rule,
    );
    let pages = SetResponseHeader::overriding(
        ServeDir::new(&dir).fallback(ServeFile::new(index)),
        header::CACHE_CONTROL,
        page_rule,
    );
    app.nest_service("/assets", assets).fallback_service(pages)
}

/// The security headers' source, shared with the web app's preview.
pub const SECURITY_HEADERS: &str = include_str!("../../../../web/security-headers.json");

/// [`SECURITY_HEADERS`], parsed once.
pub fn security_headers() -> &'static [(header::HeaderName, HeaderValue)] {
    static PARSED: std::sync::OnceLock<Vec<(header::HeaderName, HeaderValue)>> =
        std::sync::OnceLock::new();
    PARSED.get_or_init(|| {
        let m: std::collections::BTreeMap<String, String> = serde_json::from_str(SECURITY_HEADERS)
            .expect("web/security-headers.json is a JSON object of strings");
        m.into_iter()
            .map(|(k, v)| {
                (
                    header::HeaderName::try_from(k.as_str()).expect("a header name"),
                    HeaderValue::try_from(v.as_str()).expect("a header value"),
                )
            })
            .collect()
    })
}

/// The sources in `connect-src` for a chain on this computer (the Proofs
/// page's local test chain).
pub const LOCAL_CONNECT: &[&str] = &["http://127.0.0.1:*", "http://localhost:*"];

/// [`security_headers`] for an answer to `host` (the request's `Host`): the
/// local chain's sources stay in `connect-src` only when the page itself is
/// on this computer (threat model TM-18: the site's own policy never lets a
/// page talk to a visitor's local ports).
pub fn security_headers_for(host: Option<&str>) -> &'static [(header::HeaderName, HeaderValue)] {
    static REMOTE: std::sync::OnceLock<Vec<(header::HeaderName, HeaderValue)>> =
        std::sync::OnceLock::new();
    let name = host
        .map(|h| {
            // "[::1]:4361", "127.0.0.1:4361", "localhost"
            let h = h.trim();
            match h.strip_prefix('[') {
                Some(v6) => v6.split(']').next().unwrap_or("").to_string(),
                None => h.split(':').next().unwrap_or("").to_string(),
            }
        })
        .unwrap_or_default();
    if ["127.0.0.1", "localhost", "::1"].contains(&name.to_ascii_lowercase().as_str()) {
        return security_headers();
    }
    REMOTE.get_or_init(|| {
        security_headers()
            .iter()
            .map(|(k, v)| {
                if *k != header::CONTENT_SECURITY_POLICY {
                    return (k.clone(), v.clone());
                }
                let csp = v.to_str().unwrap_or("");
                let mut out = csp.to_string();
                for src in LOCAL_CONNECT {
                    out = out.replace(&format!(" {src}"), "");
                }
                (
                    k.clone(),
                    HeaderValue::try_from(out).unwrap_or_else(|_| v.clone()),
                )
            })
            .collect()
    })
}

/// The whole app with what every request and answer passes through here:
/// the name filter on every JSON answer (`names::json_layer`), then the
/// peer address and the security headers.
pub fn edge(app: Router) -> Router {
    edge_with(app, Edge::default())
}

/// [`edge`] with its counts in `e` (tests: a shorter timeout).
pub fn edge_with(app: Router, e: Edge) -> Router {
    app.layer(axum::middleware::from_fn(super::names::json_layer))
        .layer(axum::middleware::from_fn_with_state(e, at_the_edge))
}

/// Each visitor's recent API requests, and calls without a key.
#[derive(Clone)]
pub struct Edge(Arc<EdgeInner>);

struct EdgeInner {
    api: Mutex<relay::Visitors>,
    agent: Mutex<relay::Visitors>,
    keys: std::collections::hash_map::RandomState,
    timeout: Duration,
}

impl Default for Edge {
    fn default() -> Self {
        Edge::with_timeout(READ_TIMEOUT)
    }
}

impl Edge {
    /// Tests: reads answered later than `timeout` are a 503.
    pub fn with_timeout(timeout: Duration) -> Edge {
        Edge(Arc::new(EdgeInner {
            api: Mutex::default(),
            agent: Mutex::default(),
            keys: std::collections::hash_map::RandomState::new(),
            timeout,
        }))
    }
}

/// What the edge counts a request against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bucket {
    /// Not counted here: pages, files, `/api/v1` (its own limiter).
    None,
    Api,
    /// `/mcp` and `/api/agent/*` without a key: counted in both.
    Agent,
}

fn bucket(path: &str, keyed: bool) -> Bucket {
    let api = path == "/mcp" || (path.starts_with("/api/") && !path.starts_with("/api/v1/"));
    if !api {
        Bucket::None
    } else if !keyed && (path == "/mcp" || path.starts_with("/api/agent/")) {
        Bucket::Agent
    } else {
        Bucket::Api
    }
}

impl Edge {
    /// Counts a request from `client`; `Err(wait)` when it is over a limit.
    fn allow(&self, client: &str, b: Bucket, now: Instant) -> Result<(), Duration> {
        if b == Bucket::None {
            return Ok(());
        }
        let key = self.0.keys.hash_one(client);
        if b == Bucket::Agent {
            self.0
                .agent
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .allow(key, now, EDGE_WINDOW, AGENT_PER_VISITOR)?;
        }
        self.0.api.lock().unwrap_or_else(|e| e.into_inner()).allow(
            key,
            now,
            EDGE_WINDOW,
            API_PER_VISITOR,
        )
    }
}

fn too_many(wait: Duration) -> axum::response::Response {
    let secs = wait.as_secs().max(1);
    let mut r = (
        StatusCode::TOO_MANY_REQUESTS,
        axum::Json(serde_json::json!({
            "error": format!("Too many requests from your address; try again in {secs} seconds."),
            "code": "visitor_limit",
            "retry_after_s": secs,
        })),
    )
        .into_response();
    if let Ok(v) = HeaderValue::try_from(secs.to_string()) {
        r.headers_mut().insert(header::RETRY_AFTER, v);
    }
    r
}

fn too_slow() -> axum::response::Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        axum::Json(serde_json::json!({
            "error": "The brain took too long to answer; try again in a minute.",
            "code": "timeout",
        })),
    )
        .into_response()
}

fn too_large() -> axum::response::Response {
    (
        StatusCode::PAYLOAD_TOO_LARGE,
        axum::Json(serde_json::json!({
            "error": format!("This request is too large without a key ({} KB at most).", PUBLIC_BODY / 1024)
        })),
    )
        .into_response()
}

/// The key first, then the body: a caller without the owner's token or an
/// agent key gets [`PUBLIC_BODY`] at most (refused from its Content-Length
/// before anything is read, else while reading).
pub async fn auth_first(
    State(svc): State<Service>,
    req: Request,
    next: Next,
) -> axum::response::Response {
    let bearer = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    if matches!(
        svc.actor(bearer).await,
        Ok(Actor::Owner) | Ok(Actor::Agent { .. })
    ) {
        return next.run(req).await;
    }
    let declared = req
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    if declared.is_some_and(|n| n > PUBLIC_BODY as u64) {
        return too_large();
    }
    let (parts, body) = req.into_parts();
    match axum::body::to_bytes(body, PUBLIC_BODY).await {
        Ok(bytes) => {
            next.run(Request::from_parts(parts, Body::from(bytes)))
                .await
        }
        Err(_) => too_large(),
    }
}

/// A page opened under another of the site's names moves to the main one
/// (`site::Site::redirect`: what moves, and why it can't loop); a shared
/// page a link-preview reader asked for is answered where it asked.
pub async fn to_main_name(
    State(svc): State<Service>,
    req: Request,
    next: Next,
) -> axum::response::Response {
    let Some(c) = svc.dev.community() else {
        return next.run(req).await;
    };
    let shared = super::site::is_shared(req.uri().path());
    let to = {
        let host = req
            .headers()
            .get(header::HOST)
            .and_then(|v| v.to_str().ok());
        let at = req.uri().path_and_query().map_or("/", |p| p.as_str());
        c.site.redirect(req.method(), host, at, req.headers())
    };
    let varies = shared && c.site.redirect.status().is_some();
    let mut r = match (to, c.site.redirect.status()) {
        (Some(to), Some(status)) => {
            let mut r = StatusCode::from_u16(status)
                .unwrap_or(StatusCode::FOUND)
                .into_response();
            match HeaderValue::try_from(to) {
                Ok(v) => r.headers_mut().insert(header::LOCATION, v),
                // A path no header can carry: the page itself.
                Err(_) => return next.run(req).await,
            };
            r.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static(c.site.redirect.cache()),
            );
            r
        }
        _ => next.run(req).await,
    };
    if varies {
        // People move, preview readers don't: a cache keeps them apart.
        r.headers_mut()
            .append(header::VARY, HeaderValue::from_static("User-Agent"));
    }
    r
}

async fn at_the_edge(
    State(edge): State<Edge>,
    req: Request,
    next: Next,
) -> axum::response::Response {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip());
    let client = relay::address(relay::TrustProxy::from_env(), req.headers(), peer);
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let keyed = req.headers().contains_key(header::AUTHORIZATION);
    let path = req.uri().path();
    let b = bucket(path, keyed);
    // Every API read (/api/v1 too), the MCP endpoint and the pictures.
    let timed = path.starts_with("/api/")
        || path == "/mcp"
        || path.starts_with("/s/")
        || path.starts_with("/brief/");
    let read = matches!(
        *req.method(),
        axum::http::Method::GET | axum::http::Method::HEAD
    );
    let mut res = match edge.allow(&client, b, Instant::now()) {
        Err(wait) => too_many(wait),
        Ok(()) => {
            let run = relay::with_client(client, relay::with_peer(peer, next.run(req)));
            if timed && read {
                tokio::time::timeout(edge.0.timeout, run)
                    .await
                    .unwrap_or_else(|_| too_slow())
            } else {
                run.await
            }
        }
    };
    let h = res.headers_mut();
    for (k, v) in security_headers_for(host.as_deref()) {
        if !h.contains_key(k) {
            h.insert(k.clone(), v.clone());
        }
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;

    /// The app on a local port, and a GET of `path`: status, cache rule,
    /// content type and body.
    async fn get(base: &str, path: &str) -> (StatusCode, String, String, String) {
        let r = reqwest::get(format!("{base}{path}")).await.unwrap();
        let h = |n: header::HeaderName| {
            r.headers()
                .get(n)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string()
        };
        let (cc, ct) = (h(header::CACHE_CONTROL), h(header::CONTENT_TYPE));
        let status = StatusCode::from_u16(r.status().as_u16()).unwrap();
        (status, cc, ct, r.text().await.unwrap())
    }

    #[tokio::test]
    async fn every_answer_carries_the_security_headers() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("assets")).unwrap();
        std::fs::write(
            dir.path().join("index.html"),
            "<!doctype html><div id=root></div>",
        )
        .unwrap();
        std::fs::write(dir.path().join("assets/index-A.js"), "export const x = 1").unwrap();
        let api = Router::new().route("/api/x", axum::routing::get(|| async { "{}" }));
        let app = edge(serve(api, dir.path().to_path_buf()));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        for path in [
            "/",
            "/braincam/stream",
            "/assets/index-A.js",
            "/assets/gone.js",
            "/api/x",
        ] {
            let r = reqwest::get(format!("{base}{path}")).await.unwrap();
            let h = r.headers();
            let get = |k: &str| {
                h.get(k)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string()
            };
            let csp = get("content-security-policy");
            for part in [
                "default-src 'self'",
                "script-src 'self';",
                "frame-ancestors 'none'",
                "object-src 'none'",
                // Solana's public RPCs and a local chain only (review F11),
                // the local chain only for a page on this computer.
                "connect-src 'self' https://api.mainnet-beta.solana.com https://api.devnet.solana.com wss://api.mainnet-beta.solana.com wss://api.devnet.solana.com http://127.0.0.1:* http://localhost:*;",
                // Images: this site and CoinGecko's CDNs only (TM-18).
                "img-src 'self' data: blob: https://coin-images.coingecko.com https://assets.coingecko.com;",
            ] {
                assert!(csp.contains(part), "{path}: {part} in {csp}");
            }
            // Nothing wider: no scheme alone, no wildcard host.
            let connect = csp
                .split(';')
                .map(str::trim)
                .find(|d| d.starts_with("connect-src"))
                .unwrap();
            for wide in connect.split_whitespace() {
                assert!(
                    !["https:", "wss:", "http:", "ws:", "*"].contains(&wide),
                    "{wide} in {connect}"
                );
            }
            let script = csp
                .split(';')
                .map(str::trim)
                .find(|d| d.starts_with("script-src"));
            assert_eq!(script, Some("script-src 'self'"), "no inline script: {csp}");
            assert_eq!(
                get("strict-transport-security"),
                "max-age=31536000",
                "{path}"
            );
            assert_eq!(get("x-content-type-options"), "nosniff");
            assert_eq!(get("referrer-policy"), "strict-origin-when-cross-origin");
            assert_eq!(get("x-frame-options"), "DENY");
        }
    }

    /// The app with routes that answer at once or after `slow`, under an
    /// edge with a `timeout`: its address.
    async fn edged(slow: Duration, timeout: Duration) -> String {
        let wait = move || async move {
            tokio::time::sleep(slow).await;
            "{}"
        };
        let api = Router::new()
            .route("/api/x", axum::routing::get(|| async { "{}" }))
            .route("/api/v1/x", axum::routing::get(|| async { "{}" }))
            .route("/api/slow", axum::routing::get(wait).post(wait))
            .route("/api/v1/slow", axum::routing::get(wait))
            .route("/api/agent/find", axum::routing::post(|| async { "{}" }))
            .route("/mcp", axum::routing::post(|| async { "{}" }));
        let app = edge_with(api, Edge::with_timeout(timeout))
            .into_make_service_with_connect_info::<SocketAddr>();
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        base
    }

    /// Each visitor's API requests are counted at the edge, calls without a
    /// key to MCP and the agent API more tightly (threat model TM-10, TM-11).
    #[tokio::test]
    async fn the_edge_counts_each_visitors_api_requests() {
        let base = edged(Duration::ZERO, READ_TIMEOUT).await;
        let http = reqwest::Client::new();
        for i in 0..API_PER_VISITOR {
            let r = http.get(format!("{base}/api/x")).send().await.unwrap();
            assert_eq!(r.status(), 200, "request {i}");
        }
        let r = http.get(format!("{base}/api/x")).send().await.unwrap();
        assert_eq!(r.status(), 429);
        assert!(r.headers().contains_key(header::RETRY_AFTER));
        let v: serde_json::Value = r.json().await.unwrap();
        assert_eq!(v["code"], "visitor_limit");
        // /api/v1 has its own limiter; pages aren't counted.
        let r = http.get(format!("{base}/api/v1/x")).send().await.unwrap();
        assert_eq!(r.status(), 200);

        let base = edged(Duration::ZERO, READ_TIMEOUT).await;
        for path in ["/mcp", "/api/agent/find"] {
            for _ in 0..AGENT_PER_VISITOR / 2 {
                let r = http.post(format!("{base}{path}")).send().await.unwrap();
                assert_eq!(r.status(), 200);
            }
        }
        let r = http.post(format!("{base}/mcp")).send().await.unwrap();
        assert_eq!(r.status(), 429, "no key: {AGENT_PER_VISITOR} a minute");
        // With a key they count only against the API's allowance.
        let r = http
            .post(format!("{base}/mcp"))
            .bearer_auth("mba_x")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(bucket("/api/v1/stream", false), Bucket::None);
        assert_eq!(bucket("/", false), Bucket::None);
        assert_eq!(bucket("/api/agent/run", true), Bucket::Api);
    }

    /// A slow read is cut off with a 503; a POST is left to finish.
    #[tokio::test]
    async fn a_slow_read_is_answered_with_a_503() {
        let base = edged(Duration::from_millis(600), Duration::from_millis(100)).await;
        let http = reqwest::Client::new();
        let r = http.get(format!("{base}/api/slow")).send().await.unwrap();
        assert_eq!(r.status(), 503);
        let v: serde_json::Value = r.json().await.unwrap();
        assert_eq!(v["code"], "timeout");
        let r = http.post(format!("{base}/api/slow")).send().await.unwrap();
        assert_eq!(r.status(), 200);
        let r = http.get(format!("{base}/api/x")).send().await.unwrap();
        assert_eq!(r.status(), 200);
        // /api/v1 reads too (it has its own limiter, not its own timeout).
        let r = http
            .get(format!("{base}/api/v1/slow"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 503);
    }

    /// The policy sent to any address but this computer leaves the local
    /// chain out of `connect-src` (TM-18).
    #[test]
    fn the_site_s_policy_has_no_local_sources() {
        let csp = |host: Option<&str>| {
            security_headers_for(host)
                .iter()
                .find(|(k, _)| *k == header::CONTENT_SECURITY_POLICY)
                .map(|(_, v)| v.to_str().unwrap().to_string())
                .unwrap()
        };
        let site = csp(Some("pump-matrioshka.metavert.io"));
        assert!(
            site.contains("connect-src 'self' https://api.mainnet-beta.solana.com https://api.devnet.solana.com wss://api.mainnet-beta.solana.com wss://api.devnet.solana.com;"),
            "{site}"
        );
        assert!(
            !site.contains("127.0.0.1") && !site.contains("localhost"),
            "{site}"
        );
        assert_eq!(csp(None), site, "no Host: the remote policy");
        for local in [
            "127.0.0.1:4361",
            "localhost",
            "LOCALHOST:5173",
            "[::1]:4361",
        ] {
            assert!(
                csp(Some(local)).contains("http://127.0.0.1:* http://localhost:*;"),
                "{local}"
            );
        }
        assert!(!csp(Some("127.0.0.1.evil.example")).contains("127.0.0.1:*"));
    }

    #[test]
    fn the_preview_sends_the_same_headers() {
        let vite = include_str!("../../../../web/vite.config.ts");
        assert!(
            vite.contains("security-headers.json") && vite.contains("headers }"),
            "vite.config.ts"
        );
        assert_eq!(security_headers().len(), 5);
    }

    #[tokio::test]
    async fn a_deploy_never_leaves_a_page_asking_for_a_script_it_cannot_run() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("assets")).unwrap();
        std::fs::write(
            dir.path().join("index.html"),
            "<!doctype html><div id=root></div>",
        )
        .unwrap();
        std::fs::write(dir.path().join("assets/index-NEW.js"), "export const x = 1").unwrap();
        std::fs::write(dir.path().join("favicon.svg"), "<svg/>").unwrap();
        let app = serve(Router::new(), dir.path().to_path_buf());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });

        // The page: checked again every load, so a new build is seen at once.
        let (s, cc, ct, body) = get(&base, "/").await;
        assert_eq!((s, cc.as_str()), (StatusCode::OK, PAGES));
        assert!(ct.starts_with("text/html") && body.contains("root"), "{ct}");
        // Any app address is the page too, with the same rule.
        let (s, cc, _, body) = get(&base, "/braincam").await;
        assert_eq!((s, cc.as_str()), (StatusCode::OK, PAGES));
        assert!(body.contains("root"));
        // This build's script: kept for good (its name is its content).
        let (s, cc, ct, _) = get(&base, "/assets/index-NEW.js").await;
        assert_eq!((s, cc.as_str()), (StatusCode::OK, ASSETS));
        assert!(ct.contains("javascript"), "{ct}");
        // A script from an older build: a 404, never the page, never stored.
        let (s, cc, ct, body) = get(&base, "/assets/index-OLD.js").await;
        assert_eq!((s, cc.as_str()), (StatusCode::NOT_FOUND, MISSING));
        assert!(
            !ct.starts_with("text/html") && !body.contains("root"),
            "{ct} {body}"
        );
        // Other files are served, checked again on use.
        let (s, cc, _, _) = get(&base, "/favicon.svg").await;
        assert_eq!((s, cc.as_str()), (StatusCode::OK, PAGES));
    }
}
