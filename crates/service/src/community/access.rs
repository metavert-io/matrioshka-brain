//! Who may use what: the one place that decides it.
//!
//! The brain runs one of three ways ([`Setup`]), told apart by its settings
//! alone:
//!
//! - **An own copy** (no `MB_COMMUNITY_MINT`): there is no token, so nothing
//!   is held, staked, voted on or refused for want of one. The copy's owner
//!   uses everything with no login ([`is_owner`]); anyone else reads, and
//!   whatever spends the owner's keys or changes something needs the owner's
//!   token ([`visitor_layer`]). The only limits are the owner's own budgets.
//! - **A community** (`MB_COMMUNITY_MINT`): holders sign in with a wallet,
//!   and [`weigh`] compares what the wallet holds or stakes with a feature's
//!   minimum.
//! - **A community with a badge** (`MB_COMMUNITY_BADGE_MINT` too).
//!
//! None of this touches what the owner's token, an agent's scope or an
//! approval guards: trading, policies, the mandate and the settings ask for
//! the token in every set-up.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use super::site::{Open, hostname, loopback};
use super::{Community, dev};
use crate::{Caller, Service, ServiceError};

/// The "wallet" an own copy's owner acts as wherever a wallet keys a row
/// (asks, watchlists, strategies, developer keys): Solana's System Program,
/// an address no one has the key to.
pub const OWNER: &str = "11111111111111111111111111111111";

/// Whether `wallet` is a person's, so its coins and trades can be read: an
/// own copy's owner has none.
pub fn real_wallet(wallet: &str) -> bool {
    wallet != OWNER && super::is_address(wallet)
}

/// What an own copy's owner is told where a signed-in wallet is needed.
pub const NO_WALLET: &str = "This copy of the brain has no wallet sign-in, so there is no wallet of yours to read. Wallet Forensics reads any wallet by its address.";

/// How this brain is set up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setup {
    Own,
    Community,
    CommunityBadge,
}

impl Setup {
    pub fn name(self) -> &'static str {
        match self {
            Setup::Own => "own",
            Setup::Community => "community",
            Setup::CommunityBadge => "community_badge",
        }
    }
}

pub fn setup(c: &Community) -> Setup {
    match (c.has_token(), c.badge().is_some()) {
        (false, _) => Setup::Own,
        (true, false) => Setup::Community,
        (true, true) => Setup::CommunityBadge,
    }
}

/// How a wallet's tokens compare with a feature's minimum.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// There is no token: nothing to compare.
    Open,
    Enough,
    /// One of the site's own wallets (`treasury`, `operator`).
    SiteWallet(&'static str),
    Below,
    /// The chain couldn't be read.
    Unread,
}

impl Verdict {
    pub fn ok(&self) -> bool {
        matches!(self, Verdict::Open | Verdict::Enough)
    }
}

/// Whether `wallet`, with `have` tokens counted for the feature (`None`:
/// couldn't be read), reaches `min`. `some`: having none is never enough,
/// even with a minimum of 0.
pub fn weigh(c: &Community, wallet: &str, have: Option<f64>, min: f64, some: bool) -> Verdict {
    if !c.has_token() {
        return Verdict::Open;
    }
    if let Some(why) = c.exclusion(wallet) {
        return Verdict::SiteWallet(why);
    }
    enough(have, min, some)
}

/// [`weigh`] without the wallet, for a count already known to be a
/// holder's.
pub fn enough(have: Option<f64>, min: f64, some: bool) -> Verdict {
    match have {
        None => Verdict::Unread,
        Some(h) if h >= min && (!some || h > 0.0) => Verdict::Enough,
        Some(_) => Verdict::Below,
    }
}

/// Headers a proxy or a tunnel adds: a request carrying one didn't start on
/// this computer.
const FORWARDED: &[&str] = &[
    "forwarded",
    "x-forwarded-for",
    "x-forwarded-host",
    "x-real-ip",
    "cf-connecting-ip",
    "fly-client-ip",
    "tailscale-user-login",
];

/// Whether the request was made on this computer, to this computer, by this
/// site's own page or by a program:
///
/// - its `Host` is a loopback name. A page on another site whose name was
///   pointed at 127.0.0.1 (DNS rebinding) still sends its own name;
/// - its `Origin`, when it has one, is that same host and port. Another
///   site's page, or another local app's, sends its own;
/// - a browser says nothing else about it: `Sec-Fetch-Site`, which pages
///   can't set, is `same-origin` or `none` when present (a cross-site GET
///   carries no `Origin`);
/// - no proxy passed it on.
///
/// The peer's address decides nothing: in Docker it is the bridge's.
pub fn local_request(h: &HeaderMap) -> bool {
    let mut hosts = h.get_all(header::HOST).iter();
    let (Some(host), None) = (hosts.next().and_then(|v| v.to_str().ok()), hosts.next()) else {
        return false;
    };
    let host = host.trim();
    if !loopback(host) || FORWARDED.iter().any(|k| h.contains_key(*k)) {
        return false;
    }
    if let Some(s) = h.get("sec-fetch-site")
        && !matches!(s.to_str(), Ok("same-origin" | "none"))
    {
        return false;
    }
    let mut origins = h.get_all(header::ORIGIN).iter();
    match (origins.next().map(|v| v.to_str()), origins.next()) {
        (None, _) => true,
        (Some(Ok(o)), None) => o
            .strip_prefix("http://")
            .or_else(|| o.strip_prefix("https://"))
            .is_some_and(|o| o.eq_ignore_ascii_case(host)),
        _ => false,
    }
}

