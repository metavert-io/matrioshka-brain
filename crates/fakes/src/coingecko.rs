//! A fake CoinGecko: the REST API (any path; discovery lists the pools it
//! was given, trades what it was given if anything, everything else is an
//! empty list) and the stream (accepts,
//! sends a ping every 5 s, delivers nothing). Paths asked for are counted.
//!
//! Venue endpoints (Phase 5): the DEX list; a token's pools (the given
//! pools of that token, else [`fixtures::synthetic_token_pools`]); a DEX's
//! pools; and tokens/multi with each token's top pool.
//!
//! A pool's candles (`/pools/{a}/ohlcv/{tf}`) and trades (`/pools/{a}/trades`)
//! are what a test set for it ([`FakeCoinGecko::set_pool_ohlcv`],
//! [`FakeCoinGecko::set_pool_trades`]), else empty (trades: the given ones).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{OriginalUri, State};
use axum::response::IntoResponse;
use axum::routing::get;
use serde_json::{Value, json};

use crate::fixtures;

#[derive(Clone)]
struct Shared {
    pools: Value,
    trades: Option<Value>,
    calls: Arc<Mutex<Vec<String>>>,
    /// Token pools set by a test, by mint.
    token_pools: Arc<Mutex<HashMap<String, Vec<Value>>>>,
    /// Candles (`ohlcv_list` rows) and trades (JSON:API items) set by a
    /// test, by pool.
    pool_ohlcv: Arc<Mutex<HashMap<String, Vec<Value>>>>,
    pool_trades: Arc<Mutex<HashMap<String, Vec<Value>>>>,
}

pub struct FakeCoinGecko {
    /// REST base (stands for https://pro-api.coingecko.com/api/v3).
    pub url: String,
    /// Stream address.
    pub ws_url: String,
    sh: Shared,
    _server: crate::Server,
}

impl FakeCoinGecko {
    /// `pools`: a JSON:API pool list (as megafilter returns), the answer
    /// to discovery and to pools/multi.
    pub fn start(pools: Value) -> FakeCoinGecko {
        Self::start_with_trades(pools, None)
    }

    /// As [`start`](Self::start), and `trades` (a JSON:API trade list) is
    /// the answer to every trades request, page after page.
    pub fn start_with_trades(pools: Value, trades: Option<Value>) -> FakeCoinGecko {
        Self::start_on(pools, trades, std::net::Ipv4Addr::LOCALHOST.into())
    }

    /// As [`start_with_trades`](Self::start_with_trades), listening on
    /// `ip` (for `mb-fakes`). The URLs name 127.0.0.1 when `ip` is every
    /// interface.
    pub fn start_on(pools: Value, trades: Option<Value>, ip: std::net::IpAddr) -> FakeCoinGecko {
        let sh = Shared {
            pools,
            trades,
            calls: Default::default(),
            token_pools: Default::default(),
            pool_ohlcv: Default::default(),
            pool_trades: Default::default(),
        };
        let router = Router::new()
            .route("/key", get(key))
            .route("/stream", get(stream))
            .fallback(any)
            .with_state(sh.clone());
        let server = crate::serve_on(router, ip);
        FakeCoinGecko {
            url: format!("http://{}", server.local()),
            ws_url: format!("ws://{}/stream", server.local()),
            sh,
            _server: server,
        }
    }

    /// Paths asked for (query left out), in order.
    pub fn calls(&self) -> Vec<String> {
        self.sh.calls.lock().unwrap().clone()
    }

    /// A pool's candles from now on: `[unix_s, open, high, low, close,
    /// volume_usd]` rows, as `ohlcv_list` has them.
    pub fn set_pool_ohlcv(&self, pool: &str, rows: Vec<Value>) {
        self.sh
            .pool_ohlcv
            .lock()
            .unwrap()
            .insert(pool.to_string(), rows);
    }

    /// A pool's trades from now on (JSON:API trade items).
    pub fn set_pool_trades(&self, pool: &str, trades: Vec<Value>) {
        self.sh
            .pool_trades
            .lock()
            .unwrap()
            .insert(pool.to_string(), trades);
    }

    /// The pools listed for `mint` from now on (JSON:API pool objects).
    pub fn set_token_pools(&self, mint: &str, pools: Vec<Value>) {
        self.sh
            .token_pools
            .lock()
            .unwrap()
            .insert(mint.to_string(), pools);
    }
}

async fn key() -> impl IntoResponse {
    axum::Json(json!({
        "plan": "fake", "rate_limit_request_per_minute": 500,
        "monthly_call_credit": 500_000, "current_total_monthly_calls": 0,
        "current_remaining_monthly_calls": 500_000,
    }))
}

/// The DEXes the fake knows.
fn dexes() -> Value {
    let d = |id: &str, name: &str| json!({"id": id, "type": "dex", "attributes": {"name": name}});
    json!({"data": [
        d("raydium", "Raydium"),
        d("orca", "Orca"),
        d("pumpswap", "PumpSwap"),
        d("meteora-damm-v2", "Meteora DAMM V2"),
        d("pump-fun", "Pump.fun"),
    ]})
}

