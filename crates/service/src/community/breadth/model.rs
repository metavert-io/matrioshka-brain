//! The narratives' breadth, worked out in code (no reads, no clock): who
//! the entities are across a narrative's coins, and every measure over
//! them. Fed by `world` (the stored facts), read by the views, the gates,
//! the campaign alerts and the research.
//!
//! - **Entities across coins.** A wallet is a node. Wallets the ownership
//!   maps join (an entity of two or more in a coin's map, likely view) are
//!   one entity; so is the coin's creator with the entity the map says it is
//!   in (unless the creator launches for many people). Across coins the same
//!   wallet is the same entity, and wallets whose first SOL came from the
//!   same third wallet within [`FUNDER_WINDOW_S`] (the model's
//!   `common_funder`), or from a wallet that is itself one of these nodes,
//!   join too, unless that funder acts for many people: it first funded
//!   `service_funded` wallets or more of those the brain read, or a map
//!   found it acting for many people, or it is a launch service (a creator
//!   that launches for many people). Wallets that act for many people never
//!   join anyone: not through their own funder, not through a map's entity
//!   (a map's entity holding one, or one a launch service joined through
//!   its creator links, joins only by the links that don't go through it:
//!   `coins` splits it). Such a wallet is a service: counted once, never a
//!   campaign, never a flow.
//! - **Early buying** (items 9 and 10): each coin's first-hour organic buyers
//!   as participation counts them; each coin an entity bought into counts
//!   once (a "buy"). Measures: buys, entities, wallets, the largest
//!   entities' shares, the Nakamoto coefficient (fewest entities making at
//!   least half the buys), the effective number of buyers (1 / Σ share²).
//! - **People as entities** (item 10): distinct creators plus the
//!   first-hour buyers' estimate scaled by the distinct entities per wallet
//!   bought with (the wallet-coin pairs read, before any wallet is joined to
//!   another: ten wallets of one entity in one coin are one person, not ten).
//! - **Early holders and cohorts** (item 12): each coin's early map's
//!   entities, weighted by their share of the supply 15 minutes after
//!   graduating; snipers (bought in the first [`SNIPER_SLOTS`] slots after
//!   graduating), bundlers (a bundle link inside: one transaction or one
//!   slot), flippers (sold or sent elsewhere at least [`SELL_SHARE`] of it
//!   by the 1-hour map), holders (still holding at the 6-hour map), and
//!   creators' own clusters (the creator in it). An entity can be in more
//!   than one. A flag the later maps can't tell yet is unknown, never a no:
//!   each cohort's share is of the holdings whose flag is known, and a move
//!   is said only when at least [`COHORT_MIN_KNOWN_PCT`] of both windows'
//!   holdings are known for it.
//! - **Coordinated buying** (item 11): one entity's observed buys (the
//!   first buys the early maps traced on chain, each at its own time) into
//!   `campaign_min_coins` coins or more of one narrative within
//!   `campaign_window_min` minutes, measured between the buys. A wallet in
//!   an early map without a traced buy (not traced, or it got the coin by
//!   a transfer) never counts, and a first-hour organic buyer only through
//!   its traced buy (participation keeps who bought, not when).
//! - **Rotation** (item 13): entities that bought early (a first-hour
//!   organic buyer, or a traced buy in an early map) in a narrative's coins
//!   one week and in another's the next.
//! - **Self-dealing** (item 14): coins whose largest early entity is linked
//!   to the coin's creator by the map's typed evidence.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use mb_store::community_breadth::{CoinFacts, FunderRow, NarrCoin};
use serde_json::Value;

/// Snipers: a first buy within this many slots of the graduation (as
/// participation counts snipers).
pub const SNIPER_SLOTS: i64 = crate::community::narratives::participation::SNIPER_SLOTS;
/// Sold: at least this share of what it held (the watchlists' rule).
pub const SELL_SHARE: f64 = crate::community::ownership::diff::SELL_SHARE;
/// Same funder: first funded within this many seconds of each other.
pub const FUNDER_WINDOW_S: i64 = crate::community::ownership::model::FUNDER_WINDOW_S;
/// The cohorts, in the order they are said.
pub const COHORTS: [&str; 5] = ["sniper", "bundler", "flipper", "holder", "creator"];
/// Coins with early facts a window needs before its cohorts' change is said.
pub const COHORT_MIN_COINS: usize = 3;
/// The share of a window's early holdings (percent) whose flag must be known
/// before a cohort's change is said (flippers and holders wait for the
/// 1-hour and 6-hour maps).
pub const COHORT_MIN_KNOWN_PCT: f64 = 50.0;
/// Entities listed by their weekly label.
pub const TOP_LISTED: usize = 5;
/// How old a world the gates still read (the job builds one every
/// `community.breadth.every_min` minutes).
pub const LAG_S: i64 = 3600;

// ---- union-find ----

/// Wallets joined into entities: the root of each is its smallest id.
pub struct Groups {
    parent: Vec<u32>,
}

impl Groups {
    pub fn new(n: usize) -> Groups {
        Groups {
            parent: (0..n as u32).collect(),
        }
    }

    pub fn find(&mut self, x: u32) -> u32 {
        let mut x = x;
        while self.parent[x as usize] != x {
            let p = self.parent[x as usize];
            self.parent[x as usize] = self.parent[p as usize];
            x = p;
        }
        x
    }

    pub fn join(&mut self, a: u32, b: u32) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            let (lo, hi) = if ra < rb { (ra, rb) } else { (rb, ra) };
            self.parent[hi as usize] = lo;
        }
    }
}

// ---- the world the measures read ----

/// An early entity of a coin (its early map's, likely view).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Early {
    pub wallets: Vec<u32>,
    /// Its share of the supply in the early map (percent).
    pub pct: f64,
    pub creator: bool,
    /// Its first buy (unix seconds), when the map traced one.
    pub buy_at: Option<i64>,
    /// The buys the map traced: (the wallet that bought, unix seconds), the
    /// first first. Only these count as its buys (a wallet in the map
    /// without one may have got the coin by a transfer).
    pub buys: Vec<(u32, i64)>,
    pub sniper: bool,
    pub bundler: bool,
    pub flipper: Option<bool>,
    pub holder: Option<bool>,
}

/// A coin's largest early entity, as self-dealing reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Largest {
    pub creator_linked: bool,
    /// The typed links that tie it to the creator (`is_creator`, `funded`,
    /// `sent`, `paid`, `same_tx`, `likely`).
    pub how: Vec<String>,
}

/// A narratives' coin with what the measures need.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Coin {
    pub mint: String,
    pub symbol: Option<String>,
    pub started_at: i64,
    /// When it graduated (else when it started trading).
    pub early_at: i64,
    pub slugs: Vec<String>,
    pub creator_key: Option<String>,
    /// Its first-hour buyers were read.
    pub read: bool,
    pub organic_est: i64,
    pub organic: Vec<u32>,
    pub early: Vec<Early>,
    /// It has an ownership map.
    pub mapped: bool,
    pub largest: Option<Largest>,
}

/// The coins of a span of days and the entities across them.
#[derive(Clone, Debug, Default)]
pub struct World {
    pub at: i64,
    pub from: i64,
    /// Wallet id → wallet (sorted, so the smallest id is the smallest wallet).
    pub wallets: Vec<String>,
    /// Wallet id → its entity (the entity's smallest wallet id).
    pub entity: Vec<u32>,
    /// Entities that act for many people.
    pub service: HashSet<u32>,
    pub coins: Vec<Coin>,
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(String::from))
        .collect()
}

/// Every wallet the world interns (and whose first funder it needs): each
/// coin's first-hour organic buyers, its early map's entities' wallets, the
/// wallets its maps join (`groups`), and its creator when the creator is in
/// an early entity (and doesn't launch for many people). `world::load`
/// reads the first funders of exactly these.
pub fn nodes(coins: &[(NarrCoin, Option<CoinFacts>)]) -> BTreeSet<&str> {
    let mut all: BTreeSet<&str> = BTreeSet::new();
    for (n, f) in coins {
        all.extend(n.organic_wallets.iter().map(String::as_str));
        if let Some(f) = f {
            for e in f.early.as_array().into_iter().flatten() {
                for w in e["w"].as_array().into_iter().flatten() {
                    if let Some(w) = w.as_str() {
                        all.insert(w);
                    }
                }
            }
            for g in f.groups.as_array().into_iter().flatten() {
                for w in g.as_array().into_iter().flatten() {
                    if let Some(w) = w.as_str() {
                        all.insert(w);
                    }
                }
            }
            if let Some(c) = &f.creator
                && !f.launch_service
                && f.early
                    .as_array()
                    .is_some_and(|a| a.iter().any(|e| e["creator"] == true))
            {
                all.insert(c.as_str());
            }
        }
    }
    all
}

