//! A coin's whole life (docs/ownership-2.md §7c), worked out from what
//! `read` collected: no reads, no clock. Every trade of at least
//! [`BIG_SHARE`] of the supply since graduation, today's largest holders,
//! the coin's transfers of the wallets that matter, and where their first
//! SOL came from become:
//!
//! - `links` (paper trails only: the coin sent, first SOL from one another
//!   or from one source) and the clusters they join;
//! - `findings`: linked holders, equal splits (one wallet spreading the coin
//!   over many in equal parts), parked coins (sent away and taken back), and
//!   wallets that bought and sold out together more than chance allows
//!   (coordination, never ownership);
//! - what programs hold (pools, stakes, locks), never counted as a holder;
//!   coins a wallet put into a stake or a lock stay its own.
//!
//! Facts only: no identities, no intent words.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use super::signals;
use crate::community::check;
use crate::community::forensics::exchanges;
use crate::community::forensics::paths::{Flow, off_curve};
use crate::community::forensics::short;

pub const FORMAT: &str = "coin-life/1";
/// A trade this share of the supply is read over the coin's whole life.
pub const BIG_SHARE: f64 = 0.005;
/// A wallet's transfers of the coin count from this share of the supply.
pub const MOVE_SHARE: f64 = 0.001;
/// Equal parts: at least this many receivers, within this many seconds, each
/// amount within this share of the others.
pub const SPLIT_WALLETS: usize = 5;
pub const SPLIT_WITHIN_S: i64 = 300;
pub const SPLIT_EQUAL: f64 = 0.001;
/// Coins sent away and mostly taken back within a day.
pub const PARK_BACK: f64 = 0.9;
pub const DAY_S: i64 = 86_400;
/// Sold together: at least this many wallets, entries and exits this close,
/// held at least this long, each having sold most of what it bought, and
/// this unlikely by chance.
pub const TOGETHER_WALLETS: usize = 3;
pub const TOGETHER_WITHIN_S: i64 = 900;
pub const TOGETHER_HELD_S: i64 = 3_600;
pub const TOGETHER_SOLD: f64 = 0.8;
pub const TOGETHER_CHANCE: f64 = 0.01;
/// A program that isn't in the registry is somewhere the coin is traded once
/// at least this many wallets sent it the coin and as many got it from there
/// (an aggregator's or a market maker's vault).
pub const VENUE_WALLETS: usize = 3;
/// Linked holders are a finding from this share of the supply.
pub const HOLD_SHARE: f64 = 0.01;
/// First SOL from one source links wallets funded within this long.
pub const FUNDED_WITHIN_S: i64 = 3 * DAY_S;
/// Wallets and links an answer carries at most.
pub const MAX_WALLETS: usize = 160;
pub const MAX_LINKS: usize = 400;

/// What an address is when it isn't someone's wallet.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    /// `pool`, `bonding_curve`, `locker`, `burn`, `program`.
    pub kind: String,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub struct Inputs {
    pub mint: String,
    pub symbol: Option<String>,
    /// Raw units.
    pub supply: u64,
    pub decimals: u8,
    pub pool: String,
    /// The project's own wallets and staking pools, by address.
    pub project: BTreeMap<String, String>,
    /// The pool's large trades, and whether some were left unread.
    pub big: Vec<Flow>,
    pub big_more: bool,
    /// The largest accounts' owners and amounts.
    pub holders: Vec<(String, u64)>,
    /// Addresses that aren't wallets.
    pub named: BTreeMap<String, Named>,
    /// Each wallet's larger transfers of the coin; true: more than one page,
    /// so it moves too much to say who it is linked to.
    pub moves: BTreeMap<String, (Vec<Flow>, bool)>,
    /// Each wallet's first SOL.
    pub first: BTreeMap<String, Flow>,
    /// Holdings now of wallets that aren't among the largest.
    pub balances: BTreeMap<String, u64>,
    /// Funders that act for many people.
    pub services: BTreeSet<String>,
    /// Transactions the brain decoded itself: whether they show what the
    /// list said. Absent: not read again.
    pub checked: BTreeMap<String, bool>,
    /// The program each address's account belongs to, where read.
    pub programs: BTreeMap<String, String>,
    /// What the five questions rest on (`signals`).
    pub look: Option<signals::Look>,
    /// Reads that failed (said in the notes).
    pub unread: usize,
}

