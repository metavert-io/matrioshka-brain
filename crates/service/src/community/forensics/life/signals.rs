//! Five questions every report answers (docs/ownership-2.md §7e): how much
//! of the trading goes round in circles, what the creator can still do and
//! who gets its fees, whether the first buyers were paid by the creator,
//! whether the pool can be emptied, and what else the creator launched.
//! Worked out from what `look` read: no reads, no clock.
//!
//! Each answer is a fact with its numbers, its wallets, its transactions and
//! what else could explain it. `state`: `clear` (nothing to point at),
//! `note` (something a trader would want to see) or `unread` (missing, never
//! "clear"). The thresholds below are ours, not from the literature.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::model::{day, pct_words, span};
use crate::community::forensics::paths::Flow;
use crate::community::forensics::short;
use crate::community::live;
use crate::community::substance::chain::Fees;

/// A round trip: bought, then sold again within this many seconds, the
/// amounts within this share of each other; this many of them, one after
/// another, inside this long.
pub const LOOP_WITHIN_S: i64 = 60;
pub const LOOP_EQUAL: f64 = 0.01;
pub const LOOP_TIMES: usize = 5;
pub const LOOP_SPAN_S: i64 = 900;
/// From this share of the trading, it is pointed at.
pub const LOOP_NOTE: f64 = 5.0;
/// The first buyers: bought within this many slots of the coin's creation
/// (about 8 seconds).
pub const FIRST_SLOTS: i64 = 20;
/// A creator who bought this much of the supply (percent) then is pointed at.
pub const CREATOR_NOTE: f64 = 10.0;
/// A payment counts from this much, within this long before the buy.
pub const PAID_LAMPORTS: u64 = 10_000_000;
pub const PAID_WITHIN_S: i64 = 86_400;
/// Money between creators counts from this much.
pub const CREATOR_LAMPORTS: u64 = 100_000_000;
/// Creators with this many graduates in 30 days are pointed at; from
/// `SERVICE_GRADUATES` on, a wallet may be a launch service.
pub const MANY_COINS: usize = 3;
pub const SERVICE_GRADUATES: usize = crate::community::fast::creators::SERVICE_GRADUATES;
/// Liquidity taken out: this share of the pool's SOL within this long.
pub const OUT_SHARE: f64 = 20.0;
pub const OUT_WITHIN_S: i64 = 300;
const TXS: usize = 8;

/// One trade in a pool, as the round-trip rule needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct Trade {
    pub wallet: String,
    pub buy: bool,
    pub amount: u64,
    pub at: i64,
    pub sig: String,
}

/// A liquidity change: the pool's SOL and coins both moved the same way in
/// one transaction that touched its liquidity shares.
#[derive(Clone, Debug, PartialEq)]
pub struct Liquidity {
    pub sig: String,
    pub at: i64,
    /// Into the pool (positive) or out of it.
    pub lamports: i128,
    /// The pool's SOL before.
    pub before: u64,
    pub by: String,
}

/// A stake or a lock holding the coin.
#[derive(Clone, Debug, PartialEq)]
pub struct Lock {
    pub address: String,
    pub name: String,
    pub pct: f64,
    /// Who may replace its program: `None` not read, `Some(None)` no one.
    pub authority: Option<Option<String>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Creation {
    pub sig: String,
    pub slot: i64,
    pub at: i64,
    /// Paid for and signed the transaction that created the coin.
    pub by: String,
}

/// A coin a wallet created that the brain saw graduate.
#[derive(Clone, Debug, PartialEq)]
pub struct Launch {
    pub mint: String,
    pub symbol: Option<String>,
    pub at: i64,
}

/// What `look` read. `None`: not read.
#[derive(Clone, Debug, Default)]
pub struct Look {
    /// The pool's latest trades (coin transfers in and out of it), complete
    /// between the first and the last.
    pub latest: Option<Vec<Trade>>,
    /// The mint account, parsed.
    pub mint: Option<Value>,
    /// The fee split; `Some(None)`: the coin has none.
    pub fees: Option<Option<Fees>>,
    /// Who PumpSwap pays the creator fee to.
    pub coin_creator: Option<String>,
    pub creation: Option<Creation>,
    /// The first coins to leave the bonding curve (and come back).
    pub first: Option<Vec<Flow>>,
    /// SOL the creating wallet sent in the day before, and what it got.
    pub paid_out: Option<Vec<Flow>>,
    pub paid_in: Option<Vec<Flow>>,
    /// SOL the largest first buyers got before they bought.
    pub buyers_in: BTreeMap<String, Vec<Flow>>,
    /// Payers that act for many people.
    pub services: BTreeSet<String>,
    /// Liquidity shares ever made and those that still exist.
    pub lp: Option<(u64, u64)>,
    pub lp_moves: Option<Vec<Liquidity>>,
    pub lp_more: bool,
    pub locks: Vec<Lock>,
    /// More payments than were read in the day before.
    pub paid_more: bool,
    /// Wallets the brain's own decode doesn't show making their trades.
    pub doubted: BTreeSet<String>,
    /// What the creator launched; and how many graduates other wallets that
    /// dealt with it created.
    pub launches: Option<Vec<Launch>>,
    pub creators: BTreeMap<String, usize>,
    /// The powers an earlier report found, and when.
    pub before: Option<(i64, Value)>,
}

/// One answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Signal {
    pub key: &'static str,
    pub title: &'static str,
    pub value: String,
    pub state: &'static str,
    pub words: String,
    pub facts: Vec<(String, String)>,
    pub alternative: &'static str,
    pub wallets: Vec<String>,
    pub txs: Vec<String>,
    pub data: Value,
}

