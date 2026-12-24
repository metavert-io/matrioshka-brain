//! The radar's sources: where each is read, the fetcher's rules for it, and
//! what its answer holds. Parsers are plain code over the recorded answers
//! (`tests/fixtures/community/culture/`); everything they keep is a title,
//! a term, a link or a count. Accounts' names, handles, avatars and
//! pictures are never kept (Bluesky's `actors`, Reddit's authors, Twitch's
//! streamers), nor anything marked adult; a title itself can still name a
//! person in the news (TM-81: the owner can hide it, `mb culture hide`).
//!
//! Lists (read every `community.culture.every_min` minutes, each within its
//! own daily cap):
//! - `google_trends`: Google's daily trending searches RSS
//!   (`trends.google.com/trending/rss?geo=…`): term, approximate searches,
//!   when it began, two headlines as context. (Google's official Trends
//!   API is an alpha with an application; the RSS is free.)
//! - `wikipedia`: English Wikipedia's most-viewed articles of the last
//!   whole UTC day (`wikimedia.org`'s pageviews API; daily only: the API
//!   refuses hourly views, and the hourly files are ~50 MB each).
//! - `bluesky`: Bluesky's trending topics (`app.bsky.unspecced.getTrends`).
//! - `polymarket`: the events with the most trading in 24 hours (Gamma API).
//! - `kalshi`: Kalshi's trending markets (`v1/search/series?order_by=
//!   trending`, what kalshi.com uses; the documented v2 API has no trending
//!   order).
//! - `coingecko`: CoinGecko's trending coins and categories, read through
//!   the brain's CoinGecko client and governor (never around it).
//! - Key-gated, off without keys: `youtube` (most popular videos,
//!   `YOUTUBE_API_KEY` sent as a header), `reddit` (r/all rising, app-only
//!   OAuth: `REDDIT_CLIENT_ID`, `REDDIT_CLIENT_SECRET`), `twitch` (the
//!   live streams' categories by viewers: `TWITCH_CLIENT_ID`,
//!   `TWITCH_CLIENT_SECRET`).
//!
//! Series, for the cultural tags the radar follows: `gdelt` (news articles
//! mentioning the tag's label or aliases, GDELT DOC 2.0 `timelinevolraw`)
//! and `wikipedia` (the tag's article's views by day).

use std::time::Duration;

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use mb_store::community_culture::NewItem;
use serde_json::{Value, json};
use sha2::Digest;

use crate::community::fetch::Rules;

/// What a source is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A list of what's trending, read on a schedule.
    List,
    /// Read per followed tag (a series over time).
    Series,
}

/// A source of the radar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    pub name: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    /// Environment variables it needs, all of them (none for free sources).
    pub keys: &'static [&'static str],
    /// The hosts the fetcher may ask for it.
    pub hosts: &'static [&'static str],
    /// What it reads, in plain words.
    pub what: &'static str,
}

pub const SOURCES: &[Source] = &[
    Source {
        name: "google_trends",
        label: "Google Trends",
        kind: Kind::List,
        keys: &[],
        hosts: &["trends.google.com"],
        what: "Google's daily trending searches",
    },
    Source {
        name: "wikipedia",
        label: "Wikipedia",
        kind: Kind::List,
        keys: &[],
        hosts: &["wikimedia.org", "en.wikipedia.org"],
        what: "English Wikipedia's most-viewed articles each day, and a followed narrative's article views by day",
    },
    Source {
        name: "bluesky",
        label: "Bluesky",
        kind: Kind::List,
        keys: &[],
        hosts: &["public.api.bsky.app"],
        what: "Bluesky's trending topics",
    },
    Source {
        name: "gdelt",
        label: "News (GDELT)",
        kind: Kind::Series,
        keys: &[],
        hosts: &["api.gdeltproject.org"],
        what: "news articles mentioning a followed narrative, counted by GDELT",
    },
    Source {
        name: "polymarket",
        label: "Polymarket",
        kind: Kind::List,
        keys: &[],
        hosts: &["gamma-api.polymarket.com"],
        what: "Polymarket's events with the most trading in 24 hours",
    },
    Source {
        name: "kalshi",
        label: "Kalshi",
        kind: Kind::List,
        keys: &[],
        hosts: &["api.elections.kalshi.com"],
        what: "Kalshi's trending markets",
    },
    Source {
        name: "coingecko",
        label: "CoinGecko",
        kind: Kind::List,
        keys: &[],
        hosts: &[],
        what: "CoinGecko's trending coins and categories, inside the brain's CoinGecko budget",
    },
    Source {
        name: "youtube",
        label: "YouTube",
        kind: Kind::List,
        keys: &["YOUTUBE_API_KEY"],
        hosts: &["www.googleapis.com"],
        what: "YouTube's most popular videos",
    },
    Source {
        name: "reddit",
        label: "Reddit",
        kind: Kind::List,
        keys: &["REDDIT_CLIENT_ID", "REDDIT_CLIENT_SECRET"],
        hosts: &["www.reddit.com", "oauth.reddit.com"],
        what: "Reddit's rising posts",
    },
    Source {
        name: "twitch",
        label: "Twitch",
        kind: Kind::List,
        keys: &["TWITCH_CLIENT_ID", "TWITCH_CLIENT_SECRET"],
        hosts: &["id.twitch.tv", "api.twitch.tv"],
        what: "Twitch's most-watched categories right now",
    },
];

