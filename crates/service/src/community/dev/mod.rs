//! The Developers program (community edition; migration 9008): what third
//! parties build on the brain with, and what the owner sees of it.
//!
//! - Developer keys (`mbd_` tokens): a signed-in holder makes up to
//!   [`MAX_KEYS`] for their own apps (`http`). A token is 32 random bytes,
//!   shown once; only its blake3 hash is kept and a presented token is found
//!   by that hash. A key identifies its wallet on `/api/v1` and `/mcp` while
//!   the wallet has at least `community.dev.min_stake` MATRIOSHKA staked in
//!   the edition's pools (read from the brain's own cached stake read, so a
//!   request never makes a chain read of its own). A key that is revoked,
//!   unknown, or whose wallet no longer has the stake counts as no key at
//!   all: keyless access is the same as ever, never an error. A live key
//!   gets the client rate ([`crate::http_v1::CLIENT_RPS`], shared by the
//!   wallet's keys) and read scope only: it never registers interest or
//!   spends CoinGecko credits.
//! - Usage: every `/api/v1` request and every `/mcp` call is counted in
//!   memory by UTC day, caller and route template (`/api/v1/pools/{a}/bars`,
//!   `mcp:find`) and added to `community_api_usage` every [`FLUSH_EVERY`];
//!   rows older than [`RETENTION_DAYS`] are deleted. A keyless caller is a
//!   salted hash of its address whose salt is random, kept in memory only
//!   and replaced every UTC day: no address is ever stored.
//! - CORS on `/api/v1` only ([`v1_edge`]): `GET`/`HEAD` answers carry
//!   `Access-Control-Allow-Origin: *` and `OPTIONS` is answered for them;
//!   never credentials, and nothing on `/api/community`, the owner's routes
//!   or `/mcp`.
//! - `v1`: the stable `/api/v1` routes added for developers (graduations,
//!   looks, price paths, candles, coin checks) and the OpenAPI document.
//! - `http`: `GET /api/version` and the routes under `/api/community/dev`.

pub mod http;
pub mod v1;

use std::collections::HashMap;
use std::hash::BuildHasher as _;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, MatchedPath, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, NaiveDate, Utc};
use mb_store::community_dev as store;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{Community, ask, relay, stakers, stakes};
use crate::agent::Actor;
use crate::v1::Who;
use crate::{Service, settings};

/// Every developer key starts with this.
pub const TOKEN_PREFIX: &str = "mbd_";
/// Live keys one wallet may have.
pub const MAX_KEYS: i64 = 3;
/// On someone's own copy the owner's apps have one each.
pub const OWN_MAX_KEYS: i64 = 100;

/// How many live keys one wallet (or an own copy's owner) may have.
pub fn max_keys(c: &Community) -> i64 {
    if c.has_token() {
        MAX_KEYS
    } else {
        OWN_MAX_KEYS
    }
}
/// The longest key name (characters, after cleaning).
pub const NAME_MAX: usize = 40;
/// How often counted requests are written to the database.
pub const FLUSH_EVERY: Duration = Duration::from_secs(60);
/// How long usage is kept, in days.
pub const RETENTION_DAYS: i64 = 90;
/// How long a token's lookup (and the stake setting) is reused.
pub const KEY_TTL: Duration = Duration::from_secs(30);
/// Token lookups remembered at most, known keys and unknown ones each (the
/// unknown ones are kept apart, so made-up tokens never push out a real
/// key's lookup).
pub const KEYS_CACHED_MAX: usize = 10_000;
/// Unknown keys one visitor may have looked up in [`UNKNOWN_WINDOW`]; past
/// it, its unknown tokens aren't looked up at all (they count as keyless).
pub const UNKNOWN_PER_VISITOR: usize = 60;
pub const UNKNOWN_WINDOW: Duration = Duration::from_secs(600);
/// Lookups allowed in all each [`SHARED_WINDOW`] for visitors who can't be
/// counted on their own (the visitors' map is full, as under a flood of
/// made-up keys from many addresses): real keys keep working, and only past
/// these are lookups refused.
pub const SHARED_LOOKUPS: usize = 120;
pub const SHARED_WINDOW: Duration = Duration::from_secs(60);
/// The oldest stake read a key may stand on: past it (the chain can't be
/// read), keys count as keyless until a read succeeds.
pub const STAKE_MAX_AGE: chrono::Duration = chrono::Duration::minutes(30);
/// Counted cells held in memory at most between flushes; past it, new
/// keyless callers are counted together as one (`many`).
pub const MAX_CELLS: usize = 100_000;
/// The OpenAPI document (also served by the web app at
/// `/developers/openapi.json`).
pub const OPENAPI: &str = include_str!("../../../../../web/public/developers/openapi.json");

/// The commit this brain was built from (`build.rs`).
pub const COMMIT: &str = env!("MB_GIT_COMMIT");
/// When it was built (RFC 3339), when known.
pub const BUILT_AT: &str = env!("MB_BUILT_AT");

/// `GET /api/version`: `{commit, short, built_at}`.
pub fn version() -> Value {
    let sha = COMMIT.trim_end_matches("-dirty");
    let short: String = if sha.len() >= 7 && sha.chars().all(|c| c.is_ascii_hexdigit()) {
        sha[..7].to_string()
    } else {
        sha.to_string()
    };
    let built = (!BUILT_AT.is_empty() && chrono::DateTime::parse_from_rfc3339(BUILT_AT).is_ok())
        .then_some(BUILT_AT);
    json!({"commit": COMMIT, "short": short, "built_at": built})
}