/// Whether an own copy is open to this request with no login (`MB_OPEN`).
/// Never on a community's brain.
pub fn is_open(c: &Community, h: &HeaderMap) -> bool {
    if c.has_token() {
        return false;
    }
    match c.site.open {
        Open::Never => false,
        Open::Local => local_request(h),
        // Everyone may use it, but not another site's page through a
        // visitor's browser.
        Open::Everyone => same_site(h),
    }
}

/// For `MB_OPEN=1`: the `Origin`, when there is one, is the `Host` asked,
/// and the browser doesn't call it another site's request.
fn same_site(h: &HeaderMap) -> bool {
    if let Some(s) = h.get("sec-fetch-site")
        && !matches!(s.to_str(), Ok("same-origin" | "none"))
    {
        return false;
    }
    let host = h.get(header::HOST).and_then(|v| v.to_str().ok());
    match h.get(header::ORIGIN).map(|v| v.to_str()) {
        None => true,
        Some(Ok(o)) => host.is_some_and(|host| {
            o.split_once("://")
                .is_some_and(|(_, o)| hostname(o) == hostname(host))
        }),
        Some(Err(_)) => false,
    }
}

/// Whether the request is an own copy's owner: it is open to them, or they
/// sent the owner's token.
pub fn is_owner(svc: &Service, c: &Community, h: &HeaderMap) -> bool {
    !c.has_token() && (is_open(c, h) || matches!(svc.caller(dev::bearer(h)), Caller::Owner))
}

/// The words a visitor to someone's own copy gets for what only its owner
/// may do.
pub const OWNERS_ONLY: &str = "This is someone's own copy of the brain: you can read it, but this needs its owner's token (or open it on the computer it runs on).";

pub fn owners_only() -> ServiceError {
    ServiceError::Scope(OWNERS_ONLY.into())
}

/// The reads that spend the owner's keys on demand: they read the chain or
/// a paid source for whatever they are asked. A map asked for with
/// `stored=1` is only looked up (`ownership::http`: it never starts a build).
fn spends(path: &str, query: Option<&str>) -> bool {
    let map = ["/api/community/ownership/", "/api/v1/ownership/"]
        .iter()
        .any(|p| path.starts_with(p));
    if map
        && query.is_some_and(|q| {
            q.split('&')
                .any(|p| matches!(p, "stored=1" | "stored=true"))
        })
    {
        return false;
    }
    [
        "/api/community/check/",
        "/api/community/ownership/",
        "/api/community/facts/exit/",
        "/api/community/facts/creator/",
        "/api/community/facts/wallet/",
        "/api/v1/ownership",
        "/api/v1/checks/",
    ]
    .iter()
    .any(|p| path.starts_with(p))
        && !path.ends_with("/schema.json")
}

/// On an own copy, everything under `/api/community` and `/api/v1` that
/// changes something or spends the owner's keys is the owner's ([`is_owner`])
/// or a key's they gave out. A community's brain is untouched.
pub async fn visitor_layer(State(svc): State<Service>, req: Request, next: Next) -> Response {
    let Some(c) = svc.dev.community().filter(|c| !c.has_token()) else {
        return next.run(req).await;
    };
    let path = req.uri().path();
    let read = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    let ours = path.starts_with("/api/community") || path.starts_with("/api/v1");
    // A browser's preflight carries no token; the request after it does.
    let preflight = *req.method() == Method::OPTIONS;
    if ours
        && !preflight
        && (!read || spends(path, req.uri().query()))
        && !is_owner(&svc, &c, req.headers())
    {
        let keyed = path.starts_with("/api/v1")
            && !matches!(
                super::ownership::http::who_of(&svc, req.headers()).await,
                super::ownership::serve::Who::Visitor(_)
            );
        if !keyed {
            return refusal();
        }
    }
    next.run(req).await
}

