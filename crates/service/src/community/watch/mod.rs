//! Watchlists with alerts and what staked holders
//! ask about most today (item 12); migration 9016.
//!
//! - Who: wallets with at least `community.min_hold_to_watch` MATRIOSHKA
//!   staked in the edition's pools (decision B, the check Ask's acquire
//!   uses), read from the stakers' read of the chain (shared, cached two
//!   minutes). The site's own wallets never watch.
//! - What: up to `community.watch.max_coins` coins per wallet, each a coin the
//!   brain follows (a graduate, or a PumpSwap/SOL pool it knows with both
//!   vaults); MATRIOSHKA's own never.
//! - Alerts (`job`): the pool drained (the Brain Cam's own live alerts and
//!   sharp drops, or the watch's own reads of pools the Brain Cam doesn't
//!   read), SOL pulled out of the pool in one go, the creator's wallet or
//!   the 10 largest holders holding fewer tokens, the split-supply copies
//!   moving (sampled within `community.watch.reads_per_day`). Words made in
//!   code from the facts; each with the stored read that showed it.
//! - Delivered to the wallet's inbox on the site (the header's bell, read
//!   while a page is open) and by Telegram DM once the wallet is linked
//!   (`telegram`); at most `community.watch.alerts_per_day` a wallet a UTC
//!   day, the rest counted as left out. Web Push isn't built (it needs keys
//!   of its own).
//! - `popular`: the coins and kinds of question at least five distinct
//!   staked wallets asked about today (none of the wallets or questions).
//! - `http`: the routes.

pub mod http;
pub mod job;
pub mod popular;
pub mod words;

use std::collections::HashMap;
use std::sync::Mutex;

use chrono::{DateTime, Utc};
use mb_store::community_watch::{self as store, Added, Coin, NewWatchAlert, Notified};
use serde_json::{Value, json};

use super::{Community, access, names, stakes};
use crate::Service;
use crate::settings::Settings;

pub const FORMAT: &str = "mb-watch/1";

/// The settings the watch runs under (`community.watch.*`).
#[derive(Clone, Debug, PartialEq)]
pub struct WatchSettings {
    pub max_coins: i64,
    pub alerts_per_day: i64,
    pub every_s: i64,
    pub sample_every_s: i64,
    pub reads_per_day: i64,
    /// `community.min_hold_to_watch`: staked tokens a wallet needs.
    pub min_staked: f64,
}

impl WatchSettings {
    pub fn from_settings(st: &Settings) -> WatchSettings {
        WatchSettings {
            max_coins: st.i64("community.watch.max_coins").max(1),
            alerts_per_day: st.i64("community.watch.alerts_per_day").max(0),
            every_s: st.i64("community.watch.every_s").max(15),
            sample_every_s: st.i64("community.watch.sample_every_s").max(60),
            // Never more than a fifth of the chain watch's daily credits
            // (threat model TM-48).
            reads_per_day: st.i64("community.watch.reads_per_day").clamp(
                0,
                crate::community::live::LiveConfig::from_env().daily_credits / 5,
            ),
            min_staked: {
                let m = st.f64("community.min_hold_to_watch");
                if m.is_finite() { m.max(0.0) } else { 0.0 }
            },
        }
    }

    pub async fn load(svc: &Service) -> anyhow::Result<WatchSettings> {
        Ok(WatchSettings::from_settings(
            &crate::settings::load(&svc.store.pg).await?,
        ))
    }
}

/// What the watch keeps in memory: each read pool's recent SOL (for drains
/// and pulls between its own reads), when it last read the pools, and when
/// its reads are paused (the chain's daily credits spent).
#[derive(Default)]
pub struct State {
    pub(crate) tracks: Mutex<HashMap<String, super::moves::Track>>,
    pub(crate) last_vault_read: Mutex<Option<DateTime<Utc>>>,
    pub(crate) paused_until: Mutex<Option<DateTime<Utc>>>,
    pub(crate) last_prune: Mutex<Option<DateTime<Utc>>>,
    pub(crate) popular: std::sync::Arc<Mutex<crate::community::ask::Cached<Value>>>,
}

impl State {
    /// Tests: forget the reads and the cached counts.
    #[doc(hidden)]
    pub fn forget(&self) {
        let lock = |m: &Mutex<Option<DateTime<Utc>>>| {
            *m.lock().unwrap_or_else(|e| e.into_inner()) = None;
        };
        self.tracks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        lock(&self.last_vault_read);
        lock(&self.paused_until);
        lock(&self.last_prune);
        *self.popular.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
    }
}