impl Signal {
    pub fn json(&self) -> Value {
        json!({"key": self.key, "title": self.title, "value": self.value, "state": self.state,
               "words": self.words, "alternative": self.alternative,
               "facts": self.facts.iter().map(|(l, v)| json!({"label": l, "value": v})).collect::<Vec<_>>(),
               "wallets": self.wallets, "txs": self.txs, "data": self.data})
    }

    fn unread(key: &'static str, title: &'static str) -> Signal {
        Signal {
            key,
            title,
            value: "Not read".into(),
            state: "unread",
            words: "This couldn’t be read from Solana this time. It’s missing, not clear.".into(),
            facts: vec![],
            alternative: "",
            wallets: vec![],
            txs: vec![],
            data: Value::Null,
        }
    }
}

fn sol(l: u64) -> String {
    let s = l as f64 / 1e9;
    if s >= 100.0 {
        format!("{s:.0} SOL")
    } else if s >= 1.0 {
        format!("{s:.1} SOL")
    } else {
        format!("{s:.2} SOL")
    }
}

fn count(n: usize, w: &str) -> String {
    format!("{n} {w}{}", if n == 1 { "" } else { "s" })
}

fn some_of(txs: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for t in txs {
        if !out.contains(&t) && out.len() < TXS {
            out.push(t);
        }
    }
    out
}

// ---- 1. trading in circles ----

/// A wallet's round trips: (bought and sold back, transactions), the ones in
/// a single transaction counted apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loops {
    pub times: usize,
    pub at_once: usize,
    /// Both sides, raw.
    pub amount: u128,
    pub txs: Vec<String>,
}

fn equal(a: u64, b: u64) -> bool {
    a > 0 && (a as f64 - b as f64).abs() <= a as f64 * LOOP_EQUAL
}

/// Every wallet's round trips in `ts` (any order): in one transaction, any
/// number of them; one after another, only [`LOOP_TIMES`] or more inside
/// [`LOOP_SPAN_S`].
pub fn loops(ts: &[Trade]) -> BTreeMap<String, Loops> {
    let mut by: BTreeMap<&str, Vec<&Trade>> = BTreeMap::new();
    for t in ts {
        by.entry(&t.wallet).or_default().push(t);
    }
    let mut out = BTreeMap::new();
    for (w, mut v) in by {
        v.sort_by(|a, b| (a.at, &a.sig, !a.buy).cmp(&(b.at, &b.sig, !b.buy)));
        let mut used = vec![false; v.len()];
        let mut l = Loops::default();
        // Bought and sold back in the same transaction.
        for i in 0..v.len() {
            if used[i] {
                continue;
            }
            if let Some(j) = (i + 1..v.len())
                .take_while(|j| v[*j].sig == v[i].sig)
                .find(|j| !used[*j] && v[*j].buy != v[i].buy && v[*j].amount == v[i].amount)
            {
                (used[i], used[j]) = (true, true);
                l.at_once += 1;
                l.amount += 2 * v[i].amount as u128;
                l.txs.push(v[i].sig.clone());
            }
        }
        // One after another: each buy with the first later sale like it.
        let mut trips: Vec<(usize, usize)> = vec![];
        for i in 0..v.len() {
            if used[i] || !v[i].buy {
                continue;
            }
            let j = (i + 1..v.len())
                .take_while(|j| v[*j].at - v[i].at <= LOOP_WITHIN_S)
                .find(|j| !used[*j] && !v[*j].buy && equal(v[i].amount, v[*j].amount));
            // Never overlapping the trip before.
            let after = trips.last().is_none_or(|(_, e)| i > *e);
            if let Some(j) = j.filter(|_| after) {
                (used[i], used[j]) = (true, true);
                trips.push((i, j));
            }
        }
        let mut keep = vec![false; trips.len()];
        for a in 0..trips.len() {
            let b = a + LOOP_TIMES - 1;
            if b < trips.len() && v[trips[b].1].at - v[trips[a].0].at <= LOOP_SPAN_S {
                keep[a..=b].fill(true);
            }
        }
        for (k, (i, j)) in trips.iter().enumerate() {
            if keep[k] {
                l.times += 1;
                l.amount += v[*i].amount as u128 + v[*j].amount as u128;
                l.txs.push(v[*i].sig.clone());
                l.txs.push(v[*j].sig.clone());
            }
        }
        if l.times + l.at_once > 0 {
            out.insert(w.to_string(), l);
        }
    }
    out
}