/// The wallets that act for many people across these coins: those the maps
/// found (relayers, exchanges, bots) and creators that launch for many
/// people (launch services).
pub fn services_of(coins: &[(NarrCoin, Option<CoinFacts>)]) -> HashSet<&str> {
    let mut out: HashSet<&str> = HashSet::new();
    for f in coins.iter().filter_map(|(_, f)| f.as_ref()) {
        out.extend(f.services.iter().map(String::as_str));
        if f.launch_service
            && let Some(c) = &f.creator
        {
            out.insert(c.as_str());
        }
    }
    out
}

/// Whether an early entity of a coin may be joined as one: not when `coins`
/// split it (a service inside, or a launch service's creator links), not
/// when a wallet in it acts for many people, not when the coin's creator is
/// a launch service and the entity is tied to it (facts made before the
/// split was recorded).
fn joins_whole(f: &CoinFacts, e: &Value, services: &HashSet<&str>) -> bool {
    if e["split"] == true {
        return false;
    }
    let ws = e["w"].as_array().into_iter().flatten();
    if ws.filter_map(Value::as_str).any(|w| services.contains(w)) {
        return false;
    }
    let tied = e["creator"] == true
        || e["links"]
            .as_array()
            .is_some_and(|l| l.iter().any(|x| x == "creator"));
    !(f.launch_service && tied)
}

/// The world from stored rows: the narratives' coins with their facts, the
/// known first funders of the wallets in them, how many wallets each funder
/// funded, and the `service_funded` rule.
pub fn build(
    at: DateTime<Utc>,
    from: DateTime<Utc>,
    coins: Vec<(NarrCoin, Option<CoinFacts>)>,
    funders: &[FunderRow],
    funded: &HashMap<String, i64>,
    service_funded: i64,
) -> World {
    // Every wallet a measure reads, interned in sorted order.
    let wallets: Vec<String> = nodes(&coins).into_iter().map(String::from).collect();
    let id: HashMap<&str, u32> = wallets
        .iter()
        .enumerate()
        .map(|(i, w)| (w.as_str(), i as u32))
        .collect();
    let mut g = Groups::new(wallets.len());
    // Wallets acting for many people, from every coin, before any join.
    let services = services_of(&coins);
    let ids = |v: &Value| -> Vec<u32> {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|w| w.as_str().and_then(|w| id.get(w).copied()))
            .collect()
    };
    for (_, f) in &coins {
        let Some(f) = f else { continue };
        let creator = f.creator.as_deref().and_then(|c| id.get(c).copied());
        for e in f.early.as_array().into_iter().flatten() {
            if !joins_whole(f, e, &services) {
                continue;
            }
            let mut ws = ids(&e["w"]);
            if e["creator"] == true
                && !f.launch_service
                && let Some(c) = creator
            {
                ws.push(c);
            }
            for w in ws.windows(2) {
                g.join(w[0], w[1]);
            }
        }
        // The maps' groups (`coins` leaves out links through services).
        for grp in f.groups.as_array().into_iter().flatten() {
            let ws = ids(grp);
            if ws
                .iter()
                .any(|w| services.contains(wallets[*w as usize].as_str()))
            {
                continue;
            }
            for w in ws.windows(2) {
                g.join(w[0], w[1]);
            }
        }
    }
    let service_wallets: Vec<u32> = services.iter().filter_map(|s| id.get(s).copied()).collect();
    // Funders: the same third wallet within the window, or a node itself;
    // never one acting for many people, and a wallet acting for many people
    // joins nobody through its own funder.
    let mut by_funder: BTreeMap<&str, Vec<(i64, u32)>> = BTreeMap::new();
    for (w, f, at) in funders {
        let Some(i) = id.get(w.as_str()) else {
            continue;
        };
        let acts_for_many = services.contains(f.as_str())
            || services.contains(w.as_str())
            || funded.get(f).copied().unwrap_or(0) >= service_funded;
        if acts_for_many || f == w {
            continue;
        }
        by_funder
            .entry(f.as_str())
            .or_default()
            .push((at.map_or(0, |t| t.timestamp()), *i));
    }
    for (f, mut ws) in by_funder {
        if let Some(fi) = id.get(f) {
            // A node funded them: each joins it (no window).
            for (_, w) in &ws {
                g.join(*fi, *w);
            }
            continue;
        }
        ws.sort();
        let mut first: Option<(i64, u32)> = None;
        for (t, w) in ws {
            match first {
                Some((t0, w0)) if t - t0 <= FUNDER_WINDOW_S => g.join(w0, w),
                _ => first = Some((t, w)),
            }
        }
    }
    let entity: Vec<u32> = (0..wallets.len() as u32).map(|i| g.find(i)).collect();
    let service: HashSet<u32> = service_wallets
        .iter()
        .map(|w| entity[*w as usize])
        .collect();
    let coins: Vec<Coin> = coins
        .into_iter()
        .map(|(n, f)| {
            let organic: Vec<u32> = n
                .organic_wallets
                .iter()
                .filter_map(|w| id.get(w.as_str()).copied())
                .collect();
            let early: Vec<Early> = f
                .as_ref()
                .map(|f| {
                    f.early
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|e| {
                            let wallets = ids(&e["w"]);
                            let buy_at = e["buy_at"].as_i64();
                            let mut buys: Vec<(u32, i64)> = e["buys"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|b| Some((*id.get(b[0].as_str()?)?, b[1].as_i64()?)))
                                .collect();
                            // Facts made before each buy was kept: the first
                            // buy, by the entity's first wallet.
                            if e.get("buys").is_none()
                                && let (Some(t), Some(w)) = (buy_at, wallets.first())
                            {
                                buys.push((*w, t));
                            }
                            buys.sort_by_key(|b| (b.1, b.0));
                            Early {
                                wallets,
                                pct: e["pct"].as_f64().unwrap_or(0.0),
                                creator: e["creator"] == true,
                                buy_at,
                                buys,
                                sniper: e["sniper"] == true,
                                bundler: e["bundler"] == true,
                                flipper: e["flipper"].as_bool(),
                                holder: e["holder"].as_bool(),
                            }
                        })
                        .filter(|e| !e.wallets.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let largest = f
                .as_ref()
                .and_then(|f| f.largest.as_ref())
                .map(|l| Largest {
                    creator_linked: l["creator_linked"] == true,
                    how: strings(&l["how"]),
                });
            let started = n.started_at.timestamp();
            Coin {
                mint: n.mint,
                symbol: n.symbol,
                started_at: started,
                early_at: n.graduated_at.map_or(started, |t| t.timestamp()),
                slugs: n.slugs,
                creator_key: n.creator_key,
                read: matches!(n.buyers_state.as_str(), "done" | "partial"),
                organic_est: n.organic_est.unwrap_or(0).max(0) as i64,
                organic,
                early,
                mapped: f.is_some(),
                largest,
            }
        })
        .collect();
    World {
        at: at.timestamp(),
        from: from.timestamp(),
        wallets,
        entity,
        service,
        coins,
    }
}

impl World {
    /// The coins carrying `slug` that started in `[from, to)` (unix seconds).
    pub fn coins_in<'a>(
        &'a self,
        slug: &'a str,
        from: i64,
        to: i64,
    ) -> impl Iterator<Item = &'a Coin> + 'a {
        self.coins.iter().filter(move |c| {
            c.started_at >= from && c.started_at < to && c.slugs.iter().any(|s| s == slug)
        })
    }

    /// Every slug with coins in `[from, to)`.
    pub fn slugs_in(&self, from: i64, to: i64) -> BTreeSet<&str> {
        self.coins
            .iter()
            .filter(|c| c.started_at >= from && c.started_at < to)
            .flat_map(|c| c.slugs.iter().map(String::as_str))
            .collect()
    }

    /// The world covers `[from, to)`: it starts inside the world (a window
    /// reaching past when the world was built has nothing more in it yet,
    /// or coins since then, which the gates read as shares; a world older
    /// than [`LAG_S`] is built again before the gates read it).
    pub fn covers(&self, from: i64, to: i64) -> bool {
        from >= self.from && from <= self.at && to > from
    }

    pub fn ent(&self, w: u32) -> u32 {
        self.entity[w as usize]
    }

    /// An entity's key (its smallest wallet): what its weekly label is made from.
    pub fn key(&self, e: u32) -> &str {
        &self.wallets[e as usize]
    }

    /// An entity's wallets (at most `max`, in wallet order).
    pub fn members(&self, e: u32, max: usize) -> Vec<&str> {
        self.entity
            .iter()
            .enumerate()
            .filter(|(_, r)| **r == e)
            .take(max)
            .map(|(i, _)| self.wallets[i].as_str())
            .collect()
    }
}

