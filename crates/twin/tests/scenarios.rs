//! The twin's scenarios: real PumpSwap transactions on a local Surfpool
//! chain holding mainnet's state, through the fault-injecting proxy.
//!
//! They need the Surfpool binary, so they are `#[ignore]`d in the default
//! run. Run them with:
//!
//! ```sh
//! cargo test -p mb-twin --test scenarios -- --ignored --test-threads=1 --skip fork_
//! HELIUS_API_KEY=<key> \
//!   cargo test -p mb-twin --test scenarios -- --ignored --exact fork_swap_lands_and_matches_litesvm
//! ```
//!
//! (`MB_TWIN_SURFPOOL` points at the binary if it isn't on `PATH` or in
//! `~/.local/bin`.) Each scenario starts its own chain from the committed
//! fixtures: offline, no key, the same state every run. `fork_*` scenarios
//! fork mainnet instead and also need `HELIUS_API_KEY` (in the
//! environment) or `MB_TWIN_FORK_URL`; the fork reads mainnet and never
//! sends to it.

use std::sync::Arc;
use std::time::Duration;

use mb_engine::amm;
use mb_twin::market::{MarketDriver, ReservesPoint};
use mb_twin::proxy::{self, Faults, Kind, ProxyHandle, Rate};
use mb_twin::rpc::{Landing, Rpc, RpcError};
use mb_twin::sandwich::SandwichBot;
use mb_twin::trader::{Balances, Mirror, PoolCtx, Trader};
use mb_twin::validator::{Source, Validator};
use mb_venue_check::fixtures::{self, AccountsFile};
use mb_venue_check::harness::{Observed, agree};
use solana_address::Address;

const SOL: u64 = 1_000_000_000;
const SPEND: u64 = SOL / 10;

struct Env {
    v: Validator,
    proxy: ProxyHandle,
    me: Trader,
    ctx: PoolCtx,
    mirror: Mirror,
}

/// The first fixture pool (an ordinary canonical pool with a coin
/// creator).
fn pool() -> Address {
    AccountsFile::load(&fixtures::dir()).unwrap().pools[0]
        .parse()
        .unwrap()
}

async fn env_with(source: Source, faults: Faults) -> Env {
    let v = Validator::start(source).await.expect("surfpool");
    let proxy = proxy::start(&v.rpc_url, Some(v.ws_url.clone()), faults, 0)
        .await
        .unwrap();
    let me = Trader::new("us", Rpc::new(proxy.url()), v.rpc.clone());
    let ctx = PoolCtx::load(&v.rpc, pool()).await.unwrap();
    me.fund(&ctx, 50 * SOL).await.unwrap();
    let mirror = Mirror::new().unwrap();
    Env {
        v,
        proxy,
        me,
        ctx,
        mirror,
    }
}

async fn env(faults: Faults) -> Env {
    env_with(Source::Fixtures, faults).await
}

impl Env {
    /// Our buy, signed with a blockhash read through the proxy, and the
    /// LiteSVM result of the same buy on the chain's current state.
    async fn buy(
        &mut self,
        spend: u64,
        min_out: u64,
    ) -> (solana_transaction::Transaction, Observed) {
        self.mirror.sync(&self.v.rpc, &self.ctx).await.unwrap();
        let view = self.mirror.view(&self.ctx.pool);
        let (bh, _) = self.me.rpc.latest_blockhash().await.unwrap();
        let tx = self.me.buy_tx(&self.ctx, &view, spend, min_out, bh);
        let expect = self
            .mirror
            .buy(&self.ctx.pool, spend)
            .expect("LiteSVM fills it");
        // The engine's math agrees with the program on this state too.
        agree(&view, amm_buy(&view, spend), &expect).unwrap();
        (tx, expect)
    }

    async fn balances(&self) -> Balances {
        self.me.balances(&self.ctx).await.unwrap()
    }

    async fn vaults(&self) -> (u64, u64) {
        let s = &self.ctx.state;
        (
            self.v
                .rpc
                .token_amount(&s.pool_base_token_account)
                .await
                .unwrap(),
            self.v
                .rpc
                .token_amount(&s.pool_quote_token_account)
                .await
                .unwrap(),
        )
    }
}

fn amm_buy(v: &mb_venue_check::harness::EngineView, spend: u64) -> Option<amm::Swap> {
    amm::buy_exact_quote_in(
        spend,
        v.base_reserve,
        v.quote_vault,
        v.virtual_quote,
        v.fees,
    )
}