/// `what`: the trades looked at, in words ("the pool's latest 1,000 trades").
/// `person`: whether an address is someone's wallet (a program's trades are
/// counted in the total only: whose they were isn't known).
pub fn volume(ts: Option<&[Trade]>, what: &str, person: impl Fn(&str) -> bool) -> Signal {
    let title = "Trading in circles";
    let Some(ts) = ts.filter(|t| !t.is_empty()) else {
        return Signal::unread("volume", title);
    };
    let all: u128 = ts.iter().map(|t| t.amount as u128).sum();
    let mut ls: Vec<(String, Loops)> = loops(ts).into_iter().filter(|(w, _)| person(w)).collect();
    ls.sort_by(|a, b| b.1.amount.cmp(&a.1.amount).then(a.0.cmp(&b.0)));
    let round: u128 = ls.iter().map(|(_, l)| l.amount).sum();
    let pct = round as f64 / all.max(1) as f64 * 100.0;
    let (from, to) = (
        ts.iter().map(|t| t.at).min().unwrap_or(0),
        ts.iter().map(|t| t.at).max().unwrap_or(0),
    );
    let words = if ls.is_empty() {
        format!(
            "No wallet bought and sold the same amount over and over in {what} ({}).",
            span(to - from)
        )
    } else {
        format!(
            "In {what} ({}), {} of the coins traded went round in circles: {} bought and sold the same amount again within a minute, over and over or in one transaction.",
            span(to - from),
            pct_words(pct),
            count(ls.len(), "wallet"),
        )
    };
    let mut facts = vec![(
        "Trades looked at".into(),
        format!("{} from {}", ts.len(), day(from)),
    )];
    for (w, l) in ls.iter().take(3) {
        facts.push((
            short(w),
            format!(
                "{}, {} of the trading",
                count(l.times + l.at_once, "round trip"),
                pct_words(l.amount as f64 / all.max(1) as f64 * 100.0)
            ),
        ));
    }
    Signal {
        key: "volume",
        title,
        value: if ls.is_empty() {
            "None seen".into()
        } else {
            format!("{} of trading", pct_words(pct))
        },
        state: if pct >= LOOP_NOTE { "note" } else { "clear" },
        words,
        facts,
        alternative: "Market makers and arbitrage bots also buy and sell the same amount quickly. It shows trading that changed no one’s holding, not why.",
        wallets: ls.iter().take(20).map(|(w, _)| w.clone()).collect(),
        txs: some_of(
            ls.iter()
                .take(4)
                .flat_map(|(_, l)| l.txs.iter().take(2).cloned()),
        ),
        data: json!({"pct": round3(pct), "wallets": ls.len(), "trades": ts.len(), "from": from, "to": to,
                     "round_trips": ls.iter().map(|(_, l)| l.times + l.at_once).sum::<usize>()}),
    }
}

fn round3(p: f64) -> f64 {
    (p * 1000.0).round() / 1000.0
}

// ---- 2. powers and fees ----

