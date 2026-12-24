//! Acquire on demand: when a lookup finds nothing or
//! too little for a coin a holder asked about, the brain starts collecting
//! it, so the next ask has data.
//!
//! Queueing (in the lookup, [`ask_for`]): the address must be a Solana
//! address (base58, 32 bytes), not MATRIOSHKA's own mint or pools, not an
//! excluded wallet, not a major token (`token_price` has those), not asked
//! by an excluded wallet, and asked by a wallet with at least
//! `community.min_hold_to_watch` MATRIOSHKA staked (one that only holds is
//! told so in plain words, `stake_note`, and answered from what the brain
//! has). One acquisition per coin in
//! [`DEDUP`] (a later ask only counts on it); at most
//! `community.ask.acquire_per_day` a UTC day site-wide and
//! `community.ask.acquire_per_wallet` per wallet; refusals in plain words.
//!
//! The worker ([`work_once`], every [`EVERY`] and when woken): resolves the
//! coin to a real pool on a known DEX through the brain's own lookup (its
//! universe, else CoinGecko's token or pool endpoint at backfill priority,
//! the mint as the pool's base token), refuses MATRIOSHKA's again, adds the
//! pool to the coins the brain watches (client interest, the store path of
//! `POST /api/v1/interest`, for a day, without waking an extra universe
//! refresh: from the next refresh the universe tracks it, the brain's
//! backfill fills its history and the study reads its pool's reserves), and
//! fetches its recent minute candles and trades from CoinGecko through the
//! governor at backfill priority (at most [`MAX_CREDITS`] credits). It is
//! `ready` once the brain holds prices for it, `failed` when none arrived
//! within [`GIVE_UP`] of it starting (or CoinGecko refused it), back to
//! `pending` when CoinGecko's budget refuses a step (resolving it, or its
//! candles or trades; tried again from the step still missing, failed after
//! [`BUDGET_WAIT`] from the request), `skipped`
//! when it isn't a coin the brain may collect (MATRIOSHKA on either side of
//! the pool included). Each paid lookup is recorded as it is done, so one
//! that waits for CoinGecko's budget and is tried again never pays for a
//! step twice, and its credits in all stay within [`MAX_CREDITS`]. Only
//! fixed hosts are called; no URL comes from input.

use std::collections::HashSet;
use std::time::Duration;

use chrono::{DateTime, TimeZone, Utc};
use mb_perceive::Priority;
use mb_perceive::coingecko::{FetchError, NETWORK, parse};
use mb_store::community_ask::{self as store, AcquireRequest, AcquireUpdate, Acquisition, Queued};
use mb_store::universe as uni;
use serde_json::{Value, json};

use super::tools::Ctx;
use crate::Service;
use crate::community::{Community, access, is_address};

/// One acquisition per coin in this window.
pub const DEDUP: chrono::Duration = chrono::Duration::hours(24);
/// How long a running acquisition waits for data before it is failed.
pub const GIVE_UP: chrono::Duration = chrono::Duration::minutes(45);
/// How long one waits for CoinGecko's budget before it is failed.
pub const BUDGET_WAIT: chrono::Duration = chrono::Duration::hours(6);
/// How often the worker looks (it is also woken when one is queued).
pub const EVERY: Duration = Duration::from_secs(20);
/// Acquisitions started per pass.
const PER_PASS: i64 = 3;
/// CoinGecko credits one acquisition may spend: resolving (at most 2), its
/// minute candles (1) and its trades (1).
pub const MAX_CREDITS: i32 = 4;
/// How long the brain keeps watching the coin (client interest, seconds).
const WATCH_S: i64 = 86_400;
/// Minute candles asked for (CoinGecko's page; about 16 hours).
const BARS: u32 = 1000;
/// DEXes known without the brain's DEX list (CoinGecko's ids).
const KNOWN_DEXES: &[&str] = &[
    "pumpswap",
    "pump-fun",
    "raydium",
    "raydium-clmm",
    "raydium-cp",
    "raydium-launchlab",
    "orca",
    "meteora",
    "meteora-damm-v2",
    "meteora-dbc",
    "fluxbeam",
    "lifinity-v2",
];

