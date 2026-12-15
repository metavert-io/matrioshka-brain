//! Keeps the whole tracked universe fresh for client apps (Murmuration first):
//! minute bars and the latest trades for warm pools, holder-count history and
//! top traders, as often as the daily cap allows (see [`cadence`]). Hot pools
//! already get minute bars and trades from the perception loops.
//!
//! Spend is recorded against client `tracked` in the credit ledger and capped
//! per day (MB_TRACKED_DAILY_CREDITS). Each pool and token keeps its own last
//! refresh, and the stalest go first, so a cap reached mid-pass only delays
//! the rest: the next run picks up where this one stopped.

use std::collections::HashMap;
use std::time::Duration;

use chrono::{DateTime, Utc};
use mb_contracts::{Bar, Body, EvidenceRef, Source};
use mb_perceive::Priority;
use mb_perceive::coingecko::{Fetched, NETWORK, parse};
use mb_store::universe as uni;
use mb_types::{known, now_us, secs_to_us};
use serde_json::{Value, json};

use crate::universe::{Ctx, event};

const WHO: &str = "tracked";

fn midnight() -> DateTime<Utc> {
    Utc::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
}

struct Spend<'a> {
    ctx: &'a Ctx,
    cap: f64,
}

/// Why a call returned nothing.
enum Miss {
    /// Today's cap is reached: stop for now.
    NoRoom,
    /// The call failed; try this item again at its next turn.
    Failed,
}

impl Spend<'_> {
    async fn room(&self) -> bool {
        let spent = mb_store::clients::spent(&self.ctx.store.pg, WHO, midnight())
            .await
            .unwrap_or(f64::MAX);
        spent + 1.0 <= self.cap
    }

    async fn get(
        &self,
        endpoint: &str,
        path: String,
        q: &[(&str, String)],
    ) -> Result<Fetched, Miss> {
        if !self.room().await {
            return Err(Miss::NoRoom);
        }
        match self.ctx.cg.get(endpoint, &path, q, Priority::Warm).await {
            Ok(f) => {
                let _ = uni::attribute(&self.ctx.store.pg, &f.evidence, WHO).await;
                Ok(f)
            }
            Err(e) => {
                tracing::debug!(endpoint, error = %e, "tracked refresh call failed");
                // The governor refuses when the Warm share is spent: also a stop.
                Err(
                    if self.room().await && self.ctx.cg.gov.allows(Priority::Warm, 1.0) {
                        Miss::Failed
                    } else {
                        Miss::NoRoom
                    },
                )
            }
        }
    }
}

const POOL_PASS: &str = "warm_pool";

/// Last refresh per warm pool.
async fn pool_refreshed(ctx: &Ctx) -> HashMap<String, DateTime<Utc>> {
    sqlx::query_as::<_, (String, DateTime<Utc>)>(
        "SELECT key, at FROM refresh_state WHERE kind = $1",
    )
    .bind(POOL_PASS)
    .fetch_all(&ctx.store.pg)
    .await
    .unwrap_or_default()
    .into_iter()
    .collect()
}

async fn mark_pool(ctx: &Ctx, pool: &str, at: DateTime<Utc>) {
    let r = sqlx::query(
        "INSERT INTO refresh_state (kind, key, at) VALUES ($1, $2, $3)
         ON CONFLICT (kind, key) DO UPDATE SET at = EXCLUDED.at",
    )
    .bind(POOL_PASS)
    .bind(pool)
    .bind(at)
    .execute(&ctx.store.pg)
    .await;
    if let Err(e) = r {
        tracing::warn!(error = %e, "recording a refresh failed");
    }
}

/// Last refresh per token and kind (from `token_extras`).
async fn extras_refreshed(ctx: &Ctx) -> HashMap<(String, String), DateTime<Utc>> {
    sqlx::query_as::<_, (String, String, DateTime<Utc>)>(
        "SELECT mint, kind, fetched_at FROM token_extras",
    )
    .fetch_all(&ctx.store.pg)
    .await
    .unwrap_or_default()
    .into_iter()
    .map(|(m, k, t)| ((m, k), t))
    .collect()
}

