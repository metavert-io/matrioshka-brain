//! The pictures and the scanner (docs/ownership-2.md §7a), the same for
//! every interface (the site, `/api/v1`, MCP, the CLI through the API):
//!
//! - [`coin_visual`]: the coin answer's map and timeline: its early buyers
//!   (at most [`reports::BUYERS_SHOWN`]: the most SOL in, and those linked
//!   to another of its buyers) with their role and groups, their swaps in the windows read (at most [`TRADES_SHOWN`],
//!   earliest first) and the links among them in the latest run (at most
//!   [`EDGES_SHOWN`], strongest tier and strength first), gated like
//!   everything else;
//! - [`scan`]: the latest run's groups, filtered (channel, tier, family,
//!   size) and ordered by the strength of their evidence, with the coins
//!   their members bought early together: a way to find groups without
//!   naming a wallet first, never a ranking of wallets;
//! - [`group`]: one group, its members and the coins they bought early
//!   together.
//!
//! Every group and link passes the publication gate ([`Gate`]) before
//! anything is counted, ordered or cut: a hidden group never changes a
//! count, a family chip or a page.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use mb_store::community_forensics::{self as store, EarlyBuy, StoredGroup};
use serde_json::{Value, json};

use super::model;
use super::reports;
use super::serve::{self, Gate, Miss, RECENT_COINS, TAPE_DAYS, sol};
use super::{FORMAT, short};

/// Swaps a coin answer's timeline lists (earliest first).
pub const TRADES_SHOWN: usize = 3000;
/// Links among the listed buyers a coin answer gives (strongest first).
pub const EDGES_SHOWN: usize = 800;
/// Links among them read before the gate (then the display limit).
pub const EDGES_READ: i64 = 20_000;
/// The scanner's page: by default and at most.
pub const SCAN_LIMIT: usize = 24;
pub const SCAN_MAX: usize = 100;
/// Offsets past this are refused (a page of nothing anyway).
pub const SCAN_OFFSET_MAX: usize = 100_000;
/// Coins a scanner item names (most members first).
pub const SCAN_COINS: usize = 5;
/// Coins a group answer lists (newest first).
pub const GROUP_COINS: usize = 20;

/// The scanner's channels, tiers and orders.
pub const CHANNELS: [&str; 3] = ["all", "ownership", "coordination"];
pub const TIERS: [&str; 3] = ["signed", "paper_trail", "behaviour"];
pub const SORTS: [&str; 4] = ["strength", "size", "coins", "recent"];

/// Every evidence family a link type has (the scanner's `family`).
pub fn families() -> BTreeSet<&'static str> {
    model::TYPES.iter().map(|t| t.family).collect()
}

fn rank_strength(s: &str) -> u8 {
    match s {
        "strong" => 0,
        "moderate" => 1,
        _ => 2,
    }
}

fn rank_tier(t: &str) -> u8 {
    match t {
        "signed" => 0,
        "paper_trail" => 1,
        _ => 2,
    }
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// A group's best link tier: signed when any of its links is (transactions
/// signed together, coins consolidated), else a paper trail for an
/// ownership group, behaviour for a coordination group.
pub fn group_tier(gr: &StoredGroup, all: &[(String, String, String)]) -> &'static str {
    if gr.kind != "ownership" {
        "behaviour"
    } else if all.iter().any(|(k, _, _)| model::tier(k) == 0) {
        "signed"
    } else {
        "paper_trail"
    }
}

// ---- roles, as each wallet's own answer gives them ----

/// A wallet's headline role as its answer gives it ([`serve::role`]: the
/// run's classes, else its trading in the last [`TAPE_DAYS`] days), its
/// classes, and whether the filters left it out of the behaviour tests.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoleOf {
    pub role: &'static str,
    pub classes: Vec<String>,
    pub left_out: bool,
}

