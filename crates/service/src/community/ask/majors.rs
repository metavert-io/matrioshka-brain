//! The major tokens' prices: a fixed list of mints
//! (SOL, USDC, USDT, JUP, BONK, WIF, cbBTC) priced from Jupiter's price API
//! every minute, one call for all of them, at a fixed host (never one taken
//! from input). Every answer is stored as evidence; each value is kept only
//! if it is a finite positive number inside its token's plausible range,
//! with the token's own decimals, and no more than [`MAX_JUMP`] from the last
//! kept value within [`JUMP_WINDOW`] (stablecoins [`MAX_JUMP_STABLE`]).
//! Stored in `community_token_prices` with source `jupiter_price`.
//!
//! `token_price {token, hours?}` reads them (SOL from the brain's own
//! Jupiter quotes first, as `sol_price` does).
//!
//! Environment: `MB_COMMUNITY_MAJORS_EVERY_S` (default 60; 0 turns it off),
//! `MB_JUPITER_URL` (tests: a fake), `JUPITER_API_KEY` (optional, sent as
//! `x-api-key`, never logged).

use std::time::Duration;

use chrono::{DateTime, Utc};
use mb_store::NewEvidence;
use mb_store::community_ask::{self as store, TokenPrice};
use serde_json::{Value, json};

use super::prices::{self, MAX_HOURS};
use super::tools::{self, Ctx, Miss, Out};
use crate::Service;

/// Jupiter's API host (the price path under it).
pub const BASE: &str = "https://api.jup.ag";
pub const PRICE_PATH: &str = "/price/v3";
/// The largest answer read (bytes).
const MAX_BODY: usize = 64 * 1024;
/// A value further than this from the last kept one (within the window) is
/// refused as a likely bad read.
pub const MAX_JUMP: f64 = 0.5;
pub const MAX_JUMP_STABLE: f64 = 0.1;
pub const JUMP_WINDOW: chrono::Duration = chrono::Duration::minutes(15);
/// How old a latest price may be.
const FRESH: chrono::Duration = chrono::Duration::minutes(15);

/// A major token: symbol, mint, decimals, and the range a price must fall in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Token {
    pub symbol: &'static str,
    pub mint: &'static str,
    pub decimals: u8,
    pub lo: f64,
    pub hi: f64,
    pub stable: bool,
}

pub const TOKENS: &[Token] = &[
    Token {
        symbol: "SOL",
        mint: "So11111111111111111111111111111111111111112",
        decimals: 9,
        lo: 1.0,
        hi: 100_000.0,
        stable: false,
    },
    Token {
        symbol: "USDC",
        mint: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
        decimals: 6,
        lo: 0.5,
        hi: 1.5,
        stable: true,
    },
    Token {
        symbol: "USDT",
        mint: "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB",
        decimals: 6,
        lo: 0.5,
        hi: 1.5,
        stable: true,
    },
    Token {
        symbol: "JUP",
        mint: "JUPyiwrYJFskUPiHa7hkeR8VUtAeFoSYbKedZNsDvCN",
        decimals: 6,
        lo: 0.0001,
        hi: 1_000.0,
        stable: false,
    },
    Token {
        symbol: "BONK",
        mint: "DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263",
        decimals: 5,
        lo: 1e-9,
        hi: 0.1,
        stable: false,
    },
    Token {
        symbol: "WIF",
        mint: "EKpQGSJtjMFqKZ9KQanSqYXRcF8fBopzLHYxdM65zcjm",
        decimals: 6,
        lo: 0.00001,
        hi: 1_000.0,
        stable: false,
    },
    Token {
        symbol: "cbBTC",
        mint: "cbbtcf3aa214zXHbiAZQwf4122FBYbraNdFqgw4iMij",
        decimals: 8,
        lo: 1_000.0,
        hi: 10_000_000.0,
        stable: false,
    },
];

/// A major token by symbol (any case, `$` allowed; WSOL is SOL) or mint.
pub fn find(token: &str) -> Option<&'static Token> {
    let t = token.trim().trim_start_matches('$');
    TOKENS.iter().find(|x| {
        x.mint == t
            || x.symbol.eq_ignore_ascii_case(t)
            || (x.symbol == "SOL" && t.eq_ignore_ascii_case("wsol"))
    })
}

