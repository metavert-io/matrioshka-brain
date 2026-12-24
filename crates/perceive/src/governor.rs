//! Credit governor for a metered API: a rate limiter under the provider's
//! requests-per-minute ceiling plus a daily credit budget shared out by
//! priority. Reconciles with the provider's own usage figure so spend by
//! other applications on the same key is counted.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{DateTime, Datelike, NaiveDate, Timelike, Utc};
use serde::Serialize;

/// Credits held for an admitted call until it finishes.
#[must_use = "settle the reservation with the actual cost"]
pub struct Reservation<'a> {
    gov: &'a Governor,
    cost: f64,
    settled: bool,
}

impl Reservation<'_> {
    /// Replaces the reserved estimate with the credits actually charged.
    pub fn settle(mut self, actual: f64, websocket: bool) {
        let mut st = self.gov.st.lock().unwrap();
        st.reserved = (st.reserved - self.cost).max(0.0);
        Governor::roll_day(&mut st, Utc::now());
        st.spent += actual;
        if websocket {
            st.spent_ws += actual;
        }
        self.settled = true;
    }
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        if !self.settled {
            let mut st = self.gov.st.lock().unwrap();
            st.reserved = (st.reserved - self.cost).max(0.0);
        }
    }
}

/// Who is asking. Lower priorities stop earlier as the daily budget runs out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    /// Assets with active policies or in the hot tier.
    Hot,
    /// Routine refresh of the tracked universe.
    Warm,
    /// Finding new assets.
    Discovery,
    /// Historical backfill.
    Backfill,
    /// An operator-requested job (e.g. the entitlement probe).
    Operator,
}

impl Priority {
    /// Share of the daily budget this priority may consume in total.
    fn ceiling(self) -> f64 {
        match self {
            Priority::Hot | Priority::Operator => 1.0,
            Priority::Warm => 0.9,
            Priority::Discovery => 0.8,
            Priority::Backfill => 0.6,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Priority::Hot => "hot",
            Priority::Warm => "warm",
            Priority::Discovery => "discovery",
            Priority::Backfill => "backfill",
            Priority::Operator => "operator",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct GovernorConfig {
    /// Requests per minute we allow ourselves (below the provider ceiling).
    pub rpm: u32,
    /// Credits per UTC day.
    pub daily_credits: f64,
    /// Below this many remaining monthly credits only Hot and Operator calls run.
    pub monthly_floor: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Denied {
    /// The daily budget for this priority is used up.
    Budget {
        priority: Priority,
        spent: f64,
        ceiling: f64,
    },
    /// Monthly credits are below the floor.
    MonthlyFloor { remaining: f64 },
    /// The brain has no key for the provider.
    NoKey,
}

impl std::fmt::Display for Denied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Denied::Budget {
                priority,
                spent,
                ceiling,
            } => {
                write!(
                    f,
                    "daily budget for {} used ({spent:.0} of {ceiling:.0})",
                    priority.as_str()
                )
            }
            Denied::NoKey => f.write_str("no CoinGecko key (COINGECKO_API_KEY)"),
            Denied::MonthlyFloor { remaining } => {
                write!(f, "monthly credits at floor ({remaining:.0} left)")
            }
        }
    }
}
impl std::error::Error for Denied {}

#[derive(Clone, Debug, Default, Serialize)]
pub struct GovernorStats {
    pub rpm_limit: u32,
    pub calls_last_minute: u32,
    pub daily_budget: f64,
    pub spent_today: f64,
    pub spent_today_ws: f64,
    pub denied_today: u64,
    /// Provider-reported monthly usage (all applications on the key).
    pub monthly_used: Option<f64>,
    pub monthly_limit: Option<f64>,
    pub monthly_remaining: Option<f64>,
    pub monthly_checked_at: Option<DateTime<Utc>>,
    /// Straight-line forecast of month-end usage from the provider figure.
    pub month_end_forecast: Option<f64>,
}

struct State {
    daily: f64,
    day: NaiveDate,
    spent: f64,
    spent_ws: f64,
    /// Credits held by admitted calls that have not finished yet.
    reserved: f64,
    denied: u64,
    recent: VecDeque<Instant>,
    monthly_used: Option<f64>,
    monthly_limit: Option<f64>,
    monthly_checked_at: Option<DateTime<Utc>>,
    /// Pacing's head start in hours (see [`Governor::set_pacing`]); `None`
    /// spends each priority's daily ceiling as early as callers ask.
    pace_head_h: Option<f64>,
}

/// A priority's ceiling for today at `now`: its share of the daily budget,
/// spread over the UTC day when paced (the part of the day gone plus
/// `head_h` hours, out of 24). Hot and Operator calls are never paced.
fn paced_ceiling(daily: f64, prio: Priority, pace_head_h: Option<f64>, now: DateTime<Utc>) -> f64 {
    let full = daily * prio.ceiling();
    match pace_head_h {
        Some(head) if !matches!(prio, Priority::Hot | Priority::Operator) => {
            let hours = now.num_seconds_from_midnight() as f64 / 3600.0;
            full * ((hours + head.max(0.0)) / 24.0).min(1.0)
        }
        _ => full,
    }
}

pub struct Governor {
    cfg: GovernorConfig,
    st: Mutex<State>,
}

impl Governor {
    pub fn new(cfg: GovernorConfig, spent_today: f64) -> Self {
        Governor {
            st: Mutex::new(State {
                daily: cfg.daily_credits,
                day: Utc::now().date_naive(),
                spent: spent_today,
                spent_ws: 0.0,
                reserved: 0.0,
                denied: 0,
                recent: VecDeque::new(),
                monthly_used: None,
                monthly_limit: None,
                monthly_checked_at: None,
                pace_head_h: None,
            }),
            cfg,
        }
    }