/// The words the model reads when the brain started collecting a coin.
pub const STARTED: &str = "The brain didn't have this coin's data and has started collecting it; ask again in a few minutes.";

/// Queues `coin` (an address a holder asked about) for collecting, or says
/// why not; the words the model reads. The acquisition joins the turn's
/// `acquiring` list either way it exists.
pub async fn ask_for(
    cx: &mut Ctx<'_>,
    coin: &str,
    pool: Option<&str>,
    symbol: Option<&str>,
) -> String {
    match queue(cx, coin, pool, symbol).await {
        Ok(a) => {
            if !cx.acquiring.contains(&a.id) {
                cx.acquiring.push(a.id);
            }
            cx.c.ask.acquire_wake.notify_one();
            match a.state.as_str() {
                "pending" | "running" => STARTED.to_string(),
                "ready" => "The brain collected this coin's data earlier today; what it found is what there is.".to_string(),
                _ => format!(
                    "The brain tried to collect this coin's data earlier today and couldn't: {}",
                    a.reason.as_deref().unwrap_or("no data arrived.")
                ),
            }
        }
        Err(words) => words,
    }
}

async fn queue(
    cx: &mut Ctx<'_>,
    coin: &str,
    pool: Option<&str>,
    symbol: Option<&str>,
) -> Result<Acquisition, String> {
    let own = |a: &str| cx.own(a);
    let asker = Asker {
        wallet: cx.wallet,
        staked: cx.staked,
        turn: Some(cx.turn),
        now: cx.now,
    };
    match queue_for(cx.svc, cx.c, cx.settings, &own, &asker, coin, pool, symbol).await {
        Ok(a) => Ok(a),
        Err(Refusal::Stake) => {
            cx.stake_note = Some(stake_note(cx.settings.min_hold));
            Err(crate::community::site::tok(NEEDS_STAKE))
        }
        Err(Refusal::Words(w)) => Err(w),
    }
}

/// Who asks for a coin to be collected: the wallet (for the caps; never
/// shown), what it stakes, the Ask turn (none from a coin's chart), and when.
pub struct Asker<'a> {
    pub wallet: &'a str,
    pub staked: f64,
    pub turn: Option<i64>,
    pub now: DateTime<Utc>,
}

/// Why a coin wasn't queued: words for the holder, or the wallet doesn't
/// stake enough (the caller says how, `stake_note`).
#[derive(Debug, PartialEq)]
pub enum Refusal {
    Words(String),
    Stake,
}

