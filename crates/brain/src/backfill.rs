//! History from CoinGecko, filled in the background at the governor's
//! Backfill priority (live work always comes first), paced, and resumable.
//!
//! Scope (Phase 2 plan, D1 (a)):
//! - hot pools: trades for up to 7 days, and minute bars for 7 days;
//! - warm pools: hour bars for 180 days and minute bars for 7 days;
//! - the last 48 hours of minute bars for both come first (see [`order`]).
//!
//! Backfilled events carry their real `event_time`, but `available_at` is the
//! moment we fetched them, so replay never pretends we knew them earlier.
//! Each cites the response it came from, like any other event.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use chrono::{DateTime, Utc};
use mb_contracts::{Bar, Body, Source};
use mb_perceive::Priority;
use mb_perceive::coingecko::{FetchError, NETWORK, parse};
use mb_types::{now_us, secs_to_us};

use crate::registry::PoolInfo;
use crate::universe::{Ctx, event};

const TRADES_PAGE: usize = 300;
const BARS_PAGE: i64 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Trades,
    Bars1m,
    /// The most recent ~40 days of hour bars (one page): first, so every
    /// tracked pool has usable history quickly.
    Bars1h,
    /// Hour bars from 40 days back to 180 days.
    Bars1hDeep,
    /// Minute bars from 48 hours back to 7 days, continuing `Bars1m`.
    Bars1mWeek,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Trades => "trades",
            Kind::Bars1m => "bars_1m",
            Kind::Bars1h => "bars_1h",
            Kind::Bars1hDeep => "bars_1h_deep",
            Kind::Bars1mWeek => "bars_1m_week",
        }
    }
}

/// One unit of work: fill `kind` for `pool` back to `target`.
struct Job {
    pool: PoolInfo,
    kind: Kind,
    target: DateTime<Utc>,
}

struct State {
    filled_to: Option<DateTime<Utc>>,
    done: bool,
}

async fn state(ctx: &Ctx, pool: &str, kind: Kind) -> anyhow::Result<Option<State>> {
    let r: Option<(Option<DateTime<Utc>>, bool)> =
        sqlx::query_as("SELECT filled_to, done FROM backfill_state WHERE pool = $1 AND kind = $2")
            .bind(pool)
            .bind(kind.as_str())
            .fetch_optional(&ctx.store.pg)
            .await?;
    Ok(r.map(|(filled_to, done)| State { filled_to, done }))
}

async fn save(
    ctx: &Ctx,
    job: &Job,
    filled_to: DateTime<Utc>,
    done: bool,
    calls: i32,
    error: Option<&str>,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO backfill_state (pool, kind, target_from, filled_to, newest, done, calls, credits, last_error, updated_at)
         VALUES ($1, $2, $3, $4, now(), $5, $6, $6, $7, now())
         ON CONFLICT (pool, kind) DO UPDATE SET target_from = EXCLUDED.target_from, filled_to = EXCLUDED.filled_to,
           done = EXCLUDED.done, calls = backfill_state.calls + EXCLUDED.calls,
           credits = backfill_state.credits + EXCLUDED.credits, last_error = EXCLUDED.last_error, updated_at = now()",
    )
    .bind(&job.pool.address)
    .bind(job.kind.as_str())
    .bind(job.target)
    .bind(filled_to)
    .bind(done)
    .bind(calls)
    .bind(error)
    .execute(&ctx.store.pg)
    .await?;
    Ok(())
}

/// The work list for the pools tracked now.
fn plan(ctx: &Ctx) -> Vec<Job> {
    order(&ctx.reg.tier("hot"), &ctx.reg.tier("warm"), Utc::now())
}

