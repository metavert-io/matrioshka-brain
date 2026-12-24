//! Proof of foresight (Phase 8, 8.3): the anchoring job. Every
//! `anchor.every_min` minutes (an owner setting, default 10) it puts the
//! records the brain kept since the last run on Solana: the engine journal's
//! records as the tailer copied them (their exact bytes), policy versions,
//! models, memos and proposals, one Merkle tree a batch (at most
//! [`MAX_LEAVES`] records), its root in one Memo transaction signed by the
//! signer's anchor key. Format and proofs: `mb-anchor/1` (`crates/anchor`);
//! what each record commits to: `mb_store::anchors`.
//!
//! Off unless `MB_ANCHOR=1` and the signer answers `anchor_pubkey`. The
//! network is `MB_ANCHOR_NETWORK` (default mainnet), the RPC the brain's
//! Helius URL for it (counted in Helius usage) or `MB_ANCHOR_RPC_URL`
//! (tests, the twin).
//!
//! Anchoring is per network: the job reads and writes only its own
//! network's batches, so a batch written for devnet is never sent on
//! mainnet after `MB_ANCHOR_NETWORK` changes (it stays pending there, and
//! the records go into new batches on the new network).
//!
//! A run, in order:
//! 0. The anchor key: no key → `off`; the signer unreachable → `failing`
//!    (the counts still refresh). The key that actually signs each batch is
//!    the one recorded; when it differs from the one the job knew, the job
//!    follows it (status, balance).
//! 1. The oldest batch on this network that hasn't landed, if any. With a
//!    signature from an earlier attempt, that signature is looked up
//!    first: landed → recorded;
//!    still in flight → wait for the next run; expired without landing, or
//!    landed and failed → sent again with a fresh blockhash. The batch keeps
//!    its leaves whatever happens, so a root never names two sets of
//!    records.
//! 2. Otherwise the new records, written as a `pending` batch with all its
//!    leaves in one transaction, then signed, recorded (signature and the
//!    last block height it can land at, before it is sent), sent and
//!    confirmed.
//! 3. Landed batches whose block time the node didn't know yet get it
//!    filled in (the only change a landed batch allows).
//!
//! A restart anywhere is safe: a batch is written whole or not at all, a
//! record is in at most one batch a network (the leaves' `UNIQUE (network,
//! kind, ref)`), and a sent transaction is found again by its signature. The signer refusing
//! (its daily caps) pauses the job, said in status, until the next run.
//! The anchor wallet's balance is read every run; under
//! [`LOW_BALANCE_LAMPORTS`] the agenda gets an item for the owner.
//!
//! The signer is asked for its anchor key every run, and the two refusals
//! below are checked against the key it holds now. A refusal (or no key)
//! stops writing, signing and sending only: batches already sent are still
//! looked up and recorded once landed, and missing block times still
//! filled in ([`Job::read_only`]), so a seal that landed in time is never
//! left pending for want of a lookup.
//!
//! Two refusals guard every run (the community edition's switch-on, PoF
//! Phase 0), each with one log line when it starts and the reason in
//! status, until it no longer holds:
//! - the pin (`MB_ANCHOR_PUBKEY_PINNED`, [`Job::pinned`]): the anchor key
//!   published outside the brain. When set, the signer's anchor key (and
//!   the key that actually signed each transaction) must be that key, else
//!   nothing is written or sent (`off`). A pin that isn't a Solana address
//!   refuses everything.
//! - the floor (`MB_ANCHOR_MIN_LAMPORTS`, [`Job::floor`]): under it, or with
//!   the balance unread, no batch is written or sent (`paused`), so the
//!   wallet never runs dry halfway.
//!
//! The job talks to the chain through [`AnchorChain`], so it is tested
//! against an in-memory chain; [`RpcChain`] is the real one (`mb-signer`
//! over its socket, the RPC through `mb_chain::ChainRpc`).

