//! The mandate panel's service side (Phase 6, 6.3 and 6.11): what the
//! brain's session key may do, on chain and in `mb-signer`, and the owner's
//! transactions that set it up.
//!
//! The owner's wallet signs every change in the browser (the wallet
//! adapter); the brain only builds the unsigned transaction (with
//! `mb_swig::owner`, the owner as fee payer, a recent blockhash) and, once
//! the wallet has sent it, confirms it and refreshes. The brain never sees
//! the owner's key.
//!
//! - `GET /api/mandate` (public, like the other reads): the network, the
//!   signer's session key and mandate (over its socket: `pubkey`,
//!   `mandate`), and the Swig wallet's state on chain: balance, roles, each
//!   limit and what's left of it now.
//! - `POST /api/mandate/tx` (owner): `{action, owner, limits?, lamports?}`
//!   → `{tx (base64, unsigned), summary, lines, …}`. Actions: `create` (a
//!   Swig wallet with the owner as root and the brain's role, one
//!   transaction), `update` (new limits: the role replaced, or granted
//!   again after a revoke), `revoke`, `fund` (SOL from the owner to the
//!   wallet), `withdraw` (SOL back, through the owner's root role).
//!   `limits`: `{sol_per_window (SOL), window_hours?, tokens: [{mint,
//!   amount (in the token's units), symbol?}]}`. Swig lets the role move a
//!   token out of the wallet (sell it) only if it has a limit for that
//!   mint, so the token list is how the owner chooses what the brain may
//!   sell; wSOL follows `sol_per_window`.
//! - `POST /api/mandate/sent` (owner): `{signature}` → waits for the
//!   transaction to confirm, checks it is one the brain built (its accounts
//!   name the owner and the Swig wallet), re-reads the wallet, rewrites the
//!   signer's mandate file from the role on chain and asks the signer to
//!   `reload`. Calling it again for the same signature is harmless.
//!
//! The network (devnet for 6.8, mainnet later) is `MB_MANDATE_NETWORK`;
//! its RPC comes from the brain's settings and is never logged or shown.
//! State the brain keeps per network (the Swig wallet's address, the owner,
//! transactions built but not yet sent, the last results) is in
//! `<data dir>/mandate/<network>.json`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use chrono::Utc;
use mb_chain::{Address, ChainRpc, Confirmation, Instruction, Signature, VersionedTransaction};
use mb_swig::ix::{ROOT_ROLE, SwigWallet};
use mb_swig::mandate::{self as sm, Mandate, Mode, NamedProgram, QuoteAsset};
use mb_swig::owner;
use mb_swig::programs::{TOKEN, TOKEN_2022, USDC_MINT, WSOL_MINT};
use mb_swig::state::{ActionView, ConfigView, RoleView};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use solana_message::{Message, VersionedMessage};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::{Caller, Result, Service, ServiceError};

pub const FORMAT: &str = "mb-mandate-view/1";
const STATE_SCHEMA: &str = "mb-mandate-state/1";
/// Solana's limit for a whole transaction.
pub const PACKET: usize = 1232;
/// Slots per hour at 400 ms.
const SLOTS_PER_HOUR: f64 = 9_000.0;
/// Most SOL per window the panel accepts (a typo guard, not a policy).
const MAX_SOL_PER_WINDOW: f64 = 1_000.0;
const HISTORY: usize = 20;
const PENDING: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Network {
    Devnet,
    Mainnet,
    /// A local validator or the twin (tests).
    Localnet,
}

impl Network {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "devnet" => Some(Self::Devnet),
            "mainnet" | "mainnet-beta" => Some(Self::Mainnet),
            "localnet" | "localhost" => Some(Self::Localnet),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Devnet => "devnet",
            Self::Mainnet => "mainnet",
            Self::Localnet => "localnet",
        }
    }

    /// The cluster's public endpoint. The browser hands it to the wallet
    /// adapter only so the wallet knows which cluster to send to (wallets
    /// send through their own RPC); the brain's own RPC is never shown.
    pub fn public_rpc(self) -> &'static str {
        match self {
            Self::Devnet => "https://api.devnet.solana.com",
            Self::Mainnet => "https://api.mainnet-beta.solana.com",
            Self::Localnet => "http://127.0.0.1:8899",
        }
    }

    /// The wallet-standard chain id.
    pub fn chain(self) -> &'static str {
        match self {
            Self::Devnet => "solana:devnet",
            Self::Mainnet => "solana:mainnet",
            Self::Localnet => "solana:localnet",
        }
    }
}

/// Where the mandate's pieces are.
pub struct MandateConfig {
    pub network: Network,
    /// The network's RPC (URL never shown).
    pub rpc: ChainRpc,
    /// `mb-signer`'s socket (`MB_SIGNER_SOCKET`).
    pub signer_socket: PathBuf,
    /// The signer's mandate file (`MB_SIGNER_MANDATE`), which the brain
    /// rewrites from the chain.
    pub mandate_file: PathBuf,
    /// The brain's data directory (state in `mandate/<network>.json`).
    pub data_dir: PathBuf,
    /// How long `sent` waits for a confirmation before saying "unknown";
    /// then, for a landed one, up to this long again (at most `READ_WAIT`)
    /// for the node to return the transaction.
    pub confirm_wait: Duration,
    pub poll: Duration,
}

/// The longest `sent` keeps asking for a landed transaction the node
/// hasn't indexed yet, and the longest pause between two asks.
const READ_WAIT: Duration = Duration::from_secs(25);
const READ_PAUSE_MAX: Duration = Duration::from_secs(4);

/// How long `GET /api/mandate`'s answer is reused (it reads the chain and
/// the signer; any owner action forgets it at once).
pub const VIEW_TTL: Duration = Duration::from_secs(10);

pub struct Mandates {
    cfg: MandateConfig,
    /// One owner action at a time (the state file).
    lock: tokio::sync::Mutex<()>,
    /// The public view's last answer, and one read of it at a time.
    view_cache: std::sync::Mutex<Option<(Instant, Value)>>,
    view_gate: tokio::sync::Mutex<()>,
    /// Bumped by every forget: a read that a forget overtook isn't kept.
    view_gen: std::sync::atomic::AtomicU64,
    /// The owner's exit reserve (`signer.exit_reserve_sol`), lamports: put
    /// in every mandate the brain writes for the signer.
    exit_reserve: std::sync::atomic::AtomicU64,
}

/// The service's mandate support: running, or why not.
pub type Slot = std::result::Result<Arc<Mandates>, String>;