/// A source by name.
pub fn source(name: &str) -> Option<&'static Source> {
    SOURCES.iter().find(|s| s.name == name)
}

/// A source's label (its name when unknown).
pub fn label(name: &str) -> &str {
    source(name).map_or(name, |s| s.label)
}

/// The kind of read a rule is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    List,
    Series,
    Token,
    Lookup,
}

impl Read {
    pub fn word(self) -> &'static str {
        match self {
            Read::List => "list",
            Read::Series => "series",
            Read::Token => "token",
            Read::Lookup => "lookup",
        }
    }
}

/// The fetcher's rules for a read of `source`.
pub fn rules(source: &str, read: Read) -> Rules {
    let hosts = self::source(source)
        .map(|s| s.hosts.iter().map(|h| h.to_string()).collect())
        .unwrap_or_default();
    let json = vec!["application/json".to_string()];
    let (max_bytes, types) = match (source, read) {
        (_, Read::Token) => (16 * 1024, json),
        (_, Read::Lookup) => (64 * 1024, json),
        ("google_trends", _) => (
            512 * 1024,
            vec![
                "application/rss+xml".into(),
                "application/xml".into(),
                "text/xml".into(),
            ],
        ),
        ("wikipedia", Read::Series) => (256 * 1024, json),
        ("kalshi", _) => (2 * 1024 * 1024, json),
        ("polymarket" | "youtube" | "reddit", _) => (1024 * 1024, json),
        _ => (512 * 1024, json),
    };
    Rules {
        hosts,
        max_bytes,
        timeout: Duration::from_secs(20),
        types,
        max_redirects: 1,
    }
}

// ---- URLs ----

/// Percent-encodes everything but letters, digits and `-._~`.
pub fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A region code the settings allow: two capital letters.
pub fn geo_ok(g: &str) -> bool {
    g.len() == 2 && g.chars().all(|c| c.is_ascii_uppercase())
}

pub fn google_trends_url(geo: &str) -> String {
    format!("https://trends.google.com/trending/rss?geo={}", enc(geo))
}

pub fn wikipedia_top_url(day: NaiveDate) -> String {
    format!(
        "https://wikimedia.org/api/rest_v1/metrics/pageviews/top/en.wikipedia.org/all-access/{}",
        day.format("%Y/%m/%d")
    )
}

pub fn wikipedia_article_url(article: &str, from: NaiveDate, to: NaiveDate) -> String {
    format!(
        "https://wikimedia.org/api/rest_v1/metrics/pageviews/per-article/en.wikipedia.org/all-access/user/{}/daily/{}/{}",
        enc(&article.replace(' ', "_")),
        from.format("%Y%m%d"),
        to.format("%Y%m%d")
    )
}

pub fn wikipedia_search_url(q: &str) -> String {
    format!(
        "https://en.wikipedia.org/w/api.php?action=opensearch&search={}&limit=1&namespace=0&format=json&redirects=resolve",
        enc(q)
    )
}

/// A Wikipedia article's page.
pub fn wikipedia_page(article: &str) -> String {
    format!(
        "https://en.wikipedia.org/wiki/{}",
        enc(&article.replace(' ', "_"))
    )
}

pub const BLUESKY_URL: &str =
    "https://public.api.bsky.app/xrpc/app.bsky.unspecced.getTrends?limit=25";
pub const POLYMARKET_URL: &str = "https://gamma-api.polymarket.com/events?active=true&closed=false&order=volume24hr&ascending=false&limit=25&include_markets=false";
pub const KALSHI_URL: &str =
    "https://api.elections.kalshi.com/v1/search/series?order_by=trending&page_size=20";
pub const REDDIT_TOKEN_URL: &str = "https://www.reddit.com/api/v1/access_token";
pub const REDDIT_URL: &str = "https://oauth.reddit.com/r/all/rising?limit=50&raw_json=1";
pub const TWITCH_TOKEN_URL: &str = "https://id.twitch.tv/oauth2/token";
pub const TWITCH_URL: &str = "https://api.twitch.tv/helix/streams?first=100";

/// YouTube's most popular videos (the key goes in the `X-Goog-Api-Key`
/// header, never in the URL).
pub fn youtube_url(geo: &str) -> String {
    format!(
        "https://www.googleapis.com/youtube/v3/videos?part=snippet,statistics&chart=mostPopular&regionCode={}&maxResults=50",
        enc(geo)
    )
}

pub fn gdelt_url(query: &str) -> String {
    format!(
        "https://api.gdeltproject.org/api/v2/doc/doc?query={}&mode=timelinevolraw&format=json&timespan=14d",
        enc(query)
    )
}

/// GDELT's query for a tag: its label and up to two aliases as quoted
/// phrases (letters, digits and spaces only), or none when nothing usable
/// is left or the only phrase is one short word (too broad to count).
pub fn gdelt_query(label: &str, aliases: &[String]) -> Option<String> {
    let phrase = |s: &str| -> Option<String> {
        let words: Vec<String> = s
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(|w| w.to_lowercase())
            .collect();
        let p = words.join(" ");
        (p.chars().count() >= 4 && p.chars().count() <= 60).then_some(p)
    };
    let mut ps: Vec<String> = vec![];
    for s in std::iter::once(label).chain(aliases.iter().map(String::as_str)) {
        if let Some(p) = phrase(s)
            && !ps.contains(&p)
        {
            ps.push(p);
        }
        if ps.len() == 3 {
            break;
        }
    }
    match ps.len() {
        0 => None,
        1 => Some(format!("\"{}\"", ps[0])),
        _ => Some(format!(
            "({})",
            ps.iter()
                .map(|p| format!("\"{p}\""))
                .collect::<Vec<_>>()
                .join(" OR ")
        )),
    }
}

