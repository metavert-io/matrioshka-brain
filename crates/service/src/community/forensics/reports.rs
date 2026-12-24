//! The reports' bubble maps (docs/ownership-2.md §7b): which early buyers a
//! map shows ([`shown`], the coin answer's rule too), who is joined to whom
//! among them ([`clusters`]), and the strip of recent reports ([`list`]).
//!
//! Counted once per run by the run job ([`store_run`], from the links it
//! has in memory and one read of the newest coins' swaps) into
//! `community_forensics_run_coins`, so a request reads at most
//! [`REPORTS_MAX`] small rows. Each report is stored twice: with every link
//! of the run, and with paper trails only (the wallets chosen, ordered and
//! counted as if no behavioural link existed), which is what a caller who
//! doesn't see coordination before its validation gets: nothing in it tells
//! a hidden link exists.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{TimeZone, Utc};
use mb_store::community_forensics::{self as store, LinkRow, RunCoin};
use serde_json::{Value, json};

use super::FORMAT;
use super::scan::symbol;
use super::serve::{Gate, sol};
use super::tape::Coin;

/// Early buyers a map shows at most.
pub const BUYERS_SHOWN: usize = 200;
/// Of those, the most SOL in whoever they are linked to; the rest go first
/// to buyers with a link to another buyer of the coin.
pub const BUYERS_BY_SOL: usize = 110;
/// Reports listed by default and at most (and kept per run).
pub const REPORTS_LIMIT: usize = 24;
pub const REPORTS_MAX: usize = 60;
/// Newest read coins looked at per run for them (some have too few buyers).
const CANDIDATES: i64 = 120;
/// Fewer early buyers than this make no map.
pub const MIN_BUYERS: usize = 5;
/// Bubbles in a report's thumbnail.
pub const BUBBLES: usize = 48;
/// The coin the page opens on: chosen among this many newest reports, with
/// at least this many wallets in clusters in each view; past the cap more
/// wallets don't count, so the newest of the rich maps wins.
const FEATURED_AMONG: usize = 24;
const FEATURED_MIN: i64 = 8;
const FEATURED_CAP: i64 = 30;

/// Which of a coin's early buyers a map shows, as indexes in the order
/// given (the most SOL in first): the first [`BUYERS_BY_SOL`], then buyers
/// `linked` to another buyer of the coin, then whoever comes next, up to
/// [`BUYERS_SHOWN`].
pub fn shown<'a>(wallets: &[&'a str], linked: &HashSet<&'a str>) -> Vec<usize> {
    let n = wallets.len();
    if n <= BUYERS_SHOWN {
        return (0..n).collect();
    }
    let mut pick: Vec<usize> = (0..BUYERS_BY_SOL).collect();
    let (with, without): (Vec<usize>, Vec<usize>) =
        (BUYERS_BY_SOL..n).partition(|i| linked.contains(wallets[*i]));
    pick.extend(
        with.into_iter()
            .chain(without)
            .take(BUYERS_SHOWN - BUYERS_BY_SOL),
    );
    pick.sort_unstable();
    pick
}

/// The connected components of at least two among `wallets` through
/// `links` (indexes into them): each wallet's cluster (-1: none), numbered
/// from 0 by size, then by their smallest address; the wallets in one, and
/// how many there are.
pub fn clusters(wallets: &[&str], links: &[(usize, usize)]) -> (Vec<i64>, usize, usize) {
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let mut up: Vec<usize> = (0..wallets.len()).collect();
    for (a, b) in links {
        let (a, b) = (root(&mut up, *a), root(&mut up, *b));
        up[a] = b;
    }
    let mut sets: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..wallets.len() {
        let r = root(&mut up, i);
        sets.entry(r).or_default().push(i);
    }
    let mut sets: Vec<Vec<usize>> = sets.into_values().filter(|s| s.len() >= 2).collect();
    sets.sort_by_cached_key(|s| {
        let least = s.iter().map(|i| wallets[*i]).min().unwrap_or("");
        (std::cmp::Reverse(s.len()), least.to_string())
    });
    let mut of = vec![-1; wallets.len()];
    for (k, s) in sets.iter().enumerate() {
        for i in s {
            of[*i] = k as i64;
        }
    }
    (of, sets.iter().map(Vec::len).sum(), sets.len())
}