    /// Sets how much of today's spend (already counted in `spent_today`)
    /// went on the stream, as read back from the ledger after a restart.
    pub fn restore_ws(&self, credits: f64) {
        self.st.lock().unwrap().spent_ws = credits;
    }

    /// Changes the daily credit budget (e.g. on a schedule).
    pub fn set_daily(&self, credits: f64) {
        self.st.lock().unwrap().daily = credits;
    }

    /// Spreads the day's budget over the UTC day: by any moment, Warm,
    /// Discovery and Backfill may have spent their share of the daily
    /// budget times the part of the day gone plus `head_h` hours (out of
    /// 24), so a small budget isn't spent in the first minutes after
    /// midnight and gone for the rest of the day. `None` turns it off (the
    /// default). Hot and Operator calls are never paced.
    pub fn set_pacing(&self, head_h: Option<f64>) {
        self.st.lock().unwrap().pace_head_h = head_h;
    }

    pub fn config(&self) -> &GovernorConfig {
        &self.cfg
    }

    fn roll_day(st: &mut State, now: DateTime<Utc>) {
        let d = now.date_naive();
        if d != st.day {
            st.day = d;
            st.spent = 0.0;
            st.spent_ws = 0.0;
            st.denied = 0;
        }
    }

    /// Checks budget for a call of `cost` credits, without waiting or reserving.
    pub fn check(&self, prio: Priority, cost: f64) -> Result<(), Denied> {
        let mut st = self.st.lock().unwrap();
        self.admit(&mut st, prio, cost)
    }

    /// The budget test, against spent plus in-flight credits.
    fn admit(&self, st: &mut State, prio: Priority, cost: f64) -> Result<(), Denied> {
        Self::roll_day(st, Utc::now());
        if let (Some(used), Some(limit)) = (st.monthly_used, st.monthly_limit) {
            let remaining = limit - used;
            if remaining < self.cfg.monthly_floor
                && !matches!(prio, Priority::Hot | Priority::Operator)
            {
                st.denied += 1;
                return Err(Denied::MonthlyFloor { remaining });
            }
        }
        let ceiling = paced_ceiling(st.daily, prio, st.pace_head_h, Utc::now());
        if st.spent + st.reserved + cost > ceiling {
            st.denied += 1;
            return Err(Denied::Budget {
                priority: prio,
                spent: st.spent + st.reserved,
                ceiling,
            });
        }
        Ok(())
    }

