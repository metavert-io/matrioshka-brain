//! The client data API (`/api/v1`): what apps built on the brain read, and
//! how they ask it to watch pools. Read routes are public and rate-capped;
//! registering interest needs a client token (or the owner's).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration as StdDuration, Instant};

use chrono::{DateTime, Duration, TimeZone, Utc};
use mb_store::{clients, market};
use mb_types::{InstrumentId, Pubkey};
use serde_json::{Value, json};

use crate::{Caller, Result, Service, ServiceError};

/// A client app, resolved from its bearer token.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientInfo {
    pub name: String,
    pub daily_credits: f64,
    pub max_pools: i32,
}

/// Who is calling a v1 route.
#[derive(Clone, Debug, PartialEq)]
pub enum Who {
    Owner,
    Client(Arc<ClientInfo>),
    Public,
}

impl Who {
    /// Key for rate limiting and logs.
    pub fn key(&self) -> String {
        match self {
            Who::Owner => "owner".into(),
            Who::Client(c) => format!("client:{}", c.name),
            Who::Public => "public".into(),
        }
    }
}

/// A lookup result (`None`: no such token) and when it was made.
type CachedClient = (Option<Arc<ClientInfo>>, Instant);

/// Token hash → client, cached briefly so every request isn't a query.
#[derive(Default, Clone)]
pub struct ClientCache {
    inner: Arc<Mutex<HashMap<[u8; 32], CachedClient>>>,
}

const CACHE_TTL: StdDuration = StdDuration::from_secs(30);

/// Credits reserved per client for calls in flight, and how many of its
/// reservations have ended (so a ledger total read before one ended is
/// known to be out of date).
#[derive(Default, Clone)]
pub struct Reserved(Arc<Mutex<HashMap<String, (f64, u64)>>>);

/// One reservation; released when dropped (after the call is attributed).
pub struct Reservation {
    pool: Reserved,
    client: String,
    credits: f64,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut m = self.pool.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((held, ended)) = m.get_mut(&self.client) {
            *held = (*held - self.credits).max(0.0);
            *ended += 1;
        }
    }
}

/// Why a reservation wasn't made.
#[derive(Debug, PartialEq)]
pub enum NotReserved {
    /// The cap would be passed.
    Full,
    /// A reservation ended after the ledger was read: read it again.
    Stale,
}

impl Reserved {
    /// The client's count of ended reservations: read it before reading the
    /// ledger and pass it to [`Reserved::take_at`].
    pub fn mark(&self, client: &str) -> u64 {
        let m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        m.get(client).map_or(0, |(_, ended)| *ended)
    }

    /// Reserves `credits` for `client` if `spent` (from the ledger) plus what
    /// is already in flight stays within `cap`.
    pub fn take(&self, client: &str, spent: f64, cap: f64, credits: f64) -> Option<Reservation> {
        let mark = self.mark(client);
        self.take_at(client, mark, spent, cap, credits).ok()
    }

    /// [`Reserved::take`] for a ledger total read after `mark`: `Stale` when
    /// a reservation has ended since (its spend may be in the ledger now, or
    /// not yet in the total read), so a call that finished meanwhile can't
    /// be missed by both.
    pub fn take_at(
        &self,
        client: &str,
        mark: u64,
        spent: f64,
        cap: f64,
        credits: f64,
    ) -> std::result::Result<Reservation, NotReserved> {
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let (held, ended) = m.entry(client.to_string()).or_insert((0.0, 0));
        if *ended != mark {
            return Err(NotReserved::Stale);
        }
        if spent + *held + credits > cap {
            return Err(NotReserved::Full);
        }
        *held += credits;
        Ok(Reservation {
            pool: self.clone(),
            client: client.to_string(),
            credits,
        })
    }

