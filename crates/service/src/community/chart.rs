//! A coin's chart with what the brain saw, pinned to the moment: "Check a
//! coin", the Brain Cam's coin cards and Ask's price charts.
//!
//! - `GET /api/community/chart/{coin}?range=1h|6h|1d|1w|1m` ([`FORMAT`]):
//!   the coin's candles over the range, the candle size following it (1
//!   minute for an hour up to 4 hours for a month, [`Range::candle`]). From
//!   the same sources in the same order as Ask's `price_history`
//!   ([`prices::priced`]): CoinGecko's candles for its pool (with volume),
//!   else the brain's own readings of the pool's reserves on Solana (every
//!   15 minutes, so never finer than that), else its pool at graduation and
//!   the brain's looks, as points. Its market value where its supply is
//!   known (in USD, or SOL without SOL's price), else its price per token.
//!   A coin the brain has never followed answers `followed: false` with the
//!   words to say so and its collecting state (`collect`). A range with too
//!   few prices says why (`note`): whether the brain has any stored price at
//!   all decides it, so a short burst points at the shorter ranges that draw
//!   it (`drawable`), prices only older than a month are said as such, and
//!   only a coin with none at all is offered collecting.
//! - `GET /api/community/chart/{coin}/events` ([`EVENTS_FORMAT`]): the
//!   markers, each from a stored record ([`records`], [`assemble`]): the
//!   graduation (SOL at the start), each check (passed, or ruled out and
//!   why, the split supply included; checks in a row with the same result
//!   folded into the first), each look (15 minutes to 7 days: SOL left in
//!   the pool, holder concentration, split wallets), money moving in or out
//!   of the pool and sharp drops, live alerts, the takes shown publicly
//!   (never one held back), the coin's first minute on pump.fun (when
//!   `coin_origins` read it) and a proof receipt for each flag (sealed time
//!   when its batch landed on Solana, "not yet sealed" otherwise). Facts
//!   with times in plain words; wallets only shortened; no buy or sell
//!   words. Each marker's links are its evidence: the transaction, the
//!   proof, the stored reading.
//! - `POST /api/community/chart/{coin}/collect {}` (session, JSON + Origin):
//!   "Collect its history" for a coin the brain doesn't have, through Ask's
//!   acquire-on-demand ([`acquire::queue_for`]): only while Ask's mode lets
//!   the wallet ask, only for a coin without any stored price (else 409
//!   `has_prices`), the same caps, for wallets that stake (what the wallet
//!   stakes as Ask reads it, today's allowance), the same worker and
//!   CoinGecko budget. A failed collection is asked again only after its
//!   day (Ask's de-duplication): the answer says when (`retry_at`).
//!
//! The reads are database reads only (no outside call): open to anyone
//! without a key, at most [`PER_VISITOR`] in [`WINDOW`] per visitor (a
//! salted hash of the address, in memory), each answer cached for [`FRESH`]
//! and sent with `Cache-Control: public, max-age=30`, and at most
//! [`ALL_PER_WINDOW`] reads made in all (a cached answer, or a read the
//! visitor's own limit refused, doesn't count: [`State::admit`]). At most
//! [`MAX_MARKERS`] markers, the newest kept. MATRIOSHKA's own coin and pools
//! are refused.
//!
//! Adding a kind of marker (narrative tags, culture spikes later): read its
//! records in [`records`] (a field of [`Records`]), turn them into markers
//! in one function called from [`assemble`], and name the kind in
//! [`KINDS`]. The web draws a kind it doesn't know yet with a plain dot.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration as StdDuration, Instant};

use axum::extract::{DefaultBodyLimit, Path, Query, State as AxState};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, TimeZone, Utc};
use mb_store::community_ask::{self as ask_store, Candle};
use mb_store::community_chart::{self as store, Coin};
use mb_store::community_receipts::{self as receipts_store, Flag, Seal};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::ask::{self, acquire, prices, receipts};
use super::{Community, graduations, is_address, mind, moves, relay, siws};
use crate::{Service, settings};

pub const FORMAT: &str = "mb-coin-chart/1";
pub const EVENTS_FORMAT: &str = "mb-coin-events/1";
/// The most candles one answer holds (a month of 4-hour candles is 180).
pub const MAX_CANDLES: usize = 200;
/// Reads per visitor in [`WINDOW`], and by everyone.
pub const PER_VISITOR: usize = 60;
pub const ALL_PER_WINDOW: usize = 3000;
pub const WINDOW: StdDuration = StdDuration::from_secs(60);
/// How long an answer is reused.
pub const FRESH: StdDuration = StdDuration::from_secs(30);
/// Answers kept at most.
const CACHE_MAX: usize = 512;
/// Records read per coin at most: checks and moves (the latest).
const MAX_SCREENS: i64 = 300;
const MAX_MOVES: i64 = 150;
/// A take's words, cut to this.
const MAX_TAKE: usize = 280;
/// The most markers one answer holds (the page reads as many), the newest
/// kept.
pub const MAX_MARKERS: usize = 400;

/// The kinds of marker, in the order the filter lists them, with the
/// filter's words.
pub const KINDS: &[(&str, &str)] = &[
    ("graduation", "Graduation"),
    ("check", "Checks"),
    ("look", "Looks"),
    ("money", "Money in and out"),
    ("alert", "Live alerts"),
    ("take", "The brain’s takes"),
    ("origins", "First minute"),
    ("receipt", "Proof receipts"),
];

// ---- ranges and candles ----

/// The ranges a chart offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Range {
    Hour,
    SixHours,
    Day,
    Week,
    Month,
}

impl Range {
    pub const ALL: [Range; 5] = [
        Range::Hour,
        Range::SixHours,
        Range::Day,
        Range::Week,
        Range::Month,
    ];

    /// `1h`, `6h`, `1d`, `1w`, `1m` (also `24h`, `7d`, `30d`).
    pub fn parse(s: &str) -> Option<Range> {
        match s.trim() {
            "1h" => Some(Range::Hour),
            "6h" => Some(Range::SixHours),
            "1d" | "24h" => Some(Range::Day),
            "1w" | "7d" => Some(Range::Week),
            "1m" | "30d" => Some(Range::Month),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Range::Hour => "1h",
            Range::SixHours => "6h",
            Range::Day => "1d",
            Range::Week => "1w",
            Range::Month => "1m",
        }
    }

    pub fn hours(self) -> i64 {
        match self {
            Range::Hour => 1,
            Range::SixHours => 6,
            Range::Day => 24,
            Range::Week => 168,
            Range::Month => 720,
        }
    }

    /// The candle size for CoinGecko's candles: 1 minute for an hour, 5 for
    /// 6 hours, 15 for a day, an hour for a week, 4 hours for a month.
    pub fn candle(self) -> (i64, &'static str) {
        match self {
            Range::Hour => (60, "1m"),
            Range::SixHours => (300, "5m"),
            Range::Day => (900, "15m"),
            Range::Week => (3600, "1h"),
            Range::Month => (14_400, "4h"),
        }
    }

    /// The candle size for the brain's own reserve readings (every 15
    /// minutes): the range's, never finer than 15 minutes.
    pub fn reserve_candle(self) -> (i64, &'static str) {
        let c = self.candle();
        if c.0 < 900 { (900, "15m") } else { c }
    }

    pub fn words(self) -> &'static str {
        match self {
            Range::Hour => "the last hour",
            Range::SixHours => "the last 6 hours",
            Range::Day => "the last day",
            Range::Week => "the last week",
            Range::Month => "the last month",
        }
    }
}

/// A coin's prices over a range, ready to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub candles: Vec<Candle>,
    /// `usd`, or `sol` without SOL's price.
    pub unit: &'static str,
    /// `market value`, or `price per token` when its supply isn't known.
    pub what: &'static str,
    /// The candle size's name, or `looks` for points.
    pub interval: &'static str,
    pub points: bool,
    pub source: &'static str,
    pub sources: Vec<&'static str>,
}