pub fn refusal() -> Response {
    let mut r = (
        StatusCode::FORBIDDEN,
        axum::Json(json!({"error": OWNERS_ONLY, "code": "owner_only"})),
    )
        .into_response();
    r.headers_mut().insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut m = HeaderMap::new();
        for (k, v) in pairs {
            m.append(*k, v.parse().unwrap());
        }
        m
    }

    #[test]
    fn a_request_made_here_is_local() {
        for ok in [
            h(&[("host", "127.0.0.1:4361")]),
            h(&[
                ("host", "localhost:4361"),
                ("origin", "http://localhost:4361"),
            ]),
            h(&[("host", "[::1]:4361"), ("origin", "http://[::1]:4361")]),
            h(&[
                ("host", "localhost:4361"),
                ("origin", "http://localhost:4361"),
                ("sec-fetch-site", "same-origin"),
            ]),
            h(&[("host", "localhost:4361"), ("sec-fetch-site", "none")]),
        ] {
            assert!(local_request(&ok), "{ok:?}");
        }
    }

    #[test]
    fn rebinding_other_sites_and_proxies_are_not_local() {
        for no in [
            // DNS rebinding: the page's own name, whatever it resolves to.
            h(&[("host", "evil.example:4361")]),
            h(&[
                ("host", "evil.example:4361"),
                ("origin", "http://evil.example:4361"),
                ("sec-fetch-site", "same-origin"),
            ]),
            h(&[("host", "localhost.evil.example")]),
            h(&[("host", "127.0.0.1.nip.io:4361")]),
            // Another site's page, or another app on this computer.
            h(&[
                ("host", "localhost:4361"),
                ("origin", "https://evil.example"),
            ]),
            h(&[
                ("host", "localhost:4361"),
                ("origin", "http://localhost:3000"),
            ]),
            h(&[
                ("host", "localhost:4361"),
                ("origin", "http://127.0.0.1:4361"),
            ]),
            h(&[("host", "localhost:4361"), ("origin", "null")]),
            // A cross-site GET (an image, a script) has no Origin.
            h(&[("host", "localhost:4361"), ("sec-fetch-site", "cross-site")]),
            h(&[("host", "localhost:4361"), ("sec-fetch-site", "same-site")]),
            // Passed on by a proxy or a tunnel.
            h(&[
                ("host", "localhost:4361"),
                ("x-forwarded-for", "203.0.113.7"),
            ]),
            h(&[
                ("host", "localhost:4361"),
                ("cf-connecting-ip", "203.0.113.7"),
            ]),
            h(&[("host", "localhost:4361"), ("tailscale-user-login", "a")]),
            // The house's network, no Host, two of them.
            h(&[("host", "192.168.1.20:4361")]),
            h(&[("host", "0.0.0.0:4361")]),
            h(&[]),
            h(&[("host", "localhost"), ("host", "evil.example")]),
            h(&[
                ("host", "localhost"),
                ("origin", "http://localhost"),
                ("origin", "https://evil.example"),
            ]),
        ] {
            assert!(!local_request(&no), "{no:?}");
        }
    }

    #[test]
    fn open_to_everyone_still_refuses_another_sites_page() {
        assert!(same_site(&h(&[("host", "my.example")])));
        assert!(same_site(&h(&[
            ("host", "my.example"),
            ("origin", "https://my.example")
        ])));
        assert!(!same_site(&h(&[
            ("host", "my.example"),
            ("origin", "https://evil.example")
        ])));
        assert!(!same_site(&h(&[
            ("host", "my.example"),
            ("sec-fetch-site", "cross-site")
        ])));
    }

    #[test]
    fn a_count_is_weighed() {
        assert_eq!(enough(Some(5.0), 5.0, true), Verdict::Enough);
        assert_eq!(enough(Some(4.9), 5.0, true), Verdict::Below);
        assert_eq!(enough(Some(0.0), 0.0, true), Verdict::Below);
        assert_eq!(enough(Some(0.0), 0.0, false), Verdict::Enough);
        assert_eq!(enough(None, 0.0, false), Verdict::Unread);
        assert_eq!(enough(Some(f64::NAN), 0.0, false), Verdict::Below);
    }

    #[test]
    fn what_spends_is_known() {
        for p in [
            "/api/community/check/abc",
            "/api/v1/ownership/abc",
            "/api/v1/ownership",
        ] {
            assert!(spends(p, None), "{p}");
        }
        for p in [
            "/api/community/forensics/coin/abc",
            "/api/v1/ownership/schema.json",
            "/api/community",
        ] {
            assert!(!spends(p, None), "{p}");
        }
        let map = "/api/community/ownership/abc";
        assert!(!spends(map, Some("stored=1")));
        assert!(!spends("/api/v1/ownership/abc", Some("at=1h&stored=true")));
        for q in ["stored=0", "stored=", "notstored=1", "stored=10", "depth=5"] {
            assert!(spends(map, Some(q)), "{q}");
        }
        assert!(spends("/api/community/check/abc", Some("stored=1")));
    }
}