// ---- text ----

/// The longest title and context line kept.
pub const TITLE_MAX: usize = 160;
pub const CONTEXT_MAX: usize = 160;
/// Items kept from one list.
pub const TOP_PER_LIST: usize = 30;
/// Wikipedia's top articles kept (after leaving out its own pages).
pub const WIKIPEDIA_TOP: usize = 50;

fn text(s: &str, max: usize) -> String {
    crate::community::ask::clean(s, max)
}

fn str_of(v: &Value, max: usize) -> Option<String> {
    v.as_str().map(|s| text(s, max)).filter(|s| !s.is_empty())
}

/// A key within a source: lowercase, cleaned, at most 200 characters.
fn key_of(s: &str) -> String {
    text(s, 200).to_lowercase()
}

/// Whether `s` is 1–`max` characters of `[a-z0-9-]` (a slug in a link).
fn slug_ok(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        .filter(|x| x.is_finite() && *x >= 0.0)
}

fn rfc3339(v: &Value) -> Option<DateTime<Utc>> {
    v.as_str()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
}

// ---- XML (Google Trends' RSS) ----

/// The contents of each `<tag …>…</tag>` in `s`, in order.
fn blocks<'a>(s: &'a str, tag: &str) -> Vec<&'a str> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = vec![];
    let mut rest = s;
    while let Some(i) = rest.find(&open) {
        let after = &rest[i + open.len()..];
        match after.chars().next() {
            Some('>') | Some(' ') | Some('\t') | Some('\n') | Some('\r') => {}
            Some('/') => {
                rest = after;
                continue;
            }
            _ => {
                rest = after;
                continue;
            }
        }
        let Some(gt) = after.find('>') else { break };
        if after[..gt].ends_with('/') {
            rest = &after[gt + 1..];
            continue;
        }
        let body = &after[gt + 1..];
        let Some(end) = body.find(&close) else { break };
        out.push(&body[..end]);
        rest = &body[end + close.len()..];
    }
    out
}

/// XML's entities decoded (the five named ones and numeric ones).
fn entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        let Some(semi) = after
            .char_indices()
            .take_while(|(i, _)| *i < 12)
            .find(|(_, c)| *c == ';')
            .map(|(i, _)| i)
        else {
            out.push('&');
            rest = &after[1..];
            continue;
        };
        let name = &after[1..semi];
        let ch = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n if n.starts_with("#x") || n.starts_with("#X") => u32::from_str_radix(&n[2..], 16)
                .ok()
                .and_then(char::from_u32),
            n if n.starts_with('#') => n[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &after[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The text of the first `<tag>` in `s` (CDATA unwrapped, entities decoded).
fn tag_text(s: &str, tag: &str, max: usize) -> Option<String> {
    let raw = blocks(s, tag).into_iter().next()?.trim();
    let raw = raw
        .strip_prefix("<![CDATA[")
        .and_then(|r| r.strip_suffix("]]>"))
        .map(|r| r.to_string())
        .unwrap_or_else(|| entities(raw));
    let t = text(&raw, max);
    (!t.is_empty()).then_some(t)
}

/// Google's approximate traffic ("200+", "10K+", "2M+", "1,000+").
pub fn traffic(s: &str) -> Option<f64> {
    let t = s.trim().trim_end_matches('+').replace(',', "");
    let (num, mult) = match t.chars().last()? {
        'K' | 'k' => (&t[..t.len() - 1], 1e3),
        'M' | 'm' => (&t[..t.len() - 1], 1e6),
        'B' | 'b' => (&t[..t.len() - 1], 1e9),
        _ => (t.as_str(), 1.0),
    };
    num.trim()
        .parse::<f64>()
        .ok()
        .map(|x| x * mult)
        .filter(|x| x.is_finite())
}

/// Google Trends' daily trending searches.
pub fn google_trends(xml: &str, geo: &str) -> Vec<NewItem> {
    let mut out: Vec<NewItem> = vec![];
    for item in blocks(xml, "item") {
        let Some(title) = tag_text(item, "title", TITLE_MAX) else {
            continue;
        };
        let key = key_of(&title);
        if out.iter().any(|x| x.key == key) {
            continue;
        }
        let started_at = tag_text(item, "pubDate", 60)
            .and_then(|d| DateTime::parse_from_rfc2822(&d).ok())
            .map(|d| d.with_timezone(&Utc));
        let context: Vec<String> = blocks(item, "ht:news_item")
            .into_iter()
            .filter_map(|n| tag_text(n, "ht:news_item_title", CONTEXT_MAX))
            .take(2)
            .collect();
        out.push(NewItem {
            url: Some(format!(
                "https://trends.google.com/trends/explore?q={}&date=now%207-d&geo={}",
                enc(&title),
                enc(geo)
            )),
            value: tag_text(item, "ht:approx_traffic", 20).and_then(|t| traffic(&t)),
            unit: "searches".into(),
            rank: out.len() as i32 + 1,
            started_at,
            context,
            key,
            title,
        });
        if out.len() >= TOP_PER_LIST {
            break;
        }
    }
    out
}

/// Wikipedia's own pages, never a trend.
const WIKI_SKIP: &[&str] = &[
    "Special:",
    "Wikipedia:",
    "File:",
    "Portal:",
    "Help:",
    "Template:",
    "Category:",
    "Talk:",
    "User:",
    "User_talk:",
    "Draft:",
    "Module:",
    "MediaWiki:",
    "Book:",
    "TimedText:",
];

/// Wikipedia's most-viewed articles of a day: the day and its articles
/// (its own pages and the main page left out), each counted from that day.
pub fn wikipedia_top(v: &Value) -> (Option<NaiveDate>, Vec<NewItem>) {
    let it = &v["items"][0];
    let day = match (
        it["year"].as_str().and_then(|s| s.parse::<i32>().ok()),
        it["month"].as_str().and_then(|s| s.parse::<u32>().ok()),
        it["day"].as_str().and_then(|s| s.parse::<u32>().ok()),
    ) {
        (Some(y), Some(m), Some(d)) => NaiveDate::from_ymd_opt(y, m, d),
        _ => None,
    };
    let start = day
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|d| d.and_utc());
    let mut out = vec![];
    for a in it["articles"].as_array().into_iter().flatten() {
        let Some(article) = a["article"].as_str() else {
            continue;
        };
        if article == "Main_Page"
            || article == "-"
            || article.len() > 200
            || WIKI_SKIP.iter().any(|p| article.starts_with(p))
        {
            continue;
        }
        let title = text(&article.replace('_', " "), TITLE_MAX);
        if title.is_empty() {
            continue;
        }
        out.push(NewItem {
            key: article.to_string(),
            title,
            context: vec![],
            url: Some(wikipedia_page(article)),
            value: number(&a["views"]),
            unit: "views".into(),
            rank: a["rank"]
                .as_i64()
                .map(|r| r as i32)
                .unwrap_or(out.len() as i32 + 1),
            started_at: start,
        });
        if out.len() >= WIKIPEDIA_TOP {
            break;
        }
    }
    (day, out)
}

/// Bluesky's trending topics (its `actors`, the people posting, dropped).
pub fn bluesky(v: &Value) -> Vec<NewItem> {
    let mut out: Vec<NewItem> = vec![];
    for t in v["trends"].as_array().into_iter().flatten() {
        let Some(title) =
            str_of(&t["displayName"], TITLE_MAX).or_else(|| str_of(&t["topic"], TITLE_MAX))
        else {
            continue;
        };
        let key = str_of(&t["topic"], 100)
            .map(|k| k.to_lowercase())
            .unwrap_or_else(|| key_of(&title));
        if out.iter().any(|x| x.key == key) {
            continue;
        }
        let url = t["link"]
            .as_str()
            .filter(|l| {
                l.starts_with('/')
                    && l.len() <= 200
                    && l.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "/:._-".contains(c))
            })
            .map(|l| format!("https://bsky.app{l}"));
        out.push(NewItem {
            context: str_of(&t["description"], CONTEXT_MAX).into_iter().collect(),
            url,
            value: number(&t["postCount"]),
            unit: "posts".into(),
            rank: out.len() as i32 + 1,
            started_at: rfc3339(&t["startedAt"]),
            key,
            title,
        });
        if out.len() >= TOP_PER_LIST {
            break;
        }
    }
    out
}