/// The token's switches that are still someone's, in words.
pub fn powers_of(mint: &Value) -> Option<Vec<&'static str>> {
    let m = live::mint_facts(mint)?;
    let blockers = m.sell_blockers?;
    let ext = |name: &str| {
        mint["data"]["parsed"]["info"]["extensions"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|x| x["extension"] == name)
            .map(|x| x["state"].clone())
    };
    let set = |v: &Value| v.as_str().is_some_and(|s| !s.is_empty());
    let mut out = vec![];
    if m.mint_authority {
        out.push("make more coins");
    }
    if m.freeze_authority {
        out.push("freeze anyone’s coins");
    }
    let has = |n: &str| blockers.iter().any(|b| b == n);
    if has("permanentDelegate") {
        out.push("take or burn anyone’s coins");
    }
    if ext("pausableConfig").is_some_and(|s| set(&s["authority"]) || s["paused"] == true) {
        out.push("pause all transfers");
    }
    if ext("transferHook").is_some_and(|s| set(&s["programId"]) || set(&s["authority"])) {
        out.push("run extra rules on every transfer");
    }
    if let Some(s) = ext("transferFeeConfig") {
        let bps = |k: &str| s[k]["transferFeeBasisPoints"].as_u64().unwrap_or(0);
        if set(&s["transferFeeConfigAuthority"]) {
            out.push("change the fee on every transfer");
        } else if bps("newerTransferFee") > 0 || bps("olderTransferFee") > 0 {
            out.push("charge a fee on every transfer");
        }
    }
    if has("nonTransferable") {
        out.push("stop the coin from being sent");
    }
    if has("defaultAccountState") {
        out.push("keep new wallets frozen");
    }
    if ext("tokenMetadata").is_some_and(|s| set(&s["updateAuthority"])) {
        out.push("change its name and picture");
    }
    Some(out)
}

pub fn powers(l: &Look) -> Signal {
    let title = "Creator’s powers and fees";
    let Some(ps) = l.mint.as_ref().and_then(powers_of) else {
        return Signal::unread("powers", title);
    };
    let mut words = if ps.is_empty() {
        "No one can make more coins, freeze wallets, or change the coin’s rules, name or picture."
            .to_string()
    } else {
        format!("Someone can still {}.", list(&ps))
    };
    let mut facts = vec![];
    let mut data = json!({"powers": ps, "recipients": Value::Null, "split_fixed": Value::Null});
    let mut wallets = vec![];
    match (&l.fees, &l.coin_creator) {
        (Some(Some(f)), _) => {
            let fixed = f.sharing.admin_revoked;
            words += &format!(
                " {}{}.",
                if f.shares.len() == 1 {
                    "All its creator fees go to one account".to_string()
                } else {
                    format!(
                        "Its creator fees are split between {}",
                        count(f.shares.len(), "account")
                    )
                },
                if !f.sharing.active {
                    ", though the split is paused"
                } else if fixed {
                    ", and that can’t be changed"
                } else {
                    ", and that can still be changed"
                }
            );
            for s in &f.shares {
                let who = match &s.github {
                    Some(g) => format!("GitHub account {}", g.user_id),
                    None => short(&s.account),
                };
                facts.push((
                    who,
                    format!(
                        "{} of the creator fees",
                        pct_words(f64::from(s.share_bps) / 100.0)
                    ),
                ));
                wallets.push(s.account.clone());
            }
            data["recipients"] = json!(
                f.shares
                    .iter()
                    .map(|s| json!({"account": s.account, "bps": s.share_bps}))
                    .collect::<Vec<_>>()
            );
            data["split_fixed"] = json!(fixed);
        }
        (Some(None), Some(c)) => {
            words += " All its creator fees go to one account.";
            facts.push((short(c), "100% of the creator fees".into()));
            wallets.push(c.clone());
            data["recipients"] = json!([{"account": c, "bps": 10_000}]);
        }
        (Some(None), None) => words += " It pays no creator fees.",
        (None, _) => words += " Who gets its creator fees couldn’t be read this time.",
    }
    let mut changed = false;
    if let Some((at, old)) = &l.before {
        for (k, what) in [
            ("powers", "The powers"),
            ("recipients", "Who gets the fees"),
        ] {
            if !old[k].is_null() && !data[k].is_null() && old[k] != data[k] {
                changed = true;
                words += &format!(" {what} changed since {}.", day(*at));
            }
        }
    }
    data["changed"] = json!(changed);
    Signal {
        key: "powers",
        title,
        value: match ps.len() {
            0 if changed => "Changed".into(),
            0 => "None left".into(),
            n => format!("{n} still open"),
        },
        state: if ps.is_empty() && !changed {
            "clear"
        } else {
            "note"
        },
        words,
        facts,
        alternative: "Many ordinary coins keep some of these, and fees often go to a team, a charity or an open-source project. A power is what someone could do, not what they did.",
        wallets,
        txs: vec![],
        data,
    }
}

