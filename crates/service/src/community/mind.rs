//! The Brain Cam's feed, `GET /api/community/mind` (`mb-mind/1`, public):
//! what the brain is doing, for anyone to watch or stream. The coins on its
//! shells (hot, warm, cold), the last things it did as plain sentences
//! (coins found, checks passed or failed, tier moves, the study's liquidity
//! reads, holder histories filled in, research started or finished), the
//! research under way with its write-up so far and its memos, today's counts
//! and why coins were ruled out, the last 24 hours hour by hour, the
//! CoinGecko credits left today and when they top up, the holders' vote, and
//! System 1: the busy coins it watches, its market events by kind and minute,
//! and whether the coin is live on pump.fun (`stream`: `{live, url}`, or null
//! when unknown or off; see `pumplive`).
//!
//! For the broadcast view (it all comes from what is stored; no new Solana
//! or CoinGecko reads): each look carries its coin's pool `path` (the SOL at
//! graduation, then at each look so far) and each graduation its starting
//! `sol`; `chain.waiting` lists the graduates still waiting for their first
//! look (when it is due); `race` ranks today's graduates by the share of
//! their starting SOL their pools kept; `system1.beats` is its heartbeat,
//! the market events it received between samples over the last minute
//! (market data, never its decisions, which stay [`DELAY_MIN`] minutes late).
//!
//! Two more answers open from it: one coin's card
//! (`GET /api/community/mind/coins/{pool}`, `mb-mind-coin/1`: why it sits on
//! its shell, its last check rule by rule, its market numbers, the research
//! about it, System 1's paper decisions on it) and today's lists
//! (`GET /api/community/mind/today`, `mb-mind-today/1`: the coins found and
//! the checks run since 00:00 UTC).
//!
//! System 1 is paper only here, and its decisions (the journal's intents,
//! refusals and closed positions) are shown [`DELAY_MIN`] minutes late, in
//! words that never read as an order: "would have stepped in", "stood
//! aside", "stepped out". MATRIOSHKA's own pools never appear. The feed is
//! cached for [`CACHE`] and today's lists for [`TODAY_CACHE`], so viewers
//! cost the database one query set per window however many watch.
//!
//! Its activity level (`events_5m`, `decisions_5m`, the kinds and the
//! minute-by-minute line) comes from the engine's counters in status,
//! sampled every [`SAMPLE_EVERY`] by [`spawn_sampler`] (and whenever the
//! feed is built), so it is right for the first viewer too.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Duration as Span, Utc};
use mb_contracts::exec::PolicyState;
use mb_store::community::{self as store, MindRow, MindWindow};
use serde_json::{Value, json};

use super::Community;
use crate::{Result, Service};

pub const FORMAT: &str = "mb-mind/1";
pub const COIN_FORMAT: &str = "mb-mind-coin/1";
pub const TODAY_FORMAT: &str = "mb-mind-today/1";
/// System 1's decisions are shown this many minutes late.
pub const DELAY_MIN: i64 = 30;
/// How far back the events go: the last [`MAX_EVENTS`] things the brain did
/// in this many hours (it can be quiet for hours when its market data runs
/// out; each event carries its time, and the page says how long ago).
pub const LOOKBACK_H: i64 = 24;
/// How long one answer is served.
pub const CACHE: Duration = Duration::from_secs(5);
/// How long today's lists are served.
pub const TODAY_CACHE: Duration = Duration::from_secs(30);
pub const MAX_EVENTS: i64 = 60;
/// How often the background sampler reads the engine's counters.
pub const SAMPLE_EVERY: Duration = Duration::from_secs(10);
/// How long samples are kept: the activity line's minutes.
pub const LINE_MIN: usize = 30;
/// Today's lists: at most this many coins found and checks.
pub const TODAY_LIMIT: i64 = 300;
/// The reasons for ruling coins out: at most this many.
pub const REASONS: usize = 6;
const WARM: i64 = 160;
const COLD: i64 = 240;

/// The feed's memory: the cached answers and the engine's counters over the
/// last [`LINE_MIN`] minutes.
#[derive(Default)]
pub struct State {
    cache: Mutex<Option<(Instant, Value)>>,
    /// One build of the feed at a time: requests meanwhile take its answer.
    building: tokio::sync::Mutex<()>,
    today: Mutex<Option<(Instant, Value)>>,
    samples: Mutex<VecDeque<Sample>>,
}

/// The engine's counters at one moment: events, decisions, events by kind.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Counters {
    pub events: u64,
    pub decisions: u64,
    pub kinds: Vec<(String, u64)>,
}

#[derive(Clone, Debug)]
struct Sample {
    at: Instant,
    c: Counters,
    /// Decisions so far, summed across the engine's resets of its count.
    decided: u64,
}

/// System 1's activity from the samples: events and decisions over the last
/// five minutes, the events by kind (most first), and events per minute over
/// the last [`LINE_MIN`] minutes, oldest first (`None` before sampling began).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Activity {
    pub events_5m: u64,
    pub decisions_5m: u64,
    pub kinds: Vec<(String, u64)>,
    pub line: Vec<Option<u64>>,
    /// System 1's heartbeat: the market events between each two samples in
    /// the last [`BEATS_S`] seconds, oldest first.
    pub beats: Vec<Beat>,
}

/// The market events System 1 received between two samples: how long
/// before now the slice ended and began, how many, and the kind most of
/// them were.
#[derive(Clone, Debug, PartialEq)]
pub struct Beat {
    pub ago: Duration,
    pub span: Duration,
    pub n: u64,
    pub kind: Option<String>,
}

/// How far back the heartbeat goes.
pub const BEATS_S: u64 = 60;
/// The countdowns: graduates seen in the last this many minutes and not
/// looked at yet (the first look comes 15 minutes in).
pub const WAITING_MIN: i64 = 20;
pub const WAITING_MAX: i64 = 12;
/// The leaderboard: at most this many coins, of those that started with at
/// least [`RACE_MIN_SOL`] SOL in their pool (a full graduation has about 85;
/// a pool that starts nearly empty would top any share of it by chance).
pub const RACE_TOP: usize = 5;
pub const RACE_MIN_SOL: f64 = 10.0;

/// The feed, from the cache when it is fresh.
pub async fn mind(svc: &Service, c: &Community) -> Result<Value> {
    let fresh = || {
        c.mind
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|(at, _)| at.elapsed() < CACHE)
            .map(|(_, v)| v.clone())
    };
    if let Some(v) = fresh() {
        return Ok(v);
    }
    let _turn = c.mind.building.lock().await;
    if let Some(v) = fresh() {
        return Ok(v);
    }
    let v = build(svc, c, c.now()).await?;
    *c.mind.cache.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), v.clone()));
    Ok(v)
}

/// The engine's counters from status, if it has sent any.
pub fn counters(svc: &Service) -> Option<Counters> {
    let st = svc.status.read().unwrap_or_else(|e| e.into_inner());
    st.engine.stats.as_ref().map(|s| Counters {
        events: s.events,
        decisions: s.decide_ns.count,
        kinds: s.events_by_kind.clone(),
    })
}

/// Reads the engine's counters every [`SAMPLE_EVERY`] (the brain's hook).
pub fn spawn_sampler(svc: &Service, c: &Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(SAMPLE_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Some(x) = counters(&svc) {
                c.mind.push(Instant::now(), &x);
            }
        }
    });
}

/// The next 00:00 UTC after `now`: when the day's CoinGecko budget tops up.
pub fn next_utc_midnight(now: DateTime<Utc>) -> DateTime<Utc> {
    (now.date_naive() + Span::days(1))
        .and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc())
        .unwrap_or(now)
}