/// Polymarket's events with the most trading in 24 hours.
pub fn polymarket(v: &Value) -> Vec<NewItem> {
    let mut out: Vec<NewItem> = vec![];
    for e in v.as_array().into_iter().flatten() {
        if e["closed"] == true {
            continue;
        }
        let (Some(id), Some(title)) = (
            e["id"]
                .as_str()
                .map(String::from)
                .or_else(|| e["id"].as_i64().map(|i| i.to_string())),
            str_of(&e["title"], TITLE_MAX),
        ) else {
            continue;
        };
        if id.len() > 40 || out.iter().any(|x| x.key == id) {
            continue;
        }
        out.push(NewItem {
            url: e["slug"]
                .as_str()
                .filter(|s| slug_ok(s, 160))
                .map(|s| format!("https://polymarket.com/event/{s}")),
            value: number(&e["volume24hr"]),
            unit: "usd_24h".into(),
            rank: out.len() as i32 + 1,
            started_at: None,
            context: vec![],
            key: id,
            title,
        });
        if out.len() >= TOP_PER_LIST {
            break;
        }
    }
    out
}

/// Kalshi's trending markets.
pub fn kalshi(v: &Value) -> Vec<NewItem> {
    let mut out: Vec<NewItem> = vec![];
    for e in v["current_page"].as_array().into_iter().flatten() {
        let (Some(ticker), Some(title)) = (
            e["event_ticker"].as_str().filter(|t| {
                t.len() <= 80
                    && t.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
            }),
            str_of(&e["event_title"], TITLE_MAX),
        ) else {
            continue;
        };
        let key = ticker.to_lowercase();
        if out.iter().any(|x| x.key == key) {
            continue;
        }
        let context: Vec<String> = [&e["series_title"], &e["category"]]
            .into_iter()
            .filter_map(|x| str_of(x, CONTEXT_MAX))
            .collect();
        out.push(NewItem {
            url: e["series_ticker"]
                .as_str()
                .map(|s| s.to_lowercase())
                .filter(|s| slug_ok(s, 80))
                .map(|s| format!("https://kalshi.com/markets/{s}")),
            value: number(&e["recent_volume"]),
            unit: "contracts".into(),
            rank: out.len() as i32 + 1,
            started_at: None,
            context,
            key,
            title,
        });
        if out.len() >= TOP_PER_LIST {
            break;
        }
    }
    out
}