// ---- early buying (items 9, 10) ----

/// A narrative's early buying over a window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Concentration {
    pub coins: usize,
    pub coins_read: usize,
    pub coins_mapped: usize,
    pub coins_traced: usize,
    pub buys: usize,
    /// Wallet-coin pairs read (each coin's first-hour organic buyers, before
    /// any wallet is joined to another): what people are scaled by.
    pub wallet_buys: usize,
    pub entities: usize,
    pub wallets: usize,
    /// Entities by buys, most first (ties by entity), with their coins.
    pub top: Vec<(u32, usize)>,
    pub top1_pct: Option<f64>,
    pub top5_pct: Option<f64>,
    pub top10_pct: Option<f64>,
    pub nakamoto: Option<usize>,
    pub effective: Option<f64>,
    pub creators: usize,
    pub buyers_est: i64,
    /// Distinct creators plus the buyers' estimate (participation).
    pub people: i64,
    /// Distinct creators plus the estimate scaled by distinct entities per
    /// wallet-coin pair read.
    pub people_entities: i64,
}

pub fn round2(x: f64) -> f64 {
    if x.is_finite() {
        (x * 100.0).round() / 100.0
    } else {
        0.0
    }
}

fn share(part: usize, of: usize) -> Option<f64> {
    (of > 0).then(|| round2(part as f64 / of as f64 * 100.0))
}

/// The Nakamoto coefficient of `counts` (largest first): the fewest whose
/// sum is at least half the total.
pub fn nakamoto(counts: &[usize]) -> Option<usize> {
    let total: usize = counts.iter().sum();
    if total == 0 {
        return None;
    }
    let mut sum = 0;
    for (i, c) in counts.iter().enumerate() {
        sum += c;
        if 2 * sum >= total {
            return Some(i + 1);
        }
    }
    Some(counts.len())
}

/// The effective number: 1 / Σ share² (one decimal).
pub fn effective(counts: &[usize]) -> Option<f64> {
    let total: usize = counts.iter().sum();
    if total == 0 {
        return None;
    }
    let h: f64 = counts
        .iter()
        .map(|c| {
            let s = *c as f64 / total as f64;
            s * s
        })
        .sum();
    (h > 0.0).then(|| (10.0 / h).round() / 10.0)
}

/// Early buying of `slug`'s coins that started in `[from, to)`.
pub fn concentration(w: &World, slug: &str, from: i64, to: i64) -> Concentration {
    let mut c = Concentration::default();
    let mut by: HashMap<u32, usize> = HashMap::new();
    let mut wallets: HashSet<u32> = HashSet::new();
    let mut creators: HashSet<&str> = HashSet::new();
    for coin in w.coins_in(slug, from, to) {
        c.coins += 1;
        c.coins_mapped += coin.mapped as usize;
        c.coins_traced += (!coin.early.is_empty()) as usize;
        if let Some(k) = &coin.creator_key {
            creators.insert(k);
        }
        if !coin.read {
            continue;
        }
        c.coins_read += 1;
        c.buyers_est += coin.organic_est;
        c.wallet_buys += coin.organic.len();
        let here: HashSet<u32> = coin.organic.iter().map(|x| w.ent(*x)).collect();
        wallets.extend(coin.organic.iter().copied());
        for e in here {
            *by.entry(e).or_default() += 1;
        }
    }
    let mut top: Vec<(u32, usize)> = by.into_iter().collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let counts: Vec<usize> = top.iter().map(|t| t.1).collect();
    c.buys = counts.iter().sum();
    c.entities = counts.len();
    c.wallets = wallets.len();
    let sum_top = |k: usize| counts.iter().take(k).sum::<usize>();
    c.top1_pct = share(sum_top(1), c.buys);
    c.top5_pct = share(sum_top(5), c.buys);
    c.top10_pct = share(sum_top(10), c.buys);
    c.nakamoto = nakamoto(&counts);
    c.effective = effective(&counts);
    c.creators = creators.len();
    c.people = c.creators as i64 + c.buyers_est;
    c.people_entities = c.creators as i64 + scaled(c.buyers_est, c.entities, c.wallet_buys);
    c.top = top;
    c
}

/// `n` people counted by wallet as entities: scaled by the distinct
/// entities among the wallet-coin pairs read (`n` when none were read).
pub fn scaled(n: i64, entities: usize, wallet_buys: usize) -> i64 {
    if wallet_buys > 0 {
        (n.max(0) as f64 * entities as f64 / wallet_buys as f64).round() as i64
    } else {
        n
    }
}

/// Whether a window's breadth is known: some of its coins have ownership
/// maps and its buyers were read.
pub fn known(c: &Concentration) -> bool {
    c.coins_mapped > 0 && c.buys > 0
}

/// A window's breadth in one word: `not_read` (no buyers read), `too_few`
/// (under `min_buys` early buys), `few` (one or two entities made half of
/// it), `some` (3 to 9), `broad` (10 or more).
pub fn class(c: &Concentration, min_buys: usize) -> &'static str {
    if c.coins_read == 0 || c.buys == 0 {
        return "not_read";
    }
    if c.buys < min_buys.max(1) {
        return "too_few";
    }
    match c.nakamoto.unwrap_or(0) {
        0..=2 => "few",
        3..=9 => "some",
        _ => "broad",
    }
}

// ---- cohorts (item 12) ----

/// One cohort's share of a window's early holdings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cohort {
    /// Its entities' share of the supply, summed over coins (percent points).
    pub pct: f64,
    pub entities: usize,
    /// How much of the early holdings' behaviour is known (flippers,
    /// holders: the later maps exist and could tell).
    pub known_pct: f64,
}

/// A window's early holders by cohort.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cohorts {
    pub coins: usize,
    pub entities: usize,
    /// Every early entity's share of the supply, summed over coins.
    pub total_pct: f64,
    pub by: BTreeMap<&'static str, Cohort>,
}

impl Cohorts {
    /// A cohort's share (percent) of the early holdings whose flag for it is
    /// known: `None` when none is (an unknown flag is never a no).
    pub fn share(&self, k: &str) -> Option<f64> {
        let c = self.by.get(k)?;
        (c.known_pct > 0.0).then(|| round2(c.pct / c.known_pct * 100.0))
    }

    /// How much of the early holdings (percent) a cohort's flag is known for.
    pub fn known_share(&self, k: &str) -> Option<f64> {
        (self.total_pct > 0.0)
            .then(|| round2(self.by.get(k).map_or(0.0, |c| c.known_pct) / self.total_pct * 100.0))
    }

    /// Whether this window can be compared for a cohort: enough coins with
    /// early facts, and its flag known for at least
    /// [`COHORT_MIN_KNOWN_PCT`] of the early holdings.
    pub fn comparable(&self, k: &str) -> bool {
        self.coins >= COHORT_MIN_COINS
            && self
                .known_share(k)
                .is_some_and(|p| p >= COHORT_MIN_KNOWN_PCT)
    }
}