/// Whole tokens staked per wallet now, from the stakers' read of the chain
/// (shared and cached; open stakes not asked to unstake, as votes count).
pub async fn staked_map(c: &Community) -> anyhow::Result<HashMap<String, f64>> {
    if !c.has_token() {
        return Ok(HashMap::new());
    }
    let (read, _) = c.stake_read().await?;
    let now = c.now().timestamp();
    let mut m: HashMap<String, f64> = HashMap::new();
    for p in &read.pools {
        for e in p.entries.iter().filter(|e| stakes::counts(e, now)) {
            *m.entry(e.authority.clone()).or_default() += stakes::whole(e.amount, read.decimals);
        }
    }
    Ok(m)
}

/// Where a wallet stands for watchlists.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub eligible: bool,
    /// `None`: the stakes couldn't be read just now.
    pub staked: Option<f64>,
    pub min_staked: f64,
    pub why: Option<String>,
}

impl Standing {
    pub fn json(&self) -> Value {
        json!({"eligible": self.eligible, "staked": self.staked, "min_staked": self.min_staked,
               "why": self.why})
    }
}

/// Whole tokens as pages write them: "100,000".
fn tokens(x: f64) -> String {
    crate::community::mind::thousands(x)
}

/// Whether `wallet` may keep a watchlist: staked enough, and not one of the
/// site's own wallets.
pub async fn standing(c: &Community, st: &WatchSettings, wallet: &str) -> Standing {
    let min = st.min_staked;
    if !c.has_token() {
        return Standing {
            eligible: true,
            staked: None,
            min_staked: 0.0,
            why: None,
        };
    }
    if c.exclusion(wallet).is_some() {
        return Standing {
            eligible: false,
            staked: None,
            min_staked: min,
            why: Some(
                "This is one of the site's own wallets, so it doesn't keep a watchlist.".into(),
            ),
        };
    }
    match staked_map(c).await {
        Ok(m) => {
            let s = m.get(wallet).copied().unwrap_or(0.0);
            let ok = access::weigh(c, wallet, Some(s), min, true).ok();
            Standing {
                eligible: ok,
                staked: Some(s),
                min_staked: min,
                why: (!ok).then(|| {
                    crate::community::site::tformat!(
                        "Watchlists are for wallets with at least {} MATRIOSHKA staked; this wallet has {} staked. A new stake can take a couple of minutes to count.",
                        tokens(min),
                        tokens(s)
                    )
                }),
            }
        }
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "watch: reading the stakes failed");
            Standing {
                eligible: false,
                staked: None,
                min_staked: min,
                why: Some(
                    "The brain can't read the stakes from Solana just now. Try again in a minute."
                        .into(),
                ),
            }
        }
    }
}

/// Why a watchlist change was refused: a code, plain words.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub code: &'static str,
    pub words: String,
}

impl Refusal {
    fn new(code: &'static str, words: impl Into<String>) -> Refusal {
        Refusal {
            code,
            words: words.into(),
        }
    }
}

/// A coin's name as watchlists show it: `$SYMBOL` (through the name filter),
/// else its pool shortened.
pub fn coin_name(symbol: Option<&str>, pool: &str) -> String {
    let s = symbol.filter(|s| names::ticker(s) != names::HIDDEN);
    super::social::alerts::coin_words(s, pool)
}

/// A symbol as public answers carry it: cleaned, through the name filter.
pub fn shown_symbol(symbol: Option<&str>) -> Option<String> {
    symbol
        .and_then(crate::community::ask::plain_symbol)
        .map(|s| names::shown(&s).into_owned())
}

