//! What a coin's whole-life report reads (docs/ownership-2.md §7c), about
//! 1,000 credits a coin:
//!
//! 1. every trade of its pool of at least [`BIG_SHARE`] of the supply since
//!    graduation (`getTransfersByAddress` filtered by amount, 10 credits per
//!    100, at most [`BIG_PAGES`]), and those of the programs trading there for
//!    others ([`THROUGH`]), so a trade counts for the wallet that made it;
//! 2. its 20 largest accounts and their owners, and who put the coin into
//!    the stakes and locks among them ([`KEEPERS`]);
//! 3. for the wallets behind them and the largest traders ([`WALLETS`]):
//!    their transfers of the coin of at least [`MOVE_SHARE`];
//! 4. which programs own the addresses met (pools, stakes, locks);
//! 5. the first SOL of the holders and of wallets the coin was sent between
//!    ([`FUNDINGS`]; kept for good, never read twice), and whether a source
//!    several share acts for many people;
//! 6. what the five questions need (`look`);
//! 7. what the map's other wallets hold now;
//! 8. the transactions the findings and links rest on, decoded by the brain
//!    itself: a transfer its own decode doesn't show is dropped and the
//!    analysis made again.
//!
//! The first two must succeed; any other read that fails is counted and said.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;

use serde_json::{Value, json};

use super::look;
use super::model::{self, BIG_SHARE, Inputs, Life1, MOVE_SHARE, Named};
use super::signals::Launch;
use crate::community::forensics::paths::{self, Flow, SOL_MINT, off_curve};
use crate::community::ownership::labels::{self, OwnerAccount};
use crate::community::ownership::model::{SERVICE_SPAN_S, SERVICE_TXS};

pub const BIG_PAGES: usize = 20;
pub const WALLETS: usize = 60;
/// Trading programs read as well: how many, from how many large trades, and
/// pages of each.
pub const THROUGH: usize = 4;
pub const THROUGH_TRADES: usize = 4;
pub const THROUGH_PAGES: usize = 4;
/// Stakes and locks whose depositors are read.
pub const KEEPERS: usize = 6;
pub const FUNDINGS: usize = 60;
pub const BALANCES: usize = 80;
pub const DECODES: usize = 150;
/// Accounts one `getMultipleAccounts` may name.
const PER_CALL: usize = 100;

/// Where the answers come from: inside the day's credits in the brain, a
/// script in tests.
pub trait Ask: Send {
    /// A call's `result`, or `None` (failed, or out of credits).
    fn ask(
        &mut self,
        method: &'static str,
        params: Value,
    ) -> impl Future<Output = Option<Value>> + Send;
    /// Out of credits (or the node is down): nothing more will be answered.
    fn stopped(&self) -> bool;
    /// A wallet's first SOL as kept: `Some(None)` when it was read and none
    /// was found.
    fn kept(&mut self, _w: &str) -> impl Future<Output = Option<Option<Flow>>> + Send {
        async { None }
    }
    /// What the brain has seen a wallet launch; `None`: not looked up.
    fn launches(&mut self, _w: &str) -> impl Future<Output = Option<Vec<Launch>>> + Send {
        async { None }
    }
    /// How many graduates each of these wallets created, where any.
    fn creators(&mut self, _ws: &[String]) -> impl Future<Output = BTreeMap<String, usize>> + Send {
        async { BTreeMap::new() }
    }
    fn keep(
        &mut self,
        _w: &str,
        _rows: &[Flow],
        _first: Option<&Flow>,
        _more: bool,
    ) -> impl Future<Output = ()> + Send {
        async {}
    }
}

/// The coin to read.
#[derive(Clone, Debug)]
pub struct Coin {
    pub mint: String,
    pub symbol: Option<String>,
    pub pool: String,
    pub project: BTreeMap<String, String>,
    /// The powers and fees its last report found, and when.
    pub before: Option<(i64, Value)>,
}

