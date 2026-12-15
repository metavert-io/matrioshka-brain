//! A hostile actor: a sandwich bot. Installed as the proxy's
//! [`SendHook`], it sees each of our transactions before the node does.
//! When one buys in a PumpSwap pool, the bot buys in the same pool first
//! (landed before ours is forwarded), then, once ours has landed, sells
//! everything it bought. Our buy pays the higher price; if that breaks our
//! slippage limit, our transaction fails on chain instead.
//!
//! The bot sends straight to the chain, not through the proxy.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, anyhow};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use mb_venue_check::harness::EngineView;
use mb_venue_check::pumpswap::ix;
use solana_address::Address;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::proxy::SendHook;
use crate::rpc::{Landing, Rpc, parse_wire};
use crate::trader::{Mirror, PoolCtx, Trader};

/// The PumpSwap pool a transaction buys in, if it does.
pub fn victim_buy(tx: &[u8]) -> Option<Address> {
    let tx = parse_wire(tx)?;
    let keys = &tx.message.account_keys;
    tx.message.instructions.iter().find_map(|i| {
        let prog = keys.get(i.program_id_index as usize)?;
        let disc = i.data.get(..8)?;
        let is_buy = disc == ix::BUY_DISCRIMINATOR || disc == ix::BUY_EXACT_QUOTE_IN_DISCRIMINATOR;
        (*prog == ix::PROGRAM_ID && is_buy)
            .then(|| keys.get(*i.accounts.first()? as usize).copied())
            .flatten()
    })
}

/// One sandwich, as it happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sandwich {
    pub pool: Address,
    pub victim: String,
    pub front: String,
    pub back: Option<String>,
    /// Quote the bot spent in front and received behind.
    pub spent: u64,
    pub received: u64,
    /// Whether the victim's transaction landed successfully.
    pub victim_succeeded: bool,
}

pub struct SandwichBot {
    trader: Trader,
    /// Quote (lamports, fees included) the front-run spends.
    pub front_spend: u64,
    log: Mutex<Vec<Sandwich>>,
    busy: Arc<Semaphore>,
    run: Mutex<Option<Run>>,
}

/// A sandwich in progress: its front-run landed, its back-run is due.
struct Run {
    ctx: PoolCtx,
    base: u64,
    front: String,
    _permit: OwnedSemaphorePermit,
}

impl SandwichBot {
    /// A bot trading from its own key on `chain`, funded in each pool it
    /// will attack with enough wrapped SOL for many front-runs.
    pub async fn new(
        chain: Rpc,
        label: &str,
        front_spend: u64,
        pools: &[Address],
    ) -> Result<Arc<Self>> {
        let trader = Trader::new(label, chain.clone(), chain.clone());
        for p in pools {
            let ctx = PoolCtx::load(&chain, *p).await?;
            trader.fund(&ctx, front_spend.saturating_mul(20)).await?;
        }
        Ok(Arc::new(Self {
            trader,
            front_spend,
            log: Mutex::new(Vec::new()),
            busy: Arc::new(Semaphore::new(1)),
            run: Mutex::new(None),
        }))
    }

    pub fn sandwiches(&self) -> Vec<Sandwich> {
        self.log.lock().unwrap().clone()
    }

    /// The bot's fee-aware view of a pool, as our trader would build it.
    async fn view(&self, ctx: &PoolCtx) -> Result<EngineView> {
        let mut m = Mirror::new()?;
        m.sync(&self.trader.chain, ctx).await?;
        Ok(m.view(&ctx.pool))
    }

    async fn front(&self, pool: Address) -> Result<(PoolCtx, u64, String)> {
        let chain = &self.trader.chain;
        let ctx = PoolCtx::load(chain, pool).await?;
        let view = self.view(&ctx).await?;
        let before = self.trader.balances(&ctx).await?;
        let (bh, _) = chain.latest_blockhash().await?;
        let tx = self.trader.buy_tx(&ctx, &view, self.front_spend, 1, bh);
        let sig = chain.send(&tx).await?;
        match chain.confirm(&sig, Duration::from_secs(20)).await? {
            Landing::Landed { err: None, .. } => {}
            other => return Err(anyhow!("front-run did not land: {other:?}")),
        }
        let after = self.trader.balances(&ctx).await?;
        Ok((ctx, after.base - before.base, sig))
    }