/// Queues `coin` for collecting for `asker`, through every check the Ask
/// lookups apply (the same caps, stake and exclusions): the path a coin's
/// chart uses too ("Collect its history"). `own`: MATRIOSHKA's mint and
/// pools.
#[allow(clippy::too_many_arguments)]
pub async fn queue_for(
    svc: &Service,
    c: &Community,
    st: &super::AskSettings,
    own: &(dyn Fn(&str) -> bool + Sync),
    asker: &Asker<'_>,
    coin: &str,
    pool: Option<&str>,
    symbol: Option<&str>,
) -> Result<Acquisition, Refusal> {
    let words = |s: &str| Refusal::Words(s.to_string());
    if !is_address(coin) {
        return Err(words(
            "The brain can only collect a coin by its Solana address.",
        ));
    }
    if own(coin) || pool.is_some_and(own) {
        return Err(words(&crate::community::site::tok(
            "The brain leaves MATRIOSHKA, the community's own coin, out of everything.",
        )));
    }
    if c.exclusion(coin).is_some() || coin == asker.wallet {
        return Err(words("That address is a wallet, not a coin."));
    }
    if super::majors::find(coin).is_some() {
        return Err(words(
            "That's one of the major tokens: token_price has its price.",
        ));
    }
    if c.exclusion(asker.wallet).is_some() {
        return Err(words(
            "The brain doesn't collect new coins for this wallet's questions.",
        ));
    }
    // Fetching a new coin is for wallets that stake (tokens only held can be
    // passed from wallet to wallet in a day); the holder is told how.
    if !access::weigh(c, asker.wallet, Some(asker.staked), st.min_hold, true).ok() {
        return Err(Refusal::Stake);
    }
    // An own copy has one asker: only the day's own number counts.
    let per_wallet = if c.has_token() {
        st.acquire_per_wallet
    } else {
        st.acquire_per_day
    };
    if st.acquire_per_day <= 0 || per_wallet <= 0 {
        return Err(words(
            "Collecting coins the brain doesn't have is off right now.",
        ));
    }
    let r = store::queue_acquisition(
        &svc.store.pg,
        &AcquireRequest {
            coin,
            pool,
            symbol: symbol.map(|s| super::clean(s, 20)).as_deref(),
            wallet: asker.wallet,
            turn: asker.turn,
            now: asker.now,
            dedup: DEDUP,
            per_day: st.acquire_per_day,
            per_wallet,
        },
    )
    .await
    .map_err(|e| {
        tracing::warn!(error = %e, "ask: queueing a coin failed");
        words("The brain couldn't start collecting this coin's data just now.")
    })?;
    match r {
        Queued::New(a) | Queued::Again(a) => Ok(a),
        Queued::SiteCap => Err(Refusal::Words(format!(
            "The brain didn't have this coin's data, and it has already started collecting {} today, as many as it may; it resets at 00:00 UTC.",
            coins(st.acquire_per_day)
        ))),
        Queued::WalletCap => Err(Refusal::Words(format!(
            "The brain didn't have this coin's data, and this wallet's questions have already started collecting {} today, as many as one wallet may; it resets at 00:00 UTC.",
            coins(per_wallet)
        ))),
    }
}

/// What the model reads when the asking wallet doesn't stake enough to
/// fetch a coin.
pub const NEEDS_STAKE: &str = "The brain doesn't have this coin's data, and fetching a new coin is only for holders who stake MATRIOSHKA; this holder doesn't stake enough, and the panel tells them how. Answer from what the brain has, and don't say it is collecting the coin.";

/// The holder's line when fetching a coin needs staked MATRIOSHKA.
pub fn stake_note(min_hold: f64) -> String {
    crate::community::site::tformat!(
        "Fetching a new coin is for holders who stake. Stake at least {} MATRIOSHKA to turn it on.",
        crate::community::mind::thousands(min_hold)
    )
}

/// Where a holder stakes.
pub const STAKE_HREF: &str = "#/holders/stake";

/// `stake_to_fetch` in an answer or a stored turn: `{text, href}` or null.
pub fn stake_json(note: Option<&str>) -> Value {
    match note {
        Some(t) => json!({"text": t, "href": STAKE_HREF}),
        None => Value::Null,
    }
}

fn coins(n: i64) -> String {
    if n == 1 {
        "1 coin".into()
    } else {
        format!("{n} coins")
    }
}

/// The `acquiring` items of an answer or a stored turn (their state now).
pub async fn acquiring_json(pg: &sqlx::PgPool, ids: &[i64]) -> Value {
    match store::acquisitions_by_id(pg, ids).await {
        Ok(v) => Value::Array(v.iter().map(item).collect()),
        Err(e) => {
            tracing::warn!(error = %e, "ask: reading acquisitions failed");
            json!([])
        }
    }
}

/// One acquisition as an answer shows it.
pub fn item(a: &Acquisition) -> Value {
    json!({
        "coin": a.coin,
        "symbol": a.symbol.as_deref().map(|s| super::clean(s, 20)),
        "state": a.state,
        "ready_at": a.ready_at.map(|t| t.timestamp_millis()),
    })
}

/// The worker (the community's hook).
pub fn start(svc: &Service, c: &std::sync::Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        loop {
            if let Err(e) = work_once(&svc, &c).await {
                tracing::warn!(error = %e, "ask: an acquisition pass failed");
            }
            let wake = c.ask.acquire_wake.clone();
            let _ = tokio::time::timeout(EVERY, wake.notified()).await;
        }
    });
}