/// The chain moved exactly what LiteSVM moved.
fn assert_matches(before: Balances, after: Balances, vaults: (u64, u64), expect: &Observed) {
    assert_eq!(
        after.base as i128 - before.base as i128,
        expect.user_base_delta,
        "base"
    );
    assert_eq!(
        after.quote as i128 - before.quote as i128,
        expect.user_quote_delta,
        "quote"
    );
    assert_eq!(
        vaults,
        (expect.base_vault_after, expect.quote_vault_after),
        "vaults"
    );
}

const WAIT: Duration = Duration::from_secs(15);

/// A swap lands and every balance matches the LiteSVM math (and the
/// engine's) to the raw unit.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs surfpool"]
async fn swap_lands_and_matches_litesvm() {
    let mut e = env(Faults::default()).await;
    for spend in [SPEND, 3 * SPEND] {
        let before = e.balances().await;
        let (tx, expect) = e.buy(spend, 1).await;
        let sig = e.me.rpc.send(&tx).await.unwrap();
        let l = e.me.rpc.confirm(&sig, WAIT).await.unwrap();
        assert!(
            l.succeeded(),
            "{l:?}\n{}",
            e.v.rpc.logs(&sig).await.unwrap().join("\n")
        );
        assert_matches(before, e.balances().await, e.vaults().await, &expect);
    }
    // And a sell of what we bought.
    let held = e.balances().await;
    e.mirror.sync(&e.v.rpc, &e.ctx).await.unwrap();
    let view = e.mirror.view(&e.ctx.pool);
    let expect = e.mirror.sell(&e.ctx.pool, held.base).unwrap();
    let (bh, _) = e.me.rpc.latest_blockhash().await.unwrap();
    let sig =
        e.me.rpc
            .send(&e.me.sell_tx(&e.ctx, &view, held.base, 1, bh))
            .await
            .unwrap();
    assert!(e.me.rpc.confirm(&sig, WAIT).await.unwrap().succeeded());
    assert_matches(held, e.balances().await, e.vaults().await, &expect);
    assert!(e.proxy.log().is_empty());
}

/// A dropped send: the proxy says it was accepted, it never lands and
/// nothing moves; sent again (the same signed transaction), it lands once.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs surfpool"]
async fn dropped_send_then_retry() {
    let mut e = env(Faults {
        seed: 1,
        drop_send: Rate::First(1),
        ..Default::default()
    })
    .await;
    let before = e.balances().await;
    let (tx, expect) = e.buy(SPEND, 1).await;
    let sig = e.me.rpc.send(&tx).await.unwrap();
    assert_eq!(sig, tx.signatures[0].to_string());
    assert_eq!(
        e.me.rpc
            .confirm(&sig, Duration::from_secs(2))
            .await
            .unwrap(),
        Landing::Unknown
    );
    assert_eq!(
        e.v.rpc.status(&sig).await.unwrap(),
        Landing::Unknown,
        "never reached the chain"
    );
    assert_eq!(e.balances().await, before);
    assert_eq!(e.proxy.injected(Kind::DropSend), 1);
    let again = e.me.rpc.send(&tx).await.unwrap();
    assert_eq!(again, sig);
    assert!(e.me.rpc.confirm(&sig, WAIT).await.unwrap().succeeded());
    assert_matches(before, e.balances().await, e.vaults().await, &expect);
}

/// A delayed confirmation: the swap has landed on the chain, but through
/// the proxy its status is unknown until the delay has passed.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs surfpool"]
async fn delayed_confirmation() {
    let mut e = env(Faults {
        confirm_delay_ms: 2_500,
        ..Default::default()
    })
    .await;
    let before = e.balances().await;
    let (tx, expect) = e.buy(SPEND, 1).await;
    let sig = e.me.rpc.send(&tx).await.unwrap();
    assert!(
        e.v.rpc.confirm(&sig, WAIT).await.unwrap().succeeded(),
        "landed"
    );
    assert_eq!(
        e.me.rpc.status(&sig).await.unwrap(),
        Landing::Unknown,
        "hidden"
    );
    assert_eq!(e.proxy.injected(Kind::DelayConfirmation), 1);
    let t = std::time::Instant::now();
    assert!(e.me.rpc.confirm(&sig, WAIT).await.unwrap().succeeded());
    assert!(t.elapsed() >= Duration::from_millis(1_500));
    assert_matches(before, e.balances().await, e.vaults().await, &expect);
}