/// The work list, most valuable first:
/// 1. recent hour bars for every tracked pool (one page each);
/// 2. minute bars for the last 48 hours of every hot and warm pool, which
///    clients read as 5-minute bars: cheap (one to three pages a pool) and
///    the history they need first;
/// 3. hot pools' trades, capped at 7 days (the costliest job);
/// 4. hot pools' minute bars on to 7 days, then deep hour bars, then warm
///    pools' minute bars on to 7 days.
///
/// The 48 hours come before trades so that one day's budget can't be spent
/// on a week of trades while clients still lack recent bars.
fn order(hot: &[PoolInfo], warm: &[PoolInfo], now: DateTime<Utc>) -> Vec<Job> {
    let created = |p: &PoolInfo| {
        p.created_at
            .and_then(DateTime::<Utc>::from_timestamp_micros)
            .unwrap_or(now - chrono::Duration::days(180))
            .max(now - chrono::Duration::days(180))
    };
    let forty = now - chrono::Duration::days(40);
    let week = now - chrono::Duration::days(7);
    let two_days = now - chrono::Duration::days(2);
    let job = |p: &PoolInfo, kind, target| Job {
        pool: p.clone(),
        kind,
        target,
    };
    let mut v = vec![];
    for p in hot.iter().chain(warm) {
        v.push(job(p, Kind::Bars1h, created(p).max(forty)));
    }
    for p in hot.iter().chain(warm) {
        v.push(job(p, Kind::Bars1m, created(p).max(two_days)));
    }
    for p in hot {
        // Trade history is complete only for young pools; cap at 7 days.
        v.push(job(p, Kind::Trades, created(p).max(week)));
    }
    for p in hot {
        if created(p) < two_days {
            v.push(job(p, Kind::Bars1mWeek, created(p).max(week)));
        }
    }
    for p in hot.iter().chain(warm) {
        if created(p) < forty {
            v.push(job(p, Kind::Bars1hDeep, created(p)));
        }
    }
    for p in warm {
        if created(p) < two_days {
            v.push(job(p, Kind::Bars1mWeek, created(p).max(week)));
        }
    }
    v
}

/// Pages one job fills before the work list is rebuilt. A pool that joins
/// the hot or warm tier mid-pass waits at most this long (about 40 s at 30
/// calls a minute) for its place in [`order`], instead of waiting behind a
/// week of another pool's trades.
const SLICE_PAGES: u32 = 20;

/// How long a job that failed is skipped before it's tried again.
const RETRY_FAILED: Duration = Duration::from_secs(1800);

/// Runs forever: rebuilds the work list, fills a slice of the first job with
/// work left, and repeats.
pub async fn run(ctx: Ctx, calls_per_minute: u32) {
    tokio::time::sleep(Duration::from_secs(60)).await;
    let pace = Duration::from_millis(60_000 / calls_per_minute.max(1) as u64);
    let mut memo = Memo::default();
    loop {
        match step(&ctx, pace, &mut memo).await {
            Step::Worked => {}
            Step::Failed => tokio::time::sleep(Duration::from_secs(60)).await,
            Step::Budget => {
                ctx.status.write().unwrap().set_detail(
                    "coingecko_rest",
                    "backfill paused: daily backfill share used",
                );
                tokio::time::sleep(Duration::from_secs(600)).await;
            }
            Step::Idle => tokio::time::sleep(Duration::from_secs(300)).await,
        }
    }
}

#[derive(Debug, PartialEq)]
enum Step {
    /// Filled some pages: rebuild the list and go on.
    Worked,
    /// The governor refused: wait for budget.
    Budget,
    /// A job errored: wait a minute, so an outage costs one job's retries a
    /// minute rather than a sweep of the whole list.
    Failed,
    /// Nothing left to do (or only failed jobs): wait for new pools.
    Idle,
}