/// The items due (never refreshed, or not within `every`), stalest first.
fn due_order<K: Clone + Ord>(
    keys: impl IntoIterator<Item = K>,
    last: impl Fn(&K) -> Option<DateTime<Utc>>,
    every: Duration,
    now: DateTime<Utc>,
) -> Vec<(K, Option<DateTime<Utc>>)> {
    let every = chrono::Duration::from_std(every).unwrap_or_default();
    let mut v: Vec<(K, Option<DateTime<Utc>>)> = keys
        .into_iter()
        .map(|k| {
            let t = last(&k);
            (k, t)
        })
        .filter(|(_, t)| t.is_none_or(|t| now - t >= every))
        .collect();
    // None sorts first: never refreshed goes before anything else.
    v.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    v
}

/// How often each part can run within the daily cap: token extras (two
/// calls per token) take at most a third of it and run every 6 to 24 hours;
/// passes over the warm pools (minute bars and trades, two calls per pool)
/// share the rest, at most hourly.
fn cadence(cap: f64, warm: usize, tokens: usize) -> (Duration, Duration) {
    let day = 24.0 * 3600.0;
    let extras_cost = (2 * tokens).max(1) as f64;
    let extras_s = (day * extras_cost / (cap / 3.0).max(1.0)).clamp(6.0 * 3600.0, day);
    let extras_daily = extras_cost * day / extras_s;
    let pass_cost = (2 * warm).max(1) as f64;
    let pass_s = (day * pass_cost / (cap - extras_daily).max(1.0)).max(3600.0);
    (
        Duration::from_secs_f64(pass_s),
        Duration::from_secs_f64(extras_s),
    )
}

pub async fn run(ctx: Ctx, daily_cap: f64) {
    tokio::time::sleep(Duration::from_secs(90)).await;
    let spend = Spend {
        ctx: &ctx,
        cap: daily_cap,
    };
    loop {
        let (pass_every, extras_every) =
            cadence(daily_cap, ctx.reg.tier("warm").len(), tokens(&ctx).len());
        let started = std::time::Instant::now();
        let (n, stopped) = warm_pools(&spend, pass_every).await;
        if n > 0 {
            tracing::info!(
                pools = n,
                stopped_at_cap = stopped,
                secs = started.elapsed().as_secs(),
                every_min = pass_every.as_secs() / 60,
                "tracked pools refreshed"
            );
        }
        if !stopped {
            let n = token_extras(&spend, extras_every).await;
            if n > 0 {
                tracing::info!(
                    calls = n,
                    every_h = extras_every.as_secs() / 3600,
                    "token extras refreshed"
                );
            }
        }
        tokio::time::sleep(Duration::from_secs(300)).await;
    }
}

/// Minute bars (they roll up into 5-minute and hour bars) and the latest
/// trades for each warm pool that is due, stalest first. Returns the pools
/// refreshed and whether the cap stopped the pass.
async fn warm_pools(s: &Spend<'_>, every: Duration) -> (usize, bool) {
    let last = pool_refreshed(s.ctx).await;
    let pools: HashMap<String, _> = s
        .ctx
        .reg
        .tier("warm")
        .into_iter()
        .map(|p| (p.address.clone(), p))
        .collect();
    let now = Utc::now();
    let mut done = 0;
    for (addr, prev) in due_order(pools.keys().cloned(), |k| last.get(k).copied(), every, now) {
        let p = &pools[&addr];
        // Enough minutes to cover the gap since this pool's last refresh.
        let minutes = prev.map_or(every.as_secs() / 60, |t| {
            (now - t).num_minutes().max(0) as u64
        });
        let tried = Utc::now();
        let bars = minute_bars(s, p, (minutes + 10).clamp(60, 1000)).await;
        if matches!(bars, Err(Miss::NoRoom)) {
            return (done, true);
        }
        if matches!(warm_trades(s, p).await, Err(Miss::NoRoom)) {
            return (done, true);
        }
        // Marked even when a call failed, so a broken pool waits its turn
        // instead of being retried every few minutes.
        mark_pool(s.ctx, &addr, tried).await;
        done += 1;
    }
    (done, false)
}