impl Inputs {
    /// Someone's own wallet: not a program's address, a pool or an
    /// exchange's hot wallet.
    pub fn person(&self, a: &str) -> bool {
        a != self.pool
            && !self.named.contains_key(a)
            && !off_curve(a)
            && exchanges::hot_wallet(a).is_none()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LifeLink {
    pub a: String,
    pub b: String,
    pub kind: &'static str,
    pub strength: &'static str,
    pub via: String,
    pub txs: Vec<String>,
    pub words: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub kind: &'static str,
    pub coordination: bool,
    pub title: String,
    pub words: String,
    pub alternative: &'static str,
    pub wallets: Vec<String>,
    pub at: i64,
    pub until: i64,
    pub pct: f64,
    pub txs: Vec<String>,
}

pub fn day(t: i64) -> String {
    DateTime::<Utc>::from_timestamp(t, 0)
        .map(|d| d.format("%b %-d, %H:%M UTC").to_string())
        .unwrap_or_default()
}

/// "2 seconds", "8 minutes", "7 days".
pub fn span(s: i64) -> String {
    let (n, w) = match s.max(1) {
        x if x < 120 => (x, "second"),
        x if x < 7_200 => (x / 60, "minute"),
        x if x < 2 * DAY_S => (x / 3_600, "hour"),
        x => (x / DAY_S, "day"),
    };
    format!("{n} {w}{}", if n == 1 { "" } else { "s" })
}

pub fn pct_words(p: f64) -> String {
    if p <= 0.0 {
        "0%".into()
    } else if p < 0.01 {
        "under 0.01%".into()
    } else if p < 1.0 {
        format!("{p:.2}%")
    } else {
        format!("{p:.1}%")
    }
}

fn plural(n: usize, w: &str) -> String {
    format!("{n} {w}{}", if n == 1 { "" } else { "s" })
}

/// P(at least `k` of `n`), each with chance `f`.
pub fn tail(n: usize, k: usize, f: f64) -> f64 {
    if k == 0 {
        return 1.0;
    }
    let f = f.clamp(1e-9, 1.0 - 1e-9);
    let mut ln = n as f64 * (1.0 - f).ln();
    let mut below = 0.0;
    for i in 0..k.min(n + 1) {
        below += ln.exp();
        ln += ((n - i) as f64 / (i + 1) as f64).ln() + (f / (1.0 - f)).ln();
    }
    (1.0 - below).clamp(0.0, 1.0)
}

/// One wallet's part in the coin, from the transfers read.
#[derive(Clone, Debug, Default)]
struct Part {
    bought: u64,
    sold: u64,
    /// Put into stakes and locks, less what came back.
    locked: i128,
    peak: u64,
    first: i64,
    /// (when, amount) of buys and sells.
    buys: Vec<(i64, u64)>,
    sells: Vec<(i64, u64)>,
}

struct Life<'a> {
    x: &'a Inputs,
    flows: Vec<Flow>,
    parts: BTreeMap<String, Part>,
    /// Programs the registry doesn't know that wallets trade through.
    venues: BTreeSet<String>,
}

impl<'a> Life<'a> {
    fn new(x: &'a Inputs) -> Life<'a> {
        let mut seen = BTreeSet::new();
        let mut flows: Vec<Flow> = vec![];
        for f in x.big.iter().chain(x.moves.values().flat_map(|(v, _)| v)) {
            if f.from.is_empty()
                || f.to.is_empty()
                || f.from == f.to
                || x.checked.get(&f.sig) == Some(&false)
            {
                continue;
            }
            if seen.insert((f.sig.clone(), f.from.clone(), f.to.clone(), f.amount)) {
                flows.push(f.clone());
            }
        }
        flows.sort_by(|a, b| {
            (a.at, a.slot, &a.sig, &a.from, &a.to).cmp(&(b.at, b.slot, &b.sig, &b.from, &b.to))
        });
        let mut l = Life {
            x,
            flows,
            parts: BTreeMap::new(),
            venues: BTreeSet::new(),
        };
        let mut dealt: BTreeMap<&str, (BTreeSet<&str>, BTreeSet<&str>)> = BTreeMap::new();
        for f in &l.flows {
            if l.person(&f.from) && !l.person(&f.to) {
                dealt.entry(&f.to).or_default().0.insert(&f.from);
            } else if l.person(&f.to) && !l.person(&f.from) {
                dealt.entry(&f.from).or_default().1.insert(&f.to);
            }
        }
        let venues: BTreeSet<String> = dealt
            .into_iter()
            .filter(|(a, (put, got))| {
                put.len() >= VENUE_WALLETS
                    && got.len() >= VENUE_WALLETS
                    && exchanges::hot_wallet(a).is_none()
                    && x.named.get(*a).is_none_or(|n| n.kind == "program")
            })
            .map(|(a, _)| a.to_string())
            .collect();
        l.venues = venues;
        let mut parts: BTreeMap<String, Part> = BTreeMap::new();
        let mut held: BTreeMap<String, i128> = BTreeMap::new();
        for f in &l.flows {
            for (w, other, came) in [(&f.to, &f.from, true), (&f.from, &f.to, false)] {
                if !l.person(w) {
                    continue;
                }
                let p = parts.entry(w.clone()).or_default();
                if p.first == 0 {
                    p.first = f.at;
                }
                let h = held.entry(w.clone()).or_default();
                *h += if came {
                    f.amount as i128
                } else {
                    -(f.amount as i128)
                };
                *h = (*h).max(0);
                p.peak = p.peak.max(u64::try_from(*h).unwrap_or(0));
                if l.venue(other) {
                    if came {
                        p.bought += f.amount;
                        p.buys.push((f.at, f.amount));
                    } else {
                        p.sold += f.amount;
                        p.sells.push((f.at, f.amount));
                    }
                } else if l.keeps(other) {
                    p.locked += if came {
                        -(f.amount as i128)
                    } else {
                        f.amount as i128
                    };
                }
            }
        }
        l.parts = parts;
        l
    }

    fn pct(&self, n: u64) -> f64 {
        if self.x.supply == 0 {
            return 0.0;
        }
        n as f64 / self.x.supply as f64 * 100.0
    }

    /// Someone's own wallet: not a program's address, a pool or an
    /// exchange's hot wallet.
    fn person(&self, a: &str) -> bool {
        self.x.person(a)
    }

    /// Somewhere the coin is traded.
    fn venue(&self, a: &str) -> bool {
        a == self.x.pool
            || self.venues.contains(a)
            || self
                .x
                .named
                .get(a)
                .is_some_and(|n| n.kind == "pool" || n.kind == "bonding_curve")
    }

    /// A stake or a lock: what a wallet puts there stays its own.
    fn keeps(&self, a: &str) -> bool {
        self.x.named.get(a).is_some_and(|n| n.kind == "locker")
    }

    fn busy(&self, a: &str) -> bool {
        self.x.moves.get(a).is_some_and(|(_, more)| *more)
    }

    fn now(&self, a: &str) -> Option<u64> {
        self.x
            .holders
            .iter()
            .find(|(w, _)| w == a)
            .map(|(_, n)| *n)
            .or_else(|| self.x.balances.get(a).copied())
    }

    fn locked(&self, a: &str) -> u64 {
        self.parts
            .get(a)
            .map(|p| u64::try_from(p.locked.max(0)).unwrap_or(0))
            .unwrap_or(0)
    }

    fn links(&self) -> Vec<LifeLink> {
        let mut out = vec![];
        // The coin sent from one wallet to another.
        let mut sent: BTreeMap<(&str, &str), Vec<&Flow>> = BTreeMap::new();
        for f in &self.flows {
            if self.person(&f.from)
                && self.person(&f.to)
                && !self.busy(&f.from)
                && !self.busy(&f.to)
            {
                sent.entry((&f.from, &f.to)).or_default().push(f);
            }
        }
        for ((a, b), fs) in sent {
            let n: u64 = fs.iter().map(|f| f.amount).sum();
            out.push(LifeLink {
                a: a.into(),
                b: b.into(),
                kind: "sent",
                strength: if self.pct(n) >= BIG_SHARE * 100.0 {
                    "strong"
                } else {
                    "moderate"
                },
                via: String::new(),
                txs: fs.iter().take(5).map(|f| f.sig.clone()).collect(),
                words: format!(
                    "{} sent {} {} of the supply{}, on {}.",
                    short(a),
                    short(b),
                    pct_words(self.pct(n)),
                    if fs.len() > 1 {
                        format!(" in {} transfers", fs.len())
                    } else {
                        String::new()
                    },
                    day(fs[0].at)
                ),
            });
        }
        // First SOL: from one another, or from one source.
        let mut by: BTreeMap<&str, Vec<(&str, &Flow)>> = BTreeMap::new();
        for (w, f) in &self.x.first {
            if !self.person(w) || self.x.checked.get(&f.sig) == Some(&false) {
                continue;
            }
            let from = f.from.as_str();
            let known =
                self.parts.contains_key(from) || self.x.holders.iter().any(|(h, _)| h == from);
            if !self.person(from) || self.x.services.contains(from) {
                continue;
            }
            if known && !self.busy(from) {
                out.push(LifeLink {
                    a: from.into(),
                    b: w.clone(),
                    kind: "funded",
                    strength: "strong",
                    via: String::new(),
                    txs: vec![f.sig.clone()],
                    words: format!(
                        "{} gave {} its first SOL, on {}.",
                        short(from),
                        short(w),
                        day(f.at)
                    ),
                });
            } else if !known {
                by.entry(from).or_default().push((w, f));
            }
        }
        for (via, mut ws) in by {
            ws.sort_by_key(|(w, f)| (f.at, w.to_string()));
            for p in ws.windows(2) {
                let ((a, fa), (b, fb)) = (p[0], p[1]);
                if fb.at - fa.at > FUNDED_WITHIN_S {
                    continue;
                }
                out.push(LifeLink {
                    a: a.into(),
                    b: b.into(),
                    kind: "shared_funder",
                    strength: "moderate",
                    via: via.into(),
                    txs: vec![fa.sig.clone(), fb.sig.clone()],
                    words: format!(
                        "{} and {} got their first SOL from {}, {} apart, on {}.",
                        short(a),
                        short(b),
                        short(via),
                        span(fb.at - fa.at),
                        day(fa.at)
                    ),
                });
            }
        }
        out
    }

    fn splits(&self) -> Vec<Finding> {
        let mut out = vec![];
        let mut from: BTreeMap<&str, Vec<&Flow>> = BTreeMap::new();
        for f in &self.flows {
            if self.person(&f.from) && self.person(&f.to) {
                from.entry(&f.from).or_default().push(f);
            }
        }
        for (s, fs) in from {
            let mut used: BTreeSet<usize> = BTreeSet::new();
            for i in 0..fs.len() {
                if used.contains(&i) {
                    continue;
                }
                let base = fs[i].amount as f64;
                let mut to: BTreeSet<&str> = BTreeSet::new();
                let mut at: Vec<usize> = vec![];
                for (j, g) in fs.iter().enumerate().skip(i) {
                    if g.at - fs[i].at > SPLIT_WITHIN_S {
                        break;
                    }
                    if !used.contains(&j)
                        && (g.amount as f64 - base).abs() <= base * SPLIT_EQUAL
                        && to.insert(&g.to)
                    {
                        at.push(j);
                    }
                }
                if to.len() < SPLIT_WALLETS {
                    continue;
                }
                used.extend(at.iter().copied());
                let (t0, t1) = (fs[at[0]].at, fs[at[at.len() - 1]].at);
                let sent: u64 = at.iter().map(|j| fs[*j].amount).sum();
                let mut wallets = vec![s.to_string()];
                wallets.extend(to.iter().map(|w| w.to_string()));
                let mine: BTreeSet<&str> = wallets.iter().map(String::as_str).collect();
                let after = |f: &&Flow| f.at >= t1 && f.at <= t1 + DAY_S;
                let back: Vec<&Flow> = self
                    .flows
                    .iter()
                    .filter(after)
                    .filter(|f| f.to == s && to.contains(f.from.as_str()))
                    .collect();
                let sold: Vec<&Flow> = self
                    .flows
                    .iter()
                    .filter(after)
                    .filter(|f| mine.contains(f.from.as_str()) && self.venue(&f.to))
                    .collect();
                let bought: Vec<&Flow> = self
                    .flows
                    .iter()
                    .filter(|f| {
                        f.to == s && self.venue(&f.from) && f.at <= t0 && f.at >= t0 - 3_600
                    })
                    .collect();
                let sum = |v: &[&Flow]| v.iter().map(|f| f.amount).sum::<u64>();
                let (nb, nk, ns) = (sum(&bought), sum(&back), sum(&sold));
                let mut w = String::new();
                if nb > 0 {
                    w += &format!(
                        "{} bought {} of the supply on {}, then sent",
                        short(s),
                        pct_words(self.pct(nb)),
                        day(bought[0].at)
                    );
                } else {
                    w += &format!("On {}, {} sent", day(t0), short(s));
                }
                w += &format!(
                    " {} an equal part each ({}){}.",
                    plural(to.len(), "wallet"),
                    pct_words(self.pct(fs[i].amount)),
                    if t1 > t0 {
                        format!(" within {}", span(t1 - t0))
                    } else {
                        " at once".into()
                    }
                );
                let mut until = t1;
                if nk as f64 >= sent as f64 * 0.5 {
                    until = until.max(back[back.len() - 1].at);
                    w += &format!(" It took them back {} later.", span(back[0].at - t0));
                }
                if ns as f64 >= sent as f64 * 0.5 {
                    until = until.max(sold[sold.len() - 1].at);
                    w += &format!(
                        " {} of the supply was sold by {}.",
                        pct_words(self.pct(ns)),
                        day(sold[sold.len() - 1].at)
                    );
                }
                let mut txs: Vec<String> = vec![];
                for f in bought
                    .iter()
                    .take(2)
                    .copied()
                    .chain(at.iter().map(|j| fs[*j]))
                    .chain(back.iter().take(2).copied())
                    .chain(sold.iter().take(3).copied())
                {
                    if !txs.contains(&f.sig) {
                        txs.push(f.sig.clone());
                    }
                }
                out.push(Finding {
                    kind: "equal_split",
                    coordination: false,
                    title: format!("One wallet spread the coin over {} in equal parts", to.len()),
                    words: w,
                    alternative: "A service paying many people the same amount can look like this; taking the coins back afterwards doesn’t.",
                    wallets,
                    at: bought.first().map_or(t0, |f| f.at),
                    until,
                    pct: self.pct(sent.max(nb)),
                    txs,
                });
            }
        }
        out
    }

    fn parked(&self, splits: &[Finding]) -> Vec<Finding> {
        let in_split = |a: &str, b: &str| {
            splits
                .iter()
                .any(|f| f.wallets[0] == a && f.wallets.iter().any(|w| w == b))
        };
        // (owner) → its round trips: (out, back).
        let mut trips: BTreeMap<&str, Vec<(&Flow, &Flow)>> = BTreeMap::new();
        for f in &self.flows {
            let (s, x) = (f.from.as_str(), f.to.as_str());
            if !self.person(s) || !self.person(x) || self.busy(s) || self.busy(x) || in_split(s, x)
            {
                continue;
            }
            // Already the way back of a trip.
            if trips.values().flatten().any(|(_, b)| *b == f) {
                continue;
            }
            let back = self.flows.iter().find(|g| {
                g.from == x
                    && g.to == s
                    && g.at >= f.at
                    && g.at <= f.at + DAY_S
                    && g.sig != f.sig
                    && g.amount as f64 >= f.amount as f64 * PARK_BACK
                    && g.amount as f64 <= f.amount as f64 * 1.1
            });
            if let Some(g) = back {
                trips.entry(s).or_default().push((f, g));
            }
        }
        let mut out = vec![];
        for (s, ts) in trips {
            let n: u64 = ts.iter().map(|(f, _)| f.amount).sum();
            if self.pct(n) < BIG_SHARE * 100.0 {
                continue;
            }
            let (t0, t1) = (
                ts.iter().map(|(f, _)| f.at).min().unwrap_or(0),
                ts.iter().map(|(_, g)| g.at).max().unwrap_or(0),
            );
            let mut wallets = vec![s.to_string()];
            for (f, _) in &ts {
                if !wallets.contains(&f.to) {
                    wallets.push(f.to.clone());
                }
            }
            let sold: Vec<&Flow> = self
                .flows
                .iter()
                .filter(|f| f.from == s && self.venue(&f.to) && f.at >= t1 && f.at <= t1 + 3_600)
                .collect();
            let ns: u64 = sold.iter().map(|f| f.amount).sum();
            let mut w = format!(
                "On {}, {} sent {} of the supply to {} and took it back {} later.",
                day(t0),
                short(s),
                pct_words(self.pct(n)),
                if wallets.len() == 2 {
                    short(&wallets[1])
                } else {
                    plural(wallets.len() - 1, "other wallet")
                },
                span(t1 - t0)
            );
            let mut until = t1;
            if ns as f64 >= n as f64 * 0.5 {
                until = sold[sold.len() - 1].at;
                w += &format!(
                    " It then sold {} of the supply within {}.",
                    pct_words(self.pct(ns)),
                    span(until - t1)
                );
            }
            let mut txs: Vec<String> = vec![];
            for f in ts
                .iter()
                .flat_map(|(f, g)| [*f, *g])
                .chain(sold.iter().take(4).copied())
            {
                if !txs.contains(&f.sig) {
                    txs.push(f.sig.clone());
                }
            }
            txs.truncate(12);
            out.push(Finding {
                kind: "parked",
                coordination: false,
                title: format!("Coins sent to {} and taken back", plural(wallets.len() - 1, "other wallet")),
                words: w,
                alternative: "Moving coins between one’s own wallets, for safekeeping or to use another app, looks the same.",
                wallets,
                at: t0,
                until,
                pct: self.pct(n),
                txs,
            });
        }
        out
    }

    /// Wallets that bought within minutes of each other, held, and sold out
    /// within minutes of each other, more often than the coin's other large
    /// traders would by chance.
    fn sold_together(&self) -> Vec<Finding> {
        struct T<'b> {
            w: &'b str,
            entry: i64,
            exit: i64,
        }
        let mut ts: Vec<T> = vec![];
        for (w, p) in &self.parts {
            let (Some(b), Some(s)) = (
                p.buys.iter().max_by_key(|(t, n)| (*n, -t)),
                p.sells.iter().max_by_key(|(t, n)| (*n, *t)),
            ) else {
                continue;
            };
            if p.sold as f64 >= p.bought as f64 * TOGETHER_SOLD
                && self.pct(p.bought) >= MOVE_SHARE * 300.0
                && s.0 > b.0
            {
                ts.push(T {
                    w,
                    entry: b.0,
                    exit: s.0,
                });
            }
        }
        ts.sort_by_key(|t| (t.entry, t.w));
        // Fixed windows, never chained: every trader's entry opens one, and
        // each exit of those who bought in it opens the other.
        let w = TOGETHER_WITHIN_S;
        let mut sets: Vec<(f64, Vec<usize>)> = vec![];
        for i in 0..ts.len() {
            let b0 = ts[i].entry;
            let by: Vec<usize> = (0..ts.len())
                .filter(|j| (b0..=b0 + w).contains(&ts[*j].entry))
                .collect();
            if by.len() < TOGETHER_WALLETS {
                continue;
            }
            for j in &by {
                let s0 = ts[*j].exit;
                let v: Vec<usize> = by
                    .iter()
                    .copied()
                    .filter(|k| {
                        (s0..=s0 + w).contains(&ts[*k].exit)
                            && ts[*k].exit - ts[*k].entry >= TOGETHER_HELD_S
                    })
                    .collect();
                if v.len() < TOGETHER_WALLETS {
                    continue;
                }
                // By chance: how often the coin's other large traders sold
                // around then (just before counts too, or the last sellers of
                // a crowd would stand out), or would have, had they bought in
                // this window and held as long as they did. The larger one.
                let rest: Vec<&T> = ts
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| !v.contains(k))
                    .map(|(_, t)| t)
                    .collect();
                let hit = |f: &dyn Fn(&T) -> bool| {
                    (rest.iter().filter(|t| f(t)).count() as f64 + 1.0) / (rest.len() as f64 + 2.0)
                };
                let f = hit(&|t| (s0 - w..=s0 + w).contains(&t.exit)).max(hit(&|t| {
                    (s0 - w..=s0 + w).contains(&(b0 + w / 2 + t.exit - t.entry))
                }));
                // Every window that could have been picked counts as a try.
                let chance = (tail(by.len(), v.len(), f) * ts.len() as f64).min(1.0);
                if chance < TOGETHER_CHANCE {
                    sets.push((chance, v));
                }
            }
        }
        sets.sort_by(|a, b| {
            b.1.len()
                .cmp(&a.1.len())
                .then(a.0.total_cmp(&b.0))
                .then(a.1.cmp(&b.1))
        });
        let mut used: BTreeSet<usize> = BTreeSet::new();
        let mut out = vec![];
        for (chance, v) in sets {
            if v.iter().any(|i| used.contains(i)) {
                continue;
            }
            used.extend(v.iter().copied());
            let lo = |f: fn(&T) -> i64| v.iter().map(|i| f(&ts[*i])).min().unwrap_or(0);
            let hi = |f: fn(&T) -> i64| v.iter().map(|i| f(&ts[*i])).max().unwrap_or(0);
            let (b0, b1, s0, s1) = (
                lo(|t| t.entry),
                hi(|t| t.entry),
                lo(|t| t.exit),
                hi(|t| t.exit),
            );
            let near = |t: i64, a: i64, b: i64| (a..=b).contains(&t);
            let wallets: Vec<String> = v.iter().map(|i| ts[*i].w.to_string()).collect();
            let of: BTreeSet<&str> = wallets.iter().map(String::as_str).collect();
            let sums = |f: fn(&Part) -> u64| {
                wallets
                    .iter()
                    .filter_map(|w| self.parts.get(w))
                    .map(f)
                    .sum::<u64>()
            };
            let (nb, ns) = (sums(|p| p.bought), sums(|p| p.sold));
            let mut txs: Vec<String> = vec![];
            for f in &self.flows {
                let hit = (of.contains(f.to.as_str()) && self.venue(&f.from) && near(f.at, b0, b1))
                    || (of.contains(f.from.as_str()) && self.venue(&f.to) && near(f.at, s0, s1));
                if hit && !txs.contains(&f.sig) && txs.len() < 12 {
                    txs.push(f.sig.clone());
                }
            }
            out.push(Finding {
                kind: "sold_together",
                coordination: true,
                title: format!("{} bought and sold out together", plural(wallets.len(), "wallet")),
                words: format!(
                    "{} bought {} of the supply within {} on {}, held for {}, and sold {} within {} on {}. By chance, that many of this coin’s large traders would line up twice {}.",
                    plural(wallets.len(), "wallet"),
                    pct_words(self.pct(nb)),
                    span(b1 - b0),
                    day(b0),
                    span(s0 - b1),
                    pct_words(self.pct(ns)),
                    span(s1 - s0),
                    day(s0),
                    if chance < 0.0001 { "less than once in 10,000 coins like it".into() } else { format!("about once in {:.0} coins like it", 1.0 / chance) }
                ),
                alternative: "People following the same call or the same news can buy and sell at the same moments. This is coordination, never one owner.",
                wallets,
                at: b0,
                until: s1,
                pct: self.pct(nb),
                txs,
            });
        }
        out
    }

