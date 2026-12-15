//! The live executor (Phase 6, 6.4 and 6.5), linked only by the
//! `mb-engine` binary: the engine library stays free of Solana crates.
//!
//! It runs on its own thread with its own tokio runtime, never on the
//! decision thread. The decision thread hands it each live intent the core
//! takes out ([`Executor::submit`], non-blocking) and publishes a snapshot
//! of the core's live positions now and then ([`Executor::publish`]); the
//! executor hands back what it finds ([`Out`]) through a callback, which
//! the engine turns into decision-thread inputs (journaled there).
//!
//! **Per intent** ([`run`]): the pools' accounts (pool and global config,
//! cached per pool, dropped on failure) → a blockhash → [`mb_chain::build`]
//! with the signer's authority ([`authority`]: `Direct`, or a Swig wallet
//! through `mb_swig::ix::wrap`, chosen from the signer's `{"op":"mandate"}`)
//! → signed by `mb-signer` → the signature written to the state file
//! ([`state`], fsynced) → sent → confirmed until its blockhash's last valid
//! height → the fill read from the chain → a `LiveFill`: `Landed`, `Failed`
//! (landed, fees paid, nothing traded), `NotLanded` (never landed, or never
//! sent), `Unknown` (couldn't tell before the deadline). Nothing is ever
//! sent twice: a not-landed exit is retried by the core, as a new intent
//! with a fresh blockhash; a not-landed entry is not retried.
//!
//! **Reconciliation** ([`reconcile`]): at start, every `reconcile_every`
//! while any live position is open or unresolved, and after every result.
//! A live intent with no result whose transaction this process isn't
//! handling is resolved from the state file: looked up by signature
//! (landed → its fill; expired → not landed), or not landed if it was
//! never signed. Then the wallet's token balances (`getTokenAccountsByOwner`)
//! are compared with the positions in every token the live policies hold
//! or have traded, skipping tokens with a transaction in flight: a
//! difference nothing explains is reported ([`Out::Balance`], which blocks
//! the token in the core, and the `mismatch` state in [`Executor::status`])
//! until the two agree again.
//!
//! No URL (they can carry API keys) is ever logged or put in an error.

pub mod authority;
mod reconcile;
mod run;
pub mod state;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, bail};
use mb_chain::build::ComputeUnits;
use mb_chain::programs::HELIUS_SENDER_TIP_ACCOUNTS;
use mb_chain::{Address, Tip};
use mb_contracts::LiveExecStats;
use mb_contracts::exec::{FeeBps, Intent, LiveBalance, LiveFill};
use mb_types::{InstrumentId, Pubkey};
use tokio::sync::mpsc;

/// What the executor needs to know, from the environment in production
/// ([`Config::from_env`]).
#[derive(Clone)]
pub struct Config {
    /// The JSON-RPC endpoint (may carry a key: never logged).
    pub rpc_url: String,
    /// Helius's sender, for sends (needs a tip), if set.
    pub sender_url: Option<String>,
    pub signer_socket: PathBuf,
    /// Jupiter (hop legs in USDC mode): API base and key; both optional.
    pub jupiter_url: Option<String>,
    pub jupiter_key: Option<String>,
    /// Intent → signature, so a restart can resolve what was in flight.
    pub state_file: PathBuf,
    /// A fixed priority bid (micro-lamports per CU) instead of the core's
    /// (its cost model on recent fees).
    pub priority: Option<u64>,
    /// The tip, if any (required by the sender; off without it).
    pub tip: Option<Tip>,
    /// How long to wait for a confirmation before reporting unknown
    /// (under the core's 90 s deadline).
    pub confirm_timeout: Duration,
    /// Status polls while confirming.
    pub poll: Duration,
    /// How often to reconcile while live positions are open.
    pub reconcile_every: Duration,
    /// The executor's own clock tick (reconciliation checks).
    pub tick: Duration,
    pub compute: ComputeUnits,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("sender", &self.sender_url.is_some())
            .field("signer_socket", &self.signer_socket)
            .field("state_file", &self.state_file)
            .field("priority", &self.priority)
            .field("tip", &self.tip.map(|t| t.lamports))
            .field("confirm_timeout", &self.confirm_timeout)
            .field("reconcile_every", &self.reconcile_every)
            .finish_non_exhaustive()
    }
}