async fn minute_bars(s: &Spend<'_>, p: &crate::registry::PoolInfo, limit: u64) -> Result<(), Miss> {
    let path = format!(
        "/onchain/networks/{NETWORK}/pools/{}/ohlcv/minute",
        p.address
    );
    let q = [
        ("aggregate", "1".to_string()),
        ("limit", limit.to_string()),
        ("token", "base".to_string()),
    ];
    let f = s
        .get("/onchain/networks/{n}/pools/{a}/ohlcv/{tf}", path, &q)
        .await?;
    let now = now_us();
    for (i, t, o, h, l, c, v) in parse::ohlcv(&f.json) {
        let open = secs_to_us(t);
        let _ = s
            .ctx
            .emit
            .send(event(
                Source::CoinGeckoRest,
                Some(p.id),
                open,
                f.received_at,
                Some(EvidenceRef {
                    hash: f.evidence,
                    index: i,
                }),
                Body::Bar(Bar {
                    interval_s: 60,
                    open: o,
                    high: h,
                    low: l,
                    close: c,
                    volume_usd: v,
                    closed: open + secs_to_us(60) <= now,
                }),
            ))
            .await;
    }
    Ok(())
}

async fn warm_trades(s: &Spend<'_>, p: &crate::registry::PoolInfo) -> Result<(), Miss> {
    let path = format!("/onchain/networks/{NETWORK}/pools/{}/trades", p.address);
    let f = s
        .get("/onchain/networks/{n}/pools/{a}/trades", path, &[])
        .await?;
    for (i, t, tr) in parse::trades(&f.json, &p.base_mint) {
        let _ = s
            .ctx
            .emit
            .send(event(
                Source::CoinGeckoRest,
                Some(p.id),
                t,
                f.received_at,
                Some(EvidenceRef {
                    hash: f.evidence,
                    index: i,
                }),
                Body::Trade(tr),
            ))
            .await;
    }
    Ok(())
}

/// The traded token of each tracked pool (not SOL or a stablecoin).
fn tokens(ctx: &Ctx) -> Vec<String> {
    let skip = [known::WSOL.to_string(), known::USDC.to_string()];
    let mut v: Vec<String> = ctx
        .reg
        .tier("hot")
        .into_iter()
        .chain(ctx.reg.tier("warm"))
        .map(|p| {
            if skip.contains(&p.base_mint) {
                p.quote_mint
            } else {
                p.base_mint
            }
        })
        .filter(|m| !skip.contains(m))
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Holder-count history and top traders for each token that is due,
/// stalest first. Returns the calls made.
async fn token_extras(s: &Spend<'_>, every: Duration) -> usize {
    const KINDS: [(&str, &str); 2] = [
        (
            "holders_chart",
            "/onchain/networks/{n}/tokens/{a}/holders_chart",
        ),
        (
            "top_traders",
            "/onchain/networks/{n}/tokens/{a}/top_traders",
        ),
    ];
    let last = extras_refreshed(s.ctx).await;
    let keys = tokens(s.ctx)
        .into_iter()
        .flat_map(|m| KINDS.map(|(k, _)| (m.clone(), k.to_string())));
    let mut calls = 0;
    for ((mint, kind), _) in due_order(keys, |k| last.get(k).copied(), every, Utc::now()) {
        let endpoint = KINDS.iter().find(|(k, _)| *k == kind).map_or("", |x| x.1);
        let path = format!("/onchain/networks/{NETWORK}/tokens/{mint}/{kind}");
        let q: Vec<(&str, String)> = if kind == "holders_chart" {
            vec![("days", "30".to_string())]
        } else {
            vec![]
        };
        let (data, fetched_at, evidence) = match s.get(endpoint, path, &q).await {
            Ok(f) => {
                calls += 1;
                let data = match kind.as_str() {
                    "holders_chart" => holders_chart(&f.json),
                    _ => top_traders(&f.json),
                };
                (data, mb_store::ts(f.received_at), Some(f.evidence.to_vec()))
            }
            Err(Miss::NoRoom) => return calls,
            // Recorded as tried (empty, no evidence) only if there was
            // nothing before, so a token CoinGecko can't answer for waits its
            // turn; earlier data is kept otherwise.
            Err(Miss::Failed) => (json!([]), Utc::now(), None),
        };
        let r = sqlx::query(
            "INSERT INTO token_extras (mint, kind, fetched_at, data, evidence) VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (mint, kind) DO UPDATE SET fetched_at = EXCLUDED.fetched_at,
               data = CASE WHEN EXCLUDED.evidence IS NULL THEN token_extras.data ELSE EXCLUDED.data END,
               evidence = coalesce(EXCLUDED.evidence, token_extras.evidence)",
        )
        .bind(&mint)
        .bind(&kind)
        .bind(fetched_at)
        .bind(data)
        .bind(evidence)
        .execute(&s.ctx.store.pg)
        .await;
        if let Err(e) = r {
            tracing::warn!(error = %e, "storing token extras failed");
        }
    }
    calls
}

/// `[[unix_s, holders], ...]`, oldest first.
pub fn holders_chart(doc: &Value) -> Value {
    let mut v: Vec<(i64, i64)> = doc["data"]["attributes"]["token_holders_list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let t = DateTime::parse_from_rfc3339(r.get(0)?.as_str()?).ok()?;
            Some((t.timestamp(), r.get(1)?.as_i64()?))
        })
        .collect();
    v.sort();
    json!(v)
}