    /// Reserves `credits` for `client` against `cap`: the ledger is read
    /// (`spent`) after noting the ended reservations, and read again, up to
    /// [`RESERVE_RETRIES`] times, while one ends meanwhile, so two calls
    /// can't both take the last credit. `Full` (with what the ledger said)
    /// only when the cap would be passed; `Busy` when reservations kept
    /// ending under every read.
    pub async fn reserve<F, Fut>(
        &self,
        client: &str,
        cap: f64,
        credits: f64,
        mut spent: F,
    ) -> anyhow::Result<std::result::Result<Reservation, Refused>>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = anyhow::Result<f64>>,
    {
        for _ in 0..=RESERVE_RETRIES {
            let mark = self.mark(client);
            let s = spent().await?;
            match self.take_at(client, mark, s, cap, credits) {
                Ok(r) => return Ok(Ok(r)),
                Err(NotReserved::Full) => return Ok(Err(Refused::Full { spent: s })),
                Err(NotReserved::Stale) => {}
            }
        }
        Ok(Err(Refused::Busy))
    }
}

/// Fresh reads of the ledger a reservation tries after its first.
pub const RESERVE_RETRIES: usize = 20;

/// Why [`Reserved::reserve`] made no reservation.
#[derive(Debug, PartialEq)]
pub enum Refused {
    /// The cap would be passed (`spent`: the ledger's total then).
    Full { spent: f64 },
    /// The client's other calls kept ending under every read: try again.
    Busy,
}
pub const MAX_POOLS_PER_CALL: usize = 200;

/// Client tokens look like `mbc_<base58 of 32 random bytes>`.
pub fn new_token() -> String {
    let bytes: [u8; 32] = rand::random();
    format!("mbc_{}", bs58::encode(bytes).into_string())
}

pub fn token_hash(token: &str) -> [u8; 32] {
    *blake3::hash(token.as_bytes()).as_bytes()
}