use std::future::Future;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{DateTime, Utc};
use mb_service::Status;
use mb_service::status::AnchorStatus;
use mb_store::Store;
use mb_store::anchors::{self as sa, Batch, MAX_LEAVES};
use serde_json::json;

/// Under this the agenda asks the owner to fund the anchor wallet (0.005
/// SOL, about 990 anchors at the default fees: 5,060 lamports each). With
/// a floor set, the item comes at twice the floor if that is higher, so the
/// owner hears before anchoring stops.
pub const LOW_BALANCE_LAMPORTS: u64 = 5_000_000;
/// The floor `MB_ANCHOR_MIN_LAMPORTS` defaults to in the brain (0.01 SOL,
/// about a day and a half of anchors at one a minute).
pub const DEFAULT_MIN_LAMPORTS: u64 = 10_000_000;
/// Most batches one run sends (a backlog catches up a few at a time).
const MAX_BATCHES_PER_RUN: usize = 5;
/// Most landed batches one run fills the block time in for.
const MAX_BACKFILL_PER_RUN: i64 = 5;

/// Why the chain side couldn't do something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChainError {
    /// The signer has no anchor key (or doesn't answer the anchor ops).
    NoKey(String),
    /// The signer looked at the transaction and said no (a daily cap, its
    /// anchor policy).
    Refused(String),
    /// The signer or the RPC couldn't be reached or answered badly.
    Unavailable(String),
}

impl std::fmt::Display for ChainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChainError::NoKey(m) => write!(f, "no anchor key: {m}"),
            ChainError::Refused(m) => write!(f, "refused: {m}"),
            ChainError::Unavailable(m) => write!(f, "unavailable: {m}"),
        }
    }
}

/// A signed anchor transaction, ready to send.
#[derive(Clone, Debug)]
pub struct Signed {
    /// Base58.
    pub signature: String,
    /// The last block height its blockhash is valid at.
    pub valid_until: u64,
    /// The transaction's wire bytes.
    pub tx: Vec<u8>,
    /// The key that paid for and signed it (base58): the anchor key the
    /// signer holds now, which is what the batch records.
    pub payer: String,
}

/// What became of a sent transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Confirmed at `slot` (block time in Unix seconds); `err` when it
    /// landed and failed.
    Landed {
        slot: u64,
        block_time: Option<i64>,
        err: Option<String>,
    },
    /// Its blockhash expired without it landing: it never will.
    NotLanded,
    /// Not known yet.
    Unknown,
}

/// The chain as the job uses it.
pub trait AnchorChain: Send + Sync + 'static {
    /// The anchor key (base58).
    fn pubkey(&self) -> impl Future<Output = Result<String, ChainError>> + Send;
    /// The key's balance, lamports.
    fn balance(&self, key: &str) -> impl Future<Output = anyhow::Result<u64>> + Send;
    /// Builds the Memo transaction for `memo` on a fresh blockhash and has
    /// the signer sign it.
    fn sign(&self, memo: &str) -> impl Future<Output = Result<Signed, ChainError>> + Send;
    fn send(&self, tx: &Signed) -> impl Future<Output = anyhow::Result<()>> + Send;
    /// Waits (bounded) for `signature` to land or its blockhash to expire.
    fn confirm(&self, signature: &str, valid_until: u64) -> impl Future<Output = Outcome> + Send;
    /// Looks `signature` up once.
    fn lookup(&self, signature: &str, valid_until: u64) -> impl Future<Output = Outcome> + Send;
    /// The block time (Unix seconds) of a transaction that landed at
    /// `slot`, if the node knows it now.
    fn block_time(&self, signature: &str, slot: u64) -> impl Future<Output = Option<i64>> + Send;
}

/// Says in status that the job is off, and why.
pub fn off(status: &RwLock<Status>, network: &str, why: &str) {
    let mut st = status.write().unwrap();
    st.anchor.state = "off".into();
    st.anchor.detail = why.into();
    st.anchor.network = network.into();
}