impl Shared {
    /// The pools listed for `mint`: set by a test, else the given pools of
    /// that token, else synthetic ones.
    fn pools_of(&self, mint: &str) -> Vec<Value> {
        if let Some(p) = self.token_pools.lock().unwrap().get(mint) {
            return p.clone();
        }
        let given: Vec<Value> = self.pools["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| {
                p["relationships"]["base_token"]["data"]["id"].as_str()
                    == Some(&format!("solana_{mint}"))
            })
            .cloned()
            .collect();
        if given.is_empty() {
            fixtures::synthetic_token_pools(mint)
        } else {
            given
        }
    }

    fn with_tokens(&self, pools: Vec<Value>) -> Value {
        let mut mints: Vec<String> = vec![];
        for p in &pools {
            for k in ["base_token", "quote_token"] {
                if let Some(id) = p["relationships"][k]["data"]["id"].as_str() {
                    let m = id.trim_start_matches("solana_").to_string();
                    if !mints.contains(&m) {
                        mints.push(m);
                    }
                }
            }
        }
        let refs: Vec<&str> = mints.iter().map(String::as_str).collect();
        json!({"data": pools, "included": fixtures::token_items(&refs)})
    }
}

async fn any(State(sh): State<Shared>, OriginalUri(uri): OriginalUri) -> impl IntoResponse {
    let path = uri.path().to_string();
    sh.calls.lock().unwrap().push(path.clone());
    let first_page = uri.query().is_none_or(|q| {
        !q.split('&')
            .any(|kv| kv.starts_with("page=") && kv != "page=1")
    });
    let seg: Vec<&str> = path.trim_matches('/').split('/').collect();
    // /onchain/networks/solana/...
    let tail: &[&str] = if seg.len() > 3 && seg[0] == "onchain" && seg[1] == "networks" {
        &seg[3..]
    } else {
        &[]
    };
    match tail {
        ["dexes"] => return axum::Json(dexes()),
        ["dexes", dex, "pools"] => {
            let pools = if first_page {
                fixtures::synthetic_token_pools(&fixtures::address(&format!("dex/{dex}")))
                    .into_iter()
                    .map(|mut p| {
                        p["relationships"]["dex"]["data"]["id"] = json!(dex);
                        p
                    })
                    .collect()
            } else {
                vec![]
            };
            return axum::Json(sh.with_tokens(pools));
        }
        ["tokens", "multi", list] => {
            let mints: Vec<&str> = list.split(',').filter(|m| !m.is_empty()).collect();
            let mut data = vec![];
            let mut included = vec![];
            for m in &mints {
                let top = sh.pools_of(m).into_iter().next();
                let rel = match &top {
                    Some(p) => json!([{"id": p["id"], "type": "pool"}]),
                    None => json!([]),
                };
                data.push(json!({
                    "id": format!("solana_{m}"),
                    "type": "token",
                    "attributes": {
                        "address": m, "symbol": "SYN", "name": "Synthetic", "decimals": 6,
                        "total_reserve_in_usd": "240000", "volume_usd": {"h24": "555000"},
                    },
                    "relationships": {"top_pools": {"data": rel}},
                }));
                included.extend(top);
            }
            return axum::Json(json!({"data": data, "included": included}));
        }
        ["pools", pool, "ohlcv", _] => {
            let rows = sh
                .pool_ohlcv
                .lock()
                .unwrap()
                .get(*pool)
                .cloned()
                .unwrap_or_default();
            return axum::Json(json!({"data": {"attributes": {"ohlcv_list": rows}}}));
        }
        ["pools", pool, "trades"] => {
            if let Some(t) = sh.pool_trades.lock().unwrap().get(*pool).cloned() {
                return axum::Json(json!({"data": t}));
            }
        }
        ["tokens", mint, "pools"] => {
            let pools = if first_page {
                sh.pools_of(mint)
            } else {
                vec![]
            };
            return axum::Json(sh.with_tokens(pools));
        }
        _ => {}
    }
    let lists_pools = path.ends_with("/megafilter")
        || path.ends_with("/trending_pools")
        || path.contains("/pools/multi/");
    if lists_pools && first_page {
        axum::Json(sh.pools.clone())
    } else if let (Some(t), true) = (&sh.trades, path.contains("/trades")) {
        axum::Json(t.clone())
    } else {
        axum::Json(json!({ "data": [], "included": [] }))
    }
}

async fn stream(up: WebSocketUpgrade) -> impl IntoResponse {
    up.on_upgrade(conn)
}

async fn conn(mut sock: WebSocket) {
    let mut ping = tokio::time::interval(std::time::Duration::from_secs(5));
    loop {
        tokio::select! {
            m = sock.recv() => match m {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                _ => {}
            },
            _ = ping.tick() => {
                if sock.send(Message::Ping(Vec::new().into())).await.is_err() {
                    return;
                }
            }
        }
    }
}