/// UNIX seconds (integer or fractional) or RFC 3339.
pub fn parse_time(s: &str) -> Option<DateTime<Utc>> {
    if let Ok(x) = s.parse::<f64>() {
        return Utc.timestamp_micros((x * 1e6) as i64).single();
    }
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// Comma-separated pool addresses, checked and de-duplicated.
/// SOL and the stablecoins: never the traded side of a pool.
const PLAIN_MINTS: &[&str] = &[
    "So11111111111111111111111111111111111111112",
    "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
    "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB",
];

pub fn parse_pools(s: &str) -> Result<Vec<String>> {
    let mut v: Vec<String> = vec![];
    for a in s.split(',').map(str::trim).filter(|a| !a.is_empty()) {
        a.parse::<Pubkey>()
            .map_err(|_| ServiceError::BadRequest(format!("not a Solana address: {a}")))?;
        if !v.iter().any(|x| x == a) {
            v.push(a.to_string());
        }
    }
    if v.is_empty() {
        return Err(ServiceError::BadRequest("no pools given".into()));
    }
    if v.len() > MAX_POOLS_PER_CALL {
        return Err(ServiceError::BadRequest(format!(
            "at most {MAX_POOLS_PER_CALL} pools per call"
        )));
    }
    Ok(v)
}

impl Service {
    pub async fn who(&self, bearer: Option<&str>) -> Who {
        if self.caller(bearer) == Caller::Owner {
            return Who::Owner;
        }
        let Some(t) = bearer.filter(|t| t.starts_with("mbc_")) else {
            return Who::Public;
        };
        let h = token_hash(t);
        if let Some((c, at)) = self.clients.inner.lock().unwrap().get(&h).cloned()
            && at.elapsed() < CACHE_TTL
        {
            return c.map_or(Who::Public, Who::Client);
        }
        let found = match clients::by_hash(&self.store.pg, &h).await {
            Ok(c) => c.map(|c| {
                Arc::new(ClientInfo {
                    name: c.name,
                    daily_credits: c.daily_credits as f64,
                    max_pools: c.max_pools,
                })
            }),
            Err(e) => {
                tracing::warn!(error = %e, "client lookup failed");
                return Who::Public;
            }
        };
        let mut cache = self.clients.inner.lock().unwrap();
        if cache.len() > 10_000 {
            cache.clear();
        }
        cache.insert(h, (found.clone(), Instant::now()));
        found.map_or(Who::Public, Who::Client)
    }

    // ---- clients (owner) ----

    /// Creates (or re-keys) a client and returns its token. The token is shown
    /// once; only its hash is stored.
    pub async fn client_add(
        &self,
        caller: Caller,
        name: &str,
        daily_credits: f64,
        max_pools: i32,
    ) -> Result<Value> {
        if caller != Caller::Owner {
            return Err(ServiceError::Forbidden);
        }
        if name.is_empty()
            || name.len() > 40
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(ServiceError::BadRequest(
                "name: 1–40 letters, digits, - or _".into(),
            ));
        }
        let token = new_token();
        clients::create(
            &self.store.pg,
            name,
            &token_hash(&token),
            daily_credits.clamp(0.0, 50_000.0) as f32,
            max_pools.clamp(1, 1_000),
        )
        .await?;
        self.clients.inner.lock().unwrap().clear();
        Ok(
            json!({ "name": name, "token": token, "daily_credits": daily_credits, "max_pools": max_pools }),
        )
    }

    pub async fn client_list(&self, caller: Caller) -> Result<Value> {
        if caller != Caller::Owner {
            return Err(ServiceError::Forbidden);
        }
        let midnight = Utc::now()
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc();
        let mut out = vec![];
        for c in clients::list(&self.store.pg).await? {
            let spent = clients::spent(&self.store.pg, &c.name, midnight).await?;
            let pools = clients::interests(&self.store.pg, Some(&c.name))
                .await?
                .len();
            out.push(json!({ "client": c, "spent_today": spent, "interest_pools": pools }));
        }
        Ok(json!({ "clients": out }))
    }

    pub async fn client_revoke(&self, caller: Caller, name: &str) -> Result<Value> {
        if caller != Caller::Owner {
            return Err(ServiceError::Forbidden);
        }
        let revoked = clients::revoke(&self.store.pg, name).await?;
        self.clients.inner.lock().unwrap().clear();
        self.interest_changed.notify_one();
        Ok(json!({ "revoked": revoked }))
    }

    // ---- reads ----

    pub async fn v1_universe(&self, tiers: Option<&str>) -> Result<Value> {
        let tiers: Vec<String> = tiers
            .unwrap_or("hot,warm")
            .split(',')
            .map(|t| t.trim().to_string())
            .filter(|t| matches!(t.as_str(), "hot" | "warm" | "cold"))
            .collect();
        let pools = market::universe(&self.store.pg, &tiers).await?;
        Ok(json!({
            "pools": pools,
            "source": "CoinGecko on-chain data (GeckoTerminal); tiers and sources by the brain",
        }))
    }

    pub async fn v1_bars(
        &self,
        pools: &str,
        tf: &str,
        from: Option<&str>,
        to: Option<&str>,
    ) -> Result<Value> {
        let pools = parse_pools(pools)?;
        let tf = market::Timeframe::parse(tf)
            .ok_or_else(|| ServiceError::BadRequest("tf: 1m, 5m or 1h".into()))?;
        let to = to.and_then(parse_time).unwrap_or_else(Utc::now);
        let (default_span, max_span) = match tf {
            market::Timeframe::M1 => (Duration::hours(24), Duration::days(7)),
            market::Timeframe::M5 => (Duration::hours(48), Duration::days(30)),
            market::Timeframe::H1 => (Duration::days(14), Duration::days(200)),
        };
        let from = from
            .and_then(parse_time)
            .unwrap_or(to - default_span)
            .max(to - max_span);
        let bars = market::bars(&self.store.pg, &pools, tf, from, to).await?;
        Ok(json!({
            "tf": tf.seconds(), "from": from, "to": to,
            "columns": ["t", "open", "high", "low", "close", "volume_usd"],
            "bars": bars,
            "source": "CoinGecko on-chain OHLCV",
        }))
    }

    pub async fn v1_trades(
        &self,
        pools: &str,
        since: Option<&str>,
        limit: Option<i64>,
    ) -> Result<Value> {
        let pools = parse_pools(pools)?;
        let since = since
            .and_then(parse_time)
            .unwrap_or_else(|| Utc::now() - Duration::hours(24));
        let limit = limit.unwrap_or(300).clamp(1, 1000);
        let trades = market::trades(&self.store.pg, &pools, since, limit).await?;
        Ok(
            json!({ "since": since, "limit": limit, "trades": trades, "source": "CoinGecko on-chain trades" }),
        )
    }

    pub async fn v1_holders(&self, pools: &str) -> Result<Value> {
        let pools = parse_pools(pools)?;
        // The traded token: the side that isn't SOL or a stablecoin.
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT address, CASE WHEN base_mint = ANY($2) AND NOT quote_mint = ANY($2)
                                  THEN quote_mint ELSE base_mint END
             FROM pools WHERE address = ANY($1)",
        )
        .bind(&pools)
        .bind(PLAIN_MINTS)
        .fetch_all(&self.store.pg)
        .await
        .map_err(|e| ServiceError::Internal(e.into()))?;
        let mints: Vec<String> = rows.iter().map(|r| r.1.clone()).collect();
        let by_mint = market::holders(&self.store.pg, &mints).await?;
        let mut out = serde_json::Map::new();
        for (pool, mint) in rows {
            out.insert(
                pool,
                json!({ "mint": mint, "holders": by_mint.get(&mint).cloned().unwrap_or(Value::Null) }),
            );
        }
        Ok(json!({ "pools": out, "source": "CoinGecko on-chain token info and top holders" }))
    }

    /// Holders by token mint: `{ mints: { mint: {...} } }`.
    pub async fn v1_holders_by_mint(&self, mints: &str) -> Result<Value> {
        let mints = parse_pools(mints).map_err(|_| {
            ServiceError::BadRequest("give mints as comma-separated addresses".into())
        })?;
        let by_mint = market::holders(&self.store.pg, &mints).await?;
        Ok(json!({ "mints": by_mint, "source": "CoinGecko on-chain token info and top holders" }))
    }

    async fn instrument_of(&self, pool: &str) -> Result<InstrumentId> {
        pool.parse::<Pubkey>()
            .map_err(|_| ServiceError::BadRequest("not a Solana address".into()))?;
        let r: Option<(i32,)> =
            sqlx::query_as("SELECT instrument_id FROM pools WHERE address = $1")
                .bind(pool)
                .fetch_optional(&self.store.pg)
                .await
                .map_err(|e| ServiceError::Internal(e.into()))?;
        r.map(|r| InstrumentId(r.0 as u32))
            .ok_or_else(|| ServiceError::NotFound("pool not tracked".into()))
    }

    /// The feature vector in force at `at` (default: now, from memory).
    pub async fn v1_features(&self, pool: &str, at: Option<&str>) -> Result<Value> {
        let id = self.instrument_of(pool).await?;
        let v = match at {
            None => self.features.latest(id),
            Some(a) => {
                let t = parse_time(a).ok_or_else(|| {
                    ServiceError::BadRequest("at: UNIX seconds or RFC 3339".into())
                })?;
                mb_store::features::at(&self.store.pg, &mb_features::registry::HASH, id, t).await?
            }
        };
        let v =
            v.ok_or_else(|| ServiceError::NotFound("no feature vector for that time".into()))?;
        Ok(json!({ "pool": pool, "vector": crate::features::to_json(&v) }))
    }

    pub async fn v1_feature_series(
        &self,
        pool: &str,
        from: Option<&str>,
        to: Option<&str>,
        step_s: Option<i64>,
    ) -> Result<Value> {
        let id = self.instrument_of(pool).await?;
        let to = to.and_then(parse_time).unwrap_or_else(Utc::now);
        let from = from
            .and_then(parse_time)
            .unwrap_or(to - Duration::hours(2))
            .max(to - Duration::days(14));
        // Keep responses to a few thousand rows.
        let span = (to - from).num_seconds().max(10);
        let step = step_s.unwrap_or(10).max(span / 3000).max(10).div_euclid(10) * 10;
        let vs = mb_store::features::range(
            &self.store.pg,
            &mb_features::registry::HASH,
            Some(id),
            from,
            to,
            step,
        )
        .await?;
        let names: Vec<&str> = mb_features::FEATURES.iter().map(|f| f.name).collect();
        let rows: Vec<Value> = vs
            .iter()
            .map(|v| {
                let mut r = vec![json!(v.at / 1_000_000)];
                r.extend(v.values.iter().map(
                    |x| {
                        if x.is_finite() { json!(x) } else { Value::Null }
                    },
                ));
                Value::Array(r)
            })
            .collect();
        Ok(json!({
            "pool": pool, "step_s": step, "registry": mb_features::registry::hash_hex(),
            "columns": std::iter::once("t").chain(names).collect::<Vec<_>>(),
            "rows": rows,
        }))
    }

    pub fn v1_feature_registry(&self) -> Value {
        json!({
            "set": mb_features::registry::SET_NAME,
            "hash": mb_features::registry::hash_hex(),
            "bucket_s": mb_features::BUCKET_US / 1_000_000,
            "features": mb_features::FEATURES,
        })
    }

    // ---- interest ----

    pub async fn interest_add(&self, who: &Who, pools: &[String], ttl_s: i64) -> Result<Value> {
        let (name, max_pools) = match who {
            Who::Client(c) => (c.name.clone(), c.max_pools),
            Who::Owner => ("owner".to_string(), 1_000),
            Who::Public => return Err(ServiceError::Unauthorized),
        };
        if who == &Who::Owner {
            // The owner registers interest under its own client row.
            clients::create_owner_row(&self.store.pg).await?;
        }
        let pools = parse_pools(&pools.join(","))?;
        let until = Utc::now() + Duration::seconds(ttl_s.clamp(60, 7 * 86_400));
        match clients::add_interest(&self.store.pg, &name, max_pools, &pools, until).await? {
            Ok(n) => {
                self.interest_changed.notify_one();
                Ok(json!({ "client": name, "registered": n, "until": until,
                           "note": "pools not yet tracked join the universe at the next refresh, which this request triggers" }))
            }
            Err(total) => Err(ServiceError::BadRequest(format!(
                "that would make {total} pools; this client may hold {max_pools}"
            ))),
        }
    }

    pub async fn interest_list(&self, who: &Who) -> Result<Value> {
        let name = match who {
            Who::Client(c) => Some(c.name.as_str()),
            Who::Owner => None,
            Who::Public => return Err(ServiceError::Unauthorized),
        };
        let rows = clients::interests(&self.store.pg, name).await?;
        let tracked: Vec<(String, String)> =
            sqlx::query_as("SELECT address, tier FROM pools WHERE address = ANY($1)")
                .bind(rows.iter().map(|r| r.pool.clone()).collect::<Vec<_>>())
                .fetch_all(&self.store.pg)
                .await
                .map_err(|e| ServiceError::Internal(e.into()))?;
        let tier: HashMap<String, String> = tracked.into_iter().collect();
        let out: Vec<Value> = rows
            .into_iter()
            .map(|r| {
                let t = tier.get(&r.pool).cloned();
                json!({ "client": r.client, "pool": r.pool, "until": r.until, "tier": t })
            })
            .collect();
        Ok(json!({ "interest": out }))
    }

    pub async fn interest_remove(&self, who: &Who, pools: &[String]) -> Result<Value> {
        let name = match who {
            Who::Client(c) => c.name.clone(),
            Who::Owner => "owner".to_string(),
            Who::Public => return Err(ServiceError::Unauthorized),
        };
        let n = clients::remove_interest(&self.store.pg, &name, pools).await?;
        self.interest_changed.notify_one();
        Ok(json!({ "removed": n }))
    }
}