/// The feed as of `now`, uncached.
pub async fn build(svc: &Service, c: &Community, now: DateTime<Utc>) -> Result<Value> {
    let pg = &svc.store.pg;
    let ours = super::kept_out_pools_for(pg, Some(&c.cfg.mint)).await?;

    let coins: Vec<Value> = store::mind_coins(pg, WARM, COLD)
        .await?
        .into_iter()
        .filter(|x| !ours.contains(&x.pool))
        .map(|x| json!({"pool": x.pool, "symbol": symbol_of(x.name.as_deref()), "tier": x.tier, "reason": x.reason}))
        .collect();
    let hot = coins.iter().filter(|x| x["tier"] == "hot").count();

    let back = Span::hours(LOOKBACK_H);
    let late = now - Span::minutes(DELAY_MIN);
    let window = MindWindow {
        since: now - back,
        until: now,
        s1_since: late - back,
        s1_until: late,
        liquidity_since: now - Span::hours(1),
        limit: MAX_EVENTS,
    };
    let rows = store::mind_events(pg, window).await?;
    let events: Vec<Value> = rows.iter().filter_map(|r| event(r, &ours)).collect();
    let events =
        super::fast::verdict::with_verdicts(pg, events, now - back, now, &ours, MAX_EVENTS).await;

    let day = now
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc())
        .unwrap_or(now);
    let kept: Vec<String> = ours.iter().cloned().collect();
    let (found, checked, passed) = store::mind_today(pg, day, &kept).await?;
    let graduated = store::graduations_since(pg, day, &kept).await?;
    let chain_spent = store::chain_spent(pg, now.date_naive()).await?;
    let reasons = reasons(&store::mind_failed_rules(pg, day, &kept, 2000).await?);
    let hours: Vec<Value> = store::mind_hours(pg, now - Span::hours(23), now, late, &kept)
        .await?
        .into_iter()
        .map(|h| {
            json!({"at": h.at.timestamp_millis(), "graduated": h.graduated, "found": h.found, "checked": h.checked,
                   "passed": h.passed, "research": h.research, "system1": h.system1})
        })
        .collect();

    let gov = svc.cg.gov.stats();
    let (connected, active) = {
        let st = svc.status.read().unwrap_or_else(|e| e.into_inner());
        let e = &st.engine;
        (
            e.connected,
            e.policies.iter().any(|p| p.state == PolicyState::Active),
        )
    };
    if let Some(x) = counters(svc) {
        c.mind.push(Instant::now(), &x);
    }
    let act = c.mind.activity(Instant::now());
    let (on, why) = system1_state(connected, active, hot);
    let watching: Vec<Value> = store::mind_hot(pg)
        .await?
        .into_iter()
        .filter(|x| !ours.contains(&x.pool))
        .map(|x| json!({"pool": x.pool, "symbol": symbol_of(x.name.as_deref()), "tx_h1": x.tx_h1, "reserve_usd": x.reserve_usd}))
        .collect();
    let last_call = events.iter().find(|e| e["kind"] == "replay").cloned();
    let kinds: Vec<Value> = act
        .kinds
        .iter()
        .map(|(k, n)| json!({"kind": k, "words": kind_words(k), "n": n}))
        .collect();
    let waiting: Vec<Value> = store::graduates_waiting(
        pg,
        now - Span::minutes(WAITING_MIN),
        &kept,
        WAITING_MAX,
    )
    .await?
    .into_iter()
    .map(|g| {
        let sym = symbol_of(g.name.as_deref()).or_else(|| g.symbol.as_deref().and_then(plain));
        json!({"pool": g.pool, "symbol": sym, "graduated_at": g.graduated_at.timestamp_millis(),
                       "look_at": (g.graduated_at + Span::minutes(15)).timestamp_millis()})
    })
    .collect();
    let race = race(&store::latest_looks(pg, day, &kept).await?);

    let mut v = json!({
        "format": FORMAT,
        "at": now.timestamp_millis(),
        "coins": coins,
        "events": events,
        "research": research(svc, &ours).await?,
        "fuel": {"spent": gov.spent_today, "budget": gov.daily_budget, "denied": gov.denied_today,
                 "resets_at": next_utc_midnight(now).timestamp_millis()},
        "today": {"graduated": graduated, "found": found, "checked": checked, "passed": passed,
                  "failed": checked - passed, "reasons": reasons},
        "chain": {"on": super::live::running(), "spent": chain_spent, "budget": super::live::LiveConfig::from_env().daily_credits,
                  "resets_at": next_utc_midnight(now).timestamp_millis(), "waiting": waiting,
                  "speed": super::fast::speed::mind(svc, c, now, &ours).await},
        "race": race,
        "hours": hours,
        "system1": {"on": on, "why": why, "delay_min": DELAY_MIN, "events_5m": act.events_5m,
                    "decisions_5m": act.decisions_5m, "kinds": kinds, "line": act.line,
                    "beats": beats_json(&act.beats, now),
                    "watching": watching, "last": last_call},
        "vote": vote(svc, c).await?,
        "stream": c.pump_live.as_ref().map_or(Value::Null, |p| p.feed()),
    });
    super::narratives_ui::attach::mind(svc, &mut v).await;
    super::wallets::mind(svc, c, &mut v).await;
    Ok(v)
}

/// Whether System 1 is at work, and if not why, in plain words.
pub fn system1_state(connected: bool, active: bool, hot: usize) -> (bool, Option<&'static str>) {
    if !connected {
        (false, Some("it isn't connected right now"))
    } else if !active {
        (false, Some("no paper policy is loaded"))
    } else if hot == 0 {
        (false, Some("no coin is busy enough to watch right now"))
    } else {
        (true, None)
    }
}

impl State {
    /// Keeps the counters at `now` (at most one sample every 5 s; a counter
    /// that went down, the engine restarting, starts the samples again).
    pub fn push(&self, now: Instant, x: &Counters) {
        let mut q = self.samples.lock().unwrap_or_else(|e| e.into_inner());
        // Its events count only goes down when the engine restarts. Its
        // decisions are counted per stats window (the decision timings'
        // histogram, reset every minute): a lower count is the count since
        // that reset, added to the total rather than a restart.
        if q.back().is_some_and(|s| s.c.events > x.events) {
            q.clear();
        }
        if q.back()
            .is_none_or(|s| now.duration_since(s.at) >= Duration::from_secs(5))
        {
            let decided = q.back().map_or(0, |s| {
                s.decided
                    + if x.decisions >= s.c.decisions {
                        x.decisions - s.c.decisions
                    } else {
                        x.decisions
                    }
            });
            q.push_back(Sample {
                at: now,
                c: x.clone(),
                decided,
            });
        }
        let keep = Duration::from_secs(60 * (LINE_MIN as u64 + 1));
        while q.len() > 2 && q.front().is_some_and(|s| now.duration_since(s.at) > keep) {
            q.pop_front();
        }
    }

    /// The activity over the samples as of `now` (scaled up to five minutes
    /// while fewer are sampled; 0 until 30 s are).
    pub fn activity(&self, now: Instant) -> Activity {
        let q = self.samples.lock().unwrap_or_else(|e| e.into_inner());
        let Some(last) = q.back() else {
            return Activity {
                line: vec![None; LINE_MIN],
                ..Activity::default()
            };
        };
        let five = Duration::from_secs(300);
        let first = q
            .iter()
            .find(|s| now.duration_since(s.at) <= five)
            .unwrap_or(last);
        let span = last.at.duration_since(first.at).as_secs_f64();
        let (mut events_5m, mut decisions_5m, mut kinds) = (0, 0, Vec::new());
        if span >= 30.0 {
            let k = 300.0 / span;
            let scale = |a: u64, b: u64| ((a.saturating_sub(b)) as f64 * k).round() as u64;
            events_5m = scale(last.c.events, first.c.events);
            decisions_5m = scale(last.decided, first.decided);
            let before: BTreeMap<&str, u64> = first
                .c
                .kinds
                .iter()
                .map(|(n, v)| (n.as_str(), *v))
                .collect();
            kinds = last
                .c
                .kinds
                .iter()
                .map(|(n, v)| {
                    (
                        n.clone(),
                        scale(*v, before.get(n.as_str()).copied().unwrap_or(0)),
                    )
                })
                .filter(|(_, v)| *v > 0)
                .collect();
            kinds.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        }
        // Events per minute: the counter at each minute's end less at its
        // start, each read from the last sample at or before that moment.
        let at_or_before = |t: Instant| q.iter().rev().find(|s| s.at <= t).map(|s| s.c.events);
        let minute = Duration::from_secs(60);
        let line = (0..LINE_MIN)
            .map(|i| {
                let lo = now.checked_sub(minute * (LINE_MIN - i) as u32)?;
                let hi = now.checked_sub(minute * (LINE_MIN - i - 1) as u32)?;
                let (a, b) = (at_or_before(lo)?, at_or_before(hi)?);
                Some(b.saturating_sub(a))
            })
            .collect();
        // The heartbeat: each two consecutive samples in the last BEATS_S.
        let reach = Duration::from_secs(BEATS_S);
        let recent: Vec<&Sample> = q
            .iter()
            .filter(|s| now.duration_since(s.at) <= reach + SAMPLE_EVERY)
            .collect();
        let beats = recent
            .windows(2)
            .filter_map(|w| {
                let (a, b) = (w[0], w[1]);
                let n = b.c.events.saturating_sub(a.c.events);
                let ago = now.duration_since(b.at);
                if n == 0 || ago > reach {
                    return None;
                }
                let before: BTreeMap<&str, u64> =
                    a.c.kinds.iter().map(|(k, v)| (k.as_str(), *v)).collect();
                let kind =
                    b.c.kinds
                        .iter()
                        .map(|(k, v)| {
                            (
                                k,
                                v.saturating_sub(before.get(k.as_str()).copied().unwrap_or(0)),
                            )
                        })
                        .filter(|(_, d)| *d > 0)
                        .max_by(|x, y| x.1.cmp(&y.1).then(y.0.cmp(x.0)))
                        .map(|(k, _)| k.clone());
                Some(Beat {
                    ago,
                    span: b.at.duration_since(a.at),
                    n,
                    kind,
                })
            })
            .collect();
        Activity {
            events_5m,
            decisions_5m,
            kinds,
            line,
            beats,
        }
    }
}