pub struct Job<C> {
    pub chain: C,
    pub store: Store,
    pub status: Arc<RwLock<Status>>,
    /// mainnet, devnet or localnet.
    pub network: String,
    key: Option<String>,
    /// The only anchor key this job may anchor with, when set.
    pin: Option<String>,
    /// No batch is written or sent while the wallet holds less (0: none).
    floor: u64,
    /// The refusal in force (logged once, when it starts).
    refusing: Option<String>,
}

/// How far a batch got this run.
enum Step {
    Landed,
    /// Stop for this run, with the state and why.
    Stop(&'static str, String),
}

impl<C: AnchorChain> Job<C> {
    pub fn new(chain: C, store: Store, status: Arc<RwLock<Status>>, network: &str) -> Self {
        status.write().unwrap().anchor.network = network.into();
        Job {
            chain,
            store,
            status,
            network: network.into(),
            key: None,
            pin: None,
            floor: 0,
            refusing: None,
        }
    }

    /// Anchors only with `pin` (base58), the key published outside the
    /// brain; `None`: any key the signer holds. Shown in status.
    pub fn pinned(mut self, pin: Option<String>) -> Self {
        let pin = pin.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
        self.update(|a| a.pinned_key = pin.clone());
        self.pin = pin;
        self
    }

    /// Writes and sends nothing while the anchor wallet holds under
    /// `lamports` (or its balance can't be read). Shown in status.
    pub fn floor(mut self, lamports: u64) -> Self {
        self.update(|a| a.floor_lamports = lamports);
        self.floor = lamports;
        self
    }

    /// Why the pin refuses `key`, if it does.
    fn pin_refuses(&self, key: &str) -> Option<String> {
        let pin = self.pin.as_deref()?;
        if !valid_pubkey(pin) {
            return Some(format!(
                "refused: the pinned anchor key (MB_ANCHOR_PUBKEY_PINNED) {pin:?} isn't a Solana address; nothing is anchored until it is fixed"
            ));
        }
        (key != pin).then(|| {
            format!(
                "refused: the signer's anchor key {key} isn't the pinned key {pin} (MB_ANCHOR_PUBKEY_PINNED); nothing is anchored until they match"
            )
        })
    }

    /// Says `why` in status as `state`, logging it once when it starts.
    fn refuse(&mut self, state: &str, why: String) {
        if self.refusing.as_deref() != Some(why.as_str()) {
            tracing::error!(network = %self.network, reason = %why, "anchoring refuses to start");
            self.refusing = Some(why.clone());
        }
        self.set(state, why);
    }

    fn set(&self, state: &str, detail: impl Into<String>) {
        let mut st = self.status.write().unwrap();
        st.anchor.state = state.into();
        st.anchor.detail = detail.into();
    }

    fn update(&self, f: impl FnOnce(&mut AnchorStatus)) {
        f(&mut self.status.write().unwrap().anchor)
    }

    /// Runs on the setting's cadence until the process ends. The first run
    /// waits a minute, so a restart loop doesn't spend.
    pub async fn run(mut self) {
        self.set("waiting", "the first run starts a minute after the brain");
        tokio::time::sleep(Duration::from_secs(60)).await;
        loop {
            if let Err(e) = self.tick().await {
                tracing::warn!(error = %e, "anchoring run failed");
                self.set(
                    "failing",
                    format!("the run failed: {e}; trying again next run"),
                );
            }
            let every = mb_service::settings::load(&self.store.pg)
                .await
                .map(|s| s.i64("anchor.every_min"))
                .unwrap_or(10)
                .clamp(1, 1440);
            tokio::time::sleep(Duration::from_secs(every as u64 * 60)).await;
        }
    }

    /// Follows the key the signer actually signed with, when it changed.
    async fn follow_key(&mut self, payer: &str) {
        if self.key.as_deref() == Some(payer) {
            return;
        }
        tracing::info!(key = %payer, network = %self.network, "the signer's anchor key changed; anchoring with this one");
        self.key = Some(payer.to_string());
        self.update(|a| a.anchor_key = Some(payer.to_string()));
        let _ = self.balance(payer).await;
    }

