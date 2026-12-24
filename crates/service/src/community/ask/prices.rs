//! Price history for Ask: SOL in USD from the brain's own Jupiter quotes, and
//! one coin's market value from CoinGecko's candles (with volume) or, where
//! the brain has none, from its PumpSwap pool's reserves read from Solana,
//! priced at that moment's SOL price.
//!
//! The model reads a summary and a short path (at most [`PATH`] points); a
//! chart that names the lookup (`"from": "e2"`) is drawn from the full series
//! (at most [`MAX_CANDLES`] candles), which the server attaches itself, so the
//! model never retypes a price.

use chrono::{DateTime, Duration, TimeZone, Utc};
use mb_store::community_ask::{self as store, Candle, CoinMarket};
use serde_json::{Value, json};

use super::tools::{self, Ctx, Miss, Out};

/// The most candles a chart draws.
pub const MAX_CANDLES: i64 = 120;
/// The most points of the path the model reads.
pub const PATH: usize = 12;
/// The longest window, in hours.
pub const MAX_HOURS: i64 = 168;
const WSOL: &str = "So11111111111111111111111111111111111111112";

/// The candle size for a window: the smallest of 5 minutes, 15 minutes, an
/// hour, 4 hours or a day that keeps it within [`MAX_CANDLES`], never below
/// `floor_s` (reserves are read every ten minutes or so).
pub fn interval(hours: i64, floor_s: i64) -> (i64, &'static str) {
    const SIZES: &[(i64, &str)] = &[
        (300, "5m"),
        (900, "15m"),
        (3600, "1h"),
        (14_400, "4h"),
        (86_400, "1d"),
    ];
    let span = hours.clamp(1, MAX_HOURS) * 3600;
    SIZES
        .iter()
        .copied()
        // A window of exactly N buckets touches N + 1 (partial ends): keep
        // strictly under the limit, and `summarize` keeps the last ones.
        .find(|(s, _)| *s >= floor_s && span / s < MAX_CANDLES)
        .unwrap_or((86_400, "1d"))
}

/// A time as the path shows it: the hour and minute (UTC), with the day when
/// the window is longer than a day.
fn when(t: DateTime<Utc>, long: bool) -> String {
    if long {
        t.format("%b %-d %H:%M UTC").to_string()
    } else {
        t.format("%H:%M UTC").to_string()
    }
}

/// A figure rounded for reading: 4 significant digits (so a tiny price keeps
/// its digits), as a JSON number when that survives the panel's rounding,
/// else as text.
pub fn sig(v: f64) -> Value {
    if !v.is_finite() {
        return Value::Null;
    }
    if v == 0.0 {
        return json!(0);
    }
    let mag = v.abs().log10().floor() as i32;
    let scale = 10f64.powi(3 - mag);
    let r = (v * scale).round() / scale;
    if r.abs() >= 0.01 {
        json!(r)
    } else {
        // Below a cent the model's view would round it to nothing: keep the
        // digits as text (the grounding check reads numbers in text too).
        let digits = (3 - mag).max(0) as usize;
        json!(format!("{r:.digits$}"))
    }
}

/// What the model reads about a series, and the series for a chart.
pub struct Summary {
    pub body: Value,
    pub series: Value,
}

/// The summary of candles in `unit` (`usd` or `sol`): start, end, high and
/// low (with when), the change, the biggest fall within an hour, and a path
/// of at most [`PATH`] closes.
pub fn summarize(c: &[Candle], unit: &str, interval: &str, long: bool) -> Summary {
    let c = &c[c.len().saturating_sub(MAX_CANDLES as usize)..];
    let first = &c[0];
    let last = &c[c.len() - 1];
    let hi = c
        .iter()
        .max_by(|a, b| a.high.total_cmp(&b.high))
        .unwrap_or(first);
    let lo = c
        .iter()
        .min_by(|a, b| a.low.total_cmp(&b.low))
        .unwrap_or(first);
    let change = (last.close / first.open - 1.0) * 100.0;
    let fall = interval_secs(interval).map_or(Fall::Unavailable, |s| biggest_fall(c, s));
    let step = c.len().div_ceil(PATH).max(1);
    let mut path: Vec<Value> = c
        .iter()
        .step_by(step)
        .map(|k| json!({"time": when(k.t, long), "close": sig(k.close)}))
        .collect();
    if !(c.len() - 1).is_multiple_of(step) {
        path.push(json!({"time": when(last.t, long), "close": sig(last.close)}));
    }
    // Candles far outside the rest (the panel offers a fitted or a log scale for
    // them): over UNUSUAL times the typical level, or under it divided by that.
    let unusual = unusual(c);
    let volume: f64 = c.iter().filter_map(|k| k.volume).sum();
    let has_volume = c.iter().any(|k| k.volume.is_some());
    let mut body = json!({
        "unit": unit,
        "interval": interval,
        "candles": c.len(),
        "start": sig(first.open),
        "start_at": first.t.timestamp_millis(),
        "end": sig(last.close),
        "end_at": last.t.timestamp_millis(),
        "high": sig(hi.high),
        "high_at": hi.t.timestamp_millis(),
        "low": sig(lo.low),
        "low_at": lo.t.timestamp_millis(),
        "change_pct": (change * 10.0).round() / 10.0,
        "volume_usd": has_volume.then(|| volume.round()),
        "path": path,
    });
    put_fall(&mut body, fall, interval);
    if !unusual.is_empty() {
        body["unusual_candles"] = json!(unusual
            .iter()
            .take(5)
            .map(|&i| json!({"time": when(c[i].t, long), "high": sig(c[i].high), "low": sig(c[i].low)}))
            .collect::<Vec<_>>());
        body["unusual_note"] = json!(format!(
            "{} candle(s) far outside the rest (over {UNUSUAL} times the typical level, or a fall to near zero): it may be a data error or a real spike or collapse; say so if you mention them. The panel lets the holder fit the chart to the rest or use a log scale.",
            unusual.len()
        ));
    }
    let rows: Vec<Value> = c
        .iter()
        .map(|k| {
            let mut r = json!({"t": k.t.timestamp_millis(), "open": k.open, "high": k.high, "low": k.low, "close": k.close});
            if let Some(v) = k.volume {
                r["volume"] = json!(v);
            }
            r
        })
        .collect();
    let series = json!({"unit": unit, "interval": interval, "rows": rows, "volume": has_volume});
    Summary { body, series }
}

