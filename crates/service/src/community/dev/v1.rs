//! The stable `/api/v1` routes added for developers (merged into the v1
//! router, so they're rate-limited, counted and answer across origins like
//! the rest). Each reads what the Brain Cam and Ask the Brain already read,
//! through the same code:
//!
//! - `GET /api/v1/openapi.json`: the OpenAPI 3.1 document.
//! - `GET /api/v1/graduations?since_hours=`: coins that graduated from
//!   pump.fun to PumpSwap while the brain watched, newest first.
//! - `GET /api/v1/pools/{a}/looks`: a graduate's looks (15 minutes, an hour
//!   and 6 hours after), the facts read at each, and its first check.
//! - `GET /api/v1/price-paths?since_hours=`: how each graduate's price went
//!   (the `ask_price_paths` view, migration 9007).
//! - `GET /api/v1/pools/{a}/candles?hours=&interval=`: a coin's market value,
//!   the series Ask's `price_history` builds (CoinGecko's candles with volume,
//!   else its pool's reserves, else the looks).
//! - `GET /api/v1/sol/candles?hours=&interval=`: SOL's price in USD from the
//!   brain's own Jupiter quotes.
//! - `GET /api/v1/checks/{mint}`: the coin check, with the same rules and
//!   limits as `/api/community/check/{mint}`.
//! - `GET /api/v1/feed`: the brain's events for bots as they happen
//!   (Server-Sent Events; developer or partner keys; `fast::stream`).
//! - `GET /api/v1/ownership/{mint}`, `/api/v1/ownership?mints=` and
//!   `/api/v1/ownership/schema.json`: the ownership map (`ownership/1`;
//!   `ownership::http`).
//! - `GET /api/v1/narratives/breadth`, `/api/v1/narratives/{slug}/breadth`
//!   and `/api/v1/narratives/rotation`: narrative breadth
//!   (`breadth::http`).
//! - `GET /api/v1/wallets/{address}`, `/api/v1/wallets/{address}/together/{other}`,
//!   `/api/v1/wallets/coins/{mint}`, `/api/v1/wallets/life/{mint}`, `/api/v1/wallets/methods`,
//!   `/api/v1/wallets/scan`, `/api/v1/wallets/reports`,
//!   `/api/v1/wallets/group/{id}`,
//!   `/api/v1/wallets/schema.json` and `/api/v1/wallets?addresses=` (keyed):
//!   Wallet Forensics (`ownership/2`; `forensics::http`); its validation
//!   report `/api/v1/wallets/validation[.md]` (keyed; `forensics::vhttp`).
//!
//! Every answer names its `source` (and `sources`), crediting CoinGecko
//! where its data is used. Coin names and symbols are anyone's text on the
//! chain: cleaned (`ask::clean`). MATRIOSHKA's own coin is left out.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use mb_store::community_dev as store;
use mb_types::Pubkey;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::community::ask::{self, prices};
use crate::community::{Community, check, relay};
use crate::{Service, ServiceError};

type R = Result<Json<Value>, ServiceError>;

/// CoinGecko's credit, wherever its data is used.
pub const COINGECKO_CREDIT: &str = "Data from CoinGecko (https://www.coingecko.com)";
/// The most graduates or price paths one answer lists.
pub const MAX_ROWS: i64 = 500;
/// The longest window for graduations, in hours (a week).
pub const MAX_SINCE_HOURS: i64 = 168;
/// The longest window for price paths, in hours (30 days).
pub const MAX_PATH_HOURS: i64 = 720;

