//! The executor's loop and one intent's way to the chain.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mb_chain::build::{BuildCtx, PumpPool, build};
use mb_chain::programs::HELIUS_SENDER_TIP_ACCOUNTS;
use mb_chain::pumpswap::{GlobalConfig, PoolState, ix as pix};
use mb_chain::{
    Address, Authority, ChainRpc, Confirmation, FillCtx, JupiterHttp, Signature, SocketSigner,
    TxSigner,
};
use mb_contracts::exec::{Intent, LiveFill, LiveStatus, NetworkCost, Side};
use mb_types::{InstrumentId, Pubkey, now_us};
use tokio::sync::mpsc;

use crate::state::{SigRecord, StateFile};
use crate::{Config, Order, Out, Shared, Snapshot, addr};

/// A pool's accounts as last read.
#[derive(Clone)]
struct Cached {
    state: PoolState,
    global: GlobalConfig,
    base_program: Address,
    quote_program: Address,
}

pub(crate) struct Ctx {
    pub cfg: Config,
    pub rpc: ChainRpc,
    signer: SocketSigner,
    jupiter: JupiterHttp,
    pub state: Mutex<StateFile>,
    pools: Mutex<HashMap<Address, Cached>>,
    authority: Mutex<Option<Arc<dyn Authority>>>,
    /// Intents being executed now, with their tokens.
    pub inflight: Mutex<HashMap<u64, Pubkey>>,
    /// Intents whose final result (not unknown) this process has emitted.
    pub finished: Mutex<HashSet<u64>>,
    /// Outputs emitted so far.
    pub emitted: AtomicU64,
    /// Reconcile at the next tick.
    pub due: AtomicBool,
    reconciling: AtomicBool,
    out: Mutex<Box<dyn FnMut(Out) + Send>>,
    pub shared: Arc<Shared>,
    /// Tokens reported as mismatched: (expected, found).
    pub flagged: Mutex<HashMap<Pubkey, (u64, u64)>>,
    /// The last thing that failed (no URLs), for the status.
    pub trouble: Mutex<Option<String>>,
}

pub(crate) fn log(msg: &str) {
    eprintln!("mb-live: {msg}");
}

impl Ctx {
    /// Emits one result, counting it first (reconciliation compares the
    /// count with what the core has applied).
    pub fn emit(&self, o: Out) {
        let mut out = self.out.lock().unwrap();
        self.emitted.fetch_add(1, Ordering::SeqCst);
        (out)(o);
    }

    pub fn update_status(&self, f: impl FnOnce(&mut mb_contracts::LiveExecStats)) {
        let mut s = self.shared.status.lock().unwrap();
        f(&mut s);
        s.in_flight = self.inflight.lock().unwrap().len() as u32;
        let flagged = self.flagged.lock().unwrap();
        s.mismatches = flagged
            .iter()
            .map(|(a, (e, f))| mb_contracts::LiveMismatch {
                asset: *a,
                expected: *e,
                found: *f,
            })
            .collect();
        s.mismatches.sort_by_key(|m| m.asset);
        let trouble = self.trouble.lock().unwrap().clone();
        (s.state, s.detail) = if !flagged.is_empty() {
            (
                "mismatch".into(),
                format!(
                    "{} token(s) changed from outside: blocked until they agree",
                    flagged.len()
                ),
            )
        } else if let Some(t) = trouble {
            ("degraded".into(), t)
        } else {
            ("ok".into(), String::new())
        };
    }

    pub fn trouble(&self, t: Option<String>) {
        if let Some(t) = &t {
            log(t);
        }
        *self.trouble.lock().unwrap() = t;
    }

    /// Drops the kept authority: the next use asks the signer again (its
    /// mandate may have changed: a new Swig role after the owner changed
    /// its limits, or another mode).
    pub fn forget_authority(&self) {
        self.authority.lock().unwrap().take();
    }

