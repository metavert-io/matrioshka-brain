//! Shadow mode (Phase 6, 6.9): the journal tail hands this task every
//! intent, fill and policy load; when a paper intent's fill arrives, its
//! real transaction is built and simulated on mainnet (`mb_chain::shadow`;
//! nothing is signed or sent) and stored beside the paper fill in
//! `shadow_sims`. `mb shadow` and `GET /api/shadow` report the agreement.
//!
//! - Budget: at most `per_hour` shadows spend RPC calls in any rolling
//!   hour (`MB_SHADOW_PER_HOUR`); the rest are recorded as skipped
//!   (`budget`) without a call. Every call goes through the Helius usage
//!   meter, so the usage panel counts them.
//! - Only fresh intents are shadowed: one decided more than `max_age` ago
//!   (a backlog after a restart) is counted and dropped, unstored.
//! - Live intents get no paper fill and are never shadowed; one waiting
//!   for its fill is forgotten after [`PENDING_TTL`].
//! - The buy's slippage floor is the policy's limit (from its load, else
//!   the stored policy, else [`DEFAULT_SLIPPAGE_BPS`]).
//!
//! The tail never waits: a full queue drops the record and counts it.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use chrono::Utc;
use mb_chain::shadow::{Outcome, PoolRef, Shadow, ShadowResult};
use mb_contracts::exec::{Fill, Intent, Side};
use mb_service::Status;
use mb_service::shadow::diff_bps;
use mb_store::Store;
use mb_store::shadow::ShadowRow;
use mb_types::{InstrumentId, now_us};
use tokio::sync::mpsc;

/// The buy floor when a policy's limit can't be found (the policy
/// default).
pub const DEFAULT_SLIPPAGE_BPS: u32 = 300;
/// How long an intent waits for its paper fill.
const PENDING_TTL: Duration = Duration::from_secs(600);
/// Intents waiting at most (older ones go first).
const PENDING_MAX: usize = 10_000;
/// The tail's queue to this task.
pub const QUEUE: usize = 4096;

/// What the tail hands over.
#[derive(Clone, Debug)]
pub enum Msg {
    Intent(Box<Intent>),
    Fill(Box<Fill>),
    /// A policy load: its hash, slippage limit and whether it trades live
    /// (live trades are never shadowed: they ran on chain).
    Policy {
        hash: [u8; 32],
        max_slippage_bps: u32,
        live: bool,
    },
}

/// Where a pool is and what it charges, as the brain knows them.
pub trait Pools: Send + Sync {
    fn pool(&self, id: InstrumentId) -> Option<PoolRef>;
}

/// At most `per_hour` takes in any rolling hour.
#[derive(Debug)]
pub struct Budget {
    per_hour: u32,
    taken: VecDeque<Instant>,
}

impl Budget {
    pub fn new(per_hour: u32) -> Self {
        Self {
            per_hour,
            taken: VecDeque::new(),
        }
    }

    fn expire(&mut self, now: Instant) {
        while let Some(t) = self.taken.front() {
            if now.duration_since(*t) >= Duration::from_secs(3600) {
                self.taken.pop_front();
            } else {
                break;
            }
        }
    }

    pub fn try_take(&mut self, now: Instant) -> bool {
        self.expire(now);
        if (self.taken.len() as u32) < self.per_hour {
            self.taken.push_back(now);
            true
        } else {
            false
        }
    }

    pub fn last_hour(&mut self, now: Instant) -> u32 {
        self.expire(now);
        self.taken.len() as u32
    }
}

pub struct Worker {
    pub shadow: Shadow,
    pub budget: Budget,
    pub pools: Arc<dyn Pools>,
    /// Intents older than this when their fill arrives aren't shadowed.
    pub max_age: Duration,
    pub status: Arc<RwLock<Status>>,
    /// For policies whose load the tail didn't see.
    pub store: Option<Store>,
    pending: HashMap<u64, (Box<Intent>, Instant)>,
    /// Per policy hash: its slippage limit and whether it is live.
    policies: HashMap<[u8; 32], (u32, bool)>,
}