/// Helius's sender wants at least this tip (lamports).
pub const SENDER_MIN_TIP: u64 = 1_000_000;

impl Config {
    /// Defaults around an RPC URL and a signer socket.
    pub fn new(rpc_url: impl Into<String>, signer_socket: impl Into<PathBuf>) -> Self {
        Self {
            rpc_url: rpc_url.into(),
            sender_url: None,
            jupiter_url: None,
            jupiter_key: None,
            signer_socket: signer_socket.into(),
            state_file: PathBuf::from("data/live-signatures.jsonl"),
            priority: None,
            tip: None,
            confirm_timeout: Duration::from_secs(60),
            poll: Duration::from_millis(400),
            reconcile_every: Duration::from_secs(30),
            tick: Duration::from_millis(250),
            compute: ComputeUnits::default(),
        }
    }

    /// From the environment (`get` reads a variable):
    /// - `MB_SOLANA_RPC_URL`, else Helius mainnet with `HELIUS_API_KEY`;
    /// - `MB_LIVE_SENDER_URL`: Helius's sender (optional);
    /// - `MB_JUPITER_URL`, `JUPITER_API_KEY`: Jupiter, for hop legs (optional);
    /// - `MB_SIGNER_SOCKET` (default `data/signer.sock`);
    /// - `MB_LIVE_STATE` (default `data/live-signatures.jsonl`);
    /// - `MB_LIVE_PRIORITY_MICRO_LAMPORTS`: a fixed bid (default: the
    ///   core's, from recent fees);
    /// - `MB_LIVE_TIP_LAMPORTS`: the tip, to Helius's sender's first tip
    ///   account (default 1,000,000 with the sender, none without);
    /// - `MB_LIVE_CONFIRM_S` (default 60), `MB_LIVE_RECONCILE_S` (30).
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let get = |k: &str| get(k).filter(|v| !v.is_empty());
        let rpc = match (get("MB_SOLANA_RPC_URL"), get("HELIUS_API_KEY")) {
            (Some(u), _) => u,
            (None, Some(k)) => format!("https://mainnet.helius-rpc.com/?api-key={k}"),
            (None, None) => bail!("no RPC: set MB_SOLANA_RPC_URL or HELIUS_API_KEY"),
        };
        let mut c = Self::new(
            rpc,
            get("MB_SIGNER_SOCKET").unwrap_or_else(|| "data/signer.sock".into()),
        );
        c.sender_url = get("MB_LIVE_SENDER_URL");
        c.jupiter_url = get("MB_JUPITER_URL");
        c.jupiter_key = get("JUPITER_API_KEY");
        if let Some(s) = get("MB_LIVE_STATE") {
            c.state_file = s.into();
        }
        let num = |k: &str| -> Result<Option<u64>> {
            match get(k) {
                None => Ok(None),
                Some(v) => match v.parse() {
                    Ok(n) => Ok(Some(n)),
                    Err(_) => bail!("{k} must be a whole number"),
                },
            }
        };
        c.priority = num("MB_LIVE_PRIORITY_MICRO_LAMPORTS")?;
        let tip = num("MB_LIVE_TIP_LAMPORTS")?.unwrap_or(if c.sender_url.is_some() {
            SENDER_MIN_TIP
        } else {
            0
        });
        if c.sender_url.is_some() && tip < SENDER_MIN_TIP {
            bail!("Helius's sender needs a tip of at least {SENDER_MIN_TIP} lamports");
        }
        c.tip = (tip > 0).then_some(Tip {
            account: HELIUS_SENDER_TIP_ACCOUNTS[0],
            lamports: tip,
        });
        if let Some(s) = num("MB_LIVE_CONFIRM_S")? {
            c.confirm_timeout = Duration::from_secs(s.clamp(5, 85));
        }
        if let Some(s) = num("MB_LIVE_RECONCILE_S")? {
            c.reconcile_every = Duration::from_secs(s.max(1));
        }
        Ok(c)
    }
}

/// A pool a route trades in, as the core describes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolRef {
    pub id: InstrumentId,
    pub pool: Pubkey,
    pub fees: FeeBps,
}

/// One live intent and what building it needs.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    pub intent: Intent,
    pub pools: Vec<PoolRef>,
    /// The policy's slippage limit for an entry's `min_out`.
    pub max_slippage_bps: u32,
    /// The core's priority bid (micro-lamports per CU), unless the config
    /// fixes one.
    pub priority_micro_lamports: u64,
}