impl Service {
    /// Replays `[from, to]` from the event log and compares every vector with
    /// the one the live brain stored: the determinism check.
    pub async fn replay_verify(&self, caller: Caller, from: &str, to: &str) -> Result<Value> {
        if caller != Caller::Owner {
            return Err(ServiceError::Forbidden);
        }
        let from = parse_time(from).ok_or_else(|| ServiceError::BadRequest("from".into()))?;
        let to = parse_time(to).ok_or_else(|| ServiceError::BadRequest("to".into()))?;
        if to <= from || to - from > Duration::days(2) {
            return Err(ServiceError::BadRequest("from < to, at most 2 days".into()));
        }
        let dir = self.data_dir.join("events");
        let (f_us, t_us) = (from.timestamp_micros(), to.timestamp_micros());
        let replayed = tokio::task::spawn_blocking(move || {
            let mut vs = vec![];
            let s = mb_features::replay::run(&dir, f_us, t_us, |it| {
                if let mb_features::replay::Item::Vector(v) = it {
                    vs.push(v.clone());
                }
                std::ops::ControlFlow::Continue(())
            });
            s.map(|s| (s, vs))
        })
        .await
        .map_err(|e| ServiceError::Internal(e.into()))?
        .map_err(|e| ServiceError::Internal(e.into()))?;
        let (summary, vs) = replayed;
        let stored = mb_store::features::range(
            &self.store.pg,
            &mb_features::registry::HASH,
            None,
            from,
            to,
            10,
        )
        .await?;
        let key = |v: &mb_features::FeatureVector| (v.at, v.instrument.0);
        let live: HashMap<(i64, u32), [u8; 32]> = stored
            .iter()
            .map(|v| (key(v), mb_features::digest([v])))
            .collect();
        let (mut same, mut differ, mut replay_only) = (0u64, 0u64, 0u64);
        let mut first_diff = None;
        for v in &vs {
            match live.get(&key(v)) {
                Some(d) if *d == mb_features::digest([v]) => same += 1,
                Some(_) => {
                    differ += 1;
                    first_diff.get_or_insert(json!({ "at": v.at, "instrument": v.instrument.0 }));
                }
                None => replay_only += 1,
            }
        }
        let replay_keys: std::collections::HashSet<(i64, u32)> = vs.iter().map(key).collect();
        let live_only = live.keys().filter(|k| !replay_keys.contains(k)).count();
        Ok(json!({
            "replay": summary,
            "stored": stored.len(),
            "identical": same,
            "different": differ,
            "only_in_replay": replay_only,
            "only_stored": live_only,
            "first_difference": first_diff,
            "byte_identical": differ == 0 && live_only == 0 && same > 0,
        }))
    }
}