/// The biggest fall within an hour, as a series' candles can show it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fall {
    /// From a peak (its percent, and when the peak's candle starts).
    Fell(f64, DateTime<Utc>),
    /// Nothing fell within any hour.
    None,
    /// The candles are an hour or longer: no two fit in one hour, so a fall
    /// within one can't be seen in them.
    Unavailable,
}

/// A candle size in seconds, from its name (`None` for the looks' points).
pub fn interval_secs(name: &str) -> Option<i64> {
    match name {
        "1m" => Some(60),
        "5m" => Some(300),
        "15m" => Some(900),
        "1h" => Some(3600),
        "4h" => Some(14_400),
        "1d" => Some(86_400),
        _ => None,
    }
}

/// The biggest fall within an hour in candles of `size_s` seconds: from a
/// peak to a later trough, both inside one 60-minute window. A candle's own
/// high and low never pair (which came first isn't known); what does count
/// is what comes in order: within a candle its open before its low and its
/// high before its close, and across candles a high in one and a low in a
/// later one, when both candles fit in the hour (from the start of the first
/// to the end of the second). Candles an hour or longer: [`Fall::Unavailable`].
pub fn biggest_fall(c: &[Candle], size_s: i64) -> Fall {
    let size = Duration::seconds(size_s);
    if size_s <= 0 || size >= Duration::hours(1) {
        return Fall::Unavailable;
    }
    let pct = |peak: f64, trough: f64| {
        (peak.is_finite() && trough.is_finite() && peak > 0.0)
            .then_some((trough / peak - 1.0) * 100.0)
    };
    let mut best: Option<(f64, DateTime<Utc>)> = None;
    let mut keep = |f: Option<f64>, at: DateTime<Utc>| {
        if let Some(f) = f
            && f < best.map_or(0.0, |b| b.0)
        {
            best = Some((f, at));
        }
    };
    for (i, a) in c.iter().enumerate() {
        keep(pct(a.open, a.low), a.t);
        keep(pct(a.high, a.close), a.t);
        for b in c[i + 1..]
            .iter()
            .take_while(|b| b.t + size - a.t <= Duration::hours(1))
        {
            if b.t > a.t {
                keep(pct(a.high, b.low), a.t);
            }
        }
    }
    match best {
        Some((f, at)) => Fall::Fell(f, at),
        None => Fall::None,
    }
}

/// The fall's fields in a summary (`interval`: the candles it was read from).
pub fn put_fall(body: &mut Value, fall: Fall, interval: &str) {
    if let Some(o) = body.as_object_mut() {
        o.remove("biggest_fall_note");
    }
    match fall {
        Fall::Fell(f, at) => {
            body["biggest_fall_within_an_hour_pct"] = json!((f * 10.0).round() / 10.0);
            body["biggest_fall_from_at"] = json!(at.timestamp_millis());
        }
        Fall::None => {
            body["biggest_fall_within_an_hour_pct"] = Value::Null;
            body["biggest_fall_from_at"] = Value::Null;
        }
        Fall::Unavailable => {
            body["biggest_fall_within_an_hour_pct"] = Value::Null;
            body["biggest_fall_from_at"] = Value::Null;
            body["biggest_fall_note"] = json!(format!(
                "Not available: the brain's prices for this window are {interval} candles, and a fall within an hour needs shorter ones. Don't give a figure for it."
            ));
        }
    }
}

/// How far out a candle must be to count as unusual (as the panel counts it).
pub const UNUSUAL: f64 = 100.0;