    /// One run.
    pub async fn tick(&mut self) -> anyhow::Result<()> {
        self.update(|a| a.last_run_at = Some(mb_types::now_us()));
        // The key the signer holds now, asked every run: the pin and the
        // floor are checked against it, never against a key it held before.
        let key = match self.chain.pubkey().await {
            Ok(k) => {
                if self.key.as_deref() != Some(k.as_str()) {
                    tracing::info!(key = %k, network = %self.network, "anchoring with this key");
                    self.update(|a| a.anchor_key = Some(k.clone()));
                    self.key = Some(k.clone());
                }
                k
            }
            Err(e) => {
                if matches!(e, ChainError::NoKey(_)) {
                    self.key = None;
                    self.update(|a| a.anchor_key = None);
                }
                self.read_only().await?;
                match e {
                    ChainError::NoKey(why) => self.set(
                        "off",
                        format!("the signer has no anchor key ({why}); asking again next run"),
                    ),
                    ChainError::Unavailable(why) | ChainError::Refused(why) => self.set(
                        "failing",
                        format!(
                            "couldn't ask the signer for its anchor key ({why}); trying again next run"
                        ),
                    ),
                }
                return Ok(());
            }
        };
        if let Some(why) = self.pin_refuses(&key) {
            // Asked again next run: the signer may be given the right key.
            self.key = None;
            self.update(|a| a.anchor_key = None);
            self.read_only().await?;
            self.refuse("off", why);
            return Ok(());
        }
        let balance = self.balance(&key).await;
        if self.floor > 0 {
            let why = match balance {
                Some(b) if b >= self.floor => None,
                Some(b) => Some(format!(
                    "refused: the anchor wallet {key} holds {:.9} SOL, under the floor of {:.9} SOL (MB_ANCHOR_MIN_LAMPORTS); fund it and anchoring starts on the next run",
                    b as f64 / 1e9,
                    self.floor as f64 / 1e9
                )),
                None => Some(format!(
                    "refused: the anchor wallet {key}'s balance couldn't be read, so it can't be checked against the floor; trying again next run"
                )),
            };
            if let Some(why) = why {
                self.read_only().await?;
                self.refuse("paused", why);
                return Ok(());
            }
        }
        if self.refusing.take().is_some() {
            tracing::info!(network = %self.network, key = %key, "anchoring: the refusal no longer holds; anchoring");
        }
        let pg = self.store.pg.clone();
        let mut landed = 0;
        let mut stop = None;
        for _ in 0..MAX_BATCHES_PER_RUN {
            let b = match sa::pending(&pg, &self.network).await? {
                Some(b) => b,
                None => {
                    let leaves = sa::collect(&pg, &self.network, MAX_LEAVES).await?;
                    if leaves.is_empty() {
                        break;
                    }
                    let key = self.key.clone().unwrap_or_else(|| key.clone());
                    let b = sa::create_batch(&pg, &leaves, &self.network, Some(&key)).await?;
                    mb_store::community_pof::keep_tree(&pg, b.id).await;
                    tracing::info!(batch = b.id, records = b.count, "anchor batch written");
                    b
                }
            };
            match self.advance(&b).await? {
                Step::Landed => landed += 1,
                Step::Stop(state, why) => {
                    stop = Some((state, why));
                    break;
                }
            }
        }
        self.backfill().await?;
        self.refresh().await?;
        match stop {
            Some((state, why)) => self.set(state, why),
            None if landed > 0 => {
                self.set("waiting", format!("{landed} batch(es) landed this run"))
            }
            None => self.set("waiting", "nothing new to anchor"),
        }
        Ok(())
    }

    /// While nothing may be signed or sent (no key, the pin, the floor):
    /// what was already sent is still looked up, and recorded once it
    /// landed ([`Job::confirm_sent`]); missing block times are still filled
    /// in; the counts refreshed. So a seal that landed in time is never
    /// left `pending` past its flag's outcome for want of a lookup.
    async fn read_only(&mut self) -> anyhow::Result<()> {
        self.confirm_sent().await?;
        self.backfill().await?;
        self.refresh().await
    }