/// One pass: starts up to [`PER_PASS`] pending acquisitions and checks the
/// running ones for data. Returns how many changed state.
pub async fn work_once(svc: &Service, c: &Community) -> anyhow::Result<usize> {
    let pg = &svc.store.pg;
    let now = c.now();
    let open = store::acquisitions_open(pg, 50).await?;
    let mut changed = 0;
    let mut started = 0;
    for a in open {
        if a.state == "pending" {
            if started >= PER_PASS {
                continue;
            }
            started += 1;
            changed += start_one(svc, c, &a, now).await? as usize;
        } else if check_ready(svc, &a, now).await? {
            changed += 1;
        }
    }
    Ok(changed)
}

fn set<'a>(state: &'a str, reason: Option<&'a str>) -> AcquireUpdate<'a> {
    AcquireUpdate {
        state,
        reason,
        ..Default::default()
    }
}

/// Whether the brain holds prices for the pool now (minute candles or pool
/// reserves in the last day, two at least).
async fn has_prices(pg: &sqlx::PgPool, pool: &str, now: DateTime<Utc>) -> anyhow::Result<bool> {
    let (bars, reserves) =
        store::price_readings(pg, pool, now - chrono::Duration::hours(24)).await?;
    Ok(bars >= 2 || reserves >= 2)
}

/// Whether a running acquisition has data now (ready), or has waited
/// [`GIVE_UP`] since it started without any (failed).
async fn check_ready(svc: &Service, a: &Acquisition, now: DateTime<Utc>) -> anyhow::Result<bool> {
    let pg = &svc.store.pg;
    let Some(pool) = &a.pool else {
        return Ok(false);
    };
    if has_prices(pg, pool, now).await? {
        store::update_acquisition(
            pg,
            a.id,
            &AcquireUpdate {
                state: "ready",
                ready_at: Some(now),
                ..Default::default()
            },
            now,
        )
        .await?;
        return Ok(true);
    }
    // From when it started: one that waited for CoinGecko's budget first
    // still gets its full wait.
    if now - a.started_at.unwrap_or(a.requested_at) > GIVE_UP {
        store::update_acquisition(
            pg,
            a.id,
            &set("failed", Some("no price data arrived for it.")),
            now,
        )
        .await?;
        return Ok(true);
    }
    Ok(false)
}

/// A pool found for the coin: its row from CoinGecko, if it was asked.
struct Found {
    pool: String,
    base_mint: String,
    quote_mint: Option<String>,
    symbol: Option<String>,
    row: Option<parse::PoolRow>,
}

/// The paid resolution steps, as recorded on the acquisition.
const STEP_TOKEN_POOLS: &str = "token_pools";
const STEP_POOL: &str = "pool";
const STEP_BARS: &str = "bars";
const STEP_TRADES: &str = "trades";

/// What one pass has spent on an acquisition: credits and the paid steps
/// done (recorded with its next update).
#[derive(Default)]
struct Spent {
    credits: i32,
    steps: Vec<&'static str>,
}

impl Spent {
    fn done(&mut self, step: &'static str, credits: i32) {
        self.credits += credits;
        if !self.steps.contains(&step) {
            self.steps.push(step);
        }
    }

    /// Whether a paid call still fits the acquisition's credits in all.
    fn room(&self, a: &Acquisition) -> bool {
        a.credits + self.credits < MAX_CREDITS
    }
}

const OUT_OF_CREDITS: &str =
    "it used all the CoinGecko lookups one coin may have (4) without finding its pool.";

async fn known_dexes(pg: &sqlx::PgPool) -> HashSet<String> {
    let mut v: HashSet<String> = KNOWN_DEXES.iter().map(|d| d.to_string()).collect();
    if let Ok(rows) = sqlx::query_scalar::<_, String>("SELECT id FROM dexes")
        .fetch_all(pg)
        .await
    {
        v.extend(rows);
    }
    v
}