pub async fn roles_for(
    pg: &sqlx::PgPool,
    run: Option<i64>,
    wallets: &[String],
    now: DateTime<Utc>,
) -> anyhow::Result<HashMap<String, RoleOf>> {
    if wallets.is_empty() {
        return Ok(HashMap::new());
    }
    let since = now - Duration::days(TAPE_DAYS);
    let acts = store::activities(pg, wallets, since).await?;
    let made = store::created_counts(pg, wallets, since, RECENT_COINS).await?;
    let tagged = match run {
        Some(r) => store::roles_with_facts(pg, r, wallets).await?,
        None => HashMap::new(),
    };
    Ok(wallets
        .iter()
        .map(|w| {
            let (classes, facts) = tagged.get(w).cloned().unwrap_or_default();
            let left_out = classes
                .iter()
                .any(|c| facts[c.as_str()]["left_out_of_behaviour"] == true);
            let a = acts.get(w).cloned().unwrap_or_default();
            let n = made.get(w).copied().unwrap_or(0).max(0) as usize;
            let role = serve::role(&classes, &a, n);
            (
                w.clone(),
                RoleOf {
                    role,
                    classes,
                    left_out,
                },
            )
        })
        .collect())
}

// ---- the coin answer's pictures ----

/// The coin answer's `buyers`, `buyers_total`, `trades`, `trades_cut`,
/// `edges` and `edges_cut` (an object to merge into it). `rows` are its
/// early buyers, the most SOL in first (listed by [`reports::shown`]'s rule,
/// on the links this asker sees); `in_groups` each wallet's groups
/// among those the answer returns; `creator` the coin's creator, when its
/// ownership map names one.
#[allow(clippy::too_many_arguments)]
pub async fn coin_visual(
    pg: &sqlx::PgPool,
    mint: &str,
    rows: &[store::BuyerRow],
    run: Option<&store::Run>,
    in_groups: &HashMap<String, Vec<String>>,
    creator: Option<&str>,
    g: &Gate,
    now: DateTime<Utc>,
) -> anyhow::Result<Value> {
    // Every link among all its buyers, once: who is linked (so listed), and
    // each pair's validated families.
    let all: Vec<String> = rows.iter().map(|b| b.wallet.clone()).collect();
    let kinds = match run {
        Some(r) if all.len() >= 2 => {
            let channel = (!g.behaviour()).then_some("ownership");
            store::pair_kinds_within(pg, r.id, &all, channel).await?
        }
        _ => vec![],
    };
    let fams = families_of(&kinds, g);
    let linked: HashSet<&str> = kinds
        .iter()
        .filter(|(a, b, t, st, _)| {
            let n = fams.get(&pair(a, b)).copied().unwrap_or(0);
            g.sees(t, st, n)
        })
        .flat_map(|(a, b, ..)| [a.as_str(), b.as_str()])
        .collect();
    let names: Vec<&str> = rows.iter().map(|b| b.wallet.as_str()).collect();
    let shown: Vec<&store::BuyerRow> = reports::shown(&names, &linked)
        .into_iter()
        .map(|i| &rows[i])
        .collect();
    let wallets: Vec<String> = shown.iter().map(|b| b.wallet.clone()).collect();
    let roles = roles_for(pg, run.map(|r| r.id), &wallets, now).await?;
    let buyers: Vec<Value> = shown
        .iter()
        .map(|b| {
            let r = roles.get(&b.wallet).cloned().unwrap_or_default();
            json!({
                "wallet": b.wallet, "short": short(&b.wallet),
                "sol_in": sol(b.sol_in_raw), "sol_out": sol(b.sol_out_raw),
                "buys": b.buys, "sells": b.sells,
                "first_s": b.first_s.map(round3),
                "role": r.role, "roles": r.classes, "left_out": r.left_out,
                "creator": creator == Some(b.wallet.as_str()),
                "groups": in_groups.get(&b.wallet).cloned().unwrap_or_default(),
            })
        })
        .collect();
    let mut trades = store::coin_trades(pg, mint, &wallets, TRADES_SHOWN as i64 + 1).await?;
    let trades_cut = trades.len() > TRADES_SHOWN;
    trades.truncate(TRADES_SHOWN);
    let trades: Vec<Value> = trades
        .iter()
        .map(|t| {
            json!({"wallet": t.wallet, "t": round3(t.t), "side": if t.buy { "buy" } else { "sell" },
                   "sol": sol(t.sol_raw)})
        })
        .collect();
    let (edges, edges_cut) = match run {
        Some(r) => edges_among(pg, r.id, &wallets, &fams, g).await?,
        None => (vec![], false),
    };
    Ok(json!({
        "buyers": buyers, "buyers_total": rows.len(),
        "trades": trades, "trades_cut": trades_cut,
        "edges": edges, "edges_cut": edges_cut,
    }))
}

/// Two wallets as one key, whichever comes first (ordered here, byte by
/// byte: the database's collation orders addresses differently).
fn pair<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    (a.min(b), a.max(b))
}