    /// The batches on this network that were sent (their signature
    /// recorded), oldest first, each looked up once: landed → recorded.
    /// Never signs or sends; stops at the first that hasn't landed.
    async fn confirm_sent(&mut self) -> anyhow::Result<usize> {
        let pg = self.store.pg.clone();
        let mut landed = 0;
        for _ in 0..MAX_BATCHES_PER_RUN {
            let Some(b) = sa::pending(&pg, &self.network).await? else {
                break;
            };
            let (Some(sig), Some(until)) = (b.signature.clone(), b.valid_until) else {
                break;
            };
            match self.chain.lookup(&sig, until as u64).await {
                Outcome::Landed {
                    slot,
                    block_time,
                    err: None,
                } => {
                    self.landed(&b, &sig, slot, block_time).await?;
                    landed += 1;
                }
                Outcome::Landed { err: Some(e), .. } => {
                    sa::note_error(&pg, b.id, &format!("the transaction failed on chain: {e}"))
                        .await?;
                    break;
                }
                Outcome::NotLanded | Outcome::Unknown => break,
            }
        }
        Ok(landed)
    }

    /// Takes one pending batch as far as it goes this run.
    async fn advance(&mut self, b: &Batch) -> anyhow::Result<Step> {
        let pg = &self.store.pg;
        if let (Some(sig), Some(until)) = (&b.signature, b.valid_until) {
            match self.chain.lookup(sig, until as u64).await {
                Outcome::Landed {
                    slot,
                    block_time,
                    err: None,
                } => {
                    self.landed(b, sig, slot, block_time).await?;
                    return Ok(Step::Landed);
                }
                Outcome::Landed { err: Some(e), .. } => {
                    sa::note_error(pg, b.id, &format!("the transaction failed on chain: {e}"))
                        .await?;
                }
                Outcome::NotLanded => {}
                Outcome::Unknown => {
                    return Ok(Step::Stop(
                        "running",
                        format!(
                            "batch {}: its transaction is in flight; looking again next run",
                            b.id
                        ),
                    ));
                }
            }
        }
        // (Re)send, on a fresh blockhash.
        self.set("running", format!("sending batch {}", b.id));
        let signed = match self.chain.sign(&b.memo).await {
            Ok(s) => s,
            Err(ChainError::Refused(why)) => {
                sa::note_error(pg, b.id, &format!("the signer refused: {why}")).await?;
                tracing::warn!(batch = b.id, reason = %why, "anchor refused by the signer");
                return Ok(Step::Stop("paused", format!("paused: {why}")));
            }
            Err(ChainError::NoKey(why)) => {
                self.key = None;
                self.update(|a| a.anchor_key = None);
                return Ok(Step::Stop(
                    "off",
                    format!("the signer has no anchor key ({why}); asking again next run"),
                ));
            }
            Err(e @ ChainError::Unavailable(_)) => {
                sa::note_error(pg, b.id, &e.to_string()).await?;
                return Ok(Step::Stop(
                    "failing",
                    format!("batch {}: the signer is {e}", b.id),
                ));
            }
        };
        // The key that really signed must be the pinned one; else nothing
        // is recorded or sent.
        if let Some(why) = self.pin_refuses(&signed.payer) {
            sa::note_error(pg, b.id, &why).await?;
            self.key = None;
            self.update(|a| a.anchor_key = None);
            if self.refusing.as_deref() != Some(why.as_str()) {
                tracing::error!(network = %self.network, reason = %why, "anchoring refuses to start");
                self.refusing = Some(why.clone());
            }
            return Ok(Step::Stop("off", why));
        }
        // Recorded before it is sent, so a restart finds it by signature;
        // with the key that really signed it.
        sa::mark_sent(
            pg,
            b.id,
            &signed.signature,
            signed.valid_until,
            &signed.payer,
        )
        .await?;
        self.follow_key(&signed.payer).await;
        let pg = &self.store.pg;
        if let Err(e) = self.chain.send(&signed).await {
            let e = mb_chain::strip_urls(&e.to_string());
            sa::note_error(pg, b.id, &format!("send failed: {e}")).await?;
            return Ok(Step::Stop(
                "failing",
                format!(
                    "batch {}: sending failed ({e}); looking it up next run",
                    b.id
                ),
            ));
        }
        match self
            .chain
            .confirm(&signed.signature, signed.valid_until)
            .await
        {
            Outcome::Landed {
                slot,
                block_time,
                err: None,
            } => {
                self.landed(b, &signed.signature, slot, block_time).await?;
                Ok(Step::Landed)
            }
            Outcome::Landed { err: Some(e), .. } => {
                sa::note_error(pg, b.id, &format!("the transaction failed on chain: {e}")).await?;
                Ok(Step::Stop(
                    "failing",
                    format!(
                        "batch {}: its transaction failed on chain ({e}); sending it again next run",
                        b.id
                    ),
                ))
            }
            Outcome::NotLanded => {
                sa::note_error(pg, b.id, "not landed before its blockhash expired").await?;
                Ok(Step::Stop(
                    "running",
                    format!("batch {}: not landed; sending it again next run", b.id),
                ))
            }
            Outcome::Unknown => Ok(Step::Stop(
                "running",
                format!(
                    "batch {}: sent, not confirmed yet; looking it up next run",
                    b.id
                ),
            )),
        }
    }

