//! The live executor in the twin: the real engine core with a live policy,
//! a local Surfpool chain holding mainnet's PumpSwap state (offline, from
//! the venue-check fixtures), the fault-injecting proxy in front of it, and
//! the real `mb-signer` (in this process, on its socket, `direct` mode).
//!
//! Needs Surfpool, so `#[ignore]`d in the default run:
//!
//! ```sh
//! cargo test -p mb-live --test twin -- --ignored --test-threads=1
//! ```
//!
//! (about two minutes: a dropped send is known not to have landed only once
//! its blockhash expires, ~150 blocks).

use std::sync::{Arc, mpsc};
use std::time::Duration;

use mb_chain::pumpswap::ix as pix;
use mb_contracts::exec::{LiveStatus, PoolParams, Record, Side, Stages};
use mb_contracts::policy::*;
use mb_contracts::{Body, Event, InstrumentDef, InstrumentInfo, PoolReserves, PriceRef, Source};
use mb_engine::core::{Core, CoreConfig, LiveState, compile};
use mb_live::{Config, Executor, Held, Order, Out, PoolRef, Snapshot};
use mb_signer::key::SessionKey;
use mb_signer::{Journal, Signer};
use mb_swig::mandate::{Mandate, Mode};
use mb_twin::proxy::{self, Faults, Kind, ProxyHandle, Rate};
use mb_twin::trader::{Mirror, PoolCtx};
use mb_twin::validator::{Source as ChainSource, Validator};
use mb_types::{InstrumentId, Pubkey, Ts, known, now_us};
use mb_venue_check::fixtures::{self, AccountsFile};
use solana_address::Address;

const SOL: u64 = 1_000_000_000;
const ID: InstrumentId = InstrumentId(1);

fn pk(a: &Address) -> Pubkey {
    mb_chain::pubkey(a)
}

fn live_policy() -> Policy {
    Policy {
        contract: POLICY_CONTRACT,
        name: "twin-live".into(),
        version: 1,
        description: String::new(),
        mode: Mode_::Live,
        instruments: Selector::Ids(vec![ID]),
        model: None,
        entry: "price_usd > 0".into(),
        exit: Exit {
            take_profit_pct: 1_000.0,
            stop_loss_pct: 99.0,
            max_hold_s: 3_600,
            rule: String::new(),
        },
        size: Sizing {
            quote_per_trade: 0.1,
        },
        limits: Limits {
            max_positions: 1,
            max_notional_quote: 0.5,
            max_entries_per_hour: 6,
            max_slippage_bps: 300,
            min_liquidity_quote: 1.0,
            daily_loss_quote: 1.0,
        },
        invalidations: Invalidations {
            max_ref_gap_pct: 0.0,
            reserve_drop_pct: 90.0,
            reserve_drop_window_s: 60,
            rules: vec![],
        },
        latency_budget_ms: 60_000,
        valid_from: 0,
        expires_at: i64::MAX,
    }
}

use mb_contracts::policy::Mode as Mode_;

struct Env {
    v: Validator,
    proxy: ProxyHandle,
    ctx: PoolCtx,
    mirror: Mirror,
    key: Address,
    def: InstrumentDef,
    params: PoolParams,
    socket: std::path::PathBuf,
    state: std::path::PathBuf,
    _dir: tempfile::TempDir,
}

fn ev(at: Ts, body: Body, instrument: Option<InstrumentId>) -> Event {
    Event {
        seq: 0,
        event_time: at,
        available_at: at,
        source: Source::SolanaWs,
        instrument,
        evidence: None,
        body,
    }
}

