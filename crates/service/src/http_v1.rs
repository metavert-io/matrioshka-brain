//! `/api/v1`: the client data API over HTTP and WebSocket.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use mb_contracts::Event;
use mb_features::FeatureVector;
use mb_types::InstrumentId;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;

use crate::v1::{Who, parse_pools};
use crate::{Service, ServiceError};

type R = Result<Json<Value>, ServiceError>;

fn bearer(h: &HeaderMap) -> Option<&str> {
    h.get("authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

/// Requests per second by caller: public callers per address, clients by name.
#[derive(Clone, Default)]
pub struct Limiter {
    windows: Arc<Mutex<HashMap<String, (Instant, u32)>>>,
}

impl Limiter {
    fn allow(&self, key: &str, per_sec: u32) -> bool {
        let mut w = self.windows.lock().unwrap();
        if w.len() > 50_000 {
            w.retain(|_, (t, _)| t.elapsed().as_secs() < 2);
        }
        let e = w.entry(key.to_string()).or_insert((Instant::now(), 0));
        if e.0.elapsed().as_secs_f64() >= 1.0 {
            *e = (Instant::now(), 0);
        }
        e.1 += 1;
        e.1 <= per_sec
    }
}

pub const PUBLIC_RPS: u32 = 10;
pub const CLIENT_RPS: u32 = 50;

async fn limit(State((svc, lim)): State<(Service, Limiter)>, req: Request, next: Next) -> Response {
    let who = svc.who(bearer(req.headers())).await;
    let (key, rps) = match &who {
        Who::Owner => (None, 0),
        Who::Client(c) => (Some(format!("c:{}", c.name)), CLIENT_RPS),
        Who::Public => {
            // The caller as every per-visitor limit counts it: the proxy the
            // brain trusts (MB_TRUST_PROXY: Fly's header on Fly; the last
            // X-Forwarded-For entry when set to `forwarded`, as behind
            // tailscale serve), else the peer.
            let peer = req
                .extensions()
                .get::<ConnectInfo<SocketAddr>>()
                .map(|c| c.0.ip());
            (
                Some(format!("p:{}", caller_ip(req.headers(), peer))),
                PUBLIC_RPS,
            )
        }
    };
    let (key, rps) = crate::community::dev::v1_rate(&svc, req.headers(), &who, key, rps).await;
    if let Some(k) = key
        && !lim.allow(&k, rps)
    {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "error": format!("rate limit: {rps} requests a second") })),
        )
            .into_response();
    }
    let mut req = req;
    req.extensions_mut().insert(who);
    next.run(req).await
}

pub fn router(svc: Service) -> Router {
    let lim = Limiter::default();
    Router::new()
        .route("/universe", get(universe))
        .route("/bars", get(bars))
        .route("/pools/{a}/bars", get(pool_bars))
        .route("/trades", get(trades))
        .route("/pools/{a}/trades", get(pool_trades))
        .route("/holders", get(holders))
        .route("/pools/{a}/features", get(features))
        .route("/pools/{a}/features/series", get(feature_series))
        .route("/features/registry", get(registry))
        .route(
            "/interest",
            get(interest_list)
                .post(interest_add)
                .delete(interest_remove),
        )
        .route("/stream", get(stream))
        .route("/resolve", get(resolve))
        .merge(crate::community::dev::v1::routes())
        .layer(axum::middleware::from_fn_with_state(
            (svc.clone(), lim),
            limit,
        ))
        .layer(axum::middleware::from_fn_with_state(
            svc.clone(),
            crate::community::dev::v1_edge,
        ))
        .with_state(svc)
}

fn who(req_ext: &axum::http::Extensions) -> Who {
    req_ext.get::<Who>().cloned().unwrap_or(Who::Public)
}

#[derive(Deserialize)]
struct UniQ {
    tier: Option<String>,
}

async fn universe(State(s): State<Service>, Query(q): Query<UniQ>) -> R {
    Ok(Json(s.v1_universe(q.tier.as_deref()).await?))
}

#[derive(Deserialize)]
struct BarsQ {
    pools: Option<String>,
    tf: Option<String>,
    from: Option<String>,
    to: Option<String>,
}

async fn bars(State(s): State<Service>, Query(q): Query<BarsQ>) -> R {
    Ok(Json(
        s.v1_bars(
            q.pools.as_deref().unwrap_or(""),
            q.tf.as_deref().unwrap_or("1h"),
            q.from.as_deref(),
            q.to.as_deref(),
        )
        .await?,
    ))
}