    fn label(&self, a: &str) -> Option<String> {
        self.x.project.get(a).cloned()
    }
}

/// Wallets the links join, the most held first.
fn clusters(links: &[LifeLink]) -> Vec<BTreeSet<String>> {
    let mut sets: Vec<BTreeSet<String>> = vec![];
    for l in links {
        let mut one: BTreeSet<String> = [l.a.clone(), l.b.clone()].into();
        sets.retain(|s| {
            let hit = s.contains(&l.a) || s.contains(&l.b);
            if hit {
                one.extend(s.iter().cloned());
            }
            !hit
        });
        sets.push(one);
    }
    sets
}

/// What the brain can say of the coin's whole life.
pub struct Life1 {
    pub links: Vec<LifeLink>,
    pub findings: Vec<Finding>,
    pub signals: Vec<signals::Signal>,
    /// Payments the answers rest on, to be decoded too.
    paid: Vec<String>,
    pub doc: Value,
}

impl Life1 {
    /// The transfers everything rests on, the findings' first.
    pub fn sigs(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for s in self
            .findings
            .iter()
            .flat_map(|f| f.txs.iter())
            .chain(self.links.iter().flat_map(|l| l.txs.iter().take(1)))
            .chain(self.paid.iter())
        {
            if !out.contains(s) {
                out.push(s.clone());
            }
        }
        out
    }
}

