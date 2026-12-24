//! `GET /api/v1/feed`: the brain's events for
//! bots as they happen, over Server-Sent Events (`mb-feed/1`):
//! graduations, verdicts, drains and alerts (`events::KINDS`), each with
//! its latency stamps. Needs a developer key (a wallet with MATRIOSHKA
//! staked, decision B), a partner key or the owner's token.
//!
//! - First `hello` (the kinds followed, where it resumed from), then each
//!   event as `id: <n>`, `event: <kind>`, `data: <json>`.
//! - Resume: `Last-Event-ID` (a browser's EventSource sends it by itself
//!   when it reconnects) or `?after=<id>` sends what came after it first, at
//!   most `community.fast.backlog` events; with more, `more` says so and
//!   the stream ends, so the client reconnects for the rest. Events older
//!   than the feed keeps (7 days) are reported as a `gap`.
//! - Caps (`conns`): open streams in all, per address and per key. A
//!   comment line every [`KEEP_ALIVE`] keeps proxies from closing it and
//!   finds a client that went away; a client that can't keep up with its
//!   bounded buffer ([`BUFFER`] events) is let go. The key is checked again
//!   every [`RECHECK`]: revoked or no longer staked, the stream ends
//!   (`closed`).

use std::collections::HashSet;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use mb_store::community_fast as store;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;

use super::Config;
use super::conns::{self, Conn, Holder};
use super::events::{FeedEvent, KEEP_DAYS, KINDS};
use crate::Service;

pub const FORMAT: &str = "mb-feed/1";
/// Events waiting to be sent to one client at most.
pub const BUFFER: usize = 256;
/// How often a quiet stream sends a comment line.
pub const KEEP_ALIVE: Duration = Duration::from_secs(15);
/// How often the key is checked again.
pub const RECHECK: Duration = Duration::from_secs(300);
/// How long a client waits before reconnecting (the `retry` field).
pub const RETRY: Duration = Duration::from_secs(3);

#[derive(Deserialize)]
pub struct FeedQ {
    kinds: Option<String>,
    after: Option<String>,
}

fn refuse(status: StatusCode, code: &str, error: String) -> Response {
    let mut r = (status, Json(json!({"error": error, "code": code}))).into_response();
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

/// The kinds asked for (every one by default).
pub fn kinds_of(q: Option<&str>) -> Result<Vec<String>, String> {
    let Some(q) = q.map(str::trim).filter(|q| !q.is_empty()) else {
        return Ok(KINDS.iter().map(|k| k.to_string()).collect());
    };
    let mut out: Vec<String> = vec![];
    for k in q.split(',').map(str::trim).filter(|k| !k.is_empty()) {
        if !KINDS.contains(&k) {
            return Err(format!(
                "unknown kind {:?}; the kinds are {}",
                crate::community::ask::clean(k, 30),
                KINDS.join(", ")
            ));
        }
        if !out.iter().any(|x| x == k) {
            out.push(k.to_string());
        }
    }
    Ok(out)
}

/// Where to resume: `?after=`, else `Last-Event-ID` (`None`: from now).
pub fn after_of(q: Option<&str>, h: &HeaderMap) -> Result<Option<i64>, String> {
    let raw = q.map(String::from).or_else(|| {
        h.get("last-event-id")
            .and_then(|v| v.to_str().ok())
            .map(String::from)
    });
    match raw.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => s
            .parse::<i64>()
            .ok()
            .filter(|n| *n >= 0)
            .map(Some)
            .ok_or_else(|| "after (or Last-Event-ID) must be an event id".to_string()),
    }
}

fn sse(e: &FeedEvent) -> SseEvent {
    SseEvent::default()
        .id(e.id.to_string())
        .event(e.kind.clone())
        .data(e.data().to_string())
}

fn note(event: &str, v: Value) -> SseEvent {
    SseEvent::default().event(event).data(v.to_string())
}