/// Adds the coin `address` names (a mint or a pool) to `wallet`'s
/// watchlist: the coin and whether it was new.
pub async fn add(
    svc: &Service,
    c: &Community,
    wallet: &str,
    address: &str,
) -> Result<(Coin, bool), Refusal> {
    let address = address.trim();
    if !super::is_address(address) {
        return Err(Refusal::new(
            "bad_coin",
            "That doesn't look like a coin's address. Paste its mint (or its PumpSwap pool).",
        ));
    }
    let pg = &svc.store.pg;
    let internal = |e: anyhow::Error| {
        tracing::warn!(error = %format!("{e:#}"), "watch: a change failed");
        Refusal::new("internal", "Something went wrong inside the brain.")
    };
    let st = WatchSettings::load(svc).await.map_err(internal)?;
    let s = standing(c, &st, wallet).await;
    if !s.eligible {
        return Err(Refusal::new(
            "not_eligible",
            s.why
                .unwrap_or_else(|| "This wallet can't keep a watchlist.".into()),
        ));
    }
    let ours = super::kept_out_pools_for(pg, Some(&c.cfg.mint))
        .await
        .map_err(internal)?;
    if c.own_addresses().iter().any(|a| a == address) || ours.contains(address) {
        return Err(Refusal::new(
            "own_coin",
            crate::community::site::tok(
                "MATRIOSHKA is the community's own coin: the brain leaves it out of everything, watchlists too.",
            ),
        ));
    }
    let Some(coin) = store::resolve_coin(pg, address).await.map_err(internal)? else {
        return Err(Refusal::new(
            "unknown_coin",
            "The brain doesn't follow that coin, so it can't watch it. Watchlists take coins that graduated to PumpSwap and PumpSwap pools the brain knows. You can still check any coin at #/check.",
        ));
    };
    if coin.mint == c.cfg.mint || ours.contains(&coin.pool) {
        return Err(Refusal::new(
            "own_coin",
            crate::community::site::tok(
                "MATRIOSHKA is the community's own coin: the brain leaves it out of everything, watchlists too.",
            ),
        ));
    }
    let mut coin = coin;
    coin.symbol = coin
        .symbol
        .as_deref()
        .map(|s| crate::community::ask::clean(s, 24));
    match store::add_watch(pg, wallet, &coin, c.now(), st.max_coins)
        .await
        .map_err(internal)?
    {
        Added::New => Ok((coin, true)),
        Added::Already => Ok((coin, false)),
        Added::Full => Err(Refusal::new(
            "full",
            format!(
                "This watchlist has {} coins, the most it can hold. Take one off first.",
                st.max_coins
            ),
        )),
    }
}

/// A watched coin as the page and the bot show it: its name (filtered), the
/// pool's SOL at graduation and at the brain's latest look.
pub fn coin_json(w: &store::Watched, now: Option<&store::PoolNow>) -> Value {
    let kept = now.and_then(|n| match (n.start_sol, n.look_sol) {
        (Some(s), Some(l)) if s > 0.0 => Some(((l / s) * 1000.0).round() / 10.0),
        _ => None,
    });
    json!({
        "mint": w.mint, "pool": w.pool, "symbol": shown_symbol(w.symbol.as_deref()),
        "name": coin_name(w.symbol.as_deref(), &w.pool),
        "added_at": w.added_at.timestamp_millis(),
        "start_sol": now.and_then(|n| n.start_sol),
        "latest": now.and_then(|n| n.look_at.map(|at| json!({
            "stage": n.look_stage, "at": at.timestamp_millis(), "sol": n.look_sol, "kept_pct": kept,
        }))),
        "links": {"check": format!("#/check/{}", w.mint), "pool": format!("https://solscan.io/account/{}", w.pool)},
    })
}

/// A wallet's watched coins as JSON.
pub async fn list(svc: &Service, wallet: &str) -> anyhow::Result<Vec<Value>> {
    let pg = &svc.store.pg;
    let coins = store::watchlist(pg, wallet).await?;
    let pools: Vec<String> = coins.iter().map(|w| w.pool.clone()).collect();
    let now: HashMap<String, store::PoolNow> = store::pools_now(pg, &pools)
        .await?
        .into_iter()
        .map(|p| (p.pool.clone(), p))
        .collect();
    Ok(coins
        .iter()
        .map(|w| coin_json(w, now.get(&w.pool)))
        .collect())
}

/// An alert in the inbox as the page shows it.
pub fn alert_json(a: &store::WatchAlert) -> Value {
    json!({
        "id": a.id, "mint": a.mint, "pool": a.pool, "symbol": shown_symbol(a.symbol.as_deref()),
        "kind": a.kind, "at": a.at.timestamp_millis(), "words": a.words, "read": a.read_at.is_some(),
        "dm": a.dm,
        "links": {"check": format!("#/check/{}", a.mint), "pool": format!("https://solscan.io/account/{}", a.pool)},
    })
}

