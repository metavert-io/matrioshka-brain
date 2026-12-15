//! CoinGecko trade stream (OnchainTrade, G2) for a few hot pools. Each
//! message costs 0.1 credit, so the pool count is small and the stream pauses
//! when its daily share is spent.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::Utc;
use mb_contracts::{Body, Event, Side, Source, Trade};
use mb_perceive::batch::StreamBatcher;
use mb_perceive::coingecko::ws::{self, CREDIT_PER_MESSAGE, Channel, WsOut};
use mb_perceive::coingecko::{CoinGecko, NETWORK, parse};
use mb_perceive::governor::Priority;
use mb_service::Status;
use mb_store::Store;
use mb_types::now_us;
use tokio::sync::{mpsc, watch};

use crate::registry::Shared;
use crate::universe::event;

/// How much of the trade stream the brain may use.
pub struct StreamLimits {
    /// Hot pools to subscribe.
    pub pools: usize,
    /// The stream's own daily credit share.
    pub daily_credits: f64,
    /// Pools clients are watching on `/stream`, followed first.
    pub watched: mb_service::Watched,
    /// At most this many watched pools.
    pub watched_max: usize,
}

pub async fn run(
    cg: CoinGecko,
    store: Store,
    reg: Shared,
    emit: mpsc::Sender<Event>,
    status: Arc<RwLock<Status>>,
    limits: StreamLimits,
    mut shutdown: watch::Receiver<bool>,
) {
    let StreamLimits {
        pools: pools_n,
        daily_credits,
        watched,
        watched_max,
    } = limits;
    let (ptx, prx) = watch::channel::<Vec<String>>(vec![]);
    let (otx, mut orx) = mpsc::channel(8192);
    let ch = Channel {
        name: "OnchainTrade",
        code: "G2",
        extra: Default::default(),
    };
    let mut children = crate::tasks::Children::default();
    children.spawn(ws::run(
        cg.ws_url().to_string(),
        cg.key().to_string(),
        ch,
        prx,
        otx,
    ));
    let mut batcher = StreamBatcher::new(
        store.evidence.clone(),
        "coingecko_ws",
        "coingecko:OnchainTrade",
    );
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    let midnight = Utc::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc();
    let mut ws_today = store
        .credits_since_like("coingecko", "ws:%", midnight)
        .await
        .unwrap_or(0.0);
    let mut day = Utc::now().date_naive();
    let mut unbilled = 0u32;
    let mut traded: Vec<String> = vec![];
    let mut ticks = 0u64;
    status.write().unwrap().feed("coingecko_ws", 120.0);
    loop {
        tokio::select! {
            _ = shutdown.changed() => {
                batcher.finish().await;
                return;
            }
            _ = tick.tick() => {
                if Utc::now().date_naive() != day { day = Utc::now().date_naive(); ws_today = 0.0; }
                if unbilled > 0 {
                    let c = unbilled as f32 * CREDIT_PER_MESSAGE as f32;
                    let _ = store.credit(Utc::now(), "coingecko", "ws:OnchainTrade", "hot", c, Some(200), None).await;
                    unbilled = 0;
                }
                batcher.close_stale(now_us());
                if ticks.is_multiple_of(6) {
                    traded = policy_pools(&store, &reg).await;
                }
                ticks += 1;
                // The stream stops at its own daily share or when the shared
                // budget has no room left, whichever comes first.
                let over = ws_today >= daily_credits || !cg.gov.allows(Priority::Hot, 1.0);
                let want: Vec<String> = if over {
                    vec![]
                } else {
                    let watched: Vec<String> = watched.pools().into_iter().filter(|a| reg.id_of(a).is_some()).collect();
                    let hot: Vec<String> = reg.tier("hot").into_iter().take(pools_n).map(|p| p.address).collect();
                    let v = stream_pools(&traded, &watched, &hot, watched_max);
                    v.into_iter().map(|a| format!("{NETWORK}:{a}")).collect()
                };
                if *ptx.borrow() != want {
                    let _ = ptx.send(want.clone());
                }
                let mut s = status.write().unwrap();
                if over { s.set_feed("coingecko_ws", "budget", format!("daily budget reached ({ws_today:.0} credits on the stream)")); }
                else if want.is_empty() { s.set_feed("coingecko_ws", "idle", "no pools"); }
                else { s.set_detail("coingecko_ws", format!("OnchainTrade: {} pools, {ws_today:.0}/{daily_credits:.0} credits today", want.len())); }
            }
            m = orx.recv() => {
                let Some(m) = m else { return };
                match m {
                    WsOut::Connected => status.write().unwrap().set_feed("coingecko_ws", "up", "OnchainTrade"),
                    WsOut::Disconnected { reason } => status.write().unwrap().set_feed("coingecko_ws", "down", reason),
                    WsOut::Data { raw, json, received_at } => {
                        ws_today += CREDIT_PER_MESSAGE;
                        unbilled += 1;
                        cg.gov.spend(CREDIT_PER_MESSAGE, true);
                        let ev = batcher.push(raw.as_bytes(), received_at);
                        // Unsubscribe at once when the budget runs out, not at the next tick.
                        if (ws_today >= daily_credits || !cg.gov.allows(Priority::Hot, 1.0)) && !ptx.borrow().is_empty() {
                            let _ = ptx.send(vec![]);
                            batcher.flush();
                        }
                        let Some(pa) = json["pa"].as_str() else { continue };
                        let Some(id) = reg.id_of(pa) else { continue };
                        let (Some(tx), Some(base)) = (json["tx"].as_str(), parse::num(&json["to"])) else { continue };
                        let trade = Trade {
                            id: parse::trade_id(tx, base),
                            side: if json["ty"].as_str() == Some("b") { Side::Buy } else { Side::Sell },
                            base_amount: base,
                            quote_amount: parse::num(&json["toq"]).unwrap_or(0.0),
                            price_usd: parse::num(&json["pu"]),
                            volume_usd: parse::num(&json["vo"]),
                            trader: json["txf"].as_str().and_then(|s| s.parse().ok()),
                            block: json["bn"].as_u64(),
                        };
                        let t = json["t"].as_i64().map(|ms| ms * 1000).unwrap_or(received_at);
                        let _ = emit.send(event(Source::CoinGeckoWs, Some(id), t, received_at, Some(ev), Body::Trade(trade))).await;
                        status.write().unwrap().feed_event("coingecko_ws", received_at);
                    }
                }
            }
        }
    }
}