impl Env {
    async fn start() -> Env {
        let v = Validator::start(ChainSource::Fixtures)
            .await
            .expect("surfpool");
        let proxy = proxy::start(&v.rpc_url, Some(v.ws_url.clone()), Faults::default(), 0)
            .await
            .unwrap();
        let pool: Address = AccountsFile::load(&fixtures::dir()).unwrap().pools[0]
            .parse()
            .unwrap();
        let ctx = PoolCtx::load(&v.rpc, pool).await.unwrap();
        let mut mirror = Mirror::new().unwrap();
        mirror.sync(&v.rpc, &ctx).await.unwrap();
        // The real signer, direct mode, on its socket.
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("signer.sock");
        let key = SessionKey::generate();
        let me = key.pubkey();
        let mut m = Mandate::c2_default();
        m.mode = Mode::Direct;
        let journal = Journal::open(&dir.path().join("signer.jsonl")).unwrap();
        let signer = Arc::new(Signer::new(key, m, journal).unwrap());
        let s = socket.clone();
        tokio::spawn(async move { mb_signer::server::serve(signer, &s).await });
        while !socket.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        v.rpc.airdrop(&me, 10 * SOL).await.unwrap();
        let mint = v.rpc.account(&ctx.state.base_mint).await.unwrap().unwrap();
        let supply = u64::from_le_bytes(mint.data[36..44].try_into().unwrap());
        let def = InstrumentDef {
            id: ID,
            pool: pk(&pool),
            base_mint: pk(&ctx.state.base_mint),
            quote_mint: *known::WSOL,
            base_decimals: 6,
            quote_decimals: 9,
            dex: "pumpswap".into(),
            symbol: "TWIN".into(),
        };
        let params = PoolParams {
            id: ID,
            fees: mirror.view(&pool).fees,
            fees_source: "fee_config".into(),
            base_supply: supply,
            at: now_us(),
            sandwich_rate_bps: 0,
        };
        Env {
            state: dir.path().join("live.jsonl"),
            v,
            proxy,
            ctx,
            mirror,
            key: me,
            def,
            params,
            socket,
            _dir: dir,
        }
    }

    fn config(&self) -> Config {
        let mut c = Config::new(self.proxy.url(), &self.socket);
        c.state_file = self.state.clone();
        c.confirm_timeout = Duration::from_secs(85);
        c.poll = Duration::from_millis(100);
        c.tick = Duration::from_millis(50);
        c.reconcile_every = Duration::from_millis(500);
        c
    }

    /// What the brain tells a (re)started engine: the pool, its fees, SOL.
    fn describe(&self, core: &mut Core, out: &mut Vec<Record>) {
        let at = now_us().max(core.clock());
        let info = InstrumentInfo {
            def: self.def.clone(),
            created_at: Some(at - 3_600_000_000),
            tier: "hot".into(),
        };
        core.on_event(
            &ev(at, Body::Instrument(info), Some(ID)),
            at,
            Stages::default(),
            out,
        );
        let sol = PriceRef {
            asset: *known::WSOL,
            usd: 200.0,
        };
        core.on_event(
            &ev(at, Body::PriceRef(sol), None),
            at,
            Stages::default(),
            out,
        );
        core.on_pool_params(&self.params, out);
    }

    /// The pool as the chain has it now, as the engine's feed would see it.
    async fn reading(&mut self, core: &mut Core, out: &mut Vec<Record>) {
        self.mirror.sync(&self.v.rpc, &self.ctx).await.unwrap();
        let view = self.mirror.view(&self.ctx.pool);
        let slot = self.v.rpc.slot().await.unwrap();
        let at = now_us().max(core.clock());
        let r = PoolReserves {
            slot,
            base_raw: view.base_reserve,
            quote_raw: view.quote_vault,
            price_quote: Some(
                ((view.quote_vault as f64 + view.virtual_quote as f64) / 1e9)
                    / (view.base_reserve as f64 / 1e6),
            ),
            virtual_quote: view.virtual_quote,
        };
        core.on_event(
            &ev(at, Body::PoolReserves(r), Some(ID)),
            at,
            Stages::default(),
            out,
        );
    }

    fn ata(&self) -> Address {
        pix::ata(
            &self.key,
            &self.ctx.base_token_program,
            &self.ctx.state.base_mint,
        )
    }

    async fn held_on_chain(&self) -> u64 {
        self.v.rpc.token_amount(&self.ata()).await.unwrap()
    }