    async fn back(&self, ctx: &PoolCtx, base: u64, victim: &str) -> Result<(String, u64, bool)> {
        let chain = &self.trader.chain;
        let landed = chain.confirm(victim, Duration::from_secs(20)).await?;
        let view = self.view(ctx).await?;
        let before = self.trader.balances(ctx).await?;
        let (bh, _) = chain.latest_blockhash().await?;
        let tx = self.trader.sell_tx(ctx, &view, base, 0, bh);
        let sig = chain.send(&tx).await?;
        match chain.confirm(&sig, Duration::from_secs(20)).await? {
            Landing::Landed { err: None, .. } => {}
            other => return Err(anyhow!("back-run did not land: {other:?}")),
        }
        let after = self.trader.balances(ctx).await?;
        Ok((sig, after.quote - before.quote, landed.succeeded()))
    }

    /// Waits until the sandwich around the last held transaction is done.
    pub async fn settled(&self) {
        let _ = self.busy.acquire().await;
    }
}

impl SendHook for Arc<SandwichBot> {
    fn before(&self, tx: Vec<u8>) -> BoxFuture<'static, bool> {
        let bot = self.clone();
        async move {
            let Some(pool) = victim_buy(&tx) else {
                return false;
            };
            // One sandwich at a time: the permit is held until `after` ends.
            let Ok(permit) = bot.busy.clone().acquire_owned().await else {
                return false;
            };
            match bot.front(pool).await {
                Ok((ctx, base, front)) => {
                    *bot.run.lock().unwrap() = Some(Run {
                        ctx,
                        base,
                        front,
                        _permit: permit,
                    });
                    true
                }
                Err(_) => false,
            }
        }
        .boxed()
    }

    fn after(&self, _tx: Vec<u8>, signature: String) -> BoxFuture<'static, ()> {
        let bot = self.clone();
        async move {
            let Some(run) = bot.run.lock().unwrap().take() else {
                return;
            };
            let (back, received, ok) = match bot.back(&run.ctx, run.base, &signature).await {
                Ok((s, r, ok)) => (Some(s), r, ok),
                Err(_) => (None, 0, false),
            };
            bot.log.lock().unwrap().push(Sandwich {
                pool: run.ctx.pool,
                victim: signature,
                front: run.front,
                back,
                spent: bot.front_spend,
                received,
                victim_succeeded: ok,
            });
            // `run` (and its permit) drops here.
        }
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rpc::wire;
    use mb_venue_check::pumpswap::ix::SwapAccounts;
    use solana_hash::Hash;
    use solana_keypair::Keypair;
    use solana_signer::Signer;
    use solana_transaction::Transaction;

    fn accounts(user: Address) -> SwapAccounts {
        let k = |i: u8| Address::new_from_array([i; 32]);
        SwapAccounts {
            pool: k(1),
            user,
            base_mint: k(3),
            quote_mint: ix::NATIVE_MINT,
            user_base_token_account: k(4),
            user_quote_token_account: k(5),
            pool_base_token_account: k(6),
            pool_quote_token_account: k(7),
            base_token_program: ix::TOKEN_PROGRAM_ID,
            quote_token_program: ix::TOKEN_PROGRAM_ID,
            protocol_fee_recipient: k(8),
            buyback_fee_recipient: k(9),
            coin_creator: k(10),
        }
    }

    /// Buys are victims, with their pool; sells and other programs aren't.
    #[test]
    fn finds_the_victims_pool() {
        let key = Keypair::new_from_array([2; 32]);
        let a = accounts(key.pubkey());
        let tx = |i| {
            wire(&Transaction::new_signed_with_payer(
                &[i],
                Some(&key.pubkey()),
                &[&key],
                Hash::new_from_array([1; 32]),
            ))
        };
        let pool = Address::new_from_array([1; 32]);
        assert_eq!(
            victim_buy(&tx(ix::buy_exact_quote_in(&a, 5, 1, false, true))),
            Some(pool)
        );
        assert_eq!(victim_buy(&tx(ix::buy(&a, 5, 9, false, false))), Some(pool));
        assert_eq!(victim_buy(&tx(ix::sell(&a, 5, 1, true))), None);
        let mut other = ix::buy_exact_quote_in(&a, 5, 1, false, true);
        other.program_id = Address::new_from_array([42; 32]);
        assert_eq!(victim_buy(&tx(other)), None);
        assert_eq!(victim_buy(b"junk"), None);
    }
}