async fn pool_bars(State(s): State<Service>, Path(a): Path<String>, Query(q): Query<BarsQ>) -> R {
    Ok(Json(
        s.v1_bars(
            &a,
            q.tf.as_deref().unwrap_or("1h"),
            q.from.as_deref(),
            q.to.as_deref(),
        )
        .await?,
    ))
}

#[derive(Deserialize)]
struct TradesQ {
    pools: Option<String>,
    since: Option<String>,
    limit: Option<i64>,
}

async fn trades(State(s): State<Service>, Query(q): Query<TradesQ>) -> R {
    Ok(Json(
        s.v1_trades(
            q.pools.as_deref().unwrap_or(""),
            q.since.as_deref(),
            q.limit,
        )
        .await?,
    ))
}

async fn pool_trades(
    State(s): State<Service>,
    Path(a): Path<String>,
    Query(q): Query<TradesQ>,
) -> R {
    Ok(Json(s.v1_trades(&a, q.since.as_deref(), q.limit).await?))
}

#[derive(Deserialize)]
struct HoldersQ {
    pools: Option<String>,
    mints: Option<String>,
}

async fn holders(State(s): State<Service>, Query(q): Query<HoldersQ>) -> R {
    Ok(Json(match q.mints.as_deref() {
        Some(m) if q.pools.is_none() => s.v1_holders_by_mint(m).await?,
        _ => s.v1_holders(q.pools.as_deref().unwrap_or("")).await?,
    }))
}

#[derive(Deserialize)]
struct AtQ {
    at: Option<String>,
}

async fn features(State(s): State<Service>, Path(a): Path<String>, Query(q): Query<AtQ>) -> R {
    Ok(Json(s.v1_features(&a, q.at.as_deref()).await?))
}

#[derive(Deserialize)]
struct SeriesQ {
    from: Option<String>,
    to: Option<String>,
    step: Option<i64>,
}

async fn feature_series(
    State(s): State<Service>,
    Path(a): Path<String>,
    Query(q): Query<SeriesQ>,
) -> R {
    Ok(Json(
        s.v1_feature_series(&a, q.from.as_deref(), q.to.as_deref(), q.step)
            .await?,
    ))
}

async fn registry(State(s): State<Service>) -> Json<Value> {
    Json(s.v1_feature_registry())
}

#[derive(Deserialize)]
struct ResolveQ {
    mint: String,
}

async fn resolve(
    State(s): State<Service>,
    ext: axum::http::Extensions,
    Query(q): Query<ResolveQ>,
) -> R {
    Ok(Json(s.resolve_mint(&who(&ext), &q.mint).await?))
}

#[derive(Deserialize)]
struct InterestBody {
    /// Pool addresses.
    #[serde(default)]
    pools: Vec<String>,
    /// Token mints: the brain picks each token's deepest pool.
    #[serde(default)]
    mints: Vec<String>,
    /// Seconds to keep watching (60 s to 7 days; default 1 day).
    ttl: Option<i64>,
}

async fn interest_add(
    State(s): State<Service>,
    ext: axum::http::Extensions,
    body: Result<Json<InterestBody>, axum::extract::rejection::JsonRejection>,
) -> R {
    let w = who(&ext);
    if w == Who::Public {
        return Err(ServiceError::Unauthorized);
    }
    let Json(b) = body.map_err(|e| ServiceError::BadRequest(e.body_text()))?;
    if b.mints.len() > 20 {
        return Err(ServiceError::BadRequest("at most 20 mints per call".into()));
    }
    let mut pools = b.pools;
    let mut resolved = vec![];
    for m in &b.mints {
        let r = s.resolve_mint(&w, m).await?;
        if let Some(p) = r["pool"].as_str() {
            pools.push(p.to_string());
        }
        resolved.push(r);
    }
    let mut out = s.interest_add(&w, &pools, b.ttl.unwrap_or(86_400)).await?;
    if !resolved.is_empty() {
        out["resolved"] = json!(resolved);
    }
    Ok(Json(out))
}

async fn interest_list(State(s): State<Service>, ext: axum::http::Extensions) -> R {
    Ok(Json(s.interest_list(&who(&ext)).await?))
}

#[derive(Deserialize)]
struct RemoveBody {
    pools: Vec<String>,
}