impl Service {
    /// The deepest Solana pool for a token mint: a tracked one if the brain
    /// knows it, else CoinGecko's list of the token's pools (one call,
    /// charged to the asking client).
    pub async fn resolve_mint(&self, who: &Who, mint: &str) -> Result<Value> {
        let client = match who {
            Who::Client(c) => c.name.clone(),
            Who::Owner => "owner".to_string(),
            Who::Public => return Err(ServiceError::Unauthorized),
        };
        mint.parse::<Pubkey>()
            .map_err(|_| ServiceError::BadRequest(format!("not a Solana address: {mint}")))?;
        let known: Option<Value> = sqlx::query_scalar(
            "SELECT jsonb_build_object('pool', p.address, 'dex', p.dex, 'reserve_usd', p.reserve_usd,
                    'volume_h24_usd', p.volume_h24_usd, 'tier', p.tier,
                    'symbol', t.symbol, 'name', t.name, 'image_url', t.image_url)
             FROM pools p LEFT JOIN tokens t ON t.mint = $1
             WHERE (p.base_mint = $1 OR p.quote_mint = $1) AND p.tier IN ('hot', 'warm')
             ORDER BY p.volume_h24_usd DESC NULLS LAST LIMIT 1",
        )
        .bind(mint)
        .fetch_optional(&self.store.pg)
        .await
        .map_err(|e| ServiceError::Internal(e.into()))?;
        if let Some(mut v) = known {
            v["mint"] = json!(mint);
            v["from"] = json!("tracked");
            return Ok(v);
        }
        // One call, reserved against the client's daily cap before it is made:
        // the ledger is read after noting the ended reservations, and read
        // again if one ended meanwhile, so two calls can't both take the last
        // credit.
        let _reservation = match who {
            Who::Client(c) => {
                let midnight = Utc::now()
                    .date_naive()
                    .and_hms_opt(0, 0, 0)
                    .expect("midnight")
                    .and_utc();
                let pg = &self.store.pg;
                let name = c.name.as_str();
                match self
                    .reserved
                    .reserve(name, c.daily_credits, 1.0, || {
                        clients::spent(pg, name, midnight)
                    })
                    .await?
                {
                    Ok(r) => Some(r),
                    Err(Refused::Full { spent }) => {
                        return Err(ServiceError::OverBudget(format!(
                            "daily credit cap reached ({spent:.0} of {:.0} used); the mint is resolved only for tracked tokens until midnight UTC",
                            c.daily_credits
                        )));
                    }
                    Err(Refused::Busy) => {
                        return Err(ServiceError::Conflict(
                            "busy: this app's other calls are being counted just now; try again in a moment".into(),
                        ));
                    }
                }
            }
            _ => None,
        };
        let path = format!("/onchain/networks/solana/tokens/{mint}/pools");
        let q = [
            ("include", "base_token,quote_token,dex".to_string()),
            ("sort", "h24_volume_usd_liquidity_desc".to_string()),
        ];
        let f = match self
            .cg
            .get(
                "/onchain/networks/{n}/tokens/{a}/pools",
                &path,
                &q,
                mb_perceive::Priority::Warm,
            )
            .await
        {
            Ok(f) => f,
            Err(mb_perceive::coingecko::FetchError::Http { status: 404, .. }) => {
                return Err(ServiceError::NotFound(
                    "CoinGecko does not know that token".into(),
                ));
            }
            Err(e) => return Err(ServiceError::Internal(anyhow::anyhow!(e.to_string()))),
        };
        let _ = mb_store::universe::attribute(&self.store.pg, &f.evidence, &client).await;
        let rows = mb_perceive::coingecko::parse::pools(&f.json);
        // Wallets collect spam tokens whose pools report absurd reserves, so
        // the busiest believable pool wins, not the deepest.
        let mut skipped = vec![];
        let mut best: Option<&mb_perceive::coingecko::parse::PoolRow> = None;
        for r in &rows {
            if let Some(why) = implausible(r.stats.reserve_usd, r.stats.fdv_usd) {
                skipped.push(json!({ "pool": r.address, "dex": r.dex, "reserve_usd": r.stats.reserve_usd, "reason": why }));
                continue;
            }
            if best.is_none_or(|b| r.stats.h24.volume_usd > b.stats.h24.volume_usd) {
                best = Some(r);
            }
        }
        let Some(best) = best else {
            return Err(ServiceError::NotFound(if rows.is_empty() {
                "CoinGecko lists no pool for that token".into()
            } else {
                format!(
                    "no believable pool for that token ({} skipped for implausible reserves)",
                    skipped.len()
                )
            }));
        };
        let meta = [&best.base, &best.quote]
            .into_iter()
            .flatten()
            .find(|t| t.address == mint);
        skipped.truncate(5);
        Ok(json!({
            "mint": mint, "pool": best.address, "dex": best.dex,
            "reserve_usd": best.stats.reserve_usd, "volume_h24_usd": best.stats.h24.volume_usd,
            "fdv_usd": best.stats.fdv_usd,
            "symbol": meta.and_then(|m| m.symbol.clone()), "name": meta.and_then(|m| m.name.clone()),
            "image_url": meta.and_then(|m| m.image_url.clone()),
            "tier": Value::Null, "from": "coingecko", "pools_listed": rows.len(), "skipped": skipped,
            "evidence": mb_contracts::hex32::encode(&f.evidence),
        }))
    }
}