/// Each pair's validated families, from the kinds of all its links (never
/// only the ones a capped read reached).
fn families_of<'a>(
    kinds: &'a [(String, String, String, String, String)],
    g: &Gate,
) -> HashMap<(&'a str, &'a str), usize> {
    // A link's type, strength and family.
    type Kinds<'k> = Vec<(&'k str, &'k str, &'k str)>;
    let mut by: HashMap<(&str, &str), Kinds> = HashMap::new();
    for (a, b, t, st, f) in kinds {
        by.entry(pair(a, b)).or_default().push((t, st, f));
    }
    by.into_iter()
        .map(|(k, ks)| (k, g.validated_families(ks)))
        .collect()
}

/// The links of a run with both ends among `wallets`, each gated on its
/// pair's validated families (all their links), then the first
/// [`EDGES_SHOWN`] of those shown; and whether any shown one was cut.
async fn edges_among(
    pg: &sqlx::PgPool,
    run: i64,
    wallets: &[String],
    fams: &HashMap<(&str, &str), usize>,
    g: &Gate,
) -> anyhow::Result<(Vec<Value>, bool)> {
    if wallets.len() < 2 {
        return Ok((vec![], false));
    }
    let channel = if g.behaviour() {
        None
    } else {
        Some("ownership")
    };
    let ls = store::links_within(pg, run, wallets, channel, EDGES_READ).await?;
    let read_cut = ls.len() as i64 >= EDGES_READ;
    let (mut edges, mut cut) = (vec![], read_cut);
    for l in &ls {
        let n = fams.get(&pair(&l.a, &l.b)).copied().unwrap_or(0);
        if !g.link(l, n) {
            continue;
        }
        if edges.len() >= EDGES_SHOWN {
            cut = true;
            break;
        }
        edges.push(serve::link_json(l, g, g.public_link(l, n)));
    }
    Ok((edges, cut))
}

// ---- the coins a group's members bought early together ----

/// One graduate at least two of a group's members bought early.
struct CoinTogether<'a> {
    mint: &'a str,
    symbol: Option<&'a str>,
    graduated_at: DateTime<Utc>,
    members: Vec<&'a EarlyBuy>,
}

/// What a group's members bought early together (in the last
/// [`TAPE_DAYS`] days): the coins, their SOL in over them, per member.
struct Together<'a> {
    coins: Vec<CoinTogether<'a>>,
    sol_in_raw: i64,
    /// Per member: SOL in over those coins, its first buys' seconds after
    /// graduation, and how many of them it bought.
    by_member: HashMap<&'a str, (i64, Vec<f64>)>,
}

impl Together<'_> {
    fn newest(&self) -> Option<DateTime<Utc>> {
        self.coins.iter().map(|c| c.graduated_at).max()
    }
}

fn together<'a>(
    members: &[String],
    by_wallet: &HashMap<&'a str, Vec<&'a EarlyBuy>>,
) -> Together<'a> {
    let mut by_mint: BTreeMap<&'a str, Vec<&'a EarlyBuy>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for m in members {
        if !seen.insert(m.as_str()) {
            continue;
        }
        for b in by_wallet.get(m.as_str()).into_iter().flatten() {
            by_mint.entry(b.mint.as_str()).or_default().push(b);
        }
    }
    let mut coins = vec![];
    let mut by_member: HashMap<&'a str, (i64, Vec<f64>)> = HashMap::new();
    let mut sol_in_raw = 0;
    for (mint, mut bs) in by_mint {
        if bs.len() < 2 {
            continue;
        }
        bs.sort_by(|x, y| {
            x.first_s
                .total_cmp(&y.first_s)
                .then(x.wallet.cmp(&y.wallet))
        });
        for b in &bs {
            sol_in_raw += b.sol_in_raw;
            let e = by_member.entry(b.wallet.as_str()).or_default();
            e.0 += b.sol_in_raw;
            e.1.push(b.first_s);
        }
        coins.push(CoinTogether {
            mint,
            symbol: bs[0].symbol.as_deref(),
            graduated_at: bs[0].graduated_at,
            members: bs,
        });
    }
    Together {
        coins,
        sol_in_raw,
        by_member,
    }
}

fn median(xs: &[f64]) -> Option<f64> {
    if xs.is_empty() {
        return None;
    }
    let mut v = xs.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    })
}