/// A new developer token: `mbd_` and 32 random bytes in base58.
pub fn new_token() -> String {
    let bytes: [u8; 32] = rand::random();
    format!("{TOKEN_PREFIX}{}", bs58::encode(bytes).into_string())
}

/// What is stored of a token: its blake3 hash.
pub fn token_hash(token: &str) -> [u8; 32] {
    crate::v1::token_hash(token)
}

/// The token's first 8 characters, shown so a holder can tell keys apart.
pub fn token_prefix(token: &str) -> String {
    token.chars().take(8).collect()
}

/// A wallet as the owner sees it beside a key: `5EiW…W1kw`.
pub fn wallet_short(w: &str) -> String {
    let n = w.chars().count();
    if n <= 10 {
        return w.to_string();
    }
    let head: String = w.chars().take(4).collect();
    let tail: String = w.chars().skip(n - 4).collect();
    format!("{head}…{tail}")
}

/// Whole tokens in words: 100,000 or 2,500.5 (rounded to a tenth first, so
/// 99,999.97 reads 100,000).
pub fn tokens(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let tenths = (v * 10.0).round() as i64;
    let (whole, frac) = ((tenths / 10).abs(), (tenths % 10).abs());
    let digits = whole.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if tenths < 0 {
        out.insert(0, '-');
    }
    if frac > 0 {
        out.push_str(&format!(".{frac}"));
    }
    out
}

/// Whether `token` has a developer key's shape: [`TOKEN_PREFIX`] and 32
/// bytes in base58 (checked before any lookup).
pub fn shaped(token: &str) -> bool {
    token.strip_prefix(TOKEN_PREFIX).is_some_and(|rest| {
        rest.len() <= 44 && bs58::decode(rest).into_vec().is_ok_and(|b| b.len() == 32)
    })
}

/// Who is calling, for the usage count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Developer,
    Partner,
    Keyless,
    Owner,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Developer => "developer",
            Kind::Partner => "partner",
            Kind::Keyless => "keyless",
            Kind::Owner => "owner",
        }
    }
}

/// A live developer key, as a request is attributed to it.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyInfo {
    pub id: i64,
    pub wallet: String,
    pub name: String,
}

/// A caller as the usage count names it.
#[derive(Clone, Debug, PartialEq)]
pub enum Caller {
    Developer(Arc<KeyInfo>),
    /// A client app (`mbc_`), by name.
    Partner(String),
    /// The owner's token (`owner`) or one of its agent keys (`agent:<name>`).
    Owner(String),
    /// No key that identifies: a salted hash of the address.
    Keyless(String),
}

impl Caller {
    pub fn kind(&self) -> Kind {
        match self {
            Caller::Developer(_) => Kind::Developer,
            Caller::Partner(_) => Kind::Partner,
            Caller::Owner(_) => Kind::Owner,
            Caller::Keyless(_) => Kind::Keyless,
        }
    }

    /// The stored caller: the key's id, the client's name, `owner` or the hash.
    pub fn id(&self) -> String {
        match self {
            Caller::Developer(k) => k.id.to_string(),
            Caller::Partner(n) | Caller::Owner(n) | Caller::Keyless(n) => n.clone(),
        }
    }
}

/// Where a wallet stands for developer keys.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    /// Whole tokens staked in the edition's pools now (`None`: the stakes
    /// couldn't be read).
    pub staked: Option<f64>,
    pub min_stake: f64,
    pub eligible: bool,
    /// Why not, in plain words.
    pub why: Option<String>,
    /// Why it couldn't be read (the chain), so a refusal can say so.
    pub unread: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Cell {
    day: NaiveDate,
    kind: Kind,
    caller: String,
    endpoint: String,
}

#[derive(Default)]
struct Counts {
    cells: HashMap<Cell, i64>,
    keys_seen: HashMap<i64, DateTime<Utc>>,
    partners_seen: HashMap<String, DateTime<Utc>>,
}

/// A live key's lookup and when it was made.
type KnownKey = (Arc<KeyInfo>, Instant);

/// Whole tokens staked per wallet, and when the chain was read for them.
struct StakeRead {
    staked: HashMap<String, f64>,
    at: DateTime<Utc>,
}

type Staked = Arc<StakeRead>;

#[derive(Default)]
struct Inner {
    community: OnceLock<Arc<Community>>,
    counts: Mutex<Counts>,
    /// Live keys by token hash, and when looked up.
    keys: Mutex<HashMap<[u8; 32], KnownKey>>,
    /// Token hashes with no live key, and when looked up.
    unknown: Mutex<HashMap<[u8; 32], Instant>>,
    /// Each visitor's lookups of unknown keys (each counted before it is
    /// made, given back when it found a live key).
    misses: Mutex<relay::Visitors>,
    /// The lookups of visitors the map has no room for, counted together
    /// ([`SHARED_LOOKUPS`] a [`SHARED_WINDOW`]).
    shared: Mutex<relay::Visitors>,
    /// Token lookups made in the database (tests).
    lookups: std::sync::atomic::AtomicU64,
    visitor_keys: std::collections::hash_map::RandomState,
    /// When a too-old stake read was last logged (UNIX seconds).
    stale_logged: std::sync::atomic::AtomicI64,
    /// Whole tokens staked per wallet, from the stake read.
    stakes: Arc<Mutex<ask::Cached<Staked>>>,
    min_stake: Mutex<Option<(f64, Instant)>>,
    salt: Mutex<Option<(NaiveDate, [u8; 32])>>,
    flusher: AtomicBool,
    flushing: tokio::sync::Mutex<()>,
    /// Every open live stream (`/api/events`, `/api/v1/stream`,
    /// `/api/v1/feed`) under one set of caps (`fast::conns`).
    conns: super::fast::conns::Conns,
}

