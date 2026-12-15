//! This brain's own Helius usage for the status page: the `UsageMeter` on its
//! RPC client and account stream, stored per minute in `provider_usage`.
//! The Helius account may serve other apps too; each reports its own usage.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use mb_perceive::solana::meter::{UsageDelta, UsageMeter};
use mb_service::Status;
use mb_service::status::{BrainUsage, ProviderUsage};
use mb_store::Store;
use mb_store::usage::{self, ProductTotal};
use mb_types::now_us;

const PROVIDER: &str = "helius";
/// Shortest measured window a monthly projection is made from.
const MIN_WINDOW_S: f64 = 600.0;

pub struct Ctx {
    pub store: Store,
    pub status: Arc<RwLock<Status>>,
    pub meter: Arc<UsageMeter>,
    /// Whether this brain uses Helius at all (has a key).
    pub enabled: bool,
    pub plan: String,
    pub plan_credits_month: f64,
}

pub async fn run(ctx: Ctx) {
    let mut tick = tokio::time::interval(Duration::from_secs(60));
    loop {
        tick.tick().await;
        flush(&ctx.store, &ctx.meter).await;
        match brain_usage(&ctx).await {
            Ok(brain) => {
                ctx.status.write().unwrap().helius = Some(ProviderUsage {
                    plan: ctx.plan.clone(),
                    plan_credits_month: ctx.plan_credits_month,
                    brain,
                    checked_at: now_us(),
                });
            }
            Err(e) => tracing::warn!(error = %e, "reading Helius usage failed"),
        }
    }
}

/// Stores the minute's counts; what could not be stored waits for the next
/// minute.
pub async fn flush(store: &Store, meter: &UsageMeter) {
    let d = meter.take();
    if d.is_empty() {
        return;
    }
    if let Err((e, unstored)) = store_delta(store, Utc::now(), d).await {
        tracing::warn!(error = %e, "storing Helius usage failed");
        meter.give_back(unstored);
    }
}

/// A delta as rows: (product, calls, messages, bytes, credits, the part of
/// the delta the row holds). A product gets a row when any of its counts is
/// non-zero: draining the meter is not one atomic snapshot, so a call counted
/// between two swaps can leave credits without their call.
fn rows(d: UsageDelta) -> Vec<(&'static str, i64, i64, i64, f64, UsageDelta)> {
    let mut v = vec![];
    let rpc = UsageDelta {
        rpc_calls: d.rpc_calls,
        rpc_credits: d.rpc_credits,
        ..Default::default()
    };
    if !rpc.is_empty() {
        v.push(("rpc", d.rpc_calls as i64, 0, 0, d.rpc_credits as f64, rpc));
    }
    let ws = UsageDelta {
        ws_messages: d.ws_messages,
        ws_bytes: d.ws_bytes,
        ws_connects: d.ws_connects,
        ..Default::default()
    };
    if !ws.is_empty() {
        v.push((
            "websocket",
            d.ws_connects as i64,
            d.ws_messages as i64,
            d.ws_bytes as i64,
            ws.ws_credits(),
            ws,
        ));
    }
    v
}

/// Each row is one upsert that adds; on failure, returns the part not yet
/// stored, so retrying never counts anything twice.
async fn store_delta(
    store: &Store,
    at: DateTime<Utc>,
    d: UsageDelta,
) -> Result<(), (anyhow::Error, UsageDelta)> {
    let rows = rows(d);
    for (i, (product, calls, messages, bytes, credits, _)) in rows.iter().enumerate() {
        if let Err(e) = usage::add(
            &store.pg, PROVIDER, product, at, *calls, *messages, *bytes, *credits,
        )
        .await
        {
            let mut unstored = UsageDelta::default();
            for r in &rows[i..] {
                let p = r.5;
                unstored.rpc_calls += p.rpc_calls;
                unstored.rpc_credits += p.rpc_credits;
                unstored.ws_messages += p.ws_messages;
                unstored.ws_bytes += p.ws_bytes;
                unstored.ws_connects += p.ws_connects;
            }
            return Err((e, unstored));
        }
    }
    Ok(())
}

async fn brain_usage(ctx: &Ctx) -> anyhow::Result<BrainUsage> {
    let now = Utc::now();
    let midnight = now.date_naive().and_hms_opt(0, 0, 0).unwrap().and_utc();
    let month = Utc
        .with_ymd_and_hms(now.year(), now.month(), 1, 0, 0, 0)
        .unwrap();
    let first = usage::first_bucket(&ctx.store.pg, PROVIDER).await?;
    let day_ago = now - chrono::Duration::hours(24);
    let since = first.map_or(day_ago, |f| f.max(day_ago));
    let today = usage::totals(&ctx.store.pg, PROVIDER, midnight).await?;
    let last_24h = usage::totals(&ctx.store.pg, PROVIDER, since).await?;
    let mtd = usage::totals(&ctx.store.pg, PROVIDER, month).await?;
    let last_24h_credits = credits(&last_24h);
    let window_s = (now - since).num_milliseconds().max(0) as f64 / 1000.0;
    Ok(BrainUsage {
        enabled: ctx.enabled,
        measured_since: first.map(|t| t.timestamp_micros()),
        today,
        last_24h,
        last_24h_credits,
        window_s,
        month_to_date_credits: credits(&mtd),
        projected_month: first.and(project_month(last_24h_credits, window_s, now)),
    })
}

fn credits(t: &[ProductTotal]) -> f64 {
    // fold from +0.0: an empty f64 sum is -0.0, which would show as "-0".
    t.iter().fold(0.0, |a, p| a + p.credits)
}

/// Seconds in the calendar month of `now` (UTC).
fn month_seconds(now: DateTime<Utc>) -> f64 {
    let start = NaiveDate::from_ymd_opt(now.year(), now.month(), 1).unwrap();
    let next = if now.month() == 12 {
        NaiveDate::from_ymd_opt(now.year() + 1, 1, 1).unwrap()
    } else {
        NaiveDate::from_ymd_opt(now.year(), now.month() + 1, 1).unwrap()
    };
    (next - start).num_seconds() as f64
}

/// A full month at the rate `credits` per `window_s` seconds; none from a
/// window too short to mean much.
fn project_month(credits: f64, window_s: f64, now: DateTime<Utc>) -> Option<f64> {
    (window_s >= MIN_WINDOW_S).then(|| credits / window_s * month_seconds(now))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_scales_the_window_to_the_month() {
        let now = Utc.with_ymd_and_hms(2026, 12, 3, 12, 0, 0).unwrap();
        assert_eq!(month_seconds(now), 31.0 * 86_400.0);
        // 1,000 credits in an hour → 744,000 in a 31-day month.
        assert_eq!(project_month(1000.0, 3600.0, now), Some(744_000.0));
        assert_eq!(project_month(1000.0, 60.0, now), None);
        let feb = Utc.with_ymd_and_hms(2027, 2, 10, 0, 0, 0).unwrap();
        assert_eq!(month_seconds(feb), 28.0 * 86_400.0);
    }

    #[test]
    fn credits_without_their_call_still_get_a_row() {
        // A drain that swapped the call counter before a call was counted
        // and the credit counter after it.
        let d = UsageDelta {
            rpc_credits: 1,
            ..Default::default()
        };
        let r = rows(d);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].0, r[0].1, r[0].4), ("rpc", 0, 1.0));
        let d = UsageDelta {
            ws_bytes: 10,
            ..Default::default()
        };
        assert_eq!(rows(d)[0].0, "websocket");
        assert!(rows(UsageDelta::default()).is_empty());
    }
}