pub(super) fn symbol(s: Option<&str>) -> Value {
    match s.map(|s| crate::community::ask::clean(s, 16)) {
        Some(s) if !s.is_empty() => json!(s),
        _ => Value::Null,
    }
}

/// The early buys of every wallet in `groups`, by wallet.
async fn buys_of(
    pg: &sqlx::PgPool,
    groups: &[&StoredGroup],
    now: DateTime<Utc>,
) -> anyhow::Result<Vec<EarlyBuy>> {
    let wallets: Vec<String> = groups
        .iter()
        .flat_map(|g| g.members.iter().cloned())
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect();
    if wallets.is_empty() {
        return Ok(vec![]);
    }
    store::early_buys(pg, &wallets, now - Duration::days(TAPE_DAYS)).await
}

fn index(buys: &[EarlyBuy]) -> HashMap<&str, Vec<&EarlyBuy>> {
    let mut m: HashMap<&str, Vec<&EarlyBuy>> = HashMap::new();
    for b in buys {
        m.entry(b.wallet.as_str()).or_default().push(b);
    }
    m
}

/// Each group's coins bought together (how many, and the newest), counted
/// from its members' early buys in the tape's last [`TAPE_DAYS`] days: what
/// the run job stores with each run ([`store::insert_group_together`]) and
/// what the scanner counts itself only for a run stored without them.
pub async fn together_summary(
    pg: &sqlx::PgPool,
    groups: &[&StoredGroup],
    now: DateTime<Utc>,
) -> anyhow::Result<Vec<store::GroupTogether>> {
    let buys = buys_of(pg, groups, now).await?;
    let by_wallet = index(&buys);
    Ok(groups
        .iter()
        .map(|gr| {
            let t = together(&gr.members, &by_wallet);
            store::GroupTogether {
                gid: gr.gid.clone(),
                coins: t.coins.len() as i32,
                newest: t.newest(),
            }
        })
        .collect())
}

/// A group's members as a scanner item or a group answer lists them
/// (`full`: with the median first buy and the count of coins together).
fn members_info(
    gr: &StoredGroup,
    t: &Together<'_>,
    roles: &HashMap<String, RoleOf>,
    full: bool,
) -> Vec<Value> {
    gr.members
        .iter()
        .map(|m| {
            let (sol_raw, firsts) = t.by_member.get(m.as_str()).cloned().unwrap_or_default();
            let mut v = json!({
                "wallet": m, "short": short(m),
                "role": roles.get(m).map(|r| r.role).unwrap_or("not_seen"),
                "sol_in": sol(sol_raw),
            });
            if full {
                v["first_s"] = json!(median(&firsts).map(round3));
                v["coins"] = json!(firsts.len());
            }
            v
        })
        .collect()
}

// ---- the scanner ----

/// What the scanner is asked (each value checked; [`ScanQ::parse`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanQ {
    pub channel: &'static str,
    pub tier: Option<&'static str>,
    pub family: Option<&'static str>,
    pub min_size: usize,
    pub sort: &'static str,
    pub limit: usize,
    pub offset: usize,
}

impl Default for ScanQ {
    fn default() -> Self {
        ScanQ {
            channel: "all",
            tier: None,
            family: None,
            min_size: 2,
            sort: "strength",
            limit: SCAN_LIMIT,
            offset: 0,
        }
    }
}