/// The heartbeat as the feed gives it: each slice's end as a time (unix
/// ms), its length, how many market events, their main kind in words.
pub fn beats_json(beats: &[Beat], now: DateTime<Utc>) -> Vec<Value> {
    let ms = now.timestamp_millis();
    beats
        .iter()
        .map(|b| {
            json!({"at": ms - b.ago.as_millis() as i64, "span_ms": b.span.as_millis() as i64, "n": b.n,
                   "kind": b.kind.as_deref().map(kind_words)})
        })
        .collect()
}

/// The leaderboard: of today's graduates with a look that started with at
/// least [`RACE_MIN_SOL`], the [`RACE_TOP`] whose pools kept the largest
/// share of their starting SOL at their latest look (ties: the later look).
pub fn race(looks: &[store::LatestLook]) -> Vec<Value> {
    let mut rows: Vec<(&store::LatestLook, f64, f64, f64)> = looks
        .iter()
        .filter_map(|l| {
            let (a, b) = (l.sol_start?, l.sol?);
            (a >= RACE_MIN_SOL && b.is_finite() && b >= 0.0).then_some((l, a, b, b / a))
        })
        .collect();
    rows.sort_by(|x, y| {
        y.3.total_cmp(&x.3)
            .then(y.0.at.cmp(&x.0.at))
            .then(x.0.pool.cmp(&y.0.pool))
    });
    rows.into_iter()
        .take(RACE_TOP)
        .map(|(l, a, b, kept)| {
            let sym = symbol_of(l.name.as_deref())
                .or_else(|| l.symbol.as_deref().and_then(plain));
            json!({"pool": l.pool, "symbol": sym, "sol_start": round2(a), "sol": round2(b),
                   "kept": (kept * 1000.0).round() / 1000.0, "stage": l.stage, "at": l.at.timestamp_millis()})
        })
        .collect()
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// A look's path: the SOL its pool started with, then at each look so far.
pub fn look_path(d: &Value) -> Vec<Value> {
    let mut path = vec![];
    if let Some(a) = d["facts"]["sol_start"].as_f64() {
        path.push(json!({"stage": "start", "sol": round2(a)}));
    }
    for p in d["path"].as_array().into_iter().flatten() {
        if let (Some(stage), Some(sol)) = (p["stage"].as_str(), p["sol"].as_f64()) {
            path.push(json!({"stage": stage, "sol": round2(sol)}));
        }
    }
    path
}

/// One of the engine's event kinds in words.
pub fn kind_words(kind: &str) -> String {
    match kind {
        "trade" => "trades".into(),
        "bar" => "price bars".into(),
        "pool_stats" => "pool statistics".into(),
        "pool_reserves" => "liquidity changes".into(),
        "token_info" => "token details".into(),
        "holders" => "holder counts".into(),
        "price_ref" => "reference prices".into(),
        "network" => "Solana network readings".into(),
        "gap" => "gaps in its data".into(),
        "instrument" => "coin updates".into(),
        "regime" => "market-mood readings".into(),
        "quote" => "price quotes".into(),
        other => other.replace('_', " "),
    }
}

// ---- words ----

/// A symbol as the Brain Cam, its stream and its words show it (threat
/// model TM-6, TM-43): plain ASCII letters and digits (single spaces
/// between words allowed, as in "TikTok US"), at most 12, passed by the
/// name filter (`names::ticker`); any other symbol isn't shown at all (the
/// pool's address stands in), so no look-alike, emoji, right-to-left trick,
/// web address or slur reaches the screen.
pub fn plain(symbol: &str) -> Option<String> {
    // Invisible characters (zero-width, direction marks) out, spacing
    // collapsed, first.
    let c = super::names::clean_name(symbol, usize::MAX);
    let s = c.trim_start_matches('$');
    let ok = !s.is_empty()
        && s.chars().count() <= 12
        && s.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == ' ')
        && s.trim() == s;
    (ok && super::names::ticker(s) == s).then(|| s.to_string())
}

/// "USQR / SOL" → "USQR", as [`plain`] shows it.
pub fn symbol_of(name: Option<&str>) -> Option<String> {
    plain(name?.split(" / ").next()?.trim())
}

/// "USQR / SOL" with both sides [`plain`], else `None`.
pub fn pool_name(name: Option<&str>) -> Option<String> {
    let (base, quote) = name?.split_once(" / ")?;
    Some(format!("{} / {}", plain(base)?, plain(quote)?))
}

/// "$USQR" ([`plain`]), or the pool's address shortened.
pub fn coin(symbol: Option<&str>, pool: Option<&str>) -> String {
    let symbol = symbol.and_then(plain);
    let symbol = symbol.as_deref();
    match (symbol, pool) {
        (Some(s), _) => format!("${s}"),
        (None, Some(p)) if p.len() > 8 => format!("{}…{}", &p[..4], &p[p.len() - 4..]),
        (None, Some(p)) => p.to_string(),
        _ => "a coin".into(),
    }
}

/// A refusal's check in words (the engine's names, `Refusal::check`).
pub fn check_words(check: &str) -> String {
    match check {
        "kill_switch" => "the kill switch was on".into(),
        "stale" => "its market data was too old".into(),
        "ref_gap" => "the pool's price was too far from CoinGecko's".into(),
        "reserve_drop" => "the pool's liquidity was falling fast".into(),
        "min_liquidity" => "there was too little liquidity".into(),
        "max_positions" => "it already held as many coins as it allows".into(),
        "max_notional" => "it was at its size limit".into(),
        "turnover" => "it had stepped in too often this hour".into(),
        "daily_loss" => "it had reached its daily limit".into(),
        "slippage" => "the price would have moved too much".into(),
        "fee_unknown" => "the pool's fees weren't known yet".into(),
        other => format!("its {} check", other.replace('_', " ")),
    }
}

/// A closed position's exit reason in words.
pub fn exit_words(reason: &str) -> String {
    match reason {
        "take_profit" => "its take-profit level was reached".into(),
        "stop_loss" => "its stop-loss level was reached".into(),
        "max_hold" | "time" | "timeout" => "it had held it for as long as it allows".into(),
        "rule" | "exit_rule" => "its exit rule fired".into(),
        "kill" | "kill_switch" | "flatten" => "the kill switch was turned on".into(),
        other => other.replace('_', " "),
    }
}

/// A check's rule in a few words, for the coin card's list.
pub fn rule_label(rule: &str) -> String {
    match rule {
        "authorities" => "Nobody can mint more or freeze accounts".into(),
        "honeypot" => "Not flagged as a honeypot".into(),
        "holders" => "Its top holders don't own most of it".into(),
        "gt_score" => "GeckoTerminal's trust score".into(),
        "liquidity" => "Enough liquidity in the pool".into(),
        "age" => "Old enough to judge".into(),
        "lp_burned" => "Its liquidity can't be pulled".into(),
        "canonical" => "The token's main pool".into(),
        "lp_locked" => "Liquidity locked or burned".into(),
        "sellable" => "The token can be sold".into(),
        "split_supply" => "Its supply isn't split into look-alike wallets".into(),
        other => {
            let s = other.replace('_', " ");
            let mut c = s.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        }
    }
}

/// Whether every value the rule read was missing (it failed for want of data).
fn read_missing(rule: &Value) -> bool {
    match rule["read"].as_object() {
        Some(m) if !m.is_empty() => m.values().all(Value::is_null),
        _ => false,
    }
}

/// Why a failed rule failed, in plain words: for want of data said as such,
/// else the screen's own reason (without its "(or unknown)").
pub fn failed_words(rule: &Value) -> String {
    let name = rule["rule"].as_str().unwrap_or("");
    if read_missing(rule) {
        return match name {
            "holders" => "its top holders weren't known".into(),
            "liquidity" => "its liquidity wasn't known".into(),
            "age" => "its age wasn't known".into(),
            "authorities" => "who can mint or freeze it wasn't known".into(),
            "lp_burned" => "whether its LP tokens are burned wasn't known".into(),
            "canonical" => "whether it's the token's main pool wasn't known".into(),
            other => format!("its {} data wasn't available", other.replace('_', " ")),
        };
    }
    match rule["reason"].as_str() {
        Some(r) => tidy_numbers(r.trim_end_matches(" (or unknown)").trim()),
        None if name.is_empty() => "it failed a check".into(),
        None => format!("it failed the {} check", name.replace('_', " ")),
    }
}

/// The first failed rule's words, if any rule failed.
pub fn first_failed(rules: &Value) -> Option<String> {
    rules
        .as_array()?
        .iter()
        .find(|x| x["pass"] == false)
        .map(failed_words)
}