pub fn routes() -> Router<Service> {
    Router::new()
        .route("/openapi.json", get(openapi))
        .route("/graduations", get(graduations))
        .route("/price-paths", get(price_paths))
        .route("/pools/{a}/looks", get(looks))
        .route("/pools/{a}/candles", get(pool_candles))
        .route("/sol/candles", get(sol_candles))
        .route("/checks/{mint}", get(checks))
        .route("/feed", get(crate::community::fast::stream::feed))
        .route(
            "/ownership/schema.json",
            get(crate::community::ownership::http::schema),
        )
        .route(
            "/ownership/{mint}",
            get(crate::community::ownership::http::one),
        )
        .route("/ownership", get(crate::community::ownership::http::bulk))
        .route(
            "/narratives/breadth",
            get(crate::community::breadth::http::v1_list),
        )
        .route(
            "/narratives/rotation",
            get(crate::community::breadth::http::v1_rotation),
        )
        .route(
            "/narratives/{slug}/breadth",
            get(crate::community::breadth::http::v1_one),
        )
        .route(
            "/wallets/methods",
            get(crate::community::forensics::http::v1_methods),
        )
        .route(
            "/wallets/schema.json",
            get(crate::community::forensics::http::v1_schema),
        )
        .route(
            "/wallets/validation",
            get(crate::community::forensics::vhttp::v1_report),
        )
        .route(
            "/wallets/validation.md",
            get(crate::community::forensics::vhttp::v1_report_md),
        )
        .route(
            "/wallets/coins/{mint}",
            get(crate::community::forensics::http::v1_coin),
        )
        .route(
            "/wallets/life/{mint}",
            get(crate::community::forensics::http::v1_life),
        )
        .route(
            "/wallets/scan",
            get(crate::community::forensics::http::v1_scan),
        )
        .route(
            "/wallets/reports",
            get(crate::community::forensics::http::v1_reports),
        )
        .route(
            "/wallets/group/{id}",
            get(crate::community::forensics::http::v1_group),
        )
        .route(
            "/wallets/{address}/together/{other}",
            get(crate::community::forensics::http::v1_pair),
        )
        .route(
            "/wallets/{address}",
            get(crate::community::forensics::http::v1_wallet),
        )
        .route("/wallets", get(crate::community::forensics::http::v1_bulk))
}

async fn openapi(State(s): State<Service>) -> Response {
    openapi_of(s.dev.community().as_deref())
}

/// The OpenAPI document (`/api/v1/openapi.json`,
/// `/developers/openapi.json`) with this site's main name as its server.
/// What the API's description opens with on a copy without a token.
const OWN_COPY_DOC: &str = "This is someone's own copy of the brain, with no community token: whatever is said below about holding, staking or signing in with a wallet doesn't apply. On the computer it runs on nothing needs a key; anywhere else, send the owner's token or a developer key its owner made.";

pub fn openapi_of(c: Option<&Community>) -> Response {
    let body = match c {
        Some(c) => {
            let o = c.site.origin();
            // The document describes a community's brain; an own copy says so.
            let doc = if c.has_token() {
                crate::community::site::tok(super::OPENAPI)
            } else {
                super::OPENAPI
                    .replace(" (MATRIOSHKA community edition)", "")
                    .replace(crate::community::site::PLACEHOLDER, "the community's token")
                    .replacen(
                        "\"description\": \"",
                        &format!("\"description\": \"{OWN_COPY_DOC} "),
                        1,
                    )
            };
            doc.replacen("\"url\": \"/\"", &format!("\"url\": {}", json!(o)), 1)
                .replacen(
                    "\"url\": \"/#/developers\"",
                    &format!("\"url\": {}", json!(format!("{o}/#/developers"))),
                    1,
                )
        }
        None => super::OPENAPI.to_string(),
    };
    let mut r = ([(header::CONTENT_TYPE, "application/json")], body).into_response();
    r.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=300"),
    );
    r
}

/// Anyone's text from the chain, made safe to show.
fn text(s: Option<&str>, max: usize) -> Value {
    match s.map(|s| ask::clean(s, max)).filter(|s| !s.is_empty()) {
        Some(s) => json!(s),
        None => Value::Null,
    }
}

fn address(a: &str) -> Result<(), ServiceError> {
    a.parse::<Pubkey>().map(|_| ()).map_err(|_| {
        ServiceError::BadRequest(format!("not a Solana address: {}", ask::clean(a, 50)))
    })
}

/// MATRIOSHKA's own mint (left out of every answer), when the feature is on.
fn own_mints(s: &Service) -> Vec<String> {
    s.dev
        .community()
        .map(|c| vec![c.cfg.mint.clone()])
        .unwrap_or_default()
}