/// Top traders with numbers as numbers.
pub fn top_traders(doc: &Value) -> Value {
    let n = |v: &Value| v.as_str().and_then(|s| s.parse::<f64>().ok());
    let v: Vec<Value> = doc["data"]["attributes"]["traders"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| {
            json!({
                "address": t["address"],
                "realized_pnl_usd": n(&t["realized_pnl_usd"]),
                "unrealized_pnl_usd": n(&t["unrealized_pnl_usd"]),
                "total_buy_usd": n(&t["total_buy_usd"]),
                "total_sell_usd": n(&t["total_sell_usd"]),
                "total_buy_count": n(&t["total_buy_count"]),
                "total_sell_count": n(&t["total_sell_count"]),
                "token_balance": n(&t["token_balance"]),
            })
        })
        .collect();
    json!(v)
}

#[cfg(test)]
mod tests {
    use super::{cadence, due_order};
    use chrono::{TimeZone, Utc};
    use std::time::Duration;

    #[test]
    fn stalest_first_and_only_when_due() {
        let now = Utc.timestamp_opt(1_800_000_000, 0).unwrap();
        let h = |n: i64| Some(now - chrono::Duration::hours(n));
        let last = |k: &&str| match *k {
            "a" => h(1),
            "b" => h(5),
            "c" => None,
            "d" => h(3),
            _ => None,
        };
        let order: Vec<&str> = due_order(
            ["a", "b", "c", "d"],
            last,
            Duration::from_secs(2 * 3600),
            now,
        )
        .into_iter()
        .map(|x| x.0)
        .collect();
        // a was refreshed an hour ago (not due); never-refreshed c leads.
        assert_eq!(order, ["c", "b", "d"]);
    }

    #[test]
    fn cadence_fits_the_cap() {
        // 1.5k a day, 182 warm pools, 200 tokens: everything fits the cap,
        // extras take at most a third of it.
        let (pass, extras) = cadence(1500.0, 182, 200);
        let day = 86400.0;
        let extras_daily = 400.0 * day / extras.as_secs_f64();
        let daily = extras_daily + 364.0 * day / pass.as_secs_f64();
        assert!(
            extras_daily <= 500.5 && daily <= 1500.5,
            "{extras_daily} {daily}"
        );
        assert!(pass.as_secs() > 3600);
        // A generous cap: hourly passes, extras every 6 hours.
        let (pass, extras) = cadence(20_000.0, 182, 200);
        assert_eq!((pass.as_secs(), extras.as_secs()), (3600, 6 * 3600));
    }
}