    /// Waits for a rate-limit slot, then admits the call and reserves its
    /// estimated cost in one step, so concurrent callers cannot all pass on
    /// the same remaining credits. Settle the reservation with the actual
    /// cost; dropping it unsettled releases it.
    pub async fn acquire(&self, prio: Priority, cost: f64) -> Result<Reservation<'_>, Denied> {
        loop {
            let wait = {
                let mut st = self.st.lock().unwrap();
                let now = Instant::now();
                while st
                    .recent
                    .front()
                    .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(60))
                {
                    st.recent.pop_front();
                }
                if (st.recent.len() as u32) < self.cfg.rpm {
                    st.recent.push_back(now);
                    None
                } else {
                    Some(
                        Duration::from_secs(60) - now.duration_since(*st.recent.front().unwrap())
                            + Duration::from_millis(5),
                    )
                }
            };
            match wait {
                None => break,
                Some(d) => tokio::time::sleep(d).await,
            }
        }
        let mut st = self.st.lock().unwrap();
        self.admit(&mut st, prio, cost)?;
        st.reserved += cost;
        Ok(Reservation {
            gov: self,
            cost,
            settled: false,
        })
    }

    /// Whether a stream may keep consuming: the shared daily budget for
    /// `prio` must still have room for `cost` more credits.
    pub fn allows(&self, prio: Priority, cost: f64) -> bool {
        self.check(prio, cost).is_ok()
    }

    /// Records credits actually spent.
    pub fn spend(&self, credits: f64, websocket: bool) {
        let mut st = self.st.lock().unwrap();
        Self::roll_day(&mut st, Utc::now());
        st.spent += credits;
        if websocket {
            st.spent_ws += credits;
        }
    }

    /// Credits left today for `prio`.
    pub fn remaining_today(&self, prio: Priority) -> f64 {
        let mut st = self.st.lock().unwrap();
        Self::roll_day(&mut st, Utc::now());
        (paced_ceiling(st.daily, prio, st.pace_head_h, Utc::now()) - st.spent).max(0.0)
    }

    /// Updates the provider-reported monthly usage.
    pub fn reconcile(&self, used: f64, limit: f64, at: DateTime<Utc>) {
        let mut st = self.st.lock().unwrap();
        st.monthly_used = Some(used);
        st.monthly_limit = Some(limit);
        st.monthly_checked_at = Some(at);
    }

    pub fn stats(&self) -> GovernorStats {
        let mut st = self.st.lock().unwrap();
        let now = Utc::now();
        Self::roll_day(&mut st, now);
        let inst = Instant::now();
        let calls = st
            .recent
            .iter()
            .filter(|t| inst.duration_since(**t) < Duration::from_secs(60))
            .count() as u32;
        let forecast = st.monthly_used.map(|u| month_end_forecast(u, now));
        GovernorStats {
            rpm_limit: self.cfg.rpm,
            calls_last_minute: calls,
            daily_budget: st.daily,
            spent_today: st.spent,
            spent_today_ws: st.spent_ws,
            denied_today: st.denied,
            monthly_used: st.monthly_used,
            monthly_limit: st.monthly_limit,
            monthly_remaining: st.monthly_used.zip(st.monthly_limit).map(|(u, l)| l - u),
            monthly_checked_at: st.monthly_checked_at,
            month_end_forecast: forecast,
        }
    }
}