const OWN: &str =
    "The brain leaves MATRIOSHKA, the community's own coin, out of everything it looks at.";

/// Refuses one of MATRIOSHKA's own pools.
async fn not_own_pool(s: &Service, pool: &str) -> Result<(), ServiceError> {
    let Some(c) = s.dev.community() else {
        return Ok(());
    };
    let own = crate::community::kept_out_pools_for(&s.store.pg, Some(&c.cfg.mint)).await?;
    if own.contains(pool) || c.own_addresses().iter().any(|a| a == pool) {
        return Err(ServiceError::Scope(crate::community::site::tok(OWN)));
    }
    Ok(())
}

#[derive(Deserialize)]
struct SinceQ {
    since_hours: Option<i64>,
}

const CHAIN_WATCH: &str = "Solana: pump.fun's migrations to PumpSwap and the pools' accounts, read by the brain's live chain watch";

async fn graduations(State(s): State<Service>, Query(q): Query<SinceQ>) -> R {
    let hours = q.since_hours.unwrap_or(24).clamp(1, MAX_SINCE_HOURS);
    let since = s.dev.now() - Duration::hours(hours);
    let rows = store::graduates(&s.store.pg, since, &own_mints(&s), MAX_ROWS).await?;
    let list: Vec<Value> = rows
        .iter()
        .map(|g| {
            json!({
                "pool": g.pool,
                "mint": g.mint,
                "symbol": text(g.symbol.as_deref(), 20),
                "name": text(g.name.as_deref(), 60),
                "graduated_at": g.graduated_at,
                "signature": g.signature,
                "slot": g.slot,
                "sol_start": g.quote_raw / 1e9,
                "tokens_start": g.decimals.map(|d| g.base_raw / 10f64.powi(d as i32)),
                "decimals": g.decimals,
                "lp_mint": g.lp_mint,
                "passed": g.passed,
                "looks": g.looks,
            })
        })
        .collect();
    let mut v = json!({
        "since_hours": hours,
        "since": since,
        "count": list.len(),
        "graduations": list,
        "source": CHAIN_WATCH,
        "sources": ["solana"],
    });
    crate::community::narratives_ui::attach::graduations(&s, &mut v).await;
    Ok(Json(v))
}