/// The coin's report, or why there is none.
pub async fn build<A: Ask>(a: &mut A, c: &Coin) -> Result<Life1, String> {
    let gone = |what: &str| format!("{what} couldn't be read");
    let s = a
        .ask("getTokenSupply", json!([c.mint]))
        .await
        .ok_or_else(|| gone("the supply"))?;
    let supply: u64 = s["value"]["amount"]
        .as_str()
        .and_then(|x| x.parse().ok())
        .filter(|n| *n > 0)
        .ok_or_else(|| gone("the supply"))?;
    let mut x = Inputs {
        mint: c.mint.clone(),
        symbol: c.symbol.clone(),
        supply,
        decimals: s["value"]["decimals"].as_u64().unwrap_or(6) as u8,
        pool: c.pool.clone(),
        project: c.project.clone(),
        ..Default::default()
    };
    // 1. The large trades, oldest first.
    let min = |share: f64| ((supply as f64 * share) as u64).max(1);
    let mut token = Value::Null;
    for page in 0..BIG_PAGES {
        let mut p = json!({"mint": c.mint, "limit": 100, "sortOrder": "asc",
                           "filters": {"amount": {"gte": min(BIG_SHARE)}}});
        if !token.is_null() {
            p["paginationToken"] = token.clone();
        }
        let Some(r) = a.ask("getTransfersByAddress", json!([c.pool, p])).await else {
            if page == 0 {
                return Err(gone("the coin's trades"));
            }
            x.big_more = true;
            break;
        };
        x.big.extend(Flow::all(&r));
        token = r["paginationToken"].clone();
        if token.is_null() {
            break;
        }
        x.big_more = page + 1 == BIG_PAGES;
    }
    // 2. The largest accounts and who owns them.
    let l = a
        .ask("getTokenLargestAccounts", json!([c.mint]))
        .await
        .ok_or_else(|| gone("the largest accounts"))?;
    let accounts: Vec<(String, u64)> = l["value"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            Some((
                v["address"].as_str()?.to_string(),
                v["amount"].as_str()?.parse().ok()?,
            ))
        })
        .collect();
    let names: Vec<&String> = accounts.iter().map(|(k, _)| k).collect();
    let o = a
        .ask(
            "getMultipleAccounts",
            json!([names, {"encoding": "jsonParsed"}]),
        )
        .await
        .ok_or_else(|| gone("the largest accounts' owners"))?;
    let mut held: BTreeMap<String, u64> = BTreeMap::new();
    for (i, (_, n)) in accounts.iter().enumerate() {
        if let Some(w) = o["value"][i]["data"]["parsed"]["info"]["owner"].as_str()
            && *n > 0
        {
            *held.entry(w.to_string()).or_default() += n;
        }
    }
    x.holders = held.into_iter().collect();
    x.holders.sort_by(|p, q| q.1.cmp(&p.1).then(p.0.cmp(&q.0)));

    // Programs that trade for others (an aggregator's vault): their own large
    // transfers say whose trades those were.
    let mut through: BTreeMap<String, usize> = BTreeMap::new();
    for w in x.big.iter().flat_map(|f| [&f.from, &f.to]) {
        if *w != c.pool && off_curve(w) {
            *through.entry(w.clone()).or_default() += 1;
        }
    }
    let mut through: Vec<(String, usize)> = through
        .into_iter()
        .filter(|(_, n)| *n >= THROUGH_TRADES)
        .collect();
    through.sort_by(|p, q| q.1.cmp(&p.1).then(p.0.cmp(&q.0)));
    for (v, _) in through.into_iter().take(THROUGH) {
        let mut token = Value::Null;
        for _ in 0..THROUGH_PAGES {
            let mut p = json!({"mint": c.mint, "limit": 100, "sortOrder": "asc",
                               "filters": {"amount": {"gte": min(BIG_SHARE)}}});
            if !token.is_null() {
                p["paginationToken"] = token.clone();
            }
            let Some(r) = a.ask("getTransfersByAddress", json!([v, p])).await else {
                x.unread += 1;
                break;
            };
            x.big.extend(
                Flow::all(&r)
                    .into_iter()
                    .filter(|f| f.from != c.pool && f.to != c.pool),
            );
            token = r["paginationToken"].clone();
            if token.is_null() {
                break;
            }
        }
    }
    // 3. The wallets that matter: holders, then the largest traders.
    let mut traded: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    for f in &x.big {
        traded.entry(&f.to).or_default().0 += f.amount;
        traded.entry(&f.from).or_default().1 += f.amount;
    }
    let mut traders: Vec<(String, u64)> = traded
        .into_iter()
        .filter(|(w, _)| *w != c.pool && !w.is_empty())
        .map(|(w, (b, s))| (w.to_string(), b.max(s)))
        .collect();
    traders.sort_by(|p, q| q.1.cmp(&p.1).then(p.0.cmp(&q.0)));
    x.big
        .sort_by(|p, q| (p.at, p.slot, &p.sig).cmp(&(q.at, q.slot, &q.sig)));
    let mut seen: BTreeSet<String> = x.holders.iter().map(|(w, _)| w.clone()).collect();
    seen.extend(traders.iter().map(|(w, _)| w.clone()));
    let mut classified = BTreeSet::new();
    classify(a, &mut x, &seen, &mut classified).await;
    let person = |x: &Inputs, w: &str| x.person(w);
    // Who put the coin into a stake or a lock: still theirs, though none of
    // it shows among the holders.
    let keepers: BTreeSet<String> = x
        .named
        .iter()
        .filter(|(_, n)| n.kind == "locker")
        .map(|(w, _)| w.clone())
        .chain(x.project.keys().filter(|w| off_curve(w)).cloned())
        .take(KEEPERS)
        .collect();
    let mut put: BTreeMap<String, u64> = BTreeMap::new();
    for k in &keepers {
        let p = json!({"mint": c.mint, "limit": 100, "sortOrder": "desc",
                       "filters": {"amount": {"gte": min(MOVE_SHARE)}}});
        match a.ask("getTransfersByAddress", json!([k, p])).await {
            Some(r) => {
                let rows = Flow::all(&r);
                for f in rows.iter().filter(|f| f.to == *k) {
                    *put.entry(f.from.clone()).or_default() += f.amount;
                }
                x.moves
                    .insert(k.clone(), (rows, !r["paginationToken"].is_null()));
            }
            None => x.unread += 1,
        }
    }
    let mut depositors: Vec<(String, u64)> = put.into_iter().collect();
    depositors.sort_by(|p, q| q.1.cmp(&p.1).then(p.0.cmp(&q.0)));
    let mut ws: Vec<String> = vec![];
    for (w, _) in x.holders.iter().chain(&depositors).chain(&traders) {
        if ws.len() < WALLETS && person(&x, w) && !ws.contains(w) {
            ws.push(w.clone());
        }
    }
    for w in &ws {
        if a.stopped() {
            break;
        }
        let p = json!({"mint": c.mint, "limit": 100, "sortOrder": "asc",
                       "filters": {"amount": {"gte": min(MOVE_SHARE)}}});
        match a.ask("getTransfersByAddress", json!([w, p])).await {
            Some(r) => {
                let more = !r["paginationToken"].is_null();
                x.moves.insert(w.clone(), (Flow::all(&r), more));
            }
            None => x.unread += 1,
        }
    }
    // 4. What the addresses they dealt with are.
    let mut met: BTreeSet<String> = BTreeSet::new();
    for (v, _) in x.moves.values() {
        met.extend(v.iter().flat_map(|f| [f.from.clone(), f.to.clone()]));
    }
    classify(a, &mut x, &met, &mut classified).await;

    // 5. First SOL: holders, then wallets the coin was sent between.
    let mut want: Vec<String> = x
        .holders
        .iter()
        .chain(&depositors)
        .map(|(w, _)| w.clone())
        .filter(|w| person(&x, w))
        .collect();
    let mut sent: Vec<&Flow> = x
        .moves
        .iter()
        .filter(|(_, (_, more))| !more)
        .flat_map(|(_, (v, _))| v)
        .filter(|f| person(&x, &f.from) && person(&x, &f.to))
        .collect();
    sent.sort_by(|p, q| q.amount.cmp(&p.amount).then(p.sig.cmp(&q.sig)));
    for w in sent.iter().flat_map(|f| [&f.from, &f.to]) {
        if !want.contains(w) {
            want.push(w.clone());
        }
    }
    want.truncate(FUNDINGS);
    for w in &want {
        if let Some(f) = a.kept(w).await {
            if let Some(f) = f {
                x.first.insert(w.clone(), f);
            }
            continue;
        }
        if a.stopped() {
            x.unread += 1;
            continue;
        }
        let p = json!({"direction": "in", "mint": SOL_MINT, "sortOrder": "asc", "limit": 10});
        match a.ask("getTransfersByAddress", json!([w, p])).await {
            Some(r) => {
                let rows = Flow::all(&r);
                let first = paths::first_funding(w, &rows).cloned();
                a.keep(w, &rows, first.as_ref(), !r["paginationToken"].is_null())
                    .await;
                if let Some(f) = first {
                    x.first.insert(w.clone(), f);
                }
            }
            None => x.unread += 1,
        }
    }
    let mut shared: BTreeMap<String, usize> = BTreeMap::new();
    for f in x.first.values() {
        *shared.entry(f.from.clone()).or_default() += 1;
    }
    let sources: BTreeSet<String> = shared.keys().cloned().collect();
    classify(a, &mut x, &sources, &mut classified).await;
    for (w, n) in shared {
        if n < 2 || !person(&x, &w) {
            continue;
        }
        // A source several share must be someone's wallet, not a service:
        // unread counts as a service, so nothing is linked through it.
        if busy(a, &mut x, &w).await {
            x.services.insert(w);
        }
    }
    // 6. The five questions.
    look::look(a, c, &mut x, &mut classified).await;
    // 7. What the map's other wallets hold now.
    let first = model::analyse(&x);
    let others: Vec<String> = first.doc["wallets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|w| w["now_pct"].is_null())
        .filter_map(|w| w["wallet"].as_str().map(String::from))
        .take(BALANCES)
        .collect();
    for w in others {
        if a.stopped() {
            break;
        }
        let p = json!([w, {"mint": c.mint}, {"encoding": "jsonParsed"}]);
        match a.ask("getTokenAccountsByOwner", p).await {
            Some(r) => {
                let n = r["value"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| {
                        v["account"]["data"]["parsed"]["info"]["tokenAmount"]["amount"]
                            .as_str()?
                            .parse::<u64>()
                            .ok()
                    })
                    .sum();
                x.balances.insert(w, n);
            }
            None => x.unread += 1,
        }
    }
    // 8. The brain's own decode of what everything rests on. Dropping a
    // transfer can bring up another: twice is enough, and nothing refuted
    // is ever shown.
    let mut left = DECODES;
    let mut out = model::analyse(&x);
    for _ in 0..3 {
        let sigs: Vec<String> = out
            .sigs()
            .into_iter()
            .filter(|s| !x.checked.contains_key(s))
            .take(left)
            .collect();
        if sigs.is_empty() {
            break;
        }
        for s in sigs {
            if a.stopped() {
                break;
            }
            left -= 1;
            let p = json!([s, {"encoding": "json", "commitment": "confirmed",
                               "maxSupportedTransactionVersion": mb_types::MAX_TX_VERSION}]);
            match a.ask("getTransaction", p).await {
                Some(r) if !r.is_null() => {
                    let d = paths::decode(&r);
                    let ok = model::flows_of(&x, &s).all(|f| shows(&d, f, &x));
                    x.checked.insert(s, ok);
                }
                _ => x.unread += 1,
            }
        }
        out = model::analyse(&x);
    }
    Ok(out)
}