/// The coin's pool: one the brain knows (the address itself, or the deepest
/// pool with the mint as its base), else CoinGecko's (the busiest
/// believable pool on a known DEX with the mint as its base, or the address
/// as a pool); never one with MATRIOSHKA (`own`) on either side. `Err` with
/// plain words when it isn't a coin it can collect. A step already paid for
/// on an earlier pass (`a.steps`) isn't asked again, and no call is made
/// past [`MAX_CREDITS`] in all; what this pass spent is in `spent`.
async fn resolve(
    svc: &Service,
    a: &Acquisition,
    own: &str,
    spent: &mut Spent,
) -> Result<Result<Found, String>, FetchError> {
    let pg = &svc.store.pg;
    let db = |e: anyhow::Error| FetchError::Network(format!("database: {e}"));
    let known = a.pool.clone().unwrap_or_else(|| a.coin.clone());
    if store::is_pool(pg, &known).await.map_err(db)? {
        let base = store::base_mint_of(pg, &known).await.map_err(db)?;
        let quote = store::quote_mint_of(pg, &known).await.map_err(db)?;
        return Ok(Ok(Found {
            pool: known,
            base_mint: base.unwrap_or_default(),
            quote_mint: quote,
            symbol: a.symbol.clone(),
            row: None,
        }));
    }
    for p in store::pools_of_base_mint(pg, &a.coin).await.map_err(db)? {
        let quote = store::quote_mint_of(pg, &p).await.map_err(db)?;
        if quote.as_deref() == Some(own) {
            continue;
        }
        return Ok(Ok(Found {
            pool: p,
            base_mint: a.coin.clone(),
            quote_mint: quote,
            symbol: a.symbol.clone(),
            row: None,
        }));
    }
    let dexes = known_dexes(pg).await;
    let usable = |r: &parse::PoolRow| {
        r.dex.as_deref().is_some_and(|d| dexes.contains(d))
            && r.quote_mint != own
            && r.base_mint != own
            && crate::v1::implausible(r.stats.reserve_usd, r.stats.fdv_usd).is_none()
    };
    let found = |r: parse::PoolRow| Found {
        pool: r.address.clone(),
        base_mint: r.base_mint.clone(),
        quote_mint: Some(r.quote_mint.clone()),
        symbol: r.base.as_ref().and_then(|t| t.symbol.clone()),
        row: Some(r),
    };
    // As a token: its pools, with it as the base (once: an earlier pass that
    // found no usable pool there isn't paid for again).
    if !a.steps.iter().any(|s| s == STEP_TOKEN_POOLS) {
        if !spent.room(a) {
            return Ok(Err(OUT_OF_CREDITS.into()));
        }
        let path = format!("/onchain/networks/{NETWORK}/tokens/{}/pools", a.coin);
        let q = [
            ("include", "base_token,quote_token,dex".to_string()),
            ("sort", "h24_volume_usd_liquidity_desc".to_string()),
        ];
        match svc
            .cg
            .get(
                "/onchain/networks/{n}/tokens/{a}/pools",
                &path,
                &q,
                Priority::Backfill,
            )
            .await
        {
            Ok(f) => {
                spent.done(STEP_TOKEN_POOLS, 1);
                let best = parse::pools(&f.json)
                    .into_iter()
                    .filter(|r| r.base_mint == a.coin && usable(r))
                    .max_by(|x, y| x.stats.h24.volume_usd.total_cmp(&y.stats.h24.volume_usd));
                if let Some(r) = best {
                    return Ok(Ok(found(r)));
                }
            }
            Err(FetchError::Http { status: 404, .. }) => spent.done(STEP_TOKEN_POOLS, 0),
            Err(e) => return Err(e),
        }
    }
    // As a pool.
    if !spent.room(a) {
        return Ok(Err(OUT_OF_CREDITS.into()));
    }
    let path = format!("/onchain/networks/{NETWORK}/pools/multi/{}", a.coin);
    let q = [("include", "base_token,quote_token,dex".to_string())];
    let f = match svc
        .cg
        .get(
            "/onchain/networks/{n}/pools/multi/{a}",
            &path,
            &q,
            Priority::Backfill,
        )
        .await
    {
        Ok(f) => f,
        Err(FetchError::Http { status: 404, .. }) => {
            spent.done(STEP_POOL, 0);
            return Ok(Err("CoinGecko doesn't know it as a coin or a pool.".into()));
        }
        Err(e) => return Err(e),
    };
    spent.done(STEP_POOL, 1);
    match parse::pools(&f.json)
        .into_iter()
        .find(|r| r.address == a.coin)
    {
        Some(r) if r.base_mint == own || r.quote_mint == own => Ok(Err(own_coin())),
        Some(r) if usable(&r) => Ok(Ok(found(r))),
        Some(_) => Ok(Err(
            "it isn't a pool on a DEX the brain knows, or its numbers can't be believed.".into(),
        )),
        None => Ok(Err("CoinGecko doesn't know it as a coin or a pool.".into())),
    }
}