    fn sends(&self) -> u64 {
        self.proxy
            .calls()
            .get("sendTransaction")
            .copied()
            .unwrap_or(0)
    }
}

/// The engine's glue, as main.rs does it.
struct Glue {
    x: Executor,
    rx: mpsc::Receiver<Out>,
    applied: u64,
}

fn snapshot(core: &Core, applied: u64) -> Snapshot {
    Snapshot {
        positions: core
            .live_positions()
            .into_iter()
            .map(|p| Held {
                position: p.position,
                asset: p.asset,
                base: p.base,
                pending: p.pending,
            })
            .collect(),
        applied,
    }
}

impl Glue {
    fn start(cfg: Config, core: &Core) -> Glue {
        let (tx, rx) = mpsc::channel();
        let x = Executor::start(cfg, move |o| {
            let _ = tx.send(o);
        })
        .unwrap();
        x.publish(snapshot(core, 0));
        Glue { x, rx, applied: 0 }
    }

    /// Hands the core's live intents over; returns them.
    fn hand_over(&self, core: &mut Core) -> Vec<mb_contracts::exec::Intent> {
        let its = core.take_live();
        for it in &its {
            let c = core.live_order(it);
            self.x.submit(Order {
                intent: it.clone(),
                pools: c
                    .pools
                    .iter()
                    .map(|&(id, pool, fees)| PoolRef { id, pool, fees })
                    .collect(),
                max_slippage_bps: c.max_slippage_bps,
                priority_micro_lamports: c.priority_micro_lamports,
            });
        }
        self.x.publish(snapshot(core, self.applied));
        its
    }