fn list(ps: &[&str]) -> String {
    match ps {
        [] => String::new(),
        [a] => a.to_string(),
        [a @ .., z] => format!("{} and {z}", a.join(", ")),
    }
}

// ---- 3. the first buyers ----

/// One of the first buyers.
#[derive(Clone, Debug, PartialEq)]
pub struct First {
    pub wallet: String,
    pub amount: u64,
    /// Slots after the coin was created.
    pub slots: i64,
    pub at: i64,
    pub sig: String,
}

/// Who bought in the coin's first [`FIRST_SLOTS`] slots, the most first.
pub fn first_buyers(
    c: &Creation,
    flows: &[Flow],
    curve: &str,
    person: impl Fn(&str) -> bool,
) -> Vec<First> {
    let mut by: BTreeMap<&str, First> = BTreeMap::new();
    for f in flows {
        let slots = f.slot - c.slot;
        if f.from != curve || !(0..=FIRST_SLOTS).contains(&slots) || !person(&f.to) || f.amount == 0
        {
            continue;
        }
        let e = by.entry(&f.to).or_insert(First {
            wallet: f.to.clone(),
            amount: 0,
            slots,
            at: f.at,
            sig: f.sig.clone(),
        });
        e.amount += f.amount;
        if slots < e.slots {
            (e.slots, e.at, e.sig) = (slots, f.at, f.sig.clone());
        }
    }
    let mut v: Vec<First> = by.into_values().collect();
    v.sort_by(|a, b| b.amount.cmp(&a.amount).then(a.wallet.cmp(&b.wallet)));
    v
}

/// A payment that ties a first buyer to the creator.
#[derive(Clone, Debug, PartialEq)]
pub struct Paid {
    pub wallet: String,
    /// The creating wallet, or whoever paid both.
    pub by: String,
    pub creator: bool,
    pub flow: Flow,
}

/// First buyers the creating wallet paid beforehand, or that whoever paid
/// the creating wallet paid too (never a service or an exchange).
pub fn paid_first(l: &Look, buyers: &[First], person: impl Fn(&str) -> bool) -> Vec<Paid> {
    let Some(c) = &l.creation else { return vec![] };
    let before = |f: &Flow, t: i64| {
        f.sol() && f.amount >= PAID_LAMPORTS && f.at <= t && f.at >= t - PAID_WITHIN_S
    };
    let sources: BTreeSet<&str> = l
        .paid_in
        .iter()
        .flatten()
        .filter(|f| f.to == c.by && before(f, c.at))
        .map(|f| f.from.as_str())
        .filter(|w| person(w) && !l.services.contains(*w))
        .collect();
    let mut out = vec![];
    for b in buyers.iter().filter(|b| b.wallet != c.by) {
        let rows = || {
            l.paid_out
                .iter()
                .flatten()
                .chain(l.buyers_in.get(&b.wallet).into_iter().flatten())
                .filter(|f| f.to == b.wallet && before(f, b.at))
        };
        let hit = rows()
            .find(|f| f.from == c.by)
            .map(|f| (f, true))
            .or_else(|| {
                rows()
                    .find(|f| sources.contains(f.from.as_str()))
                    .map(|f| (f, false))
            });
        if let Some((f, creator)) = hit {
            out.push(Paid {
                wallet: b.wallet.clone(),
                by: f.from.clone(),
                creator,
                flow: f.clone(),
            });
        }
    }
    out
}