/// The coin's prices over `range` up to `now` (`None`: the brain has no
/// market for the pool at all).
pub async fn series(
    pg: &sqlx::PgPool,
    pool: &str,
    range: Range,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<Series>> {
    let Some(m) = ask_store::coin_market(pg, pool).await? else {
        return Ok(None);
    };
    let since = now - Duration::hours(range.hours());
    let mut p = prices::priced(
        pg,
        &m,
        pool,
        since,
        now,
        range.candle(),
        range.reserve_candle(),
    )
    .await?;
    let supply = prices::supply(&m).filter(|s| s.is_finite() && *s > 0.0);
    if let Some(s) = supply {
        for k in p.candles.iter_mut() {
            k.open *= s;
            k.high *= s;
            k.low *= s;
            k.close *= s;
        }
    }
    let n = p.candles.len();
    if n > MAX_CANDLES {
        p.candles.drain(..n - MAX_CANDLES);
    }
    Ok(Some(Series {
        candles: p.candles,
        unit: if p.usd { "usd" } else { "sol" },
        what: if supply.is_some() {
            "market value"
        } else {
            "price per token"
        },
        interval: p.interval,
        points: p.points,
        source: p.source,
        sources: p.credit,
    }))
}

fn candle_json(k: &Candle) -> Value {
    let mut r = json!({"t": k.t.timestamp_millis(), "open": k.open, "high": k.high, "low": k.low, "close": k.close});
    if let Some(v) = k.volume {
        r["volume"] = json!(v);
    }
    r
}

/// The words for a coin the brain has never followed.
pub const NOT_FOLLOWED: &str =
    "The brain has never followed this coin, so it has no price history or records for it.";

/// The collecting line for a coin: what has been asked for it today, and
/// what it takes to ask.
fn collect_json(c: Option<&store::Collecting>, min_hold: f64, now: DateTime<Utc>) -> Value {
    let stake = acquire::stake_note(min_hold);
    match c {
        None => json!({
            "state": null,
            "words": format!("The brain can start collecting it now: its recent prices and trades, then every reading from here on. {stake}"),
            "stake_href": acquire::STAKE_HREF,
        }),
        Some(a) => {
            let ago = |t: DateTime<Utc>| {
                let m = (now - t).num_minutes().max(0);
                match m {
                    0 => "just now".to_string(),
                    1 => "a minute ago".to_string(),
                    m if m < 120 => format!("{m} minutes ago"),
                    m => format!("{} hours ago", m / 60),
                }
            };
            let words = match a.state.as_str() {
                "pending" | "running" => format!(
                    "The brain started collecting it {}. Its prices show here once they arrive, usually within a few minutes.",
                    ago(a.requested_at)
                ),
                "ready" => {
                    "The brain collected it earlier today: what it found is shown.".to_string()
                }
                "skipped" => {
                    "The brain can't collect this one: it isn't a coin it may follow.".to_string()
                }
                _ => format!(
                    "The brain tried to collect it {} and couldn't: {} It can try again from {}.",
                    ago(a.requested_at),
                    a.reason.as_deref().unwrap_or("no data arrived."),
                    retry_words(a.requested_at + acquire::DEDUP, now)
                ),
            };
            let mut v = json!({"state": a.state, "words": words, "requested_at": a.requested_at.timestamp_millis(),
                               "stake_href": acquire::STAKE_HREF});
            // A request is one a day per coin (Ask's de-duplication): a
            // failed one can be asked again only once its day is over.
            if a.state == "failed" {
                v["retry_at"] = json!((a.requested_at + acquire::DEDUP).timestamp_millis());
            }
            v
        }
    }
}

/// "16:05 UTC", or "16:05 UTC on Dec 20" on another day than `now`'s.
fn retry_words(t: DateTime<Utc>, now: DateTime<Utc>) -> String {
    if t.date_naive() == now.date_naive() {
        t.format("%H:%M UTC").to_string()
    } else {
        t.format("%H:%M UTC on %b %-d").to_string()
    }
}

async fn collecting(
    svc: &Service,
    keys: &[String],
    now: DateTime<Utc>,
) -> anyhow::Result<Option<store::Collecting>> {
    store::collecting(&svc.store.pg, keys, now - acquire::DEDUP).await
}

/// MATRIOSHKA's mint and pools (never charted).
async fn own_list(svc: &Service, c: &Community) -> anyhow::Result<Vec<String>> {
    let mut v: Vec<String> = super::kept_out_pools_for(&svc.store.pg, Some(&c.cfg.mint))
        .await?
        .into_iter()
        .collect();
    v.extend(c.own_addresses());
    v.sort();
    v.dedup();
    Ok(v)
}

/// Why a chart can't be read.
#[derive(Debug)]
pub enum ChartError {
    BadAddress,
    Own,
    Failed(anyhow::Error),
}

impl From<anyhow::Error> for ChartError {
    fn from(e: anyhow::Error) -> Self {
        ChartError::Failed(e)
    }
}

/// The coin `asked` stands for, after the refusals.
async fn coin_of(svc: &Service, c: &Community, asked: &str) -> Result<Option<Coin>, ChartError> {
    if !is_address(asked) {
        return Err(ChartError::BadAddress);
    }
    let own = own_list(svc, c).await?;
    if own.iter().any(|o| o == asked) {
        return Err(ChartError::Own);
    }
    Ok(store::resolve(&svc.store.pg, asked, &own).await?)
}

/// The chart's answer for `asked` (a mint or a pool) over `range`.
pub async fn chart(
    svc: &Service,
    c: &Community,
    asked: &str,
    range: Range,
) -> Result<Value, ChartError> {
    let now = c.now();
    let pg = &svc.store.pg;
    let min_hold = settings::load(pg)
        .await?
        .f64("community.min_hold_to_watch")
        .max(0.0);
    let ranges: Vec<&str> = Range::ALL.iter().map(|r| r.key()).collect();
    let Some(coin) = coin_of(svc, c, asked).await? else {
        let col = collecting(svc, &[asked.to_string()], now).await?;
        return Ok(json!({
            "format": FORMAT, "followed": false, "asked": asked, "coin": null,
            "range": range.key(), "hours": range.hours(), "ranges": ranges,
            "words": NOT_FOLLOWED,
            "collect": collect_json(col.as_ref(), min_hold, now),
            "candles": [], "sources": [],
        }));
    };
    let s = series(pg, &coin.pool, range, now).await?;
    let mut out = json!({
        "format": FORMAT, "followed": true,
        "coin": {"pool": coin.pool, "mint": coin.mint,
                 "symbol": coin.symbol.as_deref().map(|s| ask::clean(s, 20)).filter(|s| !s.is_empty()),
                 "graduated": coin.graduated},
        "range": range.key(), "hours": range.hours(), "ranges": ranges,
        "candles": [], "sources": [],
    });
    if asked != coin.pool && asked != coin.mint {
        out["asked"] = json!(asked);
    }
    let enough = s.as_ref().is_some_and(|s| s.candles.len() >= 2);
    if let Some(s) = s.as_ref().filter(|_| enough) {
        out["interval"] = json!(s.interval);
        out["points"] = json!(s.points);
        out["unit"] = json!(s.unit);
        out["what"] = json!(s.what);
        out["candles"] = json!(s.candles.iter().map(candle_json).collect::<Vec<_>>());
        out["source"] = json!(s.source);
        out["sources"] = json!(s.sources);
        return Ok(out);
    }
    // Too few prices to draw this range: whether the brain has any stored
    // price at all decides what to say (and whether to offer to collect).
    match store::latest_price(pg, &coin.pool).await? {
        None => {
            out["note"] = json!("The brain follows this coin but has no prices for it yet.");
            let keys = vec![coin.pool.clone(), coin.mint.clone(), asked.to_string()];
            let col = collecting(svc, &keys, now).await?;
            out["collect"] = collect_json(col.as_ref(), min_hold, now);
        }
        Some(latest) => {
            out["latest_price_at"] = json!(latest.timestamp_millis());
            // The other ranges that can draw it (a short burst draws on the
            // shorter ones, where a month's 4-hour candles hold it in one).
            let mut drawable = vec![];
            if latest > now - Duration::hours(Range::Month.hours()) {
                for r in Range::ALL.into_iter().filter(|r| *r != range) {
                    if latest <= now - Duration::hours(r.hours()) {
                        continue;
                    }
                    if series(pg, &coin.pool, r, now)
                        .await?
                        .is_some_and(|s| s.candles.len() >= 2)
                    {
                        drawable.push(r);
                    }
                }
            }
            out["drawable"] = json!(drawable.iter().map(|r| r.key()).collect::<Vec<_>>());
            out["note"] = json!(no_prices_note(range, latest, now, &drawable));
        }
    }
    Ok(out)
}

/// What a chart with too few prices in `range` says, when the brain's latest
/// stored price is from `latest` and `drawable` ranges can draw it.
pub fn no_prices_note(
    range: Range,
    latest: DateTime<Utc>,
    now: DateTime<Utc>,
    drawable: &[Range],
) -> String {
    let when = |t: DateTime<Utc>| {
        if t.date_naive() == now.date_naive() {
            t.format("%H:%M UTC").to_string()
        } else {
            t.format("%b %-d, %Y").to_string()
        }
    };
    if latest <= now - Duration::hours(Range::Month.hours()) {
        return format!(
            "The brain has no prices for it in the last month: its latest is from {}.",
            when(latest)
        );
    }
    let cap = |s: &str| {
        let mut c = s.chars();
        c.next()
            .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
            .unwrap_or_default()
    };
    match drawable {
        [] => format!(
            "The brain has too few prices for it in {} to draw a chart; its latest is from {}.",
            range.words(),
            when(latest)
        ),
        [one] => format!(
            "The brain has too few prices for it in {}. {} has some.",
            range.words(),
            cap(one.words())
        ),
        many => format!(
            "The brain has too few prices for it in {}. {} have some.",
            range.words(),
            cap(&join_words(
                &many.iter().map(|r| r.words()).collect::<Vec<_>>()
            ))
        ),
    }
}

/// "a, b and c".
fn join_words(w: &[&str]) -> String {
    match w {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

// ---- markers ----

/// One marker: a fact with its time, from a stored record.
#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    /// Stable within the coin: `check.12`, `look.1h`, `move.40`.
    pub id: String,
    pub kind: &'static str,
    pub at: DateTime<Utc>,
    /// A few words for the marker's label.
    pub title: String,
    /// The fact in a sentence or two.
    pub words: String,
    /// A finer kind the icon may show: a check `passed` or `failed`; money
    /// `in`, `out` or `drop`; a receipt `sealed` or `not_sealed`.
    pub tone: Option<&'static str>,
    /// Its evidence: `tx` (a signature), `proof` (a flag's record), `seal`
    /// (the transaction that sealed it), `evidence` (a stored answer's hash),
    /// `pool`, `mint`.
    pub links: Value,
}

impl Marker {
    pub fn json(&self) -> Value {
        json!({"id": self.id, "kind": self.kind, "at": self.at.timestamp_millis(), "title": self.title,
               "words": self.words, "tone": self.tone, "links": self.links})
    }
}

/// Everything stored about a coin that a marker comes from.
#[derive(Clone, Debug, Default)]
pub struct Records {
    pub pool: String,
    pub mint: String,
    pub graduation: Option<store::Graduation>,
    pub screens: Vec<store::Screen>,
    pub looks: Vec<store::Look>,
    pub moves: Vec<store::Move>,
    pub alerts: Vec<store::Alert>,
    pub takes: Vec<store::Take>,
    pub origin: Option<store::Origin>,
    /// The flags committed (or to be) as proof records, with their seals:
    /// checks since graduation and shown takes.
    pub flags: HashMap<Flag, Option<Seal>>,
    pub anchoring_on: bool,
}

/// Reads a coin's records.
pub async fn records(svc: &Service, coin: &Coin) -> anyhow::Result<Records> {
    let pg = &svc.store.pg;
    let pool = coin.pool.as_str();
    let anchor = svc.status.read().unwrap().anchor.clone();
    let flags = receipts_store::flags_of(
        pg,
        std::slice::from_ref(&coin.pool),
        &anchor.network,
        10_000,
    )
    .await?
    .into_iter()
    .map(|f| (f.flag, f.seal))
    .collect();
    Ok(Records {
        pool: coin.pool.clone(),
        mint: coin.mint.clone(),
        graduation: store::graduation(pg, pool).await?,
        screens: store::screens(pg, pool, MAX_SCREENS).await?,
        looks: store::looks(pg, pool).await?,
        moves: store::moves(pg, pool, MAX_MOVES).await?,
        alerts: store::alerts(pg, pool).await?,
        takes: store::takes(pg, pool).await?,
        origin: store::origin(pg, &coin.mint).await?,
        flags,
        anchoring_on: anchor.state != "off",
    })
}

/// A stored answer's hash, when it is one (64 hex characters).
fn hash_ok(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())
}

fn stage_words(stage: &str) -> &'static str {
    ask::viral::STAGES
        .iter()
        .find(|(s, _, _)| *s == stage)
        .map_or("a while", |s| s.2)
}