/// What a rule read, in words, where that's simple to say.
pub fn read_words(rule: &Value) -> Option<String> {
    let r = &rule["read"];
    let f = |k: &str| r[k].as_f64();
    match rule["rule"].as_str()? {
        "holders" => f("top10_ex_pool_pct").map(|v| format!("the top 10 own {v:.0}%")),
        "liquidity" => f("reserve_usd").map(|v| format!("${} in the pool", thousands(v))),
        "age" => f("pool_age_h").map(hours_words),
        "gt_score" => f("gt_score").map(|v| format!("score {v:.0}")),
        "lp_locked" => f("lp_locked_pct").map(|v| format!("{v:.0}% locked or burned")),
        "split_supply" => f("split_pct").map(|v| format!("{v:.0}% in look-alike wallets")),
        _ => None,
    }
}

/// A check's rules for the coin card: each rule's words, whether it passed,
/// what it read and, failed, why.
pub fn rules_view(rules: &Value) -> Vec<Value> {
    rules
        .as_array()
        .into_iter()
        .flatten()
        .map(|x| {
            let pass = x["pass"] != false;
            json!({
                "rule": x["rule"],
                "label": rule_label(x["rule"].as_str().unwrap_or("")),
                "pass": pass,
                "read": read_words(x),
                "why": if pass { Value::Null } else { json!(failed_words(x)) },
            })
        })
        .collect()
}

/// Why coins were ruled out: each failed rule's words (for want of data
/// apart from the rule's own reason) and how many checks it failed, most
/// first, at most [`REASONS`]. A check failing two rules counts for both.
pub fn reasons(failed: &[Value]) -> Vec<Value> {
    let mut n: BTreeMap<(String, String), i64> = BTreeMap::new();
    for rules in failed {
        let mut seen = HashSet::new();
        for x in rules
            .as_array()
            .into_iter()
            .flatten()
            .filter(|x| x["pass"] == false)
        {
            let key = (
                x["rule"].as_str().unwrap_or("").to_string(),
                failed_words(x),
            );
            if seen.insert(key.clone()) {
                *n.entry(key).or_default() += 1;
            }
        }
    }
    let mut v: Vec<_> = n.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.into_iter()
        .take(REASONS)
        .map(|((rule, words), n)| json!({"rule": rule, "words": words, "n": n}))
        .collect()
}

/// 18374.4168 → "18,374".
pub fn thousands(v: f64) -> String {
    let n = v.round().abs() as u64;
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if v < 0.0 && n > 0 {
        format!("-{out}")
    } else {
        out
    }
}

/// Hours as a coin's age: "40 minutes old", "3 hours old", "4 days old".
pub fn hours_words(h: f64) -> String {
    if h < 1.0 {
        format!("{} minutes old", (h * 60.0).round().max(1.0))
    } else if h < 48.0 {
        let r = h.round();
        format!("{r} {} old", if r == 1.0 { "hour" } else { "hours" })
    } else {
        format!("{} days old", (h / 24.0).round())
    }
}

/// A long decimal made readable: 119944.6918 → "119,945", 1.2580555 →
/// "1.26", 0.000123456 → "0.000123".
pub fn short_number(v: f64) -> String {
    let a = v.abs();
    let s = if a >= 1000.0 {
        return thousands(v);
    } else if a >= 100.0 {
        format!("{a:.0}")
    } else if a >= 1.0 {
        format!("{a:.2}")
    } else if a == 0.0 {
        "0".into()
    } else {
        let d = (-a.log10().floor()) as usize + 2;
        format!("{a:.d$}")
    };
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    };
    if v < 0.0 { format!("-{s}") } else { s }
}

/// Text with its long decimals (four or more places) shortened; anything
/// inside a word, an address or a time (after ':' or '.') is left alone.
pub fn tidy_numbers(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        let free =
            i == 0 || !(b[i - 1].is_ascii_alphanumeric() || matches!(b[i - 1], b'.' | b':' | b'_'));
        if free && b[i].is_ascii_digit() {
            let mut j = i;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j + 1 < b.len() && b[j] == b'.' && b[j + 1].is_ascii_digit() {
                let mut k = j + 1;
                while k < b.len() && b[k].is_ascii_digit() {
                    k += 1;
                }
                let ends = k >= b.len()
                    || !(b[k].is_ascii_alphanumeric()
                        || b[k] == b'_'
                        || (b[k] == b'.' && k + 1 < b.len() && b[k + 1].is_ascii_digit()));
                if k - j > 4
                    && ends
                    && let Ok(v) = s[i..k].parse::<f64>()
                {
                    out.push_str(&short_number(v));
                } else {
                    out.push_str(&s[i..k]);
                }
                i = k;
            } else {
                out.push_str(&s[i..j]);
                i = j;
            }
            continue;
        }
        let ch = s[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// SOL in words: "85", "7.4", "0.3", "0.04" (never "0" for a little).
pub fn sol_words(v: f64) -> String {
    let trim = |s: String| {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        }
    };
    if v >= 100.0 {
        thousands(v)
    } else if v >= 10.0 {
        format!("{v:.0}")
    } else if v >= 1.0 || v == 0.0 {
        trim(format!("{v:.1}"))
    } else if v >= 0.01 {
        trim(format!("{v:.2}"))
    } else {
        "under 0.01".into()
    }
}

/// 1st, 2nd, 3rd, 11th, 112th.
pub fn ordinal(n: i64) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// A look at a graduate in one sentence, from its facts.
pub fn look_words(name: &str, stage: &str, f: &Value) -> String {
    let mut parts = vec![];
    match (f["sol_start"].as_f64(), f["sol"].as_f64()) {
        (Some(a), Some(b)) if a > 0.0 && b >= a * 1.02 => parts.push(format!(
            "its pool grew from {} to {} SOL",
            sol_words(a),
            sol_words(b)
        )),
        (Some(a), Some(b)) if a > 0.0 && b <= a * 0.98 => parts.push(format!(
            "its pool fell from {} to {} SOL",
            sol_words(a),
            sol_words(b)
        )),
        (_, Some(b)) => parts.push(format!("its pool held at {} SOL", sol_words(b))),
        _ => {}
    }
    if let Some(t) = f["trades"].as_i64() {
        // A full answer (1,000 signatures) holds failed attempts too: the
        // successful ones among them are a floor, not the count.
        parts.push(if f["trades_more"] == true {
            format!("at least {} trades", thousands(t as f64))
        } else {
            format!(
                "{} {}",
                thousands(t as f64),
                if t == 1 { "trade" } else { "trades" }
            )
        });
    }
    // A supply split into look-alike wallets hides how concentrated it is:
    // say that instead of the top 10's share (2026-12-19).
    match (f["split_accounts"].as_i64(), f["split_pct"].as_f64()) {
        (Some(n), Some(p)) if p >= super::graduations::SPLIT_FAIL_PCT => {
            parts.push(super::graduations::split_words(n, p))
        }
        _ => {
            if let Some(p) = f["top10_pct"].as_f64() {
                parts.push(format!("the 10 largest wallets hold {p:.0}%"));
            }
        }
    }
    let body = if parts.is_empty() {
        "nothing could be read".to_string()
    } else {
        parts.join(", ")
    };
    match stage {
        "15m" => format!("First look at {name}, 15 minutes after graduating: {body}."),
        "1h" => format!("{name} an hour after graduating: {body}."),
        _ => format!("{name} six hours after graduating: {body}."),
    }
}

/// Money moving in a watched pool, in one sentence (`None`: unknown kind).
pub fn move_words(name: &str, kind: &str, d: &Value) -> Option<String> {
    let sol = d["sol"].as_f64().unwrap_or(0.0);
    let window = super::moves::window_words(d["window_s"].as_i64().unwrap_or(0));
    Some(match kind {
        "inflow" => format!(
            "{} SOL went into {name}'s pool in {window}: buying.",
            sol_words(sol)
        ),
        "outflow" => format!(
            "{} SOL came out of {name}'s pool in {window}: selling.",
            sol_words(sol)
        ),
        "drop" => format!(
            "{name}'s pool lost {:.0}% of its SOL in {window}, from {} to {} SOL.",
            d["share"].as_f64().unwrap_or(0.0) * 100.0,
            sol_words(d["before_sol"].as_f64().unwrap_or(0.0)),
            sol_words(d["after_sol"].as_f64().unwrap_or(0.0))
        ),
        _ => return None,
    })
}

/// One row as a feed event, or `None` (MATRIOSHKA's pools; System 1 records
/// without a pool; anything it can't put in words).
pub fn event(r: &MindRow, ours: &HashSet<String>) -> Option<Value> {
    if r.pool.as_ref().is_some_and(|p| ours.contains(p)) {
        return None;
    }
    let sym = symbol_of(r.name.as_deref());
    let name = coin(sym.as_deref(), r.pool.as_deref());
    let mut e = json!({"id": r.key, "at": r.at.timestamp_millis(), "pool": r.pool, "symbol": sym});
    let d = &r.data;
    let (kind, text) = match r.kind.as_str() {
        "found" => {
            let venue = if d["dex"] == "pumpswap" {
                " on PumpSwap"
            } else {
                ""
            };
            let age = d["created_at"]
                .as_str()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|t| (r.at - t.with_timezone(&Utc)).num_minutes());
            let text = match age {
                Some(m) if (0..120).contains(&m) => {
                    format!("New coin spotted: {name}, {m} minutes old{venue}.")
                }
                Some(m) if (120..48 * 60).contains(&m) => {
                    format!("New coin spotted: {name}, {} hours old{venue}.", m / 60)
                }
                _ => format!("New coin spotted: {name}{venue}."),
            };
            ("found", text)
        }
        "passed" => {
            // Never "passed" (TM-7): the checks that ran and didn't fail.
            let n = d["rules"]
                .as_array()
                .map_or(0, |a| a.iter().filter(|x| x["pass"] != false).count());
            (
                "passed",
                format!(
                    "{name}: {} ({}).",
                    super::claims::none_failed(n, false),
                    super::claims::NOT_A_RATING
                ),
            )
        }
        "failed" => {
            let why = first_failed(&d["rules"]).unwrap_or_else(|| "it failed a check".into());
            ("failed", format!("Ruled out {name}: {why}."))
        }
        "tier" => {
            let (from, to) = (d["from"].as_str()?, d["to"].as_str()?);
            let reason = d["reason"].as_str().unwrap_or("");
            let because = if reason.is_empty() {
                String::new()
            } else {
                format!(": {reason}")
            };
            let text = match (from, to) {
                (_, "hot") => {
                    format!("{name} moved to the inner shell{because}. System 1 is watching it.")
                }
                ("hot", "warm") => format!("{name} moved out to the middle shell{because}."),
                (_, "warm") => format!("{name} moved in to the middle shell{because}."),
                _ => format!("{name} moved to the outer shell{because}."),
            };
            e["from"] = json!(from);
            e["to"] = json!(to);
            ("tier", text)
        }
        "liquidity" => {
            let n = d["count"].as_i64().unwrap_or(0);
            e["count"] = json!(n);
            (
                "liquidity",
                format!(
                    "Read the liquidity of {n} PumpSwap coins, for the holders-vs-liquidity study."
                ),
            )
        }
        "holders" => (
            "holders",
            format!("Filled in the holder history of {name}."),
        ),
        "graduated" => {
            let sol = d["quote_raw"]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .map(|r| r / 1e9);
            let with = sol
                .map(|s| format!(" with {} SOL in its pool", sol_words(s)))
                .unwrap_or_default();
            let nth = d["nth"]
                .as_i64()
                .filter(|n| *n > 0)
                .map(|n| format!(" (the {} it has seen today)", ordinal(n)))
                .unwrap_or_default();
            if let Some(s) = sol {
                e["sol"] = json!(round2(s));
            }
            (
                "graduated",
                format!("{name} graduated from pump.fun to PumpSwap{with}{nth}."),
            )
        }
        "look" => {
            let stage = d["stage"].as_str().unwrap_or("");
            e["stage"] = json!(stage);
            let path = look_path(d);
            if path.len() >= 2 {
                e["path"] = json!(path);
            }
            ("look", look_words(&name, stage, &d["facts"]))
        }
        "take" => {
            let stage = d["stage"].as_str().unwrap_or("");
            e["stage"] = json!(stage);
            (
                "take",
                format!(
                    "The brain's take on {name}: {}",
                    d["text"].as_str().unwrap_or("").trim()
                ),
            )
        }
        "move" => {
            let kind = d["move"].as_str().unwrap_or("");
            e["move"] = json!(kind);
            ("move", move_words(&name, kind, d)?)
        }
        "research" => {
            let round = d["round"].as_i64().unwrap_or(0);
            let title = d["title"].as_str().unwrap_or("");
            // Whether the title is a holder's question (the broadcast leaves
            // it out: TM-43).
            e["round"] = json!(round);
            e["state"] = json!(if d["state"] == "done" {
                "done"
            } else {
                "started"
            });
            e["holders"] = json!(d["holders"] == true);
            let text = if d["state"] == "done" {
                format!("Finished researching round {round}: {title}")
            } else {
                format!("Researching round {round}: {title}")
            };
            ("research", text)
        }
        "intent" | "refusal" | "outcome" => {
            r.pool.as_ref()?;
            let sell = d["side"] == "sell";
            let (verdict, text) = match r.kind.as_str() {
                "intent" if sell => (
                    "stepped out",
                    format!("would have stepped out of {name} (paper)."),
                ),
                "intent" => (
                    "would step in",
                    format!("would have stepped in on {name} (paper)."),
                ),
                "refusal" => (
                    "stood aside",
                    format!(
                        "stood aside on {name}: {}.",
                        check_words(d["check"].as_str().unwrap_or(""))
                    ),
                ),
                _ => (
                    "stepped out",
                    format!(
                        "stepped out of {name} (paper): {}.",
                        exit_words(d["exit_reason"].as_str().unwrap_or(""))
                    ),
                ),
            };
            e["verdict"] = json!(verdict);
            ("replay", text)
        }
        _ => return None,
    };
    e["kind"] = json!(kind);
    e["text"] = json!(text);
    Some(e)
}