/// The candles (by index) far outside the rest: a high above UNUSUAL × the
/// median of the candles' middles, or a low under the median ÷ UNUSUAL. Fewer
/// than three candles are never unusual.
pub fn unusual(c: &[Candle]) -> Vec<usize> {
    let mut mids: Vec<f64> = c
        .iter()
        .map(|k| (k.high + k.low) / 2.0)
        .filter(|v| v.is_finite() && *v > 0.0)
        .collect();
    if mids.len() < 3 {
        return vec![];
    }
    mids.sort_by(f64::total_cmp);
    let med = mids[mids.len() / 2];
    c.iter()
        .enumerate()
        .filter(|(_, k)| k.high > med * UNUSUAL || k.low < med / UNUSUAL)
        .map(|(i, _)| i)
        .collect()
}

pub(crate) fn out(
    body: Value,
    series: Option<Value>,
    label: String,
    reference: Option<String>,
) -> Out {
    Out {
        body,
        kind: "prices",
        reference,
        label,
        series,
        outcome: tools::FOUND,
        coins: vec![],
    }
}

/// SOL's price in USD over the last `hours`.
pub async fn sol(pg: &sqlx::PgPool, now: DateTime<Utc>, hours: i64) -> anyhow::Result<Out> {
    let hours = hours.clamp(1, MAX_HOURS);
    let (size, name) = interval(hours, 300);
    let c = store::sol_candles(pg, now - Duration::hours(hours), now, size).await?;
    let label = format!("SOL's price, last {hours} h");
    if c.len() < 2 {
        let mut o = out(
            json!({"covers_hours": hours, "note": "The brain has too few SOL prices in that window to show a trend."}),
            None,
            label,
            None,
        );
        o.outcome = tools::TOO_LITTLE;
        return Ok(o);
    }
    let mut s = summarize(&c, "usd", name, hours > 24);
    s.series["sources"] = json!(["jupiter"]);
    let mut body = s.body;
    // A long window's candles are an hour or more: the fall within an hour
    // comes from 5-minute ones.
    if size >= 3600 {
        let fine = store::sol_candles(pg, now - Duration::hours(hours), now, 300).await?;
        if fine.len() >= 2 {
            put_fall(&mut body, biggest_fall(&fine, 300), "5m");
        }
    }
    body["covers_hours"] = json!(hours);
    body["source"] = json!("the brain's own Jupiter quotes (SOL to USDC)");
    Ok(out(body, Some(s.series), label, None))
}

/// The supply in whole tokens: CoinGecko's own (its fully diluted value over
/// its price), else the mint's supply and decimals.
pub(crate) fn supply(m: &CoinMarket) -> Option<f64> {
    if let (Some(f), Some(p)) = (m.fdv_usd, m.price_usd)
        && f > 0.0
        && p > 0.0
    {
        return Some(f / p);
    }
    match (m.supply_raw, m.decimals) {
        (Some(s), Some(d)) if s > 0.0 => Some(s / 10f64.powi(d as i32)),
        _ => None,
    }
}

fn scale(c: &mut [Candle], f: impl Fn(&Candle) -> Option<f64>) -> bool {
    for k in c.iter_mut() {
        let Some(m) = f(k).filter(|m| m.is_finite() && *m > 0.0) else {
            return false;
        };
        k.open *= m;
        k.high *= m;
        k.low *= m;
        k.close *= m;
    }
    true
}

/// SOL's price at each candle's time (the last one at or before it), from
/// SOL candles of the same size.
fn sol_at(sol: &[Candle], t: DateTime<Utc>) -> Option<f64> {
    sol.iter()
        .rev()
        .find(|s| s.t <= t)
        .or(sol.first())
        .map(|s| s.close)
}

/// A coin's price per token over a window, as candles: from CoinGecko's
/// candles (USD, with volume), else its PumpSwap pool's reserves (priced in
/// USD at SOL's price then; in SOL without one), else its pool at
/// graduation and the brain's looks as points.
pub struct Priced {
    pub candles: Vec<Candle>,
    pub usd: bool,
    pub credit: Vec<&'static str>,
    pub source: &'static str,
    /// The candle size's name ("5m", …, or "looks" for points).
    pub interval: &'static str,
    pub points: bool,
}