/// The coin's start. `pct`: a raw amount as a share of the supply; `now`:
/// what a wallet holds now, when read.
pub fn start(
    l: &Look,
    curve: &str,
    person: impl Fn(&str) -> bool,
    pct: impl Fn(u64) -> f64,
    now: impl Fn(&str) -> Option<u64>,
) -> (Signal, Vec<Paid>) {
    let title = "First buyers";
    let (Some(c), Some(flows)) = (&l.creation, &l.first) else {
        return (Signal::unread("start", title), vec![]);
    };
    let buyers = first_buyers(c, flows, curve, &person);
    let paid = paid_first(l, &buyers, &person);
    let amount =
        |ok: &dyn Fn(&First) -> bool| pct(buyers.iter().filter(|b| ok(b)).map(|b| b.amount).sum());
    let own = amount(&|b| b.wallet == c.by);
    let others: Vec<&First> = buyers.iter().filter(|b| b.wallet != c.by).collect();
    let rest = amount(&|b| b.wallet != c.by);
    let of: BTreeSet<&str> = paid.iter().map(|p| p.wallet.as_str()).collect();
    let tied = amount(&|b| of.contains(b.wallet.as_str()));
    let mut words = format!(
        "{} created the coin on {}{}.",
        short(&c.by),
        day(c.at),
        if own > 0.0 {
            format!(
                " and bought {} of the supply in the first seconds",
                pct_words(own)
            )
        } else {
            String::new()
        }
    );
    if others.is_empty() {
        words += " No one else bought in the first 8 seconds.";
    } else {
        words += &format!(
            " {} bought {} in the first 8 seconds.",
            count(others.len(), "other wallet"),
            pct_words(rest)
        );
    }
    let by_creator = paid.iter().filter(|p| p.creator).count();
    let known = l.paid_out.is_some();
    if by_creator > 0 {
        words += &format!(
            " {} of them got SOL from the creator’s wallet in the day before.",
            by_creator
        );
    }
    if paid.len() > by_creator {
        words += &format!(
            " {} of them got SOL from the same wallet that paid the creator.",
            paid.len() - by_creator
        );
    }
    if paid.is_empty() && !others.is_empty() {
        words += if known {
            if l.paid_more {
                " No payment from the creator to them was found, though it made more payments that day than were read."
            } else {
                " No payment from the creator to them was found."
            }
        } else {
            " Whether the creator paid them couldn’t be read this time."
        };
    }
    // Bots often sell straight back: what was bought isn't what was kept.
    let back = |w: &str| -> u64 {
        flows
            .iter()
            .filter(|f| f.from == w && f.to == curve && f.slot - c.slot <= FIRST_SLOTS)
            .map(|f| f.amount)
            .sum()
    };
    let kept: u64 = buyers
        .iter()
        .map(|b| b.amount.saturating_sub(back(&b.wallet)))
        .sum();
    let all: u64 = buyers.iter().map(|b| b.amount).sum();
    if kept < all {
        words += " Some of what was bought was sold back within those seconds.";
    }
    let held: Vec<Option<u64>> = buyers.iter().map(|b| now(&b.wallet)).collect();
    let mut facts = vec![("The creator bought".into(), pct_words(own))];
    if let Some(n) = l.coin_creator.as_ref().filter(|n| **n != c.by && person(n)) {
        facts.push(("Named as creator".into(), short(n)));
    }
    for (label, lo, hi) in [
        ("Same moment as creation", 0, 0),
        ("Next 3 slots", 1, 3),
        ("Rest of the first 8 seconds", 4, FIRST_SLOTS),
    ] {
        let hit = |b: &First| b.wallet != c.by && (lo..=hi).contains(&b.slots);
        let n = buyers.iter().filter(|b| hit(b)).count();
        if n > 0 {
            facts.push((
                label.into(),
                format!("{}, {}", count(n, "wallet"), pct_words(amount(&hit))),
            ));
        }
    }
    if !buyers.is_empty() {
        facts.push(("All of them kept after that".into(), pct_words(pct(kept))));
    }
    if !buyers.is_empty() && held.iter().all(Option::is_some) {
        facts.push((
            "They hold now".into(),
            pct_words(pct(held.iter().flatten().sum())),
        ));
    }
    let s = Signal {
        key: "start",
        title,
        value: if !paid.is_empty() {
            format!("{} tied to creator", paid.len())
        } else if own >= CREATOR_NOTE {
            format!("Creator bought {}", pct_words(own))
        } else if others.is_empty() {
            "Only the creator".into()
        } else {
            format!("{} bought {}", others.len(), pct_words(rest))
        },
        state: if !paid.is_empty() || own >= CREATOR_NOTE {
            "note"
        } else if !known && !others.is_empty() {
            "unread"
        } else {
            "clear"
        },
        words,
        facts,
        alternative: "Fast bots buy every new coin in its first seconds, and friends or a team can fund each other openly. A payment shows a tie, not a plan.",
        wallets: std::iter::once(c.by.clone())
            .chain(paid.iter().map(|p| p.wallet.clone()))
            .chain(others.iter().take(10).map(|b| b.wallet.clone()))
            .fold(vec![], |mut v, w| {
                if !v.contains(&w) {
                    v.push(w);
                }
                v
            }),
        txs: some_of(std::iter::once(c.sig.clone()).chain(paid.iter().map(|p| p.flow.sig.clone()))),
        data: json!({"creator": c.by, "created_at": c.at, "created_tx": c.sig, "creator_pct": round3(own), "kept_pct": round3(pct(kept)),
            "others": others.len(), "others_pct": round3(rest), "tied": paid.len(), "tied_pct": round3(tied),
            "buyers": buyers.iter().take(40).map(|b| json!({"wallet": b.wallet, "pct": round3(pct(b.amount)), "slots": b.slots,
                "paid_by": paid.iter().find(|p| p.wallet == b.wallet).map(|p| p.by.clone())})).collect::<Vec<_>>()}),
    };
    (s, paid)
}