type JobKey = (String, &'static str);

/// What the loop remembers between rounds.
#[derive(Default)]
struct Memo {
    /// Jobs that errored, and when: skipped for [`RETRY_FAILED`].
    failed: HashMap<JobKey, std::time::Instant>,
    /// Trade ids already sent for the job being filled, so the trades
    /// shared by two pages at a slice boundary reach the event log once.
    seen: Option<(JobKey, HashSet<String>)>,
}

/// One round: the current work list, then one slice of the first job that
/// has work left. Jobs that error are skipped for [`RETRY_FAILED`].
async fn step(ctx: &Ctx, pace: Duration, memo: &mut Memo) -> Step {
    let jobs = plan(ctx);
    let saved = match states(ctx).await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(error = %e, "backfill state unreadable");
            return Step::Idle;
        }
    };
    memo.failed.retain(|_, at| at.elapsed() < RETRY_FAILED);
    for i in pending(&jobs, &saved) {
        let job = &jobs[i];
        let key = (job.pool.address.clone(), job.kind.as_str());
        if memo.failed.contains_key(&key) {
            continue;
        }
        if memo.seen.as_ref().is_none_or(|(k, _)| *k != key) {
            memo.seen = Some((key.clone(), HashSet::new()));
        }
        let seen = &mut memo.seen.as_mut().expect("set above").1;
        match fill(ctx, job, pace, SLICE_PAGES, seen).await {
            Ok(Outcome::Worked) => return Step::Worked,
            Ok(Outcome::Nothing) => {}
            Ok(Outcome::Budget) => return Step::Budget,
            Err(e) => {
                tracing::warn!(pool = %job.pool.address, kind = job.kind.as_str(), error = %e, "backfill step failed");
                memo.failed.insert(key, std::time::Instant::now());
                return Step::Failed;
            }
        }
    }
    Step::Idle
}

/// Every saved job state, in one query.
async fn states(ctx: &Ctx) -> anyhow::Result<HashMap<(String, String), State>> {
    let rows: Vec<(String, String, Option<DateTime<Utc>>, bool)> =
        sqlx::query_as("SELECT pool, kind, filled_to, done FROM backfill_state")
            .fetch_all(&ctx.store.pg)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(pool, kind, filled_to, done)| ((pool, kind), State { filled_to, done }))
        .collect())
}

/// Indexes of the jobs that still have work, in the list's order: not done,
/// and for a week of minute bars, only once its first 48 hours are done (or
/// it has started).
fn pending(jobs: &[Job], saved: &HashMap<(String, String), State>) -> Vec<usize> {
    let get = |j: &Job, k: Kind| saved.get(&(j.pool.address.clone(), k.as_str().to_string()));
    jobs.iter()
        .enumerate()
        .filter(|(_, j)| !get(j, j.kind).is_some_and(|s| s.done))
        .filter(|(_, j)| {
            j.kind != Kind::Bars1mWeek
                || get(j, Kind::Bars1mWeek).is_some()
                || get(j, Kind::Bars1m).is_some_and(|s| s.done)
        })
        .map(|(i, _)| i)
        .collect()
}

enum Outcome {
    Worked,
    Nothing,
    Budget,
}

/// Fills one job towards its target: at most `max_pages` pages, then hands
/// back so the work list can be rebuilt (progress is saved after each page).
async fn fill(
    ctx: &Ctx,
    job: &Job,
    pace: Duration,
    max_pages: u32,
    seen_ids: &mut HashSet<String>,
) -> anyhow::Result<Outcome> {
    let st = state(ctx, &job.pool.address, job.kind).await?;
    if st.as_ref().is_some_and(|s| s.done) {
        return Ok(Outcome::Nothing);
    }
    // Pages go backwards from the oldest time already covered (or now); the
    // week of minute bars carries on from where the first 48 hours stopped.
    let start = match job.kind {
        Kind::Bars1mWeek => state(ctx, &job.pool.address, Kind::Bars1m)
            .await?
            .filter(|s| s.done)
            .and_then(|s| s.filled_to),
        _ => None,
    };
    if job.kind == Kind::Bars1mWeek && start.is_none() && st.is_none() {
        return Ok(Outcome::Nothing); // after the first 48 hours
    }
    let mut cursor = st
        .and_then(|s| s.filled_to)
        .or(start)
        .unwrap_or_else(Utc::now);
    if cursor <= job.target {
        save(ctx, job, cursor, true, 0, None).await?;
        return Ok(Outcome::Nothing);
    }
    let mut pages = 0;
    loop {
        tokio::time::sleep(pace).await;
        pages += 1;
        let page = match job.kind {
            Kind::Trades => trades_page(ctx, job, cursor, seen_ids).await,
            Kind::Bars1m | Kind::Bars1mWeek | Kind::Bars1h | Kind::Bars1hDeep => {
                bars_page(ctx, job, cursor).await
            }
        };
        let (oldest, full) = match page {
            Ok(x) => x,
            Err(FetchError::Denied(_)) => {
                save(ctx, job, cursor, false, 0, Some("budget")).await?;
                return Ok(Outcome::Budget);
            }
            Err(FetchError::Http { status: 404, .. }) => {
                save(ctx, job, cursor, true, 1, Some("404")).await?;
                return Ok(Outcome::Worked);
            }
            Err(e) => {
                save(ctx, job, cursor, false, 1, Some(&e.to_string())).await?;
                return Err(anyhow::anyhow!(e.to_string()));
            }
        };
        let done = match oldest {
            // A full page: keep going from its oldest item.
            Some(o) if full && o < cursor && o > job.target => {
                cursor = o;
                false
            }
            // A full page that didn't move (more items share one timestamp
            // than a page holds): step past that second.
            Some(o) if full && o >= cursor => {
                cursor -= chrono::Duration::seconds(1);
                false
            }
            // A short page or past the target: everything there is.
            _ => {
                cursor = oldest.unwrap_or(cursor).min(cursor);
                true
            }
        };
        save(ctx, job, cursor, done, 1, None).await?;
        if done || pages >= max_pages {
            return Ok(Outcome::Worked);
        }
    }
}