/// Every transfer the inputs list in a transaction.
pub fn flows_of<'a>(x: &'a Inputs, sig: &'a str) -> impl Iterator<Item = &'a Flow> {
    x.big
        .iter()
        .chain(x.moves.values().flat_map(|(v, _)| v))
        .chain(x.first.values())
        .chain(x.look.iter().flat_map(signals::flows))
        .filter(move |f| f.sig == sig)
}

/// The five questions, and the first buyers' payments as a finding.
fn answer(x: &Inputs, l: &Life) -> (Vec<signals::Signal>, Option<Finding>) {
    let Some(look) = &x.look else {
        return (vec![], None);
    };
    // A payment the brain's own decode doesn't show never happened.
    let mut k = look.clone();
    let shown = |f: &Flow| x.checked.get(&f.sig) != Some(&false);
    for v in [&mut k.paid_in, &mut k.paid_out].into_iter().flatten() {
        v.retain(shown);
    }
    k.buyers_in.values_mut().for_each(|v| v.retain(shown));
    let person = |w: &str| l.person(w);
    let curve = check::bonding_curve(&x.mint).unwrap_or_default();
    let (start, paid) = signals::start(&k, &curve, person, |n| l.pct(n), |w| l.now(w));
    let creator = super::look::creator_of(&k);
    let at = k.creation.as_ref().map(|c| c.at);
    let at = at.or(x.big.first().map(|f| f.at)).unwrap_or(0);
    let what = format!(
        "the pool’s latest {} trades",
        k.latest.as_ref().map_or(0, Vec::len)
    );
    let volume = signals::volume(k.latest.as_deref(), &what, |w| {
        l.person(w) && !k.doubted.contains(w)
    });
    let finding = k.creation.as_ref().filter(|_| !paid.is_empty()).map(|c| {
        let mut wallets = vec![c.by.clone()];
        for p in &paid {
            for w in [&p.by, &p.wallet] {
                if !wallets.contains(w) {
                    wallets.push(w.clone());
                }
            }
        }
        let pct = start.data["tied_pct"].as_f64().unwrap_or(0.0);
        let first = &paid[0];
        Finding {
            kind: "creator_funded",
            coordination: false,
            title: format!(
                "{} tied to the creator bought {} at the start",
                plural(paid.len(), "wallet"),
                pct_words(pct)
            ),
            words: format!(
                "{} {} to {} before it bought, on {}. {}",
                short(&first.by),
                if first.creator { "created the coin and sent SOL" } else { "sent SOL to the creator and" },
                short(&first.wallet),
                day(first.flow.at),
                if paid.len() > 1 {
                    format!("The same goes for {} more.", paid.len() - 1)
                } else {
                    String::new()
                }
            )
            .trim()
            .to_string(),
            alternative: "Friends, a team or a launch service can fund each other openly. A payment shows a tie, not a plan.",
            wallets,
            at: c.at,
            until: c.at,
            pct,
            txs: paid.iter().take(12).map(|p| p.flow.sig.clone()).collect(),
        }
    });
    let creator = signals::launches(&k, &x.mint, creator.as_deref(), at, person);
    (
        vec![
            volume,
            signals::powers(&k),
            start,
            signals::liquidity(&k),
            creator,
        ],
        finding,
    )
}