/// Why a pool's reported reserve can't be believed, if it can't: over $3B, or
/// over 2.5 times the token's fully diluted value.
pub fn implausible(reserve: Option<f64>, fdv: Option<f64>) -> Option<&'static str> {
    let r = reserve?;
    if r > 3e9 {
        return Some("reserve over $3B");
    }
    match fdv {
        Some(f) if f > 0.0 && r > 2.5 * f => Some("reserve over 2.5 × FDV"),
        _ => None,
    }
}

#[cfg(test)]
mod resolve_tests {
    use super::{NotReserved, RESERVE_RETRIES, Refused, Reserved, implausible};

    /// A resolve whose every ledger read is made stale by another call
    /// ending is told to try again, never that its cap is reached; one past
    /// the cap is told so (review F8 of the re-review).
    #[tokio::test]
    async fn reservations_that_keep_going_stale_are_busy_not_full() {
        let r = Reserved::default();
        let reads = std::sync::atomic::AtomicUsize::new(0);
        let got = r
            .reserve("app", 100.0, 1.0, || {
                reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                // Another of the app's calls ends while the ledger is read.
                drop(r.take("app", 0.0, 100.0, 1.0));
                async { Ok(3.0) }
            })
            .await
            .unwrap();
        assert_eq!(got.err(), Some(Refused::Busy));
        assert_eq!(reads.into_inner(), RESERVE_RETRIES + 1);
        // A quiet moment: reserved on the first read.
        assert!(
            r.reserve("app", 100.0, 1.0, || async { Ok(3.0) })
                .await
                .unwrap()
                .is_ok()
        );
        // The cap: full, with what the ledger said.
        assert_eq!(
            r.reserve("app", 10.0, 1.0, || async { Ok(10.0) })
                .await
                .unwrap()
                .err(),
            Some(Refused::Full { spent: 10.0 })
        );
    }