/// One page of trades ending at `to`, newest first. Returns the oldest trade
/// time and whether the page was full.
async fn trades_page(
    ctx: &Ctx,
    job: &Job,
    to: DateTime<Utc>,
    seen: &mut HashSet<String>,
) -> Result<(Option<DateTime<Utc>>, bool), FetchError> {
    let path = format!(
        "/onchain/networks/{NETWORK}/pools/{}/trades/range",
        job.pool.address
    );
    let q = [
        ("from", job.target.timestamp().to_string()),
        ("to", to.timestamp().to_string()),
        ("per_page", TRADES_PAGE.to_string()),
    ];
    let f = ctx
        .cg
        .get(
            "/onchain/networks/{n}/pools/{a}/trades/range",
            &path,
            &q,
            Priority::Backfill,
        )
        .await?;
    let n = f.json["data"].as_array().map_or(0, Vec::len);
    let trades = parse::trades(&f.json, &job.pool.base_mint);
    let mut oldest = None;
    for (i, t, tr) in trades {
        oldest = Some(oldest.map_or(t, |o: i64| o.min(t)));
        // Pages overlap at their boundary second; send each trade once.
        if !seen.insert(tr.id.clone()) {
            continue;
        }
        let _ = ctx
            .emit
            .send(event(
                Source::CoinGeckoRest,
                Some(job.pool.id),
                t,
                f.received_at,
                Some(mb_contracts::EvidenceRef {
                    hash: f.evidence,
                    index: i,
                }),
                Body::Trade(tr),
            ))
            .await;
    }
    if seen.len() > 50_000 {
        seen.clear();
    }
    Ok((
        oldest.and_then(DateTime::<Utc>::from_timestamp_micros),
        n >= TRADES_PAGE,
    ))
}

/// One page of bars ending before `before`.
async fn bars_page(
    ctx: &Ctx,
    job: &Job,
    before: DateTime<Utc>,
) -> Result<(Option<DateTime<Utc>>, bool), FetchError> {
    let (tf, interval_s) = match job.kind {
        Kind::Bars1h | Kind::Bars1hDeep => ("hour", 3600u32),
        _ => ("minute", 60u32),
    };
    let path = format!(
        "/onchain/networks/{NETWORK}/pools/{}/ohlcv/{tf}",
        job.pool.address
    );
    let q = [
        ("aggregate", "1".to_string()),
        ("limit", BARS_PAGE.to_string()),
        ("before_timestamp", before.timestamp().to_string()),
        ("token", "base".to_string()),
    ];
    let f = ctx
        .cg
        .get(
            "/onchain/networks/{n}/pools/{a}/ohlcv/{tf}",
            &path,
            &q,
            Priority::Backfill,
        )
        .await?;
    let rows = parse::ohlcv(&f.json);
    let n = rows.len() as i64;
    let oldest = rows.first().map(|r| secs_to_us(r.1));
    let now = now_us();
    for (i, t, o, h, l, c, v) in rows {
        let open = secs_to_us(t);
        let end = open + secs_to_us(interval_s as i64);
        // Keep the bar the target falls in (e.g. the hour a pool was created).
        if end <= job.target.timestamp_micros() {
            continue;
        }
        let _ = ctx
            .emit
            .send(event(
                Source::CoinGeckoRest,
                Some(job.pool.id),
                open,
                f.received_at,
                Some(mb_contracts::EvidenceRef {
                    hash: f.evidence,
                    index: i,
                }),
                Body::Bar(Bar {
                    interval_s,
                    open: o,
                    high: h,
                    low: l,
                    close: c,
                    volume_usd: v,
                    closed: end <= now,
                }),
            ))
            .await;
    }
    Ok((
        oldest.and_then(DateTime::<Utc>::from_timestamp_micros),
        n >= BARS_PAGE,
    ))
}