/// The research to show: the latest round's, with its write-up so far (the
/// first memo's first section, as plain sentences).
async fn research(svc: &Service, ours: &HashSet<String>) -> Result<Value> {
    let pg = &svc.store.pg;
    let Some(r) = store::mind_research(pg).await? else {
        return Ok(Value::Null);
    };
    let pool = r
        .subject
        .as_deref()
        .and_then(|s| s.strip_prefix("pool:"))
        .filter(|p| !ours.contains(*p));
    let mut text = String::new();
    let mut memos = Vec::new();
    if let Some(conv) = r.conversation_id {
        for m in store::session_memos(pg, &format!("chat:{conv}")).await? {
            if text.is_empty() {
                text = memo_text(&m.body);
            }
            memos
                .push(json!({"id": m.id, "title": tidy_numbers(&m.title), "grounded": m.grounded}));
        }
    }
    if text.is_empty() && r.state != "done" {
        text = r.detail.clone().unwrap_or_default();
    }
    let state = match r.state.as_str() {
        "done" => "done",
        "failed" | "deferred" => "failed",
        _ => "running",
    };
    Ok(json!({
        "round": r.round,
        "title": r.title,
        "pool": pool,
        "symbol": pool.and(symbol_of(r.name.as_deref())),
        "state": state,
        "started_at": r.started_at.timestamp_millis(),
        "text": tidy_numbers(&text),
        "picked_by": picked_by(r.kind.as_deref(), r.winner_kind.as_deref()),
        "steps": r.steps,
        "memos": memos,
    }))
}

/// Who chose a round's research: `holders` (a holder's question won the
/// vote), `vote` (holders voted for one of the brain's questions) or `brain`
/// (the vote fell short, so the brain's own top question).
pub fn picked_by(kind: Option<&str>, winner_kind: Option<&str>) -> &'static str {
    match (kind, winner_kind) {
        (Some("winner"), Some("question")) => "holders",
        (Some("winner"), _) => "vote",
        _ => "brain",
    }
}

/// A coin's card, or `None` for a pool the brain doesn't know (or
/// MATRIOSHKA's own).
pub async fn coin_card(
    svc: &Service,
    c: &Community,
    pool: &str,
    now: DateTime<Utc>,
) -> Result<Option<Value>> {
    let pg = &svc.store.pg;
    let ours = super::kept_out_pools_for(pg, Some(&c.cfg.mint)).await?;
    if ours.contains(pool) {
        return Ok(None);
    }
    let Some(p) = store::mind_coin(pg, pool).await? else {
        return Ok(None);
    };
    let check = store::mind_last_screen(pg, pool)
        .await?
        .map(|(at, pass, rules)| json!({"at": at.timestamp_millis(), "pass": pass, "rules": rules_view(&rules)}));
    let research: Vec<Value> = store::mind_coin_research(pg, pool)
        .await?
        .into_iter()
        .map(|(round, title, state)| {
            let state = match state.as_deref() {
                Some("done") => "done",
                Some("failed" | "deferred") => "failed",
                _ => "running",
            };
            json!({"round": round, "title": title, "state": state})
        })
        .collect();
    let late = now - Span::minutes(DELAY_MIN);
    let system1: Vec<Value> = store::mind_coin_system1(pg, pool, late, 5)
        .await?
        .iter()
        .filter_map(|r| event(r, &ours))
        .collect();
    let ms = |t: Option<DateTime<Utc>>| t.map(|t| t.timestamp_millis());
    let name = coin(symbol_of(p.name.as_deref()).as_deref(), Some(pool));
    let live = match store::graduation(pg, pool).await? {
        Some(g) => {
            let looks: Vec<Value> = store::looks_for(pg, pool)
                .await?
                .into_iter()
                .map(|(stage, at, f)| {
                    json!({"stage": stage, "at": at.timestamp_millis(), "text": look_words(&name, &stage, &f),
                           "sol": f["sol"], "trades": f["trades"], "trades_more": f["trades_more"],
                           "top10_pct": f["top10_pct"], "reserve_usd": f["reserve_usd"]})
                })
                .collect();
            let takes: Vec<Value> = store::takes_for(pg, pool)
                .await?
                .into_iter()
                .map(|(stage, at, text)| json!({"stage": stage, "at": at.timestamp_millis(), "text": text}))
                .collect();
            json!({"graduated_at": g.graduated_at.timestamp_millis(), "signature": g.signature,
                   "sol_start": g.quote_raw / 1e9, "looks": looks, "takes": takes})
        }
        None => Value::Null,
    };
    let moves: Vec<Value> = store::moves_for(pg, pool, 5)
        .await?
        .iter()
        .filter_map(|r| event(r, &ours))
        .collect();
    let mut card = json!({
        "format": COIN_FORMAT,
        "live": live,
        "moves": moves,
        "pool": p.pool,
        "symbol": symbol_of(p.name.as_deref()),
        "name": pool_name(p.name.as_deref()),
        "dex": p.dex,
        "tier": p.tier,
        "reason": p.reason.as_deref().map(tidy_numbers),
        "tier_since": p.tier_since.timestamp_millis(),
        "created_at": ms(p.created_at),
        "first_seen": p.first_seen.timestamp_millis(),
        "found_at": ms(p.found_at),
        "reserve_usd": p.reserve_usd,
        "tx_h1": p.tx_h1,
        "tx_h24": p.tx_h24,
        "buyers_h24": p.buyers_h24,
        "sellers_h24": p.sellers_h24,
        "check": check,
        "research": research,
        "system1": system1,
        "delay_min": DELAY_MIN,
    });
    super::fast::verdict::card_extras(pg, pool, &mut card).await;
    super::narratives_ui::attach::card(svc, &mut card).await;
    Ok(Some(card))
}

