//! How fast the brain's verdicts came today, stage by stage (the speed
//! section): from the block's time on Solana to the brain hearing of it
//! (`heard`), from hearing to the checks done (`checked`: the migration and
//! mint read, then the checks' reads in parallel), and from the checks to
//! the verdict stored and sent (`published`); p50 and p95 since 00:00 UTC,
//! with the targets (p50 under 2 s, p95 under 5 s graduation to verdict)
//! and how many verdicts came by the socket and by the poll. On the Brain
//! Cam's status (`chain.speed` in the feed).

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use mb_store::community_fast::{self as store, Speed};
use serde_json::{Value, json};

use crate::Service;
use crate::community::Community;

/// The targets, graduation to verdict (milliseconds).
pub const TARGET_P50_MS: i64 = 2000;
pub const TARGET_P95_MS: i64 = 5000;

fn ms(v: Option<f64>) -> Value {
    v.map_or(Value::Null, |x| json!(x.max(0.0).round() as i64))
}

/// [`Speed`] as JSON: each stage's p50 and p95 (milliseconds) and the total.
pub fn json_of(s: &Speed) -> Value {
    json!({
        "verdicts": s.n,
        "socket": s.socket,
        "poll": s.poll,
        "stages": [
            {"stage": "heard", "words": "Solana to the brain", "p50_ms": ms(s.heard_p50), "p95_ms": ms(s.heard_p95)},
            {"stage": "checked", "words": "reading and checking", "p50_ms": ms(s.checked_p50), "p95_ms": ms(s.checked_p95)},
            {"stage": "published", "words": "publishing", "p50_ms": ms(s.published_p50), "p95_ms": ms(s.published_p95)},
        ],
        "total": {"p50_ms": ms(s.total_p50), "p95_ms": ms(s.total_p95)},
        "target": {"p50_ms": TARGET_P50_MS, "p95_ms": TARGET_P95_MS},
    })
}

/// The Brain Cam feed's hook (`chain.speed`): today's speed and the
/// socket's state. Never an error: what can't be read is left out (null).
pub async fn mind(
    svc: &Service,
    c: &Community,
    now: DateTime<Utc>,
    ours: &HashSet<String>,
) -> Value {
    let day = now
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc())
        .unwrap_or(now);
    let kept: Vec<String> = ours.iter().cloned().collect();
    let today = match store::speed(&svc.store.pg, day, &kept).await {
        Ok(s) => json_of(&s),
        Err(e) => {
            tracing::warn!(error = %e, "fast: today's speed wasn't read");
            Value::Null
        }
    };
    let s = &c.fast.socket;
    json!({
        "today": today,
        "socket": s.state(),
        "subscribed_since": s.since(),
        "note": "Solana gives block times in whole seconds, so the first stage can read up to a second long.",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_come_in_whole_milliseconds() {
        let s = Speed {
            n: 3,
            socket: 2,
            poll: 1,
            heard_p50: Some(812.4),
            heard_p95: Some(1500.0),
            checked_p50: Some(640.0),
            checked_p95: Some(-3.0),
            published_p50: Some(9.6),
            published_p95: None,
            total_p50: Some(1462.0),
            total_p95: Some(4100.2),
        };
        let v = json_of(&s);
        assert_eq!(v["verdicts"], 3);
        assert_eq!(v["stages"][0]["p50_ms"], 812);
        assert_eq!(v["stages"][1]["p95_ms"], 0, "never below zero");
        assert_eq!(v["stages"][2]["p95_ms"], Value::Null);
        assert_eq!(v["total"]["p95_ms"], 4100);
        assert_eq!(v["target"]["p50_ms"], 2000);
        let none = json_of(&Speed::default());
        assert_eq!(none["total"]["p50_ms"], Value::Null);
    }
}