#[cfg(test)]
mod order_tests {
    use super::*;

    fn pool(addr: &str, tier: &str, age_days: i64, now: DateTime<Utc>) -> PoolInfo {
        PoolInfo {
            id: mb_types::InstrumentId(addr.len() as u32),
            address: addr.into(),
            dex: "pumpswap".into(),
            symbol: addr.into(),
            base_mint: format!("{addr}-mint"),
            quote_mint: "So11111111111111111111111111111111111111112".into(),
            base_decimals: Some(6),
            quote_decimals: Some(9),
            tier: tier.into(),
            base_vault: None,
            quote_vault: None,
            tx_h1: 10,
            created_at: Some((now - chrono::Duration::days(age_days)).timestamp_micros()),
            reserve_usd: None,
            volume_h24_usd: None,
        }
    }

    #[test]
    fn every_pools_48_hours_of_minute_bars_come_before_any_trades() {
        let now = Utc::now();
        let hot = vec![
            pool("hot-old", "hot", 30, now),
            pool("hot-new", "hot", 1, now),
        ];
        let warm = vec![
            pool("warm-old", "warm", 90, now),
            pool("warm-new", "warm", 1, now),
        ];
        let v = order(&hot, &warm, now);
        let first_trades = v.iter().position(|j| j.kind == Kind::Trades).unwrap();
        let minute: Vec<&Job> = v.iter().filter(|j| j.kind == Kind::Bars1m).collect();
        assert_eq!(minute.len(), 4, "one 48-hour job per hot and warm pool");
        for j in &minute {
            let i = v.iter().position(|x| std::ptr::eq(x, *j)).unwrap();
            assert!(
                i < first_trades,
                "{} minute bars after trades",
                j.pool.address
            );
            let floor = now - chrono::Duration::days(2);
            let made = DateTime::<Utc>::from_timestamp_micros(j.pool.created_at.unwrap()).unwrap();
            assert_eq!(j.target, made.max(floor), "{}", j.pool.address);
        }
        // Hour bars still lead: they are one page each.
        assert!(v[..4].iter().all(|j| j.kind == Kind::Bars1h));
    }

    #[test]
    fn older_pools_extend_minute_bars_to_a_week_after_trades() {
        let now = Utc::now();
        let hot = vec![
            pool("hot-old", "hot", 30, now),
            pool("hot-new", "hot", 1, now),
        ];
        let warm = vec![pool("warm-old", "warm", 90, now)];
        let v = order(&hot, &warm, now);
        let week: Vec<&str> = v
            .iter()
            .filter(|j| j.kind == Kind::Bars1mWeek)
            .map(|j| j.pool.address.as_str())
            .collect();
        // Young pools are covered by the 48 hours; the hot one comes first.
        assert_eq!(week, ["hot-old", "warm-old"]);
        let last_trades = v.iter().rposition(|j| j.kind == Kind::Trades).unwrap();
        let first_week = v.iter().position(|j| j.kind == Kind::Bars1mWeek).unwrap();
        assert!(first_week > last_trades);
        for j in v.iter().filter(|j| j.kind == Kind::Bars1mWeek) {
            assert_eq!(j.target, now - chrono::Duration::days(7));
        }
    }
}

#[cfg(test)]
mod step_tests {
    use std::sync::Arc;