    /// The signer's authority, asked once and kept until
    /// [`Ctx::forget_authority`] (after a refusal, and on every
    /// reconciliation).
    pub async fn authority(&self) -> Result<Arc<dyn Authority>, String> {
        if let Some(a) = self.authority.lock().unwrap().clone() {
            return Ok(a);
        }
        let socket = self.cfg.signer_socket.clone();
        let t = self.signer.timeout;
        let a = tokio::task::spawn_blocking(move || crate::authority::from_signer(&socket, t))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("signer: {e:#}"))?;
        *self.authority.lock().unwrap() = Some(a.clone());
        Ok(a)
    }

    async fn cached(&self, pool: Address) -> Result<Cached, String> {
        if let Some(c) = self.pools.lock().unwrap().get(&pool).cloned() {
            return Ok(c);
        }
        let e = |e: anyhow::Error| format!("pool {pool}: {e:#}");
        let got = self
            .rpc
            .accounts(&[pool, pix::global_config()])
            .await
            .map_err(e)?;
        let state = got[0]
            .as_ref()
            .and_then(|(_, d)| PoolState::decode(d))
            .ok_or_else(|| format!("pool {pool}: no pool account"))?;
        let global = got[1]
            .as_ref()
            .and_then(|(_, d)| GlobalConfig::decode(d))
            .ok_or_else(|| "no PumpSwap global config".to_string())?;
        let mints = self
            .rpc
            .accounts(&[state.base_mint, state.quote_mint])
            .await
            .map_err(e)?;
        let owner = |i: usize| {
            mints[i]
                .as_ref()
                .map(|(o, _)| *o)
                .ok_or_else(|| format!("pool {pool}: a mint is missing"))
        };
        let c = Cached {
            base_program: owner(0)?,
            quote_program: owner(1)?,
            state,
            global,
        };
        self.pools.lock().unwrap().insert(pool, c.clone());
        Ok(c)
    }

    fn forget_pools(&self, o: &Order) {
        let mut g = self.pools.lock().unwrap();
        for p in &o.pools {
            g.remove(&addr(&p.pool));
        }
    }

    async fn pools(&self, o: &Order) -> Result<HashMap<InstrumentId, PumpPool>, String> {
        let mut m = HashMap::new();
        for p in &o.pools {
            let a = addr(&p.pool);
            let c = self.cached(a).await?;
            let pp = PumpPool::from_accounts(
                a,
                &c.state,
                &c.global,
                c.base_program,
                c.quote_program,
                p.fees,
            )
            .ok_or_else(|| format!("pool {a}: a kind this adapter doesn't trade"))?;
            m.insert(p.id, pp);
        }
        Ok(m)
    }

    /// Whether a sell empties the asset's account (so it can be closed):
    /// it holds no more than the sale. Unreadable: keep it open.
    async fn sell_empties(
        &self,
        owner: Address,
        it: &Intent,
        pools: &HashMap<InstrumentId, PumpPool>,
    ) -> bool {
        let Some(p) = it
            .route
            .legs
            .first()
            .and_then(|l| l.pool)
            .and_then(|id| pools.get(&id))
        else {
            return false;
        };
        let ata = p.swap_accounts(owner).user_base_token_account;
        match self.rpc.accounts(&[ata]).await {
            Ok(v) => match v.first() {
                Some(Some((_, d))) if d.len() >= 72 => {
                    u64::from_le_bytes(d[64..72].try_into().unwrap()) <= it.amount_in
                }
                _ => false,
            },
            Err(_) => false,
        }
    }

    pub fn fill_ctx(&self, a: &dyn Authority) -> FillCtx {
        FillCtx::new(a, HELIUS_SENDER_TIP_ACCOUNTS.to_vec())
    }

    /// The landed transaction's fill, read from the chain (the node may
    /// lag its own status a little). None: not readable now.
    pub async fn read_fill(&self, sig: &Signature, it: &Intent) -> Option<LiveFill> {
        let a = self.authority().await.ok()?;
        let fctx = self.fill_ctx(&*a);
        for _ in 0..5 {
            match self.rpc.fill_from_chain(sig, it, &fctx).await {
                Ok(Some(f)) => return Some(from_chain(it, &f)),
                Ok(None) => tokio::time::sleep(self.cfg.poll).await,
                Err(e) => {
                    log(&format!("intent {}: reading its fill: {e:#}", it.id));
                    return None;
                }
            }
        }
        None
    }

    /// Starts an intent, unless its result has already been reported
    /// (reconciliation reported it never sent before it got here): then it
    /// must never go out. The check and the insert hold the in-flight lock,
    /// which reconciliation also holds while it decides "never sent".
    fn start(self: &Arc<Self>, o: Order) {
        {
            let mut inflight = self.inflight.lock().unwrap();
            if self.finished.lock().unwrap().contains(&o.intent.id) {
                drop(inflight);
                log(&format!(
                    "intent {}: already reported, never sent: dropped",
                    o.intent.id
                ));
                return;
            }
            inflight.insert(o.intent.id, o.intent.asset);
        }
        let ctx = self.clone();
        tokio::spawn(async move { ctx.execute(o).await });
    }

    async fn execute(self: Arc<Self>, o: Order) {
        let id = o.intent.id;
        let lf = match self.send(&o).await {
            Err(why) => {
                self.forget_pools(&o);
                // Shown until the next reconciliation goes through.
                self.trouble(Some(format!("intent {id}: not sent: {why}")));
                not_landed(&o.intent, "", &format!("not sent: {why}"))
            }
            Ok((sig, lvbh)) => self.confirm(&o.intent, sig, lvbh).await,
        };
        if matches!(lf.status, LiveStatus::Failed | LiveStatus::NotLanded) {
            self.forget_pools(&o);
        }
        let status = lf.status;
        if status != LiveStatus::Unknown {
            self.finished.lock().unwrap().insert(id);
        }
        // Counted before it goes out, so whoever acts on it sees it counted.
        self.update_status(|s| count(s, status));
        self.emit(Out::Fill(lf));
        self.inflight.lock().unwrap().remove(&id);
        self.due.store(true, Ordering::SeqCst);
        self.update_status(|_| {});
    }

    /// Builds, signs, records and sends `o`: its signature and last valid
    /// block height. An error means nothing was sent.
    async fn send(&self, o: &Order) -> Result<(Signature, u64), String> {
        let it = &o.intent;
        let auth = self.authority().await?;
        let pools = self.pools(o).await?;
        let close = it.side == Side::Sell && self.sell_empties(auth.owner(), it, &pools).await;
        let bh = self
            .rpc
            .latest_blockhash()
            .await
            .map_err(|e| format!("{e:#}"))?;
        let hop = it.route.legs.len() > 1;
        let ctx = BuildCtx {
            authority: &*auth,
            blockhash: bh,
            priority_micro_lamports: self.cfg.priority.unwrap_or(o.priority_micro_lamports),
            tip: self.cfg.tip,
            pools: &pools,
            jupiter: Some(&self.jupiter),
            entry_slippage_bps: o.max_slippage_bps,
            // An exit must land; a hop after its sale spends the sale's
            // floor, so it needs one.
            exit_slippage_bps: hop.then_some(o.max_slippage_bps),
            close_after_sell: close,
            compute: self.cfg.compute,
        };
        let built = build(it, &ctx).await.map_err(|e| e.to_string())?;
        let signer = self.signer.clone();
        let purpose = format!(
            "{} {} (position {})",
            if it.side == Side::Buy {
                "enter"
            } else {
                "exit"
            },
            it.id,
            it.position
        );
        let tx = built.tx;
        let signed = match tokio::task::spawn_blocking(move || signer.sign(tx, &purpose))
            .await
            .map_err(|e| e.to_string())?
        {
            Ok(s) => s,
            Err(e) => {
                // Built for a mandate the signer may no longer hold: ask
                // again before the next one.
                self.forget_authority();
                return Err(e.to_string());
            }
        };
        let sig = signed.signatures[0];
        // On disk before it can land: a restart resolves it by signature.
        self.state
            .lock()
            .unwrap()
            .append(SigRecord {
                intent: it.id,
                position: it.position,
                asset: it.asset,
                side: it.side,
                signature: sig.to_string(),
                last_valid_block_height: built.last_valid_block_height,
                at: now_us(),
            })
            .map_err(|e| format!("the state file: {e:#}"))?;
        self.update_status(|s| s.sent += 1);
        if let Err(e) = self.rpc.send(&signed).await {
            // It may have reached the network all the same: confirm.
            log(&format!("intent {}: send: {e:#}", it.id));
        }
        Ok((sig, built.last_valid_block_height))
    }

    async fn confirm(&self, it: &Intent, sig: Signature, lvbh: u64) -> LiveFill {
        let deadline = Instant::now() + self.cfg.confirm_timeout;
        match self.rpc.confirm(&sig, lvbh, deadline, self.cfg.poll).await {
            Confirmation::Landed { .. } => match self.read_fill(&sig, it).await {
                Some(f) => f,
                None => unknown(it, &sig.to_string()),
            },
            Confirmation::NotLanded => not_landed(it, &sig.to_string(), "blockhash expired"),
            Confirmation::Unknown => unknown(it, &sig.to_string()),
        }
    }
}

