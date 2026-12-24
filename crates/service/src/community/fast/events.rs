//! The developers' feed's events, in order (`community_fast_events`): each
//! stored with an id that only grows, then handed to every open feed
//! (`stream`). Kinds:
//!
//! - `graduation`: a coin graduated to PumpSwap (as it is stored);
//! - `verdict`: the brain's first checks of it (and again, `update:
//!   "first_minute"`, when its first minute's buyers come in later);
//! - `drain`: SOL leaving a watched pool (the moves watch's `drop` and
//!   `outflow` moves);
//! - `alert`: a live alert (a pool that lost most of its SOL within
//!   minutes), and a graduate that failed its first checks;
//! - `tags`: narrative tags (reserved for the narratives work);
//! - `ownership`: a graduate's ownership map at 15 minutes, an hour and six
//!   hours (`ownership::job`): its measures and largest entities.
//!
//! Every event carries its latency stamps (UNIX ms). Moves and alerts are
//! followed from their tables every [`TAIL_EVERY`], from where the last
//! pass left off (`community_cursors`). Events are kept [`KEEP_DAYS`] days.
//! Names go through the name filter; wallets are shortened.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use mb_store::community as cs;
use mb_store::community_fast::{self as store, VerdictRow};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::broadcast;

use super::verdict::{self, Stamps, shown_symbol};
use crate::Service;
use crate::community::ask::viral::short;
use crate::community::{Community, mind};

/// Every kind, in the order the docs list them.
pub const KINDS: [&str; 6] = [
    "graduation",
    "verdict",
    "drain",
    "alert",
    "tags",
    "ownership",
];
/// How often moves and alerts are followed.
pub const TAIL_EVERY: Duration = Duration::from_secs(2);
/// How long events are kept.
pub const KEEP_DAYS: i64 = 7;
/// Rows taken per pass.
const TAIL_BATCH: i64 = 200;
/// Events waiting for slow feeds in memory (a feed that falls this far
/// behind reads the rest from the table).
pub const HUB_CAPACITY: usize = 1024;

/// One event as the feed sends it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FeedEvent {
    pub id: i64,
    pub kind: String,
    pub at: DateTime<Utc>,
    pub pool: Option<String>,
    pub mint: Option<String>,
    pub body: Value,
}

