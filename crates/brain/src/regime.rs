//! Market-wide readings (`Body::Regime`), about once a minute: the SOL
//! trend, new pools, and how the tracked long-tail pools are doing. Each is
//! taken at one feature boundary from inputs available by then, and recorded
//! as an event, so live, replay and the engine all read the same numbers.

use std::sync::Arc;
use std::time::Duration;

use mb_contracts::{Body, Event, Source};
use mb_features::FeatureVector;
use mb_features::regime::{self, SolPrices};
use mb_store::Store;
use mb_types::{InstrumentId, Ts, known, now_us};
use tokio::sync::{broadcast, mpsc};

use crate::registry::Shared;

pub struct Ctx {
    pub vectors: broadcast::Receiver<Arc<Vec<FeatureVector>>>,
    pub reg: Shared,
    pub store: Store,
    pub emit: mpsc::Sender<Event>,
}

const EVERY: Duration = Duration::from_secs(60);
const HOUR_US: Ts = 3_600_000_000;
/// A boundary older than this is not current enough to describe the market.
const STALE_US: Ts = 120_000_000;
const USDT: &str = "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB";

/// SOL or a stablecoin.
fn plain(mint: &str) -> bool {
    mint == known::WSOL.to_string() || mint == known::USDC.to_string() || mint == USDT
}

/// A long-tail pool trades a token that isn't SOL or a stablecoin.
pub fn longtail(base: &str, quote: &str) -> bool {
    !(plain(base) && plain(quote))
}

pub async fn run(mut ctx: Ctx) {
    let mut latest: Option<Arc<Vec<FeatureVector>>> = None;
    let mut tick = tokio::time::interval(EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    tick.tick().await;
    loop {
        tokio::select! {
            r = ctx.vectors.recv() => match r {
                Ok(vs) => latest = Some(vs),
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return,
            },
            _ = tick.tick() => {
                let Some(vs) = latest.clone() else { continue };
                match reading(&ctx, &vs).await {
                    Ok(Some(ev)) => {
                        if ctx.emit.send(ev).await.is_err() {
                            return;
                        }
                    }
                    Ok(None) => {}
                    Err(e) => tracing::warn!(error = %e, "market reading failed"),
                }
            }
        }
    }
}

/// One reading from the latest boundary's vectors, or `None` when that
/// boundary is stale (the feature engine is behind or the brain is idle).
async fn reading(ctx: &Ctx, vs: &[FeatureVector]) -> anyhow::Result<Option<Event>> {
    let Some(b) = vs.first().map(|v| v.at) else {
        return Ok(None);
    };
    if now_us() - b > STALE_US {
        return Ok(None);
    }
    let is_longtail = {
        let reg = ctx.reg.inner.read().unwrap();
        let tails: std::collections::HashSet<InstrumentId> = reg
            .by_id
            .iter()
            .filter(|(_, p)| longtail(&p.base_mint, &p.quote_mint))
            .map(|(id, _)| *id)
            .collect();
        move |id: InstrumentId| tails.contains(&id)
    };
    let pools = regime::pool_figures(vs, is_longtail);
    let pg = &ctx.store.pg;
    let sol = known::WSOL.to_string();
    let price = |at: Ts| mb_store::regime::price_at(pg, &sol, at, b);
    let prices = SolPrices {
        now: price(b).await?,
        hour_ago: price(b - HOUR_US).await?,
        day_ago: price(b - 24 * HOUR_US).await?,
    };
    let new = mb_store::regime::new_pools(pg, b, HOUR_US).await?;
    let r = regime::reading(pools, prices, Some(new));
    tracing::debug!(at = b, ?r, "market reading");
    Ok(Some(Event {
        seq: 0,
        event_time: b,
        available_at: now_us(),
        source: Source::Derived,
        instrument: None,
        evidence: None,
        body: Body::Regime(r),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_tail_is_any_pool_with_a_token_that_isnt_sol_or_stable() {
        let sol = known::WSOL.to_string();
        let usdc = known::USDC.to_string();
        assert!(longtail("Tok3nMint", &sol));
        assert!(longtail(&sol, "Tok3nMint")); // stored SOL-first
        assert!(!longtail(&sol, &usdc));
        assert!(!longtail(&usdc, USDT));
    }
}
