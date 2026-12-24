//! The one place that knows the site's addresses and its token's words.
//!
//! - `MB_COMMUNITY_DOMAIN`: the main name. Links the brain writes (share
//!   cards, the Brief, Telegram, the API's description) carry it.
//! - `MB_COMMUNITY_ALIASES`: the site's other names, separated by commas.
//!   Everything works under every name: pages, API reads and writes, MCP,
//!   streams, and signing in (the message a wallet signs names the address
//!   the visitor is on, as wallets check it).
//! - `MB_COMMUNITY_REDIRECT`: `off` (default), `temporary` or `permanent`:
//!   whether a page opened under another name moves to the same page under
//!   the main one ([`Site::redirect`]). Only pages: never the API, MCP,
//!   sockets, files or anything but a GET or HEAD, so an open tab, a script
//!   or a badge's picture keeps working under the name it was given.
//! - `MB_COMMUNITY_SYMBOL` / `MB_COMMUNITY_NAME`: how the community's token
//!   is written. Text in this crate says `MATRIOSHKA` where the token's
//!   symbol goes; [`token`] puts the configured one there.
//! - `MB_OPEN`: who may use a copy without a token ([`Open`], `access.rs`).

use std::borrow::Cow;
use std::sync::OnceLock;

use axum::http::{HeaderMap, Method, header};

/// The token's symbol as this crate's text writes it.
pub const PLACEHOLDER: &str = "MATRIOSHKA";
/// The symbol shown when a community sets a mint and no symbol.
pub const UNNAMED: &str = "TOKEN";

/// What happens to a page opened under another of the site's names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Redirect {
    #[default]
    Off,
    /// 302, never kept by a browser.
    Temporary,
    /// 301, kept for an hour at most, so it can be taken back.
    Permanent,
}

impl Redirect {
    pub fn parse(s: Option<&str>) -> Result<Redirect, String> {
        match s.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            None | Some("" | "off") => Ok(Redirect::Off),
            Some("temporary") => Ok(Redirect::Temporary),
            Some("permanent") => Ok(Redirect::Permanent),
            Some(_) => Err("MB_COMMUNITY_REDIRECT: off, temporary or permanent".into()),
        }
    }

    pub fn status(self) -> Option<u16> {
        match self {
            Redirect::Off => None,
            Redirect::Temporary => Some(302),
            Redirect::Permanent => Some(301),
        }
    }

    pub fn cache(self) -> &'static str {
        match self {
            Redirect::Permanent => "public, max-age=3600",
            _ => "no-store",
        }
    }
}

/// Who may use a copy without a token as its owner, with no login
/// (`MB_OPEN`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Open {
    /// No one: the owner's token is always needed.
    #[default]
    Never,
    /// Requests this computer's own browser and programs make to a loopback
    /// address (`access::local_request`).
    Local,
    /// Everyone who can reach it.
    Everyone,
}

impl Open {
    /// `MB_OPEN`: `local`, `1`, `0`; unset is `local` when the brain itself
    /// listens on a loopback address only, else never.
    pub fn parse(s: Option<&str>, api_addr: Option<&str>) -> Result<Open, String> {
        match s.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("1") => Ok(Open::Everyone),
            Some("0") => Ok(Open::Never),
            Some("local") => Ok(Open::Local),
            None | Some("") => Ok(match api_addr.map(str::trim).filter(|a| !a.is_empty()) {
                None => Open::Local,
                Some(a) if loopback(a) => Open::Local,
                Some(_) => Open::Never,
            }),
            Some(_) => Err("MB_OPEN: local, 1 or 0".into()),
        }
    }
}

/// The site's names, its token's words and who a copy without a token is
/// open to.
#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    /// The main name, in lower case (`host` or `host:port`).
    pub main: String,
    /// Whether there is a community token at all.
    pub token: bool,
    /// The other names, never the main one or this computer.
    pub aliases: Vec<String>,
    pub redirect: Redirect,
    /// The token's symbol (without `$`) and its name.
    pub symbol: String,
    pub name: String,
    pub open: Open,
}

/// `Host` without its port, in lower case, no trailing dot; `[::1]` as
/// `::1`.
pub fn hostname(host: &str) -> String {
    let h = host.trim();
    let h = match h.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => h.split(':').next().unwrap_or(""),
    };
    h.trim_end_matches('.').to_ascii_lowercase()
}