/// Pools paper policies trade: where they hold positions, then the pools
/// active policies name. Trade-by-trade flow is worth most there.
/// The pools to stream trades for: pools paper policies trade first (open
/// positions, then active policies' own pools), then watched pools, up to
/// `watched_max` together; then the hot share. Sorted, for a stable
/// subscription.
fn stream_pools(
    traded: &[String],
    watched: &[String],
    hot: &[String],
    watched_max: usize,
) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for a in traded.iter().chain(watched) {
        if v.len() >= watched_max {
            break;
        }
        if !v.contains(a) {
            v.push(a.clone());
        }
    }
    for a in hot {
        if !v.contains(a) {
            v.push(a.clone());
        }
    }
    v.sort();
    v
}

async fn policy_pools(store: &Store, reg: &Shared) -> Vec<String> {
    let mut ids: Vec<u32> = vec![];
    if let Ok(v) = mb_store::exec::open_positions(&store.pg).await {
        ids.extend(
            v.iter()
                .filter_map(|(i, _)| i["instrument"].as_u64().map(|x| x as u32)),
        );
    }
    if let Ok(w) = mb_store::exec::wanted(&store.pg).await {
        for (_, body) in w.iter().filter(|(s, _)| s == "active") {
            ids.extend(
                body["instruments"]["ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|i| i.as_u64().map(|x| x as u32)),
            );
        }
    }
    let mut out: Vec<String> = vec![];
    for id in ids {
        if let Some(a) = reg.pool_of(mb_types::InstrumentId(id))
            && !out.contains(&a)
        {
            out.push(a);
        }
    }
    out
}

#[cfg(test)]
mod stream_tests {
    use super::stream_pools;

    fn v(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|x| x.to_string()).collect()
    }

    /// Acceptance 7: when the watched share is full, pools a policy trades
    /// keep their stream and watched pools give way.
    #[test]
    fn pools_policies_trade_come_first() {
        let got = stream_pools(
            &v(&["p1", "p2"]),
            &v(&["w1", "w2", "p1"]),
            &v(&["h1", "p2"]),
            3,
        );
        assert_eq!(got, v(&["h1", "p1", "p2", "w1"]));
        // A full share of traded pools leaves no watched ones.
        let got = stream_pools(&v(&["p1", "p2", "p3"]), &v(&["w1"]), &[], 3);
        assert_eq!(got, v(&["p1", "p2", "p3"]));
    }
}