/// The values in a Jupiter price answer worth keeping: v3's `{mint:
/// {usdPrice, decimals, …}}` (v2's `{data: {mint: {price}}}` reads too),
/// only for the fixed list, each checked against its range and decimals.
/// `last` is each mint's last kept value within the jump window. Returns the
/// prices kept and the mints refused, with why.
pub fn read(
    v: &Value,
    last: &dyn Fn(&str) -> Option<f64>,
) -> (Vec<TokenPrice>, Vec<(String, String)>) {
    let mut keep = vec![];
    let mut refused = vec![];
    for t in TOKENS {
        let e = if v.get(t.mint).is_some() {
            &v[t.mint]
        } else {
            &v["data"][t.mint]
        };
        if e.is_null() {
            continue;
        }
        let usd = e["usdPrice"]
            .as_f64()
            .or_else(|| e["price"].as_f64())
            .or_else(|| e["price"].as_str().and_then(|s| s.parse().ok()));
        let Some(usd) = usd.filter(|u| u.is_finite() && *u > 0.0) else {
            refused.push((t.symbol.to_string(), "not a positive number".to_string()));
            continue;
        };
        if let Some(d) = e["decimals"].as_u64()
            && d != t.decimals as u64
        {
            refused.push((
                t.symbol.to_string(),
                format!("decimals {d}, not {}", t.decimals),
            ));
            continue;
        }
        if usd < t.lo || usd > t.hi {
            refused.push((
                t.symbol.to_string(),
                format!("{usd} is outside {}–{}", t.lo, t.hi),
            ));
            continue;
        }
        let jump = if t.stable { MAX_JUMP_STABLE } else { MAX_JUMP };
        if let Some(l) = last(t.mint)
            && (usd / l - 1.0).abs() > jump
        {
            refused.push((t.symbol.to_string(), format!("{usd} is too far from {l}")));
            continue;
        }
        keep.push(TokenPrice {
            mint: t.mint.to_string(),
            symbol: t.symbol.to_string(),
            usd,
        });
    }
    (keep, refused)
}

/// The price client: a fixed host, an optional key.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
    key: Option<String>,
}

impl Client {
    /// `base`: None for Jupiter itself (tests point it at a fake).
    pub fn new(base: Option<&str>, key: Option<&str>) -> Client {
        Client {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .user_agent("matrioshka-brain/0.1")
                .build()
                .unwrap_or_default(),
            base: base.unwrap_or(BASE).trim_end_matches('/').to_string(),
            key: key.filter(|k| !k.is_empty()).map(String::from),
        }
    }

    pub fn from_env() -> Client {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        Client::new(
            var("MB_JUPITER_URL").as_deref(),
            var("JUPITER_API_KEY").as_deref(),
        )
    }
}

/// Jupiter's price answer for `query`: its status and body, read only up
/// to [`MAX_BODY`]: one that says it is longer is refused before it is
/// read, and one that turns out longer is stopped there, never read whole.
async fn fetch(cl: &Client, query: &[(&str, String)]) -> anyhow::Result<(u16, Vec<u8>)> {
    const TOO_LARGE: &str = "Jupiter's price answer was too large";
    let mut req = cl
        .http
        .get(format!("{}{PRICE_PATH}", cl.base))
        .header("accept", "application/json")
        .query(query);
    if let Some(k) = &cl.key {
        req = req.header("x-api-key", k);
    }
    let mut res = req.send().await?;
    let status = res.status().as_u16();
    anyhow::ensure!(
        res.content_length().is_none_or(|n| n <= MAX_BODY as u64),
        TOO_LARGE
    );
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await? {
        anyhow::ensure!(body.len() + chunk.len() <= MAX_BODY, TOO_LARGE);
        body.extend_from_slice(&chunk);
    }
    Ok((status, body))
}

/// One read: every major token in one call; what was kept.
pub async fn poll_once(svc: &Service, cl: &Client, now: DateTime<Utc>) -> anyhow::Result<usize> {
    let pg = &svc.store.pg;
    let ids: Vec<&str> = TOKENS.iter().map(|t| t.mint).collect();
    let query = [("ids", ids.join(","))];
    let started = std::time::Instant::now();
    let (status, body) = fetch(cl, &query).await?;
    let evidence = svc
        .store
        .evidence
        .put(NewEvidence {
            source: "jupiter_rest",
            endpoint: PRICE_PATH,
            params: json!({"path": PRICE_PATH, "query": {"ids": query[0].1}}),
            status: status as i32,
            fetched_at: now,
            latency_ms: Some(started.elapsed().as_millis() as i32),
            items: ids.len() as i32,
            bytes: &body,
        })
        .await?;
    anyhow::ensure!((200..300).contains(&status), "Jupiter price HTTP {status}");
    let v: Value = serde_json::from_slice(&body)?;
    let mut last = std::collections::HashMap::new();
    for t in TOKENS {
        if let Some((usd, _)) =
            store::latest_token_price(pg, t.mint, now - JUMP_WINDOW, now).await?
        {
            last.insert(t.mint, usd);
        }
    }
    let (keep, refused) = read(&v, &|m| last.get(m).copied());
    for (sym, why) in &refused {
        tracing::warn!(token = %sym, why = %why, "ask: a major token's price was refused");
    }
    Ok(store::insert_token_prices(pg, &keep, now, &evidence).await? as usize)
}