/// A link between two of a coin's early buyers (indexes), and whether it is
/// a paper trail.
type Pair = (usize, usize, bool);

/// A report's map in small, from the coin's early buyers (the most SOL in
/// first) and the run's links among them.
fn map(buyers: &[(&str, i64)], pairs: &[Pair], paper_only: bool) -> Value {
    let pairs: Vec<Pair> = pairs
        .iter()
        .copied()
        .filter(|p| p.2 || !paper_only)
        .collect();
    let wallets: Vec<&str> = buyers.iter().map(|b| b.0).collect();
    let linked: HashSet<&str> = pairs
        .iter()
        .flat_map(|p| [wallets[p.0], wallets[p.1]])
        .collect();
    let pick = shown(&wallets, &linked);
    let place: HashMap<usize, usize> = pick.iter().enumerate().map(|(k, i)| (*i, k)).collect();
    let names: Vec<&str> = pick.iter().map(|i| wallets[*i]).collect();
    let among = |paper: bool| -> Vec<(usize, usize)> {
        pairs
            .iter()
            .filter(|p| p.2 == paper)
            .filter_map(|p| Some((*place.get(&p.0)?, *place.get(&p.1)?)))
            .collect()
    };
    let (money, mw, mc) = clusters(&names, &among(true));
    let (together, tw, tc) = clusters(&names, &among(false));
    // Joined wallets first, the most SOL in first within each half.
    let mut order: Vec<usize> = (0..pick.len()).collect();
    order.sort_by_key(|k| (money[*k] < 0 && together[*k] < 0, *k));
    let bubbles: Vec<Value> = order
        .into_iter()
        .take(BUBBLES)
        .map(|k| json!([sol(buyers[pick[k]].1), money[k], together[k]]))
        .collect();
    json!({
        "money": {"wallets": mw, "clusters": mc},
        "together": if paper_only { Value::Null } else { json!({"wallets": tw, "clusters": tc}) },
        "bubbles": bubbles,
    })
}

/// Stores what run `run`'s reports show, and every coin it had on its
/// tape.
pub async fn store_run(
    pg: &sqlx::PgPool,
    run: i64,
    coins: &[Coin],
    links: &[LinkRow],
) -> anyhow::Result<()> {
    let at = |s: i64| Utc.timestamp_opt(s, 0).single().unwrap_or_default();
    let with_pool: Vec<String> = coins
        .iter()
        .filter(|c| c.pool_done)
        .map(|c| c.mint.clone())
        .collect();
    let newest = store::settled_coins(pg, &with_pool, CANDIDATES).await?;
    let since = coins
        .iter()
        .filter(|c| newest.contains(&c.mint))
        .map(|c| c.graduated_at)
        .min()
        .map(|s| at(s) - chrono::Duration::hours(2))
        .unwrap_or_default();
    let rows = store::early_buyers_of(pg, &newest, since).await?;
    let mut buyers: HashMap<&str, Vec<(&str, i64)>> = HashMap::new();
    for (mint, wallet, sol_in) in &rows {
        buyers.entry(mint).or_default().push((wallet, *sol_in));
    }
    let mut maps: HashMap<&str, (i32, Value, Value)> = HashMap::new();
    for mint in &newest {
        if maps.len() >= REPORTS_MAX {
            break;
        }
        let Some(b) = buyers.get(mint.as_str()).filter(|b| b.len() >= MIN_BUYERS) else {
            continue;
        };
        let index: HashMap<&str, usize> = b.iter().enumerate().map(|(i, x)| (x.0, i)).collect();
        let pairs: Vec<Pair> = links
            .iter()
            .filter_map(|l| {
                let (a, b) = (*index.get(l.a.as_str())?, *index.get(l.b.as_str())?);
                (a != b).then_some((a, b, l.channel == "ownership"))
            })
            .collect();
        maps.insert(
            mint,
            (b.len() as i32, map(b, &pairs, false), map(b, &pairs, true)),
        );
    }
    let rows: Vec<RunCoin> = coins
        .iter()
        .map(|c| {
            let m = maps.remove(c.mint.as_str());
            RunCoin {
                mint: c.mint.clone(),
                symbol: c.symbol.clone(),
                graduated_at: at(c.graduated_at),
                buyers: m.as_ref().map(|m| m.0),
                full_map: m.as_ref().map(|m| m.1.clone()),
                paper_map: m.map(|m| m.2),
            }
        })
        .collect();
    store::insert_run_coins(pg, run, &rows).await
}