/// Whether `host` (a `Host` header, or a listen address) is this computer.
pub fn loopback(host: &str) -> bool {
    matches!(hostname(host).as_str(), "localhost" | "127.0.0.1" | "::1")
}

/// A name as configured: a scheme and a trailing slash are dropped.
fn clean(s: &str) -> String {
    let s = s.trim();
    let s = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .unwrap_or(s);
    s.trim_end_matches('/').to_ascii_lowercase()
}

fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && s.contains('.')
        && s.split('.').all(|l| {
            !l.is_empty()
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
}

impl Site {
    /// The site under one name, with the token's words as this crate writes
    /// them, open to no one.
    pub fn new(main: &str) -> Site {
        Site {
            main: clean(main),
            token: true,
            aliases: vec![],
            redirect: Redirect::Off,
            symbol: PLACEHOLDER.into(),
            name: "Matrioshka".into(),
            open: Open::Never,
        }
    }

    /// `list`: names separated by commas. The main name and this computer's
    /// are dropped (they would redirect to themselves); anything else that
    /// isn't a host name is an error.
    pub fn with_aliases(mut self, list: &str) -> Result<Site, String> {
        for a in list.split(',').map(clean).filter(|a| !a.is_empty()) {
            if hostname(&a) == hostname(&self.main) || loopback(&a) || self.aliases.contains(&a) {
                continue;
            }
            if !is_name(&a) {
                return Err(format!("MB_COMMUNITY_ALIASES: {a:?} is not a host name"));
            }
            self.aliases.push(a);
        }
        Ok(self)
    }

    pub fn from_env(main: &str, has_token: bool) -> Result<Site, String> {
        let var = |k: &str| {
            std::env::var(k)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let mut s =
            Site::new(main).with_aliases(&var("MB_COMMUNITY_ALIASES").unwrap_or_default())?;
        s.token = has_token;
        s.redirect = Redirect::parse(var("MB_COMMUNITY_REDIRECT").as_deref())?;
        s.open = Open::parse(var("MB_OPEN").as_deref(), var("MB_API_ADDR").as_deref())?;
        let symbol = var("MB_COMMUNITY_SYMBOL").map(|x| x.trim_start_matches('$').to_string());
        if has_token && symbol.is_none() {
            tracing::warn!(
                "MB_COMMUNITY_SYMBOL isn't set: the site calls the community's token {UNNAMED}"
            );
        }
        if let Some(x) = &symbol
            && (x.is_empty() || x.chars().count() > 24 || !x.chars().all(|c| c.is_alphanumeric()))
        {
            return Err("MB_COMMUNITY_SYMBOL: letters and digits, 24 at most".into());
        }
        s.symbol = symbol.unwrap_or_else(|| UNNAMED.into());
        s.name = var("MB_COMMUNITY_NAME").unwrap_or_else(|| s.symbol.clone());
        if s.name.chars().count() > 60 || s.name.chars().any(char::is_control) {
            return Err("MB_COMMUNITY_NAME: 60 characters at most".into());
        }
        Ok(s)
    }

    /// The site's names, the main one first.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.main.as_str()).chain(self.aliases.iter().map(String::as_str))
    }

    /// `https://<main>`, or `http://` on this computer.
    pub fn origin(&self) -> String {
        let scheme = if loopback(&self.main) {
            "http"
        } else {
            "https"
        };
        format!("{scheme}://{}", self.main)
    }

    /// Whether an Origin is this site under any of its names: `https://` and
    /// the name; when the main name is this computer's, also any
    /// `http(s)://localhost` or `127.0.0.1`.
    pub fn origin_allowed(&self, origin: &str) -> bool {
        self.names().any(|n| super::siws::origin_allowed(n, origin))
    }

    /// The name the request came to: its `Host` when that is one of the
    /// site's names, else the main one (a `Host` is never repeated back).
    pub fn name_for(&self, h: &HeaderMap) -> &str {
        let host = h
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .map(hostname)
            .unwrap_or_default();
        self.aliases
            .iter()
            .find(|a| hostname(a) == host)
            .map(String::as_str)
            .unwrap_or(&self.main)
    }

    /// Where a request moves to, if it moves: a GET or HEAD of a page
    /// ([`is_page`]) whose `Host` is one of the other names. The target is
    /// always the main name with the request's own path and query, and the
    /// main name is never another name, so it can't loop; an unknown `Host`,
    /// this computer, an address and a `*.fly.dev` name (health checks) never
    /// move. Link-preview readers get shared pages where they asked.
    pub fn redirect(
        &self,
        method: &Method,
        host: Option<&str>,
        path_and_query: &str,
        h: &HeaderMap,
    ) -> Option<String> {
        self.redirect.status()?;
        if !matches!(*method, Method::GET | Method::HEAD) || h.contains_key(header::UPGRADE) {
            return None;
        }
        let host = hostname(host?);
        if loopback(&self.main)
            || loopback(&host)
            || host == hostname(&self.main)
            || host.ends_with(".fly.dev")
            || !self.aliases.iter().any(|a| hostname(a) == host)
        {
            return None;
        }
        let path = path_and_query.split('?').next().unwrap_or("");
        if !path.starts_with('/') || !is_page(path) || (is_shared(path) && previews(h)) {
            return None;
        }
        Some(format!("https://{}{path_and_query}", self.main))
    }
}

/// `/site.js`: how this brain is set up, for the pages (`web/src/community/
/// site.ts`), loaded before they draw. Everything in it is public, but which
/// keys an own copy lacks: only whoever may use it as its owner is told.
pub fn script(c: &super::Community, h: &HeaderMap) -> String {
    use super::access;
    let s = &c.site;
    let open = access::is_open(c, h);
    let missing = if open {
        crate::status::missing_keys(&|k| std::env::var(k).is_ok_and(|v| !v.trim().is_empty()))
    } else {
        vec![]
    };
    let token = c.has_token().then(|| {
        serde_json::json!({
            "symbol": s.symbol,
            "name": s.name,
            "mint": c.cfg.mint,
            "network": c.cfg.network.name(),
        })
    });
    let badge = c.badge().map(|b| {
        serde_json::json!({
            "name": b.cfg.meta.name,
            "symbol": b.cfg.meta.symbol,
            "image": b.cfg.meta.image,
            "price": b.cfg.price,
            "supply": b.cfg.supply,
        })
    });
    let v = serde_json::json!({
        "setup": access::setup(c).name(),
        "origin": s.origin(),
        "names": s.names().collect::<Vec<_>>(),
        "open": open,
        "token": token,
        "badge": badge,
        "missing": missing,
    });
    // Safe inside a script whatever a name holds.
    let v = v
        .to_string()
        .replace('<', "\\u003c")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    format!("window.__MB_SITE__ = {v};\n")
}

/// Whether `path` is a page people open: not the API, MCP, a well-known or
/// built file, a badge, nor anything whose last part has a file extension.
pub fn is_page(path: &str) -> bool {
    const NEVER: &[&str] = &[
        "/api",
        "/mcp",
        "/assets",
        "/badges",
        "/.well-known",
        "/films",
        "/media",
    ];
    if NEVER
        .iter()
        .any(|p| path == *p || path.strip_prefix(p).is_some_and(|r| r.starts_with('/')))
    {
        return false;
    }
    let last = path.rsplit('/').next().unwrap_or("");
    !last.contains('.') || last.ends_with(".html")
}

/// The pages whose links are pasted into chats and posts.
pub fn is_shared(path: &str) -> bool {
    ["/s/", "/brief/", "/pof/"]
        .iter()
        .any(|p| path.starts_with(p))
}

/// Whether the reader is a program that draws link previews (some don't
/// follow a redirect).
pub fn previews(h: &HeaderMap) -> bool {
    let ua = h
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    [
        "bot",
        "crawler",
        "spider",
        "facebookexternalhit",
        "facebot",
        "whatsapp",
        "slack",
        "discord",
        "telegram",
        "linkedin",
        "embed",
        "preview",
        "mastodon",
        "bluesky",
        "skypeuripreview",
        "iframely",
        "vkshare",
        "pinterest",
        "redditbot",
        "opengraph",
    ]
    .iter()
    .any(|w| ua.contains(w))
}

static SITE: OnceLock<Site> = OnceLock::new();

/// Sets the process's site (once, from the environment).
pub fn set(s: Site) {
    let _ = SITE.set(s);
}

/// The process's site, once the environment was read.
pub fn current() -> Option<&'static Site> {
    SITE.get()
}