/// Why an acquisition of MATRIOSHKA's own is skipped.
fn own_coin() -> String {
    crate::community::site::tok("the brain leaves MATRIOSHKA, the community's own coin, out.")
}

/// Starts one: resolve, watch, fetch. Whether it changed state.
async fn start_one(
    svc: &Service,
    c: &Community,
    a: &Acquisition,
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let pg = &svc.store.pg;
    let mut spent = Spent::default();
    let end = |state, why, spent| end_with(pg, a.id, state, why, spent, now);
    let found = match resolve(svc, a, &c.cfg.mint, &mut spent).await {
        Ok(Ok(f)) => f,
        Ok(Err(why)) => {
            end("skipped", &why, &spent).await?;
            return Ok(true);
        }
        Err(FetchError::Denied(_)) => {
            return budget_wait(svc, a, now, &spent).await;
        }
        Err(e) => {
            tracing::warn!(error = %e, "ask: resolving a coin to collect failed");
            end("failed", "CoinGecko couldn't be read for it.", &spent).await?;
            return Ok(true);
        }
    };
    // Only an address goes into a path, even one CoinGecko gave.
    if !is_address(&found.pool) {
        end("skipped", "its pool's address couldn't be read.", &spent).await?;
        return Ok(true);
    }
    // MATRIOSHKA's own, on either side of the pool, found only now: never.
    let ours = crate::community::kept_out_pools_for(pg, Some(&c.cfg.mint)).await?;
    if found.base_mint == c.cfg.mint
        || found.quote_mint.as_deref() == Some(c.cfg.mint.as_str())
        || ours.contains(&found.pool)
        || c.own_addresses().contains(&found.pool)
    {
        end("skipped", &own_coin(), &spent).await?;
        return Ok(true);
    }
    let symbol = found.symbol.as_deref().map(|s| super::clean(s, 20));
    store::update_acquisition(
        pg,
        a.id,
        &AcquireUpdate {
            state: "running",
            reason: None,
            pool: Some(&found.pool),
            symbol: symbol.as_deref(),
            credits: spent.credits,
            steps: &spent.steps,
            ..Default::default()
        },
        now,
    )
    .await?;
    let before = a.credits + spent.credits;
    // The pool into the brain's universe (so its card and prices read), and
    // into the coins it watches: the interest route's own code path.
    if let Some(r) = &found.row {
        let tokens: Vec<uni::TokenUpsert> = [&r.base, &r.quote]
            .into_iter()
            .flatten()
            .map(|t| uni::TokenUpsert {
                mint: t.address.clone(),
                symbol: t.symbol.clone(),
                name: t.name.clone(),
                decimals: t.decimals,
                coingecko_id: t.coingecko_id.clone(),
                image_url: t.image_url.clone(),
            })
            .collect();
        uni::upsert_tokens(pg, &tokens).await?;
        uni::upsert_pools(
            pg,
            &[uni::PoolUpsert {
                address: r.address.clone(),
                dex: r.dex.clone(),
                name: r.name.clone(),
                base_mint: r.base_mint.clone(),
                quote_mint: r.quote_mint.clone(),
                created_at: r.created_at,
                reserve_usd: r.stats.reserve_usd,
                volume_h24_usd: Some(r.stats.h24.volume_usd),
                tx_h1: Some((r.stats.h1.buys + r.stats.h1.sells) as i32),
            }],
        )
        .await?;
    }
    // Watched from its first start (a retry after a budget wait already is).
    if a.pool.is_none()
        && let Err(e) = watch(pg, &found.pool, now).await
    {
        tracing::warn!(error = %e, "ask: adding a coin to the watched ones failed");
    }
    // Its recent candles and trades, at backfill priority, within its
    // credits in all; a step an earlier pass did isn't asked again.
    let mut more = Spent::default();
    let room = |more: &Spent| before + more.credits < MAX_CREDITS;
    let done = |step: &str| a.steps.iter().any(|s| s == step);
    let mut denied = false;
    if !done(STEP_BARS) && room(&more) {
        match bars(svc, &found, now).await {
            Ok(()) => more.done(STEP_BARS, 1),
            Err(FetchError::Denied(_)) => denied = true,
            Err(FetchError::Http { status: 404, .. }) => more.done(STEP_BARS, 0),
            Err(e) => tracing::warn!(error = %e, "ask: fetching a coin's candles failed"),
        }
    }
    if !denied && !done(STEP_TRADES) && room(&more) {
        match trades(svc, &found, now).await {
            Ok(()) => more.done(STEP_TRADES, 1),
            Err(FetchError::Denied(_)) => denied = true,
            Err(FetchError::Http { status: 404, .. }) => more.done(STEP_TRADES, 0),
            Err(e) => tracing::warn!(error = %e, "ask: fetching a coin's trades failed"),
        }
    }
    let mut a = a.clone();
    a.pool = Some(found.pool.clone());
    if denied {
        // CoinGecko refused its history for budget: ready if the pool's own
        // readings already give it prices, else back to waiting for the
        // budget (what this pass paid for is kept; the next start fetches
        // only the steps still missing, and its wait for data starts again).
        if has_prices(pg, &found.pool, now).await? {
            store::update_acquisition(
                pg,
                a.id,
                &AcquireUpdate {
                    state: "ready",
                    ready_at: Some(now),
                    credits: more.credits,
                    steps: &more.steps,
                    ..Default::default()
                },
                now,
            )
            .await?;
            return Ok(true);
        }
        return budget_wait(svc, &a, now, &more).await;
    }
    store::update_acquisition(
        pg,
        a.id,
        &AcquireUpdate {
            state: "running",
            reason: None,
            credits: more.credits,
            steps: &more.steps,
            ..Default::default()
        },
        now,
    )
    .await?;
    a.started_at = a.started_at.or(Some(now));
    check_ready(svc, &a, now).await?;
    Ok(true)
}

