//! Phase 1 universe and CoinGecko refresh loops: discovery, tiering, pool
//! sweeps, token security, holders, bars and trades. The real attention
//! allocator replaces the fixed tiering rule in Phase 4.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::Utc;
use mb_contracts::{Bar, Body, Event, EvidenceRef, PriceRef, Source};
use mb_perceive::Priority;
use mb_perceive::coingecko::{CoinGecko, Fetched, NETWORK, parse};
use mb_service::Status;
use mb_store::{Store, universe as uni};
use mb_types::{InstrumentId, known, now_us, secs_to_us};
use tokio::sync::mpsc;

use crate::config::Config;
use crate::registry::{PoolInfo, Shared};

#[derive(Clone)]
pub struct Ctx {
    pub cg: CoinGecko,
    pub store: Store,
    pub reg: Shared,
    pub emit: mpsc::Sender<Event>,
    pub status: Arc<RwLock<Status>>,
    pub cfg: Config,
    /// Solana RPC, for token supply (holder shares the provider leaves out).
    pub rpc: Option<mb_perceive::solana::rpc::Rpc>,
}

/// Held while tiers change (the refresh and the attention pass).
static TIERS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Pools clients asked for, by pool, and the responses fetched for them.
#[derive(Default)]
struct Interest {
    by_pool: std::collections::BTreeMap<String, Vec<String>>,
    fetched: Vec<(Fetched, Vec<parse::PoolRow>, &'static str)>,
}

pub fn event(
    source: Source,
    instrument: Option<InstrumentId>,
    event_time: i64,
    available_at: i64,
    evidence: Option<EvidenceRef>,
    body: Body,
) -> Event {
    Event {
        seq: 0,
        event_time,
        available_at,
        source,
        instrument,
        evidence,
        body,
    }
}

pub(crate) fn evref(f: &Fetched, index: usize) -> Option<EvidenceRef> {
    Some(EvidenceRef {
        hash: f.evidence,
        index: index as u32,
    })
}

impl Ctx {
    fn rest_ok(&self) {
        let mut s = self.status.write().unwrap();
        s.set_feed("coingecko_rest", "up", "");
        s.feed_event("coingecko_rest", now_us());
    }

    fn rest_err(&self, e: &dyn std::fmt::Display) {
        let msg = e.to_string();
        let state = if !self.cg.has_key() {
            "idle"
        } else if msg.starts_with("not sent") {
            "budget"
        } else {
            "down"
        };
        self.status
            .write()
            .unwrap()
            .set_feed("coingecko_rest", state, msg);
    }

    pub(crate) async fn get(
        &self,
        endpoint: &str,
        path: String,
        q: &[(&str, String)],
        p: Priority,
    ) -> Option<Fetched> {
        match self.cg.get(endpoint, &path, q, p).await {
            Ok(f) => {
                self.rest_ok();
                Some(f)
            }
            Err(e) => {
                if self.cg.has_key() {
                    tracing::warn!(endpoint, error = %e, "coingecko call failed");
                }
                self.rest_err(&e);
                None
            }
        }
    }

    pub(crate) async fn send(&self, ev: Event) {
        let _ = self.emit.send(ev).await;
    }