pub fn analyse(x: &Inputs) -> Life1 {
    let l = Life::new(x);
    let mut links = l.links();
    let mut findings = l.splits();
    let parked = l.parked(&findings);
    findings.extend(parked);
    findings.extend(l.sold_together());
    let sets = clusters(&links);
    for s in &sets {
        let hold: Vec<&String> = s
            .iter()
            .filter(|w| l.pct(l.now(w).unwrap_or(0) + l.locked(w)) >= MOVE_SHARE * 100.0)
            .collect();
        let now: u64 = hold.iter().map(|w| l.now(w).unwrap_or(0)).sum();
        let locked: u64 = hold.iter().map(|w| l.locked(w)).sum();
        if hold.len() < 2 || l.pct(now + locked) < HOLD_SHARE * 100.0 {
            continue;
        }
        let mut wallets: Vec<String> = hold.iter().map(|w| w.to_string()).collect();
        wallets.sort_by_key(|w| std::cmp::Reverse(l.now(w).unwrap_or(0) + l.locked(w)));
        let ours = wallets.iter().any(|w| x.project.contains_key(w));
        let of: BTreeSet<&str> = s.iter().map(String::as_str).collect();
        let sells: Vec<&Flow> = l
            .flows
            .iter()
            .filter(|f| of.contains(f.from.as_str()) && l.venue(&f.to))
            .collect();
        let sold: u64 = sells.iter().map(|f| f.amount).sum();
        let mine: Vec<&LifeLink> = links
            .iter()
            .filter(|k| hold.contains(&&k.a) || hold.contains(&&k.b))
            .collect();
        let mut w = format!(
            "{} joined by a paper trail hold {} of the supply",
            plural(wallets.len(), "wallet"),
            pct_words(l.pct(now))
        );
        if locked > 0 {
            w += &format!(
                " and have {} more in stakes or locks",
                pct_words(l.pct(locked))
            );
        }
        w += ".";
        if let Some(k) = mine.iter().find(|k| k.kind == "funded").or(mine.first()) {
            w += &format!(" {}", k.words);
        }
        if let (Some(a), Some(b)) = (sells.first(), sells.last())
            && l.pct(sold) >= HOLD_SHARE * 100.0
        {
            w += &format!(
                " The group sold {} between {} and {}.",
                pct_words(l.pct(sold)),
                day(a.at),
                day(b.at)
            );
        } else if ours && sold == 0 {
            w += " No sale by them was found.";
        }
        let mut txs: Vec<String> = vec![];
        for t in mine.iter().flat_map(|k| k.txs.iter().take(2)) {
            if !txs.contains(t) && txs.len() < 8 {
                txs.push(t.clone());
            }
        }
        findings.push(Finding {
            kind: if ours { "project_wallets" } else { "linked_holders" },
            coordination: false,
            title: if ours {
                format!("The project’s own wallets hold {}", pct_words(l.pct(now + locked)))
            } else {
                format!("{} linked wallets hold {}", wallets.len(), pct_words(l.pct(now + locked)))
            },
            words: w,
            alternative: "People who know each other also send each other coins or a first bit of SOL.",
            at: wallets.iter().filter_map(|w| l.parts.get(w)).map(|p| p.first).min().unwrap_or(0),
            until: x.big.last().map_or(0, |f| f.at),
            pct: l.pct(now + locked),
            wallets,
            txs,
        });
    }
    let (answers, paid) = answer(x, &l);
    findings.extend(paid);
    let rank = |k: &str| match k {
        "linked_holders" => 0,
        "creator_funded" => 0,
        "equal_split" => 1,
        "sold_together" => 2,
        "parked" => 3,
        _ => 4,
    };
    findings.sort_by(|a, b| {
        rank(a.kind)
            .cmp(&rank(b.kind))
            .then(b.pct.total_cmp(&a.pct))
            .then(a.wallets.cmp(&b.wallets))
    });
    links.sort_by(|a, b| {
        (a.strength != "strong", a.kind, &a.a, &a.b).cmp(&(
            b.strength != "strong",
            b.kind,
            &b.a,
            &b.b,
        ))
    });
    let links_cut = links.len() > MAX_LINKS;
    links.truncate(MAX_LINKS);

    // The wallets on the map: holders, everyone in a finding or a link, then
    // the largest traders.
    let mut on: Vec<String> = vec![];
    let mut put = |w: &str| {
        if l.person(w) && !on.iter().any(|o| o == w) && on.len() < MAX_WALLETS {
            on.push(w.to_string());
        }
    };
    x.holders.iter().for_each(|(w, _)| put(w));
    findings
        .iter()
        .filter(|f| !f.coordination)
        .flat_map(|f| &f.wallets)
        .for_each(|w| put(w));
    links.iter().flat_map(|k| [&k.a, &k.b]).for_each(|w| put(w));
    let mut traders: Vec<(&String, &Part)> = l.parts.iter().collect();
    traders.sort_by_key(|(w, p)| (std::cmp::Reverse(p.bought.max(p.sold)), w.to_string()));
    let traders_n = traders.len();
    traders.iter().take(60).for_each(|(w, _)| put(w));
    // Last, wallets only a coordination finding names: an answer that leaves
    // the finding out leaves them out too (`serve`).
    let open = on.len();
    for w in findings
        .iter()
        .filter(|f| f.coordination)
        .flat_map(|f| &f.wallets)
    {
        if l.person(w) && !on.contains(w) && on.len() < MAX_WALLETS {
            on.push(w.clone());
        }
    }
    let two = |p: f64| (p * 1000.0).round() / 1000.0;
    let wallets: Vec<Value> = on
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let p = l.parts.get(w).cloned().unwrap_or_default();
            let now = l.now(w);
            json!({"wallet": w,
                   "now_pct": now.map(|n| two(l.pct(n))),
                   "locked_pct": two(l.pct(l.locked(w))),
                   "peak_pct": two(l.pct(p.peak.max(now.unwrap_or(0)))),
                   "bought_pct": two(l.pct(p.bought)), "sold_pct": two(l.pct(p.sold)),
                   "first_at": (p.first > 0).then_some(p.first),
                   "busy": l.busy(w),
                   "coordination_only": i >= open,
                   "label": l.label(w)})
        })
        .collect();
    let mut programs: Vec<Value> = vec![];
    let (mut by_program, mut by_wallet) = (0u64, 0u64);
    for (w, n) in &x.holders {
        if l.person(w) {
            by_wallet += n;
            continue;
        }
        by_program += n;
        let name = l.label(w).unwrap_or_else(|| {
            if let Some(h) = exchanges::hot_wallet(w) {
                return format!(
                    "{} (an exchange)",
                    exchanges::exchange(h.exchange).map_or(h.exchange, |e| e.name)
                );
            }
            x.named
                .get(w)
                .map_or_else(|| "a program’s address".into(), |n| n.name.clone())
        });
        programs.push(json!({"address": w, "pct": two(l.pct(*n)), "name": name,
            "kind": if *w == x.pool { "pool" } else { x.named.get(w).map_or("program", |n| n.kind.as_str()) }}));
    }
    let checked = |txs: &[String]| {
        txs.iter()
            .filter(|t| x.checked.get(*t) == Some(&true))
            .count()
    };
    let fs: Vec<Value> = findings
        .iter()
        .map(|f| {
            json!({"kind": f.kind, "channel": if f.coordination { "coordination" } else { "ownership" },
                   "title": f.title, "words": f.words, "alternative": f.alternative,
                   "wallets": f.wallets, "at": f.at, "until": f.until, "pct": two(f.pct),
                   "txs": f.txs, "checked": checked(&f.txs)})
        })
        .collect();
    let ls: Vec<Value> = links
        .iter()
        .map(|k| {
            json!({"a": k.a, "b": k.b, "type": k.kind, "strength": k.strength,
                   "via": if k.via.is_empty() { Value::Null } else { json!(k.via) },
                   "txs": k.txs, "words": k.words})
        })
        .collect();
    let mut notes = vec![format!(
        "Read from Solana: every trade of at least {} of the supply since the coin graduated ({} of them), today’s {} largest accounts, and the transfers of at least {} made by the wallets behind them. Smaller moves aren’t looked at, so more small wallets may belong together than are shown.",
        pct_words(BIG_SHARE * 100.0),
        x.big.len(),
        x.holders.len(),
        pct_words(MOVE_SHARE * 100.0)
    )];
    notes.push("Pools, stakes and locks are programs, not holders. Coins a wallet put into a stake or a lock are counted as its own.".into());
    notes.push(
        "A link means coins or SOL moved between wallets. It doesn’t say who anyone is.".into(),
    );
    if x.big_more {
        notes.push(
            "This coin had more large trades than one report reads: the later ones are missing."
                .into(),
        );
    }
    if x.unread > 0 {
        notes.push(format!(
            "{} couldn’t be read this time.",
            plural(x.unread, "item")
        ));
    }
    let top = findings.iter().find(|f| f.kind == "linked_holders");
    let headline = format!(
        "Of the {} largest accounts, programs hold {} of the supply and wallets {}.{}",
        x.holders.len(),
        pct_words(l.pct(by_program)),
        pct_words(l.pct(by_wallet)),
        top.map_or_else(String::new, |f| format!(
            " The largest linked group: {}.",
            f.title
        ))
    );
    let doc = json!({
        "format": FORMAT, "kind": "life", "mint": x.mint, "symbol": x.symbol,
        "words": {"headline": headline, "notes": notes},
        "wallets": wallets, "programs": programs, "links": ls, "links_cut": links_cut,
        "findings": fs,
        "signals": answers.iter().map(signals::Signal::json).collect::<Vec<_>>(),
        "read": {"large_trades": x.big.len(), "traders": traders_n, "from": x.big.first().map(|f| f.at),
                 "to": x.big.last().map(|f| f.at), "more": x.big_more, "unread": x.unread},
        "sources": ["solana"],
    });
    Life1 {
        links,
        findings,
        paid: answers
            .iter()
            .filter(|s| s.key == "creator")
            .flat_map(|s| s.txs.iter().cloned())
            .collect(),
        signals: answers,
        doc,
    }
}