// ---- 4. can the pool be emptied ----

pub fn liquidity(l: &Look) -> Signal {
    let title = "Can the pool be emptied?";
    let Some((made, left)) = l.lp.filter(|(m, _)| *m > 0) else {
        return Signal::unread("liquidity", title);
    };
    let open = (left as f64 / made as f64 * 100.0).min(100.0);
    let mut words = if left == 0 {
        "No. Every share of the pool’s liquidity was destroyed, so no one can take it out."
            .to_string()
    } else {
        format!(
            "{} of the pool’s liquidity can be taken out by whoever holds its shares. The rest was destroyed and stays for good.",
            pct_words(open)
        )
    };
    let mut facts = vec![(
        "Can be taken out".into(),
        if left == 0 {
            "0%".into()
        } else {
            pct_words(open)
        },
    )];
    let outs: Vec<&Liquidity> = l
        .lp_moves
        .iter()
        .flatten()
        .filter(|m| m.lamports < 0)
        .collect();
    let ins = l
        .lp_moves
        .iter()
        .flatten()
        .filter(|m| m.lamports > 0)
        .count();
    // The most that left within a few minutes, against what was there.
    let share = |from: usize| {
        let base = outs[from].before.max(1) as f64;
        let n: i128 = outs[from..]
            .iter()
            .take_while(|m| m.at - outs[from].at <= OUT_WITHIN_S)
            .map(|m| -m.lamports)
            .sum();
        n as f64 / base * 100.0
    };
    let worst = (0..outs.len()).map(share).fold(0.0, f64::max).min(100.0);
    let gone: i128 = outs.iter().map(|m| -m.lamports).sum();
    if l.lp_moves.is_none() {
        words += " Whether any was taken out before couldn’t be read this time.";
    } else if outs.is_empty() {
        words += if l.lp_more {
            " None of the withdrawals and deposits read took any out; there were more than were read."
        } else {
            " None has been taken out."
        };
    } else {
        words += &format!(
            " So far {} left in {}, the last on {}.",
            sol(gone.max(0) as u64),
            count(outs.len(), "withdrawal"),
            day(outs[outs.len() - 1].at)
        );
        facts.push((
            format!("Most within {}", span(OUT_WITHIN_S)),
            format!("{} of the pool’s SOL", pct_words(worst)),
        ));
    }
    if ins > 0 {
        facts.push(("Added since".into(), count(ins, "deposit")));
    }
    for k in &l.locks {
        facts.push((
            format!("{} holds {}", k.name, pct_words(k.pct)),
            match &k.authority {
                None => "who can change its program wasn’t read".into(),
                Some(None) => "its program can’t be changed".into(),
                Some(Some(_)) => "its program can still be changed by its makers".into(),
            },
        ));
    }
    if !l.locks.is_empty() {
        words += " Stakes and locks below hold coins, not the pool. The brain doesn’t read when each one opens or who may cancel it.";
    }
    Signal {
        key: "liquidity",
        title,
        value: if left == 0 {
            "No, locked for good".into()
        } else {
            format!("{} can leave", pct_words(open))
        },
        state: if worst >= OUT_SHARE || open >= OUT_SHARE {
            "note"
        } else {
            "clear"
        },
        words,
        facts,
        alternative: "People add and take out their own liquidity all the time, and pools move to other places. Selling can still drain a pool’s SOL.",
        wallets: some_of(outs.iter().map(|m| m.by.clone()).filter(|w| !w.is_empty())),
        txs: some_of(outs.iter().rev().map(|m| m.sig.clone())),
        data: json!({"open_pct": round3(open), "withdrawals": outs.len(), "deposits": ins,
            "taken_lamports": gone.max(0).to_string(), "most_pct": round3(worst), "more": l.lp_more,
            "locks": l.locks.iter().map(|k| json!({"address": k.address, "name": k.name, "pct": round3(k.pct),
                "program_authority": k.authority.clone().flatten(), "program_read": k.authority.is_some()})).collect::<Vec<_>>()}),
    }
}

// ---- 5. the creator's other coins ----