impl Worker {
    pub fn new(
        shadow: Shadow,
        per_hour: u32,
        pools: Arc<dyn Pools>,
        max_age: Duration,
        status: Arc<RwLock<Status>>,
        store: Option<Store>,
    ) -> Self {
        {
            let mut st = status.write().unwrap();
            st.shadow.enabled = true;
            st.shadow.off_reason.clear();
            st.shadow.payer = shadow.payer().to_string();
            st.shadow.per_hour = per_hour;
        }
        Self {
            shadow,
            budget: Budget::new(per_hour),
            pools,
            max_age,
            status,
            store,
            pending: HashMap::new(),
            policies: HashMap::new(),
        }
    }

    /// A policy's slippage limit and whether it is live: from its load,
    /// else the stored policy, else the default limit and paper.
    async fn policy_of(&mut self, hash: [u8; 32]) -> (u32, bool) {
        if let Some(x) = self.policies.get(&hash) {
            return *x;
        }
        let stored = match &self.store {
            Some(st) => mb_store::exec::policy_by_hash(&st.pg, &hash)
                .await
                .ok()
                .flatten(),
            None => None,
        };
        let x = match stored {
            Some(p) => (
                p["limits"]["max_slippage_bps"]
                    .as_u64()
                    .map_or(DEFAULT_SLIPPAGE_BPS, |s| s as u32),
                p["mode"] == "live",
            ),
            None => (DEFAULT_SLIPPAGE_BPS, false),
        };
        self.policies.insert(hash, x);
        x
    }

    /// Takes one message; returns the shadow to store when a paper fill
    /// completes an intent.
    pub async fn handle(&mut self, msg: Msg) -> Option<ShadowRow> {
        let now = Instant::now();
        self.pending
            .retain(|_, (_, at)| now.duration_since(*at) < PENDING_TTL);
        match msg {
            Msg::Policy {
                hash,
                max_slippage_bps,
                live,
            } => {
                self.policies.insert(hash, (max_slippage_bps, live));
                None
            }
            Msg::Intent(i) => {
                if self.pending.len() >= PENDING_MAX
                    && let Some(oldest) = self
                        .pending
                        .iter()
                        .min_by_key(|(_, (_, at))| *at)
                        .map(|(k, _)| *k)
                {
                    self.pending.remove(&oldest);
                }
                self.pending.insert(i.id, (i, now));
                None
            }
            Msg::Fill(f) => {
                let (intent, _) = self.pending.remove(&f.intent)?;
                let (slip, live) = self.policy_of(intent.policy_hash).await;
                if live {
                    // It traded on chain: its fill is the chain's own, not
                    // paper to check (and the shadow gate counts paper only).
                    return None;
                }
                let age_us = now_us() - intent.stages.decided_at;
                if age_us > self.max_age.as_micros() as i64 {
                    self.count("stale", 0, None);
                    return None;
                }
                let r = if !self.budget.try_take(now) {
                    ShadowResult::skipped("budget", "over the hourly simulation budget")
                } else {
                    match self.pools.pool(intent.instrument) {
                        None => ShadowResult::skipped(
                            "pool_unknown",
                            "the brain doesn't know the pool or its fees",
                        ),
                        Some(p) => self.shadow.run(&intent, p, slip).await,
                    }
                };
                let error =
                    (r.outcome == Outcome::Error).then(|| format!("{}: {}", r.reason, r.detail));
                self.count(r.outcome.as_str(), r.calls, error);
                Some(row(&intent, &f, &r))
            }
        }
    }

    fn count(&mut self, outcome: &str, calls: u32, error: Option<String>) {
        let last_hour = self.budget.last_hour(Instant::now());
        let mut st = self.status.write().unwrap();
        let s = &mut st.shadow;
        *s.by_outcome.entry(outcome.into()).or_default() += 1;
        s.rpc_calls += calls as u64;
        s.last_hour = last_hour;
        s.last_at = Some(now_us());
        if let Some(e) = error {
            s.last_error = Some(e);
        }
    }
}