impl ScanQ {
    /// From a request's query or MCP's arguments (`get` gives a value by
    /// name; empty is unset): a value the scanner doesn't know is refused in
    /// words saying what it takes.
    pub fn parse(get: impl Fn(&str) -> Option<String>) -> Result<ScanQ, String> {
        let val = |k: &str| {
            get(k)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let one_of = |k: &str, allowed: &[&'static str]| -> Result<Option<&'static str>, String> {
            match val(k) {
                None => Ok(None),
                Some(v) => allowed
                    .iter()
                    .find(|a| **a == v)
                    .copied()
                    .map(Some)
                    .ok_or_else(|| format!("{k} is one of: {}", allowed.join(", "))),
            }
        };
        let num = |k: &str| -> Result<Option<usize>, String> {
            match val(k) {
                None => Ok(None),
                Some(v) => v
                    .parse::<usize>()
                    .map(Some)
                    .map_err(|_| format!("{k} is a whole number")),
            }
        };
        let fams: Vec<&'static str> = families().into_iter().collect();
        let d = ScanQ::default();
        let offset = num("offset")?.unwrap_or(0);
        if offset > SCAN_OFFSET_MAX {
            return Err(format!("offset is at most {SCAN_OFFSET_MAX}"));
        }
        Ok(ScanQ {
            channel: one_of("channel", &CHANNELS)?.unwrap_or(d.channel),
            tier: one_of("tier", &TIERS)?,
            family: one_of("family", &fams)?,
            min_size: num("min_size")?.unwrap_or(d.min_size).clamp(2, 1000),
            sort: one_of("sort", &SORTS)?.unwrap_or(d.sort),
            limit: num("limit")?.unwrap_or(d.limit).clamp(1, SCAN_MAX),
            offset,
        })
    }

    /// The query as answers echo it (`filters`).
    pub fn echo(&self) -> Value {
        json!({"channel": self.channel, "tier": self.tier, "family": self.family,
               "min_size": self.min_size, "sort": self.sort, "limit": self.limit,
               "offset": self.offset})
    }

    /// One text per distinct query (the answers' cache).
    pub fn key(&self) -> String {
        self.echo().to_string()
    }
}

/// A group the asker may see, with what the scanner orders it by.
struct Cand<'a> {
    gr: &'a StoredGroup,
    all: Vec<(String, String, String)>,
    public: bool,
    tier: &'static str,
}

/// The scanner: the latest run's groups the asker may see, filtered and
/// ordered (`strength`: tier, strength, robustness, size, coins together,
/// id; `size`, `coins` and `recent` lead with theirs, then the same), a page
/// of them with their coins together and members; the family counts for the
/// filter chips (every filter but the family applied).
pub async fn scan(
    pg: &sqlx::PgPool,
    q: &ScanQ,
    g: &Gate,
    now: DateTime<Utc>,
) -> Result<Value, Miss> {
    let run = store::latest_run(pg).await?;
    let kind = match q.channel {
        "ownership" => Some("ownership"),
        "coordination" => Some("coordination"),
        _ => None,
    };
    let groups = match (&run, kind) {
        (None, _) => vec![],
        // Coordination only for an asker who may see it at all.
        (Some(_), Some("coordination")) if !g.behaviour() => vec![],
        (Some(r), _) => store::groups_of_run(pg, r.id, kind).await?,
    };
    let groups: Vec<StoredGroup> = groups
        .into_iter()
        .filter(|gr| gr.kind == "ownership" || g.behaviour())
        .collect();
    let mut kinds = match &run {
        Some(r) if !groups.is_empty() => store::link_kinds_of_groups(pg, r.id, &groups).await?,
        _ => HashMap::new(),
    };
    // The gate first: nothing hidden counts anywhere below.
    let visible: Vec<Cand> = groups
        .iter()
        .filter_map(|gr| {
            let all = kinds.remove(&gr.gid).unwrap_or_default();
            if !g.group(gr, &all) {
                return None;
            }
            Some(Cand {
                public: g.public_group(gr, &all),
                tier: group_tier(gr, &all),
                gr,
                all,
            })
        })
        .collect();
    let base: Vec<&Cand> = visible
        .iter()
        .filter(|c| q.tier.is_none_or(|t| c.tier == t) && c.gr.size.max(0) as usize >= q.min_size)
        .collect();
    let mut fam_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for c in &base {
        for f in c.gr.families.iter().collect::<BTreeSet<_>>() {
            *fam_counts.entry(f.as_str()).or_default() += 1;
        }
    }
    let mut families: Vec<(&str, usize)> = fam_counts.into_iter().collect();
    families.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(y.0)));
    let cands: Vec<&Cand> = base
        .into_iter()
        .filter(|c| {
            q.family
                .is_none_or(|f| c.gr.families.iter().any(|x| x == f))
        })
        .collect();
    // The order's coins together: counted once per run by the run job (a
    // run stored before it did: counted here, and only when the order
    // leads with them), never every member's trading on a request.
    let mut summary = match &run {
        Some(r) if !cands.is_empty() => store::group_together(pg, r.id).await?,
        _ => HashMap::new(),
    };
    let missing: Vec<&StoredGroup> = cands
        .iter()
        .filter(|c| !summary.contains_key(&c.gr.gid))
        .map(|c| c.gr)
        .collect();
    if matches!(q.sort, "coins" | "recent") && !missing.is_empty() {
        for t in together_summary(pg, &missing, now).await? {
            summary.insert(t.gid, (t.coins, t.newest));
        }
    }
    let coins_of = |c: &Cand| summary.get(&c.gr.gid).map_or(0, |x| x.0);
    let newest_of = |c: &Cand| summary.get(&c.gr.gid).and_then(|x| x.1);
    let mut ranked: Vec<&Cand> = cands;
    let strength_order = |x: &&Cand, y: &&Cand| {
        rank_tier(x.tier)
            .cmp(&rank_tier(y.tier))
            .then(rank_strength(&x.gr.strength).cmp(&rank_strength(&y.gr.strength)))
            .then(y.gr.robustness.total_cmp(&x.gr.robustness))
            .then(y.gr.size.cmp(&x.gr.size))
            .then(coins_of(y).cmp(&coins_of(x)))
            .then(x.gr.gid.cmp(&y.gr.gid))
    };
    ranked.sort_by(|x, y| {
        let lead = match q.sort {
            "size" => y.gr.size.cmp(&x.gr.size),
            "coins" => coins_of(y).cmp(&coins_of(x)),
            // The newest coin bought together first; none last.
            "recent" => newest_of(y).cmp(&newest_of(x)),
            _ => std::cmp::Ordering::Equal,
        };
        lead.then_with(|| strength_order(x, y))
    });
    let total = ranked.len();
    let page: Vec<&Cand> = ranked
        .iter()
        .skip(q.offset)
        .take(q.limit)
        .copied()
        .collect();
    // The page alone: its members' early buys, roles and links (one query
    // each, whatever the page's size).
    let page_groups: Vec<&StoredGroup> = page.iter().map(|c| c.gr).collect();
    let buys = buys_of(pg, &page_groups, now).await?;
    let by_wallet = index(&buys);
    let members: Vec<String> = page
        .iter()
        .flat_map(|c| c.gr.members.iter().cloned())
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect();
    let run_id = run.as_ref().map(|r| r.id);
    let roles = roles_for(pg, run_id, &members, now).await?;
    let limit = if g.deep || g.internal { 200 } else { 20 };
    let mut links = match run_id {
        Some(r) => {
            let gids: Vec<String> = page.iter().map(|c| c.gr.gid.clone()).collect();
            store::links_among_groups(pg, r, &gids, limit).await?
        }
        None => HashMap::new(),
    };
    let mut items = vec![];
    for c in &page {
        let t = together(&c.gr.members, &by_wallet);
        let ls = links.remove(&c.gr.gid).unwrap_or_default();
        let mut v = serve::group_json(c.gr, g, &ls, &c.all, c.public);
        let mut coins: Vec<&CoinTogether> = t.coins.iter().collect();
        coins.sort_by(|x, y| {
            y.members
                .len()
                .cmp(&x.members.len())
                .then(y.graduated_at.cmp(&x.graduated_at))
                .then(x.mint.cmp(y.mint))
        });
        v["tier"] = json!(c.tier);
        v["coins_together"] = json!(t.coins.len());
        // Its own key: `coins` stays the group's evidence coins, as in
        // every other answer.
        v["coins_bought_together"] = json!(
            coins
                .iter()
                .take(SCAN_COINS)
                .map(|x| json!({"mint": x.mint, "symbol": symbol(x.symbol)}))
                .collect::<Vec<_>>()
        );
        v["sol_in"] = json!(sol(t.sol_in_raw));
        v["members_info"] = json!(members_info(c.gr, &t, &roles, false));
        items.push(v);
    }
    let fam_json: Vec<Value> = families
        .iter()
        .map(|(f, n)| json!({"family": f, "groups": n}))
        .collect();
    let headline = scan_headline(run.is_some(), total, &ranked, g, q);
    let mut notes = g.notes();
    notes.insert(
        notes.len() - 1,
        "Groups are listed by the strength of their evidence (transactions signed together, then other paper trails, then moving together; then strength, robustness, size and coins bought together): an order of evidence, never a judgement of the wallets.".into(),
    );
    Ok(json!({
        "format": FORMAT,
        "kind": "scan",
        "run": run.as_ref().map(serve::run_json),
        "filters": q.echo(),
        "total": total,
        "items": items,
        "families": fam_json,
        "behaviour": g.behaviour_json(),
        "internal": g.internal,
        "words": {"headline": headline, "notes": notes},
        "sources": ["solana"],
    }))
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn scan_headline(has_run: bool, total: usize, ranked: &[&Cand], g: &Gate, q: &ScanQ) -> String {
    if !has_run {
        return "Wallet Forensics hasn't finished a run yet: groups appear after the first one."
            .into();
    }
    if !g.behaviour() && q.channel == "coordination" {
        return "Groups moving together are being validated and aren't shown yet.".into();
    }
    if total == 0 {
        return "No group in the latest run matches these filters.".into();
    }
    let own = ranked.iter().filter(|c| c.gr.kind == "ownership").count();
    let coord = total - own;
    let mut parts = vec![];
    if q.channel != "coordination" {
        parts.push(format!("{own} joined by a paper trail"));
    }
    if g.behaviour() && q.channel != "ownership" {
        parts.push(format!(
            "{coord} moving together (coordination, not ownership)"
        ));
    }
    let mut s = format!(
        "{} in the latest run: {}",
        plural(total, "group matches", "groups match"),
        parts.join(", ")
    );
    if !g.behaviour() {
        s.push_str("; groups moving together are being validated");
    }
    s.push('.');
    s
}