/// Today's lists, from the cache when it is fresh.
pub async fn today(svc: &Service, c: &Community) -> Result<Value> {
    if let Some((at, v)) = c
        .mind
        .today
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        && at.elapsed() < TODAY_CACHE
    {
        return Ok(v.clone());
    }
    let v = build_today(svc, c, c.now()).await?;
    *c.mind.today.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), v.clone()));
    Ok(v)
}

/// The coins found and the checks run since 00:00 UTC, newest first (at most
/// [`TODAY_LIMIT`] each), and why coins were ruled out; uncached.
pub async fn build_today(svc: &Service, c: &Community, now: DateTime<Utc>) -> Result<Value> {
    let pg = &svc.store.pg;
    let ours = super::kept_out_pools_for(pg, Some(&c.cfg.mint)).await?;
    let kept: Vec<String> = ours.iter().cloned().collect();
    let day = now
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc())
        .unwrap_or(now);
    let (found, checks) = store::mind_today_lists(pg, day, &kept, TODAY_LIMIT).await?;
    let graduated: Vec<Value> = store::graduations_list(pg, day, &kept, TODAY_LIMIT)
        .await?
        .into_iter()
        .map(|r| json!({"pool": r.pool, "symbol": symbol_of(r.name.as_deref()), "at": r.at.timestamp_millis()}))
        .collect();
    let found: Vec<Value> = found
        .into_iter()
        .map(|r| json!({"pool": r.pool, "symbol": symbol_of(r.name.as_deref()), "at": r.at.timestamp_millis()}))
        .collect();
    let failed: Vec<Value> = checks
        .iter()
        .filter(|r| r.pass == Some(false))
        .filter_map(|r| r.rules.clone())
        .collect();
    let checks: Vec<Value> = checks
        .iter()
        .map(|r| {
            let pass = r.pass.unwrap_or(false);
            let why = if pass { None } else { r.rules.as_ref().and_then(first_failed) };
            json!({"pool": r.pool, "symbol": symbol_of(r.name.as_deref()), "at": r.at.timestamp_millis(),
                   "pass": pass, "why": why})
        })
        .collect();
    let mut v = json!({
        "format": TODAY_FORMAT,
        "since": day.timestamp_millis(),
        "graduated": graduated,
        "found": found,
        "checks": checks,
        "reasons": reasons(&failed),
        "limit": TODAY_LIMIT,
    });
    super::narratives_ui::attach::today(svc, &mut v).await;
    Ok(v)
}