/// The stored record of one shadow.
pub fn row(i: &Intent, f: &Fill, r: &ShadowResult) -> ShadowRow {
    let both = f.ok && r.outcome == Outcome::Ok;
    let i64_ = |x: Option<u64>| x.map(|x| x as i64);
    ShadowRow {
        intent: i.id as i64,
        decided_us: i.stages.decided_at,
        policy: i.policy.clone(),
        instrument: i.instrument.0 as i32,
        side: match i.side {
            Side::Buy => "buy",
            Side::Sell => "sell",
        }
        .into(),
        reason: i.reason.clone(),
        simulated_at: Utc::now(),
        outcome: r.outcome.as_str().into(),
        why: r.reason.clone(),
        detail: r.detail.clone(),
        simulated_as: r.simulated_as.clone(),
        paper_ok: f.ok,
        paper_failure: f.failure.clone(),
        paper_in: f.amount_in as i64,
        paper_out: f.amount_out as i64,
        paper_fees: f.fees_quote as i64,
        sim_in: i64_(r.amount_in),
        sim_out: i64_(r.amount_out),
        sim_fees: i64_(r.fees_quote),
        balance_change: r.balance_change,
        out_diff_bps: if both {
            diff_bps(i64_(r.amount_out), f.amount_out as i64)
        } else {
            None
        },
        fees_diff_bps: if both {
            diff_bps(i64_(r.fees_quote), f.fees_quote as i64)
        } else {
            None
        },
        compute_units: i64_(r.compute_units),
        compute_limit: r.compute_limit.map(|x| x as i64),
        intent_slot: i.slot as i64,
        sim_slot: i64_(r.slot),
        rpc_calls: r.calls as i32,
    }
}

/// Runs the worker over the tail's messages, storing each shadow.
pub async fn run(mut w: Worker, mut rx: mpsc::Receiver<Msg>, store: Store) {
    while let Some(m) = rx.recv().await {
        let Some(r) = w.handle(m).await else { continue };
        let mut wait = Duration::from_secs(1);
        for attempt in 0..5 {
            match mb_store::shadow::insert(&store.pg, &r).await {
                Ok(_) => break,
                Err(e) => {
                    tracing::warn!(error = %e, attempt, "storing a shadow failed");
                    w.status.write().unwrap().shadow.last_error = Some(format!("storing: {e}"));
                    tokio::time::sleep(wait).await;
                    wait *= 2;
                }
            }
        }
    }
}

/// Shadow mode is off: say why in status.
pub fn off(status: &RwLock<Status>, why: &str) {
    let mut st = status.write().unwrap();
    st.shadow.enabled = false;
    st.shadow.off_reason = why.into();
}

/// The brain's pools: the registry's address and the calibrated fees.
pub struct BrainPools {
    pub reg: crate::registry::Shared,
    pub params: crate::engine_link::ParamsCache,
}