/// Adds the pool to the coins the brain watches: client interest under the
/// owner's row for a day, through the same store calls as `POST
/// /api/v1/interest` (`Service::interest_add`), but without waking an
/// immediate universe refresh (each costs several CoinGecko discovery
/// credits): the pool joins the tracked ones at the next half-hourly
/// refresh, and its candles were fetched here already.
async fn watch(pg: &sqlx::PgPool, pool: &str, now: DateTime<Utc>) -> anyhow::Result<()> {
    mb_store::clients::create_owner_row(pg).await?;
    let until = now + chrono::Duration::seconds(WATCH_S);
    if let Err(total) =
        mb_store::clients::add_interest(pg, "owner", OWNER_POOLS, &[pool.to_string()], until)
            .await?
    {
        anyhow::bail!("the owner's watched pools are full ({total})");
    }
    Ok(())
}

/// The owner's interest row holds at most this many pools (as the route's).
const OWNER_POOLS: i32 = 1_000;

/// Ends an acquisition (`skipped` or `failed`, with why), recording what
/// the pass spent.
async fn end_with(
    pg: &sqlx::PgPool,
    id: i64,
    state: &str,
    why: &str,
    spent: &Spent,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    let u = AcquireUpdate {
        state,
        reason: Some(why),
        credits: spent.credits,
        steps: &spent.steps,
        ..Default::default()
    };
    store::update_acquisition(pg, id, &u, now).await
}