/// Early holders of `slug`'s coins that started in `[from, to)`, by cohort.
pub fn cohorts(w: &World, slug: &str, from: i64, to: i64) -> Cohorts {
    let mut out = Cohorts::default();
    for k in COHORTS {
        out.by.insert(k, Cohort::default());
    }
    for coin in w.coins_in(slug, from, to) {
        if coin.early.is_empty() {
            continue;
        }
        out.coins += 1;
        for e in &coin.early {
            if e.wallets.iter().any(|x| w.service.contains(&w.ent(*x))) {
                continue;
            }
            out.entities += 1;
            out.total_pct += e.pct;
            let flags = [
                ("sniper", Some(e.sniper)),
                ("bundler", Some(e.bundler)),
                ("flipper", e.flipper),
                ("holder", e.holder),
                ("creator", Some(e.creator)),
            ];
            for (k, f) in flags {
                let c = out.by.entry(k).or_default();
                if f.is_some() {
                    c.known_pct += e.pct;
                }
                if f == Some(true) {
                    c.pct += e.pct;
                    c.entities += 1;
                }
            }
        }
    }
    out
}

/// How far a cohort's share moved (points), when both windows can be
/// compared for it ([`Cohorts::comparable`]).
pub fn change(now: &Cohorts, prev: &Cohorts, k: &str) -> Option<f64> {
    if !now.comparable(k) || !prev.comparable(k) {
        return None;
    }
    Some(round2(now.share(k)? - prev.share(k)?))
}

/// How a cohort's share moved: `arriving`, `leaving`, `steady`, or `None`
/// when either window has too few coins with early facts, or too little of
/// its holdings with the flag known, to say.
pub fn moving(now: &Cohorts, prev: &Cohorts, k: &str, move_pts: f64) -> Option<&'static str> {
    let d = change(now, prev, k)?;
    Some(if d >= move_pts {
        "arriving"
    } else if -d >= move_pts {
        "leaving"
    } else {
        "steady"
    })
}

/// A cohort's name in words (plural).
pub fn cohort_words(k: &str) -> &'static str {
    match k {
        "sniper" => "snipers",
        "bundler" => "bundlers",
        "flipper" => "flippers",
        "holder" => "holders",
        "creator" => "creators' own clusters",
        _ => "others",
    }
}

/// "Flippers are leaving Hat Cat; holders are arriving." from the cohorts
/// that moved (`None` when none did or it can't be said).
pub fn cohort_sentence(label: &str, moves: &[(&str, &str)]) -> Option<String> {
    let parts: Vec<String> = moves
        .iter()
        .filter(|(_, m)| *m == "arriving" || *m == "leaving")
        .enumerate()
        .map(|(i, (k, m))| {
            let who = cohort_words(k);
            if i == 0 {
                format!("{} are {m} {label}", capital(who))
            } else {
                format!("{who} are {m}")
            }
        })
        .collect();
    (!parts.is_empty()).then(|| format!("{}.", parts.join("; ")))
}

pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

// ---- coordinated buying (item 11) ----

/// One entity's early buys into many of a narrative's coins in a short
/// window.
#[derive(Clone, Debug, PartialEq)]
pub struct Campaign {
    pub entity: u32,
    /// The coins (indexes into the world's coins), in buy order.
    pub coins: Vec<usize>,
    /// Its first and last buy in the run (unix seconds, as the chain timed
    /// them).
    pub first: i64,
    pub last: i64,
}

/// Each entity's earliest observed buy per coin of `slug` in `[from, to)`:
/// the buys the coin's early map traced, each for the entity of the wallet
/// that bought, at its own time. A wallet without a traced buy (an
/// untraced holder, one that got the coin by a transfer) and a first-hour
/// organic buyer without one (participation keeps who bought, not when)
/// never count. Services left out.
fn early_buys(w: &World, slug: &str, from: i64, to: i64) -> HashMap<u32, BTreeMap<usize, i64>> {
    let mut by: HashMap<u32, BTreeMap<usize, i64>> = HashMap::new();
    for (i, coin) in w.coins.iter().enumerate() {
        if coin.started_at < from || coin.started_at >= to || !coin.slugs.iter().any(|s| s == slug)
        {
            continue;
        }
        let mut put = |e: u32, t: i64| {
            if w.service.contains(&e) {
                return;
            }
            let m = by.entry(e).or_default();
            let x = m.entry(i).or_insert(t);
            *x = (*x).min(t);
        };
        for e in &coin.early {
            for (x, t) in &e.buys {
                put(w.ent(*x), *t);
            }
        }
    }
    by
}

/// Coordinated buying in `slug`'s coins that started in `[from, to)`: each
/// entity's largest set of coins with an observed buy within `window_s` of
/// each other (between its buys), when it is `min_coins` or more; the most
/// coins first.
pub fn campaigns(
    w: &World,
    slug: &str,
    from: i64,
    to: i64,
    min_coins: usize,
    window_s: i64,
) -> Vec<Campaign> {
    let mut out = vec![];
    for (e, coins) in early_buys(w, slug, from, to) {
        let mut v: Vec<(i64, usize)> = coins.into_iter().map(|(c, t)| (t, c)).collect();
        if v.len() < min_coins.max(2) {
            continue;
        }
        v.sort();
        let mut best: (usize, usize) = (0, 0);
        let mut j = 0;
        for i in 0..v.len() {
            while v[i].0 - v[j].0 > window_s {
                j += 1;
            }
            if i + 1 - j > best.1 - best.0 {
                best = (j, i + 1);
            }
        }
        if best.1 - best.0 >= min_coins.max(2) {
            let run = &v[best.0..best.1];
            out.push(Campaign {
                entity: e,
                coins: run.iter().map(|x| x.1).collect(),
                first: run[0].0,
                last: run[run.len() - 1].0,
            });
        }
    }
    out.sort_by(|a, b| {
        b.coins
            .len()
            .cmp(&a.coins.len())
            .then(a.first.cmp(&b.first))
            .then(a.entity.cmp(&b.entity))
    });
    out
}

/// A span in words: "20 minutes", "1 hour 5 minutes", "under a minute".
pub fn span_words(s: i64) -> String {
    let m = (s.max(0) + 30) / 60;
    match m {
        0 => "under a minute".into(),
        1 => "1 minute".into(),
        m if m < 60 => format!("{m} minutes"),
        m => {
            let (h, r) = (m / 60, m % 60);
            let hs = if h == 1 {
                "1 hour".to_string()
            } else {
                format!("{h} hours")
            };
            match r {
                0 => hs,
                1 => format!("{hs} 1 minute"),
                r => format!("{hs} {r} minutes"),
            }
        }
    }
}

/// "One entity bought early into 9 AI & agents coins within 20 minutes."
/// (the span between its first and last buy).
pub fn campaign_words(label: &str, coins: usize, span_s: i64) -> String {
    format!(
        "One entity bought early into {coins} {label} coins within {}.",
        span_words(span_s)
    )
}

// ---- self-dealing (item 14) ----

/// How often a window's coins' largest early buyer was linked to the coin's
/// creator.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelfDealing {
    /// Coins whose early map has a largest entity.
    pub mapped: usize,
    pub linked: usize,
    /// The typed links behind the linked ones, by kind.
    pub how: BTreeMap<String, usize>,
}

pub fn self_dealing(w: &World, slug: &str, from: i64, to: i64) -> SelfDealing {
    let mut s = SelfDealing::default();
    for coin in w.coins_in(slug, from, to) {
        let Some(l) = &coin.largest else { continue };
        s.mapped += 1;
        if l.creator_linked {
            s.linked += 1;
            for h in &l.how {
                *s.how.entry(h.clone()).or_default() += 1;
            }
        }
    }
    s
}

/// "In 3 of 12 Hat Cat coins, the largest early buyer was linked to the
/// coin's creator."
pub fn self_words(label: &str, s: &SelfDealing) -> Option<String> {
    (s.mapped > 0).then(|| {
        format!(
            "In {} of {} {label} coins, the largest early buyer was linked to the coin's creator.",
            s.linked, s.mapped
        )
    })
}

// ---- rotation (item 13) ----

/// The entities early in each narrative's coins (of tags in `level`) that
/// started in `[from, to)`: first-hour organic buyers and the wallets whose
/// buy an early map traced (only observed buys); services left out.
pub fn early_sets(
    w: &World,
    in_level: &dyn Fn(&str) -> bool,
    from: i64,
    to: i64,
) -> BTreeMap<String, HashSet<u32>> {
    let mut out: BTreeMap<String, HashSet<u32>> = BTreeMap::new();
    for coin in &w.coins {
        if coin.started_at < from || coin.started_at >= to {
            continue;
        }
        let mut here: HashSet<u32> = coin.organic.iter().map(|x| w.ent(*x)).collect();
        here.extend(
            coin.early
                .iter()
                .flat_map(|e| e.buys.iter().map(|(x, _)| w.ent(*x))),
        );
        here.retain(|e| !w.service.contains(e));
        for s in coin.slugs.iter().filter(|s| in_level(s)) {
            out.entry(s.clone()).or_default().extend(&here);
        }
    }
    out
}