pub(crate) fn count(s: &mut mb_contracts::LiveExecStats, status: LiveStatus) {
    match status {
        LiveStatus::Landed => s.landed += 1,
        LiveStatus::Failed => s.failed += 1,
        LiveStatus::NotLanded => s.not_landed += 1,
        LiveStatus::Unknown => s.unknown += 1,
    }
}

/// The chain's fill as the core's input.
pub(crate) fn from_chain(it: &Intent, f: &mb_chain::LiveFill) -> LiveFill {
    LiveFill {
        intent: it.id,
        status: if f.ok {
            LiveStatus::Landed
        } else {
            LiveStatus::Failed
        },
        signature: f.signature.clone(),
        slot: f.slot,
        amount_in: f.amount_in,
        amount_out: f.amount_out,
        fees_quote: f.fees_quote,
        legs: f.legs.clone(),
        network: f.network,
        failure: f.failure.clone(),
        at: landed_at(f.block_time, now_us()),
    }
}

/// When a transaction landed, as well as the chain says: its block's time
/// (whole seconds, so the middle of that second) if that is earlier than
/// now; otherwise now. Reading the fill comes after confirmation and the
/// node's indexing, so "now" overstates landing by a second or more.
/// (The block's time is the validators' clock, not ours: within a second
/// or so.)
pub(crate) fn landed_at(block_time: Option<i64>, now: i64) -> i64 {
    block_time
        .and_then(|t| t.checked_mul(1_000_000))
        .map_or(now, |b| (b + 500_000).min(now))
}