    /// Waits for the executor's next result and applies it to the core.
    async fn apply_next(&mut self, core: &mut Core, out: &mut Vec<Record>, secs: u64) -> Out {
        let t = std::time::Instant::now();
        let o = loop {
            if let Ok(o) = self.rx.try_recv() {
                break o;
            }
            assert!(t.elapsed().as_secs() < secs, "no result in {secs} s");
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        match &o {
            Out::Fill(f) => core.on_live_fill(f, out),
            Out::Balance(b) => core.on_live_balance(b, out),
        }
        self.applied += 1;
        self.x.publish(snapshot(core, self.applied));
        o
    }

    /// No result for `ms` (balances agree).
    async fn quiet(&self, ms: u64) {
        tokio::time::sleep(Duration::from_millis(ms)).await;
        if let Ok(o) = self.rx.try_recv() {
            panic!("unexpected: {o:?}");
        }
    }
}

fn fill(o: &Out) -> &mb_contracts::exec::LiveFill {
    match o {
        Out::Fill(f) => f,
        o => panic!("expected a fill: {o:?}"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs surfpool"]
async fn the_core_trades_a_forked_pool_live_and_agrees_with_the_chain() {
    let mut e = Env::start().await;
    let mut out: Vec<Record> = vec![];
    let mut core = Core::new(CoreConfig::default());
    e.describe(&mut core, &mut out);
    let p = live_policy();
    let hash = *blake3_hash(&p);
    core.load_policy(compile(p, hash, None).unwrap(), &mut out);
    let mut g = Glue::start(e.config(), &core);

    // 1. The entry: the chain's amounts, the core's position, the wallet.
    e.reading(&mut core, &mut out).await;
    let its = g.hand_over(&mut core);
    assert_eq!(its.len(), 1, "one live entry");
    assert_eq!(its[0].side, Side::Buy);
    let o = g.apply_next(&mut core, &mut out, 60).await;
    let f = fill(&o);
    assert_eq!(f.status, LiveStatus::Landed, "{f:?}");
    let pos = core.live_positions();
    assert_eq!(pos.len(), 1);
    assert_eq!(pos[0].state, LiveState::Open);
    assert_eq!(
        pos[0].base,
        e.held_on_chain().await,
        "the core holds what the wallet holds"
    );
    assert!(pos[0].base > 0);
    g.quiet(1_500).await;
    assert_eq!(g.x.status().state, "ok", "{:?}", g.x.status());

    // 2. The exit, dropped once by the proxy: not landed when its blockhash
    // expires, then retried by the core (a new intent, a fresh blockhash)
    // on the pool's next reading, and it lands.
    e.proxy.set_faults(Faults {
        seed: 1,
        drop_send: Rate::First(2),
        ..Default::default()
    });
    core.on_kill(true, true, "owner", &mut out);
    let its = g.hand_over(&mut core);
    assert_eq!(its.len(), 1);
    assert_eq!(its[0].side, Side::Sell);
    let o = g.apply_next(&mut core, &mut out, 120).await;
    assert_eq!(fill(&o).status, LiveStatus::NotLanded, "{o:?}");
    assert_eq!(e.proxy.injected(Kind::DropSend), 1);
    assert_eq!(
        core.live_positions()[0].state,
        LiveState::Open,
        "held, to retry"
    );
    assert!(e.held_on_chain().await > 0);
    tokio::time::sleep(Duration::from_millis(600)).await;
    e.reading(&mut core, &mut out).await;
    let its = g.hand_over(&mut core);
    assert_eq!(its.len(), 1, "the core retries the exit");
    assert_eq!(its[0].side, Side::Sell);
    let o = g.apply_next(&mut core, &mut out, 60).await;
    assert_eq!(fill(&o).status, LiveStatus::Landed, "{o:?}");
    assert!(core.live_positions().is_empty(), "closed");
    assert_eq!(e.held_on_chain().await, 0, "sold, account closed");
    assert!(out.iter().any(|r| matches!(r, Record::Outcome(_))));
    g.quiet(1_500).await;
    assert_eq!(g.x.status().state, "ok");

    // 3. Another entry; the executor dies while it waits for the
    // confirmation (the proxy hides it for a while). The engine restarts
    // from its journal, a new executor reconciles, and the position is the
    // chain's. Nothing is sent twice.
    core.on_kill(false, false, "owner", &mut out);
    e.proxy.set_faults(Faults {
        seed: 1,
        confirm_delay_ms: 6_000,
        ..Default::default()
    });
    tokio::time::sleep(Duration::from_millis(600)).await;
    let sends = e.sends();
    e.reading(&mut core, &mut out).await;
    let its = g.hand_over(&mut core);
    assert_eq!(its.len(), 1);
    assert_eq!(its[0].side, Side::Buy);
    let t = std::time::Instant::now();
    while e.sends() == sends {
        assert!(t.elapsed() < Duration::from_secs(30), "no send");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    drop(g); // mid-confirmation
    assert!(
        !out.iter()
            .any(|r| matches!(r, Record::LiveFill(f) if f.intent == its[0].id)),
        "no result before the crash"
    );
    // The engine restarts: restore from the journal, the brain describes
    // the pool again.
    let mut core = Core::new(CoreConfig::default());
    let mut out2: Vec<Record> = vec![];
    let r = core.restore(&out, &mut out2);
    assert_eq!(r.unknown_live, 1, "{r:?}");
    e.describe(&mut core, &mut out2);
    assert_eq!(core.live_positions()[0].state, LiveState::Unknown);
    let mut g = Glue::start(e.config(), &core);
    let o = g.apply_next(&mut core, &mut out2, 60).await;
    let f = fill(&o);
    assert_eq!(f.status, LiveStatus::Landed, "{f:?}");
    assert_eq!(f.intent, its[0].id);
    let pos = core.live_positions();
    assert_eq!(pos[0].state, LiveState::Open);
    assert_eq!(pos[0].base, e.held_on_chain().await);
    assert_eq!(e.sends(), sends + 1, "found by its signature, not resent");
    g.quiet(1_500).await;
    assert_eq!(g.x.status().state, "ok", "{:?}", g.x.status());
}

fn blake3_hash(p: &Policy) -> Box<[u8; 32]> {
    Box::new(*blake3::hash(&p.canonical_bytes()).as_bytes())
}