/// Every marker of a coin, oldest first (at the same moment, in [`KINDS`]'
/// order).
pub fn assemble(r: &Records, now: DateTime<Utc>) -> Vec<Marker> {
    let mut out = vec![];
    graduation_markers(r, &mut out);
    let kept = check_markers(r, &mut out);
    look_markers(r, &mut out);
    money_markers(r, &mut out);
    alert_markers(r, &mut out);
    take_markers(r, &mut out);
    origin_markers(r, &mut out);
    receipt_markers(r, &kept, now, &mut out);
    let order = |k: &str| {
        KINDS
            .iter()
            .position(|(x, _)| *x == k)
            .unwrap_or(KINDS.len())
    };
    out.sort_by(|a, b| {
        a.at.cmp(&b.at)
            .then(order(a.kind).cmp(&order(b.kind)))
            .then(a.id.cmp(&b.id))
    });
    // At most MAX_MARKERS, the newest kept.
    let n = out.len();
    if n > MAX_MARKERS {
        out.drain(..n - MAX_MARKERS);
    }
    out
}

fn graduation_markers(r: &Records, out: &mut Vec<Marker>) {
    let Some(g) = &r.graduation else { return };
    out.push(Marker {
        id: "graduation".into(),
        kind: "graduation",
        at: g.at,
        title: "Graduated to PumpSwap".into(),
        words: format!(
            "Graduated from pump.fun to PumpSwap with {} SOL in its pool.",
            mind::sol_words(g.sol_start)
        ),
        tone: None,
        links: json!({"tx": g.signature, "pool": r.pool}),
    });
}

/// A check's failed rules, in words (empty when it passed).
fn failed_of(s: &store::Screen) -> Vec<(String, String)> {
    s.rules
        .as_array()
        .into_iter()
        .flatten()
        .filter(|x| x["pass"] == false)
        .map(|x| {
            (
                x["rule"].as_str().unwrap_or("").to_string(),
                mind::failed_words(x),
            )
        })
        .collect()
}

fn hm(t: DateTime<Utc>) -> String {
    t.format("%H:%M UTC").to_string()
}

/// The checks, each run of checks with the same result folded into its
/// first. Returns the ids of the checks shown.
fn check_markers(r: &Records, out: &mut Vec<Marker>) -> Vec<i64> {
    let mut shown: Vec<(usize, i64)> = vec![];
    let mut i = 0;
    while i < r.screens.len() {
        let s = &r.screens[i];
        let key = |x: &store::Screen| {
            (
                x.pass,
                failed_of(x).into_iter().map(|f| f.0).collect::<Vec<_>>(),
            )
        };
        let k0 = key(s);
        let mut j = i + 1;
        while j < r.screens.len() && key(&r.screens[j]) == k0 {
            j += 1;
        }
        let failed = failed_of(s);
        let mut words = if s.pass {
            // Never "passed" (TM-7): what ran, and that it isn't a rating.
            let ran = s
                .rules
                .as_array()
                .map_or(0, |a| a.iter().filter(|x| x["pass"] != false).count());
            format!(
                "{} ({}).",
                super::claims::none_failed_cap(ran, false),
                super::claims::NOT_A_RATING
            )
        } else {
            let reasons: Vec<String> = failed.iter().map(|f| f.1.clone()).collect();
            format!("Ruled out: {}.", reasons.join("; "))
        };
        let again = j - i - 1;
        if again > 0 {
            words.push_str(&format!(
                " Checked {} more {} after with the same result, the last at {}.",
                again,
                if again == 1 { "time" } else { "times" },
                hm(r.screens[j - 1].at)
            ));
        }
        let flagged = r.flags.contains_key(&Flag::Screen(s.id));
        let mut links = json!({"pool": r.pool});
        if flagged {
            links["proof"] = json!(Flag::Screen(s.id).record().to_string());
        }
        out.push(Marker {
            id: format!("check.{}", s.id),
            kind: "check",
            at: s.at,
            title: if s.pass {
                "Check: none failed".into()
            } else {
                "Check: ruled out".into()
            },
            words,
            tone: Some(if s.pass { "passed" } else { "failed" }),
            links,
        });
        shown.push((out.len() - 1, s.id));
        i = j;
    }
    shown.into_iter().map(|x| x.1).collect()
}

/// The SOL in a pool at a look against what it graduated with: "0.46 SOL
/// left in its pool, 0.5% of the 85 it graduated with", "5,068 SOL in its
/// pool, 60 times the 85 it graduated with".
pub fn pool_words(sol: f64, start: Option<f64>) -> String {
    let now = mind::sol_words(sol);
    let Some(s0) = start.filter(|s| *s > 0.0) else {
        return format!("{now} SOL in its pool");
    };
    let then = mind::sol_words(s0);
    let r = sol / s0;
    if r >= 2.0 {
        let times = if r >= 10.0 {
            mind::thousands(r.round())
        } else {
            graduations::pct_words(r)
        };
        format!("{now} SOL in its pool, {times} times the {then} it graduated with")
    } else if r >= 1.02 {
        format!("{now} SOL in its pool, up from the {then} it graduated with")
    } else if r > 0.98 {
        format!("{now} SOL in its pool, about the {then} it graduated with")
    } else {
        format!(
            "{now} SOL left in its pool, {}% of the {then} it graduated with",
            graduations::pct_words(r * 100.0)
        )
    }
}