pub(crate) fn not_landed(it: &Intent, sig: &str, why: &str) -> LiveFill {
    LiveFill {
        intent: it.id,
        status: LiveStatus::NotLanded,
        signature: sig.into(),
        slot: 0,
        amount_in: it.amount_in,
        amount_out: 0,
        fees_quote: 0,
        legs: vec![],
        network: NetworkCost::default(),
        failure: why.into(),
        at: now_us(),
    }
}

pub(crate) fn unknown(it: &Intent, sig: &str) -> LiveFill {
    LiveFill {
        status: LiveStatus::Unknown,
        failure: "unconfirmed".into(),
        ..not_landed(it, sig, "")
    }
}

pub(crate) async fn run(
    cfg: Config,
    state: StateFile,
    shared: Arc<Shared>,
    mut rx: mpsc::UnboundedReceiver<Order>,
    out: Box<dyn FnMut(Out) + Send>,
) {
    let rpc = ChainRpc::new(&cfg.rpc_url, cfg.sender_url.as_deref());
    let ctx = Arc::new(Ctx {
        signer: SocketSigner::new(&cfg.signer_socket),
        jupiter: JupiterHttp::new(
            cfg.jupiter_url.as_deref(),
            cfg.jupiter_key.as_deref(),
            rpc.clone(),
        ),
        rpc,
        cfg,
        state: Mutex::new(state),
        pools: Mutex::new(HashMap::new()),
        authority: Mutex::new(None),
        inflight: Mutex::new(HashMap::new()),
        finished: Mutex::new(HashSet::new()),
        emitted: AtomicU64::new(0),
        due: AtomicBool::new(true),
        reconciling: AtomicBool::new(false),
        out: Mutex::new(out),
        shared,
        flagged: Mutex::new(HashMap::new()),
        trouble: Mutex::new(None),
    });
    if let Err(e) = ctx.authority().await {
        ctx.trouble(Some(e));
    }
    ctx.update_status(|_| {});
    let mut tick = tokio::time::interval(ctx.cfg.tick);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last: Option<Instant> = None;
    loop {
        tokio::select! {
            m = rx.recv() => match m {
                Some(o) => ctx.start(o),
                None => break,
            },
            _ = tick.tick() => {
                if ctx.reconciling.load(Ordering::SeqCst) {
                    continue;
                }
                // The count first, then the snapshot, then the orders
                // queued before it: every intent in the snapshot is then
                // either in flight here or not handed over at all.
                let e0 = ctx.emitted.load(Ordering::SeqCst);
                let snap: Option<Snapshot> = ctx.shared.snapshot.lock().unwrap().clone();
                let Some(snap) = snap else { continue };
                while let Ok(o) = rx.try_recv() {
                    ctx.start(o);
                }
                let busy = !snap.positions.is_empty() || !ctx.flagged.lock().unwrap().is_empty();
                let due = ctx.due.swap(false, Ordering::SeqCst)
                    || last.is_none_or(|t| busy && t.elapsed() >= ctx.cfg.reconcile_every);
                if !due {
                    continue;
                }
                last = Some(Instant::now());
                ctx.reconciling.store(true, Ordering::SeqCst);
                let c = ctx.clone();
                tokio::spawn(async move {
                    let complete = crate::reconcile::reconcile(&c, snap, e0).await;
                    if !complete {
                        c.due.store(true, Ordering::SeqCst);
                    }
                    c.reconciling.store(false, Ordering::SeqCst);
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::landed_at;

    /// The block's second (its middle), not when the fill was read; never
    /// later than now; now when the node gives no block time.
    #[test]
    fn a_fill_is_timed_by_its_block() {
        let now = 1_800_000_003_200_000;
        assert_eq!(landed_at(Some(1_800_000_001), now), 1_800_000_001_500_000);
        assert_eq!(landed_at(Some(1_800_000_003), now), now, "never after now");
        assert_eq!(landed_at(None, now), now);
    }
}
