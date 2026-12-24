//! Who opened a shared answer (see the module above for the rules).
//!
//! A person is counted by their address as every per-visitor limit counts it
//! (`relay::client_ip`: an IPv4 address, or an IPv6 address's /64), never
//! stored as it is: [`visit_hash`] (one per share) and [`day_hash`] (one per
//! UTC day) are HMAC-SHA256 under [`visitor_key`], which is derived from the
//! edition's secret (`MB_COMMUNITY_SECRET` or `<data>/community/secret`, not
//! in the database), cut to 16 bytes. A new secret makes everyone new.

use axum::http::{HeaderMap, header};
use chrono::NaiveDate;
use mb_store::community_go as store;

use super::Cfg;
use crate::Service;
use crate::community::social::share;
use crate::community::{Community, is_address, relay, siws};

/// User-Agents that are never a person opening a page: link-preview
/// fetchers, search and AI crawlers, headless browsers and HTTP libraries
/// (matched in lower case, anywhere in the string). Each entry is a whole
/// token a bot sends, never a few letters a person's browser may hold inside
/// another word (a CUBOT phone's model, an app's name): a product name
/// ending in "bot" with its version ("Googlebot/2.1"), a contact link
/// ("+https://…"), or a fetcher by name. A preview fetcher doesn't run the
/// page's script anyway; this is the second net.
pub const CRAWLERS: &[&str] = &[
    // Marks a person's browser never carries.
    "bot/",
    "+http",
    "crawler",
    "spider",
    // Link previews and unfurlers.
    "telegrambot",
    "slackbot",
    "slack-imgproxy",
    "twitterbot",
    "discordbot",
    "linkedinbot",
    "redditbot",
    "pinterestbot",
    "facebookexternalhit",
    "facebookcatalog",
    "meta-externalagent",
    "meta-externalfetcher",
    "whatsapp/",
    "embedly",
    "iframely",
    "unfurl",
    "vkshare",
    "skypeuripreview",
    "bingpreview",
    "google web preview",
    "mastodon/",
    "pleroma",
    "misskey",
    // Search and AI crawlers.
    "googlebot",
    "google-inspectiontool",
    "googleother",
    "google-pagerenderer",
    "bingbot",
    "applebot",
    "yandexbot",
    "duckduckbot",
    "petalbot",
    "bytespider",
    "baiduspider",
    "yahoo! slurp",
    "gptbot",
    "claudebot",
    "ccbot",
    "perplexitybot",
    "perplexity-user",
    "ahrefsbot",
    "semrushbot",
    "mj12bot",
    "outbrain",
    // Headless browsers and test tools.
    "headlesschrome",
    "phantomjs",
    "puppeteer",
    "playwright",
    "selenium",
    "chrome-lighthouse",
    // HTTP libraries and tools.
    "curl/",
    "wget/",
    "python-",
    "python/",
    "go-http-client",
    "okhttp/",
    "java/",
    "node-fetch",
    "axios/",
    "undici",
    "httpclient",
    "libwww",
    "scrapy",
    "httpx",
    "aiohttp",
    "postmanruntime",
    "insomnia",
];

/// Whether a request's User-Agent is a crawler's (none at all counts as one).
pub fn crawler(ua: Option<&str>) -> bool {
    let Some(ua) = ua.map(str::trim).filter(|u| !u.is_empty()) else {
        return true;
    };
    let ua = ua.to_ascii_lowercase();
    CRAWLERS.iter().any(|c| ua.contains(c))
}

/// The key every visitor hash is made under (see the module doc).
pub fn visitor_key(c: &Community) -> [u8; 32] {
    siws::mac(&c.cfg.secret, b"community.go visitors/1")
}

fn cut(full: [u8; 32]) -> [u8; 16] {
    let mut out = [0u8; 16];
    out.copy_from_slice(&full[..16]);
    out
}

/// A person's hash for one share.
pub fn visit_hash(key: &[u8; 32], share: &str, address: &str) -> [u8; 16] {
    let data = format!("visit\0{share}\0{address}");
    cut(siws::mac(key, data.as_bytes()))
}

/// A person's hash for one UTC day (the shares they counted toward).
pub fn day_hash(key: &[u8; 32], day: NaiveDate, address: &str) -> [u8; 16] {
    let data = format!("day\0{day}\0{address}");
    cut(siws::mac(key, data.as_bytes()))
}

/// The address a request is counted by, when it is known.
pub fn address_of(h: &HeaderMap) -> Option<String> {
    let a = relay::client_ip(h);
    (a != "direct" && !a.is_empty()).then_some(a)
}

/// `social::http::create`'s hook, when a holder makes a share: keeps their
/// own hash for it, so their visits never count.
pub async fn shared(svc: &Service, c: &Community, share: &str, h: &HeaderMap) {
    let on = Cfg::load(svc).await.map(|cfg| cfg.on).unwrap_or(true);
    let Some(addr) = address_of(h).filter(|_| on) else {
        return;
    };
    let v = visit_hash(&visitor_key(c), share, &addr);
    if let Err(e) = store::set_sharer(&svc.store.pg, share, &v, c.now()).await {
        tracing::warn!(error = %format!("{e:#}"), "go: the sharer's hash wasn't kept");
    }
}