impl FeedEvent {
    /// Its JSON: the body with `id`, `kind`, `at` (RFC 3339), `pool` and `mint`.
    pub fn data(&self) -> Value {
        let mut v = match &self.body {
            Value::Object(_) => self.body.clone(),
            b => json!({"value": b}),
        };
        v["id"] = json!(self.id);
        v["kind"] = json!(self.kind);
        v["at"] = json!(self.at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
        v["pool"] = json!(self.pool);
        v["mint"] = json!(self.mint);
        v
    }
}

impl From<store::Event> for FeedEvent {
    fn from(e: store::Event) -> FeedEvent {
        FeedEvent {
            id: e.id,
            kind: e.kind,
            at: e.at,
            pool: e.pool,
            mint: e.mint,
            body: e.body,
        }
    }
}

/// New events, to every open feed. Events are stored and handed out one at
/// a time (the second field), so ids are committed and broadcast in order
/// and a feed that skips ids it has sent never skips one committed later
/// (review REV-F5).
pub struct Hub(broadcast::Sender<Arc<FeedEvent>>, tokio::sync::Mutex<()>);

impl Default for Hub {
    fn default() -> Hub {
        Hub(broadcast::channel(HUB_CAPACITY).0, Default::default())
    }
}

impl Hub {
    pub fn subscribe(&self) -> broadcast::Receiver<Arc<FeedEvent>> {
        self.0.subscribe()
    }
}

/// Stores an event and hands it to the open feeds: its id, or `None` when
/// it was there already (or couldn't be stored, logged).
pub async fn publish(
    svc: &Service,
    c: &Community,
    kind: &str,
    reference: &str,
    pool: Option<&str>,
    mint: Option<&str>,
    body: Value,
) -> Option<i64> {
    let at = c.now();
    let _turn = c.fast.hub.1.lock().await;
    match store::insert_event(&svc.store.pg, kind, reference, at, pool, mint, &body).await {
        Ok(Some(id)) => {
            let _ = c.fast.hub.0.send(Arc::new(FeedEvent {
                id,
                kind: kind.to_string(),
                at,
                pool: pool.map(String::from),
                mint: mint.map(String::from),
                body,
            }));
            Some(id)
        }
        Ok(None) => None,
        Err(e) => {
            tracing::warn!(kind, error = %e, "fast: an event wasn't stored");
            None
        }
    }
}

/// A graduation's event, with its stamps so far.
pub async fn graduation(svc: &Service, c: &Community, pool: &str, st: &Stamps) {
    let pg = &svc.store.pg;
    let g = match cs::graduation(pg, pool).await {
        Ok(Some(g)) => g,
        Ok(None) => return,
        Err(e) => {
            tracing::warn!(pool, error = %e, "fast: the graduation wasn't read for the feed");
            return;
        }
    };
    let creator = store::creator_of(pg, pool).await.ok().flatten();
    let ms = |a: DateTime<Utc>, b: DateTime<Utc>| (b - a).num_milliseconds();
    let body = json!({
        "symbol": shown_symbol(g.symbol.as_deref()),
        "signature": g.signature,
        "graduated_at": g.graduated_at.to_rfc3339(),
        "sol_start": g.quote_raw / 1e9,
        "decimals": g.decimals,
        "creator": creator.as_deref().map(short),
        "latency": {
            "via": st.via.name(),
            "slot": st.slot,
            "chain_at": st.chain_at.timestamp_millis(),
            "received_at": st.received_at.timestamp_millis(),
            "stored_at": st.stored_at.timestamp_millis(),
            "ms": {"heard": ms(st.chain_at, st.received_at), "stored": ms(st.received_at, st.stored_at)},
        },
    });
    publish(svc, c, "graduation", pool, Some(pool), Some(&g.mint), body).await;
}

/// A verdict's event, and an alert when it failed.
pub async fn verdict(svc: &Service, c: &Community, v: &VerdictRow) {
    let body = verdict::view(v);
    publish(
        svc,
        c,
        "verdict",
        &v.pool,
        Some(&v.pool),
        Some(&v.mint),
        body.clone(),
    )
    .await;
    if !v.pass {
        let alert = json!({
            "alert": "verdict",
            "symbol": body["symbol"],
            "words": body["words"],
            "failed": v.failed,
            "latency": body["latency"],
        });
        publish(
            svc,
            c,
            "alert",
            &format!("verdict:{}", v.pool),
            Some(&v.pool),
            Some(&v.mint),
            alert,
        )
        .await;
    }
}

/// A verdict's first minute, added after it was published.
pub async fn first_minute(svc: &Service, c: &Community, v: &VerdictRow) {
    let mut body = verdict::view(v);
    body["update"] = json!("first_minute");
    body["latency"]["first_minute_at"] = json!(v.first_minute_at.map(|t| t.timestamp_millis()));
    publish(
        svc,
        c,
        "verdict",
        &format!("{}:first_minute", v.pool),
        Some(&v.pool),
        Some(&v.mint),
        body,
    )
    .await;
}

const MOVES: &str = "fast.moves";
const ALERTS: &str = "fast.alerts";

/// One pass over the moves and alerts stored since the last: each `drop`
/// and `outflow` a `drain` event, each live alert an `alert`. The first pass
/// starts from now (history isn't replayed). How many events it made.
pub async fn tail(svc: &Service, c: &Community) -> anyhow::Result<usize> {
    let pg = &svc.store.pg;
    let own = crate::community::kept_out_pools_for(pg, Some(&c.cfg.mint)).await?;
    let (m0, a0) = match (cs::cursor(pg, MOVES).await?, cs::cursor(pg, ALERTS).await?) {
        (Some(m), Some(a)) => (m.parse().unwrap_or(0), a.parse().unwrap_or(0)),
        _ => {
            let (m, a) = store::latest_sources(pg).await?;
            cs::set_cursor(pg, MOVES, &m.to_string()).await?;
            cs::set_cursor(pg, ALERTS, &a.to_string()).await?;
            return Ok(0);
        }
    };
    let mut n = 0;
    let published = c.now();
    let drains = store::drains_after(pg, m0, TAIL_BATCH).await?;
    for d in &drains {
        if own.contains(&d.pool) {
            continue;
        }
        let sym = mind::symbol_of(d.name.as_deref());
        let name = verdict::coin_name(sym.as_deref(), &d.pool);
        let facts = json!({"sol": d.sol, "share": d.share, "before_sol": d.before_sol,
                           "after_sol": d.after_sol, "window_s": d.window_s});
        let body = json!({
            "symbol": shown_symbol(sym.as_deref()),
            "move": d.kind,
            "sol": d.sol,
            "share": d.share,
            "before_sol": d.before_sol,
            "after_sol": d.after_sol,
            "window_s": d.window_s,
            "slot": d.slot,
            "words": mind::move_words(&name, &d.kind, &facts),
            "latency": {"read_at": d.at.timestamp_millis(), "published_at": published.timestamp_millis(),
                        "ms": {"published": (published - d.at).num_milliseconds()}},
        });
        if publish(
            svc,
            c,
            "drain",
            &d.id.to_string(),
            Some(&d.pool),
            d.mint.as_deref(),
            body,
        )
        .await
        .is_some()
        {
            n += 1;
        }
    }
    if let Some(last) = drains.last() {
        cs::set_cursor(pg, MOVES, &last.id.to_string()).await?;
    }
    let alerts = store::alerts_after(pg, a0, TAIL_BATCH).await?;
    for a in &alerts {
        if own.contains(&a.pool) {
            continue;
        }
        let body = json!({
            "alert": "drain",
            "symbol": shown_symbol(a.symbol.as_deref()),
            "words": a.words,
            "from_sol": a.from_sol,
            "to_sol": a.to_sol,
            "lost_pct": a.lost_pct,
            "window_s": a.window_s,
            "graduated": a.graduated,
            "slot": a.slot,
            "latency": {"read_at": a.at.timestamp_millis(), "published_at": published.timestamp_millis(),
                        "ms": {"published": (published - a.at).num_milliseconds()}},
        });
        if publish(
            svc,
            c,
            "alert",
            &format!("drain:{}", a.id),
            Some(&a.pool),
            a.mint.as_deref(),
            body,
        )
        .await
        .is_some()
        {
            n += 1;
        }
    }
    if let Some(last) = alerts.last() {
        cs::set_cursor(pg, ALERTS, &last.id.to_string()).await?;
    }
    Ok(n)
}

/// Follows moves and alerts every [`TAIL_EVERY`]; deletes events older
/// than [`KEEP_DAYS`] every hour.
pub fn start(svc: &Service, c: &Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(TAIL_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut pruned: Option<std::time::Instant> = None;
        loop {
            tick.tick().await;
            if let Err(e) = tail(&svc, &c).await {
                tracing::warn!(error = %e, "fast: following moves and alerts failed");
            }
            if pruned.is_none_or(|t| t.elapsed() >= Duration::from_secs(3600)) {
                pruned = Some(std::time::Instant::now());
                let before = c.now() - chrono::Duration::days(KEEP_DAYS);
                match store::prune_events(&svc.store.pg, before).await {
                    Ok(n) if n > 0 => tracing::info!(events = n, "fast: old feed events deleted"),
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %e, "fast: deleting old feed events failed"),
                }
            }
        }
    });
}