/// Whether a wallet acts for many people: a service's pace of transactions,
/// and unread counts as one, so nothing is linked through it.
pub(super) async fn busy<A: Ask>(a: &mut A, x: &mut Inputs, w: &str) -> bool {
    match a
        .ask(
            "getSignaturesForAddress",
            json!([w, {"limit": SERVICE_TXS}]),
        )
        .await
    {
        Some(r) => {
            let v = r.as_array().cloned().unwrap_or_default();
            let t = |i: usize| v.get(i).and_then(|s| s["blockTime"].as_i64()).unwrap_or(0);
            v.len() >= SERVICE_TXS && t(0) - t(v.len() - 1) < SERVICE_SPAN_S * 24
        }
        None => {
            x.unread += 1;
            true
        }
    }
}

/// Whether the decode shows a transfer. A pool's side of a trade is its
/// vault's change under the pool's own address, so a trade is checked on the
/// wallet's side; between wallets both sides must show.
fn shows(d: &paths::Checked, f: &Flow, x: &Inputs) -> bool {
    if f.sol() || (f.from != x.pool && f.to != x.pool) {
        return d.shows(f);
    }
    let w = if f.from == x.pool { &f.to } else { &f.from };
    let delta = d
        .deltas
        .get(&(w.clone(), f.mint.clone()))
        .copied()
        .unwrap_or(0);
    d.ok && (delta != 0 || d.signers.contains(w))
}