/// Flows between narratives from one week to the next.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rotation {
    /// (from, to, entities) for flows of at least `min`, largest first.
    pub flows: Vec<(String, String, usize)>,
    /// Flows under `min` left out, and the entities in them.
    pub small_flows: usize,
    pub small_entities: usize,
    /// Per narrative: entities early in it last week, and of them those
    /// early in it again, in another narrative, or in none this week.
    pub from: BTreeMap<String, RotationFrom>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RotationFrom {
    pub last_week: usize,
    pub stayed: usize,
    pub elsewhere: usize,
    pub not_seen: usize,
}

/// The flows from `last` (each narrative's early entities last week) to
/// `this` (this week's), each flow counted when it has `min` entities or
/// more.
pub fn rotation(
    last: &BTreeMap<String, HashSet<u32>>,
    this: &BTreeMap<String, HashSet<u32>>,
    min: usize,
) -> Rotation {
    let mut r = Rotation::default();
    let anywhere: HashSet<u32> = this.values().flatten().copied().collect();
    for (a, sa) in last {
        let mut f = RotationFrom {
            last_week: sa.len(),
            ..Default::default()
        };
        let mut elsewhere: HashSet<u32> = HashSet::new();
        for (b, sb) in this {
            let n = sa.intersection(sb).count();
            if a == b {
                f.stayed = n;
                continue;
            }
            if n == 0 {
                continue;
            }
            elsewhere.extend(sa.intersection(sb).copied());
            if n >= min.max(1) {
                r.flows.push((a.clone(), b.clone(), n));
            } else {
                r.small_flows += 1;
                r.small_entities += n;
            }
        }
        f.elsewhere = elsewhere.len();
        f.not_seen = sa.iter().filter(|e| !anywhere.contains(e)).count();
        r.from.insert(a.clone(), f);
    }
    r.flows
        .sort_by(|x, y| y.2.cmp(&x.2).then(x.0.cmp(&y.0)).then(x.1.cmp(&y.1)));
    r
}

// ---- weekly labels ----

const ADJ: [&str; 32] = [
    "Amber", "Azure", "Brisk", "Calm", "Cedar", "Coral", "Dusky", "Ember", "Fable", "Frost",
    "Gilded", "Hazel", "Indigo", "Jade", "Keen", "Lunar", "Maple", "Misty", "Noble", "Ochre",
    "Pale", "Quiet", "Russet", "Sable", "Silver", "Swift", "Tawny", "Umber", "Velvet", "Willow",
    "Woven", "Zesty",
];
const NOUN: [&str; 32] = [
    "Badger", "Bison", "Crane", "Dingo", "Eagle", "Egret", "Ferret", "Finch", "Gecko", "Heron",
    "Ibis", "Jackal", "Koala", "Lemur", "Lynx", "Marten", "Newt", "Ocelot", "Otter", "Panda",
    "Puffin", "Quail", "Raven", "Seal", "Shrike", "Stoat", "Tapir", "Tern", "Vole", "Walrus",
    "Wren", "Yak",
];

/// An entity's label this week: its key (smallest wallet) under the week's
/// secret salt (HMAC-SHA-256) as a hex hash and a pseudonym ("Amber Heron
/// 41"). Another week's salt gives an unrelated label.
pub fn label(salt: &[u8; 32], key: &str) -> (String, String) {
    use hmac::{Hmac, Mac};
    let mut m = <Hmac<sha2::Sha256> as Mac>::new_from_slice(salt).expect("any key length");
    m.update(b"breadth/1 entity ");
    m.update(key.as_bytes());
    let d = m.finalize().into_bytes();
    let hex: String = d.iter().map(|b| format!("{b:02x}")).collect();
    let n = 10 + (u16::from_le_bytes([d[2], d[3]]) % 90);
    (
        hex,
        format!(
            "{} {} {n}",
            ADJ[(d[0] % 32) as usize],
            NOUN[(d[1] % 32) as usize]
        ),
    )
}