/// A query's `limit`: whole, 1 to [`REPORTS_MAX`] (more is taken as that).
pub fn limit_of(v: Option<&str>) -> Result<usize, String> {
    match v.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(REPORTS_LIMIT),
        Some(v) => v
            .parse::<usize>()
            .map(|n| n.clamp(1, REPORTS_MAX))
            .map_err(|_| "limit is a whole number".into()),
    }
}

/// How good a coin is to open the page on: both views rich enough first,
/// then how rich the poorer one is, up to the cap.
fn score(map: &Value) -> (bool, i64) {
    let n = |k: &str| map[k]["wallets"].as_i64();
    let money = n("money").unwrap_or(0);
    let least = n("together").map_or(money, |t| t.min(money));
    if least >= FEATURED_MIN {
        (true, least.min(FEATURED_CAP))
    } else {
        // None may qualify: then the coin with the most to show at all.
        let most = money.max(n("together").unwrap_or(0));
        (false, most.min(FEATURED_CAP))
    }
}

/// The recent reports, newest graduated first, as this caller may see them
/// (`own`: MATRIOSHKA's mint, never listed), and the coin to open on.
/// `requests` is the caller's own and added by the route.
pub async fn list(pg: &sqlx::PgPool, limit: usize, g: &Gate, own: &str) -> anyhow::Result<Value> {
    let run = store::latest_run_with_coins(pg).await?;
    let rows = match run {
        Some(r) => store::run_reports(pg, r, REPORTS_MAX as i64).await?,
        None => vec![],
    };
    // Coordination only for who sees it before its validation: every link
    // of it then shows, so its counts tell nothing hidden.
    let full = g.internal || g.unvalidated;
    let rows: Vec<(RunCoin, Value)> = rows
        .into_iter()
        .filter(|r| r.mint != own)
        .filter_map(|mut r| {
            let m = if full {
                r.full_map.take()
            } else {
                r.paper_map.take()
            }?;
            Some((r, m))
        })
        .collect();
    let mut featured: Option<(&str, (bool, i64))> = None;
    for (r, m) in rows.iter().take(FEATURED_AMONG) {
        let s = score(m);
        // Newest first: an equal later one never replaces it.
        if featured.is_none_or(|f| s > f.1) {
            featured = Some((&r.mint, s));
        }
    }
    let items: Vec<Value> = rows
        .iter()
        .take(limit)
        .map(|(r, m)| {
            json!({
                "mint": r.mint, "symbol": symbol(r.symbol.as_deref()),
                "graduated_at": r.graduated_at, "buyers": r.buyers,
                "money": m["money"], "together": m["together"], "bubbles": m["bubbles"],
            })
        })
        .collect();
    let headline = match (run, items.len()) {
        (None, _) => {
            "Wallet Forensics hasn't stored any reports yet: they appear after its next run."
                .to_string()
        }
        (Some(_), 0) => "No recent graduate has been read with enough buyers to draw yet.".into(),
        (Some(_), 1) => "The one recent graduate whose early trading has been read.".into(),
        (Some(_), n) => {
            format!("The {n} newest graduates whose early trading has been read.")
        }
    };
    Ok(json!({
        "format": FORMAT,
        "kind": "reports",
        "featured": featured.map(|f| f.0),
        "items": items,
        "words": {"headline": headline, "notes": g.notes()},
        "sources": ["solana"],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_coins_linked_buyers_are_shown() {
        let names: Vec<String> = (0..1000).map(|i| format!("w{i:04}")).collect();
        let ws: Vec<&str> = names.iter().map(String::as_str).collect();
        let none = shown(&ws, &HashSet::new());
        assert_eq!(none, (0..200).collect::<Vec<_>>());
        // 100 linked far down: the first 90 of them.
        let linked: HashSet<&str> = ws[600..700].iter().copied().collect();
        let got = shown(&ws, &linked);
        assert_eq!(got.len(), BUYERS_SHOWN);
        assert_eq!(got[..110], (0..110).collect::<Vec<_>>());
        assert_eq!(got[110..], (600..690).collect::<Vec<_>>());
        // Ten linked: the room left goes by SOL.
        let linked: HashSet<&str> = ws[600..610].iter().copied().collect();
        let got = shown(&ws, &linked);
        assert_eq!(got[..190], (0..190).collect::<Vec<_>>());
        assert_eq!(got[190..], (600..610).collect::<Vec<_>>());
        assert_eq!(shown(&ws[..150], &linked).len(), 150);
    }

    #[test]
    fn clusters_are_numbered_by_size_then_address() {
        let ws = ["e", "d", "c", "b", "a", "z", "y"];
        let (of, n, k) = clusters(&ws, &[(0, 1), (3, 4), (5, 6), (6, 2), (0, 1)]);
        // {z, y, c} is the largest; then {b, a} before {e, d}.
        assert_eq!(of, vec![2, 2, 0, 1, 1, 0, 0]);
        assert_eq!((n, k), (7, 3));
        assert_eq!(clusters(&ws, &[]), (vec![-1; 7], 0, 0));
    }

    #[test]
    fn a_paper_map_says_nothing_of_hidden_links() {
        let names: Vec<String> = (0..260).map(|i| format!("w{i:03}")).collect();
        let b: Vec<(&str, i64)> = names
            .iter()
            .enumerate()
            .map(|(i, w)| (w.as_str(), (1000 - i as i64) * 1_000_000_000))
            .collect();
        let hidden = [(3, 4, false), (250, 251, false)];
        let trail = (100, 240, true);
        let mut all = hidden.to_vec();
        all.push(trail);
        let full = map(&b, &all, false);
        assert_eq!(full["money"], json!({"wallets": 2, "clusters": 1}));
        assert_eq!(full["together"], json!({"wallets": 4, "clusters": 2}));
        let first = full["bubbles"][0].clone();
        assert_eq!(first, json!([997.0, -1, 0]), "joined wallets lead");
        assert_eq!(full["bubbles"].as_array().unwrap().len(), BUBBLES);
        let paper = map(&b, &all, true);
        assert_eq!(paper, map(&b, &[trail], true));
        assert_eq!(paper["together"], Value::Null);
        assert_eq!(paper["bubbles"][0], json!([900.0, 0, -1]));
        assert_eq!(paper["bubbles"][2], json!([1000.0, -1, -1]));
    }

    #[test]
    fn the_page_opens_on_a_coin_rich_in_both_views() {
        let m = |a: i64, b: Option<i64>| json!({"money": {"wallets": a}, "together": b.map(|b| json!({"wallets": b}))});
        assert!(score(&m(9, Some(8))) > score(&m(90, Some(7))));
        assert!(score(&m(20, Some(12))) > score(&m(90, Some(9))));
        assert_eq!(score(&m(31, Some(60))), score(&m(200, Some(200))), "capped");
        assert!(score(&m(12, None)) > score(&m(9, None)));
        assert!(score(&m(3, Some(0))) > score(&m(0, Some(0))));
    }

    #[test]
    fn the_limit_is_checked() {
        assert_eq!(limit_of(None), Ok(24));
        assert_eq!(limit_of(Some("0")), Ok(1));
        assert_eq!(limit_of(Some("500")), Ok(60));
        assert!(limit_of(Some("x")).unwrap_err().starts_with("limit"));
    }
}