    use mb_fakes::FakeCoinGecko;
    use mb_perceive::coingecko::CoinGecko;
    use mb_perceive::{Governor, GovernorConfig};
    use serde_json::json;

    use super::*;
    use crate::test_env::env;

    fn pool(addr: &str, id: u32, tier: &str, age_days: i64) -> PoolInfo {
        PoolInfo {
            id: mb_types::InstrumentId(id),
            address: addr.into(),
            dex: "pumpswap".into(),
            symbol: addr.into(),
            base_mint: format!("{addr}-mint"),
            quote_mint: "So11111111111111111111111111111111111111112".into(),
            base_decimals: Some(6),
            quote_decimals: Some(9),
            tier: tier.into(),
            base_vault: None,
            quote_vault: None,
            tx_h1: 10,
            created_at: Some((Utc::now() - chrono::Duration::days(age_days)).timestamp_micros()),
            reserve_usd: None,
            volume_h24_usd: None,
        }
    }

    fn track(ctx: &Ctx, p: PoolInfo) {
        let mut r = ctx.reg.inner.write().unwrap();
        r.by_addr.insert(p.address.clone(), p.id);
        r.by_id.insert(p.id, p);
    }

    fn st(filled_to: Option<DateTime<Utc>>, done: bool) -> State {
        State { filled_to, done }
    }

    fn key(pool: &str, k: Kind) -> (String, String) {
        (pool.to_string(), k.as_str().to_string())
    }

    #[test]
    fn pending_skips_done_jobs_and_weeks_before_their_48_hours() {
        let now = Utc::now();
        let hot = vec![pool("a", 1, "hot", 60)];
        let jobs = order(&hot, &[], now);
        let mut saved = HashMap::new();
        saved.insert(key("a", Kind::Bars1h), st(Some(now), true));
        let kinds = |s: &HashMap<_, _>| -> Vec<Kind> {
            pending(&jobs, s)
                .into_iter()
                .map(|i| jobs[i].kind)
                .collect()
        };
        // The week of minute bars waits for its first 48 hours.
        assert_eq!(
            kinds(&saved),
            [Kind::Bars1m, Kind::Trades, Kind::Bars1hDeep]
        );
        saved.insert(key("a", Kind::Bars1m), st(Some(now), true));
        assert_eq!(
            kinds(&saved),
            [Kind::Trades, Kind::Bars1mWeek, Kind::Bars1hDeep]
        );
    }

    /// 300 trades at one second: a full page that never moves back, so the
    /// job never finishes and only the slice limit hands control back.
    fn endless_trades() -> serde_json::Value {
        // Inside the old pool's week of trades whenever the test runs.
        let at = (Utc::now() - chrono::Duration::hours(1)).to_rfc3339();
        let data: Vec<_> = (0..TRADES_PAGE)
            .map(|i| {
                json!({ "attributes": {
                    "block_timestamp": at,
                    "tx_hash": format!("tx{i}"), "kind": "buy",
                    "from_token_address": "So11111111111111111111111111111111111111112",
                    "from_token_amount": "1", "to_token_amount": "1000",
                    "price_from_in_usd": "200", "price_to_in_usd": "0.2",
                }})
            })
            .collect();
        json!({ "data": data })
    }