    async fn landed(
        &self,
        b: &Batch,
        sig: &str,
        slot: u64,
        block_time: Option<i64>,
    ) -> anyhow::Result<()> {
        let bt = block_time.and_then(|t| DateTime::<Utc>::from_timestamp(t, 0));
        sa::mark_landed(&self.store.pg, b.id, sig, slot, bt).await?;
        tracing::info!(batch = b.id, records = b.count, slot, "anchor batch landed");
        Ok(())
    }

    /// Fills in the block time of landed batches on this network whose time
    /// the node didn't know when they landed.
    async fn backfill(&self) -> anyhow::Result<()> {
        let pg = &self.store.pg;
        for b in sa::landed_without_time(pg, &self.network, MAX_BACKFILL_PER_RUN).await? {
            let (Some(sig), Some(slot)) = (&b.signature, b.slot) else {
                continue;
            };
            if let Some(t) = self.chain.block_time(sig, slot as u64).await
                && let Some(t) = DateTime::<Utc>::from_timestamp(t, 0)
                && sa::fill_block_time(pg, b.id, t).await?
            {
                tracing::info!(batch = b.id, "anchor batch: block time filled in");
            }
        }
        Ok(())
    }

    /// The anchor wallet's balance into status (and returned); under
    /// [`LOW_BALANCE_LAMPORTS`] (or twice the floor, if higher) an agenda
    /// item for the owner. `None` when it couldn't be read.
    async fn balance(&self, key: &str) -> Option<u64> {
        match self.chain.balance(key).await {
            Ok(lamports) => {
                self.update(|a| a.balance_lamports = Some(lamports));
                let alert = LOW_BALANCE_LAMPORTS.max(self.floor.saturating_mul(2));
                if lamports < alert
                    && let Err(e) = low_balance_item(&self.store, key, lamports, alert).await
                {
                    tracing::warn!(error = %e, "anchor: the low-balance agenda item failed");
                }
                Some(lamports)
            }
            Err(e) => {
                tracing::warn!(
                    error = %mb_chain::strip_urls(&e.to_string()),
                    "anchor: reading the wallet's balance failed"
                );
                None
            }
        }
    }