/// Where an unknown-key lookup was counted: the visitor's own share (its
/// hash, when), or the shared one while the visitors' map is full.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Visitor(u64, Instant),
    Shared(Instant),
}

/// The program's state, one per service (cheap to clone).
#[derive(Clone, Default)]
pub struct Dev(Arc<Inner>);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The bearer token, if one is sent.
pub fn bearer(h: &HeaderMap) -> Option<&str> {
    h.get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
}

/// The caller's address as the trusted proxy saw it, else the connection's
/// (`peer`, or the one the HTTP edge recorded for this request), as every
/// per-visitor limit counts it (`relay::client_ip`).
fn address(h: &HeaderMap, peer: Option<IpAddr>) -> String {
    relay::client_ip_with(h, peer)
}

impl Dev {
    /// The community feature this service runs with (set when its routes
    /// are built).
    pub fn attach(&self, c: &Arc<Community>) {
        let _ = self.0.community.set(c.clone());
    }

    pub fn community(&self) -> Option<Arc<Community>> {
        self.0.community.get().cloned()
    }

    /// The feature's clock (tests set it), else the wall clock.
    pub fn now(&self) -> DateTime<Utc> {
        self.0
            .community
            .get()
            .map(|c| c.now())
            .unwrap_or_else(Utc::now)
    }

    /// The live streams' places (`fast::conns`): every streaming endpoint
    /// takes one for as long as its connection lives.
    pub fn conns(&self) -> &super::fast::conns::Conns {
        &self.0.conns
    }

    /// A place for one more live stream from this request's caller
    /// (`/api/events`' and `/api/v1/stream`'s hook), or why not in words.
    pub async fn stream_place(
        &self,
        svc: &Service,
        h: &HeaderMap,
    ) -> Result<super::fast::conns::Conn, String> {
        super::fast::conns::place(svc, h).await
    }

    /// The live streams open now, in all.
    pub fn event_sockets_open(&self) -> usize {
        self.0.conns.open_now()
    }

    /// Forgets the tokens' lookups (after a revoke, so the key stops
    /// identifying at once).
    pub fn forget_keys(&self) {
        lock(&self.0.keys).clear();
        lock(&self.0.unknown).clear();
    }

    /// Forgets every cached lookup: tokens, stakes and the stake setting
    /// (tests).
    #[doc(hidden)]
    pub fn forget(&self) {
        self.forget_keys();
        *lock(&self.0.stakes) = ask::Cached::default();
        *lock(&self.0.min_stake) = None;
        self.0.conns.forget_limits();
    }

    /// The stake a key needs (`community.dev.min_stake`, else
    /// `community.min_hold_to_watch`), reused for [`KEY_TTL`].
    pub async fn min_stake(&self, svc: &Service) -> f64 {
        if let Some((v, at)) = *lock(&self.0.min_stake)
            && at.elapsed() < KEY_TTL
        {
            return v;
        }
        let v = match settings::load(&svc.store.pg).await {
            Ok(st) => min_stake_of(&st),
            Err(e) => {
                tracing::warn!(error = %e, "dev: reading the settings failed");
                min_stake_of(&settings::Settings::defaults())
            }
        };
        *lock(&self.0.min_stake) = Some((v, Instant::now()));
        v
    }

    /// Whole tokens staked per wallet, from the brain's stake read (reused
    /// for the stakers page's TTL; a stale one is served while it is read
    /// again; a failed read is retried after a minute). A read older than
    /// [`STAKE_MAX_AGE`] (by when the chain was read, never by when it was
    /// cached) counts as no read, and is logged.
    async fn staked_map(&self, c: &Arc<Community>) -> Option<Staked> {
        let cc = c.clone();
        let read = ask::cached(&self.0.stakes, stakers::TTL, move || async move {
            let (read, _) = cc.stake_read().await?;
            let now = cc.now().timestamp();
            let mut m: HashMap<String, f64> = HashMap::new();
            for p in &read.pools {
                for e in p.entries.iter().filter(|e| stakes::counts(e, now)) {
                    *m.entry(e.authority.clone()).or_default() +=
                        stakes::whole(e.amount, read.decimals);
                }
            }
            Ok(Arc::new(StakeRead {
                staked: m,
                at: read.at,
            }))
        })
        .await?;
        let now = c.now();
        if now - read.at <= STAKE_MAX_AGE {
            return Some(read);
        }
        let last = self.0.stale_logged.load(Ordering::Relaxed);
        if now.timestamp() - last >= 60 {
            self.0
                .stale_logged
                .store(now.timestamp(), Ordering::Relaxed);
            tracing::warn!(
                minutes = (now - read.at).num_minutes(),
                "dev: the last stake read is too old; developer keys count as keyless until the stakes are read again"
            );
        }
        None
    }