async fn interest_remove(
    State(s): State<Service>,
    ext: axum::http::Extensions,
    body: Result<Json<RemoveBody>, axum::extract::rejection::JsonRejection>,
) -> R {
    let w = who(&ext);
    if w == Who::Public {
        return Err(ServiceError::Unauthorized);
    }
    let Json(b) = body.map_err(|e| ServiceError::BadRequest(e.body_text()))?;
    Ok(Json(s.interest_remove(&w, &b.pools).await?))
}

#[derive(Deserialize)]
struct StreamQ {
    /// Pools to follow (comma-separated); required.
    pools: Option<String>,
    /// Event kinds to include (default: trade,pool_reserves,pool_stats).
    kinds: Option<String>,
    /// Include feature vectors at each 10-second boundary (default true).
    features: Option<bool>,
}

/// One stream for every client: the brain's upstream feeds fan out here, so
/// no client opens its own provider connection.
async fn stream(
    State(s): State<Service>,
    ext: axum::http::Extensions,
    h: HeaderMap,
    Query(q): Query<StreamQ>,
    ws: WebSocketUpgrade,
) -> Result<Response, ServiceError> {
    let w = who(&ext);
    // Open streams are capped in all, per visitor and per key (community::fast::conns).
    let place = s
        .dev
        .stream_place(&s, &h)
        .await
        .map_err(ServiceError::OverBudget)?;
    let pools = parse_pools(q.pools.as_deref().unwrap_or(""))?;
    let rows: Vec<(String, i32)> =
        sqlx::query_as("SELECT address, instrument_id FROM pools WHERE address = ANY($1)")
            .bind(&pools)
            .fetch_all(&s.store.pg)
            .await
            .map_err(|e| ServiceError::Internal(e.into()))?;
    if rows.is_empty() {
        return Err(ServiceError::NotFound(
            "none of those pools is tracked".into(),
        ));
    }
    let ids: HashMap<InstrumentId, String> = rows
        .into_iter()
        .map(|(a, i)| (InstrumentId(i as u32), a))
        .collect();
    let kinds: HashSet<String> = q
        .kinds
        .as_deref()
        .unwrap_or("trade,pool_reserves,pool_stats")
        .split(',')
        .map(|k| k.trim().to_string())
        .collect();
    let cap = match w {
        Who::Owner => 0,
        Who::Client(_) => 1000,
        Who::Public => 20,
    };
    // While connected, the pools count as watched: the brain's trade stream
    // subscribes to them (within its budget).
    let guard = s.watched.watch(ids.values().cloned().collect());
    let ev_rx = s.events.subscribe();
    let fv_rx = q
        .features
        .unwrap_or(true)
        .then(|| s.features.tx.subscribe());
    Ok(ws.on_upgrade(move |sock| async move {
        pump(sock, ev_rx, fv_rx, ids, kinds, cap).await;
        drop(guard);
        drop(place);
    }))
}

async fn pump(
    mut sock: WebSocket,
    mut ev_rx: tokio::sync::broadcast::Receiver<Arc<Event>>,
    mut fv_rx: Option<tokio::sync::broadcast::Receiver<Arc<Vec<FeatureVector>>>>,
    ids: HashMap<InstrumentId, String>,
    kinds: HashSet<String>,
    per_sec_cap: u32,
) {
    let hello = json!({ "type": "hello", "pools": ids.values().collect::<Vec<_>>(),
                        "kinds": kinds, "registry": mb_features::registry::hash_hex() });
    if sock
        .send(Message::Text(hello.to_string().into()))
        .await
        .is_err()
    {
        return;
    }
    let mut window = tokio::time::Instant::now();
    let mut sent = 0u32;
    let mut skipped = 0u64;
    let mut hb = crate::community::fast::socket_guard::Heartbeat::start().await;
    loop {
        let msg = tokio::select! {
            r = ev_rx.recv() => match r {
                Ok(ev) => {
                    let Some(pool) = ev.instrument.and_then(|i| ids.get(&i)) else { continue };
                    if !kinds.contains(ev.body.kind()) {
                        continue;
                    }
                    if per_sec_cap > 0 {
                        if window.elapsed().as_secs_f64() >= 1.0 {
                            window = tokio::time::Instant::now();
                            sent = 0;
                        }
                        if sent >= per_sec_cap {
                            skipped += 1;
                            continue;
                        }
                        sent += 1;
                    }
                    event_message(pool, &ev, skipped)
                }
                Err(RecvError::Lagged(n)) => {
                    skipped += n;
                    json!({ "type": "lagged", "missed": n })
                }
                Err(RecvError::Closed) => return,
            },
            r = async {
                match fv_rx.as_mut() {
                    Some(rx) => rx.recv().await,
                    None => std::future::pending().await,
                }
            } => match r {
                Ok(vs) => {
                    let mine: Vec<Value> = vs
                        .iter()
                        .filter_map(|v| {
                            let pool = ids.get(&v.instrument)?;
                            let mut j = crate::features::to_json(v);
                            j["pool"] = json!(pool);
                            Some(j)
                        })
                        .collect();
                    if mine.is_empty() {
                        continue;
                    }
                    json!({ "type": "features", "vectors": mine })
                }
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return,
            },
            // Read what the client sends, so a Close (or a dropped connection)
            // ends the stream and releases its pools at once, and Pings are
            // answered (the library queues the Pong and flushes it on the
            // next read). Anything else from the client is ignored; a client
            // that stops answering the stream's pings is let go.
            r = sock.recv() => match r {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(_)) => { hb.heard(); continue; }
            },
            _ = hb.due() => if hb.ping(&mut sock).await { continue } else { return },
        };
        // A client too slow to take what it asked for is let go.
        if !crate::community::fast::socket_guard::send(
            &mut sock,
            Message::Text(msg.to_string().into()),
        )
        .await
        {
            return;
        }
    }
}