/// [`Priced`] for `pool` over (`since`, `now`]: CoinGecko's candles of
/// `cg` seconds, else reserves in candles of `res` seconds.
pub async fn priced(
    pg: &sqlx::PgPool,
    m: &CoinMarket,
    pool: &str,
    since: DateTime<Utc>,
    now: DateTime<Utc>,
    cg: (i64, &'static str),
    res: (i64, &'static str),
) -> anyhow::Result<Priced> {
    // CoinGecko's candles first: true highs and lows, and volume.
    let c = store::pool_candles(pg, pool, since, now, cg.0).await?;
    if c.len() >= 2 {
        return Ok(Priced {
            candles: c,
            usd: true,
            credit: vec!["coingecko"],
            source: "CoinGecko's candles for its pool",
            interval: cg.1,
            points: false,
        });
    }
    let mut out = Priced {
        candles: vec![],
        usd: false,
        credit: vec!["solana"],
        source: "its PumpSwap pool's reserves, read from Solana",
        interval: res.1,
        points: false,
    };
    // Its pool's reserves read from Solana (a graduate's pool pairs it with
    // SOL), priced at SOL's price then.
    if m.quote_mint.as_deref() == Some(WSOL)
        && let Some(d) = m.decimals
    {
        let mut c = store::reserve_candles(pg, pool, since, now, res.0).await?;
        let per_token = 10f64.powi(d as i32 - 9);
        scale(&mut c, |_| Some(per_token));
        let sol = store::sol_candles(pg, since - Duration::hours(1), now, res.0).await?;
        out.usd = !sol.is_empty() && scale(&mut c, |k| sol_at(&sol, k.t));
        if out.usd {
            out.credit = vec!["solana", "jupiter"];
        }
        out.candles = c;
    }
    // A graduate with too few readings: its price at graduation and at each
    // of the brain's looks (15 minutes, an hour and 6 hours after, and the
    // longer looks), as points.
    if out.candles.len() < 2
        && let (Some(at), Some(b0), Some(q0), Some(d)) = (
            m.graduated_at,
            m.grad_base_raw,
            m.grad_quote_raw,
            m.decimals,
        )
        && b0 > 0.0
    {
        let per_token = 10f64.powi(d as i32 - 9);
        let mut p: Vec<(DateTime<Utc>, f64, Option<f64>)> = vec![];
        let sol0 = store::sol_candles(pg, at - Duration::hours(1), at + Duration::minutes(5), 300)
            .await?
            .last()
            .map(|k| k.close);
        p.push((at, q0 / b0 * per_token, sol0));
        for (t, f) in store::look_points(pg, pool).await? {
            let sol = f["sol"].as_f64();
            let base = f["base_raw"].as_str().and_then(|b| b.parse::<f64>().ok());
            if let (Some(sol), Some(base)) = (sol, base.filter(|b| *b > 0.0)) {
                p.push((t, sol * 1e9 / base * per_token, f["sol_usd"].as_f64()));
            }
        }
        p.retain(|(t, _, _)| *t > since && *t <= now);
        if p.len() >= 2 {
            let usd = p.iter().all(|x| x.2.is_some_and(|u| u > 0.0));
            out = Priced {
                candles: p
                    .iter()
                    .map(|(t, sol_price, u)| {
                        let v = sol_price * if usd { u.unwrap_or(1.0) } else { 1.0 };
                        Candle {
                            t: *t,
                            open: v,
                            high: v,
                            low: v,
                            close: v,
                            volume: None,
                        }
                    })
                    .collect(),
                usd,
                credit: if usd {
                    vec!["solana", "jupiter"]
                } else {
                    vec!["solana"]
                },
                source: "its pool at graduation and the brain's looks after (15 minutes, 1 hour, 6 hours and later)",
                interval: "looks",
                points: true,
            };
        }
    }
    Ok(out)
}

/// One coin's market value over the last `hours` (in USD; in SOL when SOL's
/// price is missing; per token when its supply is unknown), and for a
/// graduate how it has done since graduating. Fewer than two prices in the
/// window: outcome `too_little`.
pub async fn coin(
    pg: &sqlx::PgPool,
    pool: &str,
    now: DateTime<Utc>,
    hours: i64,
) -> anyhow::Result<Option<Out>> {
    let hours = hours.clamp(1, MAX_HOURS);
    let Some(m) = store::coin_market(pg, pool).await? else {
        return Ok(None);
    };
    let since = now - Duration::hours(hours);
    let sym = m.symbol.clone().unwrap_or_else(|| "this coin".into());
    let label = format!("{}'s price, last {hours} h", super::clean(&sym, 20));
    let supply = supply(&m);
    let mut p = priced(
        pg,
        &m,
        pool,
        since,
        now,
        interval(hours, 300),
        interval(hours, 900),
    )
    .await?;
    let what = if supply.is_some() {
        "market value"
    } else {
        "price per token"
    };
    if let Some(s) = supply {
        scale(&mut p.candles, |_| Some(s));
    }
    let unit = if p.usd { "usd" } else { "sol" };
    let mut body = json!({"pool": pool, "symbol": m.symbol, "mint": m.mint, "covers_hours": hours});
    let mut series = None;
    let mut outcome = super::tools::FOUND;
    if p.candles.len() >= 2 {
        let mut s = summarize(&p.candles, unit, p.interval, hours > 24);
        if p.points {
            s.series["points"] = json!(true);
            if let Some(o) = s.body.as_object_mut() {
                o.remove("biggest_fall_within_an_hour_pct");
                o.remove("biggest_fall_from_at");
                o.remove("biggest_fall_note");
            }
        } else if interval_secs(p.interval).is_some_and(|i| i >= 3600) {
            // A long window's candles are an hour or more: the fall within
            // an hour comes from the shortest ones the brain has (the same
            // source, priced the same way; the supply doesn't change a ratio).
            let fine = priced(pg, &m, pool, since, now, (300, "5m"), (900, "15m")).await?;
            if fine.candles.len() >= 2 && !fine.points {
                let size = interval_secs(fine.interval).unwrap_or(3600);
                put_fall(
                    &mut s.body,
                    biggest_fall(&fine.candles, size),
                    fine.interval,
                );
            }
        }
        if let (Some(o), Some(n)) = (body.as_object_mut(), s.body.as_object()) {
            o.extend(n.clone());
        }
        body["what"] = json!(what);
        body["source"] = json!(p.source);
        s.series["sources"] = json!(p.credit);
        // The coin it is: a chart drawn from it carries the brain's markers
        // for that coin (`community::chart`).
        s.series["pool"] = json!(pool);
        series = Some(s.series);
    } else {
        outcome = super::tools::TOO_LITTLE;
        body["note"] =
            json!("The brain has too few prices for this coin in that window to show a trend.");
    }
    // A graduate: its price then, against its latest.
    if let (Some(at), Some(b0), Some(q0), Some(d)) = (
        m.graduated_at,
        m.grad_base_raw,
        m.grad_quote_raw,
        m.decimals,
    ) && b0 > 0.0
    {
        let p0_sol = q0 / b0 * 10f64.powi(d as i32 - 9);
        let mut g =
            json!({"graduated_at": at.timestamp_millis(), "sol_in_pool_then": sig(q0 / 1e9)});
        let sol0 = store::sol_candles(pg, at - Duration::hours(1), at + Duration::minutes(5), 300)
            .await?
            .last()
            .map(|k| k.close);
        if let (Some(u), Some(s)) = (sol0, supply) {
            g["market_value_then_usd"] = sig(p0_sol * u * s);
        }
        let latest = store::reserve_candles(pg, pool, now - Duration::hours(6), now, 21_600)
            .await?
            .last()
            .map(|k| k.close * 10f64.powi(d as i32 - 9));
        if let Some(p) = latest {
            g["price_change_since_pct"] = json!(((p / p0_sol - 1.0) * 1000.0).round() / 10.0);
        }
        body["since_graduation"] = g;
    }
    let mut o = out(body, series, label, Some(pool.to_string()));
    o.outcome = outcome;
    o.coins = vec![pool.to_string()];
    Ok(Some(o))
}

/// The most coins one comparison holds.
pub const COMPARE_MAX: usize = 4;

/// `compare_prices`: up to four coins' prices over the same window, each
/// indexed to 100 at the first candle where every one of them has a price
/// (later gaps carry the last price forward), so the lines start together.
/// The model reads each coin's change, high and low and a short path; a
/// chart drawn from it (`kind: "compare"`) gets every row.
pub async fn compare(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let pg = &cx.svc.store.pg;
    let now = cx.now;
    let hours = match &input["hours"] {
        Value::Null => 24,
        h => h
            .as_i64()
            .filter(|h| (1..=MAX_HOURS).contains(h))
            .ok_or(format!("hours: 1 to {MAX_HOURS}"))?,
    };
    let asked: Vec<String> = input["coins"]
        .as_array()
        .ok_or("coins: a list of 2 to 4 pool or mint addresses")?
        .iter()
        .filter_map(|c| c.as_str().map(|s| s.trim().to_string()))
        .collect();
    let mut seen = std::collections::HashSet::new();
    let asked: Vec<String> = asked
        .into_iter()
        .filter(|a| seen.insert(a.clone()))
        .collect();
    if asked.len() < 2 || asked.len() > COMPARE_MAX {
        return Err(Miss::from(format!(
            "coins: 2 to {COMPARE_MAX} different pool or mint addresses"
        )));
    }
    let since = now - Duration::hours(hours);
    let size = interval(hours, 900);
    let mut missing: Vec<Value> = vec![];
    let mut coins: Vec<(String, Option<String>, Priced)> = vec![];
    let mut pools: Vec<String> = vec![];
    for a in &asked {
        let pool = match tools::resolve_pool(cx, a).await {
            Ok(p) => p,
            Err(m) => {
                missing.push(json!({"coin": super::clean(a, 60), "why": m.words}));
                continue;
            }
        };
        if pools.contains(&pool) {
            continue;
        }
        let m = store::coin_market(pg, &pool)
            .await
            .map_err(tools::internal)?;
        let p = match &m {
            Some(m) => Some(
                priced(pg, m, &pool, since, now, size, size)
                    .await
                    .map_err(tools::internal)?,
            ),
            None => None,
        };
        match p.filter(|p| p.candles.len() >= 2) {
            Some(p) => {
                pools.push(pool.clone());
                coins.push((pool, m.and_then(|m| m.symbol), p));
            }
            None => {
                let symbol = m.as_ref().and_then(|m| m.symbol.clone());
                let words = super::acquire::ask_for(cx, a, Some(&pool), symbol.as_deref()).await;
                missing.push(json!({"coin": super::clean(a, 60), "symbol": symbol,
                                    "why": format!("The brain has too few prices for it in that window. {words}")}));
                pools.push(pool);
            }
        }
    }
    let label = format!("Prices compared, last {hours} h");
    let mut body = json!({"covers_hours": hours, "what": "each coin's market value, indexed to 100 at the first time all of them have a price"});
    if !missing.is_empty() {
        body["missing"] = json!(missing);
    }
    if coins.len() < 2 {
        body["note"] = json!(
            "Fewer than two of these coins have prices in that window, so there's nothing to compare."
        );
        let mut o = out(body, None, label, None);
        o.outcome = super::tools::TOO_LITTLE;
        o.coins = pools;
        return Ok(o);
    }
    // Every bucket any coin has, in time order; each coin's last close at or
    // before it.
    let mut times: Vec<DateTime<Utc>> = coins
        .iter()
        .flat_map(|(_, _, p)| p.candles.iter().map(|k| k.t))
        .collect();
    times.sort();
    times.dedup();
    // Only a real price counts (a zero would divide the index by nothing).
    let at = |p: &Priced, t: DateTime<Utc>| {
        p.candles
            .iter()
            .rev()
            .filter(|k| k.close.is_finite() && k.close > 0.0)
            .find(|k| k.t <= t)
            .map(|k| k.close)
    };
    let start = times
        .iter()
        .copied()
        .find(|t| coins.iter().all(|(_, _, p)| at(p, *t).is_some()));
    let Some(start) = start else {
        body["note"] = json!(
            "These coins' prices don't overlap in that window, so there's nothing to compare."
        );
        let mut o = out(body, None, label, None);
        o.outcome = super::tools::TOO_LITTLE;
        o.coins = pools;
        return Ok(o);
    };
    let base: Vec<f64> = coins
        .iter()
        .map(|(_, _, p)| at(p, start).unwrap_or(1.0))
        .collect();
    let mut rows: Vec<Value> = vec![];
    for t in times.iter().copied().filter(|t| *t >= start) {
        let mut r = serde_json::Map::new();
        r.insert("t".into(), json!(t.timestamp_millis()));
        for (i, (_, _, p)) in coins.iter().enumerate() {
            let v = at(p, t).unwrap_or(base[i]) / base[i] * 100.0;
            r.insert(format!("c{}", i + 1), json!((v * 100.0).round() / 100.0));
        }
        rows.push(Value::Object(r));
    }
    let long = hours > 24;
    let keys: Vec<Value> = coins
        .iter()
        .enumerate()
        .map(|(i, (pool, sym, _))| {
            let l = sym
                .as_deref()
                .map(|s| format!("${}", super::clean(s, 16).trim_start_matches('$')))
                .unwrap_or_else(|| super::clean(pool, 8));
            json!({"key": format!("c{}", i + 1), "label": l})
        })
        .collect();
    let mut each: Vec<Value> = vec![];
    for (i, (pool, sym, p)) in coins.iter().enumerate() {
        let k = format!("c{}", i + 1);
        let vals: Vec<(DateTime<Utc>, f64)> = rows
            .iter()
            .filter_map(|r| {
                Some((
                    Utc.timestamp_millis_opt(r["t"].as_i64()?).single()?,
                    r[&k].as_f64()?,
                ))
            })
            .collect();
        let end = vals.last().map(|v| v.1).unwrap_or(100.0);
        let hi = vals.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1));
        let lo = vals.iter().copied().min_by(|a, b| a.1.total_cmp(&b.1));
        each.push(json!({
            "key": k, "label": keys[i]["label"], "pool": pool, "symbol": sym,
            "source": p.source, "in": if p.usd { "usd" } else { "sol" },
            "start": 100, "end": sig(end), "change_pct": ((end - 100.0) * 10.0).round() / 10.0,
            "high": hi.map(|h| sig(h.1)), "high_at": hi.map(|h| h.0.timestamp_millis()),
            "low": lo.map(|l| sig(l.1)), "low_at": lo.map(|l| l.0.timestamp_millis()),
        }));
    }
    // The figures above read every row; the chart keeps at most
    // MAX_CANDLES of them, always the start (where every line is 100) and
    // the end.
    let rows = thin(rows, MAX_CANDLES as usize);
    let step = rows.len().div_ceil(PATH).max(1);
    let mut path: Vec<Value> = rows.iter().step_by(step).cloned().collect();
    if !(rows.len() - 1).is_multiple_of(step)
        && let Some(l) = rows.last()
    {
        path.push(l.clone());
    }
    let path: Vec<Value> = path
        .into_iter()
        .map(|mut r| {
            if let Some(t) = r["t"]
                .as_i64()
                .and_then(|t| Utc.timestamp_millis_opt(t).single())
            {
                r["time"] = json!(when(t, long));
            }
            if let Some(o) = r.as_object_mut() {
                o.remove("t");
            }
            r
        })
        .collect();
    let mut credit: Vec<&str> = vec![];
    for (_, _, p) in &coins {
        for c in &p.credit {
            if !credit.contains(c) {
                credit.push(c);
            }
        }
    }
    body["interval"] = json!(size.1);
    body["start_at"] = json!(start.timestamp_millis());
    body["coins"] = json!(each);
    body["path"] = json!(path);
    let series = json!({"kind": "compare", "interval": size.1, "rows": rows, "keys": keys, "sources": credit});
    let mut o = out(body, Some(series), label, None);
    o.coins = pools;
    Ok(o)
}

