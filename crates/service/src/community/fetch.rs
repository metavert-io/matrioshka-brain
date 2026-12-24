//! The allow-listed fetcher: the only way community code reads a URL that
//! came from outside (a coin's metadata and image now; trend sources, READMEs
//! and the like later). Built general: each use passes its own [`Rules`].
//!
//! What every fetch holds to:
//! - https only, the default port, no user or password in the URL, and the
//!   host on the use's allow list (`ipfs.io` exactly, or `*.mypinata.cloud`
//!   for any name under it). An IP address as the host is refused.
//! - The host's addresses come from DNS through [`PublicOnly`], which drops
//!   every address that isn't public (loopback, private ranges, link-local,
//!   CGNAT and Tailscale's 100.64/10, unique-local and link-local IPv6,
//!   multicast, documentation and reserved ranges, IPv4 inside IPv6). The
//!   connection is made to those checked addresses, so a name can't resolve
//!   to a public address for the check and a private one for the request.
//!   No proxy is used (a proxy would resolve the name itself).
//! - No automatic redirects: each `Location` is checked like the first URL
//!   (scheme, host on the list) and followed at most `max_redirects` times.
//! - A size cap (a `Content-Length` over it is refused before reading; the
//!   body is read in pieces and dropped the moment it passes the cap,
//!   decompressed bytes counted) and a time cap over the whole fetch.
//! - The answer's `Content-Type` must start with one of the use's types;
//!   [`image_kind`] reads an image's first bytes for what it really is.
//! - A User-Agent naming the site, never a person.
//!
//! Daily caps per use: [`Fetcher::get_within`] takes one from the day's
//! count for its kind (`community_fetch_days`) before it fetches, and
//! refuses at the cap. [`keep`] stores what was fetched as evidence.
//!
//! An API that needs a key or a token in a header, or a form POST (an
//! access token's request) or a JSON POST, goes through [`Fetcher::send`]
//! with a [`Request`]: the same rules, and never a redirect (a header must
//! not reach another host). A request never prints its headers or body.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use mb_store::NewEvidence;
use reqwest::Url;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use serde_json::{Value, json};

use crate::Service;

/// What one use of the fetcher allows.
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    /// Hosts allowed: `example.com` exactly, `*.example.com` for names under it.
    pub hosts: Vec<String>,
    pub max_bytes: usize,
    pub timeout: Duration,
    /// Content types allowed, as prefixes (`image/`, `application/json`).
    pub types: Vec<String>,
    pub max_redirects: usize,
}

/// A fetched answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Fetched {
    /// The URL that answered (after any redirects).
    pub url: String,
    pub host: String,
    pub status: u16,
    pub content_type: String,
    pub bytes: Vec<u8>,
    pub ms: u64,
}

/// A request beyond a plain GET (see the module doc). Its headers and form
/// may hold secrets: it has no `Debug`, and nothing logs it.
#[derive(Clone, Default)]
pub struct Request {
    /// POST (a form) instead of GET.
    pub post: bool,
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// A form body (`application/x-www-form-urlencoded`), POST only.
    pub form: Vec<(String, String)>,
    /// A JSON body: sent as a POST (`application/json`) in place of a form.
    pub json: Option<Value>,
    /// HTTP basic authentication (user, password).
    pub basic: Option<(String, String)>,
}

impl Request {
    /// A GET of `url` with `headers`.
    pub fn get(url: impl Into<String>, headers: Vec<(String, String)>) -> Request {
        Request {
            url: url.into(),
            headers,
            ..Default::default()
        }
    }
}

/// Why a fetch didn't happen or gave nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum FetchError {
    /// Not a URL the rules allow (scheme, port, credentials, host).
    NotAllowed(String),
    /// The host has no public address, or didn't resolve.
    NoPublicAddress,
    TooLarge,
    WrongType(String),
    Status(u16),
    TooManyRedirects,
    Timeout,
    Network,
    /// Today's fetches for this kind are used up.
    DailyCap,
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::NotAllowed(why) => write!(f, "not allowed: {why}"),
            FetchError::NoPublicAddress => write!(f, "the host has no public address"),
            FetchError::TooLarge => write!(f, "too large"),
            FetchError::WrongType(t) => write!(f, "not an allowed type ({t})"),
            FetchError::Status(s) => write!(f, "HTTP {s}"),
            FetchError::TooManyRedirects => write!(f, "too many redirects"),
            FetchError::Timeout => write!(f, "took too long"),
            FetchError::Network => write!(f, "couldn't be reached"),
            FetchError::DailyCap => write!(f, "today's fetches are used up"),
        }
    }
}