    #[test]
    fn a_call_finishing_between_the_ledger_read_and_the_reservation_is_seen() {
        let r = Reserved::default();
        // A reads the ledger (9 of 10 spent)...
        let mark = r.mark("app");
        let stale_spent = 9.0;
        // ...meanwhile B reserves the last credit, spends it (the ledger now
        // says 10) and lets its reservation go.
        let b = r
            .take("app", 9.0, 10.0, 1.0)
            .expect("B gets the last credit");
        drop(b);
        // A's stale total would let it spend an 11th credit: refused, read again.
        assert_eq!(
            r.take_at("app", mark, stale_spent, 10.0, 1.0).err(),
            Some(NotReserved::Stale)
        );
        let fresh = r.mark("app");
        assert_eq!(
            r.take_at("app", fresh, 10.0, 10.0, 1.0).err(),
            Some(NotReserved::Full)
        );
    }

    #[test]
    fn reservations_hold_the_cap_across_concurrent_calls() {
        let r = Reserved::default();
        let a = r.take("app", 8.0, 10.0, 1.0).expect("9 of 10");
        let b = r.take("app", 8.0, 10.0, 1.0).expect("10 of 10");
        assert!(r.take("app", 8.0, 10.0, 1.0).is_none(), "11 of 10");
        assert!(r.take("other", 0.0, 10.0, 1.0).is_some());
        drop(a);
        // The ledger now shows the finished call.
        assert!(r.take("app", 9.0, 10.0, 1.0).is_none());
        drop(b);
        assert!(r.take("app", 9.0, 10.0, 1.0).is_some());
        assert!(r.take("zero", 0.0, 0.0, 1.0).is_none());
    }

    #[test]
    fn spoofed_reserves_are_skipped() {
        assert_eq!(implausible(Some(2.19e9), Some(5e9)), None);
        assert!(implausible(Some(3.1e9), None).is_some());
        assert!(implausible(Some(14e6), Some(2e6)).is_some());
        assert_eq!(implausible(Some(211e3), Some(1.2e6)), None);
        assert_eq!(implausible(None, Some(1.0)), None);
    }
}