/// An expired blockhash: signed with the stale blockhash the proxy hands
/// out, the swap is refused and nothing moves; re-signed with a fresh one,
/// it lands.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs surfpool"]
async fn expired_blockhash_then_fresh() {
    let mut e = env(Faults {
        seed: 3,
        expire_blockhash: Rate::First(1),
        ..Default::default()
    })
    .await;
    let before = e.balances().await;
    let (tx, expect) = e.buy(SPEND, 1).await;
    assert_eq!(e.proxy.injected(Kind::ExpireBlockhash), 1);
    match e.me.rpc.send(&tx).await {
        Err(err) => {
            let r = err.downcast_ref::<RpcError>().expect("a node error");
            assert!(r.is_blockhash_not_found(), "{r:?}");
        }
        Ok(sig) => assert_eq!(
            e.me.rpc
                .confirm(&sig, Duration::from_secs(3))
                .await
                .unwrap(),
            Landing::Unknown,
            "an expired transaction never lands"
        ),
    }
    assert_eq!(e.balances().await, before);
    let tx = e.buy_again().await;
    let sig = e.me.rpc.send(&tx).await.unwrap();
    assert!(e.me.rpc.confirm(&sig, WAIT).await.unwrap().succeeded());
    assert_matches(before, e.balances().await, e.vaults().await, &expect);
}

impl Env {
    /// The same buy re-signed with a fresh blockhash (the state hasn't
    /// moved, so the earlier LiteSVM result still holds).
    async fn buy_again(&self) -> solana_transaction::Transaction {
        let mut m = Mirror::new().unwrap();
        m.sync(&self.v.rpc, &self.ctx).await.unwrap();
        let view = m.view(&self.ctx.pool);
        let (bh, _) = self.me.rpc.latest_blockhash().await.unwrap();
        self.me.buy_tx(&self.ctx, &view, SPEND, 1, bh)
    }
}

/// A sandwich within our slippage limit: the bot buys before us and sells
/// after; our buy still lands, with fewer tokens than the unsandwiched
/// price would give, and exactly what LiteSVM gives after the front-run.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs surfpool"]
async fn sandwich_within_slippage() {
    let mut e = env(Faults::default()).await;
    let bot = SandwichBot::new(e.v.rpc.clone(), "sandwich-small", SOL / 2, &[e.ctx.pool])
        .await
        .unwrap();
    let before = e.balances().await;
    let (_, clean) = e.buy(SPEND, 1).await; // the price without the bot
    let min_out = clean.user_base_delta as u64 * 95 / 100; // 5% slippage
    // Recompute against the chain (the mirror above moved by our buy).
    let mut m = Mirror::new().unwrap();
    m.sync(&e.v.rpc, &e.ctx).await.unwrap();
    let view = m.view(&e.ctx.pool);
    let (bh, _) = e.me.rpc.latest_blockhash().await.unwrap();
    let tx = e.me.buy_tx(&e.ctx, &view, SPEND, min_out, bh);
    e.proxy.set_hook(Some(Arc::new(bot.clone())));
    let sig = e.me.rpc.send(&tx).await.unwrap();
    assert!(e.me.rpc.confirm(&sig, WAIT).await.unwrap().succeeded());
    bot.settled().await;
    let s = bot.sandwiches();
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].victim, sig);
    assert!(s[0].victim_succeeded && s[0].back.is_some());
    let got = (e.balances().await.base - before.base) as i64;
    assert!(
        got < clean.user_base_delta as i64,
        "sandwiched: fewer tokens"
    );
    assert!(got as u64 >= min_out, "within the limit");
    let spent = before.quote - e.balances().await.quote;
    assert!(spent > 0 && spent <= SPEND, "spent {spent}");
    assert_eq!(e.proxy.injected(Kind::HoldSend), 1);
}

/// A sandwich beyond our slippage limit: the front-run moves the price
/// past it, our buy fails on chain (paying only its network fee), and we
/// keep our SOL.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs surfpool"]
async fn sandwich_beyond_slippage() {
    let mut e = env(Faults::default()).await;
    let bot = SandwichBot::new(e.v.rpc.clone(), "sandwich-large", 20 * SOL, &[e.ctx.pool])
        .await
        .unwrap();
    let before = e.balances().await;
    let (_, clean) = e.buy(SPEND, 1).await;
    let min_out = clean.user_base_delta as u64 * 99 / 100; // 1% slippage
    let mut m = Mirror::new().unwrap();
    m.sync(&e.v.rpc, &e.ctx).await.unwrap();
    let view = m.view(&e.ctx.pool);
    let (bh, _) = e.me.rpc.latest_blockhash().await.unwrap();
    let tx = e.me.buy_tx(&e.ctx, &view, SPEND, min_out, bh);
    e.proxy.set_hook(Some(Arc::new(bot.clone())));
    let sig = e.me.rpc.send(&tx).await.unwrap();
    match e.me.rpc.confirm(&sig, WAIT).await.unwrap() {
        Landing::Landed { err: Some(_), .. } => {}
        other => panic!("expected a failed swap, got {other:?}"),
    }
    bot.settled().await;
    let s = bot.sandwiches();
    assert_eq!(s.len(), 1);
    assert!(!s[0].victim_succeeded);
    assert_eq!(e.balances().await, before, "no tokens moved");
}