fn look_markers(r: &Records, out: &mut Vec<Marker>) {
    let start = r.graduation.as_ref().map(|g| g.sol_start);
    for l in &r.looks {
        let f = &l.facts;
        let mut parts: Vec<String> = vec![];
        let sol_start = f["sol_start"].as_f64().or(start).filter(|s| *s > 0.0);
        if let Some(sol) = f["sol"].as_f64() {
            parts.push(pool_words(sol, sol_start));
        }
        match (f["split_accounts"].as_i64(), f["split_pct"].as_f64()) {
            (Some(n), Some(p)) if p >= graduations::SPLIT_FAIL_PCT => {
                parts.push(graduations::split_words(n, p));
            }
            _ => match (f["top10_pct"].as_f64(), f["top1_pct"].as_f64()) {
                (Some(t10), Some(t1)) => parts.push(format!(
                    "the 10 largest wallets hold {}% (the largest {}%)",
                    graduations::pct_words(t10),
                    graduations::pct_words(t1)
                )),
                (Some(t10), None) => parts.push(format!(
                    "the 10 largest wallets hold {}%",
                    graduations::pct_words(t10)
                )),
                _ => {}
            },
        }
        let body = if parts.is_empty() {
            "Nothing could be read.".to_string()
        } else {
            let mut s = parts.join("; ");
            if let Some(c) = s.get(0..1) {
                s = c.to_uppercase() + &s[1..];
            }
            format!("{s}.")
        };
        let ev = l
            .evidence
            .as_array()
            .into_iter()
            .flatten()
            .find(|e| e["what"].as_str().is_some_and(|w| w.contains("vaults")))
            .or_else(|| l.evidence.as_array().and_then(|a| a.first()))
            .and_then(|e| e["hash"].as_str())
            .filter(|h| hash_ok(h));
        let mut links = json!({"pool": r.pool});
        if let Some(h) = ev {
            links["evidence"] = json!(h);
        }
        out.push(Marker {
            id: format!("look.{}", l.stage),
            kind: "look",
            at: l.at,
            title: format!("Look, {} after graduating", stage_words(&l.stage)),
            words: body,
            tone: None,
            links,
        });
    }
}

fn evidence_links(pool: &str, ev: Option<&str>) -> Value {
    let mut links = json!({"pool": pool});
    if let Some(h) = ev.filter(|h| hash_ok(h)) {
        links["evidence"] = json!(h);
    }
    links
}

fn money_markers(r: &Records, out: &mut Vec<Marker>) {
    for m in &r.moves {
        let window = moves::window_words(m.window_s as i64);
        let span = format!(
            "{} to {} SOL",
            mind::sol_words(m.before_sol),
            mind::sol_words(m.after_sol)
        );
        let (title, words, tone) = match m.kind.as_str() {
            "inflow" => (
                "SOL into the pool",
                format!(
                    "{} SOL went into the pool in {window}: {span}.",
                    mind::sol_words(m.sol)
                ),
                "in",
            ),
            "outflow" => (
                "SOL out of the pool",
                format!(
                    "{} SOL came out of the pool in {window}, {}% of it: {span}.",
                    mind::sol_words(m.sol),
                    graduations::pct_words(m.share * 100.0)
                ),
                "out",
            ),
            "drop" => (
                "The pool lost most of its SOL",
                format!(
                    "The pool lost {}% of its SOL in {window}: {span}.",
                    graduations::pct_words(m.share * 100.0)
                ),
                "drop",
            ),
            _ => continue,
        };
        out.push(Marker {
            id: format!("move.{}", m.id),
            kind: "money",
            at: m.at,
            title: title.into(),
            words,
            tone: Some(tone),
            links: evidence_links(&r.pool, m.evidence.as_deref()),
        });
    }
}

fn alert_markers(r: &Records, out: &mut Vec<Marker>) {
    for a in &r.alerts {
        out.push(Marker {
            id: format!("alert.{}", a.id),
            kind: "alert",
            at: a.at,
            title: "Live alert".into(),
            words: format!(
                "Live alert: the pool lost {}% of its SOL within {}, from {} to {} SOL.",
                graduations::pct_words(a.lost_pct),
                moves::window_words(a.window_s as i64),
                mind::sol_words(a.from_sol),
                mind::sol_words(a.to_sol)
            ),
            tone: None,
            links: evidence_links(&r.pool, a.evidence.as_deref()),
        });
    }
}

fn take_markers(r: &Records, out: &mut Vec<Marker>) {
    for t in &r.takes {
        let words = ask::clean(&t.text, MAX_TAKE);
        if words.is_empty() {
            continue;
        }
        let mut links = json!({"pool": r.pool});
        if r.flags.contains_key(&Flag::Take(t.id)) {
            links["proof"] = json!(Flag::Take(t.id).record().to_string());
        }
        out.push(Marker {
            id: format!("take.{}", t.id),
            kind: "take",
            at: t.at,
            title: format!("The brain’s take at {}", stage_words(&t.stage)),
            words,
            tone: None,
            links,
        });
    }
}

fn origin_markers(r: &Records, out: &mut Vec<Marker>) {
    let Some(o) = &r.origin else { return };
    let v = &o.result;
    if v["found"] == false {
        return;
    }
    let Some(at) = v["created_time"]
        .as_i64()
        .and_then(|t| Utc.timestamp_opt(t, 0).single())
    else {
        return;
    };
    let pct = |x: &Value| x.as_f64().map(graduations::pct_words);
    let fm = &v["first_minute"];
    let mut parts = vec![];
    if let (Some(n), Some(p)) = (fm["buyers"].as_i64(), pct(&fm["bought_pct"])) {
        let mut s = format!(
            "In its first minute on pump.fun, {} {} got {p}% of the coin",
            mind::thousands(n as f64),
            if n == 1 { "wallet" } else { "wallets" }
        );
        if let Some(c) = pct(&v["creator_bought_pct"]).filter(|c| c != "0") {
            s.push_str(&format!(", its creator {c}%"));
        }
        parts.push(format!("{s}."));
    }
    if let (Some(n), Some(p)) = (
        v["snipers"]["wallets"].as_i64(),
        pct(&v["snipers"]["bought_pct"]),
    ) {
        parts.push(if n == 0 {
            "No snipers: nobody but its creator got any in its first 3 slots.".to_string()
        } else {
            format!(
                "Snipers, in its first 3 slots: {} {} with {p}%.",
                mind::thousands(n as f64),
                if n == 1 { "wallet" } else { "wallets" }
            )
        });
    }
    if let Some(c) = v["clusters"].as_array().and_then(|a| a.first()) {
        let n = c["n"].as_i64().unwrap_or(0);
        let by = if c["funder_is_creator"] == true {
            "its creator's wallet".to_string()
        } else {
            c["funder"]
                .as_str()
                .map(|f| format!("the same wallet ({})", ask::viral::short(f)))
                .unwrap_or_else(|| "the same wallet".into())
        };
        if let Some(p) = pct(&c["bought_pct"]) {
            parts.push(format!(
                "{n} early wallets were funded by {by} and got {p}%."
            ));
        }
    }
    if let Some(cr) = v["creator"].as_str().filter(|c| !c.is_empty()) {
        parts.push(format!("Its creator: {}.", ask::viral::short(cr)));
    }
    if parts.is_empty() {
        return;
    }
    // The coin's card is found by its pool (never its mint).
    let mut links = json!({"pool": r.pool, "mint": r.mint});
    if let Some(h) = o.evidence.as_deref().filter(|h| hash_ok(h)) {
        links["evidence"] = json!(h);
    }
    out.push(Marker {
        id: "origins".into(),
        kind: "origins",
        at,
        title: "Its first minute on pump.fun".into(),
        words: parts.join(" "),
        tone: None,
        links,
    });
}

/// A receipt for each flag shown: a check (since graduation) and a take.
fn receipt_markers(r: &Records, checks: &[i64], now: DateTime<Utc>, out: &mut Vec<Marker>) {
    let mut flags: Vec<(Flag, DateTime<Utc>, &str)> = vec![];
    for s in &r.screens {
        if checks.contains(&s.id) && r.flags.contains_key(&Flag::Screen(s.id)) {
            flags.push((Flag::Screen(s.id), s.at, "check"));
        }
    }
    for t in &r.takes {
        if r.flags.contains_key(&Flag::Take(t.id)) {
            flags.push((Flag::Take(t.id), t.at, "take"));
        }
    }
    for (flag, at, what) in flags {
        let seal = r.flags.get(&flag).and_then(|s| s.as_ref());
        let state = receipts::seal_state(seal);
        let landed = seal.filter(|s| s.state == "landed");
        let when = landed.and_then(|s| s.block_time).unwrap_or(at);
        let mut links = json!({"proof": flag.record().to_string()});
        // The sealing transaction's link is Solscan's mainnet page: only a
        // mainnet seal gets one (as `ask::receipts` does); its proof page
        // says where any other was sealed.
        if let Some(sig) = landed
            .filter(|s| s.network == "mainnet")
            .and_then(|s| s.signature.as_deref())
        {
            links["seal"] = json!(sig);
        }
        let of = if what == "check" {
            "The brain’s check"
        } else {
            "The brain’s take"
        };
        out.push(Marker {
            id: format!("receipt.{}", flag.reference()),
            kind: "receipt",
            at: when,
            title: if state == "sealed" {
                "Receipt: sealed on Solana".into()
            } else {
                "Receipt: not yet sealed".into()
            },
            words: format!(
                "{of} from {}: {}.",
                hm(at),
                receipts::receipt(at, seal, r.anchoring_on, now)
            ),
            tone: Some(if state == "sealed" {
                "sealed"
            } else {
                "not_sealed"
            }),
            links,
        });
    }
}