/// The handler.
pub async fn feed(State(svc): State<Service>, Query(q): Query<FeedQ>, h: HeaderMap) -> Response {
    let Some(c) = svc.dev.community() else {
        return refuse(
            StatusCode::NOT_FOUND,
            "off",
            "The feed is off on this brain.".into(),
        );
    };
    let who = conns::holder(&svc, &h).await;
    if matches!(who, Holder::Visitor(_)) {
        return refuse(
            StatusCode::UNAUTHORIZED,
            "key_needed",
            if crate::community::site::has_token() {
                crate::community::site::tok(
                    "The feed needs a developer key (Authorization: Bearer mbd_…) from a wallet with MATRIOSHKA staked; make one on the Developers page.",
                )
            } else {
                "The feed needs a developer key (Authorization: Bearer mbd_…); the copy's owner makes one on the Developers page.".into()
            },
        );
    }
    let kinds = match kinds_of(q.kinds.as_deref()) {
        Ok(k) => k,
        Err(e) => return refuse(StatusCode::BAD_REQUEST, "bad_request", e),
    };
    let after = match after_of(q.after.as_deref(), &h) {
        Ok(a) => a,
        Err(e) => return refuse(StatusCode::BAD_REQUEST, "bad_request", e),
    };
    let cs = svc.dev.conns();
    let limits = cs.limits(&svc).await;
    let place = match cs.open(&who, &limits) {
        Ok(p) => p,
        Err(r) => return refuse(StatusCode::TOO_MANY_REQUESTS, "streams", r.words(&limits)),
    };
    let backlog = Config::load(&svc.store.pg).await.backlog;
    // Subscribed before the backlog is read, so nothing falls between them.
    let rx = c.fast.hub.subscribe();
    let (tx, out) = mpsc::channel::<SseEvent>(BUFFER);
    tokio::spawn(run(Run {
        svc: svc.clone(),
        headers: h,
        kinds,
        after,
        backlog,
        rx,
        tx,
        place,
    }));
    let s = futures_util::stream::unfold(out, |mut out| async move {
        let e = out.recv().await?;
        Some((Ok::<_, Infallible>(e), out))
    });
    let mut r = Sse::new(s)
        .keep_alive(KeepAlive::new().interval(KEEP_ALIVE))
        .into_response();
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r.headers_mut()
        .insert("x-accel-buffering", HeaderValue::from_static("no"));
    r
}

struct Run {
    svc: Service,
    headers: HeaderMap,
    kinds: Vec<String>,
    after: Option<i64>,
    backlog: i64,
    rx: tokio::sync::broadcast::Receiver<Arc<FeedEvent>>,
    tx: mpsc::Sender<SseEvent>,
    place: Conn,
}

/// Why a stream ended early.
enum End {
    /// The client went away or couldn't keep up.
    Gone,
    /// More to catch up on than one connection sends: reconnect.
    More(i64),
}

/// Hands an event to the client's buffer; a full buffer (a client that
/// can't keep up) ends the stream.
fn push(tx: &mpsc::Sender<SseEvent>, e: SseEvent) -> Result<(), End> {
    tx.try_send(e).map_err(|_| End::Gone)
}

/// The longest a catch-up waits for room in the client's buffer.
pub const SEND_MAX: Duration = Duration::from_secs(10);

/// Hands a caught-up event to the client's buffer, waiting for room (a
/// catch-up is longer than the buffer: review REV-F3); a client that takes
/// none for [`SEND_MAX`] ends the stream.
async fn feed_out(tx: &mpsc::Sender<SseEvent>, e: SseEvent) -> Result<(), End> {
    feed_within(tx, e, SEND_MAX).await
}

async fn feed_within(tx: &mpsc::Sender<SseEvent>, e: SseEvent, d: Duration) -> Result<(), End> {
    match tokio::time::timeout(d, tx.send(e)).await {
        Ok(Ok(())) => Ok(()),
        _ => Err(End::Gone),
    }
}

/// Sends the stored events after `last` (of the kinds asked), at most
/// `limit`: the last id sent.
async fn catch_up(
    svc: &Service,
    tx: &mpsc::Sender<SseEvent>,
    kinds: &[String],
    mut last: i64,
    limit: i64,
) -> Result<i64, End> {
    let mut sent = 0i64;
    loop {
        let page = (limit - sent).min(200);
        if page <= 0 {
            return Err(End::More(last));
        }
        let rows = match store::events_after(&svc.store.pg, last, kinds, page).await {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(error = %e, "fast: the feed's backlog wasn't read");
                return Ok(last);
            }
        };
        let n = rows.len() as i64;
        for r in rows {
            let e = FeedEvent::from(r);
            last = e.id;
            feed_out(tx, sse(&e)).await?;
            sent += 1;
        }
        if n < page {
            return Ok(last);
        }
    }
}

/// The id a stream counts as sent at connect: the one it resumes after,
/// else the newest event then (a client from now that falls behind
/// catches up from there, never from the first event kept: REV-F4).
fn start_from(after: Option<i64>, newest: Option<i64>) -> i64 {
    after.or(newest).unwrap_or(0)
}

