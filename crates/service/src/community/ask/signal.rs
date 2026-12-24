//! The question signal: coins holders ask about
//! raise the brain's attention a bounded amount, through the attention
//! pass's `attention_extras` hook.
//!
//! - Only coins asked about by at least [`MIN_WALLETS`] distinct eligible
//!   wallets in the last 24 hours (a wallet whose share-based allowance that
//!   day was above zero and with at least `community.min_hold_to_watch`
//!   MATRIOSHKA staked: excluded wallets never count, nor testers without
//!   tokens, nor wallets that only hold), each wallet once per coin (its
//!   latest ask).
//! - Each wallet adds `community.ask.signal_weight`, fading linearly to
//!   nothing 24 hours after its ask; the sum is capped at
//!   `community.ask.signal_cap`.
//! - It only adds to a pool's attention score (with the reason recorded in
//!   the attention log): it never touches checks, screening verdicts, votes
//!   or policies, and a pool that failed its checks stays out as before.
//!   MATRIOSHKA's own pools never get it.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};

use crate::settings::Settings;

/// Wallets that must ask about a coin before it counts.
pub const MIN_WALLETS: usize = 2;
/// How long an ask counts, fading.
pub const WINDOW: Duration = Duration::hours(24);

/// A coin's boost and the reason the attention log records.
#[derive(Clone, Debug, PartialEq)]
pub struct Boost {
    pub score: f64,
    pub wallets: usize,
    pub reason: String,
}

/// The boosts from asks: each wallet's latest ask per pool (`asked`), the
/// weight and cap. Pure, for the tests.
pub fn boosts(
    asked: &[(String, DateTime<Utc>)],
    now: DateTime<Utc>,
    weight: f64,
    cap: f64,
) -> HashMap<String, Boost> {
    let mut by: HashMap<&str, Vec<DateTime<Utc>>> = HashMap::new();
    for (pool, at) in asked {
        by.entry(pool.as_str()).or_default().push(*at);
    }
    let span = WINDOW.num_seconds() as f64;
    let (weight, cap) = (weight.clamp(0.0, 1.0), cap.clamp(0.0, 2.0));
    by.into_iter()
        .filter(|(_, v)| v.len() >= MIN_WALLETS)
        .filter_map(|(pool, v)| {
            let fade: f64 = v
                .iter()
                .map(|t| (1.0 - (now - *t).num_seconds().max(0) as f64 / span).clamp(0.0, 1.0))
                .sum();
            let score = (weight * fade).min(cap);
            (score > 0.0).then(|| {
                (
                    pool.to_string(),
                    Boost {
                        score,
                        wallets: v.len(),
                        reason: format!("holders asked about it ({} wallets in 24 h)", v.len()),
                    },
                )
            })
        })
        .collect()
}

/// The boosts now, from the stored asks (the attention pass's hook).
pub async fn current(
    pg: &sqlx::PgPool,
    st: &Settings,
    kept_out: &[String],
    now: DateTime<Utc>,
) -> anyhow::Result<HashMap<String, Boost>> {
    let weight = st.f64("community.ask.signal_weight");
    let cap = st.f64("community.ask.signal_cap");
    if !(weight.is_finite() && cap.is_finite()) || weight <= 0.0 || cap <= 0.0 {
        return Ok(HashMap::new());
    }
    // Only wallets that stake count (held tokens can be passed from wallet
    // to wallet; staked ones are locked).
    let min_staked = st.f64("community.min_hold_to_watch").max(0.0);
    let asked =
        mb_store::community_ask::asked_pools(pg, now - WINDOW, kept_out, min_staked).await?;
    Ok(boosts(&asked, now, weight, cap))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn the_boost_is_bounded_and_fades() {
        let now = Utc.with_ymd_and_hms(2026, 12, 19, 12, 0, 0).unwrap();
        let ago = |h: i64| now - Duration::hours(h);
        // One wallet: nothing.
        let b = boosts(&[("a".into(), ago(0))], now, 0.25, 1.0);
        assert!(b.is_empty());
        // Two wallets just now: 0.5.
        let b = boosts(
            &[("a".into(), ago(0)), ("a".into(), ago(0))],
            now,
            0.25,
            1.0,
        );
        assert!((b["a"].score - 0.5).abs() < 1e-9);
        assert_eq!(b["a"].reason, "holders asked about it (2 wallets in 24 h)");
        // Twelve hours on, half as much.
        let b = boosts(
            &[("a".into(), ago(12)), ("a".into(), ago(12))],
            now,
            0.25,
            1.0,
        );
        assert!((b["a"].score - 0.25).abs() < 1e-9);
        // A day on: gone.
        let b = boosts(
            &[("a".into(), ago(24)), ("a".into(), ago(25))],
            now,
            0.25,
            1.0,
        );
        assert!(b.is_empty());
        // A hundred wallets: never past the cap.
        let many: Vec<(String, DateTime<Utc>)> = (0..100).map(|_| ("a".into(), ago(0))).collect();
        assert_eq!(boosts(&many, now, 0.25, 1.0)["a"].score, 1.0);
        // Settings out of range are held to theirs.
        assert_eq!(boosts(&many, now, 5.0, 9.0)["a"].score, 2.0);
    }
}