/// The events' answer for `asked`.
pub async fn events(svc: &Service, c: &Community, asked: &str) -> Result<Value, ChartError> {
    let now = c.now();
    let Some(coin) = coin_of(svc, c, asked).await? else {
        return Ok(
            json!({"format": EVENTS_FORMAT, "followed": false, "asked": asked, "events": [],
                         "kinds": kinds_json()}),
        );
    };
    let r = records(svc, &coin).await?;
    let m: Vec<Value> = assemble(&r, now).iter().map(Marker::json).collect();
    Ok(json!({
        "format": EVENTS_FORMAT, "followed": true,
        "coin": {"pool": coin.pool, "mint": coin.mint,
                 "symbol": coin.symbol.as_deref().map(|s| ask::clean(s, 20)).filter(|s| !s.is_empty())},
        "events": m,
        "kinds": kinds_json(),
        "anchoring": if r.anchoring_on { "on" } else { "off" },
        "sources": ["solana"],
    }))
}

fn kinds_json() -> Value {
    json!(
        KINDS
            .iter()
            .map(|(k, l)| json!({"kind": k, "label": l}))
            .collect::<Vec<_>>()
    )
}

// ---- limits and the cache ----

/// What [`State::admit`] lets a read do.
#[derive(Debug, PartialEq)]
pub enum Admit {
    /// Over a limit: when another is allowed.
    Limited(StdDuration),
    /// The answer kept for it.
    Cached(Value),
    /// Read it now.
    Read,
}

/// The chart's visitors and its answers reused.
pub struct State {
    visitors: Mutex<relay::Visitors>,
    all: Mutex<(Option<Instant>, usize)>,
    cache: Mutex<HashMap<String, (Instant, Value)>>,
    salt: [u8; 16],
}

impl Default for State {
    fn default() -> Self {
        State {
            visitors: Mutex::default(),
            all: Mutex::default(),
            cache: Mutex::default(),
            salt: rand::random(),
        }
    }
}

impl State {
    fn visitor(&self, ip: &str) -> u64 {
        let mut h = Sha256::new();
        h.update(self.salt);
        h.update(ip.as_bytes());
        let d = h.finalize();
        u64::from_le_bytes(d[..8].try_into().unwrap_or_default())
    }

    /// A read from `ip` for `key`, in this order: the visitor's own limit
    /// ([`PER_VISITOR`] in the window), then the answer kept for `key`, and
    /// only for a read that must be made, everyone's ([`ALL_PER_WINDOW`]). A
    /// read the visitor's limit refuses, or one served from the cache, never
    /// uses the site-wide budget.
    pub fn admit(&self, ip: &str, key: &str, now: Instant) -> Admit {
        let visitor = self.visitor(ip);
        if let Err(wait) = self
            .visitors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .allow(visitor, now, WINDOW, PER_VISITOR)
        {
            return Admit::Limited(wait);
        }
        if let Some(v) = self.cached(key, now) {
            return Admit::Cached(v);
        }
        let mut a = self.all.lock().unwrap_or_else(|e| e.into_inner());
        if a.0
            .is_none_or(|s| now.saturating_duration_since(s) >= WINDOW)
        {
            *a = (Some(now), 0);
        }
        if a.1 >= ALL_PER_WINDOW {
            let since = a.0.map_or(WINDOW, |s| now.saturating_duration_since(s));
            return Admit::Limited(WINDOW.saturating_sub(since));
        }
        a.1 += 1;
        Admit::Read
    }

    /// Tests: the site-wide reads counted in this window.
    #[doc(hidden)]
    pub fn site_reads(&self) -> usize {
        self.all.lock().unwrap_or_else(|e| e.into_inner()).1
    }

    fn cached(&self, key: &str, now: Instant) -> Option<Value> {
        let c = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        c.get(key)
            .filter(|(at, _)| now.saturating_duration_since(*at) < FRESH)
            .map(|(_, v)| v.clone())
    }

    fn keep(&self, key: String, v: Value, now: Instant) {
        let mut c = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if c.len() >= CACHE_MAX {
            c.retain(|_, (at, _)| now.saturating_duration_since(*at) < FRESH);
            if c.len() >= CACHE_MAX {
                c.clear();
            }
        }
        c.insert(key, (now, v));
    }

    /// Tests: forgets the answers kept.
    #[doc(hidden)]
    pub fn forget(&self) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// Forgets the answers kept for one coin (by any of its addresses).
    pub fn forget_coin(&self, addresses: &[&str]) {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|k, _| !addresses.iter().any(|a| k.split(':').any(|p| p == *a)));
    }
}

// ---- HTTP ----

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    Router::new()
        .route("/api/community/chart/{coin}", get(chart_get))
        .route("/api/community/chart/{coin}/events", get(events_get))
        .route(
            "/api/community/chart/{coin}/collect",
            post(collect).layer(DefaultBodyLimit::max(super::http::SMALL_BODY)),
        )
        .with_state(Ctx { svc, c })
}

fn with_cache(mut r: Response, control: &'static str) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(control));
    r
}

fn refuse(status: StatusCode, code: &str, words: &str) -> Response {
    with_cache(
        (status, Json(json!({"error": words, "code": code}))).into_response(),
        "no-store",
    )
}

fn off() -> Response {
    refuse(
        StatusCode::NOT_FOUND,
        "off",
        "Coin charts are off on this brain.",
    )
}

fn chart_error(e: ChartError) -> Response {
    match e {
        ChartError::BadAddress => refuse(
            StatusCode::BAD_REQUEST,
            "bad_address",
            "That doesn't look like a Solana address.",
        ),
        ChartError::Own => refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "own_coin",
            &crate::community::site::tok(
                "The brain leaves MATRIOSHKA, the community's own coin, out of everything it looks at.",
            ),
        ),
        ChartError::Failed(e) => {
            tracing::warn!(error = %format!("{e:#}"), "community: a coin's chart failed");
            refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "unreachable",
                "The brain couldn't read its records just now. Try again in a minute.",
            )
        }
    }
}

/// Counts the read, then serves it from the cache or `make`s it.
async fn served<F, Fut>(c: &Community, h: &HeaderMap, key: String, make: F) -> Response
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<Value, ChartError>>,
{
    let now = Instant::now();
    match c.chart.admit(&relay::client_ip(h), &key, now) {
        Admit::Limited(wait) => {
            let resets = Utc::now() + Duration::from_std(wait).unwrap_or(Duration::minutes(1));
            let mut r = (
                StatusCode::TOO_MANY_REQUESTS,
                Json(
                    json!({"error": "Too many chart reads from here in a minute. Try again shortly.",
                            "code": "visitor_limit", "resets_at": resets.timestamp_millis()}),
                ),
            )
                .into_response();
            r.headers_mut().insert(
                header::RETRY_AFTER,
                HeaderValue::from_str(&wait.as_secs().max(1).to_string())
                    .unwrap_or(HeaderValue::from_static("60")),
            );
            with_cache(r, "no-store")
        }
        Admit::Cached(v) => with_cache(Json(v).into_response(), "public, max-age=30"),
        Admit::Read => match make().await {
            Ok(v) => {
                c.chart.keep(key, v.clone(), now);
                with_cache(Json(v).into_response(), "public, max-age=30")
            }
            Err(e) => chart_error(e),
        },
    }
}

#[derive(Deserialize)]
struct RangeQ {
    range: Option<String>,
}

async fn chart_get(
    AxState(x): AxState<Ctx>,
    h: HeaderMap,
    Path(coin): Path<String>,
    Query(q): Query<RangeQ>,
) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let range = match q.range.as_deref() {
        None | Some("") => Range::Day,
        Some(r) => match Range::parse(r) {
            Some(r) => r,
            None => {
                return refuse(
                    StatusCode::BAD_REQUEST,
                    "bad_range",
                    "range: 1h, 6h, 1d, 1w or 1m.",
                );
            }
        },
    };
    let coin = coin.trim().to_string();
    // Not an address: refused before it counts against anything (TM-51).
    if !crate::community::is_address(&coin) {
        return chart_error(ChartError::BadAddress);
    }
    let key = format!("c:{coin}:{}", range.key());
    served(&c, &h, key, || chart(&x.svc, &c, &coin, range)).await
}

async fn events_get(AxState(x): AxState<Ctx>, h: HeaderMap, Path(coin): Path<String>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let coin = coin.trim().to_string();
    if !crate::community::is_address(&coin) {
        return chart_error(ChartError::BadAddress);
    }
    let key = format!("e:{coin}");
    served(&c, &h, key, || events(&x.svc, &c, &coin)).await
}