// ---- state kept by the brain ----

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
struct State {
    schema: String,
    #[serde(default)]
    owner: Option<String>,
    #[serde(default)]
    config: Option<String>,
    #[serde(default)]
    wallet: Option<String>,
    /// Transactions built and not yet seen sent.
    #[serde(default)]
    pending: Vec<Pending>,
    /// Names the owner gave mints.
    #[serde(default)]
    labels: BTreeMap<String, Label>,
    #[serde(default)]
    history: Vec<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Pending {
    action: String,
    owner: String,
    config: String,
    wallet: String,
    built_at: i64,
    last_valid_block_height: u64,
    summary: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Label {
    symbol: String,
    decimals: u8,
}

// ---- requests ----

#[derive(Clone, Debug, Deserialize)]
pub struct TxRequest {
    pub action: String,
    pub owner: String,
    #[serde(default)]
    pub limits: Option<Limits>,
    #[serde(default)]
    pub lamports: Option<u64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Limits {
    /// SOL that may leave the wallet per window (native and wrapped).
    pub sol_per_window: f64,
    #[serde(default)]
    pub window_hours: Option<f64>,
    /// Other tokens the brain may move out (sell or spend), per window, in
    /// the token's own units.
    #[serde(default)]
    pub tokens: Vec<TokenLimit>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TokenLimit {
    pub mint: String,
    pub amount: f64,
    #[serde(default)]
    pub symbol: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SentRequest {
    pub signature: String,
}

fn bad(m: impl Into<String>) -> ServiceError {
    ServiceError::BadRequest(m.into())
}
fn conflict(m: impl Into<String>) -> ServiceError {
    ServiceError::Conflict(m.into())
}
fn addr(s: &str, what: &str) -> Result<Address> {
    s.trim()
        .parse()
        .map_err(|_| bad(format!("{what} is not a Solana address")))
}
fn short(a: &str) -> String {
    if a.len() > 10 {
        format!("{}…{}", &a[..4], &a[a.len() - 4..])
    } else {
        a.to_string()
    }
}
fn sol(lamports: u64) -> String {
    let s = format!("{:.4}", lamports as f64 / 1e9);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s} SOL")
}
fn units(raw: u64, decimals: u8) -> String {
    let v = raw as f64 / 10f64.powi(decimals as i32);
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The names of the programs C2 allows, by address.
fn program_name(id: &Address) -> String {
    Mandate::c2_default()
        .programs
        .into_iter()
        .find(|p| &p.id == id)
        .map(|p| p.name)
        .unwrap_or_else(|| short(&id.to_string()))
}

// ---- the signer's socket ----

/// One request to `mb-signer`; an error says why in plain words.
pub async fn ask_signer(path: &Path, req: &Value) -> std::result::Result<Value, String> {
    let work = async {
        let s = tokio::net::UnixStream::connect(path)
            .await
            .map_err(|_| "no signer is running (start mb-signer)".to_string())?;
        let (r, mut w) = s.into_split();
        let mut line = req.to_string();
        line.push('\n');
        w.write_all(line.as_bytes())
            .await
            .map_err(|e| format!("the signer closed the connection: {e}"))?;
        let mut answer = String::new();
        BufReader::new(r)
            .read_line(&mut answer)
            .await
            .map_err(|e| format!("the signer didn't answer: {e}"))?;
        serde_json::from_str::<Value>(&answer).map_err(|_| "the signer's answer isn't JSON".into())
    };
    tokio::time::timeout(Duration::from_secs(3), work)
        .await
        .map_err(|_| "the signer didn't answer in 3 s".to_string())?
}

/// What the signer says: its key, its mandate and what's left locally.
#[derive(Clone, Debug, Default, Serialize)]
pub struct SignerView {
    pub running: bool,
    pub session_key: Option<String>,
    pub mandate: Option<Value>,
    pub left: Option<Value>,
    pub error: Option<String>,
}

impl Mandates {
    pub fn new(cfg: MandateConfig) -> Self {
        Self {
            cfg,
            lock: Default::default(),
            view_cache: Default::default(),
            view_gate: Default::default(),
            view_gen: Default::default(),
            exit_reserve: sm::default_exit_reserve().into(),
        }
    }

    /// [`Mandates::view`], reused for [`VIEW_TTL`]; concurrent askers share
    /// one read (a public route must not make a chain read per request).
    pub async fn cached_view(&self) -> Value {
        let fresh = || {
            self.view_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .filter(|(at, _)| at.elapsed() < VIEW_TTL)
                .map(|(_, v)| v.clone())
        };
        if let Some(v) = fresh() {
            return v;
        }
        let _one = self.view_gate.lock().await;
        if let Some(v) = fresh() {
            return v;
        }
        let gen_before = self.view_gen.load(std::sync::atomic::Ordering::SeqCst);
        let v = self.view().await;
        let mut cache = self.view_cache.lock().unwrap_or_else(|e| e.into_inner());
        // An owner action ended while it was read: it may show the old
        // mandate, so it isn't kept.
        if self.view_gen.load(std::sync::atomic::Ordering::SeqCst) == gen_before {
            *cache = Some((Instant::now(), v.clone()));
        }
        v
    }

    /// Forgets the cached view; called once an owner action's changes are
    /// all made (the signer reloaded), so no read from before them stays.
    fn forget_view(&self) {
        let mut cache = self.view_cache.lock().unwrap_or_else(|e| e.into_inner());
        self.view_gen
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        *cache = None;
    }

    /// The owner's exit reserve, lamports: kept for every later rewrite,
    /// and written into the signer's mandate now (the signer reloads it).
    /// No mandate file yet: it goes in when the mandate is first written.
    pub async fn apply_exit_reserve(&self, lamports: u64) -> Value {
        self.exit_reserve
            .store(lamports, std::sync::atomic::Ordering::SeqCst);
        let v = self.write_exit_reserve(lamports).await;
        // After the signer has reloaded (or refused): a read from before
        // isn't kept.
        self.forget_view();
        v
    }

    async fn write_exit_reserve(&self, lamports: u64) -> Value {
        let _g = self.lock.lock().await;
        let Some(mut m) = std::fs::read_to_string(&self.cfg.mandate_file)
            .ok()
            .and_then(|s| Mandate::from_json(&s).ok())
        else {
            return json!({"written": false, "reloaded": false,
                "note": "The signer has no mandate yet: the reserve goes in when it is written."});
        };
        if m.exit_reserve_lamports == lamports {
            return json!({"written": false, "reloaded": false, "note": "The signer already has it."});
        }
        m.exit_reserve_lamports = lamports;
        if let Err(e) = write_atomic(&self.cfg.mandate_file, m.to_json().as_bytes()) {
            tracing::warn!(error = %e, "writing the signer's mandate");
            return json!({"written": false, "reloaded": false,
                "note": "The signer's mandate file couldn't be written."});
        }
        match ask_signer(&self.cfg.signer_socket, &json!({"op": "reload"})).await {
            Ok(v) if v["ok"] == true => json!({"written": true, "reloaded": true}),
            Ok(v) => json!({"written": true, "reloaded": false,
                "note": format!("The signer kept its old mandate: {}", v["error"].as_str().unwrap_or("refused"))}),
            Err(e) => json!({"written": true, "reloaded": false,
                "note": format!("Written; the signer will read it when it starts ({e}).")}),
        }
    }

    pub fn network(&self) -> Network {
        self.cfg.network
    }

    pub(crate) fn rpc(&self) -> &ChainRpc {
        &self.cfg.rpc
    }

    pub(crate) fn signer_socket(&self) -> &Path {
        &self.cfg.signer_socket
    }

    pub(crate) fn data_dir(&self) -> &Path {
        &self.cfg.data_dir
    }

    /// The mandate the signer holds now (its `mandate` op), or why not.
    pub async fn signer_mandate(&self) -> std::result::Result<Mandate, String> {
        let v = ask_signer(&self.cfg.signer_socket, &json!({"op": "mandate"})).await?;
        Mandate::from_json(&v["mandate"].to_string())
            .map_err(|e| format!("the signer's mandate doesn't parse: {e}"))
    }

    fn state_path(&self) -> PathBuf {
        self.cfg
            .data_dir
            .join("mandate")
            .join(format!("{}.json", self.cfg.network.name()))
    }

    fn load(&self) -> State {
        std::fs::read_to_string(self.state_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| State {
                schema: STATE_SCHEMA.into(),
                ..Default::default()
            })
    }

    fn save(&self, s: &State) -> Result<()> {
        self.forget_view();
        let p = self.state_path();
        write_atomic(
            &p,
            &serde_json::to_vec_pretty(s).map_err(anyhow::Error::from)?,
        )?;
        Ok(())
    }

    pub async fn signer(&self) -> SignerView {
        let p = &self.cfg.signer_socket;
        let key = match ask_signer(p, &json!({"op": "pubkey"})).await {
            Ok(v) if v["ok"] == true => v["pubkey"].as_str().map(str::to_string),
            Ok(v) => {
                return SignerView {
                    running: true,
                    error: Some(v["error"].as_str().unwrap_or("refused").to_string()),
                    ..Default::default()
                };
            }
            Err(e) => {
                return SignerView {
                    error: Some(e),
                    ..Default::default()
                };
            }
        };
        let m = ask_signer(p, &json!({"op": "mandate"})).await.ok();
        SignerView {
            running: true,
            session_key: key,
            mandate: m.as_ref().map(|v| v["mandate"].clone()),
            left: m.as_ref().map(|v| v["left"].clone()),
            error: None,
        }
    }

    async fn session_key(&self) -> Result<Address> {
        let s = self.signer().await;
        let k = s
            .session_key
            .ok_or_else(|| conflict(s.error.unwrap_or_else(|| "no signer".into())))?;
        addr(&k, "the signer's key")
    }

    /// The Swig config on chain, if the account exists and decodes.
    async fn config_on_chain(&self, config: &Address) -> Result<Option<ConfigView>> {
        let a = self.cfg.rpc.account_infos(&[*config]).await.map_err(|e| {
            conflict(format!(
                "the RPC didn't answer: {}",
                mb_chain::strip_urls(&e.to_string())
            ))
        })?;
        Ok(a.into_iter()
            .next()
            .flatten()
            .filter(|a| a.owner == mb_swig::PROGRAM_ID)
            .and_then(|a| ConfigView::decode(&a.data)))
    }

    fn label(&self, st: &State, mint: &Address) -> (String, u8) {
        if *mint == WSOL_MINT {
            return ("SOL".into(), 9);
        }
        if *mint == USDC_MINT {
            return ("USDC".into(), 6);
        }
        match st.labels.get(&mint.to_string()) {
            Some(l) => (l.symbol.clone(), l.decimals),
            None => (short(&mint.to_string()), 0),
        }
    }

    // ---- GET ----

    pub async fn view(&self) -> Value {
        let net = self.cfg.network;
        let st = self.load();
        let signer = self.signer().await;
        let session = signer
            .session_key
            .as_deref()
            .and_then(|k| k.parse::<Address>().ok());
        let mut chain = Value::Null;
        let mut chain_mandate: Option<Mandate> = None;
        if let (Some(c), Some(w)) = (&st.config, &st.wallet) {
            chain = match self.chain_view(&st, c, w, session.as_ref()).await {
                Ok((v, m)) => {
                    chain_mandate = m;
                    v
                }
                Err(e) => json!({"config": c, "wallet": w, "error": e}),
            };
        }
        let signer_mandate: Option<Mandate> = signer
            .mandate
            .as_ref()
            .and_then(|m| serde_json::from_value(m.clone()).ok());
        let in_sync = match (&signer_mandate, &chain_mandate) {
            (Some(a), Some(b)) => same_limits(a, b),
            (Some(a), None) => a.swig.is_none() || chain.is_null(),
            _ => false,
        };
        let c2 = Mandate::c2_default();
        json!({
            "format": FORMAT,
            "configured": true,
            "network": {
                "name": net.name(),
                "label": net.name().to_ascii_uppercase(),
                "public_rpc": net.public_rpc(),
                "chain": net.chain(),
            },
            "signer": signer,
            "owner": st.owner,
            "swig": chain,
            "in_sync": in_sync,
            "history": st.history.iter().rev().take(10).collect::<Vec<_>>(),
            "pending": st.pending.len(),
            "defaults": {
                "sol_per_window": c2.sol_out_per_window as f64 / 1e9,
                "window_hours": 24,
                "tokens": [{"mint": USDC_MINT.to_string(), "symbol": "USDC", "amount": 75}],
                "programs": c2.programs.iter().map(|p| json!({"name": p.name, "id": p.id.to_string()})).collect::<Vec<_>>(),
                "max_tokens_create": owner::MAX_TOKEN_LIMITS_CREATE - 1,
                "max_tokens_change": owner::MAX_TOKEN_LIMITS_CHANGE - 1,
                "wallet_reserve_lamports": owner::WALLET_RESERVE,
            },
            "note": "The Swig wallet holds the brain's money; your wallet stays its owner and signs every change. The limits are enforced on chain by Swig and again by the signer.",
        })
    }

    async fn chain_view(
        &self,
        st: &State,
        config: &str,
        wallet: &str,
        session: Option<&Address>,
    ) -> std::result::Result<(Value, Option<Mandate>), String> {
        let (c, w) = (
            config.parse::<Address>().map_err(|_| "bad config")?,
            wallet.parse::<Address>().map_err(|_| "bad wallet")?,
        );
        let rpc = &self.cfg.rpc;
        let err = |e: anyhow::Error| {
            format!(
                "the RPC didn't answer: {}",
                mb_chain::strip_urls(&e.to_string())
            )
        };
        let accts = rpc.account_infos(&[c, w]).await.map_err(err)?;
        let slot = rpc.slot().await.map_err(err)?;
        let balance = accts[1].as_ref().map_or(0, |a| a.lamports);
        let Some(cv) = accts[0]
            .as_ref()
            .filter(|a| a.owner == mb_swig::PROGRAM_ID)
            .and_then(|a| ConfigView::decode(&a.data))
        else {
            return Ok((
                json!({"config": config, "wallet": wallet, "exists": false, "balance_lamports": balance}),
                None,
            ));
        };
        let brain = session.and_then(|k| cv.role_for(k));
        let roles: Vec<Value> = cv
            .roles
            .iter()
            .map(|r| self.role_json(st, r, slot, brain == Some(r.id)))
            .collect();
        let m = match (brain, session) {
            (Some(id), Some(k)) => {
                Some(self.mandate_from_role(st, &c, id, k, cv.role(id).unwrap()))
            }
            _ => None,
        };
        Ok((
            json!({
                "config": config,
                "wallet": wallet,
                "exists": true,
                "slot": slot,
                "balance_lamports": balance,
                "brain_role": brain,
                "roles": roles,
            }),
            m,
        ))
    }

    fn role_json(&self, st: &State, r: &RoleView, slot: u64, is_brain: bool) -> Value {
        let authority = (r.authority.len() == 32)
            .then(|| Address::new_from_array(r.authority.clone().try_into().unwrap()).to_string());
        let kind = if r.id == ROOT_ROLE {
            "owner"
        } else if is_brain {
            "brain"
        } else {
            "other"
        };
        let mut sol = Value::Null;
        let mut tokens = vec![];
        let mut programs = vec![];
        let mut all = false;
        // Swig refills a limit at its first use after the window: until
        // then its `current` is stale, and the full amount is available.
        let left_now = |limit: u64, current: u64, window: u64, last_reset: u64| {
            if window > 0 && slot >= last_reset.saturating_add(window) {
                limit
            } else {
                current
            }
        };
        for a in &r.actions {
            match a {
                ActionView::All => all = true,
                ActionView::Program(p) => {
                    programs.push(json!({"id": p.to_string(), "name": program_name(p)}))
                }
                ActionView::SolRecurringLimit {
                    amount,
                    window,
                    last_reset,
                    current,
                } => {
                    sol = json!({
                        "limit": amount, "left": left_now(*amount, *current, *window, *last_reset),
                        "window_slots": window, "last_reset": last_reset,
                    })
                }
                ActionView::TokenRecurringLimit {
                    mint,
                    window,
                    limit,
                    current,
                    last_reset,
                } => {
                    let (symbol, decimals) = self.label(st, mint);
                    tokens.push(json!({
                        "mint": mint.to_string(), "symbol": symbol, "decimals": decimals,
                        "limit": limit, "left": left_now(*limit, *current, *window, *last_reset),
                        "window_slots": window, "last_reset": last_reset,
                    }))
                }
                ActionView::Other { kind, .. } => {
                    programs.push(json!({"id": null, "name": format!("action {kind}")}))
                }
            }
        }
        json!({
            "id": r.id, "kind": kind, "authority": authority, "all": all,
            "programs": programs, "sol": sol, "tokens": tokens,
        })
    }

    /// The signer's mandate as the role on chain says it.
    fn mandate_from_role(
        &self,
        st: &State,
        config: &Address,
        role_id: u32,
        session: &Address,
        r: &RoleView,
    ) -> Mandate {
        let mut m = Mandate {
            schema: sm::SCHEMA.into(),
            mode: Mode::Swig,
            swig: Some(*config),
            wallet: Some(mb_swig::ix::wallet_address(config).0),
            role_id: Some(role_id),
            session_key: Some(*session),
            programs: r
                .programs()
                .iter()
                .map(|p| NamedProgram {
                    name: program_name(p),
                    id: *p,
                })
                .collect(),
            window_slots: sm::DAY_SLOTS,
            local_window_secs: 86_400,
            sol_out_per_window: 0,
            quote_assets: vec![],
            // Tips and the priority-fee cap are the signer's alone (not on
            // chain): kept from the signer's file by `sync_signer`, else the
            // defaults.
            tip_accounts: sm::default_tip_accounts(),
            max_tip_lamports: sm::default_max_tip(),
            max_priority_lamports: sm::default_max_priority(),
            exit_reserve_lamports: sm::default_exit_reserve(),
        };
        for a in &r.actions {
            match a {
                ActionView::SolRecurringLimit { amount, window, .. } => {
                    m.sol_out_per_window = *amount;
                    m.window_slots = (*window).max(1);
                    m.local_window_secs = (*window * 400 / 1000).max(1);
                }
                ActionView::TokenRecurringLimit { mint, limit, .. } => {
                    let (symbol, decimals) = self.label(st, mint);
                    m.quote_assets.push(QuoteAsset {
                        symbol,
                        mint: *mint,
                        decimals,
                        per_window: *limit,
                    });
                }
                _ => {}
            }
        }
        m
    }

    // ---- POST tx ----

    /// The mandate `limits` asks for, with the token's decimals read from
    /// its mint on chain (wSOL and USDC known).
    async fn mandate_for(&self, limits: &Limits, st: &mut State) -> Result<Mandate> {
        let s = limits.sol_per_window;
        if !s.is_finite() || s <= 0.0 || s > MAX_SOL_PER_WINDOW {
            return Err(bad(format!(
                "SOL per window must be above 0 and at most {MAX_SOL_PER_WINDOW}"
            )));
        }
        let hours = limits.window_hours.unwrap_or(24.0);
        if !hours.is_finite() || !(1.0..=24.0 * 30.0).contains(&hours) {
            return Err(bad("the window must be 1 hour to 30 days"));
        }
        let mut m = Mandate::c2_default().with_sol_per_window((s * 1e9).round() as u64);
        m.window_slots = (hours * SLOTS_PER_HOUR).round() as u64;
        m.local_window_secs = (hours * 3600.0).round() as u64;
        m.quote_assets.retain(|q| q.mint == WSOL_MINT);
        let mut seen = vec![WSOL_MINT];
        let mut unknown = vec![];
        for t in &limits.tokens {
            let mint = addr(&t.mint, &format!("mint {}", t.mint))?;
            if mint == WSOL_MINT {
                return Err(bad(
                    "wrapped SOL follows the SOL limit; list other tokens only",
                ));
            }
            if seen.contains(&mint) {
                return Err(bad(format!("{} is listed twice", t.mint)));
            }
            seen.push(mint);
            if !t.amount.is_finite() || t.amount <= 0.0 {
                return Err(bad(format!("the amount for {} must be above 0", t.mint)));
            }
            if mint != USDC_MINT {
                unknown.push(mint);
            }
        }
        // Decimals from each mint account (Token or Token-2022: byte 44).
        let mut decimals: BTreeMap<Address, u8> = BTreeMap::new();
        if !unknown.is_empty() {
            let accts = self.cfg.rpc.account_infos(&unknown).await.map_err(|e| {
                conflict(format!(
                    "the RPC didn't answer: {}",
                    mb_chain::strip_urls(&e.to_string())
                ))
            })?;
            for (mint, a) in unknown.iter().zip(accts) {
                let d = a
                    .filter(|a| (a.owner == TOKEN || a.owner == TOKEN_2022) && a.data.len() >= 82)
                    .map(|a| a.data[44])
                    .ok_or_else(|| {
                        bad(format!(
                            "{mint} is not a token mint on {}",
                            self.cfg.network.name()
                        ))
                    })?;
                decimals.insert(*mint, d);
            }
        }
        for t in &limits.tokens {
            let mint: Address = t.mint.trim().parse().unwrap();
            let d = if mint == USDC_MINT {
                6
            } else {
                decimals[&mint]
            };
            let raw = t.amount * 10f64.powi(d as i32);
            if raw > u64::MAX as f64 / 2.0 {
                return Err(bad(format!("the amount for {} is too large", t.mint)));
            }
            let symbol = t
                .symbol
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(16).collect::<String>())
                .unwrap_or_else(|| self.label(st, &mint).0);
            if mint != USDC_MINT {
                st.labels.insert(
                    mint.to_string(),
                    Label {
                        symbol: symbol.clone(),
                        decimals: d,
                    },
                );
            }
            m.quote_assets.push(QuoteAsset {
                symbol,
                mint,
                decimals: d,
                per_window: (raw.round() as u64).max(1),
            });
        }
        m.validate().map_err(|e| bad(e.to_string()))?;
        Ok(m)
    }

    fn describe_limits(m: &Mandate) -> Vec<String> {
        let hours = m.local_window_secs as f64 / 3600.0;
        let per = if (hours - 24.0).abs() < 1e-9 {
            "day".to_string()
        } else {
            format!("{} hours", units((hours * 100.0).round() as u64, 2))
        };
        let mut lines = vec![format!(
            "At most {} out per {per}.",
            sol(m.sol_out_per_window)
        )];
        for q in m.quote_assets.iter().filter(|q| q.mint != WSOL_MINT) {
            lines.push(format!(
                "{}: at most {} out per {per} (so the brain may sell or spend it).",
                q.symbol,
                units(q.per_window, q.decimals)
            ));
        }
        lines.push(format!(
            "Only through {}.",
            m.programs
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
        lines
    }

    pub async fn build(&self, req: TxRequest) -> Result<Value> {
        let _g = self.lock.lock().await;
        let mut st = self.load();
        let owner_key = addr(&req.owner, "owner")?;
        let current = match (&st.config, &st.wallet) {
            (Some(c), Some(_)) => Some(addr(c, "config")?),
            _ => None,
        };
        let net = self.cfg.network.name().to_ascii_uppercase();
        let (swig, ixs, summary, mut lines): (SwigWallet, Vec<Instruction>, String, Vec<String>) =
            match req.action.as_str() {
                "create" => {
                    if let Some(c) = current
                        && self.config_on_chain(&c).await?.is_some()
                    {
                        return Err(conflict(format!(
                            "a Swig wallet exists already ({}): change its limits or revoke the brain's key",
                            short(&c.to_string())
                        )));
                    }
                    let limits = req
                        .limits
                        .as_ref()
                        .ok_or_else(|| bad("create needs limits"))?;
                    let session = self.session_key().await?;
                    let m = self.mandate_for(limits, &mut st).await?;
                    if m.quote_assets.len() > owner::MAX_TOKEN_LIMITS_CREATE {
                        return Err(bad(format!(
                            "at most {} tokens besides SOL fit in the create transaction; add more later with a change of limits",
                            owner::MAX_TOKEN_LIMITS_CREATE - 1
                        )));
                    }
                    let swig = SwigWallet::new(rand::random());
                    let mut lines = vec![
                        format!(
                            "Creates a Swig wallet ({}) on {net} that your wallet owns.",
                            short(&swig.wallet.to_string())
                        ),
                        format!(
                            "Lets the brain's key ({}) trade from it, within these limits:",
                            short(&session.to_string())
                        ),
                    ];
                    lines.extend(Self::describe_limits(&m));
                    (
                        swig,
                        owner::create(&swig, &owner_key, &session, &m),
                        "Create the Swig wallet and give the brain its limits".into(),
                        lines,
                    )
                }
                "update" | "revoke" | "withdraw" => {
                    let c = current
                        .ok_or_else(|| conflict("there is no Swig wallet yet: create one first"))?;
                    let swig = swig_for(&c, &st)?;
                    let cv = self
                        .config_on_chain(&c)
                        .await?
                        .ok_or_else(|| conflict("the Swig wallet isn't on chain (yet)"))?;
                    let root = cv.role(ROOT_ROLE).map(|r| r.authority.as_slice());
                    if root != Some(owner_key.as_ref()) {
                        return Err(conflict(
                            "this wallet isn't the Swig wallet's owner: connect the wallet that created it",
                        ));
                    }
                    match req.action.as_str() {
                        "update" => {
                            let limits = req
                                .limits
                                .as_ref()
                                .ok_or_else(|| bad("update needs limits"))?;
                            let session = self.session_key().await?;
                            let m = self.mandate_for(limits, &mut st).await?;
                            let role = cv.role_for(&session);
                            let max = if role.is_some() {
                                owner::MAX_TOKEN_LIMITS_CHANGE
                            } else {
                                owner::MAX_TOKEN_LIMITS_CREATE + 1
                            };
                            if m.quote_assets.len() > max {
                                return Err(bad(format!(
                                    "at most {} tokens besides SOL fit in one change",
                                    max - 1
                                )));
                            }
                            let mut lines = vec![match role {
                                Some(_) => "Replaces the brain's limits (its role gets a new id; the old one stops at once):".to_string(),
                                None => "Gives the brain's key a role again, with these limits:".to_string(),
                            }];
                            lines.extend(Self::describe_limits(&m));
                            (
                                swig,
                                owner::set_limits(&swig, &owner_key, role, &session, &m),
                                "Change the brain's limits".into(),
                                lines,
                            )
                        }
                        "revoke" => {
                            let session = self.session_key().await?;
                            let role = cv
                                .role_for(&session)
                                .ok_or_else(|| conflict("the brain's key has no role to revoke"))?;
                            (
                                swig,
                                owner::revoke(&swig, &owner_key, role),
                                "Revoke the brain's key".into(),
                                vec![
                                    "Removes the brain's role: its key can't move anything from the Swig wallet.".into(),
                                    "The money stays in the Swig wallet; you can withdraw it.".into(),
                                ],
                            )
                        }
                        _ => {
                            let lamports = req
                                .lamports
                                .filter(|l| *l > 0)
                                .ok_or_else(|| bad("withdraw needs lamports"))?;
                            let bal = self
                                .cfg
                                .rpc
                                .account_infos(&[swig.wallet])
                                .await
                                .map_err(|e| {
                                    conflict(format!(
                                        "the RPC didn't answer: {}",
                                        mb_chain::strip_urls(&e.to_string())
                                    ))
                                })?
                                .remove(0)
                                .map_or(0, |a| a.lamports);
                            let most = bal.saturating_sub(owner::WALLET_RESERVE);
                            if lamports > most {
                                return Err(bad(format!(
                                    "at most {} can be withdrawn (the wallet keeps {} for rent)",
                                    sol(most),
                                    sol(owner::WALLET_RESERVE)
                                )));
                            }
                            (
                                swig,
                                owner::withdraw(&swig, &owner_key, lamports),
                                format!("Withdraw {}", sol(lamports)),
                                vec![format!(
                                    "Sends {} from the Swig wallet back to your wallet, as its owner.",
                                    sol(lamports)
                                )],
                            )
                        }
                    }
                }
                "fund" => {
                    let c = current
                        .ok_or_else(|| conflict("there is no Swig wallet yet: create one first"))?;
                    let swig = swig_for(&c, &st)?;
                    let lamports = req
                        .lamports
                        .filter(|l| *l > 0)
                        .ok_or_else(|| bad("fund needs lamports"))?;
                    (
                        swig,
                        owner::fund(&swig, &owner_key, lamports),
                        format!("Fund the Swig wallet with {}", sol(lamports)),
                        vec![format!(
                            "Sends {} from your wallet to the Swig wallet ({}).",
                            sol(lamports),
                            short(&swig.wallet.to_string())
                        )],
                    )
                }
                _ => {
                    return Err(bad(
                        "action must be create, update, revoke, fund or withdraw",
                    ));
                }
            };
        lines.push(format!(
            "Signed by your wallet, which pays the network fee. On {net}."
        ));
        let bh = self.cfg.rpc.latest_blockhash().await.map_err(|e| {
            conflict(format!(
                "the RPC didn't answer: {}",
                mb_chain::strip_urls(&e.to_string())
            ))
        })?;
        let msg = Message::new_with_blockhash(&ixs, Some(&owner_key), &bh.hash);
        let n = msg.header.num_required_signatures as usize;
        let tx = VersionedTransaction {
            signatures: vec![Signature::default(); n],
            message: VersionedMessage::Legacy(msg),
        };
        let bytes = mb_chain::encode_tx(&tx);
        if bytes.len() > PACKET {
            return Err(bad(format!(
                "the transaction is {} bytes, more than Solana's {PACKET}: list fewer tokens",
                bytes.len()
            )));
        }
        let digest = blake3::hash(&tx.message.serialize()).to_hex().to_string();
        if req.action == "create" {
            st.owner = Some(owner_key.to_string());
        }
        st.pending.push(Pending {
            action: req.action.clone(),
            owner: owner_key.to_string(),
            config: swig.config.to_string(),
            wallet: swig.wallet.to_string(),
            built_at: Utc::now().timestamp(),
            last_valid_block_height: bh.last_valid_block_height,
            summary: summary.clone(),
        });
        let extra = st.pending.len().saturating_sub(PENDING);
        st.pending.drain(..extra);
        self.save(&st)?;
        Ok(json!({
            "action": req.action,
            "network": self.cfg.network.name(),
            "tx": base64::engine::general_purpose::STANDARD.encode(&bytes),
            "bytes": bytes.len(),
            "message": digest,
            "summary": summary,
            "lines": lines,
            "swig": {"config": swig.config.to_string(), "wallet": swig.wallet.to_string()},
            "last_valid_block_height": bh.last_valid_block_height,
        }))
    }

    // ---- POST sent ----

    pub async fn sent(&self, req: SentRequest) -> Result<Value> {
        let sig: Signature = req
            .signature
            .trim()
            .parse()
            .map_err(|_| bad("signature is not a transaction signature"))?;
        let _g = self.lock.lock().await;
        let mut st = self.load();
        let already = st
            .history
            .iter()
            .any(|h| h["signature"] == sig.to_string() && h["status"] == "landed");
        let lvbh = st.pending.iter().map(|p| p.last_valid_block_height).max();
        if lvbh.is_none() && !already {
            return Err(conflict(
                "no mandate transaction is waiting: build one first",
            ));
        }
        let deadline = Instant::now() + self.cfg.confirm_wait;
        let outcome = self
            .cfg
            .rpc
            .confirm(&sig, lvbh.unwrap_or(u64::MAX), deadline, self.cfg.poll)
            .await;
        let (mut status, mut error) = match &outcome {
            Confirmation::Landed { err: None, .. } => ("landed", None),
            Confirmation::Landed { err: Some(e), .. } => ("failed", Some(e.clone())),
            Confirmation::NotLanded => ("not_landed", None),
            Confirmation::Unknown => ("unknown", None),
        };
        let mut action = Value::Null;
        let mut summary = Value::Null;
        // Landed, but the node can't return the transaction yet.
        let mut unread = false;
        let tx = if status == "landed" || status == "failed" {
            self.landed_transaction(&sig, already).await
        } else {
            None
        };
        if (status == "landed" || status == "failed") && tx.is_none() && !already {
            // Nothing is recorded and the pending entry stays, so the same
            // request later finishes it: "unknown", like a confirmation
            // still on its way, never a refusal.
            (status, error, unread) = ("unknown", None, true);
        }
        if status == "landed" || status == "failed" {
            // Which of the brain's transactions is it? Its accounts name the
            // owner (fee payer) and the Swig wallet.
            let keys: Vec<String> = tx
                .as_ref()
                .and_then(|t| {
                    t["transaction"]["message"]["accountKeys"]
                        .as_array()
                        .cloned()
                })
                .unwrap_or_default()
                .iter()
                .filter_map(|k| k.as_str().map(str::to_string))
                .collect();
            let hit = st.pending.iter().rposition(|p| {
                keys.first() == Some(&p.owner)
                    && (keys.contains(&p.config)
                        || (p.action == "fund" && keys.contains(&p.wallet)))
            });
            match hit {
                Some(i) => {
                    let p = st.pending.remove(i);
                    action = json!(p.action);
                    summary = json!(p.summary);
                    if status == "landed" && p.action == "create" {
                        st.config = Some(p.config.clone());
                        st.wallet = Some(p.wallet.clone());
                        st.owner = Some(p.owner.clone());
                    }
                }
                None if already => {}
                None => {
                    return Err(conflict(
                        "that transaction isn't one the brain built for the mandate",
                    ));
                }
            }
            if !already {
                st.history.push(json!({
                    "at": Utc::now().to_rfc3339(), "signature": sig.to_string(),
                    "action": action, "summary": summary, "status": status, "error": error,
                }));
                let extra = st.history.len().saturating_sub(HISTORY);
                st.history.drain(..extra);
            }
            self.save(&st)?;
        }
        let (written, reloaded, note) = if status == "landed" {
            self.sync_signer(&st).await
        } else {
            (false, false, None)
        };
        // The signer's mandate is rewritten and reloaded: a view read
        // before that isn't kept.
        self.forget_view();
        let view = self.view().await;
        Ok(json!({
            "signature": sig.to_string(),
            "status": status,
            "error": error,
            "action": action,
            "summary": summary,
            "mandate_written": written,
            "signer_reloaded": reloaded,
            "note": note.or(match status {
                "unknown" if unread => Some("It landed, but the node can't show the transaction yet: check again in a few seconds.".to_string()),
                "unknown" => Some("Not confirmed yet: check again in a few seconds.".to_string()),
                "not_landed" => Some("It didn't land before its blockhash expired: build it again.".to_string()),
                "failed" => Some("It landed and failed: nothing changed but the fee.".to_string()),
                _ => None,
            }),
            "view": view,
        }))
    }

    /// A landed transaction as the node returns it, asked again with a
    /// growing pause (from `poll`, doubling to `READ_PAUSE_MAX`) for up to
    /// `confirm_wait` or `READ_WAIT`, whichever is shorter: right after a
    /// signature reads as confirmed, `getTransaction` often answers null
    /// (or fails) for a few seconds while the node indexes it. None if it
    /// still can't. `once`: ask a single time (a signature already
    /// recorded, which needs nothing from it).
    async fn landed_transaction(&self, sig: &Signature, once: bool) -> Option<Value> {
        let wait = if once {
            Duration::ZERO
        } else {
            self.cfg.confirm_wait.min(READ_WAIT)
        };
        let deadline = Instant::now() + wait;
        let mut pause = self.cfg.poll.max(Duration::from_millis(10));
        loop {
            match self.cfg.rpc.transaction(sig).await {
                Ok(Some(t)) => return Some(t),
                Ok(None) => {}
                Err(e) => tracing::debug!(
                    error = %mb_chain::strip_urls(&e.to_string()),
                    "reading a landed mandate transaction"
                ),
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            tokio::time::sleep(pause.min(left)).await;
            pause = (pause * 2).min(READ_PAUSE_MAX);
        }
    }

    /// Rewrites the signer's mandate file from the role on chain (or, with
    /// no role, a mandate that signs nothing) when it differs, and asks the
    /// signer to reload. Returns (written, reloaded, note).
    async fn sync_signer(&self, st: &State) -> (bool, bool, Option<String>) {
        let Some(c) = st.config.as_deref().and_then(|c| c.parse::<Address>().ok()) else {
            return (false, false, None);
        };
        let Ok(session) = self.session_key().await else {
            return (false, false, Some("No signer is running: start mb-signer, which reads the mandate when it starts.".into()));
        };
        let cv = match self.config_on_chain(&c).await {
            Ok(Some(cv)) => cv,
            _ => {
                return (
                    false,
                    false,
                    Some(
                        "The Swig wallet couldn't be read: the signer's mandate is unchanged."
                            .into(),
                    ),
                );
            }
        };
        let m = match cv.role_for(&session) {
            Some(id) => self.mandate_from_role(st, &c, id, &session, cv.role(id).unwrap()),
            None => {
                // Revoked: the signer keeps the limits but no wallet, so it
                // signs nothing.
                let mut m = std::fs::read_to_string(&self.cfg.mandate_file)
                    .ok()
                    .and_then(|s| Mandate::from_json(&s).ok())
                    .unwrap_or_else(Mandate::c2_default);
                m.mode = Mode::Swig;
                m.swig = None;
                m.wallet = None;
                m.role_id = None;
                m.session_key = Some(session);
                m
            }
        };
        let current = std::fs::read_to_string(&self.cfg.mandate_file)
            .ok()
            .and_then(|s| Mandate::from_json(&s).ok());
        let mut m = m;
        if let Some(c) = &current {
            m.tip_accounts = c.tip_accounts.clone();
            m.max_tip_lamports = c.max_tip_lamports;
            m.max_priority_lamports = c.max_priority_lamports;
        }
        m.exit_reserve_lamports = self.exit_reserve.load(std::sync::atomic::Ordering::SeqCst);
        if m.validate().is_err() {
            return (
                false,
                false,
                Some(
                    "The role on chain doesn't make a valid mandate: the signer's is unchanged."
                        .into(),
                ),
            );
        }
        let written = current.as_ref() != Some(&m);
        if written && let Err(e) = write_atomic(&self.cfg.mandate_file, m.to_json().as_bytes()) {
            tracing::warn!(error = %e, "writing the signer's mandate");
            return (
                false,
                false,
                Some("The signer's mandate file couldn't be written.".into()),
            );
        }
        match ask_signer(&self.cfg.signer_socket, &json!({"op": "reload"})).await {
            Ok(v) if v["ok"] == true => (written, true, None),
            Ok(v) => (
                written,
                false,
                Some(format!(
                    "The signer kept its old mandate: {}",
                    v["error"].as_str().unwrap_or("refused")
                )),
            ),
            Err(e) => (written, false, Some(e)),
        }
    }
}

fn swig_for(config: &Address, st: &State) -> Result<SwigWallet> {
    // The wallet is derived from the config; the id isn't needed after
    // creation (only `create` uses it).
    let (wallet, wallet_bump) = mb_swig::ix::wallet_address(config);
    if st.wallet.as_deref() != Some(wallet.to_string().as_str()) {
        return Err(conflict(
            "the brain's record of the Swig wallet is inconsistent",
        ));
    }
    Ok(SwigWallet {
        id: [0; 32],
        config: *config,
        config_bump: 0,
        wallet,
        wallet_bump,
    })
}

/// The same limits (programs, SOL, tokens and window) and the same role.
fn same_limits(a: &Mandate, b: &Mandate) -> bool {
    let mut pa: Vec<_> = a.programs.iter().map(|p| p.id).collect();
    let mut pb: Vec<_> = b.programs.iter().map(|p| p.id).collect();
    pa.sort();
    pb.sort();
    let mut qa: Vec<_> = a
        .quote_assets
        .iter()
        .map(|q| (q.mint, q.per_window))
        .collect();
    let mut qb: Vec<_> = b
        .quote_assets
        .iter()
        .map(|q| (q.mint, q.per_window))
        .collect();
    qa.sort();
    qb.sort();
    a.swig == b.swig
        && a.role_id == b.role_id
        && a.session_key == b.session_key
        && a.sol_out_per_window == b.sol_out_per_window
        && a.window_slots == b.window_slots
        && pa == pb
        && qa == qb
}

fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

impl Service {
    fn mandates(&self) -> std::result::Result<&Arc<Mandates>, &str> {
        self.mandates.as_ref().map_err(|s| s.as_str())
    }

    pub async fn mandate_view(&self) -> Result<Value> {
        match self.mandates() {
            Ok(m) => Ok(m.cached_view().await),
            Err(why) => Ok(json!({"format": FORMAT, "configured": false, "reason": why})),
        }
    }

    pub async fn mandate_tx(&self, caller: Caller, req: TxRequest) -> Result<Value> {
        if caller != Caller::Owner {
            return Err(ServiceError::Forbidden);
        }
        let m = self.mandates().map_err(conflict)?;
        m.build(req).await
    }

    /// The signer's mandate now, or why it can't be read.
    pub async fn signer_mandate(&self) -> std::result::Result<Mandate, String> {
        match self.mandates() {
            Ok(m) => m.signer_mandate().await,
            Err(why) => Err(format!("the mandate panel isn't running ({why})")),
        }
    }

    /// The devnet run (owner; see `devnet`): its report, kept as the last
    /// run's; when it passes, its round trip's signature becomes the
    /// calibration trades' devnet gate (`calibration.devnet_signature`).
    pub async fn devnet_run(&self, caller: Caller) -> Result<Value> {
        if caller != Caller::Owner {
            return Err(ServiceError::Forbidden);
        }
        let m = self.mandates().map_err(conflict)?;
        let _g = m.lock.lock().await;
        let mut v = crate::devnet::run(m).await;
        v["at"] = json!(mb_types::now_us());
        if v["pass"] == true
            && let Some(sig) = v["signature"].as_str()
        {
            mb_store::mind::set_setting(
                &self.store.pg,
                crate::calibrate::DEVNET_SETTING,
                &json!(sig),
                "devnet run",
            )
            .await?;
            v["recorded"] = json!(crate::calibrate::DEVNET_SETTING);
        }
        let p = m.data_dir().join("mandate").join("devnet-run.json");
        if let Err(e) = write_atomic(&p, &serde_json::to_vec_pretty(&v).unwrap_or_default()) {
            tracing::warn!(error = %e, "keeping the devnet run's report");
        }
        Ok(v)
    }

    /// The last devnet run's report, if any (read-only).
    pub async fn devnet_last(&self) -> Result<Value> {
        let m = self.mandates().map_err(conflict)?;
        let p = m.data_dir().join("mandate").join("devnet-run.json");
        Ok(std::fs::read(&p)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| json!({"format": crate::devnet::FORMAT, "ran": false})))
    }

    /// Puts the owner's signer settings (the exit reserve) into the
    /// signer's mandate: at start and whenever one changes.
    pub async fn apply_signer_settings(&self) -> Result<Value> {
        let Ok(m) = self.mandates() else {
            return Ok(json!({"written": false, "reloaded": false,
                "note": "The mandate panel isn't running: the signer is unchanged."}));
        };
        let st = crate::settings::load(&self.store.pg).await?;
        Ok(
            m.apply_exit_reserve(crate::settings::exit_reserve_lamports(&st))
                .await,
        )
    }

    pub async fn mandate_sent(&self, caller: Caller, req: SentRequest) -> Result<Value> {
        if caller != Caller::Owner {
            return Err(ServiceError::Forbidden);
        }
        let m = self.mandates().map_err(conflict)?;
        m.sent(req).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn networks_parse_and_name_their_cluster() {
        assert_eq!(Network::parse("Devnet"), Some(Network::Devnet));
        assert_eq!(Network::parse("mainnet-beta"), Some(Network::Mainnet));
        assert_eq!(Network::parse("testnet"), None);
        assert_eq!(Network::Devnet.chain(), "solana:devnet");
        // The wallet adapter picks the cluster from the endpoint's name.
        assert!(Network::Devnet.public_rpc().contains("devnet"));
        assert!(!Network::Mainnet.public_rpc().contains("devnet"));
    }

    #[test]
    fn amounts_in_plain_words() {
        assert_eq!(sol(500_000_000), "0.5 SOL");
        assert_eq!(sol(1_000_000_000), "1 SOL");
        assert_eq!(units(75_000_000, 6), "75");
        assert_eq!(units(1_500, 3), "1.5");
        assert_eq!(
            short("So11111111111111111111111111111111111111112"),
            "So11…1112"
        );
    }

    #[test]
    fn same_limits_compares_what_is_enforced() {
        let a = Mandate::c2_default();
        let mut b = a.clone();
        b.quote_assets.reverse();
        b.quote_assets[0].symbol = "renamed".into();
        assert!(same_limits(&a, &b));
        b.quote_assets[0].per_window += 1;
        assert!(!same_limits(&a, &b));
        let c = a.clone().with_sol_per_window(1);
        assert!(!same_limits(&a, &c));
    }

    #[test]
    fn describe_limits_says_what_the_role_may_do() {
        let lines = Mandates::describe_limits(&Mandate::c2_default());
        assert_eq!(lines[0], "At most 0.5 SOL out per day.");
        assert!(lines[1].starts_with("USDC: at most 75 out per day"));
        assert!(lines.last().unwrap().contains("PumpSwap"));
        let mut m = Mandate::c2_default();
        m.local_window_secs = 12 * 3600;
        assert_eq!(
            Mandates::describe_limits(&m)[0],
            "At most 0.5 SOL out per 12 hours."
        );
    }
}