/// At most `max` of `rows`, evenly spread, always the first and the last.
pub fn thin(rows: Vec<Value>, max: usize) -> Vec<Value> {
    let n = rows.len();
    if n <= max || max < 2 {
        return rows;
    }
    let keep: std::collections::BTreeSet<usize> =
        (0..max).map(|i| i * (n - 1) / (max - 1)).collect();
    rows.into_iter()
        .enumerate()
        .filter(|(i, _)| keep.contains(i))
        .map(|(_, r)| r)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(min: i64, o: f64, h: f64, l: f64, c: f64) -> Candle {
        Candle {
            t: Utc.with_ymd_and_hms(2026, 12, 19, 5, 0, 0).unwrap() + Duration::minutes(min),
            open: o,
            high: h,
            low: l,
            close: c,
            volume: None,
        }
    }

    #[test]
    fn the_interval_keeps_a_chart_within_its_candles() {
        assert_eq!(interval(5, 300), (300, "5m"));
        assert_eq!(interval(24, 300), (900, "15m"));
        assert_eq!(interval(48, 300), (3600, "1h"));
        assert_eq!(interval(168, 300), (14_400, "4h"));
        // Reserves are read every ten minutes or so: never 5-minute candles.
        assert_eq!(interval(5, 900), (900, "15m"));
        assert_eq!(interval(0, 300), (300, "5m"));
        assert_eq!(interval(10_000, 300), (14_400, "4h"));
        // Exactly 120 buckets would touch 121 (partial ends): the next size up.
        assert_eq!(interval(10, 300), (900, "15m"));
        assert_eq!(interval(30, 300), (3600, "1h"));
        assert_eq!(interval(120, 300), (14_400, "4h"));
    }

    #[test]
    fn tiny_prices_keep_their_digits() {
        assert_eq!(sig(59.8734), json!(59.87));
        assert_eq!(sig(123_456.0), json!(123_500.0));
        assert_eq!(sig(0.000012345), json!("0.00001235"));
        assert_eq!(sig(0.5), json!(0.5));
        assert_eq!(sig(0.0), json!(0));
        assert_eq!(sig(f64::NAN), Value::Null);
    }

    #[test]
    fn a_summary_says_the_trend_and_the_worst_hour() {
        let c = vec![
            k(0, 100.0, 104.0, 99.0, 103.0),
            k(15, 103.0, 110.0, 102.0, 108.0),
            k(30, 108.0, 109.0, 60.0, 62.0),
            k(45, 62.0, 70.0, 55.0, 66.0),
            k(120, 66.0, 90.0, 65.0, 88.0),
        ];
        let s = summarize(&c, "usd", "15m", false);
        assert_eq!(s.body["start"], json!(100.0));
        assert_eq!(s.body["end"], json!(88.0));
        assert_eq!(s.body["high"], json!(110.0));
        assert_eq!(s.body["low"], json!(55.0));
        assert_eq!(s.body["change_pct"], json!(-12.0));
        // From 110 (05:15) to 55 within the hour.
        assert_eq!(s.body["biggest_fall_within_an_hour_pct"], json!(-50.0));
        assert_eq!(
            s.body["path"][0],
            json!({"time": "05:00 UTC", "close": 103.0})
        );
        assert_eq!(s.body["path"].as_array().unwrap().len(), 5);
        assert!(s.body["volume_usd"].is_null());
        assert_eq!(s.series["rows"].as_array().unwrap().len(), 5);
        assert_eq!(s.series["rows"][2]["low"], json!(60.0));
        assert_eq!(s.series["volume"], json!(false));
    }

    #[test]
    fn the_fall_within_an_hour_is_a_peak_then_a_later_trough() {
        // A price that only rose: no fall (a candle's own low came before
        // its high, so the two never pair).
        let up: Vec<Candle> = (0..8)
            .map(|i| {
                let o = 100.0 + i as f64 * 1.25;
                k(i * 15, o, o + 1.25, o, o + 1.25)
            })
            .collect();
        assert_eq!(biggest_fall(&up, 900), Fall::None);
        let s = summarize(&up, "usd", "15m", false);
        assert!(
            s.body["biggest_fall_within_an_hour_pct"].is_null(),
            "{}",
            s.body
        );
        // One candle from 100 up to 110 and back to 105: only its high
        // before its close counts (-4.5%), never its whole range.
        let one = [k(0, 100.0, 110.0, 100.0, 105.0)];
        assert!(matches!(biggest_fall(&one, 300), Fall::Fell(f, _) if (f + 4.545).abs() < 0.01));
        // Across candles inside one hour: from 110 to a later 55.
        let c = vec![
            k(0, 100.0, 110.0, 100.0, 108.0),
            k(15, 108.0, 108.0, 70.0, 72.0),
            k(30, 72.0, 72.0, 55.0, 60.0),
        ];
        assert!(matches!(biggest_fall(&c, 900), Fall::Fell(f, _) if (f + 50.0).abs() < 1e-9));
        // A trough more than an hour after the peak doesn't count.
        let late = vec![
            k(0, 100.0, 100.0, 100.0, 100.0),
            k(75, 100.0, 100.0, 50.0, 100.0),
        ];
        assert_eq!(
            biggest_fall(&late, 900),
            Fall::Fell(-50.0, late[1].t),
            "only the late candle's own open-to-low"
        );
        let late = vec![
            k(0, 100.0, 120.0, 100.0, 120.0),
            k(75, 120.0, 120.0, 120.0, 120.0),
            k(90, 60.0, 60.0, 60.0, 60.0),
        ];
        assert_eq!(biggest_fall(&late, 900), Fall::Fell(-50.0, late[1].t));
        // Candles of an hour or more can't show it: no figure, and why.
        let four: Vec<Candle> = (0..6)
            .map(|i| k(i * 240, 100.0, 120.0, 80.0, 100.0))
            .collect();
        assert_eq!(biggest_fall(&four, 14_400), Fall::Unavailable);
        let s = summarize(&four, "usd", "4h", true);
        assert!(s.body["biggest_fall_within_an_hour_pct"].is_null());
        assert!(
            s.body["biggest_fall_note"]
                .as_str()
                .unwrap()
                .contains("4h candles"),
            "{}",
            s.body
        );
        assert_eq!(biggest_fall(&four, 3600), Fall::Unavailable);
    }

    #[test]
    fn thinning_keeps_the_start_and_the_end() {
        let rows: Vec<Value> = (0..130).map(|i| json!({"t": i})).collect();
        let t = thin(rows.clone(), 120);
        assert_eq!(t.len(), 120);
        assert_eq!(t[0]["t"], 0);
        assert_eq!(t.last().unwrap()["t"], 129);
        assert_eq!(thin(rows[..50].to_vec(), 120).len(), 50);
    }

    #[test]
    fn a_series_never_has_more_candles_than_a_chart_draws() {
        let c: Vec<Candle> = (0..125)
            .map(|i| k(i * 5, 1.0, 1.0, 1.0, 1.0 + i as f64))
            .collect();
        let s = summarize(&c, "usd", "5m", false);
        let rows = s.series["rows"].as_array().unwrap();
        assert_eq!(rows.len(), MAX_CANDLES as usize);
        // The latest are kept.
        assert_eq!(rows.last().unwrap()["close"], json!(125.0));
        assert_eq!(s.body["end"], json!(125.0));
    }

    #[test]
    fn a_wild_candle_is_named_for_the_model() {
        let mut c: Vec<Candle> = (0..20)
            .map(|i| k(i * 5, 100_000.0, 102_000.0, 99_000.0, 101_000.0))
            .collect();
        c[12] = k(60, 101_000.0, 695_000_000.0, 100_000.0, 7_500_000.0);
        c[13] = k(65, 7_500_000.0, 7_500_000.0, 0.0, 140_000.0);
        assert_eq!(unusual(&c), vec![12, 13]);
        let s = summarize(&c, "usd", "5m", false);
        let u = s.body["unusual_candles"].as_array().unwrap();
        assert_eq!(u.len(), 2);
        assert_eq!(u[0]["high"], json!(695_000_000.0));
        assert!(
            s.body["unusual_note"]
                .as_str()
                .unwrap()
                .contains("data error")
        );
        // Ordinary moves name none.
        let s = summarize(&c[..12], "usd", "5m", false);
        assert!(s.body.get("unusual_candles").is_none());
    }

    #[test]
    fn a_long_path_is_thinned_and_ends_on_the_last_close() {
        let c: Vec<Candle> = (0..60)
            .map(|i| k(i * 5, 1.0, 1.0, 1.0, 1.0 + i as f64))
            .collect();
        let s = summarize(&c, "usd", "5m", false);
        let p = s.body["path"].as_array().unwrap();
        assert!(p.len() <= PATH + 1, "{}", p.len());
        assert_eq!(p.last().unwrap()["close"], json!(60.0));
        assert_eq!(s.series["rows"].as_array().unwrap().len(), 60);
    }
}