impl std::error::Error for FetchError {}

/// Whether an address is on the public internet.
pub fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => public_v6(v6),
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || a == 0
        || (a == 100 && (64..128).contains(&b)) // CGNAT, Tailscale
        || (a == 192 && b == 0 && c == 0) // IETF protocol assignments
        || (a == 198 && (b == 18 || b == 19)) // benchmarking
        || a >= 240) // reserved
}

fn public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return public_v4(v4);
    }
    let s = ip.segments();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00 // unique local (Fly's 6PN among them)
        || (s[0] & 0xffc0) == 0xfe80 // link-local
        || (s[0] & 0xffc0) == 0xfec0 // site-local (deprecated)
        || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
        || (s[0] == 0x2001 && s[1] == 0) // Teredo
        || s[0] == 0x2002 // 6to4
        || (s[0] == 0x0064 && s[1] == 0xff9b) // NAT64
        || (s[0] == 0 && s[1] == 0 && s[2] == 0 && s[3] == 0 && s[4] == 0 && s[5] == 0)) // IPv4-compatible
}

/// Whether `host` is on `list` (`name` exactly, `*.name` for names under it).
pub fn host_allowed(host: &str, list: &[String]) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    list.iter().any(|h| {
        let h = h.trim().to_ascii_lowercase();
        match h.strip_prefix("*.") {
            Some(suffix) => {
                host.len() > suffix.len() + 1
                    && host.ends_with(suffix)
                    && host.as_bytes()[host.len() - suffix.len() - 1] == b'.'
            }
            None => host == h,
        }
    })
}

/// What an image's first bytes say it is: `image/png`, `image/jpeg`,
/// `image/gif` or `image/webp` (the kinds a model reads), else `None`.
pub fn image_kind(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some("image/png")
    } else if b.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// DNS that answers only with public addresses (and, in tests, the names it