async fn looks(State(s): State<Service>, Path(a): Path<String>) -> R {
    address(&a)?;
    not_own_pool(&s, &a).await?;
    let pg = &s.store.pg;
    let g = store::graduate(pg, &a).await?.ok_or_else(|| {
        ServiceError::NotFound(
            "the brain didn't see that pool graduate (it keeps looks for coins that graduate from pump.fun to PumpSwap while it watches)".into(),
        )
    })?;
    if own_mints(&s).contains(&g.mint) {
        return Err(ServiceError::Scope(crate::community::site::tok(OWN)));
    }
    let looks = store::looks(pg, &a).await?;
    let takes = mb_store::community::takes_for(pg, &a).await?;
    let first = store::first_check(pg, &a, g.graduated_at).await?;
    let mut sources = vec!["solana"];
    let list: Vec<Value> = looks
        .iter()
        .map(|l| {
            match l.facts["sol_usd_source"].as_str() {
                Some("coingecko") if !sources.contains(&"coingecko") => sources.push("coingecko"),
                Some("jupiter") if !sources.contains(&"jupiter") => sources.push("jupiter"),
                _ => {}
            }
            let take = takes
                .iter()
                .find(|(stage, _, _)| *stage == l.stage)
                .map(|(_, _, t)| ask::clean(t, 600));
            json!({
                "stage": l.stage,
                "at": l.at,
                "facts": l.facts,
                "evidence": l.evidence,
                "take": take,
            })
        })
        .collect();
    let check = first.map(|(at, pass, rules)| {
        let failed: Vec<&str> = rules
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|r| r["pass"] == false)
                    .filter_map(|r| r["rule"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        json!({"at": at, "passed": pass, "failed": failed})
    });
    let mut source =
        format!("{CHAIN_WATCH}; dollar figures at SOL's price from the brain's Jupiter quotes");
    if sources.contains(&"coingecko") {
        source.push_str(&format!(" or CoinGecko's SOL price. {COINGECKO_CREDIT}"));
    }
    Ok(Json(json!({
        "pool": g.pool,
        "mint": g.mint,
        "symbol": text(g.symbol.as_deref(), 20),
        "name": text(g.name.as_deref(), 60),
        "graduated_at": g.graduated_at,
        "signature": g.signature,
        "slot": g.slot,
        "start": {
            "sol": g.quote_raw / 1e9,
            "tokens": g.decimals.map(|d| g.base_raw / 10f64.powi(d as i32)),
            "decimals": g.decimals,
        },
        "check": check,
        "looks": list,
        "source": source,
        "sources": sources,
    })))
}

async fn price_paths(State(s): State<Service>, Query(q): Query<SinceQ>) -> R {
    let hours = q.since_hours.unwrap_or(24).clamp(1, MAX_PATH_HOURS);
    let since = s.dev.now() - Duration::hours(hours);
    let rows = store::price_paths(&s.store.pg, since, &own_mints(&s), MAX_ROWS).await?;
    let list: Vec<Value> = rows
        .iter()
        .map(|r| {
            let mut v = serde_json::to_value(r).unwrap_or(Value::Null);
            v["symbol"] = text(r.symbol.as_deref(), 20);
            v
        })
        .collect();
    Ok(Json(json!({
        "since_hours": hours,
        "since": since,
        "count": list.len(),
        "price_paths": list,
        "about": {
            "sol_start": "SOL in the pool when it graduated",
            "sol_15m": "SOL in the pool at the 15-minute look (sol_1h, sol_6h likewise)",
            "price_change_15m_pct": "the price at the 15-minute look against the price at graduation, in percent (1h, 6h likewise)",
            "peak_change_pct": "the best of the three looks against graduation, in percent",
            "market_value_15m_usd": "the coin's market value at the 15-minute look, in USD at SOL's price then (1h, 6h likewise)",
            "top1_pct_15m": "the largest holder's share at the 15-minute look, in percent",
            "passed": "whether the brain's first check after graduating passed",
        },
        "source": format!("{CHAIN_WATCH}; market values at SOL's price from the brain's Jupiter quotes, or CoinGecko's when those are missing. {COINGECKO_CREDIT}"),
        "sources": ["solana", "jupiter", "coingecko"],
    })))
}

#[derive(Deserialize)]
struct CandlesQ {
    hours: Option<i64>,
    interval: Option<String>,
}

/// Candle sizes by name.
const INTERVALS: &[(&str, i64)] = &[
    ("5m", 300),
    ("15m", 900),
    ("1h", 3600),
    ("4h", 14_400),
    ("1d", 86_400),
];

fn interval_of(name: Option<&str>) -> Result<Option<(&'static str, i64)>, ServiceError> {
    match name.map(str::trim).filter(|n| !n.is_empty()) {
        None => Ok(None),
        Some(n) => INTERVALS
            .iter()
            .find(|(k, _)| *k == n)
            .copied()
            .map(Some)
            .ok_or_else(|| ServiceError::BadRequest("interval: 5m, 15m, 1h, 4h or 1d".into())),
    }
}

/// One candle of a series: (t in ms, open, high, low, close, volume).
type Row = (i64, f64, f64, f64, f64, Option<f64>);

fn rows_of(series: &Value) -> Vec<Row> {
    series["rows"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    Some((
                        r["t"].as_i64()?,
                        r["open"].as_f64()?,
                        r["high"].as_f64()?,
                        r["low"].as_f64()?,
                        r["close"].as_f64()?,
                        r["volume"].as_f64(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Candles merged into larger ones of `secs` (aligned to UTC multiples):
/// the first open, the highest high, the lowest low, the last close, the
/// volumes summed (none when no candle had one).
pub fn rebucket(rows: &[Row], secs: i64) -> Vec<Row> {
    let mut out: Vec<Row> = vec![];
    for &(t, o, h, l, c, v) in rows {
        let start = (t / 1000).div_euclid(secs) * secs * 1000;
        match out.last_mut() {
            Some(last) if last.0 == start => {
                last.2 = last.2.max(h);
                last.3 = last.3.min(l);
                last.4 = c;
                last.5 = match (last.5, v) {
                    (Some(a), Some(b)) => Some(a + b),
                    (a, b) => a.or(b),
                };
            }
            _ => out.push((start, o, h, l, c, v)),
        }
    }
    out
}

/// The candles as `/api/v1` gives them: `columns` and rows with `t` in UNIX
/// seconds (like `/bars`), in the size asked for when it's coarser than the
/// one the window allows.
fn candles(series: Option<&Value>, want: Option<(&'static str, i64)>) -> Value {
    let Some(series) = series else {
        return json!({"interval": null, "interval_s": null, "unit": null, "points": false,
                      "columns": COLUMNS, "candles": []});
    };
    let mut rows = rows_of(series);
    let points = series["points"] == true;
    let mut name = series["interval"].as_str().unwrap_or("").to_string();
    let mut secs = INTERVALS.iter().find(|(k, _)| *k == name).map(|(_, s)| *s);
    let mut note = None;
    if let (Some((wname, wsecs)), Some(have)) = (want, secs) {
        if wsecs > have {
            rows = rebucket(&rows, wsecs);
            name = wname.to_string();
            secs = Some(wsecs);
        } else if wsecs < have {
            note = Some(format!(
                "The finest candles for this window are {name}; ask for fewer hours for finer ones."
            ));
        }
    } else if want.is_some() && points {
        note = Some("These are the brain's looks, not candles, so they aren't merged.".into());
    }
    let list: Vec<Value> = rows
        .iter()
        .map(|(t, o, h, l, c, v)| json!([t / 1000, o, h, l, c, v]))
        .collect();
    let mut out = json!({
        "interval": if points { json!("looks") } else { json!(name) },
        "interval_s": if points { Value::Null } else { json!(secs) },
        "unit": series["unit"],
        "points": points,
        "columns": COLUMNS,
        "candles": list,
    });
    if let Some(n) = note {
        out["interval_note"] = json!(n);
    }
    out
}

const COLUMNS: [&str; 6] = ["t", "open", "high", "low", "close", "volume_usd"];

fn credit(sources: &[String]) -> Option<&'static str> {
    sources
        .iter()
        .any(|s| s == "coingecko")
        .then_some(COINGECKO_CREDIT)
}

async fn pool_candles(
    State(s): State<Service>,
    Path(a): Path<String>,
    Query(q): Query<CandlesQ>,
) -> R {
    address(&a)?;
    not_own_pool(&s, &a).await?;
    let want = interval_of(q.interval.as_deref())?;
    let hours = q.hours.unwrap_or(24).clamp(1, prices::MAX_HOURS);
    let now: DateTime<Utc> = s.dev.now();
    let out = prices::coin(&s.store.pg, &a, now, hours)
        .await?
        .ok_or_else(|| ServiceError::NotFound("the brain doesn't track that pool".into()))?;
    let b = &out.body;
    if own_mints(&s).iter().any(|m| b["mint"] == json!(m)) {
        return Err(ServiceError::Scope(crate::community::site::tok(OWN)));
    }
    let sources: Vec<String> = out
        .series
        .as_ref()
        .and_then(|s| s["sources"].as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let mut v = candles(out.series.as_ref(), want);
    v["pool"] = json!(a);
    v["mint"] = b["mint"].clone();
    v["symbol"] = text(b["symbol"].as_str(), 20);
    v["hours"] = json!(hours);
    v["what"] = b.get("what").cloned().unwrap_or(Value::Null);
    v["since_graduation"] = b.get("since_graduation").cloned().unwrap_or(Value::Null);
    if let Some(n) = b.get("note") {
        v["note"] = n.clone();
    }
    let mut source = b["source"]
        .as_str()
        .unwrap_or("the brain's stored prices")
        .to_string();
    if let Some(c) = credit(&sources) {
        source = format!("{source}. {c}");
    }
    v["source"] = json!(source);
    v["sources"] = json!(sources);
    Ok(Json(v))
}

async fn sol_candles(State(s): State<Service>, Query(q): Query<CandlesQ>) -> R {
    let want = interval_of(q.interval.as_deref())?;
    let hours = q.hours.unwrap_or(24).clamp(1, prices::MAX_HOURS);
    let out = prices::sol(&s.store.pg, s.dev.now(), hours).await?;
    let mut v = candles(out.series.as_ref(), want);
    v["hours"] = json!(hours);
    if let Some(n) = out.body.get("note") {
        v["note"] = n.clone();
    }
    v["source"] = json!("the brain's own Jupiter quotes (SOL to USDC)");
    v["sources"] = json!(["jupiter"]);
    Ok(Json(v))
}

/// The coin check: the same code, rules and limits as the community route
/// (one JSON answer; no stream).
async fn checks(State(s): State<Service>, h: HeaderMap, Path(mint): Path<String>) -> Response {
    let Some(c) = s.dev.community() else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "coin checks are off on this brain"})),
        )
            .into_response();
    };
    match check::check(&s, &c, &relay::client_ip(&h), &mint, None).await {
        Ok(mut v) => {
            for (k, max) in [("symbol", 20), ("name", 60)] {
                let t = text(v["coin"][k].as_str(), max);
                if v["coin"].is_object() {
                    v["coin"][k] = t;
                }
            }
            let mut sources = vec!["solana"];
            match v["sol_usd"]["source"].as_str() {
                Some("jupiter") => sources.push("jupiter"),
                Some("coingecko") => sources.push("coingecko"),
                _ => {}
            }
            if !v["known"].is_null() && !sources.contains(&"coingecko") {
                sources.push("coingecko");
            }
            let mut source = "Solana, read by the brain with its rules for graduates (CoinGecko's facts aren't read in a check)".to_string();
            if sources.contains(&"coingecko") {
                source = format!(
                    "{source}; what the brain already knew of its pool and SOL's price may come from CoinGecko. {COINGECKO_CREDIT}"
                );
            }
            v["source"] = json!(source);
            v["sources"] = json!(sources);
            let mut r = Json(v).into_response();
            r.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            r
        }
        Err(e) => check::error_response(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candles_merge_into_larger_ones() {
        let m = 60_000;
        let rows: Vec<Row> = vec![
            (0, 1.0, 2.0, 0.5, 1.5, Some(10.0)),
            (5 * m, 1.5, 3.0, 1.0, 2.0, None),
            (10 * m, 2.0, 2.5, 0.2, 0.4, Some(5.0)),
            (15 * m, 0.4, 0.9, 0.3, 0.8, None),
        ];
        let r = rebucket(&rows, 900);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0], (0, 1.0, 3.0, 0.2, 0.4, Some(15.0)));
        assert_eq!(r[1], (15 * m, 0.4, 0.9, 0.3, 0.8, None));
    }

    #[test]
    fn intervals_are_a_fixed_list() {
        assert_eq!(interval_of(None).unwrap(), None);
        assert_eq!(interval_of(Some("1h")).unwrap(), Some(("1h", 3600)));
        assert!(interval_of(Some("7m")).is_err());
        assert!(interval_of(Some("<x>")).is_err());
    }

    #[test]
    fn a_coarser_interval_is_merged_and_a_finer_one_explained() {
        let series = json!({"unit": "usd", "interval": "5m", "rows": [
            {"t": 0, "open": 1.0, "high": 1.0, "low": 1.0, "close": 1.0, "volume": 2.0},
            {"t": 300_000, "open": 1.0, "high": 4.0, "low": 1.0, "close": 3.0, "volume": 1.0},
        ], "volume": true});
        let v = candles(Some(&series), Some(("15m", 900)));
        assert_eq!(v["interval"], "15m");
        assert_eq!(v["candles"], json!([[0, 1.0, 4.0, 1.0, 3.0, 3.0]]));
        let series = json!({"unit": "usd", "interval": "1h", "rows": []});
        let v = candles(Some(&series), Some(("5m", 300)));
        assert_eq!(v["interval"], "1h");
        assert!(v["interval_note"].as_str().unwrap().contains("1h"));
        let v = candles(None, None);
        assert_eq!(v["candles"], json!([]));
    }
}