/// CoinGecko's trending coins, then its trending categories (their place
/// in the list as the value: 1 is the top).
pub fn coingecko(v: &Value) -> Vec<NewItem> {
    let mut out: Vec<NewItem> = vec![];
    for (i, c) in v["coins"].as_array().into_iter().flatten().enumerate() {
        let it = &c["item"];
        let (Some(id), Some(name)) = (
            it["id"].as_str().filter(|s| slug_ok(s, 100)),
            str_of(&it["name"], 80),
        ) else {
            continue;
        };
        let title = match str_of(&it["symbol"], 24) {
            Some(s) => format!("{name} ({})", s.to_uppercase()),
            None => name,
        };
        out.push(NewItem {
            key: format!("coin:{id}"),
            title,
            context: vec!["a trending coin on CoinGecko".into()],
            url: Some(format!("https://www.coingecko.com/en/coins/{id}")),
            value: Some((i + 1) as f64),
            unit: "place".into(),
            rank: (i + 1) as i32,
            started_at: None,
        });
    }
    for (i, c) in v["categories"].as_array().into_iter().flatten().enumerate() {
        let (Some(slug), Some(name)) = (
            c["slug"].as_str().filter(|s| slug_ok(s, 100)),
            str_of(&c["name"], 80),
        ) else {
            continue;
        };
        out.push(NewItem {
            key: format!("category:{slug}"),
            title: name,
            context: vec!["a trending category on CoinGecko".into()],
            url: Some(format!("https://www.coingecko.com/en/categories/{slug}")),
            value: Some((i + 1) as f64),
            unit: "place".into(),
            rank: (i + 1) as i32,
            started_at: None,
        });
    }
    out.truncate(TOP_PER_LIST);
    out
}

/// YouTube's most popular videos (titles, views, when published; never the
/// channel).
pub fn youtube(v: &Value) -> Vec<NewItem> {
    let mut out: Vec<NewItem> = vec![];
    for it in v["items"].as_array().into_iter().flatten() {
        let (Some(id), Some(title)) = (
            it["id"].as_str().filter(|s| {
                s.len() == 11
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            }),
            str_of(&it["snippet"]["title"], TITLE_MAX),
        ) else {
            continue;
        };
        out.push(NewItem {
            key: id.to_string(),
            title,
            context: vec![],
            url: Some(format!("https://www.youtube.com/watch?v={id}")),
            value: number(&it["statistics"]["viewCount"]),
            unit: "views".into(),
            rank: out.len() as i32 + 1,
            started_at: rfc3339(&it["snippet"]["publishedAt"]),
        });
        if out.len() >= TOP_PER_LIST {
            break;
        }
    }
    out
}

/// Reddit's rising posts (never the author; adult posts left out).
pub fn reddit(v: &Value) -> Vec<NewItem> {
    let mut out: Vec<NewItem> = vec![];
    for c in v["data"]["children"].as_array().into_iter().flatten() {
        let d = &c["data"];
        if d["over_18"] != false {
            continue;
        }
        let (Some(id), Some(title)) = (
            d["id"].as_str().filter(|s| {
                !s.is_empty() && s.len() <= 16 && s.chars().all(|c| c.is_ascii_alphanumeric())
            }),
            str_of(&d["title"], TITLE_MAX),
        ) else {
            continue;
        };
        let sub = d["subreddit"].as_str().filter(|s| {
            !s.is_empty()
                && s.len() <= 40
                && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
        out.push(NewItem {
            key: id.to_lowercase(),
            title,
            context: sub.map(|s| format!("r/{s}")).into_iter().collect(),
            url: d["permalink"]
                .as_str()
                .filter(|p| {
                    p.starts_with("/r/")
                        && p.len() <= 300
                        && p.chars()
                            .all(|c| c.is_ascii_alphanumeric() || "/_-.%".contains(c))
                })
                .map(|p| format!("https://www.reddit.com{p}")),
            value: number(&d["score"]),
            unit: "upvotes".into(),
            rank: out.len() as i32 + 1,
            started_at: d["created_utc"]
                .as_f64()
                .and_then(|s| DateTime::from_timestamp(s as i64, 0)),
        });
        if out.len() >= TOP_PER_LIST {
            break;
        }
    }
    out
}

/// Twitch's live streams summed by category (never a streamer; mature
/// streams left out), most watched first.
pub fn twitch(v: &Value) -> Vec<NewItem> {
    let mut by: Vec<(String, String, f64)> = vec![];
    for s in v["data"].as_array().into_iter().flatten() {
        if s["is_mature"] == true {
            continue;
        }
        let (Some(id), Some(name)) = (
            s["game_id"].as_str().filter(|g| {
                !g.is_empty() && g.len() <= 20 && g.chars().all(|c| c.is_ascii_digit())
            }),
            str_of(&s["game_name"], 80),
        ) else {
            continue;
        };
        let n = number(&s["viewer_count"]).unwrap_or(0.0);
        match by.iter_mut().find(|x| x.0 == id) {
            Some(x) => x.2 += n,
            None => by.push((id.to_string(), name, n)),
        }
    }
    by.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
    by.into_iter()
        .take(TOP_PER_LIST)
        .enumerate()
        .map(|(i, (id, name, n))| {
            let slug: String = crate::community::narratives::tags::slugify(&name);
            NewItem {
                key: id,
                url: (!slug.is_empty())
                    .then(|| format!("https://www.twitch.tv/directory/category/{slug}")),
                title: name,
                context: vec!["a category on Twitch".into()],
                value: Some(n),
                unit: "viewers".into(),
                rank: (i + 1) as i32,
                started_at: None,
            }
        })
        .collect()
}

/// An access token's answer: the token and how long it lasts (seconds).
pub fn token(v: &Value) -> Option<(String, i64)> {
    let t = v["access_token"]
        .as_str()
        .filter(|t| !t.is_empty() && t.len() <= 4096 && t.chars().all(|c| c.is_ascii_graphic()))?;
    Some((t.to_string(), v["expires_in"].as_i64().unwrap_or(3600)))
}

// ---- series ----

/// GDELT's timeline: (bucket start, articles).
pub fn gdelt(v: &Value) -> Vec<(DateTime<Utc>, f64)> {
    let mut out: Vec<(DateTime<Utc>, f64)> = v["timeline"][0]["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let at = NaiveDateTime::parse_from_str(d["date"].as_str()?, "%Y%m%dT%H%M%SZ")
                .ok()?
                .and_utc();
            Some((at, number(&d["value"])?))
        })
        .collect();
    out.sort_by_key(|p| p.0);
    out.dedup_by_key(|p| p.0);
    out
}

/// A Wikipedia article's views by day: (the day's start, views).
pub fn wikipedia_daily(v: &Value) -> Vec<(DateTime<Utc>, f64)> {
    let mut out: Vec<(DateTime<Utc>, f64)> = v["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let ts = d["timestamp"].as_str()?;
            let day = NaiveDate::parse_from_str(ts.get(..8)?, "%Y%m%d").ok()?;
            Some((day.and_hms_opt(0, 0, 0)?.and_utc(), number(&d["views"])?))
        })
        .collect();
    out.sort_by_key(|p| p.0);
    out.dedup_by_key(|p| p.0);
    out
}