    /// Where `wallet` stands.
    pub async fn standing(&self, svc: &Service, wallet: &str) -> Standing {
        let min_stake = self.min_stake(svc).await;
        if self.community().is_some_and(|c| !c.has_token()) {
            // An own copy: its owner makes keys, and they work.
            return Standing {
                staked: None,
                min_stake: 0.0,
                eligible: true,
                why: None,
                unread: false,
            };
        }
        let Some(c) = self.community() else {
            return Standing {
                staked: None,
                min_stake,
                eligible: false,
                why: Some("Developer keys are off on this brain.".into()),
                unread: false,
            };
        };
        let staked = self
            .staked_map(&c)
            .await
            .map(|m| m.staked.get(wallet).copied().unwrap_or(0.0));
        let (eligible, why, unread) = match staked {
            _ if c.exclusion(wallet).is_some() => (
                false,
                Some("This is one of the site's own wallets, so its stake doesn't count for developer keys.".to_string()),
                false,
            ),
            None => (
                false,
                Some("The brain can't read the stakes from Solana just now. Try again in a minute.".to_string()),
                true,
            ),
            Some(s) if super::access::weigh(&c, wallet, Some(s), min_stake, false).ok() => {
                (true, None, false)
            }
            Some(s) => (
                false,
                Some(crate::community::site::tformat!(
                    "Developer keys need at least {} MATRIOSHKA staked in the staking pools; this wallet has {} staked. A new stake can take a couple of minutes to count.",
                    tokens(min_stake),
                    tokens(s)
                )),
                false,
            ),
        };
        Standing {
            staked,
            min_stake,
            eligible,
            why,
            unread,
        }
    }

    /// A place for one more lookup of a key not in the caches by
    /// `visitor` (`who`, its hash): counted before the lookup is made, so a
    /// burst of lookups at once can't all pass the limit before any is
    /// counted; `None` past [`UNKNOWN_PER_VISITOR`] in [`UNKNOWN_WINDOW`].
    /// A new visitor the map has no room for takes a place in the shared
    /// count instead ([`SHARED_LOOKUPS`] a [`SHARED_WINDOW`] in all), so a
    /// flood of addresses can't push real keys to keyless; past that it is
    /// refused (never looked up uncounted).
    fn reserve_lookup(&self, who: u64, now: Instant) -> Option<Place> {
        let mut m = lock(&self.0.misses);
        if m.allow(who, now, UNKNOWN_WINDOW, UNKNOWN_PER_VISITOR)
            .is_ok()
        {
            return Some(Place::Visitor(who, now));
        }
        if !m.full_for(who) {
            return None;
        }
        drop(m);
        lock(&self.0.shared)
            .allow(0, now, SHARED_WINDOW, SHARED_LOOKUPS)
            .ok()
            .map(|()| Place::Shared(now))
    }

    /// Gives a place back (its lookup found a live key).
    fn give_back(&self, p: Place) {
        match p {
            Place::Visitor(who, at) => lock(&self.0.misses).give_back(who, at),
            Place::Shared(at) => lock(&self.0.shared).give_back(0, at),
        }
    }

    /// Token lookups made in the database so far (tests).
    #[doc(hidden)]
    pub fn key_lookups(&self) -> u64 {
        self.0.lookups.load(Ordering::Relaxed)
    }

    /// The live key a token belongs to, whatever its wallet's stake.
    /// Only a token of the right shape is looked up; lookups are reused for
    /// [`KEY_TTL`] (known and unknown keys in caches of their own, forgotten
    /// on a revoke), and a `visitor` who has looked up
    /// [`UNKNOWN_PER_VISITOR`] unknown keys lately gets no more lookups
    /// (each counted before it is made; one that finds a live key is given
    /// back).
    async fn live_key(&self, svc: &Service, token: &str, visitor: &str) -> Option<Arc<KeyInfo>> {
        if !shaped(token) {
            return None;
        }
        let h = token_hash(token);
        if let Some((k, at)) = lock(&self.0.keys).get(&h).cloned()
            && at.elapsed() < KEY_TTL
        {
            return Some(k);
        }
        if lock(&self.0.unknown)
            .get(&h)
            .is_some_and(|at| at.elapsed() < KEY_TTL)
        {
            return None;
        }
        let who = self.0.visitor_keys.hash_one(visitor);
        let place = self.reserve_lookup(who, Instant::now())?;
        self.0.lookups.fetch_add(1, Ordering::Relaxed);
        let found = match store::key_by_hash(&svc.store.pg, &h).await {
            Ok(k) => k.map(|k| {
                Arc::new(KeyInfo {
                    id: k.id,
                    wallet: k.wallet,
                    name: k.name,
                })
            }),
            Err(e) => {
                tracing::warn!(error = %e, "dev: a key lookup failed");
                return None;
            }
        };
        match &found {
            Some(k) => {
                // A live key: the lookup doesn't count against the visitor.
                self.give_back(place);
                remember(
                    &mut lock(&self.0.keys),
                    h,
                    (k.clone(), Instant::now()),
                    |v| v.1,
                )
            }
            None => remember(&mut lock(&self.0.unknown), h, Instant::now(), |at| *at),
        }
        found
    }

    /// The key a token identifies: live, and its wallet staked enough. Any
    /// other token identifies no one. `visitor` is the caller's address.
    pub async fn identify(
        &self,
        svc: &Service,
        token: &str,
        visitor: &str,
    ) -> Option<Arc<KeyInfo>> {
        let k = self.live_key(svc, token, visitor).await?;
        self.standing(svc, &k.wallet).await.eligible.then_some(k)
    }

    /// A live key (made, not revoked) and where its wallet stands, whether
    /// or not it identifies now: for a refusal that names the key's wallet
    /// (Wallet Forensics). `None` for any token that is no live key.
    pub async fn key_standing(
        &self,
        svc: &Service,
        token: &str,
        visitor: &str,
    ) -> Option<(Arc<KeyInfo>, Standing)> {
        let k = self.live_key(svc, token, visitor).await?;
        let s = self.standing(svc, &k.wallet).await;
        Some((k, s))
    }