    /// The batch and waiting counts on this network into status.
    async fn refresh(&self) -> anyhow::Result<()> {
        let pg = &self.store.pg;
        let net = &self.network;
        let last = sa::latest(pg, net).await?;
        let landed = sa::last_landed(pg, net).await?;
        let waiting = sa::unbatched(pg, net).await? + sa::unlanded(pg, net).await?;
        self.update(|a| {
            a.last_batch = last.map(|b| b.id);
            a.last_landed_at = landed
                .and_then(|b| b.block_time.or(b.landed_at))
                .map(|t| t.timestamp_micros());
            a.pending_leaves = waiting.max(0) as u64;
        });
        Ok(())
    }
}

/// The agenda item asking the owner to fund the anchor wallet: one a day
/// at most once dismissed.
async fn low_balance_item(
    store: &Store,
    key: &str,
    lamports: u64,
    alert: u64,
) -> anyhow::Result<()> {
    let day = Utc::now().format("%Y-%m-%d").to_string();
    mb_store::mind::agenda_refresh(
        &store.pg,
        &format!("anchor:{key}"),
        "anchor_balance_low",
        &format!(
            "the anchor wallet {key} holds {:.6} SOL, under {:.3}: the owner funds it, or anchoring stops when the fees run out",
            lamports as f64 / 1e9,
            alert as f64 / 1e9
        ),
        4.5,
        &json!([{"anchor_key": key, "day": day}]),
        6 * 3600,
    )
    .await?;
    Ok(())
}

/// Whether `s` is a Solana address (base58 of 32 bytes).
pub fn valid_pubkey(s: &str) -> bool {
    s.parse::<mb_chain::Address>().is_ok()
}

/// The real chain: the signer's anchor key over its socket, the RPC
/// through `mb_chain::ChainRpc`.
/// How many times `getTransaction` is asked for a block time before
/// `getBlockTime`.
const BLOCK_TIME_TRIES: usize = 5;

pub struct RpcChain {
    pub rpc: mb_chain::ChainRpc,
    pub signer: mb_chain::SocketSigner,
    /// Compute-unit price, micro-lamports.
    pub cu_price: u64,
    /// How long a confirmation waits.
    pub confirm_wait: Duration,
    pub poll: Duration,
}

impl RpcChain {
    pub fn new(rpc: mb_chain::ChainRpc, signer: mb_chain::SocketSigner, cu_price: u64) -> Self {
        RpcChain {
            rpc,
            signer,
            cu_price,
            confirm_wait: Duration::from_secs(60),
            poll: Duration::from_secs(2),
        }
    }

    fn sig(s: &str) -> Option<mb_chain::Signature> {
        s.parse().ok()
    }

    /// The block time of a transaction that landed at `slot`: from
    /// `getTransaction`, asked a few times (the node may index it a little
    /// after it reports it confirmed), else `getBlockTime(slot)`. None if
    /// the node can't say yet (a later run fills it in).
    async fn time_of(&self, sig: &mb_chain::Signature, slot: u64) -> Option<i64> {
        for i in 0..BLOCK_TIME_TRIES {
            match self.rpc.transaction_memos(sig).await {
                Ok(Some(t)) if t.block_time.is_some() => return t.block_time,
                Ok(_) => {}
                Err(e) => {
                    tracing::debug!(error = %mb_chain::strip_urls(&e.to_string()), "anchor: block time");
                }
            }
            if i + 1 < BLOCK_TIME_TRIES {
                tokio::time::sleep(self.poll).await;
            }
        }
        match self.rpc.call("getBlockTime", json!([slot])).await {
            Ok(v) => v.as_i64(),
            Err(e) => {
                tracing::debug!(error = %mb_chain::strip_urls(&e.to_string()), "anchor: getBlockTime");
                None
            }
        }
    }