/// An alert about one pool, before it goes to that pool's watchers.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub pool: String,
    pub kind: &'static str,
    pub source: String,
    pub at: DateTime<Utc>,
    pub words: String,
    pub facts: Value,
    pub evidence: Option<Vec<u8>>,
}

/// Puts `d` in the inbox of every wallet watching its pool that may (when
/// the stakes can't be read, everyone who added it while staked): how many
/// inboxes it went to.
pub async fn notify(
    svc: &Service,
    c: &Community,
    st: &WatchSettings,
    stakes: Option<&HashMap<String, f64>>,
    d: &Draft,
) -> anyhow::Result<usize> {
    let pg = &svc.store.pg;
    let watching = store::watched_of_pool(pg, &d.pool).await?;
    let mut n = 0;
    for (wallet, mint, symbol) in watching {
        if !may_watch(c, st, stakes, &wallet) {
            continue;
        }
        let a = NewWatchAlert {
            mint,
            pool: d.pool.clone(),
            symbol,
            kind: d.kind.to_string(),
            source: d.source.clone(),
            at: d.at,
            words: d.words.clone(),
            facts: d.facts.clone(),
            evidence: d.evidence.clone(),
        };
        match store::notify(pg, &wallet, &a, d.at.date_naive(), st.alerts_per_day).await? {
            Notified::New(_) => n += 1,
            Notified::Already | Notified::Capped => {}
        }
    }
    Ok(n)
}

/// Whether `wallet`'s watchlist is served now (by the stakes when they were
/// read; the site's own wallets never).
pub fn may_watch(
    c: &Community,
    st: &WatchSettings,
    stakes: Option<&HashMap<String, f64>>,
    wallet: &str,
) -> bool {
    let staked = stakes.map(|m| m.get(wallet).copied().unwrap_or(0.0));
    match access::weigh(c, wallet, staked, st.min_staked, true) {
        // Unread stakes: every watcher is served for now.
        access::Verdict::Unread => true,
        v => v.ok(),
    }
}

/// The brain's hook (`spawn_jobs`): the watch's job.
pub fn start(svc: &Service, c: &std::sync::Arc<Community>) {
    job::start(svc, c);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_hold_to_their_ranges() {
        let st = WatchSettings::from_settings(&Settings::defaults());
        assert_eq!(st.max_coins, 20);
        assert_eq!(st.alerts_per_day, 50);
        assert_eq!(st.every_s, 60);
        assert_eq!(st.sample_every_s, 600);
        assert_eq!(st.reads_per_day, 3000);
        assert_eq!(st.min_staked, 100_000.0);
    }

    #[test]
    fn the_watch_never_takes_more_than_a_fifth_of_the_chain_credits() {
        let most = crate::community::live::LiveConfig::from_env().daily_credits / 5;
        let st = Settings::defaults().with("community.watch.reads_per_day", json!(100_000));
        assert_eq!(WatchSettings::from_settings(&st).reads_per_day, most);
    }

    #[test]
    fn names_go_through_the_filter() {
        let pool = "51BDEhAbcdefghijklmnopqrstuvwxyz12345678";
        assert_eq!(coin_name(Some("USQR"), pool), "$USQR");
        assert_eq!(coin_name(None, pool), "The pool 51BD…78");
        assert_eq!(coin_name(Some("<b>"), pool), "The pool 51BD…78");
        assert_eq!(shown_symbol(Some("USQR")).as_deref(), Some("USQR"));
        assert_eq!(shown_symbol(None), None);
    }

    #[test]
    fn a_watched_coin_shows_what_it_kept() {
        let w = store::Watched {
            mint: "m".into(),
            pool: "p".into(),
            symbol: Some("ABC".into()),
            added_at: DateTime::from_timestamp(1_797_600_000, 0).unwrap(),
        };
        let now = store::PoolNow {
            pool: "p".into(),
            start_sol: Some(85.0),
            look_stage: Some("1h".into()),
            look_at: Some(DateTime::from_timestamp(1_797_603_600, 0).unwrap()),
            look_sol: Some(42.5),
        };
        let v = coin_json(&w, Some(&now));
        assert_eq!(v["latest"]["kept_pct"], 50.0);
        assert_eq!(v["name"], "$ABC");
        assert_eq!(v["links"]["check"], "#/check/m");
        assert!(coin_json(&w, None)["latest"].is_null());
    }
}