    /// The day's salted hash of an address (the salt is random, in memory
    /// only, and new each UTC day).
    fn visitor(&self, addr: &str, day: NaiveDate) -> String {
        let salt = {
            let mut s = lock(&self.0.salt);
            match *s {
                Some((d, salt)) if d == day => salt,
                _ => {
                    let fresh: [u8; 32] = rand::random();
                    *s = Some((day, fresh));
                    fresh
                }
            }
        };
        let mut h = Sha256::new();
        h.update(salt);
        h.update(addr.as_bytes());
        h.finalize()[..8]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// Who a request is, for the count: the owner, a partner, a developer
    /// key that identifies, else a keyless visitor.
    pub async fn caller(&self, svc: &Service, h: &HeaderMap, peer: Option<IpAddr>) -> Caller {
        let token = bearer(h);
        if svc.caller(token) == crate::Caller::Owner {
            return Caller::Owner("owner".into());
        }
        match token {
            Some(t) if t.starts_with(TOKEN_PREFIX) => {
                if let Some(k) = self.identify(svc, t, &address(h, peer)).await {
                    return Caller::Developer(k);
                }
            }
            Some(t) if t.starts_with("mbc_") => {
                if let Who::Client(c) = svc.who(Some(t)).await {
                    return Caller::Partner(c.name.clone());
                }
            }
            _ => {}
        }
        Caller::Keyless(self.visitor(&address(h, peer), self.now().date_naive()))
    }

    /// Counts one request by `caller` to `endpoint` (a route template).
    pub fn count(&self, svc: &Service, caller: &Caller, endpoint: &str) {
        let now = self.now();
        let mut cell = Cell {
            day: now.date_naive(),
            kind: caller.kind(),
            caller: caller.id(),
            endpoint: endpoint.to_string(),
        };
        {
            let mut g = lock(&self.0.counts);
            if g.cells.len() >= MAX_CELLS
                && cell.kind == Kind::Keyless
                && !g.cells.contains_key(&cell)
            {
                cell.caller = "many".into();
            }
            *g.cells.entry(cell).or_default() += 1;
            match caller {
                Caller::Developer(k) => {
                    g.keys_seen.insert(k.id, now);
                }
                Caller::Partner(n) => {
                    g.partners_seen.insert(n.clone(), now);
                }
                _ => {}
            }
        }
        self.start_flusher(svc);
    }

    /// Requests counted but not yet written (tests and the owner's views).
    pub fn pending(&self) -> i64 {
        lock(&self.0.counts).cells.values().sum()
    }

    fn start_flusher(&self, svc: &Service) {
        if self.0.flusher.swap(true, Ordering::SeqCst) {
            return;
        }
        let Ok(rt) = tokio::runtime::Handle::try_current() else {
            self.0.flusher.store(false, Ordering::SeqCst);
            return;
        };
        let weak = Arc::downgrade(&self.0);
        let pg = svc.store.pg.clone();
        rt.spawn(async move {
            let mut tick = tokio::time::interval(FLUSH_EVERY);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            tick.tick().await;
            let mut pruned: Option<Instant> = None;
            loop {
                tick.tick().await;
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let dev = Dev(inner);
                if let Err(e) = dev.flush_to(&pg).await {
                    tracing::warn!(error = %e, "dev: writing the API usage failed; kept for the next try");
                }
                if pruned.is_none_or(|t| t.elapsed() >= Duration::from_secs(3600)) {
                    match dev.prune_in(&pg).await {
                        Ok(n) if n > 0 => tracing::info!(rows = n, "dev: old API usage deleted"),
                        Ok(_) => {}
                        Err(e) => tracing::warn!(error = %e, "dev: deleting old API usage failed"),
                    }
                    pruned = Some(Instant::now());
                }
            }
        });
    }

    /// Deletes usage older than [`RETENTION_DAYS`] (the job does it hourly);
    /// how many rows went.
    pub async fn prune(&self, svc: &Service) -> anyhow::Result<u64> {
        self.prune_in(&svc.store.pg).await
    }

    async fn prune_in(&self, pg: &sqlx::PgPool) -> anyhow::Result<u64> {
        let before = self.now().date_naive() - chrono::Duration::days(RETENTION_DAYS);
        store::prune_usage(pg, before).await
    }

    /// Writes what has been counted (the job does it every minute; the
    /// owner's views and the keys page do it first, so they're current).
    pub async fn flush(&self, svc: &Service) -> anyhow::Result<()> {
        self.flush_to(&svc.store.pg).await
    }

    async fn flush_to(&self, pg: &sqlx::PgPool) -> anyhow::Result<()> {
        let _one = self.0.flushing.lock().await;
        let taken = std::mem::take(&mut *lock(&self.0.counts));
        if taken.cells.is_empty() {
            return Ok(());
        }
        let rows: Vec<store::UsageRow> = taken
            .cells
            .iter()
            .map(|(c, n)| store::UsageRow {
                day: c.day,
                kind: c.kind.name().to_string(),
                caller: c.caller.clone(),
                endpoint: c.endpoint.clone(),
                requests: *n,
            })
            .collect();
        if let Err(e) = store::add_usage(pg, &rows).await {
            // Put them back for the next try.
            let mut g = lock(&self.0.counts);
            for (c, n) in taken.cells {
                *g.cells.entry(c).or_default() += n;
            }
            for (k, at) in taken.keys_seen {
                let e = g.keys_seen.entry(k).or_insert(at);
                *e = (*e).max(at);
            }
            for (k, at) in taken.partners_seen {
                let e = g.partners_seen.entry(k).or_insert(at);
                *e = (*e).max(at);
            }
            return Err(e);
        }
        let keys: Vec<(i64, DateTime<Utc>)> = taken.keys_seen.into_iter().collect();
        let partners: Vec<(String, DateTime<Utc>)> = taken.partners_seen.into_iter().collect();
        if let Err(e) = store::touch_keys(pg, &keys).await {
            tracing::warn!(error = %e, "dev: recording when keys were used failed");
        }
        if let Err(e) = store::touch_callers(pg, Kind::Partner.name(), &partners).await {
            tracing::warn!(error = %e, "dev: recording when partners called failed");
        }
        Ok(())
    }
}

/// Puts `v` in a lookup cache of at most [`KEYS_CACHED_MAX`]: when full,
/// the expired entries go first, then (still full) the whole cache; a
/// cache never makes room by dropping another cache's entries.
fn remember<V>(map: &mut HashMap<[u8; 32], V>, k: [u8; 32], v: V, at: impl Fn(&V) -> Instant) {
    if map.len() >= KEYS_CACHED_MAX && !map.contains_key(&k) {
        map.retain(|_, v| at(v).elapsed() < KEY_TTL);
        if map.len() >= KEYS_CACHED_MAX {
            map.clear();
        }
    }
    map.insert(k, v);
}

/// The stake a developer key needs under these settings.
pub fn min_stake_of(st: &settings::Settings) -> f64 {
    let v = st.get("community.dev.min_stake").as_f64();
    let v = v.unwrap_or_else(|| st.f64("community.min_hold_to_watch"));
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

// ---- hooks ----

/// The `/api/v1` limiter's hook: a key that identifies gets the client rate,
/// keyed by its wallet (so a wallet's keys share it); anything else keeps
/// the rate it had.
pub async fn v1_rate(
    svc: &Service,
    h: &HeaderMap,
    who: &Who,
    key: Option<String>,
    rps: u32,
) -> (Option<String>, u32) {
    if *who != Who::Public {
        return (key, rps);
    }
    match bearer(h) {
        Some(t) if t.starts_with(TOKEN_PREFIX) => {
            match svc.dev.identify(svc, t, &address(h, None)).await {
                Some(k) => (Some(format!("d:{}", k.wallet)), crate::http_v1::CLIENT_RPS),
                None => (key, rps),
            }
        }
        _ => (key, rps),
    }
}

/// The methods `/api/v1` answers across origins.
pub const CORS_METHODS: &str = "GET, HEAD, OPTIONS";

/// The answer to a CORS preflight on `/api/v1`.
fn preflight() -> Response {
    let mut r = StatusCode::NO_CONTENT.into_response();
    let h = r.headers_mut();
    h.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    h.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static(CORS_METHODS),
    );
    h.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("authorization, content-type"),
    );
    h.insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static("86400"),
    );
    r
}