/// `at`: when this coin was created or graduated; `creator`: who made it.
pub fn launches(
    l: &Look,
    mint: &str,
    creator: Option<&str>,
    at: i64,
    person: impl Fn(&str) -> bool,
) -> Signal {
    let title = "Creator’s other coins";
    let (Some(all), Some(creator)) = (&l.launches, creator) else {
        return Signal::unread("creator", title);
    };
    let mut others: Vec<&Launch> = all.iter().filter(|x| x.mint != mint).collect();
    others.sort_by(|a, b| b.at.cmp(&a.at).then(a.mint.cmp(&b.mint)));
    let near = others
        .iter()
        .filter(|x| (x.at - at).abs() <= 30 * 86_400)
        .count();
    let service = others.len() >= SERVICE_GRADUATES;
    let mut words = if others.is_empty() {
        format!(
            "The brain hasn’t seen another graduate from {}.",
            short(creator)
        )
    } else {
        format!(
            "The brain has seen {} from {}, {} of them within 30 days of this one.{}",
            count(others.len(), "other graduate"),
            short(creator),
            near,
            if service {
                " A wallet with this many may be a launch service, not one person."
            } else {
                ""
            }
        )
    };
    words +=
        " Coins that never graduated, or graduated before the brain was watching, aren’t counted.";
    // Money between creators.
    let mut ties: Vec<(&Flow, bool, usize)> = vec![];
    for (fs, came) in [(&l.paid_in, true), (&l.paid_out, false)] {
        for f in fs.iter().flatten() {
            let other = if came { &f.from } else { &f.to };
            let mine = if came { &f.to } else { &f.from };
            let n = l.creators.get(other).copied().unwrap_or(0);
            if f.sol()
                && mine == creator
                && f.amount >= CREATOR_LAMPORTS
                && other != creator
                && (1..SERVICE_GRADUATES).contains(&n)
                && person(other)
                && !l.services.contains(other)
                && !ties
                    .iter()
                    .any(|(g, c, _)| *c == came && (if came { &g.from } else { &g.to }) == other)
            {
                ties.push((f, came, n));
            }
        }
    }
    ties.sort_by(|a, b| b.0.amount.cmp(&a.0.amount).then(a.0.sig.cmp(&b.0.sig)));
    for (f, came, n) in ties.iter().take(2) {
        words += &format!(
            " {}, it {} {} {} {}, which created {}.",
            day(f.at),
            if *came { "got" } else { "sent" },
            sol(f.amount),
            if *came { "from" } else { "to" },
            short(if *came { &f.from } else { &f.to }),
            count(*n, "graduate")
        );
    }
    let facts = others
        .iter()
        .take(5)
        .map(|x| {
            (
                x.symbol
                    .as_ref()
                    .map_or_else(|| short(&x.mint), |s| format!("${s}")),
                format!("graduated {}", day(x.at)),
            )
        })
        .collect();
    let mut wallets = vec![creator.to_string()];
    for (f, came, _) in ties.iter().take(5) {
        let w = if *came { &f.from } else { &f.to };
        if !wallets.contains(w) {
            wallets.push(w.clone());
        }
    }
    Signal {
        key: "creator",
        title,
        value: match (others.len(), ties.len()) {
            (0, 0) => "None seen".into(),
            (0, n) => format!("Tied to {}", count(n, "creator")),
            (n, _) => count(n, "other coin"),
        },
        state: if near >= MANY_COINS || !ties.is_empty() {
            "note"
        } else {
            "clear"
        },
        words,
        facts,
        alternative: "Studios, launch services and people trying ideas make many coins. Money moving between two creators doesn’t say one coin paid for the next.",
        wallets,
        txs: some_of(ties.iter().map(|(f, _, _)| f.sig.clone())),
        data: json!({"creator": creator, "others": others.len(), "within_30_days": near, "service": service,
            "coins": others.iter().take(20).map(|x| json!({"mint": x.mint, "symbol": x.symbol, "at": x.at})).collect::<Vec<_>>(),
            "paid": ties.iter().take(5).map(|(f, came, n)| json!({"wallet": if *came { &f.from } else { &f.to },
                "direction": if *came { "in" } else { "out" }, "lamports": f.amount.to_string(), "at": f.at, "graduates": n})).collect::<Vec<_>>()}),
    }
}

/// Every transfer the answers rest on, for the brain's own decode.
pub fn flows(l: &Look) -> impl Iterator<Item = &Flow> {
    l.paid_in
        .iter()
        .chain(l.paid_out.iter())
        .flatten()
        .chain(l.buyers_in.values().flatten())
}