async fn run(mut x: Run) {
    let _place = &x.place;
    let pg = &x.svc.store.pg;
    let (oldest, newest) = store::event_ids(pg).await.unwrap_or((None, None));
    let hello = SseEvent::default().event("hello").retry(RETRY).data(
        json!({"format": FORMAT, "kinds": x.kinds, "after": x.after, "latest": newest,
                   "keeps_days": KEEP_DAYS})
        .to_string(),
    );
    if push(&x.tx, hello).is_err() {
        return;
    }
    // From now: from the newest event at connect, so falling behind later
    // catches up from there, never from the first event kept (REV-F4).
    let mut last: Option<i64> = Some(start_from(x.after, newest));
    // A backlog of 0: no catch-up, the live events only (REV-F7).
    let catch = x.backlog > 0;
    if let Some(after) = x.after.filter(|_| catch) {
        if oldest.is_some_and(|o| o > after + 1) {
            let _ = push(
                &x.tx,
                note(
                    "gap",
                    json!({"after": after, "oldest": oldest,
                           "words": format!("Events from before id {} are no longer kept (the feed keeps {KEEP_DAYS} days).", oldest.unwrap_or(0))}),
                ),
            );
        }
        match catch_up(&x.svc, &x.tx, &x.kinds, after, x.backlog).await {
            Ok(l) => last = Some(l),
            Err(End::More(l)) => {
                let _ = feed_out(
                    &x.tx,
                    note(
                        "more",
                        json!({"after": l, "words": "More events to catch up on: reconnect with this id as Last-Event-ID."}),
                    ),
                )
                .await;
                return;
            }
            Err(End::Gone) => return,
        }
    }
    let kinds: HashSet<String> = x.kinds.iter().cloned().collect();
    let mut recheck = tokio::time::interval(RECHECK);
    recheck.tick().await;
    loop {
        tokio::select! {
            r = x.rx.recv() => match r {
                Ok(e) => {
                    if last.is_some_and(|l| e.id <= l) || !kinds.contains(&e.kind) {
                        continue;
                    }
                    last = Some(e.id);
                    if push(&x.tx, sse(&e)).is_err() {
                        return;
                    }
                }
                Err(RecvError::Lagged(_)) if !catch => continue,
                Err(RecvError::Lagged(_)) => {
                    // Fell behind in memory: the rest from the table, from
                    // the last event this client was sent.
                    let from = last.unwrap_or(0);
                    match catch_up(&x.svc, &x.tx, &x.kinds, from, x.backlog).await {
                        Ok(l) => last = Some(l),
                        Err(End::More(l)) => {
                            let _ = feed_out(&x.tx, note("more", json!({"after": l, "words": "More events to catch up on: reconnect with this id as Last-Event-ID."}))).await;
                            return;
                        }
                        Err(End::Gone) => return,
                    }
                }
                Err(RecvError::Closed) => return,
            },
            _ = x.tx.closed() => return,
            _ = recheck.tick() => {
                if matches!(conns::holder(&x.svc, &x.headers).await, Holder::Visitor(_)) {
                    let _ = push(&x.tx, note("closed", json!({"words": "This key no longer opens the feed: it was revoked, or its wallet no longer has the stake."})));
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_checked() {
        assert_eq!(kinds_of(None).unwrap().len(), 6);
        assert_eq!(
            kinds_of(Some(" verdict,graduation ,verdict")).unwrap(),
            vec!["verdict", "graduation"]
        );
        assert!(
            kinds_of(Some("verdict,<b>"))
                .unwrap_err()
                .contains("unknown kind")
        );
    }

    #[test]
    fn a_client_that_cant_keep_up_is_let_go() {
        let (tx, mut rx) = mpsc::channel::<SseEvent>(2);
        assert!(push(&tx, note("a", json!({}))).is_ok());
        assert!(push(&tx, note("b", json!({}))).is_ok());
        assert!(
            matches!(push(&tx, note("c", json!({}))), Err(End::Gone)),
            "a full buffer ends the stream"
        );
        rx.close();
        assert!(matches!(push(&tx, note("d", json!({}))), Err(End::Gone)));
    }

    /// A catch-up waits for room in the client's buffer instead of ending
    /// the stream when it fills (REV-F3); a client that takes nothing is
    /// still let go.
    #[tokio::test]
    async fn a_catch_up_waits_for_room_in_the_buffer() {
        let (tx, mut rx) = mpsc::channel::<SseEvent>(2);
        let reader = tokio::spawn(async move {
            let mut n = 0;
            while rx.recv().await.is_some() {
                n += 1;
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            n
        });
        for i in 0..20 {
            assert!(feed_out(&tx, note("e", json!({"i": i}))).await.is_ok());
        }
        drop(tx);
        assert_eq!(reader.await.unwrap(), 20);
        let (tx, _rx) = mpsc::channel::<SseEvent>(1);
        let d = Duration::from_millis(50);
        assert!(feed_within(&tx, note("a", json!({})), d).await.is_ok());
        assert!(matches!(
            feed_within(&tx, note("b", json!({})), d).await,
            Err(End::Gone)
        ));
    }

    #[test]
    fn a_stream_from_now_starts_at_the_newest_event() {
        assert_eq!(start_from(None, Some(900)), 900, "from now");
        assert_eq!(start_from(Some(42), Some(900)), 42, "resumed");
        assert_eq!(start_from(None, None), 0, "nothing kept yet");
    }

    #[test]
    fn resuming_reads_the_query_then_the_header() {
        let mut h = HeaderMap::new();
        assert_eq!(after_of(None, &h), Ok(None));
        h.insert("last-event-id", HeaderValue::from_static("42"));
        assert_eq!(after_of(None, &h), Ok(Some(42)));
        assert_eq!(after_of(Some("7"), &h), Ok(Some(7)));
        assert!(after_of(Some("-1"), &h).is_err());
        assert!(after_of(Some("x"), &h).is_err());
    }
}