/// `/api/v1`'s outer layer: answers CORS preflights, counts each request
/// by caller and route template, and lets any origin read `GET`/`HEAD`
/// answers (no credentials).
pub async fn v1_edge(State(svc): State<Service>, req: Request, next: Next) -> Response {
    let method = req.method().clone();
    if method == Method::OPTIONS {
        return preflight();
    }
    let endpoint = req
        .extensions()
        .get::<MatchedPath>()
        .map(|m| m.as_str().to_string());
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip());
    let caller = match &endpoint {
        Some(_) => Some(svc.dev.caller(&svc, req.headers(), peer).await),
        None => None,
    };
    let mut res = next.run(req).await;
    if let (Some(e), Some(c)) = (endpoint, caller) {
        svc.dev.count(&svc, &c, &e);
    }
    if method == Method::GET || method == Method::HEAD {
        res.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static("*"),
        );
    }
    res
}

/// `/mcp`'s Origin check (DNS rebinding): a request without an Origin (not
/// a browser) is fine; a browser page only from this site's configured
/// addresses, `https://` and any of its names (`site.rs`; any localhost
/// origin when the main name is localhost, as for sign-in; localhost
/// without the feature).
/// The request's own Host is never trusted.
pub fn mcp_origin_ok(svc: &Service, h: &HeaderMap) -> bool {
    let site = svc
        .dev
        .community()
        .map_or_else(|| super::site::Site::new("localhost"), |c| c.site.clone());
    mcp_origin_allowed(&site, h.get(header::ORIGIN).map(|o| o.to_str()))
}

/// [`mcp_origin_ok`] on its parts: the site's names and the Origin
/// header as sent (`Err`: not text).
pub fn mcp_origin_allowed(
    site: &super::site::Site,
    origin: Option<Result<&str, axum::http::header::ToStrError>>,
) -> bool {
    match origin {
        None => true,
        Some(Err(_)) => false,
        Some(Ok(o)) => site.origin_allowed(o),
    }
}

/// The MCP tools and methods counted by name; anything else is `mcp:other`.
const MCP_TOOLS: &[&str] = &[
    "status",
    "find",
    "describe",
    "run",
    "ownership",
    "narrative_breadth",
];
const MCP_METHODS: &[&str] = &[
    "initialize",
    "ping",
    "tools/list",
    "resources/list",
    "prompts/list",
];

/// The endpoints a JSON-RPC message (or batch) counts as: `mcp:<tool>` per
/// tool call, `mcp:<method>` for the rest; notifications aren't counted.
pub fn mcp_endpoints(msg: &Value) -> Vec<String> {
    let one = |m: &Value| -> Option<String> {
        m.get("id")?;
        let method = m.get("method").and_then(Value::as_str).unwrap_or("");
        Some(if method == "tools/call" {
            let tool = m["params"]["name"].as_str().unwrap_or("");
            if MCP_TOOLS.contains(&tool) {
                format!("mcp:{tool}")
            } else {
                "mcp:other".into()
            }
        } else if MCP_METHODS.contains(&method) {
            format!("mcp:{method}")
        } else {
            "mcp:other".into()
        })
    };
    match msg {
        Value::Array(batch) => batch.iter().take(50).filter_map(one).collect(),
        m => one(m).into_iter().collect(),
    }
}