/// A memo's first section as plain sentences, at most about 600 characters.
pub fn memo_text(body: &Value) -> String {
    let mut out = String::new();
    for s in body["sections"][0]["statements"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(t) = s["text"].as_str() else {
            continue;
        };
        if !out.is_empty() && out.len() + t.len() > 600 {
            out.push('…');
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(t.trim());
    }
    out
}

/// The open round's two leading questions.
async fn vote(svc: &Service, c: &Community) -> Result<Value> {
    let pg = &svc.store.pg;
    let Some(r) = store::open(pg).await? else {
        return Ok(Value::Null);
    };
    let mut cands =
        store::candidates(pg, r.id, false, &super::rounds::round_exclude(&r, c)).await?;
    cands.sort_by(|a, b| {
        b.vote_weight
            .total_cmp(&a.vote_weight)
            .then(a.id.cmp(&b.id))
    });
    let top: Vec<Value> = cands
        .iter()
        .take(2)
        .map(
            |x| json!({"title": x.title, "weight": x.vote_weight, "holders": x.kind == "question"}),
        )
        .collect();
    Ok(json!({"round": r.id, "ends_at": r.closes_at.timestamp_millis(), "top": top}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(kind: &str, pool: Option<&str>, name: Option<&str>, data: Value) -> MindRow {
        MindRow {
            kind: kind.into(),
            key: format!("{kind}:1"),
            at: "2026-12-17T14:00:00Z".parse().unwrap(),
            pool: pool.map(str::to_string),
            name: name.map(str::to_string),
            data,
        }
    }

    #[test]
    fn the_live_watch_in_plain_words() {
        let none = HashSet::new();
        let e = event(
            &row(
                "graduated",
                Some("P1"),
                Some("ROCK / SOL"),
                json!({"quote_raw": "85108295252", "nth": 112}),
            ),
            &none,
        )
        .unwrap();
        assert_eq!(e["kind"], "graduated");
        assert_eq!(
            e["text"],
            "$ROCK graduated from pump.fun to PumpSwap with 85 SOL in its pool (the 112th it has seen today)."
        );
        let look = |stage: &str, sol: f64| {
            event(
                &row("look", Some("P1"), Some("ROCK / SOL"), json!({"stage": stage, "facts": {
                    "sol_start": 85.11, "sol": sol, "trades": 412, "trades_more": false, "top10_pct": 31.2}})),
                &none,
            )
            .unwrap()["text"]
                .as_str()
                .unwrap()
                .to_string()
        };
        assert_eq!(
            look("15m", 92.4),
            "First look at $ROCK, 15 minutes after graduating: its pool grew from 85 to 92 SOL, 412 trades, the 10 largest wallets hold 31%."
        );
        assert!(
            look("1h", 30.0)
                .starts_with("$ROCK an hour after graduating: its pool fell from 85 to 30 SOL")
        );
        assert!(look("6h", 85.5).contains("six hours after graduating: its pool held at 86 SOL"));
        let take = event(
            &row(
                "take",
                Some("P1"),
                Some("ROCK / SOL"),
                json!({"stage": "1h", "text": " It held up. "}),
            ),
            &none,
        )
        .unwrap();
        assert_eq!(take["text"], "The brain's take on $ROCK: It held up.");
        let mv = |kind: &str| {
            event(
                &row(
                    "move",
                    Some("P1"),
                    Some("ROCK / SOL"),
                    json!({"move": kind, "sol": 12.04, "share": 0.4,
                    "before_sol": 120.0, "after_sol": 72.0, "window_s": 15}),
                ),
                &none,
            )
            .unwrap()
        };
        assert_eq!(
            mv("inflow")["text"],
            "12 SOL went into $ROCK's pool in 15 seconds: buying."
        );
        assert_eq!(mv("outflow")["move"], "outflow");
        assert_eq!(
            mv("drop")["text"],
            "$ROCK's pool lost 40% of its SOL in 15 seconds, from 120 to 72 SOL."
        );
        assert!(event(&row("move", Some("P1"), None, json!({"move": "x"})), &none).is_none());
        // Ours never shows.
        let ours: HashSet<String> = ["P1".to_string()].into();
        assert!(event(&row("graduated", Some("P1"), None, json!({})), &ours).is_none());
        assert_eq!(ordinal(1), "1st");
        assert_eq!(ordinal(12), "12th");
        assert_eq!(ordinal(23), "23rd");
        assert_eq!(sol_words(7.44), "7.4");
        assert_eq!(sol_words(7.0), "7");
        assert_eq!(sol_words(1234.5), "1,235");
        assert_eq!(sol_words(0.0366), "0.04");
        assert_eq!(sol_words(0.3), "0.3");
        assert_eq!(sol_words(0.001), "under 0.01");
        assert_eq!(sol_words(0.0), "0");
        let full = event(
            &row(
                "look",
                Some("P1"),
                Some("ROCK / SOL"),
                json!({"stage": "15m", "facts": {
                "sol_start": 0.3, "sol": 0.0366, "trades": 214, "trades_more": true}}),
            ),
            &none,
        )
        .unwrap();
        assert_eq!(
            full["text"],
            "First look at $ROCK, 15 minutes after graduating: its pool fell from 0.3 to 0.04 SOL, at least 214 trades."
        );
    }

    /// TM-43: a research event says whether its title is a holder's
    /// question (the broadcast leaves those words out).
    #[test]
    fn research_events_say_whose_question_it_is() {
        let ours = HashSet::new();
        let held = row(
            "research",
            None,
            None,
            json!({"round": 15, "state": "started", "title": "Is SCAM legit?", "holders": true}),
        );
        let e = event(&held, &ours).unwrap();
        assert_eq!(
            (e["round"].clone(), e["state"].clone(), e["holders"].clone()),
            (json!(15), json!("started"), json!(true))
        );
        assert_eq!(e["text"], "Researching round 15: Is SCAM legit?");
        let own = row(
            "research",
            None,
            None,
            json!({"round": 16, "state": "done", "title": "Which pools kept their SOL?"}),
        );
        let e = event(&own, &ours).unwrap();
        assert_eq!(
            (e["state"].clone(), e["holders"].clone()),
            (json!("done"), json!(false))
        );
    }

    #[test]
    fn names_and_words() {
        assert_eq!(symbol_of(Some("USQR / SOL")).as_deref(), Some("USQR"));
        assert_eq!(symbol_of(Some("$WIF / SOL")).as_deref(), Some("WIF"));
        assert_eq!(symbol_of(None), None);
        // The name filter (TM-6): direction overrides and zero-width
        // characters out, cut to 12, a slur or a web address hidden, and a
        // hidden symbol never written "$(name hidden)".
        assert_eq!(
            symbol_of(Some("\u{202E}TAC\u{200B}TAH / SOL")).as_deref(),
            Some("TACTAH")
        );
        // TM-6, TM-43: plain letters and digits only; any other symbol
        // isn't shown at all, and the pool's address stands in.
        let hidden = crate::community::names::HIDDEN;
        for raw in [
            "SUPERLONGTICKER / SOL",
            "FAG / SOL",
            "pump.fun / SOL",
            "WIF🐶 / SOL",
            "ＷＩＦ / SOL",
            "WIF\u{0301} / SOL",
            "\u{0405}OL / SOL",
            "W.I.F / SOL",
            "WIF $ / SOL",
            "freesolcom.xyz / SOL",
        ] {
            assert_eq!(symbol_of(Some(raw)), None, "{raw}");
        }
        assert_eq!(symbol_of(Some("BONK2 / SOL")).as_deref(), Some("BONK2"));
        assert_eq!(
            symbol_of(Some("TikTok  US / SOL")).as_deref(),
            Some("TikTok US")
        );
        assert_eq!(
            pool_name(Some("BONK2 / USDC")).as_deref(),
            Some("BONK2 / USDC")
        );
        assert_eq!(pool_name(Some("WIF🐶 / SOL")), None);
        assert_eq!(pool_name(Some("WIF")), None);
        for bad in [
            Some(hidden),
            Some("FAG"),
            Some("WIF🐶"),
            Some("a.b.io"),
            None,
        ] {
            assert_eq!(
                coin(bad, Some("DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu")),
                "DyNS…JUXu",
                "{bad:?}"
            );
        }
        assert_eq!(coin(Some("$WIF"), Some("x")), "$WIF");
        assert_eq!(
            coin(None, Some("4owyTjiWF9vpjn6pbF5F3pMrigkiYVVfT8BPwGSJoAt5")),
            "4owy…oAt5"
        );
        assert_eq!(
            check_words("min_liquidity"),
            "there was too little liquidity"
        );
        assert_eq!(check_words("new_check"), "its new check check");
        assert_eq!(
            exit_words("take_profit"),
            "its take-profit level was reached"
        );
        assert_eq!(
            system1_state(true, true, 0).1,
            Some("no coin is busy enough to watch right now")
        );
        assert_eq!(system1_state(true, true, 2), (true, None));
    }

    #[test]
    fn events_in_plain_words_and_ours_left_out() {
        let ours: HashSet<String> = ["OURS".to_string()].into();
        let failed = row(
            "failed",
            Some("P1"),
            Some("USQR / SOL"),
            json!({"rules": [{"rule": "age", "pass": true}, {"rule": "holders", "pass": false, "reason": "the top 10 holders hold over 50% (or unknown)"}]}),
        );
        let e = event(&failed, &ours).unwrap();
        assert_eq!(e["kind"], "failed");
        assert_eq!(
            e["text"],
            "Ruled out $USQR: the top 10 holders hold over 50%."
        );
        let found = row(
            "found",
            Some("P2"),
            Some("NEW / SOL"),
            json!({"dex": "pumpswap", "created_at": "2026-12-17T13:48:00Z"}),
        );
        assert_eq!(
            event(&found, &ours).unwrap()["text"],
            "New coin spotted: $NEW, 12 minutes old on PumpSwap."
        );
        let ref_ = row(
            "refusal",
            Some("P3"),
            None,
            json!({"side": "buy", "check": "slippage"}),
        );
        let e = event(&ref_, &ours).unwrap();
        assert_eq!(e["kind"], "replay");
        assert_eq!(e["verdict"], "stood aside");
        assert!(
            e["text"]
                .as_str()
                .unwrap()
                .starts_with("stood aside on P3: the price would")
        );
        let buy = row(
            "intent",
            Some("P4"),
            Some("GIGA / SOL"),
            json!({"side": "buy"}),
        );
        assert_eq!(
            event(&buy, &ours).unwrap()["text"],
            "would have stepped in on $GIGA (paper)."
        );
        // MATRIOSHKA's own pool, and System 1 records without a pool: left out.
        assert!(
            event(
                &row("passed", Some("OURS"), None, json!({"rules": []})),
                &ours
            )
            .is_none()
        );
        assert!(event(&row("intent", None, None, json!({"side": "buy"})), &ours).is_none());
        let moved = row(
            "tier",
            Some("P5"),
            Some("PNUT / SOL"),
            json!({"from": "warm", "to": "hot", "reason": "busy"}),
        );
        let e = event(&moved, &ours).unwrap();
        assert_eq!(
            e["text"],
            "$PNUT moved to the inner shell: busy. System 1 is watching it."
        );
        assert_eq!(
            (e["from"].as_str(), e["to"].as_str()),
            (Some("warm"), Some("hot"))
        );
    }

    #[test]
    fn memo_text_takes_the_first_section() {
        let body = json!({"sections": [{"statements": [{"text": "One."}, {"text": " Two. "}]}, {"statements": [{"text": "Not this."}]}]});
        assert_eq!(memo_text(&body), "One. Two.");
        assert_eq!(memo_text(&json!({})), "");
    }

    #[test]
    fn rates_over_five_minutes() {
        let s = State::default();
        let t0 = Instant::now();
        let at = |events, decisions| Counters {
            events,
            decisions,
            kinds: vec![("quote".into(), events / 2), ("trade".into(), events / 4)],
        };
        s.push(t0, &at(1000, 10));
        assert_eq!(s.activity(t0).events_5m, 0);
        // Two minutes sampled: scaled up to five, kinds most first.
        s.push(t0 + Duration::from_secs(120), &at(1400, 14));
        let a = s.activity(t0 + Duration::from_secs(120));
        assert_eq!((a.events_5m, a.decisions_5m), (1000, 10));
        assert_eq!(
            a.kinds,
            vec![("quote".to_string(), 500), ("trade".to_string(), 250)]
        );
        // A restart (counters went down) starts again.
        s.push(t0 + Duration::from_secs(125), &at(5, 0));
        assert_eq!(s.activity(t0 + Duration::from_secs(125)).events_5m, 0);
    }

    #[test]
    fn the_line_counts_events_per_minute() {
        let s = State::default();
        let t0 = Instant::now();
        // A sample every 10 s for 10 minutes, 6 events each: 36 a minute.
        for i in 0..=60u64 {
            s.push(
                t0 + Duration::from_secs(i * 10),
                &Counters {
                    events: i * 6,
                    ..Counters::default()
                },
            );
        }
        let a = s.activity(t0 + Duration::from_secs(600));
        assert_eq!(a.line.len(), LINE_MIN);
        // Before sampling began: unknown; the last nine minutes: 36 each.
        assert_eq!(a.line[0], None);
        assert!(
            a.line[LINE_MIN - 9..].iter().all(|v| *v == Some(36)),
            "{:?}",
            a.line
        );
        assert_eq!(a.events_5m, 180);
    }

    #[test]
    fn the_engines_minute_resets_of_its_decisions_count_are_no_restart() {
        let s = State::default();
        let t0 = Instant::now();
        // Events keep counting; decisions are counted per minute (reset each
        // minute): 6 every 10 s, so the count in the window is 6 × (i % 6).
        for i in 0..=36u64 {
            s.push(
                t0 + Duration::from_secs(i * 10),
                &Counters {
                    events: i * 60,
                    decisions: (i % 6) * 6,
                    kinds: vec![("quote".into(), i * 60)],
                },
            );
        }
        let a = s.activity(t0 + Duration::from_secs(360));
        // Six minutes sampled without a gap: 360 events a minute, and the
        // line filled for the last minutes.
        assert_eq!(a.events_5m, 1800);
        assert!(
            a.line[LINE_MIN - 5..].iter().all(|v| *v == Some(360)),
            "{:?}",
            a.line
        );
        // Decisions summed across the resets (the 10 s before each reset
        // aren't seen: 30 a minute of 36).
        assert_eq!(a.decisions_5m, 150);
        assert!(!a.beats.is_empty());
        // The engine restarting (events go down) starts again.
        s.push(
            t0 + Duration::from_secs(370),
            &Counters {
                events: 5,
                ..Counters::default()
            },
        );
        assert_eq!(s.activity(t0 + Duration::from_secs(370)).events_5m, 0);
    }

    #[test]
    fn the_heartbeat_is_each_slice_of_the_last_minute() {
        let s = State::default();
        let t0 = Instant::now();
        // A sample every 10 s for two minutes; each slice 6 events, mostly quotes.
        for i in 0..=12u64 {
            s.push(
                t0 + Duration::from_secs(i * 10),
                &Counters {
                    events: i * 6,
                    decisions: 0,
                    kinds: vec![("quote".into(), i * 5), ("network".into(), i)],
                },
            );
        }
        let now = t0 + Duration::from_secs(120);
        let a = s.activity(now);
        // Six slices end within the last minute, oldest first, the newest just now.
        assert_eq!(a.beats.len(), 7, "{:?}", a.beats);
        assert!(
            a.beats
                .iter()
                .all(|b| b.n == 6 && b.span == Duration::from_secs(10))
        );
        assert!(a.beats.iter().all(|b| b.kind.as_deref() == Some("quote")));
        assert_eq!(a.beats.last().unwrap().ago, Duration::ZERO);
        assert_eq!(a.beats.first().unwrap().ago, Duration::from_secs(60));
        // As the feed gives it: times in ms, the kind in words.
        let t = "2026-12-18T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let j = beats_json(&a.beats, t);
        assert_eq!(j[0]["at"], t.timestamp_millis() - 60_000);
        assert_eq!(j[0]["span_ms"], 10_000);
        assert_eq!(j[6]["n"], 6);
        assert_eq!(j[6]["kind"], "price quotes");
        // Nothing received: no beats.
        let quiet = State::default();
        quiet.push(t0, &Counters::default());
        quiet.push(t0 + Duration::from_secs(10), &Counters::default());
        assert!(
            quiet
                .activity(t0 + Duration::from_secs(10))
                .beats
                .is_empty()
        );
    }

    fn look(pool: &str, start: Option<f64>, sol: Option<f64>, min: i64) -> store::LatestLook {
        store::LatestLook {
            pool: pool.into(),
            name: Some(format!("{pool} / SOL")),
            symbol: None,
            sol_start: start,
            sol,
            stage: "1h".into(),
            at: "2026-12-18T12:00:00Z".parse::<DateTime<Utc>>().unwrap() + Span::minutes(min),
        }
    }

    #[test]
    fn the_leaderboard_ranks_by_the_share_kept_of_full_pools() {
        let rows = vec![
            look("A", Some(85.0), Some(42.5), 0),
            look("B", Some(85.0), Some(93.5), 0),
            // Started nearly empty: left out, however much it grew.
            look("C", Some(0.03), Some(0.3), 0),
            look("D", Some(85.0), None, 0),
            look("E", Some(86.0), Some(43.0), 5),
            look("F", Some(85.0), Some(1.2), 0),
            look("G", Some(85.0), Some(8.5), 0),
            look("H", Some(85.0), Some(17.0), 0),
        ];
        let r = race(&rows);
        let order: Vec<&str> = r.iter().map(|x| x["pool"].as_str().unwrap()).collect();
        // E and A both kept half: the later look first. Top five only.
        assert_eq!(order, vec!["B", "E", "A", "H", "G"]);
        assert_eq!(r[0]["kept"], 1.1);
        assert_eq!(r[0]["symbol"], "B");
        assert_eq!(r[0]["sol_start"], 85.0);
        assert_eq!(r[0]["sol"], 93.5);
        assert!(race(&[]).is_empty());
    }

    #[test]
    fn a_looks_path_starts_at_graduation() {
        let d = json!({"facts": {"sol_start": 85.108, "sol": 40.0},
                       "path": [{"stage": "15m", "sol": 60.2}, {"stage": "1h", "sol": 40.0}, {"stage": "6h", "sol": null}]});
        assert_eq!(
            look_path(&d),
            vec![
                json!({"stage": "start", "sol": 85.11}),
                json!({"stage": "15m", "sol": 60.2}),
                json!({"stage": "1h", "sol": 40.0})
            ]
        );
        assert_eq!(look_path(&json!({"facts": {}})), Vec::<Value>::new());
    }

    #[test]
    fn tidy_numbers_leaves_words_addresses_and_times_alone() {
        assert_eq!(
            tidy_numbers("a reserve of 119944.6918 USD, 1.2580555555555555 hours old"),
            "a reserve of 119,945 USD, 1.26 hours old"
        );
        assert_eq!(
            tidy_numbers("share 0.000123456 and $18374.4168"),
            "share 0.000123 and $18,374"
        );
        assert_eq!(tidy_numbers("-59.48051948"), "-59.48");
        // Short decimals, times, versions and words with digits stay.
        for same in [
            "0.25 h, 3.10 and 12.5%",
            "at 13:44:30.024561Z",
            "v1.2.34567",
            "x1.23456",
            "4owyTjiWF9vpjn6pbF5F3pMrigkiYVVfT8BPwGSJoAt5",
        ] {
            assert_eq!(tidy_numbers(same), same);
        }
        assert_eq!(short_number(100.4), "100");
        assert_eq!(short_number(3.1), "3.1");
        assert_eq!(thousands(1234567.0), "1,234,567");
        assert_eq!(hours_words(3.125), "3 hours old");
        assert_eq!(hours_words(0.5), "30 minutes old");
    }

    fn screen() -> Value {
        json!([
            {"rule": "authorities", "pass": true, "read": {"mint_authority": 0.0, "freeze_authority": 0.0}, "reason": null},
            {"rule": "holders", "pass": false, "read": {"top10_ex_pool_pct": null},
             "reason": "the top 10 holders (not counting the pool) hold over 50% (or unknown)"},
            {"rule": "liquidity", "pass": false, "read": {"reserve_usd": 18374.4168},
             "reason": "less than $20k in the pool (or unknown)"},
            {"rule": "age", "pass": true, "read": {"pool_age_h": 3.125277777777778}, "reason": null},
        ])
    }

    #[test]
    fn failed_rules_in_plain_words() {
        let r = screen();
        // Missing data says so; a real failure keeps the screen's reason.
        assert_eq!(failed_words(&r[1]), "its top holders weren't known");
        assert_eq!(failed_words(&r[2]), "less than $20k in the pool");
        assert_eq!(
            first_failed(&r).as_deref(),
            Some("its top holders weren't known")
        );
        let v = rules_view(&r);
        assert_eq!(v[0]["pass"], true);
        assert_eq!(v[0]["why"], Value::Null);
        assert_eq!(v[2]["read"], "$18,374 in the pool");
        assert_eq!(v[3]["read"], "3 hours old");
        assert_eq!(v[1]["label"], "Its top holders don't own most of it");
        assert_eq!(rule_label("new_rule"), "New rule");
    }

    #[test]
    fn reasons_count_each_check_once_per_reason() {
        let a = screen();
        let b = json!([{"rule": "holders", "pass": false, "read": {"top10_ex_pool_pct": 71.0},
                        "reason": "the top 10 holders (not counting the pool) hold over 50% (or unknown)"}]);
        let c = json!([{"rule": "holders", "pass": false, "read": {"top10_ex_pool_pct": null}, "reason": "x"}]);
        let r = reasons(&[a, b, c]);
        assert_eq!(
            r[0],
            json!({"rule": "holders", "words": "its top holders weren't known", "n": 2})
        );
        assert_eq!(r.len(), 3);
        assert!(r.iter().any(|x| x["words"]
            == "the top 10 holders (not counting the pool) hold over 50%"
            && x["n"] == 1));
    }

    #[test]
    fn who_picked_and_when_it_tops_up() {
        assert_eq!(picked_by(Some("winner"), Some("question")), "holders");
        assert_eq!(picked_by(Some("winner"), Some("agenda")), "vote");
        assert_eq!(picked_by(Some("brain_top"), None), "brain");
        assert_eq!(
            next_utc_midnight("2026-12-17T13:50:00Z".parse().unwrap()),
            "2026-12-18T00:00:00Z".parse::<DateTime<Utc>>().unwrap()
        );
        assert_eq!(kind_words("quote"), "price quotes");
    }
}