/// The minute job (the community's hook): off with `MB_COMMUNITY_MAJORS_EVERY_S=0`.
pub fn start(svc: &Service) {
    let every = std::env::var("MB_COMMUNITY_MAJORS_EVERY_S")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(60);
    if every == 0 {
        return;
    }
    let svc = svc.clone();
    let cl = Client::from_env();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(15)).await;
        let mut tick = tokio::time::interval(Duration::from_secs(every.max(10)));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(e) = poll_once(&svc, &cl, Utc::now()).await {
                tracing::warn!(error = %e, "ask: reading the major tokens' prices failed");
            }
        }
    });
}

/// `token_price {token, hours?}`.
pub async fn lookup(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let pg = &cx.svc.store.pg;
    let now = cx.now;
    let asked = super::clean(input["token"].as_str().unwrap_or(""), 60);
    let Some(t) = find(&asked) else {
        return Err(Miss::from(
            "token_price covers SOL, USDC, USDT, JUP, BONK, WIF and cbBTC; for any other coin use price_history with its pool or mint (or find_coin with its symbol).",
        ));
    };
    let hours = match &input["hours"] {
        Value::Null => None,
        h => Some(
            h.as_i64()
                .filter(|h| (1..=MAX_HOURS).contains(h))
                .ok_or(format!("hours: 1 to {MAX_HOURS}"))?,
        ),
    };
    let coins = vec![t.mint.to_string()];
    let Some(hours) = hours else {
        // The latest: SOL from the brain's own quotes first.
        if t.symbol == "SOL"
            && let Some((usd, at, src)) = mb_store::community::sol_usd(pg, now, FRESH)
                .await
                .map_err(tools::internal)?
                .filter(|x| x.2 == "jupiter")
        {
            let mut o = prices::out(
                json!({"token": "SOL", "mint": t.mint, "usd": prices::sig(usd), "at": at.timestamp_millis(),
                       "source": format!("the brain's own Jupiter quotes ({src})")}),
                None,
                "SOL's price".into(),
                None,
            );
            o.kind = "price";
            o.coins = coins;
            tools::humanize(&mut o.body, now);
            return Ok(o);
        }
        let p = store::latest_token_price(pg, t.mint, now - FRESH, now)
            .await
            .map_err(tools::internal)?;
        let mut o = prices::out(
            match p {
                Some((usd, at)) => {
                    json!({"token": t.symbol, "mint": t.mint, "usd": prices::sig(usd),
                                          "at": at.timestamp_millis(), "source": "Jupiter's price API"})
                }
                None => json!({"token": t.symbol, "mint": t.mint, "usd": null,
                               "note": format!("No {} price from Jupiter in the last 15 minutes.", t.symbol)}),
            },
            None,
            format!("{}'s price", t.symbol),
            None,
        );
        o.kind = "price";
        o.coins = coins;
        if p.is_none() {
            o.outcome = tools::EMPTY;
        }
        tools::humanize(&mut o.body, now);
        return Ok(o);
    };
    let label = format!("{}'s price, last {hours} h", t.symbol);
    if t.symbol == "SOL" {
        let o = prices::sol(pg, now, hours).await.map_err(tools::internal)?;
        if o.series.is_some() {
            let mut o = o;
            o.coins = coins;
            return Ok(o);
        }
    }
    let (size, name) = prices::interval(hours, 300);
    let c = store::token_candles(pg, t.mint, now - chrono::Duration::hours(hours), now, size)
        .await
        .map_err(tools::internal)?;
    if c.len() < 2 {
        let mut o = prices::out(
            json!({"token": t.symbol, "covers_hours": hours,
                   "note": format!("The brain has too few {} prices from Jupiter in that window to show a trend (it reads them every minute and keeps two weeks).", t.symbol)}),
            None,
            label,
            None,
        );
        o.outcome = tools::TOO_LITTLE;
        o.coins = coins;
        return Ok(o);
    }
    let mut s = prices::summarize(&c, "usd", name, hours > 24);
    s.series["sources"] = json!(["jupiter"]);
    let mut body = s.body;
    body["token"] = json!(t.symbol);
    body["mint"] = json!(t.mint);
    body["covers_hours"] = json!(hours);
    body["source"] = json!("Jupiter's price API, read every minute");
    let mut o = prices::out(body, Some(s.series), label, None);
    o.coins = coins;
    tools::humanize(&mut o.body, now);
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A local Jupiter whose price answer is `n` bytes (`None`: endless,
    /// with no length given).
    async fn serve(n: Option<usize>) -> Client {
        let app = axum::Router::new().route(
            PRICE_PATH,
            axum::routing::get(move || async move {
                match n {
                    Some(n) => axum::body::Body::from(vec![b' '; n]),
                    None => {
                        axum::body::Body::from_stream(futures_util::stream::repeat_with(|| {
                            Ok::<_, std::io::Error>(axum::body::Bytes::from(vec![b' '; 16 * 1024]))
                        }))
                    }
                }
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        Client::new(Some(&url), None)
    }

    /// The price answer is read only up to MAX_BODY: one declared longer is
    /// refused unread, an endless one stopped at the limit (review F11 of
    /// the re-review).
    #[tokio::test]
    async fn the_price_answer_is_read_only_up_to_its_limit() {
        let q = [("ids", "x".to_string())];
        let cl = serve(None).await;
        let r = tokio::time::timeout(Duration::from_secs(5), fetch(&cl, &q))
            .await
            .expect("stopped at the limit, not read forever");
        assert!(r.unwrap_err().to_string().contains("too large"));
        let cl = serve(Some(MAX_BODY + 1)).await;
        assert!(fetch(&cl, &q).await.is_err());
        let cl = serve(Some(MAX_BODY)).await;
        let (status, body) = fetch(&cl, &q).await.unwrap();
        assert_eq!((status, body.len()), (200, MAX_BODY));
    }

    #[test]
    fn the_list_is_fixed_and_found_by_symbol_or_mint() {
        assert_eq!(TOKENS.len(), 7);
        assert_eq!(
            find("$usdc").unwrap().mint,
            "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"
        );
        assert_eq!(find("CBBTC").unwrap().symbol, "cbBTC");
        assert_eq!(find("wsol").unwrap().symbol, "SOL");
        assert_eq!(
            find("JUPyiwrYJFskUPiHa7hkeR8VUtAeFoSYbKedZNsDvCN")
                .unwrap()
                .symbol,
            "JUP"
        );
        assert!(find("PEPE").is_none());
        for t in TOKENS {
            assert!(crate::community::is_address(t.mint), "{}", t.symbol);
            assert!(t.lo > 0.0 && t.lo < t.hi);
        }
    }

    #[test]
    fn prices_are_sanity_checked() {
        let v = json!({
            "So11111111111111111111111111111111111111112": {"usdPrice": 140.2, "decimals": 9},
            "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v": {"usdPrice": 0.9999, "decimals": 6},
            // Out of range, wrong decimals, not a number, NaN-ish: refused.
            "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB": {"usdPrice": 7.0},
            "JUPyiwrYJFskUPiHa7hkeR8VUtAeFoSYbKedZNsDvCN": {"usdPrice": 0.5, "decimals": 9},
            "DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263": {"usdPrice": "lots"},
            // A jump from the last kept value: refused.
            "EKpQGSJtjMFqKZ9KQanSqYXRcF8fBopzLHYxdM65zcjm": {"usdPrice": 3.0},
            // Not on the list: never read.
            "SomeOtherMint1111111111111111111111111111111": {"usdPrice": 1.0},
        });
        let last = |m: &str| (m == "EKpQGSJtjMFqKZ9KQanSqYXRcF8fBopzLHYxdM65zcjm").then_some(1.0);
        let (keep, refused) = read(&v, &last);
        let syms: Vec<&str> = keep.iter().map(|k| k.symbol.as_str()).collect();
        assert_eq!(syms, vec!["SOL", "USDC"]);
        let bad: Vec<&str> = refused.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(bad, vec!["USDT", "JUP", "BONK", "WIF"]);
        // v2's shape reads too.
        let v2 =
            json!({"data": {"So11111111111111111111111111111111111111112": {"price": "141.5"}}});
        assert_eq!(read(&v2, &|_| None).0[0].usd, 141.5);
    }
}