/// "Collect its history": queues the coin through Ask's acquire-on-demand.
async fn collect(AxState(x): AxState<Ctx>, h: HeaderMap, Path(coin): Path<String>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    if let Err(e) = siws::check_post(&c, &h) {
        return with_cache(e.into_response(), "no-store");
    }
    let wallet = match siws::require_session(&x.svc, &c, &h).await {
        Ok(w) => w,
        Err(_) => {
            return refuse(
                StatusCode::UNAUTHORIZED,
                "signed_out",
                "Sign in with your wallet first.",
            );
        }
    };
    let coin = coin.trim().to_string();
    let found = match coin_of(&x.svc, &c, &coin).await {
        Ok(f) => f,
        Err(e) => return chart_error(e),
    };
    let pg = &x.svc.store.pg;
    let st = match settings::load(pg).await {
        Ok(s) => s,
        Err(e) => return chart_error(ChartError::Failed(e)),
    };
    let ask_st = ask::AskSettings::from_settings(&st);
    // Collecting is part of Ask the Brain: its mode decides, as for an ask
    // (off: nobody; testers: only the wallets on its list).
    if let Some(why) = ask::quota::mode_why(&ask_st, &wallet) {
        return refuse(StatusCode::FORBIDDEN, why.code, &why.words);
    }
    // Only a coin the brain has no prices for is worth a collection (and the
    // allowances it uses up).
    if let Some(f) = &found {
        match store::latest_price(pg, &f.pool).await {
            Ok(Some(_)) => {
                return refuse(
                    StatusCode::CONFLICT,
                    "has_prices",
                    "The brain already has prices for this coin, so there's nothing to collect: its chart shows them.",
                );
            }
            Ok(None) => {}
            Err(e) => return chart_error(ChartError::Failed(e)),
        }
    }
    // What the wallet stakes, as Ask reads it: today's allowance (read from
    // Solana the first time in a UTC day).
    let staked = match ask::quota::ensure(&x.svc, &c, &ask_st, &wallet, c.now()).await {
        Ok(a) => a.staked,
        Err(e) => {
            tracing::warn!(error = %mb_perceive::solana::rpc::strip_url(&format!("{e:?}")), "community: reading a wallet's stake failed");
            return refuse(
                StatusCode::SERVICE_UNAVAILABLE,
                "unreadable",
                "The brain couldn't read your stake from Solana just now; try again in a minute.",
            );
        }
    };
    let own: HashSet<String> = match own_list(&x.svc, &c).await {
        Ok(v) => v.into_iter().collect(),
        Err(e) => return chart_error(ChartError::Failed(e)),
    };
    let is_own = |a: &str| own.contains(a);
    let asker = acquire::Asker {
        wallet: &wallet,
        staked,
        turn: None,
        now: c.now(),
    };
    let (target, pool, symbol) = match &found {
        Some(f) => (f.mint.as_str(), Some(f.pool.as_str()), f.symbol.as_deref()),
        None => (coin.as_str(), None, None),
    };
    match acquire::queue_for(&x.svc, &c, &ask_st, &is_own, &asker, target, pool, symbol).await {
        Ok(a) => {
            c.ask.acquire_wake.notify_one();
            // Only this coin's answers go (TM-51).
            let mut gone = vec![target, coin.as_str()];
            gone.extend(pool);
            c.chart.forget_coin(&gone);
            let v = collect_json(
                Some(&store::Collecting {
                    id: a.id,
                    state: a.state.clone(),
                    requested_at: a.requested_at,
                    ready_at: a.ready_at,
                    reason: a.reason.clone(),
                }),
                ask_st.min_hold,
                c.now(),
            );
            with_cache(Json(v).into_response(), "no-store")
        }
        Err(acquire::Refusal::Stake) => with_cache(
            (
                StatusCode::FORBIDDEN,
                Json(json!({"error": acquire::stake_note(ask_st.min_hold),
                            "code": "needs_stake", "href": acquire::STAKE_HREF})),
            )
                .into_response(),
            "no-store",
        ),
        Err(acquire::Refusal::Words(w)) => refuse(StatusCode::CONFLICT, "refused", &w),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_range_has_its_candle_size() {
        let sizes: Vec<_> = Range::ALL.iter().map(|r| r.candle().1).collect();
        assert_eq!(sizes, ["1m", "5m", "15m", "1h", "4h"]);
        for r in Range::ALL {
            assert_eq!(Range::parse(r.key()), Some(r));
            // Within the chart's candles (a partial one at each end).
            assert!(
                (r.hours() * 3600 / r.candle().0) as usize + 2 <= MAX_CANDLES,
                "{r:?}"
            );
            // The reserve readings are every 15 minutes: never finer.
            assert!(r.reserve_candle().0 >= 900);
            assert!(r.reserve_candle().0 >= r.candle().0);
        }
        assert_eq!(Range::parse("7d"), Some(Range::Week));
        assert_eq!(Range::parse("2h"), None);
    }

    #[test]
    fn a_visitor_gets_sixty_reads_a_minute() {
        let s = State::default();
        let t0 = Instant::now();
        for i in 0..PER_VISITOR {
            assert_eq!(s.admit("1.2.3.4", &format!("k{i}"), t0), Admit::Read);
        }
        assert!(matches!(s.admit("1.2.3.4", "k", t0), Admit::Limited(_)));
        assert_eq!(s.admit("5.6.7.8", "k", t0), Admit::Read, "another visitor");
        assert_eq!(
            s.admit("1.2.3.4", "k", t0 + WINDOW),
            Admit::Read,
            "a minute on"
        );
    }

    #[test]
    fn everyone_together_is_capped_too() {
        let s = State::default();
        let t0 = Instant::now();
        for i in 0..ALL_PER_WINDOW {
            let ip = format!("10.0.{}.{}", i / 50, i % 50);
            assert_eq!(s.admit(&ip, &format!("k{i}"), t0), Admit::Read);
        }
        assert!(matches!(s.admit("9.9.9.9", "new", t0), Admit::Limited(_)));
        assert_eq!(s.admit("9.9.9.9", "new", t0 + WINDOW), Admit::Read);
    }

    /// F8: a visitor refused by its own limit, and reads served from the
    /// cache, never use the site-wide budget; with the budget spent, a
    /// cached answer is still served.
    #[test]
    fn only_reads_that_are_made_count_against_everyone() {
        let s = State::default();
        let t0 = Instant::now();
        s.keep("hot".into(), json!({"cached": true}), t0);
        // One visitor hammering: 60 cached reads, then refusals.
        for _ in 0..PER_VISITOR {
            assert_eq!(
                s.admit("6.6.6.6", "hot", t0),
                Admit::Cached(json!({"cached": true}))
            );
        }
        for _ in 0..500 {
            assert!(matches!(s.admit("6.6.6.6", "cold", t0), Admit::Limited(_)));
        }
        assert_eq!(s.site_reads(), 0, "neither cached nor refused reads count");
        // The budget spent on real reads: a cached answer still comes back.
        for i in 0..ALL_PER_WINDOW {
            let ip = format!("10.1.{}.{}", i / 50, i % 50);
            assert_eq!(s.admit(&ip, &format!("m{i}"), t0), Admit::Read);
        }
        assert_eq!(s.site_reads(), ALL_PER_WINDOW);
        assert!(matches!(s.admit("7.7.7.7", "cold", t0), Admit::Limited(_)));
        assert_eq!(
            s.admit("8.8.8.8", "hot", t0),
            Admit::Cached(json!({"cached": true}))
        );
    }

    #[test]
    fn an_answer_is_reused_for_thirty_seconds() {
        let s = State::default();
        let t0 = Instant::now();
        s.keep("k".into(), json!(1), t0);
        assert_eq!(
            s.cached("k", t0 + StdDuration::from_secs(29)),
            Some(json!(1))
        );
        assert_eq!(s.cached("k", t0 + FRESH), None);
        for i in 0..CACHE_MAX + 5 {
            s.keep(format!("k{i}"), json!(i), t0);
        }
        assert!(s.cache.lock().unwrap().len() <= CACHE_MAX);
    }

    // ---- the markers, against the real rows of 19 Dec 2026 ----

    const USQR: &str = "51BDEhaTxfvqtQRyT3cVrJfRyDLZQgNEQqEggD8o4eXp";
    const GRAD_TX: &str = "5GradTx1111111111111111111111111111111111111111111111111111111111111";

    fn fixture(name: &str) -> Value {
        let path = format!(
            "{}/tests/fixtures/community/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn ts(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_str(&format!("{s}00"), "%Y-%m-%d %H:%M:%S%.f%#z")
            .or_else(|_| DateTime::parse_from_str(&format!("{s}00"), "%Y-%m-%d %H:%M:%S%#z"))
            .unwrap()
            .with_timezone(&Utc)
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 19, 14, 0, 0).unwrap()
    }

    /// USQR's records as production stored them: its graduation and looks
    /// (`viral-looks.json`), the split facts each look recorded from its
    /// real largest-holders answer, and its first check (a split supply),
    /// recorded as a proof record not sealed yet (anchoring off).
    fn usqr() -> Records {
        let rows: Vec<Value> = fixture("viral-looks.json")["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["pool"] == USQR)
            .cloned()
            .collect();
        let r0 = &rows[0];
        let looks = rows
            .iter()
            .map(|r| {
                let stage = r["stage"].as_str().unwrap();
                let mut facts = r["facts"].clone();
                let holders = fixture(&format!("viral-51BDEh-{stage}-holders.json"));
                let supply: u64 = facts["supply"].as_str().unwrap().parse().unwrap();
                let split = live::split_supply(
                    &holders["result"]["value"],
                    supply,
                    &[r["base_vault"].as_str().unwrap()],
                );
                graduations::split_facts(&mut facts, split);
                store::Look {
                    stage: stage.into(),
                    at: ts(r["at"].as_str().unwrap()),
                    facts,
                    evidence: r["evidence"].clone(),
                }
            })
            .collect();
        let split = json!([{"rule": "split_supply", "pass": false,
            "reason": "about 2,000 wallets hold exactly the same amount: 99.7% of the coin", "read": {"split_pct": 99.7}}]);
        Records {
            pool: USQR.into(),
            mint: r0["mint"].as_str().unwrap().into(),
            graduation: Some(store::Graduation {
                at: ts(r0["graduated_at"].as_str().unwrap()),
                signature: GRAD_TX.into(),
                sol_start: r0["quote_raw"].as_str().unwrap().parse::<f64>().unwrap() / 1e9,
            }),
            screens: vec![store::Screen {
                id: 7,
                at: ts("2026-12-19 02:32:28+"),
                pass: false,
                rules: split,
            }],
            looks,
            flags: [(Flag::Screen(7), None)].into_iter().collect(),
            ..Default::default()
        }
    }

    use crate::community::live;

    /// No marker reads as a call to trade: no buy or sell words, no arrows.
    fn neutral(m: &Marker) {
        let text = format!("{} {}", m.title, m.words).to_lowercase();
        for w in [
            "buy", "sell", "long", "short", "entry", "exit", "pump it", "moon",
        ] {
            assert!(
                !text
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|x| x == w || x == format!("{w}ing") || x == format!("{w}s")),
                "{w}: {text}"
            );
        }
        for a in ['↑', '↓', '←', '→', '▲', '▼', '⬆', '⬇', '➜', '⇧', '⇩', '🚀']
        {
            assert!(!text.contains(a), "{a}: {text}");
        }
    }

    #[test]
    fn usqrs_markers_tell_what_the_brain_saw_from_its_rows() {
        let r = usqr();
        let m = assemble(&r, now());
        let ids: Vec<&str> = m.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "graduation",
                "look.15m",
                "check.7",
                "receipt.screen.7",
                "look.1h",
                "look.6h"
            ]
        );
        let by = |id: &str| m.iter().find(|x| x.id == id).unwrap();
        let g = by("graduation");
        assert_eq!(g.at, ts("2026-12-19 02:17:18+"));
        assert_eq!(
            g.words,
            "Graduated from pump.fun to PumpSwap with 85 SOL in its pool."
        );
        assert_eq!(g.links["tx"], GRAD_TX);
        // The first look: the pool filled to 5,068 SOL, the supply split
        // into about 2,000 look-alike wallets (the top holder read 0.0%).
        let l = by("look.15m");
        assert_eq!(l.title, "Look, 15 minutes after graduating");
        assert_eq!(
            l.words,
            "5,068 SOL in its pool, 60 times the 85 it graduated with; about 2,000 wallets hold exactly the same amount: 99.7% of the coin."
        );
        assert_eq!(
            l.links["evidence"],
            "872b6e1cfdee926055fac439fad2103c36b5fa0ae7874f576934f3f70e8ed818"
        );
        let c = by("check.7");
        assert_eq!(c.title, "Check: ruled out");
        assert_eq!(c.tone, Some("failed"));
        assert_eq!(
            c.words,
            "Ruled out: about 2,000 wallets hold exactly the same amount: 99.7% of the coin."
        );
        assert_eq!(c.links["proof"], "community:screen.7");
        // Anchoring off, as on this site now: recorded, not yet sealed.
        let rc = by("receipt.screen.7");
        assert_eq!(rc.title, "Receipt: not yet sealed");
        assert_eq!(rc.at, c.at);
        assert_eq!(
            rc.words,
            "The brain’s check from 02:32 UTC: recorded at 02:32 UTC; not yet sealed on Solana."
        );
        assert!(rc.links.get("seal").is_none());
        // An hour after: emptied.
        let l1 = by("look.1h");
        assert!(
            l1.words
                .starts_with("0.46 SOL left in its pool, 0.5% of the 85 it graduated with; "),
            "{}",
            l1.words
        );
        for x in &m {
            neutral(x);
            assert!(
                !x.words
                    .contains("31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump")
            );
        }
    }

    #[test]
    fn a_sealed_receipt_sits_at_its_seal() {
        let mut r = usqr();
        let block = ts("2026-12-19 02:40:05+");
        r.anchoring_on = true;
        r.flags.insert(
            Flag::Screen(7),
            Some(Seal {
                batch: 3,
                state: "landed".into(),
                network: "mainnet".into(),
                signature: Some("4Seal".repeat(14)),
                sent: true,
                slot: Some(312_345_678),
                block_time: Some(block),
                landed_at: Some(block),
            }),
        );
        let m = assemble(&r, now());
        let rc = m.iter().find(|x| x.kind == "receipt").unwrap();
        assert_eq!(rc.at, block);
        assert_eq!(rc.title, "Receipt: sealed on Solana");
        assert_eq!(rc.tone, Some("sealed"));
        assert_eq!(rc.links["seal"], "4Seal".repeat(14));
        assert_eq!(
            rc.words,
            "The brain’s check from 02:32 UTC: recorded at 02:32 UTC; sealed on Solana at 02:40 UTC (slot 312,345,678)."
        );
        // After the 15-minute look and the check, before the hour's look.
        let ids: Vec<&str> = m.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids[3], "receipt.screen.7");
    }

    #[test]
    fn checks_with_the_same_result_fold_into_the_first() {
        let mut r = usqr();
        let fail = r.screens[0].rules.clone();
        let at = r.screens[0].at;
        let pass = json!([{"rule": "split_supply", "pass": true}]);
        for (id, min, rules, ok) in [
            (8, 30, fail.clone(), false),
            (9, 60, fail.clone(), false),
            (10, 90, pass.clone(), true),
            (11, 120, fail, false),
        ] {
            r.screens.push(store::Screen {
                id,
                at: at + Duration::minutes(min),
                pass: ok,
                rules,
            });
        }
        let m = assemble(&r, now());
        let checks: Vec<&Marker> = m.iter().filter(|x| x.kind == "check").collect();
        assert_eq!(
            checks.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["check.7", "check.10", "check.11"]
        );
        assert!(
            checks[0].words.ends_with(
                "Checked 2 more times after with the same result, the last at 03:32 UTC."
            ),
            "{}",
            checks[0].words
        );
        // A pass is never "passed" (TM-7).
        assert_eq!(
            checks[1].words,
            "No failed check among 1 automated check (not a safety rating)."
        );
        assert!(!crate::community::claims::says_passed(&checks[1].words));
        assert_eq!(checks[1].title, "Check: none failed");
        // Only checks that are proof records get a proof link and a receipt.
        assert!(checks[1].links.get("proof").is_none());
        assert_eq!(m.iter().filter(|x| x.kind == "receipt").count(), 1);
    }

    #[test]
    fn money_alerts_takes_and_the_first_minute_are_facts_in_plain_words() {
        let mut r = usqr();
        let at = ts("2026-12-19 03:01:00+");
        let ev = "ab".repeat(32);
        r.moves = vec![
            store::Move {
                id: 40,
                kind: "inflow".into(),
                at,
                sol: 12.5,
                share: 0.1,
                before_sol: 125.0,
                after_sol: 137.5,
                window_s: 45,
                evidence: Some(ev.clone()),
            },
            store::Move {
                id: 41,
                kind: "outflow".into(),
                at: at + Duration::minutes(1),
                sol: 40.0,
                share: 0.29,
                before_sol: 137.5,
                after_sol: 97.5,
                window_s: 120,
                evidence: None,
            },
            store::Move {
                id: 42,
                kind: "drop".into(),
                at: at + Duration::minutes(3),
                sol: 90.0,
                share: 0.923,
                before_sol: 97.5,
                after_sol: 7.5,
                window_s: 240,
                evidence: Some("not a hash".into()),
            },
        ];
        r.alerts = vec![store::Alert {
            id: 5,
            at: at + Duration::minutes(3),
            from_sol: 97.5,
            to_sol: 7.5,
            lost_pct: 92.3,
            window_s: 240,
            evidence: Some(ev.clone()),
        }];
        r.takes = vec![store::Take {
            id: 3,
            stage: "15m".into(),
            at: ts("2026-12-19 02:32:40+"),
            text: "The pool holds 5,068 SOL after 49 trades.\u{202e}".into(),
        }];
        r.flags.insert(Flag::Take(3), None);
        let creator = "CreatorWa11et1111111111111111111111111111111";
        let funder = "FunderWa11et11111111111111111111111111111111";
        r.origin = Some(store::Origin {
            done_at: Some(at),
            result: json!({"found": true, "created_time": 1_797_640_000, "creator": creator,
                "first_minute": {"buyers": 23, "bought_pct": 41.26, "transactions": 30, "read": 30},
                "creator_bought_pct": 2.0,
                "snipers": {"wallets": 3, "bought_pct": 12.0},
                "clusters": [{"funder": funder, "n": 4, "bought_pct": 9.5, "funder_is_creator": false}]}),
            evidence: Some(ev.clone()),
        });
        let m = assemble(&r, now());
        let by = |id: &str| m.iter().find(|x| x.id == id).unwrap();
        assert_eq!(
            by("move.40").words,
            "12 SOL went into the pool in 45 seconds: 125 to 138 SOL."
        );
        assert_eq!(by("move.40").tone, Some("in"));
        assert_eq!(by("move.40").links["evidence"], ev);
        assert_eq!(
            by("move.41").words,
            "40 SOL came out of the pool in 2 minutes, 29% of it: 138 to 98 SOL."
        );
        assert_eq!(
            by("move.42").words,
            "The pool lost 92.3% of its SOL in 4 minutes: 98 to 7.5 SOL."
        );
        assert!(
            by("move.42").links.get("evidence").is_none(),
            "a bad hash is no link"
        );
        assert_eq!(
            by("alert.5").words,
            "Live alert: the pool lost 92.3% of its SOL within 4 minutes, from 98 to 7.5 SOL."
        );
        let t = by("take.3");
        assert_eq!(t.words, "The pool holds 5,068 SOL after 49 trades.");
        assert_eq!(t.links["proof"], "community:take.3");
        assert!(m.iter().any(|x| x.id == "receipt.take.3"));
        let o = by("origins");
        assert_eq!(o.at, Utc.timestamp_opt(1_797_640_000, 0).unwrap());
        assert_eq!(
            o.words,
            "In its first minute on pump.fun, 23 wallets got 41.3% of the coin, its creator 2%. Snipers, in its first 3 slots: 3 wallets with 12%. 4 early wallets were funded by the same wallet (Fund…1111) and got 9.5%. Its creator: Crea…1111."
        );
        assert!(
            !o.words.contains(creator) && !o.words.contains(funder),
            "wallets only shortened"
        );
        // The same moment: kinds in the filter's order.
        let at3: Vec<&str> = m
            .iter()
            .filter(|x| x.at == at + Duration::minutes(3))
            .map(|x| x.kind)
            .collect();
        assert_eq!(at3, ["money", "alert"]);
        for x in &m {
            neutral(x);
        }
    }

    #[test]
    fn a_take_held_back_never_becomes_a_marker() {
        // `store::takes` reads shown takes only; a coin with none has no
        // take markers or take receipts.
        let r = usqr();
        let m = assemble(&r, now());
        assert!(m.iter().all(|x| x.kind != "take"));
        assert!(!m.iter().any(|x| x.id.starts_with("receipt.take")));
    }

    #[test]
    fn pool_words_say_how_it_compares_with_graduation() {
        assert_eq!(
            pool_words(0.46, Some(84.99)),
            "0.46 SOL left in its pool, 0.5% of the 85 it graduated with"
        );
        assert_eq!(
            pool_words(5068.04, Some(84.99)),
            "5,068 SOL in its pool, 60 times the 85 it graduated with"
        );
        assert_eq!(
            pool_words(200.0, Some(84.99)),
            "200 SOL in its pool, 2.4 times the 85 it graduated with"
        );
        assert_eq!(
            pool_words(100.0, Some(84.99)),
            "100 SOL in its pool, up from the 85 it graduated with"
        );
        assert_eq!(
            pool_words(85.0, Some(84.99)),
            "85 SOL in its pool, about the 85 it graduated with"
        );
        assert_eq!(pool_words(12.0, None), "12 SOL in its pool");
    }

    // ---- the review's findings (F1, F2, F3, F4, F5) ----

    /// F1: a busy coin's markers are capped at MAX_MARKERS, the newest kept.
    #[test]
    fn the_newest_markers_are_kept() {
        let mut r = usqr();
        let at = ts("2026-12-19 03:00:00+");
        r.moves = (0..450)
            .map(|i| store::Move {
                id: i,
                kind: "inflow".into(),
                at: at + Duration::seconds(i * 15),
                sol: 1.0,
                share: 0.01,
                before_sol: 100.0,
                after_sol: 101.0,
                window_s: 15,
                evidence: None,
            })
            .collect();
        let m = assemble(&r, now());
        assert_eq!(m.len(), MAX_MARKERS);
        assert_eq!(m.last().unwrap().id, "look.6h");
        assert!(m.iter().any(|x| x.id == "move.449"), "the newest move");
        assert!(
            !m.iter().any(|x| x.id == "graduation"),
            "the oldest go first"
        );
    }

    /// F4: the first-minute marker carries the pool (the coin card is found
    /// by it), not only the mint.
    #[test]
    fn the_first_minute_marker_carries_the_pool() {
        let mut r = usqr();
        r.origin = Some(store::Origin {
            done_at: None,
            result: json!({"found": true, "created_time": 1_797_640_000,
                "first_minute": {"buyers": 3, "bought_pct": 4.0}, "snipers": {"wallets": 0, "bought_pct": 0.0}}),
            evidence: None,
        });
        let m = assemble(&r, now());
        let o = m.iter().find(|x| x.kind == "origins").unwrap();
        assert_eq!(o.links["pool"], USQR);
        assert_eq!(o.links["mint"], r.mint);
    }

    /// F5: only a mainnet seal links its sealing transaction (Solscan's
    /// mainnet page); a devnet seal is still said, without the link.
    #[test]
    fn only_a_mainnet_seal_links_its_transaction() {
        for (network, linked) in [("mainnet", true), ("devnet", false), ("localnet", false)] {
            let mut r = usqr();
            r.anchoring_on = true;
            let block = ts("2026-12-19 02:40:05+");
            r.flags.insert(
                Flag::Screen(7),
                Some(Seal {
                    batch: 3,
                    state: "landed".into(),
                    network: network.into(),
                    signature: Some("4Seal".repeat(14)),
                    sent: true,
                    slot: Some(312_345_678),
                    block_time: Some(block),
                    landed_at: Some(block),
                }),
            );
            let m = assemble(&r, now());
            let rc = m.iter().find(|x| x.kind == "receipt").unwrap();
            assert_eq!(rc.links.get("seal").is_some(), linked, "{network}");
            assert_eq!(rc.links["proof"], "community:screen.7");
        }
    }

    /// F3: a failed collection says when it can be asked again (a request is
    /// one a day per coin), and nothing else does.
    #[test]
    fn a_failed_collection_says_when_it_can_be_tried_again() {
        let at = ts("2026-12-19 10:00:00+");
        let c = |state: &str| store::Collecting {
            id: 1,
            state: state.into(),
            requested_at: at,
            ready_at: None,
            reason: Some("No prices arrived within 45 minutes.".into()),
        };
        let v = collect_json(Some(&c("failed")), 100_000.0, now());
        assert_eq!(
            v["words"],
            "The brain tried to collect it 4 hours ago and couldn't: No prices arrived within 45 minutes. It can try again from 10:00 UTC on Dec 20."
        );
        assert_eq!(v["retry_at"], (at + acquire::DEDUP).timestamp_millis());
        for s in ["pending", "running", "ready", "skipped"] {
            assert!(
                collect_json(Some(&c(s)), 100_000.0, now())
                    .get("retry_at")
                    .is_none(),
                "{s}"
            );
        }
        assert!(collect_json(None, 100_000.0, now())["state"].is_null());
    }

    /// F2: too few prices in a range is said from whether the brain has any
    /// stored price: the ranges that draw it, or that its prices are older
    /// than a month.
    #[test]
    fn too_few_prices_say_where_the_prices_are() {
        let t = now();
        assert_eq!(
            no_prices_note(
                Range::Month,
                t - Duration::hours(1),
                t,
                &[Range::SixHours, Range::Day]
            ),
            "The brain has too few prices for it in the last month. The last 6 hours and the last day have some."
        );
        assert_eq!(
            no_prices_note(Range::Hour, t - Duration::hours(3), t, &[Range::Day]),
            "The brain has too few prices for it in the last hour. The last day has some."
        );
        assert_eq!(
            no_prices_note(Range::Day, t - Duration::minutes(30), t, &[]),
            "The brain has too few prices for it in the last day to draw a chart; its latest is from 13:30 UTC."
        );
        assert_eq!(
            no_prices_note(Range::Month, t - Duration::days(40), t, &[]),
            "The brain has no prices for it in the last month: its latest is from Nov 9, 2026."
        );
    }
}