/// CoinGecko refused for budget: back to waiting (what this pass paid for
/// is kept, so the next try starts after it), failed after [`BUDGET_WAIT`].
async fn budget_wait(
    svc: &Service,
    a: &Acquisition,
    now: DateTime<Utc>,
    spent: &Spent,
) -> anyhow::Result<bool> {
    let (state, why) = if now - a.requested_at > BUDGET_WAIT {
        ("failed", "CoinGecko's daily allowance stayed used up.")
    } else {
        ("pending", "waiting for CoinGecko's daily allowance.")
    };
    store::update_acquisition(
        &svc.store.pg,
        a.id,
        &AcquireUpdate {
            state,
            reason: Some(why),
            credits: spent.credits,
            steps: &spent.steps,
            ..Default::default()
        },
        now,
    )
    .await?;
    Ok(state == "failed")
}

/// The pool's last [`BARS`] minute candles (its base token in USD).
async fn bars(svc: &Service, f: &Found, now: DateTime<Utc>) -> Result<(), FetchError> {
    let path = format!("/onchain/networks/{NETWORK}/pools/{}/ohlcv/minute", f.pool);
    let q = [
        ("aggregate", "1".to_string()),
        ("limit", BARS.to_string()),
        ("before_timestamp", now.timestamp().to_string()),
        ("token", "base".to_string()),
    ];
    let r = svc
        .cg
        .get(
            "/onchain/networks/{n}/pools/{a}/ohlcv/{tf}",
            &path,
            &q,
            Priority::Backfill,
        )
        .await?;
    let rows: Vec<store::MinuteBar> = parse::ohlcv(&r.json)
        .into_iter()
        .filter_map(|(_, t, o, h, l, c, v)| {
            let at = Utc.timestamp_opt(t, 0).single()?;
            (at <= now && [o, h, l, c].iter().all(|x| x.is_finite() && *x > 0.0) && v.is_finite())
                .then_some((at, o, h, l, c, v.max(0.0)))
        })
        .collect();
    store::insert_minute_bars(&svc.store.pg, &f.pool, &rows, now, &r.evidence)
        .await
        .map_err(|e| FetchError::Network(format!("database: {e}")))?;
    Ok(())
}

/// The pool's recent trades (CoinGecko's last day, up to 300).
async fn trades(svc: &Service, f: &Found, now: DateTime<Utc>) -> Result<(), FetchError> {
    let path = format!("/onchain/networks/{NETWORK}/pools/{}/trades", f.pool);
    let r = svc
        .cg
        .get(
            "/onchain/networks/{n}/pools/{a}/trades",
            &path,
            &[],
            Priority::Backfill,
        )
        .await?;
    let rows: Vec<store::NewTrade> = parse::trades(&r.json, &f.base_mint)
        .into_iter()
        .filter_map(|(_, t, tr)| {
            let at = DateTime::<Utc>::from_timestamp_micros(t).filter(|at| *at <= now)?;
            Some(store::NewTrade {
                id: tr.id,
                at,
                side: match tr.side {
                    mb_contracts::Side::Buy => 1,
                    mb_contracts::Side::Sell => -1,
                },
                base_amount: tr.base_amount,
                quote_amount: tr.quote_amount,
                price_usd: tr.price_usd,
                volume_usd: tr.volume_usd,
                trader: tr.trader.map(|p| p.to_string()),
                block: tr.block.map(|b| b as i64),
            })
        })
        .collect();
    store::insert_trades(&svc.store.pg, &f.pool, &rows, now, &r.evidence)
        .await
        .map_err(|e| FetchError::Network(format!("database: {e}")))?;
    Ok(())
}