/// `/mcp`'s hook: counts the message's calls by caller. A developer key is
/// for attribution only: the actor (and so the scope) is unchanged.
pub async fn mcp_seen(svc: &Service, h: &HeaderMap, actor: &Actor, msg: &Value) {
    let endpoints = mcp_endpoints(msg);
    if endpoints.is_empty() {
        return;
    }
    let caller = match actor {
        Actor::Owner => Caller::Owner("owner".into()),
        Actor::Agent { name, .. } => Caller::Owner(format!("agent:{}", ask::clean(name, 40))),
        Actor::Public => svc.dev.caller(svc, h, None).await,
    };
    for e in endpoints {
        svc.dev.count(svc, &caller, &e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_long_random_and_prefixed() {
        let a = new_token();
        let b = new_token();
        assert_ne!(a, b);
        assert!(a.starts_with("mbd_"));
        let raw = bs58::decode(&a[4..]).into_vec().unwrap();
        assert_eq!(raw.len(), 32);
        assert_eq!(token_prefix(&a).len(), 8);
        assert!(a.starts_with(&token_prefix(&a)));
        assert_eq!(token_hash(&a), token_hash(&a));
        assert_ne!(token_hash(&a), token_hash(&b));
    }

    #[test]
    fn wallets_shorten_to_four_and_four() {
        assert_eq!(
            wallet_short("5EiWvT6QnZ2c1pGq8uXbYv9rJmKh3sDfLa7oPw1W1kw"),
            "5EiW…W1kw"
        );
        assert_eq!(wallet_short("short"), "short");
    }

    #[test]
    fn token_counts_read_plainly() {
        assert_eq!(tokens(100_000.0), "100,000");
        assert_eq!(tokens(1_234_567.0), "1,234,567");
        assert_eq!(tokens(999.0), "999");
        assert_eq!(tokens(2_500.5), "2,500.5");
        assert_eq!(tokens(0.0), "0");
        assert_eq!(tokens(f64::NAN), "0");
        // A tenth that rounds up carries into the whole part.
        assert_eq!(tokens(99_999.97), "100,000");
        assert_eq!(tokens(1.96), "2");
        assert_eq!(tokens(-2.5), "-2.5");
        assert_eq!(tokens(0.04), "0");
    }

    #[test]
    fn only_tokens_shaped_like_keys_are_looked_up() {
        let t = new_token();
        assert!(shaped(&t));
        assert!(shaped(&format!(
            "{TOKEN_PREFIX}{}",
            bs58::encode([0u8; 32]).into_string()
        )));
        for bad in [
            "mbd_".to_string(),
            "mbd_short".into(),
            format!("{t}x"),
            t.replace("mbd_", "mbc_"),
            format!("mbd_{}", "0".repeat(44)),
            format!("mbd_{}", bs58::encode([7u8; 31]).into_string()),
            format!("mbd_{}", "z".repeat(200)),
        ] {
            assert!(!shaped(&bad), "{bad}");
        }
    }

    #[test]
    fn made_up_keys_never_push_out_real_ones() {
        let mut real: HashMap<[u8; 32], Instant> = HashMap::new();
        let mut unknown: HashMap<[u8; 32], Instant> = HashMap::new();
        remember(&mut real, [1; 32], Instant::now(), |at| *at);
        for i in 0..(3 * KEYS_CACHED_MAX as u32) {
            let mut k = [0u8; 32];
            k[..4].copy_from_slice(&i.to_le_bytes());
            remember(&mut unknown, k, Instant::now(), |at| *at);
            assert!(unknown.len() <= KEYS_CACHED_MAX);
        }
        assert!(real.contains_key(&[1; 32]));
    }

    #[test]
    fn the_version_has_a_short_commit() {
        let v = version();
        let c = v["commit"].as_str().unwrap();
        assert!(!c.is_empty());
        let s = v["short"].as_str().unwrap();
        assert!(s.len() == 7 || c == "unknown", "{v}");
        assert!(v["built_at"].is_null() || v["built_at"].is_string());
    }

    #[test]
    fn mcp_origins_are_the_sites_names_only() {
        use super::super::site::Site;
        let site = Site::new("brain.example")
            .with_aliases("pump.brain.example")
            .unwrap();
        let ok = |d: &Site, o: &str| mcp_origin_allowed(d, Some(Ok(o)));
        assert!(mcp_origin_allowed(&site, None), "not a browser");
        for name in ["brain.example", "pump.brain.example"] {
            assert!(ok(&site, &format!("https://{name}")));
            assert!(!ok(&site, &format!("http://{name}")), "https only");
            assert!(!ok(&site, &format!("https://{name}.evil.example")));
        }
        assert!(!ok(&site, "https://evil.example"), "whatever Host it sends");
        assert!(!ok(&site, "null"));
        // Local development, and a brain without the feature: localhost.
        let local = Site::new("localhost:4361");
        assert!(ok(&local, "http://localhost:4360"));
        assert!(ok(&local, "http://127.0.0.1:4361"));
        assert!(!ok(&local, "https://brain.example"));
    }

    #[test]
    fn mcp_calls_count_by_tool_and_never_by_free_text() {
        let m = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "find", "arguments": {}}});
        assert_eq!(mcp_endpoints(&m), vec!["mcp:find"]);
        let batch = json!([
            {"jsonrpc": "2.0", "id": 1, "method": "initialize"},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "<script>"}},
            {"jsonrpc": "2.0", "id": 3, "method": "made/up"},
        ]);
        assert_eq!(
            mcp_endpoints(&batch),
            vec!["mcp:initialize", "mcp:other", "mcp:other"]
        );
    }

    #[test]
    fn the_stake_setting_is_validated() {
        assert!(settings::validate("community.dev.min_stake", &Value::Null).is_ok());
        assert!(settings::validate("community.dev.min_stake", &json!(250_000)).is_ok());
        assert!(settings::validate("community.dev.min_stake", &json!(0)).is_ok());
        assert!(settings::validate("community.dev.min_stake", &json!(-1)).is_err());
        assert!(settings::validate("community.dev.min_stake", &json!("lots")).is_err());
        assert!(settings::validate("community.dev.min_stake", &json!(1e13)).is_err());
    }

    #[test]
    fn the_stake_setting_falls_back_to_the_holder_minimum() {
        let mut st = settings::Settings::defaults();
        assert_eq!(min_stake_of(&st), 100_000.0);
        st.values
            .insert("community.min_hold_to_watch".into(), json!(5_000));
        assert_eq!(min_stake_of(&st), 5_000.0);
        st.values
            .insert("community.dev.min_stake".into(), json!(250_000));
        assert_eq!(min_stake_of(&st), 250_000.0);
    }

    #[tokio::test]
    async fn addresses_come_from_the_trusted_proxy_else_the_connection() {
        // No proxy header: the connection's address (whatever the mode).
        let h = HeaderMap::new();
        assert_eq!(address(&h, None), "direct");
        let peer: IpAddr = "10.0.0.1".parse().unwrap();
        assert_eq!(address(&h, Some(peer)), "10.0.0.1");
        // MCP has no peer of its own: the edge's record of the connection
        // (one bucket per caller, never one for everyone).
        let a = relay::with_peer(Some("192.0.2.1".parse().unwrap()), async {
            address(&h, None)
        })
        .await;
        let b = relay::with_peer(Some("192.0.2.2".parse().unwrap()), async {
            address(&h, None)
        })
        .await;
        assert_eq!((a.as_str(), b.as_str()), ("192.0.2.1", "192.0.2.2"));
        // The proxy's word in each mode is relay's (its own tests).
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", "6.6.6.6, 203.0.113.9".parse().unwrap());
        h.insert("fly-client-ip", "198.51.100.7".parse().unwrap());
        let mode = relay::TrustProxy::from_env();
        assert_eq!(
            address(&h, Some(peer)),
            relay::address(mode, &h, Some(peer))
        );
    }

    /// The unknown-key lookups are counted before they are made (review
    /// F15 of the re-review). With no room to count a new visitor (a flood
    /// of addresses), a bounded number of lookups a minute still goes
    /// through for all of them together, so real keys keep working; past
    /// that they are refused, never made uncounted (review F13).
    #[test]
    fn key_lookups_are_reserved_first_and_bounded_when_full() {
        let d = Dev::default();
        let t = Instant::now();
        for _ in 0..UNKNOWN_PER_VISITOR {
            assert_eq!(d.reserve_lookup(1, t), Some(Place::Visitor(1, t)));
        }
        assert!(d.reserve_lookup(1, t).is_none(), "its share is used");
        // One that found a live key is given back.
        d.give_back(Place::Visitor(1, t));
        assert!(d.reserve_lookup(1, t).is_some());
        // The map full of other visitors.
        {
            let mut m = lock(&d.0.misses);
            for k in 10..(10 + relay::MAX_VISITORS as u64) {
                let _ = m.allow(k, t, UNKNOWN_WINDOW, UNKNOWN_PER_VISITOR);
            }
        }
        // A visitor with its own count keeps it (and its limit).
        assert!(d.reserve_lookup(1, t).is_none());
        // New visitors share SHARED_LOOKUPS a minute, then are refused.
        for i in 0..SHARED_LOOKUPS {
            assert_eq!(
                d.reserve_lookup(u64::MAX - i as u64, t),
                Some(Place::Shared(t)),
                "{i}"
            );
        }
        assert!(d.reserve_lookup(u64::MAX - 1000, t).is_none(), "bounded");
        // A lookup that found a live key gives its place back.
        d.give_back(Place::Shared(t));
        assert_eq!(d.reserve_lookup(u64::MAX - 1001, t), Some(Place::Shared(t)));
        // The next minute, more.
        let later = t + SHARED_WINDOW + Duration::from_secs(1);
        assert_eq!(
            d.reserve_lookup(u64::MAX - 1002, later),
            Some(Place::Shared(later))
        );
        assert!(
            matches!(
                d.reserve_lookup(u64::MAX, t + UNKNOWN_WINDOW + Duration::from_secs(61)),
                Some(Place::Visitor(..))
            ),
            "its own count once the window frees room"
        );
    }

    #[test]
    fn visitors_are_hashed_with_a_salt_that_changes_daily() {
        let d = Dev::default();
        let day = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let a = d.visitor("203.0.113.9", day);
        assert_eq!(a, d.visitor("203.0.113.9", day));
        assert_ne!(a, d.visitor("203.0.113.10", day));
        assert_eq!(a.len(), 16);
        assert!(!a.contains("203.0"));
        let next = d.visitor("203.0.113.9", day.succ_opt().unwrap());
        assert_ne!(a, next, "a new day, a new salt");
        // Another process (or a restart) can't link the hashes either.
        assert_ne!(a, Dev::default().visitor("203.0.113.9", day));
    }
}