// ---- one group ----

/// One group of the latest run as this asker may see it, its members and
/// the coins at least two of them bought early (newest first); not found
/// when the id isn't in the latest run or the group isn't shown (the same
/// words: an answer never tells a hidden group exists).
pub async fn group(
    pg: &sqlx::PgPool,
    id: &str,
    g: &Gate,
    now: DateTime<Utc>,
) -> Result<Value, Miss> {
    let not_found = || {
        Miss::NotFound(
            "No group with that id in the latest run (a group's id changes when its members do)."
                .into(),
        )
    };
    let id = id.trim();
    if id.is_empty()
        || id.len() > 64
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(not_found());
    }
    let Some(run) = store::latest_run(pg).await? else {
        return Err(not_found());
    };
    let Some(gr) = store::group_by_id(pg, run.id, id).await? else {
        return Err(not_found());
    };
    if gr.kind != "ownership" && !g.behaviour() {
        return Err(not_found());
    }
    let Some((mut v, all)) = serve::shown_group_with(pg, run.id, &gr, g).await? else {
        return Err(not_found());
    };
    let tier = group_tier(&gr, &all);
    let buys = buys_of(pg, &[&gr], now).await?;
    let by_wallet = index(&buys);
    let t = together(&gr.members, &by_wallet);
    let roles = roles_for(pg, Some(run.id), &gr.members, now).await?;
    let mut coins: Vec<&CoinTogether> = t.coins.iter().collect();
    coins.sort_by(|x, y| y.graduated_at.cmp(&x.graduated_at).then(x.mint.cmp(y.mint)));
    let coins: Vec<Value> = coins
        .iter()
        .take(GROUP_COINS)
        .map(|c| {
            json!({
                "mint": c.mint, "symbol": symbol(c.symbol), "graduated_at": c.graduated_at,
                "members": c.members.iter().map(|b| json!({
                    "wallet": b.wallet, "first_s": round3(b.first_s),
                    "sol_in": sol(b.sol_in_raw), "sells": b.sells,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    v["tier"] = json!(tier);
    v["coins_together"] = json!(t.coins.len());
    v["sol_in"] = json!(sol(t.sol_in_raw));
    let n = gr.size.max(0) as usize;
    let k = t.coins.len();
    let what = match tier {
        "signed" => format!(
            "{} joined by a paper trail ({}), transactions signed together among it",
            plural(n, "wallet", "wallets"),
            gr.strength
        ),
        "paper_trail" => format!(
            "{} joined by a paper trail ({})",
            plural(n, "wallet", "wallets"),
            gr.strength
        ),
        _ => format!(
            "{} moving together ({}; coordination, not ownership)",
            plural(n, "wallet", "wallets"),
            gr.strength
        ),
    };
    let headline = if k == 0 {
        format!(
            "{what}; no two of them bought the same graduate early in the last {TAPE_DAYS} days read."
        )
    } else {
        format!(
            "{what}; at least two of them were among the early buyers of {} in the last {TAPE_DAYS} days read.",
            plural(k, "graduate", "graduates")
        )
    };
    let notes = g.notes();
    Ok(json!({
        "format": FORMAT,
        "kind": "group",
        "group": v,
        "members_info": members_info(&gr, &t, &roles, true),
        "coins": coins,
        "behaviour": g.behaviour_json(),
        "internal": g.internal,
        "run": serve::run_json(&run),
        "words": {"headline": headline, "notes": notes},
        "coverage": {"words": format!("From graduates' early windows the brain read in the last {TAPE_DAYS} days (each pool's first minutes and each bonding curve's last minutes); trading outside them isn't seen.")},
        "sources": ["solana"],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(pairs: &[(&str, &str)]) -> Result<ScanQ, String> {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        ScanQ::parse(|k| m.get(k).cloned())
    }

    #[test]
    fn the_scanners_query_is_checked_and_defaults() {
        assert_eq!(q(&[]).unwrap(), ScanQ::default());
        let d = ScanQ::default();
        assert_eq!(
            (d.channel, d.min_size, d.sort, d.limit, d.offset),
            ("all", 2, "strength", 24, 0)
        );
        let x = q(&[
            ("channel", "coordination"),
            ("tier", "behaviour"),
            ("family", "timing"),
            ("min_size", "3"),
            ("sort", "coins"),
            ("limit", "500"),
            ("offset", "24"),
        ])
        .unwrap();
        assert_eq!(
            x,
            ScanQ {
                channel: "coordination",
                tier: Some("behaviour"),
                family: Some("timing"),
                min_size: 3,
                sort: "coins",
                limit: SCAN_MAX,
                offset: 24,
            }
        );
        assert_eq!(q(&[("min_size", "0"), ("limit", "0")]).unwrap().min_size, 2);
        assert_eq!(q(&[("limit", "0")]).unwrap().limit, 1);
        assert_eq!(
            q(&[("channel", " ")]).unwrap().channel,
            "all",
            "empty is unset"
        );
        for bad in [
            ("channel", "owners"),
            ("tier", "certain"),
            ("family", "<script>"),
            ("sort", "rank"),
            ("limit", "-1"),
            ("offset", "x"),
            ("offset", "100001"),
        ] {
            let e = q(&[bad]).unwrap_err();
            assert!(e.starts_with(bad.0), "{e}");
        }
        assert!(families().contains("timing") && families().contains("funding"));
        assert_eq!(
            x.echo()["family"],
            "timing",
            "the filters are echoed as asked"
        );
        assert_ne!(x.key(), ScanQ::default().key());
    }

    #[test]
    fn coins_together_need_two_members_and_medians_are_medians() {
        let at = Utc::now();
        let b = |w: &str, m: &str, s: f64, sol: i64| EarlyBuy {
            wallet: w.into(),
            mint: m.into(),
            symbol: Some("S".into()),
            graduated_at: at,
            buys: 1,
            sells: 0,
            sol_in_raw: sol,
            first_s: s,
        };
        let buys = vec![
            b("A", "m1", 30.0, 1_000_000_000),
            b("B", "m1", 10.0, 2_000_000_000),
            b("A", "m2", 50.0, 1_000_000_000),
            b("C", "m2", 5.0, 1_000_000_000),
            b("A", "m3", 1.0, 9_000_000_000),
        ];
        let idx = index(&buys);
        let t = together(&["A".into(), "B".into(), "A".into()], &idx);
        assert_eq!(t.coins.len(), 1, "m2 has one member here, m3 one");
        assert_eq!(t.coins[0].mint, "m1");
        assert_eq!(t.coins[0].members[0].wallet, "B", "earliest first");
        assert_eq!(t.sol_in_raw, 3_000_000_000);
        let t = together(&["A".into(), "B".into(), "C".into()], &idx);
        assert_eq!(t.coins.len(), 2);
        assert_eq!(t.by_member["A"].1.len(), 2);
        assert_eq!(median(&t.by_member["A"].1), Some(40.0));
        assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&[]), None);
        let gr = StoredGroup {
            gid: "g".into(),
            kind: "ownership".into(),
            strength: "strong".into(),
            size: 2,
            core: vec![],
            members: vec![],
            coins: vec![],
            types: vec![],
            families: vec![],
            robustness: 1.0,
            capped: false,
            facts: json!({}),
        };
        let k = |t: &str| vec![(t.to_string(), "strong".to_string(), "x".to_string())];
        assert_eq!(group_tier(&gr, &k("co_signed")), "signed");
        assert_eq!(group_tier(&gr, &k("funded")), "paper_trail");
        let co = StoredGroup {
            kind: "coordination".into(),
            ..gr
        };
        assert_eq!(group_tier(&co, &k("co_entry")), "behaviour");
    }
}