/// A cut stream: account notifications through the proxy stop when it
/// cuts the WebSocket; a new connection gets them again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs surfpool"]
async fn cut_stream_then_resubscribe() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    let e = env(Faults {
        cut_ws_after: Some(2),
        ..Default::default()
    })
    .await;
    let driver = MarketDriver::for_pool(e.v.rpc.clone(), e.ctx.pool)
        .await
        .unwrap();
    let (b0, q0) = e.vaults().await;
    let subscribe = |vault: Address| {
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "accountSubscribe",
            "params": [vault.to_string(), {"encoding": "base64", "commitment": "processed"}]})
        .to_string()
    };
    let vault = e.ctx.state.pool_quote_token_account;
    let mut step = 0u64;
    let mut notes = 0;
    let (mut ws, _) = tokio_tungstenite::connect_async(e.proxy.ws_url())
        .await
        .unwrap();
    ws.send(Message::Text(subscribe(vault).into()))
        .await
        .unwrap();
    let mut closed = false;
    while !closed {
        step += 1;
        driver
            .apply(&ReservesPoint {
                at_us: 0,
                base_raw: b0,
                quote_raw: q0 + step * 1_000,
                virtual_quote: None,
            })
            .await
            .unwrap();
        let deadline = tokio::time::sleep(Duration::from_secs(3));
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                _ = &mut deadline => break,
                m = ws.next() => match m {
                    Some(Ok(Message::Text(t))) if t.contains("accountNotification") => { notes += 1; break; }
                    Some(Ok(Message::Text(_))) | Some(Ok(Message::Ping(_))) | Some(Ok(Message::Pong(_))) => {}
                    _ => { closed = true; break; }
                }
            }
        }
        assert!(
            step < 10,
            "no cut after {step} updates ({notes} notifications)"
        );
    }
    assert_eq!(notes, 2);
    assert_eq!(e.proxy.injected(Kind::CutStream), 1);
    // Reconnect and resubscribe: updates flow again.
    let (mut ws, _) = tokio_tungstenite::connect_async(e.proxy.ws_url())
        .await
        .unwrap();
    ws.send(Message::Text(subscribe(vault).into()))
        .await
        .unwrap();
    let _ack = ws.next().await;
    driver
        .apply(&ReservesPoint {
            at_us: 0,
            base_raw: b0,
            quote_raw: q0,
            virtual_quote: None,
        })
        .await
        .unwrap();
    let m = tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .expect("a notification after reconnecting");
    assert!(matches!(m, Some(Ok(Message::Text(t))) if t.contains("accountNotification")));
    assert_eq!(e.proxy.ws_connects(), 2);
}

/// Stale reads: after the pool moves, a read through the proxy returns
/// the previous answer; the next one is fresh.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs surfpool"]
async fn stale_read() {
    let e = env(Faults {
        stale_reads: Rate::First(1),
        ..Default::default()
    })
    .await;
    let vault = e.ctx.state.pool_quote_token_account;
    let (b0, q0) = e.vaults().await;
    assert_eq!(e.me.rpc.token_amount(&vault).await.unwrap(), q0); // fresh (first)
    let driver = MarketDriver::for_pool(e.v.rpc.clone(), e.ctx.pool)
        .await
        .unwrap();
    driver
        .apply(&ReservesPoint {
            at_us: 0,
            base_raw: b0,
            quote_raw: q0 + 777,
            virtual_quote: None,
        })
        .await
        .unwrap();
    assert_eq!(e.me.rpc.token_amount(&vault).await.unwrap(), q0, "stale");
    assert_eq!(
        e.me.rpc.token_amount(&vault).await.unwrap(),
        q0 + 777,
        "fresh"
    );
    assert_eq!(e.proxy.injected(Kind::StaleRead), 1);
}