    /// Runs a signer call off the async threads (the socket is blocking).
    async fn signer<T: Send + 'static>(
        &self,
        f: impl FnOnce(mb_chain::SocketSigner) -> Result<T, mb_chain::SignError> + Send + 'static,
    ) -> Result<T, ChainError> {
        let s = self.signer.clone();
        match tokio::task::spawn_blocking(move || f(s)).await {
            Ok(r) => r.map_err(|e| match e {
                mb_chain::SignError::Refused(r) => ChainError::Refused(r),
                mb_chain::SignError::NoAnchorKey => ChainError::NoKey("no anchor key".into()),
                mb_chain::SignError::Unavailable(m) => ChainError::Unavailable(m),
            }),
            Err(e) => Err(ChainError::Unavailable(e.to_string())),
        }
    }
}

impl AnchorChain for RpcChain {
    async fn pubkey(&self) -> Result<String, ChainError> {
        self.signer(|s| s.anchor_pubkey())
            .await
            .map(|i| i.pubkey.to_string())
    }

    async fn balance(&self, key: &str) -> anyhow::Result<u64> {
        let v = self
            .rpc
            .call("getBalance", json!([key, {"commitment": "confirmed"}]))
            .await?;
        v["value"]
            .as_u64()
            .ok_or_else(|| anyhow::anyhow!("getBalance: no value"))
    }

    async fn sign(&self, memo: &str) -> Result<Signed, ChainError> {
        let payer: mb_chain::Address = self.signer(|s| s.anchor_pubkey()).await?.pubkey;
        let b = self.rpc.latest_blockhash().await.map_err(|e| {
            ChainError::Unavailable(format!(
                "no blockhash: {}",
                mb_chain::strip_urls(&e.to_string())
            ))
        })?;
        let tx = mb_chain::anchor_tx(&payer, memo, b.hash, self.cu_price);
        let (signed, sig) = self.signer(move |s| s.sign_anchor(tx)).await?;
        // The fee payer is the only signer: the key that signed it.
        let payer = signed
            .message
            .static_account_keys()
            .first()
            .copied()
            .unwrap_or(payer);
        Ok(Signed {
            signature: sig.to_string(),
            valid_until: b.last_valid_block_height,
            tx: mb_chain::encode_tx(&signed),
            payer: payer.to_string(),
        })
    }

    async fn send(&self, tx: &Signed) -> anyhow::Result<()> {
        let tx = mb_chain::decode_tx(&tx.tx)?;
        self.rpc.send(&tx).await?;
        Ok(())
    }

    async fn confirm(&self, signature: &str, valid_until: u64) -> Outcome {
        let Some(sig) = Self::sig(signature) else {
            return Outcome::Unknown;
        };
        let deadline = std::time::Instant::now() + self.confirm_wait;
        match self
            .rpc
            .confirm(&sig, valid_until, deadline, self.poll)
            .await
        {
            mb_chain::Confirmation::Landed { slot, err } => Outcome::Landed {
                slot,
                block_time: match err {
                    None => self.time_of(&sig, slot).await,
                    Some(_) => None,
                },
                err,
            },
            mb_chain::Confirmation::NotLanded => Outcome::NotLanded,
            mb_chain::Confirmation::Unknown => Outcome::Unknown,
        }
    }

    async fn lookup(&self, signature: &str, valid_until: u64) -> Outcome {
        let Some(sig) = Self::sig(signature) else {
            return Outcome::NotLanded;
        };
        match self.rpc.signature_status(&sig).await {
            Ok(Some(s)) if s.confirmation != "processed" => Outcome::Landed {
                slot: s.slot,
                block_time: match s.err {
                    None => self.time_of(&sig, s.slot).await,
                    Some(_) => None,
                },
                err: s.err,
            },
            Ok(None) => match self.rpc.block_height().await {
                // Expired: one last look, in case it landed between reads.
                Ok(h) if h > valid_until => match self.rpc.signature_status(&sig).await {
                    Ok(None) => Outcome::NotLanded,
                    _ => Outcome::Unknown,
                },
                _ => Outcome::Unknown,
            },
            _ => Outcome::Unknown,
        }
    }

    async fn block_time(&self, signature: &str, slot: u64) -> Option<i64> {
        let sig = Self::sig(signature)?;
        self.time_of(&sig, slot).await
    }
}

#[cfg(test)]
mod tests;
