//! Writes a telemetry sample every 10 seconds for the observatory's charts.

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::Utc;
use mb_perceive::Governor;
use mb_service::Status;
use mb_store::Store;

pub async fn run(store: Store, status: Arc<RwLock<Status>>, gov: Arc<Governor>) {
    let period = 10.0;
    let mut tick = tokio::time::interval(Duration::from_secs(10));
    let mut prev_kind: BTreeMap<String, u64> = BTreeMap::new();
    let mut prev_events = 0u64;
    let mut prev_sent = 0u64;
    let mut prev_dropped = 0u64;
    loop {
        tick.tick().await;
        let s = status.read().unwrap().clone();
        let g = gov.stats();
        let mut v: Vec<(String, f64)> = vec![];
        v.push((
            "events.rate".into(),
            (s.recorder.events.saturating_sub(prev_events)) as f64 / period,
        ));
        for (k, n) in &s.recorder.by_kind {
            let p = prev_kind.get(k).copied().unwrap_or(0);
            v.push((
                format!("events.rate.{k}"),
                n.saturating_sub(p) as f64 / period,
            ));
        }
        v.push(("cg.spent_today".into(), g.spent_today));
        v.push(("cg.spent_today_ws".into(), g.spent_today_ws));
        v.push(("cg.calls_last_minute".into(), g.calls_last_minute as f64));
        v.push(("cg.daily_budget".into(), g.daily_budget));
        if let Some(u) = g.monthly_used {
            v.push(("cg.monthly_used".into(), u));
        }
        if let Some(f) = g.month_end_forecast {
            v.push(("cg.month_end_forecast".into(), f));
        }
        v.push((
            "engine.connected".into(),
            if s.engine.connected { 1.0 } else { 0.0 },
        ));
        v.push((
            "engine.sent_rate".into(),
            s.engine.sent.saturating_sub(prev_sent) as f64 / period,
        ));
        v.push((
            "engine.dropped".into(),
            s.engine.dropped.saturating_sub(prev_dropped) as f64,
        ));
        v.push(("engine.queue_len".into(), s.engine.queue_len as f64));
        if let Some(st) = &s.engine.stats {
            v.push(("engine.latency_us.p50".into(), st.latency_us.p50 as f64));
            v.push(("engine.latency_us.p99".into(), st.latency_us.p99 as f64));
            v.push(("engine.latency_us.p999".into(), st.latency_us.p999 as f64));
            v.push((
                "engine.latency_stream_us.p50".into(),
                st.latency_stream_us.p50 as f64,
            ));
            v.push((
                "engine.latency_stream_us.p99".into(),
                st.latency_stream_us.p99 as f64,
            ));
            v.push((
                "engine.latency_stream_us.p999".into(),
                st.latency_stream_us.p999 as f64,
            ));
            v.push(("engine.apply_ns.p50".into(), st.apply_ns.p50 as f64));
            v.push(("engine.apply_ns.p99".into(), st.apply_ns.p99 as f64));
            v.push(("engine.live_instruments".into(), st.live_instruments as f64));
            v.push((
                "engine.stale_instruments".into(),
                st.stale_instruments as f64,
            ));
        }
        v.push(("db.queue".into(), s.recorder.db_queue as f64));
        v.push(("universe.hot".into(), s.universe.hot as f64));
        v.push(("universe.tracked".into(), s.universe.tracked as f64));
        for (name, f) in &s.feeds {
            v.push((
                format!("feed.up.{name}"),
                if f.state == "up" { 1.0 } else { 0.0 },
            ));
        }
        if let Err(e) = store.telemetry(Utc::now(), &v).await {
            tracing::warn!(error = %e, "telemetry write failed");
        }
        prev_kind = s.recorder.by_kind.clone();
        prev_events = s.recorder.events;
        prev_sent = s.engine.sent;
        prev_dropped = s.engine.dropped;
    }
}