impl Pools for BrainPools {
    fn pool(&self, id: InstrumentId) -> Option<PoolRef> {
        let address = self.reg.pool_of(id)?.parse().ok()?;
        let fees = self.params.read().unwrap().get(&id)?.fees;
        Some(PoolRef { address, fees })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use mb_chain::programs::{NATIVE_MINT, TOKEN_PROGRAM_ID};
    use mb_chain::pumpswap::ix;
    use mb_chain::{Address, ChainRpc, pubkey};
    use mb_contracts::exec::{FeeBps, Leg, NetworkCost, Purpose, Route, Stages, Venue};
    use mb_fakes::FakeSolana;
    use mb_fakes::fixtures as fx;
    use mb_perceive::solana::meter::UsageMeter;

    const ID: InstrumentId = InstrumentId(11);

    struct Fixed(Option<PoolRef>);
    impl Pools for Fixed {
        fn pool(&self, _: InstrumentId) -> Option<PoolRef> {
            self.0
        }
    }

    fn a(s: &str) -> Address {
        s.parse().unwrap()
    }

    fn chain() -> (FakeSolana, Address) {
        let node = FakeSolana::start();
        node.set_account(fx::POOL, fx::PUMPSWAP_PROGRAM, fx::pool_account());
        node.set_account(
            &ix::global_config().to_string(),
            fx::PUMPSWAP_PROGRAM,
            fx::pumpswap_global_config(),
        );
        node.set_account(fx::BASE_MINT, fx::TOKEN_PROGRAM, fx::mint_account());
        node.set_account(fx::QUOTE_MINT, fx::TOKEN_PROGRAM, fx::mint_account());
        let payer = a(&fx::address("brain/shadow/payer"));
        node.set_account_lamports(
            &payer.to_string(),
            "11111111111111111111111111111111",
            vec![],
            5_000_000_000,
        );
        (node, payer)
    }

    pub(crate) fn intent(id: u64, decided_at: i64) -> Intent {
        let base = pubkey(&a(fx::BASE_MINT));
        Intent {
            id,
            policy: "momentum".into(),
            policy_hash: [7; 32],
            instrument: ID,
            asset: base,
            route: Route {
                purpose: Purpose::Enter,
                legs: vec![Leg {
                    venue: Venue::PumpSwap,
                    pool: Some(ID),
                    quote: None,
                    mint_in: pubkey(&NATIVE_MINT),
                    mint_out: base,
                    amount_in: 20_000_000,
                    expected_out: 5_000_000,
                    expected_fees: 50_000,
                }],
            },
            side: Side::Buy,
            position: id,
            amount_in: 20_000_000,
            expected_out: 5_000_000,
            expected_price: 0.0,
            reason: "entry".into(),
            slot: 400_000_000,
            stages: Stages {
                decided_at,
                ..Default::default()
            },
            inputs: vec![],
        }
    }

    pub(crate) fn fill(intent: u64) -> Fill {
        Fill {
            intent,
            ok: true,
            failure: String::new(),
            filled_at: now_us(),
            slot: 400_000_000,
            amount_in: 20_000_000,
            amount_out: 5_000_000,
            fees_quote: 50_000,
            price: 0.0,
            expected_price: 0.0,
            slippage_bps: 0.0,
            latency_us: 0,
            sandwiched: false,
            legs: vec![],
            network: NetworkCost::default(),
            sol_usd: f64::NAN,
        }
    }

    fn worker(node: &FakeSolana, payer: Address, per_hour: u32, meter: Arc<UsageMeter>) -> Worker {
        let rpc =
            ChainRpc::new(&node.url, None).with_meter(Arc::new(move |m: &str| meter.rpc_call(m)));
        Worker::new(
            Shadow::new(rpc, payer),
            per_hour,
            Arc::new(Fixed(Some(PoolRef {
                address: a(fx::POOL),
                fees: FeeBps {
                    lp: 20,
                    protocol: 5,
                    creator: 0,
                },
            }))),
            Duration::from_secs(120),
            Arc::new(RwLock::new(Status::default())),
            None,
        )
    }

    /// A paper intent and its fill become a shadow record with the
    /// program's amounts beside paper's, metered as Helius usage.
    #[tokio::test]
    async fn a_paper_intent_becomes_a_shadow_record() {
        let (node, payer) = chain();
        // The chain gives 1% less than paper and charges 4% more in fees.
        node.set_simulation(fx::simulation_ok(
            &fx::swap_event(true, 4_950_000, 19_990_000, 42_000, 10_000, 0),
            107_000,
            &[Some(fx::token_account_of(
                fx::BASE_MINT,
                &payer.to_string(),
                4_950_000,
            ))],
        ));
        let meter = Arc::new(UsageMeter::default());
        let mut w = worker(&node, payer, 10, meter.clone());
        assert!(
            w.handle(Msg::Policy {
                hash: [7; 32],
                max_slippage_bps: 150,
                live: false,
            })
            .await
            .is_none()
        );
        assert!(
            w.handle(Msg::Intent(Box::new(intent(5, now_us()))))
                .await
                .is_none()
        );
        let r = w.handle(Msg::Fill(Box::new(fill(5)))).await.unwrap();
        assert_eq!((r.outcome.as_str(), r.why.as_str()), ("ok", ""));
        assert_eq!(
            (r.intent, r.policy.as_str(), r.side.as_str()),
            (5, "momentum", "buy")
        );
        assert_eq!(
            (r.paper_in, r.paper_out, r.paper_fees),
            (20_000_000, 5_000_000, 50_000)
        );
        assert_eq!(
            (r.sim_in, r.sim_out, r.sim_fees),
            (Some(20_000_000), Some(4_950_000), Some(52_000))
        );
        assert_eq!(r.out_diff_bps, Some(-100.0));
        assert_eq!(r.fees_diff_bps, Some(400.0));
        assert_eq!(r.balance_change, Some(4_950_000));
        assert_eq!(r.compute_units, Some(107_000));
        assert_eq!(r.sim_slot, Some(node.slot() as i64));
        assert_eq!(r.simulated_as, "payer");
        // The policy's own limit set the buy's floor: min_out = 5_000_000
        // / 1.015, rounded up.
        let tx =
            mb_chain::tx_from_base64(node.calls("simulateTransaction")[0][0].as_str().unwrap())
                .unwrap();
        let buy = tx
            .message
            .instructions()
            .iter()
            .find(|i| i.data.starts_with(&ix::BUY_EXACT_QUOTE_IN_DISCRIMINATOR))
            .unwrap();
        let min = u64::from_le_bytes(buy.data[16..24].try_into().unwrap());
        assert_eq!(min, 4_926_109);
        // Every call is in the Helius meter.
        let used = meter.take();
        assert_eq!((used.rpc_calls, r.rpc_calls), (4, 4));
        let st = w.status.read().unwrap().shadow.clone();
        assert!(st.enabled);
        assert_eq!((st.by_outcome["ok"], st.rpc_calls, st.last_hour), (1, 4, 1));
        assert!(node.sent().is_empty());
        let _ = TOKEN_PROGRAM_ID;
    }

    #[tokio::test]
    async fn a_failing_simulation_is_recorded_with_its_reason() {
        let (node, payer) = chain();
        node.set_simulation(fx::simulation_failed(
            5,
            "ExceededSlippage",
            6004,
            70_000,
            1,
        ));
        let mut w = worker(&node, payer, 10, Arc::default());
        w.handle(Msg::Intent(Box::new(intent(6, now_us())))).await;
        let r = w.handle(Msg::Fill(Box::new(fill(6)))).await.unwrap();
        assert_eq!(
            (r.outcome.as_str(), r.why.as_str()),
            ("failed", "ExceededSlippage")
        );
        assert!(r.paper_ok);
        assert_eq!((r.sim_out, r.out_diff_bps), (None, None));
        assert_eq!(r.compute_units, Some(70_000));
    }

    /// The hourly cap holds: past it, shadows are recorded as skipped
    /// without a call; stale intents, live ones (no paper fill) and fills
    /// of unknown intents spend nothing.
    #[tokio::test]
    async fn the_budget_cap_holds() {
        let (node, payer) = chain();
        node.set_simulation(fx::simulation_ok(
            &fx::swap_event(true, 5_000_000, 19_990_000, 40_000, 10_000, 0),
            100_000,
            &[None],
        ));
        let meter = Arc::new(UsageMeter::default());
        let mut w = worker(&node, payer, 2, meter.clone());
        let mut outcomes = vec![];
        for id in 1..=5 {
            w.handle(Msg::Intent(Box::new(intent(id, now_us())))).await;
            let r = w.handle(Msg::Fill(Box::new(fill(id)))).await.unwrap();
            outcomes.push((r.outcome, r.why, r.rpc_calls));
        }
        assert_eq!(
            outcomes,
            [
                ("ok".into(), "".into(), 4),
                ("ok".into(), "".into(), 2),
                ("skipped".into(), "budget".into(), 0),
                ("skipped".into(), "budget".into(), 0),
                ("skipped".into(), "budget".into(), 0),
            ]
        );
        assert_eq!(node.calls("simulateTransaction").len(), 2);
        assert_eq!(meter.take().rpc_calls, 6);
        // A stale intent: dropped, counted, nothing spent.
        w.budget = Budget::new(10);
        w.handle(Msg::Intent(Box::new(intent(9, now_us() - 600_000_000))))
            .await;
        assert!(w.handle(Msg::Fill(Box::new(fill(9)))).await.is_none());
        // A fill whose intent wasn't seen (a live one has none at all).
        assert!(w.handle(Msg::Fill(Box::new(fill(77)))).await.is_none());
        assert_eq!(node.calls("simulateTransaction").len(), 2);
        let st = w.status.read().unwrap().shadow.clone();
        assert_eq!((st.by_outcome["skipped"], st.by_outcome["stale"]), (3, 1));
        assert_eq!(st.last_hour, 0);
    }

    #[test]
    fn the_budget_rolls_over_an_hour() {
        let mut b = Budget::new(2);
        let t0 = Instant::now();
        assert!(b.try_take(t0) && b.try_take(t0));
        assert!(!b.try_take(t0 + Duration::from_secs(3599)));
        assert!(b.try_take(t0 + Duration::from_secs(3600)));
        assert_eq!(b.last_hour(t0 + Duration::from_secs(3600)), 1);
        assert!(!Budget::new(0).try_take(t0));
    }

    /// An unknown pool (or one without calibrated fees) is skipped.
    #[tokio::test]
    async fn an_unknown_pool_is_skipped() {
        let (node, payer) = chain();
        let mut w = worker(&node, payer, 10, Arc::default());
        w.pools = Arc::new(Fixed(None));
        w.handle(Msg::Intent(Box::new(intent(3, now_us())))).await;
        let r = w.handle(Msg::Fill(Box::new(fill(3)))).await.unwrap();
        assert_eq!(
            (r.outcome.as_str(), r.why.as_str()),
            ("skipped", "pool_unknown")
        );
        assert!(node.calls("simulateTransaction").is_empty());
    }

    /// Stored and reported (needs `MB_TEST_DATABASE_URL`).
    #[tokio::test]
    async fn shadows_are_stored_and_reported() {
        let Ok(url) = std::env::var("MB_TEST_DATABASE_URL") else {
            return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
        };
        let dir = tempfile::tempdir().unwrap();
        let store = Store::connect(&url, dir.path()).await.unwrap();
        store.migrate().await.unwrap();
        let (node, payer) = chain();
        node.set_simulation(fx::simulation_ok(
            &fx::swap_event(true, 5_050_000, 19_990_000, 40_000, 10_000, 0),
            100_000,
            &[None],
        ));
        let w = worker(&node, payer, 10, Arc::default());
        let (tx, rx) = mpsc::channel(16);
        let base = now_us();
        let id = (base as u64) % 1_000_000_000;
        tx.send(Msg::Intent(Box::new(intent(id, base))))
            .await
            .unwrap();
        tx.send(Msg::Fill(Box::new(fill(id)))).await.unwrap();
        // The same intent again: stored once.
        tx.send(Msg::Intent(Box::new(intent(id, base))))
            .await
            .unwrap();
        tx.send(Msg::Fill(Box::new(fill(id)))).await.unwrap();
        drop(tx);
        run(w, rx, store.clone()).await;
        let rows =
            mb_store::shadow::since(&store.pg, Utc::now() - chrono::Duration::minutes(5), 1000)
                .await
                .unwrap();
        let mine: Vec<_> = rows
            .iter()
            .filter(|r| r.intent == id as i64 && r.decided_us == base)
            .collect();
        assert_eq!(mine.len(), 1);
        assert_eq!(
            (mine[0].sim_out, mine[0].out_diff_bps),
            (Some(5_050_000), Some(100.0))
        );
        let rep = mb_service::shadow::report(&rows, 1);
        assert!(rep.simulated >= 1 && rep.ok >= 1);
    }

    /// A live policy's trade is never shadowed: its fill is the chain's,
    /// and the shadow gate counts paper only. Known from its load, or from
    /// the stored policy when the tail didn't see the load.
    #[tokio::test]
    async fn a_live_trade_is_not_shadowed() {
        let (node, payer) = chain();
        let meter = Arc::new(UsageMeter::default());
        let mut w = worker(&node, payer, 10, meter);
        let mut it = intent(8, now_us());
        it.policy_hash = [9; 32];
        w.handle(Msg::Policy {
            hash: [9; 32],
            max_slippage_bps: 150,
            live: true,
        })
        .await;
        w.handle(Msg::Intent(Box::new(it))).await;
        assert!(w.handle(Msg::Fill(Box::new(fill(8)))).await.is_none());
        assert!(node.calls("simulateTransaction").is_empty());
        let st = w.status.read().unwrap().shadow.clone();
        assert!(st.by_outcome.is_empty(), "{:?}", st.by_outcome);
    }
}