    #[tokio::test]
    async fn trades_shared_by_two_slices_reach_the_event_log_once() {
        let Some(mut e) = env(None).await else {
            return;
        };
        let cg = FakeCoinGecko::start_with_trades(json!({ "data": [] }), Some(endless_trades()));
        let gov = Arc::new(Governor::new(
            GovernorConfig {
                rpm: 6000,
                daily_credits: 10_000.0,
                monthly_floor: 0.0,
            },
            0.0,
        ));
        e.ctx.cg = CoinGecko::new("test", gov, e.ctx.store.clone())
            .with_urls(Some(&cg.url), Some(&cg.ws_url));
        let tag = Utc::now().timestamp_nanos_opt().unwrap();
        let a = format!("bfC{tag}");
        let old = pool(&a, 900_003, "hot", 30);
        track(&e.ctx, old.clone());
        for kind in [
            Kind::Bars1h,
            Kind::Bars1m,
            Kind::Bars1mWeek,
            Kind::Bars1hDeep,
        ] {
            let j = Job {
                pool: old.clone(),
                kind,
                target: Utc::now(),
            };
            save(&e.ctx, &j, Utc::now(), true, 0, None).await.unwrap();
        }
        let mut memo = Memo::default();
        let pace = Duration::from_millis(1);
        assert_eq!(step(&e.ctx, pace, &mut memo).await, Step::Worked);
        assert_eq!(step(&e.ctx, pace, &mut memo).await, Step::Worked);
        let mut trades = 0;
        while let Ok(ev) = e.events.try_recv() {
            if matches!(ev.body, Body::Trade(_)) {
                trades += 1;
            }
        }
        // 40 pages of the same 300 trades: each sent once.
        assert_eq!(trades, TRADES_PAGE);
        sqlx::query("DELETE FROM backfill_state WHERE pool = $1")
            .bind(&a)
            .execute(&e.ctx.store.pg)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_pool_that_joins_mid_pass_goes_ahead_of_a_long_trades_job() {
        let Some(mut e) = env(None).await else {
            return;
        };
        let cg = FakeCoinGecko::start_with_trades(json!({ "data": [] }), Some(endless_trades()));
        let gov = Arc::new(Governor::new(
            GovernorConfig {
                rpm: 6000,
                daily_credits: 10_000.0,
                monthly_floor: 0.0,
            },
            0.0,
        ));
        e.ctx.cg = CoinGecko::new("test", gov, e.ctx.store.clone())
            .with_urls(Some(&cg.url), Some(&cg.ws_url));
        let ctx = &e.ctx;
        let tag = Utc::now().timestamp_nanos_opt().unwrap();
        let (a, b) = (format!("bfA{tag}"), format!("bfB{tag}"));
        // The old hot pool has its bars; its week of trades is under way.
        let old = pool(&a, 900_001, "hot", 30);
        track(ctx, old.clone());
        for (kind, done) in [
            (Kind::Bars1h, true),
            (Kind::Bars1m, true),
            (Kind::Bars1mWeek, true),
            (Kind::Bars1hDeep, true),
        ] {
            let j = Job {
                pool: old.clone(),
                kind,
                target: Utc::now(),
            };
            save(ctx, &j, Utc::now(), done, 0, None).await.unwrap();
        }
        let pace = Duration::from_millis(1);
        let mut memo = Memo::default();
        assert_eq!(step(ctx, pace, &mut memo).await, Step::Worked);
        let trades = |c: &FakeCoinGecko| c.calls().iter().filter(|p| p.contains("/trades")).count();
        assert_eq!(
            trades(&cg),
            SLICE_PAGES as usize,
            "one slice, then the list is rebuilt"
        );
        // A warm pool joins mid-pass.
        track(ctx, pool(&b, 900_002, "warm", 1));
        assert_eq!(step(ctx, pace, &mut memo).await, Step::Worked);
        assert_eq!(step(ctx, pace, &mut memo).await, Step::Worked);
        let calls = cg.calls();
        let after: Vec<&String> = calls[SLICE_PAGES as usize..].iter().collect();
        assert_eq!(after.len(), 2, "{after:?}");
        assert!(
            after[0].contains(&b) && after[0].ends_with("/ohlcv/hour"),
            "{after:?}"
        );
        assert!(
            after[1].contains(&b) && after[1].ends_with("/ohlcv/minute"),
            "{after:?}"
        );
        let saved = states(ctx).await.unwrap();
        assert!(
            saved[&key(&b, Kind::Bars1m)].done,
            "the newcomer has its 48 hours"
        );
        assert!(!saved[&key(&a, Kind::Trades)].done);
        // Then the trades carry on where they stopped.
        assert_eq!(step(ctx, pace, &mut memo).await, Step::Worked);
        assert_eq!(trades(&cg), 2 * SLICE_PAGES as usize);
        sqlx::query("DELETE FROM backfill_state WHERE pool = ANY($1)")
            .bind(vec![a, b])
            .execute(&ctx.store.pg)
            .await
            .unwrap();
    }
}