/// What a report that a share was opened came to (the route answers the
/// same whatever it was).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// A new person for this share.
    Counted,
    /// This person opened it before.
    Again,
    /// Not counted, and why.
    Ignored(&'static str),
}

/// A share page's report that it was opened: counted once per person, for a
/// share a live bounty covers (see the module doc for every rule).
pub async fn seen(svc: &Service, c: &Community, id: &str, h: &HeaderMap) -> Seen {
    match seen_inner(svc, c, id, h).await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "go: a visit couldn't be recorded");
            Seen::Ignored("error")
        }
    }
}

async fn seen_inner(svc: &Service, c: &Community, id: &str, h: &HeaderMap) -> anyhow::Result<Seen> {
    use Seen::Ignored;
    if !share::valid_id(id) {
        return Ok(Ignored("id"));
    }
    let ua = h.get(header::USER_AGENT).and_then(|v| v.to_str().ok());
    if crawler(ua) {
        return Ok(Ignored("crawler"));
    }
    // A browser says where the request came from: only this site's pages.
    if let Some(site) = h.get("sec-fetch-site").and_then(|v| v.to_str().ok())
        && !site.eq_ignore_ascii_case("same-origin")
    {
        return Ok(Ignored("cross_site"));
    }
    let Some(addr) = address_of(h) else {
        return Ok(Ignored("no_address"));
    };
    if !c.go.allow_beacon(&addr, std::time::Instant::now()) {
        return Ok(Ignored("rate"));
    }
    let pg = &svc.store.pg;
    let cfg = Cfg::load(svc).await?;
    if !cfg.on {
        return Ok(Ignored("off"));
    }
    // Without the key nothing can be confirmed: nothing is counted either.
    if !c.go.has_key() {
        return Ok(Ignored("no_key"));
    }
    let Some(s) = store::share_info(pg, id).await? else {
        return Ok(Ignored("no_share"));
    };
    if !s.answer || !is_address(&s.wallet) {
        return Ok(Ignored("not_an_answer"));
    }
    let now = c.now();
    let covered = store::bounties(pg, false)
        .await?
        .iter()
        .any(|b| super::live(b, now) && s.created_at >= b.since);
    if !covered {
        return Ok(Ignored("no_bounty"));
    }
    // The sharer's own visits: signed in as the sharer, or from the address
    // they shared from.
    if siws::session(svc, c, h).await.as_deref() == Some(s.wallet.as_str()) {
        return Ok(Ignored("own"));
    }
    let key = visitor_key(c);
    let v = visit_hash(&key, id, &addr);
    if store::sharer(pg, id).await?.as_deref() == Some(&v[..]) {
        return Ok(Ignored("own"));
    }
    let day = now.date_naive();
    let d = day_hash(&key, day, &addr);
    Ok(
        match store::record_visit(pg, id, &v, day, &d, cfg.address_shares_per_day, now).await? {
            store::Visit::Counted => Seen::Counted,
            store::Visit::Again => Seen::Again,
            store::Visit::DayCap => Ignored("address_cap"),
            store::Visit::NoShare => Ignored("no_share"),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crawlers_and_scripts_never_count_people_do() {
        for ua in [
            "Twitterbot/1.0",
            "TelegramBot (like TwitterBot)",
            "facebookexternalhit/1.1 (+http://www.facebook.com/externalhit_uatext.php)",
            "Mozilla/5.0 (compatible; Discordbot/2.0; +https://discordapp.com)",
            "Slackbot-LinkExpanding 1.0 (+https://api.slack.com/robots)",
            "WhatsApp/2.23.20.0",
            "LinkedInBot/1.0 (compatible; Mozilla/5.0; Apache-HttpClient +http://www.linkedin.com)",
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/120.0 Safari/537.36",
            "curl/8.4.0",
            "python-requests/2.31",
            "Go-http-client/1.1",
            "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)",
            "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; GPTBot/1.2; +https://openai.com/gptbot)",
            "",
        ] {
            assert!(crawler(Some(ua)), "{ua}");
        }
        assert!(crawler(None));
        for ua in [
            "Mozilla/5.0 (iPhone; CPU iPhone OS 17_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.2 Mobile/15E148 Safari/604.1",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36",
            "Mozilla/5.0 (Linux; Android 14; Pixel 8; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/120.0 Mobile Safari/537.36",
            "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 [FBAN/FBIOS;FBAV/440.0]",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 14.2; rv:121.0) Gecko/20100101 Firefox/121.0",
        ] {
            assert!(!crawler(Some(ua)), "{ua}");
        }
    }

    #[test]
    fn browsers_with_bot_like_letters_inside_other_words_count() {
        // Real phones and in-app browsers whose User-Agent holds "bot",
        // "preview", "headless" or "python" inside another word.
        for ua in [
            "Mozilla/5.0 (Linux; Android 11; CUBOT X30) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.6099.144 Mobile Safari/537.36",
            "Mozilla/5.0 (Linux; Android 12; KINGKONG 7 Build/SP1A.210812.016; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/119.0.6045.193 Mobile Safari/537.36 CUBOT",
            "Mozilla/5.0 (Linux; Android 10; CUBOT_NOTE_20) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Mobile Safari/537.36",
            "Mozilla/5.0 (Linux; Android 13; SM-S918B) AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/23.0 Chrome/115.0.0.0 Mobile Safari/537.36",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36 Edg/120.0.0.0",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 YaBrowser/24.1.0.0 Safari/537.36",
            "Mozilla/5.0 (Linux; Android 14; Pixel 7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.6099.43 Mobile Safari/537.36 OPR/79.1.4195.76922",
            "Mozilla/5.0 (Android 14; Mobile; rv:121.0) Gecko/121.0 Firefox/121.0",
            "Mozilla/5.0 (iPhone; CPU iPhone OS 17_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 Instagram 312.0.0.22.114 (iPhone15,3; iOS 17_2; en_US; en; scale=3.00; 1290x2796; 548339486)",
            "Mozilla/5.0 (Linux; Android 13; SM-A536B Build/TP1A.220624.014; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/119.0.6045.163 Mobile Safari/537.36 trill_320104 JsSdk/1.0 NetType/WIFI Channel/googleplay AppName/trill app_version/32.1.4 ByteLocale/en BytedanceWebview/d8a21c6",
            "Mozilla/5.0 (iPhone; CPU iPhone OS 17_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 Twitter for iPhone/10.19",
        ] {
            assert!(!crawler(Some(ua)), "{ua}");
        }
        // Bots named by their tokens are still left out.
        for ua in [
            "Mozilla/5.0 (Linux; Android 7.0;) AppleWebKit/537.36 (KHTML, like Gecko) Mobile Safari/537.36 (compatible; PetalBot;+https://webmaster.petalsearch.com/site/petalbot)",
            "Mozilla/5.0 (Linux; Android 5.0) AppleWebKit/537.36 (KHTML, like Gecko) Mobile Safari/537.36 (compatible; Bytespider; spider-feedback@bytedance.com)",
            "Mozilla/5.0 (compatible; YandexBot/3.0; +http://yandex.com/bots)",
            "Mozilla/5.0 (compatible; bingbot/2.0; +http://www.bing.com/bingbot.htm)",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_5) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/13.1.1 Safari/605.1.15 (Applebot/0.1; +http://www.apple.com/go/applebot)",
            "Mozilla/5.0 (compatible; Google-InspectionTool/1.0;)",
            "Mozilla/5.0 (compatible; Yahoo! Slurp; http://help.yahoo.com/help/us/ysearch/slurp)",
            "Mastodon/4.2.0 (http.rb/5.1.1; +https://mastodon.social/)",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36 BingPreview/1.0b",
            "Python/3.11 aiohttp/3.9.1",
            "okhttp/4.12.0",
            "Java/17.0.2",
            "Wget/1.21.4",
            "PostmanRuntime/7.36.0",
            "axios/1.6.2",
            "node-fetch/1.0 (+https://github.com/bitinn/node-fetch)",
            "Apache-HttpClient/4.5.14 (Java/17.0.2)",
            "Mozilla/5.0 (Linux; Android 11; moto g power (2022)) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/112.0.0.0 Mobile Safari/537.36 Chrome-Lighthouse",
            "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; ClaudeBot/1.0; +claudebot@anthropic.com)",
            "CCBot/2.0 (https://commoncrawl.org/faq/)",
        ] {
            assert!(crawler(Some(ua)), "{ua}");
        }
    }

    #[test]
    fn hashes_are_keyed_per_share_and_per_day() {
        let k1 = [1u8; 32];
        let k2 = [2u8; 32];
        let day = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let a = visit_hash(&k1, "share-a", "198.51.100.7");
        assert_eq!(a, visit_hash(&k1, "share-a", "198.51.100.7"));
        assert_ne!(
            a,
            visit_hash(&k1, "share-b", "198.51.100.7"),
            "not linkable across shares"
        );
        assert_ne!(a, visit_hash(&k1, "share-a", "198.51.100.8"));
        assert_ne!(a, visit_hash(&k2, "share-a", "198.51.100.7"), "keyed");
        let d = day_hash(&k1, day, "198.51.100.7");
        assert_ne!(d, day_hash(&k1, day.succ_opt().unwrap(), "198.51.100.7"));
        assert_ne!(&d[..], &a[..]);
        // The address isn't in the hash's bytes in any readable form.
        assert!(!String::from_utf8_lossy(&a).contains("198.51"));
    }
}