/// Wikipedia's search: its first answer's title.
pub fn wikipedia_search(v: &Value) -> Option<String> {
    v[1][0]
        .as_str()
        .map(|s| text(s, 200))
        .filter(|s| !s.is_empty())
}

/// The length of a series' buckets (seconds): its smallest step, an hour
/// when it has fewer than two points.
pub fn span_of(points: &[(DateTime<Utc>, f64)]) -> i32 {
    points
        .windows(2)
        .map(|w| (w[1].0 - w[0].0).num_seconds())
        .filter(|s| *s > 0)
        .min()
        .unwrap_or(3600)
        .clamp(60, 86_400 * 31) as i32
}

// ---- evidence ----

/// The sha-256 of an answer, hex.
pub fn sha256(b: &[u8]) -> Vec<u8> {
    sha2::Sha256::digest(b).to_vec()
}

/// What a read keeps as evidence: its items' titles, terms, links and
/// counts, the URL asked (never a key), and the whole answer's size and
/// hash (the answer itself isn't kept).
pub fn kept(source: &str, url: &str, at: DateTime<Utc>, items: &[NewItem], raw: &[u8]) -> Value {
    json!({
        "format": "mb-culture-read/1",
        "source": source,
        "url": url,
        "at": at.timestamp_millis(),
        "items": items.iter().map(|i| json!({
            "key": i.key, "title": i.title, "context": i.context, "url": i.url,
            "value": i.value, "unit": i.unit, "rank": i.rank,
            "started_at": i.started_at.map(|t| t.timestamp_millis()),
        })).collect::<Vec<_>>(),
        "raw": {"bytes": raw.len(), "sha256": crate::community::graduations::hex(&sha256(raw))},
    })
}