/// was told to send to a local server).
#[derive(Clone, Default)]
pub struct PublicOnly {
    overrides: Arc<HashMap<String, SocketAddr>>,
}

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_ascii_lowercase();
        let fixed = self.overrides.get(&host).copied();
        Box::pin(async move {
            if let Some(a) = fixed {
                return Ok(Box::new(std::iter::once(a)) as Addrs);
            }
            let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|a| public_ip(a.ip()))
                .collect();
            if found.is_empty() {
                return Err(Box::new(std::io::Error::other("no public address"))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

/// The fetcher (cheap to clone).
#[derive(Clone)]
pub struct Fetcher {
    client: reqwest::Client,
    /// Tests: plain http and these names' local servers allowed.
    test_hosts: Arc<HashMap<String, SocketAddr>>,
}

impl Default for Fetcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Fetcher {
    pub fn new() -> Fetcher {
        Self::build(HashMap::new())
    }

    /// Tests only: `hosts` resolve to these local addresses and are asked
    /// over plain http on their server's port (an https URL included), any
    /// port allowed. Every other rule holds.
    #[doc(hidden)]
    pub fn for_tests(hosts: &[(&str, SocketAddr)]) -> Fetcher {
        Self::build(
            hosts
                .iter()
                .map(|(h, a)| (h.to_ascii_lowercase(), *a))
                .collect(),
        )
    }

    fn build(test_hosts: HashMap<String, SocketAddr>) -> Fetcher {
        let test_hosts = Arc::new(test_hosts);
        let client = reqwest::Client::builder()
            .user_agent(super::site::user_agent())
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .dns_resolver(PublicOnly {
                overrides: test_hosts.clone(),
            })
            .build()
            .expect("the fetcher's HTTP client");
        Fetcher { client, test_hosts }
    }

    /// Whether `url` may be fetched under `rules`: its parsed form.
    pub fn check(&self, url: &str, rules: &Rules) -> Result<Url, FetchError> {
        let u = Url::parse(url.trim()).map_err(|_| FetchError::NotAllowed("not a URL".into()))?;
        let host = u
            .host_str()
            .ok_or_else(|| FetchError::NotAllowed("no host".into()))?
            .to_ascii_lowercase();
        let test = self.test_hosts.contains_key(&host);
        match u.scheme() {
            "https" => {}
            "http" if test => {}
            s => return Err(FetchError::NotAllowed(format!("{s} isn't https"))),
        }
        if !u.username().is_empty() || u.password().is_some() {
            return Err(FetchError::NotAllowed("credentials in the URL".into()));
        }
        if u.port().is_some() && !test {
            return Err(FetchError::NotAllowed("a port other than 443".into()));
        }
        if host.parse::<IpAddr>().is_ok() || host.starts_with('[') {
            return Err(FetchError::NotAllowed("an address, not a name".into()));
        }
        if !host_allowed(&host, &rules.hosts) {
            return Err(FetchError::NotAllowed(format!("{host} isn't on the list")));
        }
        Ok(u)
    }

    /// Where a request for `u` goes: `u` itself, except that a test host
    /// is asked over plain http on its local server's port.
    fn target(&self, u: &Url) -> Url {
        let host = u.host_str().unwrap_or("").to_ascii_lowercase();
        match self.test_hosts.get(&host) {
            Some(a) => {
                let mut t = u.clone();
                let _ = t.set_scheme("http");
                let _ = t.set_port(Some(a.port()));
                t
            }
            None => u.clone(),
        }
    }

    /// GETs `url` under `rules` (see the module's rules).
    pub async fn get(&self, url: &str, rules: &Rules) -> Result<Fetched, FetchError> {
        self.get_with(url, rules, &[]).await
    }

    /// [`get`](Self::get) with extra request headers (a key for an API,
    /// say). They go only to the first URL's host: a redirect to any other
    /// host is asked without them.
    pub async fn get_with(
        &self,
        url: &str,
        rules: &Rules,
        headers: &[(&str, &str)],
    ) -> Result<Fetched, FetchError> {
        match tokio::time::timeout(rules.timeout, self.get_inner(url, rules, headers)).await {
            Ok(r) => r,
            Err(_) => Err(FetchError::Timeout),
        }
    }

    async fn get_inner(
        &self,
        url: &str,
        rules: &Rules,
        headers: &[(&str, &str)],
    ) -> Result<Fetched, FetchError> {
        let started = Instant::now();
        let mut u = self.check(url, rules)?;
        let first = u.host_str().unwrap_or("").to_ascii_lowercase();
        let mut hops = 0;
        let resp = loop {
            let mut req = self
                .client
                .get(self.target(&u))
                .header(reqwest::header::ACCEPT, rules.types.join(", "));
            if u.host_str().is_some_and(|h| h.eq_ignore_ascii_case(&first)) {
                for (k, v) in headers {
                    req = req.header(*k, *v);
                }
            }
            let r = req.send().await.map_err(|e| {
                if e.is_timeout() {
                    FetchError::Timeout
                } else if is_dns(&e) {
                    FetchError::NoPublicAddress
                } else {
                    FetchError::Network
                }
            })?;
            if !r.status().is_redirection() {
                break r;
            }
            hops += 1;
            if hops > rules.max_redirects {
                return Err(FetchError::TooManyRedirects);
            }
            let to = r
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or(FetchError::Status(r.status().as_u16()))?;
            let next = u
                .join(to)
                .map_err(|_| FetchError::NotAllowed("a bad redirect".into()))?;
            u = self.check(next.as_str(), rules)?;
        };
        Self::body(resp, &u, rules, started).await
    }

    /// Reads an answer under `rules`: its status, type and size.
    async fn body(
        mut resp: reqwest::Response,
        u: &Url,
        rules: &Rules,
        started: Instant,
    ) -> Result<Fetched, FetchError> {
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(FetchError::Status(status));
        }
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if !rules
            .types
            .iter()
            .any(|t| content_type.starts_with(&t.to_ascii_lowercase()))
        {
            return Err(FetchError::WrongType(if content_type.is_empty() {
                "none".into()
            } else {
                content_type.chars().take(60).collect()
            }));
        }
        if resp
            .content_length()
            .is_some_and(|n| n > rules.max_bytes as u64)
        {
            return Err(FetchError::TooLarge);
        }
        let mut bytes: Vec<u8> = vec![];
        loop {
            match resp.chunk().await {
                Ok(Some(c)) => {
                    if bytes.len() + c.len() > rules.max_bytes {
                        return Err(FetchError::TooLarge);
                    }
                    bytes.extend_from_slice(&c);
                }
                Ok(None) => break,
                Err(e) if e.is_timeout() => return Err(FetchError::Timeout),
                Err(_) => return Err(FetchError::Network),
            }
        }
        Ok(Fetched {
            host: u.host_str().unwrap_or("").to_string(),
            url: u.to_string(),
            status,
            content_type,
            bytes,
            ms: started.elapsed().as_millis() as u64,
        })
    }

    /// [`get`](Self::get) after taking one from today's fetches of `kind`
    /// (at most `cap` a UTC day): refused with [`FetchError::DailyCap`] at
    /// the cap. A refused URL counts nothing; one that fails counts.
    pub async fn get_within(
        &self,
        pg: &sqlx::PgPool,
        kind: &str,
        cap: i64,
        now: DateTime<Utc>,
        url: &str,
        rules: &Rules,
    ) -> Result<Fetched, FetchError> {
        self.get_within_with(pg, kind, cap, now, url, rules, &[])
            .await
    }

    /// [`get_within`](Self::get_within) with extra request headers, sent
    /// as [`get_with`](Self::get_with) sends them.
    #[allow(clippy::too_many_arguments)]
    pub async fn get_within_with(
        &self,
        pg: &sqlx::PgPool,
        kind: &str,
        cap: i64,
        now: DateTime<Utc>,
        url: &str,
        rules: &Rules,
        headers: &[(&str, &str)],
    ) -> Result<Fetched, FetchError> {
        self.check(url, rules)?;
        match mb_store::community_narratives::fetch_spend(pg, now.date_naive(), kind, cap).await {
            Ok(Some(_)) => {}
            Ok(None) => return Err(FetchError::DailyCap),
            Err(e) => {
                tracing::warn!(error = %e, kind, "fetch: today's count couldn't be read");
                return Err(FetchError::Network);
            }
        }
        self.get_with(url, rules, headers).await
    }
}

impl Fetcher {
    /// Sends `req` under `rules` (see [`Request`]): the URL checked like a
    /// GET's, its headers, form and basic authentication added, no redirect
    /// followed (a redirect answers [`FetchError::Status`]).
    pub async fn send(&self, req: &Request, rules: &Rules) -> Result<Fetched, FetchError> {
        match tokio::time::timeout(rules.timeout, self.send_inner(req, rules)).await {
            Ok(r) => r,
            Err(_) => Err(FetchError::Timeout),
        }
    }

    async fn send_inner(&self, req: &Request, rules: &Rules) -> Result<Fetched, FetchError> {
        let started = Instant::now();
        let u = self.check(&req.url, rules)?;
        let target = self.target(&u);
        let mut b = if let Some(j) = &req.json {
            self.client
                .post(target)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(serde_json::to_vec(j).unwrap_or_default())
        } else if req.post {
            self.client
                .post(target)
                .header(
                    reqwest::header::CONTENT_TYPE,
                    "application/x-www-form-urlencoded",
                )
                .body(form_body(&req.form))
        } else {
            self.client.get(target)
        };
        b = b.header(reqwest::header::ACCEPT, rules.types.join(", "));
        for (k, v) in &req.headers {
            b = b.header(k.as_str(), v.as_str());
        }
        if let Some((user, pass)) = &req.basic {
            b = b.basic_auth(user, Some(pass));
        }
        let resp = b.send().await.map_err(|e| {
            if e.is_timeout() {
                FetchError::Timeout
            } else if is_dns(&e) {
                FetchError::NoPublicAddress
            } else {
                FetchError::Network
            }
        })?;
        Self::body(resp, &u, rules, started).await
    }

    /// [`send`](Self::send) within today's fetches of `kind` (as
    /// [`get_within`](Self::get_within)).
    pub async fn send_within(
        &self,
        pg: &sqlx::PgPool,
        kind: &str,
        cap: i64,
        now: DateTime<Utc>,
        req: &Request,
        rules: &Rules,
    ) -> Result<Fetched, FetchError> {
        self.check(&req.url, rules)?;
        match mb_store::community_narratives::fetch_spend(pg, now.date_naive(), kind, cap).await {
            Ok(Some(_)) => {}
            Ok(None) => return Err(FetchError::DailyCap),
            Err(e) => {
                tracing::warn!(error = %e, kind, "fetch: today's count couldn't be read");
                return Err(FetchError::Network);
            }
        }
        self.send(req, rules).await
    }
}

/// A form body (`application/x-www-form-urlencoded`): every byte but
/// letters, digits and `-._~` percent-encoded.
pub fn form_body(form: &[(String, String)]) -> String {
    let enc = |s: &str| {
        let mut out = String::with_capacity(s.len() * 3);
        for b in s.bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        out
    };
    form.iter()
        .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn is_dns(e: &reqwest::Error) -> bool {
    let mut src: Option<&(dyn std::error::Error + 'static)> = Some(e);
    while let Some(s) = src {
        if s.to_string().contains("no public address") || s.to_string().contains("dns") {
            return true;
        }
        src = s.source();
    }
    false
}

/// Stores what was fetched as evidence (`source` "fetch", the host as its
/// endpoint, the URL in its params): its hash, or `None` if it couldn't be
/// kept.
pub async fn keep(svc: &Service, kind: &str, f: &Fetched, at: DateTime<Utc>) -> Option<[u8; 32]> {
    svc.store
        .evidence
        .put(NewEvidence {
            source: "fetch",
            endpoint: &f.host,
            params: json!({"url": f.url, "kind": kind, "content_type": f.content_type}),
            status: f.status as i32,
            fetched_at: at,
            latency_ms: Some(f.ms.min(i32::MAX as u64) as i32),
            items: 1,
            bytes: &f.bytes,
        })
        .await
        .map_err(|e| tracing::warn!(error = %e, "fetch: evidence not kept"))
        .ok()
}

/// What [`keep_parsed`] stores: the answer's size and SHA-256 (so anyone
/// can check it against their own read of the URL) and only the `fields`
/// the brain took from it, never its bytes.
pub fn parsed_record(f: &Fetched, fields: Value) -> Value {
    use sha2::Digest;
    json!({
        "format": "mb-fetch-parsed/1",
        "url": f.url,
        "status": f.status,
        "content_type": f.content_type,
        "bytes": f.bytes.len(),
        "sha256": crate::community::graduations::hex(&sha2::Sha256::digest(&f.bytes)),
        "fields": fields,
    })
}

/// Stores what was taken from a fetched answer instead of the answer
/// itself ([`parsed_record`]): for outside content the site shouldn't
/// republish (pictures, web pages, people's names and emails). Its hash, or
/// `None` if it couldn't be kept.
pub async fn keep_parsed(
    svc: &Service,
    kind: &str,
    f: &Fetched,
    fields: Value,
    at: DateTime<Utc>,
) -> Option<[u8; 32]> {
    let rec = parsed_record(f, fields);
    let bytes = serde_json::to_vec(&rec).ok()?;
    svc.store
        .evidence
        .put(NewEvidence {
            source: "fetch",
            endpoint: &f.host,
            params: json!({"url": f.url, "kind": kind, "content_type": "application/json",
                "parsed": true}),
            status: f.status as i32,
            fetched_at: at,
            latency_ms: Some(f.ms.min(i32::MAX as u64) as i32),
            items: 1,
            bytes: &bytes,
        })
        .await
        .map_err(|e| tracing::warn!(error = %e, "fetch: evidence not kept"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::http::{StatusCode, header};
    use axum::response::IntoResponse;
    use axum::routing::get;

    fn rules(hosts: &[&str], types: &[&str]) -> Rules {
        Rules {
            hosts: hosts.iter().map(|h| h.to_string()).collect(),
            max_bytes: 1000,
            timeout: Duration::from_secs(3),
            types: types.iter().map(|t| t.to_string()).collect(),
            max_redirects: 2,
        }
    }

    #[test]
    fn only_public_addresses_pass() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "100.101.102.103",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "192.0.0.8",
            "198.18.0.1",
            "240.0.0.1",
            "::1",
            "::",
            "fc00::1",
            "fdaa::3",
            "fe80::1",
            "ff02::1",
            "::ffff:10.0.0.1",
            "::ffff:127.0.0.1",
            "64:ff9b::a00:1",
            "2001:db8::1",
            "2002:a00:1::",
            "2001:0:1::1",
        ] {
            assert!(!public_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "104.16.1.1", "2606:4700::1111", "::ffff:8.8.8.8"] {
            assert!(public_ip(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn hosts_match_exactly_or_under_a_wildcard() {
        let list = vec!["ipfs.io".to_string(), "*.mypinata.cloud".to_string()];
        assert!(host_allowed("ipfs.io", &list));
        assert!(host_allowed("IPFS.IO.", &list));
        assert!(!host_allowed("evil-ipfs.io", &list));
        assert!(!host_allowed("ipfs.io.evil.com", &list));
        assert!(host_allowed("pump.mypinata.cloud", &list));
        assert!(host_allowed("a.b.mypinata.cloud", &list));
        assert!(!host_allowed("mypinata.cloud", &list));
        assert!(!host_allowed("xmypinata.cloud", &list));
    }

    #[test]
    fn urls_are_checked_before_anything_is_sent() {
        let f = Fetcher::new();
        let r = rules(&["ipfs.io"], &["application/json"]);
        assert!(f.check("https://ipfs.io/ipfs/Qm", &r).is_ok());
        for bad in [
            "http://ipfs.io/ipfs/Qm",
            "ftp://ipfs.io/x",
            "https://user:pw@ipfs.io/x",
            "https://ipfs.io:8443/x",
            "https://1.1.1.1/x",
            "https://[2606:4700::1111]/x",
            "https://example.com/x",
            "file:///etc/passwd",
            "not a url",
        ] {
            assert!(
                matches!(f.check(bad, &r), Err(FetchError::NotAllowed(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn images_are_known_by_their_bytes() {
        assert_eq!(
            image_kind(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0]),
            Some("image/png")
        );
        assert_eq!(image_kind(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(image_kind(b"GIF89a..."), Some("image/gif"));
        assert_eq!(image_kind(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(image_kind(b"<svg xmlns="), None);
        assert_eq!(image_kind(b""), None);
    }

    /// A local server standing in for an outside host.
    async fn server() -> SocketAddr {
        let app = Router::new()
            .route(
                "/meta.json",
                get(|| async { ([(header::CONTENT_TYPE, "application/json")], "{\"a\":1}") }),
            )
            .route(
                "/big.json",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE, "application/json")],
                        "x".repeat(5000),
                    )
                }),
            )
            .route(
                "/page",
                get(|| async { ([(header::CONTENT_TYPE, "text/html")], "<html>") }),
            )
            .route(
                "/to-meta",
                get(|| async {
                    (StatusCode::FOUND, [(header::LOCATION, "/meta.json")]).into_response()
                }),
            )
            .route(
                "/to-evil",
                get(|| async {
                    (
                        StatusCode::FOUND,
                        [(header::LOCATION, "http://evil.test/x")],
                    )
                        .into_response()
                }),
            )
            .route(
                "/loop",
                get(|| async {
                    (StatusCode::FOUND, [(header::LOCATION, "/loop")]).into_response()
                }),
            )
            .route(
                "/slow",
                get(|| async {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    "late"
                }),
            )
            .route(
                "/missing",
                get(|| async { StatusCode::NOT_FOUND.into_response() }),
            )
            .route(
                "/key.json",
                get(|h: axum::http::HeaderMap| async move {
                    let key = h
                        .get("x-test-key")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("none")
                        .to_string();
                    (
                        [(header::CONTENT_TYPE, "application/json")],
                        format!("{{\"key\":\"{key}\"}}"),
                    )
                }),
            )
            .route(
                "/to-other-key",
                get(|| async {
                    (
                        StatusCode::FOUND,
                        [(header::LOCATION, "http://evil.test/key.json")],
                    )
                        .into_response()
                }),
            )
            .route(
                "/echo",
                get(|h: axum::http::HeaderMap| async move {
                    let v = |k: &str| {
                        h.get(k)
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_string()
                    };
                    (
                        [(header::CONTENT_TYPE, "application/json")],
                        serde_json::json!({"client": v("client-id"), "auth": v("authorization")})
                            .to_string(),
                    )
                })
                .post(|h: axum::http::HeaderMap, body: String| async move {
                    let auth = h
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string();
                    (
                        [(header::CONTENT_TYPE, "application/json")],
                        serde_json::json!({"auth": auth, "form": body}).to_string(),
                    )
                }),
            );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        a
    }

    #[tokio::test]
    async fn fetches_hold_to_their_rules() {
        let a = server().await;
        let f = Fetcher::for_tests(&[("meta.test", a), ("evil.test", a)]);
        let url = |p: &str| format!("http://meta.test:{}{p}", a.port());
        let r = rules(&["meta.test"], &["application/json"]);
        let got = f.get(&url("/meta.json"), &r).await.unwrap();
        assert_eq!(got.bytes, b"{\"a\":1}");
        assert_eq!(got.content_type, "application/json");
        assert_eq!(got.host, "meta.test");
        // A redirect on the list is followed; one off it is refused.
        let got = f.get(&url("/to-meta"), &r).await.unwrap();
        assert!(got.url.ends_with("/meta.json"));
        assert!(matches!(
            f.get(&url("/to-evil"), &r).await,
            Err(FetchError::NotAllowed(_))
        ));
        assert_eq!(
            f.get(&url("/loop"), &r).await,
            Err(FetchError::TooManyRedirects)
        );
        assert_eq!(
            f.get(&url("/big.json"), &r).await,
            Err(FetchError::TooLarge)
        );
        assert!(matches!(
            f.get(&url("/page"), &r).await,
            Err(FetchError::WrongType(t)) if t == "text/html"
        ));
        assert_eq!(
            f.get(&url("/missing"), &r).await,
            Err(FetchError::Status(404))
        );
        let mut quick = r.clone();
        quick.timeout = Duration::from_millis(300);
        assert_eq!(f.get(&url("/slow"), &quick).await, Err(FetchError::Timeout));
        // A request with headers: they arrive, a redirect isn't followed,
        // a form POSTs with basic authentication, the URL rules hold.
        let req = Request::get(
            url("/echo"),
            vec![
                ("Client-Id".into(), "abc".into()),
                ("Authorization".into(), "Bearer t0k".into()),
            ],
        );
        let got = f.send(&req, &r).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&got.bytes).unwrap();
        assert_eq!(v["client"], "abc");
        assert_eq!(v["auth"], "Bearer t0k");
        assert_eq!(
            f.send(&Request::get(url("/to-meta"), vec![]), &r).await,
            Err(FetchError::Status(302))
        );
        let post = Request {
            post: true,
            url: url("/echo"),
            form: vec![("grant_type".into(), "client_credentials".into())],
            basic: Some(("id".into(), "secret".into())),
            ..Default::default()
        };
        let got = f.send(&post, &r).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&got.bytes).unwrap();
        assert_eq!(v["form"], "grant_type=client_credentials");
        assert!(v["auth"].as_str().unwrap().starts_with("Basic "));
        // A JSON body POSTs as JSON, with its headers.
        let post = Request {
            url: url("/echo"),
            headers: vec![("Authorization".into(), "Bearer t0k".into())],
            json: Some(serde_json::json!({"taskId": "t", "subject": {"address": "w"}})),
            ..Default::default()
        };
        let got = f.send(&post, &r).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&got.bytes).unwrap();
        assert_eq!(v["auth"], "Bearer t0k");
        let sent: serde_json::Value = serde_json::from_str(v["form"].as_str().unwrap()).unwrap();
        assert_eq!(sent["subject"]["address"], "w");
        assert!(matches!(
            f.send(&Request::get("https://example.com/x", vec![]), &r)
                .await,
            Err(FetchError::NotAllowed(_))
        ));
        // A name that isn't one of the test hosts must resolve publicly:
        // localhost doesn't.
        let lr = rules(&["localhost"], &["application/json"]);
        assert!(matches!(
            Fetcher::new().get("https://localhost/meta.json", &lr).await,
            Err(FetchError::NoPublicAddress) | Err(FetchError::Network)
        ));
    }

    #[tokio::test]
    async fn headers_go_to_the_first_host_only() {
        let a = server().await;
        let f = Fetcher::for_tests(&[("meta.test", a), ("evil.test", a)]);
        let url = |p: &str| format!("http://meta.test:{}{p}", a.port());
        let r = rules(&["meta.test", "evil.test"], &["application/json"]);
        let key = [("x-test-key", "k1")];
        let got = f.get_with(&url("/key.json"), &r, &key).await.unwrap();
        assert_eq!(got.bytes, b"{\"key\":\"k1\"}");
        // Redirected to another host on the list: asked without the key.
        let got = f.get_with(&url("/to-other-key"), &r, &key).await.unwrap();
        assert_eq!(got.host, "evil.test");
        assert_eq!(got.bytes, b"{\"key\":\"none\"}");
        // And plain `get` sends none.
        let got = f.get(&url("/key.json"), &r).await.unwrap();
        assert_eq!(got.bytes, b"{\"key\":\"none\"}");
    }
}