/// Straight-line projection of `used` (so far this month) to month end.
pub fn month_end_forecast(used: f64, now: DateTime<Utc>) -> f64 {
    let start = now.date_naive().with_day(1).unwrap();
    let next = if start.month() == 12 {
        NaiveDate::from_ymd_opt(start.year() + 1, 1, 1).unwrap()
    } else {
        NaiveDate::from_ymd_opt(start.year(), start.month() + 1, 1).unwrap()
    };
    let total_s = (next - start).num_seconds() as f64;
    let elapsed = (now.naive_utc() - start.and_hms_opt(0, 0, 0).unwrap())
        .num_seconds()
        .max(1) as f64;
    used * total_s / elapsed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gov(daily: f64) -> Governor {
        Governor::new(
            GovernorConfig {
                rpm: 1000,
                daily_credits: daily,
                monthly_floor: 10_000.0,
            },
            0.0,
        )
    }

    #[test]
    fn pacing_spreads_each_ceiling_over_the_utc_day() {
        let at = |h: u32, m: u32| {
            NaiveDate::from_ymd_opt(2026, 12, 17)
                .unwrap()
                .and_hms_opt(h, m, 0)
                .unwrap()
                .and_utc()
        };
        // Off: the whole ceiling at once.
        assert_eq!(paced_ceiling(1000.0, Priority::Warm, None, at(0, 1)), 900.0);
        // On, one hour's head start: at midnight an hour's share, at noon
        // 13 hours', from 23:00 the whole ceiling.
        let warm = |h, m| paced_ceiling(1000.0, Priority::Warm, Some(1.0), at(h, m));
        assert!((warm(0, 0) - 900.0 / 24.0).abs() < 1e-9);
        assert!((warm(12, 0) - 900.0 * 13.0 / 24.0).abs() < 1e-9);
        assert_eq!(warm(23, 0), 900.0);
        assert_eq!(warm(23, 59), 900.0);
        let disc = paced_ceiling(1000.0, Priority::Discovery, Some(1.0), at(6, 0));
        assert!((disc - 800.0 * 7.0 / 24.0).abs() < 1e-9);
        // Hot and Operator are never paced.
        assert_eq!(
            paced_ceiling(1000.0, Priority::Hot, Some(1.0), at(0, 0)),
            1000.0
        );
        assert_eq!(
            paced_ceiling(1000.0, Priority::Operator, Some(1.0), at(0, 0)),
            1000.0
        );
    }

    #[test]
    fn a_paced_governor_refuses_past_the_share_so_far_and_hot_still_runs() {
        let g = gov(24_000.0);
        g.set_pacing(Some(0.0));
        let now = Utc::now();
        let share = 24_000.0 * 0.6 * (now.num_seconds_from_midnight() as f64 / 3600.0) / 24.0;
        // Spend the backfill share so far: backfill is refused, hot is not.
        g.spend(share + 1.0, false);
        assert!(matches!(
            g.check(Priority::Backfill, 1.0),
            Err(Denied::Budget {
                priority: Priority::Backfill,
                ..
            })
        ));
        assert!(g.check(Priority::Hot, 1.0).is_ok());
        assert_eq!(g.remaining_today(Priority::Backfill), 0.0);
        // Pacing off again: the full ceiling.
        g.set_pacing(None);
        assert!(g.check(Priority::Backfill, 1.0).is_ok());
    }

    #[tokio::test]
    async fn concurrent_admissions_cannot_overspend() {
        let g = gov(2.0);
        let a = g.acquire(Priority::Hot, 1.0).await.unwrap();
        let b = g.acquire(Priority::Hot, 1.0).await.unwrap();
        // Both are in flight: a third call must not pass on the same credits.
        assert!(g.acquire(Priority::Hot, 1.0).await.is_err());
        a.settle(1.0, false);
        drop(b); // failed before being charged: its credit comes back
        let c = g.acquire(Priority::Hot, 1.0).await.unwrap();
        c.settle(0.0, false); // an error response costs nothing
        assert_eq!(g.stats().spent_today, 1.0);
        assert!(g.acquire(Priority::Hot, 1.0).await.is_ok());
    }

    #[test]
    fn restored_stream_spend_shows_in_the_stats() {
        let g = Governor::new(
            GovernorConfig {
                rpm: 1000,
                daily_credits: 100.0,
                monthly_floor: 0.0,
            },
            60.0,
        );
        g.restore_ws(40.0);
        g.spend(1.0, true);
        let s = g.stats();
        assert_eq!((s.spent_today, s.spent_today_ws), (61.0, 41.0));
    }

    #[test]
    fn lower_priorities_stop_first() {
        let g = gov(100.0);
        g.spend(65.0, false);
        assert!(g.check(Priority::Backfill, 1.0).is_err());
        assert!(g.check(Priority::Discovery, 1.0).is_ok());
        g.spend(25.0, false);
        assert!(g.check(Priority::Warm, 1.0).is_err());
        assert!(g.check(Priority::Hot, 1.0).is_ok());
        assert_eq!(g.stats().denied_today, 2);
    }

    #[test]
    fn monthly_floor_keeps_only_hot() {
        let g = gov(1e9);
        g.reconcile(495_000.0, 500_000.0, Utc::now());
        assert!(matches!(
            g.check(Priority::Warm, 1.0),
            Err(Denied::MonthlyFloor { .. })
        ));
        assert!(g.check(Priority::Hot, 1.0).is_ok());
    }

    #[tokio::test]
    async fn rate_limit_admits_up_to_rpm() {
        let g = Governor::new(
            GovernorConfig {
                rpm: 3,
                daily_credits: 1e9,
                monthly_floor: 0.0,
            },
            0.0,
        );
        for _ in 0..3 {
            g.acquire(Priority::Hot, 1.0)
                .await
                .unwrap()
                .settle(1.0, false);
        }
        assert_eq!(g.stats().calls_last_minute, 3);
        let r =
            tokio::time::timeout(Duration::from_millis(50), g.acquire(Priority::Hot, 1.0)).await;
        assert!(r.is_err(), "fourth call within a minute should wait");
    }

    #[test]
    fn forecast_scales_linearly() {
        let now = DateTime::parse_from_rfc3339("2026-12-16T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let f = month_end_forecast(150_000.0, now);
        assert!((f - 310_000.0).abs() < 1.0, "{f}");
    }
}