/// [`kept`] for a series.
pub fn kept_series(
    source: &str,
    url: &str,
    at: DateTime<Utc>,
    asked: &str,
    points: &[(DateTime<Utc>, f64)],
    raw: &[u8],
) -> Value {
    json!({
        "format": "mb-culture-series/1",
        "source": source,
        "url": url,
        "asked": asked,
        "at": at.timestamp_millis(),
        "points": points.iter().map(|p| json!([p.0.timestamp_millis(), p.1])).collect::<Vec<_>>(),
        "raw": {"bytes": raw.len(), "sha256": crate::community::graduations::hex(&sha256(raw))},
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn path(name: &str) -> String {
        format!(
            "{}/tests/fixtures/community/culture/{name}",
            env!("CARGO_MANIFEST_DIR")
        )
    }

    fn fixture(name: &str) -> Value {
        serde_json::from_str(&std::fs::read_to_string(path(name)).unwrap()).unwrap()
    }

    #[test]
    fn every_source_has_hosts_rules_and_a_label() {
        assert_eq!(SOURCES.len(), 10);
        for s in SOURCES {
            assert_eq!(label(s.name), s.label);
            let r = rules(s.name, Read::List);
            assert_eq!(r.max_redirects, 1);
            assert!(r.max_bytes <= 2 * 1024 * 1024);
            for h in s.hosts {
                assert!(crate::community::narratives::host_ok(h), "{h}");
            }
        }
        assert!(source("tiktok").is_none());
        assert_eq!(rules("youtube", Read::Token).max_bytes, 16 * 1024);
        assert!(
            rules("google_trends", Read::List)
                .types
                .contains(&"text/xml".to_string())
        );
        // The URLs the fetcher will be asked for are on their source's list.
        let f = crate::community::fetch::Fetcher::new();
        let day = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        for (src, url) in [
            ("google_trends", google_trends_url("US")),
            ("wikipedia", wikipedia_top_url(day)),
            (
                "wikipedia",
                wikipedia_article_url("Avengers: Doomsday", day, day),
            ),
            ("wikipedia", wikipedia_search_url("Pope Leo")),
            ("bluesky", BLUESKY_URL.into()),
            ("gdelt", gdelt_url("\"hat cat\"")),
            ("polymarket", POLYMARKET_URL.into()),
            ("kalshi", KALSHI_URL.into()),
            ("youtube", youtube_url("US")),
            ("reddit", REDDIT_TOKEN_URL.into()),
            ("reddit", REDDIT_URL.into()),
            ("twitch", TWITCH_TOKEN_URL.into()),
            ("twitch", TWITCH_URL.into()),
        ] {
            assert!(f.check(&url, &rules(src, Read::List)).is_ok(), "{url}");
            assert!(!url.contains("key="), "{url}");
        }
        // Another source's host isn't on a source's list.
        assert!(f.check(BLUESKY_URL, &rules("kalshi", Read::List)).is_err());
        assert_eq!(
            wikipedia_article_url("Avengers: Doomsday", day, day),
            "https://wikimedia.org/api/rest_v1/metrics/pageviews/per-article/en.wikipedia.org/all-access/user/Avengers%3A_Doomsday/daily/20261219/20261219"
        );
        assert!(geo_ok("US") && !geo_ok("us") && !geo_ok("USA") && !geo_ok("U&"));
    }

    #[test]
    fn google_trends_rss_reads_as_terms() {
        let xml = std::fs::read_to_string(path("google-trends-us.xml")).unwrap();
        let items = google_trends(&xml, "US");
        assert_eq!(items.len(), 10);
        let a = &items[0];
        assert_eq!(a.title, "fiorentina vs bologna");
        assert_eq!(a.key, "fiorentina vs bologna");
        assert_eq!(a.value, Some(200.0));
        assert_eq!(a.unit, "searches");
        assert_eq!(a.rank, 1);
        assert_eq!(
            a.started_at,
            Some(Utc.with_ymd_and_hms(2026, 12, 20, 11, 20, 0).unwrap())
        );
        assert_eq!(
            a.context[0],
            "Fiorentina vs Bologna: Italian Serie A stats & head-to-head"
        );
        assert_eq!(a.context.len(), 2);
        assert_eq!(
            a.url.as_deref(),
            Some(
                "https://trends.google.com/trends/explore?q=fiorentina%20vs%20bologna&date=now%207-d&geo=US"
            )
        );
        // Entities decoded everywhere.
        for t in items
            .iter()
            .flat_map(|i| i.context.iter().chain([&i.title]))
        {
            for e in ["&amp;", "&apos;", "&quot;", "&#"] {
                assert!(!t.contains(e), "{t}");
            }
        }
        let ef = items
            .iter()
            .find(|i| i.title == "epstein files released")
            .unwrap();
        assert_eq!(ef.value, Some(500.0));
        assert_eq!(items.last().unwrap().title, "heather locklear");
        assert_eq!(traffic("10K+"), Some(10_000.0));
        assert_eq!(traffic("2M+"), Some(2_000_000.0));
        assert_eq!(traffic("1,000+"), Some(1000.0));
        assert_eq!(traffic("lots"), None);
        // Odd input: nested look-alike tags, CDATA, a self-closed title.
        let odd = "<rss><item><title/><titles>x</titles></item><item><title><![CDATA[Hat <b>Cat</b>]]></title></item><item><title>a &amp; b &#x263A; &bogus; &</title></item><item><title>&’’’’’’;</title></item></rss>";
        let got = google_trends(odd, "US");
        assert_eq!(got.len(), 3);
        assert_eq!(got[2].title, "&’’’’’’;");
        assert_eq!(got[0].title, "Hat ‹b›Cat‹/b›");
        assert_eq!(got[1].title, "a & b ☺ &bogus; &");
        assert!(google_trends("not xml at all", "US").is_empty());
    }

    #[test]
    fn wikipedia_top_leaves_out_its_own_pages() {
        let (day, items) = wikipedia_top(&fixture("wikipedia-top.json"));
        assert_eq!(day, NaiveDate::from_ymd_opt(2026, 12, 19));
        assert_eq!(items.len(), WIKIPEDIA_TOP);
        assert_eq!(items[0].key, "Avengers:_Doomsday");
        assert_eq!(items[0].title, "Avengers: Doomsday");
        assert_eq!(items[0].value, Some(1_142_950.0));
        assert_eq!(items[0].rank, 2);
        assert_eq!(
            items[0].url.as_deref(),
            Some("https://en.wikipedia.org/wiki/Avengers%3A_Doomsday")
        );
        assert_eq!(
            items[0].started_at,
            Some(Utc.with_ymd_and_hms(2026, 12, 19, 0, 0, 0).unwrap())
        );
        for i in &items {
            assert!(
                i.key != "Main_Page"
                    && !i.key.starts_with("Special:")
                    && !i.key.starts_with("Wikipedia:"),
                "{}",
                i.key
            );
        }
        assert_eq!(wikipedia_top(&json!({})), (None, vec![]));
    }

    #[test]
    fn bluesky_trends_keep_no_people() {
        let v = fixture("bluesky-trends.json");
        let items = bluesky(&v);
        assert_eq!(items.len(), 25);
        let a = &items[0];
        assert_eq!(a.title, "Russia's war in Ukraine");
        assert_eq!(a.key, "d0bc07fa4f1b");
        assert_eq!(a.value, Some(544.0));
        assert_eq!(a.unit, "posts");
        assert!(a.started_at.is_some());
        assert!(
            a.url
                .as_deref()
                .unwrap()
                .starts_with("https://bsky.app/profile/")
        );
        let av = items
            .iter()
            .find(|i| i.title == "Avengers: Doomsday reviews")
            .unwrap();
        assert_eq!(av.value, Some(9929.0));
        let all =
            serde_json::to_string(&kept("bluesky", BLUESKY_URL, Utc::now(), &items, b"x")).unwrap();
        assert!(
            !all.contains("someone.example")
                && !all.contains("Someone Invented")
                && !all.contains("did:plc:invented")
        );
    }

    #[test]
    fn markets_read_as_titles_and_volumes() {
        let p = polymarket(&fixture("polymarket-events.json"));
        assert_eq!(p.len(), 25);
        assert_eq!(p[0].title, "Texas Tech vs. Miami (FL)");
        assert_eq!(p[0].key, "1578052");
        assert_eq!(p[0].unit, "usd_24h");
        assert_eq!(
            p[0].url.as_deref(),
            Some("https://polymarket.com/event/cfb-txtech-mia-2026-12-19")
        );
        assert!(p.iter().any(|x| x.title.contains("Avengers: Doomsday")));
        let k = kalshi(&fixture("kalshi-trending.json"));
        assert_eq!(k.len(), 8);
        assert_eq!(k[0].title, "Gulin vs Tabacco");
        assert_eq!(k[0].key, "kxatpchallengermatch-26dec20gultab");
        assert_eq!(k[0].value, Some(1_495_051.0));
        assert_eq!(k[0].unit, "contracts");
        assert_eq!(
            k[0].url.as_deref(),
            Some("https://kalshi.com/markets/kxatpchallengermatch")
        );
        assert_eq!(k[0].context[1], "Sports");
        let g = coingecko(&fixture("coingecko-trending.json"));
        assert_eq!(g.len(), 21);
        assert_eq!(g[0].key, "coin:natix-network");
        assert_eq!(g[0].title, "NATIX Network (NATIX)");
        assert_eq!(g[0].value, Some(1.0));
        assert_eq!(g[15].key, "category:made-in-usa");
    }

    #[test]
    fn keyed_sources_read_without_people() {
        let y = youtube(&fixture("youtube-popular.json"));
        assert_eq!(y.len(), 2, "an id that isn't one is left out");
        assert_eq!(
            y[0].url.as_deref(),
            Some("https://www.youtube.com/watch?v=dQw4w9WgXcA")
        );
        assert_eq!(y[0].value, Some(18_234_567.0));
        assert!(y.iter().all(|i| i.context.is_empty()));
        let r = reddit(&fixture("reddit-rising.json"));
        assert_eq!(r.len(), 2, "the adult post is left out");
        assert_eq!(r[0].context, vec!["r/aww".to_string()]);
        assert_eq!(
            r[0].url.as_deref(),
            Some("https://www.reddit.com/r/aww/comments/1hcat01/my_cat_refuses/")
        );
        let t = twitch(&fixture("twitch-streams.json"));
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].title, "Just Chatting");
        assert_eq!(t[0].value, Some(60_000.0));
        assert_eq!(
            t[0].url.as_deref(),
            Some("https://www.twitch.tv/directory/category/just-chatting")
        );
        for items in [&y, &r, &t] {
            let s = serde_json::to_string(&kept("x", "u", Utc::now(), items, b"")).unwrap();
            assert!(
                !s.contains("invented_user")
                    && !s.contains("Invented Pets")
                    && !s.contains("InventedA"),
                "{s}"
            );
        }
        assert_eq!(
            token(&fixture("reddit-token.json")),
            Some(("invented-reddit-token".into(), 86_400))
        );
        assert_eq!(token(&json!({"access_token": "a b"})), None);
    }

    #[test]
    fn series_read_by_bucket() {
        let g = gdelt(&fixture("gdelt-timeline.json"));
        assert_eq!(g.len(), 84);
        assert_eq!(g[0].0, Utc.with_ymd_and_hms(2026, 12, 14, 0, 0, 0).unwrap());
        assert_eq!(span_of(&g), 7200);
        let w = wikipedia_daily(&fixture("wikipedia-article-avengers.json"));
        assert_eq!(w.len(), 30);
        assert_eq!(
            w[25],
            (
                Utc.with_ymd_and_hms(2026, 12, 15, 0, 0, 0).unwrap(),
                595_017.0
            )
        );
        assert_eq!(span_of(&w), 86_400);
        assert_eq!(
            wikipedia_search(&fixture("wikipedia-search.json")).as_deref(),
            Some("Pope Leo XIV")
        );
        assert_eq!(wikipedia_search(&json!(["x", []])), None);
        assert_eq!(
            gdelt_query("Pope Leo", &["Leo XIV".into()]).as_deref(),
            Some("(\"pope leo\" OR \"leo xiv\")")
        );
        assert_eq!(gdelt_query("Hat Cat!", &[]).as_deref(), Some("\"hat cat\""));
        assert_eq!(gdelt_query("AI", &[]), None);
        assert_eq!(gdelt_query("\"); DROP", &[]).as_deref(), Some("\"drop\""));
    }
}