/// A wallet under the week's secret salt (HMAC-SHA-256, hex): what a
/// coordinated-buying alert keeps of an entity's wallets, so a later run of
/// the same entity that week is known again even when new maps joined more
/// wallets to it (its key, and so its label, may change); unrelated to any
/// other week's.
pub fn member_hash(salt: &[u8; 32], wallet: &str) -> String {
    use hmac::{Hmac, Mac};
    let mut m = <Hmac<sha2::Sha256> as Mac>::new_from_slice(salt).expect("any key length");
    m.update(b"breadth/1 member ");
    m.update(wallet.as_bytes());
    m.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The Monday that starts `t`'s ISO week (UTC).
pub fn week_of(t: DateTime<Utc>) -> chrono::NaiveDate {
    use chrono::Datelike;
    let d = t.date_naive();
    d - chrono::Duration::days(d.weekday().num_days_from_monday() as i64)
}

// ---- words ----

/// "Hat Cat's", "AI & agents'".
pub fn possessive(label: &str) -> String {
    if label.ends_with('s') {
        format!("{label}'")
    } else {
        format!("{label}'s")
    }
}

/// "4 entities made half of Hat Cat's early buying (52 first-hour buys in 9
/// coins)."
pub fn concentration_words(label: &str, c: &Concentration, min_buys: usize) -> String {
    let of = possessive(label);
    match class(c, min_buys) {
        "not_read" => format!("No first-hour buys in {of} coins were read in this window."),
        "too_few" => format!(
            "Too few early buys in {of} coins to say how broad it is ({} first-hour {} read).",
            c.buys,
            if c.buys == 1 { "buy" } else { "buys" }
        ),
        _ => {
            let n = c.nakamoto.unwrap_or(0);
            let who = if n == 1 {
                "One entity".to_string()
            } else {
                format!("{n} entities")
            };
            format!(
                "{who} made half of {of} early buying ({} first-hour buys in {} {}).",
                c.buys,
                c.coins_read,
                if c.coins_read == 1 { "coin" } else { "coins" }
            )
        }
    }
}

/// What every number here means, said with them.
pub const ABOUT: &str = "Early buying: each coin's first-hour organic buyers after graduating, as the people count reads them (snipers, same-funder groups and split-supply wallets left out); each coin an entity bought into counts once. An entity: wallets the ownership maps join (shared funders, transfers, fee payers, one transaction or slot, supply splits, the creator), the same wallet across coins, and wallets first funded by the same wallet within 72 hours; wallets that act for many people (exchanges, relayers, launch services) never join others. The Nakamoto coefficient: the fewest entities making at least half the early buying. Effective buyers: 1 ÷ the sum of each entity's share squared. Facts from Solana, never who anyone is, and not advice.";

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;

    fn t(min: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 20, 0, 0, 0).unwrap() + chrono::Duration::minutes(min)
    }

    fn coin(mint: &str, slug: &str, min: i64, organic: &[&str]) -> NarrCoin {
        NarrCoin {
            mint: mint.into(),
            pool: Some(format!("{mint}-pool")),
            started_at: t(min),
            graduated: true,
            creator_key: Some(format!("{mint}-creator")),
            buyers_state: "done".into(),
            organic_est: Some(organic.len() as i32),
            organic_wallets: organic.iter().map(|s| s.to_string()).collect(),
            slugs: vec![slug.into(), "ai".into()],
            graduated_at: Some(t(min)),
            grad_slot: Some(1000),
            symbol: Some(mint.to_uppercase()),
        }
    }

    fn facts(mint: &str, early: Value, groups: Value) -> CoinFacts {
        CoinFacts {
            mint: mint.into(),
            early,
            groups,
            doc_latest: 1,
            ..Default::default()
        }
    }

    #[test]
    fn nakamoto_and_effective_buyers() {
        assert_eq!(nakamoto(&[]), None);
        assert_eq!(nakamoto(&[5, 3, 1, 1]), Some(1));
        assert_eq!(nakamoto(&[1; 10]), Some(5));
        assert_eq!(nakamoto(&[4, 4, 1, 1]), Some(2));
        assert_eq!(effective(&[1; 10]), Some(10.0));
        assert_eq!(effective(&[1]), Some(1.0));
        // Two equal and two small: 1 / (0.4² + 0.4² + 0.1² + 0.1²) = 2.9.
        assert_eq!(effective(&[4, 4, 1, 1]), Some(2.9));
    }

    /// Wallets joined in one coin's map count once in another; a shared
    /// funder within 72 hours joins; one that funded many never does.
    #[test]
    fn entities_join_across_coins_by_maps_wallets_and_funders() {
        let coins = vec![
            (
                coin("m1", "hat-cat", 0, &["a", "b", "x"]),
                Some(facts("m1", json!([]), json!([["a", "c"]]))),
            ),
            (coin("m2", "hat-cat", 10, &["c", "d", "y"]), None),
            (coin("m3", "hat-cat", 20, &["e", "f", "z"]), None),
        ];
        let funders = vec![
            ("d".to_string(), "F".to_string(), Some(t(0))),
            ("e".to_string(), "F".to_string(), Some(t(60))),
            // Too late for F's window.
            ("f".to_string(), "F".to_string(), Some(t(60 * 80))),
            // An exchange: funded many.
            ("x".to_string(), "EX".to_string(), Some(t(0))),
            ("y".to_string(), "EX".to_string(), Some(t(1))),
        ];
        let funded: HashMap<String, i64> = [("EX".to_string(), 500), ("F".to_string(), 3)]
            .into_iter()
            .collect();
        let w = build(t(30), t(-60), coins, &funders, &funded, 20);
        let e = |s: &str| w.ent(w.wallets.iter().position(|x| x == s).unwrap() as u32);
        assert_eq!(e("a"), e("c"), "the map joins a and c");
        assert_eq!(e("d"), e("e"), "the same funder within 72 hours");
        assert_ne!(e("d"), e("f"), "past the window");
        assert_ne!(e("x"), e("y"), "an exchange joins nobody");
        let c = concentration(&w, "hat-cat", t(-60).timestamp(), t(60).timestamp());
        assert_eq!((c.coins, c.coins_read, c.coins_mapped), (3, 3, 1));
        // Buys: m1 {a,b,x}, m2 {c→a, d, y}, m3 {e→d, f, z} = 9; entities 7.
        assert_eq!((c.buys, c.entities, c.wallets), (9, 7, 9));
        assert_eq!(c.top[0].1, 2);
        assert_eq!(c.nakamoto, Some(3));
        assert_eq!(c.people, 3 + 9);
        // 9 estimated buyers × 7/9 entities, plus 3 creators.
        assert_eq!(c.people_entities, 3 + 7);
        assert!(known(&c));
        assert_eq!(class(&c, 10), "too_few");
        assert_eq!(class(&c, 5), "some");
        assert_eq!(
            concentration_words("Hat Cat", &c, 5),
            "3 entities made half of Hat Cat's early buying (9 first-hour buys in 3 coins)."
        );
    }

    /// People as entities scale by wallet-coin pairs read (F10): ten
    /// wallets one map joins, buying one coin, are one person, not ten.
    #[test]
    fn people_scale_by_the_wallets_read_before_joining() {
        let ten: Vec<String> = (0..10).map(|i| format!("w{i}")).collect();
        let refs: Vec<&str> = ten.iter().map(String::as_str).collect();
        let coins = vec![(
            coin("m1", "hat-cat", 0, &refs),
            Some(facts("m1", json!([]), json!([ten]))),
        )];
        let w = build(t(30), t(-60), coins, &[], &HashMap::new(), 20);
        let c = concentration(&w, "hat-cat", t(-60).timestamp(), t(60).timestamp());
        assert_eq!((c.buys, c.entities, c.wallet_buys), (1, 1, 10));
        assert_eq!(c.people, 1 + 10);
        assert_eq!(c.people_entities, 1 + 1, "one creator and one entity");
        // An estimate from a sample scales the same way: 30 estimated from
        // the 10 read, 1 entity in 10 wallets.
        assert_eq!(scaled(30, 1, 10), 3);
        assert_eq!(scaled(30, 0, 0), 30, "nothing read: as counted");
    }

    /// Wallets acting for many people join nobody (F13): a launch service
    /// as a funder (however few it funded), a service through its own
    /// funder, a map's entity tied to a launch service's creator, and one
    /// holding a service, so none of them make coordinated buying.
    #[test]
    fn launch_services_and_map_services_join_nobody() {
        let at = |m: i64| t(m).timestamp();
        let buy =
            |w: &str, m: i64| json!({"w": [w], "pct": 2.0, "buy_at": at(m), "buys": [[w, at(m)]]});
        let mut coins = vec![];
        // A launch service's coin: its likely entity {A, B} is tied only
        // through the creator; R is a relayer the map found.
        let mut f = facts(
            "ls",
            json!([{"w": ["A", "B"], "pct": 8.0, "creator": true, "links": ["creator"]},
                   {"w": ["R", "C"], "pct": 3.0, "creator": false, "links": ["fee_payer"]}]),
            json!([]),
        );
        f.creator = Some("LS".into());
        f.launch_service = true;
        f.services = vec!["R".into()];
        coins.push((coin("ls", "x", 0, &["A", "B", "C", "R"]), Some(f)));
        // Five coins where D..H each bought once, a minute apart; the
        // launch service funded D and E, U funded R and F.
        for (i, wl) in ["D", "E", "F", "G", "H"].iter().enumerate() {
            let i = i as i64;
            coins.push((
                coin(&format!("m{i}"), "x", 1 + i, &[]),
                Some(facts(&format!("m{i}"), json!([buy(wl, 1 + i)]), json!([]))),
            ));
        }
        let funders = vec![
            ("D".to_string(), "LS".to_string(), Some(t(-600))),
            ("E".to_string(), "LS".to_string(), Some(t(-590))),
            ("R".to_string(), "U".to_string(), Some(t(-600))),
            ("F".to_string(), "U".to_string(), Some(t(-590))),
        ];
        // The launch service funded only two wallets the brain read.
        let funded: HashMap<String, i64> = [("LS".to_string(), 2), ("U".to_string(), 2)]
            .into_iter()
            .collect();
        let w = build(t(30), t(-60), coins, &funders, &funded, 20);
        let e = |s: &str| w.ent(w.wallets.iter().position(|x| x == s).unwrap() as u32);
        assert_ne!(
            e("A"),
            e("B"),
            "tied only through a launch service's creator"
        );
        assert_ne!(e("R"), e("C"), "a relayer joins nobody in a map");
        assert_ne!(e("D"), e("E"), "a launch service funds many people");
        assert_ne!(e("R"), e("F"), "nor does a relayer through its own funder");
        assert!(w.service.contains(&e("R")));
        assert!(!w.service.contains(&e("F")), "F isn't tainted as a service");
        // No entity bought into two coins (D and E joined would have).
        let span = (t(-60).timestamp(), t(60).timestamp());
        assert!(campaigns(&w, "x", span.0, span.1, 2, 30 * 60).is_empty());
        // The nodes a world reads funders for: groups and creators too (F7).
        let pairs = vec![(
            coin("g", "x", 0, &["O"]),
            Some(CoinFacts {
                creator: Some("CR".into()),
                ..facts(
                    "g",
                    json!([{"w": ["E1"], "pct": 1.0, "creator": true}]),
                    json!([["G1", "G2"]]),
                )
            }),
        )];
        let n = nodes(&pairs);
        for x in ["O", "E1", "G1", "G2", "CR"] {
            assert!(n.contains(x), "{x}");
        }
    }

    #[test]
    fn a_few_entities_buying_every_coin_read_as_few() {
        let coins: Vec<(NarrCoin, Option<CoinFacts>)> = (0..6)
            .map(|i| {
                (
                    coin(&format!("m{i}"), "ai-agents", i * 3, &["whale", "w2"]),
                    None,
                )
            })
            .collect();
        let w = build(t(30), t(-60), coins, &[], &HashMap::new(), 20);
        let c = concentration(&w, "ai-agents", t(-60).timestamp(), t(60).timestamp());
        assert_eq!((c.buys, c.entities), (12, 2));
        assert_eq!(c.nakamoto, Some(1));
        assert_eq!(class(&c, 10), "few");
        assert_eq!(c.top1_pct, Some(50.0));
        assert_eq!(
            concentration_words("AI agents", &c, 10),
            "One entity made half of AI agents' early buying (12 first-hour buys in 6 coins)."
        );
        // Not mapped: breadth isn't known for the gates.
        assert!(!known(&c));
        // First-hour organic buyers alone: who bought, not when, so no
        // coordinated buying from them.
        assert!(
            campaigns(
                &w,
                "ai-agents",
                t(-60).timestamp(),
                t(60).timestamp(),
                5,
                30 * 60
            )
            .is_empty()
        );
        // The early maps traced the whale's buy in each coin, two minutes
        // after it started: one entity in six coins within 15 minutes.
        let coins: Vec<(NarrCoin, Option<CoinFacts>)> = (0..6)
            .map(|i| {
                let at = t(i * 3 + 2).timestamp();
                let early =
                    json!([{"w": ["whale"], "pct": 5.0, "buy_at": at, "buys": [["whale", at]]}]);
                (
                    coin(&format!("m{i}"), "ai-agents", i * 3, &["whale", "w2"]),
                    Some(facts(&format!("m{i}"), early, json!([]))),
                )
            })
            .collect();
        let w = build(t(30), t(-60), coins, &[], &HashMap::new(), 20);
        let cs = campaigns(
            &w,
            "ai-agents",
            t(-60).timestamp(),
            t(60).timestamp(),
            5,
            30 * 60,
        );
        assert_eq!(cs.len(), 1, "w2 bought only as a first-hour buyer");
        assert_eq!(cs[0].coins.len(), 6);
        assert_eq!(
            (cs[0].first, cs[0].last),
            (t(2).timestamp(), t(17).timestamp())
        );
        assert_eq!(
            campaign_words("AI & agents", 6, 15 * 60),
            "One entity bought early into 6 AI & agents coins within 15 minutes."
        );
        // A tighter window: no run of five.
        assert!(
            campaigns(
                &w,
                "ai-agents",
                t(-60).timestamp(),
                t(60).timestamp(),
                5,
                5 * 60
            )
            .is_empty()
        );
    }

    /// Only observed buys count (F11): an early map's wallet without a
    /// traced buy (an untraced holder, a transfer's recipient) never buys,
    /// and a run's span is between its buys, not the coins' graduations.
    #[test]
    fn only_traced_buys_make_coordinated_buying() {
        // Six coins a minute apart; X holds early in each but no buy was
        // traced (it got the coin by a transfer, or wasn't traced).
        let coins: Vec<(NarrCoin, Option<CoinFacts>)> = (0..6)
            .map(|i| {
                let early = json!([{"w": ["X"], "pct": 9.0, "buy_at": null, "buys": []}]);
                (
                    coin(&format!("m{i}"), "hat-cat", i, &[]),
                    Some(facts(&format!("m{i}"), early, json!([]))),
                )
            })
            .collect();
        let w = build(t(30), t(-60), coins, &[], &HashMap::new(), 20);
        let span = (t(-60).timestamp(), t(60).timestamp());
        assert!(campaigns(&w, "hat-cat", span.0, span.1, 5, 30 * 60).is_empty());
        // Nor is it an early buyer in the flows.
        let sets = early_sets(&w, &|_| true, span.0, span.1);
        assert!(sets.values().all(HashSet::is_empty), "{sets:?}");
        // Y, a first-hour buyer of coins that graduated a minute apart, whose
        // traced buys came 40 minutes apart: the span is between its buys,
        // so not within 30 minutes.
        let coins: Vec<(NarrCoin, Option<CoinFacts>)> = (0..6)
            .map(|i| {
                let at = t(i * 40).timestamp();
                let early = json!([{"w": ["Y"], "pct": 9.0, "buy_at": at, "buys": [["Y", at]]}]);
                (
                    coin(&format!("m{i}"), "hat-cat", i, &["Y"]),
                    Some(facts(&format!("m{i}"), early, json!([]))),
                )
            })
            .collect();
        let w = build(t(300), t(-60), coins, &[], &HashMap::new(), 20);
        assert!(campaigns(&w, "hat-cat", span.0, span.1, 5, 30 * 60).is_empty());
        assert_eq!(
            campaigns(&w, "hat-cat", span.0, span.1, 5, 4 * 40 * 60)[0].last
                - campaigns(&w, "hat-cat", span.0, span.1, 5, 4 * 40 * 60)[0].first,
            4 * 40 * 60,
            "five buys 40 minutes apart"
        );
        // One entity's two wallets, one traced: its buy counts for the
        // entity of the wallet that bought.
        let at = t(1).timestamp();
        let early = json!([{"w": ["P", "Q"], "pct": 9.0, "buy_at": at, "buys": [["Q", at]]}]);
        let w = build(
            t(30),
            t(-60),
            vec![(
                coin("m9", "hat-cat", 0, &[]),
                Some(facts("m9", early, json!([]))),
            )],
            &[],
            &HashMap::new(),
            20,
        );
        let q = w.wallets.iter().position(|x| x == "Q").unwrap() as u32;
        assert_eq!(w.coins[0].early[0].buys, vec![(q, at)]);
    }

    #[test]
    fn services_never_join_or_make_a_campaign() {
        let early = json!([{"w": ["svc"], "pct": 5.0, "creator": true}]);
        let coins: Vec<(NarrCoin, Option<CoinFacts>)> = (0..6)
            .map(|i| {
                let mut f = facts(&format!("m{i}"), early.clone(), json!([]));
                f.creator = Some("svc".into());
                f.launch_service = true;
                (coin(&format!("m{i}"), "x", i, &["svc"]), Some(f))
            })
            .collect();
        let w = build(t(30), t(-60), coins, &[], &HashMap::new(), 20);
        let svc = w.ent(w.wallets.iter().position(|x| x == "svc").unwrap() as u32);
        assert!(w.service.contains(&svc));
        assert!(campaigns(&w, "x", t(-60).timestamp(), t(60).timestamp(), 5, 3600).is_empty());
        // Counted once in the buying all the same.
        let c = concentration(&w, "x", t(-60).timestamp(), t(60).timestamp());
        assert_eq!((c.buys, c.entities), (6, 1));
        // And left out of the cohorts and flows.
        assert_eq!(
            cohorts(&w, "x", t(-60).timestamp(), t(60).timestamp()).entities,
            0
        );
        let sets = early_sets(&w, &|_| true, t(-60).timestamp(), t(60).timestamp());
        assert!(sets.values().all(|s| s.is_empty()));
    }

    #[test]
    fn cohorts_weigh_early_holdings_and_say_what_moved() {
        let early = |sn: bool, fl: Option<bool>, ho: Option<bool>| {
            json!([
                {"w": ["s1"], "pct": 10.0, "sniper": sn, "flipper": fl, "holder": ho},
                {"w": ["h1"], "pct": 30.0, "holder": true, "flipper": false},
                {"w": ["b1", "b2"], "pct": 10.0, "bundler": true, "creator": true},
            ])
        };
        let mut coins = vec![];
        for i in 0..3 {
            // Last week: snipers that flipped.
            coins.push((
                coin(&format!("p{i}"), "hat-cat", -7 * 1440 + i, &[]),
                Some(facts(
                    &format!("p{i}"),
                    early(true, Some(true), Some(false)),
                    json!([]),
                )),
            ));
            // This week: the same entity held.
            coins.push((
                coin(&format!("n{i}"), "hat-cat", i, &[]),
                Some(facts(
                    &format!("n{i}"),
                    early(false, Some(false), Some(true)),
                    json!([]),
                )),
            ));
        }
        let w = build(t(30), t(-14 * 1440), coins, &[], &HashMap::new(), 20);
        let now = cohorts(&w, "hat-cat", t(-1440).timestamp(), t(60).timestamp());
        let prev = cohorts(
            &w,
            "hat-cat",
            t(-8 * 1440).timestamp(),
            t(-1440).timestamp(),
        );
        assert_eq!((now.coins, now.entities), (3, 9));
        // The bundle's flipper/holder flags aren't known: 80% known, and the
        // shares are of what is known (40 of 40 held on; 30 of 40 before).
        assert_eq!(now.known_share("holder"), Some(80.0));
        assert_eq!(now.share("holder"), Some(100.0));
        assert_eq!(prev.share("holder"), Some(75.0));
        assert_eq!(prev.share("flipper"), Some(25.0));
        assert_eq!(now.share("flipper"), Some(0.0));
        assert_eq!(now.share("bundler"), Some(20.0));
        assert_eq!(now.share("creator"), Some(20.0));
        let moves: Vec<(&str, &str)> = COHORTS
            .iter()
            .filter_map(|k| moving(&now, &prev, k, 5.0).map(|m| (*k, m)))
            .collect();
        assert_eq!(
            moves,
            vec![
                ("sniper", "leaving"),
                ("bundler", "steady"),
                ("flipper", "leaving"),
                ("holder", "arriving"),
                ("creator", "steady")
            ]
        );
        assert_eq!(
            cohort_sentence("Hat Cat", &moves).unwrap(),
            "Snipers are leaving Hat Cat; flippers are leaving; holders are arriving."
        );
        // Too few coins: nothing said.
        let one = cohorts(&w, "hat-cat", t(0).timestamp(), t(1).timestamp());
        assert_eq!(moving(&one, &prev, "holder", 5.0), None);
    }

    /// Unknown flags never count as no (F12): a window whose later maps
    /// aren't in yet has no flipper or holder share and says no move; one
    /// with some of them in is read over what is known.
    #[test]
    fn unknown_cohort_flags_never_read_as_leaving() {
        let early = |fl: Option<bool>, ho: Option<bool>| {
            json!([
                {"w": ["s1"], "pct": 30.0, "flipper": fl, "holder": ho},
                {"w": ["h1"], "pct": 10.0, "flipper": false, "holder": false},
            ])
        };
        let mut coins = vec![];
        for i in 0..4 {
            // Last week: every later map in; 30 of 40 held on.
            coins.push((
                coin(&format!("p{i}"), "hat-cat", -7 * 1440 + i, &[]),
                Some(facts(
                    &format!("p{i}"),
                    early(Some(false), Some(true)),
                    json!([]),
                )),
            ));
            // This week: the same behaviour, but the newest coin's 6-hour
            // map isn't in yet (no holder flag known there).
            let e = if i == 3 {
                json!([
                    {"w": ["s1"], "pct": 30.0, "flipper": false, "holder": null},
                    {"w": ["h1"], "pct": 10.0, "flipper": false, "holder": null},
                ])
            } else {
                early(Some(false), Some(true))
            };
            coins.push((
                coin(&format!("n{i}"), "hat-cat", i, &[]),
                Some(facts(&format!("n{i}"), e, json!([]))),
            ));
        }
        let w = build(t(30), t(-14 * 1440), coins, &[], &HashMap::new(), 20);
        let span_now = (t(-1440).timestamp(), t(60).timestamp());
        let span_prev = (t(-8 * 1440).timestamp(), t(-1440).timestamp());
        let now = cohorts(&w, "hat-cat", span_now.0, span_now.1);
        let prev = cohorts(&w, "hat-cat", span_prev.0, span_prev.1);
        // 3 of 4 coins' holders known: 120 of 160 points; 90 of them held
        // on, as before (counting the unknown as no would say 56%: leaving).
        assert_eq!(now.known_share("holder"), Some(75.0));
        assert_eq!(now.share("holder"), Some(75.0));
        assert_eq!(prev.share("holder"), Some(75.0));
        assert_eq!(moving(&now, &prev, "holder", 5.0), Some("steady"));
        assert_eq!(change(&now, &prev, "holder"), Some(0.0));
        // No 6-hour map in yet anywhere this week: not known, nothing said.
        let mut coins = vec![];
        for i in 0..4 {
            coins.push((
                coin(&format!("p{i}"), "hat-cat", -7 * 1440 + i, &[]),
                Some(facts(
                    &format!("p{i}"),
                    early(Some(false), Some(true)),
                    json!([]),
                )),
            ));
            coins.push((
                coin(&format!("n{i}"), "hat-cat", i, &[]),
                Some(facts(&format!("n{i}"), early(None, None), json!([]))),
            ));
        }
        let w = build(t(30), t(-14 * 1440), coins, &[], &HashMap::new(), 20);
        let now = cohorts(&w, "hat-cat", span_now.0, span_now.1);
        let prev = cohorts(&w, "hat-cat", span_prev.0, span_prev.1);
        // h1's flags are known (it didn't hold): 25% of holdings known.
        assert_eq!(now.known_share("holder"), Some(25.0));
        assert_eq!(now.share("holder"), Some(0.0));
        assert!(!now.comparable("holder"));
        assert_eq!(
            moving(&now, &prev, "holder", 5.0),
            None,
            "too little known to say"
        );
        assert_eq!(change(&now, &prev, "holder"), None);
        // Nothing known at all: no share.
        let mut c = now.clone();
        c.by.get_mut("holder").unwrap().known_pct = 0.0;
        assert_eq!(c.share("holder"), None);
        // The snipers' flag is always known: still compared.
        assert_eq!(moving(&now, &prev, "sniper", 5.0), Some("steady"));
    }

    #[test]
    fn self_dealing_counts_creator_linked_largest_buyers() {
        let mut coins = vec![];
        for (i, linked) in [true, false, true, false].iter().enumerate() {
            let mut f = facts(&format!("m{i}"), json!([]), json!([]));
            f.largest = Some(
                json!({"creator_linked": linked, "how": if *linked { json!(["funded"]) } else { json!([]) }}),
            );
            coins.push((coin(&format!("m{i}"), "x", i as i64, &[]), Some(f)));
        }
        coins.push((coin("m9", "x", 9, &[]), None));
        let w = build(t(30), t(-60), coins, &[], &HashMap::new(), 20);
        let s = self_dealing(&w, "x", t(-60).timestamp(), t(60).timestamp());
        assert_eq!((s.mapped, s.linked), (4, 2));
        assert_eq!(s.how.get("funded"), Some(&2));
        assert_eq!(
            self_words("Hat Cat", &s).unwrap(),
            "In 2 of 4 Hat Cat coins, the largest early buyer was linked to the coin's creator."
        );
    }

    #[test]
    fn rotation_counts_flows_over_the_minimum() {
        let s = |xs: &[u32]| xs.iter().copied().collect::<HashSet<u32>>();
        let last: BTreeMap<String, HashSet<u32>> = [
            ("moo-deng".to_string(), s(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10])),
            ("pope".to_string(), s(&[20, 21])),
        ]
        .into_iter()
        .collect();
        let this: BTreeMap<String, HashSet<u32>> = [
            ("hat-cat".to_string(), s(&[1, 2, 3, 4, 5, 6, 30])),
            ("moo-deng".to_string(), s(&[7])),
            ("pope".to_string(), s(&[8, 20])),
        ]
        .into_iter()
        .collect();
        let r = rotation(&last, &this, 5);
        assert_eq!(r.flows, vec![("moo-deng".into(), "hat-cat".into(), 6)]);
        assert_eq!((r.small_flows, r.small_entities), (1, 1));
        let m = &r.from["moo-deng"];
        assert_eq!(
            (m.last_week, m.stayed, m.elsewhere, m.not_seen),
            (10, 1, 7, 2)
        );
    }

    #[test]
    fn labels_rotate_with_the_week() {
        let (h1, l1) = label(&[1u8; 32], "Wallet1");
        let (h2, l2) = label(&[2u8; 32], "Wallet1");
        assert_eq!(h1.len(), 64);
        assert_ne!(h1, h2);
        assert_eq!(label(&[1u8; 32], "Wallet1"), (h1.clone(), l1.clone()));
        assert!(l1.split(' ').count() == 3 && !l1.contains("Wallet"));
        let _ = l2;
        assert_eq!(
            week_of(Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap()).to_string(),
            "2026-12-14"
        );
        assert_eq!(span_words(20 * 60), "20 minutes");
        assert_eq!(span_words(65 * 60), "1 hour 5 minutes");
        assert_eq!(span_words(10), "under a minute");
    }

    #[test]
    fn no_word_says_intent() {
        let c = Concentration {
            coins: 5,
            coins_read: 5,
            buys: 20,
            nakamoto: Some(1),
            ..Default::default()
        };
        for s in [
            concentration_words("X", &c, 10),
            campaign_words("X", 9, 1200),
            ABOUT.to_string(),
        ] {
            let l = s.to_lowercase();
            for bad in ["manufactur", "scam", "fake", "rug", "will ", "buy now"] {
                assert!(!l.contains(bad), "{bad} in {s}");
            }
        }
    }
}