/// Which program owns each address not looked at yet, named when it isn't a
/// wallet. An address that couldn't be read keeps only what its own form
/// says (off the curve: a program's).
pub(super) async fn classify<A: Ask>(
    a: &mut A,
    x: &mut Inputs,
    who: &BTreeSet<String>,
    done: &mut BTreeSet<String>,
) {
    let new: Vec<String> = who
        .iter()
        .filter(|w| !w.is_empty() && !done.contains(*w))
        .cloned()
        .collect();
    for part in new.chunks(PER_CALL) {
        if a.stopped() {
            return;
        }
        let r = a
            .ask(
                "getMultipleAccounts",
                json!([part, {"encoding": "base64", "dataSlice": {"offset": 0, "length": 0}}]),
            )
            .await;
        let Some(r) = r else {
            x.unread += 1;
            continue;
        };
        for (i, w) in part.iter().enumerate() {
            done.insert(w.clone());
            let v = &r["value"][i];
            let acct = v["owner"].as_str().map(|p| OwnerAccount {
                program: p.to_string(),
                executable: v["executable"].as_bool().unwrap_or(false),
            });
            if let Some(p) = acct.as_ref().filter(|p| !p.executable) {
                x.programs.insert(w.clone(), p.program.clone());
            }
            if let Some(l) = labels::label(w, acct.as_ref(), None, Some(&x.pool)) {
                x.named.insert(
                    w.clone(),
                    Named {
                        kind: l.kind.to_string(),
                        name: l.name.to_string(),
                    },
                );
            }
        }
    }
    // The project's own pools are stakes, whatever program runs them.
    for (w, name) in x.project.clone() {
        if x.named.contains_key(&w) {
            x.named.insert(
                w,
                Named {
                    kind: "locker".into(),
                    name,
                },
            );
        }
    }
}