/// The recorded market: the pool follows a reserves path, and a swap after
/// each point fills at that point's price, exactly as LiteSVM says.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs surfpool"]
async fn recorded_market_moves_the_price_under_us() {
    let mut e = env(Faults::default()).await;
    let (b0, q0) = e.vaults().await;
    let path: Vec<ReservesPoint> = [(0, 1.0), (300_000, 1.05), (600_000, 0.9)]
        .iter()
        .map(|&(t, f)| ReservesPoint {
            at_us: t,
            base_raw: (b0 as f64 / f) as u64,
            quote_raw: (q0 as f64 * f) as u64,
            virtual_quote: None,
        })
        .collect();
    let driver = MarketDriver::for_pool(e.v.rpc.clone(), e.ctx.pool)
        .await
        .unwrap();
    let mut got = Vec::new();
    for p in &path {
        driver.apply(p).await.unwrap();
        assert_eq!(e.vaults().await, (p.base_raw, p.quote_raw));
        let before = e.balances().await;
        let (tx, expect) = e.buy(SPEND, 1).await;
        let sig = e.me.rpc.send(&tx).await.unwrap();
        assert!(e.me.rpc.confirm(&sig, WAIT).await.unwrap().succeeded());
        assert_matches(before, e.balances().await, e.vaults().await, &expect);
        got.push(expect.user_base_delta);
    }
    // Pricier at 1.05, cheaper at 0.9.
    assert!(got[1] < got[0] && got[2] > got[0], "{got:?}");
    // And `play` applies a path in time order.
    let mut seen = Vec::new();
    driver.play(&path, 10.0, |i, _| seen.push(i)).await.unwrap();
    assert_eq!(seen, vec![0, 1, 2]);
    assert_eq!(e.vaults().await, (path[2].base_raw, path[2].quote_raw));
}

/// Forked from mainnet: the same swap check on live state pulled on demand,
/// with the datasource behind a counting proxy so the RPC calls the fork
/// made are known. Needs `HELIUS_API_KEY` or `MB_TWIN_FORK_URL`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs surfpool and a mainnet RPC URL"]
async fn fork_swap_lands_and_matches_litesvm() {
    let url = match (
        std::env::var("MB_TWIN_FORK_URL"),
        std::env::var("HELIUS_API_KEY"),
    ) {
        (Ok(u), _) => u,
        (_, Ok(k)) => format!("https://mainnet.helius-rpc.com/?api-key={k}"),
        _ => panic!("set HELIUS_API_KEY (in the environment) or MB_TWIN_FORK_URL"),
    };
    let meter = proxy::start(url, None, Faults::default(), 0).await.unwrap();
    let mut e = env_with(Source::Fork { url: meter.url() }, Faults::default()).await;
    // The mirror runs the binaries the fork pulled from mainnet.
    let differ = e.mirror.use_chain_programs(&e.v.rpc).await.unwrap();
    eprintln!("mainnet binaries differing from the fixtures: {differ:?}");
    let before = e.balances().await;
    let (tx, expect) = e.buy(SPEND, 1).await;
    let sig = e.me.rpc.send(&tx).await.unwrap();
    let l = e.me.rpc.confirm(&sig, WAIT).await.unwrap();
    assert!(
        l.succeeded(),
        "{l:?}\n{}",
        e.v.rpc.logs(&sig).await.unwrap().join("\n")
    );
    assert_matches(before, e.balances().await, e.vaults().await, &expect);
    // Swig, pulled on demand, runs: a malformed instruction reaches the
    // program and is refused by it (not by the runtime for a missing one).
    let (bh, _) = e.v.rpc.latest_blockhash().await.unwrap();
    let probe = e.me.sign(
        &[solana_instruction::Instruction {
            program_id: mb_twin::SWIG_PROGRAM_ID,
            accounts: vec![],
            data: vec![255, 255],
        }],
        bh,
    );
    let sig = e.v.rpc.send(&probe).await.unwrap();
    let l = e.v.rpc.confirm(&sig, WAIT).await.unwrap();
    let logs = e.v.rpc.logs(&sig).await.unwrap();
    assert!(matches!(l, Landing::Landed { err: Some(_), .. }), "{l:?}");
    assert!(
        logs.iter()
            .any(|x| x.contains(&format!("Program {} invoke [1]", mb_twin::SWIG_PROGRAM_ID)))
            && logs.iter().any(|x| x.contains("failed")),
        "{logs:?}"
    );
    eprintln!("swig probe: {}", logs.join(" | "));
    let calls = meter.upstream_calls();
    let total: u64 = calls.values().sum();
    eprintln!("upstream RPC calls: {total} {calls:?}");
    assert!(
        total <= 60,
        "the fork stays frugal: {total} calls {calls:?}"
    );
}