    /// Discovery + tiering. Returns the number of tracked pools.
    pub async fn refresh(&self) -> anyhow::Result<usize> {
        let pages = self.cfg.tracked.div_ceil(20).max(1);
        let mut fetched: Vec<(Fetched, Vec<parse::PoolRow>, &'static str)> = vec![];
        let base_q = |sort: &str, min: f64, page: usize, dex: Option<&str>| {
            let mut q = vec![
                ("networks", NETWORK.to_string()),
                ("sort", sort.to_string()),
                ("reserve_in_usd_min", format!("{min}")),
                ("include", "base_token,quote_token,dex".to_string()),
                ("page", page.to_string()),
            ];
            if let Some(d) = dex {
                q.push(("dexes", d.to_string()));
            }
            q
        };
        for page in 1..=pages {
            let q = base_q("h24_volume_usd_desc", 10_000.0, page, None);
            if let Some(f) = self
                .get(
                    "/onchain/pools/megafilter",
                    "/onchain/pools/megafilter".into(),
                    &q,
                    Priority::Discovery,
                )
                .await
            {
                let rows = parse::pools(&f.json);
                let empty = rows.is_empty();
                fetched.push((f, rows, "top_volume"));
                if empty {
                    break;
                }
            }
        }
        for page in 1..=2 {
            let q = base_q(
                "h1_trending",
                self.cfg.hot_min_reserve_usd,
                page,
                Some("pumpswap"),
            );
            if let Some(f) = self
                .get(
                    "/onchain/pools/megafilter",
                    "/onchain/pools/megafilter".into(),
                    &q,
                    Priority::Discovery,
                )
                .await
            {
                let rows = parse::pools(&f.json);
                fetched.push((f, rows, "trending_pumpswap"));
            }
        }
        // Venues discovery looks at on purpose (MB_DISCOVERY_DEXES): the
        // megafilter's DEX filter, one page each.
        for dex in &self.cfg.discovery_dexes {
            let q = base_q("h24_volume_usd_desc", 10_000.0, 1, Some(dex));
            if let Some(f) = self
                .get(
                    "/onchain/pools/megafilter",
                    "/onchain/pools/megafilter".into(),
                    &q,
                    Priority::Discovery,
                )
                .await
            {
                let rows = parse::pools(&f.json);
                fetched.push((f, rows, "venue"));
            }
        }
        // The wider market: established pools (≥ 14 days old, real depth),
        // trending over 24 hours, and brand-new pools.
        for page in 1..=3 {
            let mut q = base_q("h24_volume_usd_desc", 50_000.0, page, None);
            q.push(("pool_created_hour_min", "336".to_string()));
            if let Some(f) = self
                .get(
                    "/onchain/pools/megafilter",
                    "/onchain/pools/megafilter".into(),
                    &q,
                    Priority::Discovery,
                )
                .await
            {
                let rows = parse::pools(&f.json);
                fetched.push((f, rows, "established"));
            }
        }
        let inc = [("include", "base_token,quote_token,dex".to_string())];
        for (path, q, tag) in [
            (
                format!("/onchain/networks/{NETWORK}/trending_pools"),
                vec![inc[0].clone(), ("duration", "24h".to_string())],
                "trending_24h",
            ),
            (
                format!("/onchain/networks/{NETWORK}/new_pools"),
                inc.to_vec(),
                "new",
            ),
        ] {
            let endpoint = if tag == "new" {
                "/onchain/networks/{n}/new_pools"
            } else {
                "/onchain/networks/{n}/trending_pools"
            };
            if let Some(f) = self.get(endpoint, path, &q, Priority::Discovery).await {
                let rows = parse::pools(&f.json);
                fetched.push((f, rows, tag));
            }
        }
        anyhow::ensure!(!fetched.is_empty(), "no discovery responses");
        self.note_candidates(
            &fetched
                .iter()
                .map(|(f, rows, tag)| (f, rows.as_slice(), *tag))
                .collect::<Vec<_>>(),
        )
        .await;
        let interest = self.interest_lookup(&fetched).await;
        fetched.extend(interest.fetched);

        // Tokens and pools.
        let mut seen = HashSet::new();
        let mut tokens = vec![];
        let mut ups = vec![];
        let mut tags: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for (_, rows, tag) in &fetched {
            for r in rows {
                tags.entry(r.address.clone())
                    .or_default()
                    .push(tag.to_string());
                for t in [&r.base, &r.quote].into_iter().flatten() {
                    tokens.push(uni::TokenUpsert {
                        mint: t.address.clone(),
                        symbol: t.symbol.clone(),
                        name: t.name.clone(),
                        decimals: t.decimals,
                        coingecko_id: t.coingecko_id.clone(),
                        image_url: t.image_url.clone(),
                    });
                }
                let from_interest = *tag == "interest";
                if seen.insert(r.address.clone())
                    && (from_interest || ups.len() < self.cfg.tracked * 3)
                {
                    ups.push(uni::PoolUpsert {
                        address: r.address.clone(),
                        dex: r.dex.clone(),
                        name: r.name.clone(),
                        base_mint: r.base_mint.clone(),
                        quote_mint: r.quote_mint.clone(),
                        created_at: r.created_at,
                        reserve_usd: r.stats.reserve_usd,
                        volume_h24_usd: Some(r.stats.h24.volume_usd),
                        tx_h1: Some((r.stats.h1.buys + r.stats.h1.sells) as i32),
                    });
                }
            }
        }
        uni::upsert_tokens(&self.store.pg, &tokens).await?;
        let ids = uni::upsert_pools(&self.store.pg, &ups).await?;
        anyhow::ensure!(
            ids.len() == ups.len(),
            "pool upsert returned {} ids for {} pools",
            ids.len(),
            ups.len()
        );

        // Tiering: the attention allocator picks the hot set. Tier changes
        // happen under one lock, shared with the attention pass.
        let _tiers = TIERS.lock().await;
        let hot = self.allocate_hot(&ups).await?;
        let hot_set: HashSet<&str> = hot.iter().map(|h| h.0.as_str()).collect();
        // Warm: a mix of every discovery source, taken in turn, so the set
        // holds the established market as well as what is busy and new.
        let reason = |tag: &str| match tag {
            "top_volume" => "top Solana pools by 24 h volume",
            "established" => "established: ≥ 14 days old, ≥ $50k reserve",
            "trending_24h" => "trending over 24 h",
            "trending_pumpswap" => "trending PumpSwap pool",
            "new" => "new pool",
            "venue" => "a venue discovery looks at on purpose",
            _ => "discovered",
        };
        let known_ups: HashSet<&str> = ups.iter().map(|u| u.address.as_str()).collect();
        // One warm pool per traded token (the first its sources rank), and
        // none of SOL or stablecoins against each other: clients see more
        // distinct tokens for the same refresh cost.
        let traded: HashMap<&str, Option<&str>> = ups
            .iter()
            .map(|u| (u.address.as_str(), traded_token(u)))
            .collect();
        let mut tokens_seen: HashSet<&str> = hot
            .iter()
            .filter_map(|h| traded.get(h.0.as_str()).copied().flatten())
            .collect();
        let mut queues: Vec<(&str, std::collections::VecDeque<&str>)> = vec![];
        for tag in [
            "top_volume",
            "established",
            "trending_24h",
            "new",
            "trending_pumpswap",
            "venue",
        ] {
            let q: std::collections::VecDeque<&str> = fetched
                .iter()
                .filter(|f| f.2 == tag)
                .flat_map(|f| f.1.iter().map(|r| r.address.as_str()))
                .filter(|a| known_ups.contains(a))
                .collect();
            queues.push((tag, q));
        }
        let want = self.cfg.tracked.saturating_sub(hot.len());
        let mut warm: Vec<(String, String)> = vec![];
        let mut taken: HashSet<&str> = HashSet::new();
        while warm.len() < want && queues.iter().any(|q| !q.1.is_empty()) {
            for (tag, q) in queues.iter_mut() {
                while let Some(a) = q.pop_front() {
                    if hot_set.contains(a) || interest.by_pool.contains_key(a) || !taken.insert(a) {
                        continue;
                    }
                    match traded.get(a).copied().flatten() {
                        Some(t) if tokens_seen.insert(t) => {}
                        _ => continue,
                    }
                    warm.push((a.to_string(), reason(tag).to_string()));
                    break;
                }
                if warm.len() >= want {
                    break;
                }
            }
        }
        // Pools clients asked for are tracked on top of the discovered set.
        for (pool, clients) in &interest.by_pool {
            if !hot_set.contains(pool.as_str()) {
                warm.push((pool.clone(), format!("interest: {}", clients.join(", "))));
            }
        }
        uni::add_sources(
            &self.store.pg,
            &tags
                .into_iter()
                .map(|(a, mut t)| {
                    t.sort();
                    t.dedup();
                    (a, t)
                })
                .collect::<Vec<_>>(),
        )
        .await?;
        uni::set_tier(&self.store.pg, "hot", &hot, "warm").await?;
        uni::set_tier(&self.store.pg, "warm", &warm, "cold").await?;
        self.reload().await?;
        {
            let mut s = self.status.write().unwrap();
            s.universe.tracked = hot.len() + warm.len();
            s.universe.hot = hot.len();
            s.universe.warm = warm.len();
            s.universe.refreshed_at = Some(now_us());
            s.universe.last_error = None;
        }

        // Stats events (free: they came with discovery). Sent only now that
        // the registry knows every pool, so none is skipped on the way to the
        // database; each cites its row's position in the response.
        for (f, rows, _) in &fetched {
            for r in rows {
                let Some(id) = self.reg.id_of(&r.address) else {
                    continue;
                };
                self.send(event(
                    Source::CoinGeckoRest,
                    Some(id),
                    f.received_at,
                    f.received_at,
                    evref(f, r.index as usize),
                    Body::PoolStats(r.stats.clone()),
                ))
                .await;
            }
        }
        Ok(hot.len() + warm.len())
    }

    /// Active client interest, and pool data for interest pools that neither
    /// discovery nor the database knows yet (charged to the asking client,
    /// within its daily cap).
    async fn interest_lookup(
        &self,
        discovered: &[(Fetched, Vec<parse::PoolRow>, &'static str)],
    ) -> Interest {
        let mut out = Interest::default();
        let rows = match mb_store::clients::interests(&self.store.pg, None).await {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(error = %e, "reading client interest failed");
                return out;
            }
        };
        for r in rows {
            out.by_pool.entry(r.pool).or_default().push(r.client);
        }
        let seen: HashSet<&str> = discovered
            .iter()
            .flat_map(|d| d.1.iter().map(|r| r.address.as_str()))
            .collect();
        let wanted: Vec<String> = out.by_pool.keys().cloned().collect();
        // Interest pools the database knows still need fresh rows (tokens,
        // stats) to be upserted with the rest, so fetch every interest pool
        // discovery didn't return; 30 per call.
        let missing: Vec<String> = wanted
            .into_iter()
            .filter(|a| !seen.contains(a.as_str()))
            .collect();
        let midnight = Utc::now()
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc();
        for chunk in missing.chunks(30) {
            // Charged to the client with the most pools in the chunk.
            let mut count: std::collections::BTreeMap<&str, usize> = Default::default();
            for p in chunk {
                for c in &out.by_pool[p] {
                    *count.entry(c.as_str()).or_default() += 1;
                }
            }
            let payer = count
                .iter()
                .max_by_key(|x| *x.1)
                .map(|x| x.0.to_string())
                .unwrap_or_default();
            let cap: Option<(f32,)> =
                sqlx::query_as("SELECT daily_credits FROM clients WHERE name = $1")
                    .bind(&payer)
                    .fetch_optional(&self.store.pg)
                    .await
                    .ok()
                    .flatten();
            let spent = mb_store::clients::spent(&self.store.pg, &payer, midnight)
                .await
                .unwrap_or(f64::MAX);
            if payer != "owner" && cap.is_none_or(|c| spent + 1.0 > c.0 as f64) {
                tracing::info!(client = %payer, spent, "client credit cap reached; interest pools wait");
                for p in chunk {
                    out.by_pool.remove(p);
                }
                continue;
            }
            let path = format!(
                "/onchain/networks/{NETWORK}/pools/multi/{}",
                chunk.join(",")
            );
            let q = [("include", "base_token,quote_token,dex".to_string())];
            if let Some(f) = self
                .get(
                    "/onchain/networks/{n}/pools/multi/{a}",
                    path,
                    &q,
                    Priority::Warm,
                )
                .await
            {
                let _ = uni::attribute(&self.store.pg, &f.evidence, &payer).await;
                let rows = parse::pools(&f.json);
                let found: HashSet<&str> = rows.iter().map(|r| r.address.as_str()).collect();
                for p in chunk {
                    if !found.contains(p.as_str()) {
                        tracing::info!(pool = %p, "interest pool not found on CoinGecko");
                        out.by_pool.remove(p);
                    }
                }
                out.fetched.push((f, rows, "interest"));
            } else {
                for p in chunk {
                    out.by_pool.remove(p);
                }
            }
        }
        out
    }

    /// Rebuilds the in-memory registry from the database.
    /// Re-picks the hot set from what the database knows, without calling
    /// CoinGecko: run when a policy loads (its pool gets the fast feed now,
    /// not at the next refresh, which may be 30 minutes away or out of
    /// budget) and every few minutes (expired policies let their pools go).
    pub async fn attention_pass(&self) -> anyhow::Result<()> {
        let _tiers = TIERS.lock().await;
        let hot = self.allocate_hot(&[]).await?;
        uni::set_tier(&self.store.pg, "hot", &hot, "warm").await?;
        self.reload().await?;
        self.status.write().unwrap().universe.hot = hot.len();
        Ok(())
    }

    pub async fn reload(&self) -> anyhow::Result<()> {
        let rows = uni::pools(&self.store.pg).await?;
        let mut described = vec![];
        {
            let mut r = self.reg.inner.write().unwrap();
            for p in rows {
                let id = InstrumentId(p.instrument_id as u32);
                let prev = r.by_id.get(&id).cloned();
                let info = PoolInfo {
                    id,
                    address: p.address.clone(),
                    dex: p.dex.unwrap_or_default(),
                    symbol: p
                        .symbol
                        .unwrap_or_else(|| p.name.clone().unwrap_or_default()),
                    base_mint: p.base_mint,
                    quote_mint: p.quote_mint,
                    base_decimals: p.base_decimals.map(|d| d as u8),
                    quote_decimals: p.quote_decimals.map(|d| d as u8),
                    tier: p.tier,
                    base_vault: p
                        .base_vault
                        .and_then(|v| v.parse().ok())
                        .or(prev.as_ref().and_then(|x| x.base_vault)),
                    quote_vault: p
                        .quote_vault
                        .and_then(|v| v.parse().ok())
                        .or(prev.as_ref().and_then(|x| x.quote_vault)),
                    tx_h1: p.tx_h1.unwrap_or(0).max(0) as u32,
                    created_at: p.created_at.map(|t| t.timestamp_micros()),
                    reserve_usd: p.reserve_usd,
                    volume_h24_usd: p.volume_h24_usd,
                };
                // The log describes every pool when first seen this run and
                // whenever its description changes, so replay is self-contained.
                if let Some(now_info) = info.info()
                    && Some(&now_info) != prev.as_ref().and_then(|x| x.info()).as_ref()
                {
                    described.push(now_info);
                }
                r.by_addr.insert(p.address, id);
                r.by_id.insert(id, info);
            }
        }
        // The counts follow the registry, also when discovery is out of
        // budget (the list reloaded at start would otherwise show as 0).
        let (hot, warm) = (self.reg.tier("hot").len(), self.reg.tier("warm").len());
        {
            let mut s = self.status.write().unwrap();
            (s.universe.hot, s.universe.warm, s.universe.tracked) = (hot, warm, hot + warm);
        }
        self.reg.bump();
        for d in described {
            let now = now_us();
            let id = d.def.id;
            let _ = self
                .emit
                .send(event(
                    Source::Derived,
                    Some(id),
                    now,
                    now,
                    None,
                    Body::Instrument(d),
                ))
                .await;
        }
        Ok(())
    }

    /// pools/multi for hot and warm pools (50 per call) plus the SOL price.
    pub async fn sweep(&self) {
        let mut pools: Vec<PoolInfo> = self.reg.tier("hot");
        pools.extend(self.reg.tier("warm"));
        let mut sol_prices = vec![];
        for chunk in pools.chunks(50) {
            let addrs = chunk
                .iter()
                .map(|p| p.address.as_str())
                .collect::<Vec<_>>()
                .join(",");
            let path = format!("/onchain/networks/{NETWORK}/pools/multi/{addrs}");
            let Some(f) = self
                .get(
                    "/onchain/networks/{n}/pools/multi/{a}",
                    path,
                    &[],
                    Priority::Warm,
                )
                .await
            else {
                continue;
            };
            let rows = parse::pools(&f.json);
            // pools/multi reports locked liquidity (5.5): kept for the screen.
            if let Err(e) = mb_store::dexes::set_quality(
                &self.store.pg,
                &crate::pools::quality(&rows),
                &f.evidence,
                false,
            )
            .await
            {
                tracing::warn!(error = %e, "storing pool quality failed");
            }
            for r in rows.iter() {
                let i = r.index as usize;
                let Some(id) = self.reg.id_of(&r.address) else {
                    continue;
                };
                if r.quote_mint == known::WSOL.to_string()
                    && let Some(p) = r.stats.quote_price_usd
                {
                    sol_prices.push((p, f.evidence, i));
                }
                self.send(event(
                    Source::CoinGeckoRest,
                    Some(id),
                    f.received_at,
                    f.received_at,
                    evref(&f, i),
                    Body::PoolStats(r.stats.clone()),
                ))
                .await;
            }
            if !sol_prices.is_empty() {
                sol_prices.sort_by(|a, b| a.0.total_cmp(&b.0));
                let (usd, hash, i) = sol_prices[sol_prices.len() / 2];
                self.send(event(
                    Source::CoinGeckoRest,
                    None,
                    f.received_at,
                    f.received_at,
                    Some(EvidenceRef {
                        hash,
                        index: i as u32,
                    }),
                    Body::PriceRef(PriceRef {
                        asset: *known::WSOL,
                        usd,
                    }),
                ))
                .await;
                sol_prices.clear();
            }
        }
    }

    /// Token security info and holders for tokens that need refreshing.
    pub async fn token_info(&self) -> anyhow::Result<()> {
        for mint in uni::tokens_needing_info(&self.store.pg, &["hot", "warm"], 6 * 3600, 5).await? {
            if !self.fetch_info(&mint, Priority::Warm).await? {
                break;
            }
        }
        for mint in uni::tokens_needing_holders(&self.store.pg, 3600, 3).await? {
            if !self.fetch_holders(&mint, Priority::Warm).await? {
                break;
            }
        }
        Ok(())
    }

    /// Fetches a token's info (security, trust score) and records it.
    /// Returns false when the call wasn't made (budget or error).
    pub(crate) async fn fetch_info(&self, mint: &str, prio: Priority) -> anyhow::Result<bool> {
        if mint == known::WSOL.to_string() || mint == known::USDC.to_string() {
            uni::mark_info(&self.store.pg, mint, false).await?;
            return Ok(true);
        }
        let path = format!("/onchain/networks/{NETWORK}/tokens/{mint}/info");
        let Some(f) = self
            .get("/onchain/networks/{n}/tokens/{a}/info", path, &[], prio)
            .await
        else {
            return Ok(false);
        };
        if let Some((info, meta)) = parse::token_info(&f.json) {
            uni::upsert_tokens(
                &self.store.pg,
                &[uni::TokenUpsert {
                    mint: meta.address,
                    symbol: meta.symbol,
                    name: meta.name,
                    decimals: meta.decimals,
                    coingecko_id: meta.coingecko_id,
                    image_url: meta.image_url,
                }],
            )
            .await?;
            self.send(event(
                Source::CoinGeckoRest,
                None,
                f.received_at,
                f.received_at,
                evref(&f, 0),
                Body::TokenInfo(info),
            ))
            .await;
        }
        uni::mark_info(&self.store.pg, mint, false).await?;
        Ok(true)
    }

    /// Fetches a token's top holders (shares filled from Solana's supply
    /// when the provider leaves them out) and records them.
    pub(crate) async fn fetch_holders(&self, mint: &str, prio: Priority) -> anyhow::Result<bool> {
        let Ok(pk) = mint.parse() else {
            return Ok(true);
        };
        let path = format!("/onchain/networks/{NETWORK}/tokens/{mint}/top_holders");
        let Some(f) = self
            .get(
                "/onchain/networks/{n}/tokens/{a}/top_holders",
                path,
                &[],
                prio,
            )
            .await
        else {
            return Ok(false);
        };
        let mut h = parse::top_holders(&f.json, pk);
        // Shares filled from Solana's supply exist only once that answer
        // is in, so the event becomes available then, not before.
        let mut available = f.received_at;
        if h.top.iter().any(|x| x.pct.is_none())
            && let Some(at) = self.supply(mint, &mut h).await
        {
            available = available.max(at);
        }
        self.send(event(
            Source::CoinGeckoRest,
            None,
            f.received_at,
            available,
            evref(&f, 0),
            Body::Holders(h),
        ))
        .await;
        uni::mark_info(&self.store.pg, mint, true).await?;
        Ok(true)
    }

    /// Reads a token's supply from Solana (stored as evidence) and fills the
    /// holder shares CoinGecko left out. Returns when the answer arrived, if
    /// the shares were filled.
    async fn supply(&self, mint: &str, h: &mut mb_contracts::Holders) -> Option<mb_types::Ts> {
        let rpc = self.rpc.as_ref()?;
        let params = serde_json::json!([mint]);
        let r = match rpc.call_raw("getTokenSupply", params.clone()).await {
            Ok(r) => r,
            Err(e) => {
                tracing::debug!(mint, error = %e, "getTokenSupply failed");
                return None;
            }
        };
        let received_at = now_us();
        let sup = r.result["value"]["uiAmountString"]
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())?;
        let stored = self
            .store
            .evidence
            .put(mb_store::NewEvidence {
                source: "solana_rpc",
                endpoint: "getTokenSupply",
                params: serde_json::json!({ "params": params }),
                status: 200,
                fetched_at: Utc::now(),
                latency_ms: Some(r.latency_ms as i32),
                items: 1,
                bytes: &r.bytes,
            })
            .await;
        let hash = stored.ok()?;
        h.supply = Some(sup);
        h.supply_evidence = Some(EvidenceRef { hash, index: 0 });
        h.fill_shares();
        Some(received_at)
    }

    /// Recent 1-minute bars for hot pools.
    pub async fn bars(&self) {
        for p in self.reg.tier("hot") {
            let path = format!(
                "/onchain/networks/{NETWORK}/pools/{}/ohlcv/minute",
                p.address
            );
            let q = [
                ("aggregate", "1".to_string()),
                ("limit", "35".to_string()),
                ("token", "base".to_string()),
            ];
            let Some(f) = self
                .get(
                    "/onchain/networks/{n}/pools/{a}/ohlcv/{tf}",
                    path,
                    &q,
                    Priority::Hot,
                )
                .await
            else {
                continue;
            };
            for (i, t, o, h, l, c, v) in parse::ohlcv(&f.json) {
                let i = i as usize;
                let open = secs_to_us(t);
                let closed = open + secs_to_us(60) <= f.received_at;
                let bar = Bar {
                    interval_s: 60,
                    open: o,
                    high: h,
                    low: l,
                    close: c,
                    volume_usd: v,
                    closed,
                };
                self.send(event(
                    Source::CoinGeckoRest,
                    Some(p.id),
                    open,
                    f.received_at,
                    evref(&f, i),
                    Body::Bar(bar),
                ))
                .await;
            }
        }
    }

    /// Recent trades for hot pools.
    pub async fn trades(&self) {
        for p in self.reg.tier("hot") {
            let path = format!("/onchain/networks/{NETWORK}/pools/{}/trades", p.address);
            let Some(f) = self
                .get(
                    "/onchain/networks/{n}/pools/{a}/trades",
                    path,
                    &[],
                    Priority::Warm,
                )
                .await
            else {
                continue;
            };
            for (i, t, tr) in parse::trades(&f.json, &p.base_mint) {
                let i = i as usize;
                self.send(event(
                    Source::CoinGeckoRest,
                    Some(p.id),
                    t,
                    f.received_at,
                    evref(&f, i),
                    Body::Trade(tr),
                ))
                .await;
            }
        }
    }

    /// Provider usage reconcile and the daily budget schedule.
    pub async fn reconcile(&self) {
        self.cg
            .gov
            .set_daily(self.cfg.daily_for(Utc::now().date_naive()));
        if let Err(e) = self.cg.key_usage().await {
            tracing::warn!(error = %e, "key usage check failed");
        }
    }
}

/// Runs `f` every `every`, starting after `delay`.
pub async fn every<F, Fut>(name: &'static str, delay: Duration, every: Duration, f: F)
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    tokio::time::sleep(delay).await;
    let mut tick = tokio::time::interval(every);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let t = std::time::Instant::now();
        f().await;
        tracing::debug!(task = name, ms = t.elapsed().as_millis() as u64, "done");
    }
}

/// The token a pool trades: the side that isn't SOL or a stablecoin, or
/// `None` when both sides are.
pub(crate) fn traded_token(u: &uni::PoolUpsert) -> Option<&str> {
    let plain = |m: &str| {
        m == known::WSOL.to_string()
            || m == known::USDC.to_string()
            || m == "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB"
    };
    if !plain(&u.base_mint) {
        Some(&u.base_mint)
    } else if !plain(&u.quote_mint) {
        Some(&u.quote_mint)
    } else {
        None
    }
}