/// One event as the stream sends it, through the community edition's name
/// filter as `/api/events` sends it (threat model TM-47 e).
fn event_message(pool: &str, ev: &Event, skipped: u64) -> Value {
    crate::community::names::scrubbed(
        json!({ "type": "event", "pool": pool, "kind": ev.body.kind(), "event": ev, "skipped": skipped }),
    )
}

/// The caller's address as every per-visitor limit counts it (see
/// `community::relay`): the trusted proxy's word, else the connection's.
fn caller_ip(h: &HeaderMap, peer: Option<std::net::IpAddr>) -> String {
    crate::community::relay::client_ip_with(h, peer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caller_ip_ignores_what_the_client_sends() {
        let h = HeaderMap::new();
        let peer: std::net::IpAddr = "10.0.0.9".parse().unwrap();
        assert_eq!(caller_ip(&h, Some(peer)), "10.0.0.9");
        // An IPv6 caller counts as its /64.
        let v6: std::net::IpAddr = "2001:db8:1:2:3:4:5:6".parse().unwrap();
        assert_eq!(caller_ip(&h, Some(v6)), "2001:db8:1:2::/64");
    }

    /// TM-47 e: a pool's symbol on `/api/v1/stream` passes the name filter
    /// as on `/api/events`.
    #[test]
    fn stream_events_pass_the_name_filter() {
        use mb_contracts::{Body, InstrumentDef, InstrumentInfo, Source};
        let key = |s: &str| s.parse::<mb_types::Pubkey>().unwrap();
        let pool = "uGJxymSRLaYrFMk2PKM4x9Q2oCFmYt3cKaQDvtcjwBU";
        let ev = |symbol: &str| Event {
            seq: 1,
            event_time: 1_796_267_699_000_000,
            available_at: 1_796_267_699_000_000,
            source: Source::Derived,
            instrument: Some(InstrumentId(7)),
            evidence: None,
            body: Body::Instrument(InstrumentInfo {
                def: InstrumentDef {
                    id: InstrumentId(7),
                    pool: key(pool),
                    base_mint: key("As3rxG4S3zAfWiKfxdJmZNP2YERkif94yio9MZ7Jpump"),
                    quote_mint: key("So11111111111111111111111111111111111111112"),
                    base_decimals: 6,
                    quote_decimals: 9,
                    dex: "pumpswap".into(),
                    symbol: symbol.into(),
                },
                created_at: None,
                tier: "hot".into(),
            }),
        };
        let hidden = crate::community::names::HIDDEN;
        for bad in ["HITLER", "claim.xyz", "\u{202E}FAG"] {
            let m = event_message(pool, &ev(bad), 0);
            assert_eq!(
                m["event"]["body"]["Instrument"]["def"]["symbol"], hidden,
                "{m}"
            );
            assert!(!m.to_string().contains(bad), "{m}");
        }
        let m = event_message(pool, &ev("JELLY"), 3);
        assert_eq!(
            m["event"]["body"]["Instrument"]["def"]["symbol"], "JELLY",
            "{m}"
        );
        assert_eq!(
            (m["pool"].as_str(), m["skipped"].as_u64()),
            (Some(pool), Some(3))
        );
    }
}