/// The community's token's symbol.
pub fn symbol() -> &'static str {
    SITE.get().map_or(PLACEHOLDER, |s| s.symbol.as_str())
}

/// `text` with the token's configured symbol where this crate writes
/// [`PLACEHOLDER`].
pub fn token(text: &str) -> Cow<'_, str> {
    put(text, symbol())
}

/// [`token`] as a `String`, for the words that are answered as they are.
pub fn tok(text: &str) -> String {
    token(text).into_owned()
}

/// `format!`, with the token's configured symbol ([`token`]).
macro_rules! tformat {
    ($($t:tt)*) => {
        $crate::community::site::tok(&format!($($t)*))
    };
}
pub(crate) use tformat;

/// Whether this process serves a community with a token (else an own copy),
/// for the words that need no more than that.
pub fn has_token() -> bool {
    SITE.get().is_none_or(|s| s.token)
}

fn put<'a>(text: &'a str, symbol: &str) -> Cow<'a, str> {
    if symbol == PLACEHOLDER || !text.contains(PLACEHOLDER) {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(text.replace(PLACEHOLDER, symbol))
    }
}

/// How the brain names itself to the sites it reads.
pub fn user_agent() -> String {
    match SITE.get().filter(|s| !loopback(&s.main)) {
        Some(s) => format!("matrioshka-brain/1.0 (+https://{})", s.main),
        None => "matrioshka-brain/1.0".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = "brain.example";

    fn site(r: Redirect) -> Site {
        let mut s = Site::new(MAIN)
            .with_aliases("pump.brain.example, https://Old.Example/ ,brain.example,localhost")
            .unwrap();
        s.redirect = r;
        s
    }

    fn ua(s: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(header::USER_AGENT, s.parse().unwrap());
        h
    }

    #[test]
    fn names_are_read_once_each_and_never_the_main_one() {
        let s = site(Redirect::Off);
        assert_eq!(s.aliases, vec!["pump.brain.example", "old.example"]);
        assert_eq!(s.origin(), "https://brain.example");
        assert_eq!(
            Site::new("localhost:4361").origin(),
            "http://localhost:4361"
        );
        for bad in ["not a name", "x", "a..b", "ex ample.com", "a.example/path"] {
            assert!(Site::new(MAIN).with_aliases(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn every_name_is_an_origin_and_nothing_else_is() {
        let s = site(Redirect::Permanent);
        for ok in [
            "https://brain.example",
            "https://pump.brain.example",
            "https://old.example/",
        ] {
            assert!(s.origin_allowed(ok), "{ok}");
        }
        for no in [
            "http://pump.brain.example",
            "https://pump.brain.example.evil.example",
            "https://evil.example",
            "http://localhost:4361",
            "null",
        ] {
            assert!(!s.origin_allowed(no), "{no}");
        }
    }

    #[test]
    fn a_request_is_answered_under_its_own_name_only_when_it_is_ours() {
        let s = site(Redirect::Off);
        let of = |host: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::HOST, host.parse().unwrap());
            s.name_for(&h).to_string()
        };
        assert_eq!(of("pump.brain.example"), "pump.brain.example");
        assert_eq!(of("PUMP.brain.example:443"), "pump.brain.example");
        assert_eq!(of("brain.example"), MAIN);
        assert_eq!(of("evil.example"), MAIN);
        assert_eq!(s.name_for(&HeaderMap::new()), MAIN);
    }

    #[test]
    fn pages_move_and_nothing_else_does() {
        let s = site(Redirect::Temporary);
        let person = ua("Mozilla/5.0 Safari/605.1.15");
        let go = |m: Method, host: &str, p: &str| s.redirect(&m, Some(host), p, &person);
        let old = "pump.brain.example";
        for p in [
            "/",
            "/?x=1&y=%2F",
            "/s/AbC",
            "/brief/2026-12-20",
            "/pof/spec",
            "/braincam/stream",
            "/index.html",
        ] {
            assert_eq!(
                go(Method::GET, old, p),
                Some(format!("https://brain.example{p}")),
                "{p}"
            );
        }
        assert!(go(Method::HEAD, "Old.Example:443", "/").is_some());
        for p in [
            "/api/community",
            "/api",
            "/api/v1/openapi.json",
            "/mcp",
            "/badges/founder.json",
            "/.well-known/x",
            "/developers/openapi.json",
            "/s/AbC.png",
            "/brief/2026-12-20.png",
            "/assets/index-A.js",
            "/films/a",
            "/media/a",
            "/favicon.svg",
            "/site.js",
        ] {
            assert_eq!(go(Method::GET, old, p), None, "{p}");
        }
        for m in [Method::POST, Method::PUT, Method::DELETE, Method::OPTIONS] {
            assert_eq!(go(m, old, "/"), None);
        }
        // Another site can't be named through the path.
        assert_eq!(
            go(Method::GET, old, "//evil.example/x"),
            Some("https://brain.example//evil.example/x".into())
        );
        let mut ws = person.clone();
        ws.insert(header::UPGRADE, "websocket".parse().unwrap());
        assert_eq!(s.redirect(&Method::GET, Some(old), "/", &ws), None);
    }

    #[test]
    fn a_redirect_never_loops() {
        let h = HeaderMap::new();
        let get = |s: &Site, host: Option<&str>| s.redirect(&Method::GET, host, "/", &h);
        let mut s = site(Redirect::Permanent);
        for host in [
            Some(MAIN),
            Some("BRAIN.example."),
            Some("brain.example:443"),
            Some("evil.example"),
            Some("localhost:4361"),
            Some("127.0.0.1"),
            Some("[::1]:80"),
            Some("10.0.0.4:8080"),
            Some("app.fly.dev"),
            Some(""),
            None,
        ] {
            assert_eq!(get(&s, host), None, "{host:?}");
        }
        // Even if a list was built by hand.
        s.aliases.push(MAIN.into());
        s.aliases.push("app.fly.dev".into());
        assert_eq!(get(&s, Some(MAIN)), None);
        assert_eq!(get(&s, Some("app.fly.dev")), None);
        // Every target is a place that doesn't move.
        let to = get(&s, Some("old.example")).unwrap();
        let host = to.strip_prefix("https://").unwrap().trim_end_matches('/');
        assert_eq!(get(&s, Some(host)), None);
        // Off, or a main name on this computer: nothing moves.
        assert_eq!(get(&site(Redirect::Off), Some("old.example")), None);
        let mut l = Site::new("localhost").with_aliases("old.example").unwrap();
        l.redirect = Redirect::Permanent;
        assert_eq!(get(&l, Some("old.example")), None);
    }

    #[test]
    fn preview_readers_get_shared_pages_where_they_asked() {
        let s = site(Redirect::Permanent);
        let old = Some("pump.brain.example");
        for bot in [
            "Twitterbot/1.0",
            "facebookexternalhit/1.1",
            "Slackbot-LinkExpanding 1.0",
            "TelegramBot (like TwitterBot)",
            "Mozilla/5.0 (compatible; Discordbot/2.0)",
            "WhatsApp/2.23",
            "LinkedInBot/1.0",
        ] {
            assert_eq!(s.redirect(&Method::GET, old, "/s/AbC", &ua(bot)), None);
            assert!(s.redirect(&Method::GET, old, "/", &ua(bot)).is_some());
        }
    }

    #[test]
    fn settings_parse() {
        assert_eq!(Redirect::parse(None), Ok(Redirect::Off));
        assert_eq!(Redirect::parse(Some("Temporary")), Ok(Redirect::Temporary));
        assert_eq!(
            Redirect::parse(Some("permanent")).unwrap().status(),
            Some(301)
        );
        assert!(Redirect::parse(Some("yes")).is_err());
        assert_eq!(Open::parse(None, None), Ok(Open::Local));
        assert_eq!(Open::parse(None, Some("127.0.0.1:4361")), Ok(Open::Local));
        assert_eq!(Open::parse(None, Some("0.0.0.0:8080")), Ok(Open::Never));
        assert_eq!(
            Open::parse(Some("local"), Some("0.0.0.0:80")),
            Ok(Open::Local)
        );
        assert_eq!(Open::parse(Some("1"), None), Ok(Open::Everyone));
        assert_eq!(Open::parse(Some("0"), None), Ok(Open::Never));
        assert!(Open::parse(Some("maybe"), None).is_err());
    }

    #[test]
    fn the_tokens_symbol_goes_where_the_text_names_it() {
        assert_eq!(
            put("at least 5 MATRIOSHKA staked", "ABC"),
            "at least 5 ABC staked"
        );
        assert!(matches!(put("MATRIOSHKA", PLACEHOLDER), Cow::Borrowed(_)));
        assert_eq!(put("nothing here", "ABC"), "nothing here");
    }
}