/// A live position as the core holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub position: u64,
    pub asset: Pubkey,
    /// Raw units held.
    pub base: u64,
    /// The live intent waiting for its result, if any.
    pub pending: Option<Intent>,
}

/// The core's live positions, as of `applied` executor results applied.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub positions: Vec<Held>,
    /// How many of the executor's [`Out`]s the core has applied (since this
    /// executor started): balances are compared only once it has them all.
    pub applied: u64,
}

/// What the executor hands back to the decision thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Fill(LiveFill),
    Balance(LiveBalance),
}

/// The running executor. Dropping it stops it (transactions in flight are
/// abandoned mid-way, as a crash would: their signatures are in the state
/// file, and the next executor's reconciliation resolves them).
pub struct Executor {
    tx: Option<mpsc::UnboundedSender<Order>>,
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

pub(crate) struct Shared {
    snapshot: Mutex<Option<Snapshot>>,
    status: Mutex<LiveExecStats>,
}

impl Executor {
    /// Starts the executor's thread. `out` is called (on that thread) with
    /// each result, in order.
    pub fn start(cfg: Config, out: impl FnMut(Out) + Send + 'static) -> Result<Self> {
        let state = state::StateFile::open(&cfg.state_file)?;
        let shared = Arc::new(Shared {
            snapshot: Mutex::new(None),
            status: Mutex::new(LiveExecStats {
                state: "ok".into(),
                ..Default::default()
            }),
        });
        let (tx, rx) = mpsc::unbounded_channel();
        let sh = shared.clone();
        let thread = std::thread::Builder::new()
            .name("live".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .thread_name("live-rt")
                    .build()
                    .expect("the live executor's runtime");
                rt.block_on(run::run(cfg, state, sh, rx, Box::new(out)));
                // Dropping the runtime abandons whatever is still in flight.
            })?;
        Ok(Self {
            tx: Some(tx),
            shared,
            thread: Some(thread),
        })
    }

    /// Hands over a live intent. Never blocks.
    pub fn submit(&self, order: Order) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(order);
        }
    }

    /// The core's live positions now (the latest replaces any earlier).
    pub fn publish(&self, s: Snapshot) {
        *self.shared.snapshot.lock().unwrap() = Some(s);
    }

    pub fn status(&self) -> LiveExecStats {
        self.shared.status.lock().unwrap().clone()
    }
}

impl Drop for Executor {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// An `mb_types` key as an SDK address.
pub(crate) fn addr(p: &Pubkey) -> Address {
    mb_chain::addr(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(vars: &[(&str, &str)]) -> Result<Config> {
        let m: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_env(|k| m.get(k).cloned())
    }

    #[test]
    fn config_from_the_environment() {
        assert!(cfg(&[]).is_err(), "no RPC");
        let c = cfg(&[("HELIUS_API_KEY", "KEY-123")]).unwrap();
        assert!(c.rpc_url.ends_with("KEY-123"));
        assert_eq!(c.tip, None, "no tip without the sender");
        assert_eq!(c.signer_socket, PathBuf::from("data/signer.sock"));
        assert!(!format!("{c:?}").contains("KEY-123"), "never printed");
        let c = cfg(&[
            ("MB_SOLANA_RPC_URL", "http://127.0.0.1:1/"),
            ("MB_LIVE_SENDER_URL", "http://127.0.0.1:2/"),
            ("MB_LIVE_PRIORITY_MICRO_LAMPORTS", "5000"),
            ("MB_LIVE_CONFIRM_S", "200"),
        ])
        .unwrap();
        assert_eq!(c.tip.map(|t| t.lamports), Some(SENDER_MIN_TIP));
        assert_eq!(c.priority, Some(5000));
        assert_eq!(c.confirm_timeout, Duration::from_secs(85), "under 90 s");
        assert!(
            cfg(&[
                ("MB_SOLANA_RPC_URL", "x"),
                ("MB_LIVE_SENDER_URL", "y"),
                ("MB_LIVE_TIP_LAMPORTS", "10"),
            ])
            .is_err(),
            "the sender needs its tip"
        );
        assert!(cfg(&[("MB_SOLANA_RPC_URL", "x"), ("MB_LIVE_TIP_LAMPORTS", "a")]).is_err());
    }
}
